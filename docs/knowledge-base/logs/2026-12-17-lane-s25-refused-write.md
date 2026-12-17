# Lane s25-refused-write — a diagnostics counter for heap stores and atomics a refusal guard would drop

Branch `lane/s25-refused-write`, worktree `worktrees/s25-refused-write`, cut at master `107f1a2d`.
Brief: register row S25 — a cheap counter for a refused heap store or atomic, readable from a log,
diagnostics only, with no change to accepted accesses. Test first.

Nothing was launched: no game run, no Wine, no Windows test binary. The work register, TODO and tracker
were not edited; nothing was merged, pushed or rewritten.

## 0. The premise on this master, and the shape chosen

The brief and the s13 lane record (`2026-12-13-lane-s13-cbv-slot.md`) describe an emitted
`Lower::heap_raw_guard` in `crates/larp-shader/src/emit/lower.rs` refusing raw accesses through a
non-buffer heap slot, with four slot-kind counters (`cbv`, `wide`, `placed`, `objects`). **That guard is
not on master `107f1a2d`**: `9df63837` reverted s13's constant-buffer routing and the two repairs.
`grep` finds no `heap_raw_guard`, `SLOT_STRIDE_CBV`, `CBV_SLOTS` or `WIDE_STRIDES` under `crates/`; the
heap-pass line carries `placed`, `objects` and `refused` (`REFUSED_VIEWS`), not `cbv`/`wide`. The s13
record's own §5.2 says s13's fault class is open again after the revert.

Restoring the guard to count it would reinstate the behaviour master deliberately reverted (the smear
diagnosis in `2026-12-12`/`2026-12-13` runs), which is not a diagnostics-only change. The lane therefore
counts at the predicate the guard used, **without dropping the access**: where a heap-picked store or
atomic has a host stride-table dword whose masked stride is `0` (a texture's, a null descriptor's or a
constant buffer's slot on this tree), each lane adds one to a counter. The access itself is byte-for-byte
the same as master's. If s13's sentinel route returns later, the refusal predicate also has to name
`SLOT_STRIDE_CBV`; this is the open seam the record leaves for that branch.

Why this is the cheapest sound counter here: it adds no root UAV argument to every shader with a heap
store and no faults-buffer plumbing in `crate::memory`. It follows the loop report's existing shape
(`crates/larp-shader/src/emit/shader.rs` `loop_report_slot`, `crates/larp-gpu/src/loopreport.rs`): a
reserved view-heap slot after the loop report's, a one-dword raw UAV buffer the host shows in every view
heap when the switch is on, and an `atomicBinOp.i32` add of 1 from the translated shader. The count is
read from the mapping when the heap-pass line in `crates/larp-gpu/src/host.rs` prints.

Switch: `LARP_REFUSED_WRITE_REPORT`, diagnostics builds only (`larp-shader`'s
`refused_write_report()`), documented in `docs/environment-variables.md` and part of
`larp_shader::SWITCHES` (the shader-cache key). Off: the translator emits the same module it did before
(no extra block or handle). On: the counter is added only in the true branch of the `eq 0` refusal test;
accepted buffer-view slots take the join branch and execute no counter code.

## 1. Commits

Counts from `git show --stat`:

| sha | what | stat |
|---|---|---|
| `7552cb49` | `test(larp-shader)`: the refused heap write counter tests — synthetic heap store, atomic and narrow-store fixtures; counter emission, `eq`-0 predicate, branch placement, distinct slot. No production code. | 1 file changed, 238 insertions(+) |
| `8dbca168` | `feat(larp-shader,larp-gpu)`: the counter itself — `refused_write_report`, `refused_write_slot`, `count_refused_heap_write`, `Lower::heap_write_refusal`/`note_refused_heap_write`, the host's `refusedwrite` buffer module and slot reservation, the heap-pass line field, the docs switch row. | 9 files changed, 283 insertions(+), 8 deletions(-) |

The test commit's RED was measured on this box:

```
$ cargo check --locked -p larp-shader --tests
exit 101 — 13 errors: E0425 cannot find function `with_refused_write_report` in module `crate::emit`
(8×), E0425 cannot find function `refused_write_slot` in module `super::super::shader`,
E0432 unresolved import `super::super::shader::refused_write_slot`, E0277 `[String]` sizing from the
unresolved tuple type.
```

## 2. What changed, file by file

- `crates/larp-shader/src/emit/shader.rs`: `refused_write_slot()` (`loop_report_slot() + 1`) and
  `Shader::count_refused_heap_write` (raw UAV handle at that slot, `atomicBinOp.i32` add 1 at offset 0).
- `crates/larp-shader/src/emit/mod.rs`: `refused_write_report()` (`diagnostics` feature and
  `LARP_REFUSED_WRITE_REPORT` not `0`), a thread-local test override
  `with_refused_write_report`, and the `refused_write_slot` re-export.
- `crates/larp-shader/src/emit/lower.rs`: `Lower::heap_write_refusal` (the `eq 0` predicate, combined
  with the lane guard) and `Lower::note_refused_heap_write`, called at the three raw write sites — the
  narrow read-modify-write store, the atomic path, and the generic store path. `refused_write_tests`
  holds the fixtures and five tests.
- `crates/larp-shader/src/lib.rs`: `LARP_REFUSED_WRITE_REPORT` in `SWITCHES`.
- `crates/larp-gpu/src/refusedwrite.rs` (new): one-dword `Pool::Diagnostics` buffer, `show` at the
  reserved slot, `count` reading the mapping. `crates/larp-gpu/src/lib.rs` declares it under the
  `diagnostics` feature.
- `crates/larp-gpu/src/descriptor/host.rs`: reserves the fixed dynamic slots (`fixed = 3` when the
  switch is on, so the slot lies at `dynamic_base + 2`; `loop_report_slot` remains `+1`), and calls
  `refusedwrite::show`.
- `crates/larp-gpu/src/host.rs`: appends `heap stores or atomics through a slot the guard would refuse,
  so far: {refused_writes}` to the existing heap-pass line (`0` without the `diagnostics` feature).
- `docs/environment-variables.md`: the switch's row (what it counts, where it prints, diagnostics only,
  cache key).

## 3. Tests

`crates/larp-shader/src/emit/lower.rs`, `mod refused_write_tests` (`#[cfg(test)]`, host target only):

| test | pins |
|---|---|
| `the_refused_write_counter_is_emitted_for_a_heap_store_and_not_without_the_switch` | switch on adds one `atomicBinOp` and puts the counter slot in the module's constant pool; switch off adds none and leaves the store/ops as before |
| `the_refused_write_counter_is_emitted_for_a_heap_atomic_and_a_narrow_store` | the atomic fixture goes 3 → 4 `atomicBinOp`s, the narrow-store fixture 2 → 3, with the switch |
| `the_counter_is_guarded_on_the_slot_being_no_buffer_view` | the only comparison added by the switch is `eq` against constant `0` (`pred 32`), never `ne` (`pred 33`) |
| `the_counter_runs_only_in_the_refusal_branch` | the `eq 0` comparison is the condition of a conditional branch whose **then** block holds the four dx.op calls of the counter (`createHandleFromHeap`, `annotateHandle`, the offset clamp `binary.i32`, `atomicBinOp`) and branches to the join; the accepted path is the join |
| `the_refused_write_slot_is_past_the_loop_reports` | the slot is `heap_view_slot() + 2` and distinct from `loop_report_slot()` |

No test evaluates the emitted predicate at run time; the structural assertions are as far as the host
translator target goes. `larp-gpu`'s suite is the Wine gate and was not run.

## 4. Gates, as measured

| gate | result |
|---|---|
| `cargo test --locked -p larp-shader` (host) | exit 0; `61 passed; 0 failed; 4 ignored`; integration: `fog_tile_bounds` 3 passed, `gfx10_decode` 2 passed, `page_boundaries` 0, `sources` 1 passed; doc-tests 0; 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings (`Finished dev profile` 5.10s warm) |
| the same with `--features diagnostics` | exit 0, 0 warnings (`Finished dev profile` 5.68s warm) |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 |

No cargo ran while a `leotux*` unit was active (checked before each run), `CARGO_BUILD_JOBS=1 nice -n
19` throughout.

## 5. What could not be verified

- **No run and no Wine gate**: the counter's host path (`refusedwrite::show`, the slot reservation, the
  heap-pass line field) is compiled, not exercised; a diagnostics run with the switch on is owed to the
  orchestrator.
- **No runtime evaluation** of the emitted `eq 0` predicate or the counter's `atomicBinOp`; the host
  D3D12 validation and a run of a shader with a heap store are owed to the Wine gate.
- **The `refused_write_tests` override is `#[cfg(test)]`**; the diagnostics feature build was checked,
  not host-tested with the feature on (host tests ran default features).
- **Predicate scope on a future s13-restore branch**: on master the stride table publishes `0` for
  textures, null descriptors and constant buffer views alike, so the counter counts all three; if the
  `SLOT_STRIDE_CBV` sentinel returns, `heap_write_refusal` must also compare against it to match
  `heap_raw_guard`. It is deliberately not guessed here.
- **Counter wrap**: the one-dword counter wraps at 2^32 adds; no saturation is attempted (one word per
  refused lane, diagnostics only).
- **Accepted accesses**: unchanged with the switch off; with it on, an accepted lane executes the added
  `eq 0` test and branches to the join before the access, with no memory access or store added.
