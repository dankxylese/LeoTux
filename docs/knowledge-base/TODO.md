# TODO — the queue, true on 2026-12-17

The checklist is [`work-register-2026-12-17.md`](work-register-2026-12-17.md): one row an item, each
with its evidence, its artefact and a status, and the order to run them. This page is the narrative —
what closed, why the open items sit in the order they do, and what would falsify one. Its predecessors,
[`work-register-2026-12-13.md`](work-register-2026-12-13.md) and
[`work-register-2026-12-11.md`](work-register-2026-12-11.md), stay as the dated records of what was
believed then.

## Where the tree stands

The runtime is larpcity/larp `645cc19` plus our delta, and the policy is cherry-picks, never a base
move ([`2026-12-08-upstream-take.md`](2026-12-08-upstream-take.md)). Master is `6104703c`: the sixteen-pick batch with **s13 reverted**, warm-on-create
merged, and the three 2026-12-15 scout branches merged (`scout/vodka`, `scout/larp`, and `scout/larp-amd` by
cherry-pick minus its duplicate `LARP_COPY_SLAB`) — and regression-checked by `scouts-regress-1`
([`logs/2026-12-17-save-scouts-merged-s13-reverted.md`](logs/2026-12-17-save-scouts-merged-s13-reverted.md)),
and the 2026-12-17 lane batch (S27, S28, I-S17, I-HEAPLINE, S14, S19, S15, S25, S26 — see
[`logs/2026-12-17-remaining-items-lanes-and-runs.md`](logs/2026-12-17-remaining-items-lanes-and-runs.md)).
Wine gate on it: `larp-gpu` **823** passed / 0 failed / 35 ignored and `larp-hle` **413** / 0 / 8. The checkpoint has
run — A, B (positive) and D are answered, C is void — and the s13 experiment came back **smeared**: s13 stays
reverted as a known issue ([`logs/2026-12-15-the-night-s13-experiment-and-three-scouts.md`](logs/2026-12-15-the-night-s13-experiment-and-three-scouts.md)).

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

**The checkpoint has run** —
[`logs/2026-12-13-sixteen-lanes-handoff.md`](logs/2026-12-13-sixteen-lanes-handoff.md) armed it and
[`logs/2026-12-14-checkpoint-b-c-d-and-the-s13-revert.md`](logs/2026-12-14-checkpoint-b-c-d-and-the-s13-revert.md)
closes it: **A** read the read path (377 µs a read against 2,649) and named the dense pass; **B** is positive
(entry 145.6 against 532.0 ms, worst frame 173.9 against 432.3, +66 MB peak RSS) with a route caveat;
**C** is void for a final reason (Wine reports a 32 MB working set however much is asked, so `VirtualLock`
cannot take the heap — the crackle closes as the title's mixer); **D** is answered twice over (s17 by the
bisect's merge-off arm, s6 clean by eye). What that leaves open, in order, is the s13 question itself — the
pre-s13 raw read is the one thing that works and is not understood — then the list below.

1. **A proof run of the launcher's defaults** — `launcher-defaults-1`, no build (binary `a03ab279`,
   launcher `ec2e655e` plus the dedupe default), green-lit by the owner on 2026-12-13. **Done**: the
   launcher's own claims read back from the log — four workers from `LARP_DSTORAGE_WORKERS`, priority
   `below`, a seek handle per worker (host says SSD), `mb=2048`, coalesce on, no dedupe line, and
   `memory.max = max` — 121 in-world samples, median 31.8 ms, zero over 60 ms, cut at 12 min 36 s by a
   stale timer left by attempt 1 (the unit-name collision, fixed in `timed-run.sh`: pid in the name, an
   invocation-id check before the stop). Not a crash. Any disagreement with `--show` was a launcher
   defect, not a run result; there was none.

2. **`LARP_KEEP_WORLD_LOAD=1`** — `keep-world-load-1`, switch only, same binary. **Done 2026-12-13,
   positive**: 136 of 256 kept, the entry interval **187.3 ms** against 506.3 ms
   (`launcher-defaults-2`) and 790.6 ms (`launcher-defaults-1`), RSS peak 7,250 MiB against 7,679 — so
   the kept pipelines cost nothing measurable. Caveat: `launcher-defaults-1`'s entry followed a warm
   manifest re-describe, so the clean control is `-2`; and the batch's entry readings disagree about
   manifest warmth, so the back-to-back on/off pair (checkpoint B, with S20's `identity=` and
   `entries=` read from both logs) is what makes it evidence. Not a default until then.

3. **Warm on create for area loads** — **done 2026-12-15, merged (`9c482dde`)**. A warmed-and-released
   pipeline the title creates inside a load window is made there: the mechanism fires in `warmload-1`
   (`warmed_at_load=256`, `world_load_marked=256`, `world_load_kept=256`, the cap binding, and
   `created_without_blob=0` so no mark paid a compile; `skipped_warmed` 22,521 → 20,542 against the
   base arm). The entry window read **265.7 → 117.0 ms** and its longest frame 6,738.8 → 4,130.1 ms, and
   the worst frame of the run moved 185.9 → 405.2 ms; the route was not identical, so the pair is
   consistent with checkpoint B and not attributable on its own. Both arms are in the store
   (`warmload-base-1`, `warmload-1`) and the tracker's rows. Price, risk and the design:
   `../run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a.

4. **The world-entry frame as a split** — **answered 2026-12-14, and not as assumed.** At the entry second
   on the warm pair, the frame window reads preparing **0.3 ms** and copies **0.0 ms** — the texture sends
   are not the entry frame — and the maker's window there carries a longest take of 1,116.3 ms
   (`entry-keep-off-1`: translations 747.1, the entry's read 1,113.5, driver 44) against a longest frame of
   5,170.2 ms; `entry-keep-on-1` is the same shape (747.1 / 719.6 against 3,498.3). So of the entry frame,
   the pipelines are about a second and the rest is neither sends nor creates — the title's own submission,
   which is the branch this page's "what would make this register wrong" named. **Row 3 therefore buys
   first-use waits (49,401 skipped takes in the interior-load-1 control's load second), not the entry
   frame**; the entry work is the title's submission, and the lever left there is `LARP_KEEP_WORLD_LOAD`,
   which measured 145.6 ms against 532.0 ms.

5. **The per-copy floor** — **dug 2026-12-17, and it corrects this page's own figures.** The 4,302
   `CopyBufferRegion` calls were `ninelanes-2`'s peak window; `tenlanes-1`'s `/emit` 0.85 ms is over
   ~895 fed-heap copies. Every queued copy is a piece cut in `heapfeed` (≤4,096 B ranges coalesced,
   larger ones one piece each); at the peak window only 3.6–5.9 % disappear before emission, and 28 %
   lie within 4 KB of the earlier reach with mean gap ~469 B. The cheapest sound change is raising
   `SMALL_MAX` (`crates/larp-gpu/src/heapfeed.rs`), with gap bytes, the 4 MiB/8,192 caps and
   `cards_own` as the risks; S9 (`7b84ad19`) was dropped — the dig says it does not reduce the count
   and S15 supersedes it (90.78 % of the fed heap's ranges now write in place, `fed-upload-1`). The
   dig is `../run-dirs/fleet/2026-12-17-per-copy-floor-dig.md`; the item is queued as C-1 in the
   2026-12-17 register.

6. **`LARP_AUDIO_LOCK=1`** — `audio-lock-1`, switch only. **Done 2026-12-13, ARM VOID, not negative**:
   the switch took and Wine refused the lock on the heap's real block (`VirtualLock … refused
   size=420720544`), so 2 MB of a ~403 MB heap was resident and nothing was made resident. What it still
   read: `late` median 4 a window, the ring **23 of 23** blocks at a late take, worst gap 100.2 ms
   against a 92 ms ring on the title's own mixer thread. The layer needs the working-set quota raised
   before `VirtualLock` — S23, merged as `a5235f1e` — and the arm is re-run as checkpoint C. If Wine
   refuses again (os error 87) or `late` is unchanged, the crackle is the title's mixer under CPU
   pressure and closes as accepted behaviour.

7. **The three upstream scouts' findings.** **Done 2026-12-13**: three read-only scouts walked
   `65c6dc55` (larp, 594 commits), `3b762b7` (larp-amd, 4.7.x) and `ad61e45` (vodka, 43 commits), and
   their picks are the register's rows S1-S28 — sixteen merged in the four waves, the rest queued,
   parked or audited-and-skipped with reasons. Reports in `../run-dirs/fleet/2026-12-13-scout-*.md`; the
   last-scouted table in `../NOTES.md` and the tracker's *Upstream watch* row moved in the same pass.
   The two takes that came from vodka — libdeflate and mimalloc — both measured worse than the default
   and both were reverted, so a scout now reads for correctness and for the entry frame, not for the
   read path.

## Parked, with the reason

Frame generation stays off (FSR FG works and shows artifacts on quick camera moves; revisit when
upstream or `larp-amd` fixes them). The `larp-amd` correctness picks stay parked until the entry work
is done — on a 7900 XTX they are the ones that matter, and none of them touches a frame time. The warm
pipeline manifest from vodka is parked behind item 3, which is the cheaper half of the same idea.
`LARP_PIPELINE_WAIT_MS` is settled at 8 and is not an arm to revisit except as item 4's control. Two
rows of `../run-dirs/fleet/queue-2026-12-12-end-switches.md` are still unread (the staging size and the
worker count); both were superseded by the supply and the coalescing work and neither prices a frame.

## Instruments owed a reading

Both were read in `instr-read-1` on 2026-12-17: `LARP_UNDECLARED` was on with no finding line (nothing
undeclared in the run), and `LARP_SAFECOPY_SPLIT` printed — in place 18,500 copies, 58.86 MB,
8.404 ms; by the runtime's views 0; by the guards' rule 0. They ride any profile run; the tracker's
row carries the figures.

## Closed by the model change

T004, T008, T010, T011, T017, T019, T028, T034–T043, T046 and T047 — the guard/copy economy, the
readiness gate, the write journal, the CBV rescue at source, the ledger and the card-step copies — all
closed with the rebase to larp, and none of them can be re-opened on a counter this base shows. The
decision, the comparison that made it and the list of what carried over are
[`2026-12-06-rebase-to-larp.md`](2026-12-06-rebase-to-larp.md); their code and evidence are on
`old-leotux-base`.
