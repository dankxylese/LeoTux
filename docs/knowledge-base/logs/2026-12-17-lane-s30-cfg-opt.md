# Lane s30-cfg-opt — the first shader-optimiser slice: CFG simplification and legacy-multiply folding (T30-5)

Branch `lane/s30-cfg-opt`, worktree `worktrees/s30-cfg-opt`, cut from master `1f59bb53`.

Brief: T30-5 first slice — port the two untaken shader-optimiser picks from the 2026-12-17 scout
(`run-dirs/fleet/2026-12-17-scout-larp-t30.md`, rows 2 and 3):

- (a) `3cc15173` (#3758), CFG simplification (branch pruning, coalescing, trampoline threading);
- (b) `cdcd5880` (#6284), fold legacy multiplies while preserving signed zero.

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work register, the tracker and `performance.jsonl` are untouched; nothing was merged, pushed or
rewritten. No game data or title/publisher name is in any file or commit. Only
`crates/larp-shader/src/emit/bitcode/opt.rs` changed; no file was reformatted (LF kept). No cargo
ran while a `leotux*` unit was active — `systemctl --user list-units 'leotux*' --state=active
--no-legend` was empty (`| wc -l` = 0) before the cargo checks.

## 1. What was taken

### 1a. #3758 (`3cc15173`) — applies cleanly

`git apply --check` on our tree passed exactly as the scout reported; the upstream production diff
is `+1153/−14` in `opt.rs` including its test hunk, and our two commits split that into the tests
(`+708` lines) and the code (`+446/−14`, the scout's 1,153 minus the 707 test-hunk additions).

The pass runs **inside the existing FOLD/DEAD path**, with no new pass bit:

- `optimise()` computes `effects` once, then for up to 4 rounds does `merge` → `prune` →
  `drop_dead_insts` (when DEAD is set) → `simplify_cfg`, and runs a final DCE (plus the unused
  function/table drops) after the last CFG change.
- `simplify_cfg()` does: fold `CondBr(_, t, t)` → `Br(t)` when target phis agree; coalesce a
  single-predecessor unconditional chain `a: Br(b)` (merging phis through a `repl` map, rejecting
  phi-in-body chains); thread `Br` and safe `CondBr` arms through empty phi-free trampolines
  (cycles break at a representative self-loop); fold dead diamonds; reap dead trampolines and
  shorten surviving chains (phases 3A–3D); rewrite cond-br conditions and surviving phi/body
  operands through `repl`.
- `drop_dead()` becomes `drop_dead_insts(effects) -> Vec<bool>`, returning reachability and leaving
  function/table cleanup to `optimise()`.

### 1b. #6284 (`cdcd5880`) — hand port (upstream diff conflicts)

Upstream's patch does not apply: our `opt.rs` is byte-identical to `645cc19` (1,874 lines), while
at `cdcd5880`'s parent it is 10,768 lines. The legacy-mul select matcher sits on top of range
providers added after our base (`eba0bf25`), so the prerequisite pieces were hand-ported into
`opt.rs` (this also keeps the change to `opt.rs` alone, as upstream #6284's own diff is):

- **from upstream `cdcd5880^` `bitcode.rs` (introduced by `eba0bf25`)**: `float_k`,
  `known_u32_max`/`known_u32_max_inner`, `is_provably_nonzero_finite_f32`/`_rec`,
  `is_sample_cmp_call`, `min_val_f32`, `max_val_f32`, `max_abs_f32`,
  `fmax_operand_max_abs_f32`, `fmin_operand_max_abs_f32`, `is_provably_finite_f32`,
  `is_provably_nonneg_f32`;
- **from upstream `cdcd5880^` `opt.rs`**: `umin_args`, `is_undef`;
- **from `cdcd5880` itself**: `FloatNonNeg`, `ProofMemo`, `is_legacy_square`,
  `stable_square_input`/`stable_square_inst`, `is_pos_normal_f32_const`, `magnitude_ceiling`,
  `float_nonneg_info`/`_rec`/`_inst`, `legacy_product_is_exact`, `raw_load_mask`; and the
  half-finite and full `v_mul_legacy` matchers in `simplify()`'s `Op::Select` arm.

The matcher matches the two shapes our `lower.rs:5509` `legacy_mul` emits:
`select(fcmp oeq z, 0.0, fmul(a, b))` (half-finite, after a zero compare folds) and
`select(or(fcmp oeq a, 0.0, fcmp oeq b, 0.0), 0.0, fmul(a, b))` (full). `same_fsrc` short-circuits
the same-source case to plain `mul`, so the square proofs matter where CSE or other forms make
operands equal. It replaces the old finite+nonneg pair with `legacy_product_is_exact(ma, mb,
single_guard)`; the single-guard rule requires only the *other* factor to be finite, and clears a
comparison only when that factor is provably nonzero-finite. Signed-zero preservation is kept:
Saturate can keep `-0`, unsigned FDiv needs its bound < 2^126 and a normal positive divisor, FMin
cannot prove `nonneg_zero`, and `-0` / subnormal / Inf / NaN traps stay guarded.

Only test-API drift: our `shader.rs` predates `Shader::raw_buffer_load_i32`, so the test module
carries a local wrapper that emits the same `rawBufferLoad.i32` op. No production change was needed
outside `opt.rs`.

### Default opt bits and the cache key

Our bit layout in `opt.rs` is `DEAD=1`, `FOLD=2`, `REUSE=4`, `FACTS=8`, `LOADS=16`, `FIRST=32`,
`FIXED=64`; `MODULE = DEAD|FOLD|REUSE|FACTS|LOADS|FIXED = 95`, `ALL = MODULE|FIRST = 127`.
`emit::parse_shader_opt()` returns `ALL` when `LARP_SHADER_OPT` is unset or unreadable, so the
default is **127**. `simplify_cfg` runs inside the `passes & FOLD != 0` block (and after
`drop_dead_insts` when `DEAD` is also set), so **#3758 runs under the default 127**; the #6284
select folding runs under `passes & FOLD != 0` too. Both are off when FOLD is cleared (e.g.
`LARP_SHADER_OPT=0`, or `=1` for DEAD only), the existing escape hatch.

Both commits change translated DXIL, and `opt.rs` is listed in `larp_shader::sources()`, which
`shader_cache::build()` hashes with the cache key. So both changes change the translation cache key:
every cached shader is invalidated once on first launch of the new binary and retranslated (a
translation-time cost, not GPU cost); later launches hit the cache. `shader_opt()` stays 127 and no
new switch/env name is added, so no `SWITCHES` or manifest classification change is owed.

## 2. Tests and the measured RED

### 2a. #3758 tests — commit `0c081395` (RED)

18 upstream tests (not 11 as the commit message says — miscount; the count read from
`git show`/the file is 18: twelve `simplify_cfg_*` cases plus latch, unreachable-pred, dedicated
exit, shared-latch, final-DCE, single-pass, idempotence and cross-coalesce load-reuse tests) were
added alone. The measured host compile RED (captured on the combined test addition before the two
test commits were split; the 3 errors below are the #3758 part) was exit 101:

```
error[E0599]: no method named `simplify_cfg` found for struct `bitcode::Module`   (×3)
```

No `drop_dead_insts` error appears because the tests do not name it directly.

### 2b. #6284 tests — commit `009d33ac` (RED)

17 upstream tests (not 12 as that commit message says — miscount; 17 `#[test]`s in
`legacy_mul_fold_tests`), with only the `raw_buffer_load_i32` wrapper drift noted above. Measured
alone on top of #3758 (host `cargo test -p larp-shader --lib --no-run`), exit 101, 36 errors:

```
error[E0433]: cannot find type `ProofMemo` in this scope                    (×1)
error[E0599]: no method named `float_nonneg_info` ...                       (×17)
error[E0599]: no method named `float_nonneg_rec` ...                        (×1)
error[E0599]: no method named `is_legacy_square` ...                        (×10)
error[E0599]: no method named `legacy_product_is_exact` ...                 (×7)
```

The tests cover the bit-exact oracle under FTZ=0 and FTZ=1, undefined/raw-load-lane/square-input
stability, periodic/phi/select cycles, Saturate's signed zero, FDiv power-of-two bounds and
overflow/underflow guards, eleven positive folds, and thirteen unsafe traps that must keep their
guard.

### 2c. Mutation (scratch, restored)

Changing `is_legacy_square` from `a == b && self.stable_square_input(a, ...)` to `a == b` (dropping
the stable-input proof) makes **7 of the 17** new tests fail, including:

```
undef_uses_do_not_prove_a_square
undef_select_keeps_the_legacy_square_guard
only_defined_raw_load_lanes_prove_a_square
float_loads_and_arithmetic_require_defined_inputs_to_prove_a_square
shared_inputs_consume_one_proof_slot_per_instruction
phi_and_select_require_every_arm_and_cycles_do_not_prove_a_square
shifts_need_an_in_range_constant_count_for_a_stable_square
test result: FAILED. 10 passed; 7 failed
```

The file was restored byte-for-byte from the backup before the production commit; the working tree
is clean.

### 2d. GREEN

Host `cargo test -p larp-shader --lib` at `740fb04d`:

```
test result: ok. 100 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 1.92s
```

(65 original tests + 18 #3758 + 17 #6284; the 4 ignored are the existing ignored benchmarks, one of
which is in `opt.rs`.)

## 3. Gates, as measured

Cross-compilation from the worktree root with the brief's xwin environment, `CARGO_BUILD_JOBS=1
nice -n 19`; `systemctl --user list-units 'leotux*' --state=active --no-legend | wc -l` = 0.

| gate (at `740fb04d`) | result |
|---|---|
| host `cargo test -p larp-shader --lib` | **exit 0**, `100 passed; 0 failed; 4 ignored` (1.92s) |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, 0 warnings, cold `Finished … in 2m 46s`; warm re-run 0.40s |
| the same with `--features diagnostics` | **exit 0**, 0 warnings, `Finished … in 23.39s`; warm re-run 0.04s |
| `git diff --check` over the lane's commits | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `for t in tests/test_*.py; do python3 -I "$t"; done` (11 files, record staged) | 11 of 11 exit 0 |

## 4. Dense-pass A/B that would accept the pair

Both picks run under the launcher's default `LARP_SHADER_OPT=127`, so the acceptance arm is a
baseline-vs-branch pair on the same route into the dense busy spot, launcher defaults, with
`LARP_PASS_NAME=1 LARP_CARD_TIMES=1` (and `LARP_REFUSED_WRITE_REPORT=1` on a diagnostics build),
≥32 in-world samples, both arms on an equivalent cache state (the translator source hash changes,
so the first launch after a binary swap retranslates every shader once — warm it or give both arms
the same treatment before reading timings).

Accept when, at the same draws/topology:

- the pair of program lines falls or at worst does not regress: `pixel 4a399c417a239bc8` (the dense
  pass, 15.5 ms of 43.6 ms at `launcher-defaults-2`, 5.762 ms at `pass-name-1`) and its vertex
  program `vertex 5d627391703fcb4c` — fewer blocks/branches and folded legacy-multiply guards are
  the claim, and the overall median frame ms should not be worse;
- zero refused writes (`LARP_REFUSED_WRITE_REPORT` counter 0) and no new faults/hangs;
- shadows identical (shadow-spot before/after picture: no new squares, alternating columns or
  binding changes), and for #6284 the picture is clean on signed-zero cases (the T30-3 depth-pass
  picture check); DRED/breadcrumbs clean if the pass carries RT.

A single-binary falsifier (optional, isolates the optimiser-pass class rather than these two picks
alone) is `LARP_SHADER_OPT=127` vs `LARP_SHADER_OPT=1` (FOLD cleared, both passes off) on the same
route. Any pair-ms increase, shadow/picture mismatch, refusal, or new fault rejects the port; the
Wine gate's `larp-shader` test run is the first execution of these tests in the Windows build.

## 5. What could not be verified

- **No Windows test binary ran** (hard rule); the host `cargo test` ran the same test text on Linux,
  and the two `cargo check` arms compile the Windows test build. The orchestrator's Wine gate still
  owes running the suite in the Windows target.
- **No game run**: no dense A/B, no pair ms, no shadow or picture observation, no shader dump of
  `4a399c41…`.
- **The prerequisite range-prover port** (`float_k`, `known_u32_max`, `min_*`/`max_*`,
  `is_provably_*`) is a transcription from upstream `cdcd5880^` into `opt.rs`, not independently
  fuzzed beyond the upstream tests and the oracle; a fresh-context verifier should read the
  transcription and the select-matcher placement (especially the `single` guard argument and
  `saturate`/FDiv signed-zero conditions).
- **The translated-code delta's size** (how many blocks/branches/multiply guards the dense shader
  actually loses) is not measured; it needs T30-1's shader dump or a host translation run of that
  program, and the dense A/B above is the GPU-cost answer.

## 6. Commits

Counts read from `git show --stat` at the commits.

| sha | subject | files and counts |
|---|---|---|
| `0c081395` | `test(larp-shader): CFG simplification tests (RED)` | 1 file (`crates/larp-shader/src/emit/bitcode/opt.rs`), **708 insertions(+)** — 18 upstream tests |
| `aac00642` | `cherry-pick(shader): add CFG simplification pass (branch pruning, coalescing, trampoline threading) (upstream 3cc15173, #3758)` | 1 file, **446 insertions(+), 14 deletions(-)** — `simplify_cfg`, `optimise` wiring, `drop_dead_insts` |
| `009d33ac` | `test(larp-shader): legacy-multiply folding tests (RED)` | 1 file, **717 insertions(+)** — 17 upstream tests with the raw-load wrapper |
| `740fb04d` | `cherry-pick(shader): fold legacy multiplies while preserving signed zero (upstream cdcd5880, #6284)` | 1 file, **1529 insertions(+), 1 deletion(-)** — prerequisite provers + matcher + `legacy_product_is_exact` |
| this page's commit | `docs(knowledge-base): the record for lane s30-cfg-opt` | 1 file, this record |
