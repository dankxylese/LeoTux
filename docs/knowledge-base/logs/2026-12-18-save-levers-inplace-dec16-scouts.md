# /save — the lever batch lands 30 fps at the dense spot; the Dec-16 A/B; the 2026-12-18 upstream scouts

The session that continued the 30 fps plan from [the 2026-12-17 dense-scene save](2026-12-17-save-30fps-dense-scene.md):
the gap-defaults dig, the four lever lanes, the room-exit dig and its two lanes, the in-place uploads
that put the busy spot at 30 fps, the Dec-16 fidelity/performance A/B, G-1, and the first scouting of
the three upstreams since the GitHub DMCA block (larp's own forge, the larp-amd mirror, vodka live).
Master at the close: `fae2d037` (code `17c4edf2`; the cap-removal merge `23442351` and the comment
`8e8732fe` after it; release binary built at `555456ac`: `9e4ef3ae…`). Register:
[`../work-register-2026-12-17-30fps.md`](../work-register-2026-12-17-30fps.md) (rows T30-28..T30-37).
Companion: [`2026-12-17-remaining-items-lanes-and-runs.md`](2026-12-17-remaining-items-lanes-and-runs.md).

## The result

- **The busy spot holds 30+ fps.** `dense-default-1` (2026-12-17, `18af3314`, binary `5fcc2e3b…`):
  35.35 ms / 28.35 fps median, dense spot per-sample 36.45 ms → `dense-levers-2` (`9c079212`, the four
  lever lanes): 34.0 / 29.4, spot 34.8, prepare 5.6 → 3.4 ms, between lists 5.06 → 4.51 (snb 2.37 →
  1.66) → **`dense-inplace-1` (`17c4edf2`, launcher defaults + `LARP_INPLACE_OBJECTS=1`): 32.65 ms /
  30.55 fps over 42 in-world samples, dense spot (≥6000 draws, n=32) 33.00 ms / 30.3 fps; p90 35.6,
  max 39.2, zero over 60 ms**. Mechanism: in-place line 96.29 % in place (buffer objects 67.4 ranges
  17.81 MB, taken 9.8 / 8.12 MB); copy queue buffer objects **2.7 copies (0.51 MB) vs 70.6 (18.41)**
  and taken **0.2 (0.11) vs 10.0 (8.23)**; copy-queue wait 1.536 → 1.113 ms; between lists 4.512 →
  3.468; graphics queue 28.77 ms; pair 4.667. Owner: clean, 30–31 fps at the spot.
- **`play-best-1`** (7-minute free play on the same config, the mission through the four-teleport
  scene): 84 in-world samples, **median 30.15 ms / 33.15 fps**, mean 30.93, p90 36.6, max 43.0, zero
  over 60 ms, worst frame 341 ms; 56/84 ≥30 fps, 3 ≤25; buckets <4k 26.2 (38.2 fps, n=21), 4–6k 29.2
  (34.2, n=31), 6–8k 34.1 (29.3, n=19), 8–9.5k 36.5 (27.4, n=13). The owner: the teleport scene that
  used to show textures missing and loading lazily now has **all textures present**.
- **The Dec-16 A/B** (`dec16-compare-1`, tree `a4f1f149`, binary `db3bbe13…`, built in a detached
  worktree; vs `play-best-1`; both 84 samples, spans 426.95 vs 426.49 s, same scripted mission, mean
  abs draw difference 1,003): dec16 median 31.7 ms / 31.55 fps vs today 30.15 / 33.15; p90 37.3 vs
  36.6; max sample 47.8 vs 43.0; ≤25 fps samples 5 vs 3; preparing 5.50 vs 4.55 ms; draw-matched
  buckets <4k 28.15 vs 26.20, 4–6k 30.90 vs 29.20, 6–8k 32.20 vs 34.10 (noise, n=18), 8–9.5k **38.35
  vs 36.50**; the old build's heavy tail reads 38–48 ms (21–26 fps) where today holds 33–36. Paired
  delta median −0.95 ms. The route mostly sits at 4–7k draws where the batch yields ~1–2 ms; the big
  42→35 ms gains live in the dense spot's shadow-caster pair and the entry bursts. **Fidelity**: the
  owner judged no visible differences between the builds (hard to judge without recording both);
  the config/code delta that could affect fidelity is listed in §6.
- **G-1 closed**: `refused-write-1` (diag build `0cab2585…`, `LARP_REFUSED_WRITE_REPORT=1
  LARP_HEAP_LINE=1`): translations re-made with the switch (19,548 shader-cache files), 86 heap-pass
  lines — **"heap stores or atomics through a slot the guard would refuse, so far: 0"** in every
  line, refused views 0.
- **T30-8 (reference route A/B)**: fed-upload off is ~1.5 ms worse draw-matched (8–9.5k 36.05 off vs
  34.50 on; copy queue fed class 1,702.8 copies / 29.69 MB vs 575.3 / 0.27; preparing 5.15 vs 3.75) —
  keep the default. Submit-ahead off is a wash at the reference route (6–8k 34.60 vs 34.80; 8–9.5k
  34.70 vs 34.50) — keep the default.
- **Shaders are closed**: the post-bits-3+4 dig puts the pair at its static floor (PS 3,070 → 2,555,
  VS 4,858 → 3,840, pair 7,928 → 6,395, delta fully accounted); the remaining static ceiling is
  ~0.16 ms and `dense-float25-1` (bit 0) was null (pair 4.888 vs 4.801) — keep `LARP_HOST_FLOAT=24`.
- **`LARP_MIP_SEND_MAX` failed its first run** (`dense-mipcap-1`: cars dirt everywhere, roofs
  flashing, headlight/fender textures missing, road texture lagging the drive) — stopped, voided, the
  cap removed; the verified `send / make` + `send / copies` split rows and the texevents unsent-entry
  handling stay.

## What landed

- **Gap-defaults dig** (`run-dirs/fleet/2026-12-17-gap-defaults-dig.md`): dense-default-1 = 29.49 ms
  GPU + 5.063 idle (unsent 2.13, snb 2.37 = 1.50 per-submit-boundary + 0.84 exposed copy wait, inside
  0.57); prepare 4.77 (≈900 tiny fed-heap copies = 0.86 of `emit`; buffer-object loop in
  `texture_send / other`); six levers ranked.
- **Lane `s30-copy-instr`** (`b0ca91a1`): `CopiesGather`/`CopiesNote` rows, pending guard/push timing
  on the COPY_WAIT_SMART line, `Host::copy_pending` Mutex → RefCell (all holders under the submission
  lock). Verifier PASS WITH NOTES; record counts corrected `6ec3e9eb`. T30-29.
- **Lane `s30-fed-stripe`** (`2bca4fa8`): `direct_plan` — buffered small fed-heap writes stay
  coalescing while a stripe's copy is pending; no switch; PASS WITH NOTES. T30-30.
- **Lane `s30-ahead-fold`** (`f0220501`): the layer's ahead lists (object_send, mips_send, texture_drain
  uploads, readback sites) fold into the submission's `ExecuteCommandLists`; descriptors stay before
  the call, only `mips::sent` deferred; `cardzones::layer_folded`. First verifier FAIL (deferred
  descriptor writes raced the title lists), fixed `43cacf25`, re-verify PASS WITH NOTES. T30-31.
- **Lane `s30-bufobj`** (`9c079212`): buffer-object open-uses loop is its own `submit: bufobj uses`
  stage, deduped before `in_class()`; `SeenObjects` holds the Arcs (ABA). First verifier FAIL (docs
  gate), fixed `0b9d3cea`, re-verify PASS WITH NOTES. T30-32.
- **Lane `s30-mipsend-smooth`** (`17c4edf2`, cap removed in `23442351`): `MipsMake`/`MipsCopies`
  split rows kept; the `LARP_MIP_SEND_MAX` whole-change cap was added, its first run failed visually
  (`dense-mipcap-1`, attempt-1 kept: send max 3.60 = make 0.99 + copies 2.11 + other 0.51 vs 6.71 off),
  and was removed (`2aa62ff5..b0ed90be`); texevents unsent-entry handling kept inline; diagnosis per
  symptom in the lane record §8 (`docs/knowledge-base/logs/2026-12-18-lane-s30-mipsend-smooth.md`);
  route (a) (offload creation) rejected — make is 0.99 ms of the 3.60 burst and fixes no deferral.
  Removal verifier PASS WITH NOTES, notes folded `8e8732fe`. T30-35.
- **Lane `s30-inplace-objects`** (`b139aaac`): `LARP_INPLACE_OBJECTS` (default off) — buffer objects
  and taken buffers written in place in mapped GPU_UPLOAD heaps, fed-heap discipline (marks, cut /
  executed under `OWNED_SENDS`, PENDING blocks writes, SFENCE/write-order epoch, fallback to
  queueing); new `inplace.rs`, start line + per-frame counter. PASS WITH NOTES (notes: `made::at`
  counters absent on the new heaps; no post-cut/epoch tests; record RED codes). T30-36.
- **Room-exit dig** (`run-dirs/fleet/2026-12-18-room-exit-dig.md`): the ≥40 ms windows are transient
  warm-up — 48.1 ms at 01:35:19 and 44.1 at 01:36:35: budget 48.05 = queue 32.66 + between lists
  15.39 (unsent 11.73 ≈ worker prepare incl. one title-side 337 ms stall; snb 2.85, 93–95 % copy-queue
  wait); `mips::take` drains all landed ops in one `mips_send` (123 textures, 566 copies, 56.74 MB,
  mips/send 6.71 ms); GPU profile 1,767–1,901 kinds, RT builds 1.3–1.5 ms, depth twins 0.67, compute
  7.4, no shadow pair, no pipeline creation. Plan ranked 1–6. T30-34.
- **Post-bits-3+4 dig** (`run-dirs/fleet/2026-12-18-postbits3-4-dig.md`): pair at its static floor; no
  lane. T30-37.
- **Owner decision**: T30-10 (upscaling) declined — no upscaler, the game stays as it is (`3ebd9509`).

## Runs recorded (tracker rows, store `performance.jsonl`)

| run | config | median | dense-spot / notes |
|---|---|---|---|
| `dense-levers-2` | defaults, four lever lanes (`9c079212`) | 34.0 ms / 29.4 fps | spot 34.8; prepare 3.4; between lists 4.51; pair 4.80; budget 14,365–14,377 MB |
| `dense-dump-1` | defaults + `LARP_SHADER_SAVE` (`9c079212`) | 31.4 ms / 31.9 fps | 109 samples; spot 34.9; dump pixel 25,709 → 22,785 B, vertex 43,640 → 37,792 B; entry 43.1 ms (23.2 fps) vs 48.1 |
| `ref-default-1` | defaults, reference route (`9c079212`) | 34.0 ms / 29.4 fps | building-exit drop ~25–26 fps (was ~21); baseline for the two off arms |
| `ref-fed-off-1` | `LARP_FED_GPU_UPLOAD=0` | 31.35 ms / 31.85 fps | scene-confounded; draw-matched 8–9.5k 36.05 vs 34.50; fed class 1,702.8 (29.69 MB) |
| `ref-ahead-off-1` | `LARP_SUBMIT_AHEAD=0` | 31.8 ms / 31.4 fps | wash (34.60/34.70 vs 34.80/34.50); submitahead lines absent |
| `refused-write-1` | diag build, `LARP_REFUSED_WRITE_REPORT=1 LARP_HEAP_LINE=1` | 30.65 ms (diag) | G-1: 0 refused heap writes, 0 refused views |
| `dense-inplace-1` | defaults + `LARP_INPLACE_OBJECTS=1` (`17c4edf2`) | 32.65 ms / 30.55 fps | **spot 33.00 / 30.3 fps**; in place 96.29 %; copy-queue wait 1.113 |
| `dense-float25-1` | defaults + `LARP_HOST_FLOAT=25` (`17c4edf2`) | 31.7 ms / 31.5 fps | null arm: pair 4.888 vs 4.801; keep 24 |
| `play-best-1` | defaults + `LARP_INPLACE_OBJECTS=1` (free play, not recorded) | 30.15 ms / 33.15 fps | 84 samples, 7 min, mission teleport scene clean |
| `dec16-compare-1` | `a4f1f149` / `db3bbe13…` (free play, not recorded) | 31.7 ms / 31.55 fps | paired A/B vs play-best-1: p90 37.3 vs 36.6; 8–9.5k 38.35 vs 36.50 |

Void, not recorded: `dense-levers-1` (a background game held ~6.5 GB VRAM: card budget 7,709 MB vs
14,329 → 43.1 ms; `watch-run.py` now prints the budget), `ref-default-1.attempt-1` (broken mission
entrance), `ref-fed-off-1.attempt-1` (owner died in-game), `dense-mipcap-1.attempt-1` (visual
regressions, above).

## Gates run for this save

Merged tree `555456ac`: both `cargo check -p larp --target x86_64-pc-windows-msvc --tests` arms
(normal / `--features diagnostics`) exit 0, 0 warnings; docs suite 11 files OK;
`check_no_game_data.py` exit 0; `play.sh --self-test` ok; release rebuilt `9e4ef3ae…`; Wine gate on
the merged tree **`larp-gpu` 872 passed / 0 failed / 35 ignored, `larp-hle` 413 / 0 / 8** (logs
`run-dirs/review-gates/2026-12-18/larp-gpu-t30f.log`, `larp-hle-t30f.log`; export `XAUTHORITY` for
the hle window test). Worktrees retired. Docs-only after: this save.

## What is left — the upstream scouts' list for the next session (2026-12-18)

**Read the three reports in full before taking anything** — they carry the complete ranked tables
(every commit, apply-check, cost, risk, accepting run), the PR/issue catalogues and the ruled-out
lists:
- larp: `/home/manse/A.Projects/GTA6-Emulation/run-dirs/fleet/2026-12-18-scout-larp.md`
- larp-amd: `/home/manse/A.Projects/GTA6-Emulation/run-dirs/fleet/2026-12-18-scout-larp-amd.md`
- vodka: `/home/manse/A.Projects/GTA6-Emulation/run-dirs/fleet/2026-12-18-scout-vodka.md`

### larp — live on its own forge `git.larpcity.xyz/larpcity/larp`, `main = 68c00690` (2026-12-17)

GitHub is DMCA-blocked (git 403, API 451); the forge has **178 commits past the frozen GitHub tip
`7a30928f`**, 910 open PRs catalogued in issue #4765. Fetch read-only into the clone as
`refs/remotes/mirror/main`; refresh with `git fetch https://git.larpcity.xyz/larpcity/larp main`.
Ranked picks (all absent from our log/registers):

1. **`9f1018d3` (#3045)** — defer loaded-texture detile off the placing thread: `hand_out_loaded`
   CPU-detiled every streamed texture on the placing thread (0.3–1.5 ms/MB; 15–100 ms per traversal
   burst); takes a byte snapshot, hands detile to a lazy `larp-detile` thread, job publishes `unsent`
   and queues Upload+Shows at landing, 256 MiB budget, falls back. **APPLIES CLEAN (+480/−93)**;
   follow-ups `c2ff68ba` (reader-gap fix), `6fc5c0e7` (cap from RAM), `edc05190`/`3cd5fb0c` (sender
   mutex removal) conflict — take the base then hand-port the three. Risk med; accepts on the
   room-exit/entry route (`preparing`/`unsent` falls, 48.1/44.1 ms → steady 34.5, picture clean).
2. **`8f9c7e96` (#6845)** — stop the commit guard stalling world load: `K32GetPerformanceInfo`
   (~4 ms/call, walks processes) → `GlobalMemoryStatusEx` (~1 µs); stop refreshing the commit guard
   once the world-load cap is reached (cap is a multiple of 64 so `marked` stays at cap and every
   creation re-read under its lock). Our `crates/larp-gpu/src/pipeline/make.rs:596-612` and
   `:1655-1660` are the exact pre-fix shape (`WORLD_LOAD_MAX = 256` at `:1640`); **hand port ~30 lines**;
   risk low; accepts on world entry (black-screen time, 4–5 ms serialized gaps).
3. **`245c7f9d` (#6364)** — RT updates reuse their build's kept decoded indices (no decode of packed
   indices on update: 97–150 decode dispatches/frame) and skip the compacted-size query when nothing
   reads it. Our `rt.rs` is pre-fix (`:2449`, `:3215`); needs **`86ae4598`** (#5464, applies clean;
   PERFORM_UPDATE validation + intra-batch overlap UAV barriers). +219/−50, 5/18 hunks reject after
   prerequisite; risk med; accepts on room-exit + RT spot (`layer: RT structure builds` 1.3–1.5 →
   ≤0.9; decoded buffers 97–150 → ~0; DRED clean).
4. **Mip-send burst trio**: **`3bb6c427` (#6457)** make mip textures ahead of the drain on one
   `larp-mips-ahead` thread (`Weak<Hosted>` try_send, per-try cell, `Maker::Ahead`; `mips.rs` hunks
   clean, 15/27 reject in texevents/host — hand port); **`4321006b` (#4404)** index large texture
   batches (lazy HashMap > ~96) and wave-batch disjoint mip barriers in `Host::mips_send` (3/3 hunks
   reject; ~340 lines + tests); **`58f4edc2` (#6797)** parallel detile + make-ahead worker pools
   (`WorkQueue`, needs #4). Accept on room-exit (`mips/send` make ~0, copies fall, picture clean).
5. **Mip lock & reads**: **`13d9b4f1` (#4448, APPLIES CLEAN 7/7)** release the mip lock before
   reading upload memory in `level_image` (upstream worst lookup 326.9 → 0.007 ms); **`fad4e5d2`
   (#4969)** AVX2 streaming loads for unsent mip reads; **`f93a07e9` (#4011)** retain depth twins and
   owned textures on `HostList` in legacy barriers (code hunk clean; our `list.rs:1069-1110` is the
   pre-shape; depth twins 0.673 ms at room exit); **`17ee07f4` (#5563/#5576, CLEAN)** clamp a twin
   copy's subresource range; **`2ba567bc` (#252)** accept `ALL_SUBRESOURCES` with trailing fields for
   stencil twins (our `host.rs:4720` pre-shape; hand port). Plus `c68ecc2f` (#200) batch RT/BVH
   descriptor reads, `5bcdd98a` (#134) route geometry tile mappings onto the copy queue (vs
   `b0d219e6` #5499 whole-commit VRAM spend), `81733f2f` (#150) slot-upkeep worker (lane-sized),
   `eb32d257` scale kept-mip ceiling with headroom, `41ad4993` (#6458) keep world-load pipelines by
   default within commit headroom (pairs with #2).
6. **Clean old-range picks revived**: `d6310f96` (#1025 finals refresh, CLEAN), `b0d219e6`/`5bcdd98a`
   (tile mappings), `27deb6d0` (GPU_UPLOAD staging under Wine, CLEAN), `3fe1d518` (#5145, CLEAN),
   `3384f9f0` (#6491, CLEAN; lock-order inversion in staged-view retire), `7ad8040b` (#6652) freed
   buffer-view slots, `ebd92b72` (#1642) first-use wait escalation, `92a9e408` (#118) shader-cache
   fsync/drop fixes, `28722094` (#192) `LARP_KEEP_COMPUTE`, `a54a203a` (#257) per-identity warm
   manifests, `25f5fdf8` (#6886) world-load pipeline reservations.
7. **Shaders (lane-sized, opt-in)**: `0a7a86bd` (#232) native SM 6.2 FP16 lowering behind `LARP_SHADER_OPT`
   bit 1024 with a device probe (+7.7 % claimed; 18 files, 102 hunks conflict); `2e254adc` (#224)
   fold scalar diamonds / sink cheap DXIL at bits 2048/4096; `faf162a6` (#273, CLEAN) signature row
   ordering; `143d75f3` (#226) `LARP_WIDE_JOINS_ANY_GROUP`; `d77e3a67` (#222) `LARP_SHADER_D2`;
   `196630ef` (#221) helper-lane waterfalls; `7e525d66`/`7a13e445`/`3e602471` FG correctness fixes
   (parked until FG unparked); `b5360b09`/`8644240d` frame-spin pacing; `01c1a913`/`337f8646`/`b994ce6f`
   alias/streamed-arena memory; `441178b1` direct dispatch 65535 cap.
8. **Proposed PRs and issues (not merged)** in the report: ~30 relevant open PRs with fetched commit
   hashes — e.g. **#4910 `5d358114`** dense heap partial scan, **#3900 `0910367b`** dirty-span
   buffer-object uploads, **#2253 `46ee3524`** copy-queue uploads ahead, #771 scoped copy barriers,
   #4136 `fa778732`, #4258 `4a2f9c3d`, FG artifact fixes #3968/#3969/#4130 — and issues #6158
   zero-fill cost, #4810, #2094, #4505, #486.
9. **Ideas to re-implement**: copy-wait class attribution (`4009a7ec` ~150 lines), mip make-ahead cell,
   wave-batched mip barriers, world-load commit guard (`8f9c7e96`), failed allocator make retry
   (`47207067` #4950; our `texheap.rs:76` `OnceLock<Option<Allocator>>` caches failure forever),
   clear-don't-copy for pooled targets (#6158), skip empty indirect dispatch tails (`cb9f97dc`; ~375
   indirect executions/frame), join pre-sends into one list (`d659cb9a`), per-list draw counters,
   startup overlap line, native-16 probe.

### larp-amd — GitHub now DMCA-blocked too (451/403); mirror `git.gtahub.st/github/iceboerg00--larp-amd`, `main = b6f89491` (amd-4.7.4)

**0 new commits** since the 2026-12-17 scouting; 145 open PRs / 329 open issues unchanged (read via the
mirror's Forgejo API; patches fetchable as `.../pulls/<N>.diff`). Ranked unpicked work:

1. **`LARP_DEPTH_ONLY_WAIT`** (4.7 `5414ec2`; make.rs / host.rs) — a draw into a depth target alone
   (no RTs, depth on) is `lasting()` → waits in full for its pipeline like a dispatch (fixes the
   "shadow cache never commits with dropped casters for 15–30 s" class). Our heavy dense pass is
   exactly targets-none D16 (T30-3 audit) and our `lasting()` (`make.rs:322-325`) is computes +
   bake only, so `LARP_PIPELINE_WAIT_MS=8` can drop a first-use depth-only caster. ~50-line hand port
   + switch/manifest/tests; risk low; accepts on a cleared-cache entry/room-exit run (shadow spot
   picture, first-use drop counter).
2. **#1404** (open, Triv89, 2026-12-15; head `96312012841e`) — `pieces.rs`: `release_room` never
   signals `DRAINED`; `take()` clears bytes of makings in progress → a making can sit in
   `wait_for_room`'s 1 s timeout (1 s freezes while driving). **APPLIES to our HEAD with fuzz 2**
   (+118/−13 incl. tests); our file has both defects (`pieces.rs:868-872`, `take()` sets `s.bytes=0`).
   Risk low; accepts on entry counters (`WAITS`/`WAIT_TIMEOUTS`) and a drive segment.
3. **`b6f89491` `LARP_EXP_WINDOW_CULL_ORDER`** (PR 1127, port of PR 5243) — UAV barrier after each
   dispatch of `CS_DistanceWindowEmissivesCulling` (`a1f6cdf8…`) so its lit-window list is complete
   before readers; our `barriers.rs:1106` `Wait` has no per-dispatch wait; fixes night interior
   windows flickering/swapping tint. ~20-line hand port; risk low; visual checkpoint.
4. **#1412** (closed unmerged, Triv89, head `e6e611863138`) — opt-in `LARP_RQ_GUARDS=1`: guard the 8
   ray queries in replacements `3592426e3e9142d8` and `b58eb3ca6ee46427` against infinite components
   and zero directions (both replacements are live in our dense run; shader hunks **apply fuzz 2**;
   rest is hand port: `ray_guard.hlsli`, build.rs, shader_replace.rs, docs). Risk low, opt-in; RT-on
   DRED run.
5. **#1071** (closed unmerged) — cap `RayQuery::Proceed()` loops in `3592426e3e9142d8` at 4096 (site
   7 uses console bound `0xffffffff`); our replacement keeps the unbounded bound. Hand edit; risk low;
   RT stress DRED.
6. **`LARP_MESH_EXACT`** (4.7; `emit/meshexact.rs` + `meshcounts.rs`, 68 refs; default on in fork) —
   mesh programs report their own vertex/primitive counts instead of declared maxima; our
   `lower.rs:6784-6830` keeps declared maxima (title uses mesh shaders). Medium-high hand port;
   wrong counts → missing geometry; start report-only.
7. **`LARP_NATIVE_HALF_OPS`** (4.7; `half_convert.rs` + device probe) — native DXIL `half` ALU and
   hardware `legacyF32ToF16` when `Native16BitShaderOpsSupported` and a probe agree; our translator
   emulates f16 in f32 integer ops (91 narrowings = 1,547 of 2,555 PS ops). Medium hand port; must
   stay probe-gated and retranslate; dense A/B pair ms.
8. **`LARP_ZEROED_HEAPS` / `LARP_CARD_SPLIT`** (#712/#713) — zeroed card buffers in CPU-writable
   GPU upload heaps cleared through the mapping; RT scratch in `Brief` heaps. Medium port (memory
   accounting); accepts on long-drive VRAM curve.
9. **`LARP_SEND_AS_PREPARED`** (4.7; ~700 lines, `report` mode prices cuts with zero behaviour
   change) — split one submission at dependency-closed boundaries; the `report` mode is the low-risk
   first step on the ~1.1 ms copy-queue wait. Large port.
10. **`LARP_ASYNC_COMPUTE`** + **#1440** `LARP_RT_TOPS_ASYNC` — true compute queue + RT top builds on
    it (~0.2 ms/frame claimed); needs async-compute infrastructure (own lane; history of RX 6000
    ordering faults).
11. **Open PRs relevant besides ranked**: #1396 FOLD keeps heap index kinds apart (upstream
    `5a58cdce` #6121 still untaken), #1357 `LARP_WIDE_BARRIER_GUARD` (upstream `5abd782a` #5980
    untaken), #1444 `LARP_CBUFFER_ROWS`, #1404 (ranked), #1295 streaming stall ideas, #1340/#1407/#1173
    cardmem rules, #1227 draft present pacing (`PRESENT_PACING=1` ±2 ms 37→93 %), #1316 alias tiled
    (needs upstream #5693, absent here), #1374/#1391 async-compute-only, #1267 DXC rename. Closed:
    #873 RT loop/group-count clamps, #730 ray counters off, #842 wave64 half sums, #570/#567 Wine bits
    N/A on RADV, #1067/#1022/#1021/#1020 closed experiments.
12. **Ideas**: retire the seven ray-walking replacements as an A/B (4.7.4 deleted them; our dense run
    still loads all seven; translator now makes host ray queries); make memory-writing draw pipelines
    lasting; `LARP_ALIAS_DIRECT` (direct alias copies, no staging); `LARP_COMPACT_TEXTURES` /
    texheap fast search; `LARP_KEEP_COMPUTE` (#711); `LARP_DROP_UNBUILT_RT`; present pacing (#1227).
    Issues to watch: #1471 VRAM creep 1.6 → 21 GB/h on 4.7.4, #1473 heap index past end (0x887A0006),
    #1428/#1096 blocky shadows, #1309 tiled cascade shadows 24.04 → 26.19 FPS.

### vodka — GitHub live, fetched `origin/main = 6a4f304` (v0.7.7, 2026-12-17; 86 commits / 320 files since `bd9b7c2`)

1,052 open PRs / 478 closed-unmerged / 1,778 open issues surveyed.

1. **`f95c0ab` (RDNA #99) + `24c529a` texevents reader shards** — split the single texture-reader
   thread into address-hashed shards (SplitMix64 over page number, per-page FIFO); drain still reads
   unstarted events; upstream sizes shards 2 on ≤16T (`3ab56a9`); open PR **#2796** adds per-address
   head-of-line deferral. Our `texevents.rs:964-983` is one `larp-textures` thread; room-exit dig:
   `texture_send / drain` 1.04 ms weighted / 1.85 ms peak. Hand port ~100–150 lines (our `Late` has a
   single state mutex; hunks fail); add `LARP_TEXEVENT_THREADS` to `RUNTIME_ONLY`; risk low-med
   (same-page FIFO); accepts on the room-exit route (`texture_send / drain`, unsent/prepare).
2. **`17b0a51` (+ `7e11294` with caveat)** — replace legacy transition + global legacy UAV barrier in
   `HostList::card_constants_at` with scoped enhanced `D3D12_BUFFER_BARRIER`s; correctness (legacy
   UAV barrier does not establish `SYNC_COPY`/`ACCESS_COPY_SOURCE` after compute UAV writes → stale
   zeros in promoted 4-byte counters) and removes a full-GPU `SYNC_ALL` from a hot path. Helper hunks
   apply with `patch -F3`; our `host.rs:14436-14445` call site is a tuple, hand port ~20 lines.
   **Do not take `7e11294`'s source-side scoping blindly** — open issue **#3417** (RT reflections
   colour-crushed since v0.7.5) and open PR **#3472** trace a regression to it; start with
   `SYNC_ALL/ACCESS_COMMON` (17b0a51), add the scoping only with #3472's `LARP_COPY_BARRIER_SYNC_ALL`.
3. **`f5377c8` + `d0ac26f` pieces parts (#3009)** — split pieces' pending-upload map out of the table
   `STATE` mutex into a `PENDING` mutex with `PreparingGuard` cancellation; `take_into` reuses caller
   vectors; `d0ac26f` extends. Our `pieces.rs:284-309` is one `STATE` mutex; room-exit dig: 249.4
   pieces copies / 4.47 MB at 01:35:19 (122.5 / 2.79 at 01:36:35) vs 12.8 / 0.42 steady — the
   remaining entry-time copy class after T30-36. `patch -F3`: 7/8 then 14/19 hunks; hand port ~150
   lines + tests; risk med (piece lifetime/FIFO; upstream has cancellation tests); accepts on
   room-exit (`SmallTake`/`SmallCopies`, pieces counts/bytes).
4. **`19c68e6` (allocators part; #2375 / issue #3670)** — under Wine release an idle command allocator
   after 600 resets (`LARP_ALLOCATOR_RESETS` override; 0 disables), one release/frame via
   `queue::presented()`, so vkd3d/RADV return the command-buffer memory. Our `allocators.rs` keeps
   allocators in per-thread `Home` pools forever (ceiling 1,764 direct ≈ 113 MiB quoted). Issue #3670
   (RX 9070 XT): 600 resets vs off — 9-min FPS 42.90 vs 40.94, peak VRAM 14,059 vs 18,719 MiB,
   over-budget samples 0/53 vs 41/53, hitches ≥500 ms 0 vs 7. Hand port ~60 lines; add
   `LARP_ALLOCATOR_RESETS` to `RUNTIME_ONLY`; risk low-med; accepts on a 30+ min dense route (memory
   curve, allocator line, hitches).
5. **`0baee1c` (legacy barrier holds + saturating bounds subset)** — `LegacyOperand` keeps the
   `Arc<HostTexture>`/`Arc<Twin>` named by a legacy barrier until the list is done; `Layouts::state`
   uses `saturating_add` for `u32::MAX` subresource counts. Our `list.rs:1069-1113` returns raw
   pointers without holding; `resource.rs:2094-2096` plain add overflows. `patch -F3` applies 3/3 +
   2/2 (adapt the membership test to our barriers); risk low; fidelity/correctness (depth twins).
6. **`24c529a` larger parts (RT host-path / watch PageBits)** — RT publication under one MAP write
   lock per batch + scoped `LiveCache` + per-destination scoped UAV barriers (big port ~400–700 lines;
   our `rt.rs` pre-shape; targets host prepare/global barriers, not the GPU build mark); `watch.rs`
   `PageBits` radix table replacing `BTreeSet` pages (~200 lines; unmeasured CPU side).
7. **`d0ac26f` `landable` part** — `landable` should return `Option<usize>` and fail as device-removed
   when a queue's completed fence is `u64::MAX`; our `host.rs:6104` returns `usize` (removed device
   recycles flights). ~15 lines; low.
8. **`4d323f0` descriptor spin yield** — `READ_RECORD_YIELD = 64`, `READ_RECORD_SPINS = 128` instead
   of 2048 spins (ours `descriptor.rs:1330`); broad CPU hygiene; A/B against #1419's fix already in
   our tree (`a9d77b86`).
9. **`0e53bc9` frame part + issue #4056** — `plan`/`wait_until` absolute deadline measuring overshoot
   + `planned_us/blocked_us/late_us` in the framewait log; our `frame.rs:236-254/311-317` never
   measures overshoot and the missed-tick clamp (`:305-308`) is exactly #4056's extra ~33 ms sleep at
   a 30 cap. ~120-line hand port; risk med (every frame wait; needs capped + FG runs + unimpeded
   control); pacing/frame-generation priority.
10. **Proposed PRs and issues**: 1,052 open surveyed; direct to the picks — #2796 (texevents HoL
    deferral), #3472 (against `7e11294`), #3748 lazy depth twins, #3758 tight alignment
    (`ownedslab.rs:55` 64 KiB → 4 KiB; measured 436 → 396 MB on 8 GB), #1530 copy waits, #3431 watch
    slots, #3595 heap-pass helpers, #2258/#3443 RT CPU, #3699 Radeon world-entry hang,
    #2089/#3914/#4080 first-use, shadow/RT fidelity #3863/#4057/#4058/#2460, pacing/FG; closed
    #3348 (eager close; our tree already eager), #3897–#3899, #3691, #2204; issues #4083, #3224,
    #4056, #3885, #3670, #3975, #3849.
11. **Ideas to re-implement**: RT memory/lifetime family (`a88725f`, `658fe2e`, `41441a0`), copy-slab
    reuse + tight alignment (`f6426ea`, #3758), `3f1f5ef` CPU-prep leftovers (`HELD_LATELY` 64×2
    ways vs our 8 direct-mapped atomics), async list close (`f226c2b` — cardcalls `list.Close` 1.92 ms
    at the entry window; #3348 argues the opposite for deferred close), plain-ZLIB DirectStorage store
    (`2475487`; route/revisit idea), mips lock/loaded-drain (`c4a948a`/`7fc23cf`; not the burst lever),
    descriptor/stage thread-exit leaks (`9ae1b88`), shader cleanup (`b487da3` `skip_empty_edges` in
    `bitcode.rs` applies clean; `dedup_discards` #2512), mixed barrier coalescing (`2898e85`),
    adaptive mip-limit scaling (`cac12de`), FG fence safety.
12. **Ruled out / already ours**: wave32 pixel lane number, `LARP_COPY_SLAB`,
    `LARP_FED_GPU_UPLOAD`/`LARP_SUBMIT_AHEAD`/preload/idle split, `RangeSet`, `eae3498e` (#6164),
    `uint_buffer` flag; no base for `1280548`/`3090`/`#2571`/`b3fd722`/`907360f`/`8a34cee`/
    `ae5890b`/`5ebf5bc`/`976bcc1`/`75441f2`/`2898e85` (absent symbols); NVIDIA/Windows/launcher/data
    commits; `#3969`/`#2914` absent.

### Tracker

Upstream-watch rows and `../NOTES.md` updated in `fae2d037`: larp `68c00690` (forge), larp-amd
`b6f89491` (mirror; GitHub 451), vodka `6a4f304` (v0.7.7).

## Decisions

1. `LARP_INPLACE_OBJECTS=1` is the launcher-default candidate (30.3 fps at the spot, clean); still a
   switch, default off in code — whether the launcher exports it is the next defaults decision.
2. `LARP_HOST_FLOAT=24` stays; bit 0/25 null.
3. `LARP_MIP_SEND_MAX` removed — deferring whole mip changes is visible; the `send / make` +
   `send / copies` rows and the texevents unsent-entry handling stay.
4. `LARP_COPY_WAIT_SMART` stays off; the `copy_pending` mutex is gone (copy-instr lane).
5. The Dec-16 tree `a4f1f149` is the fidelity baseline; no visible difference found by the owner at
   the scripted mission; no further A/B unless a recorded one is wanted.
6. Scouting now goes through the mirrors: `git.larpcity.xyz/larpcity/larp` (larp),
   `git.gtahub.st/github/iceboerg00--larp-amd` (larp-amd), GitHub vodka live.
