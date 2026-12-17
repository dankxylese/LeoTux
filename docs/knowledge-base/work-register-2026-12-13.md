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

**Then the batch landed.** Sixteen upstream/fork picks are merged into master `ed8fa207` (rows S1-S24
above, four waves, gate `larp-gpu` 771 / 0 / 35 and `larp-hle` 408 / 0 / 8), and **no run has measured
any of them yet**. The queued work after this register is the handoff's checkpoint —
[`logs/2026-12-13-sixteen-lanes-handoff.md`](logs/2026-12-13-sixteen-lanes-handoff.md): A (read path and
instruments, `LARP_PASS_NAME`), B (the entry pair, `LARP_KEEP_WORLD_LOAD` on then off, the confirmation
rows 2 needs), C (the audio arm, `LARP_AUDIO_LOCK` after S23's quota fix), D (the two visual checks,
s17's barrier merge and s6's RDNA 2 fixes) — each arm with its own accept line and its own green light.
No binary on disk carries the batch yet: the last release build is `a03ab279`.

## Closed since the 2026-12-11 register (kept as rows so the register is complete)

| # | item | kind | evidence | artefact | status |
|---|---|---|---|---|---|
| C1 | **Allocator supply** — ceiling sized to the lists in flight, exact alive count, per-thread caps gone | code, merged | `alloc-fix-1` still read 218 of 230 opens a frame onto a pool the card might hold; `fourlanes-2` read peak 588 against a 300 constant | `37f5a071`, `b29ad755`; [`logs/2026-12-12-lane-alloc-supply.md`](logs/2026-12-12-lane-alloc-supply.md) | **done**: `may still be on the card` **0.0 in 1,956 windows** (`tenlanes-1`) and in all 12,019 of `eightlanes-2` |
| C2 | **The read-path stutter programme, S1–S3** — pool width, read size, priority, libdeflate, mimalloc, the second SSD | measurement, closed on the binary then in the tree | `stutter-workers16`, `-phases`, `-cpu2`, `-sda`, `-prio`, the two same-binary A/Bs; `-staging128` was **void** (both arms ran 128 MiB) | `run-performance-tracker.md` rows 12-11; [`logs/2026-12-11-stutter-handoff.md`](logs/2026-12-11-stutter-handoff.md) | **done**: seven arms negative or superseded; the read size is still unread (row 9) — and **re-openable**: the 2026-12-13 scout found `3771517c` (#6267), which fixes a `metadata()`-per-read regression that the range check we took (`2983973f`, upstream `9344c6e`, #5914) introduced, measured upstream at 0.051 → 1.756 ms a read under Wine — see row 10 |
| C3 | **F3's long run** | run | 4h17m on the stage-sweep binary, VRAM flat, last twenty minutes better than the first | `run-performance-tracker.md`; `fourlanes-2` 2h45m and `eightlanes-2` 2h30m beside it | **done**: no layer fault in any of the three; the 4h17m run ended on Wine's X11 RandR query |
| C4 | **The launcher as the reference configuration** — workers, priority, mips, coalesce, dedupe | code + docs | `tenlanes-1` was launched with five arms exported by hand while `play.sh` set none of them | `e4270bc5` (RED, 18 of 104 checks failing), `fccb6756` (GREEN, 104 ok); [`logs/2026-12-13-launcher-defaults-and-the-cleanup.md`](logs/2026-12-13-launcher-defaults-and-the-cleanup.md) | **done, unproven in a run** — see row 1 |
| C5 | **The memory-cgroup family** — the 4 GiB cap was the harness's | system + code | 5.7 GB in swap, 773,239 reclaim events, 14,000 major faults/s inside `memory.max = 4 GiB`; 0 swap and PSI 1 % uncapped | [`logs/2026-12-13-lane-mem-split.md`](logs/2026-12-13-lane-mem-split.md), `lane/mem-gates` (`LARP_MEMORY_LIMIT_MB`), `scripts/larp_mem_sample.py` | **done**: `ninelanes-2` is the first run with zero samples over 60 ms |
| C6 | **One log a run** (`LARP_RUN_NAME`) | code, merged | two runs were voided by the next launch overwriting `play.log` | `cc29dd48`; [`logs/2026-12-12-lane-run-log.md`](logs/2026-12-12-lane-run-log.md) | **done**: proved in the four runs since; `play.log` has not been touched again |

## Register

| # | item | kind | evidence | artefact | status |
|---|---|---|---|---|---|
| 1 | **A proof run of the launcher's defaults** — `launcher-defaults-1` | run, no build | nothing had been launched with the composed command | `launcher-defaults-1` (+ the dense-route `-2`), [tracker](../../docs/knowledge-base/run-performance-tracker.md) row | **done 2026-12-13**: the pool start line reads 4 workers / `priority below` / seek-handle arm / `mb=2048` / coalesce on / no dedupe line, `memory.max = max`; the run was cut at 12 min 36 s by a stale timer (fixed in `timed-run.sh`) and still read 121 samples |
| 2 | **`LARP_KEEP_WORLD_LOAD=1`** — `keep-world-load-1` | run, switch only | the entry interval was the one number the switch aims at | `keep-world-load-1`, tracker row | **done 2026-12-13, positive**: 136 of 256 kept; entry **187.3 ms** vs 506.3 / 790.6; RSS peak 7,250 vs 7,679. Not a default yet — the batch's entry readings disagree about manifest warmth, so a back-to-back on/off pair (and S20) must come first |
| 3 | **Warm on create for area loads** — queue a warmed-and-released pipeline when the title creates it inside a load window | code, ~5 lines | the interior's first-use waits: 690 ms measured for one driver create, 45 ms in another case; `queue_skips_warmed` is exactly the case that is skipped today | `crates/larp-gpu/src/pipeline/make.rs`; price and risk in `run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a | **done 2026-12-15, merged (`9c482dde`)**: `warmload-1` fires the mechanism (256/256/256, `created_without_blob=0`, `skipped_warmed` 22,521 → 20,542), entry 265.7 → 117.0 ms against `warmload-base-1` on a non-identical route |
| 4 | **The world-entry frame as a split** — 547.3 ms in the best run, 435.9 ms in `ninelanes-2`, never attributed | measurement | the frame line splits preparing/copies/GPU/copy-back, and at the entry second nobody has read them beside the maker-gap six-interval split | [`logs/2026-12-12-entry-burst.md`](logs/2026-12-12-entry-burst.md) is the only per-second entry read; no build needed | **done 2026-12-14** (CK-R4): preparing 0.3 ms, copies 0.0 ms; the maker is about a second, the rest is the title's own submission — row 3 buys first-use waits, not the entry frame |
| 5 | **The per-copy floor** — `copies` 1.15 ms a frame, `/emit` 0.85: 4,302 `CopyBufferRegion` at 1.61 µs | dig, then code | `tenlanes-1`'s frame line; the cost is the driver's own, per call | a `heapfeed` dig, not yet written: what decides the 4,302 and whether the feed merges before the copy loop | **queued** |
| 6 | **`LARP_AUDIO_LOCK=1`** — `audio-lock-1` | run, switch only | the crackle's late takes still find a full ring | `audio-lock-1`, tracker row | **done 2026-12-13, ARM VOID**: Wine refused the heap's real block (`VirtualLock … refused size=420720544`, 2 MB of ~403 MB locked), so nothing was made resident; `late` median 4/window, ring **23 of 23**, worst gap 100.2 ms vs a 92 ms ring, thread 484. Needs S23 before the hypothesis can be tested at all |
| 7 | **The three upstream scouts' findings** — refresh all three clones, read what moved since `94d17b1` / `6b5c936` / `8c65543`, judge correctness first | scout, read-only | clones at `462460c0`, `3b762b7`, `ad61e45`; nothing read since 12-11, 12-08 and 12-11; the register's named unread items `2e1e205` (read: a config-parse fix, nothing to run), `58a733c` (a `lod_scale` feature in our delta's file — pick only if `lod_scale` matters) and `e33e369` (the descriptor stage-table sweep — the one with performance relevance); `fdfe2bd` resolves in no ref of the 12-13 clone and is dropped | **done 2026-12-13**: three reports in `../run-dirs/fleet/2026-12-13-scout-{larp,larp-amd,vodka}.md`; last-scouted advanced to `65c6dc55` / `3b762b7` / `ad61e45`; the picks and their statuses are the S rows below |
| 8 | **Lazy open** — do not open the 38.2 a frame that record nothing | code, priced | 16.9 % of opens, ~0.47 ms a frame, 115 sites | [`logs/2026-12-12-lane-alloc-demand.md`](logs/2026-12-12-lane-alloc-demand.md) | **parked**: priced, and its price is the reason it is not now |
| 9 | **The staging-size and worker-count rows** of the end-switches queue | measurement | both were superseded by the supply and the coalescing work; the staging arm was void the first time (the launcher already set 128) | `run-dirs/fleet/queue-2026-12-12-end-switches.md`, dated status block | **parked**: neither prices a frame |
| 10 | **Frame generation** | run | FSR FG works and shows artifacts on quick camera moves | `run-performance-tracker.md`, TODO's *Parked* | **parked** until upstream or `larp-amd` fixes the artifacts |
| 11 | **`larp-amd`'s correctness picks** — view-heap size, 64-lane compute programs, BVH atomic UAV fences | scout, code | 223 commits of its own, never judged; they are the ones that matter on a 7900 XTX | `upstream-checks/report-larp-amd.md` | **parked** behind rows 1–4 |
| 12 | **The warm pipeline manifest** (vodka v0.5.5) | scout | same idea as row 3, at startup instead of per area load | — | **parked** behind row 3, the cheaper half |
| 13 | **`LARP_UNDECLARED` and `LARP_SAFECOPY_SPLIT` owed a reading** | run, switch only | the undeclared sweep has never had a subject; the safecopy split has never printed in a recorded run | both documented in `docs/environment-variables.md`; ride any profile run | **queued**, riding whatever carries the other instruments |

## The scouts' picks (2026-12-13) — rows S1–S21

Three read-only scouts walked `65c6dc55` (larp, 594 commits), `3b762b7` (larp-amd, 3 commits — 4.7.x) and
`ad61e45` (vodka, 43 commits). Full reports: `../run-dirs/fleet/2026-12-13-scout-{larp,larp-amd,vodka}.md`.
Statuses here are the triage, not a green light; a pick is its own lane and its own gate.

| # | item | kind | why here (our evidence) | port | status |
|---|---|---|---|---|---|
| S1 | `3771517c` (#6267) — a file's length asked once, not before every read | fix | repairs a regression **our** range check (`2983973f` = upstream `9344c6e`, #5914) put under the read path: upstream measures 0.051 → 1.756 ms a read under Wine with ten workers. Our read phase measured 2,649 µs a read (`stutter-phases`) | near-clean, ~20 lines + a `OnceLock` | **done 2026-12-13**: ported, merged (`a1e973b8`), `larp-hle` gate 403 / 0 / 8 including its test; a run still owes the read figure (`read the source` µs a read) |
| S2 | `134918fa` (#6276) — GPU memory released after the locks, not under them | fix | the allocator's supply is closed (`0.0` in 1,956 windows); what is left there is serialization, and `mips::read_into` zeroes under `MIPS` | near-clean (`ownedslab.rs` identical) | **done 2026-12-13**: merged (`22055cf6`); the probe now drives `place_locked` itself, and both mutations (guard across the release, retire below the bound) fail it; mips ordering stays review-only and says so |
| S3 | `8a462bc6` (#3700) — a full heap refuses a texture without walking its free pieces | fix | at entry we place hundreds of textures (547 ms frame); a refusal in a 32k-piece heap costs ~300× | 4 files, `texheap.rs` hand-fit | **done 2026-12-13**: merged (`270c3afc` + `112d42f7`); the hunk is byte-identical to VMA `59734bb`'s pre-image, the skip's dangerous edge has a test, and the gate found that test's first premise wrong (adjacent freed pieces coalesce) and it is fixed |
| S4 | `88394f66` (#6123) — no D3D12 device init during early CPU fence waits | fix | 2 functional lines on the startup/first-frame path; `host_if_initialized()` already exists here | near-clean | **done 2026-12-13**: merged (`767f596b`); 68 of 70 added lines verbatim upstream, the test cannot pass vacuously, and its own recorded limit is the assertion's (an early return above the guard would pass it) |
| S5 | `7ef5a17b` (#5996) — RTAS copy-stage barriers on Wine | fix | host ray tracing is live here; unbarriered RTAS copies present as an entry device loss | near-clean | **done 2026-12-13**: merged (`c077fbc2`); the 62 barrier lines are byte-identical upstream, sites 34/35 unique, Wine-only at both call points; the test pins the predicate, not the caller (read at rt.rs:3762) and the barrier line is diagnostics-only |
| S6 | `d09d7bbb` (#2095) — RDNA2 bitwise abs/neg, `v_cvt_rpi_i32_f32` double-rounding, `v_interp_*_f16`, `image_get_lod` | fix | our host **is** RDNA 2; silent wrong values, not crashes | hand port, 4 hunks | **done 2026-12-13**: merged (`166e2648`); the six hunks are byte-identical upstream, and the round added the value-level pins the first pass lacked — `and 0x7FFFFFFF`/`xor 0x80000000` per modified source, and the `calculateLOD` coordinates as values; a visual A/B is owed |
| S7 | `bd6d34c2` (#6148) — alias pool shared below 16 GiB under Wine | fix/perf | fires on our 15.15 GB card where today it does not; ~1.5–2.5 GiB of VRAM back, and it retires the hand-set `LARP_ALIAS_SHARE=1` | near-clean (`cardmem.rs` 8 lines) | **done 2026-12-13**: merged (`6e12e4a3`); 16 GiB under Wine, 10 native, the decision and its line in one tested helper; upstream's UMA arm and `pack_copies` are inapplicable here and the record says so. A run must unset `LARP_ALIAS_SHARE` or the override masks the arm |
| S8 | `8a16dd97` (#6433) — owned-copy slab heaps created outside the slab mutex | perf | the copy path opens a slab per owned copy, on the same path as the 4,302 copies | near-clean | **done 2026-12-13**: merged (`6aef4683`); every drop outside the guard, the one positional window closed (a step there reds 11 tests), `reserve` takes the guard, and `DropProbe` counts so a regression is a named failure. A run reads `preparing`/`copies` and the opens that waited |
| S9 | `7b84ad19` (#6200) — fed-heap copies sent early after prior readers retire | perf | bounded by `copies` 1.15 ms here (upstream's 5 ms is a PCIe-3 laptop card) | hand port, ordering-sensitive | **queued behind row 5's dig** |
| S10 | `11994edc` (#5655) — views made before their readers | fix | descriptor lifetimes are our #1 hazard class, but the port is invasive and adds a drain per view on a stack whose tail is clean | hand port, 856 lines drift | **parked** |
| S11 | `e33e369` (#3986) — descriptor stage tables swept incrementally outside the submit lock | perf | a submission-stage cost we have measured | hand port | **queued**, low |
| S12 | `608a6c70` (#4434) — pipeline workers stop compiling the same shader twice | perf | first-use is our path, but the win is CPU-side and the commit forked 718 behind | will not apply | **parked** |
| S13 | `5414ec2` (larp-amd 4.7) — CBV vs buffer-view slot discrimination | **fix** | reading a texture/null descriptor as a CBV **faults on RDNA**; our `lower.rs` carries the pre-fix code verbatim, so the hole is open here | near-clean, ~40 lines | **done 2026-12-13**: merged; seven guarded raw sites, ten slot-kind tests, the sentinel disjoint; a run owes the cull-instance/DRED reading |
| S14 | `5414ec2` — globally coherent UAVs for a compute program that reads views across `s_barrier` | fix | names our own `0aa793` (mouth tearing); our base emits a UAV-flavoured barrier after `s_barrier`, so the gain may be nil, and vkd3d must carry the DXIL coherence into SPIR-V | near-clean, 10 lines | **queued after S13**; changes shader cache keys |
| S15 | `5414ec2` — `LARP_FED_GPU_UPLOAD`: write the fed heap in mapped `GPU_UPLOAD` memory | perf | deletes the 4,302 copies / 0.85 ms `/emit` instead of cheapening them; we already create `GPU_UPLOAD` heaps | hand port (shadow/feed/fallback) | **queued**, probe `D3D12_OPTIONS16::GPUUploadHeapSupported` first |
| S16 | `3b762b7` — a hold that never ends gives up after 180 s and says why | diagnostic | our `wait_until_all_made` is an unbounded `while WAITING > 0` on the entry path | hand port, ~50 lines | **done 2026-12-13**: merged (`79df535b`); the bound, the re-arm and the once-per-hold line are pinned, and the line now says what actually happens — a graphics draw is left out, a compute or bake dispatch still waits in `wait_for` |
| S17 | `5414ec2` — `LARP_BARRIER_MERGE`: dedup and subsumption of global barriers | perf | our `barriers.rs` has no dedup at all; `NO_ACCESS` never unioned | near-clean addition, kill switch | **done 2026-12-13**: merged (`457fd8eb`) after a **FAIL** round: the verifier's walk found `access_covers` letting a specific mask cover "any access", dropping an any-access barrier in favour of weaker ones (13 uncovered entries in 1,946 dropped); the one-condition fix leaves 0 uncovered, both walks reproduced, and the wildcard still covers specifics. A visual check at a fixed viewpoint is still owed |
| S18 | `3db3d95` (vodka) — `preload_on_creation`: warm keyed on pipeline kind, not load window | policy | the same first-use hole row 3 addresses, with a smaller answer (classify by kind) and their rationale (compute dispatches are synchronous) | hand port, ~10 lines | **done 2026-12-13**: merged (`900d82a4`); the seam is in, and the arm **cannot fire in this tree** — `keep_resident` keeps every compute pipeline, so `warmed` is never set for one. The value is the classification row 3 needs and that proof; a run reads `skipped_warmed`/`preloaded_on_creation` (0) |
| S19 | `c0014e1` (vodka, LarpCity #5706) — `LARP_SUBMIT_AHEAD`: title queue calls on a layer thread | perf | our own card split was ~13 ms of a 28.3 ms frame across submit fields | hand port; prefer the LarpCity cherry-pick | **queued** |
| S20 | `a446760` (vodka) — `RUNTIME_ONLY` manifest identity list, 15 → 85 entries | data | **our 15-entry list predates the switches we export**, so changing any arm of an A/B invalidates our manifest and re-describes every pipeline next start | applies clean; curate against our switches | **done 2026-12-13**: 56 names + 3 prefixes, the launcher scans, the release assert; merged and warning-free on five arms; a two-start run owes the identity word |
| S21 | `ad61e45` (vodka) — idle list pool split by list type; `mark_waiting` one-condition race; `behind_copies` on `execute_own` | fix | the same allocator list pool we measure (104 lists, 21.2 ms a frame upstream) and a submission-release race | clean-ish / one condition / audit first | **done 2026-12-13**: merged (`a8ff98d4`); the pool split by the queue's type (not the allocator's — documented), `mark_waiting` with its honest no-RED note, and `behind_copies` on `execute_own` **audited and skipped** with six re-checked claims. The pool key's call site stays review-only |
| S22 | `LARP_RADV_TRANSFER_QUEUE=1` — already wired in `linux/run.sh:290-293`, never run | switch | the copy queue stops serialising against graphics; our copy path is 4,302 copies a frame | none — one env var | **done 2026-12-13, negative on its gate**: `transfer-queue-1` (tracker row) read `copies` 0.20 ms (max 0.30) unchanged against the batch's other runs, so at this scene's 0.2 ms the copy queue is not what the frame waits behind |
| S23 | **Raise the working-set quota before `VirtualLock`** (`SetProcessWorkingSetSize`/`…Ex`), then re-run the audio arm | code, small | `audio-lock-1` locked 2 MB of a 403 MB APU heap and Wine refused the rest — the arm cannot test paging until the quota moves | `crates/larp-hle/src/modules/audio.rs` (`audio_lock`, `AUDIO_LOCKED`) | **done 2026-12-13**: merged (`a5235f1e`); `quota_plan` is the running path (lib arm 0 warnings), one growth + one retry restores fail-open for a late block, the ceiling keeps its slack, and the one line names asked/achieved min and max and that per-block growth is off. Two register notes from the verifier: the success line's "the heap declared no size" also fires when a block is larger than a declared heap; the record's refused sample pairs numbers that cannot co-occur |
| S24 | **Name the dense area's pass** — a diagnostics-only line (index count, topology, RT formats, blend; optionally the DXIL by program hash) then one run in the dense spot | instrument + run | `launcher-defaults-2`: pixel program `4a399c41…` is 15.5 ms of a 43.6 ms frame, drawn 22–41 times; it does not appear in the reference run at all (heaviest there 0.48 ms) | `crates/larp-gpu/src/pipeline/` + `cardzones`; nothing on disk maps a program hash to a name (`created-shaders.bin` searched) | **done 2026-12-13**: merged; the gate then caught a constant collision the lanes could not run (see S26) and it is fixed in `22476823`; a run in the dense area owes the line's first real reading |
| S25 | **A counter for a refused heap write** — a store or atomic the guard refuses leaves no trace; the record says so and names what a real count costs (a root UAV on every shader with a heap store, a read-back) | code, its own lane | `s13-cbv-slot` §5.2 item 3: `cbv`/`wide`/the SRV texture counts do not see a typed or placed UAV texture slot, whose accesses are refused like any other non-buffer slot | the four slot-kind counters, `lower.rs`'s guard, `crate::memory`'s faults buffer | **queued, low** — diagnostics only, and only if a run shows refused writes are plausible |
| S26 | **Which pair is the console's topology?** `pipeline/host.rs` has `RECTANGLES = 19`, `QUADS = 32` (used by the rectangle geometry-stage decision at :979); `draw.rs` has `RECTANGLES = 17`, `QUADS = 19` (used by every drawing path). The gate's rectangle test forced `topology_type` onto draw.rs's pair; if 19/32 were right at :979 and 17/19 here, one of the two is wrong | investigation + run | the failed gate test at `cardzones.rs:1411` and the fix in `22476823` | the two constant sets, `host.rs:979`, `draw.rs`'s comparisons | **queued** — a run that exercises rectangles and quads (water, UI quads) with the geometry stage logged settles it |
| S27 | **The menu hold is still silent** — `progress()`'s `HOLD_EMPTY` branch ends the menu hold without a line and is unbounded if `WAITING` never reaches 0, which is the same watch and line S16 added for the render-phase hold | code, small | `s16-hold-guard`'s verifier confirmed it in code; S16 covers only the second hold | `crates/larp-gpu/src/pipeline/make.rs` (`progress`, `HOLD_EMPTY`), the `StuckWatch`/`say_stuck` pair | **queued** |
| S28 | **The manifest guard test only sees launcher exports** — `every_switch_our_launchers_export_is_classified` cannot catch a switch the crates read but the launcher never sets (the cross-lane review found `LARP_PASS_NAME` and `LARP_ALIAS_SHARE` that way, both now listed). Extend it with a curated code-side list of the `LARP_` names the crates read, through the same `unclassified()` net | test, small | `pipeline/manifest.rs`'s test module; the two names added 2026-12-13 | the name lists in `crates/*/src` | **queued** |

**Recorded as not applicable** (checked so nobody re-checks): the amdxc64 workarounds and RX-6000 gates
(Windows UMD / not our generation), DLSS/RR/Frame Warp, `drivercache.rs`, `LARP_VIEW_STRIPES` (ours is
`LARP_DESCRIPTOR_STRIPES`), the warm manifest itself (we have `warm-manifest-v1.bin`; only S20's list is
new), vodka's Linux scripts (ours, returned), the inflate cache (the read path closed as a negative
programme), and `1a4d2dc5` — the RDNA 2 world-entry crash fix — which is **already in our base**
(`SHIFT_STRUCTURE` and `shows_structure` are at `645cc19`), so a future scout should not re-find it.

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

6. **S1 first among code**, immediately after rows 1/2/6: it repairs a `metadata()`-per-read regression that
   our own imported range check (`2983973f`) put under the read path, and it re-opens C2's reading — C2's
   seven arms were measured on a binary carrying it. Its acceptance is the read path's own figure
   (`dstorage: read the source`, quiet floor 110–142 µs a read).
7. **S20 with S1** (one data change, no run): our 15-entry `RUNTIME_ONLY` list predates the switches we
   export, so every A/B arm we run silently invalidates the warm manifest and re-describes every pipeline
   on the next start — a confound on every startup number we compare.
8. **S13 then S14** (correctness, then the coherence mark — the second recompiles the shader cache), then
   S3/S5/S4, which all sit on the entry path rows 3 and 4 are about; the rest of S2/S7/S8/S11/S17/S19/S21
   as they price.
9. **S22 is a switch-only arm** that rides any run: `LARP_RADV_TRANSFER_QUEUE=1` is already wired in
   `linux/run.sh` and has never been taken, and it is the cheapest test of whether our 4,302 copies a
   frame serialise against graphics.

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
- **If S1 does not move the read path's own figure (`read the source`) toward the quiet floor of
  110–142 µs a read, the regression was not ours** (or not this one), C2 stands as closed, and the
  read-size row 9 stays parked.
- **If S22 (`LARP_RADV_TRANSFER_QUEUE=1`) leaves `copies` and the frame time unchanged**, the copy queue is
  not what our 4,302 copies wait behind, and S15's premise weakens to "writes in place" rather than
  "removes a queue wait".
- If a run is launched inside a capped scope, or its log is overwritten by the next launch, that run is
  void and not evidence — both have already cost this project a measurement, which is why C5 and C6
  exist.

---

# 2026-12-14 — the checkpoint's runs, and the s13 revert

Appended to this register because the checkpoint it closes was cut from it. Narrative:
`logs/2026-12-14-checkpoint-a-and-the-s13-divide.md`, `logs/2026-12-14-checkpoint-b-c-d-and-the-s13-revert.md`;
evidence chain: `2026-12-14-clothes-shadow-and-car-reflection.md` in the session's run-dirs.

| id | what | status | evidence |
|---|---|---|---|
| CK-A | `pass-name-1` — the read path and the instruments on the batch | **done** | 377 µs a read (median of 160 windows at 500+ reads, max 1,373) against 2,649; the dense pass named (`pixel 4a399c417a239bc8`, 5.762 ms a frame at 109 indirect draws); s16 silent; 87 samples at 35.4 ms |
| CK-B | the entry pair, `LARP_KEEP_WORLD_LOAD` on then off | **done, positive** | entry 145.6 ms against 532.0 ms, worst frame 173.9 against 432.3, RSS peak +66 MB (0.9 %); the winning arm translated *more*, so warmth is not the explanation. Caveat: routes not identical (49 against 34 samples) |
| CK-C | the audio arm with S23's quota raise | **done, void for the last time** | asked 553 MB min / 1,074 max, Wine reports 32 MB, `VirtualLock` refused 420,720,544 bytes (retried). `late` 5 of 513 takes, ring 23 of 23, longest gap 25.7–35.4 ms. The crackle closes as the title's mixer; only a Wine change re-opens it |
| CK-D | the two visual arms | **done** | s17 answered by the bisect (`LARP_BARRIER_MERGE=0` still smeared); s6 clean by eye at a known spot |
| S13 | the CBV-vs-buffer-view slot discrimination | **reverted, fault class open** | the regression and its two failed repairs: `lane/s13-fix` (unmade CBV: 51 of 51) and `lane/cbv-make` (made them; same pixel). Master is `9df63837`, s13 out, gate 771 / 0 / 35 and 408 / 0 / 8. **Known issue**: a texture or null slot read as a constant buffer faults on RDNA, and has never been seen to bite on this title |
| CK-R4 | row 4, the entry frame as a split | **done, and it overturns the assumption** | at the entry second on the warm pair: preparing **0.3 ms**, copies **0.0 ms**, while the maker's window there carried the longest take at **1,116.3 ms** (`entry-keep-off-1`: translations 747.1, the entry's read 1,113.5, driver 44) against a longest frame of **5,170.2 ms**; `entry-keep-on-1` the same shape at 747.1 / 719.6 against 3,498.3. So the entry is **not** the texture sends, and of what is there the maker is about a second — the register's own branch applies: row 3 buys first-use waits, not the entry frame |
| CK-R3C | row 3's control, the interior load as it stands | **done** | `interior-load-1`: the load second (6,495.2 ms longest frame, preparing 0.1 ms, copies 0.0) carried **50,360 takes, 959 made, 49,401 without a create**, longest take 342 ms. The load's own frame is again neither sends nor creates; what warm-on-create moves is the 49,401, i.e. first-use waits, and this run is the before |
| S13-R | the s13-restore experiment: s13 restored on a sentinel-aware stride | **run 2026-12-17: SMEARED** | `s13restore-1` (binary `f961f6e0…`, branch `lane/s13-restore` `f72af05d`, snapshot `s13restore-1.snapshot-122147Z.play.log`): the smear returned. **s13's routing is not restorable as-is**; the stride was never the suspect. The live lead is that s13 drops writes and atomics through a constant-buffer slot where master performs them — next step, if s13 is ever revisited: count the drops in a `--diag` build and route the console's access as a counted refusal instead of a silent skip. Owner's decision: s13 stays reverted as a known issue; the fault class it guards has never been observed on this title |
| I-S17 | s17's dedup counter | **open** | the `GLOBAL_ENTRIES`-per-call line prints on no line under any switch set, so s17's accept line cannot be read from a log at all |
| I-ALIAS | `LARP_ALIAS_SHARE=1` in `~/.config/larp/linux.env` | **closed 2026-12-17** | the override was removed from the local env file by the owner's decision, so s7's threshold decision is no longer masked in a run launched through `linux/run.sh`; no run has read s7's arm yet |
| I-HEAPLINE | the heap line's level | **open** | it is `debug` and `LARP_LOG` is capped at `info` in release builds, so the CBV counters were only readable through a throwaway build; and the counters are event counts, not a gauge of slots holding a descriptor |
