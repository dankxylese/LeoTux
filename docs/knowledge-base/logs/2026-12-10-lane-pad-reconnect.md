# Lane pad-reconnect — 2026-12-10 — one failed read must not drop the pad

Branch `lane/pad-reconnect-retry`, worktree `worktrees/pad-reconnect-retry`, from master `b88388cc`.
The brief's `worktrees/pad-reconnect` and `lane/pad-reconnect` already existed and a second agent
session was editing the same file in that worktree mid-lane, so the two commits are here on their own
branch and cherry-pick unchanged onto it (`git cherry-pick aa91b224 ef8b661d`). Full walk-through:
`run-dirs/fleet/pad-reconnect-findings.md`.

| commit | what |
|---|---|
| `aa91b224` | test-first: the failed-read policy as a pure block above `mod host` — `READ_ATTEMPTS`, `READ_BACKOFF`/`READ_BACKOFF_CAP`, `ReadFault`, `read_timed_out`, `read_fault`, `AfterRead`, `Failures` — every seam declared and `unimplemented!()`. Five tests. Predicted RED: `not implemented: Failures::failed` (2), `not implemented: read_fault` (2), `not implemented: read_timed_out` (1). |
| `ef8b661d` | the policy filled in and the reader wired to it at its three exits (`ReadFile` did not start; the wait ended with something other than a timeout; a completed read with nothing in it). `why="exiting"` untouched. |
| `39a6696a` | this log. |
| `8b7cd3fc` | test-first, on the verifier's findings: only 258 is a quiet read (1460 and 996 cannot come from this wait), and `read_fault(0)` — the code a 0-byte completion passes — is pinned `Transient`, which kills the mutation that restores master's instant drop. Predicted RED: `a_quiet_pad_is_not_a_failed_read` panics at `!read_timed_out(996)`; measured on the host, `error 996`, exit 101. |
| `44ef2a44` | the fix for those two: `read_timed_out` is `error == 258`, so a code it does not know is retried and the read re-issued rather than re-polling a dead `OVERLAPPED`; the backoff's cap is expressed once (saturating, so a future `READ_ATTEMPTS` bump cannot overflow a shift); the first failure of a run is logged at INFO, the rest at DEBUG. |

## What it fixes

The reader is `mod host` inside `crates/larp-hle/src/modules/gameinput/playstation.rs` (the brief's
`playstation/host.rs` does not exist). On master, one failed read at `:1782-1788` (or `:1800-1806`, or
an empty completion at `:1794-1795`) broke the loop with `why="read failed"`; `read` then logged,
released the triggers, called `on_pad_disconnected` (`:1898`) and closed the handle, so the pad kept
neither state nor slot until `scan` (`:1549`, every 2 s) reopened the path.

The 2026-12-10 session lost a USB DualShock 4 three times in a minute that way — 20:22:24, 20:22:52,
20:23:13 — and reopened the same device path 1.1 s, 5.3 s and 3.3 s later. The device was still
there: the drop was not a removal, and it was not cosmetic either (no input for the gap, a new
connection id for the pad's slot). So the layer's removal handling was already doing its job; the
reader was giving up too early.

## The policy

- 6 failed reads in a row; waits 50, 100, 200, 400, 400 ms (1150 ms a run); a report resets the run.
- `ERROR_INVALID_HANDLE` (6), `ERROR_DEVICE_NOT_CONNECTED` (1167), `ERROR_DEVICE_REMOVED` (1617) leave
  at once — `ReadFault::Gone`; every other code retries.
- `WAIT_TIMEOUT` (258) alone is a quiet pad, not a failure (the `QUIET_MS` probe already answers that
  case). `ERROR_TIMEOUT` (1460) and `ERROR_IO_INCOMPLETE` (996) are deliberately not: 996 needs a
  zero-millisecond wait or bit 1 of the handle and 1460 is `STATUS_TIMEOUT`, not an IRP status, so
  neither can come from this wait — read as timeouts they would re-poll the same `OVERLAPPED` instead
  of issuing the read, a loop that delivers nothing and cannot drop the pad.
- the first failure of a run at INFO (a run that recovers is the hiccup a recorded run should show),
  the rest at DEBUG per retry (`attempt`, `of`, `error`); one WARN on a run's last drop (`attempts`,
  `error`, `pad`, `bluetooth`), and no WARN when the first read already saw the device go.
- shutdown stays prompt: `pause` sleeps in 25 ms slices and stops on `RELEASING`.

## Tests

Five in `playstation::tests`: `a_run_of_failed_reads_is_retried_with_a_growing_wait_and_then_given_up`,
`a_report_clears_the_run_of_failed_reads`,
`a_removed_device_leaves_the_pad_on_the_read_that_saw_it_go`,
`a_read_error_that_is_not_a_removal_is_retried`, `a_quiet_pad_is_not_a_failed_read`. They kill: give up
on the first failure, no reset on a report, every code transient, every code gone, 0 in the `Gone` arm
(the verifier's M14), 1460/996 read as timeouts, a fixed wait, no cap, a budget off by one, a timeout
counted as a fault.

Measured without a Windows test binary: the policy block was extracted verbatim into a host harness
(`rustc`, Linux) with the same assertions and run — 50/100/200/400/400, `GiveUp` at 6, 1150 ms, the
gone and transient classes, the quiet-pad code, all as asserted; and three mutants of the block are
killed (`0` in the `Gone` arm, `258 | 1460 | 996` as the timeout set, no cap). The crate's own run of
these tests on `x86_64-pc-windows-msvc` is the orchestrator's.

Only a pad can settle whether the 2026-12-10 fault is one of the `Transient` codes (if it is in fact
`ERROR_DEVICE_NOT_CONNECTED`, the new code leaves at once, as master did — a real removal) and what
the DEBUG/WARN lines look like live. The reader's wiring at the three sites is a review fact.

## Gate

`cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` clean at `44ef2a44`, and clean with
`--features diagnostics`; `--tests` clean. Nothing run under Wine, no game launched.
