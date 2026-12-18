# Run session — the fleet batch on master 8b4d3fe2 (2026-12-18)

Binary `target/x86_64-pc-windows-msvc/release/larp.exe` sha256
`40e0984094cad535965e018694b943b8c1852cc9b6702b84507275a140024902`, master `8b4d3fe2`, launcher defaults
(`LARP_HOST_FLOAT=24 LARP_FED_GPU_UPLOAD=1 LARP_SUBMIT_AHEAD=1 LARP_INPLACE_OBJECTS=1`), RT layer default, FG off,
3840x2160, title BLAKE3 `b99f876b…`. Route (owner choice): owner-driven scripted route in the first main mission
area (past the prologue) to the town entrance, ≥ 64 in-world samples per arm; arms compared in matched draw-count
buckets. Conditions: `run-dirs/leotux-645cc19/conditions-fleet-*.txt`; page `run-dirs/fleet/2026-12-18-fleet-runs-page.md`.

## Results (see the tracker rows)

- `fleet-1-warm-base` — baseline, 64 samples, median 31.70 ms (31.5 fps median), 0 malformed, budget
  14,140–14,306 MB; in-place start line on, native-16 off; all new host lines parse (memory gates, mip ahead,
  native 16-bit excused).
- `fleet-2-off-bundle` (7 default-on switches off) — 31.85 ms; depth-only and window-cull lines read
  `on=false`, allocator-retirement line absent; alias-copies and zeroed-heaps lines never triggered on this route
  and the reader-thread count was not sampled live (three switches unconfirmed); matched buckets slightly faster
  than baseline (−0.6..−1.1 ms) — worth a repeat/split only if reproducible.
- `fleet-3-report-bundle` (mesh-exact report, sendprep report, rq-guards, retired ray walks, denormals flush,
  priority cap, card times) — 34.05 ms with card-times clocks (instrument, not an fps arm); every gate line landed
  (MESH-COUNTS 6,694 lines; sendprep report start line; replacements usable=82, seven ray-walkers retired, no
  refusal; denormals flush; priority clamp + boost-kept); visual clean.
- `fleet-4-shader-all` (7295 + wide joins + D2) — **VOID**: owner saw one black texture at the town entrance;
  native-16 probe failed on this host (`a * b + c fused gave 0x3c02, not 0x3c01`) so bit 1024 was inert.
  Bisect: `fleet-4a-wj` (`LARP_WIDE_JOINS_ANY_GROUP=1` alone) reproduces the missing-texture class (counter and
  another texture missing earlier on the path; 58 samples, clean exit); `fleet-4b-d2` (`LARP_SHADER_D2=1` alone)
  gives texture pop-in (owner closed early, 23 samples); `fleet-4c-opt6271` (`LARP_SHADER_OPT=6271` alone, bits
  2048/4096 on 127) is clean (64 samples, 31.9 ms, no artefacts).
- `fleet-5-kc-a1` (`LARP_KEEP_COMPUTE=dispatched`, first launch) — **VOID**: lighting too bright/dim, last
  scene's light change delayed seconds (room dark before fading; ray tracing delayed/broken), one dialogue line
  missed while music and other audio played. Listed count 1,171; `dispatched-pipelines.txt` written (39 KB).
  `fleet-6-kc-a2` stopped on the owner's report — log kept as `fleet-6-kc-a2.attempt-1.play.log`, not recorded.
- `fleet-7b-capped-base` (cap 30 via `play.sh --set cap=30`) — 33.90 ms, 29.5 fps median, p90 39.1, no interval
  over 60 ms. The first `fleet-7-capped-base` launch was void: `play.sh` exports `LARP_FRAME_RATE` from
  `play.conf` (`cap=60`), overriding the arm env (42–43 fps); log kept `fleet-7-capped-base.void-1.play.log`,
  `cap=60` restored after the capped pair.
- `fleet-8b-capped-bundle` (cap 30 + `LARP_FRAME_SPIN_US=1500` + `LARP_EVEN_PACING=1`) — 33.80 ms, 29.6 fps,
  p90 38.0; both pacing lines print; no measurable gain vs the capped base on this route. The framewait
  `planned_us/blocked_us/late_us` trace is `cfg(feature = "diagnostics")` only — absent in release logs; a
  diagnostics-build capped pair is owed if those fields are wanted.

## Follow-ups

- `LARP_WIDE_JOINS_ANY_GROUP=1` (default off) — missing textures: send back to the shader-opt lane. Do not
  enable.
- `LARP_SHADER_D2=1` (default off) — texture pop-in: send back to the shader-opt lane. Do not enable.
- `LARP_SHADER_OPT` bits 2048/4096 (6271) — clean on this route; still opt-in; native-16 bit 1024 is unusable
  on this host (probe failure).
- `LARP_KEEP_COMPUTE=dispatched` (default all-kept) — delayed/broken RT lighting and a missed dialogue line:
  keep off the default; investigate the selective retention (released compute pipelines re-made on demand).
- `LARP_ALIAS_DIRECT`, `LARP_ZEROED_HEAPS`, `LARP_TEXEVENT_THREADS` had no witness on the bundle run — split
  arms only if wanted (thread count via `ps -T`, alias/zeroed lines need a route that triggers them).
- Harness: `scripts/larp_run.py` gained an EXCUSED entry for the `host::sendprep` line after run 3 counted it as
  malformed (`1fda1af4`).
