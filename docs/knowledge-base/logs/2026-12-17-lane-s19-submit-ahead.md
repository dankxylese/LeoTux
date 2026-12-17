# Lane s19 — `LARP_SUBMIT_AHEAD`, title queue calls on a layer thread

Worktree `worktrees/s19-submit-ahead`, branch `lane/s19-submit-ahead`, cut at master `107f1a2d`.
Register row S19 (`docs/knowledge-base/work-register-2026-12-13.md`): `LARP_SUBMIT_AHEAD` from
upstream c0014e1 (vodka v0.6.0 Wave 5, LarpCity #5706), `submitahead.rs` plus its wiring; our
card split was ~13 ms of a 28.3 ms frame, the target number this aims at.

Nothing launched, no Windows test binary built or run, no Wine, no game data. Only `cargo check`.
`TODO.md`, the work register, the run tracker and `performance.jsonl` untouched. Nothing merged,
pushed or rewritten; the main checkout was not touched.

## 1. Commits

| # | commit | what | files / lines (`git show --stat`) |
|---|---|---|---|
| 1 | `3818ec13` | `test(larp-gpu)`: the call line's FIFO order, full-line backpressure and drain wait (RED) | `lib.rs` +1, `submitahead.rs` +55 — 2 files, 56 insertions |
| 2 | `a865e8ad` | `feat(larp-gpu)`: the module and its wiring behind `LARP_SUBMIT_AHEAD`, manifest entry, env doc | `fence.rs` +1, `host.rs` +1, `manifest.rs` +5/−3, `queue.rs` +100/−1, `submitahead.rs` +323, `docs/environment-variables.md` +1 — 6 files, 431 insertions, 4 deletions |
| 3 | `69f6cce6` | `docs(knowledge-base)`: this lane record | this file (+137) |
| 4 | `2d246302` | `test(larp-gpu)`: pin the drain telemetry slots and an idle drain | `submitahead.rs` +17/−1 — 1 file, 17 insertions, 1 deletion |
| 5 | this commit | `docs(knowledge-base)`: the record's docs-gate fix — reword the git flag, the real 11-script results, the verifier's notes | this file |

Totals over the lane before this commit (`git diff --stat 107f1a2d..HEAD`): 7 files, +504 / −5.
The feature commit's counts, read from `git show --stat a865e8ad` (its additions and deletions per
file):
`fence.rs` +1, `host.rs` +1, `manifest.rs` +5/−3, `queue.rs` +100/−1, `submitahead.rs` +323,
`docs/environment-variables.md` +1 — 6 files, 431 insertions(+), 4 deletions(−).

## 2. Test first — the RED

`3818ec13` adds only the test module (`submitahead.rs`, 55 lines) and `mod submitahead;` in
`lib.rs`. Predicted RED: the module's items do not exist yet, so its tests fail to compile with
E0432 unresolved imports.

Measured (after the cold dependency build):

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0432]: unresolved imports `super::Drain`, `super::Work`, `super::opted_value`,
              `super::push`, `super::wait_all`
    --> crates/larp-gpu/src/submitahead.rs:3:17
error: could not compile `larp-gpu` (lib test) due to 1 previous error
exit 101
```

Note on tooling: the brief's `-p larp --tests` arm compiles `larp-gpu` as a dependency, **not**
with `cfg(test)`, so it does not compile `larp-gpu`'s own unit tests. I ran
`-p larp-gpu --tests` for the RED and for the test-module shape; the brief's two `-p larp --tests`
arms were then run green as required.

Tests in the module (all pure Rust; no Wine/device): `opt_in_parsing_accepts_expected_values`,
`calls_run_in_order_and_a_drain_waits_for_them` (200 calls with sleeps, past `MOST_QUEUED = 64`,
FIFO asserted), both ported verbatim from upstream; then
`a_drain_waits_for_a_slow_call_enqueued_before_it` (a 40 ms call; the drain must not return before
it finishes — a lower-bound assert, not a timing race), and from the follow-up test commit
`2d246302`, `drain_slots_fit_below_late_and_an_idle_drain_returns` (`DRAINS = 11`,
`LATE = DRAINS + 10`, `N = LATE + 1`, the five `Drain` variants' slots below `LATE`, and an idle
`drain` returning without blocking). `Work::Call` stands in for submissions and queue calls, so the
line/drain state machine is what these exercise; the 200-call test runs past the 64-deep line, so
it exercises the wait-for-room path (without asserting the `FULL` counter). The real
detach/`execute_late` path needs the device and is owed to the Wine gate.

## 3. Why a hand port, and the drift recorded

A clean cherry-pick is not possible: `git show c0014e1 -- crates/larp-gpu/src/{queue,fence,host,lib}.rs`
does not apply to this tree's `queue.rs` (the hunks' context, and several functions' shape, differ).
Upstream's own commit is also written against vodka's queue. Ported by hand, with the same
behavior and the same provenance (`Port of LarpCity PR #5706 (GPL-3.0-or-later), via upstream
c0014e1`), and these drifts:

- `Held` is stored as `Vec<Held>` (not `VecDeque`), and this tree holds it with the
  holder-tracking `holding(queue)` so the stall report still names the holder and hold time;
  `Ahead::run` uses `held.push(..)` and `held.extend(..)` accordingly.
- The waiting list is `WAITING` with `mark_waiting(this)` and no `WAITING_LEN` mirror (vodka's
  `Ahead::run` updated `WAITING_LEN`; this tree's `release_held` reads `WAITING` under its lock).
- This tree has `perf_flags::opt_release_held`, `host::late_signal`, `Releaser` pass accounting and
  `submitzones`/`framewaits` wrappers; the new signal/wait wrapper calls `signal_now`/`wait_now`
  after the same zones and `framewaits` bookkeeping, so deferred calls do not double-count.
- **`Drain::Suspend` added.** Upstream's `submitahead.rs` doc says its tree has no queue suspend
  method; this tree does (`queue.rs`'s `suspend`, 0xb8), and upstream's comment says upstream
  drains there. `suspend` now drains (`Drain::Suspend`) before `settle_for_suspend()`. The enum has
  five variants, so the telemetry slots per `Drain` grew from 8 to 10 (`LATE = DRAINS + 10`) and
  the summary line prints the suspend wait beside the others.
- Worker priority uses `windows_sys::Win32::System::Threading` (this crate's `windows-sys`
  already has the feature), guarded by `#[cfg(windows)]`.
- `host.rs` passes `line_frames` (not vodka's `frames`) to `submitahead::line`, beside
  `reflex::line()`.
- `LARP_SUBMIT_AHEAD` added to `RUNTIME_ONLY` in `pipeline/manifest.rs` (under the host-runtime
  knobs comment): a switch the crate reads, and an A/B arm must not invalidate the warm manifest.
  The manifest's `runtime_knobs_never_name_a_description_input` / `every_switch_our_launchers_export_is_classified`
  tests were compiled (not run here — Windows target); the name is upper case, not in
  `DESCRIPTION_INPUTS`, and neither launcher exports it.
- Docs: a row for the switch in `docs/environment-variables.md`, beside `LARP_GPU_TIMING`.

Wiring points (queue.rs): `submit_cut` early branch (`Ahead::take`, `dlssfg::submitted`,
`push_lists`), `Ahead` + `Ahead::run`, `release` last-reference closure, null-queue `execute`,
`signal`/`wait` deferral when `submitahead::busy()`, `present` drain, `suspend` drain; `fence.rs`
`set_event_on_completion` null-event drain before `settle_for_fence`; `host.rs` frame-line
telemetry; `lib.rs` module declaration.

## 4. Gates

All run from the worktree root, from the brief's environment block, after the tree was committed as
`a865e8ad` unless stated; the `systemctl --user list-units 'leotux*' --state=active --no-legend`
check was empty before every cargo command.

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (RED commit, 3818ec13) | exit 0 (it compiles `larp-gpu` as a dep, not its tests — that is why the next row exists) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (RED commit) | **exit 101**, E0432 unresolved imports (quoted above) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (feature commit) | exit 0, 46.1 s, no warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (feature commit) | exit 0, 37.0 s, no warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, 1 m 13 s, no warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (after `2d246302`) | exit 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (after `2d246302`) | exit 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` (after `2d246302`) | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| the eleven `tests/test_*.py` scripts, each run alone, in order — the real per-file results below | all 11 exit 0 (after this docs fix) |
| `tests/test_docs_cli_flags.py` at `69f6cce6` (before this docs fix) | **FAILED (failures=1)**: line 21's backticked git flag was read as an unknown CLI flag; fixed in this docs-fix commit |

The per-file docs-test results (each script run alone with `python3 -I`, at this record's commit;
the earlier record claimed counts for six scripts and "all passed" — that was false, one of the
eleven was failing at `69f6cce6`, and this is the full run):

| script | result |
|---|---|
| `tests/test_check_no_game_data.py` | Ran 8 tests in 2.977s — OK, exit 0 |
| `tests/test_docs_cli_flags.py` | Ran 4 tests in 2.321s — FAILED (failures=1) before this commit (line 21, unknown flag); after the fix (table below): Ran 4 tests — OK, exit 0 |
| `tests/test_docs_design_rows.py` | Ran 4 tests in 0.001s — OK, exit 0 |
| `tests/test_docs_links.py` | Ran 7 tests in 0.083s — OK, exit 0 |
| `tests/test_docs_list_items.py` | Ran 3 tests in 0.026s — OK, exit 0 |
| `tests/test_docs_pr_template.py` | Ran 2 tests in 0.000s — OK, exit 0 |
| `tests/test_docs_repeated_lines.py` | Ran 2 tests in 0.017s — OK, exit 0 |
| `tests/test_docs_repo_paths.py` | Ran 3 tests in 0.023s — OK, exit 0 |
| `tests/test_docs_table_ids.py` | Ran 2 tests in 0.018s — OK, exit 0 |
| `tests/test_docs_table_rows.py` | Ran 2 tests in 0.019s — OK, exit 0 |
| `tests/test_run_log.py` | Ran 11 tests in 4.727s — OK, exit 0 |

The same eleven scripts re-run on this docs-fix tree, each alone (`script — exit code — tests — status`):
`test_check_no_game_data.py` — 0 — Ran 8 tests — OK;
`test_docs_cli_flags.py` — 0 — Ran 4 tests — OK;
`test_docs_design_rows.py` — 0 — Ran 4 tests — OK;
`test_docs_links.py` — 0 — Ran 7 tests — OK;
`test_docs_list_items.py` — 0 — Ran 3 tests — OK;
`test_docs_pr_template.py` — 0 — Ran 2 tests — OK;
`test_docs_repeated_lines.py` — 0 — Ran 2 tests — OK;
`test_docs_repo_paths.py` — 0 — Ran 3 tests — OK;
`test_docs_table_ids.py` — 0 — Ran 2 tests — OK;
`test_docs_table_rows.py` — 0 — Ran 2 tests — OK;
`test_run_log.py` — 0 — Ran 11 tests — OK.
`python3 -I scripts/check_no_game_data.py` — exit 0.

The cold `-p larp --tests` build for the tree took 4 m 55 s (target dir was empty at lane start).

## 5. Not verified here — owed to the Wine gate

- **Running** the `larp-gpu` unit tests (the four `submitahead` tests and the manifest guard
  tests): they live in a `x86_64-pc-windows-msvc` crate, so they compile only and cannot run on
  Linux; the Wine gate is the orchestrator's. The RED above is a compile RED (the module did not
  exist), as the brief allows; no test was observed passing at runtime yet. The new `LATE`/idle
  drain test is likewise compiled only.
- The real-device path: `Ahead::take`/`Ahead::run` with real title command lists, `execute_late`
  from the worker thread, the fence/drain ordering under `PresentX`, and the `busy()` deferral of
  queue `Signal`/`Wait` — all need the host device. The `FULL` counter and the line's contents are
  exercised by the 200-call test but not asserted.
- `LARP_SUBMIT_AHEAD=1` A/B timing (the ~13 ms card split this targets) needs a run; the switch is
  off by default and the log line (`submit ahead (LARP_SUBMIT_AHEAD=1): …` at start, and the
  per-interval summary beside the frame line) is how the arm proves it took.

## 6. For the fresh-context verifier

- Check `Ahead::run`'s ordering: `head` goes to `execute_late` only when `held` is empty at run
  time, else into `held` ahead of the `tail` parts, then `mark_waiting` and `release_held`.
- Check every drain point: `present`, `fence.rs` null-event `set_event_on_completion`, final
  `release`, null-queue `execute`, and `suspend` (the one this tree has that upstream's doc says
  vodka did not).
- Check `signal`/`wait` wrappers only defer for a non-null queue and `busy()`, and that the
  deferred closure retains the fence (`FenceRef`) and runs the same `signal_now`/`wait_now` body
  without double-counting zones/framewaits.
- Check `Drain` telemetry indexing: `DRAINS = 11`, 5 variants × 2 slots, `LATE = DRAINS + 10`,
  `N = LATE + 1` (pinned by `drain_slots_fit_below_late_and_an_idle_drain_returns`), and the
  format string's 21 positional args plus the named `frames`.
- Check `manifest.rs`: `LARP_SUBMIT_AHEAD` in `RUNTIME_ONLY`; the guard tests were compiled, not
  run.
