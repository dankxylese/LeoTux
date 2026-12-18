# Lane s31-shader-opt — upstream shader picks 1–7 (fed s31)

Branch `lane/s31-shader-opt`, worktree `worktrees/s31-shader-opt`, cut from master
`7548613b`. Brief: `s31-shader-opt-brief.md` (outside the repo). Findings file updated
outside the repo at run-dirs/fleet/s31/s31-shader-opt-findings.md.

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh/linux/run.sh.
No game data, no keys. `docs/knowledge-base/TODO.md`, the work register and the tracker
are untouched; nothing merged or pushed. `crates/larp-shader/src/**` was edited by hand
only (no rustfmt run); the translator's source digest changed (Cache: FULL), so the first
launch re-keys the pipeline cache once.

All ports target this tree's base (larp 645cc19 plus the LeoTux delta). Upstream's
commits sit on later intermediate larp states: the HOIST/LICM/GUARDED optimizer bits,
`collect_extra_switches`/`SettingsKeyInputs`, the `shader_cache/tests.rs` and
tests/pipeline_sources.rs (upstream file, absent here) files, the newer `widen`/`widen_seeded` retry, and the
`coalesce_raw_loads` pass do not exist here. Each pick below records what was taken,
what was adapted and what was left out with evidence; nothing was guessed silently.

## 1. Commits

| SHA | Subject | Pick |
|---|---|---|
| `f08184c9` | cherry-pick(shader): order packed DXIL signature rows by name offset (upstream faf162a6, #273) | 2 |
| `a8a9b683` | cherry-pick(shader): opt-in native SM 6.2 FP16 lowering gated by startup probe (upstream 0a7a86bd, #232) | 1 |
| `57eed0df` | fix(gpu): cut direct dispatches to D3D12's 65,535 groups per dimension (upstream 441178b1, #286) | 7 |
| `02a8cc41` | cherry-pick(shader): fold scalar diamonds and sink cheap DXIL values on request (upstream 2e254adc, #224) | 3 |
| `3c4d6fea` | cherry-pick(shader): limit pixel helper operands to wave-minimum waterfalls (upstream 196630ef, #221) | 4 |
| `a97cf1c9` | cherry-pick(shader): opt-in multi-wave descriptor joins for three compute programs (upstream 143d75f3, #226) | 5 |
| `973da2a2` | cherry-pick(shader): opt-in LARP_SHADER_D2 mesh fence pruning (upstream d77e3a67, #222) | 6 (partial, blocked half) |

Picks were worked in the order 2, 1, 7, 3, 4, 5, 6 (pick 2 applied clean and gave a
verified base; 7 is 43 lines; 1 is the big one and its Windows check was run first).

## 2. Per pick

### Pick 2 — upstream faf162a6 (#273), applied clean

- 1/1 file (`crates/larp-shader/src/emit/container.rs`), 2/2 hunks, 1/1 test
  (`packed_signature_rows_follow_name_offsets_within_a_register`). No adaptation.

### Pick 1 — upstream 0a7a86bd (#232), hand port

- Taken:
  - `crates/larp-shader/src/emit/fp16_probe.rs` (new, 866 lines), verbatim; tests
    compile for the Windows target. Its `Host::warp_adapter` test helper was added
    `#[cfg(test)]` in `crates/larp-shader/src/emit/host.rs`.
  - `crates/larp-shader/src/emit/lower/fp16.rs` (new, 2291 lines): core 370 lines
    adapted to this tree (`float_mode.round16` -> `self.mode16`, our constant-widening
    `f16_to_f32` folded into the native method); GPU tests kept (Windows target check
    passes; they run only under the Wine gate).
  - `crates/larp-shader/src/emit/bitcode.rs`: `TypeDef::Half`, `Const::Half`,
    `Cast::FpTrunc`/`FpExt`, `PACKED_HALF_STEPS`, `half`/`i16`/`f16` builders, bitcode
    writer records, and the whole `packed_half` helper block (`half_k`,
    `same_pure_value`, `is_low_half`, `is_computed`, `packed_half`, `narrowed_with_nan`,
    `half_is_zero`, `emit_half_*`, `fold_half_mul_zero`, `i16_k`), plus a `Module::listing`
    test helper and the `half_k` test adapted to our module builder.
  - `crates/larp-shader/src/emit/bitcode/opt.rs`: `NATIVE_F16` (1024), `DEFAULT` (127),
    `ALL` includes both; `f16_to_f32`, `is_f16_snan`, `int_bits` visibility,
    `guard_folded_half_zeros`, `unpack_halves` wired into `optimise()`; half constants
    folded in the inline bitcast/compare fold (our tree has no `can_const_bitcast`);
    `Usage::native_16bit`; 4 upstream tests taken, `const_bitcast_rejects_*` adapted
    (no `can_const_bitcast`/`const_bitcast` methods here).
  - `crates/larp-shader/src/emit/lower.rs`: `half_phis`, `f16_narrow`/`f16_bits` native
    path, `half_result`/`packed_half_result` hooks, `write_half`/`valu16_op` hooks, the
    unified `f16_to_f32(V)` replaces the old `(block, h)` helper at all 11 call sites
    (plus `crates/larp-shader/src/emit/intersect.rs`), `host_native16`/
    `set_host_native16`/`with_host_native16`, the upstream `mad_mac_f16_tests` test
    adapted to this tree's `Lower::new` signature.
  - `crates/larp-shader/src/emit/mod.rs`: `fp16_probe` module, re-exports,
    `native_f16_asked`/`native_f16`/`with_shader_opt`, `parse_shader_opt` default now
    `DEFAULT` (127) while `ALL` is 1151.
  - `crates/larp-shader/src/emit/shader.rs`: `MIN_PRECISION`/`NATIVE_16BIT` flags, usage
    sync, SFI0 feature bit 0x4_0000; `LISTING` test hook; `raw_buffer_load_i32` test
    helper (gated `any(feature = "host", all(test, windows))`).
  - `crates/larp-shader/src/lib.rs`: sources and `LARP_HOST_NATIVE16` in `SWITCHES`.
  - `crates/larp-gpu/src/host.rs`: `native_16bit_supported`, `NATIVE_16BIT`,
    `native_16bit_ops`, `note_native_16bit` in `host()`, `native16_env_override`,
    `resolve_host_native16`, `should_probe_native16`, `apply_host_native16`,
    `probe_device_native16`; two tests taken. `larp_core::switch::asked` does not exist
    in this tree's `crates/larp-core/src/switch.rs`, so `native16_env_override` uses
    `larp_core::switch::word` (0/1/on/off/true/false/yes/no) and larp-core is untouched.
  - `crates/larp-gpu/src/lib.rs` re-exports; `crates/larp-gpu/Cargo.toml` enables the
    `host` feature of larp-shader for the normal dependency and drops the duplicate
    dev-dependency line.
  - `apps/larp/src/translate.rs`: probe + `LARP_HOST_NATIVE16=1` warning.
  - `crates/larp-gpu/src/shader_cache.rs` and `crates/larp-gpu/src/pipeline/manifest.rs`:
    `native_f16()` hashed as the typed state in `build()` and `translation_settings_for`;
    `LARP_HOST_NATIVE16` added to `SWITCHES`, `DESCRIPTION_INPUTS` and `CODE_READS`;
    `docs/environment-variables.md` rows updated.
- NOT taken, with reason:
  - The upstream hunks that sit on the absent HOIST/LICM/GUARDED bits (none are needed
    by the native-FP16 pass).
  - Upstream's `shader_cache/tests.rs` additions (`native_f16_changes_both_translation_digests`,
    typed-switch skip list) and the manifest `translation_keys_switch_and_host_matrix`
    probe: this tree's `shader_cache.rs` is the older single-hash `build()` (no
    `SettingsKeyInputs`, no `shader_cache/tests.rs`, no tests/pipeline_sources.rs (upstream file, absent here)), so
    those tests have no host API here. The typed hashing they prove is present in
    `build()`/`translation_settings_for`.
  - Should-probe and resolve unit tests are taken; the startup probe itself is not
    exercised on the host and is owed to the Wine gate.
  - `raw_buffer_load_i32` (probe/test helper) takes `_proven_in_bounds` but always goes
    through `Shader::op`'s UMin clamp; only the probe's own test shaders use it, with
    small offsets, so the emitted code is unchanged by that difference from upstream's
    `op_inner(..., !proven_in_bounds)`.
  - Note: the `buffer_tests` `ONE_AT_A_TIME` -> `host::GPU_TEST_LOCK` hunk was skipped
    in round 0 and adopted in the round-1 verification fix (`e9c3c2eb`, §4); it is the
    shared-lock unification, not an unrelated move. The a8a9b683 commit message's
    "LARP_NATIVE_HALF_OPS-style capability check from larp-amd" is loose wording: no
    `LARP_NATIVE_HALF_OPS` read exists; the check is upstream 0a7a86bd's
    `native_16bit_supported` (same `D3D12_OPTIONS4` query as larp-amd) with the
    `LARP_HOST_NATIVE16` override and no competing native-half path.
- Gate: default tests arm, diagnostics tests arm and bare lib arm all exit 0, 0 errors,
  0 warnings (commands in §3). `cargo test -p larp-shader --lib` host run: green.

### Pick 3 — upstream 2e254adc (#224), hand port

- Taken: `DIAMONDS` (2048) and `SINK` (4096) pass bits (DEFAULT stays 127, ALL 7295),
  `Tree::depths`/`Tree::common`, `dominates`, `movable_scalar` (with an inline Bin
  hoistability check because our tree has no `hoistable_index`), `fold_simple_diamonds`,
  `sink_to_lca`, wired at the end of `optimise()`; sampler-handle reuse in
  `crates/larp-shader/src/emit/shader.rs` (`sampler_handles` keyed by block, index and
  comparison kind); docs rows; 4 opt tests + 1 sampler test taken.
- NOT taken: the LICM descriptor-motion hunks (`can_hoist` changes,
  `uniform_descriptor_index`, `raw_srv_heap_handles`, `can_hoist(..., raw_srv)` call,
  `micro_licm_*` tests, `micro_validate_wave32_and_wave64`) — this tree has no LICM
  pass at all (base 645cc19). No effect on the diamond/sink/sampler paths.

### Pick 4 — upstream 196630ef (#221), hand port

- Taken: `shape(shape, result)` (own-bits from `own_bits.totals.contains(&result)`),
  `waterfall_minimum` proof, `helper_reads_own` on pixel `MinU` non-prefix reductions;
  the waterfall fixture and three tests adapted to our test helpers (no
  `lower_image_cs_with` refactor: a standalone `waterfall_program` was added; `dxil_pool`
  and `dxil_symbols` reused; validator call gated `cfg(windows)` because our
  `crates/larp-shader/src/emit/validator.rs` links Windows APIs unconditionally).
- Side fix required by the test and kept: `dxil_records`' value-id tracker
  (`crates/larp-shader/src/emit/lower.rs`) misclassified calls returning `void` as
  producing a value (it checked the function type's own void flag, not its return type)
  and omitted the `Half` type record; `inst` drifted after the first void call. Fixed
  with a function-type return map and the `Half` record; all existing dxil tests pass.

### Pick 5 — upstream 143d75f3 (#226), hand port

- Taken: `wide_joins_any_group(hash)` in `crates/larp-shader/src/emit/by_hash.rs`
  (three program hashes, `LARP_WIDE_JOINS_ANY_GROUP=1`, OnceLock), rules-digest tag 40 in
  `rules_for`, lower's `split_join` widenable condition admits a larger group when the
  predicate holds (plain-wave and control-flow checks unchanged), `SWITCHES` entry, docs
  row; shader cache `build()` and manifest `translation_settings_for` leave the raw value
  out of global settings (per-program rules digest keys it); manifest `RUNTIME_ONLY` +
  `CODE_READS`.
- Adapted test: `wide_joins_any_group_only_names_the_three_programs` (switch unset ->
  false). NOT taken: upstream's `buffer_tests` `wide_joins_any_group` process test and
  the `shader_cache/tests.rs` hunk — they need `WIDEN_PASSES`, `by_hash::static_rules_for`,
  `rules_for_with_code`, `ProgramFacts` and the typed-settings matrix, none of which
  exist in this tree. Also not taken: the newer `widen`/`widen_seeded` doc wording.

### Pick 6 — upstream d77e3a67 (#222), partial (see blocker)

- Taken: `crates/larp-shader/src/emit/bitcode/d2.rs` with the mesh fence half only
  (`is_tgsm`, `mesh_access`, `pass_barrier`) and its two upstream fence tests;
  `read_only_handle` in `opt.rs`; `optimise_shader(passes, mesh, d2)` with the
  `d2 && LOADS && mesh` gate (test `optimise` wrapper kept); `d2_stays_off_unless_the_switch_enables_it`
  test; `shader_d2()` in `emit/mod.rs` (parsed directly with `std::env`, because this
  tree's larp-shader has no larp-core dependency); `shader.rs` calls `optimise_shader`;
  `sources()` includes `emit/bitcode/d2.rs`; `SWITCHES`; shader cache and manifest hash
  `shader_d2()` and leave the raw switch out; manifest `RUNTIME_ONLY` + `CODE_READS`
  (sorted); docs row states the missing half.
- BLOCKED — the raw SRV widening half (`deschoist_merge_srv_loads`, `srv_load`,
  `cuts_segment`, `decompose_raw_offset`, `known_align`, `coalesce_handle_kind`,
  `CoalesceHandle`, and the `coalesce_raw_loads` call-site changes; upstream tests
  `scalar_coalescing_*`, `contiguous_vectors_*`, `descending_load_*`,
  `finished_dxil_respects_d2_switch_on_both_hosts`, `float_loads_rewrite_successor_uses_but_never_look_through_independent_clamps`,
  `unsafe_pairs_stay_apart`) cannot be ported here: this tree's
  `crates/larp-shader/src/emit/bitcode/opt.rs` has no `coalesce_raw_loads` pass and none
  of those helpers. Exact next step: port the upstream coalesce pass
  (`FixedFuncs`/`CoalesceHandle`/`coalesce_handle_kind`/`decompose_raw_offset`/`known_align`)
  first, then the d2.rs widening block and its tests. Only `pass_barrier` runs under
  `LARP_SHADER_D2=1`.

### Pick 7 — upstream 441178b1 (#286), hand port

- Taken: `clamp_direct_dispatch` in `crates/larp-gpu/src/draw.rs`, its call in
  `State::dispatch` with the one-shot warning, and the unit test. Adapted to our tree:
  our `draw.rs` `once!` macro and `p.name` exist; our tree had no `GBUFFER` test anchor,
  so the test lives at the end of the `draw.rs` tests module.

## 3. Gates and results

Toolchain and env exactly as the brief (cargo-xwin cache, `clang-cl-xwin`, `lld-link`,
`CARGO_BUILD_JOBS=1 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`), all in the
worktree:

- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` → exit 0,
  0 errors, 0 warnings.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics`
  → exit 0, 0 errors, 0 warnings.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare lib arm) →
  exit 0, 0 errors, 0 warnings.
- `cargo check --locked -p larp-shader --target x86_64-pc-windows-msvc --tests` → exit 0.
- `cargo check --locked -p larp-shader --features host --target x86_64-pc-windows-msvc`
  → exit 0.
- Host (`cargo test --locked -p larp-shader --lib`): 141 passed, 0 failed, 4 ignored
  after the round-1 fix (§4); 139 before it. Base was 120 passed / 4 ignored; round-0
  growth 1 (pick 2) + 6 (pick 1) + 5 (pick 3) + 3 (pick 4) + 1 (pick 5) + 3 (pick 6)
  = 19; round-1 added 2 net host tests (parse/d2 gate) after replacing the default-off
  d2 test. No warnings.
- `for t in tests/test_docs_*.py`: all exit 0; `python3 -I scripts/check_no_game_data.py`:
  exit 0.
- Not run (owed to the orchestrator): the Wine test binary (`larp_shader` tests, notably
  `emit::fp16_probe::tests` and `emit::lower::fp16::tests`, plus the Windows-only
  `buffer_tests`), an A/B run of `LARP_SHADER_OPT=1151` with a device that passes the
  probe and `LARP_WIDE_JOINS_ANY_GROUP=1` / `LARP_SHADER_D2=1`.

## 4. Round-1 verification fixes (verify-1.md)

Fresh-context verification round 1 returned FAIL on two substantive items (manifest
guard tests red; GPU test-lock split) plus test/doc findings. Fix commits on top of
`2ccce980`:

| SHA | What |
|---|---|
| `e9c3c2eb` | fix(shader): unify the GPU test locks on `host::GPU_TEST_LOCK` (upstream 0a7a86bd hunk; drops `ONE_AT_A_TIME` in `crates/larp-shader/src/emit/buffer_tests.rs`) |
| `4d374f00` | fix(gpu/pipeline): `description_inputs()` filters runtime-only translator switches, so `runtime_knobs_never_name_a_description_input` and `a_config_differing_only_by_a_description_input_gets_another_identity` are green on inspection |
| `1ec97106` | test(shader,gpu): mutation-catching tests — positive/negative `wide_joins_any_group` via a test-only override, `wide_joins_word` trimming, `shader_d2` parse + LOADS gate + `optimise_shader` mesh/d2 gate, child-process probes proving `native_f16()`/`shader_d2()` enter `translation_settings()` and `build()`, plus typed-only keying (raw `LARP_HOST_NATIVE16` no longer hashed alongside `native_f16()`) |
| `b24b754d` | docs(shader): cosmetic fixes — D2/WIDE_JOINS/HOST_NATIVE16 doc rows, `guard_folded_half_zeros` doc first line, `SWITCHES` sorted |

- Guard tests (`runtime_knobs_never_name_a_description_input`,
  `a_config_differing_only_by_a_description_input_gets_another_identity`) and the new
  child-process probe tests (`typed_identity_inputs_change_the_digest`,
  `typed_settings_change_the_build_key`) live in larp-gpu's Windows-only test binary:
  they are compiled by `cargo check --tests` (both arms) and are **owed to the Wine gate**
  to execute.
- Gates after the fix round: host `cargo test --locked -p larp-shader --lib` 141 passed /
  0 failed / 4 ignored, no warnings; `cargo check --locked -p larp --target
  x86_64-pc-windows-msvc --tests` (default and `--features diagnostics`) and the bare lib
  arm all exit 0, 0 errors, 0 warnings; `cargo check --locked -p larp-gpu --target
  x86_64-pc-windows-msvc --tests` (default and `--features diagnostics`) exit 0, 0
  errors, 0 warnings; `tests/test_docs_*.py` all exit 0; `scripts/check_no_game_data.py`
  exit 0.

## 5. Open questions and notes for the orchestrator

- `LARP_HOST_NATIVE16` is parsed with `larp_core::switch::word` in this tree (no
  `switch::asked`), so quoted values are not unquoted as upstream's `asked` would do;
  docs row says the switch words. If `asked` is later ported, this line can move to it.
- The translator's source digest changed with every pick: the first launch re-keys all
  shader-cache entries (run cost only).
- Pick 6's SRV widening half is the only unported behaviour; mesh fence pruning is behind
  `LARP_SHADER_D2=1` as upstream, default off, and only runs for mesh programs with
  `LOADS`.
- `NativeProgram`/`StageIo::Ps` in this tree has no `cb_shader_mask`, so the adapted
  waterfall fixture builds `StageIo::Ps` with the three fields this tree has.
- The Windows shader test binary will need `GPU_TEST_LOCK`-serialised runs under the
  orchestrator's Wine gate; the four fp16 GPU tests compare native and fallback code on
  the hardware adapter and WARP.
