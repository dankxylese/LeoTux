# Run `stutter-allin` — every shipped fix in one binary (2026-12-11/12)

Master `586c6024` (four-class scheduler `56ddf359`, store free-space guard `51f26af3`, allocator
thread-affinity `6ca2df9e`, mimalloc `5a94f96b`, libdeflate `75e4099d`), `larp.exe` `ecb738c0…`
(`bin/larp-2026-12-12-allin.exe`). Switches `LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1`;
`LARP_INFLATE` and the allocator at their defaults. Log `stutter-allin.stdout`, probes
`threads-stutter-allin.log` and `io-stutter-allin.csv` (both started at launch; the disk sampler's
interval bug fixed, so its percentages are now real).

Both arms are proven in the log itself:

```
dstorage: zlib streams inflated with libdeflate 1.27 (LARP_INFLATE=zlib for zlib-rs)
dstorage pool start (once a run): … 10 workers …; priority normal (LARP_DSTORAGE_PRIORITY)
```

## What it did to the floor

| run | samples | min | p10 | median | max | µs a read | `read` % | `inflate` % | occupancy | worker CPU |
|---|---|---|---|---|---|---|---|---|---|---|
| `stutter-sda` (below) | 12 | 14.5 | 16.8 | **27.9** | 40.3 | 3,002 | 58 | 29 | 0.29 | 4 % |
| `stutter-prio` (normal) | 20 | 4.1 | 13.9 | 24.8 | 46.7 | **1,718** | 47 | 32 | 0.26 | 5 % |
| **`stutter-allin`** | 16 | 9.0 | 9.5 | 25.6 | **49.2** | 2,707 | 62 | 25 | 0.43 | 5 % |

**No win at the floor.** The ceiling is the best of the three (49.2 fps) and the median is between the
other two, but p10 and the worst sample are worse than the plain `below` run on this device. The owner
drove it and called it "better, but still stuttered" — the frame distribution supports "still stutters"
and does not support "better" beyond the top end.

## Why the comparison cannot settle it, and what can

These are three hand-driven routes of different length and content (12, 20 and 16 in-world samples of a
scene that streams), so the fps columns are not comparable. The per-read and phase columns are less
route-dependent but still scene-dependent: `us a read` 2,707 here against 1,718 in `stutter-prio` says
this route asked for bigger, harder reads, not that the stack is slower.

`libdeflate` in particular is **not measurable from these runs** — its share fell 32 %→25 % while the
absolute inflate per read rose (551 µs → 677 µs), which is what a different scene looks like, not what a
faster decompressor looks like. The clean test needs no rebuild: **`LARP_INFLATE=zlib` against the
default, same binary, back to back on the same route** — the INFO line proves the arm, and the `inflate`
row gives the answer. Same for mimalloc, whose two binaries are already built
(`bin/larp-2026-12-12-allin.exe` with it, `bin/larp-2026-12-11-allin-system.exe` without).

## What the floor looks like now

At the worst second (22:37:12, 9.0 fps): occupancy 0.57, 2,021 reads/s, `read` 3,396 ms and `inflate`
5,749 ms of the ten workers' second; process 5.9 of 16 cores; the `dstorage` threads in `D` with 1,252
voluntary and 1,081 **involuntary** switches that second. The disk sampler across the run: `sda`
**55 % busy on average** (max 7,720 reads/s, 281 MB/s), queue up to 12.

So the device is busy but not pinned, the workers are blocked and preempted, and the process has cores to
spare. Nothing in that shape is addressed by the five changes; they were the right fixes for the things
they fix (a starved pool, an unfair queue, a store that fills a drive), and the stutter survived them.

## The candidate the data now points at

Memory. Swap has held 17.1–17.6 GB through every run tonight, `avail` hovers at 19–20 GB, and the
seconds at the floor are the ones with the title asleep (`Sleep(1000)`, `Sleep(16)`), the copy storm
(2,400–3,000 fed-heap copies a frame) and `D`-state workers at once. A 25 GB title on 31 GB with a 209 GB
archive competing for page cache is a working set that does not fit; the next honest experiment is not
another switch but a memory one — more RAM, or a title configuration that asks for less (the store's
ceiling, the pipeline cache), with `swapin`/`majflt` read beside the frame line.

## Verdict

Keep the stack — every piece is a correct fix and the gate is green (`larp-hle` 359/0/8, `larp-gpu`
637/0/34, `larp-deflate` 4/0) — and stop expecting the floor to move from layer-side work alone. The next
session's first arms are the two same-binary A/Bs (`LARP_INFLATE=zlib`, the system-allocator binary) to
settle what the two VODKA leads actually buy, and then the memory question, which is the user's.
