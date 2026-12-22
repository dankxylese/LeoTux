# Work register — the 2026-12-18 upstream-pick fleet (s31 / s32)

Checklist for the fleet that implemented the 2026-12-18 scout picks
([`logs/2026-12-18-save-levers-inplace-dec16-scouts.md`](logs/2026-12-18-save-levers-inplace-dec16-scouts.md) §"What is left").
Status is one of `done`, `running`, `queued`, `blocked`, `parked`. The narrative of the 30 fps plan stays in
[`TODO.md`](TODO.md); the 30 fps register is [`work-register-2026-12-17-30fps.md`](work-register-2026-12-17-30fps.md).
Every lane has a record at `logs/2026-12-18-lane-<lane>.md`, a fresh-context verification report under
`$PROJECT/run-dirs/fleet/s31/<lane>-verify-*.md`, and (where a round found something) a fix round and bounded
round-2 verification. All lanes were cut into their own worktrees; each port was verified against its upstream
commit (hunks and tests); every lane ran `cargo check` (both feature arms + bare + `larp-gpu --tests` both arms)
with zero errors and warnings; the orchestrator re-ran the merged tree's checks and Wine gate.

## Wave 1 (6 lanes, merged `069740d7`)

| id | lane | picks (upstream) | record status |
|---|---|---|---|
| P1 | `s31-mips-async` | larp `9f1018d3` + `f44a8dad` + `6fc5c0e7` + `c2ff68ba` (#3045 deferred detile), `13d9b4f1` (#4448 mip lock release), `fad4e5d2` (#6555 AVX2 unsent mip reads) | **done**; optional `edc05190`/`3cd5fb0c` not taken (depend on un-briefed `769817e8`/`f3a7113f`); verifier PASS WITH NOTES |
| P2 | `s31-rt` | larp `86ae4598` (#5464), `245c7f9d` (#6364 kept indices), `06f513b8` (#5507 cross-queue RT order), `c5f9a1d1` (#2004), `559c45bc` (#6124), `da23cacf` (#6757), `7d8c67e1` (#5484), `de4ae5b4` (#4927); `2fb9b927` already in base (#6856) | **done**; #101 (`641c812c`) blocked (touches pieces.rs/draw.rs); verifier PASS WITH NOTES |
| P3 | `s31-twins-barriers` | larp `f93a07e9` (#4011), vodka `0baee1c`, larp `17ee07f4` (#5563), larp `2ba567bc` (#252), vodka `17b0a51` card-constants scoped buffer barriers (NOT `7e11294`, issue #3417), larp-amd `LARP_DEPTH_ONLY_WAIT`, `LARP_EXP_WINDOW_CULL_ORDER` | **done**; verifier PASS WITH NOTES; start line added for the depth-only switch |
| P4 | `s31-pieces-alloc` | vodka `f5377c8` + `d0ac26f` pieces PENDING split, `19c68e6` allocator retirement (`LARP_ALLOCATOR_RESETS`), `d0ac26f` `landable` Option, larp-amd #1404 pieces, larp-amd #1071 ray-query loop cap 4096, larp `47207067` texheap retry cell | **done** (texevents half of #4950 out of lane); verifier PASS WITH NOTES |
| P5 | `s31-worldload-descriptor` | larp `8f9c7e96` (#6845 commit guard), `3384f9f0` (#6491), `3fe1d518` (#5145), `7ad8040b` (#6652), `c27ca4d1` startup overlap half, `41ad4993` (#6458 keep world-load pipelines default) | **done**; `25f5fdf8` (#6886) blocked (absent seams), `ebd92b72` premise absent (no dropped-once memory here); verifier PASS WITH NOTES |
| P6 | `s31-shader-opt` | larp `0a7a86bd` native SM 6.2 FP16 behind `LARP_SHADER_OPT` bit 1024 + probe (+ larp-amd `LARP_NATIVE_HALF_OPS` capability check folded in), `faf162a6`, `2e254adc` bits 2048/4096, `196630ef`, `143d75f3`, `d77e3a67` (mesh fence half), `441178b1` | **done** (d77e3a67 raw-SRV widening blocked on absent `coalesce_raw_loads`); round-1 FAIL (3 substantive) → fix round → round-2 PASS WITH NOTES |

## Wave 2 (7 lanes, merged `e0d5e4eb` + `lan/s32-mips-send`, `lane/s32-shader-more`)

| id | lane | picks (upstream) | record status |
|---|---|---|---|
| P7 | `s32-texevents` | vodka `f95c0ab` + `24c529a` texevents reader shards (+ #2796 per-address HoL shape), `LARP_TEXEVENT_THREADS`; `3f1f5ef` HELD_LATELY 64×2; `4d323f0` descriptor spin yield; `24c529a` watch PageBits | **done**; round-1 FAIL (test completeness) → fix round → round-2 PASS WITH NOTES; prewarm/USED_LATELY/CopyBatch left (infra absent) |
| P8 | `s32-copy-submit` | larp `4009a7ec` copy-wait class attribution, `27deb6d0` staging GPU_UPLOAD arenas, `8b7cb1b5` barrier-read skip, `cb9f97dc` empty indirect tails + `LARP_INDIRECT_PARTS`, `85e4df3c` heapfeed draw-record merge (partial), `c68ecc2f` RT/BVH descriptor batching | **done in part**; `46ee3524` absent, `d659cb9a` blocked (absent sendprep shape), `a89c9146` remainder blocked, `85e4df3c` remainder blocked; verifier PASS WITH NOTES |
| P9 | `s32-pacing` | vodka `0e53bc9` frame plan/wait_until + issue #4056, larp `b5360b09` spin tail (`LARP_FRAME_SPIN_US`), larp `8644240d` fence-wait preservation | **done**; round-1 two low substantive (zero-wait yield, clamped late_us) → fix round → round-2 clean PASS |
| P10 | `s32-amd-extra` | larp-amd #1412 `LARP_RQ_GUARDS`, `LARP_MESH_EXACT` report mode, `LARP_ALIAS_DIRECT`, `LARP_ZEROED_HEAPS`/`LARP_CARD_SPLIT`, `LARP_SEND_AS_PREPARED` report mode, `LARP_RETIRED_RAY_WALKS` opt-in A/B, memory-writing draws lasting, wave32 rows | **done in part**; round-1 FAIL (heaps assertion) + cosmetics → fix round → round-2 PASS WITH NOTES; mesh-exact exact/verify lowering, sendprep live split, #712 residency guard left |
| P11 | `s32-memory-cache` | larp `d6310f96` finals::refresh, `92a9e408` allocator home cap (resized to this tree's 588 opens/frame supply), vodka `9ae1b88` descriptor ShaderHeaps leak + stage churn, larp `28722094` `LARP_KEEP_COMPUTE=dispatched`, `a54a203a` per-identity warm manifests, `45e647c0` preload exit status, `5bcdd98a` geometry tile mappings on the copy queue | **done in part**; round-1 FAIL (HOME_MOST=16 regression, test compile, toggle test, omitted descriptor hunks) → fix round → round-2 clean PASS; cache fsync (92a9e408 1a: pre-background-writer here), compile-concurrency, kept-mip ceiling `eb32d257` (feasible as adaptation, not done), commit-pressure, dstorage store left |
| P12 | `s32-mips-send` | larp `3bb6c427` mip make-ahead (+ `Maker::Handles`), `4321006b` batch index + wave-batched mip barriers, `58f4edc2` parallel mip pre-creation WorkQueue pools | **done**; drain-accounting #6456 absent (AheadStats/ahead_line stand in); texevents half of #6797 untargetable (sharded readers); verifier PASS WITH NOTES |
| P13 | `s32-shader-more` | larp `4a7c61ec` counted mask loops (+ retire 2 replacements), `0e1f8649` heap word place bits, `65de5065` frame-report batching, `2aae93b7` switch helpers + `LARP_TITLE_PRIORITY_MAX` + `LARP_DENORMALS` FTZ/DAZ + audio worker | **done in part**; pick 3 FG correctness and pick 5 blocked (FG stack / `coalesce_raw_loads` absent upstream parity); round-1 low substantive (quoted switch values) → fix round → round-2 PASS WITH NOTES |

## Orchestrator change

- Launcher default `LARP_INPLACE_OBJECTS=1` in `play.sh` and `linux/run.sh` (commit `7548613b`, owner decision):
  the 30 fps dense-spot arm (`dense-inplace-1`, 32.65 ms / 30.55 fps; spot 33.00 / 30.3) is now a launcher default
  beside `LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1` and `LARP_SUBMIT_AHEAD=1`; the layer default stays off.

## Owed to the owner's next run window (no controlled A/B has been run on this tree)

- **Dense spot / reference route A/Bs of this batch** on the merged tree: in-place default; baseline median/pair ms.
- New switches to arm: `LARP_TEXEVENT_THREADS=1/2` (sharded readers), `LARP_ALLOCATOR_RESETS` (600 default under Wine),
  `LARP_DEPTH_ONLY_WAIT=0` / `LARP_EXP_WINDOW_CULL_ORDER=0`, `LARP_SHADER_OPT=1151` (native FP16, needs passing device probe) /
  `7295` (add bits 2048/4096), `LARP_WIDE_JOINS_ANY_GROUP=1`, `LARP_SHADER_D2=1`, `LARP_HOST_NATIVE16`, `LARP_KEEP_WORLD_LOAD=0` vs default,
  `LARP_ALLOCATOR_RESETS=0` vs 600, `LARP_CARD_TIMES=1` copy-wait classes, `LARP_INDIRECT_PARTS=6` (native-only: `SplitMode::select` forces four parts on Wine), `LARP_KEEP_COMPUTE=dispatched`
  (second run), `LARP_RQ_GUARDS=1`, `LARP_RETIRED_RAY_WALKS=1`, `LARP_ALIAS_DIRECT`, `LARP_ZEROED_HEAPS`, `LARP_CARD_SPLIT`,
  `LARP_MESH_EXACT=report`, `LARP_SEND_AS_PREPARED=report`, `LARP_FRAME_SPIN_US=1500`, `LARP_DENORMALS=flush`, `LARP_TITLE_PRIORITY_MAX=1`,
  `LARP_TEXEVENT_THREADS`, descriptor spin policy A/B (128+yield vs 2048).
- Wine gate tests are green on the merged tree; per-lane records list their new tests and what to read.

## Still queued / not in a lane — DROPPED (owner, 2026-12-22)

The remaining queue (the upstream picks and ideas that sat in this section) is closed: none of it is
worth taking now. The list is in git history (before commit `604aed13`). New candidates come only from
the scout passes (the 2026-12-22 pass is the first) and the four lanes below.

## s35 (2026-12-22) — the queue closed, four lanes, a new scout pass

- Runs on 1067d0bf (binary `e1e5c261…`, s34 batch, scripts at
  `run-dirs/fleet/2026-12-22-s34-runs-page.md`): `s34-default-1` valid 33.15 ms (owner: textures clean);
  `s34-meshexact-1` **VOID** (one black texture at the end of the run; binder fired, mesh exact 6,694
  100.0 %, fallback 0 → the defect is the exact lowering); `s34-combined-1` valid 32.35 ms (6271 clean,
  owner: picture looked good).
- Lanes in flight (worktrees `worktrees/s35-*`, briefs `run-dirs/fleet/s35/`):
  `lane/s35-prepsend` (dig the `prep_send` long-frame stage → fix or split it), `lane/s35-meshexact-fix`
  (the exact-lowering black texture), `lane/s35-pieces-wait` (larp-amd #1404 pieces wait fix),
  `lane/s35-shaderopt-default` (`LARP_SHADER_OPT=6271` launcher default).
- Owner dropped: F1 (frame generation), F2 (RT parity), async compute, the 2175/4223 splits, the
  optional `LARP_HITCH_MS=60` arm, and every other item of the closed queue.
- Scout pass 2026-12-22: three read-only scouts + the rival PengVIn (first scan), reports
  `run-dirs/fleet/2026-12-22-scout-{larp,larp-amd,vodka,pengvin}.md`; last-scouted commits in the
  tracker's Upstream watch table (larp `3f9b8d5c`, larp-amd `b6f89491` unchanged, vodka `e71f45ab`,
  PengVIn `2aba0df3`).
- Lane results (2026-12-22): `s35-meshexact-fix` `c662d7c6` (counts must be group-uniform; a
  lane-derived cone under host wave32 was the black-texture defect); `s35-prepsend` `aad12d20`
  (send-part split on the hitch detail line); `s35-shaderopt-default` `00aa8d93` (6271 launcher
  default; AGENTS.md line awaits the owner); `s35-pieces-wait` closed (#1404 already in the base,
  `a6e99156`). Verified (PASS WITH NOTES; one docs-gate FAIL on a record fixed), merged to
  `integ/s35` (4d6cd9cf) -> master `853bb6ca`; gate larp-gpu 1093/0/41, larp-hle 418/0/10, host
  larp-shader 166, larp-core 116; worktrees removed. Pending runs: `s35-default-1`,
  `s35-meshexact-1`, `s35-hitch`. Scout picks await the owner's triage.

## Cross-lane review (fresh context, read-only, master `ecc2fdb6`)

Verdict FAIL on two allowlist/parser classification gaps (no cross-lane runtime logic defect):
`LARP_INDIRECT_PARTS` was missing from `CODE_READS` (now added; also note the switch is native-only — Wine forces four parts);
the new `larp_gpu::host` INFO/WARN lines (`mip handles' textures made ahead …`, `native 16-bit translation: …`, the native-16-bit
WARN, `memory gates: …`) were unclassified in `scripts/larp_run.py` `EXCUSED` and counted as malformed (now excused with tests).
Cosmetic, left: dead `COPY_BEHIND_TILES` naming after the tile route moved to the copy queue; em-dash-only churn in
`docs/environment-variables.md` from the merge conflict. All other shared-invariant pairs were checked and clean (fields/constants,
switch lists and guard coverage, printed lines/tables, both hand-resolved conflicts, duplicate mechanisms).


## Runs on the fleet binary (2026-12-18 session, master 8b4d3fe2, binary 40e09840…)

Ten recorded runs on the driven scripted route (64 in-world samples; see the tracker rows and
[`logs/2026-12-18-run-fleet-batch.md`](logs/2026-12-18-run-fleet-batch.md)):
baseline 31.70 ms; `fleet-2-off-bundle` 31.85 ms (partially confirmed: 3 switches untriggered);
`fleet-3-report-bundle` 34.05 ms (instrument; all report/opt-in lines and visual clean).
Voids and defects: `fleet-4-shader-all` **VOID** (black texture at the town entrance) — bisect shows
`LARP_WIDE_JOINS_ANY_GROUP=1` alone reproduces missing textures (`fleet-4a-wj`) and `LARP_SHADER_D2=1` alone gives
texture pop-in (`fleet-4b-d2`), while `LARP_SHADER_OPT=6271` (bits 2048/4096) alone is clean (`fleet-4c-opt6271`);
native SM 6.2 FP16 probe **failed on this host** (`a * b + c fused gave 0x3c02, not 0x3c01`), so bit 1024 is inert.
`fleet-5-kc-a1` **VOID**: `LARP_KEEP_COMPUTE=dispatched` caused delayed/broken RT lighting and one missed dialogue
line (`fleet-6-kc-a2` stopped on report, attempt-1 kept). Capped route: `fleet-7b-capped-base` 33.90 ms /
29.5 fps and `fleet-8b-capped-bundle` (spin 1500 + even pacing) 33.80 ms / 29.6 fps, p90 38.0 vs 39.1 — no
measurable gain on this route; framewait planned/blocked/late fields are diagnostics-only (release absent).
`LARP_WIDE_JOINS_ANY_GROUP`, `LARP_SHADER_D2` and `LARP_KEEP_COMPUTE=dispatched` stay OFF (default off / all-kept)
pending lane fixes.


## s33 — the follow-up fleet after the 2026-12-18 runs (master `388a0cc4`)

Seven lanes from the run findings and the dig reports, each fresh-verified (fix round + bounded round 2
where needed), merged and Wine-gated on the merged tree (`larp-gpu` 1087 / 0 / 41, `larp-hle` 418 / 0 / 10,
host `larp-shader` 154 / 0 / 4, `larp-core` 116; all check arms clean). Records:
`logs/2026-12-18-lane-s33-*.md`; briefs/verify reports in `run-dirs/fleet/s33/`; digs
`s33-dig-{dips,stages,backlog}-report.md`.

| lane | outcome |
|---|---|
| `s33-widejoins` | **fixed**: the missing upstream `5abd782a` (#5980) group-barrier guard was absent from the base, so widened joins crossed `s_barrier` (the missing textures); guard ported hunk-for-hunk + 3 host tests. `LARP_WIDE_JOINS_ANY_GROUP=1` is opt-in; re-run A/B owed |
| `s33-d2` | **fail safe**: proved D2 changed zero translated shaders (byte-identical cache, mode-9 mesh barriers never prunable here); `LARP_SHADER_D2=1` now warns at host start and acts as off; no re-key beyond the source edit |
| `s33-keepcompute` | **fail safe**: upstream `28722094` leaves a first-dispatched unseen compute key rebuilt synchronously/unbudgeted on the title thread (the fleet-5 symptoms); `LARP_KEEP_COMPUTE=dispatched` now warns once and acts as `all` (selective wiring removed) |
| `s33-async-close` | **ported** vodka `f226c2b` `LARP_ASYNC_CLOSE` (opt-in): async title-list Close worker (`larp-close`), `Drop for HostList` joins, title-only enqueue; 7 adapted upstream tests; A/B owed |
| `s33-scoped-barrier` | **ported** larp #771 `LARP_SCOPED_COPY_BARRIER` (opt-in): scoped buffer-only copy barriers, tier-only copy scope, `larp_core::switch::asked_in`; tests; A/B owed |
| `s33-meshexact` | **ported** `LARP_MESH_EXACT` exact lowering from larp-amd `5414ec2` (off default; report/verify/1/on accepted): meshcounts.rs + lower/shader hooks + reserved report slot; host `meshreport` binder absent upstream (owed); A/B owed |
| `s33-instruments` | **ported**: larp `971cea52` drain line on the 5 s meter, kept-mips store line (MiB vs ceiling, dropped/frame), effective `LARP_TEXEVENT_THREADS` readers logged at start, vodka PR #1530 `LARP_LOG_HITCH_DETAIL` + `LARP_HITCH_MS` |

### Next run window queue (no run since `8b4d3fe2`; first launch on `388a0cc4` re-translates: shader sources edited)

1. Warm + baseline on `388a0cc4` (new host lines print: texture event readers, drain line, kept-mips line).
2. `LARP_KEPT_MIPS_MB=3072` (set `mips=3072` in play.conf or `./play.sh --set mips=3072`; restore 2048 after) —
   the digs' top lead (store pinned at 2,048 MiB, 5–150 drops/frame at the dips).
3. `LARP_ASYNC_CLOSE=1` (~1–1.5 ms off the gap); `LARP_SCOPED_COPY_BARRIER=1` (~1.5–2.5 ms copy-wait).
4. `LARP_MESH_EXACT=1` (exact lowering; visual + GPU work); `LARP_WIDE_JOINS_ANY_GROUP=1` re-test (fixed).
5. `LARP_LOG_HITCH_DETAIL=1 LARP_HITCH_MS=30` on the dip route to name long-frame waits.
6. Split the `fleet-2` bundle: `LARP_TEXEVENT_THREADS=1`, `LARP_ALLOCATOR_RESETS=0`, `LARP_DEPTH_ONLY_WAIT=0`
   (dig: 5 vs 9 dips, −0.6..−1.1 ms); confirm `LARP_SHADER_OPT=6271`.
7. Diagnostics-build capped pair if the framewait `planned_us/blocked_us/late_us` fields are wanted.


## s33 runs (2026-12-20/21, master 9b82a749, binary 9b7c160d)

See [`logs/2026-12-20-s33-runs.md`](logs/2026-12-20-s33-runs.md). **Positive:** `LARP_KEPT_MIPS_MB=3072`
(median 32.90 vs 36.85; buckets 31.9/34.9/40.2; 0 drops at the 3072 ceiling; no pop-in) and
`LARP_SHADER_OPT=6271` (32.75; buckets 29.9/34.6/40.5; owner felt good). `s33-widejoins` re-test verified
visually fine. `s33-gap-bundle` ~baseline high draws, `s33-off2` slight gain, `s33-hitch` named `prep_send` as
the wait on ≥60 ms frames. `LARP_MESH_EXACT=1` VOID (black textures; needs the host `meshreport` binder).
Day drift: old 8b4d3fe2 binary read 34.65 today (was 31.70 on Dec 18). Next: combined mips=3072 + shader_opt
6271 arm; launcher default decisions; meshreport binder lane; optional wide-joins-guard bisect for +2-3 ms at >=6k.


## s34 (2026-12-21, master 1067d0bf): meshreport binder, mips=3072 default, guard-cost audit, 6271 audit

- `s34-meshreport` (merged): host mesh-report binder+reader (4 KiB diagnostic buffer bound at the mesh-report
  slot, INFO/line output, `Missing -> Off` fail-safe); shader-side counts proven in-shader (buffer diagnostic
  only); 9 host tests; verified PASS WITH NOTES. `LARP_MESH_EXACT=1` can be re-tested (owed run).
- `s34-launcher-defaults` (merged): `mips` 2048 -> 3072 launcher default only (play.sh, linux/run.sh, self-test,
  docs, AGENTS.md, README); the `LARP_SHADER_OPT=6271` launcher default was deferred after the combined arm's
  black models (follow-up commit; README/AGENTS leftovers fixed after verifier FAIL).
- `s34-guardcost` dig: default-config translations byte-identical (19,548/19,548) between 8b4d3fe2 and 9b82a749;
  guard unreachable on default; the +2-3 ms at >=6k was day/harness scatter; instruments ~0.5-1.5 us/frame.
- `s34-opt6271-audit` dig: bits 2048/4096 sound (whitelist, dominance-checked, upstream-identical, no later
  upstream fix); combined run served identical DXIL to 6271-alone; its log is a stall signature (117 hitches,
  card-busy lower), only env difference mips=3072. Not blacklisted; re-run combined clean; split 2175 before 4223
  only if needed.
- Merged gate: larp-gpu 1089/0/41, larp-hle 418/0/10, host larp-shader 163/0/4, larp-core 116; all check arms clean.

### Next run window (owner decides)
1. Default repeat on 1067d0bf watching cash registers/counters (meshreport adds shader source -> first launch
   re-translates once); if they go black again, old-binary same-location control.
2. `LARP_MESH_EXACT=1` re-test (binder now; expect `mesh count report: buffer made ...` line; visual + frame) and
   `LARP_MESH_EXACT=verify` (expect shape_mismatch 0 / verify clean).
3. Combined `mips=3072` + `LARP_SHADER_OPT=6271` clean repeat (falsifier: 0 cache writes, <=~34 ms, <=~20 hitches,
   clean picture); split 2175/4223 only if 6271 implicated.
4. Optional: `LARP_HITCH_MS=60 LARP_LOG_HITCH_DETAIL=1` arm for readable hitch detail.