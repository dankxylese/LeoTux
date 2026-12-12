# The world-entry burst — what the instruments say (2026-12-12)

From `stutter-mips1024`'s entry window (23:42:29–23:42:45), the only run whose entry is clean in the log
because the cache arm left the instrument lines untouched. The five seconds that matter:

| second | fps | draws | the layer's own calls | what dominated |
|---|---|---|---|---|
| 23:42:31 | 10.2 | 2,874 | 41.9 calls, 9.65 ms a frame, longest 40.6 ms (`list.Close`) | streaming: 2,150 reads / 162 MB in 2.4 s at 7 MB/s a worker |
| 23:42:37 | **7.4** | 9,544 | **479.7 calls, 145.49 ms a frame**, 1 slow of 6,716, **the longest 1,970.7 ms (`ExecuteCommandLists`)** | one driver call |
| 23:42:43 | 12.7 | 9,893 | 505.8 calls, 190.19 ms a frame, longest 634.3 ms (`list.Close`?) | `inflate` 13.9 s of 16.2 s, **18,132 µs a read** (against 400–1,400 later) |
| 23:42:49 | 23.0 | 1,120 | 478 calls, 3.70 ms | recovered |
| 23:42:54–23:43:24 | 25–34 | 5–8 k | 480–511 calls, 3.5–10 ms | normal |

So the entry burst is **two things stacked**, and neither is the read path we spent the night on:

1. **A single `ExecuteCommandLists` of 1.97 s** — `framewaits` names it (`ExecuteCommandLists 73.36 ms a
   frame (8.0 calls, the longest 1,973.19 ms)`) and `cardcalls` counts it as the one slow call in 6,716.
   A 299 ms `present` in the same window is the same class. That is driver-side work inside our call,
   not ours: the layer is between lists (`cardzones`: "a submission not yet sent") and nothing is being
   compiled by us ("0 without a host pipeline, 0 being made").
2. **A decompression surge**: 18 ms per inflated read at 23:42:43 against 0.4–1.4 ms once the area is
   loaded — the area's data arriving at once, 60–160 MB a second through ten workers.

## What is ruled out

- **Our pipeline creation**: `0 being made` in the same frames.
- **A cold Mesa shader cache**: `~/.cache/mesa_shader_cache` is live (29,535 files touched today, its
  `00/` directory written during this very run), so RADV is caching and reusing what it compiles.
- **The read path's own cost**: the phases line prices it at 2.1–11 ms a read here, and the whole night's
  four arms showed that making it cheaper does not move a frame.

## The experiment that separates the two

The question is whether the 1.97 s `ExecuteCommandLists` is **first-use** (compiled or created once per
process, gone on a second visit) or **scene-load** (it comes back every time the area streams in). One
drive answers it and needs no build: enter the area, leave it, come back, and read the two entries in the
same log. If the second entry is clean, the burst is first-use work and the fix is a warm pass (the
launcher already has `--warm`); if it returns, the cost is the area's own data arriving and the levers are
the ones already measured — the store, the read path, or memory.

## For the record, on this run

`cardcalls` earned its keep here: the whole entry burst is one line of it — *1 slow of 6,716 calls, the
longest 1,970.7 ms (ExecuteCommandLists)* — and without that counter the burst would have looked like
"the layer is slow" rather than "one driver call took two seconds".

## The double-entry run (`entry-twice`, 2026-12-12 00:00) — the owner's answer, and the numbers

The owner drove in, out and back, and reports: **"a long stutter in the same place 2 times, initially and
when I came back — it's now one sharp spike instead of a long time at 15 fps."**

The log agrees, and refines the diagnosis:

| visit | frame | the layer's calls |
|---|---|---|
| first entry, 23:57:39 | **744.8 ms** (1.3 fps, 757 draws) | `ExecuteCommandLists` 35.67 ms a frame over 4 calls, longest **120.6 ms** |
| back in the area, 23:58:36 | 153.9 ms (6.5 fps, 8,019 draws) | **0 slow calls of 8,022**, longest 4.8 ms; reads 975–1,498 µs, inflate 2.5–2.6 ms a read |
| late, 00:00:40 | 58.7 ms (17.0 fps) | `ExecuteCommandLists` 24.01 ms a frame over 8 calls, longest **1,069.4 ms**; `cardcalls` in the same second: 0 slow of 9,037 |

So the burst **does repeat per entry** — it is not first-use work that a warm pass would absorb, the
hypothesis this run was built to test is refuted — and its shape is now **one long `ExecuteCommandLists`**
(0.1–2 s depending on the visit) rather than the old sustained stretch at 15 fps. The 6.5 fps dip in the
middle has **no slow host call at all** and normal read and inflate costs, so that one is the title and the
card, not us.

### What is left, and what it would cost

The spike is inside one submit. Two ways to go at it, in order of how much is known:

1. **Split the entry's large submission** so the cost spreads across frames instead of landing in one
   call — the content at that moment is the area's upload (2,400–3,000 fed-heap copies a frame, ~32 MB,
   coalesced into ~100 blocks) plus the mip sends. Which list carries the spike is not yet known;
   `framewaits` gives the call's length, not the list's contents, so the first step is to instrument the
   split (the `small_send` and `texture_send` parts already exist and this run's lines carry them).
2. **Accept it**: one ~0.1–1 s spike on entering an area, against the sustained 15 fps it used to be, on
   a layer that now also runs the area at 25–34 fps. That is the owner's call, and the register's remaining
   items are all outside the tree.
