# Lane s34-meshreport — host mesh count report binder for LARP_MESH_EXACT

Branch `lane/s34-meshreport`, worktree `worktrees/s34-meshreport`, base master
`51fcc99a`. Brief: `run-dirs/fleet/s34/s34-meshreport-brief.md`; progress log
`run-dirs/fleet/s34/s34-meshreport-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh /
linux/run.sh. No game data, no keys. `crates/larp-shader/src/**/*.rs` was
edited by hand only (no rustfmt run). Nothing merged or pushed.

## 1. What s33 left, and what this lane adds

s33 (`lane/s33-meshexact`, commit `14005e03`) ported upstream larp-amd
`5414ec2`'s shader side: `mesh_report_slot()` (in this tree
`heap_view_slot() + 3`, past `refused_write_slot()`) and
`mesh_report_handle()` writing per-group sums to a 64-bucket x 16-dword
buffer, with the host reserving the slot but binding nothing. Upstream
`5414ec2` and `b6f89491` still have **no host-side binder or reader** for that
slot (`git grep -i mesh_report` there finds only the shader side and one
comment naming "`larp-gpu`'s `meshreport`" that does not exist in the mirror),
so there was nothing to port verbatim; `larp-gpu`'s `loopreport` and
`refusedwrite` are this tree's pattern for a bound report buffer and were
followed.

The report buffer is **diagnostic only** for the lowering. `emit/meshcounts.rs`
computes a mesh program's own vertex/primitive counts in-shader (from the
`m0` sent in `s_sendmsg` 9, clamped to the declared maxima) into
`mesh_counts_set`; `setMeshOutputCounts`, the vertex/primitive culls and the
live liveness guards read that, never the report buffer. The buffer only
receives `atomicBinOp.i32` adds (thread 0 of each group: `GROUPS`, `VERTICES`,
`VERTICES_DECLARED`, `PRIMITIVES`, `PRIMITIVES_DECLARED`, and in verify
`OVER_MAX`, `UNEQUAL`, `CUT_VERTICES`, `CUT_PRIMITIVES`, `CUT_INDICES`;
`FALLBACK_GROUPS` for a program without a plan). No shader reads it back. The
binder still keeps the slot from staying null, so those writes land and the
host can print the counts and verify's verdict; and the switch is now gated on
the binder (fail-safe below), so no translation runs a mesh-exact mode when
the host's side is missing. The s33 `LARP_MESH_EXACT=1` black-texture run was
taken with no binder bound; whether the exact counts themselves are right is
not something this binder can prove — the A/B run below is still owed.

## 2. Commits

One commit: `feat(gpu): host mesh count report binder and reader for
LARP_MESH_EXACT, fail-safe off when unavailable`.

## 3. What was added

- `crates/larp-shader/src/emit/meshreport.rs` (new, pure, no device; in
  `sources()`): the buffer format's reader — `DWORDS` (64 x 16 = 1024),
  `BYTES` (4096), `CELLS` (`mesh_report_cell::USED`), `bucket(group)` (group
  `& 63`), `offset(bucket, cell)` (the shader's own addressing), `Sums`,
  `fold` (buckets into one sum per cell, `u64`; wrapping u32 cells fold as
  their wrapped value), `clear`, `Verdict`/`verdict` (verify's must-be-zero
  cells plus two impossible sums: a clamped count above its declared
  maximum), `Sums::add` (running total) and `line` (the one-line report text,
  stretch + total, verify `clean` / `MISMATCHED` naming each nonzero cell).
- `crates/larp-shader/src/emit/meshexact.rs`: `MeshReportBinder`
  (`Unknown`/`Bound`/`Missing`), `mesh_report_binder()`,
  `set_mesh_report_binder()`; `mesh_exact()` now applies `effective(mode,
  binder)` — a `Missing` binder makes every mode (off, report, verify, live)
  read as `Off`. `summary()` uses the effective mode. Module docs updated.
- `crates/larp-shader/src/emit/mod.rs` (`pub mod meshreport;`, re-exports
  `MeshReportBinder`, `mesh_report_binder`, `set_mesh_report_binder`) and
  `lib.rs` `sources()` (the new file).
- `crates/larp-gpu/src/meshreport.rs` (new, every build — release-visible):
  - `attach(host)` called from `host::create` with the device made and before
    any translation (and before `require_shader_caps`/`note_native_16bit`,
    which can translate): makes the 4096-byte buffer once in
    `Host::shared_buffer(Pool::Diagnostics, BYTES)` (CPU-mapped write-back
    memory, committed, zeroed), names it, sets the binder `Bound`; on failure
    warns once and sets `Missing` (the fail-safe: the switch reads as off;
    the effective mode is part of the cache key and the warm manifest's
    identity, both read after `host()`).
  - `show(heap, first_dynamic)` called from `HostHeap::new` for every view
    heap: with a mesh-exact mode on, requires `slot_at(first_dynamic) ==
    mesh_report_slot()` (the 4th dynamic slot) and binds the buffer there
    with `raw_uav_at(slot, &buffer, 0, BYTES)`; a heap whose slots lie
    elsewhere or a missing buffer warns once and sets `Missing`.
  - `report()` called in the 5 s period block of `host::log` beside
    `undeclared::line` (unconditional, release too): prints
    `mesh_exact_summary()` at INFO when it changes (per-class tally and
    verify's `shape_mismatch`), then for `report`/`verify` reads the mapping
    volatile, folds, clears what it read, accumulates the running total and
    prints `emit::meshreport::line` at INFO (`larp_gpu::meshreport`).
- `crates/larp-gpu/src/descriptor/host.rs`: the reserved fixed slot now
  follows `mesh_exact() != Off` (was `.counts()`, report/verify only) so the
  4th dynamic slot is reserved for every mesh-exact mode and the binder can
  bind it; `crate::meshreport::show(&h, dynamic_base)` after the diagnostics
  loop-report / refused-write shows; comments updated.
- `crates/larp-gpu/src/host.rs`: `let host = Host { .. }; attach(&host);
  Ok(host)` at the end of `create`; `crate::meshreport::report()` in the 5 s
  period block; `mod meshreport;` in `lib.rs`.
- `docs/environment-variables.md`: the `LARP_MESH_EXACT` row rewritten: the
  host binder and its INFO lines, `mesh_exact_summary()` now printed when it
  changes, and the fail-safe (warn once, every mode acts as off and keys as
  off). No new switch: the manifest lists and guard tests are untouched.

## 4. Fail-safe

`set_mesh_report_binder(Missing)` makes `mesh_exact()` return `Off` for every
switch mode, so `Lower` sets `mesh_mode = Off` (maxima form), the shader cache
key and warm manifest identity hash `"0"`, and no report atomics are emitted.
`Unknown` (no host has said) keeps the mode, which is what the crate's host
tests and the `shader_cache`/`manifest` identity probes (no device,
`host_cell().set(None)`) rely on; in a real run `attach` runs inside `create()`
before `host()` returns, so the effective mode is settled before any
translation or identity read. The host warns once at `attach` (allocation
failed) or at `show` (slot not where shaders expect it); warnings name the
mode and say it acts as off.

## 5. Gates (all at this commit, in the worktree)

Env as AGENTS.md (`CC_x86_64_pc_windows_msvc`/`CXX` = `scripts/clang-cl-xwin`,
`AR_x86_64_pc_windows_msvc=llvm-lib`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, cargo-xwin `LIB`,
`CARGO_BUILD_JOBS=2 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`,
cargo with `--locked`):

- GPU tests arm: `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests`: exit 0,
  0 errors, 0 warnings.
- GPU diagnostics arm: `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests --features
  diagnostics`: exit 0, 0 errors, 0 warnings.
- Larp tests arm: `cargo check -p larp --target x86_64-pc-windows-msvc --tests`: exit 0,
  0 errors, 0 warnings.
- Larp diagnostics arm: `cargo check -p larp --target x86_64-pc-windows-msvc --tests --features
  diagnostics`: exit 0, 0 errors, 0 warnings.
- Bare lib arm: `cargo check -p larp --target x86_64-pc-windows-msvc`: exit 0,
  0 errors, 0 warnings.
- Host `cargo test -p larp-shader --lib`: **163 passed, 0 failed, 4 ignored**
  (s33's tests kept; 9 new: 7 in `emit::meshreport::tests` — sizing/layout/
  addressing, fold, clear, verdict, line, `add` — and 2 in
  `emit::meshexact::tests` — `a_missing_binder_fails_the_switch_closed`,
  `the_binder_state_round_trips`).
- `python3 -I tests/test_docs_*.py` and `tests/test_check_no_game_data.py`:
  all exit 0.
- `python3 -I scripts/check_no_game_data.py`: exit 0.

Not run (owed to the orchestrator): the Wine gate (the two new
`larp-gpu::meshreport` tests and the existing `shader_cache`/`manifest` probes;
`larp-gpu` is not a host-testable crate), and any A/B run. The A/B to read:
`LARP_MESH_EXACT=1` visual + frame against off (the s33 attempt-3 black
textures remain unexplained by this lane; a clean `=1` run now also proves the
binder + fail-safe did not disable the mode — look for the `mesh count report:
buffer made …` INFO line), and `LARP_MESH_EXACT=verify` for the counters:
expect the `mesh exact (LARP_MESH_EXACT=verify): mesh programs lowered … forms
compared N, shape_mismatch 0` tally and `mesh count report … verify clean
(must-be-zero all 0)`; any `MISMATCHED` names the cell.

## 6. Open questions

- The s33 `LARP_MESH_EXACT=1` black textures: the report binder binds a
  buffer the live (`1`) lowering never touches; if `=1` still shows black
  textures with the binder bound (and the `buffer made` line present), the
  cause is in the exact lowering itself (wrong counts or placement), not the
  missing binder. This lane cannot settle that without the run.
- `Unknown` binder keeps the mode (needed for the no-device identity probes
  and offline translation); a real run always calls `attach` first. If a
  translation path were ever added that runs without `host()`, its mode would
  be the switch's own until `attach` — none exists today.
- `report` mode's sums clear after each 5 s line; a group's add in the same
  instant as the read or the clear can be lost from that stretch's line (the
  buffer's cells are sums, not per-group slots). Verify's must-be-zero
  counters are printed over the since-start total, so a single occurrence is
  never lost from the verdict.
