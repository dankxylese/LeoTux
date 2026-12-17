# Lane s15-fed-upload — `LARP_FED_GPU_UPLOAD` with the GPU upload-heap capability probe

Branch `lane/s15-fed-upload`, worktree `worktrees/s15-fed-upload`, cut at master `107f1a2d`.
Nothing was launched: no game run, no Wine, no Windows test binary. `cargo check` ran only, on the
Windows target, with `leotux*` units checked empty before each build. `AGENTS.md`, `TODO.md`, the
work register and the tracker are untouched; nothing merged, pushed or rewritten.

## 0. What this lane does

Register row S15 (`5414ec2` — `LARP_FED_GPU_UPLOAD`): the fed graphics heap's card buffer is made in
CPU-mapped `GPU_UPLOAD` memory and announcements are written into it in place, where the 64 KiB
stripe marks say that is as safe as the queued copy it replaces. The existing staging + copy-queue
path stays as the fallback.

The register's probe is in: `D3D12_OPTIONS16::GPUUploadHeapSupported` is queried once
(`host::gpu_upload_heaps_supported`) and logged at `info` once at device init together with the
switch state. When `LARP_FED_GPU_UPLOAD=1` but the capability is false, the line says the run falls
back to the staging path, `fed_buffer_in_gpu_upload_heap` returns `None`, the fed heap is made
unmapped as before, `Shadow::fed_mapping()` is `None`, and `heapfeed::direct` never starts. The
switch is read through `larp_core::switch::on` and is **off when unset** (default off).

## 1. Commits

| sha | what | stat (`git show --stat`) |
|---|---|---|
| `62c0429b` | `test(gpu)`: tests only, first — the stripe state machine (`may_write`, `Marks`: pending copy, first viewer in flight, first fill, cut) and the start-line words for switch on/off × capability true/false. | 3 files, +179: `heapfeed.rs` 3, `heapfeed/direct.rs` 154, `host.rs` 22 |
| `79435a19` | `cherry-pick(gpu)`: the mechanism — capability probe + init line, switch, mapped fed heap, `heapfeed/direct.rs` (532-line upstream module), feed wiring, host cut/executed, manifest classification. | 6 files, +708/-29: `heapfeed.rs` 165 (+/-), `heapfeed/direct.rs` 346 (+/-), `host.rs` 175 (+/-), `perf_flags.rs` 11, `manifest.rs` 7, `shadow.rs` 33 |
| `a5e31484` | `docs(knowledge-base)`: the lane record (first version). | 1 file, +89 |
| `1ed7e7a2` | `fix(gpu)`: verifier round two — `execute_own` cuts its submission number and fires `CutExecuted` after `send_lists`; the sync path fires `CutExecuted` after the group loop; the `LARP_FED_GPU_UPLOAD` row in `docs/environment-variables.md`; a host-free `Marks` test for the present-copy cut stamp. Provenance: upstream larp-amd `5414ec2` / vodka `a446760` (LarpCity #5707). | 3 files, +29/-2: `heapfeed/direct.rs` +14, `host.rs` +14/-2, `docs/environment-variables.md` +1 |
| the commit this table cannot name | `docs(knowledge-base)`: this round-two record update. | — |

Provenance: larp-amd `5414ec2` (the 532-line `heapfeed/direct.rs`, `Shadow::fed_copy` /
`fed_mapping`, `Host::gpu_upload_heaps` / `fed_buffer_in_gpu_upload_heap`) and vodka `505b2e6`,
`ddc2baa`, `a446760` (LarpCity #5707: stripe marks, post-cut `EXECUTED`, `WRITE_ORDER`, epoch wait).
Local adaptation: this tree's single-lock feed path only (no shard path), no object-direct closes
(`bump_epoch_locked` omitted), x86-64 `SFENCE` drain; `push_queued` also marks a merged coalesced
extension pending (the upstream early return did not).

## 2. The RED, predicted

The test commit (`62c0429b`) is tests only and was not built on its own. Predicted failure for
`cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: compilation fails with
`E0432`/`E0425` — `heapfeed::direct` has only its `#[cfg(test)] mod tests` (`Marks`, `Verdict`,
`PENDING`, `SPAN`, `may_write`, `mapped_heap_allowed` unresolved) and `host::fed_gpu_upload_line`
is not defined. These tests are Windows-target-only (`larp-gpu` is `x86_64-pc-windows-msvc`) and
cannot run on Linux; running them is owed to the Wine gate.

## 3. Gates run

Environment as in the lane brief (`CARGO_BUILD_JOBS=1`, `clang-cl-xwin`, `LIB` from the xwin cache,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root:

| command | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 5m 38s`, no warnings/errors in the log |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, `Finished dev profile ... in 1m 15s`, no warnings/errors in the log |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 files OK: check_no_game_data (8), docs_cli_flags (4), docs_design_rows (4), docs_links (7), docs_list_items (3), docs_pr_template (2), docs_repeated_lines (2), docs_repo_paths (3), docs_table_ids (2), docs_table_rows (2), run_log (11) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

### 3.1 Round-two gates (after `1ed7e7a2`)

Same environment, from the worktree root:

| command | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 10.29s`, no warnings/errors in the log |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, `Finished dev profile ... in 7.79s`, no warnings/errors in the log |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 9.26s`, no warnings/errors in the log |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 files OK on the updated tree |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

## 4. Verifier round two

1. `Host::execute_own` advances `STARTED`, so it can take the number a stripe's first viewer carries. It now calls
   `heapfeed::cut(number)` before `send_lists` and fires `CutExecuted` after `send_lists` succeeds, matching upstream
   (larp-amd `5414ec2` / vodka `a446760` route `execute_own` through `Host::submit`) and keeping the invariant that
   every submission number that can retire a viewer is a cut.
2. The sync path fired `CutExecuted` inside the per-group `Ok(())` arm; with diagnostics + `LARP_GPU_TIMING=1` later
   groups could still be unsent. It now fires after the group loop (matching upstream), before `layers_unread`/`FINISHED`.
3. `docs/environment-variables.md` now has the `LARP_FED_GPU_UPLOAD` row: default off, the probe and the
   `GPUUploadHeapSupported` staging fallback.

The new host-free test `a_present_copy_cut_stamps_the_next_submission` pins the stripe stamp after a present-copy cut;
the `execute_own` call site itself needs a live D3D12 `Host` and stays a review/Wine-gate check.

## 5. What is in the tree

- `crates/larp-gpu/src/host.rs`: `gpu_upload_heaps_supported` (cached `D3D12_OPTIONS16` query, shared
  with `card_mapped_buffer_as`), the `info` device-init line, `Host::gpu_upload_heaps`,
  `Host::fed_buffer_in_gpu_upload_heap` (GPU_UPLOAD heap, `LEAD` bytes down, mapped write-only),
  and `CutExecuted` firing `heapfeed::executed` past `ExecuteCommandLists` on both the ahead and
  synchronous paths.
- `crates/larp-gpu/src/perf_flags.rs`: `fed_gpu_upload()` — `LARP_FED_GPU_UPLOAD`, default off.
- `crates/larp-gpu/src/shadow.rs`: `Shadow::fed_mapped`, mapped `fed_copy` branch with the unmapped
  `uav_buffer_in_heap` fallback, `Shadow::fed_mapping()`.
- `crates/larp-gpu/src/heapfeed.rs`: `direct` wiring — `Feed::direct`, `put_direct` under the feed
  lock, in-place bytes written after unlocking under `WRITE_ORDER`, `direct::queued` in
  `push_queued`, `direct::sent` in `drain_for_send`, `cut` / `executed`, the start line and the
  per-frame in-place line.
- `crates/larp-gpu/src/heapfeed/direct.rs`: the 64 KiB stripe marks (`COPY`/`DIRECT`/`PENDING`),
  `may_write`, `Verdict`, `write_order`, `writing`/`written` epoch wait, post-cut window, and the
  upstream unit tests (adapted to this tree's single lock).
- `crates/larp-gpu/src/pipeline/manifest.rs`: `LARP_FED_GPU_UPLOAD` added to `RUNTIME_ONLY` (and
  its env test list); no pipeline description changes with the arm.

## 6. Scope and what is left

The full fed-heap direct mechanism is ported behind the default-off switch, with the staging path
unchanged as fallback. What could not be verified in this lane:

- The Windows test binary (the stripe-mark and start-line unit tests) owes the Wine gate; host Linux
  tests do not apply to `larp-gpu`.
- A run with `LARP_FED_GPU_UPLOAD=1` owes: the device-init line's `GPUUploadHeapSupported` reading
  under vkd3d-proton (if false, the line must say it falls back and the staging path must be taken,
  with `copies`/`/emit` unchanged), and if true, the in-place line (`written in place ... per
  frame`) plus the drop in `/emit` and `copies`.
- NVAPI CVV is not used for the fed heap: the switch gates on `GPU_UPLOAD` /
  `GPUUploadHeapSupported` only, as the register's probe asks.
