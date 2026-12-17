# Lane s30-amd-picks — two clean upstream picks and the larp-amd RT geometry hook fix

Branch `lane/s30-amd-picks`, worktree `worktrees/s30-amd-picks`, cut at master `1f59bb53`.
Brief: T30-5/T30-6 slices — port larp `67f33f49` (#3586) TMin clamp, larp-amd #1403 `pieces.rs`
index-count read, and the shadow replacement files from `eab552ed` (#6164) and `62785bee` (#3958).

Nothing was launched: no game run, no Wine, no Windows test binary. The work register, TODO and tracker
were not edited; nothing was merged, pushed or rewritten. No cargo ran while a `leotux*` unit was active
(`systemctl --user list-units 'leotux*' --state=active --no-legend` empty before every run).

## 1. Picks and what was confirmed before porting

1. **larp `67f33f49` (#3586) — negative TMin clamp in `emit/rayquery.rs`.**
   `git -C larp show 67f33f49` is `+631/−28`, one file; `git apply --check` on our tree exits 0.
   Our `rayquery.rs` was byte-identical to `67f33f49^` except an unrelated `SYNTHETIC_HITS` block
   added in upstream after our base (not in the commit's diff, not taken). `9d77f0d4` is the same
   commit cherry-picked onto another upstream branch: the two commits' patches (compared with git's
   patch-only output) are byte-identical, so nothing extra belongs with it.
   The commit adds `clamp_tmin` to `Ray` (off for a non-negative, non-NaN constant `TMin`), an
   `emit_ray_valid` that orders `TMin` and compares `select(tmin > 0.0, tmin, 0.0) <= TMax` with no
   `FMax`, and passes the clamped value to `TraceRayInline`. Taken with its upstream test module
   (host `ray_valid_emits_select_clamp_and_validates`, `trace_ray_inline_receives_clamped_tmin_only_when_clamped`,
   and the Windows-only D3D12 test). Two host-build adaptations were needed and are committed:
   the non-Windows `dxil.dll` validation arm is omitted (it references `LoadLibraryW` and does not
   link on Linux), and the Windows arm binds a local `mut` container/shader so the host build has
   no `unused_mut`/`unused_variables`/`unused_imports` warnings. The Windows validation path is
   unchanged.
2. **larp-amd #1403 (Triv89) — `apps/larp/src/pieces.rs` `get::<u32>(ib + 8)` when `ib == 0`.**
   Diff fetched from the read-only mirror named in `2026-12-17-scout-larp-amd-prs-t30.md`
   (`+37/−1`, one file; `git apply --check` exits 0). Our line 298 had the exact expression
   `if packed != 0 { ... } else { get::<u32>(ib + 8) }` while the branch below already treats
   `ib == 0` as unindexed. Taken verbatim: `bvh_index_count(packed, ib, read)` returning 0 when both
   are 0, used at the one call site, plus its two unit tests. Provenance: PR #1403, itself a port
   of larpcity/larp PR #6856.
3. **larp `eab552ed` (#6164) — sun-shadow tile count replacement `eae3498e6553afa8`.**
   `git show --stat` is `+368/−8`: new `shaders/replace/eae3498e6553afa8.compute.hlsl` (+112),
   `shaders/replace/b8f3f7979d6bbc50.compute.hlsl` (+8/−8), new
   `crates/larp-shader/tests/shadow_tile_count.rs` (+248). Our `b8f3f7979d6bbc50.compute.hlsl` is
   byte-identical to `eab552ed^` and our tree had no `eae3498e6553afa8` file. All three files taken
   verbatim; the replacement has no `.views`/`.interface` sidecar upstream and none added. The
   build's `dxc` pass picked it up and wrote `target/shader-replace/eae3498e6553afa8.compute.dxil`
   (4,312 bytes) after the source timestamp.
4. **larp `62785bee` (#3958) — denoise ballot taken before the first-lane branch.**
   `git show --stat` is `+40/−8` across `002e93a6cc2aa355`, `0e64f14fae060d04`,
   `96ccb14ef981fd85`, `dbdbf36298727135` `.compute.hlsl`; each file was byte-identical to
   `62785bee^` at all four hunks and the patch applied with `git apply` cleanly. Taken verbatim
   (four files, comments included). No upstream test came with it, so `crates/larp-shader/tests/shadow_ballot.rs`
   pins that each file reuses the pre-branch ballot at both denoise-record sites and no longer
   calls `WaveActiveBallot` after the branch.

## 2. Commits

Counts read from `git show --stat`:

| sha | subject | stat |
|---|---|---|
| `ce316c49` | `test(shader): ray-query TMin clamp tests (upstream 67f33f49, #3586)` | `crates/larp-shader/src/emit/rayquery.rs` 1 file, 549 insertions(+) |
| `aaaba65c` | `cherry-pick(shader): clamp a negative TMin before the ordering check and TraceRayInline (upstream 67f33f49, #3586)` | `crates/larp-shader/src/emit/rayquery.rs` 1 file, 84 insertions(+), 34 deletions(−) |
| `1678ef17` | `test(larp): RT geometry hook index-count tests (larp-amd #1403)` | `apps/larp/src/pieces.rs` 1 file, 22 insertions(+) |
| `a4eab94c` | `cherry-pick(larp): RT geometry hook reads no index metadata without an index buffer (larp-amd #1403)` | `apps/larp/src/pieces.rs` 1 file, 15 insertions(+), 1 deletion(−) |
| `22236c9c` | `test(shader): pin the sun-shadow tile count against the list writer (upstream eab552ed, #6164)` | `crates/larp-shader/tests/shadow_tile_count.rs` 1 file, 248 insertions(+) |
| `40d6b657` | `cherry-pick(shaders): replace the sun shadow tile count eae3498e6553afa8 (upstream eab552ed, #6164)` | `shaders/replace/b8f3f7979d6bbc50.compute.hlsl`, `shaders/replace/eae3498e6553afa8.compute.hlsl` 2 files, 120 insertions(+), 8 deletions(−) |
| `9523b9f6` | `test(shader): pin the pre-branch ballot in the local-shadow trace replacements (upstream 62785bee, #3958)` | `crates/larp-shader/tests/shadow_ballot.rs` 1 file, 45 insertions(+) |
| `121c0d57` | `cherry-pick(shaders): count the local-shadow denoise records on the ballot taken before the branch (upstream 62785bee, #3958)` | four `shaders/replace/*.compute.hlsl` 4 files, 40 insertions(+), 8 deletions(−) |
| `53e22c3e` | `test(shader): gate the TMin clamp validation arm for a warning-free host build` | `crates/larp-shader/src/emit/rayquery.rs` 1 file, 6 insertions(+), 2 deletions(−) |

## 3. Tests and RED

All REDs were measured on this box; the production commit was then restored for the green runs.

| test commit | RED command and output |
|---|---|
| `ce316c49` | `cargo test --locked -p larp-shader --lib --no-run` → exit 101, 5 × E0425: `RECORDED_TRACE_TMIN` (×2), `emit_ray_valid` (×2), `emit_trace_ray_inline` not found. |
| `1678ef17` | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (with `pieces.rs` at `1678ef17`) → exit 101, 1 × E0432: unresolved import `super::bvh_index_count` at `pieces.rs:538:9` (the test module's import; the predicted E0425 never reached because the import fails first). |
| `22236c9c` | `cargo test --locked -p larp-shader --test shadow_tile_count` (with the new `.hlsl` moved aside) → exit 101, `couldn't read .../shaders/replace/eae3498e6553afa8.compute.hlsl: No such file or directory`. |
| `9523b9f6` | `cargo test --locked -p larp-shader --test shadow_ballot` (with the four `.hlsl` at `9523b9f6`) → exit 101, failed at `shadow_ballot.rs:35`: `missing pre-branch ballot reuse: uint4 _17706 = _17685;`. |

Green host results on the final tree:

- `cargo test --locked -p larp-shader --lib`: exit 0, `67 passed; 0 failed; 4 ignored`, no warnings.
  (Includes both new ray-query unit tests; the Windows-only D3D12 test is compiled by the Windows
  arm and not run.)
- `cargo test --locked -p larp-shader --test shadow_tile_count`: exit 0, `4 passed; 0 failed`.
- `cargo test --locked -p larp-shader --test shadow_ballot`: exit 0, `1 passed; 0 failed`.

Verifier's non-blocking note: the host ray-query tests exercise `emit_ray_valid` and
`emit_trace_ray_inline` directly; the call-site wiring in `ray_query`/`ray_trace` is covered only by
the Windows compile and the Windows-only D3D12 test.

## 4. Gates, as measured

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings, `Finished dev profile in 5.13s` (warm; cold deps build in the same worktree 2m44s) |
| the same with `--features diagnostics` | exit 0, 0 warnings, `Finished dev profile in 24.47s` |
| `cargo test --locked -p larp-shader --lib` (host) | exit 0, 67 passed, 0 failed, 4 ignored, 0 warnings |
| host integration tests `shadow_tile_count`, `shadow_ballot` | exit 0, 4 passed and 1 passed |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 on the fixed tree: `test_check_no_game_data` 8 OK; `test_docs_cli_flags` 4 OK; `test_docs_design_rows` 4 OK; `test_docs_links` 7 OK; `test_docs_list_items` 3 OK; `test_docs_pr_template` 2 OK; `test_docs_repeated_lines` 2 OK; `test_docs_repo_paths` 3 OK; `test_docs_table_ids` 2 OK; `test_docs_table_rows` 2 OK; `test_run_log` 11 OK |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 (over the code commits) |
| replacement build pickup | `dxc` (1.9) run by `apps/larp/build.rs` wrote `target/shader-replace/eae3498e6553afa8.compute.dxil` (4,312 bytes, 15:20:51) after the source (15:18:23); `b8f3f7979d6bbc50.compute.dxil` rewritten 15:20 with the uint binding |

One pre-existing host failure was seen, not introduced here and not fixed: the full
`cargo test -p larp-shader` runs `crates/larp-shader/tests/sources.rs` which fails with
`sources not in larp_shader::sources: ["emit/coherent_views_tests.rs"]`; that file is present at
base `1f59bb53` and absent from `lib.rs` `sources()` there too. The brief's lib-only gate passes.

Correction to `f1fc27b1`: its gate table claimed all 11 docs tests passed, which was false on the
committed head — `tests/test_docs_cli_flags.py` failed on lines 17 and 18 of this record, which
spelled out a git show option whose name the gate read as an unknown CLI flag. Those lines are
reworded above, the per-file results in the table are from the fixed tree, and this follow-up docs
commit fixes `f1fc27b1`. No other stray double-dash word remains in the record; the commit messages
over `1f59bb53..HEAD` contain only `--lib` (a valid cargo flag, in `53e22c3e`'s body).

## 5. What could not be verified (owed to the Wine gate)

- **`bvh_index_count` unit tests run nowhere on Linux**: `apps/larp` is built only for the Windows
  target (checked, not run); the two new unit tests and the actual RT geometry hook were not
  executed. An RT-on run reaching an unindexed geometry with 0 faults (or DRED clean) is owed.
- **TMin clamp at run time**: the host tests assert the emitted `TraceRayInline` TMin argument is
  the clamped value and no `FMax` is emitted; DXIL validation and the Windows-only D3D12 case
  (`negative_tmin_*`, NaN/Inf cases) were not run. RT picture with DRED/breadcrumbs clean is owed.
- **Shadow replacements**: all three new/edited files compile with dxc and the build picks them
  up, but no run loaded them. Shadow-spot before/after picture (no 16×16 sunlight squares,
  no alternating shadow columns, no lost denoise record) and 0 new faults are owed.
- **`sources.rs` pre-existing failure**: left as found; fixing it would change the translator's
  `sources()` identity and is outside this lane.
