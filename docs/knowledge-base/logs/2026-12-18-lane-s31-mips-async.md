# Lane s31-mips-async — deferred loaded-texture detile, unlock before upload read, AVX2 streaming loads

Branch `lane/s31-mips-async`, worktree `worktrees/s31-mips-async`, cut at master
`7548613b`. Brief: `run-dirs/fleet/s31/s31-mips-async-brief.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (both feature arms, bare lib arm, and the `larp-gpu` test target) and the
docs/no-game-data checks ran. `docs/knowledge-base/TODO.md`, the work register and the
tracker were not edited; nothing was merged, pushed, or rewritten. No new `LARP_*` flags, no
cache-key move, `crates/larp-shader` and `shader_cache.rs` untouched.

## 1. Commits

| SHA | Subject | Upstream |
|---|---|---|
| `db56e128` | `cherry-pick(gpu): defer loaded-texture detile off the title's placing thread` | `9f1018d3`, #3045 |
| `0f2535ef` | `cherry-pick(gpu): land failed detiles, guard a job's publication, scale the snapshot budget` | `f44a8dad`, #3045 |
| `cd530cae` | `cherry-pick(gpu): bind the snapshot budget to measured memory, all the way to zero` | `6fc5c0e7`, #3045 |
| `3efd2813` | `cherry-pick(gpu): a no-upload detile is told sent at its landing, leaving no reader gap` | `c2ff68ba`, #3045 |
| `091dd500` | `cherry-pick(gpu): release the mip lock before reading upload memory` | `13d9b4f1`, #4448 |
| `cef3e944` | `cherry-pick(gpu): accelerate unsent mip reads from upload memory` | `fad4e5d2`, #6555 |
| this record's commit | `docs(knowledge-base): lane record for s31-mips-async` | — |

Base delta: `crates/larp-gpu/src/host.rs` 19 lines, `crates/larp-gpu/src/mips.rs` 1032 lines
(`mips.rs` 938 insertions / 94 deletions; 956 / 95 combined with `host.rs`) across the six picks.

## 2. Upstream accounting

Upstream clone: `/home/manse/A.Projects/GTA6-Emulation/larp`
(`refs/remotes/mirror/main`).

### Pick 1 — `9f1018d3` (#3045), taken, 10/10 hunks

- `crates/larp-gpu/src/host.rs` 1/1 hunk: the `frame_thread` doc comment names the detile
  thread.
- `crates/larp-gpu/src/mips.rs` 9/9 hunks: `Loading.landing`, `Land` (condvar wait, idempotent
  landing), `hand_out_loaded` snapshot + fallback + queueing, `STAGED`/`staged_fits`/`Job`/
  `send_detile`/`send_or_take`/`run_detile`/`loaded_ops`, `level_image` landing-wait loop,
  counters `DEFERRED`/`FALLBACK`/`LANDING_US`, and the periodic line.
- Tests included: the module's initial budget/landing/send tests. They are updated and
  expanded by the follow-ups below exactly as upstream did; the final module holds all of
  them (see §3).

### Follow-up — `f44a8dad` (#3045), taken, 11/11 hunks

Not named by hash in the brief, but it is the intermediate commit between `9f1018d3` and
`6fc5c0e7`/`c2ff68ba` on the PR branch, and those named follow-ups build on its
`publish_detiled`/`detile_failed` API. It is also the commit that answers the brief's audit
points (panic catching, fallback path, publication guard). Applied clean; mips.rs
+227/-37.

- `detile_failed` clears the landing and marks a failed job sent with no upload; both the
  detile-thread `catch_unwind` and the placing-thread fallback tell it.
- `publish_detiled` guards publication against a released record.
- `staged_cap` scales the snapshot budget with available physical RAM (the interim
  `[32, 256]` MiB clamp that `6fc5c0e7` then replaces).
- Periodic line reports staged MB and the cap.
- Tests included: the synthetic `a_loaded_record` helper, the blocked-waiter failure test,
  the release-during-detile publication test, and updated budget tests.

### Follow-up — `6fc5c0e7` (#3045), taken, 6/6 hunks

- `crates/larp-gpu/src/mips.rs` 5/5 hunks applied clean: `staged_cap_for` pure arithmetic
  (an eighth of the lesser of free physical RAM and commit headroom, ceiling 256 MiB, no
  floor, zero when neither probe answered), `staged_cap` wiring, tests.
- `crates/larp-gpu/src/host.rs` 1/1 hunk **hand-ported**: upstream inserts
  `available_commit_headroom` right after its `available_physical_ram`; our branch's
  `available_physical_ram` (`crates/larp-gpu/src/host.rs`) is cgroup-gated (local delta) and
  the upstream context lines do not match. The function body is upstream's verbatim
  (`GlobalMemoryStatusEx` `ullAvailPageFile`) and is inserted directly after our
  `available_physical_ram`. The min of the two probes still bounds the cap; on an uncapped
  host this is identical to upstream. On a cgroup-capped host the physical figure is lowered
  while the commit figure is host-wide; the min cannot over-reserve.
- Tests included: `the_cap_is_an_eighth_of_the_least_measurement_under_the_ceiling` and
  `the_live_cap_never_passes_the_ceiling` (replace upstream's interim bounds test).

### Follow-up — `c2ff68ba` (#3045), taken, 6/6 hunks

- Applied clean; mips.rs +76/-7.
- `publish_detiled` tells a no-upload job sent in the same lock step its landing goes; the
  inline hand-out path does the same when no upload memory was cut; `level_image` unchanged.
- Test included: `a_no_upload_publication_leaves_no_gap_for_its_reader`.

### Optional pair — `3cd5fb0c` / `edc05190`, NOT taken

`git apply --check` fails for both (`crates/larp-gpu/src/mips.rs` around the test module and
near the top imports). They build on intermediate upstream commits that are not in the brief
(`769817e8`, `f3a7113f`: `loading_for<'a>`, job pinning to the record's `Arc<Land>` identity,
`publish_detiled(handle, &land, ...)`, `detile_failed(handle, &land)`). Taking them would
require a redesign of the publication/landing API, which the brief explicitly excludes
("take only if it applies cleanly on top without redesign"). Skipped; the sender mutex
remains as in `9f1018d3`/`f44a8dad`.

### Pick 2 — `13d9b4f1` (#4448), taken, 7/7 hunks, adapted

- Clean against master `7548613b` before pick 1; after pick 1 it was hand-adapted to the
  deferred-detile `level_image` loop:
  - `Got::Image(CpuImage)` becomes `Got::Upload(ID3D12Resource, *const u8, Plan)`, returned
    from inside the landing-wait loop; `upload_footprints` rewrites the plan's parts in the
    lock while a cloned buffer keeps the mapping alive; `tight` reads rows outside the lock,
    then the clone is dropped.
  - `Unsent._buffer` renamed to `buffer` and its `Send` safety comment updated, in both the
    inline hand-out path and `loaded_ops` (the deferred path's construction site).
  - `upload_footprints` added after `plan`.
- Test included: `upload_image_tests::unsent_image_uses_upload_footprints_in_level_order`.
- Ours mips.rs +55/-23 vs upstream +54/-22 (net numstat ±1 line); the difference is the loop
  adaptation in `level_image` (9 hunks against upstream's 7).

### Pick 3 — `fad4e5d2` (#6555), taken, 3/3 hunks

- Applied clean on top of the adapted `13d9b4f1`; mips.rs +127/-1.
- `tight_upload` gates AVX2 streaming loads on `row_bytes >= 32`, AVX2 detection, and
  32-byte aligned offsets and row pitch; scalar `tight` otherwise; `tight_upload_avx2` used
  for the unsent upload read in `level_image` only. Packed slice order, padding exclusion,
  resource lifetime and the submitted card-readback path are unchanged.
- Test included: `upload_row_tests::upload_rows_keep_slice_order_and_exclude_padding`.

### Not taken / deliberately unchanged

- No edit to `crates/larp-gpu/src/texevents.rs` (not required by any pick), nor to
  `host.rs` beyond the two upstream hunks above.
- The T30-35 `mips/send` split rows and unsent-entry handling in master are untouched.
- `3cd5fb0c`/`edc05190` (see above).
- Upstream's later PR-branch commits (`769817e8`, `f3a7113f`, `fd5075ec`, `340e9f10`, and
  the rest of #3045) are not in this brief and not taken.

## 3. Tests present in the final tree

`crates/larp-gpu/src/mips.rs`, all device-free:

- `loaded_detile_tests` (10 tests + synthetic-record helper): budget refusal, budget
  reserve/give-back, landing told once, waiters wake on later landing, send failure returns
  the job, failed detile stops the wait / says no-upload read, no-upload publication leaves
  no reader gap, gone handle owes no publication, cap arithmetic (ceiling, low end, commit
  as lesser, one probe failed, both failed), live cap ceiling.
- `upload_image_tests` (1 test): upload footprints in level order, missing subresource
  error.
- `upload_row_tests` (1 test): packed rows keep slice order and exclude padding across
  aligned/unaligned offsets and pitches, with the AVX2 path checked when available.

Total: 12 new `#[test]` functions (plus the helper), matching the union of the upstream
commits' tests. No upstream test was dropped.

## 4. Audit notes

- **Snapshot budget**: `STAGED` reserves `bytes.len()` before deferral; a refused reserve is
  returned immediately; every job end returns its bytes (thread loop, send-failure fallback,
  record-not-stored refusal). `staged_cap` is recomputed per hand-out from both probes; cap
  zero stages nothing; a texture larger than the cap falls back whole. Upstream's final
  arithmetic is used (no floor, failed probes reserve nothing).
- **Fallback to the placing thread**: taken when `hosted` or bytes are missing, over budget,
  the thread never spawned (permanent), or the send finds the receiver gone (runs inline
  under `catch_unwind`; a panic calls `detile_failed`, returns staged bytes and lands the
  waiter).
- **Panic catching**: both the detile thread and the inline fallback wrap `run_detile` in
  `catch_unwind`; a panic lands the record's waiter (`landing = None`, `sent = true` if no
  `unsent`), so no reader waits forever. Publication is under the handles' lock and guarded
  by record liveness.
- No new lock-order pair was added beyond upstream: `publish_detiled` calls `queue` inside
  the `with_mips` closure, the same order the pre-existing hand-out path used.

## 5. Gates

Env per AGENTS.md (cc/cxx wrapper, `llvm-lib`, `lld-link`, xwin `LIB`,
`CARGO_BUILD_JOBS=1 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`). Logs and
exit codes were captured outside the repository; exit codes read directly from files.

| Command | Exit | Tail |
|---|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | `Finished dev profile ... in 3m 01s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | `Finished dev profile ... in 34.41s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare lib arm) | 0 | `Finished dev profile ... in 1.70s` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (extra, to compile the new tests) | 0 | `Finished dev profile ... in 1m 00s` |

No `^error` and no `^warning` lines in any of the four logs. The `larp-gpu --tests` check is
additional to the brief's three gates because `-p larp --tests` does not enable `cfg(test)`
for the dependency crate, so the new mips tests would otherwise be compile-unchecked.

Docs / no-game-data checks (run from the worktree after writing this page):

- `python3 -I tests/test_docs_*.py` — all 9 files OK (`cli_flags` 4, `design_rows` 4,
  `links` 7, `list_items` 3, `pr_template` 2, `repeated_lines` 2, `repo_paths` 3,
  `table_ids` 2, `table_rows` 2), exit 0 each.
- `python3 -I scripts/check_no_game_data.py` — exit 0 (no output).

## 6. Platform tests owed to the orchestrator (Wine)

- `larp-gpu` Wine gate: the 12 new device-free tests in `crates/larp-gpu/src/mips.rs`
  (`loaded_detile_tests`, `upload_image_tests`, `upload_row_tests`), plus the full crate to
  confirm no regression (master baseline 771 passed / 0 failed / 35 ignored).
- A/B run if the owner wants the numbers: no new switch; the periodic loaded line now
  prints `handed to the detile thread`, `on the placing thread`, `ms spent at landings`,
  `staged at the detile thread X MB of a Y MB cap`, and the existing `level images from
  upload memory` counter. Expect a floor-level picture check for the visible-but-empty
  window the commit message describes and no change to visible output.
- No hardware-specific assertion is claimed for AVX2 beyond the unit test's conditional
  path; the scalar gate is exercised by the same test on hosts without AVX2.

## 7. Open questions

- Optional `3cd5fb0c`/`edc05190` (removing the detile-sender mutex and synchronising wait
  tests) remains available later if the intermediate `f3a7113f` landing-identity work is
  ported; it is deliberately out of scope here.
- Our `host.rs` cgroup delta vs upstream's uncapped `available_physical_ram`: the cap's
  physical half is lower under a cgroup and the commit half is host-wide. The min is safe;
  if the owner wants the commit figure cgroup-aware too, that is a follow-up design item.
- The 16 MiB unsent-mip latency claim in `13d9b4f1` is upstream's native D3D12 measurement;
  not re-measured here (no launch).
