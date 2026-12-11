# Run `stutter-workers16` — the pool A/B (2026-12-11)

Same binary as `stutter-instr-1` (master `5aaf8f83`, `larp.exe` SHA-256 `350d615d…`), same save, same
switches (`LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1`). **One change:
`LARP_DSTORAGE_WORKERS=16`** against the launcher's default of 10 (`linux/run.sh:179-181`, `nproc*2/3`
clamped 4..16). Conditions: `run-dirs/leotux-645cc19/conditions-stutter-workers16.txt`; log
`stutter-workers16.stdout`; record `stutter-workers16`.

The owner drove the same route; the frame rate fell as he arrived and was back at 30+ five seconds
later. Capture ended by `taskkill` on his word.

## The A/B

Same route, the burst on arrival at the slow area:

| | baseline, 10 workers | this arm, 16 workers |
|---|---|---|
| window | 13:33:19–13:33:42 | 16:12:52–16:13:15 |
| seconds | 23 | 22 |
| read in the window | 1,989 MB | 1,715 MB |
| **aggregate** | **83 MB/s** | **71 MB/s** |
| mean per worker | 8.1 MB/s | 4.4 MB/s |
| mean workers busy | 5.1 of 10 | 12.0 of 16 |
| deepest queue | 1,354 waiting | 934 waiting |
| busiest second | 187 MB | 102 MB |
| frame rate in the window | 19.4 → 13.3 fps | 23.8 → 15.2 → 12.0 → 9.1 fps |
| back at 30+ fps | ~24 s after the fall | ~5 s after the fall |

**The aggregate did not rise; the per-worker rate halved.** 1.6× the workers bought nothing: the
throughput is set downstream of the pool, not by how many jobs the layer runs at once. The recovery
difference is real in the log (the arm's window ends as abruptly) but the queue window is the same
length, so it is the route and where the reads land, not the extra workers.

## What the device can do

The title's data is on a Samsung 870 EVO 1 TB (`/dev/sdd`, SATA):

```
dd if=levels.rpf of=/dev/null bs=1M count=1200 iflag=direct
1,258,291,200 bytes in 2.42 s -> 520 MB/s
```

520 MB/s sequential, against 71–83 MB/s of aggregate source reads during the bursts. So the disk's
bandwidth is not the wall either: the reads are **per-call cost** — small reads, or decompression, or
something serialised in the read path — not a bandwidth ceiling.

## What the instruments added in this run

- **The parts, two levels deep, with the whole carried:** `in 'submit: texture_send / mips / send' for
  1196.4 ms, texture_send 1196.4 ms in all of it` — the split from L1 naming a stage and the parent's
  figure surviving the nesting.
- **The submit path in the travel window is 10.5–40.2 ms** of frames that are 42–110 ms: the rest of
  the frame is the title waiting, as the stall lines say (`between submissions (of 0 lists)`).
- **`cardcalls`:** 237 `allocators::open` a frame, 3.55 ms a frame, **0 slow of 24,994**, longest
  1.6 ms (`ExecuteCommandLists`). With 16 workers the opens per frame are unchanged — they are the
  texture send's own lists, not the pool's.
- **The mip store is now churning:** 3,405–4,095 kept of a 512 MiB ceiling, **28–41 dropped a frame**
  (against 10.5 in the baseline). With more reads arriving, more textures pass through the store and
  more evict; if the store's evictions cause re-reads, it feeds back into the same queue.

## The reading

1. **`LARP_DSTORAGE_WORKERS` is not the lever.** 10 and 16 give the same aggregate (83 vs 71 MB/s,
   inside the noise of two different drives through the same area), while per-worker halves. Scaling
   the pool further would cost CPU and buy nothing.
2. **The device is not the bandwidth wall** (520 MB/s sequential against ~75 MB/s used), so the next
   question is the **size and cost of one read**, not the size of the pool.
3. **The store is at its ceiling and evicting 28–41 textures a frame** in the same window — a second,
   independent way to cut read traffic, and now a measurable one.
4. The submit path stayed small throughout the travel window; nothing here reopens `mips`, `preludes`
   or the four host calls as travel-class causes.

## Next

1. `LARP_DSTORAGE_STAGING_MB` 32 vs 128, same route: a bigger read per call. If per-worker MB/s rises
   with the read size, the reads were too small (and the fix is the read shape); if it does not, the
   cost is per call regardless of size (decompression, or our scheduler) and the diagnostics build's
   per-phase figures are the next instrument.
2. `LARP_KEPT_MIPS_MB=1024` on the same route: the store is full and evicting heavily, and every
   eviction is a texture the title may ask for again.
3. Neither needs a rebuild — same binary, `LARP_STORE_STATS=1`, one driving session each.

## Not read here

- No diagnostics build, so no per-phase read timing; the release line cannot separate read from
  decompression from landing.
- The run is shorter than the baseline (4.5 against 9.5 minutes) and the route was driven once, so
  the fps medians of the two runs are not comparable (30.4 vs 27.8 ms) — only the burst windows are.
