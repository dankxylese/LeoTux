# Lane s30-copy-instr — the small_send/copies glue split and the copy_pending Mutex removed (T30-26)

Branch `lane/s30-copy-instr`, worktree `worktrees/s30-copy-instr`, cut at master `06520795`.
Task: `run-dirs/fleet/2026-12-17-mip-stall-dig.md` — the 1,056 ms preparing stall in
`dense-copywait-1` had 1,050.4 ms in `small_send / copies / other`, the glue no `Place`
part covered. The only new code there is `Host::note_copy_dests`, behind
`LARP_COPY_WAIT_SMART` (this arm only); the dig's cheapest instrument is two parts of
`SmallCopies` and a split of `note_copy_dests`' time at its pending guard and its push
loop, and its cheap mitigation is dropping the `copy_pending` `Mutex` if every holder
already holds the submission lock.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work
register, the tracker and `performance.jsonl` are untouched; nothing merged or pushed;
no game data in any file here or in the diff. `systemctl --user list-units 'leotux*'
--state=active --no-legend` was empty before every cargo command below.
`crates/larp-shader` and `shader_cache.rs` are untouched (no shader-cache key moves).

## 1. What changed

### Instrumentation (commit `63319310`)

- **Two new parts of `SmallCopies`**, matching the dig's §4.3/§5 names and the existing
  `CopiesPlan`/`CopiesEmit`/`CopiesOpen`/`CopiesClose` style:
  - `Place::CopiesGather`, row `submit: small_send / copies / gather` — around the
    `copies` `Vec` build in `small_and_heap_send` (`Vec::with_capacity(total)` and the
    three push loops: pieces, owned buffer-object/taken sends, fed heap).
  - `Place::CopiesNote`, row `submit: small_send / copies / note` — around the
    `self.note_copy_dests(copies)` in `copy_send_refs`, inside the
    `if copy_wait_smart()` branch (so its time accrues only with the switch on; the row
    name prints at 0.00 whenever `copies` is named, like every instrumented part).
  - Both are in `Place::ALL` (before `CopiesPlan`, in the order they run), settled by
    `Place::part_of` to `SmallCopies`, named in `Place::name` and `of`, and in
    `COPIES_PARTS` (`[Place; 6]`: gather, note, plan, emit, open, close), so the stage's
    `copies / other` glue is reduced by both rows. No switch was added;
    `LARP_COPY_WAIT_SMART` stays default off and its classification in
    `pipeline/manifest.rs` is unchanged (`CODE_READS` line 274, `RUNTIME_ONLY` line
    1289).
- **The pending guard and the push loop timed separately** in
  `Host::note_copy_dests` (commit `63319310`), in the shape of `cardcalls`' `SLOW_US`
  (max hold in microseconds plus a count of holds at 10 ms or more):
  - `copywait::HOLD_SLOW_US = 10_000`, `copywait::Holds { max_us, slow }` with
    `record(us)` (max and slow count at the bar), and `copywait::note_holds_text(guard,
    push)` for the line clause.
  - `host.rs` statics `COPY_NOTE_GUARD` / `COPY_NOTE_PUSH` (`[max_us, slow]`),
    `note_hold` (one `fetch_max`; one `fetch_add` when at or over the bar), and
    `copy_line`'s `LARP_COPY_WAIT_SMART` clause now ends
    `; note_copy_dests' longest pending-guard wait N us and push loop N us (A and B at 10 ms or more)`.
    `note_copy_dests` reads `now_us()` three times only when `LARP_CARD_TIMES` is on;
    with the switch or the card-times switch off it reads no clock and touches no
    counter. `docs/environment-variables.md`'s `LARP_COPY_WAIT_SMART` row names the
    new clause.
- With `LARP_CARD_TIMES=1 LARP_STALL_S=1` on the next copywait run the `copies / note`
  and `copies / gather` rows say where the 1,050 ms went: `note` (then the hold/push
  split says which half of `note_copy_dests`), `gather` (the `Vec` build / allocator),
  or neither (`copies / other` stays the budgeted glue — host pause / `keep_copy`).

### `copy_pending` Mutex removed (commit `8d63258d`)

Verification in the tree at master `06520795` + these commits (grep over
`crates/larp-gpu/src` for `copy_pending` and the call paths):

- `copy_pending` has exactly three kinds of accessor:
  - `Host::note_copy_dests`, called only from `Host::copy_send_refs` (`host.rs:9226`),
    itself called only from `small_and_heap_send` (`host.rs:8968`), `heapfeed::send`
    (`heapfeed.rs:3471`, called from `Host::submit` at `host.rs:12529`), and
    `Host::copy_send` (`host.rs:9217`), which is called only from `small_send`
    (`host.rs:9094`) and `pieces_send` (`host.rs:9518`) — all on the submit path.
  - `Host::behind_copies`, called from `card_before` (`host.rs:10252`), from
    `tiles_send`'s `wait_for_copies` closure (`host.rs:11717`), from
    `tiles_behind_copies` (`host.rs:11744`, called from `sparse::send` at
    `sparse.rs:553` and `host.rs:8918`), and from `Host::submit` (`host.rs:12664` late,
    `host.rs:12743` sync). `sparse::send` is called only from `small_and_heap_send`,
    `pieces_send` and `Host::submit` (`host.rs:8917`, `9516`, `12551`).
  - `Host::behind_copies_for_lists`, called only from `Host::submit` (`host.rs:12662`).
- Every one of those runs after `Host::submit` has taken the submission lock
  `self.submitted` (`host.rs:12171`, held until the submit returns): the sends at
  `12476/12519/12522/12529/12551` and `card_before`/`behind_copies*` at
  `12555/12662/12664/12743` are all inside that scope. No `Host::copy_send`,
  `copy_send_refs`, `behind_copies`, `tiles_behind_copies`, `small_send`,
  `small_and_heap_send` or `pieces_send` caller exists outside `host.rs` / the submit
  path; `execute_own` and the title's queue calls do not touch `copy_pending`.
- **Lock-order consequences:** with the `Mutex` in place, `behind_copies` and
  `behind_copies_for_lists` held `copy_waited` before taking `copy_pending`
  (`submitted -> copy_waited -> copy_pending`), `copy_send_refs` took `copy_pending`
  with only `submitted` held, and no path took `copy_waited` after `copy_pending`.
  `copy_safe_finished` takes `COPY_SENT` before `submitted` is acquired and never
  touches `copy_pending`. The one lock in `behind_copies_for_lists`'s vicinity,
  `skip_wait`, is pure and takes none. So there is no cycle with any lock held while
  taking the submission lock; the lock can go.
- **After removal:** `Host::copy_pending` is
  `std::cell::RefCell<[crate::copywait::Pending; 2]>`, touched only by the thread that
  holds `self.submitted` (the `copy_pending` field doc and the existing
  `unsafe impl Send`/`Sync` SAFETY comment say so; no new `unsafe` was introduced).
  The five access sites now `borrow_mut()` (`host.rs` 9420, 9486, 9524, 9529, 9536);
  no borrow is held across a re-entrant
  access (`note_copy_dests` holds one for its body; `behind_copies` and
  `behind_copies_for_lists` take statement/block-scoped borrows, and the borrow in
  `behind_copies_for_lists` is dropped before its second `clear`). `Pending`'s doc in
  `copywait.rs` records the submission-lock invariant.
- No behaviour change beyond the lock removal: `LARP_COPY_WAIT_SMART` stays default off
  with the same skip/clear semantics and the same line counters.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `711bdec3` | `test(larp-gpu): pin the copies note/gather rows and the pending hold figures (T30-26)` | 2 files, **78 insertions(+), 2 deletions(-)** — `copywait.rs` +54/-1 (Holds/HOLD_SLOW_US/note_holds_text stubs and 2 tests), `submitzones.rs` +24/-1 (CopiesGather/CopiesNote names and `the_copies_glue_is_split_into_gather_and_note`) |
| `63319310` | `feat(larp-gpu): split the copies glue into gather and note rows, and time the pending guard (T30-26)` | 4 files, **126 insertions(+), 53 deletions(-)** — `host.rs` +79/-40 (two `part()` guards, statics + `note_hold`, `note_copy_dests` split timing, `copy_line` clause), `submitzones.rs` +30/-9 (variants, ALL/part_of/name/of, `COPIES_PARTS` 6), `copywait.rs` +16/-3 (`Holds::record`, `note_holds_text`), `docs/environment-variables.md` +1/-1 |
| `8d63258d` | `refactor(larp-gpu): drop the copy_pending Mutex, held only under the submission lock (T30-26)` | 2 files, **25 insertions(+), 12 deletions(-)** — `host.rs` +22/-12 (`RefCell` field/init, SAFETY comment, doc, 5 `borrow_mut()` sites), `copywait.rs` +3 (`Pending` doc) |
| this file's commit | `docs(knowledge-base): the record for lane s30-copy-instr (T30-26)` | 1 file, this record |

## 3. The RED

`larp-gpu` is not host-buildable (its tests are Windows binaries a lane may not run),
but `crates/larp-gpu/src/copywait.rs` is pure `std` and compiles standalone with the
host `rustc`; the RED for the pure half was **run** at `711bdec3` (stub
`Holds::record` / `note_holds_text`):

```
$ rustc --edition 2021 --test crates/larp-gpu/src/copywait.rs -o probe1
$ ./probe1 --test-threads=1
test result: FAILED. 18 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out
failed: holds_keep_the_longest_and_count_slow_at_the_bar,
        note_holds_text_names_both_maxes_and_the_slow_counts
```

At `63319310` (implemented) and at head:

```
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

The `submitzones.rs` test changes at `711bdec3` reference `Place::CopiesGather` /
`Place::CopiesNote`, `COPIES_PARTS.len() == 6` and the two rows; their predicted RED on
that commit is a compile failure (`no variant or associated item named 'CopiesGather'
found for enum 'Place'`) until `63319310` adds the variants. They are compiled into
`larp-gpu`'s Windows test binary, which a lane may not run; running them (and the
manifest guard tests) is owed to the Wine gate.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`,
`llvm-lib`, `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no
`leotux*` unit active:

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0; at `63319310` `Finished dev profile ... in 7.00s`, at `8d63258d` `in 9.81s`; 0 warnings |
| same with `--features diagnostics` | exit 0; at `63319310` `Finished ... in 42.36s`, at `8d63258d` `in 13.26s`; 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0; head `Finished dev profile ... in 2m 14s` (cold), rerun `in 0.71s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0; head `Finished ... in 30.95s` (cold), rerun `in 0.04s`; 0 warnings (`grep -c '^warning'` = 0) |
| host `rustc --test` probe of `crates/larp-gpu/src/copywait.rs` | **20 passed, 0 failed** at `63319310` and head (RED at `711bdec3`: 18 passed, 2 failed, §3) |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check (text over `pipeline/manifest.rs`) | `LARP_COPY_WAIT_SMART` still in `CODE_READS` (line 274) and `RUNTIME_ONLY` (line 1289); no switch added, so no manifest change |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit tests,
including the updated `submitzones` tests (`a_part_of_copies_is_named_with_its_whole_path`,
`the_copies_glue_is_split_into_gather_and_note`, the `every_part_of_a_stage_is_in_that_stages_glue_list`
pair) and the manifest guard tests `every_switch_the_crates_read_is_classified` /
`the_code_side_list_names_the_known_reads`; the host probe proves the pure
`copywait` logic and text, not the `host.rs` wiring (Places around the right call sites,
`note_copy_dests` timings, `copy_line` clause) nor the `RefCell` conversion under a
real device. No game run was possible here, so the dense observation below is **owed**.

## 5. What the next copywait run must show (owed to the orchestrator)

Re-run the same route with `LARP_COPY_WAIT_SMART=1 LARP_CARD_TIMES=1 LARP_STALL_S=1`
(same `LARP_KEPT_MIPS_MB=2048`), and read the stalled window's stage line:

- if preparing > 100 ms recurs, one of `copies / note` or `copies / gather` carries
  the ~1,050 ms (previously all in `copies / other`):
  - `copies / note` → the cost is `note_copy_dests`; the new clause's
    `longest pending-guard wait` vs `push loop` (and their 10 ms-or-more counts) says
    whether it was the guard or the `Dest` pushes; with the `Mutex` gone the guard is
    only a `RefCell` borrow, so a large figure now points at the host pausing inside
    that region, not at a lock holder;
  - `copies / gather` → the `copies` `Vec` / allocator (host side, not the switch);
  - neither (both rows normal, `copies / other` still the ~1,050 ms) → `keep_copy`,
    the prelude glue or a host pause; `LARP_STALL_S`'s in-flight host call and the
    stage line then name the next place.
- an A/B with `LARP_COPY_WAIT_SMART=0` at equal mip occupancy: if the stall does not
  recur without the switch, the switch's bookkeeping is implicated; if it recurs in a
  different row, it is the host pause the dig predicted.

## 6. Verifier notes (fresh-context pass)

Verdict PASS WITH NOTES; the record's commit-table counts and the access-site count were
corrected in a follow-up commit. Notes kept for the record:

- The timing gate in `note_copy_dests` is `cardzones::times()`, true for `LARP_CARD_TIMES`
  or `LARP_PASS_NAME` or `LARP_PASS_COUNTS` (the same shorthand the crate uses elsewhere);
  with all three off no clock is read and no counter touched.
- `COPY_NOTE_GUARD`/`COPY_NOTE_PUSH` are swapped inside the smart block after `copy_line`'s
  early return, so a window with no runs/waits prints no line and carries its max into the
  next printed window (diagnostics only, default-off path).
- On the non-default non-batched path (`LARP_OPT_COPY_BATCH=0`), `copy_send_refs` runs under
  `SmallHeap`/`PiecesSend` without a `SmallCopies` outer, so `CopiesNote` is a stray part
  there (its time prints on its own row; the line total stays complete). The default batched
  path is unaffected.
- The `copy_pending` invariant is held by the call graph (every accessor under
  `Host::submitted`), not by the type: `RefCell` is `!Sync`, so the existing
  `unsafe impl Sync for Host` is what makes it sound.
