# Lane s3-counters — the read rate, and run12's two numbers back

2026-12-10 · branch `lane/s3-counters` · worktree `worktrees/s3-counters` · base master `032f0e15`.
Built from `run-dirs/fleet/2026-12-10-s3-streaming-dig.md` §5; the lane's own record of measurement is
`run-dirs/fleet/s3-counters-findings.md`.

## What it does

1. **Restores comparability with run12.** `Phase::Land` (`PHASES` 5 → 6), the `stats::timed(Phase::Land, …)`
   around `larp_gpu::mips::landed`, the `land {:.2}` column on each served class, `stats::oldest(queued)` in
   `Lanes::start` and `oldest unstarted {:.1} ms` on the waits line — all re-ported verbatim from `7423d728`,
   on the diagnostics report lines they were on, no new path. The waits line is now byte-identical in shape to
   `run12.log`'s.
2. **Adds the measurement the dig asks for.** `READ_BYTES` (`AtomicU64`, `stats.rs`), one increment in
   `read_into` (`dstorage.rs`), and `WORKERS` (the pool's started count, set where the pool starts) print on the
   per-phase line as `source read {:.0} MB at {:.0} MB/s per worker of {N}; read_into only, store hits
   excluded`. The arithmetic (`read_rate`) and the line text (`phase_line`) are pure functions with three tests:
   no elapsed time / no bytes / no workers read 0.0 and never NaN or inf; one worker vs N at the same bytes and
   time; and the exact line, asserted whole, so a swap of bytes↔rate or rate↔pool is a different string.
3. **Documents which worker count is in effect.** `LARP_DSTORAGE_WORKERS`'s row in
   `docs/environment-variables.md` now says the launcher exports `nproc*2/3` (4..16), so a launcher run on this
   16-thread box uses **10** — the count every recorded run had — and the code's RAM tier (12) is only what a
   start outside the launcher gets. No switch was added and none changed.

## What the counter counts (and what it does not)

`READ_BYTES` counts `out.len()` once per `read_into` call — the **source** bytes a read was asked to fill, file
or memory source, counted as the read starts (a read that fails part-way counts its whole source; the requests
line's `failed` says whether any did). It excludes the store's hits (they never enter `read_into`), destination
writes and `land`'s detile and copies. It is **not** `bytes staged + bytes refused`: `staged` is a concurrent
occupancy gauge, not an interval accumulation, and refusals are a count of starts. In run12's 32 windows the
requests line read `file sources N, memory 0` every time, so on this title every counted byte is a file read.

## Commits

- `ef41a127` test: the three `stats::line_tests` tests alone (RED measured: unresolved `phase_line`, `read_rate`).
- `55a5676b` the change: `stats.rs` + `dstorage.rs`.
- this commit: the switch row above and this log.

## Gates measured (Windows target, `CARGO_BUILD_JOBS=2 nice -n 19`, xwin env as AGENTS.md gives it)

| Check | Result |
|---|---|
| `cargo check --locked -p larp-hle` | clean, no warnings |
| `cargo check --locked -p larp-hle` with its test targets | clean |
| the same with `--features diagnostics` | clean (this is the build that compiles the report code) |
| the same with `--features diagnostics` and its test targets | clean |
| `cargo check --locked -p larp-gpu` | clean (untouched; checked because the brief names it) |

No Windows test binary was run (AGENTS.md: that is the orchestrator's). The three functions and the three tests
were run on the host with `rustc` against copies of the same code (4 passed) before the test commit, so the
committed expectations are the strings the implementation prints.

One gate on this base fails already and is not this lane's: `tests/test_docs_cli_flags.py` wants
`docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92`'s cargo flag to appear in a source file. The other
`tests/test_docs_*.py` and `tests/test_check_no_game_data.py` pass.

## The run this lane hands over (not made: only the orchestrator launches)

Two arms, same save and prologue spot as run12, diagnostics build, same store: `LARP_DSTORAGE_WORKERS=10`
(control — the launcher's own value) then `LARP_DSTORAGE_WORKERS=24`. Read `source read X MB at Y MB/s per
worker of N` in the windows with `workers busy` ≥ 7. **Decision rule:** `Y` flat as `N` doubles ⇒ a per-call
cost in the read path (pool buffers, coalesce reads); `Y` halving as `N` doubles (`Y×N` unchanged) ⇒ the disk
(make reads bigger, not more). Full conditions and the mixed-reading caveat: findings §4.

## Next gate

Orchestrator measures the intentional RED on the first commit, runs `cargo test -p larp-hle` (Windows target,
its own), then launches the two arms; the answer to H8 is the per-worker rate in arm A vs arm B.
