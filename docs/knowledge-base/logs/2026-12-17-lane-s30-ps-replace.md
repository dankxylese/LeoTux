# Lane s30-ps-replace — a measurement-only pixel probe for the dense shadow pair (T30-14)

Branch `lane/s30-ps-replace`, worktree `worktrees/s30-ps-replace`, cut at master `ef8c3c30`.
Brief: T30-14 of the 30 fps plan — split the dense shadow-map caster pair's pixel-stage and
vertex-stage cost (vertex `5d627391703fcb4c` + pixel `4a399c417a239bc8`; 12.24 ms a frame across four
pipeline keys in `dense-profile-1`), per the depth-pass audit's action 1
(`run-dirs/fleet/2026-12-17-depth-pass-audit.md`).

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` were not edited; nothing was merged,
pushed or rewritten. No game data in any commit; no forbidden names in code, comments, commits or
this record. `crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are untouched.

## 0. Approach chosen and why

**Approach (a): a measurement-only replacement shader, `shaders/replace/4a399c417a239bc8.pixel.hlsl`,
selected only by a new switch `LARP_SHADOW_PS_PROBE` (off by default).** No translator change was
needed.

- **The replacement satisfies the interface soundly.** Compiled with the build's dxc (`ps_6_6`, entry
  `main`, `-HV 2021 -O3 -Qstrip_reflect -Qstrip_debug`), its container's `ISG1` and `OSG1` are
  **part-for-part equal** to the dumped translation `4a399c417a239bc8.pixel.dxil` — semantic
  names/indices (`SV_Position<0>`, `TEXCOORD<1>`, `COLOR<1>`, `TEXCOORD<2..8>`, `SV_Barycentrics<0>`,
  `SV_Target<0>`, `SV_DepthGreaterEqual<0>`), registers, component types, component masks, read
  masks and the `PSV0` interpolation modes (position centroid; TEXCOORD7/8 `nointerpolation`;
  TEXCOORDs linear; SV_Barycentrics linear). The source reads exactly the components the
  translation reads (as a dummy sum into the unbound target), so interpolation and driver input work
  stay identical. Its DXIL is 3,316 bytes against the translation's 35,349.
- **It binds nothing.** No user data, sampler, view or root register: the host root signature,
  user-data dwords, samplers, `t252`/`t253` and all bindings stay the translation's (the README's
  "you replace the code, not the interface"), so the pipeline description differs only in the
  shader's code bytes.
- **Why the extra switch.** A bare file in `shaders/replace/` is used on every run by default, which
  would silently change shadows in normal builds. The file is therefore kept in the default folder
  (so the build compiles it through the replacement path and `cargo check` proves it links/packaged
  as a container), and `crates/larp-gpu/src/shader_replace.rs` refuses it by name unless
  `LARP_SHADOW_PS_PROBE` is on. Off (unset/0/off/false/no), `apply` returns before touching the
  translation and logs one INFO line:
  `shader replacement skipped: measurement-only probe (LARP_SHADOW_PS_PROBE=1 selects it); the
  translation is used`. Every other replacement keeps its existing selection.
- **Measurement-only, not a fix. The header says so first.** It does no sampling, no `discard`
  (alpha test), no material arithmetic and no depth computation: depth is `SV_Position.z`, target 0
  is a dummy summed from the translated inputs (the PSO has `NumRenderTargets = 0`, so the store is
  ignored by D3D12). Alpha-tested geometry therefore writes shadow depth where the real program
  discards, so **the shadow picture will likely be wrong while the arm is on**; it must not ship.
- **Routing for the switch.** Added to `DESCRIPTION_INPUTS` (not `RUNTIME_ONLY`) in
  `pipeline/manifest.rs`, because it selects replacement bytes that are the `code` part of a blob
  name: sharing a warm manifest between the off and on arms would let the on arm pass over pipelines
  as the translation's. It is also in the sorted `CODE_READS` list. `LARP_SHADER_REPLACE=0` still
  turns off every replacement, this one included.

## 1. Commits

Counts read from `git show --stat` at the commits:

| sha | subject | files and counts |
|---|---|---|
| `6d4fff3a` | `test(shader): pin the shadow pixel probe's interface and its off-by-default selection (T30-14)` | `crates/larp-gpu/src/shader_replace.rs` (+33), `crates/larp-shader/tests/shadow_ps_probe.rs` (new, +70) — 2 files changed, 103 insertions(+) |
| `ed428174` | `feat(gpu/shader): measurement-only shadow pixel probe behind LARP_SHADOW_PS_PROBE (T30-14)` | `crates/larp-gpu/src/pipeline/manifest.rs` (+5), `crates/larp-gpu/src/shader_replace.rs` (+23), `shaders/replace/4a399c417a239bc8.pixel.hlsl` (new, +69) — 3 files changed, 97 insertions(+) |
| `6ae73f54` | `docs: document LARP_SHADOW_PS_PROBE and the measurement-only shadow pixel probe (T30-14)` | `docs/environment-variables.md` (+1), `shaders/replace/README.md` (+4) — 2 files changed, 5 insertions(+) |
| `0682b60c` | `docs(knowledge-base): the record for lane s30-ps-replace (T30-14)` | `docs/knowledge-base/logs/2026-12-17-lane-s30-ps-replace.md` (new, +182) — 1 file changed, 182 insertions(+) |
| `21e776cb` | `test(shader): pin that every replacement source asks for the wide heap variant (T30-14)` | `crates/larp-shader/tests/shadow_ps_probe.rs` (+32) — 1 file changed, 32 insertions(+) |
| `edc0ed75` | `fix(shader): include the layout header so the probe builds a wide heap variant (T30-14)` | `shaders/replace/4a399c417a239bc8.pixel.hlsl` (+8) — 1 file changed, 8 insertions(+) |
| this update's commit | `docs(knowledge-base): record the verifier fix for lane s30-ps-replace (T30-14)` | `docs/knowledge-base/logs/2026-12-17-lane-s30-ps-replace.md` — 1 file changed |

## 2. Test first — the measured RED

`6d4fff3a` added the tests alone, before the shader or the selection functions existed:

- Host test (runnable on Linux):
  ```
  $ cargo test --locked -p larp-shader --test shadow_ps_probe
  error: couldn't read `crates/larp-shader/tests/../../../shaders/replace/4a399c417a239bc8.pixel.hlsl`: No such file or directory (os error 2)
   --> crates/larp-shader/tests/shadow_ps_probe.rs:5:21
  error: could not compile `larp-shader` (test "shadow_ps_probe") due to 1 previous error
  exit 101
  ```
- Windows unit tests (in `larp-gpu/src/shader_replace.rs`, `probe_tests`): they cannot run on Linux
  (`larp-gpu` is built for the Windows target only), so their RED was not executed; its predicted
  shape at `6d4fff3a` is `error[E0432]: unresolved imports super::SHADOW_PS_PROBE,
  super::replacement_selected` in the test module. Their compile shape is checked by
  `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` green below; execution
  is owed to the Wine gate.

After the production commit, the host tests are green: `3 passed; 0 failed` (the three pins:
measurement-only/not-a-fix labels and the switch name; the translated signature's semantics,
centroid position, two `nointerpolation` inputs and no `TEXCOORD0`; no sampling/load/discard/material
work and depth from `SV_Position.z`).

## 3. What changed

- **`shaders/replace/4a399c417a239bc8.pixel.hlsl`** (new): well-labelled measurement-only pixel
  probe. Declares the translated input/output structs, sums only the translation's read components
  into `SV_Target0`, writes `SV_Position.z` to `SV_DepthGreaterEqual`, binds nothing. Header states
  measurement-only, not a fix, likely broken shadow picture while on, the selecting switch, and the
  interface part for part.
- **`crates/larp-gpu/src/shader_replace.rs`**: `SHADOW_PS_PROBE = ("4a399c417a239bc8", "pixel")`;
  pure `replacement_selected(hash, stage, probe_on)`; `apply()` looks up the file first, then for
  this program reads `larp_core::switch::on("LARP_SHADOW_PS_PROBE")`; off skips the replacement with
  the INFO line above (translation used); on proceeds through the normal binding checks and swap.
  `probe_tests` pin the on/off selection for its own program and that every other program is
  selected with the switch off.
- **`crates/larp-gpu/src/pipeline/manifest.rs`**: `LARP_SHADOW_PS_PROBE` in `DESCRIPTION_INPUTS`
  (reason: the replacement is a blob name's `code` part) and in `CODE_READS` (sorted, between
  `LARP_SHADER_SAVE` and `LARP_SHARPENING`).
- **`docs/environment-variables.md`**: the `LARP_SHADOW_PS_PROBE` row (values, default off,
  measurement-only warning, what breaks, A/B reading, warm-manifest identity, `LARP_SHADER_REPLACE=0`).
- **`shaders/replace/README.md`**: one paragraph naming the file as the exception (measurement-only,
  switch-gated, breaks the shadow picture).
- **`crates/larp-shader/tests/shadow_ps_probe.rs`** (new): the host test pinning the labels,
  signature semantics and absence of pixel work.

## 4. The dense A/B for the owner (what to run and read)

Arm (same dense spot, same binary, in addition to the usual instruments):

```
LARP_SHADOW_PS_PROBE=1 LARP_PASS_NAME=1 LARP_CARD_TIMES=1
```

(Optionally `LARP_PASS_COUNTS=1` for the parallel counts; it is not needed for this split.)

Baseline: `dense-profile-1` (`bec81250`, binary `34387767…`): the pair `vertex 5d627391703fcb4c +
pixel 4a399c417a239bc8` is **12.24 ms a frame median** across the four pipeline keys
`336dd8e0`, `180abb3d`, `c47b8254`, `30d905f9` (last line 5.343 + 5.123 + 2.983 + 0.640 ms), at a
dense-window median frame of 42.15 ms.

Read:

1. **The log proves the arm took.** On: one `shader replaced` line for
   `hash=4a399c417a239bc8 stage=pixel` with `file=…4a399c417a239bc8.pixel.dxil size=3316` and the
   translation's interface; on a run with the switch off the line is `shader replacement skipped:
   measurement-only probe …`. If the on arm lacks `shader replaced`, the file/folder was not seen
   (`shaders/replace` is the default source, compiled to `target/shader-replace` or the
   distribution's `shader-replace`), and the comparison is void. The switch is a description input,
   so the on arm starts a new warm manifest identity and re-describes pipelines once; that is
   expected, not the measurement.
2. **Pair ms at the dense spot, same four keys.** Sum the four `LARP_PASS_NAME` pair lines
   (card-times / pass-line ms, same spot and draw window as `dense-profile-1`). **PS share = the
   drop from 12.24 ms**: `12.24 − pair_ms(on)` (if the spot's frame moved, report the pair's share
   of the frame as well and the draw count).
3. **Interpretation (from the audit's action 1):** a drop of most of 12.24 ms means the pixel
   stage's sampling/alpha-test/depth-export arithmetic owns the pair; a drop under ~2 ms means the
   43 KB vertex stage (1,026 calls, 193 raw loads, 23 heap handles) / raster / overdraw owns it and
   PS optimisation (T30-5/T30-16) is the wrong first lever. A drop near zero with `shader replaced`
   in the log is itself a reading: the pixel shader's work is not the pair's cost on this card.
4. **Caveat:** while the arm is on the shadow picture will likely be wrong (no discard; depth =
   position z). It is a timing arm only. Compare picture only between the two baseline runs, never
   against the on arm.

## 5. Gates, as measured

From the worktree root with the brief's environment (`CC_x86_64_pc_windows_msvc`,
`CXX_x86_64_pc_windows_msvc`, `AR_x86_64_pc_windows_msvc`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER`,
`LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`); the active-unit list was empty before every cargo
command. The first Windows pass ran at `ed428174`; after the verifier fix `edc0ed75` every gate was
re-run (incremental warm times shown).

| gate | result |
|---|---|
| `cargo test --locked -p larp-shader --test shadow_ps_probe` (host) | exit 0, `4 passed; 0 failed` |
| `cargo test --locked -p larp-shader` (host, all targets) | exit 0; `102 passed; 0 failed; 4 ignored` lib, probe 4, `sources` 1, all integration targets green |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings; `Finished dev profile … in 3m 57s` cold at `ed428174`, re-run exit 0 in 0.94s at `edc0ed75` |
| the same with `--features diagnostics` | exit 0, 0 warnings; 37.82s at `ed428174`, re-run exit 0 in 0.67s at `edc0ed75` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings; 1m 21s at `ed428174`, re-run exit 0 in 0.04s at `edc0ed75` |
| the same with `--features diagnostics` | exit 0, 0 warnings; 42.73s at `ed428174`, re-run exit 0 in 0.04s at `edc0ed75` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 OK |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 |
| replacement build pickup | `apps/larp/build.rs` compiled the source through dxc: `target/shader-replace/4a399c417a239bc8.pixel.dxil` 3,316 bytes and `target/shader-replace/heap-2097152/4a399c417a239bc8.pixel.dxil` 3,316 bytes (16:52); 89 base and 89 wide containers, so `missing_wide_variants()` reads **0** |
| interface match | dxc `ps_6_6` output (both `-DLARP_VIEW_HEAP_SIZE=1000000u` and `2097152u`, byte-identical) parsed against the dumped translation `4a399c417a239bc8.pixel.dxil`: `ISG1` exact, `OSG1` exact, `PSV0` interpolation modes exact |

### Verifier fix — the wide heap variant (`edc0ed75`)

- **Defect found by the independent verifier**: the probe source had no
  `#include "view_heap_layout.hlsli"`, so `apps/larp/build.rs:193-199` emitted no `heap-2097152`
  wide variant for it. `shader_replace::read()` loads every file at `open()` (the switch gate is
  only in `apply()`), so `missing_wide_variants()` counted the probe = 1 on every run, switch on or
  off; `descriptor/host.rs::probe_view_limit` then chose `PORTABLE_VIEWS` (1,000,000) instead of
  `UNCAPPED_VIEWS` (1<<21) on a host where the uncapped heap fits (our AMD/RADV host), moving
  `set_view_heap_limit`, the translator clamp/cache key and the manifest identity — so the off arm
  was not master's run and the on-arm drop against `dense-profile-1`'s 12.24 ms was confounded. On
  the wide limit `pick_heap_variant` also returns `wide = None` and the probe would silently be
  dropped.
- **RED measured first** (`21e776cb`): the new host test
  `every_replacement_source_requests_the_wide_heap_variant` walks `shaders/replace/*.hlsl` and
  requires the exact trimmed include line the build keys the wide variant on; before the fix it
  failed on the probe: `.../4a399c417a239bc8.pixel.hlsl: no view_heap_layout.hlsli include, so the
  build emits no heap-2097152 wide variant (missing_wide_variants() counts it and the host view
  heap drops to 1,000,000 views)`, `test result: FAILED. 3 passed; 1 failed`, exit 101.
- **Fix** (`edc0ed75`): added the include (and a comment saying why it is there although its
  constants are unused). The header's unused constants are eliminated: dxc with
  `-DLARP_VIEW_HEAP_SIZE=1000000u` and `2097152u` both produce the same 3,316 bytes as before the
  fix, with the translated interface still exactly the translation's. The build now writes both
  containers, and `missing_wide_variants()` reads **0** with the probe present (both arms run at
  master's view-heap limit).

## 6. What could not be verified (owed to the Wine gate / owner)

- **The `larp-gpu` unit tests were not executed** on Linux (Windows-only crate; no Wine run allowed
  here). They compile in both Windows arms; running them is owed to the Wine gate. The
  `shadow_replace` selection call site in `apply` is covered by the Windows compile and the host
  pins, not by an executed host test.
- **No host pipeline or D3D12 pipeline creation was exercised** with the replacement container; the
  container's interface was compared by parsing dxc's output against the translation's, not by
  making a PSO. A dense run with the switch on proves the pipeline creates and logs
  `shader replaced`; a refusal would show as `shader replacement refused` and the translation would
  run instead (no pair drop).
- **The dense A/B itself is the owner's**: this lane only supplies the arm and the reading recipe
  above. No game run, no Wine, no Windows test binary was launched.
