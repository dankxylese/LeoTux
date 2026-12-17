# Lane s30-copy-wait — conditional copy-queue wait behind `LARP_COPY_WAIT_SMART` (T30-23)

Branch `lane/s30-copy-wait`, worktree `worktrees/s30-copy-wait`, cut at master `bf19fe4c`.
Task T30-23 (the gap dig's code lane, `run-dirs/fleet/2026-12-17-gap-dig.md` §(c).3(a)):
in the dense scene 3.079 ms of the 3.744 ms "sent and not begun" is the per-submission wait on the
copy queue (`behind_copies`, `host.rs:9240-9260`), which put every submission's lists behind every
copy sent so far, whichever ranges those lists read. The dig's suggestion was to make that wait
conditional on the lists actually touching the bytes copied.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register,
the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any
file here or in the diff. `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before every cargo command below. `crates/larp-shader` and `shader_cache.rs` are untouched
(no hashed source changed; no shader-cache key moves).

## 1. What changed — the sound condition and the slice

Default **off** (`LARP_COPY_WAIT_SMART`, opt-in, read once through `larp_core::switch::on`, like
`LARP_FED_GPU_UPLOAD`). With the switch off the waits, counters and emitted lines are master's:
`behind_copies` takes master's code path; the only added cost is one cached switch load per
owned-copy bind (`Shadow::owned_use`, beside the already-present `heapfeed::check_on` load) and per
copy send; no allocation, no lock, no log line.

With the switch on (`crate::copywait`, `Host::behind_copies_for_lists`):

- **What the copy queue was sent is recorded per destination.** Every `CopyRef`/`CopyUp` now
  carries `dest: Option<copywait::Dest>` — the host copy (`Shadow` pointer) and title range
  `[from, to)` the copy writes, in the address space the lists' binds use:
  - fed heap copies: `(fed Shadow pointer, heap start + q.at .. + q.len)` (`heapfeed::Drain`);
  - buffer-object and taken-buffer copies: `(send.copy pointer, span().0 .. + send.len)`;
  - pieces' copies: `(SHADOWS[slot] pointer, slot_address + p.offset + at .. + len)`;
  - `None` = destination unknown (any future copy kind, or a piece whose buffer has no host copy
    yet): marks the pending set untracked and keeps every wait, the safe direction.
  `copy_send_refs` appends these to `Host::copy_pending[queue]` for both host queues whenever
  `copy_wait_smart()` is on, under the submission lock (a copy of zero bytes writes nothing and is
  left out).
- **What a submission's lists touch of those copies is recorded per range.** With the switch on,
  `Shadow::owned_use` (every bind of an owned shadow: fed heap, buffer object, taken buffer,
  pieces; reached from `readable`, root views/UAVs, heap-picked views `heap_buffers`, indirect
  args, vertex/index, table constants, title copy sources/destinations, read-backs, ray tracing
  ranges) and `Shadow::gpu_writes` (belt-and-braces for shader writes) call
  `HostList::owned_touch(shadow, address, len)`, which keeps `(shadow pointer, from, to)` once per
  list (`Deferred::owned_reads` / `owned_seen`) and clears on reset/reuse. `Touch` carries the
  joined per-copy ranges in a new `owned` map (it does not feed `meet`, so cross-queue ordering is
  unchanged), so an earlier in-flight flight's `Touch::owned_dests` supplies the same information.
- **The decision** (`copywait::skip_wait(smart, pending, current, earlier)`, pure, host-free): the
  wait may be skipped only when the switch is on, something is pending, nothing pending is
  untracked, and no pending destination range meets any range touched by this submission's lists
  (`current`) or by an earlier in-flight submission of the **same host queue** the card may still
  run (`earlier`, from `Host::flights(queue, 0, ...)` — fence not yet completed). Ranges are
  joined per shadow (`copywait::join`) and compared half-open; unknown → wait; nothing pending →
  wait.
- **A skipped wait does not shortcut the submission's retirement.** Master relied on the wait for
  more than reads: `FINISHED` (copy-list reuse in `COPY_LISTS`, upload-arena `trim_uploads`,
  `retire`/`retire_release` backlog in `bury`, pieces' resting slots, `direct` viewers) assumed that
  a host queue's fence completion implies the copy queue ran everything sent up to that submission.
  With the switch on, `COPY_SENT` keeps `(submission number, copy fence value)` per submission
  sent ahead (`Host::note_copy_value` right after `sends_signal`); `Host::copy_safe_finished` pops
  entries whose value the copy fence has completed and caps `LANDED` to the first unfinished
  submission's `number - 1`; `FINISHED` is advanced with `fetch_max` at the relay landing
  (`relay_land`) and at each submission's start (`Host::submit`), then `bury` drops what is
  released. So a skipped wait never frees a copy's upload memory, destination or copy list before
  the copy queue has run it; the cost is later release, never earlier.
- **Observation:** with the switch on, device init logs one INFO line naming the switch; the copy
  queue's frame line gains one clause (`... submissions put behind it, N skipped ...`) and the
  `COPY_WAIT_SKIPS` counter. Off: neither line exists, the frame line is master's byte-for-byte.
- **Manifest / docs:** `LARP_COPY_WAIT_SMART` added to `RUNTIME_ONLY` (it moves waits and retirement
  timing, describes no pipeline) and `CODE_READS` (sorted), and a row in
  `docs/environment-variables.md` beside `LARP_FED_GPU_UPLOAD`.

**Not done / remains, stated plainly:**

- The sync path (`Host::submit` without `late`, `LARP_GPU_TIMING`) keeps master's unconditional
  wait; only the default late path is conditional.
- Earlier in-flight submissions are checked on the same host queue only; the other queue's own
  submissions already carry their own waits at their sends, and skipping this submission's wait
  changes nothing of their ordering (same as master).
- The layer's own prelude graphics sends (`card_before`'s host-copy copies, sparse unmap tile
  sends) still call master's `behind_copies` and wait unconditionally; a submission with such a
  prelude copy thus behaves as master.
- Shader writes through views picked from a heap by a computed index are covered as far as
  the layer's `heap_buffers` pass asks for the picked views' spans — see §1a, which fixed the
  first version of this lane recording them only on the frame's first `heap_buffers` list. If the
  arm shows torn or stale data, the next place to look is any other raw-address read path not
  going through `owned_use`/`owned_touch`.

## 1a. Verification round — the wrong-skip defect and its fix (commit `49ea7c12`)

Independent verification failed the first version on a concrete wrong-skip path: a frame with
several lists/submissions running shaders that pick buffer views from the view heap by a computed
index (SM 6.6 dynamic resources). The layer's `draw::State::heap_buffers` runs its view pass at
most once per frame (`FRAME` gate) and its span refresh only on the list that ran it; later lists
returned early before `shadow.refresh -> owned_use -> list.owned_touch` (and inside the admitted
pass an unwatched owned copy is skipped by `whole_due`). So only the frame's first such list had
`owned_reads` for the owned fed-heap / buffer-object / taken / piece spans the shader may read,
and `host.rs` built `copy_current` solely from each run's `owned_reads`: a later submission
reading one of them had no entry, and `skip_wait` could skip the copy-queue wait — a stale/torn
read. (Earlier lists' `owned` spans were fixed in the first version; the dynamic pick was not.)

Fix:

- `Picks` (draw.rs) caches the owned subset of its published spans
  (`published_owned_spans`, filtered by `Shadow::only_held`) alongside `published_spans`, rebuilt
  when the span set is dirty.
- Every `heap_buffers` call records the heap's picked owned spans for its list via
  `record_heap_touch` (`HostList::owned_touch_snapshot`): the admitted pass after it folds the
  heap's changes, and the early-return paths (frame's pass already taken, once-per-list gate,
  a second heap bound on the same list) through a single skip-path call; all spans of the
  snapshot are recorded, including those the `whole_due` refresh gate skips. Snapshots are shared
  `Arc`s, deduplicated per list and per submission, so the bind path pays no per-span work.
- **Unknown → wait:** `heap_picked_owned` marks the snapshot untrusted (and `record_heap_touch`
  sets the list's unknown flag, carried in `copywait::Touched::unknown` through `Touch` for
  in-flight submissions) when the heap's `Picks` are absent or `passes == 0`, when
  `HostHeap::buffer_changes_waiting()` (title wrote buffer slots since the pass; new non-taking
  check), or when `descriptor::stage` changes / ended views moved since `picks.seq`/`picks.ended`.
  `copywait::skip_wait` keeps the wait if either the current or earlier in-flight touches are
  unknown.
- Tests (host probe, `copywait.rs`): `Touched` + `add_range`/`add_picked` pinned by 5 new tests —
  a second list in the same frame records the picked heap spans into its own touches and forces
  the wait on a pending copy into them; unknown picks on current or earlier submissions keep the
  wait; an empty snapshot is known and adds nothing; a zero-length span is not a touch. 18 tests
  pass; mutations M9–M12 (unknown guards removed, `add_picked` empty or widened) all killed.

**Second verifier note (ClearUnorderedAccessView*) — audited, not a reachable race:** the
title-facing list's method table (`list.rs` `METHODS`, built from `object::missing_table`) leaves
slots 53/54 (`ClearUnorderedAccessViewUint` / `ClearUnorderedAccessViewFloat`; 52 is
`clear_rtv`) at `object::missing::<LIST, slot>`, which returns `E_NOTIMPL` and logs once
(`object.rs:371-381`). The layer implements no clear of an unordered access view on an owned
buffer, so no GPU clear can race a pending copy through it. `passes.rs:419-427, 599-600` only
replaces entries of the *host* list's table (diagnostics `passes::watch`) to count pass endings;
nothing in the layer issues that call. No code change; if the clear is ever implemented on the
title list, it must record a touch for the cleared range (or the whole owned buffer).

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `1dbc0237` | `test(larp-gpu): pin the conditional copy-queue wait's decision matrix (T30-23)` | 2 files, **261 insertions(+)** — `crates/larp-gpu/src/copywait.rs` +259 (types, `join`, stub `skip_wait`, 13 tests), `lib.rs` +2 (`#[cfg(test)] mod copywait;`) |
| `9f712893` | `feat(larp-gpu): conditional copy-queue wait behind LARP_COPY_WAIT_SMART (T30-23)` | 9 files, **390 insertions(+), 23 deletions(-)** — `host.rs` +291/-11, `heapfeed.rs` +37/-2, `copywait.rs` +36/-1, `pieces.rs` +23/-2, `perf_flags.rs` +12, `shadow.rs` +10, `manifest.rs` +2, `lib.rs` +1/-1, `docs/environment-variables.md` +1 |
| `1ba04245` | `docs(knowledge-base): the record for lane s30-copy-wait (T30-23)` | 1 file, **193 insertions(+)** — this record (first version, before the verification fix) |
| `49ea7c12` | `fix(larp-gpu): record heap-picked owned spans on every list (T30-23 verification)` | 4 files, **342 insertions(+), 54 deletions(-)** — `copywait.rs` +139/-36, `draw.rs` +102/-11, `host.rs` +93/-7, `descriptor/host.rs` +8 (`HostHeap::buffer_changes_waiting` +8, including its doc) |
| this file's commit | `docs(knowledge-base): the record for lane s30-copy-wait — the verification fix` | 1 file, this record |

## 3. The RED and the mutations

`larp-gpu` has no host build (its tests are Windows binaries a lane may not run), but
`crates/larp-gpu/src/copywait.rs` is pure `std` and compiles standalone with the host `rustc`, so
the RED was **run**, not predicted: at `1dbc0237` (`skip_wait` body stubbed to master's always-wait):

```
$ rustc --edition 2021 --test crates/larp-gpu/src/copywait.rs -o probe1
$ ./probe1 --test-threads=1
test result: FAILED. 8 passed; 5 failed; 0 ignored; 0 measured; 0 filtered out
failed: lists_touching_nothing_copied_skip_the_wait,
        a_range_ending_where_a_copy_begins_does_not_meet_it,
        the_same_offsets_in_another_host_copy_do_not_meet,
        earlier_in_flight_submissions_touching_nothing_copied_skip_the_wait,
        a_copy_of_no_bytes_is_ignored
```

At `9f712893` (predicate implemented) the same probe:

```
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

At `49ea7c12` (the verification fix: `Touched`, heap-picked spans and unknown flags; 18 tests):

```
$ rustc --edition 2021 --test crates/larp-gpu/src/copywait.rs -o probe5
$ ./probe5 --test-threads=1
test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### Mutations run in scratch (one at a time on the extracted file; each test killable)

| mutation | result |
|---|---|
| `!smart` guard removed | KILLED by `the_switch_off_keeps_the_wait_even_when_nothing_is_touched` |
| `pending.untracked` check removed | KILLED by `an_unknown_destination_keeps_the_wait` |
| both `pending.dests.is_empty()` checks removed | KILLED by `nothing_pending_keeps_the_wait` |
| `earlier` excluded from the comparison | KILLED by `an_earlier_in_flight_submission_touching_a_copied_byte_keeps_the_wait`, `several_copies_where_one_is_met_keeps_the_wait` |
| overlap lower edge `<` → `<=` | KILLED by `a_range_ending_where_a_copy_begins_does_not_meet_it`, `earlier_in_flight_submissions_touching_nothing_copied_skip_the_wait` |
| `join` stops merging touching ranges (`<` for `<=`) | KILLED by `join_merges_overlapping_and_touching_ranges_per_host_copy` |
| shadow pointer ignored in `meets` (always `Equal`) | KILLED by `the_same_offsets_in_another_host_copy_do_not_meet`, `earlier_in_flight_submissions_touching_nothing_copied_skip_the_wait` |
| zero-length destination marks pending untracked | KILLED by `a_copy_of_no_bytes_is_ignored` |
| zero-length destination pushed into pending | KILLED by `a_copy_of_no_bytes_is_ignored` |
| current-touch `unknown` ignored | KILLED by `an_unknown_heap_pick_on_the_current_lists_keeps_the_wait` |
| earlier-touch `unknown` ignored | KILLED by `an_unknown_heap_pick_on_an_earlier_submission_keeps_the_wait` |
| `Touched::add_picked` adds nothing | KILLED by `a_second_list_in_the_same_frame_records_the_picked_heap_spans` |
| `Touched::add_picked` widens every range by one | KILLED by `a_second_list_in_the_same_frame_records_the_picked_heap_spans` |

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit
active:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 2m 01s` (cold), rerun on `49ea7c12` `13.96s`; 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 25.94s` (cold), rerun on `49ea7c12` `16.57s`; 0 warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished ... in 1m 57s` (cold), rerun on `49ea7c12` `22.15s`; 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 38.88s` (cold), rerun on `49ea7c12` `28.10s`; 0 warnings |
| host `rustc --test` probe of `crates/larp-gpu/src/copywait.rs` | 13 passed at `9f712893`, **18 passed, 0 failed** at `49ea7c12` (above) |
| host `cargo test` of pure crates | none run — no pure crate was touched; `larp-gpu` is not host-buildable |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 11) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check (python over `manifest.rs`) | `CODE_READS` 239 names, sorted, repeat-free, contains `LARP_COPY_WAIT_SMART`; `RUNTIME_ONLY` 221 names, contains it, no duplicates |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit tests under Wine,
including the `copywait` tests compiled into that binary and the manifest guard tests
`every_switch_the_crates_read_is_classified` / `the_code_side_list_names_the_known_reads`; the
host probe proves the pure logic and the classification was checked by text, not compiled into
that binary. The `draw.rs`/`host.rs` wiring of the verification fix (every `heap_buffers` call
recording the heap's owned snapshot, `heap_picked_owned`'s stale checks, per-list unknown
propagation through `Touch`) compiles in all four arms but is Windows-only code the host probe
does not drive: a Windows test that drives two lists' `heap_buffers` in one frame and reads the
second list's `deferred().owned_reads`/`heap_reads` is owed to the Wine gate. No game run was
possible here, so the dense A/B below is **owed**.

## 5. The dense A/B acceptance (owed to the orchestrator)

Same route, two arms back to back, identical launcher defaults, conditions file and dense window,
same binary sha per arm, differing only in `LARP_COPY_WAIT_SMART` (control needs nothing exported),
with the draw-matched dense spot confirmed by the control's own figures (control draw count within
the dense spot; `dense-verify-1` 9,270–9,315 draws/frame, `dense-probe-1` 9,611):

- **control (switch off)** and **arm (`LARP_COPY_WAIT_SMART=1`)** in both probe states:
  - probe off: control frame median `34.6 / 34.9 ms` (`dense-verify-1:11506`, `:11507`), between
    lists `2.27 ms`, "behind a wait for the copy queue" `1.303 ms` (`:11509`, `:11516`);
  - probe on: `dense-probe-1` frame `35–36.3 ms`, between lists `9.407 ms`, behind copy queue
    `3.079 ms` in 8.8 stretches (`:6720`).
- **What the arm must show:**
  - the device-init line `LARP_COPY_WAIT_SMART is on: ...` present, and the copy-queue frame line's
    added clause `... skipped where their lists touched nothing it copies` with **skips/frame ≥
    the waits it removes**: the gate from the dig for a code lane is "behind a wait for the copy
    queue" **≤ 1.0 ms** with **between lists ≤ 7 ms** and the copy queue's per-frame copies and MB
    unchanged (fed heap ~1,826 / 30.6 MB, buffer objects ~71 / 18.2 MB, taken ~10 / 8.2 MB, pieces
    ~8); the copy line's `host submissions put behind it` and `of them ... it had not reached`
    should fall together with the skips figure;
  - frame median **≤ 34.6 ms** against the probe-off control (and no worse than the probe-on
    control); if the frame does not fall while the behind-copy wait does, the remainder is the
    title's cadence / the unsent part (dig §(a)), not this lever;
  - **correctness gate before any frame read is accepted:** a `LARP_FEED_CHECK=1` run clean (no
    differing bytes, sampled line reconciles), a byte-for-byte shadow comparison / no torn picture
    or stale geometry in the dense spot, no device removal, no multi-second stall, no crash; the
    dense spot and pass mix match the control;
  - the copy queue and frame figures, and the probe's own switch, hold across ≥ 32 in-world
    samples over ≥ 160 s.
- **What would falsify it:** a torn/stale picture with `LARP_FEED_CHECK=1` clean (a missed read
  range in `owned_reads` — see §1's last bullet), a device removal or crash (a retirement freed
  early — check `copy_safe_finished` / `FINISHED`), or the waits fall while copies/pass mix move
  (not the same scene). If the skips are ~0 despite the switch on, the pending ranges are being
  met by the current or earlier in-flight lists almost every submission — report the copy-line
  skip count and the cardzones figures before narrowing further.
