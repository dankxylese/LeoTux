# Lane mem-pressure — the stop below the layer, made measurable

Branch `lane/mem-pressure`, worktree `worktrees/mem-pressure`, base master `b8e558b6`. A run was live
(`fourlanes-2`, PID 2180609) throughout: nothing was built, no test binary and no launcher was run, and
nothing under `run-dirs/` was executed — only read.

Companion record, read first: `run-dirs/fleet/2026-12-12-stream-freeze-dig.md` (the dig). It took the
2–4 s whole-process stops down to two candidates it could not separate — pages that are not resident, and
queueing at the one SATA SSD the dump lives on — and asked for a 1 Hz `/proc` sampler started at launch.
This lane builds that sampler, tests it, wires it to a run's artefacts, and prices what a run should try
next.

---

## 0. Verdict

1. **The process's memory is not what the run's log says it is.** At 17:28:52Z the kernel reports
   `VmRSS` 3,304,260 kB and **`VmSwap` 5,551,296 kB** for PID 2180609; the layer's own line
   (`shadow.rs:1750`, 17:29:05) prints *"process 8506 MB private and resident"*. Those agree once the
   swap is added: RSS + swap = 8,646 MiB against the line's 8,506 MiB (1.6 % apart, the residue being
   shared pages and the moment of reading). So the memory line has been reporting RSS+swap as
   "resident", and the 5.2 GiB difference has been sitting on `/dev/sdd3` for the whole session.
2. **The resident page cache is not the problem; the 50 k minor faults a second are noise, and the
   major column is the measurement.** Over 10 s at rest the process took **+2 major faults (+0.2/s)**
   and **+507,375 minor faults (50.7 k/s)**; `RssFile` is 65,380 kB, i.e. 2 % of RSS. Whatever the copy
   path churns through is resident anonymous memory. A stop is a fault-in stop only if the *major*
   column moves: 13.8 k pages for a 54 MB burst is 34× the 407 majors/s the dig measured while the run
   was still settling, and 69,000× the 0.2/s it shows at rest — but still only a quarter of the idle
   **minor** rate for one second. A sampler that watched `minflt` would see nothing at all.
3. **The box was not under memory pressure while the run sat idle, so its 13.3 GiB of used swap is
   dead weight until something touches it.** `MemAvailable` 20.2 GiB, PSI `some`/`full` 0.07–0.25 %,
   `pswpin` 25 pages in 10 s. The pressure is **episodic**, which is why a 1 Hz row — and not an
   average — is the instrument, and why `vm.swappiness` cannot be judged from the idle state at all.
4. **The one cheap arm the code already argues for is the mip ceiling.** The store is full —
   **10,457 textures, 2,047 MiB of a 2,048 MiB ceiling, 0.00 dropped a frame** — and 2,048 MiB is
   **four times what this code would choose unaided**: `kept_limit`'s target-based ceiling is
   `(budget / 24).clamp(128 MiB, 512 MiB)` → **512 MiB** on this card's 14,921 MB budget
   (`mips.rs:1756-1762`, printed at 17:36:34). The launcher's value is what put 2 GiB of LRU-cold
   anonymous memory in the process; that is 23 % of its 8.4 GiB anonymous total.
5. **Three arms are measurable and one is an owner decision.** Order of spend: the sampler (free, this
   lane) → `LARP_KEPT_MIPS_MB` 2048 → 512 (one run, no build) → `swappiness` **only if** the rows show
   `pswpin` at the stops → `swapoff`/smaller swap/zram as a system decision with its own cost (§5); the
   host copies are priced and deliberately not built.

---

## 1. What was built

| commit | what |
|---|---|
| `a2eacd18` | `feat(scripts)`: `scripts/larp_mem_sample.py` — the sampler: six procfs reads a second, the row, the summary, `--process`, `--path`, `--disk`. |
| `dbdd0e57` | `test(scripts)`: `scripts/tests/test_larp_mem_sample.py`, 38 tests (parsers, rates, columns, a row's contents, the target, devices, the capture). |
| `5644e0a7` | `docs(linux)`: "Sampling memory pressure during a run" and the troubleshooting bullet that points at it. |
| `2fcb5c5b` | `docs(scripts)`: the docstring's fault-rate multipliers, replaced with the ones the live process measured. |
| *this commit* | the record. |

**On the tests' order.** They were written against the module and run red five times before `a2eacd18`
was committed; four of the five were defects in the sampler and are named in `dbdd0e57`'s message (the
PSI `total` column's name against the summary's, an arg bound, a loop variable used as a key, and two
off-by-one field expectations of my own). There is no RED commit for them: a test that imports the
module cannot fail without it, and inventing one would have been a fiction in the history.

**The port.** The register's `2666255` *"a Linux process memory pressure sampler tool"* is in
`../larpcity-main` as `sample_memory_linux.py` (423 lines + 297 of tests + a 65-line page). It was
ported rather than reinvented — taken verbatim in shape:

- the CLI (`--pid`, `--output`, `--duration-sec`, `--interval-sec`, `--smaps-interval-sec`), a CSV plus
  a **sibling `<stem>.summary.json`**, a flush after every row so a killed sampler keeps its evidence;
- `/proc/<pid>/status` and `/proc/meminfo` kB→bytes with *null, not zero* for a field the kernel does
  not print (`_parse_integer`/`parse_kb_fields`), and the same rule for a counter that resets;
- `/proc/pressure/memory` with percentages and microseconds kept apart, non-finite values nulled;
- `smaps_rollup` at its own slower interval with an `smaps_age_sec` column, and `ESRCH` →
  `stop_reason: process_exited`.

Changed, and why — each of these is the difference between a capture that can answer this lane's
question and one that cannot:

| what | upstream | here | why |
|---|---|---|---|
| attaching | `--pid` only | `--process NAME` waits for a match that **did not exist when the sampler started** | the 2026-12-11 attempt attached mid-run and missed every burst; a match present at start is the previous run's process and is ignored (tested) |
| the target's own faults | absent — only system `pgmajfault` | `process_minflt`, `process_majflt` from `/proc/<pid>/stat` **and** their per-second deltas | the box-wide counter cannot be attributed to the game; the row has both, same second |
| disks | absent | `/proc/diskstats` per device: cumulative reads/sectors/`ms_reading`, the **instantaneous `ios_in_progress`**, and derived MB/s, `reading_percent`, `io_percent` | the dig's other wall. `ios_in_progress` has no average that can recover it afterwards |
| which disks | — | `--disk NAME` or auto: every swap device from `/proc/swaps` + `--path DIR` resolved through `st_dev` | the store is a mount point (`/run/media/manse/Misiats` → `sda1`), not a name to hard-code |
| `smaps_rollup` | every 10 s by default | **off** by default | it walks the page tables under the mapping's lock at 9 GB / 131 threads; a sampler that takes that lock while the title faults into the same mappings is a candidate cause of the stall it measures |
| the sampler's own cost | not reported | `sample_ms` per row | "invisible" as a measurement: 0.44–0.82 ms a row on the live 131-thread process (mean 0.60) |
| stop reasons | `duration_reached`, `process_exited` | also `no_process` (the wait ran out — a named failure, exit 3) and `stopped` (SIGTERM/SIGINT, summary still written) | a launcher's sampler must not fail silently or leave a half CSV |

**What it writes.** 66 columns: the process (8 status fields, threads, minflt/majflt and their deltas,
CPU per second), the system (meminfo, `system_swap_used`, commit headroom, 8 vmstat counters, 7 rates,
8 PSI cells), then 8 per watched device, then `sample_ms`. Header first, flushed at launch, before a
process exists — so the artefact is there from the first second of the run.

**Where it sits.** Beside the frame path, never inside it: one process, one read pass of six small
procfs files a second, no thread in the game, no hook in the layer. `run-dirs/<session>/launch-run.sh`
starts it, backgrounded with `setsid nohup`, **before** `exec ./play.sh --run` (the committed home of
the command is `docs/linux.md`, "Sampling memory pressure during a run"); its output goes beside the
run's log as `<run>.memory.csv` and `<run>.memory.summary.json`.

---

## 2. What the live process actually looked like (measured, 2026-12-12)

`/proc/2180609/*` at 17:28:52Z, two deltas at 17:28:55→17:29:05Z, and two live captures with the new
sampler (40 s from 17:34:44Z, 20 s from 17:40Z):

| figure | value | note |
|---|---|---|
| `VmSize` / `VmPeak` | 121,657,372 / 122,095,964 kB (116 GiB) | reservations only |
| `VmRSS` | 3,304,260 kB (3.15 GiB) | 131 threads |
| `RssAnon` | 3,159,668 kB | 95.6 % of RSS |
| `RssFile` / `RssShmem` | 65,380 / 79,212 kB | almost nothing is file-backed |
| `VmSwap` | **5,551,296 kB (5.29 GiB)** | the dig's 5.65 GB, a minute earlier |
| `VmHWM` | 3,895,252 kB | peak RSS, 3.7 GiB |
| `minflt` | +507,375 in 10 s → **50.7 k/s** | the copy path's steady churn |
| `majflt` | +2 in 10 s → **0.2/s** | 4,403,381 lifetime (4.9 % of the box's 90.3 M) |
| `utime`+`stime` | 3,022,444 + 209,562 ticks | ≈8.4 core-hours in a 63-minute-old process |
| CPU at the sampler | 3.4–3.7 cores | `process_cpu_per_sec` |
| PSI `some`/`full` | 0.07–0.25 % | no memory pressure while idle |
| box | `MemAvailable` 20.2 GiB, swap 13.3 of 34.4 GiB used, `swappiness` **80**, swap on `/dev/sdd3` | root `/` is `sdd2`, same SATA SSD; the store is `sda1` |

**The control the sampler already produced, before it has ever seen a stall.** One second at
17:34:48Z: `pswpin` **27.4 MB/s**, box-wide `pgmajfault` **6,824/s**, `sdd3` (swap) reading **64.2 %**
with 1 request in flight, `sdd2` (root, same disk) 46.4 % — and the game's own
`process_majflt_per_sec` **0.0**, `psi_some_avg10` **0.18 %**. Something else on the box pulled ~27 MB
through the swap device in that second; by 17:37 the whole box was at 18 major faults in 3 s, so the
process responsible had gone and cannot be named. That is the point of the row: the box-wide column and
the process column are read in the same second, so the game is never charged for another process's
swap-in, and a `pgmajfault` average over a run would have been.

**And the sampler's own cost:** 0.437–0.817 ms a row, mean 0.596 ms — 0.06 % of one core, on a process
burning 3.5 cores.

---

## 3. The nine stops, and what each row must show

Twelve `stall: no frame begun` lines over nine frame counters (two are escalations of the same stop:
16:26:50→52 on frame 318, 17:07:06→10 on frame 75623, 17:19:36.5/36.8 on frame 98921). "Gap" is the
`longest frame` in the `frame window` line that covers the stop.

Five things a row can show, and the thresholds this lane sets for them (**before** any run, so the
answer cannot be fitted afterwards):

- **F — fault-in**: `process_majflt_per_sec` ≥ 2,000 in at least one row of the stop (vs 0.2/s now and
  the dig's 407/s two minutes after the last stop), and the total over the stop ≥ the pages the stop
  moved (a 54 MB burst = **13,824**; a 2 MiB remap = 512).
- **S — from swap**: `pswpin_bytes_per_sec` ≥ 0.25 × the bytes moved, in the stop's rows (54 MB → ≥ 13 MB
  in one row). **F without S is still a residency stop** — file-backed pages coming back — but it is not
  the one `swappiness` moves.
- **P — the process stalled**: `psi_some_avg10` ≥ 15 and `psi_full_avg10` ≥ 5 on the covering row (a 3 s
  whole-process stop inside the 10 s window is 30). `full` is what separates "every thread stopped" from
  "one thread waited".
- **D — the device**: `disk_sda1_reading_percent` ≥ 80 and `disk_sda1_ios_in_progress` ≥ 1 through the
  stop's rows.
- **N — not the device**: `reading_percent` ≤ 20 and `ios_in_progress` 0 through them.

| # | line | time (UTC) | frame | gap | family (dig §1) | what the row must show, and what kills it |
|---|---|---|---|---|---|---|
| 1 | 274, 287 | 16:26:50.18 → 52.18 | 318 | 4,349.2 ms | streaming, a mapping change in flight | **F+P+N or nothing.** The two lines carry `changes of mapping` of 1.06 MiB and 2 MiB = 272 and 512 pages; 4.3 s of stop from ~800 faults is 5 ms a fault, which no page fault costs. If the row shows F at all here it is the remap's own first touch (≤ 800 faults) and the stop is **not** explained by its faults; if it shows N with no F and no D, the stop is in the guards' `VirtualProtect` path and neither of this lane's arms reaches it. |
| 2 | 1657 | 16:27:20.87 | 1,801 | 2,329.9 ms | streaming (47 MB/s the tick before) | **F+S+P** with D excluded, or **D** with F at the idle rate. Both moving = the batch's tail (dig §2, sub-family a), which is `depth × per-read`, and the row then has to show the depth in the same second. |
| 3 | 2233 | 16:28:06.85 | 4,254 | 1,960.0 ms | device-bound: 5.8 workers in `pread`, 186 MB in 2.9 s | **D** (≥ 80 %, in flight ≥ 1) and **F excluded**. This is control 1: the sampler must **not** call this one a fault-in stop. If it does, the thresholds are wrong. |
| 4 | 2258 | 16:28:10.54 | 4,260 | 2,345.1 ms | same episode | **D**, as 3. |
| 5 | 33165 | 17:03:03.98 | 69,079 | 1,088.3 ms | pipeline (`PipelineWait`, `ms=1053`) | **N+P flat.** Control 2: a stop with no memory and no disk in it. `full` must stay low — one thread waited, not the process. |
| 6 | 36723 | 17:07:06.06 | 75,623 | 1,553.5 ms | streaming / load, 19.9 ms a `pread` | **D** with F excluded; **if F appears**, the row also has to say which came first: `reading_percent` and `majflt` in the same second, and the next second, is the only ordering the data allows. |
| 7 | 36748, 36762 | 17:07:09.81 → 10.78 | 75,632 | 2,506.0 ms | same episode | as 6. |
| 8 | 40947 | **17:12:03.92** | 86,307 | **3,506.5 ms** | 54 MB in 4.2 s, 5 % worker CPU, 32.2 s of `inflate` wall | **F+S+P** — this is the stop the theory is about. 13,824 pages over the stop is ≥ 3,900/s sustained; `pswpin` ≥ 13 MB in one row; `full` ≥ 5. **Killed if** Δmajflt ≪ 13.8 k: then the destination write did not fault and the 32 s of `inflate` wall is the guards' `VirtualProtect` span, not missing pages — and every arm in §5 except (c) is aimed at the wrong wall. |
| 9 | 47532, 47534 | 17:19:36.50 → 36.84 | 98,921 | 3,262.6 ms | pipeline: queue 0, 0/10 busy | **N+P flat**, as 5. Control 3: the longest gap in the run needs no memory at all. |

**Why one 54 MB burst cannot be 3.5 s by itself — the arithmetic the row has to settle.** 13,824 pages
is 54 MB. The live sampler caught, at 17:34:48Z, the box swapping in at **27.4 MB/s with `sdd3` reading
64.2 %** — 6,700 four-kilobyte reads a second at 64 % of the device, i.e. **~95 µs a fault** and one
device I/O a fault (the box-wide `pgmajfault` that second was 6,824). So on this box a swapped page
costs about a random 4 KiB read on a SATA SSD, and:

- 13.8 k such faults, serialized on that one queue, is **1.3 s**;
- ten workers faulting in parallel do not beat that: one SATA queue at QD1 serializes them anyway;
- 54 MB at the store device's measured 520 MB/s `dd` figure would be 0.10 s, if the reads were
  sequential, which 4 KiB faults into a scattered working set are not.

The stop is 2.7× the serialized cost of one burst. So a fault-in stop of 3.5 s is one of two things,
and the row distinguishes them:

- **more pages than one burst** — ~37 k faults or more, 150 MB+ of swapped pages, i.e. the title
  re-faulting a whole working set rather than one texture: `majflt_per_sec` in the thousands for every
  second of the stop, `pswpin` tracking it at ~4 KiB a fault, `process_swap_bytes` falling as it goes;
- **or the faults serialized worse than one queue** — 3.5 s over 13.8 k faults is **253 µs a fault**,
  which is that queue *plus* workers waiting behind the guards' range protect (26,000 lock takes a
  frame, `stall.rs:239-243`) or behind the `VirtualProtect` over the destination. The row says which by
  carrying `ios_in_progress` and `reading_percent` for the swap device **and** the store device in the
  same second: at 253 µs a fault with the swap device at ~100 %, the wall is the device's queue and the
  lever is fewer bytes through it, not "more RAM"; at 253 µs with the device under 20 %, the wall is
  above the device and no arm in §5 reaches it.

Either way this is a measurement, not an argument, and it is the difference between arm (b) and arm (d).

---

## 4. What a run must read, per stop — the checklist for the next record

For each stall line in the next `play.log`, take the sampler rows whose `timestamp_utc` falls in
`[stall − gap, stall]` and record: the peak `process_majflt_per_sec` and its sum; the sum of
`pswpin_bytes_per_sec`; `psi_some_avg10`/`psi_full_avg10` at each row; the peak
`disk_sdd3_reading_percent` and `disk_sdd3_ios_in_progress`; the same for `disk_sda1_*`; and
`process_swap_bytes` at the first and last row (did the stop *add* to the swap, or only read from it).
Six numbers a stop. A stop is filed under F, S, D or "none of them" by §3's thresholds, and a stop that
fits none is a finding in itself.

---

## 5. The arms, priced

Ordered by what they cost and what they can be wrong about. **None of them should be run before the
sampler's first run says which column moves** — that run is free, and every arm below is only worth
its run under a stated signature.

### (a) `vm.swappiness` 80 → 10 (system-wide, owner's call, no build)

- **Price:** one `sysctl -w vm.swappiness=10` (or a drop-in), reversible in a second, no build, no run
  beyond the one already being measured. It applies to the *whole box*, so every other process's
  reclaim changes too.
- **What the run must read:** `pswpin_bytes_per_sec` **at the stops** must fall while
  `process_swap_bytes` stops growing; and the cost side must be read in the same rows — `pswpin` down
  does not mean the pages became resident, it means the kernel dropped page cache instead, which shows
  as `disk_sda1_reading_percent` and `pgmajfault_per_sec` (file-backed misses) **up**. The dig's own
  numbers make this the likely outcome: 20.2 GiB is available, so nothing is being reclaimed while
  idle, and 13.3 GiB already sits in swap untouched — lowering swappiness cannot pull it back, it only
  changes what the *next* pressure event evicts.
- **Cost if wrong:** the stops stay, and the box now re-reads the 671 GB game-data store from `sda`
  (a 520 MB/s SATA SSD shared with the pool) instead of from swap on `sdd`. That trades one wall for
  the other and looks like an improvement in the swap column.

### (b) `LARP_KEPT_MIPS_MB` 2,048 → 512 (the code's own ceiling) or 0 — a run, no build

- **Why this is first among the levers:** the store is **full** (10,457 textures, 2,047 MiB of a
  2,048 MiB ceiling, 0.00 dropped a frame), it is anonymous memory like everything else in the process,
  and it is the single largest thing the layer *chooses* to hold. It is also four times the code's own
  default on this card (512 MiB, `kept_limit`), so 2,048 is a launcher value nobody justified.
- **The mechanism that could make it worse than no cache:** its pages are LRU-cold by construction — a
  texture kept is one nothing has asked for since. Those are exactly the pages the kernel picks for
  swap. If a hit then costs a major fault of 200 KB (average kept texture: 2,047 MiB / 10,457 ≈ 200 KB),
  the cache is paying swap latency to avoid an `inflate` — which is the whole point of the store,
  inverted. The row shows it as `majflt` at a *cache-hit* second rather than a streaming second.
- **What the run must read:** the store's own line (`what the mip store held … MB of a … ceiling`, at
  `LARP_CARD_TIMES`) and: `process_swap_bytes` (should fall by ~1.5 GiB at 512, ~2 GiB at 0);
  `majflt_per_sec` at the stops; the run's aggregate reads and MB/s from the existing `LARP_STORE_STATS`
  lines (**the cache's cost is paid here**: every hit that stops being a hit is a read + inflate);
  frame-gap count and length; `process_minflt_per_sec` (the copy path is untouched, so this must not
  move — if it does, something else changed).
- **Cost if wrong:** more dump reads, i.e. pressure on the exact wall the a5–a7 lanes own, and one run.
  Texture quality is unchanged either way: the store is a cache, not a source of truth.
- **Arm (b) is also the honest control for (c) below:** if 2 GiB removed from the anonymous set changes
  nothing, then the copies' 1.1 GB and the rest of the heap will not either, and the residency theory
  is dead at 2 GiB of evidence — cheaply.

### (c) Removing the 1.1 GB of host copies of title memory — read and priced, **not implemented**

- **What it is.** `memory: … host copies of title memory 6431 alive 1107 MB` (`shadow.rs:1750`,
  17:30:06Z, stable across the session). 6,431 copies, 172 KB average. A copy is a *device* buffer, not
  a Rust allocation: a title buffer a draw reads gets a persistent buffer of its size on first use and
  the changed 64 KiB pages are brought up to date before each submission (`shadow.rs:1-30`). Buffers
  ≥ 1 MiB (`CARD_LEAST`) go to the card's memory — at most 1,024 MB in all (`CARD_MOST`) — and the rest
  stay in the PC's memory; with a 172 KB average, most of the 6,431 are in PC memory, but **this run's
  log does not print the split** (the line lumps card and PC copies together), and the card side is not
  in the process's RSS at all.
- **Price of removing what is left:** three shapes, all in the submission path, none in a lane's budget:
  (i) lower `CARD_LEAST` so more copies live on the card — bounded by `CARD_MOST` and by the compare
  pass that finds shader writes (a per-piece hash and a fetch), so thousands of small copies become
  thousands of compares a submission; (ii) drop the persistent copy and fill a ring per submission —
  that is the design the copies were introduced to replace, and the reason recorded in `shadow.rs` is
  the 1.8 ms single-group skinning dispatch from a per-submission upload; (iii) shim the reads through a
  smaller windowed buffer, which is the same as (ii) with a cache. The copy path also holds the
  process's most contended lock (26,000 takes a frame) and is where `kernel_write_begins` runs, so a
  change here is measured in days and is the likeliest place to *add* a stall.
- **What a run must read before anyone spends that:** `smaps_pss_anon_bytes` (sampler,
  `--smaps-interval-sec 60`) against `process_swap_bytes` to see whether the copies' PC half is in
  swap at all, plus the card side's bytes, which the run does not print today. **If the 1.1 GB is
  mostly on the card, this arm is worth nothing for this finding** — it is not in the 8.4 GiB at all.
- **Cost if wrong:** a regression in the descriptor path (the tree's highest-traffic code) for a
  residency gain bounded by 1.1 GB, of which an unknown half is not even in RAM.

### (d) `swapoff` / a smaller swap / zram — owner's call, system-wide

- **What the numbers say today:** 13.3 GiB used of 34.4 GiB, `MemAvailable` 20.2 GiB. A `swapoff -a`
  *fits* — it would pull 13.3 GiB back into RAM and leave ~7 GiB available — but it reads 13.3 GiB from
  `sdd` first (minutes of saturated SATA on the same disk as `/`), and after it the next streaming peak
  has nothing to evict but page cache. `vmstat_oom_kill_per_sec` in the sampler's own row is the
  falsifier: the first non-zero value is an arm that cost a session.
- **A smaller swap** does nothing positive by itself: the pages already swapped stay swapped, and a
  smaller device only makes the *next* peak hit the wall sooner.
- **zram is the variant worth naming** (it is a `swapoff`-class decision and not in the brief's list):
  a compressed RAM swap turns 253 µs random faults into a few microseconds and 13.3 GiB into ~4 GiB of
  RAM. It is the only arm that could make §3's "serialized" case cheap *without* touching residency.
  It is also 4–5 GiB of the 20 GiB the box currently has, taken from page cache, and it needs
  `systemd-zram-generator` or an equivalent on a live box.
- **What the run must read:** `system_swap_used_bytes`, `min_system_mem_available_mib`,
  `oom_kill_per_sec`, `pswpin_bytes_per_sec`, and the stops themselves. **Cost if wrong:** an OOM kill
  mid-session (the title dies with an exit code and the session is lost), or minutes of unusable box
  while `swapoff` copies 13.3 GiB.

### (e) `mlock` / `MADV_*` hints at 9 GB — honest only in one small form

- `mlock` of the whole working set is dishonest: it needs `CAP_IPC_LOCK`/`ulimit -l unlimited`, pins
  8.4 GiB of a 32 GiB box, and every page it pins is a page taken from the title's cache. It would
  "work" by making the box short of memory for everything else.
- `MADV_POPULATE_WRITE` on the destination range before a write is honest and **synchronous**: it
  prefaults the range, so the cost moves earlier and stays; it does not remove a fault. `MADV_WILLNEED`
  does nothing for swapped anon pages (swap-in readahead is `page-cluster`, a system knob).
- **The one honest form** is `mlock` on the **mip store** — 2 GiB, and only *after* arm (b) shows the
  cache is the thing being swapped. Pinning 2 GiB while 8.4 GiB of working set competes for RAM makes
  the title's own pages *more* likely to swap, which is the opposite of the goal.
- **What the run must read:** as (b), plus `smaps_locked_bytes` (the column exists) to prove the lock
  took, and `process_swap_bytes` for what it pushed out.

---

## 6. Tests

`scripts/tests/test_larp_mem_sample.py` — **38 tests, `OK`, ~20 ms**, no process started, no `/proc` of
the host read except through fixtures, nothing written outside a temporary directory. Its home is
`scripts/tests/`, beside `test_larp_run.py`, because it tests a script the way that one does (the
top-level `tests/` holds the documentation checkers and a `for t in tests/test_*.py` loop that this file
is not part of — which is why the command is written out in `docs/linux.md` and in §7).

- **parsers** (12): status kB→bytes with a value that is not kB left null; `/proc/<pid>/stat` read past
  a parenthesised command name (`larp.exe (x64)`, Wine's style) and by field number on an evenly
  numbered line; a short stat is all-null, not an exception; vmstat counters and their absence; PSI
  percent vs microseconds, non-finite nulled; diskstats **exact-name** matching (`sda` never answers
  for `sda1`); an absent device all-null rather than zero-filled; `/proc/swaps` header skipped;
  `st_dev` → diskstats name.
- **rates** (7): a counter reset is null, never negative; zero elapsed is null; swap pages → bytes with
  the page size; a first row's rates are empty by construction; the process's minflt/majflt/CPU deltas;
  the disk's MB/s, capped `reading_percent`/`io_percent`, and the instantaneous queue on the first row.
- **columns** (3): the header's base and per-device columns in order; `smaps_*` only when asked for; a
  collected row's keys are exactly the header's, in order, and every value is a scalar or empty.
- **a row's contents** (5): the process/system/PSI figures; **the first row carries no deltas and the
  second carries them** — the 13.8 k-fault row is asserted end to end; a missing `status` is
  `FileNotFoundError`; smaps values repeat between reads with their age.
- **the target** (5): an older process of the same name is not the run; the sampler's own command line
  is not the run; an exact basename beats a substring; the wait runs out; the wait attaches when the
  process appears mid-wait.
- **devices** (4): swap devices + the given path, resolved through `st_dev`; `--path` replaces the
  output's own filesystem; an unresolvable swap device is a note, not a failure.
- **the capture** (5): header and one row a second, `elapsed_sec` 0, 1, 2, the summary on disk equal to
  the one returned; a target that exits keeps its rows and says `process_exited`; no process at all is
  `no_process` with a header and no rows; **a process that appears after the start is the one sampled**
  (the old one is ignored); **a stall of the box is a gap in `elapsed_sec`, not a burst of catch-up
  rows**.

The docs checks were run too: `tests/test_docs_repo_paths.py` and `tests/test_docs_links.py` both pass
with the new `docs/linux.md` section.

---

## 7. Unverified, and what the orchestrator gates

- **The capture has never run inside a launch.** It ran twice against the live process, by hand, with
  `--pid` (40 s and 20 s, 17:34–17:40Z) — the `--process` path is covered by fixtures only, and the
  launcher edit is written but has not been exercised (nothing may be launched while a run is live).
- **The first launcher-started sampler has the header and nothing else until the title appears**: that
  is by design and tested, but a run's artefact will look empty for the ~20 s the title takes to
  start.
- **No stall has been captured.** Every figure in §3 about what a row *would* show is a threshold, not
  a measurement — by construction, since the sampler did not exist during `fourlanes-2`.
- **The card/PC split of the 1.1 GB is not printed by this run** and cannot be read from `smaps_rollup`
  either (card-side copies are not in the process's address space). Arm (c) is priced on that unknown
  and says so.
- **`tests/test_docs_cli_flags.py` is red on master, before this lane**: it names a rustfmt flag in
  `docs/knowledge-base/logs/2026-12-12-lane-audio-deadline.md:274` as a flag no source file mentions
  (that lane's record, `f4268785`). Every other `tests/test_docs_*.py` passes here, including the path,
  link and table checks over this record and the new `docs/linux.md` section.
- **`AGENTS.md`'s "Checks that need no game" list wants the new test line** — the write to `AGENTS.md`
  was refused by this session's harness (a protected file), so the command lives in `docs/linux.md` and
  here: `python3 scripts/tests/test_larp_mem_sample.py`.
- **Nothing was built, no Rust test ran, no run was launched** (a run was live). The Cargo side is
  untouched: this lane adds two Python files and two documentation changes.

## 8. The one run to spend

`LARP_KEPT_MIPS_MB=512` with the sampler started at launch (`launch-run.sh` now does it), everything
else as `fourlanes-2`. That one run answers three of the five arms at once: whether the stops are
fault-in at all (F), whether the bytes came from swap (S), and whether 1.5 GiB less anonymous memory
moves either — with the store's own line and the read counters on the cost side. If F never appears,
the residency theory is dead, §3's stops are device or guards, and the next spend is
`LARP_KEPT_MIPS_MB` back to 2,048 and the a5–a7 lanes' read path rather than `swappiness`.
