# Lane s31-twins-barriers — twins, legacy barrier holds, card_constants barriers, two larp-amd switches

Branch `lane/s31-twins-barriers`, worktree `worktrees/s31-twins-barriers`, cut at master `7548613b`.
Brief: `../run-dirs/fleet/s31/s31-twins-barriers-brief.md` (fleet s31, 2026-12-18). Files touched:
`crates/larp-gpu/src/list.rs`, `resource.rs`, `barriers.rs`, `draw.rs`, `passes.rs`, `host.rs`,
`crates/larp-gpu/src/pipeline/{host.rs,host/tests.rs,make.rs,manifest.rs}` and
`docs/environment-variables.md` (two rows). No other lane's files were touched (`rt.rs`, `mips.rs`,
`pieces.rs`, `allocators.rs` and shader sources are untouched); no game data, no keys, no shader
contents. Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.

## 1. Commits

Counts from `git show --stat` at each commit.

| sha | subject | files and counts |
|---|---|---|
| `0f162c34` | `cherry-pick(list): retain depth twins and owned textures on HostList in host_barrier (upstream f93a07e9, larpcity/larp#4011)` | `list.rs` +254/−47 (matches upstream stat exactly) |
| `482ebba3` | `cherry-pick(list,resource): legacy barrier holds via LegacyOperand and saturating subresource range state (upstream vodka 0baee1c, #1756)` | `list.rs` (replaces the `0f162c34` shape: LegacyOperand/legacy_barrier/host_barrier + `legacy_tests`), `resource.rs` (+99/−29 effective; Layouts::state, stated, layout_tests); 373 insertions, 247 deletions over the two files |
| `9fb024ef` | `cherry-pick(host): clamp a twin copy's subresource range to the texture (upstream 17ee07f4, larpcity/larp#5563, #5576)` | `host.rs` +71/−7 (matches upstream stat exactly) |
| `e341f616` | `cherry-pick(host): accept ALL_SUBRESOURCES with trailing fields for stencil twins (upstream 2ba567bc, larpcity/larp#252)` | `host.rs` +53/−3 (upstream +54/−4; one hunk skipped, below) |
| `b7ac5d75` | `cherry-pick(barriers,host): scoped enhanced buffer barriers for card_constants_at copies (upstream vodka 17b0a51)` | `barriers.rs` +192/−0, `host.rs` +1/−15 |
| `8c5b6793` | `feat(pipeline): LARP_DEPTH_ONLY_WAIT — a draw into a depth target alone waits for its pipeline (upstream larp-amd 5414ec2)` | `pipeline/host.rs` +7, `pipeline/host/tests.rs` +18, `pipeline/make.rs` +15/−2, `pipeline/manifest.rs` (+7/−4 incl. one reformat), `docs/environment-variables.md` +1 |
| `1a197660` | `feat(barriers,draw): LARP_EXP_WINDOW_CULL_ORDER — a UAV barrier after each window cull dispatch (upstream larp-amd b6f89491, PR 1127)` | `barriers.rs` +63/−1, `draw.rs` +15, `passes.rs` +4/−1, `pipeline/manifest.rs` +8/−2 (includes restoring the two lines the previous commit's edit had joined), `docs/environment-variables.md` +1 |
| `b4bff3a2` | `fix(gpu): make the legacy_tests probe compile in the larp-gpu test target` | `resource.rs` +1/−1 (`HostTexture::own` pub(crate)), `list.rs` +1 (Alignment in the ignored probe's desc) |

## 2. Pick accounting

### Pick 1 — larp `f93a07e9` (#4011)
- Upstream enumeration: 1 file (`list.rs`), 1 code hunk (host_barrier + resolve_legacy_barrier +
  LegacyBarrierHost) and 1 test hunk (`legacy_barrier_tests`, 4 tests).
- Taken: the code hunk verbatim; the 4 tests unchanged (appended after the existing test modules,
  the only adaptation).
- Not taken: nothing. (Both were superseded in `482ebba3` by the next pick's `LegacyOperand`
  shape, which keeps the same retention semantics; `legacy_barrier_tests` was removed there as it
  named the replaced items.)

### Pick 2 — vodka `0baee1c` (#1756), the GPU parts
- Upstream enumeration: `list.rs` 3 hunks (LegacyOperand/legacy_barrier/host_barrier; tests
  `legacy_tests`) and `resource.rs` 2 hunks (Layouts::state + layout_tests; `stated`).
- Taken: `list.rs` production hunks hand-reconciled onto the `f93a07e9` code (upstream hunks 1–2
  predicate on the pre-`f93a07e9` text and conflict against it); `resource.rs` 2/2 hunks applied
  via `patch -F3`. `legacy_tests`: 2 unit tests verbatim; 2 `#[ignore]` D3D12 tests adapted
  (`D3D12_RESOURCE_DESC1` with `Alignment` for this tree's `create_at_address`,
  `list.reset(crate::allocators::Opened::Title)`, no `note_gpu_work` here). `layout_tests`: 2 tests
  taken, membership check inlined as a local `subresource_in_range` in the test module (this tree's
  `barriers.rs` has no `subresource_in_range`; its predicate matches the specification's range
  membership with `saturating_add` ends).
- Not taken: the other features of the same commit (capture/photo, copyback, hooks,
  descriptor/host.rs, host.rs capture wiring, hle display, primitive.rs) — outside this lane's picks.
- Follow-up `b4bff3a2`: `HostTexture::own` made pub(crate) for the ignored test; the ignored probe's
  desc gains `Alignment`.

### Pick 3 — larp `17ee07f4` (#5563/#5576)
- Upstream enumeration: `host.rs` 3 hunks, 4 tests (`twin_copy_indices_tests`).
- Taken: 3/3 hunks clean (stat identical) and all 4 tests verbatim.
- Not taken: nothing.

### Pick 4 — larp `2ba567bc` (#252)
- Upstream enumeration: `host.rs` 3 hunks (`enter_layout`, helper + `record_twin_copy`,
  `HostList::twin_copy`) and 3 new tests.
- Taken: `const fn is_all_subresources`, `record_twin_copy`'s `whole`, `HostList::twin_copy`'s
  stencil-plane check, and all 3 new tests (appended to `twin_copy_indices_tests`, whose import
  gains `is_all_subresources` and `WHOLE`).
- Not taken: the `enter_layout` hunk — `enter_layout` does not exist in this tree (drift). Our
  `HostList::stated` pushes `(copy, sub, layout)` entries unchanged and `HostTexture::stated`'s
  `Layouts::state` (pick 2) applies them with `saturating_add` and the `u32::MAX`-with-zero-mips
  whole case, so there is no whole-subresource comparison there to switch.

### Pick 5 — vodka `17b0a51`
- Upstream enumeration: `barriers.rs` 3 hunks (ACCESS_CONSTANT_BUFFER; Buffer + record_buffers +
  card_copy_* helpers; unit test in `copy_source_layout_tests`), `host.rs` 2 call sites
  (`card_constants_at`, `card_srv_padded`) + removal of `order_card_copy` + removal of one test,
  `draw.rs` raw-SRV reinterpretation, `apps/larp/src/rain.rs`.
- Taken: `card_copy_before`/`card_copy_after` (17b0a51's version, without the later SYNC_DRAW
  change), `card_copy_barriers_before`/`after`, the unit test (as its own `card_copy_tests` module
  — our tree's tail module `merged_tests` does not `use super::*`), and the `card_constants_at`
  call site hand-ported to this tree's `(buffer, used, readable)` tuple. Supporting infrastructure
  that the hunk depends on and this tree lacks, taken from vodka's `17b0a51^` file: the `Buffer`
  (`D3D12_BUFFER_BARRIER`) struct with its two size asserts, `record_buffers`,
  `ACCESS_CONSTANT_BUFFER`, and the two extra crate imports.
  The upstream `barriers.rs` hunks did **not** land on their own: `patch -F3` "succeeded" by
  inserting the helper block inside `layout_holds`'s `match layout` (discarded with
  `git checkout`), so the block was placed by hand after `record()`.
- Not taken: `card_srv_padded` (absent in this tree), the `order_card_copy` deletion (also absent),
  the `draw.rs` raw-SRV reinterpretation and `rain.rs` (not part of this pick's brief), and
  `7e11294`'s source-side scoping (excluded by the brief: PR #3472 regression).

### Pick 6 — larp-amd `5414ec2` (LARP_DEPTH_ONLY_WAIT)
- Upstream enumeration: `GraphicsState::depth_only()` in `pipeline/host.rs` + its test
  (`depth_only_tests`), `Pending::lasting()` term and doc in `pipeline/make.rs`,
  `depth_only_waits()` in `pipeline/make.rs`, docs row.
- Taken: `depth_only()`, the test (in `pipeline/host/tests.rs`, where this tree's graphics-state
  tests live), the `lasting()` term with the upstream doc comment, `depth_only_waits()`.
- Added for this tree: `RUNTIME_ONLY` and `CODE_READS` entries in `pipeline/manifest.rs` (its guard
  tests require every crate-read switch to be classified), the `docs/environment-variables.md` row.
- Not taken: the rest of `5414ec2` (a whole release commit).

### Pick 7 — larp-amd `b6f89491` (LARP_EXP_WINDOW_CULL_ORDER, PR 1127 / larp PR 5243)
- Upstream enumeration: `barriers.rs` (`Wait::WindowCull`, `WINDOW_CULL`, `window_cull_order`,
  `Wait::after_dispatch`, `global`/`name`/`site` arms, `stats::SITE_WINDOW_CULL` + COUNTERS + line
  clause + test), `draw.rs` (`order_after` at the direct dispatch and at an indirect `DISPATCH`,
  and the fn), `passes.rs` (`WAIT_WINDOW_CULL`, `CAUSES`, cause string, `by()` arm), docs row.
- Taken: all of the above, adapted: this tree's `stats` already has `SITE_STRUCTURE_COPY_*` (34/35)
  and `GLOBAL_ENTRIES` (36), so `SITE_WINDOW_CULL` is 37 and `COUNTERS` 38; this tree's `passes.rs`
  already uses cause indices 18/19 for structure copies, so `WAIT_WINDOW_CULL` is 20 and `CAUSES`
  21; the per-site stats line keeps this tree's structure-copy clause and adds the window-cull one.
  `order_after` placed before `groups_of`, called after the `match group_base(p)` dispatch block and
  after the `ExecuteIndirect` block when `kind == DISPATCH`.
- Added for this tree: `RUNTIME_ONLY`/`CODE_READS` entries and the docs row.
- Not taken: the rest of `amd-4.7.4`.

## 3. Gates

Environment exactly as the common brief (`CC/CXX_x86_64_pc_windows_msvc=$PWD/scripts/clang-cl-xwin`,
`AR=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`),
from the worktree root, outputs captured to files and exit codes read directly:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 3m 16s`, `RC=0` (first run); re-run after the test-only fix: `0.58s`, `RC=0`; `^error`/`^warning` matches: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | `Finished ... in 26.28s`, `RC=0`; `^error`/`^warning` matches: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | `Finished ... in 4.46s`, `RC=0`; `^error`/`^warning` matches: 0 |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (extra — see below) | first run `RC=101`: `E0063: missing field Alignment in initializer of D3D12_RESOURCE_DESC1` at `list.rs:3709` (the ignored probe); after `b4bff3a2`: `Finished ... in 16.45s`, `RC=0`; `^error`/`^warning` matches: 0 |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` (extra) | `Finished ... in 36.35s`, `RC=0`; `^error`/`^warning` matches: 0 |
| `for t in tests/test_docs_*.py; do python3 -I "$t"; done` | 9 scripts OK (4, 4, 7, 3, 2, 2, 3, 2, 2 tests) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

**Note on the gate:** `-p larp --tests` checks the `larp` package's test targets and compiles
`larp-gpu` only as a dependency — it does not compile `larp-gpu`'s own `#[cfg(test)]` modules. Every
new test in this lane lives in `larp-gpu`, so the `-p larp-gpu --tests` arm was added; it is what
caught the `Alignment` error above. Recommend making it part of the standard gate.

No warning appeared in one arm and disappeared in another: there were none in any arm.

## 4. Owed to the orchestrator (Wine / runs)

- **Wine test gate (`larp-gpu` test binary), new tests:**
  `list::legacy_tests::alias_resolution_commits_both_owners_or_neither`,
  `list::legacy_tests::only_uavs_prefer_the_twin_and_null_operands_stay_global`,
  `resource::layout_tests::stated_ranges_match_barrier_membership_even_when_ends_overflow`,
  `resource::layout_tests::flat_and_whole_updates_return_to_a_single_layout`,
  `host::twin_copy_indices_tests::*` (7 tests: 4 from `17ee07f4`, 3 from `2ba567bc`),
  `barriers::card_copy_tests::card_copy_barriers_synchronize_source_and_slab_for_direct_and_compute_lists`,
  `barriers::tests::the_window_cull_alone_orders_its_writes_for_everything_after`,
  `pipeline::host::tests::a_pipeline_with_a_depth_target_alone_is_depth_only`,
  and the `pipeline::manifest::tests` guard tests (`every_switch_the_crates_read_is_classified`,
  `the_code_side_list_names_the_known_reads`, `every_switch_our_launchers_export_is_classified`).
  Two `#[ignore]` D3D12 probes in `list::legacy_tests` (`depth_uav_retains_only_the_colour_twin_…`,
  `real_list_retains_legacy_resources_until_completed_or_abandoned_reset`) compile only; running
  them needs an isolated device and is optional (they were `#[ignore]` upstream too).
- **A/B runs owed (not run here):**
  - `LARP_DEPTH_ONLY_WAIT=0` vs default with `LARP_PIPELINE_WAIT_MS=<n>`: confirm the shadow cache
    commits (no missing shadows for the first 15–30 s), the switch reads as on in the log, and no
    lasting depth-only draw is dropped (`with its pipeline still being made`).
  - `LARP_EXP_WINDOW_CULL_ORDER=0` vs default at night: night-window flicker / tint swaps gone; the
    per-site barrier count `after the window cull` appears (`LARP_CARD_TIMES` release line or the
    diagnostics `host barrier calls per frame by site` line) and is 0 with `=0`; cost measured.
  - `card_constants_at` enhanced buffer barriers: promoted 4-byte GPU counters / rain streaks
    (vodka's finding), no device removal, barrier counts as expected.
  - Legacy barrier holds (picks 1–2): the crash/retention class (depth twins / owned textures
    released before submit) does not fault; no added cost.

## 5. Open questions / caveats

- `pipeline/host.rs` and `pipeline/host/tests.rs` are outside the brief's file list but
  `GraphicsState` lives there; `depth_only()` and its test were added there. `docs/environment-variables.md`
  gained two rows (one per switch) — also outside the list, needed so the switches are documented.
- `resource.rs`'s `HostTexture::own` became pub(crate) (only used by the ignored test).
- The two `legacy_tests` integration probes in `list.rs` remain `#[ignore]` and unrun; their
  adaptation to this tree (`D3D12_RESOURCE_DESC1`, `reset(Opened::Title)`, no `note_gpu_work`) is
  compile-verified only.
- Pick 4's `enter_layout` hunk has no counterpart here; if a future merge brings `enter_layout` in
  from upstream, it should reach for `is_all_subresources` with the rest.
- `pipeline/manifest.rs`: the `LARP_WARM_MANIFEST` docs row lists runtime-only families by example,
  not exhaustively; the two new switches are in `RUNTIME_ONLY` and `CODE_READS`.
