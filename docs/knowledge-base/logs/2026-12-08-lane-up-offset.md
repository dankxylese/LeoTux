# Lane D — upstream `9adc437`, the saturating input-element running offset

One upstream commit cherry-picked onto `master` (`26065db5`) in its own worktree. No rebase, no base
move: the commit arrives alone, with its own test. Lane branch `lane/up-offset`, worktree
`worktrees/up-offset`.

## Commits

- `c18d5ee0` — `fix(larp-gpu): saturate the input element running offset in elements() (#3245)`,
  upstream `9adc437fafd7c30a9ca7401fad47661eb5a17086` with `-x` (the cherry-pick line is in the
  body). Cherry-picked clean, no manual resolution, no adaptation. Two files, 50 insertions, 2
  deletions.

No second commit: the commit's own test already pins the near-`u32::MAX` catalog record
(`elements_saturates_the_running_offset_near_u32_max`), so the added test the brief allows for was
not needed.

## Change

`crates/larp-gpu/src/pipeline/host.rs`, `GraphicsState::elements()`: the running per-slot offset is
now `next[slot] = offset.saturating_add(bytes)` instead of `offset + bytes`.

What that offset does in this tree: `elements()` is the only place it is computed, and its output
(`HostPipeline::inputs`) is consumed by `draw::rectangles()`
(`crates/larp-gpu/src/draw.rs:6608`), which passes `(offset, format)` pairs to
`primitive::expand_rects` to carry the other vertex attributes onto the vertices a rectangle draw
expands. `draw.rs:6826` reads the same list only for `per_instance`. The `D3D12_INPUT_LAYOUT_DESC`
`elements()` feeds into the host PSO is built from the raw `inputs` descs (`host.rs:990`), so the
host still resolves `APPEND_ALIGNED_ELEMENT` itself there — this offset is ours, not the driver's.

Why it mattered: a catalog record naming an `AlignedByteOffset` near `u32::MAX` made the next
`APPEND` element's running offset overflow — a debug panic inside pipeline creation, and in release
a wrapped offset (e.g. `2`) handed to the rect expansion. `saturating_add` is bit-identical for
every in-range offset and bounded otherwise.

## Coherence in our tree

- **One writer.** `grep -rn "next\[slot\]" crates/` finds exactly one site, the one this commit
  changes; it is now the saturating form. Nothing else accumulates input-element offsets.
- **The other `APPEND` sentinel use is not an accumulation.**
  `crates/larp-shader/src/emit/host.rs:331` writes `AlignedByteOffset: D3D12_APPEND_ALIGNED_ELEMENT`
  into a layout for D3D12 to resolve; it keeps no running offset of its own.
  `crates/larp-gpu/src/pipeline/created.rs:120` writes the field into a pipeline-key record.
- **Reachable under the same `cfg`.** `crates/larp-gpu/src/pipeline/host.rs:23` declares
  `#[cfg(test)] #[path = "host/tests.rs"] mod tests;` inside `pipeline::host`; both new tests are
  `#[test]` in that file, so they land in the crate's default `--lib` test binary and run when the
  module filter is given, with no feature and no `#[ignore]`.
- **Nothing they touch needs a device.** `GraphicsState::default()` and `resource::element()` are
  pure; the two tests assert on `elements()` alone. Any initialized Wine prefix is enough.
- **The fixtures mean what the tests say.** `set_input_layout` takes
  `[semantic_index, format, input_slot, aligned_byte_offset, input_slot_class, instance_data_step_rate]`;
  format `41` is `pc_format`-unchanged and `resource::element(41)` is 4 bytes, so offset 16 + 4 = 20
  is the pre-fix answer the first test pins, and `u32::MAX - 1` + 4 saturates to `u32::MAX` in the
  second. `u32::MAX` as the following record's offset is `D3D12_APPEND_ALIGNED_ELEMENT`, i.e. the
  append path, not a second explicit offset.

## Tests

Both in `crates/larp-gpu/src/pipeline/host/tests.rs`, module path `pipeline::host::tests`:

- `pipeline::host::tests::elements_keeps_the_offsets_of_valid_records` — offsets 16 and 20 from a
  4-byte format; the same values the pre-fix code produced.
- `pipeline::host::tests::elements_saturates_the_running_offset_near_u32_max` — a record at
  `u32::MAX - 1` plus 4 bytes, then an appended element: running offset `u32::MAX`, not a panic and
  not a wrap to 2.

The module carries six tests before this commit and eight after.

## Gate command (the orchestrator's; a Windows target runs only under Wine)

Not run by this lane — per `AGENTS.md` a lane runs no cargo and no Windows test binary, so this is
the command to run, quoted exactly:

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/up-offset
export PATH="$HOME/.cargo/bin:$PATH"
export CC_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export CXX_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export AR_x86_64_pc_windows_msvc=llvm-lib
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
X="$HOME/.cache/cargo-xwin/xwin"
export LIB="$X/crt/lib/x86_64;$X/sdk/lib/ucrt/x86_64;$X/sdk/lib/um/x86_64"
mkdir -p "$HOME/.hermes/cache/scratch/wine-larp-gpu"
WINEPREFIX="$HOME/.hermes/cache/scratch/wine-larp-gpu" WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
    --target x86_64-pc-windows-msvc -- pipeline::host::tests::
```

`--target` is not optional: without it cargo builds `larp-gpu` for the host and dies in
`windows-future`, which reads like a dependency fault. The first debug build of the crate is
~15 minutes at `CARGO_BUILD_JOBS=2`.

**Pass shape:** `running 8 tests` … `8 passed; 0 failed` — six pre-existing module tests plus the
two here, none ignored. `0 tests` or `0 filtered out` beside a pass is a filter failure, not green.

**Mutation check for the RED** (if the orchestrator wants it measured rather than argued): revert
`offset.saturating_add(bytes)` to `offset + bytes` and the saturating test panics with
`attempt to add with overflow` in the debug profile; the offset-16 test still passes, which is what
makes the pair a specification rather than a duplicate.

## Unverified

- **No compile and no test run here.** Neither `cargo` nor the Wine test binary was invoked by this
  lane. The claims above are read from the diff, the tree and the crate's own `cfg` structure; the
  gate command is the measurement, not this note.
- **Pre-fix RED not reproduced.** The overflow is reasoned from the code and from upstream's
  message, not observed on this box.
- **No runtime effect measured.** The rect path is not exercised by the unit tests; whether a record
  near `u32::MAX` ever occurs in the title's catalog is not known here (upstream's justification is a
  record naming it, not a capture we hold).

## Risk

- **Bounded, not validated.** Saturation removes the panic and the wrap; a near-`u32::MAX` offset is
  still a nonsense offset. `primitive::expand_rects` bounds it for free — `inside =
  stride.saturating_sub(at) / kind.bytes()` is 0 for `at >= stride`, so such an element copies no
  components, and `&v(i)[at..]` is never taken — so the saturated value cannot panic there either.
  Checked by reading, not by a test; worth a test only if a live record ever shows the case.
- **Behaviour is unchanged for every in-range offset**, which is the point: this cannot regress a
  pipeline that worked, and the `elements_keeps_the_offsets_of_valid_records` test states that
  explicitly rather than leaving it to the reader.
- **Measurement scope.** The upstream tip review listed this commit as "clean — 3 files"; the commit
  is 2 files (`host.rs`, `host/tests.rs`) and both applied. Nothing was dropped: `git show --stat`
  on `9adc437` in this repository is the same two files. The review's count was the only discrepancy
  found, and it does not affect the import.

## Cheap gates at close

Run from the worktree, with this file staged so `git ls-files` sees it: the nine
`tests/test_docs_*.py` checks all `OK` (links 7, cli flags 4, design rows 4, list items 3, pr
template 2, repeated lines 2, repo paths 3, table ids 2, table rows 2),
`tests/test_check_no_game_data.py` 8 tests `OK`, and `python3 -I scripts/check_no_game_data.py`
`rc=0`. No cargo gate ran in this lane.
