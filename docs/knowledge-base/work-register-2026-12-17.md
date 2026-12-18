# Work register — 2026-12-17 (the remaining queued items, the lane batch and its runs)

The checklist for this session's pass over everything the 2026-12-13 register left queued, apart from
the parked rows and s13. Status is one of `done`, `running`, `queued`, `blocked` (needs the owner) or
`parked`. The narrative is [`TODO.md`](TODO.md); runs are in
[`run-performance-tracker.md`](run-performance-tracker.md) and `performance.jsonl`. The previous
register [`work-register-2026-12-13.md`](work-register-2026-12-13.md) stays as the record of what was
believed then.

Master at the close of the lane batch: `6104703c` (code `6104703c`'s merge, binary `95b25816…`).
Wine gate on the merged tree: `larp-gpu` **823** / 0 / 35, `larp-hle` **413** / 0 / 8; host `larp-shader`
65 / 0 / 4 (s14's and s25's translator tests included).

## Closed in this pass

| # | item | evidence | artefact | status |
|---|---|---|---|---|
| S27 | menu hold guarded: bounded at 180 s, says once what waits | verifier PASS WITH NOTES, 3 tests mutation-checked | merged (`45bc55e4`), `make.rs` | **done** |
| S28 | manifest guard sees the switches the crates read (CODE_READS, 229 names; 134 RUNTIME_ONLY + 10 DESCRIPTION_INPUTS classified; later merges added LARP_HEAP_LINE, LARP_COHERENT_VIEWS, LARP_REFUSED_WRITE_REPORT, LARP_FED_GPU_UPLOAD, LARP_SUBMIT_AHEAD) | verifier PASS WITH NOTES; RED was 144 names (record corrected) | merged (`3b9c5d5d`, later `34240761`/`fae5a84c`/`7faf51ac`) | **done** |
| I-S17 | the barrier-merge figures print under `LARP_CARD_TIMES` in every build; read in `instr-read-1` (1,725.7 kept, 985.9 dropped, a frame) | verifier PASS WITH NOTES; line read in the run | merged (`39c44ff6`) | **done** |
| I-HEAPLINE | the heap line at INFO under `LARP_HEAP_LINE=1`, with a live gauge of title slots holding a buffer view (59,163 of 1,245,184 in `instr-read-1`); the CBV gauge half stays open until s13's slot state is revisited | verifier PASS WITH NOTES | merged (`e325c0d8`) | **done** (line); CBV gauge **open** |
| S25 | a diagnostics counter for heap stores/atomics a refusal guard would drop (`LARP_REFUSED_WRITE_REPORT`, emitted only in a diagnostics build) | verifier PASS WITH NOTES; its line is in the heap line's last clause (0 in `instr-read-1`) | merged (`587717a6`) + manifest classification | **done** (needs a diagnostics build to read the count in a run) |
| S14 | globally coherent UAV handles across `s_barrier` (`LARP_COHERENT_VIEWS`, default on; changes the shader cache key) | verifier PASS WITH NOTES; a clean log in `instr-read-1` after the re-translate; the picture was not read by the orchestrator | merged (`0fb5a6dc`) | **done**, picture check by the owner |
| S11 | already merged before the lane: `a23193bf` (exact cherry-pick of e33e369, #3986) + `6f311510` (tests) | lane record verified line-for-line against upstream | `8fc8a5cf` record only | **done** (was already) |
| S22 | `LARP_RADV_TRANSFER_QUEUE=1` negative on its gate (`transfer-queue-1`, copies 0.20 ms unchanged) | tracker row | register row corrected | **done, negative** |
| S19 | `LARP_SUBMIT_AHEAD` — title queue calls on a layer thread (hand port of LarpCity #5706 via vodka c0014e1) | verifier PASS after a docs-gate fix; `submit-ahead-1` live: 8.0 submissions (206.9 lists) a frame, 0.85 ms taking the lists and 10.15 ms waiting at present on the title's threads, 16.31 ms a frame on `larp-submit-ahead` | merged (`b504cb51`) | **done**, arm measured, default off |
| S15 | `LARP_FED_GPU_UPLOAD` — fed heap in mapped `GPU_UPLOAD` memory, 64 KiB stripe marks; `GPUUploadHeapSupported=true` on this device | verifier PASS after two ordering fixes (execute_own cut, sync EXECUTED after the loop); `fed-upload-1`: 8,910 ranges a frame (29.86 MB), **90.78 % in place** | merged + docs row | **done**, arm measured, default off |
| S26 | both topology pairs are right (PSO type 19/32 vs IA 17/19); the mixed-domain test fixed; each distinct raw subobject-14 value logged once | dig report; verifier PASS WITH NOTES | merged (`6104703c`) | **done** (code); run **queued** (`topology-1`, awaiting green light) |
| S9 | early fed-heap copies: **dropped**, the per-copy-floor dig says it does not reduce the count (it can slightly increase emitted copies and adds fence/list overhead) and S15 supersedes it | `2026-12-17-per-copy-floor-dig.md` | — | **dropped** (dated note) |
| Row 5 | the per-copy-floor dig | report: the 4,302 is `ninelanes-2`'s window (tenlanes-1's `/emit` 0.85 ms is over ~895 copies); pieces are cut in `heapfeed`, coalesced ≤4,096 B, 28 % of copies lie within 4 KB of the earlier reach; cheapest sound change is raising `SMALL_MAX`, risk is gap bytes | `../run-dirs/fleet/2026-12-17-per-copy-floor-dig.md` | **done** (dig); `SMALL_MAX` lane **queued** |
| Row 13 | the instruments owed a reading: `LARP_UNDECLARED` (on, no finding line in `instr-read-1`) and `LARP_SAFECOPY_SPLIT` (in place 18,500 copies 58.86 MB 8.404 ms; by views 0; by guards 0) | `instr-read-1` | tracker rows | **done** |
| I-ALIAS | `LARP_ALIAS_SHARE=1` removed from `~/.config/larp/linux.env`; a run reads the alias-share decision (`host memory sharing on`, budget 14,052 MB, threshold 16,384, Wine true) | `instr-read-1` | local env file | **closed** |

## Open

| # | item | evidence | artefact | status |
|---|---|---|---|---|
| T-1 | `topology-1`: the raw PSO topology line | run `6104703c` / `95b25816…`: raw 3 (branch not taken) and raw 19 (rectangle branch taken); no 17, no 32 in the route, zero fallback warnings; 34 samples, 41.2 ms median, worst 237.5 ms | tracker row | **done 2026-12-17** — 19 confirmed as the rectangle PSO type taking the branch; 32 unobserved |
| C-1 | `SMALL_MAX` raise in `heapfeed` (row 5's next step) | dig: 1,961.7 copies/frame, 127 blocks, 28 % within 4 KB in `instr-read-1` | `crates/larp-gpu/src/heapfeed.rs:265`, behind a switch, risk gap bytes | **queued** |
| G-1 | the diagnostic refused-write count in a run | done in `refused-write-1` (2026-12-18, diag build `0cab2585…`, `LARP_REFUSED_WRITE_REPORT=1 LARP_HEAP_LINE=1`): 0 refused heap writes and 0 refused views over 32 in-world samples / 86 heap-pass lines; translations re-made with the switch | `LARP_REFUSED_WRITE_REPORT` | **done** |
| G-2 | s14's picture check by the owner (mouth/face tearing) | `instr-read-1` clean log, default on | — | **blocked on the owner's eye** |
| S17-V | s17's barrier merge visual check at a fixed viewpoint | checkpoint D answered it by the bisect, the accept line was read in `instr-read-1` | — | **done, no further arm** |

Parked, unchanged from 2026-12-13: lazy open, the staging/worker rows, frame generation, the larp-amd
correctness picks (row 11), the warm pipeline manifest, S10, S12, S21's `behind_copies` skip. s13 stays
reverted as a known issue (excluded by the owner).

## What would make this register wrong

- If `topology-1` shows a raw `17` in subobject 14 or a rectangle pipeline missing the geometry-stage
  branch, the dig's two-enum reading is wrong and `host.rs:986` / the new line need re-derivation.
- If `fed-upload-1`'s 90.78 % in place is followed by a tear or a crash in a longer run, the stripe
  marks or the execute_own cut hook is still wrong; the arm is default off and the staging path stands.
- If a run with `LARP_HEAP_LINE=1` shows the gauge or refused-write clauses wrong, the line's wording or
  the `heapline::Figures` merge (s25's field folded in) is at fault.
- If `submit-ahead-1`'s medians hide a stall in a longer run (10.15 ms waiting at present), the arm is
  not ready to be a default; it stays off.
