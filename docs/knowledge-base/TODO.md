# TODO — the plan to 30 fps in the dense scene (2026-12-17)

The tree: larpcity/larp `645cc19` plus our delta, master `0eae7467` (code `1067d0bf`; 2026-12-21: s34 — meshreport host binder, `mips=3072` launcher default; a docs fix commit sits on top; on top of the
2026-12-18 13-lane fleet, `LARP_INPLACE_OBJECTS=1`, and the s33 follow-up fleet), Wine gate `larp-gpu`
1089 / 0 / 41 and `larp-hle` 418 / 0 / 10, host `larp-shader` 163 / 0 / 4. The
checklists are [`work-register-2026-12-18-upstream-picks.md`](work-register-2026-12-18-upstream-picks.md)
(the 2026-12-18 fleet, P1..P13) and [`work-register-2026-12-17-30fps.md`](work-register-2026-12-17-30fps.md)
(T30-*); this page is the narrative — the measurements the plan rests on and what would falsify
it. The queue before the fleet is [`work-register-2026-12-17.md`](work-register-2026-12-17.md) and
its predecessors ([`work-register-2026-12-13.md`](work-register-2026-12-13.md),
[`work-register-2026-12-11.md`](work-register-2026-12-11.md), and the old narrative of this page in git
history). Runs are in [`run-performance-tracker.md`](run-performance-tracker.md) and
`performance.jsonl`; sessions are
[`logs/2026-12-18-fleet-upstream-picks.md`](logs/2026-12-18-fleet-upstream-picks.md) and
[`logs/2026-12-17-remaining-items-lanes-and-runs.md`](logs/2026-12-17-remaining-items-lanes-and-runs.md).

## Status (2026-12-22): the queue is closed

The owner closed the remaining queue on 2026-12-22 — everything not in flight was dropped as not worth
taking (the upstream-pick backlog, F1/F2, async compute, the 2175/4223 splits, the optional hitch
arm). In flight: four s35 lanes — `lane/s35-prepsend` (the `prep_send` long-frame stage: dig → fix or
split), `lane/s35-meshexact-fix` (the `LARP_MESH_EXACT=1` black texture), `lane/s35-pieces-wait`
(larp-amd #1404 pieces wait fix), `lane/s35-shaderopt-default` (`LARP_SHADER_OPT=6271` launcher
default) — and the 2026-12-22 scout pass over the three upstreams. New work comes only from the scout
reports (`run-dirs/fleet/2026-12-22-scout-*.md`) and these lanes; the registers and the narrative
below are history. Last run batch (s34, master 1067d0bf): defaults 33.15 ms, combined 32.35 ms,
mesh-exact VOID.

## Next session (owner, 2026-12-22)

- **Scripted benchmark pickup — all four lanes approved to go forward next session**: L1 static
  RVA/prologue verification of PengVIn's `script_call` natives against our image + hooks-table draft (no
  run); L2 `LARP_INPUT_SCRIPT` extensions (loop + mouse motion) with one pad-only route run; L3 read-only
  `script_call` tick prototype; L4 actuator natives/route port, then the optional camera flight. Dig:
  `run-dirs/fleet/2026-12-22-benchmark-pickup-dig.md`.
- **PengVIn comparison (2026-12-22)**: page `run-dirs/fleet/2026-12-22-pengvin-comparison.md` — on our own
  route (owner-driven, 74 x 5 s samples) PengVIn reads 40.11 ms median (buckets flat, 37.6/40.2/40.1/42.2)
  against LeoTux `s34-combined-1` 32.35 ms (27.2/31.2/33.3/41.1); their Rush hour flights 25.0-25.1 fps
  (3 exports, one the landing-screen shortcut). Setup, patched build and captures under
  `run-dirs/pengvin-comparison/` (local 600 s light-ring patch `light-ring-600s.patch`).
- **Pending s35 runs** (rebuild the binary from 853bb6ca first): `s35-default-1` (defaults now carry
  6271), `s35-meshexact-1` (read `fallback F [counts not uniform=K]`), `s35-hitch` (the nine `send_*_ms`).
- **Scout picks triage** (larp `3f9b8d5c`, vodka `e71f45ab`) still awaiting the owner.

**The lanes returned 2026-12-22:** `s35-meshexact-fix` (`c662d7c6` — exact count plan fails closed
unless the counts are group-uniform; a lane-derived count cone under the host wave32 was the defect),
`s35-prepsend` (`aad12d20` — dig: the long frame is `Host::submit`'s send span; the hitch detail line
now splits `prep_send` into `send_pieces/texture/bufobj/small/cuts/signal/tiles/card/other_ms`),
`s35-shaderopt-default` (`00aa8d93` — `LARP_SHADER_OPT=6271` launcher default; the AGENTS.md line
awaits the owner), `s35-pieces-wait` (closed — #1404 was already in the base, `a6e99156`).
Verified (three PASS WITH NOTES; one verify FAIL on record formatting, fixed) and merged to
`integ/s35` (4d6cd9cf) and master `853bb6ca`; gate larp-gpu 1093/0/41, larp-hle 418/0/10, host
larp-shader 166, larp-core 116. Pending runs (rebuild first): `s35-default-1` (defaults now carry
6271), `s35-meshexact-1` (read `fallback F [counts not uniform=K]`), `s35-hitch` (the nine
`send_*_ms` parts). The scout reports' picks await the owner's triage.

## Where the time goes (the measurements the plan rests on)

- Reference route: `tenlanes-1` 31.1 ms / 32.2 fps median, 4,777 draws, zero over 60 ms. The four
  2026-12-17 runs read 37.05 / 37.5 / 40.5 / 41.2 ms at 6,667 / 7,307 / 7,832 / 7,913 draws — a scene
  comparison, no controlled A/B has moved the median yet.
- **The dense scene is card-bound and one shader pair is the frame.** `dense-profile-1` (2026-12-17,
  `bec81250`): dense window median **42.15 ms**, prep 4.8 ms, copies 0.2, GPU column 4.6; vertex
  `5d627391703fcb4c` + pixel `4a399c417a239bc8` (targets none, depth D16_UNORM, triangle list, all
  indirect) across **four pipeline keys** = **12.24 ms a frame** (max 23.2) — **29 % of the frame**;
  ~375 indirect executions a frame; the argument records are in no CPU-readable host copy. Earlier
  `launcher-defaults-2` read 43.6 ms with the same pair at 15.5 ms; `pass-name-1` 5.5 ms at 109 draws.
  The audit (`2026-12-17-depth-pass-audit.md`) says this is the title's shadow-map caster; the PS is
  alpha-tested and cannot be dropped; the pair includes a 43 KB vertex shader (1,026 calls, 193 raw
  loads). The DXIL is dumped in `run-dirs/leotux-645cc19/shader-dump-dense-profile-1/`.
- **Inside the pair, the pixel translation is the bloat.** The DXIL profile dig (`2026-12-17-dxil-profile-dig.md`)
  disassembled the dumped shaders: PS 4,981 translated instructions against 401 native (12.4× inflation),
  VS 4,858 against 1,678 (2.9×). **91 copies of the 42-instruction f16_bits rounding sequence are 3,822 PS
  instructions (76.7 %)**; upstream #3825 (f32→f16 nearest-even, 17 ops vs 42, bit-exact) removes 2,275
  instructions (45.7 % of the PS, 23.1 % of the pair). The VS has 330 `legacy_mul` guards (1,043 instr,
  21.5 %; the merged #6284 caps that at 10.6 % of the pair). Host-float #484 is ~1.3 % of the pair
  (bit 0 only), #5515 has zero sites, CFG simplify ≤0.7 %.
- **After the f16 landing** the second profile (`2026-12-17-dxil-profile-postf16-dig.md`) reads PS
  **3,070** instructions (−38.4 %; 91 × 21-op cores + pack/widen = still 76.7 % half-float) and the VS
  unchanged (4,858; #6284/#3758 folded 0 sites there). Ranked next cuts: VS `legacy_mul` guards as a
  plain-product bit (1,034 ops, 13.0 % of the pair), dropping the NaN arm of `f16_bits_rne` (455 ops,
  5.7 % of the pair), `LARP_HOST_FLOAT` bit 0 as an A/B, and folding `legacyF16ToF32(imm)` (≈1 %).
- **The f16 narrowing landed and moved the dense scene**: `dense-verify-1` (2026-12-17, `38541b78`)
  draw-matched against `dense-profile-1`: the heavy pair 12.91 → **6.56 ms** median (down 49 %), the
  frame 22–24 → **26–28.6 fps** at 6–9.5k draws (35.0 ms median in its 33 in-world samples, p90 39.7,
  zero over 60).
- **The whole 6.56 ms was the pixel stage, and cutting it exposed the next limit**: `dense-probe-1`
  (measurement-only pixel probe) dropped the graphics queue 32.51 → 26.87 ms and removed the pair
  from the card-time list entirely, yet the frame stayed 35.8 ms — the card is now starved by
  **between-lists gaps of 9.4 ms** (submission not yet sent 5.1, sent and not begun 3.7, copy-queue
  wait 3.1). `dense-verify-1` was GPU-near-saturated (32.5 of 35 ms).
- **The gap dig splits the 9.4 ms** (`2026-12-17-gap-dig.md`): 5.065 ms "a submission not yet sent" is
  the title's own cadence plus the layer's inline prepare (~1–1.6 ms of it); 3.744 ms "sent and not
  begun", of which 3.079 ms is the per-submission copy-queue wait (`behind_copies`, host.rs:9240-9260).
  Ranked levers: `LARP_FED_GPU_UPLOAD=1` (addressable ≈4 ms: prepare 6.49→4.77, behind-copy-queue
  3.08→0.7 on the other-route measurements), the conditional copy wait (lane `s30-copy-wait`),
  `LARP_SUBMIT_AHEAD=1` (erases the unsent gap but adds a 10.15 ms present drain). `LARP_PIPELINE_WAIT_MS`
  and `LARP_DSTORAGE_*` do nothing for these gaps. So 30 fps needs both: a further PS cut (the T30-20..22
  lanes) and the CPU/submission pacing (T30-23 code lane + the T30-24 dense arms).
- **The four batch-4 arms at the dense spot** (`a792e161`, draw-matched where possible): `LARP_HOST_FLOAT=24`
  (bits 3+4) is the frame winner — heavy pair 6.56 → **4.89 ms**, 34.2 ms / **29.3 fps** median
  (30.1 fps at 6–7k draws, 38.3 at 7–8k); `LARP_FED_GPU_UPLOAD=1` ran (prepare 4.6, behind-copy-queue
  0.83) but frame in noise; `LARP_SUBMIT_AHEAD=1` erased the unsent gap with present wait 0.057 ms,
  under noise; `LARP_COPY_WAIT_SMART=1` skipped 0.0 in the dense scene (no change) and one 1,056 ms
  preparing stall appeared with the **mip store at 1,966 of 2,048 MiB** (0.48 dropped) — a separate
  lead (T30-26 — the dig cleared the mip store: the 1,056 ms was 1,050 ms in the small_send/copies
  glue with a 1,017 ms `list.Close` on another thread, `Host::note_copy_dests` of COPY_WAIT_SMART its
  suspect; the switch stays off). The three other levers are now **the launcher's defaults**
  (`18af3314`): `LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`, `LARP_SUBMIT_AHEAD=1`; the proof run
  `dense-default-1` is conditioned and awaits the owner's green light.
- Layer CPU is not the dense scene's limit: preparing ~4.6–5.8 ms, copies 0.2–1.15 ms
  (`/emit` 0.85 over ~895 fed-heap copies, not 4,302 — per-copy dig), GPU column 1.8–4.7 ms, and the
  card is 100 % busy only in the dense area.
- A 7900 XTX is stronger than the console GPU; a 109-draw depth pass costing 5–15 ms on it is not raw
  compute — it points at the translated shader's cost, geometry volume/overdraw, a pixel stage the
  depth pass does not need, wave64 vs wave32, or RT work riding in the pass.
- **After the defaults run the idle is measured** (`2026-12-17-gap-defaults-dig.md`, `dense-default-1`):
  the frame is 29.49 ms GPU + 5.063 ms idle — unsent 2.13 (≈1.36 worker-side prepare / ≈0.77 title),
  sent-not-begun 2.37 (1.50 per-submit-boundary latency + 0.84 exposed copy-queue wait), inside 0.57;
  prepare 4.77 (≈900 tiny fed-heap copies are 0.86 of `emit`; the buffer-object loop sits in
  `texture_send / other`). Three code levers merged 2026-12-17: fed-heap stripe/coalescing
  (T30-30, ~0.83 ms of prepare), fold the layer's own ahead lists into the submission's
  `ExecuteCommandLists` (T30-31, ~0.53–0.65 ms of snb), the buffer-object loop out of `texture_send`
  (T30-32, ≤0.5 ms). Pending: the dense A/B on the merged tree, a fresh post-bits-3+4 shader dump
  (`dense-dump-1`), the remaining static shader cuts (~0.3–0.4 ms), and in-place object/taken uploads
  (≤1 ms, not started).
- **The room exit after a cut scene** (`2026-12-18-room-exit-dig.md`, `dense-levers-2`): two transient
  ≥40 ms samples (48.1 ms at 01:35:19, 44.1 at 01:36:35) before the spot settles at 34.5 ms. Budget
  48.05 = queue 32.66 + between lists 15.39 (unsent 11.73 = worker prepare — `mips_send` drains all
  landed ops in one submission: 123 textures, 566 copies, 56.74 MB, `mips/send` 6.71 ms — plus one
  title-side 337 ms stall; snb 2.85, 93–95 % copy-queue wait); a different GPU profile (1,767–1,901
  kinds, RT builds 1.3–1.5 ms, depth twins 0.67, compute 7.4; no shadow pair, no pipeline creation).
  Plan: (1) smooth/offload the mip-send burst (`s30-mipsend-smooth`), (2) in-place uploads for buffer
  objects and taken buffers (−1.5..−2.5 ms entry, −0.8 ms steady; `s30-inplace-objects`), (3) RT
  builds (diagnostics first), (4) depth twins (+0.4 entry), (5) kept-mip ceiling 3,072 arm, (6) the
  337 ms stall (`LARP_STORE_STATS`).
- **Upstream picks scouted 2026-12-18 (not yet triaged)** — the full list with context and report
  links is in [`logs/2026-12-18-save-levers-inplace-dec16-scouts.md`](logs/2026-12-18-save-levers-inplace-dec16-scouts.md)
  §"What is left". Tops: larp forge `68c00690` (178 commits: `9f1018d3` detile off the placing thread
  — applies clean; `8f9c7e96` K32 commit guard; `245c7f9d` RT decoded-index reuse; mip-send trio
  `3bb6c427`/`4321006b`/`58f4edc2`; depth-twin retention `f93a07e9`); larp-amd mirror `b6f89491`
  (`LARP_DEPTH_ONLY_WAIT`, #1404 pieces room-wait fix, #1412 ray-query guards, #1071 loop cap);
  vodka `6a4f304` v0.7.7 (texevents reader sharding `f95c0ab`+`24c529a`; scoped enhanced barriers
  `17b0a51` — not `7e11294` blindly, #3417; pieces split `f5377c8`+`d0ac26f`; allocator retirement
  `19c68e6`). Reports: `run-dirs/fleet/2026-12-18-scout-{larp,larp-amd,vodka}.md`.

## The order to work them

1. T30-1 (dense profile run, owner green light) and T30-2/T30-3/T30-4 in parallel — the run gives
   today's numbers, the lanes give the geometry counts, the state audit and the upstream list.
2. T30-6 (is it RT?) from T30-1's log before T30-5.
3. T30-5 (translated-shader optimisation behind a switch) as T30-2/T30-4 point — then the dense A/B.
4. T30-7 and T30-8 on the CPU tail alongside; T30-9 is the proof run; T30-10 only if the pass is the
   title's own geometry.
5. T30-11 keeps these pages true through the session.

## What would make this plan wrong

- If T30-1 reads today's dense pass at a few ms, the 15.5 ms figure was that 12-14 binary/scene and the
  plan starts from the new numbers, not this page's.
- If T30-2 shows the pass is the title's own geometry at 4K with an efficient translated shader, T30-5
  has nothing to win and T30-10 (the upscaler) is the only 30 fps lever left.
- If T30-6 finds RT in the pass, the GPU-side work is RT and the plan moves there.
- A run is void if its binary sha differs from the conditions file, its log was overwritten, its scope
  was capped, or a game unit was active before launch — never counted as an arm.
