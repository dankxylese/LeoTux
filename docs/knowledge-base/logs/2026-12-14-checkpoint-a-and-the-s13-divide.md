# Checkpoint A, and the divide that found s13 (2026-12-14)

The first run on the sixteen-lane batch, and then a visual regression the owner found while driving it,
divided in five arms the same afternoon. Nothing here is a plan; `pass-name-1` is in the store and the
tracker, the four divide arms are diagnostic and their evidence is the owner's eye at one save, and the
fix is a lane of its own.

## The run

`pass-name-1`, master `ed8fa207`, binary `ec8d5981…`, the launcher defaults plus `LARP_PASS_NAME` and the
usual instruments, an uncapped unit, the memory sampler beside it. The owner drove the prologue, an
interior and the dense area; there was no timer (the pipeline cache recompiles on the first launch after
s6, and the owner asked for the clock to be the route, not a stopwatch).

- 87 in-world samples, 435 s of them, 12,677 frames counted: median **35.4 ms / 28.3 fps**, p90 43.5,
  max 53.3, **zero samples over 60 ms**, worst single frame 262.9 ms, at a median 6,587 draws.
- preparing 5.2 ms, copies 0.2 ms, on the GPU 3.1 ms.
- **s24's line named the dense pass**: `pixel 4a399c417a239bc8`, 5.762 ms a frame at 109 indirect draws —
  the program `launcher-defaults-2` measured at 15.5 ms of its 43.6 ms frame, now named in the log.
- **the read path reads 377 µs a read** (median of the 160 windows with 500 reads or more; max 1,373)
  against `stutter-phases`' 2,649 µs and the 110–142 µs quiet floor. S1's repair moved the figure; it is
  not at the floor, and the reading is on a different route than the baseline was taken on.
- **s16's hold line never printed**, which is what a good run does.

## The divide, five arms in one afternoon

The owner reported, in the world: the shadow overlay on characters' clothes and the reflections on cars
and puddles are hazy, broken and updating continuously, smearing past the silhouette; base texturing and
the buildings' sun shadows are fine. Each arm below is one build (1m37s–1m40s, warm `target/`) and one
look at the same save.

| arm | build | verdict |
|---|---|---|
| `pass-name-1` | `ed8fa207`, barrier merge on | broken |
| `barrier-merge-off-1` | same, `LARP_BARRIER_MERGE=0` | broken → s17 exonerated |
| `prebatch-1` | `a03ab279`, no sixteen lanes | **clean** → the regression is from the batch |
| `nos6-1` | `ed8fa207` with s6 (`166e2648`) reverted | broken → s6 exonerated |
| `nos6-nos13-1` | same, with s13 (`356f2cec`) reverted too | **clean** → **s13 is the defect** |

s13's removal is the only difference between the fourth and fifth arms, so the attribution does not
depend on s6's absence. The direct "s13 only" arm was attempted and refused by git — s13's revert
conflicts with s6's later edits in `crates/larp-shader/src/emit/lower.rs` — which is why the arm is cut
from the no-s6 base.

## Why s13, and what the owner's description added

The lane's own §4 risk note named the mechanism before the run did: *"A heap-indexed constant buffer read
now takes `cbufferLoadLegacy` on a heap slot that the host's heap pass does not necessarily make:
`note_buffer` keeps `View::Constant` out of the buffer-view set, so a slot only gets a real CBV when a
draw mirrors it."* A shader then reads an **empty CBV**.

The owner's reading is what confirmed it: the wrongness is tied to camera motion (slow while moving,
fast and hazier when stopped), it wraps the whole model rather than a projected silhouette, and the
afflicted surfaces are the reflective and occluding ones (cloth's shadow term, car and puddle
reflections). Those are the probe and denoiser constants; the per-draw camera matrices — which every
draw does mirror — stay right, which is why the buildings' sun shadows were clean.

## What is held

- **B** (the entry pair) and **C** (the audio quota arm) are held by the owner until the fix is in and
  gated. Neither reads a visual term, so both remain valid measurements on the batch when they run.
- **D** is answered in substance: s17 is exonerated and the visual arms it existed to provide are
  exactly what identified s13. Its s6 visual arm still needs a fixed build.
- Lane `s13-fix` (worktree `worktrees/s13-fix`, branch `lane/s13-fix`, test-first, its record landing
  with the lane as 2026-12-14-lane-s13-fix.md) carries the repair. **No revert lands on master**: the
  owner's decision, because the repository's only consumers are us.

## Instruments found lacking

- **s17's dedup counter prints on no line** in either arm, so its `GLOBAL_ENTRIES`-per-call accept line
  cannot be read from a log at all — the visual check is its only read. A register row is owed.
- **`LARP_ALIAS_SHARE=1` in `~/.config/larp/linux.env` masks s7's threshold decision** in every run
  today. Both the clean and broken arms carried it, so it is not the divide, but no run today read s7's
  arm as the register describes it.

The full evidence, with the owner's description quoted verbatim and the log snapshot's timestamp, is
[`../run-dirs/fleet/2026-12-14-clothes-shadow-and-car-reflection.md`](../run-dirs/fleet/2026-12-14-clothes-shadow-and-car-reflection.md).
