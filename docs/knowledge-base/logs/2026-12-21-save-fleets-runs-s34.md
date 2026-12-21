# /save (2026-12-21) — the 13-lane fleet, the s33 fixes, the s33/s34 runs, and the s34 binder/defaults

Session span 2026-12-18 -> 21. Master at the close: `b0a8413a` (code `1067d0bf`; docs commit on top).
Earlier pages of this work: [`2026-12-18-fleet-upstream-picks.md`](2026-12-18-fleet-upstream-picks.md),
[`2026-12-18-run-fleet-batch.md`](2026-12-18-run-fleet-batch.md), [`2026-12-20-s33-runs.md`](2026-12-20-s33-runs.md).
Registers: [`../work-register-2026-12-18-upstream-picks.md`](../work-register-2026-12-18-upstream-picks.md).

## What was done

- **Launcher default `LARP_INPLACE_OBJECTS=1`** (`7548613b`), owner decision: play.sh + linux/run.sh export it beside
  HOST_FLOAT/FED_GPU_UPLOAD/SUBMIT_AHEAD; layer default stays off; self-test + docs.
- **13-lane upstream-pick fleet** (wave 1 six lanes, wave 2 seven lanes; every lane fresh-verified, six needed a fix
  round + bounded round 2): deferred detile, mip lock/AVX2 reads, RT kept indices/validation/ordering/live-parts,
  twins + legacy barriers + depth-only wait + window-cull order, pieces PENDING split + allocator retirement +
  landable, commit-guard/world-load defaults, native SM6.2 FP16 behind SHADER_OPT bit 1024 (+2048/4096/joins/D2),
  texevents shards + HeldSet + descriptor spin + PageBits, copy-wait classes + staging GPU_UPLOAD + barrier-read
  skip + indirect tails, frame plan/#4056/spin/fence preservation, RQ guards/mesh-exact report/alias-direct/
  zeroed heaps/send-as-prepared/retired-walks, finals refresh/home cap/KEEP_COMPUTE/warm manifests/tile mappings,
  mip make-ahead + wave barriers + WorkQueue, counted loops + heap-word bits + frame-report + priority/denormals.
  Cross-lane review: `LARP_INDIRECT_PARTS` into CODE_READS; larp_run.py excused the new host lines; merged gate
  larp-gpu 1070/0/40, hle 418/0/10, host larp-shader 147, core 115.
- **Run session 1 (Dec 18, 8-run bundles):** baseline 31.70 ms; off-bundle 31.85 (3 switches untriggered);
  report bundle 34.05 (instrument; all lines landed, visual clean); shader-all VOID (black texture; bisect:
  WIDE_JOINS alone missing textures, D2 alone pop-in, 6271 clean; native-16 probe fails on this host);
  KEEP_COMPUTE=dispatched VOID (delayed/broken RT lighting, missed dialogue line); capped 30 pair 33.9/33.8 ms
  no gain; framewait fields are diagnostics-only; play.conf `cap` (not env) gives LARP_FRAME_RATE.
- **s33 follow-up fleet:** widejoins fixed (missing upstream 5abd782a barrier guard); D2 fail-safe off+warn
  (inert: byte-identical shaders, mode-9 barriers); KEEP_COMPUTE=dispatched fail-safe all-kept+warn; async-close
  (vodka f226c2b), scoped copy barrier (larp #771), MESH_EXACT exact lowering (larp-amd 5414ec2, host binder
  absent), instruments (drain line 971cea52, kept-mips line, reader-count log, vodka PR #1530 hitch detail);
  all verified; merged gate 1087/0/41, hle 418/0/10, host 154, core 116.
- **Run session 2 (Dec 20-21, master 9b82a749 / binary 9b7c160d):** base 36.85; same-day old-8b4d3fe2 control
  34.65 (day/scene drift ~+2-3 ms, heavy 22 fps on old too); **mips=3072 POSITIVE** 32.90 (buckets 31.9/34.9/
  40.2, 0 drops at 3072 vs 89.9 at 2048, no pop-in); **LARP_SHADER_OPT=6271 POSITIVE** 32.75 (buckets 29.9/
  34.6/40.5, owner felt good); widejoins re-test textures fine (33.25); gap-bundle ~baseline high draws (33.35);
  off2 slight (34.45); hitch instrument named `prep_send` (median 16.7 ms on >=60 ms frames; use HITCH_MS=60);
  MESH_EXACT=1 VOID (black textures; needs host meshreport binder); combined mips=3072+6271 VOID (owner: some
  models black, worse 37.35, 117 hitches) — later audits: 6271 bits 2048/4096 sound and combined served the same
  DXIL as the good 6271 run, log reads as a stall; guard-cost dig: s33 translations byte-identical to 8b4d3fe2,
  +2-3 ms was scatter.
- **s34 (merged `1067d0bf`, gate larp-gpu 1089/0/41, hle 418/0/10, host larp-shader 163/0/4, core 116):**
  `s34-meshreport` host mesh-report binder + reader, 4 KiB diagnostic buffer, `Missing -> Off` fail-safe, 9 tests;
  `s34-launcher-defaults`: **`mips=3072` is a launcher default** (play.sh/run.sh/self-test/docs/README/AGENTS);
  the `LARP_SHADER_OPT=6271` default deferred (reverted after combined void). Worktrees removed; branches merged.

## Decisions (with reasons)

1. `LARP_INPLACE_OBJECTS=1` launcher default (owner); layer default stays off.
2. Up to 8 runs per batch; arms bundled when more (owner); split on anomaly; void stores the symptom on the spot.
3. `LARP_DEPTH_ONLY_WAIT=0` / `LARP_SHADER_D2=1` / `LARP_KEEP_COMPUTE=dispatched` fail safe (off/warn) where upstream
   or our tree cannot make them correct; the `LARP_KEEP_COMPUTE=dispatched` selective path disabled in this tree.
4. `mips=3072` earned the launcher default; `LARP_SHADER_OPT=6271` stays opt-in pending the black-model question.
5. A capped arm sets `cap` in `play.conf` (play.sh exports LARP_FRAME_RATE from it and overrides env).
6. `larp_run.py` EXCUSED additions for every new host INFO/WARN line (drain, async close, hitch/detail, sendprep).

## Pending runs (next window; green light needed per run; build first)

Master code is `1067d0bf` but `target/.../release/larp.exe` is still `9b7c160d` (s33 build): **rebuild required**;
`LARP_MESH_EXACT`/meshreport changed larp-shader sources -> the first start re-translates once.
1. `s34-default-1` — defaults on the new tree, watching cash registers/some counters (the Dec 20-21 black-model
   observation); if they go black, old-8b4d3fe2 same-location control.
2. `s34-meshexact-1` — `LARP_MESH_EXACT=1` with the host binder (expect `mesh count report: buffer made (4096
   bytes)...`; visual + frame); `LARP_MESH_EXACT=verify` run (expect shape_mismatch 0 / verify clean).
3. `s34-combined-1` — `mips=3072` + `LARP_SHADER_OPT=6271` clean repeat (falsifier: 0 cache writes, <=~34 ms,
   <=~20 hitches, clean picture); split 2175 (diamonds) before 4223 (sink) only if 6271 is implicated.
4. Optional `LARP_HITCH_MS=60 LARP_LOG_HITCH_DETAIL=1` arm; split gap-bundle if its neutral result matters.

## Open questions / notes

- Black cash registers/counters on Dec 20-21 runs (owner: same models; Dec 18 was most textures black): not
  reproducible from logs; audits found no shader path; default-tree vs stall question rides on run 1 above.
- Native SM 6.2 FP16 probe fails on this host (`a*b+c fused gave 0x3c02, not 0x3c01`) -> bit 1024 inert here.
- Host `meshreport` binder merged; `LARP_MESH_EXACT=1` never re-tested with it yet.
- `~/.config/larp/linux.env` still sets `LARP_KEPT_MIPS_MB=2048` (direct `linux/run.sh` gets 2048; `play.sh`
  saves mips=3072 and exports it).
- `play.conf` at close: `cap=60`, `mips=3072`; personal saves were synced from the run home on Dec 20 (backup
  `~/.local/share/larp/data/7952987A/saves.bak-20261220-192433`); runs continue to use the run-home save.
- No live lanes or worktrees; lanes s33-*/s34-* are merged on master.
- Save-time gates (documentation-only tree since the s34 full gate): all `tests/test_*.py`, larp_run tests,
  check_no_game_data, play.sh --self-test green; no Rust gate rerun.

## State

- master `b0a8413a` (code `1067d0bf`); binary target `9b7c160d` (stale — rebuild before running); no game unit,
  no cargo, no agents; VRAM idle.
