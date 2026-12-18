# The 2026-12-18 upstream-pick fleet — 13 lanes implemented, verified and merged; runs owed

The session that worked the 2026-12-18 scout picks ([`2026-12-18-save-levers-inplace-dec16-scouts.md`](2026-12-18-save-levers-inplace-dec16-scouts.md))
with a parallel fleet while the owner was away: the owner's decisions were `LARP_INPLACE_OBJECTS=1` as a launcher
default and "all the picks implemented, up to 8 subagents, clean-context verifiers until only cosmetics remain".
Master at the close: `ecc2fdb6` (the launcher default `7548613b`; 13 lane merges; the merged-tree PageBits test fix).
Register: [`../work-register-2026-12-18-upstream-picks.md`](../work-register-2026-12-18-upstream-picks.md).

## What was done

- **Launcher default** (`7548613b`): `LARP_INPLACE_OBJECTS=1` exported by `play.sh` and `linux/run.sh` beside
  `LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`, `LARP_SUBMIT_AHEAD=1`; the layer default stays off; env or
  `linux.env` still wins; `play.sh --self-test` extended and green; `docs/environment-variables.md` row updated.
- **Wave 1 (6 lanes, merged `069740d7`)** — `s31-mips-async`, `s31-rt`, `s31-twins-barriers`,
  `s31-pieces-alloc`, `s31-worldload-descriptor`, `s31-shader-opt`: the top ranked picks of all three scout
  reports (deferred detile + mip lock/AVX2 reads; RT kept indices/validation/ordering/live-parts/barriers; twin
  retention/ALL_SUBRESOURCES/vodka legacy holds/card-constants scoped barriers/larp-amd depth-only wait and
  window-cull order; pieces PENDING split/allocator retirement/landable/#1404/#1071/texheap retry; commit-guard
  fix/staged-view retire/slot hold/keep-world-load default; native SM 6.2 FP16 behind `LARP_SHADER_OPT` bit 1024
  with probe + bits 2048/4096 + waterfall helpers + wide joins + D2 mesh fence + dispatch clamp).
- **Wave 2 (7 lanes)** — merged through `e0d5e4eb`, then `s32-mips-send` and `s32-shader-more`: texevents reader
  shards + HeldSet + descriptor spin policy + watch PageBits; copy-wait class attribution + staging GPU_UPLOAD
  arenas + barrier-read skip + empty indirect tails/`LARP_INDIRECT_PARTS` + heapfeed record merge + RT/BVH
  descriptor batching; frame plan/`wait_until`/issue #4056 + spin tail + fence-wait preservation; `LARP_RQ_GUARDS`,
  `LARP_MESH_EXACT=report`, `LARP_ALIAS_DIRECT`, `LARP_ZEROED_HEAPS`/`LARP_CARD_SPLIT`, `LARP_SEND_AS_PREPARED=report`,
  `LARP_RETIRED_RAY_WALKS` A/B, lasting memory-writing draws, wave32 rows; finals refresh, allocator home cap
  (1764/48 — resized to this tree's 588 opens/frame), ShaderHeaps leak/teardown + stage churn, `LARP_KEEP_COMPUTE`,
  per-identity warm manifests, preload exit status, geometry tile mappings on the copy queue; mip make-ahead,
  batched mip barriers, WorkQueue mip pools; counted mask loops, heap word place bits, frame-report batching,
  priority/FTZ-DAZ switches + audio worker.

## Verification loop

Every lane had a fresh-context read-only verifier over the full diff against its upstream commits (hunk and test
accounting included). Failures went back to the same lane for one fix round, then a fresh bounded round-2 verifier.

- PASS WITH NOTES (cosmetics only, merged as-is): `s31-mips-async`, `s31-rt`, `s31-twins-barriers`,
  `s31-pieces-alloc`, `s31-worldload-descriptor`, `s32-copy-submit`, `s32-mips-send`.
- FAIL → fix round → PASS: `s31-shader-opt` (manifest guard list broke on two runtime-only switches; test lock
  race; mutation-catching switch/identity tests), `s32-texevents` (missing upstream panic/cancel and FIFO tests;
  partial-pool loop; spawn order; 64th-retry yield), `s32-pacing` (zero-wait yield, clamped `late_us`),
  `s32-amd-extra` (heaps enum assertion `7 == 6`; mesh-exact effective-mode keying), `s32-memory-cache`
  (`HOME_MOST=16` would have dropped allocators at frame rate; unit-test compile errors; toggle test;
  descriptor.rs leak hunks), `s32-shader-more` (quoted switch values read on).
- Orchestrator fixes on the merged tree: docs conflict combination (`environment-variables.md`), the
  `draw.rs` conflict (`clamp_direct_dispatch` + `split_signature`), the `host.rs` conflict (copy-queue geometry
  tile send kept, old `copies_behind_tiles` dropped per `5bcdd98a`), record corrections, a `LARP_DEPTH_ONLY_WAIT`
  start line, `LARP_ALLOCATOR_RESETS` doc row, and the merged-tree PageBits test fix (`ecc2fdb6`: the
  `s32-texevents` adaptation probed `usize::MAX - 4 .. usize::MAX` where PageBits caps at `PAGE_LIMIT`).

## Gates on the merged tree (`ecc2fdb6`)

- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (normal / `--features diagnostics` / bare)
  and the same three for `-p larp-gpu` and two for `-p larp-hle`: exit 0, 0 errors, 0 warnings (logs
  `run-dirs/review-gates/2026-12-18/s31-*`).
- Wine gate (vkd3d-proton prefix, `--test-threads=1`, `DISPLAY=:0`, `XAUTHORITY=/run/user/1000/xauth_RrhzuD`):
  **`larp-gpu` 1070 passed / 0 failed / 40 ignored**, **`larp-hle` 418 passed / 0 failed / 10 ignored** (was
  872/0/35 and 413/0/8 before the batch). One pre-fix merged-tree run failed
  `watch::tests::normalize_ahead_and_ahead_covers_match_page_union` (the PageBits boundary adaptation) and was
  fixed in `ecc2fdb6`; the failing suite was re-run green.
- Host `larp-shader` 147 passed / 0 failed / 4 ignored (lane gate, 120 before); `larp-core` 115 passed; all
  `tests/test_docs_*.py`, `scripts/check_no_game_data.py`, `play.sh --self-test` green.
- Wine gate note: `larp-hle`'s window test needs `XAUTHORITY`; without it
  `wndproc_tests::subclassed_ansi_window_forwards_paint_and_cleans_up_without_window_props` fails with
  `CreateWindowExA failed (os error 0)` — an environment failure, not code.

## What was not taken (per-lane records carry the reasons)

- `s31-rt`: `641c812c` (#101) touches `pieces.rs`/`draw.rs` (blocked on the lane split).
- `s31-worldload-descriptor`: `25f5fdf8` (#6886) builds on pipelines seams absent here; `ebd92b72`'s premise
  (dropped-once memory) is absent — this tree has per-ask budgets and no dropped-once path.
- `s31-shader-opt` / `s32-shader-more`: the raw-SRV widening half of `d77e3a67` needs `coalesce_raw_loads`
  (absent); the FG correctness commits (`7e525d66`/`7a13e445`/`3e602471`) need the newer FG stack (absent).
- `s32-copy-submit`: `46ee3524` absent from all clones; `d659cb9a` join-ahead and `a89c9146`/`85e4df3c` remainders
  need submission shapes not here.
- `s32-amd-extra`: MESH_EXACT exact/verify lowering and sendprep live split remain report-only; #712 residency
  guard absent.
- `s32-memory-cache`: shader-cache fsync part of `92a9e408` is pre-background-writer here; compile-concurrency,
  kept-mip ceiling `eb32d257` (feasible as an adaptation, not done), commit-pressure and dstorage store left.
- `s32-mips-send`: #6456 drain accounting absent (AheadStats/ahead_line stand in); texevents half of #6792
  untargetable after sharded readers.
- Remaining scout backlog is listed in the register (heap-pass PRs, async compute, RT host-path batch, FG stack).

## Pending runs (owner's next window)

No run was made on this tree. The launcher default is `LARP_INPLACE_OBJECTS=1` now; a dense-spot / reference
route baseline on `ecc2fdb6` and the A/B switch list are in the register §"Owed to the owner's next run window".
All lanes' records list their new switches, tests and what to read.

## Decisions

1. `LARP_INPLACE_OBJECTS=1` is a launcher default; layer default stays off (owner, 2026-12-18).
2. Clean-context verification for every lane with one fix round and a bounded round-2 fresh verifier — the
   owner's standing expectation; all 13 lanes closed with no substantive findings remaining.
3. Merged-tree Wine gate is the merge authority: 1070/0/40 and 418/0/10 at `ecc2fdb6`.


## Runs (after the merge)

The owner's run window ran the fleet batch on the merged binary (master `8b4d3fe2`, binary `40e09840…`) — 8 planned
arms plus split arms, recorded in `performance.jsonl` and the tracker; detail in
[`2026-12-18-run-fleet-batch.md`](2026-12-18-run-fleet-batch.md). What the runs added: baseline 31.70 ms on the
driven route; the report/opt-in surface clean; the shader-options bundle voided by a black texture and bisected
into three single switches — `LARP_WIDE_JOINS_ANY_GROUP=1` (missing textures) and `LARP_SHADER_D2=1` (texture
pop-in) are bad, `LARP_SHADER_OPT=6271` (bits 2048/4096) is clean, and the native FP16 probe fails on this host;
`LARP_KEEP_COMPUTE=dispatched` is void (delayed/broken RT lighting, one missed dialogue line); the 30-fps capped
pair shows no gain from spin+even pacing on this route. Three defects are open for lane follow-up: wide joins,
D2, and KEEP_COMPUTE selective retention. Tooling: `scripts/larp_run.py` gained an EXCUSED entry for the
`host::sendprep` line (`1fda1af4`); `play.sh`'s `LARP_FRAME_RATE` comes from `play.conf` `cap` (a capped arm must
set it there).


## Follow-up fleet s33 — fixes and leads from the runs (master `388a0cc4`)

After the run session: `s33-widejoins` fixed the missing-wide-joins root cause (upstream `5abd782a`
barrier guard absent from the base); `s33-d2` and `s33-keepcompute` made their switches fail safe
(D2 proved inert — byte-identical shaders — then warns and acts off; KEEP_COMPUTE=dispatched warns
once and acts as all-kept because upstream leaves first-dispatch rebuilds synchronous/unbudgeted);
`s33-async-close` (vodka `f226c2b`), `s33-scoped-barrier` (larp #771) and `s33-meshexact` (larp-amd
`5414ec2` exact lowering) were ported behind their opt-in switches; `s33-instruments` added the
release-visible drain line (`971cea52`), kept-mips line, reader-count log and vodka PR #1530
`LARP_LOG_HITCH_DETAIL`. Each lane had a fresh-context verifier (three needed a fix round then a
bounded round 2); the merged tree's Wine gate is `larp-gpu` 1087 / 0 / 41 and `larp-hle` 418 / 0 /
10, host `larp-shader` 154 / 0 / 4, `larp-core` 116; one merged-tree test-pollution failure (the new
closing test leaving the mock unexpected-call counter at 1) was fixed. Digs
`run-dirs/fleet/s33/s33-dig-{dips,stages,backlog}-report.md` say the 24–25 fps dips are
submission-gap seconds (card ~27–32 ms + gap 6–11 ms: unsent worker prepare, mip/texture send bursts,
fed-heap copy-queue wait ~2.5 ms; kept-mip store pinned at 2,048 MiB dropping 5–150/frame; card work
not regressed by the fleet). Next run queue is in the register.
