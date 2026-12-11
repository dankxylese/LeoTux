# Lane worker-priority — the pool at normal priority, and the switch that proves it (2026-12-11)

Branch `lane/worker-priority`, worktree `worktrees/worker-priority`, from master `2cc1e2bc`. The brief
is the slot's own note (no `run-dirs/` page in this checkout): the dstorage pool's workers are started
at `THREAD_PRIORITY_BELOW_NORMAL` (`crates/larp-hle/src/modules/dstorage.rs`, the comment above
`memory_cap` said so deliberately), a sibling project forked from the same base (`skuza-oss/vodka`,
Windows-only) changed that one line to `THREAD_PRIORITY_NORMAL` and its changelog records it as the fix
for "DirectStorage audio/streaming slowdown on busy CPUs (#185)", and our own four runs of today fit it.

Nothing was launched, no Windows test binary was run, no game data is in any commit
(`scripts/check_no_game_data.py` clean), `docs/knowledge-base/TODO.md` untouched, no merge, no push, no
history rewritten, `crates/larp-shader` untouched.

## The finding this answers

`logs/2026-12-11-run-stutter-cpu2.md` and `logs/2026-12-11-run-stutter-sda.md`: the pool's workers are
inside the read path's timed phases for **29–40 % of their wall** and the OS charges them **4 % of that
wall as CPU**, 26 % of thread samples in kernel `D` (uninterruptible I/O wait), on a box with ten idle
cores. That is not a read path burning CPU and not a disk at its limit — it is a pool that is runnable
and not running, or blocked on I/O the scheduler has not handed it.

Under Wine a Windows thread priority is not free of the disk. Wine turns it into a Linux **nice** value,
and nice is also the block layer's I/O scheduling weight (`io.weight` for BFQ, the per-task priority the
block layer sees): a pool one step below the title competes for the same NVMe with a normal-priority
title's own streaming threads and loses. The sibling project, forged from the same base, went the other
way for the CPU reason and found it fixed streaming; the two readings agree on the mechanism.

## What it does

- **`LARP_DSTORAGE_PRIORITY`** picks the arm:

  | value | arm | `SetThreadPriority` |
  |---|---|---|
  | `normal`, unset, empty, any word but `below` | `Normal` (**the default**) | `THREAD_PRIORITY_NORMAL` |
  | `below` (any case, trimmed) | `Below` (the old arm, for an A/B) | `THREAD_PRIORITY_BELOW_NORMAL` |

  Anything the switch does not know is the default, so a typo cannot move the pool on a run that meant
  to leave it alone. Parsed by a pure `worker_priority(Option<&str>) -> WorkerPriority`; formatted for
  the log by `WorkerPriority::word()` (`"below"` / `"normal"`), so the word on the line is the word that
  parsed, not a second literal.

- **Read once, at pool construction.** `applied_priority()` is a `OnceLock` filled in
  `scheduler()`'s `STARTED.call_once`, and the value is **copied into each worker's closure**; `work`
  takes it as a parameter. Nothing on a read's path reads the environment, a lock or an atomic for it:
  the read path's cost is unchanged (zero), and the switch costs one `std::env::var` and one
  `OnceLock` fill per process.

- **The pool's start line states the arm applied** — the existing line, extended, not a second line:

  ```
  dstorage pool start (once a run): staging 32.0 MiB from the console's default (the title set none); 10 workers from this machine's default; priority normal (LARP_DSTORAGE_PRIORITY)
  ```

  With `LARP_DSTORAGE_PRIORITY=below` the tail reads `priority below (LARP_DSTORAGE_PRIORITY)`. That is
  the only proof a release run leaves that the arm took: `SetThreadPriority` has no line of its own.

- **`set_own_priority(priority)`** is the wiring: one Win32 call per worker, at its start, where the
  hardcoded `THREAD_PRIORITY_BELOW_NORMAL` was (same place `stats::cpu::started` opens its handle).
  Its return is not read — a priority the OS refused is not something this layer acts on, and the line
  still says what was asked for.

## Commits

| commit | what |
|---|---|
| `d33f0d9b` | `test(hle/dstorage)`: the switch's grammar and round trip, the start line's priority — the measured RED |
| `beb603ac` | the feature: `WorkerPriority`, `worker_priority`, `applied_priority`, `set_own_priority`, `work`'s parameter, the start line's tail, `docs/environment-variables.md`'s row, `memory_cap`'s doc |
| this commit | this record |

## The intentional RED

| commit | measured with | result |
|---|---|---|
| `d33f0d9b` | `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` (the xwin env of AGENTS.md, `CARGO_BUILD_JOBS=4 nice -n 10`) | `error: could not compile `larp-hle` (lib test) due to 14 previous errors` — 2 × `E0432` (`unresolved imports `super::WorkerPriority`, `super::worker_priority``; `unresolved import `super::super::WorkerPriority``) and 12 × `E0061` (4 functions taken, 5 supplied at `start_line`; 6 taken, 7 at `start_line_for`). No test compiled or ran. |

## Tests

Five, all on pure functions; each asserts:

| test | where | what it asserts |
|---|---|---|
| `the_priority_switch_reads_below_and_everything_else_is_normal` | `dstorage.rs` `priority_tests` | `below` → `Below`; `BELOW` and `" below\n"` → `Below` (case and space are not the switch's); `normal`, `1`, and each of `None`, `""`, `"   "`, `"Normal"`, `"high"`, `"below1"` → `Normal`. The default is what a typo gets. |
| `each_priority_prints_the_word_it_parsed_from` | `dstorage.rs` `priority_tests` | `word()` is `below`/`normal`, round-trips the two accepted words, and an unset switch prints `normal` — the parse and the format cannot disagree about which arm is in force. |
| `the_start_line_names_the_priority_the_pool_applied` | `stats.rs` `line_tests` | the line carries `; priority normal (LARP_DSTORAGE_PRIORITY)` / `; priority below (LARP_DSTORAGE_PRIORITY)`, is **one** line, and the two arms differ by that word alone (`normal.replace("priority normal", "priority below") == below`) — the priority is a tail on the existing start, not a second line. |
| `the_start_line_names_the_staging_its_source_and_the_workers` (updated) | `stats.rs` `line_tests` | the three staging/worker states are still three distinct strings with the priority appended, byte for byte. |
| `the_start_line_is_printed_again_only_when_the_staging_changes` (updated) | `stats.rs` `line_tests` | the tick's rule is unchanged: start once, nothing when the description holds, the staging line (no priority restated) when it moves. |

**No test override and no serial slate, deliberately.** The brief's trap is a test that reads a
*switch-gated* line: it must force the switch and take `Clean::take()`. These tests never read the
switch — the priority is a **parameter** of `start_line`/`start_line_for`, and the parse tests call
`worker_priority` directly — so there is no global of theirs to clean or race, and `Clean` is still taken
only by the tests that read `store_stats`/the phase charges. `applied_priority`'s `OnceLock` (the one
global this change adds) is not read by any test: it is the wiring, and the record says below that the
wiring is not tested.

**Run, on the host, 5 passed** — against the real code cut out of `dstorage.rs`/`stats.rs` verbatim by
`~/.hermes/cache/scratch/worker-priority-harness/make.py` and compiled with
`rustc --edition 2024 --test` (the crate itself only builds for the Windows target; the harness is not in
the tree). It proves the grammar, the word and the line's format — **not** `applied_priority`, not
`set_own_priority`, not that `scheduler` hands the value over.

Five mutations of that copy, each killed: the default arm falling to `Below` (2 tests), `word()` swapped
(4), the priority tail dropped from the line and its argument (3), the word printed without the switch
that sets it (3), `below` compared case-sensitively and untrimmed (1).

## Gates measured (Windows target, the xwin env of AGENTS.md, `CARGO_BUILD_JOBS=4 nice -n 10`, at `beb603ac`)

| check | result |
|---|---|
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` | clean, exit 0, no warnings |
| the same `--features diagnostics` | clean, exit 0, no warnings |
| the same `--tests` | clean, exit 0, no warnings |
| the same `--tests --features diagnostics` | clean, exit 0, no warnings |
| `python3 -I scripts/check_no_game_data.py` | clean (exit 0) |
| the nine `tests/test_docs_*.py` and `tests/test_check_no_game_data.py` | all pass (exit 0 each) |

## What could not be verified here

- **The line has never printed, and no worker has ever been set.** No launch (the orchestrator's), and no
  Windows test binary run. What the log line and the OS do in a running pool is the Wine gate's and the
  drive's.
- **The wiring is compiled, not driven.** `applied_priority` in `scheduler` and `store_report`,
  `set_own_priority` in `work`, and `start_line_for`'s new argument are all exercised only by the type
  checker. No host test can start a pool or read what `SetThreadPriority` did — that is why the wiring
  is one call whose argument is the tested enum, and why the line states the arm.
- **The nice value Wine actually applies is unmeasured.** The claim this rests on (Wine maps a Windows
  priority to a Linux nice, and nice is an I/O weight) is from Wine's behaviour and the sibling
  project's result, not from a measurement of this box. The next drive should read the threads' `ni`.
- **The host harness is a copy.** The crate's own tests were not run on the host (it does not build for
  it); the harness is the pure functions cut out verbatim, so a divergence between copy and source is
  possible in principle (the extraction is mechanical, by markers, in `make.py`).
- **The cost figure is reasoned, not timed**: one `env::var` and one `OnceLock` fill per process, and
  the line grows by ~34 characters. No run has priced it.

## Next run's reading

One release drive, same save and route as today's four, `LARP_STORE_STATS=1` (and `LARP_STALL_S=1` if
the stall side is wanted), **start line first**:

1. **`… ; priority normal (LARP_DSTORAGE_PRIORITY)`** — if it says `below`, the arm did not take from the
   environment (the launcher's `env` line is the other half) and nothing else in the run is evidence.
2. **The threads' `ni`, out of band.** `ps -L -o tid,ni,comm -p <the game's pid> | grep dstorage` (or
   `top -H`), taken while the level streams: the `dstorage N` threads must show the **same nice as the
   title's own threads** (normal), where the old arm left them one step lower. Do this at the same time
   as (3) — the dump has no nice of its own, and a probe taken at a different moment is another run.
3. **The phases and CPU lines of the same seconds** (`logs/2026-12-11-lane-cpu-split.md`'s rule): `read`
   µs per read and the occupancy (`us in all` ÷ (window × workers)) against `N% busy` and
   `user k%, system m%`. The finding is confirmed if, at the floor, **`read` µs per read falls** and the
   `D`-state share falls with the workers now at the title's nice; the wall's phase sum falling while
   `% busy` stays low would instead mean the pool still is not being scheduled and the lever is cores or
   affinity, not priority. If nothing moves, this change is not the fix and the finding is disproved —
   say so rather than reading a lucky window.
4. **The A/B is the same run's other arm**: `LARP_DSTORAGE_PRIORITY=below` with everything else equal,
   and the start line as the proof of which arm ran. `LARP_DSTORAGE_WORKERS` (10 vs 16, already flat) and
   the staging size (32 vs 128 MiB, already flat) stay closed.
