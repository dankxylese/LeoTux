# Run `stutter-instr-1` — the four instruments, one capture (2026-12-11)

Master `5aaf8f83`, release build, `larp.exe` SHA-256
`350d615d9f8bfed9d177e74932c2549054c50c07cfd80ab24bff6865ebc9ebac` (18,242,560 B). Switches
`LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1`; the launcher's defaults otherwise. Conditions:
`run-dirs/leotux-645cc19/conditions-stutter-instr-1.txt`; log
`run-dirs/leotux-645cc19/stutter-instr-1.stdout`; record `stutter-instr-1` in `performance.jsonl`.

The owner stood at spawn, took the car, drove to the area that dropped to 15 fps before, and the capture
was ended by `taskkill` on his word (the title was parked; the layer rebuilt its window and exited).
One configuration, one capture, no A/B.

## Summary

88 in-world samples, **median 27.8 ms / 35.95 fps**, mean 37.6, p90 32.7, max sample 564.8 ms;
worst frame 6,309.8 ms (the world-load cluster); 4 samples and 4 intervals over 60 ms. Twelve stall
lines. The four instruments all printed and all named something new.

## What each instrument said

**The parts (`submitzones`).** Two stalls are now named inside the stages that used to be opaque:

```
frame 4624  1092.0 ms preparing, in 'submit: small_send' for 905.6 ms
frame 5218   332.1 ms preparing, in 'submit: preludes / copyback' for 332.1 ms
```

`small_send` has no parts yet — this run is the first time it is named as the *stage* a stall sits in,
and it is 905 ms of a 1,092 ms prepare. `preludes / copyback` is the new part doing exactly what the dig
predicted was possible: the whole 332 ms is `copyback::behind`, not the list tail and not `layouts`.

**The host-call counter (`cardcalls`).** Never the stall, in any second sampled:

```
spawn:        29.0 calls/frame, 0 slow of 1,740 calls, longest 0.0 ms
dense area:  ~715 calls/frame, 0 slow of ~20,000 calls, longest 0.7–8.1 ms
allocators::open ~230 calls/frame, 1.1–1.8 ms; list.Reset 0.75–1.2; list.Close 1.2–1.5
```

So the four suspects the dig left standing (`open`, `Reset`, `Close`, `ExecuteCommandLists`) do not
carry a multi-second stall here. What they do show is volume: **~230 allocator opens a frame** in the
dense area, against 8 in the menu — the `mips`/`preludes` path opens and closes a small list per
texture batch.

**The mip store.** During the drive the store is **full and dropping**:

```
to frame 15011: 6988 kept at the frame (509 MiB of a 512 MiB ceiling), 10.53 dropped a frame (2.02 MiB a frame)
```

The dig's stall was measured at a memory state where the trim could not iterate (5,099 MB used against
a 13.8 GB target, asked saturating to 0). This scene is the opposite: the store sits at its 512 MiB
ceiling and drops ~10 textures a frame, so the trim loop runs here on every keep. The
`LARP_KEPT_MIPS_MB=1024` A/B is live on this save, and the earlier "the trim did not run" reading does
not carry over to it.

**The dstorage line.** The travel class, at 13:33:19–13:33:42, with the frame rate at 19.4 then 13.3 fps:

| second | queue waiting | running | workers busy | read MB | MB/s per worker |
|---|---|---|---|---|---|
| 13:33:10 | 10 | 10 | 10/10 | 16 | 2 |
| 13:33:19 | 226 | 10 | 10/10 | 74 | 6 |
| 13:33:22 | 0 | 0 | 0/10 | 86 | 8 |
| 13:33:29 | 33 | 10 | 10/10 | 133 | 13 |
| 13:33:37 | **710** | 10 | 10/10 | 95 | 8 |
| 13:33:39 | **1,354** | 10 | 10/10 | 49 | 3 |
| 13:33:43 | 0 | 0 | 0/10 | 1 | 0 |

1,989 MB read across those 23 seconds (~86 MB/s), with the queue hundreds and once 1,354 deep and
every worker busy. Then it drains to nothing and the frame rate returns to 36. **The layer's read path
is the limit of the travel class, and it is not the disk's bandwidth**: 10 workers at 5–19 MB/s each is
per-read latency, not 2 GB/s of NVMe. The saturated seconds are 52 of the 427 printed — a minute of the
nine-minute run, all of it in that drive.

**The frame's own split, in the same window.** Total submit stages 5–17 ms on frames of 51–75 ms
(`preparing` 4–17 ms). The other 35–60 ms is not in our submit path — which is what the stall lines
say in words: `between submissions (of 0 lists) for 1212.4 ms`, five of them, with the guards' lock last
taken by a `dstorage N` worker. The title is waiting on streaming.

## The reading

1. **The travel class is the dstorage read path saturated, not the submit path and not the title's
   draws.** Deep queue, all workers busy, ~86 MB/s aggregate, and the submit stages under 20 ms in the
   same seconds. This closes S3's question with a measured answer instead of the dig's hypothesis.
2. **The per-worker rate says where inside the read path.** 10 workers x 5–19 MB/s is a per-read cost
   (open, seek, decompress, or a serialised scheduler), not a bandwidth ceiling. The next arm raises
   `LARP_DSTORAGE_WORKERS` (10 -> 16, or 8/10/16): aggregate scaling with the count means the pool is
   the cap; a per-worker rate halving with the count unchanged means the disk.
3. **The car burst is `small_send`.** 905.6 ms inside a 1,092 ms prepare. That stage has no parts; it is
   the next split, not another switch.
4. **`preludes / copyback` is a real 332 ms**, so `copyback::behind`'s O(n^2) dedupe is a suspect worth
   its own look, not just a tail.
5. **The store is at its ceiling with ~10 drops a frame on this save**, so the trim is a live cost here
   even though it was not measurable in the dig's scene.
6. The four host calls are exonerated for these stalls by measurement, not by argument: 0 slow calls of
   ~20,000 in every second sampled, longest 8.1 ms.

## Not read here

- No A/B, so nothing about coalescing or RT.
- The 6,309.8 ms worst frame is in the world-load cluster before the drive; it is a first-use number of
  this scene, not a travel number.
- The instrument lines are the release build's; a diagnostics build prints the same figures twice with
  different units (MiB here, decimal MB on `texsend`'s counts line).

## Next

1. `LARP_DSTORAGE_WORKERS` 10 vs 16, same save and route, `LARP_STORE_STATS=1` — the scaling decides
   pool vs disk. One launch, own green light.
2. `LARP_KEPT_MIPS_MB=1024` on the same route — the store is full and dropping, so it can move here.
3. Parts for `small_send` (905 ms un-attributed in the car burst).
4. The verifier findings on the four lanes (the `on_second` guard, `cardcalls`' total and longest-kind,
   `mipstore`'s reading rule) — a code lane, not a run.
