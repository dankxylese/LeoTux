# Run `stutter-cpu2` — work or waiting, answered (2026-12-11)

Master `cdfc16b0` (the cpu-split merge), release `larp.exe` SHA-256 `9be062a2…`
(`bin/larp-2026-12-11-cpu.exe`). Switches `LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1`.
The owner drove the route; the title was closed after ~4 minutes, 16 in-world samples, min 7.7 fps,
median 15.7. Conditions: `conditions-stutter-cpu.txt`; log `stutter-cpu2.stdout`; the per-thread probe
`threads-stutter-cpu2.log` (`threadprobe.py`, one row a second: CPU, context switches, state, and the
system's `MemAvailable`/swap/RSS).

## The answer

| | |
|---|---|
| reads | 176,135 over 167 s = **1,054 a second**, 33 MB/s, **30.4 KB a read** |
| worker wall inside the phases | 663 s of 1,671 available = **occupancy 0.40** |
| **worker CPU** | **61 s of 1,686 wall = 4 % busy** (user 48 % / system 47 %) |
| process CPU | 418 % of one core **on average** (6.2 peak) of 16 cores |
| dstorage thread states | **26 % D** (uninterruptible I/O wait), 67 % S, 7 % R |
| phase shares | `read` 63.2 %, `inflate` 25.1 %, `store` 4.4 %, `land` 6.8 % |

**The workers are blocked in I/O, not computing and not preempted.** They are inside the timed phases
for 40 % of their wall time and use 4 % of it as CPU — nine tenths of the phases' microseconds is
waiting — and a quarter of the thread samples are in kernel `D` state. The process as a whole averaged
4.2 of 16 cores, so nothing was starved of CPU either.

At the worst seconds (7.7–12.6 fps) the same shape held: worker busy 0–18 %, process 365–800 % of one
core, occupancy 0.65–0.76 — blocked inside the read path while the machine had cores to spare.

## Where the I/O is going

Everything hot lives on one device, and there is pressure on it from three sides:

- the game dump, 209 GB, on `sdd` (Samsung 870 EVO, SATA, 95 % full);
- **swap, 13–17 GB in use**, on the *same* `sdd` (partition `sdd3`), on a 31 GB box the title fills;
- the layer's own dstorage store (4.6 GB) writing while the reads it serves are in flight.

And the device's ceiling is real but not the whole story: an idle-box probe of the same archive does
15,079 random 32 KiB reads/s at 66 µs (`logs/2026-12-11-run-stutter-phases.md`), while the run does
1,054 a second at ~2.6 ms in `read` — with the disk also serving the title's own streaming and the
kernel's swap traffic.

## What this closes, and what it opens

- **Closed**: CPU. The read path is not burning CPU (4 %), the process is not CPU-starved (4.2 of 16
  cores), and no thread is being preempted (`ivc` ≈ 0; the switches are voluntary and the states are
  `D`/`S`). Priority and affinity are the wrong levers; so are the pool width and the read size, closed
  earlier by their own arms.
- **Opened: I/O contention on one SATA SSD.** Three things can be separated without touching code, in
  order of cost:
  1. **Swap off the game disk** — a 34 GB swap partition on `sdd3`, 13–17 GB in use during a run. `sda`
     (SanDisk SSD, SATA) has 429 GB free and nothing hot on it. This is the cheapest change and the one
     most likely to move the number.
  2. **The game dump onto `sda`**, leaving swap on `sdd` (or split the other way) — 209 GB against
     429 GB free; a filesystem-level move, no rebuild.
  3. **Less I/O by design**: the store's ceiling and `LARP_KEPT_MIPS_MB` cut re-reads; the store's own
     writes are I/O too and are worth measuring before it is grown.
- **Still to instrument** if the moves are not enough: whether the `D` time is the title's reads, ours,
  or the store's writes — a per-second `iostat`-style split was not captured in this run and would be the
  next probe (the orchestrator can sample `/proc/diskstats` alongside the thread probe, no build).

## Also observed

- `inflate` is 25 % of the in-phase wall in this run (17 % in `stutter-phases`) and, like `read`, is
  mostly waiting — 22 ms a read at the load stall with the worker at 1 % CPU. That is consistent with
  page faults on the destination rather than zlib work, which is another face of the same memory
  pressure: 13–17 GB of swap.
- The pool's own line printed cleanly all run (`142` CPU lines, `142` phases lines, one a second), and
  the start line reported as designed. The instruments are now ahead of the question.
