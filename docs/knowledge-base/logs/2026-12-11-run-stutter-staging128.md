# Run `stutter-staging128` — the read-shape arm (2026-12-11)

> **VOID — corrected 2026-12-11 18:40.** This arm did not move the switch. `linux/run.sh:210` exports
> `LARP_DSTORAGE_STAGING_MB=128` as the launcher's default, so the baseline and this arm both ran at
> 128 MiB and the identical figures below are a tautology, not a measurement. The layer's own default is
> the title's 32; the launcher has been overriding it since the import. **Read size is untested**, and
> the conclusion "read size is not the cap" is withdrawn. Found by the pool start line added the same
> day, which printed `staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB` in `stutter-phases`
> (`logs/2026-12-11-run-stutter-phases.md`).

Same binary as the two before it (master `5aaf8f83`, `larp.exe` SHA-256 `350d615d…`), same save, same
switches, **one change: `LARP_DSTORAGE_STAGING_MB=128`** (the title asks for 32), workers left at the
launcher's 10. Conditions: `conditions-stutter-staging128.txt`; full log
`stutter-staging128.stdout`; the drive alone `stutter-staging128-drive.stdout` (16:25:40–16:29:05, the
owner then waited at the spot and those minutes are not part of the arm); record `stutter-staging128`.

## The comparison, normalised

The three arms cannot be compared on wall-clock windows — each drive produces a different amount of
deep queue. The common measure is the seconds where **every worker is busy**, which is the read path at
its limit in each run:

| arm | full-busy seconds | over | read | **rate** | per worker | median queue |
|---|---|---|---|---|---|---|
| 10 workers, 32 MiB | 51 | 56 s | 2,807 MB | **50 MB/s** | 5.2 MB/s | 362 |
| 16 workers, 32 MiB | 45 | 55 s | 2,754 MB | **50 MB/s** | 3.3 MB/s | 351 |
| 10 workers, 128 MiB | 46 | 52 s | 2,753 MB | **53 MB/s** | 5.5 MB/s | 347 |

**Read size is not the lever either.** Four times the staging buffer moves the rate by 6%, inside the
noise of three drives. With the pool arm (10 vs 16 workers, also flat) that is two independent controls
held constant: the layer reads at ~50 MB/s of source whatever the pool size and whatever the read size,
on a device measured at 520 MB/s sequential.

The staging arm did queue deeper than the others (3,243 waiting against the baseline's 1,354) and the
frame rate fell further (6.2 fps at 16:27:19, 10,010 draws), but the rate it drained at was the same.

## Drive statistics (the trimmed window)

22 samples, median 36.05 ms / 27.8 fps, p90 90.1 ms, worst frame 5,312 ms, 7 samples and 7 intervals
over 60 ms. The frame-rate samples under 28 fps: 11.1, 6.2, 7.2, 11.3 around 16:27:15–31 (the
arrival), then 13.8, 16.3, 9.8, 16.8, 19.0 through 16:28:44.

## The one thing this arm cannot claim

`LARP_DSTORAGE_STAGING_MB` is applied inside `set_staging_buffer_size` (`dstorage.rs:245-249`) and the
effective value is logged at **debug** only (`tracing::debug!`). Nothing in a release log says whether
the title's request was replaced. The switch is read from the environment at the first call and clamped
to 16–512 MiB, and the code path runs on every dstorage initialisation, so it almost certainly took —
but "almost certainly" is not a measurement, and an arm whose switch cannot be seen should not be
recorded as a clean negative.

**Fix for the next build:** put the effective staging size and the worker count on the pool's existing
INFO line at start, beside the queue figures. One line, no cost, and then every arm of this kind is
self-describing.

## What the three arms together say

- Pool size: not the cap (10 → 16, flat at ~50 MB/s, per worker halved).
- Read size: not the cap (32 → 128 MiB, flat).
- Device: 520 MB/s sequential, ~10% of it used.
- Therefore the cost is **per call and independent of both its size and the pool's width**:
  decompression, a serialisation in the read path, or the title's own submission pattern. The release
  line cannot separate those three; the diagnostics build's per-phase read figures are the next
  instrument, not another switch.

## Next

1. Instrument, then arm: the diagnostics build's dstorage per-phase numbers (or a release line carrying
   the phase split), then one drive on it. This is the only remaining way to separate read from
   decompress from landing.
2. `LARP_KEPT_MIPS_MB=1024` stays queued: the store is at its 512 MiB ceiling and evicting 28–41 a
   frame, so it can move read traffic independently of these three controls.
