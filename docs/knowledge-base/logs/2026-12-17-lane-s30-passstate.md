# Lane s30-passstate — the pass line names the parsed depth and rasteriser state

Branch `lane/s30-passstate`, worktree `worktrees/s30-passstate`, cut at master `ef8c3c30`.
Brief: T30-15 of the 30 fps plan — the four `5d627391 + 4a399c41` shadow-variant keys in
`LARP_PASS_NAME` could not self-identify from the log because the line printed targets, depth
format, topology type, samples and key only; the depth/rasteriser state (depth enable, write mask,
func, cull, depth bias/slope, clip, bounds) was missing (audit action 3, `2026-12-17-depth-pass-audit.md`).

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` were not edited; nothing was merged,
pushed or rewritten. No game data in any commit; no forbidden names in code, comments, commits or
this record. `crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are untouched.

## 1. Commits

Counts read from `git show --stat` at the commits themselves:

| sha | subject | files and counts |
|---|---|---|
| `aa5fec9d` | `test(core/passname): pin the depth and rasteriser state the pass line must print (T30-15)` | `crates/larp-core/src/passname.rs` (+139/-6), `crates/larp-gpu/src/cardzones.rs` (+38), `crates/larp-gpu/src/pipeline/host/tests.rs` (+110/-1) — 3 files changed, 281 insertions(+), 6 deletions(-) |
| `ac7bd893` | `feat(gpu/core): print the parsed depth and rasteriser state on the pass line (T30-15)` | `crates/larp-core/src/passname.rs` (+142/-6), `crates/larp-gpu/src/cardzones.rs` (+5/-2), `crates/larp-gpu/src/pipeline/host.rs` (+25/-3) — 3 files changed, 166 insertions(+), 6 deletions(-) |
| `f5e664f0` | `docs: document the pass line's depth and rasteriser state clause (T30-15)` | `docs/environment-variables.md` — 1 file changed, 1 insertion(+), 1 deletion(-) |
| this file's commit | `docs(knowledge-base): the record for lane s30-passstate` | `docs/knowledge-base/logs/2026-12-17-lane-s30-passstate.md` — 1 file, new |

## 2. Test first — the RED, measured

Commit `aa5fec9d` added three host-free tests in `crates/larp-core/src/passname.rs` (the D3D12
name tables for depth funcs/write masks/cull; the shadow-state exact text for both `less` + bias +
clip-off and `less_equal` + no-bias; the fixed default short form with bounds/clip/unknown-number
clauses), updated the three existing `pipeline_text` expectations to the new clause, and added three
`larp-gpu` tests (two in `pipeline/host/tests.rs`: host-free state mapping and subobject-read
extraction; one in `cardzones.rs`: D3D12 constant binding). No implementation came with it:

Correction: commit `aa5fec9d`'s message miscounts these as six in `larp-core` and two in `larp-gpu`;
the actual addition is three `larp-core` tests and three `larp-gpu` tests, and the commit message
itself cannot be rewritten.

```
$ cargo test --locked -p larp-core --lib
error[E0432]: unresolved imports `super::DepthState`, `super::cull_mode_name`,
  `super::depth_func_name`, `super::depth_write_mask_name`
error[E0560]: struct `Formats<'_>` has no field named `state`  (5 constructors)
error: could not compile `larp-core` (lib test) due to 6 previous errors
exit 101
```

Commit `ac7bd893` implemented the state struct, the name tables and the formatting, and threaded
the parsed state through `cardzones::pipeline_pass` and `host::pass_name`; the host test then
reported **107 passed; 0 failed** (104 before the lane plus 3). Re-run at the final code head:
**107 passed; 0 failed**, exit 0.

### The mutations, run (each restored; 107 passed again)

| mutation in `crates/larp-core/src/passname.rs` | result |
|---|---|
| `depth_func_name(4)` returns `"less"` instead of `"less_equal"` | **2 failed, 105 passed** — the name table and the shadow `less_equal` text |
| the bias clause condition is `&&` instead of `\|\|` (zero bias hides clamp+slope) | **2 failed, 105 passed** — the shadow text and the bias/default text test |
| the clip clause condition is inverted (`if state.depth_clip`) | **5 failed, 102 passed** — every default-state and shadow text test |

## 3. The line's contract

A pair entry now carries one clause after `samples`, before `key`:

```
depth <on|off> write <zero|all|n> func <never|less|equal|less_equal|greater|not_equal|greater_equal|always|n>, cull <none|front|back|n>[, bias <n> clamp <n> slope <n>][, clip off][, depth bounds on]
```

Fixed short form for depth enable, write mask, func and cull. Bias/clamp/slope is added only when
any of the three is non-default (the three are then all printed, integers as integers, floats as
their shortest exact decimal, negative zero as `0`); `clip off` only when clip is off; `depth bounds on`
only when bounds is on. An unknown enum number is printed as its number. The shadow variants then read:

```
...; targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less, cull none,
bias 0 clamp 0.001125 slope 0.90625, clip off; key ...
...; targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less_equal, cull none; key ...
```

## 4. What changed, file by file

- **`crates/larp-core/src/passname.rs`**: `DepthState` (depth enable/write mask/func/bounds, cull,
  depth bias/clamp/slope, clip; default is the layer's `GraphicsState::default`); `depth_func_name`,
  `depth_write_mask_name`, `cull_mode_name`; `depth_state_text`; `Formats::state`; `pipeline_text`
  appends the clause on every pair entry (including the `NOT_RECORDED` paths, which do not construct
  `Formats`).
- **`crates/larp-gpu/src/cardzones.rs`**: `pipeline_pass` takes the core `DepthState` and passes it
  into `Formats`.
- **`crates/larp-gpu/src/pipeline/host.rs`**: `depth_state(&GraphicsState)` extracts the fields
  the layer parsed from subobjects 11/21 (depth + bounds) and 10 (rasteriser: cull, bias, clamp,
  slope, clip); `pass_name` feeds it through `pipeline_pass`. No host state mapping changed.
- **`docs/environment-variables.md`**: the `LARP_PASS_NAME` row documents the state clause, its
  conditional parts and the shadow examples.

Soundness: the clause is built once per pipeline when the switch is on (the existing `pass_name`
path) and printed from the recorded static text; no per-frame work is added and no pipeline state
is changed.

## 5. Gates, as measured

From the worktree root with the brief's environment (`CC_x86_64_pc_windows_msvc`,
`CXX_x86_64_pc_windows_msvc`, `AR_x86_64_pc_windows_msvc`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER`,
`LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`); the unit list was empty before each cargo command.
The Windows-target arms were run at the final code commit `ac7bd893`:

| gate | result |
|---|---|
| `cargo test --locked -p larp-core --lib` | exit 0, `107 passed; 0 failed; 0 ignored` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings, `Finished dev profile ... in 2m 19s` |
| the same with `--features diagnostics` | exit 0, 0 warnings, `Finished ... in 43.75s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings, `Finished ... in 2m 37s` |
| the same with `--features diagnostics` | exit 0, 0 warnings, `Finished ... in 43.98s` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 |

## 6. What could not be verified (Wine-owed)

- **The `larp-gpu` test binary was not run** (no Windows test binary may run here):
  `depth_state_reads_the_depth_and_rasteriser_fields`, `the_state_subobjects_give_the_pass_line_its_depth_and_raster_fields`
  and `the_depth_cull_and_write_mask_names_are_the_windows_ones` are compiled-shape only. The pure
  text/name contract is executed on the host in `larp-core` (107 passed).
- **A real stream's subobject parse end to end**: the subobject tests construct the kind+data layout
  by hand; the Wine gate / a dense run is what confirms the title's stream reaches the same fields
  through `GraphicsState::read` and that the `LARP_PASS_NAME=1` line shows all four
  `5d627391 + 4a399c41` keys with `cull none, write all, func less` (or `less_equal`), their bias
  and `clip off`. Falsifier: a shadow key printing `func less, cull none` without a bias clause
  (all-bias / zero-bias reading) or missing the new clause entirely (switch-off path).
- **Run cost**: unchanged by construction (text made once per pipeline at creation when the switch
  is on); a dense run is still the place to confirm the line length and readability.
