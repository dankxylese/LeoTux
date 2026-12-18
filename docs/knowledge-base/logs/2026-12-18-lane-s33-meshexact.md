# Lane s33-meshexact — LARP_MESH_EXACT exact lowering (fleet s33, wave 2)

Branch `lane/s33-meshexact`, worktree `worktrees/s33-meshexact`, base
`d4fc2c1b`. Brief: `run-dirs/fleet/s33/s33-meshexact-brief.md`; progress log
`run-dirs/fleet/s33/s33-meshexact-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh /
linux/run.sh. No game data, no keys. `crates/larp-shader/src/**` was edited by
hand only (no rustfmt run). Nothing merged or pushed.

Upstream: larp-amd `5414ec2` (4.7; also the state of `emit/meshexact.rs`,
`emit/meshcounts.rs`, `lower.rs`'s meshcounts hooks and `shader.rs`'s report
buffer in `refs/remotes/mirror/main` `b6f89491` — the only difference in those
files between the two is unrelated) and `emit/meshexact.rs`'s `LARP_MESH_COUNTS`
neighbour, which is a different switch not ported.

## 1. Commit

One commit: `cherry-pick(shader): LARP_MESH_EXACT exact lowering — live
counts, verify's second form, report buffer (upstream larp-amd 5414ec2)`.

## 2. What was ported

- `crates/larp-shader/src/emit/meshexact.rs`:
  - Modes `Off`, `Report`, `Verify`, `Live` (`MeshExact::name()`, `counts()`),
    the thread-local `FORCE` + `forced()` + `with_mode()` hooks, `Shape`,
    `dominates_all()`, `tally()`, `tally_shape()`, and verify's comparison
    counts in `summary()`.
  - Parse follows upstream's words with **this tree's default off**: unset,
    `0`, `off`, `""` -> off; `report`, `verify`, `1`/`on` as upstream. Upstream
    does **not** accept `live` (only `1`/`on`, plus unset = live there); `live`
    stays unknown here, off and named once on standard error, so the switch's
    documented accept list matches the code. Unsupported values still key as
    off (effective mode).
  - Kept this tree's per-program `MESH-COUNTS <hash>: ...` stderr line in
    `report` mode (`reported`), now alongside upstream's report-buffer adds.
  - `plan()` is unchanged from s32 (already upstream's).
- `crates/larp-shader/src/emit/meshcounts.rs` (new, adapted from upstream
  `emit/meshcounts.rs`):
  - `mesh_exact_live()`, `mesh_counted()`, `mesh_wrote()`, `mesh_counts_at()`
    (counts clamped to the declared maxima; `Live` makes the count call and
    pre-culls; `Report`/`Verify` add to the report buffer; `Verify` adds
    `over_max` and per-host-wave `unequal`), `mesh_fallback_group()`,
    `mesh_check_vertex()`, `mesh_check_primitive()`, `mesh_report_at()`,
    `mesh_add()`/`mesh_add_if()`, `mesh_shape_now()`, `settled()` and `alike()`.
  - `settled()` runs verify's second lowering under `with_mode(Live, ..)` and
    compares shapes; `shape_mismatch` counts and the first 8 hashes are in the
    summary.
- `crates/larp-shader/src/emit/lower.rs` hooks (all hand-ported to this tree's
  `Lower`/`Fixed`/`Parts`, no `Shared` here):
  - `mod meshcounts;`, `mesh_mode`/`mesh_plan`/`mesh_class`/`mesh_counts_set`/
    `mesh_report`/`mesh_shape`/`mesh_call`/`mesh_writes` fields and init.
  - Mesh plan computed for every non-off mode (not just `report`).
  - `lower()`'s `Ok` arm: report stderr line in `report`, then
    `meshcounts::settled(parts, &l)` unless inside verify's forced pass.
  - Block exit after `close_span` calls `mesh_counts_at` at the plan block;
    `mesh_shape_now()` before `pair_lanes`; `Lowered::mesh_shape` added.
  - `mesh_prologue`: `mesh_exact_live()` skips the entry count call/culls;
    maxima path adds `mesh_counted`, extracted `mesh_pre_cull(mesh, p, always)`
    (with `mesh_wrote(2)` on each `emitIndices`) and the fallback-group tally.
  - `export()`: live own-count guard per lane (`IULT` against vertex/primitive
    count), `mesh_check_vertex` at position export, `mesh_wrote`.
  - `emit_indices()`: live own-primitive-count guard, `mesh_check_primitive`
    (culls a primitive naming a vertex past the count in live; counts in
    verify), `mesh_wrote(2)`.
- `crates/larp-shader/src/emit/shader.rs`: `MESH_REPORT_BUCKETS = 64`,
  `MESH_REPORT_DWORDS = 16`, `mesh_report_cell` (all 12 cells upstream uses),
  `mesh_report_handle()`. **Slot seam:** upstream's `mesh_report_slot()` is
  `heap_view_slot() + 2`, which in this tree is `refused_write_slot()` (s32's
  counter; upstream 5414ec2 has no such slot). `mesh_report_slot()` here is
  therefore `refused_write_slot() + 1` (`heap_view_slot() + 3`), with a unit
  test pinning the order.
- `crates/larp-shader/src/emit/bitcode.rs`: added upstream's
  `Module::block_count()` (used by `mesh_shape_now`'s dominance graph).
- `crates/larp-shader/src/emit/mod.rs`: re-exports `MESH_REPORT_BUCKETS`,
  `MESH_REPORT_DWORDS`, `mesh_report_cell`, `mesh_report_slot`.
- `crates/larp-shader/src/lib.rs`: `sources()` gains `emit/meshcounts.rs`.
- `crates/larp-gpu/src/descriptor/host.rs`: reserves the fixed dynamic slot
  while `mesh_exact().counts()` (`report`/`verify`) so no host view allocation
  lands on `mesh_report_slot`.
- `crates/larp-gpu/src/shader_cache.rs` and
  `crates/larp-gpu/src/pipeline/manifest.rs`: key the **effective mode name**
  (`0`, `report`, `verify`, `1`) instead of a bool; probe tests updated
  (`report`/`verify`/`1` distinct, `on == 1`, `live`/`yes` == off). Manifest
  `RUNTIME_ONLY` still lists `LARP_MESH_EXACT`; comment updated.
- `docs/environment-variables.md`: `LARP_MESH_EXACT` row rewritten for the
  four modes, default off, report-buffer slot, verify counters, summary.

## 3. Not taken / seams

- **Host-side report buffer reader/binder: absent in upstream 5414ec2 too.**
  Upstream has `mesh_report_slot()` and `mesh_report_handle()` (shader side) but
  `git grep` finds no host consumer or `raw_uav_at` binding for the slot in that
  commit. Faithful port therefore adds the shader-side report buffer and the
  host slot reservation only; the slot stays null, so report/verify atomics do
  nothing and verify's runtime counters are not observable until a host
  `meshreport` reader is written (owed). Verify's translation-time second
  lowering + shape comparison still runs and is reported by
  `mesh_exact_summary()` (no caller prints it, as upstream).
- `LARP_MESH_COUNTS=exact` (upstream's separate switch, `mesh_request` /
  `mesh_counts_now`, LDS counts) is **not** this lane's pick and is not ported;
  none of its hunks were taken.
- Upstream defaults `LARP_MESH_EXACT` on (live); this tree defaults off per the
  brief (conservative: wrong counts are missing geometry). Live is opted in
  with `LARP_MESH_EXACT=1` (or `on`).
- `live` as a switch word is not accepted, matching upstream's `parse`; it is
  named on stderr and keys as off.

## 4. Gates (all at this commit, in the worktree)

Env as AGENTS.md (`CC_x86_64_pc_windows_msvc=scripts/clang-cl-xwin`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, cargo-xwin `LIB`,
`CARGO_BUILD_JOBS=2 nice -n 19`, rustup `1.98.1-x86_64-unknown-linux-gnu`):

- Tests arm: `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`:
  exit 0, 0 errors, 0 warnings.
- Diagnostics arm: `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests
  --features diagnostics`: exit 0, 0 errors, 0 warnings.
- Bare lib arm: `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare):
  exit 0, 0 errors, 0 warnings.
- GPU tests arm: `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`:
  exit 0, 0 errors, 0 warnings.
- GPU diagnostics arm: `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
  --features diagnostics`: exit 0, 0 errors, 0 warnings.
- Host `cargo test --locked -p larp-shader --lib`: **150 passed, 0 failed, 4
  ignored** (includes `emit::meshexact::tests::the_switch_parses_with_off_default`
  and `the_report_buffer_slot_is_past_the_refused_write_counter`).
- `python3 -I tests/test_docs_*.py`: all 9 files exit 0.
- `python3 -I scripts/check_no_game_data.py`: exit 0.

Not run (owed to the orchestrator): the Wine gate for the two new probe tests
in `shader_cache` / `manifest`; any A/B arm (`LARP_MESH_EXACT=1` vs off) or
translated-code validation on the live route. A run with `LARP_MESH_EXACT=1`
is the first real exercise of exact lowering; `LARP_MESH_EXACT=verify` would
exercise the second lowering/shape comparison (counters only observable once a
host reader exists).

## 5. Open questions

- Should a host-side `meshreport` module bind `mesh_report_slot` and print the
  bucket sums/counters (the missing half of verify)? Upstream 5414ec2 leaves it
  shader-only; a later upstream commit was not in the brief's range.
- `LARP_MESH_EXACT=report` now changes emitted code (report-buffer atomics to a
  null slot) in addition to its s32 stderr lines; the cache key already
  distinguishes `report`, `verify` and `1` by mode name, so a warm cache from
  s32's report-only build is invalidated once (source digest change anyway).
