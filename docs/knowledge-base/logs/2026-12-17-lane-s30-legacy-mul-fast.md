# Lane s30-legacy-mul-fast — `LARP_HOST_FLOAT` bit 3 plain `legacy_mul` (T30-20)

Branch `lane/s30-legacey-mul-fast`, worktree `worktrees/s30-legacey-mul-fast`, cut from master
`3eb86bec`. Brief: the post-f16 DXIL dig's cut 1
(`run-dirs/fleet/2026-12-17-dxil-profile-postf16-dig.md`): the dense shadow vertex program still
carries **330 `legacy_mul` guard selects** and 1,034 distinct guard nodes (408 `fcmp` + 296 `or` +
330 `select`) = **21.3 % of the VS, 13.0 % of the static pair**; `#6284` proved 0 of them. Cut 1 is
a new `LARP_HOST_FLOAT` bit lowering `legacy_mul` to the plain product, dropping the guard — the
fork fast-math form measured at 20.17 → 18.78 ms on the same GPU class (larp-amd #1386).

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` are untouched; nothing was merged,
pushed or rewritten; no game data or title/publisher name is in any file or commit. No cargo ran
while a `leotux*` unit was active (`systemctl --user list-units 'leotux*' --state=active
--no-legend` empty before every cargo command). `crates/larp-shader/src/**/*.rs` and
`shader_cache.rs` were edited without reformatting (LF kept).

## 1. What changed

### 1a. `lower.rs` — bit 3 (value `8`) in `legacy_mul`

`legacy_mul` now checks `host_float_bits() & 8 != 0` immediately after the `same_fsrc` plain-product
shortcut and **before** the constant-zero fold, the provable-finite/non-zero shortcuts, bit 1 and
the two zero compares: it returns `Bin::Mul(a, b)` directly, the same lowering `v_mul_f32` takes.
Every `legacy_mul` caller therefore gets the plain product: `v_mul_legacy_f32`, and the multiply
legs of `v_mac_legacy_f32` and `v_mad_legacy_f32`. Default is off (bit 3 clear), so the default
lowering stays master's byte for byte. The `same_fsrc` shortcut stays first (it is already the
plain product and gives identical bits for every value).

Because the check is before the constant-zero fold, `0.0 * x` under bit 3 is also a plain `fmul`
(not the lowered `+0` constant) — the shape the host test pins against `v_mul_f32`, and the reason
the `0 × Inf/NaN` caveat is not papered over.

**Exactness caveat (also in `docs/environment-variables.md`).** Bit 3 is **not bit-exact** with the
console legacy rule: plain `fmul` makes `0 × Inf` and `0 × NaN` NaN (console legacy gives `+0`),
and signed zero follows the product (`-3 × 0` and `5 × -0` are `-0`, not `+0`). Upstream's own
fast-math form. Bits 0..2 are unchanged and keep the console semantics; only bit 3 gives them up.

### 1b. `LARP_HOST_FLOAT` mask, words, and parse

- `resolve_host_float_bits` and the test override mask widen from `0b111` to **`0b1111`** (bits
  0..3). `host_float_bits()` returns the resolved low four bits.
- `parse_host_float_bits`: trimmed, case-insensitive `0`/`off` → `0`; **`1`/`on` → `0b111`**
  (unchanged); otherwise a **decimal or `0x`/`0X` hex bitmask masked to `0b1111`** (so `8`, `9`,
  `15`, `0x8`, `0Xf` work; `0x10` masks to 0; junk/`true`/`yes`/`-1`/bare hex → 0); unset/empty → 0.
  Hex acceptance follows the crate's other bitmask switches (`LARP_SHADER_OPT`), and the decimal
  words upstream took are unchanged.
- **Choice: `on` stays `0b111`, not `0b1111`.** `1`/`on` already means the three exact forms and
  is the value of the queued/measured dense arm (`dense-hostfloat-1` runs `LARP_HOST_FLOAT=1`);
  bit 3 is deliberately inexact, so it is asked for explicitly (`8`, or a mask such as `15` for all
  four). This keeps `=1`/`=on` semantics and cache identity stable across the new bit.
- `opt.rs` needed no production change: its legacy-mul select matcher only folds selects that
  exist; with bit 3 the lowerer emits no compares/selects for the legacy multiply, only the plain
  `Bin::Mul`. Its existing IR test still pins the signed-finite select rule for bits 0..2.

### 1c. Cache key / warm manifest consequence (verified by reading)

- `LARP_HOST_FLOAT` is already in `larp_shader::SWITCHES` (`crates/larp-shader/src/lib.rs`) and in
  `manifest.rs`'s `DESCRIPTION_INPUTS`; the per-name switch scan hashes the raw value in both
  `shader_cache::build` and `manifest::translation_settings`.
- The **resolved bits** are hashed explicitly too: `shader_cache::build` writes
  `larp_shader::emit::host_float_bits().to_le_bytes()`; `manifest::translation_settings` calls
  `translation_settings_for(host_float_bits())`, which writes `float_bits.to_le_bytes()`. With the
  mask widened, `8` now reaches both, so `0`, `7` (bits 0..2 / `on`) and `8` (bit 3) are distinct
  translation and warm-manifest identities; `15` (bit 3 plus bits 0..2) is distinct from `7`.
  `manifest.rs`'s `a_host_float_mode_changes_the_translation_identity` gained the `0 vs 0b1000` and
  `0b111 vs 0b1111` assertions, and the `DESCRIPTION_INPUTS` reason now names bit 3.
- The translator's own source hash changes unconditionally (`lower.rs` changed), so every cached
  shader is invalidated once on the first launch of the new binary even with the switch off, and
  retranslated (translation cost, not GPU cost). Changing the switch also retranslates.

## 2. Tests and the measured RED

### 2a. Test commit `ca787d20` — host RED, 3 failed / 1 passed

Tests added/changed first, no implementation:

- `crates/larp-shader/src/emit/host_float_tests.rs`:
  - parse/mask test: `8`→`0b1000`, `9`→`0b1001`, `10`/`12`/`14`/`15`→their masks, `0x8`/`0x9`/`0Xf`
    and whitespace hex, `0x10`→0; `on`/`1` still `0b111`; junk/`true`/`yes`/`0x`/`-1`/`3x` → 0;
    `resolve_host_float_bits(0b1000)`→`0b1000`, `(0b1111)`→`0b1111`, `(0b10000)`→0; `SWITCHES`
    membership;
  - emitter-shape: dynamic `v_mul_legacy_f32` at bit 3 is byte-identical to a plain `v_mul_f32`
    (default passes and `LARP_SHADER_OPT=0`), different from baseline; bitmask `15` also plain; with
    passes off the zero-constant `legacy_mul(0.0, v2)` equals plain `v_mul_f32(0.0, v2)` (baseline
    folding it to `+0` is pinned different); bits 0/1/2 and 7 still leave two dynamic operands at
    the guarded baseline; bit 3 does not touch FMax/FMin or med3;
  - signed finite factors: bits 0/2/7 keep the compares, bits 8/15 emit the plain product byte for
    byte; the one-constant-factor case at bit 3 equals plain `v_mul_f32`; all with passes off too;
  - default-off DXIL fixture still pinned to master (`0xeeafe707aadb897b`, 2804 bytes).
- `crates/larp-shader/src/emit/buffer_tests.rs` (Windows GPU/WARP, claim only): the vendor-gate test
  expects `resolve_host_float_bits(0b1000) == 0b1000` and `(0b1111) == 0b1111`.
- `crates/larp-gpu/src/pipeline/manifest.rs`: identity assertions for `0 vs 8` and `7 vs 15`.

Measured on the host before the production change
(`cargo test --locked -p larp-shader --lib host_float`, exit **101**, `1 passed; 3 failed`):

```
the_switch_parses_as_upstream_documents_it ... FAILED  (panicked at host_float_tests.rs:199:
  assertion left == right failed: "8"  left: 0  right: 8)
signed_finite_legacy_mul_keeps_its_zero_compares ... FAILED (panicked at :375: bits=8: bit 3 must
  emit the plain fmul for finite signed factors — left legacy != right plain bytes)
each_bit_only_changes_its_own_lowering ... FAILED (panicked at :279: bit 3 must drop the
  legacy_mul guards — left == right)
default_off_output_is_identical_to_master ... ok
```

That is the predicted RED: parse rejects `8` under the old `0b111` mask/parse, and `bits & 0b111`
in `host_float_bits()` makes `with_float_bits(8)` behave as 0, so both bit-3 emitter tests still
see the guarded baseline.

### 2b. GREEN host tests, at `f6840fff`

`cargo test --locked -p larp-shader` → exit **0**: lib `110 passed; 0 failed; 4 ignored`; integration
targets 3 + 2 + 0 + 1 + 4 + 4 + 1 passed; doc-tests 0. Filtered run `--lib host_float`: 4 passed.

### 2c. Mutations, each restored (`lower.rs` byte-identical afterwards)

| mutation in `lower.rs` | failing host tests (`--lib host_float`) |
|---|---|
| bit 3 disabled (`& 8 != 0` → `false`) | **2 failed / 2 passed** — `each_bit_only_changes_its_own_lowering`, `signed_finite_legacy_mul_keeps_its_zero_compares` |
| bit 3 always on (`& 8 != 0` → `true`) | **3 failed / 1 passed** — `default_off_output_is_identical_to_master`, `each_bit_only_changes_its_own_lowering`, `signed_finite_legacy_mul_keeps_its_zero_compares` |
| parse mask left at `0b111` (`parsed.map(|b| b & 0b111)`) | **1 failed / 3 passed** — `the_switch_parses_as_upstream_documents_it` |
| bit 3 check moved after the `is_zero` constant fold | **1 failed / 3 passed** — `each_bit_only_changes_its_own_lowering` (zero-factor plain-product assertion) |

## 3. Gates, as measured

Cross-compilation with the brief's xwin environment (`CARGO_BUILD_JOBS=1`, `nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root.

| gate (at `f6840fff`, record staged for the last two rows) | result |
|---|---|
| host `cargo test --locked -p larp-shader` (lib + integration + doc-tests) | **exit 0**, lib `110 passed; 0 failed; 4 ignored`; integration 15 passed total; doc 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, 0 warnings, `Finished dev profile … in 2m 56s` |
| the same with `--features diagnostics` | **exit 0**, 0 warnings, `Finished dev profile … in 33.62s` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` (11 files) | **11 of 11 exit 0** |
| `python3 -I scripts/check_no_game_data.py` | **exit 0** |
| `git diff --check` over the lane's commits | exit 0 |

## 4. Dense A/B that would accept bit 3

Both arms: same binary build (this lane), launcher defaults, same route into the dense busy spot,
`LARP_PASS_NAME=1 LARP_CARD_TIMES=1` (and `LARP_REFUSED_WRITE_REPORT=1` on a diagnostics build),
≥32 in-world samples, both arms warmed to an equivalent cache state. The new source digest
retranslates once on first launch and the switch keys the cache, so warm each arm or give each the
same first-launch cost. Primary arm: **`LARP_HOST_FLOAT=8`** (bit 3 only) vs **`LARP_HOST_FLOAT=0`**
(the `dense-verify-1` baseline); a later arm `=15` (bit 3 + bits 0..2) may be run beside `=7`.

Reference: `dense-verify-1` measured the heavy shadow-caster pair (vertex `5d627391703fcb4c` + pixel
`4a399c417a239bc8`) at **6.56 ms a frame median** across its pipeline keys (`336dd8e0`, `180abb3d`,
`c47b8254`, `30d905f9`). The post-f16 dig puts bit 3's target at **−1,034 VS guard nodes** (330
guard selects, 408 `fcmp`, 296 `or`; plus 318 guarded `fmul` now plain): VS 4,858 → ~3,824, static
pair 7,928 → ~6,894 (−13.0 %), PS unchanged. Static counts do not convert to ms; the dig's
`dense-probe-1` caveat says the whole 6.56 ms is the pixel stage once the probe pads it, and the
framegap is 9.4 ms between lists, so the reading that matters is the **un-probed** heavy pair at the
dense spot.

Accept when:

- with `LARP_HOST_FLOAT=8` the dense heavy pair's card ms a frame across the keys is **below
  `dense-verify-1`'s 6.56 ms median** (and no key regresses beyond noise), with the overall dense
  median frame ms flat or lower; record per-key pixel/vertex ms for both programs and the refusal
  count (0). If the predicted VS cut does not move the pair ms, the arm is rejected as no win;
- picture and shadows are identical to baseline at the dense spot (the T30-3 depth/picture sample,
  including the shadow spot: no new squares, alternating columns, glow or glass artifacts; watch
  shadow/edge pixels for NaN or sign-of-zero drift from `0 × Inf/NaN` / signed zero under bit 3);
- DXIL validators are clean on the translated programs, 0 refused writes, no new faults/hangs,
  DRED/breadcrumbs clean if the pass carries RT;
- static confirmation from the dump: translate the dense vertex `.cdxil` with `LARP_HOST_FLOAT=8`,
  `dxc -dumpbin` it and diff against the `0` translation — expect the 330 guard selects and ~1,034
  guard nodes gone and the 318 guarded `fmul` plain (VS 4,858 → ~3,824, pair 7,928 → ~6,894).

Any pair-ms increase, picture/shadow mismatch, validator rejection, refusal or new fault rejects
bit 3 for this lane; bit 3 stays default-off regardless.

## 5. What could not be verified

- **No Windows test binary ran** (hard rule): the `buffer_tests` expectation edit and the
  `manifest.rs` identity assertions compile under the Windows `--tests` check (both arms) but are
  owed to the orchestrator's Wine gate. No new GPU/WARP bit-3 test was added — the emitter shape is
  pinned by the host DXIL byte-equality tests (bit 3 vs plain `v_mul_f32`) and the WARP edge-case
  tests for bits 0..2 stay as they were (they deliberately exclude bit 3).
- **No game run**: no dense A/B, no pair ms, no picture/shadow observation, no shader dump of the
  dense vertex program translated with bit 3, no DXIL validator pass over it. The `-1,034` VS / pair
  figures are the dig's static prediction, not re-measured here.
- **`opt.rs` equivalence** is a reading, not a differential test: its select-fold matcher only acts
  on `Op::Select` guards; bit 3 emits none. A fresh-context verifier should confirm no pass
  re-introduces a guard or folds the plain product back, and that `lower.rs`'s bit 3 is checked
  before the constant-zero fold (the mutation table pins the latter).
- **Cache/warm-manifest behavior** was verified by reading `shader_cache::build`,
  `manifest::translation_settings` and `DESCRIPTION_INPUTS`, plus the compile-only manifest test;
  no actual cache/warm run was made (no game launch).

## 6. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `ca787d20` | `test(larp-shader): LARP_HOST_FLOAT bit 3 (plain legacy_mul) tests (RED)` | 3 files, **85 insertions(+), 18 deletions(-)** — `host_float_tests.rs` 96 changed, `buffer_tests.rs` 5/1, `manifest.rs` 2 |
| `be28efe9` | `feat(shader): LARP_HOST_FLOAT bit 3 lowers legacy_mul to the plain product` | 1 file, **26 insertions(+), 12 deletions(-)** — `lower.rs` |
| `f6840fff` | `docs(gpu): document and key LARP_HOST_FLOAT bit 3` | 2 files, **2 insertions(+), 2 deletions(-)** — `manifest.rs` 1/1, `docs/environment-variables.md` 1/1 |
| this page's commit | `docs(knowledge-base): the record for lane s30-legacy-mul-fast` | 1 file, this record |
