# Lane s3-release — the streaming figures on one release line

Branch `lane/s3-release`, worktree `worktrees/s3-release`, from master `ac69dbf4`. Brief:
`run-dirs/fleet/queue-2026-12-11-stutter.md` §L4, on the evidence of
`run-dirs/fleet/2026-12-11-mips-preludes-dig.md` (the travel class: 15 fps until stable, submit stages
small, dstorage workers active). The figures are the ones `lane/s3-counters` computes for the
diagnostics report (`docs/knowledge-base/logs/2026-12-10-lane-s3-counters.md`). Nothing was launched,
no Windows test binary was run, no game data is in any commit (`scripts/check_no_game_data.py` clean).

## What it does

Under `LARP_STORE_STATS` a **release** build prints one INFO line a second, beside the frame line's own
per-second lines (after `crate::texsend::line`, in `host.rs`'s `frame_at`):

```
dstorage streaming (LARP_STORE_STATS), last 1.0 s: queue 3 waiting, 8 running; 8 of 10 workers busy now; source read 400 MB at 40 MB/s per worker (a read's file source, store hits excluded)
```

Three figures, each with its unit:

| figure | where it comes from | in the diagnostics report |
|---|---|---|
| `queue {waiting} waiting` | the pool's own `reads` queues, folded once at the print | `queue now {waiting} waiting` |
| `{running} running`, `{n} of {workers} workers busy` | `Store::running`, kept at each job's start and end; `{workers}` is the pool's started count | `queue now {running} running`, `workers busy on average {X}` |
| `source read {MB} MB at {R} MB/s per worker` | `Store::bytes` ÷ the print's interval ÷ the workers | `source read {MB} MB at {R} MB/s per worker of {N}` |

**The busy figure is a reading, not an average, and the line says so.** The diagnostics report's
average is worker-nanoseconds over the interval: it needs a clock in every read's start and end, and
this lane will not put one on the read path (the brief forbids it, and it is the one thing that would
make the switch expensive). What a second's reading can say, it says: `running` is the pool's count at
that instant and `{n} of {workers}` is that count against the pool, so a saturated pool reads its full
count and an idle one reads 0 — which is the answer the travel run asks for — and `waiting` beside it
says the same from the queue's side, which is the more stable of the two (a queue backs up and drains
over seconds; occupancy can be read between two bursts).

**The bytes are the reads' file sources, counted as each read finishes** — `request.source_size`, the
size `read_into` is asked to fill, counted whole so a read that failed part-way is counted. Two
populations are left out because they read no file: a request the store served (`Served::Stored`) and a
memory source (`MEMORY_SOURCE`). That is the same population `READ_BYTES` counts (run12's windows read
`file sources N, memory 0` every time), with one difference of timing: `READ_BYTES` counts a read as it
starts, this counts it as it finishes, because only at the finish is a store hit known. A read
straddling a line is charged to the line it ended in.

The line is silent for a second that read nothing **and** waits for nothing, and for the first print
(there is no interval behind it). A second whose queue is waiting prints even if nothing was read.

## What it costs

| path | switch off (`LARP_STORE_STATS` unset, the release default) | switch on |
|---|---|---|
| each read's start (`Lanes::start`) | one test of `Store::on` — a `bool` field of the pool's own struct, already in the lock the start takes | the same test, then `running += 1` |
| each read's end (`Lanes::finish`) | one test of the same field; the store-hit and memory-source tests are **inside** it and not worked out | the same test, `running -= 1`, and `bytes += source` for a read that read |
| once a second (present thread) | one call that returns on the same field | the pool's lock once, a fold over the queues (the `waiting` count), the line |

No clock, no atomic, no allocation and no new lock on the read path in either state: the fields live in
`Lanes` and are written under the mutex `Lanes::start` and `Lanes::finish` already hold. The present
thread's own per-second cost with the switch on is one uncontended lock acquisition; with it off, `Store`
returns before that (the report checks the switch first).

## The hook it prints from

`larp_gpu::on_every_report` fires with the **five-second** report and has a single slot, taken by
gameinput. So `larp-gpu` gains `on_second` (`host.rs`): a `Mutex<Vec<fn()>>` of per-second lines,
mirroring `on_report`'s shape, called where the per-second lines are printed. Nothing existing moves:
gameinput's line stays on `on_every_report`, the diagnostics report's lines stay on `on_report` and on
their five-second cadence, and with the switch off the new loop iterates an empty list.

## Commits

| commit | what |
|---|---|
| `4d35629c` | `test(hle/dstorage)`: the three tests alone (the measured RED) |
| `86fe4cfb` | the line, the accumulator, the hook: `stats.rs`, `dstorage.rs`, `host.rs`, `lib.rs`, the switch's row in `docs/environment-variables.md` |
| this commit | this record |

## The intentional RED

Measured on the test commit alone (`4d35629c`) (`cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc
--tests`): **1 error, E0432**, five unresolved names in the test module's `use`:

```
error[E0432]: unresolved imports `super::Clean`, `super::Store`, `super::set_on_for_test`,
`super::store_line`, `super::store_stats`
   --> crates/larp-hle/src/modules/dstorage/stats.rs:394:17
error: could not compile `larp-hle` (lib test) due to 1 previous error
```

## Tests

| test | what it asserts |
|---|---|
| `the_store_line_puts_the_queue_the_busy_workers_and_the_rate_in_their_places` | the whole line, twice: `store_line(1.0, 3, 8, 10, 400 MB)` and `store_line(5.0, 0, 1, 1, 400 MB)` — so waiting↔running, bytes↔rate and the pool↔the rate are each a different string, and the interval and the pool both divide the rate |
| `the_store_line_is_off_with_the_switch_off_and_on_with_it` | the switch, as `texsend`'s counts test does: off — a read taken and finished adds no bytes and no running, and no line comes of it; on — three starts, a read of 400 MB and a read that read nothing (a store hit or a memory source) give `3 waiting, 1 running`, `1 of 10 workers busy now`, `400 MB at 40 MB/s per worker`, and the line takes the interval's bytes |
| `a_second_that_read_nothing_and_waits_for_nothing_has_no_line` | an idle second is no finding; a queue with 4 waiting prints without a byte read |

The three new tests plus the module's three existing ones were run on the host (6 passed) against a
copy of the module's shared part — `Phase`, `Served`, `mb`, `read_rate`, `phase_line`, `store_line`,
`Store`, the switch and the tests themselves, cut out of `stats.rs` verbatim and wrapped in a module
whose parent supplies nothing. That harness is not in the tree: what it proves is the pure code and the
switch, not the wiring in `Lanes` (no `Lanes` without a scheduler, no scheduler without a Windows
target). The wiring's test is the orchestrator's Wine run.

Three mutations of the line and the accumulator are killed by the assertions above, each run in the
harness (2, 2 and 1 test failing): bytes and rate swapped in the formatter; the pool's count replaced
by the running count (`of {running}`); and `Store::finished` adding a read's bytes whether it read or
not (a store hit's or a memory source's source counted).

## Gates measured (Windows target, `CARGO_BUILD_JOBS=1 nice -n 19`, the xwin env of AGENTS.md)

| check | result |
|---|---|
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` | clean, no warnings |
| the same `--features diagnostics` | clean |
| the same `--tests` | clean |
| the same `--tests --features diagnostics` | clean |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` | clean |
| the same `--features diagnostics`, `--tests`, `--tests --features diagnostics` | clean |
| `python3 -I scripts/check_no_game_data.py` | clean |
| the nine `tests/test_docs_*.py` and `tests/test_check_no_game_data.py` | all pass |

## What could not be verified here

- The line has never been printed: no launch, no Windows test binary (both the orchestrator's). The
  switch's effect in a running process is the Wine gate's and the travel run's.
- The wiring (`Lanes::start` → `started`, `Lanes::finish` → `finished`, the registration in
  `scheduler()`'s `STARTED`) compiles in all eight shapes and is read by eye; no host test can drive a
  `Lanes` job, and the harness above stops at the pure code.
- `running` and `waiting` are one instant a second. A saturated pool reads its full count and an idle
  one 0; a pool busy 80% of the second can read either, and a single such reading says nothing. Two
  readings in a row, with the queue's depth, are what to read.
- The diagnostics report is unchanged **by reading the diff**: `phase_line` and its calls are
  untouched, and `size`/`bytes` keep their arithmetic; `WORKERS` moved out of the diagnostics module
  into the shared part (same value: `stats::workers(started)` was always called at pool start), which
  is the only edit the diagnostics path sees. No run has printed it since.

## The run this lane hands over (not made: only the orchestrator launches)

The travel that dropped to 15 fps, same save and route as the dig's run, **release** build at this
branch's HEAD with `LARP_STORE_STATS=1` (and `LARP_STALL_S=1` for the stall side).

Read, in the seconds that stay near 15 fps:

1. `queue {W} waiting, {R} running; {R} of {N} workers busy now` — the pool's saturation;
2. `source read {MB} MB at {R} MB/s per worker` — what each worker got, and (× `N`) the aggregate.

**Decision rule.** `R` at `N` with `W` above 0, second after second, is the layer's read path at its
limit: the title is asking for more than the pool serves, and the next arms are the pool's size
(`LARP_DSTORAGE_WORKERS`) and the read's shape (`LARP_DSTORAGE_STAGING_MB`, the store), not the title.
`R` well under `N` with `W` at 0 while the frame rate is still 15 is the title: it is not waiting on
storage, and the streaming explanation for the slowdown is wrong. A per-worker rate that stays flat as
`N` is raised is a per-call cost in the read path; one that halves with `N` doubled (`R×N` unchanged)
is the disk (`docs/knowledge-base/logs/2026-12-10-lane-s3-counters.md`, the s3-counters run).

The line's own reading of the interval is `last {seconds:.1} s`; the frame line above it is a
five-second line, so a 15 fps stretch is visible in it at a finer grain than in the frame line's mean.

## Next gate

Orchestrator measures the RED on `4d35629c` (1 error, E0432, the five names above), runs
`cargo test -p larp-hle` on the Windows target (its own), then the travel run with
`LARP_STORE_STATS=1`, and reads item 1 and 2 above.
