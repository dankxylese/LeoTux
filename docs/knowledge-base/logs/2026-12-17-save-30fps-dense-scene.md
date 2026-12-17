# /save — the 30 fps dense-scene work: 42.15 → 35.35 ms, the pair 12.91 → 4.88 ms (2026-12-17)

The evening session on the plan to 30 fps in the dense scene. The day's earlier work (drift, the
lane batch, the first four runs) is the companion page
[`2026-12-17-remaining-items-lanes-and-runs.md`](2026-12-17-remaining-items-lanes-and-runs.md); the
checklist is [`../work-register-2026-12-17-30fps.md`](../work-register-2026-12-17-30fps.md) and the
narrative [`../TODO.md`](../TODO.md). Master at the close: `c4142584` (code `18af3314`), release
binary `5fcc2e3b…`.

## The result

- Dense scene at the same spot and draw counts (owner-driven, tracker rows): `dense-profile-1`
  **42.15 ms / 23.2 fps** (heavy pair 12.91 ms across four pipeline keys) → `dense-verify-1` 35.0 /
  28.6 (pair 6.56) after the f16 narrowing → `dense-default-1` **35.35 ms / 28.35 fps** (pair **4.88
  ms**) on the launcher's new defaults. Light end of the dense scene (6–7k draws) read 30.1 fps in
  `dense-fasts-1`; the heaviest buckets (8–9.5k) are 37.0 ms — **~2 ms short of 30 fps**.
- The whole reduction is the shadow-caster pixel stage: the measurement-only probe (`dense-probe-1`)
  removed the pair from the card-time list entirely and dropped the GPU queue 32.51 → 26.87 ms while
  the frame stayed 35.8 — exposing the next limit (between-lists gaps, 9.4 ms with the probe on).
- Wine gate on the merged tree: `larp-gpu` 851 / 0 / 35, `larp-hle` 413 / 0 / 8, host `larp-shader`
  120 / 0 / 4 + integration, `larp-core` 107, `play.sh --self-test` 114 ok.

## What landed (batch by batch, each lane fresh-context verified)

- **Batch 1** (`bec81250`): `LARP_PASS_COUNTS` (indirect draw records readback + program→shader-file
  map), `LARP_HEAP_SMALL_MAX` (C-1), the shader optimiser's CFG simplification (#3758) and
  legacy-multiply folding (#6284), ray-query TMin clamp (#3586), larp-amd #1403 (`pieces.rs` fix), two
  shadow replacements (#6164, #3958), the pass line's depth/raster state.
- **Batch 2** (`38541b78`): **f32→f16 nearest-even narrowing (#3825)** — the lever; `LARP_HOST_FLOAT`
  (#484/#3059, no vendor gate), `LARP_SHADOW_PS_PROBE` (measurement-only).
- **Batch 3** (`82292d0a`): `LARP_HOST_FLOAT` bit 3 (plain `legacy_mul` product) and bit 4 (drop the
  f16 NaN arm) — combined mask `0b11111`, `on` = bits 0–2; exact `legacyF16ToF32(immediate)` fold.
- **Batch 4** (`a792e161`): `LARP_COPY_WAIT_SMART` (conditional `behind_copies` wait; fixed to record
  heap-picked owned spans on every list, unknown → wait) — verified, then parked off after its arm
  showed 0 skips in the dense scene and a 1,056 ms stall.
- **Batch 5** (`18af3314`): the launcher's defaults — `LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`,
  `LARP_SUBMIT_AHEAD=1` (`linux/run.sh` `${VAR:-default}` + `play.sh` composition, caller env >
  `linux.env` > default); `LARP_COPY_WAIT_SMART` not defaulted. README's launcher-defaults paragraph
  and the dense-scene row updated.

## The digs (all in `run-dirs/fleet/`)

- `2026-12-17-per-copy-floor-dig.md`: the 4,302 copies were `ninelanes-2`'s window; cheapest change
  raising `SMALL_MAX`.
- `2026-12-17-topology-constants-dig.md`: both topology pairs are right (PSO type 19/32 vs IA 17/19).
- `2026-12-17-depth-pass-audit.md`: the dense pass is the title's shadow-map caster; mapping faithful;
  PS alpha-tested and cannot be dropped; the pair includes the 43 KB VS.
- `2026-12-17-scout-larp-t30.md`, `2026-12-17-scout-larp-amd-prs-t30.md`: upstream unavailable since
  2026-12-16; untaken picks recovered from the read range (taken: #3758, #6284, #3825, #3586, #6164,
  #3958, larp-amd #1403).
- `2026-12-17-dxil-profile-dig.md`: PS 4,981 instr, 76.7 % f16 rounding (91 × 42-op); VS 4,858 with
  330 legacy-mul guards.
- `2026-12-17-dxil-profile-postf16-dig.md`: PS 3,070 (−38.4 %), VS unchanged; ranked cuts (bit 3
  guards, bit 4 NaN arm, immediate fold, bit 0) — all taken except bit 0 (null arm).
- `2026-12-17-gap-dig.md`: the 9.4 ms split — 5.065 unsent (title cadence + inline prepare), 3.744
  sent-not-begun (3.079 the copy-queue wait `behind_copies`); ranked levers.
- `2026-12-17-mip-stall-dig.md`: the 1,056 ms stall was not the mip store (0 dropped, trim 0.02 ms) —
  1,050 ms in the small_send/copies glue with a 1,017 ms `list.Close`; `Host::note_copy_dests`
  (COPY_WAIT_SMART only) the suspect.

## Runs recorded today on the 30 fps path (store + tracker)

`dense-profile-1` 41.95/23.85 (dense 42.15; pair 12.24); `dense-verify-1` 35.0/28.6 (pair 6.56);
`dense-probe-1` 35.8/27.9 (pair gone, gaps 9.4); `dense-hostfloat-1` 35.35/28.25 (null);
`dense-fasts-1` 34.2/29.3 (pair 4.89); `dense-fed-1` 35.5/28.2 (prepare 4.6, neutral);
`dense-ahead-1` 34.3/29.1 (present wait 0.057 ms, neutral); `dense-copywait-1` 36.0/27.8 (0 skips,
1,056 ms stall); `dense-default-1` 35.35/28.35 (pair 4.88). Earlier day: `instr-read-1`,
`fed-upload-1`, `submit-ahead-1`, `topology-1`, `warmload` rows.

## Decisions

1. Default the three measured levers in the launcher (`LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`,
   `LARP_SUBMIT_AHEAD=1`); do not default `LARP_COPY_WAIT_SMART` (0 skips, race failure mode).
2. Keep s13 reverted; skip the parked items.
3. `AGENTS.md` untouched (protected): its launcher-defaults trap bullet still lists only
   workers/priority/mips — owner to edit if wanted.

## What is left on this path (the register's open rows)

- **T30-9 ~2 ms to 30 fps at the heaviest dense buckets.** Remaining candidates: the between-lists
  gaps (5.06 ms this route with submit-ahead on; sent-not-begun 2.37, unsent 2.13); a further round of
  shader cuts (the post-f16 dig's remaining items, or a fresh dump/profile after the bit-3+4 landing);
  the copy-wait arm only if the `note_copy_dests` mutex stall is understood; or T30-10, the upscaler
  fallback (`LARP_UPSCALER=fsr` at 0.58–0.67) as an explicit quality tradeoff.
- **G-1** the diagnostics-should read the refused-write count (`LARP_REFUSED_WRITE_REPORT`); **G-2**
  the owner's eye on S14's picture; **T30-8** same-route A/B pairs for fed-upload/submit-ahead on the
  other routes (the dense arms done; the default runs cover them in the dense scene only).
- Register rows: `work-register-2026-12-17-30fps.md`.

## Gates run for this save

Tree clean; docs-only since the last code gate (`c4142584`). Re-run: the eleven `tests/test_*.py`
(all OK), `scripts/check_no_game_data.py` ok, `./play.sh --self-test` ok (114), host `larp-shader`
120 / 0 / 4 + integration 3+2+0+1+4+4+1, `larp-core` 107, `scripts/tests/test_larp_run.py` 66,
`tests/test_run_log.py` 14; the code gates on the merged tree were the Wine suites (851/413) and both
`cargo check` arms with 0 warnings at `a792e161`/`18af3314` (scripts/docs only after).
