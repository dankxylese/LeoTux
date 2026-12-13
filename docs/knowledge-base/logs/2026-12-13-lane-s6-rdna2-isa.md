# Lane s6-rdna2-isa — four RDNA 2 ISA translator fixes, the host's own ISA

Branch `lane/s6-rdna2-isa`, worktree `worktrees/s6-rdna2-isa`, cut from master `c0940b50`. Seven commits:
the tests alone (measured RED), one per fix, the masks and the level query's coordinates pinned (after the
verifier found those two holes), and this record. Port of upstream `d09d7bbb` (#2095), hand-fitted — this
tree's `crates/larp-shader/src/emit/lower.rs` has drifted (17.0k lines against upstream's 21.6k at that
commit), and one of the four hunks needed the `src`/`src_bits` split that upstream had already made.

Why this lane and this host: the box has an RDNA 2 card (RX 7800 XT, RADV), so the ISA these four hunks
are about is the one the translations run on. None of the four is a crash. Each is a silent wrong value —
a face lit slightly off, a light index one texel over, an interpolated half that is not the console's
bits — the class of thing that gets blamed on the replacement shaders.

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was active, no
game data or shader disassembly was read into anything, nothing merged or pushed, and `AGENTS.md`,
`TODO.md`, the register and the tracker are untouched — this record is the text the register gets instead.

## The four, and what was wrong

| fix | the wrong value |
|---|---|
| bitwise `abs`/`neg` (RDNA 2 ISA) | `v_mov_b32` and `v_cndmask_b32` with a source modifier lowered through the float path: `fabs`, and negation as `0.0 - x`. On the ISA those modifiers are sign-bit moves — the bits are carried, denormals are not flushed, a NaN's payload survives — so a host that flushes or quiets gives a different pattern than the console did |
| `v_cvt_rpi_i32_f32` | rounding half away from zero lowered as `floor(x + 0.5)`. The f32 addition rounds first: `0.49999997` (one ULP under a half) becomes `1.0`, and an odd integer in `[2^23, 2^24)` is displaced by +1 because `x + 0.5` is not representable. A whole texel or a whole light index, silently |
| `v_interp_*_f16` modifiers | the select that picks and signs the halves of a packed f16 result (`v_cndmask_b32`) took the float path for those modifiers, so a denormal half could be flushed and an sNaN half quieted before it was selected — an interpolated half that is not what the console wrote |
| `image_get_lod` slice | a level query on an array image read `coords` address dwords — for a 2D array, x, y **and a slice**. A level query passes no slice VGPR: the third dword of the encoding is a register the shader never set up for it. Read as a coordinate it is pulled in (in a pixel program, an interpolant) and the translation refuses the shader, over a value the query discards a few lines later |

## The change

One file, `crates/larp-shader/src/emit/lower.rs`, 358 insertions and 17 deletions against `c0940b50`; the
17 deletions are the lines the four hunks replace (16) plus one test's `let names = …` that
`41d1aeb3` splits in two, so no shader source moved a byte it did not have to (the sources are hashed
verbatim for the cache key and pinned to LF):

| hunk | what |
|---|---|
| `Lower::src_bits` | the selected-operand half of `src` split out (`self.src0` replacement and SDWA selection, no modifier check), as upstream has it — `modified_src_bits` needs a source whose modifiers it is about to apply |
| `Lower::modified_src_bits` | source `k` as bits with `and 0x7FFFFFFF` for `abs` and `xor 0x80000000` for `neg` |
| `v_mov_b32` | `modified_src_bits`, then the float path only for `clamp`/`omod` |
| `v_cndmask_b32` | both operands through `modified_src_bits`, select on the bits, `write_i` |
| `v_cvt_rpi_i32_f32` | `floor(x)`, `frac = x - floor(x)`, `+1` when `frac >= 0.5` (one `oge` compare and a select); `v_cvt_flr_i32_f32` keeps its floor, the saturating cast below both is unchanged |
| `image_get_lod` | `read_coords = spatial` for op 81, in `make_coords`'s loop and in the address-VGPR count |

`ir.rs` and `opt.rs` were not needed: the two bitwise forms are ordinary `and`/`xor` on i32 values,
which the emitter and the pass already carry.

## The four tests, and the measured RED

All four in `crates/larp-shader/src/emit/lower.rs`, `mod int_image_load_tests` — host tests, run with
`cargo test -p larp-shader`. The module gains a pixel harness beside its compute one
(`emit_image_get_lod_ps(input_addr, body)`, `image_get_lod_2d_array(vdata, vaddr, srsrc, dmask)`) and three
readers of the emitted module (`dxil_predicates` for `INST_CMP2`, and from `41d1aeb3` `dxil_masks` for
`INST_BINOP` against the constant pool and `dxil_level_queries` for the level calls), because a level query
is a pixel program's instruction and its failure is a refusal rather than a shape.

| test | commit | measurement before | measurement after |
|---|---|---|---|
| `v_mov_b32_abs_neg_uses_bitwise_mask_without_float_unary_abs` | `3cf4cbdb`, masks pinned in `41d1aeb3` | `dx.op.unary.f32` in the module (the `fabs`) | absent, one `and 0x7FFFFFFF` and one `xor 0x80000000` on the operand read |
| `v_cvt_rpi_i32_f32_rounds_the_fraction_up_without_adding_half` | `13b3b5a2` | compares `[33]` — no `oge`, the half is added before the floor | compares include `3` |
| `v_cndmask_b32_abs_neg_moves_sign_bits_without_float_unary_abs` | `377c8c54`, masks pinned in `41d1aeb3` | `dx.op.unary.f32` in the module | absent, two `and 0x7FFFFFFF` and two `xor 0x80000000` (both operands) |
| `image_get_lod_reads_spatial_coordinates_only` | `692d4252`, coordinates pinned in `41d1aeb3` | `lower: Unsupported { offset: 32, what: "pull-model barycentrics" }` | lowers, `dx.op.calculateLOD.f32` emitted, no `textureLoad`, and the query's x and y are the values read from the address VGPRs |

The RED commit is `d80535f0`, the four tests alone, on base `c0940b50`: `cargo test -p larp-shader` reads
**62 passed; 4 failed; 4 ignored** — the four failures being exactly those four names. After each fix the
count moves one further green (63, 64, 65) and the last commit reads **66 passed; 0 failed; 4 ignored**.

## Gates

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_…=llvm-lib`, `lld-link`, the three `LIB`
paths), `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`, `--locked`, no
`CARGO_TARGET_DIR`, no `leotux*` unit active. Every arm asked for, each crate on its own:

| crate | arm (`cargo check --locked -p <crate> --target x86_64-pc-windows-msvc …`) | tree | result |
|---|---|---|---|
| — | both crates, `--tests`, cold | `692d4252` | **rc=0**, 1 m 44 s, 0 warnings, 0 errors |
| `larp-shader` | plain | `41d1aeb3` | **rc=0**, warm, 0 warnings, 0 errors |
| `larp-shader` | `--tests` | `41d1aeb3` | **rc=0**, 2 s, 0 warnings, 0 errors |
| `larp-shader` | `--features diagnostics` | `41d1aeb3` | **rc=0**, 1 s, 0 warnings, 0 errors |
| `larp-shader` | `--tests --features diagnostics` | `41d1aeb3` | **rc=0**, 2 s, 0 warnings, 0 errors |
| `larp-gpu` | plain | `41d1aeb3` | **rc=0**, 9 s, 0 warnings, 0 errors |
| `larp-gpu` | `--tests` | `41d1aeb3` | **rc=0**, 8 s, 0 warnings, 0 errors |
| `larp-gpu` | `--features diagnostics` | `41d1aeb3` | **rc=0**, 4 s, 0 warnings, 0 errors |
| `larp-gpu` | `--tests --features diagnostics` | `41d1aeb3` | **rc=0**, 7 s, 0 warnings, 0 errors |
| — | `cargo test -p larp-shader` (host) | `41d1aeb3` | **rc=0**, 66 passed, 0 failed, 4 ignored (the 4 are master's own ignored tests), plus the crate's own `tests/` targets: 2 passed, 0 passed, 1 passed |
| — | `tests/test_docs_*.py`, nine checkers | `41d1aeb3` (+ this record staged) | **rc=0** each, `OK` each, 29 tests: cli flags 4, design rows 4, links 7, list items 3, pr template 2, repeated lines 2, repo paths 3, table ids 2, table rows 2 |
| — | `tests/test_check_no_game_data.py` | the same | **rc=0**, `OK`, 8 tests |
| — | `python3 -I scripts/check_no_game_data.py` | the same | **rc=0** |
| — | the Windows test binary, and any run of these four tests | — | **not run** (a lane may not; see below) |

The four tests are `#[test]`s in a `#[cfg(test)]` module, so they exist only in the test targets the
`--tests` checks type-check; none of them is in the crate's other targets.

## What the tests pin, and what stays unpinned

The verifier found two holes here after the first pass — a `modified_src_bits` cut back to a bare
`src_bits` read (the modifiers dropped, `-|x|` coming out unsigned) and a `read_coords = 0` (a level query
asked with what it never read) both left the suite green, because the tests asserted only that
`dx.op.unary.f32` had gone and that the query lowered at all. `41d1aeb3` closes them, and each mutation was
measured against the five fixes as they stand:

| mutation | what the suite reads |
|---|---|
| `modified_src_bits`'s body replaced by `self.src_bits(inst, k, op)` | `v_mov_b32_abs_neg…` and `v_cndmask_b32_abs_neg…` both fail: `one and 0x7FFFFFFF per modified source for abs: []` (`0` against `1`, and against `2`) |
| `read_coords = if op == 81 { 0 } else { coords }` | `image_get_lod_reads_spatial_coordinates_only` fails: `the query's two coordinates must be the values read from the address VGPRs, not an undef: [[false, false]]` |

How each pin reads the emitted module (`crates/larp-shader/src/emit/lower.rs`, `mod int_image_load_tests`):

- `dxil_masks` reads the `INST_BINOP` records (`[lhs, rhs, opcode]`; `and` is 10, `xor` 12) and resolves
  each operand against the module's constant pool (`slot_kind_tests::dxil_pool`, now `pub(super)`; an
  operand is the distance back to the value read, so an id inside the pool is a constant and one past it is
  an instruction's result). Both abs/neg tests then assert an `and 0x7FFFFFFF` and an `xor 0x80000000` per
  modified source, each masking a value the function computed rather than another constant.
- `dxil_level_queries` finds the `dx.op.calculateLOD.f32` calls by the module's symbol table
  (`VALUE_SYMTAB_BLOCK`, `[val_id, chars…]`) and asserts that each one's x and y — the fourth and third
  operands from the end of `[0, 1<<15, type, callee, opcode, h, sh, x, y, z, clamped]` — are function
  values, not constants and not undef.

Two limits remain, and they are the fix's, not the tests':

- **The values are still not measured.** No host here executes DXIL: what is pinned is the shape — the
  masks are there and move the bits of the operand read, the fraction is compared rather than the value
  offset, the query is asked with both coordinates read. That those forms are *numerically* what the
  console computes is the upstream argument and this lane's reading of the ISA. (A value-level test would
  need a DXIL interpreter hung off the bitcode emitter: a project of its own.)
- **The `image_get_lod` test still pins the read, not a value.** The query discards the slice a few lines
  after reading it (`cs[spatial..] = fu`), so where that register happens to read as zero the two sides of
  the fix differ by one register read and emit the same DXIL — no assertion can separate them. The test
  therefore reaches a shader where the read *does* something: the address sits on two interpolated-input
  VGPRs and the third dword on the first VGPR of a pull-model barycentric, which has no host mode, so the
  read is a refusal. What it cannot show is a shader whose third dword reads zero and translated fine
  before — that case has no observable at all.

Two smaller notes for whoever reads the diff:

- `v_mov_b32` with `clamp`/`omod` and no modifier now reads its source as bits and bitcasts to float, where
  it used to go through `fsrc` (which would have taken a cached float value for the register). The bits are
  the same 32 either way — `write_f` still applies `omod`/`clamp` — and the whole host suite agrees.
- `v_cndmask_b32` without modifiers now also goes through `modified_src_bits` (a plain `src_bits` read, no
  `and`/`xor` when the bits are zero), which is upstream's shape: one path, not two.

## What this lane could not verify

- **The values.** Nothing here ran a translation on a GPU. The denormal and NaN-payload arguments for the
  bitwise `abs`/`neg`, the `[2^23, 2^24)` case for `v_cvt_rpi_i32_f32` and the level query's coordinates
  are argued, not observed. **A visual A/B is owed** (below).
- **That an RDNA 2 card is where these mattered most.** The host is RDNA 2, so the ISA claim is the one the
  translations run on, but the two bitwise forms also matter on any host that flushes denormals in its
  float ops; nothing here measures which of the four was responsible for a visible difference.
- **The refusal count before and after.** No run was made, so how many shaders in the title's corpus were
  refused at the `image_get_lod` read is unknown to this lane.

## What a run must read

1. **A fixed viewpoint, compared by eye.** The four fixes are silent wrong values, so the reading is a
   screenshot against the same frame of a run without them — one camera position, one frame, side by side:
   specular faces and interpolated f16 surfaces (the first two and the third fix), and a surface that
   samples a texture with `image_get_lod` on an array (the fourth). Look for the level-of-detail of a face
   or a light grid being one texel off, and for glow or glass that is subtly wrong rather than broken.
2. **The refusal count must not rise, and where it names one of these four it must fall.** The layer logs
   one line per program it cannot translate (`pipeline.rs`: `shader: does not translate, its pipelines'
   draws are dropped`, with `stage`, `hash`, `error`) and `shader: translated` at trace. A run's count of
   the warn line is the falsifier: the same or fewer, never more — the fourth fix removes refusals, so a
   *fall* is expected and no rise is acceptable. `shaders: from the cache and translated so far` (debug,
   every 256th frame, `queue.rs`) says how many were translated at all; it must be in the same range, since
   the translator's source hash changed and the cache is therefore cold for this build.
3. **Shader hashes must not move.** No rule by hash and no program's identity changed; only the emitted
   code of the programs that use these instructions did. A hash appearing or disappearing from the log
   without a matching change in the refusal count would mean something else moved.

## Commits

Branch `lane/s6-rdna2-isa` on base `c0940b50`:

| commit | what | `git show --stat` |
|---|---|---|
| `d80535f0` | `test(shader/isa)`: the four tests alone, the measured RED above | 1 file changed, 185 insertions(+) |
| `3cf4cbdb` | `fix(shader/isa)`: `src_bits` split, `modified_src_bits`, `v_mov_b32` | 1 file changed, 30 insertions(+), 5 deletions(-) |
| `13b3b5a2` | `fix(shader/isa)`: `v_cvt_rpi_i32_f32` from the fraction | 1 file changed, 10 insertions(+), 3 deletions(-) |
| `377c8c54` | `fix(shader/isa)`: `v_cndmask_b32` sign-bit moves | 1 file changed, 3 insertions(+), 6 deletions(-) |
| `692d4252` | `fix(shader/isa)`: `image_get_lod` spatial coordinates only | 1 file changed, 9 insertions(+), 2 deletions(-) |
| `41d1aeb3` | `test(shader/isa)`: the masks and the level query's coordinates pinned, with the two mutations measured | 1 file changed, 124 insertions(+), 4 deletions(-) |
| this commit | `docs(knowledge-base)`: this record | 1 file changed |

The provenance rides in each commit's **body**, as its last line, not in the subject — the merge carries
`(upstream d09d7bbb, #2095)` in its own subject:

```
cherry-pick(shader/isa): RDNA 2 abs/neg, rpi rounding, f16 interp modifiers, image_get_lod slice (upstream d09d7bbb, #2095)
```

## Provenance

Upstream `d09d7bbb` (`fix(shader/isa): fix RDNA2 bitwise abs/neg, v_cvt_rpi_i32_f32 double-rounding,
v_interp_*_f16 modifiers, and image_get_lod slice read (#2095)`), one file, `+67 −14`, in
`crates/larp-shader/src/emit/lower.rs`. This tree took the four hunks and their reasoning comments; it
carried `src_bits` as the tail of `src` rather than as a function of its own, so the split came with them,
and the two upstream tests were replaced by four (one per fix) because upstream's second test —
`v_cvt_rpi_i32_f32_lowers_cleanly_with_floor_and_frac_compare`, asserting a `dx.op.unary.f32` is present —
holds both before and after that hunk and so measures nothing. The pixel test harness and the four test
names are this lane's.
