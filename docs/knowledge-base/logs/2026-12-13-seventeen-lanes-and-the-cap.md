# Seventeen lanes, four runs, and the cap that was ours (2026-12-12 → 13)

Resumed from `2026-12-12-entry-reset-and-allocators.md`. The day started with two open questions
(the allocator supply, one log a run) and ended with a build that holds **31.1 ms / 32.2 fps**
median, **42.2 ms p99**, **zero samples over 60 ms**, and a memory family that turned out to be the
launcher's own cgroup. Master `a03ab279`; `best-run` points at it; 1,122 Wine tests green.

## Where we are now

| | |
|---|---|
| Tree | master `a03ab279` (17 lane merges on `166532cd`), pushed; `best-run` = `a03ab279` |
| Gates | `cargo check --tests` rc=0 both feature arms, zero warnings; Wine **larp-gpu 720 / 0 / 35**, **larp-hle 402 / 0 / 8** |
| Binary | `82e05224…`, 18,460,160 bytes |
| Best run | `tenlanes-1`, 364 in-world samples: **31.1 ms / 32.2 fps** median at 4,777 draws, p90 37.9, p99 42.2, p99.9 44.6, **0 over 60 ms**, worst single frame 547.3 ms once at world entry |
| Supply | `may still be on the card` **0.0 in all 1,956 windows** (218 a frame on 2026-12-10) |
| Memory | no swap, PSI ≤ 1 %, no cgroup cap, 8.2 GB resident; sampler beside every run |
| Stalls | two, both at world entry; **no pipeline stall and no reset stall** in the best run |

## What was attempted

Seventeen lanes, each with a fresh-context verifier and at least one delta round; two produced real
defects the gate caught rather than the reading (see "The gate earned its keep").

- **Allocator supply** (`lane/alloc-supply`, `lane/ceiling-2`): the ceiling sized to the lists in
  flight — 588 opens a frame (the run's own peak) × 3 = 1,764 direct + 48 copy pools, an exact alive
  count, the per-thread caps deleted, an open served from the thread's kept stock. Result: the share
  path went 218 → 1–9 → **0.0**.
- **Allocator demand** (`lane/alloc-demand`): proved the 230 lists cannot be merged (95 % are the
  title's own, one host list each, and D3D12 cannot concatenate closed lists); built the opens split
  by kind; deferred "lazy open" with its price (16.9 % of opens, ~0.47 ms/frame, 115 sites).
- **Instruments**: `LARP_AUDIO_DEADLINE` (per voice, per ring, with the voice and the taker named),
  `lane/reset-instr` (the slow open's pool and "the longest open onto a pool we believed clean"),
  `lane/maker-gap` (the six-interval split of a pipeline take), `lane/texpad` (copies vs levels laid
  out), `lane/draw-prep` (the submission's stages, including the sweep and the lock wait).
- **Streaming/IO**: `lane/seek-handles` (a handle per worker when the host says SSD — `auto` had been
  silently falling back to one handle for ten workers), `lane/read-latency` (bounded coalescing;
  `fadvise` shown unreachable from a Windows PE and documented for the Linux side instead).
- **Pipeline wait** (`lane/pipeline-wait`): the 8 ms budget now applies to **every** ask; a draw whose
  pipeline is not ready is dropped and counted (`U`), so a 690 ms compile costs a second of a missing
  effect instead of a 1,637 ms frozen frame. `=0` restores the old wait for an A/B.
- **Memory**: `lane/mem-pressure` (a 1 Hz sampler, ported from upstream `2666255`, extended with
  `--process` and the cgroup columns), `lane/mem-split` (the correlation, and the cgroup finding),
  `lane/mem-gates` (the layer's RAM gates now read the cgroup limit, `LARP_MEMORY_LIMIT_MB`).
- **Audio**: `lane/audio-sched` (established 484 is the title's own mixer at priority 15; Wine maps
  ≥ normal to nice 0, so no priority switch of ours can reach it; added the "fewest blocks any late
  take found waiting" clause and named the taker `title: mixes`).
- **Run log** (`lane/run-log`): `LARP_RUN_NAME` names a run's log from its first byte. Proved in the
  four runs since; `play.log` was never touched again.

## What got us to the best performance

Ranked by what the evidence says, not by effort:

1. **The 4 GiB cgroup cap was ours.** Every run before `ninelanes-2` was launched from a Hermes
   background scope with `memory.max = 4 GiB`; the process sat pinned at the cap with 5.7 GB in swap
   and 773,239 reclaim events, which produced 14,000 major faults/s, PSI 21 %, and most of what the
   logs called "the memory family". Uncapped (`systemd-run --user --scope -p MemoryMax=infinity`):
   swap 0, majors 244/s worst, PSI 1 %. The 2.5-hour capped run had 13 samples over 60 ms and a
   4.3 s worst frame; the uncapped one had **none**.
2. **The allocator supply**, exactly as designed: zero opens onto a pool the card may still be
   reading, in 12k+ windows. The 1–2 s command-pool freeze the previous records chased does not
   appear in any run since.
3. **The pipeline wait budget** turned the remaining big freezes into dropped draws: `W` bounded at
   8.7–9.0 ms, `U` non-zero in a handful of windows, and no `PipelineWait` stall in the best run.
4. **The mip ceiling at 2,048** (the 512 arm was falsified in `eightlanes-1`: 15–134 drops a frame
   and low-resolution road textures for seconds).
5. **Four dstorage workers at `below` priority** with a handle per worker: best-run medians improved
   from 33.4 → 31.1 ms, p90 43.2 → 37.9, while the streamer still reads at 445 µs a read.

## What is left

**Stability.**
- **First-use compiles at a new area.** The driver's create is the wall (690 ms measured, 45 ms in
  another case). Now bounded, but a second or two of missing effect remains. Levers: warm on create
  instead of first draw (`queue_skips_warmed` drops exactly the interior's case — the dig's cheapest
  fix, ~5 lines), and `LARP_KEEP_WORLD_LOAD=1` for the world's own load. Neither built yet.
- **The world-entry frame itself** (547 ms in the best run, 435 ms in `ninelanes-2`): textures and
  pipelines together; unmeasured as a split.
- **The per-copy floor**: `small_send / copies` 1.15 ms a frame of which `/emit` 0.85 — 4,302
  `CopyBufferRegion` calls at 1.61 µs, the driver's own cost. Halving it means emitting fewer fed-heap
  pieces upstream (`heapfeed`), which needs its own dig.
- **The 4,802-request queue peak** during a load with four workers: not the wall yet (per-read µs
  flat), but the next thing to watch if loads regress.

**Audio crackle.**
- Measured, not guessed: a voice's 92 ms ring runs dry; the late takes find a **full** ring (23 of 23
  blocks), which is the mixer's absence, not the decoder's. The taker is the title's own thread 484,
  priority 15; the layer's share of a take is 0.1 ms.
- Therefore: no priority switch of ours can fix it (Wine maps ≥ normal to nice 0). What remains is
  total CPU pressure — the title's own ~9 cores plus our ~0.6–1.0 — and the title's cadence. The
  honest next steps are (a) re-read `late` against the new `H of B` clause in a run with the frame
  rate held above 30, (b) the per-copy/heapfeed work above, which is the only CPU of ours big enough
  to matter, or (c) accept it as the title's behaviour under load and say so.

## The gate earned its keep

Three defects were found by execution rather than by reading:
- a test that spun a `larp-gpu` suite for **30 minutes** (an unbounded drain loop against a
  concurrent producer), caught because the gate streams its output;
- a **production deadlock** in the coalescing path — `run_job` took the pool's `MutexGuard` and
  `run_one` locked it again, so the first merged group would have blocked a worker forever;
- a fixture asserting microseconds against a millisecond bound in the pipeline line's test.
And one measurement error of mine: a per-lane gate that read `PIPESTATUS` out of a piped pipeline and
called **eight red branches green**, on which two lanes were merged into master before the
integration branch repaired it. That is now a written rule in the `leotux-test-gates` skill, beside
the cgroup rule.

## Records written

`docs/knowledge-base/logs/2026-12-12-*` and `2026-12-13-lane-*.md` for each lane, the tracker rows for
`fourlanes-2`, `eightlanes-1`, `eightlanes-2`, `ninelanes-2`, `tenlanes-1`, and the digs in
`run-dirs/fleet/` (`hospital-spike`, `stream-freeze`, `reset-skip`, `memory-split`).
