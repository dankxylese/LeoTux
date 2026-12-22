# 2026-12-22 — drift fix, the s34 run batch, the queue closed, the s35 lanes, the scouts (incl. PengVIn)

Session span 2026-12-22. Master at the close: `853bb6ca` (merge of `integ/s35`).

## What was done

- **Drift fixed:** `~/.config/larp/linux.env` `LARP_KEPT_MIPS_MB` 2048 -> 3072 (the launcher default since
  s34, so a direct `linux/run.sh` matches `play.sh` and AGENTS.md is true); TODO master line (`e0863984`);
  AGENTS.md gate totals refreshed to the s34 numbers (`604aed13`).
- **Binary rebuilt from code `1067d0bf`:** `target/.../release/larp.exe` sha256
  `e1e5c261…` (a stale `larp-deflate` build-script fingerprint pointing at the deleted
  `worktrees/old-8b4d3fe2` panicked; cleaned that package, rebuilt clean).
- **s34 run batch** (`1067d0bf` / binary `e1e5c261`, 64 in-world samples each, driven scripted route,
  cap 60, play.conf `mips=3072`; page `run-dirs/fleet/2026-12-22-s34-runs-page.md`; records +
  tracker rows):
  - `s34-default-1`: 33.15 ms (p90 39.1), buckets 30.2/34.0/40.2 — valid; owner: textures clean
    (cash registers/counters did not go black).
  - `s34-meshexact-1` (`LARP_MESH_EXACT=1`): **VOID** — owner: one black texture at the end of the run;
    binder line `mesh count report: buffer made (4096 bytes) … slot=4`, mesh exact 6,694 (100.0 %),
    fallback 0 []; 34.10 ms, buckets 31.8/35.0/38.8.
  - `s34-combined-1` (`mips=3072` + `LARP_SHADER_OPT=6271`): 32.35 ms (p90 40.0), buckets
    31.2/33.3/41.1, 29 hitch WARNs (default run 30), cache re-key 19,549 files then none — valid; owner:
    picture looked good.
- **Queue closed (owner):** the remaining upstream-pick backlog, F1/F2, async compute, the 2175/4223
  splits, the optional hitch arm — dropped (`9e386105`; TODO §Status, register §Dropped, tracker
  §Closed queue).
- **s35 fleet** — four lanes, merged `integ/s35` (`4d6cd9cf`) -> master `853bb6ca`. Gate: Wine
  `larp-gpu` **1093 / 0 / 41**, `larp-hle` **418 / 0 / 10** (with `XAUTHORITY`), host `larp-shader` 166,
  `larp-core` 116, the four cross-check arms, docs tests + self-test; worktrees removed.
  - `s35-meshexact-fix` (`52b54624`, record `175f6779`): the exact count plan now fails closed
    (`counts not uniform`) unless the counts are provably group-uniform — the title's
    `v_cndmask_b32` -> `v_readfirstlane_b32` oob idiom lowers to `waveReadLaneFirst` over the host
    wave (32) while the console wave is 64, so a lane-derived cone was a non-uniform
    `setMeshOutputCounts`; the canonical uniform cone stays exact. Verify PASS WITH NOTES.
  - `s35-prepsend` (`6755c9ce`, record `66a3be0f`): dig — the long frame is `Host::submit`'s whole
    send span; on >= 60 ms frames median 16.70 / p90 47.9 / max 99.7 ms; two shapes (world-load burst,
    steady-town spikes); correlates: mip textures made ahead r 0.73, store drops r 0.43 (association
    only). The hitch detail line now splits `prep_send` into nine named parts (`send_pieces_ms` …
    `send_card_ms`, `send_other_ms`), zero cost off. Verify PASS WITH NOTES.
  - `s35-shaderopt-default` (`c8444359`, record `5a60063e`): `LARP_SHADER_OPT=6271` is a launcher
    default (play.sh, linux/run.sh, self-test, docs, README); the AGENTS.md bullet was blocked by the
    protected-file guard — the minimal diff is in the lane record §6 (owner consent pending).
  - `s35-pieces-wait` (`9318a726`): **closed — nothing to port**, larp-amd #1404 was already in the
    base (`a6e99156`, 2026-12-18, s31-pieces-alloc).
- **Scouts 2026-12-22** (reports `run-dirs/fleet/2026-12-22-scout-*.md`; watch rows in the tracker and
  `../NOTES.md`):
  - larp forge `3f9b8d5c` (261 commits since `68c00690`, tag `v1.4-rc.3`): picks — `3c67d698` (#433
    xasync self-deadlock), `5fa4c848` (#412 global UAV barrier before RT decode), `a14db0e1` (#320
    piece overlap scans), `0e0c84d2`+`28141822` (#665/#707 mip completion mask), `c3208d14` (#438
    `cover()` alloc-free, CLEAN), `9c0d8586` (#552 submission lock release, coordinate with
    prepsend), `49a3c743` (#445 root constants, CLEAN), `1c87fcab` (#306 sparse tiles off-lock,
    CLEAN), shader `b55d47b4`, `5c252054` (CLEAN), `471dcdfa` (#601 ubfe opcode 52, our tree has the
    wrong literal), `eb62e889`, `435bdeda` (CLEAN); `93c1b0f8`, `b252695e`, `b33f5e78` (CLEAN).
  - larp-amd `b6f89491` **unchanged** (mirror frozen 2026-12-16) — no picks; correction: #1460/#1447
    `LARP_MESH_DRAIN` programs ARE dispatched in our dense run (contingency only).
  - vodka `e71f45ab` v0.9.0 (555 commits since `6a4f304`): `72b2921`+`a9ddea7` pieces copy in place
    (`LARP_PIECES_READ_IN_PLACE`), `b114e86` (#3431 watch read slots), `c54de2c` unlock copy,
    `a389ba2` layout cache, `82200c5` (#3748 lazy depth twins), `c21b51c`, `3377e4e`, `7d50450`; open
    PRs #5276/#5273/#5275/#5279/#5282/#5350/#5349/#5365/#5377/#5390/#5348/#5295/#1980, #3472.
  - **PengVIn** (rival, `rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b`, clone `../pengvin`, first scan
    `2aba0df3` v0.3.1): Linux-native re-implementation (own Vulkan layer, own GFX10→SPIR-V
    translator, own RADV fork). Ranked: dense shadow-caster PS replacement reference, five Mesa 26.3
    fixes to verify against our RADV, GFX10 ISA oracle + differential harness, precompile from the
    shipped pipeline DB (PS0), `s_code_end` tail-patch technique. Nothing taken.

## Pending runs (per-run green light; rebuild first)

Master is `853bb6ca`; the release binary on disk is still `e1e5c261` (`1067d0bf`) -> **rebuild
required**. `s35-meshexact-fix` edits `larp-shader` and the 6271 launcher default keys the shader
cache: the first launch re-translates once.

1. `s35-default-1` — defaults now carry 6271; launcher-defaults A/B against `s34-default-1` (33.15)
   and `s34-combined-1` (32.35).
2. `s35-meshexact-1` — `LARP_MESH_EXACT=1` re-run: read `mesh exact … fallback F [counts not uniform=K]`
   (K > 0 confirms the hypothesis; K == 0 with the black texture falsifies it).
3. `s35-hitch` — `LARP_HITCH_MS=60 LARP_LOG_HITCH_DETAIL=1 LARP_CARD_TIMES=1`: the nine `send_*_ms`
   parts summing to `prep_send_ms` (attribute the long frames).

## Open questions / notes

- Owner decisions pending: AGENTS.md — (a) the 6271 launcher-defaults bullet, (b) gate totals
  1093 / 0 / 41 and 418 / 0 / 10; the scout picks' triage.
- `larp-hle` gate needs `XAUTHORITY=/run/user/1000/xauth_RrhzuD` beside `DISPLAY=:0`: without it the
  one window test fails (`CreateWindowExA failed`, os error 0) and the run reads 417/1.
- The prep_send dig correlations are association only; attribution waits on the `s35-hitch` run.
- `~/.config/leotux/play.conf` still holds `mips=3072` (default), `cap=60`; linux.env is now 3072 too.
