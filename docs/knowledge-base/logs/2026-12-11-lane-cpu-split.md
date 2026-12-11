# Lane cpu-split — whether the read path burns CPU or the workers are descheduled (2026-12-11)

Branch `lane/cpu-split`, worktree `worktrees/cpu-split`, from master `be281704`. Brief:
`run-dirs/fleet/queue-2026-12-11-phase-split.md` — **not in this checkout** (`run-dirs/` is untracked and
absent from the worktree), so the brief was taken from the slot's two records instead:
`docs/knowledge-base/logs/2026-12-11-lane-phase-split.md` (the line this one extends) and
`docs/knowledge-base/logs/2026-12-11-run-stutter-phases.md` (the run it answers). The question they leave
open: one read is 33.4 KB and 4.36 ms of timed work (`read` 2,649 µs of it) at 1,224 reads/s, the pool at
occupancy 1.0–1.24 in the bursts, and the same archive doing 15,079 reads/s at 66 µs a read under
O_DIRECT at ten threads — so 2.6 ms in `read` is ~40× the device, and either the read path burns CPU
(the buffered `File::seek_read` through Wine and its buffer handling) or the ten workers are descheduled
by the title on the same 16 cores. Wall time cannot separate them. CPU can.

Nothing was launched, no Windows test binary was run, no game data is in any commit
(`scripts/check_no_game_data.py` clean), `docs/knowledge-base/TODO.md` untouched, no merge, no push, no
history rewritten, `crates/larp-shader` untouched.

## What it does

Under `LARP_STORE_STATS`, a **third** INFO line a second, printed immediately under the phases' line and
from the same window:

```
dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 9.7 s of 10.0 worker-seconds (97% busy, 10 of 10 threads; user 73%, system 27%); process 3.2 s (320% of one core)
```

| figure | what it is |
|---|---|
| `workers 9.7 s` | the CPU the OS charged the pool's worker threads over the window: `GetThreadTimes` once a worker, user **and** kernel summed (the brief's figure), 100 ns `FILETIME` units |
| `of 10.0 worker-seconds` | the wall they could have used: the window times the threads whose figure could be taken (`measured`), because a thread burns at most one core |
| `97% busy` | the first over the second, capped at 100 |
| `10 of 10 threads` | how many of the pool's workers a figure was taken for. **`9 of 10` is a handle the pool could not take, not a slow worker**; `0 of 10` is the platform answering nothing |
| `user 73%, system 27%` | the split of what was charged, as shares of it (so it stays a split of the whole where the cap bites) |
| `process 3.2 s` | `GetProcessTimes` over the same window: **every** thread of the process, the title's included |
| `(320% of one core)` | the same against the window, so 1600% on this box is sixteen cores busy — the machine's own saturation |

**Why a sibling line and not a second sentence.** The phases' line is asserted whole by its own test and
is what the three earlier arms were read with; leaving it byte-identical keeps every earlier log line
comparable, which is the same reason the phases' line was made a sibling of the streaming line rather than
an addition to it. Both new figures come from the same tick, one `if` below the phases, and never print
without them.

**Why the process figure alone would not do.** Under this layer the title's threads and the pool's are one
process, so `process` is the pool **plus** the renderer; at the floor it is large whatever the pool is
doing. It is printed because it is one cheap call and because it says how many cores the run had — but the
discriminator is the workers' share, and that is why the handles are kept.

**Where the handles come from.** Each worker opens one on itself at the top of `work` (`stats::cpu::started`):
`OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId())`, pushed into a static list and
never closed. Not `JoinHandle::as_raw_handle`: the pool drops its `JoinHandle`s where it starts the
workers (`scheduler`'s `.filter(|i| spawn(..).is_ok()).count()`), so there is no handle to reach at the
tick without changing how the pool is started; opening from inside the thread costs one call a worker,
once, and leaves the pool's start untouched. `GetProcessTimes` needs no handle: the pseudo-handle from
`GetCurrentProcess()` always answers.

**Never per read, and why.** A thread's times move in steps of the system's clock tick (~15.6 ms), so a
call a read would buy a figure that hundreds of consecutive reads share; at 1,224 reads/s it would be
1,224 syscalls a second (~2.5–5 ms of syscall time, and a per-worker sample no finer than 15.6 ms) to
learn nothing. Eleven calls a second at the tick, outside the pool's lock, is the whole of it, and the
read path has **nothing** — not a clock, not a counter, not a branch.

**Aligned with the phases' window.** The sampler keeps its own `Instant` and takes it in the same tick
call as `Store::line`, so both windows are the same second to within microseconds; the first tick sets
both baselines and prints neither line (the store's existing rule).

## What it costs

| path | switch off (`LARP_STORE_STATS` unset, the release default) | switch on |
|---|---|---|
| each read | **nothing at all** — no new code on the read path | nothing |
| each worker, at its start | one `store_stats()` load (`OnceLock`), nothing opened | one `OpenThread`, one `Vec` push |
| once a second (present thread) | nothing: no sample is taken, so no syscall, no lock, no allocation (the tick's own early return is the one it had) | one clone of the handle list (≤64 `usize`), 11 syscalls (10 × `GetThreadTimes`, 1 × `GetProcessTimes`), a ≤64-entry `Vec<Option<Cpu>>` (~1.5 KB), one `Mutex`, and the line's `String` — about 2 KB a second and tens of microseconds |

At the floor: 11 calls a second against 1,224 reads — 0.9% of the read count, none of it on a worker.

## The reading rule for the next drive

One release run with `LARP_STORE_STATS=1` (and `LARP_STALL_S=1` for the stall side), same save and route,
read in the seconds at the floor where the streaming line shows the queue deep and the phases' occupancy
(`us in all` ÷ (window × workers)) is near 1. **Both figures, never either alone.**

1. **`N% busy` first**, against the phases' occupancy in the same second:
   - **≈ 100% busy, occupancy ≈ 1** → the workers were running while they were inside the phases: the
     read path burns real CPU at the rate the phases price. The arm is **fewer reads** (the store:
     `LARP_DSTORAGE_CACHE_GB`, `LARP_KEPT_MIPS_MB`) or a **cheaper read** — and `read` at 2,649 µs a read
     is where, so the buffered `seek_read` and its buffer handling (`dstorage.rs:1480-1500`) is the
     suspect, not the disk (O_DIRECT measures 66 µs).
   - **≪ 100% busy (say 20–40%) while occupancy ≈ 1** → the workers were runnable and often not running.
     The wall inside the phases was spent waiting for a core, the phases' microseconds are the title's
     preemption, and the lever is **priority or cores** (the pool runs at `THREAD_PRIORITY_BELOW_NORMAL`;
     the title's own thread count and affinity are the other half) — **not the read**. No read-path arm
     can move this.
   - **≪ 100% busy and occupancy low** → both: the pool was also waiting on something that is not the
     phases (the queue, staging, the lock). The streaming line's `waiting` and the staging refusals are
     the figures there.
2. **`user k%, system m%`** refines the arm only in the first case: a large **system** share is kernel
   time in the read path — the buffered read's copies through Wine's cache — so an unbuffered or larger
   read is the lever; a large **user** share is the layer's own code, so the decompression (`inflate`),
   the detile (`land`) and the store's copies are.
3. **`N of N threads`** is a check on the figure, not a finding: `9 of 10` means the wall was divided by
   nine, and `0 of N` with a nonzero process share means the platform reported no thread times (Wine's
   `GetThreadTimes` is the risk below) — then read the process figure alone and say the share is unknown
   rather than guessing one.
4. **`process … (P% of one core)`** says whether the machine was saturated: near the core count and the
   title is competing for every core the workers want, which is the same finding as (1)'s second arm from
   the process's side. A large process share with a small worker share is a title burning CPU while the
   pool is given little — the arms of (1)'s second case again.
5. The phase line still decides **where** the time went (`read`, `inflate`, `land`); this line decides
   **whether that time was work or waiting**. A `read`-dominated window with `97% busy` is the read
   path's own cost; the same window at `25% busy` is a scheduling finding, and `LARP_DSTORAGE_WORKERS`
   (10 vs 16 already flat) and the staging size (32 vs 128 MiB already flat) are both the wrong lever.

## Commits

| commit | what |
|---|---|
| `d59e80a5` | `test(hle/dstorage)`: the CPU line's formatter, its three states, its cap and its window — four tests, the measured RED |
| `7c097348` | the feature: `Cpu`/`CpuWindow`, `cpu_line`, `stats::cpu::{started, sample}` (Windows and host), `work`'s handle, `store_report`'s sample and print, the module docs, the switch's row in `docs/environment-variables.md` |
| this commit | this record |

## The intentional RED

| commit | measured with | result |
|---|---|---|
| `d59e80a5` | `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` (the xwin env of AGENTS.md, `CARGO_BUILD_JOBS=1 nice -n 19`) | `error[E0432]: unresolved imports `super::Cpu`, `super::CpuWindow`, `super::cpu_line`` — 1 error, `could not compile `larp-hle` (lib test) due to 1 previous error` |

## Tests

Four, in `stats.rs`'s `line_tests`, and each asserts:

| test | what it asserts |
|---|---|
| `the_cpu_line_charges_the_workers_against_the_wall_and_the_process_against_one_core` | the whole line, twice: ten workers charging 9.7 s in a second print `workers 9.7 s of 10.0 worker-seconds (97% busy, 10 of 10 threads; user 73%, system 27%); process 3.2 s (320% of one core)`, and 0.3 s over two seconds at four workers prints `of 8.0 worker-seconds (4% busy, … ) … (15% of one core)` — a swap of the workers' figure for the process's, of seconds for the share, or of one count for the other is a different string |
| `a_window_that_charged_nothing_prints_zeros_and_a_missing_thread_handle_says_so` | the idle window (zeros, `10 of 10 threads`, no `NaN`); the missing handle (`8.6 s of 9.0 worker-seconds (96% busy, 9 of 10 threads)` — the wall shrinks with the numerator, so the same 8.6 s cannot read 86% against ten); no handle at all (`0.0 s of 0.0 … (0 of 10 threads)` with the process figure still printed); and `process cpu not measured` where the process query fails |
| `no_cpu_figure_prints_above_the_wall_it_was_measured_against` | 12 s of worker CPU over one second of ten threads prints `10.0 s of 10.0 worker-seconds (100% busy…)` and 20 s of process CPU over a second of sixteen cores prints `16.0 s (1600% of one core)`; a window of no length prints zeros rather than a `NaN` |
| `a_threads_window_is_the_difference_of_its_counters_and_never_a_negative` | `Cpu::since` is each counter's own difference, a counter that went backwards charges nothing, and `total()` is user and system together |

Run on the host, 21 passed (the module's 17 existing tests and these four), against a copy of `stats.rs`
cut out verbatim (module docs stripped) in a wrapper supplying the two things its parent supplies in the
crate (`StagingFrom`, a `Request`), compiled with `rustc --edition 2024 --test` — the harness is at
`~/.hermes/cache/scratch/cpu-split-harness/` and is not in the tree. It proves the formatter and the
window arithmetic, **not** the wiring in `work`/`store_report` and not the Win32 calls (the harness's
`#[cfg(not(windows))]` stub answers `None`).

Eight mutations of that copy, each killed: the total not capped at the wall (1 test), the busy share
divided by the pool rather than the measured threads (1), the user and system shares swapped (3),
`since` non-saturating (1), the split printed for a window with no wall (1), the process not capped at
the cores (1), `total()` counting user alone (4), the measured count printed as the pool's (1).

## Gates measured (Windows target, `CARGO_BUILD_JOBS=1 nice -n 19`, the xwin env of AGENTS.md, at `7c097348`)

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
| `python3 scripts/tests/test_larp_run.py` | 66 tests, OK |

## What could not be verified here

- **The line has never printed.** No launch and no Windows test binary (both the orchestrator's); what it
  prints in a running process is the Wine gate's and the drive's.
- **Wine's thread and process times are unmeasured.** If `GetThreadTimes` answers zero or fails, the line
  reads `0 of 10 threads` (or a `0.0 s` workers' figure against a real occupancy) and the process figure
  is what is left. A `0% busy` window at occupancy 1.0 is that, not an idle pool — the two are told apart
  by the count and by the process share, and the drive should say which it saw.
- **The wiring is compiled, not driven**: `stats::cpu::started` in `work`, `stats::cpu::sample` and
  `stats::cpu_line` in `store_report`. No host test can drive a `Lanes` job or a Win32 tick; the harness
  stops at the pure code.
- **The printing condition is one `if` in `store_report`** (the CPU line prints when the phases' line
  does), formatter-tested only through the line it prints.
- **The cost figures are computed, not measured**: 11 syscalls and ~2 KB a second on, nothing off. Nobody
  has timed a release tick with the switch on.
- **The cap's exact case is a clock-tick artefact** (±15.6 ms a thread), not something the harness can
  provoke with real calls; it is proven on the formatter.

## Next gate

1. Orchestrator: the RED above, `cargo test -p larp-hle` on the Windows target (the four new tests run
   there), then one release drive with `LARP_STORE_STATS=1 LARP_STALL_S=1`.
2. Read it by § "The reading rule": the floor's `N% busy` against the phases' occupancy decides whether the
   read path or the scheduler is the wall; `user/system` picks the read path's side if it is; `process`
   says whether the machine was saturated either way.
3. `LARP_DSTORAGE_WORKERS=16` and `LARP_KEPT_MIPS_MB=1024` stay queued as the arms *after* that reading, and
   a priority arm (`THREAD_PRIORITY_NORMAL` for the pool, or the title's affinity) is the new one this line
   makes decidable.
