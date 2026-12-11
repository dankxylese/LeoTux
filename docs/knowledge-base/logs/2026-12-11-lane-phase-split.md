# Lane phase-split — what one read costs, by phase, on a release line (2026-12-11)

Branch `lane/phase-split`, worktree `worktrees/phase-split`, from master `827ade58`. Brief:
`run-dirs/fleet/queue-2026-12-11-phase-split.md`, on the three arms
(`docs/knowledge-base/logs/2026-12-11-run-stutter-instr-1.md`, `-workers16.md`, `-staging128.md`): pool
width and read size both held flat at ~50 MB/s of source while every worker was busy, on a device
measured at 520 MB/s sequential. The slot also carries verifier finding **H**
(`run-dirs/fleet/2026-12-11-verifier-findings.md`, round 2): the pool's start line could assert the
wrong staging source. Sections I, J and K were not taken.

Nothing was launched, no Windows test binary was run, no game data is in any commit
(`scripts/check_no_game_data.py` clean), `docs/knowledge-base/TODO.md` untouched, no merge, no push,
`crates/larp-shader` untouched.

## What it does

Under `LARP_STORE_STATS` a release build now prints a second INFO line a second, immediately after the
streaming line and from the same window:

```
dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 500, source read 512 MB, 14300000 us in all (28600 us a read); by phase, us in all and us a read (reads entering): read 8100000, 16200 (480); inflate 3200000, 6400 (300); unpack 0, 0 (0); write 1900000, 3800 (480); store 600000, 1200 (120); land 500000, 1000 (470)
```

Nine figures, each with its unit:

| figure | what it is |
|---|---|
| `reads 500` | requests the pool ran to completion in the window; one refused before it ran (a page destination, an unsupported option) is not a read |
| `source read 512 MB` | the streaming line's own bytes — a read's **file** source, counted whole, store hits and memory sources excluded |
| `14300000 us in all` | the six phases' microseconds added: worker time inside the **timed spans** of `execute` and the landing, exclusive (a phase inside another takes its own stretch). It is not all of `execute`: the allocations (`vec![0; size]`), the store's `wanted`/`put` and the trace are outside every span |
| `28600 us a read` | the same divided by `reads`: what one read cost **inside the timed phases** |
| `read 8100000, 16200 (480)` | phase `read`: 8.1 s of worker time in the window, 16.2 ms of it per read, and 480 reads entered it |
| … five more | `inflate`, `unpack`, `write`, `store`, `land`, in `Phase`'s order |

The per-phase `us a read` divides by **the window's reads**, not by that phase's own count, so the six
add up to the headline figure and each is that phase's share of one read's cost; the count in
parentheses says how often the phase ran, so a phase that runs on a third of the reads can be read per
entry by dividing twice. The count is reads, not entries: one request enters `Store` twice (the lookup
that misses, then the keep), and it counts once (`080d14a8`), so a phase's count never exceeds `reads`.

**Why a sibling line and not a second sentence.** The streaming line's grammar is asserted whole by its
own test and is what the earlier arms were read with; leaving it byte-identical keeps every earlier log
line comparable. The phases are printed by `Store::line`, which returns both strings
(`stats::Lines`) from **one** window taken once: the bytes and the phases leave the store together (in
`Store::finished`, both land in the same call under the pool's lock), so a read's microseconds are
divided by the reads of the window they were spent in and never by another's. That is the counter trap
this lane was warned about, and the fix for it is structural rather than careful.

**When the phases' line is silent.** When no read entered a phase in the window (`reads == 0`). A window
whose reads all came from the store reads no bytes and waits for nothing, so the streaming line stays
silent under its own rule and the phases' line prints alone — which is the case the switch exists for
(the store's hits priced). The formatter is total: a zeroed window prints zeros, never a `NaN`.

**The clock is one module, in every build.** `stats::split` holds the thread-local boundary clock, the
per-read nanoseconds and the per-read entries; a release build's `timed` and the diagnostics build's use
the same three thread-locals, so a release run's phases and a diagnostics run's `time per request` line
are the same accounting in different units (µs here, ms there). `stats::report`'s lines are unchanged,
by reading the diff: `phase_line` and its call are untouched, `PHASES`/`SERVED`/`KINDS`/`SIZES`
unchanged, `PHASE_NS` charged from the same `spent` array. The one thing a diagnostics build gains is
the phases' sibling line when `LARP_STORE_STATS` is set — the switch's, not the build's.

## What it costs

| path | switch off (`LARP_STORE_STATS` unset, the release default) | switch on |
|---|---|---|
| each phase a read enters (`stats::timed`, 6 call sites in `execute`, 1 for `land`) | the call, and one relaxed load of a gate word (`split::on`) — no clock read, no lock, no thread-local, nothing allocated | 2 clock reads, 2 thread-local array updates (48 B each, `SPENT`), 1 entry count on the phase's first entry in that read (1 byte of bits, then 48 B) |
| each read's end (`stats::finished`) | one relaxed load of the same word, and a zeroed `Split` that the pool's store drops | 1 clock read (`boundary(None)`), the read's charges taken (two 48-B arrays), a 104-B `Split` handed to `Lanes::finish`; at the store, two saturating adds a phase under a lock the read already takes |
| once a second (present thread) | nothing: `store_report` returns on the switch before the lock, except on a staging change (§ below) | the pool's lock once, a fold over the queues, the streaming line and the phases' line (one `Vec` of six strings, about 330 B) |

**The number the brief asked for: 2 clock reads per phase per read**, and 13 per read at six phases
(12 in the phase calls, 1 at its end) with 13 thread-local array updates. Against a read this layer
spends tens of milliseconds on, 13 `Instant::now()` calls at roughly 25 ns are about 0.3 µs — 0.001% of
the read. With the switch off the read path has no clock read, no atomic exchange, no lock and no
allocation: a `movzx` of one static byte and a branch, per phase, which is the same shape the no-op
`timed` had.

## The reading rule for the next drive

One release run, `LARP_STORE_STATS=1`, same save and route, in the seconds at the floor (queue deep,
every worker busy — the streaming line's own condition).

1. **`us a read` first.** It is the per-read figure the three arms could only compute from the
   outside (~29,000 µs at 10 workers, 5 MB/s each, 133 KiB a read). If the phases' figure is the same
   order as the arms' tens of milliseconds, the read's own work is the cost and the split below says
   where. **If it is far smaller** (say 2 ms against 30), there are two states, and the second is the one
   this instrument cannot see: either the reads wait — the cost is before `execute` (the queue, the
   pool's lock, the worker's wake, staging refusals), and the streaming line's `queue {W} waiting` in the
   same seconds is the figure; or the time is inside `execute` but **outside every timed span** (the
   `vec![0; size]` allocations, `store::wanted`/`put`, the trace), which the phases line does not count.
   Tell them apart by arithmetic: `us in all` ÷ (window seconds x workers) is the pool's occupancy inside
   the timed spans; if that is low while the workers are provably busy and the queue is deep, the read
   waits; if the workers are saturated but occupancy is near 1, the time is in the untimed work and the
   next instrument is the allocations, not the queue. (The first printed line after the pool starts is
   not a valid window for this division: `Store::line` returns on the first tick before taking its
   charges, so the second printed line carries up to two ticks of figures against a one-tick `last`.)
2. **Which phase dominates**, and the arm that follows each:
   - **`read`** → the archive reads: seeks in a 76 GB archive on a 96%-full disk, or the title's read
     pattern (small, scattered reads). The arm after that is **fewer reads** (the store:
     `LARP_DSTORAGE_CACHE_GB`, `LARP_KEPT_MIPS_MB`) or the title's read shape — *not* more workers
     (closed by 10 vs 16) and not a larger staging buffer (closed by 32 vs 128 MiB).
   - **`inflate`/`unpack`** → the title's compression is the cost. Worker count is a lever again **only
     if the CPU is not saturated** during the burst; record per-core CPU in the same seconds. Saturated
     → the pool's width is the wrong lever and fewer reads (the store) is what lowers the total.
   - **`land`** → the mip detile and the copies it queues (`larp_gpu::mips::landed`). That reopens the
     store's ceiling (`LARP_KEPT_MIPS_MB`, 512 MiB and evicting 28–41 a frame in the workers16 window)
     and `landed`'s own path — the `texture_send / mips` stage the `small_send` split named.
   - **`write`/`store`** → the destination path (`into_destination`, `kernel_write_begins`/`wrote`) or
     the store's lookup and keep. The arm is the store's settings and the copy, not the disk.
3. **Cross-checks in the same window.** `source read MB ÷ reads` is the mean read size (512 MB ÷ 500 =
   1.0 MB here) against the store's 133 KiB average — four times the depth means the reads are bigger
   than the archive's entries; `reads ÷ seconds` against the queue's depth says whether the pool drains
   it at all; `us in all` against `seconds × workers` is the pool's occupancy inside the phases (14.3 s
   of 16 worker-seconds is a pool saturated *in the timed work*).
4. A phase with `(0)` in a busy window is not a phase that is cheap — it is one that did not run:
   `inflate (0)` with `unpack (480)` is a BCPack scene, and the two must be read together.

## The scope addition: the pool's start line (verifier finding H)

`set_staging_buffer_size` now bumps a generation when the staging description actually moves (the size
in force or its source, under the pool's lock), and `store_report` prints the start line again when that
generation is not the one it last printed (`stats::start_line_for`):

```
dstorage staging changed after the pool started: 64.0 MiB from the title's request
```

The first line keeps its grammar and its "once a run" claim; a change is not the start, so it has its
own words and does not repeat the worker count, which has not moved. A title re-asking the same size
prints nothing. Two asks inside one second print **one** line naming the latest description, because the
tick compares the current generation with the last one it printed — so at most one line a second, and the
pure `start_line_for`'s "two asks, two descriptions" property is not the tick's behaviour. The environment
arm cannot move (its size is read once, at the pool's construction), and a title's request under an
override leaves the description where it was, so nothing prints. With the switch off the tick's cost is
still no lock: two relaxed loads (the remembered generation and the current one) and no work unless they
differ. Note one grammar looseness: `set_staging_buffer_size` creates the pool with the console default
and moves the description immediately after, so a title that asks before the first tick makes the "pool
start" line report the title's size as what the pool started with.

## Commits

| commit | what |
|---|---|
| `bd2cd7cd` | `test(hle/dstorage)`: the phases' line, its figures and its window — eight tests, the measured RED |
| `5634220a` | the feature: `stats::split`, `Split`, `split_line`, `Store::line` returning both lines, the gated `timed`, the wiring in `work`/`Lanes::finish`/`store_report`, the switch's row in `docs/environment-variables.md` |
| `13d3849d` | `test(hle/dstorage)`: the start line printed again when the staging changes — the measured RED |
| `aecb433f` | the fix for finding H: the generation, `staging_line`, `start_line_for`, `store_report` |
| `9db313cd` | `test(hle/dstorage)`: a read that enters a phase twice counts once — the harness RED |
| `080d14a8` | the count is reads, not entries (`split`'s `SEEN`) |
| this commit | this record |

Two of `bd2cd7cd`'s own expectations were wrong and are corrected in `5634220a`: a sum asserted where a
per-read figure belongs (`3000 us in all (1500 us a read)`, not 1500/750), and the streaming line
asserted in a switch-off window, where it is correctly silent. A third was flaky and was rewritten
there: the counter test compared a truncated total with a rounded per-read figure and failed on the
harness roughly two runs in three.

## The intentional REDs

| commit | measured with | result |
|---|---|---|
| `bd2cd7cd` | `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` | 36 errors: E0432 (`PHASE_NAMES`, `PHASES`, `Split`, `split_line`), 8 × E0061 (`Store::finished` with the charges), 26 × E0609 (`Lines.store`/`Lines.phases` on a `String`, `Store.split`) |
| `13d3849d` | the same | 1 error, E0432: `super::start_line_for` unresolved |
| `9db313cd` | the host harness (§ Tests) | `a_read_counts_once_in_a_phase_it_enters_twice` failed: `entered[Store]` 2 against the read's 1; 16 passed |

## Tests

| test | what it asserts |
|---|---|
| `the_split_line_names_every_phase_with_its_time_and_the_reads_that_entered_it` | the whole line for a window with all six phases (`Split` 8.1/3.2/0/1.9/0.6/0.5 s, 500 reads, 480/300/0/480/120/470 entries) — a swap of two phases, of a phase's two figures or of its count for its time is a different string; and `PHASE_NAMES` is `Phase`'s order, one name a phase |
| `a_phase_that_ran_in_no_read_prints_its_own_zero` | a store-hit window (500 µs in `store`, 1 read, 0 bytes): five phases print `0, 0 (0)` rather than vanishing |
| `the_split_line_divides_every_phase_by_the_windows_reads` | per-read divides by the window's reads: 2 ms in `read` over 2 reads is `2000, 1000 (2)`, 1 ms in `land` over 1 entry is `1000, 500 (1)` |
| `an_empty_window_prints_no_phases_line` | the zeroed formatter prints zeros (no `NaN`), and the pool prints no phases line for a tick with no read |
| `a_counter_is_charged_when_its_phase_runs_and_not_otherwise` | `timed(Inflate)` charges `inflate` and nothing else, its microseconds are the 2 ms sleep's (≥2000, per-read within 1), the phases it did not run keep their zeros, one read entered it once with 1 KiB of source; the next window charges only what ran in it |
| `the_counters_are_silent_with_the_switch_off` | with the switch off the calls charge nothing at all (the counters are taken and are zero, not merely dropped later), the store keeps nothing, and neither line prints |
| `the_phases_line_is_the_store_lines_sibling_and_not_part_of_it` | the streaming line is byte-identical to `store_line`'s own text in the same window, and the phases' line reads the same window and the same bytes |
| `a_store_hit_window_prints_its_phases_and_no_streaming_line` | a window of store hits: the streaming line is silent, the phases' line prints with `store (1)` and `source read 0 MB` |
| `the_start_line_is_printed_again_only_when_the_staging_changes` | `start_line_for`: the first tick prints the start line; the same generation prints nothing; a moved generation prints the change with the new source; a second move prints a second line; the environment arm's unchanged description prints nothing |
| `a_read_counts_once_in_a_phase_it_enters_twice` | a phase entered twice inside one read counts one, and no phase's count exceeds the window's reads |

The ten new tests plus the module's six existing ones were run on the host, 17 passed, against a copy of
`stats.rs` cut out verbatim (module docs stripped) and wrapped in a module supplying the two things its
parent supplies in the crate — `StagingFrom` and a `Request` of `dstorage.rs`'s field shape — compiled
with `rustc --edition 2024 --test`. That harness is not in the tree (it lives at
`~/.hermes/cache/scratch/phase-split-harness/`), and it proves the pure code, the switch and the
counters, not the wiring in `Lanes` (no `Lanes` without a scheduler, no scheduler without a Windows
target). The suite was run six times consecutively after the timing assertion was made order-independent,
and three more after the count changed to one a read (`080d14a8`), all green.

Nine mutations were made in the harness copy, each killed by the tests named above: the store's
`finished` dropping the read's charges (3 tests); `split_line` printing a phase's count where its
per-read figure goes (5); `off::timed` timing with the switch off (1); `Store::line` leaving the split
for the next window (1); the per-read divided by the phase's own entries (1); the phase names reordered
(4); the phases' line printed for an empty window (2); the streaming line printed for a store-hit
window (3); a window's reads counted as its entries (1). On the start line: never re-issued, the old
once-a-run latch (1), and re-issued every tick (1).

## Gates measured (Windows target, `CARGO_BUILD_JOBS=1 nice -n 19`, the xwin env of AGENTS.md, at `080d14a8`)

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

- **Neither line has ever been printed by a running title.** No launch, no Windows test binary (both
  the orchestrator's). The switch's effect in a running process is the Wine gate's and the drive's.
- **The wiring is compiled, not driven**: `stats::timed` at its nine call sites, `stats::finished` →
  `Lanes::finish` → `Store::finished` → `Store::line` → `store_report`. No host test can drive a `Lanes`
  job; the harness stops at the pure code. The Wine gate (`cargo test -p larp-hle`) exercises the unit
  tests only — a wrong `Split` handoff in `work` would compile and would not be caught by them.
- **The cost figures are computed, not measured**: 13 clock reads a read at six phases, ~25 ns each.
  Nobody has timed the release read path with the switch on and off on this box.
- **The store's double entry is taken on reading the code** (`wanted.get()` at `execute`, `wanted.keep`
  inside the `Write` closure), not from a log: no diagnostics run has printed a `store` count for a
  window yet.
- **The start line's re-issue is formatter-tested only**: no test drives `store_report` (finding I is
  another lane's), so the generation's bump in `set_staging_buffer_size` is read by eye.
- The diagnostics report is unchanged **by reading the diff**; no diagnostics run has printed it since
  the clock moved into `stats::split`.

## Next gate

1. Orchestrator measures the three REDs above, runs `cargo test -p larp-hle` on the Windows target,
   then one release drive with `LARP_STORE_STATS=1` (and `LARP_STALL_S=1` for the stall side).
2. Read it by § "The reading rule": `us a read` first (is the read's own work the cost at all), then
   the dominating phase and its arm, with per-core CPU recorded for an `inflate`/`unpack` window.
3. `LARP_KEPT_MIPS_MB=1024` stays queued; it is the arm for a `land`-dominated window as much as for the
   store's eviction rate.
