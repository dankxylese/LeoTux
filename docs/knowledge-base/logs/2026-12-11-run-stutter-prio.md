# Run `stutter-prio` — the pool at `NORMAL` priority (2026-12-11)

Master `baaec588`, release `larp.exe` `59a037fd…` (`bin/larp-2026-12-11-prio.exe`). Switches
`LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1`, `LARP_DSTORAGE_PRIORITY` left unset (the default
is now `normal`). Same save and route as `stutter-sda`. Log `stutter-prio.stdout`; disk sampler
`io-stutter-prio.csv` (started at launch this time); thread probe `threads-stutter-prio.log`.

## The arm took, and the mechanism is visible

```
dstorage pool start (once a run): staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB;
10 workers from LARP_DSTORAGE_WORKERS; priority normal (LARP_DSTORAGE_PRIORITY)
```

and, out of band during the world:

```
1893283 … 1893293   dstorage 0 … 9   NI 0        (the old arm left these a step below)
1893257 …           title-main        NI 0
```

The workers now sit at the same nice as the title's own threads. Under the old arm they did not.

## What it did to the read path

| | `below` (`stutter-sda`) | `normal` (this run) |
|---|---|---|
| reads | 977/s | **1,488/s** |
| source | 36 MB/s | **49 MB/s** |
| **µs a read** | **3,002** | **1,718** |
| pool occupancy | 0.29 | 0.26 |
| worker CPU | 4 % | 5 % |
| kernel `D` share of worker samples | **26 %** | **17 %** |
| in-world samples | 12 | 20 |
| median | 27.9 fps | 24.8 fps |
| p10 | 16.8 fps | 13.9 fps |
| worst | 14.5 fps | 4.1 fps |

**The read path is measurably better**: 43 % off the per-read wall, 52 % more reads a second, a third
less `D` time — the pool is no longer starved of the device. **The frame rate is not better**, and the
worst sample is worse.

## Why the frame rate did not follow — two stall classes, visible now

| second | fps | pool occupancy | reads/s | what it looks like |
|---|---|---|---|---|
| 21:57:05 | 4.1 | **0.07** | 208 | the pool is nearly **idle** while the frame takes 244 ms: this stall is not streaming at all |
| 21:57:10 | 12.0 | 0.06 | 388 | same shape |
| 21:58:38 | 13.9 | **0.81** | 3,873 | the pool is nearly **saturated**: this one is the read path |
| 21:58:22 | 20.1 | 0.47 | 3,270 | mid-burst |

So the run contains both the class we have been chasing (a saturated pool during a burst) and a second
class in which the pool is idle and the title is slow anyway — the 4.1 fps second used 240 % of one core
and moved 208 reads. That second has no streaming explanation, and the earlier runs' `between
submissions` stalls were the same shape.

The sampler also caught the system swapping hard at the same time: `swapin` up to **4,093 pages/s** and
`majflt` up to **7,269/s** in the busiest rows, with 19–20 GB available — memory pressure is live during
these bursts and is a candidate for the pool-idle class.

## Honest limits

- **Not a clean A/B.** The route differed (20 in-world samples against 12; the owner drove further into
  the heavy area), so the fps comparison is weak. The latency, throughput and `D`-share comparisons are
  much less route-dependent and all point the same way.
- The disk sampler's per-second `busy` figure is unreliable: `ioprobe.py` divides `io_ticks` by an
  assumed 1 s while its own interval jitters (rows read up to 393 %). The read counts, MB/s and latency
  columns are sound; the utilisation column needs `iostat`-style interval arithmetic before it is quoted.
- The 4.1 fps second is one sample; the pool-idle class needs its own measurement (GPU waits, the
  title's own CPU, page faults) before it is named.

## Verdict

**Keep `normal`.** It is a measured improvement to the read path and it removes an artificial
disadvantage the pool was carrying; it is not the frame-rate fix. The burst class now needs the queue's
*priorities* rather than the pool's (`f9d8aee`, the upstream four-class scheduler — real-time requests
currently fall into `high`), and the pool-idle class needs an instrument that is not about dstorage at
all.
