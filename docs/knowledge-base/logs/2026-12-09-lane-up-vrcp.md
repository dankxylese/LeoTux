# Lane F — upstream `9b3d8db`, the reciprocal rounded where a quantiser reads it

One upstream commit cherry-picked onto `master` (`b8312692`) in its own worktree. No rebase, no
base move: the commit arrives alone, with its own tests. Lane branch `lane/up-vrcp`, worktree
`worktrees/up-vrcp`.

## Commits

- `fbefbd9e` — `fix(shader): round a reciprocal that feeds a rounding correctly so SSR reflections
  stop resolving in 4x4 squares (#3251)`, upstream `9b3d8db98e5dfaf9c646808f9e05158765c2f9dc` with
  `-x` (the cherry-pick line is in the body). Cherry-picked with git's own three-way merge, no
  manual resolution and no adaptation. One file, 288 insertions, 1 deletion.

No second commit: the commit's own three tests already pin the rounding, so the added test the
brief allows for was not needed. See **Tests** below for which assertion pins what.

## Change

`crates/larp-shader/src/emit/lower.rs` only:

- `v_rcp_f32` still lowers to `1.0 / a` (`Bin::SDiv`, `lower.rs:10943`), and the quotient is then
  moved to the correctly rounded reciprocal — but only where a rounding to a whole number reads it
  soon after.
- `Lower::rcp_quantized` (`lower.rs:5144`) walks the value's readers through phis and
  type-neutral passthroughs (moves, selects) and at most `RCP_QUANT_DEPTH = 1` carrier
  (`RCP_CARRIERS`: `v_mul`/`v_mac`/`v_fmac`/`v_mad*`/`v_fma*`/`v_add`/`v_sub`/`v_min`/`v_max`, all
  `_f32` forms) to a quantiser (`RCP_QUANTIZERS`: `v_ceil`, `v_floor`, `v_trunc`, `v_rndne`,
  `v_fract`, `v_cvt_u32_f32`, `v_cvt_i32_f32`, `v_cvt_flr_i32_f32`, `v_cvt_rpi_i32_f32`).
- `Lower::rcp_rounded` (`lower.rs:5202`) moves the quotient by an estimated ULP distance and one
  final compare (`|2d| < ma`), with an exact wrapping i32 mantissa product; `a` outside exponent
  field `1..=RCP_EXP_MAX` (`251`) keeps the quotient (`lower.rs:15622`).
- `v_rcp_iflag_f32` is never corrected — the call site tests `inst.name() == "v_rcp_f32"`
  (`lower.rs:10944`); its usual use is the integer divide's estimate, which the divide refines.

Nothing else in the translator changes: no other opcode, no cache input, no switch. The correction
is unconditional (no `LARP_*` lever), so an A/B is two binaries, not an env var.

## Deviation from `git show 9b3d8db:crates/larp-shader/src/emit/lower.rs`

`diff -u` of the upstream file against our post-cherry-pick file is 257 lines in 10 hunks —
**every one of them our delta on `master`, unchanged by the import**:

| upstream line | our delta's text |
|---|---|
| 1269 | `adds_into_destination()` (the destination an instruction adds into is an operand) |
| 1294 | `v_div_fmas` excluded from the alike walk; the destination pushed onto its operands |
| 1310 | `Operand::Scalar { code, dwords }` (every dword); `Const(251..=254) \| Attr` is not wave-alike |
| 2278 | `TEST_HOST_WINDOWS_AMD` thread-local and `host_windows_amd()` |
| 3611 | `half_sum`: the doc for a partial host wave, `threads` access reformatted |
| 3634 | `half_sum`: ballot + `first_of` for the lanes that are here (the `half_sum` fix) |
| 5535 | `console_lane` for a host wave of 32 that carries halves |
| 9403 | `whole_blocks`: the AMD-under-Windows paragraph |
| 9422 | `!split_joins_per_lane()` in `widenable` |
| 10365 | image sample row/bank masks by console lane |

None of the ten intersects the imported code, so the imported block is byte-identical to upstream's
(`lower.rs` 16218 lines at the upstream pre-image, 16338 here; the 120-line gap is the fork's own
delta - the ten hunks listed above - not this import, whose 288 lines exist on both sides and cancel
gate (less the one shortcut comment it replaces), 111 of the constants, CPU twin and its tests, 37
of the binop counter and the emitter test, and 13 blank).

**The `half_sum` fix is untouched.** Both `half_sum` hunks are ours at their `master` text, and
`git diff master -- crates/larp-shader/src/emit/lower.rs` is exactly the 288 insertions and 1
deletion of this commit — no line of the delta was displaced, reformatted or reverted.

Two things the import relies on, checked in this tree rather than assumed:

- the integer multiply the correction depends on wraps (it is deliberately over 32 bits): the
  bitcode emitter never sets `nsw`/`nuw`/`exact` (no occurrence in `emit/bitcode.rs`), so `mul i32`
  is the wrapping form and can be folded to nothing;
- every symbol it uses exists here already: `pred::IULE`/`SGT`/`SLT`, `Bin::Shl`/`LShr`,
  `Cast::SiToFp`/`FpToSi`, `is_type_neutral_passthrough` (`lower.rs:15441`),
  `crate::ir::operand_reads`, `Readers::{phis, insts}`, `Lower::unary` (opcode 26 = round to
  nearest), and the test fixtures `vop1`/`vop2`/`dxil_records`/`emit_image_load_cs` in
  `int_image_load_tests`.

## What the emitted code changes, and for how many pipelines

Only for a `v_rcp_f32` whose result reaches a quantiser through at most one multiply/add (moves and
selects free). Every other reciprocal — and every `v_rcp_iflag_f32` — emits exactly the DXIL it
emitted before, so the change is a local addition of 21 binary operations plus five compares,
selects and casts at the matched sites, never a rewrite of the surrounding program.

In principle, then, the affected set is the *programs* (pipelines) whose translated body holds that
shape. That count cannot be produced in this lane: it needs the translator run over the machine's
own shader set, which a lane does not do. The ceiling is the programs that contain `v_rcp_f32` at
all; upstream measures the matched sites at about 1 in 90 of the title's reciprocals. The one number
a diagnostics run can quote honestly is the count of programs whose translation changed, and it has
to come from a listing, not from this note.

## Cache identity: the first run after the build recompiles everything

`crates/larp-shader/src/emit/lower.rs` is in `larp_shader::sources()`, and
`crates/larp-gpu/src/shader_cache.rs:62` hashes every entry of that list into the translator's
identity; the pipeline manifest's identity carries the executable's hash besides. So this edit
re-keys every cached translation **once** (the shader-cache identity hashes `lower.rs`); pipeline
blobs are keyed by their translated code, so only a pipeline whose DXIL actually changes recompiles,
and the warm manifest is discarded wholesale — the
`AGENTS.md` trap ("the first launch after a translator change recompiles the pipeline cache"), not a
property of this commit. A second warm run is the one that proves the new translations cache.

## Tests

Three, all in the crate's own lib (module paths as `cargo test` prints them):

- `emit::lower::rcp_tests::a_quotient_a_few_ulps_off_is_moved_to_the_rounded_reciprocal` — the CPU
  twin `rcp_rounded_bits` against the f64-rounded reciprocal for every normal quotient within 2.5
  ULP on 20,015 divisors (the widths that went wrong, powers of two and their neighbours, the ends
  of the range, 20,000 from an xorshift spread), plus the bug site's own pair: `1/984` at
  `0x3A85_3409` must come back `0x3A85_3408`, and `1/2` at `0x3EFF_FFFB` must snap to `0x3F00_0000`.
- `emit::lower::rcp_tests::zero_denormals_infinities_and_nans_keep_the_quotient` — zero, `-0`,
  a denormal, infinities, NaN, `2^125` and `f32::MAX` come back unchanged, and so does a quotient
  one step off at exponent 252 — the exponent gate, which moving `RCP_EXP_MAX` back to 252 fails.
- `emit::lower::int_image_load_tests::a_reciprocal_is_corrected_only_where_a_rounding_reads_it_soon`
  — the emitter itself: it builds the instruction (`v_rcp_f32`, one multiply, `v_ceil`) and compares
  the emitted DXIL's `INST_BINOP` count against the same shader with a `mov` after the multiply.
  The difference must be exactly 21 (the correction, counted from `rcp_rounded`'s own ops: this
  lane re-counted them, 21 is right), and it must appear through a select on either side of the
  multiply; two carriers before the ceil and `v_rcp_iflag_f32` must not pay it.

Which assertion pins the rounding: the third does, at the operand level — a reciprocal whose reader
chain ends in `v_ceil` gets the correction and the same reciprocal ending in a `mov` does not, so a
walk that stops at selects, a dropped second pass or a widened depth all fail it. The first pins the
value the rounding then receives. Together they are the emitter↔twin pair; the one thing they do not
check is that the emitter's arithmetic equals the CPU twin's (`rcp_rounded_bits` restates it rather
than sharing it), which would need the emitted constants folded — a follow-up, not a gap a small test
closes.

The lib target gains three tests (`lower.rs` 14 → 17 `#[test]`; the crate's `src` 78 → 81). Its
`all(test, windows)` host-pipeline tests are not compiled for a Linux host, so the pass count is read
from the run, not predicted here.

**Mutation checks the orchestrator can measure** (one line each, beside the baseline):
`RCP_QUANT_DEPTH` 1 → 2 fails the third test's `far <= plain + 2`; `RCP_EXP_MAX` 251 → 252 fails the
second; `RCP_QUANTIZERS` without `"v_ceil_f32"` fails the third's `ceiled - plain`; dropping the
final `select(normal, …)` from `rcp_rounded` fails nothing that runs here — that select is covered
by no test (the second test exercises the CPU twin, whose gate is the Rust early return). The
emitter's arithmetic is the untested half; the orchestrator's host suite plus the water/glass look
is what covers it.

## Gate command (the orchestrator's; the shader crate's unit tests run on the host)

Not run by this lane, per `AGENTS.md`. Quoted exactly:

```sh
cd <repo>/worktrees/up-vrcp
export PATH="$HOME/.cargo/bin:$PATH"
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo test --locked -p larp-shader --lib
```

`-- emit::lower::` narrows it to this commit's three tests and the rest of the module. No
`--target`, no Wine: `larp-shader` is one of the pure crates, and its `windows`-dependent host tests
are behind `all(test, windows)`.

**Pass shape:** `test result: ok`, with the three names above as `... ok` and none ignored.

## A diagnostics run should look for

The fix has no switch, so a run is a build A/B at the same commit, warm caches, same scene:

- **Recompiles, once.** On the first run after the build: `shader_cache_misses` up and
  `shader_cache_hits` 0 at the hold-ended line (`pipeline/make.rs:1668`, `loaded_with_blob` /
  `created_without_blob` / `translating_s` beside it), and the first in-world interval carrying the
  compile cost — this is the translator-identity re-key, not evidence about the fix. On the second
  warm run `loaded_with_blob` must be back to its usual figure; a second run still translating means
  the new translations are not caching.
- **Nothing refused.** Zero `does not translate` lines and `refused=0` on the shader-replace folder
  line — the correction adds no form the translator can fail on, and a refusal here would be a lane
  defect, not a title one.
- **The picture.** Screen-space reflections on water, glass and hull sides resolving in smooth
  fields rather than 4x4 squares, with no new ringing at grazing angles — the visual claim is
  upstream's and is **unverified here**.
- **Cost.** Sample medians and the frame line unchanged within noise: 21 integer ops at ~1/90 of the
  reciprocals is not measurable on this box, so a visible regression would mean the walk matched far
  more sites than upstream's fraction, and the count of changed programs is then the thing to read.
- A delta on this host is **not** expected in the values themselves: D3D's 2.5 ULP licence is what
  the commit answers, and whether RADV's `fdiv` is already correctly rounded here is unmeasured —
  so "no visual change" neither confirms nor refutes the port. It is a conformance fix for the DXIL
  this layer emits, and the reason to keep it is that the emitted quotient is now correct by
  construction rather than by host luck.

## Unverified

- **No compile and no test run here.** No cargo, no Wine, no launch. Everything above is read from
  the diff, the tree and the crate's own structure; the gate command is the measurement.
- **The tests' arithmetic was modelled, not executed.** A Python model of `rcp_rounded_bits` with
  f32 steps (`struct`-packed, ties-to-even, saturating cast) reproduces all three assertions over
  100,089 divisor/quotient pairs with 0 mismatches, including the bug site, the specials and the
  exponent-252 case. That says the tests are self-consistent with the twin's stated rule; it does
  not run the Rust, and it says nothing about the emitter's copy.
- **No pipeline count.** See above: the changed-program count needs a translator listing.
- **The visual claim is upstream's** (an RTX 3080, a 1968-wide render). Whether this box's RADV
  divide was ever off by that ULP is not known here.

## Risk

- **Bounded.** The correction is applied at a handful of sites and reverts to the old quotient for
  every input outside the exponent gate, so a pipeline that worked cannot lose the divide it had;
  the only new arithmetic is integer, wrapping, and bounded (|d/ma| ≤ 2), so the float-to-int cast
  cannot meet the out-of-range poison case.
- **Untested half is the emitter.** The CPU twin is pinned; the emitter's version is pinned only by
  the presence of 21 binary operations, not by their values. A typo in `rcp_rounded` that keeps the
  op count would pass every test here. That is upstream's test shape, unchanged by the import, and
  the reason the diagnostics list asks for the visual check rather than a unit claim.
- **One-time cache cost** is real but is the translator-identity recompile every shader change pays;
  it must not be read as this commit's regression.
- **Formatting.** The imported lines keep upstream's wrapping; `rustfmt --check` under this tree's
  `rustfmt.toml` wants different breaks there — as it does in 288 places across the shader sources
  before this commit. Nothing was reformatted: `AGENTS.md` forbids it on the hashed sources, and no
  gate in the tree runs `cargo fmt`.

## Cheap gates at close

Run from the worktree with this file staged so `git ls-files` sees it: the nine
`tests/test_docs_*.py` checks all `OK` (links, cli flags, design rows, list items, pr template,
repeated lines, repo paths, table ids, table rows — each 2–7 checks), `tests/test_check_no_game_data.py`
`OK` (8 tests), and `python3 -I scripts/check_no_game_data.py` `rc=0`. No cargo gate ran in this lane.
