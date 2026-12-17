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
| 3 | this commit | `docs(knowledge-base)`: this lane record | this file |

Totals over the lane (`git diff --stat 107f1a2d..HEAD` before this record): 7 files, +487 / −4.
The feature commit's counts read from `git show --numstat a865e8ad`:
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
FIFO asserted), both ported verbatim from upstream, plus
`a_drain_waits_for_a_slow_call_enqueued_before_it` (a 40 ms call; the drain must not return before
it finishes — a lower-bound assert, not a timing race). `Work::Call` stands in for submissions and
queue calls, so the line/drain state machine is what these exercise; the real detach/`execute_late`
path needs the device and is owed to the Wine gate.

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
| `for t in tests/test_*.py; do python3 -I "$t"; done` | every test script OK (2, 2, 3, 2, 2, 11 tests — all passed) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

The cold `-p larp --tests` build for the tree took 4 m 55 s (target dir was empty at lane start).

## 5. Not verified here — owed to the Wine gate

- **Running** the `larp-gpu` unit tests (the three `submitahead` tests and the manifest guard
  tests): they live in a `x86_64-pc-windows-msvc` crate, so they compile only and cannot run on
  Linux; the Wine gate is the orchestrator's. The RED above is a compile RED (the module did not
  exist), as the brief allows; no test was observed passing at runtime yet.
- The real-device path: `Ahead::take`/`Ahead::run` with real title command lists, `execute_late`
  from the worker thread, the fence/drain ordering under `PresentX`, and the `busy()` deferral of
  queue `Signal`/`Wait` — all need the host device.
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
  `N = LATE + 1`, and the format string's 22 positional args.
- Check `manifest.rs`: `LARP_SUBMIT_AHEAD` in `RUNTIME_ONLY`; the guard tests were compiled, not
  run.
