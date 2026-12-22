# Lane s35-pieces-wait — larp-amd #1404 pieces room-wait fix (already in base; no code change)

Branch `lane/s35-pieces-wait`, worktree `worktrees/s35-pieces-wait`, cut at master `604aed13`
(master at the time of writing: `9e386105`, docs-only over `604aed13`). Brief:
run-dirs/fleet/s35/s35-pieces-wait-brief.md; findings: run-dirs/fleet/s35/s35-pieces-wait-findings.md.

Nothing was launched: no game run, no Wine, no Windows test binary, no `cargo build`. Only
`cargo check` (four arms, worktree-local target) and the docs/no-game-data scripts. `TODO.md`, the
work register, the tracker and `performance.jsonl` were not edited; nothing merged, pushed or
rewritten; `crates/larp-shader` and `shader_cache.rs` untouched.

## 1. Result and commits

**The pick is already in the base.** A merge-base ancestry check puts `a6e99156` in this worktree's
history and in master `9e386105`. `a6e99156`
`cherry-pick(pieces): keep makings-in-progress bytes across a drain and wake waiters on give-back
(larp-amd #1404 / LarpCity PR 6855)` landed 2026-12-18 05:30 UTC in lane `s31-pieces-alloc` (merge
`247ee32c` into `integ/s31-wave1`), on top of the vodka #3009 PENDING split `50f06360`, which already
carried the fix; its record is `docs/knowledge-base/logs/2026-12-18-lane-s31-pieces-alloc.md` (§ Pick 4
— larp-amd PR #1404). The s35 brief was derived from the 2026-12-18 scout row before that merge, and
the `9e386105` TODO row still names this lane as in flight.

So there is no production change and no new test to make: all 9 hunks of PR #1404 (fetched from the
mirror 2026-12-22, 200 OK, 8,308 bytes, +118/−13) and its 3 test scenarios are already in
`crates/larp-gpu/src/pieces.rs`. Test-first does not apply — there is no red to make, the code and
tests shipped in `a6e99156`.

| sha | subject | files and counts |
|---|---|---|
| `a6e99156` (already in base) | `cherry-pick(pieces): keep makings-in-progress bytes across a drain and wake waiters on give-back (larp-amd #1404 / LarpCity PR 6855)` | `crates/larp-gpu/src/pieces.rs` — 1 file changed, 72 insertions(+) |
| this record's commit | `docs(knowledge-base): lane record — s35-pieces-wait (#1404 already in base)` | this file only |

The delta of this lane over `604aed13` is documentation only (this page).

## 2. PR #1404 accounting

| PR hunk | current `crates/larp-gpu/src/pieces.rs` |
|---|---|
| module doc: waits for a submission "to take them or a making to give its bytes back" | present at `pieces.rs:55-57` |
| `State.copies` / `State.bytes` docs; `DRAINED` doc | superseded by the #3009 split: no `State.copies` / `State.bytes`; `DRAINED` doc at `pieces.rs:313-314` ("Signalled when a submission or cancellation made room in PENDING") |
| `go_up`: `release_room(state(), len)` on the no-upload and stale-piece returns | `go_up` holds a `PreparingGuard` from `reserve` (`pieces.rs:799`); every early `return` (no upload `:804`, no state `:812`, stale piece `:813-814`) drops it; `PreparingGuard::drop` (`pieces.rs:899-906`) subtracts `preparing` and calls `DRAINED.notify_all()` after releasing the PENDING lock |
| `wait_for_room` docs and `release_room(mut g, len)` notifying `DRAINED` | `reserve` (`pieces.rs:908-929`): waits on `DRAINED` with the 1 s timeout, counts `WAITS` / `WAIT_TIMEOUTS`, then `preparing += len`; woken by a guard drop or `drain_into` |
| `take()` subtracts only the taken copies' bytes (was `s.bytes = 0`) | `drain_into` (`pieces.rs:955-974`): swaps out `p.copies`, takes `p.queued` only, swaps out `p.holds`, leaves `p.preparing` untouched, notifies `DRAINED` when `queued != 0`. `PreparingGuard::publish` (`pieces.rs:882-896`) moves `preparing → queued` only when the copy is appended |
| `mod room_tests` (3 tests) | present adapted in `mod upload_tests` (`pieces.rs:1836-1901`): `a_making_waiting_for_room_wakes_when_another_gives_its_bytes_back`, `giving_bytes_back_signals_the_waiters`, `take_keeps_the_bytes_of_makings_not_yet_queued`, on a local `Mutex<PendingUploads<u64, ()>>` (no global-state serialization); `cancellation_wakes_blocked_producer_on_oom_stale_piece_and_unwind` (`pieces.rs:1687`) covers the guard-drop paths |

Upstream larp `mirror/main` is now `3f9b8d5c` (2026-12-22) and its `pieces.rs` carries the same shape
(`release_room` at `:1003`, `take` at `:1022`, `take_keeps_uploads_still_being_prepared` at `:2179`,
`take_releases_only_queued_bytes_after_a_stale_upload` at `:2199`). Our `a6e99156` predates that and
our file has since moved to the #3009 `PendingUploads` / `PreparingGuard` form; nothing further to
take from upstream for this PR.

## 3. Gates (HEAD `604aed13`, worktree-local target, cold)

Environment per AGENTS.md: `CC_x86_64_pc_windows_msvc` / `CXX_x86_64_pc_windows_msvc` =
`scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc` = `llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`.
No `leotux*` unit active at launch.

| arm | command tail | rc | warnings | time |
|---|---|---|---|---|
| `larp-gpu`, tests | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 1m 59s |
| `larp-gpu`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 44s |
| `larp`, tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 2m 24s |
| `larp`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 39s |

Docs and no-game-data checks were run on the staged tree, and again on the committed tree: the docs
loop (`tests/test_docs_*.py`) all OK, `scripts/check_no_game_data.py` rc 0.

## 4. Not verified here / owed

- **Wine gate**: this lane ran no Windows test binary. The three tests live in `master` and the
  AGENTS.md gate totals for code `1067d0bf` (`larp-gpu` 1089 passed / 0 failed / 41 ignored) postdate
  `a6e99156`; per-test confirmation if wanted: `upload_tests::a_making_waiting_for_room_wakes_when_another_gives_its_bytes_back`,
  `upload_tests::giving_bytes_back_signals_the_waiters`, `upload_tests::take_keeps_the_bytes_of_makings_not_yet_queued`.
- **Run reading**: the brief's promised run arm (isolated 350–1,070 ms in-world frames and the
  `WAITS` / `WAIT_TIMEOUTS` counters) is still owed, but s34 already carries the fix:
  `s34-default-1`'s conditions name code commit `e0863984`, a descendant of `a6e99156`, and its
  360 / 1,069 ms frames were measured with it. The counters are printed at `tracing::debug!` in
  `pieces::report` under the diagnostics feature (`crates/larp-gpu/src/copystat.rs` calls it); the
  default run log has no such line, so reading them needs a diagnostics build with debug capture for
  the `pieces` target (or lifting the line).

## 5. Open question for the orchestrator

- The TODO / register rows (`9e386105`) list `lane/s35-pieces-wait` as in flight; this lane is a
  duplicate of `s31-pieces-alloc` Pick 4. Those documents are the orchestrator's to edit.
