# Lane s30-host-float — host float fast-paths behind `LARP_HOST_FLOAT` (T30-16)

Branch `lane/s30-host-float`, worktree `worktrees/s30-host-float`, cut from master `ef8c3c30`.
Brief: T30-16 first slice of the 30 fps plan — port the host-float fast-path family from larpcity
`6dfc156c` (re-apply of #484/#3059) and `236f4d10` (#3059, keep +0 for a zero factor of legacy
multiplies) into our translator, behind a documented switch, default off. The larp-amd scout report
(`2026-12-17-scout-larp-amd-prs-t30.md` row 1, `#1386`) measured the fast-math + plain legacy-mul
family on the same GPU class (RX 7900 XTX): **20.17 → 18.78 ms** (3 interleaved rounds, 4K, RT on),
pixel `1af4a50c7fb40c97` RGA **11,732 → 8,197 ops**; the larp scout (`2026-12-17-scout-larp-t30.md`
row 1) put the upstream port at 480 + 136/−59 lines, 9 files, strict `git apply` **CONFLICT**
(`manifest.rs:445`, `opt.rs:1353`) → hand port.

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` are untouched; nothing was merged,
pushed or rewritten; no game data or title/publisher name is in any file or commit. No cargo ran
while a `leotux*` unit was active (
`systemctl --user list-units 'leotux*' --state=active --no-legend | wc -l` = 0 before each check).
`crates/larp-shader/src/**/*.rs` and `shader_cache.rs` were edited without reformatting (LF kept).

## 1. What was taken, and what the port changed for this arm

### 1a. `crates/larp-shader/src/emit/lower.rs` — the three bits

The hand port is upstream `6dfc156c` plus `236f4d10`'s final form of `legacy_mul`:

- **bit 0 (`1`) — native FMax/FMin**: `max_min()` returns the raw `FMax`/`FMin` directly, skipping
  the 9-op `-0`/`+0` fix-up (upstream ported from longroad `630bdb4` / VIctory-RTX `7ef45ba4`).
  This ports `6dfc156c`'s gate; the unconditional exact `max_min` shortcuts that `eba0bf25` added
  and `236f4d10` still carries (identical operands, a non-zero non-subnormal constant, both
  operands provably non-negative — all cases where `-0`/`+0` cannot occur) are **not** ported:
  semantics match, only fewer optimisations without bit 0.
- **bit 1 (`2`) — `legacy_mul` with one never-zero factor**: with one factor proven
  `is_provably_nonzero_finite_f32` (normal constant or the range/recusion proof already in
  `opt.rs` from the #6284 port), only the other factor's zero compare is emitted; two dynamic
  operands stay on the two-compare baseline. The final `236f4d10` body also carries the
  `0 * constant = +0` fold and the both-finite-non-negative plain-`fmul` shortcut that arrived
  through the intervening `eba0bf25`; both helpers (`float_k`, `is_provably_finite_f32`,
  `is_provably_nonneg_f32`, `is_provably_nonzero_finite_f32`) were already in our `opt.rs`.
  **Signed zero is preserved**: a compare is dropped only for a factor that is *never* zero, never
  merely finite — `-3 * 0` and `5 * -0` are -0 as plain products and +0 as legacy products.
- **bit 2 (`4`) — `med3` clamp**: `med3(x, lo_const, hi_const)` with two non-NaN constants in any
  of the three source positions becomes `FMin(FMax(x, lo), hi)`; a NaN constant or three dynamic
  operands falls back to the baseline lowering.

### 1b. `opt.rs` — no production delta was needed (the IR side is already here)

The task named `emit/bitcode/opt.rs` as the target, but upstream's `236f4d10` opt.rs delta is a
*removal* of the `host_fast` gate from the legacy-mul select fold: its final rule — drop a compare
only for a never-zero factor, keep both selects for finite signed factors, independent of
`LARP_HOST_FLOAT` — is exactly what our tree already carries from the cherry-picked `cdcd5880`
(#6284, `740fb04d`), the later upstream commit that supersedes it. This was checked hunk by hunk
and pinned by adding `236f4d10`'s IR test `legacy_mul_selects_of_signed_finite_factors_stay` to
`opt.rs` (it passes at bits 0, 2 and 7). The only `opt.rs` change in this lane is that test; the
production port therefore lives in `lower.rs`.

### 1c. `LARP_HOST_FLOAT` — words, default, and no vendor gate

Upstream's variable accepts (and this port keeps): trimmed, case-insensitive `0`/`off` → off;
`1`/`on` → `0b111`; any other value parsed as a **decimal** `u32` and masked with `0b111`
(so `2`, `4`, `7` select bits; `8` → `0`; `0x3`/`true`/`yes`/garbage → `0`). Unset/empty → `0`.
**Default is OFF** (bits 0/1/2 off; no vendor auto-enable), so the default translation's semantics
are master's until measured. The unconditional exact `legacy_mul` shortcuts in `236f4d10`'s final
body (`lower.rs:5595-5620`: the constant-zero fold, the both-finite-non-negative plain product and
the both-factors-proven-never-zero plain product) are not behind a bit and also run at default off;
they are bit-exact with master's 5-op legacy lowering, and under the default clean-up passes the
final DXIL matches master for the pinned fixture. With `LARP_SHADER_OPT=0` the lowerer's
unoptimised DXIL can differ from master (fewer compares, same result bits — the golden pin is for
the default passes).

**The NVIDIA-only auto-enable is deliberately not kept.** Upstream's `resolve_host_float_bits(raw,
is_nvidia)` returns `0` unless the DXGI adapter is one vendor's, with `LARP_HOST_NVIDIA` as a
CLI override. Our hosts are AMD/RADV; there is no vendor probe and no `LARP_HOST_NVIDIA` row: the
switch is the only gate and the way this GPU class turns the family on. `resolve_host_float_bits`
here takes only the raw bits and masks them; `host_float_bits()` reads the env once (`OnceLock`) and
returns the resolved bits.

### 1d. Cache key and warm manifest, and the retranslation consequence

Translated code changes whenever `LARP_HOST_FLOAT` is non-zero, and the translator's own source
hash changes unconditionally (lower.rs/mod.rs changed), so **every cached shader is invalidated
once on first launch of the new binary even with the switch off**, and retranslated (a translation
cost, not GPU cost). Changing the switch's value also changes the key:

- `LARP_HOST_FLOAT` joined `larp_shader::SWITCHES` (so the per-name switch scan hashes it in both
  `shader_cache::build` and the manifest's `translation_settings`);
- the **resolved bits** are also hashed explicitly in `shader_cache::build` and
  `manifest::translation_settings` (via `translation_settings_for(float_bits)`, matching upstream's
  explicit `float_bits.to_le_bytes()`), so `0`, `1` and `7` never share a cache entry or manifest;
  `1` and `on` both resolve to `7` but still differ in the `SWITCHES` name/value scan — over-
  conservative, never wrong;
- `manifest.rs`: `LARP_HOST_FLOAT` added to `DESCRIPTION_INPUTS` (with its reason) and to the
  code-side `CODE_READS` list (sorted); a test `a_host_float_mode_changes_the_translation_identity`
  pins 0 vs 1 vs 7. `docs/environment-variables.md` has its row (words, bits, non-exact
  signed-zero/legacy `+0` semantics note, no vendor gate, cache-key consequence).

## 2. Tests and the measured RED

### 2a. Test commit `73da6b15` — host RED, 15 errors

Tests added first, no implementation:

- `crates/larp-shader/src/emit/host_float_tests.rs` (**4** host-runnable tests over a tiny lowered
  console compute program): switch parse (unset/empty/words/case/whitespace/bitmask/out-of-range/
  non-decimal/invalid, `SWITCHES` membership); **default-off final DXIL (default passes) matches
  master** (FNV-1a of the DXIL for a fixture exercising max, min, both legacy-mul forms and med3 is
  pinned to `0xeeafe707aadb897b`, 2804 bytes, measured at master `ef8c3c30` before the change; with
  `LARP_SHADER_OPT=0` the unoptimised lowering can differ bit-exactly, see §1d); each bit
  changes only its own family (bit 0 max/min, bit 1 legacy_mul with a normal constant — seen with
  the clean-up passes off via a test-only `shader_opt` override, because #6284's FOLD already folds
  the constant compare under the default 127 — and bit 2 med3 in all three positions, with NaN
  and dynamic fallbacks); signed finite legacy-mul keeps its zero compares (not identical to plain
  `v_mul_f32` at bits 0/2/7; unchanged by bit 1 with passes off; constant factor still guarded on
  the dynamic side);
- `crates/larp-shader/src/emit/buffer_tests.rs` (**7** GPU/WARP tests, `cfg(windows)` — claims
  until the Wine gate): upstream's emitted-DXIL bit isolation, FMax/FMin edge cases, legacy_mul
  edge cases and constants, med3 permutations and signed zeros, all-mask combined cases, plus
  `236f4d10`'s `legacy_mul_of_zero_is_plus_zero_whatever_the_signs` and a test that the bits are
  not vendor-gated;
- `crates/larp-shader/src/emit/bitcode/opt.rs` (**1** IR test): `236f4d10`'s
  `legacy_mul_selects_of_signed_finite_factors_stay`.

Measured on the host (`cargo test --locked -p larp-shader --lib --no-run`), exit **101**, **15**
`E0425` errors: `lower::parse_host_float_bits` ×5, `lower::resolve_host_float_bits` ×3,
`lower::set_test_host_float_bits` ×5 (3 in `opt.rs`, 2 in `host_float_tests`),
`emit::set_test_shader_opt` ×2 — the exact failure the test commit predicts. (The Windows
`--tests` check additionally names the same missing items in the `cfg(windows)` GPU tests.)

### 2b. GREEN host tests, at `ebb625a0`

`cargo test --locked -p larp-shader --lib`:

```
test result: ok. 107 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 2.15s
```

`cargo test --locked -p larp-shader` also passed the integration tests (`fog_tile_bounds`,
`gfx10_decode`, `page_boundaries`, `shadow_ballot`, `shadow_tile_count`, `sources` — 1+4+1 in the
tail seen) and doc-tests (0): exit **0**.

### 2c. Mutations, each restored (`lower.rs` byte-identical afterwards)

| mutation in `lower.rs` | failing host tests |
|---|---|
| bit 0 always on (`& 1 != 0` → `true`) | **2 failed / 105 passed** — `default_off_output_is_identical_to_master`, `each_bit_only_changes_its_own_lowering` |
| bit 1 disabled (`& 2 != 0` → `false`) | **2 failed / 105 passed** — `each_bit_only_changes_its_own_lowering`, `signed_finite_legacy_mul_keeps_its_zero_compares` |
| bit 2 disabled (`& 4 != 0` → `false`) | **1 failed / 106 passed** — `each_bit_only_changes_its_own_lowering` |
| finite signed factors fold to plain `fmul` under bit 1 (the `236f4d10` bug) | **1 failed / 106 passed** — `signed_finite_legacy_mul_keeps_its_zero_compares` |
| `on` mapped to bit 0 only (`Some(0b111)` → `Some(0b001)`) | **1 failed / 106 passed** — `the_switch_parses_as_upstream_documents_it` |

## 3. Gates, as measured

Cross-compilation with the brief's xwin environment (`CARGO_BUILD_JOBS=1`, `nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root.

| gate (at `ebb625a0`, docs staged for the last row) | result |
|---|---|
| host `cargo test --locked -p larp-shader --lib` | **exit 0**, `107 passed; 0 failed; 4 ignored` (2.15s) |
| host `cargo test --locked -p larp-shader` (lib + integration + doc-tests) | **exit 0** |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, 0 warnings, `Finished … in 4m 09s` |
| the same with `--features diagnostics` | **exit 0**, 0 warnings, `Finished … in 37.76s` |
| `git diff --check` over the lane's commits | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `for t in tests/test_*.py; do python3 -I "$t"; done` (11 files, record present) | 11 of 11 exit 0 |

## 4. Dense-pass A/B that would accept the port

Both arms: launcher defaults, same route into the dense busy spot, `LARP_PASS_NAME=1
LARP_CARD_TIMES=1` (and `LARP_REFUSED_WRITE_REPORT=1` on a diagnostics build), ≥32 in-world samples,
both arms warmed to an equivalent cache state (the new binary retranslates once: warm it, or give
each arm the same first-launch cost; the switch also keys the cache, so switching it retranslates).

Reference: `dense-profile-1` (master `bec81250`, binary `34387767…`) at the same dense spot measured
the heavy pair vertex `5d627391703fcb4c` + pixel `4a399c417a239bc8` across four pipeline keys
(`336dd8e0`, `180abb3d`, `c47b8254`, `30d905f9`) at **12.24 ms a frame median** (max 23.2) — 29 % of
a 42.15 ms dense-window frame (dense window 16:03:26–16:25:06, 126 lines, ≥32 samples).

Accept when, at the same draws/topology:

- with `LARP_HOST_FLOAT=1` the dense pair's **sum of card ms a frame at the dense spot is below
  12.24 ms median**, and the overall median frame ms falls or at worst does not regress; the
  per-line pixel/vertex ms for `4a399c41…`/`5d627391…` and the refusal count (0) are recorded;
  upstream's same-card evidence for the family is 20.17 → 18.78 ms and RGA pixel `1af4a50c…`
  11,732 → 8,197 ops;
- picture is clean at the dense spot (the T30-3 depth/picture sample, including the shadow spot:
  no new squares, alternating columns, glow or glass artifacts);
- DXIL validators are clean and there are 0 refused writes (`LARP_REFUSED_WRITE_REPORT` counter 0),
  no new faults/hangs, DRED/breadcrumbs clean if the pass carries RT.

Bitmask falsifier if `=1` does not win or regresses: `LARP_HOST_FLOAT=0` vs `=1` vs `=2` vs `=4`
(single binary, switch-keyed cache warmed) isolates which family helps or hurts; the `=1` arm is the
upstream default arm and the one the report's RGA figure describes. Any pair-ms increase, picture
mismatch, refusal, or new fault rejects the port; the Wine gate's `larp-shader` test run is the
first execution of the Windows GPU tests added here.

## 5. What could not be verified

- **No Windows test binary ran** (hard rule): the 7 GPU/WARP `buffer_tests` cases and the manifest
  test `a_host_float_mode_changes_the_translation_identity` compile under the Windows `--tests`
  check but are owed to the orchestrator's Wine gate. The host `cargo test` ran the 4 host tests,
  the IR test and the rest of the suite on Linux.
- **No game run**: no dense A/B, no pair ms, no picture/shadow observation, no shader dump of
  `4a399c41…`. Upstream tested Windows AMD (and the larp-amd fork measured on the same GPU class,
  not under Proton); vkd3d-proton behaviour of the new DXIL forms is unmeasured.
- **opt.rs equivalence** is a reading, not a differential test: `236f4d10`'s opt.rs final rule is
  claimed equal to the `cdcd5880` cherry-pick already in our tree; a fresh-context verifier should
  re-read `opt.rs`'s `Op::Select` legacy-mul matcher against upstream `236f4d10`/`cdcd5880` and
  confirm the new IR test passes for the intended reasons (it does: 2 selects and ≥2 compares stay).
- **The lower.rs port** transcribes upstream `6dfc156c` + `236f4d10` (including the
  `0 * constant` and finite-nonneg `legacy_mul` shortcuts that `236f4d10`'s final body carried from
  `eba0bf25`), and adds `is_zero`/prover calls whose helpers in `opt.rs` came from the #6284
  prerequisite port rather than a fresh fuzz; the upstream GPU edge-case tests are the oracle.
- **The translated-code delta for the dense pixel program** (how many ops the three bits remove
  from `4a399c41…`) is not measured here; it needs the dumped `.cdxil` translated with the switch
  on/off (a host translation run), which the dense A/B's pair-ms answer subsumes at the GPU.
- **No `LARP_HOST_NVIDIA`** was added on purpose; confirming no launcher/docs/tests expect it in
  our tree (grep = 0) was read, not run.

## 6. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `73da6b15` | `test(larp-shader): host float fast-path tests (RED)` | 4 files, **784 insertions(+)** — `host_float_tests.rs` 352, `buffer_tests.rs` 384, `opt.rs` 46, `mod.rs` 2 |
| `fdcb121a` | `cherry-pick(shader): host float fast paths behind LARP_HOST_FLOAT (upstream 6dfc156c, 236f4d10, #484, #3059)` | 3 files, **141 insertions(+), 1 deletion(-)** — `lower.rs` 121, `mod.rs` 19/1, `lib.rs` 2 (SWITCHES + sources) |
| `ebb625a0` | `chore(gpu,docs): classify LARP_HOST_FLOAT for the shader cache and warm manifest (T30-16)` | 3 files, **31 insertions(+), 2 deletions(-)** — `manifest.rs` 26/1, `shader_cache.rs` 6/1, `docs/environment-variables.md` 1 |
| this page's commit | `docs(knowledge-base): the record for lane s30-host-float` | 1 file, this record |
| this follow-up commit | `docs: correct the LARP_HOST_FLOAT row and record wording (T30-16 follow-up)` | 2 files, **19 insertions(+), 6 deletions(-)** — `docs/environment-variables.md` 1/1, record wording 18/5 (`0 × Inf/NaN` caveat, default-off exactness, omitted `max_min` shortcuts) |
