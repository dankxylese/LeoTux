# Run `stutter-phases` — what one read costs, by phase (2026-12-11)

Master `7a54a25f` (docs at `a001b6d9`), release `larp.exe` SHA-256 `813205c1…`
(`bin/larp-2026-12-11-phases.exe`). Switches `LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1`.
Conditions: `conditions-stutter-phases.txt`; log `stutter-phases.stdout`. The owner drove the route once;
the title was closed after ~3 minutes and 75 s of it were in-world with the frame rate at the floor.

## The line, as it printed at the floor

```
dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 1239, source read 23 MB, 1828377 us in all
(1476 us a read); by phase, us in all and us a read (reads entering):
read 1339013, 1081 (1113); inflate 101103, 82 (1101); unpack 0, 0 (0);
write 1876, 2 (1239); store 375980, 303 (126); land 10403, 8 (1239)
```

Across the 75 in-world seconds (the floor: 15 samples, 3.6–31 fps, median 23.7):

| | value |
|---|---|
| reads | 92,151 over 75 s = **1,224 a second** |
| source | 3,069 MB = **41 MB/s** |
| mean read | **33.4 KB** |
| worker time in the phases | 401.8 s of 750 available = **occupancy 0.53** (peaks 1.0–1.24 in the bursts) |
| per read, timed | **4.36 ms** |

| phase | share of the timed work | per read |
|---|---|---|
| `read` | **60.8 %** | **2,649 µs** |
| `inflate` | 17.4 % | 760 µs |
| `land` | 15.9 % | 692 µs |
| `store` | 5.7 % | 247 µs |
| `write` | 0.3 % | 12 µs |
| `unpack` | 0 % | 0 |

So: one read is 33 KB, spends 2.65 ms inside `read` itself, 0.76 ms inflating, 0.69 ms landing — and
during the bursts the pool is **fully occupied** (occupancy ≈ 1.0), so the queue's depth is not an
artefact of idle workers.

## The device, measured the same way it is read

`levels.rpf` (76.2 GB) with O_DIRECT, 32 KiB reads at random 4 KiB-aligned offsets — the layer's own
access shape, not a bandwidth test (`~/.hermes/cache/scratch/randread.c`):

| threads | reads/s | MB/s | µs a read |
|---|---|---|---|
| 1 | 5,365 | 176 | 186 |
| 4 | 9,035 | 296 | 111 |
| 10 | **15,079** | **494** | **66** |
| 10 × 128 KiB | 4,244 | 556 | 236 |

At ten threads and the layer's read size the disk delivers **15,079 reads/s at 66 µs each**. The layer
does **1,224 a second at 2,649 µs in the same phase**. The disk is not the wall by an order of
magnitude.

## What that leaves

The read phase's 2.6 ms for a 33 KB read is ~40× the device's latency for the same read, and it cannot be
the device. Two candidates remain, and this run cannot separate them:

1. **CPU**: during the bursts the title is drawing 5–10k at 3–36 fps on the same 16 cores; a worker's
   wall time inside `read` includes being descheduled. Occupancy ≈ 1.0 in the bursts is consistent with
   "always runnable, often not running".
2. **The layer's own per-read work inside the phase**: the buffered read path through
   `File::seek_read` (`dstorage.rs:1455-1474`) under Wine, plus the buffer handling around it.

The phases line measures wall time and cannot tell them apart. **The next instrument is CPU**: the
process's user+system seconds per window (and, if cheap, the workers' share), printed with the same line.
Then, in a floor second: worker CPU ≈ occupancy means the read path burns real CPU (fewer reads or a
cheaper read is the fix); worker CPU far below occupancy means the workers are preempted and the lever is
priority or cores, not the read path.

## Also observed

- **`land` is not negligible**: 692 µs a read, 15.9 % of the timed work — the mip detile and its copies
  run on the same workers. Any arm that cuts reads also cuts this.
- The stall lines are almost all `between submissions (of 0 lists)` (1.0–3.2 s), i.e. the title waiting,
  with the pool at occupancy 1.0 in the same seconds — consistent with the travel class being demand-side.
- The `small_send` parts and the cardcalls rows printed normally (508.9 calls a frame in the last second,
  0 slow); the car burst did not present a multi-second `small_send` stall this run, so the seven parts
  have not yet been read in anger.
- The pool start line works and is what caught the staging error below.

## Correction to today's earlier arm — `stutter-staging128` was void

The start line printed `staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB`. `linux/run.sh:210` has
exported `LARP_DSTORAGE_STAGING_MB=128` as its default since the import, so **every run today ran at
128 MiB**: the "read-size arm" compared 128 with 128 and its "no change" was a tautology, not a
negative. The layer's own default is the title's 32; our launcher has been overriding it all along, and
`docs/environment-variables.md`'s row for that switch describes the layer, not the launcher.

Read size therefore remains **untested**, and the staging arm's record and TODO entry are corrected
where they say otherwise.
