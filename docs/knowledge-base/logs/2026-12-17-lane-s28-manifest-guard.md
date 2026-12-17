# Lane s28-manifest-guard — the manifest guard sees the switches the crates read (register S28)

Branch `lane/s28-manifest-guard`, worktree `worktrees/s28-manifest-guard`, from master `107f1a2d`.
The item is **row S28 of the work register** ([`work-register-2026-12-13.md`](../work-register-2026-12-13.md)):
`every_switch_our_launchers_export_is_classified` in `crates/larp-gpu/src/pipeline/manifest.rs` scans only
what `play.sh` and `linux/run.sh` export, so a `LARP_` name the crates read and no launcher sets went
unclassified; extend the guard with a curated code-side list of the names the crates read, through the same
`unclassified()` net.

Nothing was launched: no game run, no Wine, no Windows test binary. The work register, `TODO.md` and the
tracker are untouched; nothing merged or pushed; no game data in any file here or in the diff. No cargo ran
while a `leotux*` unit was active — `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before the checks below. `crates/larp-shader` and `shader_cache.rs` are untouched.

## 0. What was wrong, in one paragraph

The launcher-side guard scanned the two scripts and nothing else. `LARP_PASS_NAME` and `LARP_ALIAS_SHARE`
were read by the crates, exported by no launcher, and in neither `RUNTIME_ONLY` nor `DESCRIPTION_INPUTS`, so
an A/B arm of either re-described the manifest (the cross-lane review, `ed8fa207`; both were added by hand).
Carrying the guard over to the code side found the rest of the same class: of the **229** `LARP_` names the
crates read, **144** were in neither list (corrected 2026-12-17 by the verifier's re-measurement: the
commit messages say 138; 144 = the 134 classed RUNTIME_ONLY + the 10 added to DESCRIPTION_INPUTS).

## 1. The code-side list: `CODE_READS`

A sorted, repeat-free list of **229** names in the test module, derived by grepping `crates/*/src` for
exact `"LARP_…"` string literals in non-test code (comments stripped, `#[cfg(test)]` items and
`_tests.rs` / `tests.rs` / `buffer_tests.rs` modules excluded). Exact literals only, so a `LARP_…` inside a
log message or a doc comment is not a read; a module's own env-name constant (`LARP_LANGUAGE`,
`LARP_RELAUNCHED_FROM`), a settings table's `env` / `first` entry (`larp-game`'s `SETTINGS`, `larp-hle`'s
`STARTS`) and the dynamic `LARP_PANEL_*` lookup (`overlay/panels.rs`) are included. The derivation finds
235 names; left out are the three prefix strings (`RUNTIME_ONLY_PREFIXES`), the two launcher-only names the
crates never read (`LARP_KEEP_GRAPHICS_PIPELINES`, `LARP_RUN_NAME`), and the compile-time
`option_env!("LARP_BUILD")` — leaving 229, equal to `CODE_READS` in name and order.

Two tests were added, beside the launcher test:

- `every_switch_the_crates_read_is_classified` — funnels `CODE_READS` through the same `unclassified()`
  net; a name in neither `RUNTIME_ONLY` (or a prefix) nor `DESCRIPTION_INPUTS` fails it, listing the names.
- `the_code_side_list_names_the_known_reads` — pins that `CODE_READS` holds `LARP_PASS_NAME`,
  `LARP_ALIAS_SHARE`, `LARP_SHADER_OPT`, `LARP_SHADER_REPLACE` and `LARP_NVIDIA_SHADOW_REPLACE`; that it
  has at least 200 names, every entry a `LARP_` name, sorted and without repeats.

The net's own self-check in both guard tests now asks about the made-up `LARP_NOT_CLASSIFIED` (it was
`LARP_SHADER_OPT`, which this branch classifies as a description input).

## 2. The classification

**134 names join `RUNTIME_ONLY`** (81 → 215 entries), in six commented groups:

| group | n | names |
|---|---|---|
| diagnostics, capture, recording and the checks | 47 | `LARP_AFTERMATH`, `LARP_AFTERMATH_PATH`, `LARP_ALIAS_POOL_DUMP`, `LARP_ASK_WHY`, `LARP_CAPTURE`, `LARP_CAPTURE_FRAMES`, `LARP_CAPTURE_WORLD`, `LARP_CAPTURE_WORLD_EVERY`, `LARP_D3D12_DEBUG`, `LARP_D3D12_DRED`, `LARP_D3D12_GBV`, `LARP_DSTORAGE_CACHE_CHECK`, `LARP_DUMP_DRAW_BYTES`, `LARP_DUMP_TARGETS`, `LARP_DXIL`, `LARP_FEED_DROP`, `LARP_GPU_TIMING`, `LARP_GUARD_HOT`, `LARP_HEAP_CHECK`, `LARP_KEPT_CHECK`, `LARP_NAME_OBJECTS`, `LARP_NOTE_BUFFERS`, `LARP_PIX`, `LARP_PIX_MARKERS`, `LARP_RECORD`, `LARP_RECORD_BACKLOG_MB`, `LARP_RECORD_CHUNK_MB`, `LARP_RECORD_CONSTANTS`, `LARP_RECORD_COPIES`, `LARP_RECORD_CROP`, `LARP_RECORD_DEPTH`, `LARP_RECORD_FIRST`, `LARP_RECORD_FLASH`, `LARP_RECORD_POOL_MB`, `LARP_RECORD_RING_MB`, `LARP_RECORD_TOGGLE_GB`, `LARP_SHADER_NAMES`, `LARP_STACKS`, `LARP_STACKS_AT_KILL`, `LARP_STREAMED_FINAL_CHECK`, `LARP_VOICE_LOG`, `LARP_WARP`, `LARP_WATCH_PICKS`, `LARP_WCHEAP_FINAL_CHECK`, `LARP_WRITERS`, `LARP_XMA_DUMP`, `LARP_XMA_PRIORITY` |
| host allocator, descriptor, queue and ray-tracing knobs | 21 | `LARP_ALLOW_NO_RT`, `LARP_BCPACK_OLD_BC7`, `LARP_BYTE_VIEWS`, `LARP_CARD_BUFFERS_PLACED`, `LARP_EVEN_PACING`, `LARP_FAST_HEAP_TABLES`, `LARP_HEAP_COALESCE`, `LARP_MEMORY_ORPHANS`, `LARP_ONE_QUEUE`, `LARP_OPT_COPY_BATCH`, `LARP_OPT_LIST_REUSE`, `LARP_OPT_RELEASE_HELD`, `LARP_OPT_VIEW_MIRROR`, `LARP_OWNERLESS_VIEWS`, `LARP_REFLEX_SLEEP`, `LARP_RESIDENCY_PRIORITY`, `LARP_RT_POSITIONS_MB`, `LARP_RT_WHOLE`, `LARP_TEXTURE_AT_CACHE`, `LARP_TILES_AFTER_COPIES`, `LARP_WINE_NO_SPARSE` |
| presentation's other names (HDR, window, upscalers, menu picture rows) | 29 | `LARP_BORDERLESS_COMPOSED`, `LARP_BORDERLESS_EXACT`, `LARP_CVV`, `LARP_DARK_TITLE`, `LARP_DLSS_JITTER`, `LARP_DLSS_LOG`, `LARP_DLSS_PRESET`, `LARP_EXPERIMENTAL_VIRTUAL_HUD`, `LARP_EXPOSURE`, `LARP_FG_HUDLESS`, `LARP_FG_PACE_MADE`, `LARP_FIRST_PERSON`, `LARP_FSR_AUTO_EXPOSURE`, `LARP_FSR_PRE_EXPOSURE`, `LARP_HDR`, `LARP_HDR_MAX_NITS`, `LARP_HDR_PAPER_WHITE`, `LARP_HUD_PLACEMENT`, `LARP_HUD_SCALE`, `LARP_LANGUAGE`, `LARP_MVFG_OFF`, `LARP_NATIVE_OUTPUT`, `LARP_NATIVE_SIZE`, `LARP_NO_TEARING`, `LARP_SHARPENING`, `LARP_SL_BUFFERS`, `LARP_STREAMLINE_LOG`, `LARP_STREAMLINE_VERIFY`, `LARP_TEXTURE_DETAIL` |
| emulated console software (input, audio, lifecycle, waits, trainer, memory) | 27 | `LARP_ADS_SENS`, `LARP_CORES`, `LARP_DS_TOUCHPAD`, `LARP_DS_TRIGGER_RUMBLE`, `LARP_DUALSENSE`, `LARP_FLIGHT_MOUSE`, `LARP_IME_DETACH`, `LARP_KEYBOARD_DRIVING`, `LARP_LMB_MELEE`, `LARP_MAP_DRAG_INVERT`, `LARP_MAP_DRAG_SENS`, `LARP_MAP_MOUSE`, `LARP_MAP_WHEEL_INVERT`, `LARP_MOUSE_CAMERA`, `LARP_MOUSE_CAMERA_SENS`, `LARP_RELAUNCHED_FROM`, `LARP_SKIP_BINK`, `LARP_SKIP_INTRO`, `LARP_SKIP_NULL_CHAIN`, `LARP_SKIP_NULL_VTABLE`, `LARP_SKIP_SMALL_WRITE`, `LARP_STICK_DRAG_RANGE`, `LARP_TITLE_MEMORY`, `LARP_TRAINER`, `LARP_WAIT_SPIN_US`, `LARP_WALK_KEY`, `LARP_WALK_SCALE` |
| paths | 7 | `LARP_CONTROLS_INI`, `LARP_DITTOSR_PATH`, `LARP_FSR_PATH`, `LARP_GAME_DIR`, `LARP_INPUT_SCRIPT`, `LARP_SDL_PATH`, `LARP_STREAMLINE_DIR` |
| creations passed over | 3 | `LARP_AMD_GLASS_PREPASS`, `LARP_LEAVE_OUT`, `LARP_SKIP_PIPELINES` |


**10 names join `DESCRIPTION_INPUTS`** (1 → 11 entries), each with its reason in code:

- the six `larp_shader::SWITCHES` — `LARP_AMD_SPLIT_JOINS`, `LARP_LOOP_REPORT`, `LARP_MESH_EDGE_FLAGS`,
  `LARP_NO_LIVE_QUADS`, `LARP_SHADER_LOOP_LIMIT`, `LARP_SHADER_OPT` (translation inputs; the translation
  settings hash every `SWITCHES` name);
- `LARP_NVIDIA_SHADOW_REPLACE` (chooses or skips the shadow shader's replacement variant — a name's `code`
  part);
- `LARP_PIPELINE_BLOBS` (the blobs' own switch: off, no pipeline is read by or written to its blob; the
  existing `description_inputs()` already pinned it as an identity input);
- `LARP_FG_BACKEND` and `LARP_MFG_UNLOCKER` (the two settings-menu start options `larp-hle`'s
  `every_start_variable_is_classified_for_the_warm_manifest` pins in the identity — a pipeline of the
  layer's depends on them).

Borderline calls, said plainly: `LARP_AMD_GLASS_PREPASS`, `LARP_LEAVE_OUT` and `LARP_SKIP_PIPELINES` only
pass a creation over, so no name changes; `LARP_ALLOW_NO_RT` and `LARP_WARP` choose the device or let the
run go on, not what a pipeline is described as; `LARP_BYTE_VIEWS`, `LARP_BCPACK_OLD_BC7` and
`LARP_TEXTURE_DETAIL` change views, decoded texels and mip choice, none of the four parts; `LARP_HDR*`
changes the swap chain's colour space and the overlay, not a title pipeline's state text.

Docs updated in the same commit: the module doc, `RUNTIME_ONLY`'s doc and `DESCRIPTION_INPUTS`'s doc in
`manifest.rs`, and the `LARP_WARM_MANIFEST` row of `docs/environment-variables.md`.

## 3. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `dbecbb33` | `test(larp-gpu): the manifest guard sees the switches the crates read (register S28)` | 1 file (`crates/larp-gpu/src/pipeline/manifest.rs`), **292 insertions(+)** — `CODE_READS` and the two tests, no classification |
| `0f031265` | `fix(larp-gpu): classify the switches the crates read for the warm manifest (register S28)` | 2 files, **225 insertions(+), 21 deletions(-)** — `manifest.rs` 244 changed lines, `docs/environment-variables.md` 2; the 134 `RUNTIME_ONLY` entries in six groups, 10 `DESCRIPTION_INPUTS` entries, the docs, and the net self-check's made-up name |
| this file's commit | `docs(knowledge-base): the record for lane s28-manifest-guard` | 1 file, this record |

## 4. The RED, measured

`larp-gpu` has no host build and its test binary is a Windows one a lane may not run, so the guard tests
are exercised the way earlier lanes do it: a probe extracts the constants, the scan helpers and the three
guard tests out of `manifest.rs` **by text** (never retyped; `include_str!` of the worktree's `play.sh` and
`linux/run.sh`) and builds them with `rustc --test` on the host.

At `dbecbb33` (test only):

```
$ rustc --edition 2021 --test <scratch>/s28_probe.rs -o <scratch>/s28_probe && <scratch>/s28_probe --test-threads=1
running 3 tests
test every_switch_our_launchers_export_is_classified ... ok
test every_switch_the_crates_read_is_classified ... FAILED
test the_code_side_list_names_the_known_reads ... ok

thread 'every_switch_the_crates_read_is_classified' panicked at s28_probe.rs:508:9:
read by the crates and neither runtime-only nor asserted a description input — add it to RUNTIME_ONLY,
or to DESCRIPTION_INPUTS with the reason it changes what a pipeline is described as:
["LARP_ADS_SENS", "LARP_AFTERMATH", ... , "LARP_XMA_PRIORITY"]
test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

The panic listed **144** names — the 134 since classed RUNTIME_ONLY and the 10 since added to
DESCRIPTION_INPUTS (`LARP_NVIDIA_SHADOW_REPLACE` and `LARP_PIPELINE_BLOBS` were among the ten unclassified
at the RED because `unclassified()` does not consult `description_inputs()`'s hardcoded extend; the commit
message's 138 was a miscount the verifier's own probe found) — which is the exact failure the test commit's
message predicted (`138 of the 229`). `cargo check … --tests` at
`dbecbb33` is not a RED (the list is data), so the probe is the measured RED.

## 5. The GREEN

At `0f031265`, the same probe on the committed text:

```
running 3 tests
test every_switch_our_launchers_export_is_classified ... ok
test every_switch_the_crates_read_is_classified ... ok
test the_code_side_list_names_the_known_reads ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

A derivation check over the committed `CODE_READS`: 229 names, sorted, unique, every one a `LARP_` name;
`unclassified(CODE_READS)` is empty; `RUNTIME_ONLY` holds 215 unique names and `DESCRIPTION_INPUTS` 11
unique, upper-case, with non-empty reasons and not runtime-only.

## 6. Gates, as measured

Cross-compilation with the lane brief's environment, `CARGO_BUILD_JOBS=1 nice -n 19`, from the worktree.

| gate | result |
|---|---|
| `systemctl --user list-units 'leotux*' --state=active --no-legend` before the cargo run | empty, 0 units |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` at `0f031265` (plain) | **exit 0**, 0 warnings, `Finished dev profile … in 5m 42s` (cold) |
| the same with `--features diagnostics` | **exit 0**, 0 warnings, `Finished … in 1m 04s` |
| host probe at `dbecbb33` (§4) | 2 passed, **1 failed** — the 144-name signal (the RED) |
| host probe at `0f031265` (§5) | **3 passed, 0 failed** |
| `git diff --check` | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `tests/test_*.py`, one by one (11 files) | 11 of 11 OK |

## 7. What could not be verified

- **The crate's own test binary.** `larp-gpu` does not build on Linux and a lane may not run a Windows test
  binary; the two new tests live in its suite and are the orchestrator's Wine gate. The probe runs the
  tests' extracted text only, not the crate's build — its compile was checked by the two `cargo check` arms.
- **That an A/B arm now keeps the manifest.** The 134 runtime-only classifications are reading judgments
  against each name's read site (each site's own doc says what it changes), not a measured run: a two-start
  pair with, say, `LARP_AFTERMATH` or `LARP_DS_TOUCHPAD` differing would show `pipeline warm manifest:
  loaded … identity=<word>` unchanged across the pair, and no such run was taken here.
- **`LARP_FG_BACKEND` and `LARP_MFG_UNLOCKER` stay in the identity**, as `larp-hle`'s existing test requires;
  the probe does not run that crate's test, but `DESCRIPTION_INPUTS` keeps both non-runtime-only, so
  `keeps_warm_manifest` still answers false for them.
