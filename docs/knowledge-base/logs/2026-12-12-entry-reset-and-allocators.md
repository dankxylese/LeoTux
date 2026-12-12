# The spike, named and halved — entry clears, the stock control, and the allocator policy (2026-12-12)

Resumed from `2026-12-11-stutter-handoff.md`. Seven runs, four lanes, one wrong turn, and the
stutter's mechanism finally measured rather than inferred. Best run of the night is
`alloc-fix-1` (below) and `best-run` now points at its build.

## What the runs decided

| run | what it asked | what it answered |
|---|---|---|
| `stutter-mips1024 (entry)` | is the 25–34 fps floor ours? | **No.** The card is 93.5 % busy median in-world (`gpu_busy_percent` sampled independently agrees). The floor is pixels. |
| `play-1212d-stock` | are we behind stock `645cc19`? | **No.** Stock 24.1 fps median on a *denser* route (7,592 draws) against our 26.0 (5,400). Level, not a regression. |
| `entry-clears` | are the forced zero-fill clears the entry spike? | **No.** The entry flushes **2,259 clears of 178.39 MB in one `ExecuteCommandLists`, costing 29 ms** — 178 MB at ~6 GB/s. Real, bounded, not a second. |
| `entry-named` | 36 min through the city | One 1,272 ms `list.Reset (inside an open)`; **no entry spike** with `ce8bda10` in the build |
| `alloc-fix-1` | does the allocator policy remove it? | **Rare, not gone.** 2 h, 1,511 in-world samples, **median 31.0 ms / 32.2 fps**, p1 17.6, 8 samples under 15 fps — and one 1,355.7 ms reset in two hours. |

FSR at 0.6667 was also run (`play-1212b`) and is closed: the log proves it engaged
(`max_render=2560x1440 max_upscale=3840x2160`) and the GPU's graphics-queue time did not move
(32 ms against 28–34 native), because the card's cost is not render-resolution-bound. Upscaler back
to `off`, and FSR stays off.

## The mechanism, with the line that names it

```
02:02:45 stall: no frame begun for 1 s (frame 61890); the submitting thread is preparing a
         submission (of 32 lists) for 1236.9 ms
02:02:45 cardcalls: 3 slow of 23,886 calls, the longest 1236.3 ms (list.Reset (inside an open))
02:02:45 submitzones: ... 43.06 ms in all of them        (the stages do not contain the wait)
```

`list.Reset(allocator, None)` (`allocators.rs`) is a D3D12 list Reset, which in vkd3d-proton 3.2
takes a command buffer from the allocator's pool and, when the pool's `recycled` set is empty,
makes the driver allocate on a pool whose command stream is still on the card. With vkd3d 3.2
having no submission backpressure, that lands on the title's thread as a wait for the drain — the
1.2–2 s the record has carried since the beginning (1,970 / 1,061 / 852 / 666 ms are the same event
at different backlog depths). The thread that blocks is a *title* worker (thread 584,
`larp-image.dll+0x2215ea0`, priority 9 base 1) calling into us — which is also why the audio
crackles when it happens: it is the engine that stops, not only the renderer.

The `clears` dig's other half — `vkd3d_memory_transfer_queue_flush` — is measured and dismissed:
K peaks at 2,346 clears and the flush costs a frame's worth (29 ms), not a second.

## The allocator policy, and what it did not fix

`lane/allocator-nonblocking` (merged, `96f287d9` + the compile fix `b89d7b8f`): an open prefers a
pool whose lists have all landed and resets it at claim, grows past the caps (8 direct / 4 copy a
thread, 64 alive) rather than sharing, and counts any wait that remains. It cut the frequency hard
(one 1.36 s reset in two hours, median up from 29.4 to 32.2 fps) but its premise does not hold at
this title's demand:

```
command allocators an open ...: 230.1 opens a frame, 0.53 onto one whose lists had all landed,
11.9 onto one taken for the open (all past the caps), 218.0 onto one whose lists may still be on
the card (expected 0)
```

**218 of 230 opens a frame still hand a pool that may be on the card**, because the title records
~230 command lists a frame and they land two to three frames later — the caps are an order of
magnitude under the demand. That is the next session's main job, and it is a decision, not a tweak:
size the supply to the demand (allocate on landing, recycle on landing, with a measured memory
ceiling) or attack the 230-list demand itself.

## Also measured, also closed

- **Memory.** Our process is 7.0 GB host (RSS + swap) in-world: the title's own ~5–6 GB, host
  copies of title buffers 1,100 MB, allocator slack ~0.8 GB; **instrumentation is under 1 MB**, and
  the copy policy is byte-identical in stock, `larp-amd` and `vodka`. There was no layer-side
  memory fault: the box had **baloo_file holding 6.8 GB with 6.5 GB of it in swap** and a 13 GB
  index file. Disabled for play (`balooctl6 disable`), and swap use fell from 10.6 to 9.9 GB at once.
- **The two code suspicions were settled by dig, not by guess**: allocator reuse is *correct*
  (`claim` plus lease-drop ordering), and `copyback::behind`'s O(n²) is ~50 µs at n = 82 — the
  332 ms it was blamed for belongs to a 390 ms `list.Reset` in the same second.
- **Upstream** is at `830542b0` (1,076 commits past base). Taken today: `ce8bda10` (table-constant
  fill batching) and `447b9cb1` (a dstorage handle per worker, behind
  `LARP_DSTORAGE_SEEK_PENALTY=auto|none|seek`). Queued: `LARP_SUBMIT_AHEAD` (open PR #5706).

## Instruments added

- `crate::clears` — what we hand vkd3d, what it must clear, and **the most clears one
  `ExecuteCommandLists` flushed** (the figure nothing in the tree had).
- `cardcalls` now counts `list.Reset` as a call (it was excluded by design) and **names the slow
  one**: object, queue, thread, and whether that thread held the submission lock.
- `allocators` prints its opens by kind — landed, past the caps, or shared onto a pool that may be
  on the card — so the next fix can be read, not argued.

## The gate

`cargo check --tests` and `--features diagnostics` clean; the Wine gate over this session's merges:
**`larp-gpu` 665 passed / 0 failed / 35 ignored**, **`larp-hle` 374 passed / 0 failed / 8 ignored**.
The gate caught one real defect the compiler could not: the `LARP_DSTORAGE_SEEK_PENALTY` test
asserted a trailing space was both accepted (`" none\n"`) and refused (`"seek "`). The parser trims,
which is what an environment variable with a stray newline needs; the refused list named the wrong
word, and that is what was fixed — the arm's grammar did not change.

## Next

1. **Allocator supply vs demand** (main priority): no open may hand a pool that may be on the card.
2. An audio-deadline instrument (max gap between feeds, count of late ones) — the owner's report of
   crackle during small stutters is consistent with a blocked title worker, and this would prove it.
3. `LARP_KEPT_MIPS_MB=2048` A/B — the store sat pinned at its 1,024 MiB ceiling all run, dropping
   16.9 then 67 mips a frame.
4. A static-spot fps calibration (stand still, no camera movement) so build-vs-build stops being
   confounded by randomised traffic — the world's peds and cars differ per load.
5. The Wine test gate over this session's merges (`cargo test --no-run` + the gate command), and the
   `larp-hle` half of it, before the next deployment.
