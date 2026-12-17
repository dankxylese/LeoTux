# TODO — the plan to 30 fps in the dense scene (2026-12-17)

The tree: larpcity/larp `645cc19` plus our delta, master `6104703c` (docs `ed2d2fdf` on top), Wine gate
`larp-gpu` 823 / 0 / 35 and `larp-hle` 413 / 0 / 8, release `95b25816…`. The queue before this rewrite
is the dated record [`work-register-2026-12-17.md`](work-register-2026-12-17.md) (and its predecessors
[`work-register-2026-12-13.md`](work-register-2026-12-13.md),
[`work-register-2026-12-11.md`](work-register-2026-12-11.md), and the old narrative of this page in
git history); this page replaces it with the one plan we are working now. Runs are in
[`run-performance-tracker.md`](run-performance-tracker.md) and `performance.jsonl`; the session is
[`logs/2026-12-17-remaining-items-lanes-and-runs.md`](logs/2026-12-17-remaining-items-lanes-and-runs.md).

## Where the time goes (the measurements the plan rests on)

- Reference route: `tenlanes-1` 31.1 ms / 32.2 fps median, 4,777 draws, zero over 60 ms. The four
  2026-12-17 runs read 37.05 / 37.5 / 40.5 / 41.2 ms at 6,667 / 7,307 / 7,832 / 7,913 draws — a scene
  comparison, no controlled A/B has moved the median yet.
- **The dense scene is card-bound and one pixel program is the frame.** `launcher-defaults-2` (dense
  area) read 43.6 ms with the card 100 % busy on every line, and pixel program `4a399c417a239bc8`
  (vertex `5d627391703fcb4c`) was **15.5 ms of 43.6 (35 %)**, drawn 22–41 times; the next heaviest
  pixel program was 0.95 ms. `pass-name-1` names the same pair at 5.5 ms a frame over 109 indirect
  draws: **targets none, depth D16_UNORM, triangle list, with a pixel shader bound, all-indirect**
  (arguments on the card, counts not printed). In light windows the same program costs 0.19–0.26 ms at
  43–55 draws.
- Layer CPU is not the dense scene's limit: preparing ~4.6–5.8 ms, copies 0.2–1.15 ms
  (`/emit` 0.85 over ~895 fed-heap copies, not 4,302 — per-copy dig), GPU column 1.8–4.7 ms, and the
  card is 100 % busy only in the dense area.
- A 7900 XTX is stronger than the console GPU; a 109-draw depth pass costing 5–15 ms on it is not raw
  compute — it points at the translated shader's cost, geometry volume/overdraw, a pixel stage the
  depth pass does not need, wave64 vs wave32, or RT work riding in the pass.

## The tasks

Status is one of `done`, `running`, `queued`, `blocked` (needs the owner), `parked`. Each task names
its evidence and the artefact it produces. Session task list: the same ids (`t30-*`).

| id | task | evidence it rests on | artefact | status |
|---|---|---|---|---|
| T30-1 | **Dense-scene profile run** at the current master, `LARP_PASS_NAME=1 LARP_CARD_TIMES=1` (plus `LARP_SHADER_SAVE=<dir>` to keep the shaders), driven in the dense busy spot | today's per-program ms/draws would be read at `6104703c`; the numbers above are from 12-13/14 binaries | run record + tracker row; shader dump for `4a399c41…` | **blocked on the owner's green light** |
| T30-2 | **Dump the dense pass**: translated DXIL by program hash (`LARP_SHADER_SAVE`, `created-shaders.bin`) and a diagnostic carrying the indirect draw's real counts (arguments on the card today) — answers geometry volume vs shader cost | `pass-name-1` pass line: counts not knowable, 109 indirect draws | lane `s30-pass-counts`: diagnostic line + lane record + the DXIL read | **running** |
| T30-3 | **Audit the depth-only pipeline state**: why does a `targets none`, `depth D16_UNORM` pass carry pixel `4a399c41…`; what the translator/host maps for DSV, depth bounds, blend, rasteriser and whether the pixel stage can be dropped or simplified | `pass-name-1` line; `host.rs` rectangle decision | lane `s30-depth-audit`: findings + any switch-gated code | **queued** |
| T30-4 | **Upstream scout**: `larp` `7a30928f..origin/main` and `larp-amd`'s open PRs for shader-optimiser, wave32/RDNA2 emission, RT and shadow/depth-pass fixes | last scouted `7a30928f`; vodka scout item 8 (wave32 family) | read-only report in the fleet dir + watch rows | **queued** |
| T30-5 | **Land a translated-shader optimisation** (optimiser passes and/or the wave32/RDNA2 emission family) behind a switch, gated and A/B'd | the dense pass is a translated shader; `LARP_SHADER_OPT` exists as the relay for cleanup passes | lane + switch + Wine gate + dense A/B | **queued** (behind T30-2/T30-4) |
| T30-6 | **RT check**: does the dense pass carry ray-tracing work; if yes, the RT-side fixes are the lever | dense card-bound; RT default on | reading from T30-1's log + a lane if it is RT | **queued** |
| T30-7 | **C-1: raise `SMALL_MAX` in `heapfeed`** (the per-copy dig's cheapest sound change) behind a switch with tests | dig `../run-dirs/fleet/2026-12-17-per-copy-floor-dig.md`; `instr-read-1` 1,961.7 copies, 127 blocks, 28 % within 4 KB | lane `s30-small-max`; needs a same-route pair | **running** (CPU tail, not the dense scene) |
| T30-8 | **Same-route A/B pairs** for `LARP_FED_GPU_UPLOAD=1` and `LARP_SUBMIT_AHEAD=1` (both live, both default off) | `fed-upload-1` 90.78 % in place; `submit-ahead-1` 10.15 ms waiting at present moved | two on/off pairs, each needs a green light | **queued** |
| T30-9 | **Proof run in the dense scene**: median ≤ 33 ms (30 fps), zero over 60 ms, picture as clean | the plan's goal | run record + tracker row | **queued** |
| T30-10 | **Fallback, only if the pass is the title's own 4K geometry**: `LARP_UPSCALER=fsr` at scale 0.58–0.67 — a settings tradeoff, offered explicitly, not a layer fix | upscaler switch family | owner's decision | **queued** |
| T30-11 | **Docs through the session**: this page, the register, the tracker and the session log kept true | — | commits | **running** |

Carried, not on the 30 fps path: G-1 the refused-write count in a diagnostics build (`LARP_REFUSED_WRITE_REPORT`,
low); G-2 the owner's eye on S14's picture; s13 stays reverted as a known issue. Parked unchanged:
lazy open, the staging/worker rows, frame generation, larp-amd's older correctness picks, the warm
manifest, S10, S12, S21's `behind_copies` skip.

## What would make this plan wrong

- If T30-1 reads today's dense pass at a few ms, the 15.5 ms figure was that 12-14 binary/scene and the
  plan starts from the new numbers, not this page's.
- If T30-2 shows the pass is the title's own geometry at 4K with an efficient translated shader, T30-5
  has nothing to win and T30-10 (the upscaler) is the only 30 fps lever left.
- If T30-6 finds RT in the pass, the GPU-side work is RT and the plan moves there.
- A run is void if its binary sha differs from the conditions file, its log was overwritten, its scope
  was capped, or a game unit was active before launch — never counted as an arm.
