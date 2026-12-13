# Work register — 2026-12-13 (the launcher's proof, the entry frame, the per-copy floor)

One ordered list of everything open on 2026-12-13, each row naming its evidence, its artefact and its
status, so nothing lives only in a session log or in someone's head. **Status** is one of `done`,
`running`, `queued` (ready to start), `blocked` (needs an owner decision) or `parked` (deliberately not
now). The narrative is [`TODO.md`](TODO.md); the runs are in
[`run-performance-tracker.md`](run-performance-tracker.md) and their records in
`docs/knowledge-base/performance.jsonl`.

The shape of the day: the launcher became the reference configuration and the tree is at its best
measured run (`tenlanes-1`, `a03ab279`, 31.1 ms / 32.2 fps, zero samples over 60 ms), so what is left
is one proof that the launcher reproduces that configuration from its own defaults, two switch-only
arms, one five-line policy, and three measurements that need no new Rust. Everything the 2026-12-11
register closed — the read path, the allocator, the cgroup — is closed here as one block, not
re-litigated.

## Closed since the 2026-12-11 register (kept as rows so the register is complete)

| # | item | kind | evidence | artefact | status |
|---|---|---|---|---|---|
| C1 | **Allocator supply** — ceiling sized to the lists in flight, exact alive count, per-thread caps gone | code, merged | `alloc-fix-1` still read 218 of 230 opens a frame onto a pool the card might hold; `fourlanes-2` read peak 588 against a 300 constant | `37f5a071`, `b29ad755`; [`logs/2026-12-12-lane-alloc-supply.md`](logs/2026-12-12-lane-alloc-supply.md) | **done**: `may still be on the card` **0.0 in 1,956 windows** (`tenlanes-1`) and in all 12,019 of `eightlanes-2` |
| C2 | **The read-path stutter programme, S1–S3** — pool width, read size, priority, libdeflate, mimalloc, the second SSD | measurement, closed | `stutter-workers16`, `-staging128` (void), `-phases`, `-cpu2`, `-sda`, `-prio`, the two same-binary A/Bs | `run-performance-tracker.md` rows 12-11; [`logs/2026-12-11-stutter-handoff.md`](logs/2026-12-11-stutter-handoff.md) | **done, all eight arms negative or superseded**: the read path was per-call and I/O-blocked, and what remained of the tail was the cgroup (C5) |
| C3 | **F3's long run** | run | 4h17m on the stage-sweep binary, VRAM flat, last twenty minutes better than the first | `run-performance-tracker.md`; `fourlanes-2` 2h45m and `eightlanes-2` 2h30m beside it | **done**: no layer fault in any of the three; the 4h17m run ended on Wine's X11 RandR query |
| C4 | **The launcher as the reference configuration** — workers, priority, mips, coalesce, dedupe | code + docs | `tenlanes-1` was launched with five arms exported by hand while `play.sh` set none of them | `e4270bc5` (RED, 18 of 104 checks failing), `fccb6756` (GREEN, 104 ok); [`logs/2026-12-13-launcher-defaults-and-the-cleanup.md`](logs/2026-12-13-launcher-defaults-and-the-cleanup.md) | **done, unproven in a run** — see row 1 |
| C5 | **The memory-cgroup family** — the 4 GiB cap was the harness's | system + code | 5.7 GB in swap, 773,239 reclaim events, 14,000 major faults/s inside `memory.max = 4 GiB`; 0 swap and PSI 1 % uncapped | [`logs/2026-12-13-lane-mem-split.md`](logs/2026-12-13-lane-mem-split.md), `lane/mem-gates` (`LARP_MEMORY_LIMIT_MB`), `scripts/larp_mem_sample.py` | **done**: `ninelanes-2` is the first run with zero samples over 60 ms |
| C6 | **One log a run** (`LARP_RUN_NAME`) | code, merged | two runs were voided by the next launch overwriting `play.log` | `cc29dd48`; [`logs/2026-12-12-lane-run-log.md`](logs/2026-12-12-lane-run-log.md) | **done**: proved in the four runs since; `play.log` has not been touched again |

## Register

| # | item | kind | evidence | artefact | status |
|---|---|---|---|---|---|
| 1 | **A proof run of the launcher's defaults** — `launcher-defaults-1`; the pool's start line, the seek-handle arm, the mip line at `mb=2048`, the coalesce and dedupe lines, read back against `./play.sh --show` | run, no build | nothing has been launched with the composed command; `tenlanes-1`'s arms came from a shell, not the launcher | binary `a03ab279`, launcher `ec2e655e` + the dedupe default; conditions file to be written in `run-dirs/leotux-645cc19/` | **queued**, owner green light 2026-12-13 ("do the pending runs back to back") |
| 2 | **`LARP_KEEP_WORLD_LOAD=1`** — `keep-world-load-1`, switch only; reads the entry frame, the first in-world seconds, RSS/VRAM against row 1 | run, switch only | the world's load creates pipelines nothing asks for yet; run twice on 2026-12-08 at `cd6c9620` (217 of 256 kept, 28.5 / 28.4 ms, entry worst in one of the two), never on this base | same binary as row 1; `conditions-u1-entry-keepworld-{1,2}.md` are the 12-08 precedent | **queued** |
| 3 | **Warm on create for area loads** — queue a warmed-and-released pipeline when the title creates it inside a load window | code, ~5 lines | the interior's first-use waits: 690 ms measured for one driver create, 45 ms in another case; `queue_skips_warmed` is exactly the case that is skipped today | `crates/larp-gpu/src/pipeline/make.rs`; price and risk in `run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a | **queued** — the only code item on this list |
| 4 | **The world-entry frame as a split** — 547.3 ms in the best run, 435.9 ms in `ninelanes-2`, never attributed | measurement | the frame line splits preparing/copies/GPU/copy-back, and at the entry second nobody has read them beside the maker-gap six-interval split | [`logs/2026-12-12-entry-burst.md`](logs/2026-12-12-entry-burst.md) is the only per-second entry read; no build needed | **queued** |
| 5 | **The per-copy floor** — `copies` 1.15 ms a frame, `/emit` 0.85: 4,302 `CopyBufferRegion` at 1.61 µs | dig, then code | `tenlanes-1`'s frame line; the cost is the driver's own, per call | a `heapfeed` dig, not yet written: what decides the 4,302 and whether the feed merges before the copy loop | **queued** |
| 6 | **`LARP_AUDIO_LOCK=1`** — `audio-lock-1`, switch only; reads `late`, the ring's blocks at a late take (today 23 of 23 — full), and the crackle by ear | run, switch only | the mixer is thread 484 at priority 15 and Wine maps ≥ normal to nice 0, so no priority arm of ours can reach it; the layer's share of a take is 0.1 ms | `docs/environment-variables.md`'s row; same binary as row 1 | **queued**, runs back to back with rows 1 and 2 |
| 7 | **The three upstream scouts' findings** — refresh all three clones, read what moved since `94d17b1` / `6b5c936` / `8c65543`, judge correctness first | scout, read-only | clones at `462460c0`, `3b762b7`, `ad61e45`; nothing read since 12-11, 12-08 and 12-11; larp's `2e1e205`, `58a733c`, `fdfe2bd` and `e33e369` are the named unread items | `../NOTES.md` (last-scouted table and the refresh commands), `run-performance-tracker.md`'s *Upstream watch* row, updated in the same pass | **queued** |
| 8 | **Lazy open** — do not open the 38.2 a frame that record nothing | code, priced | 16.9 % of opens, ~0.47 ms a frame, 115 sites | [`logs/2026-12-12-lane-alloc-demand.md`](logs/2026-12-12-lane-alloc-demand.md) | **parked**: priced, and its price is the reason it is not now |
| 9 | **The staging-size and worker-count rows** of the end-switches queue | measurement | both were superseded by the supply and the coalescing work; the staging arm was void the first time (the launcher already set 128) | `run-dirs/fleet/queue-2026-12-12-end-switches.md`, dated status block | **parked**: neither prices a frame |
| 10 | **Frame generation** | run | FSR FG works and shows artifacts on quick camera moves | `run-performance-tracker.md`, TODO's *Parked* | **parked** until upstream or `larp-amd` fixes the artifacts |
| 11 | **`larp-amd`'s correctness picks** — view-heap size, 64-lane compute programs, BVH atomic UAV fences | scout, code | 223 commits of its own, never judged; they are the ones that matter on a 7900 XTX | `upstream-checks/report-larp-amd.md` | **parked** behind rows 1–4 |
| 12 | **The warm pipeline manifest** (vodka v0.5.5) | scout | same idea as row 3, at startup instead of per area load | — | **parked** behind row 3, the cheaper half |
| 13 | **`LARP_UNDECLARED` and `LARP_SAFECOPY_SPLIT` owed a reading** | run, switch only | the undeclared sweep has never had a subject; the safecopy split has never printed in a recorded run | both documented in `docs/environment-variables.md`; ride any profile run | **queued**, riding whatever carries the other instruments |

## The order I would run them

1. **Rows 1, 2 and 6 in one session, back to back**, same binary, uncapped scope, sampler attached: the
   proof first, because if it fails the other two are measuring a configuration nobody wrote down. Row 1
   is the only one whose result can invalidate the rest.
2. **Row 4** next, on the same binary with the instruments already in it: the entry frame's split is
   what decides whether row 3 is worth writing and what row 2's arm is judged against.
3. **Row 3** — the five lines — then row 2's arm again over the split, because that pair (policy, then
   entry frame) is the only place a code change can still move a tail number.
4. **Row 5's dig** while a run is in flight; it needs no run of its own and it is the only lever left
   for the crackle besides row 6.
5. **Row 7** last, when the entry work has stopped producing runs: a scout's yield is judged against
   what is still open, and the entry path is what is open.

## What would make this register wrong

- If row 1's pool start line reads anything but four workers at `below`, or `--show` and the log
  disagree about any of the five keys, the launcher is not the reference configuration and rows 2, 4 and
  6 are all measuring the harness plus an unknown — the register becomes one row until that is fixed.
- If row 4 shows the 547 ms is neither the texture sends nor the pipeline creates but the title's own
  submission, row 3's price is mis-stated: it buys first-use waits, not the entry frame, and the entry
  work collapses to the streaming estimate instead of a split.
- If row 2 moves nothing on this base — as it moved nothing measurable on 2026-12-08 — then the entry
  frame is not pipeline residency and rows 2 and 3 both leave the list in one afternoon.
- If row 6 changes neither `late` nor the ring's fill at a late take, the crackle is the title's cadence
  under CPU pressure and closes as accepted behaviour, with row 5 the only CPU lever left.
- If row 7 returns nothing that touches the entry path or a crash class, the queue is rows 1–6 and the
  scout's next interval can be a month.
- If a run is launched inside a capped scope, or its log is overwritten by the next launch, that run is
  void and not evidence — both have already cost this project a measurement, which is why C5 and C6
  exist.
