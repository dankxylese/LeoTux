# Work register — the plan to 30 fps in the dense scene (2026-12-17)

The checklist for the 30 fps work; the narrative (the measurements and what would falsify the plan) is
[`TODO.md`](TODO.md). Status is one of `done`, `running`, `queued`, `blocked` (needs the owner),
`parked`. Session task list: the same ids (`t30-*`). Predecessor records:
[`work-register-2026-12-17.md`](work-register-2026-12-17.md),
[`work-register-2026-12-13.md`](work-register-2026-12-13.md).

| id | task | evidence it rests on | artefact | status |
|---|---|---|---|---|
| T30-1 | **Dense-scene profile run** at the current master, `LARP_PASS_NAME=1 LARP_CARD_TIMES=1 LARP_PASS_COUNTS=1` (plus `LARP_SHADER_SAVE=<dir>`), driven in the dense busy spot | ran 2026-12-17 on `bec81250` / binary `34387767…`: dense window median 42.15 ms; heavy pair `5d627391`+`4a399c41` across four pipeline keys = **12.24 ms a frame** (29 %); ~375 indirect executions a frame; argument records not read; DXIL dumped | run record + tracker row; shaders in `run-dirs/leotux-645cc19/shader-dump-dense-profile-1/` | **done 2026-12-17** |
| T30-2 | **Dump the dense pass**: translated DXIL by program hash (`LARP_SHADER_SAVE`, `created-shaders.bin`) and a diagnostic carrying the indirect draw's real counts — geometry volume vs shader cost | `pass-name-1` pass line: counts not knowable, 109 indirect draws | lane `s30-pass-counts` (`16b80699`): `LARP_PASS_COUNTS` readback + once-per-pair program→shader-file map; verifier running | **done, verifying** |
| T30-3 | **Audit the depth-only pipeline state**: why a `targets none`, `depth D16_UNORM` pass carries pixel `4a399c41…`; DSV/depth bounds/blend/rasteriser mapping; whether the pixel stage can be dropped or simplified | `pass-name-1` line; `host.rs` rectangle decision | dig `2026-12-17-depth-pass-audit.md`: it is the title's shadow-map caster; mapping faithful; PS cannot be dropped, colour-store pruning saves 4 of 4,942 instructions; the pair mark includes a 43 KB VS; actions = measure PS-vs-VS share + counts, optimiser/f16 emission, extend pass line with depth state | **done** (audit); actions as T30-12–T30-15 |
| T30-4 | **Upstream scout**: `larp` `7a30928f..origin/main` and `larp-amd`'s open PRs for shader-optimiser, wave32/RDNA2 emission, RT and shadow/depth-pass fixes | last scouted `7a30928f`; vodka scout item 8 (wave32 family) | reports `2026-12-17-scout-larp-t30.md`, `2026-12-17-scout-larp-amd-prs-t30.md`; watch rows moved. Upstream unavailable since 12-16 (0 new commits); recovered untaken picks: #3758 CFG simplify (applies clean), #6284 legacy-mul fold, host-float family (#484/#3059, larp-amd #1386 measured 20.17→18.78 ms), #3825 f32→f16, opt-in HOIST/LICM/GUARDED, RT/shadow picks `67f33f49`, `eab552ed`, `62785bee`, larp-amd #1403 (clean) | **done** |
| T30-5 | **Land a translated-shader optimisation** (optimiser passes and/or the wave32/RDNA2 emission family) behind a switch, gated and A/B'd | the dense pass is a translated shader; `LARP_SHADER_OPT` is the cleanup-pass relay | **done in part 2026-12-17**: #3758 CFG simplification + #6284 legacy-mul folding merged (lanes `s30-cfg-opt`, host shader suite 100+); more candidates as T30-16; the dense A/B is T30-1/T30-9 | **done (first slice); A/B queued** |
| T30-6 | **RT check**: does the dense pass carry ray-tracing work; if yes, the RT-side fixes are the lever | dense card-bound; RT default on | **answered 2026-12-17 by T30-3's audit and dense-profile-1**: the heavy pass is a raster shadow-map caster (targets none, depth D16, alpha-tested PS, four state variants); RT is on elsewhere (mesh/ray-query pairs in the counts line) and is not that pass | **done — it is not RT** |
| T30-7 | **C-1: raise `SMALL_MAX` in `heapfeed`** behind a switch with tests (CPU tail, not the dense scene) | per-copy dig; `instr-read-1` 1,961.7 copies, 127 blocks, 28 % within 4 KB | merged (`044dc741`), `LARP_HEAP_SMALL_MAX` default 4096; verifier PASS WITH NOTES; needs a same-route pair | **done (code); A/B queued** |
| T30-8 | **Same-route A/B pairs** for `LARP_FED_GPU_UPLOAD=1` and `LARP_SUBMIT_AHEAD=1` (both live, both default off) | `fed-upload-1` 90.78 % in place; `submit-ahead-1` 10.15 ms waiting at present moved | two on/off pairs, each needs a green light | **queued** |
| T30-9 | **Proof run in the dense scene**: median ≤ 33 ms (30 fps), zero over 60 ms, picture as clean | the plan's goal | `dense-verify-1` conditions written for `38541b78` / binary `a2314ab9…` (launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1`; the f16/optimiser build at the dense spot) | **blocked on the owner's green light** |
| T30-10 | **Fallback, only if the pass is the title's own 4K geometry**: `LARP_UPSCALER=fsr` at scale 0.58–0.67 — a settings tradeoff, offered explicitly | upscaler switch family | owner's decision | **queued** |
| T30-11 | **Docs through the session**: TODO, this register, the register's predecessors, the tracker and the session log kept true | — | commits | **running** |
| T30-12 | **Lane `s30-cfg-opt`**: port `3cc15173` (#3758) CFG simplification and `cdcd5880` (#6284) legacy-mul folding into `larp-shader` (`opt.rs`), with tests | scout rows 2–3: the only codegen-perf commits applying clean; #3758 runs under the default `LARP_SHADER_OPT=127` | merged (`1787c4c3`); verifier PASS WITH NOTES | **done** |
| T30-13 | **Lane `s30-amd-picks`**: `67f33f49` (#3586) TMin clamp, larp-amd #1403 (`pieces.rs` `ib == 0` fix, applies clean), shadow replacements `eab552ed` (#6164) and `62785bee` (#3958) | scout rows 9–10 and the larp-amd report | merged (`bec81250`); verifier PASS after the docs-gate fix | **done** |
| T30-14 | **Measure the PS-vs-VS share of the dense pair**: measurement-only pixel replacement for `4a399c41…` + the T30-2 counts | audit action 1 | merged (`ce0ec041`): probe behind `LARP_SHADOW_PS_PROBE` (default off), wide-heap variant built so `missing_wide_variants()` is 0; verifier PASS after the wide-variant fix | **done** — the A/B arm is `LARP_SHADOW_PS_PROBE=1` at the dense spot |
| T30-15 | **Extend the pass line with depth state** (enable/write/func, cull, bias, clip, bounds) so the four shadow-variant keys are self-identifying | audit action 3 | merged (`8d6a5e58`); verifier PASS WITH NOTES (record count fixed) | **done** |
| T30-16 | **Host-float / legacy-mul family** (#484/#3059, #3825, #5515; larp-amd #1386 measured 20.17→18.78 ms on the same GPU class) | scout rows 1, 4, 5 and the larp-amd report | merged (`7b3831be`): `LARP_HOST_FLOAT` (default off, no vendor gate); verifier PASS WITH NOTES (docs caveat fixed). DXIL dig: bit 0 1.3 % of the pair, bits 1/2 ~0; #5515 zero sites | **done** — arm `LARP_HOST_FLOAT=1` queued |
| T30-17 | **Port upstream #3825 (`4ae1b272`) — f32→f16 nearest-even, 17 ops vs 42, bit-exact** | DXIL profile dig: 91 copies of the 42-instruction f16 rounding = 3,822 of 4,981 PS instructions (76.7 %); #3825 removes 2,275 instructions (45.7 % PS, **23.1 % of the heavy pair**) | merged (`38541b78`); verifier PASS WITH NOTES (op-for-op, 3.1M-point sweep bit-exact); default on, no switch | **done (code)** — dense A/B is T30-9 |

Carried, not on the 30 fps path: G-1 the refused-write count in a diagnostics build (`LARP_REFUSED_WRITE_REPORT`,
low); G-2 the owner's eye on S14's picture; s13 stays reverted as a known issue. Parked unchanged:
lazy open, the staging/worker rows, frame generation, larp-amd's older correctness picks, the warm
manifest, S10, S12, S21's `behind_copies` skip.

## What would make this register wrong

- If T30-1 reads today's dense pass at a few ms, the 15.5 ms figure was that binary/scene and the plan
  restarts from the new numbers.
- If T30-2 shows the pass is the title's own geometry at 4K with an efficient translated shader, T30-5
  has nothing to win and T30-10 is the only 30 fps lever left.
- If T30-6 finds RT in the pass, the GPU-side work is RT and the plan moves there.
- A run is void if its binary sha differs from the conditions file, its log was overwritten, its scope
  was capped, or a game unit was active before launch — never counted as an arm.
