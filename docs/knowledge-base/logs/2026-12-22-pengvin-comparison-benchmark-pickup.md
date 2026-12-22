# 2026-12-22 (evening) — PengVIn on our save: the comparison, the scripted-benchmark dig, AGENTS.md

Master at the close: `853bb6ca` (+ the s35 docs `ef6c6b2e`; this session's docs commit on top).
Page: [`run-dirs/fleet/2026-12-22-pengvin-comparison.md`](../../../run-dirs/fleet/2026-12-22-pengvin-comparison.md)
(not in the repo); dig: `run-dirs/fleet/2026-12-22-benchmark-pickup-dig.md`.

## What was done

- **PengVIn 0.3.1 built and run for real** (`../pengvin`, release build 9m38s; its patched RADV built
  with `pengvin setup mesa` — mesa-26.3.1 + its `patches/mesa.patch`). Config
  `run-dirs/pengvin-comparison/config/PengVIn/config.toml`: the Misiats folder, 3840x2160 fullscreen,
  upscaler off, FG off, vsync off (RT on, series_x preset, everything else default). Our save copied
  into PengVIn's layout (`data/PengVIn/saves/7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/`)
  — larp's flattened `saves/<XUID>/<guid>` is not where its xgamesave reads.
- **Three Rush hour flights** (cold, warm, and the landing-screen run `80634ba5…-1`): all 25.0–25.1 fps
  mean, median frame 39.4–39.6 ms, p99 54.4–56.0, 1% low 15.7–16.8, 0.1% low 11.1–13.8, 14–20 frames
  > 60 ms per 150 s; draws median 7,392–7,447; GPU busy 37.6 ms of a 39.6 ms frame. Cold shader
  precompile 57,415 jobs, 23,231 compiled + 25,577 cached, 0 failed, 440 s; `urgent_compiles = 0`.
- **Driven run over our own route** — PengVIn `run --light` with a local patch keeping a 600 s
  light-capture ring instead of 60 s (`light-ring-600s.patch`), HUD off (our overlay=0 parity); owner
  drove the scripted route; capture `play-20261222-183549-3073444-0.pvlight` (12,816 frames / 414 s;
  in-world 9,636 frames / 369 s; 74 five-second windows, per-frame `interval_ns` + `timing.draws`):
  median **40.11 ms** (24.9 fps), mean/p90/max of samples 39.76 / 44.01 / 86.4; buckets <4k 37.6,
  4-6k 40.2, 6-8k 40.1, 8k+ 42.2; draws median 5,730; >60 ms 114 in 369 s (0.31/s, 17 >100 ms);
  per-frame median 39.03 ms.
- **Against our best** (`s34-combined-1`, same 5 s-sample basis): 32.35 ms (30.9 fps), buckets <4k 27.2,
  4-6k 31.2, 6-8k 33.3, 8k+ 41.1; draws median 6,015; 17 in-world >60 ms in 325 s. Our frame scales
  with draws; PengVIn's is nearly flat at ~40 ms in every bucket and its driven median equals its own
  Rush hour flights at a lower draw count — ~40 ms is PengVIn's frame on this card, not route load.
  Tail: theirs 0.31/s >60 ms against our 0.05–0.07/s.
- **The benchmark mechanism, answered** (dig report): not a mod — built into `pengvin-runtime`
  (`route/rush_hour.rs` + `lane.rs`, `gear.rs`, `pursuit.rs`; mods are disabled for routes); it detours
  the title's script interpreter entry (`script_call`) and calls ~150 curated native handlers per
  frame, injects a virtual `Pad` through the gameinput HLE (scripted keys for menus, mouse look via its
  look hook), holds ped/vehicle density at 0, calls clear-area, and `lane.rs` drops intercepting cars
  65 m underground; `Gameplay diverged` aborts a route that drifts. LeoTux already has by-build detours
  (`larp-game/src/hooks.rs`), a pad-only `LARP_INPUT_SCRIPT`, relative look hooks and in-process state
  readers; it lacks a script-interpreter hook / native-call path, an absolute camera write and ped/
  vehicle coordinate readers. Recommended hybrid plan L1–L4 in the dig report; **owner approved all
  four for the next session** (recorded in `TODO.md` §Next session).
- **AGENTS.md** (owner consent, 2026-12-22): the launcher-defaults bullet now carries
  `LARP_SHADER_OPT=6271` (127 + bits 2048/4096; bit 1024 opt-in, its probe fails here); the gate totals
  read the s35 merge (`larp-gpu` 1093 / 0 / 41, `larp-hle` 418 / 0 / 10, host `larp-shader` 166 / 0 / 4,
  `larp-core` 116); the `larp-hle` window test's `XAUTHORITY` need is spelled out beside `DISPLAY`.

## Open

- Next session: the four scripted-benchmark lanes (L1 static RVA/prologue verification + hooks-table
  draft; L2 `LARP_INPUT_SCRIPT` extensions + one pad-only route run; L3 read-only `script_call` tick
  prototype; L4 actuator natives/route port + optional camera flight).
- Pending s35 runs (rebuild the binary from 853bb6ca first): `s35-default-1`, `s35-meshexact-1`
  (read `fallback F [counts not uniform=K]`), `s35-hitch` (the nine `send_*_ms`).
- Scout picks triage (larp `3f9b8d5c`, vodka `e71f45ab`) still awaiting the owner.
- PengVIn side untouched beyond our local light-ring patch (uncommitted in `../pengvin`); its build,
  patched RADV, config, save copy, benchmark exports and captures live under
  `run-dirs/pengvin-comparison/`.
