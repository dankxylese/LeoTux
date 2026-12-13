# Lane s13-cbv-slot — a heap slot that holds a texture is no longer read as a constant buffer

Branch `lane/s13-cbv-slot`, worktree `worktrees/s13-cbv-slot`, from master `264c7a77`. Brief: port
larp-amd `5414ec2`'s **CBV-vs-buffer-view hunks only** (that commit is a 697-file re-base), test first,
so that a heap-indexed descriptor slot holding a `Texture2D` — or a null texture descriptor — is never
read as a constant buffer.

Nothing was launched: no game run, no Wine, no Windows test binary. Host tests of the pure crate were
run, and `cargo check --tests` for the Windows target. `docs/knowledge-base/TODO.md`, the work register
and the tracker are untouched; nothing merged, pushed or rewritten.

## 0. The hole, and what closes it

`SLOT_STRIDES` (`crates/larp-shader/src/emit/shader.rs`) is the host's table of dwords by view-heap
slot, read by a shader that picks a descriptor from the heap at an index it computes. Before this lane
its rule was "a buffer view is a stride that is not 0; anything else is read as a constant buffer".
So a slot holding a `Texture2D`'s descriptor, or a null one, reached `cbufferLoadLegacy` — an
`SQ_IMG_RSRC` descriptor read through `SQ_BUF_RSRC`, which **faults on RDNA** — and a genuine constant
buffer view's slot reached the raw-buffer path, whose slot the host never makes.

Three parts, the port:

| where | what |
|---|---|
| `crates/larp-shader/src/emit/shader.rs` | `pub const SLOT_STRIDE_CBV: u32 = VIEW_STRIDE_BITS;` — **`0x3fff_ffff`** (`(1 << 30) - 1`), re-exported from `emit` |
| `crates/larp-gpu/src/descriptor/host.rs` | `HostHeap::note_buffer`: the dword written for a slot is the stride, **`SLOT_STRIDE_CBV` for a `View::Constant`**, else `0` |
| `crates/larp-shader/src/emit/lower.rs` | `Lower::buffer_slot` (non-zero **and** not the sentinel) and `Lower::cbv_slot` (is the sentinel), at the three places that read a heap slot |

The sentinel's exact semantics: it sits **inside** `VIEW_STRIDE_BITS`, so `VIEW_INTEGER` (bit 31) and
`VIEW_SIGNED` (bit 30) stay clear and `Lower::slot_stride` (which masks with `VIEW_STRIDE_BITS`) hands
it on verbatim; a buffer view's real stride is at most 2048, so the two are disjoint; `0` stays "no
buffer view, no constant buffer" — a texture's descriptor, a null descriptor, or nothing. The table is
thus a partition: `{0} ∩ {sentinel} ∩ {1..=2048}` — buffer view, constant buffer view, neither.

The three predicates, by site (line numbers as of `270ac629`):

1. **the descriptor's data read** — `Lower::smem`'s `s_buffer_load_dword*` (`lower.rs:8480`): raw
   loads under `buffer_slot`, `cbufferLoadLegacy` under `cbv_slot`. Was `stride != 0` / `stride == 0`.
   This is the fault the brief names.
2. **the narrow d8/d16 read** (`lower.rs:14259`): the two raw dword loads now run under
   `guard AND buffer_slot` instead of `guard`; the value falls back to 0 where the slot is not a
   buffer view.
3. **the plain raw read** (`lower.rs:14531`): a new block ahead of the generic path, guarded on
   `guard AND buffer_slot`, returning 0 where the slot is not a buffer view.

The host side does not change what it *makes*: `note_buffer` still keeps a `View::Constant` out of the
heap's buffer-view set, so the heap pass does not materialize CBV slots — that is upstream's shape and
part of the risk below.

## 1. Commits

| sha | what | state |
|---|---|---|
| `9b0d1546` | `test(larp-shader)`: the translator test — a synthetic compute program that reads one dword of its heap slot's data, and the emitted comparisons counted from the DXIL bitcode records. `dxil_records` became `pub(super)`. No production code. | **RED**: `not-equal: [33, 36, 32, 33]`, left 2, right 3 |
| `872567ed` | `test(larp-shader)`: `path_of`, the CPU model of the guards, and three tests — one per slot kind — over every dword the host can write for a slot. No production code. | **RED**: the test target does not build, `error[E0425]: cannot find value SLOT_STRIDE_CBV in module super::super::shader` (6 errors) |
| `270ac629` | `feat(larp-shader,larp-gpu)`: the port itself — the const, the host's match arm, the three predicates, and `buffer_slot` / `cbv_slot` as the single home of the two comparisons. | **GREEN** |

The two test commits are what the brief asked for: tests alone, committed before the fix, each with a
failure measured on this box rather than argued.

`9b0d1546`'s RED is the behavioural one: on the pre-fix code the emitted guards over the slot's dword
are `{ne 0, eq 0}` — two not-equal comparisons where the fixed code has three, and one `and` where it
has two. `58727ea0`'s RED is the contract one, the same shape the register's other test-first commits
record: the sentinel the model names does not exist yet.

## 2. The tests

`crates/larp-shader/src/emit/lower.rs`, `mod slot_kind_tests` (`#[cfg(test)]`, so it is compiled only
for the host test target — `cargo test -p larp-shader`, which a Linux box can run; the crate's D3D12
tests behind `emit::buffer_tests` need Windows and were not run):

| test | what it pins |
|---|---|
| `a_buffer_view_is_read_as_raw_bytes` | strides 1/4/12/16/2048, with and without the integer marks, are `Path::Buffer` — the raw path |
| `a_constant_buffer_view_is_read_with_cbuffer_loads` | `SLOT_STRIDE_CBV` is the **only** dword that is `Path::Constant`, over the whole swept set |
| `a_null_or_texture_descriptor_is_read_by_neither_path` | `0` is `Path::Neither`; and the three kinds are a partition of what the host writes |
| `a_heap_slots_data_read_is_guarded_on_a_buffer_view_and_not_a_constant_buffer` | the translated program emits 3 not-equal, 1 equal comparison and 2 `and`s, and both a `rawBufferLoad` and a `cbufferLoadLegacy` — i.e. both paths exist and each is guarded |

The fourth test is a **shape** assertion: it counts `INST_CMP2` predicates and `and` binops in the
emitted function (the idiom `int_image_load_tests` already uses for `binops` and `dxil_ands`). It can
say that a third comparison and a second `and` appeared; it cannot say the compared constant is
`0x3fff_ffff`, because the bitcode's operands are relative value ids and resolving them is not worth
its fragility. The semantic claim — which kind takes which path — is carried by the CPU model
(`path_of`) in the other three tests. Said plainly: no test here evaluates the emitted predicate at
run time; that is what the run below is for.

The host side (`note_buffer`'s match arm) has no test that can run here: the `larp-gpu` suite is the
Wine gate, which is the orchestrator's. Upstream did not carry one either — its coverage was the GPU
side of `buffer_tests`.

## 3. Gates, as measured

| gate | result |
|---|---|
| `cargo test --locked -p larp-shader` (host) | **60 tests: 56 passed, 0 failed, 4 ignored**; `crates/larp-shader/tests/gfx10_decode.rs` 2 passed; `crates/larp-shader/tests/sources.rs` 1 passed; the 4 slot-kind tests pass |
| `cargo check --locked -p larp-shader -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **exit 0**, 1m33s, no warnings |
| the same with `--features diagnostics` | **exit 0**, 22s, no warnings |

Cold and warm both respected: no cargo ran while any `leotux*` unit was active (checked before each
build), `CARGO_BUILD_JOBS=1 nice -n 19` throughout.

## 4. Risk, named

**Over-eager CBV detection empties CBV loads.** A heap-indexed *constant buffer* read now takes
`cbufferLoadLegacy` on a heap slot that the host's heap pass does not necessarily make: `note_buffer`
keeps `View::Constant` out of the buffer-view set, so a slot only gets a real CBV when a draw mirrors
it (`HostHeap::mirror`, `for_draw`). Where the slot is a null CBV the load gives 0 — silently empty,
not a fault. The class that would show it is the **indirect mesh draws**: `BatchCullMeshlets`,
`BatchCullPreSkinnedMeshlets`, `BatchCullBatchCSMeshlets` read their batch records, mesh headers and
instance transforms through heap slots, and the pre-fix comment in `lower.rs` records that reading
those slots the wrong way passed no meshlet and every indirect mesh draw ran empty.

A run of this lane must therefore read:

- **the cull pass still draws** — non-zero instances in the meshlet-cull compute passes (the
  `LARP_CARD_TIMES` / stage rows that name them, and the draw counts per frame in the frame line);
- **zero DRED page faults past the view heap** — the fault class this lane exists to close
  (`LARP_DRED`, the page-fault rows: none whose address lies past the view heap's end);
- **no visual change** — the geometry that draws before is the geometry that draws after: the cull
  output count per frame and the frame's draw list unchanged, and a scene with indirect mesh geometry
  (the dense route) sane by eye.

Falsifiers that would void the run: a cull pass at 0 instances; any DRED page fault past the view
heap; the draw count per frame below the pre-lane band at the same route.

## 5. What could not be verified here

- **No run.** The three readings above are the run's, not this lane's; this lane launched nothing.
- **No Wine gate** for `larp-gpu` — the host-side arm is compiled, not exercised.
- **No evaluation of the emitted predicates.** The shape test counts comparisons; it does not show
  that a dword of `0` makes both paths fall through at run time.
- **Whether the title's heap-indexed CBVs are materialized at all** on the paths that matter (a draw
  mirroring the slot vs. not). If they are not, the risk above is live for CBV reads and the run's
  cull-instance reading is what settles it. Upstream's `5414ec2` carries the same shape, with the same
  open question.
- **The `d16`/narrow path** (site 2) and the **plain raw path** (site 3) are compiled and their guards
  are in the emitted code for programs that reach them, but neither test program reaches them: only
  site 1 is exercised by the translator test.
