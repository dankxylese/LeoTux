# TODO — the queue, true on 2026-12-13

The checklist is [`work-register-2026-12-13.md`](work-register-2026-12-13.md): one row an item, each
with its evidence, its artefact and a status, and the order to run them. This page is the narrative —
what closed, why the open items sit in the order they do, and what would falsify one. Its
predecessor, [`work-register-2026-12-11.md`](work-register-2026-12-11.md), stays as the dated record of
the stutter hunt; its open rows are re-cut here, and the rows it closed are not carried over.

## Where the tree stands

The runtime is larpcity/larp `645cc19` plus our delta, and the policy is cherry-picks, never a base
move ([`2026-12-08-upstream-take.md`](2026-12-08-upstream-take.md)). Master is `4c6bfe5b` (`6a1d0cd1` in
code, this page's own commits on top); the build
any number is judged by is `a03ab279`, which `best-run` points at — `larp-gpu` 720 passed / 0 failed /
35 ignored and `larp-hle` 402 / 0 / 8 under the Wine gate, 1,122 tests.

The best run on this base is `tenlanes-1` (2026-12-13 02:52, `a03ab279`): 364 in-world samples at
**31.1 ms / 32.2 fps** median, 4,777 draws a frame, p90 37.8 ms, p99 42.2, **zero samples over 60 ms**,
and one worst frame of 547.3 ms at world entry. The allocator's share path read 0.0 in all 1,956
windows (218 opens a frame on 2026-12-10), and every late audio take found a **full** ring — the
title's own mixer, not a starved decoder. The tracker's row is the record; the session is
[`logs/2026-12-13-seventeen-lanes-and-the-cap.md`](logs/2026-12-13-seventeen-lanes-and-the-cap.md).

That run's arms are the launcher's defaults since `fccb6756`: `./play.sh --print` composes
`workers=4`, `priority=below`, `mips=2048`, `coalesce=1` and `dedupe=0`. Texture dedupe was **on** in
the run and measured inert, and a mistake in it leaves a stale level on the card rather than costing a
frame, so the owner turned it off the same day (`--set dedupe=1` is the run's arm). `auto` on workers,
priority or mips exports nothing, so `linux/run.sh` and `~/.config/larp/linux.env` choose; the uncapped
scope and the instruments stay the run harness's, not the launcher's. Corrected with it:
`docs/environment-variables.md`, `README.md`, the tracker's rows and `AGENTS.md`'s switch table.

The project directory outside the repository was cut from 142 GB to 52 GB that day and is mapped in
`../NOTES.md` — the repository, the evidence the tracker cites, the live `LARP_HOME`, the gate's
prefix, and one clean clone per upstream (`larp/` `462460c0`, `larp-amd/` `3b762b7`, `vodka/`
`ad61e45`). What went and why is the second half of
[`logs/2026-12-13-launcher-defaults-and-the-cleanup.md`](logs/2026-12-13-launcher-defaults-and-the-cleanup.md).

## What closed since the last rewrite

**The allocator supply, both halves** (master `37f5a071` and `b29ad755`, merged by hand). The ceiling
is sized to the lists in flight — 588 opens a frame, the run's own peak, times three frames in flight
— with an exact alive count, the per-thread caps gone and an open served from the thread's kept stock.
The demand side proved the 230 lists cannot be merged (95 % are the title's own, one host list each,
and a closed D3D12 list cannot be concatenated), so "lazy open" is the only remaining lever there and
it is priced, not built. Records: [`logs/2026-12-12-lane-alloc-supply.md`](logs/2026-12-12-lane-alloc-supply.md)
and [`logs/2026-12-12-lane-alloc-demand.md`](logs/2026-12-12-lane-alloc-demand.md).

**The cull and read-path stutter programme — S1, S2 and S3 are all answered.** S1 closed at the
variable level on 2026-12-06 (three runs, zero samples over 60 ms, the tail one frame of 0.5–1.1 s); S2
answered that nothing is missing from the pipeline cache — every graphics pipeline is created from its
blob at its first draw, which is why the entry frame carries it, and `LARP_PIPELINE_WAIT_MS` now bounds
every ask (`=0` restores the old wait for an A/B) so a 690 ms driver create costs a missing effect
instead of a frozen frame. S3's answer is the 2026-12-11/12 runs: the layer's dstorage path was reading
~50 MB/s of source off a device that does 520 MB/s, per call and not per byte, and the workers sat in
kernel `D` at 4 % CPU; moving the title's data to a second SSD bought +78 % on the median and left the
class intact; the pool width, the priority, libdeflate and mimalloc were each measured and each is not
the wall, and the read size's only arm was **void** (the launcher already set 128 MiB, so both arms ran
128) — it is still unread, parked with the worker-count row. What was left of that family was the
process's own memory, and it was the
cgroup. `docs/knowledge-base/2026-12-06-s2-pipeline-coverage.md` holds S2;
[`logs/2026-12-11-stutter-handoff.md`](logs/2026-12-11-stutter-handoff.md) the night's evidence.

**F3's long-run stability** (done 2026-12-10, and confirmed twice since): 4h17m, 1,379 in-world
samples, VRAM flat, RSS plateaued, the last twenty minutes better than the first, and it ended on
Wine's X11 RandR query rather than a layer fault. `fourlanes-2` (2h45m) and `eightlanes-2` (2h30m)
carry on the same line. Keep the output configuration stable for a long run.

**The launcher is the reference configuration** (`e4270bc5` RED with 18 of its 104 self-checks failing,
`fccb6756` GREEN at 104 ok) — the five keys above, validated on load, in the menu, in `--show` and in
the composed environment. The verifier's five findings were fixed in the same batch, and the trap they
found is written down: `mips=auto` is not the card-derived ceiling on this install, because
`~/.config/larp/linux.env` decides first.

**The memory-cgroup family was ours.** Every run before `ninelanes-2` was launched from a Hermes
background scope with `memory.max = 4 GiB`; the process sat at the cap with 5.7 GB in swap and 773,239
reclaim events, which is where 14,000 major faults a second, PSI 21 % and all of what the logs called
"the memory family" came from. Uncapped, swap is 0, PSI 1 %, and the tails went with it: `ninelanes-2`
was the first run with zero samples over 60 ms. `launch-run.sh` and the sampler now name the scope, and
the layer's RAM gates read the cgroup limit (`LARP_MEMORY_LIMIT_MB`).

## Open, in the order the owner will take them

1. **A proof run of the launcher's defaults** — `launcher-defaults-1`, no build (binary `a03ab279`,
   launcher `ec2e655e` plus the dedupe default), green-lit by the owner on 2026-12-13. It is the
   launcher's own claims read back from a log: the pool's start line (four workers, priority `below`,
   and the per-worker handle SSD detection now gives it), the mip store's line at `mb=2048`, the
   coalescing line and the dedupe line, against `./play.sh --show`. **Falsifier: any line disagrees**
   with `--show` — that is a launcher defect, not a run result, and it is fixed before anything else
   here is measured. Nothing has been launched with the composed command yet.

2. **`LARP_KEEP_WORLD_LOAD=1`** — `keep-world-load-1`, switch only, same binary. The world's own load
   creates pipelines that nothing asks for yet, which are made and released or skipped, and the world's
   first frames make them again at their draws. The switch keeps up to 256 of them. It has been run
   twice before, on 2026-12-08 at `cd6c9620`: 217 of 256 kept, 28.5 and 28.4 ms median, the entry
   interval not the worst in one and the worst in the other, no interval over 600 ms. On today's base,
   against a 547.3 ms entry frame, it has not been read. **What the run reads:** the entry frame, the
   first in-world seconds, and RSS/VRAM against `launcher-defaults-1`; the risk is the eight pipeline
   workers competing with the four dstorage workers for the same cores at entry.

3. **Warm on create for area loads** — the cheapest fix for the remaining first-use waits, priced but
   not built. Today a pipeline the title creates during a load is queued unless it was warmed from a
   blob and released (`queue_skips_warmed`), which is exactly the interior's case; the change is to
   queue a warmed-and-released pipeline when the title creates it inside a load window. **~5 lines in
   `crates/larp-gpu/src/pipeline/make.rs`, one counter, no new switch.** Price, risk and what a run
   would read: `../run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a. It is the item that needs no
   game run to write, only one to judge.

4. **The world-entry frame as a split** — 547.3 ms in `tenlanes-1`, 435.9 ms in `ninelanes-2`, textures
   and pipeline creates together, and never measured as a split. The only per-second read of an entry
   window in the tree is [`logs/2026-12-12-entry-burst.md`](logs/2026-12-12-entry-burst.md)
   (`stutter-mips1024`'s window: one `ExecuteCommandLists` of 1,970.7 ms, the feed's inflate at
   18,132 µs a read for one second, and recovered by the fourth sampled second). What is owed is the
   frame line's own preparing/copies split beside the maker-gap six-interval split at that second, so
   the entry can be attributed to sends, creates or the title's own submission. No build needed if the
   run carries the switches the instruments already have.

5. **The per-copy floor** — `copies` 1.15 ms a frame in the best run, of which `/emit` 0.85: **4,302
   `CopyBufferRegion` calls at 1.61 µs each**, the driver's own cost. Halving it means emitting fewer
   fed-heap pieces, which is a change upstream of us, so the next step is a dig and not a patch: what
   decides the 4,302, and whether the feed can be merged before it reaches the copy loop. It is also
   the only CPU of ours large enough to matter for the audio crackle.

6. **`LARP_AUDIO_LOCK=1`** — `audio-lock-1`, switch only. The switch locks the APU heap pages (XMA
   input and rings, up to 1 GiB) in the working set so a burst of new voices does not wait on pages a
   long session paged out. The crackle's measured shape says the mixer is absent rather than the
   decoder starved, and Wine maps anything at or above normal to nice 0, so no priority switch of ours
   can reach thread 484 — the lock is the remaining layer-side lever and it is cheap to read.
   **What the run reads:** `late`, the ring's blocks at a late take (today 23 of 23 — full), and the
   crackle by ear, against `launcher-defaults-1`.

7. **The three upstream scouts' findings.** No scout has read anything since 2026-12-11 for `larp`
   (`94d17b1`), 2026-12-08 for `larp-amd` (`6b5c936`) and 2026-12-11 for `vodka` (`8c65543`); the
   clones are now at `462460c0`, `3b762b7` and `ad61e45`, and a clone moves a head without reading it.
   Known-unread: larp's `2e1e205` (staging clamp), `58a733c` (only if we ever set `lod_scale`),
   `fdfe2bd`'s blobs/build half, and `e33e369` (descriptor stage-table sweep — after a
   descriptor-heavy baseline, not before); larp-amd's three correctness items (view-heap size, 64-lane
   compute programs, BVH atomic UAV fences) with 223 commits of its own, parked behind the read path
   until now; vodka's warm pipeline manifest and preload scaling. The two takes that came from vodka —
   libdeflate and mimalloc — both measured worse than the default and both were reverted, so a scout
   now reads for correctness and for the entry frame, not for the read path. Refresh commands and the
   last-scouted table are in `../NOTES.md`; the tracker's *Upstream watch* row is updated in the same
   pass, as `../NOTES.md` asks.

## Parked, with the reason

Frame generation stays off (FSR FG works and shows artifacts on quick camera moves; revisit when
upstream or `larp-amd` fixes them). The `larp-amd` correctness picks stay parked until the entry work
is done — on a 7900 XTX they are the ones that matter, and none of them touches a frame time. The warm
pipeline manifest from vodka is parked behind item 3, which is the cheaper half of the same idea.
`LARP_PIPELINE_WAIT_MS` is settled at 8 and is not an arm to revisit except as item 4's control. Two
rows of `../run-dirs/fleet/queue-2026-12-12-end-switches.md` are still unread (the staging size and the
worker count); both were superseded by the supply and the coalescing work and neither prices a frame.

## Instruments owed a reading

`LARP_UNDECLARED` has never had a subject (the one scene it ran in made no undeclared write), and it
is the sweep that would catch a card copy landing outside its declared ranges. `LARP_SAFECOPY_SPLIT`'s
in-place/kernel split has likewise never printed in a recorded run. Both are default-off, both cost a
switch and no build, and both ride any profile run that carries the other instruments.

## Closed by the model change

T004, T008, T010, T011, T017, T019, T028, T034–T043, T046 and T047 — the guard/copy economy, the
readiness gate, the write journal, the CBV rescue at source, the ledger and the card-step copies — all
closed with the rebase to larp, and none of them can be re-opened on a counter this base shows. The
decision, the comparison that made it and the list of what carried over are
[`2026-12-06-rebase-to-larp.md`](2026-12-06-rebase-to-larp.md); their code and evidence are on
`old-leotux-base`.
