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
thus a partition of what the host writes, a disjoint union: `{0} ⊔ {sentinel} ⊔ {1..=2048}` — a
texture's or null descriptor's slot, a constant buffer view, a buffer view.

Every raw access through a descriptor the program picks from the view heap is gated, by one helper,
`Lower::heap_raw_guard` (the host's table must call the slot a buffer view, folded into the per-lane
guard). **Seven** sites call it, and each has a test that dies with it (§2, §5.1). Line numbers as of
`3b256435` — which the third round's own commit did not move, since it changed only tests and this
record:

1. **the descriptor's data read** — `Lower::smem`'s `s_buffer_load_dword*` (`lower.rs:8480`): raw
   loads under `buffer_slot`, `cbufferLoadLegacy` under `cbv_slot`. Was `stride != 0` / `stride == 0`.
   This is the fault the brief names.
2. **the narrow d8/d16 read** (`lower.rs:14274`): the two raw dword loads run under
   `guard AND buffer_slot`; the value falls back to 0 where the slot is not a buffer view. Its loads
   are emitted into the block the guard **opened** — at `270ac629` they went into the block before the
   split, which the writer refuses (`forward reference outside a phi`, §5).
3. **the plain raw read** (`lower.rs:14575`): a block ahead of the generic path, guarded on
   `guard AND buffer_slot`, returning 0 where the slot is not a buffer view.
4. **the plain raw store** (`lower.rs:14524`): the `rawBufferStore` runs only where the slot is a
   buffer view.
5. **the narrow read-modify-write store** (`lower.rs:14329`): a `buffer_store_byte`/`buffer_store_short`
   is a masked pair of `atomicBinOp`s on the dword holding the byte or half, and that pair is guarded
   too. Found by the third verifier round, which saw the guard had no test.
6. **a `buffer_atomic_*` through a heap slot** (`lower.rs:14389`, and its typed-view branch): same.
   An atomic's returned old value falls back to what the VGPR held.
7. **the typed-format read** — `tbuffer_load_format_*` (`lower.rs:14546`): the branch that cuts a raw
   read by a GFX10 buffer format (`format_load`) also makes a **raw** SRV handle of the slot
   (`(11 | u, 0)`) and calls `rawBufferLoad`, so a typed-format load through a slot holding a
   `Texture2D` or a constant buffer is the same `SQ_IMG_RSRC` read through `SQ_BUF_RSRC`. Found by the
   second verifier round.

A store or atomic the guard drops (4–6) is a write the console would not have made either — the
descriptor types do not match — so the drop is deliberate, and the same class as the reads, not a
deliberate omission.

The host side does not change what it *makes*: `note_buffer` still keeps a `View::Constant` out of the
heap's buffer-view set, so the heap pass does not materialize CBV slots — that is upstream's shape and
part of the risk below. It does now count those slots, and count a stride too wide to publish (§5).

## 1. Commits

| sha | what | state |
|---|---|---|
| `9b0d1546` | `test(larp-shader)`: the translator test — a synthetic compute program that reads one dword of its heap slot's data, and the emitted comparisons counted from the DXIL bitcode records. `dxil_records` became `pub(super)`. No production code. | **RED**: `not-equal: [33, 36, 32, 33]`, left 2, right 3 |
| `872567ed` | `test(larp-shader)`: `path_of`, the CPU model of the guards, and three tests — one per slot kind — over every dword the host can write for a slot. No production code. | **RED**: the test target does not build, `error[E0425]: cannot find value SLOT_STRIDE_CBV in module super::super::shader` (6 errors) |
| `270ac629` | `feat(larp-shader,larp-gpu)`: the port itself — the const, the host's match arm, the three predicates, and `buffer_slot` / `cbv_slot` as the single home of the two comparisons. | **GREEN** |
| `f50bb355` | `docs(knowledge-base)`: this record, first round. | — |
| `cdfcd244` | `test(larp-shader)`: the verifier's round — the comparison's constant resolved (not just its predicate), the module's constant pool read, and four more synthetic programs (MUBUF dword load, byte load, store, atomic) through a heap slot. No production code. | **RED**: 5 passed, 3 failed (§5) |
| `16d6ad94` | `fix(larp-shader,larp-gpu)`: `heap_raw_guard` at the five sites the code then had, the narrow read's block fixed, the stride clamp, and the two counters on the heap-pass line (the sixth and seventh sites came in `3b256435` and this round). | **GREEN** |
| `782db550`, `14d81aea` | `docs(knowledge-base)`: the verifier's second round, its six mutations, the counters, and the record's line numbers. | — |
| `3b256435` | `fix(larp-shader,larp-gpu)`: the sixth raw path — the typed-format read — guarded, its program and test; the heap-pass line's two claims and the counter docs corrected; §6 and the refusal-counter text corrected. | **GREEN** (its test's mutation: §5.1 row 7) |
| the third round's commit | `test(larp-shader,docs)`: the seventh site's program and test (the narrow read-modify-write store), and this record's corrections. Its own sha is not written here — a record cannot name the commit it is in; `git log` does. | **GREEN** (mutation row 8) |

The two test commits are what the brief asked for: tests alone, committed before the fix, each with a
failure measured on this box rather than argued.

`9b0d1546`'s RED is the behavioural one: on the pre-fix code the emitted guards over the slot's dword
are `{ne 0, eq 0}` — two not-equal comparisons where the fixed code has three, and one `and` where it
has two. `872567ed`'s RED is the contract one, the same shape the register's other test-first commits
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
| `a_heap_slots_data_read_is_guarded_on_a_buffer_view_and_not_a_constant_buffer` | 3 not-equal, 1 equal comparison and 2 `and`s; both a `rawBufferLoad` and a `cbufferLoadLegacy`; and the **constants**: `eq` against the sentinel and never `eq` against 0, `ne` against both |
| `a_heap_slots_dword_load_is_guarded_on_a_buffer_view` | a MUBUF `buffer_load_dword` through a heap slot: the module compares the slot's dword `ne` against the sentinel and 0, and emits the load |
| `a_heap_slots_byte_load_is_guarded_on_a_buffer_view` | the same for `buffer_load_ubyte`, which goes through the narrow dword-and-shift read |
| `a_heap_slots_store_is_guarded_on_a_buffer_view` | the same for a `buffer_store_dword`, which goes through the plain raw store |
| `a_heap_slots_atomic_is_guarded_on_a_buffer_view` | the same for a `buffer_atomic_add`, which goes through the atomic path |
| `a_heap_slots_typed_format_load_is_guarded_on_a_buffer_view` | the same for a `tbuffer_load_format_x` (32-bit float), which goes through the typed-format read |
| `a_heap_slots_narrow_store_is_guarded_on_a_buffer_view` | the same for a `buffer_store_byte`, which goes through the narrow read-modify-write store |

The constants are read, not counted: `dxil_records` reports each record's own value number (the writer
writes an operand as the distance back to the value read) and `dxil_pool` reads the module's constant
pool, so `comparisons_with_constants` gives `(predicate, constant)`. The data read's test then asserts
`eq` against `0x3fff_ffff` and never `eq` against 0 — the assertion the verifier's first note asked
for, and the one a reverted `cbv_slot` fails (§5). The shape counts stay as a second, coarser check.

What no test here does: evaluate the emitted predicate at run time. The CPU model (`path_of`) and the
emitted constants are as close as the host target comes; the run below is the rest.

The host side (`note_buffer`'s match arm, the stride clamp, the two counters) has no test that can run
here: the `larp-gpu` suite is the Wine gate, which is the orchestrator's. Upstream did not carry one
either — its coverage was the GPU side of `buffer_tests`.

## 3. Gates, as measured

| gate | result |
|---|---|
| `cargo test --locked -p larp-shader` (host) | **66 tests: 62 passed, 0 failed, 4 ignored**; `crates/larp-shader/tests/gfx10_decode.rs` 2 passed; `crates/larp-shader/tests/sources.rs` 1 passed; the **10** slot-kind tests pass |
| `cargo check --locked -p larp-shader -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **exit 0**, 1m33s, no warnings |
| the same with `--features diagnostics` | **exit 0**, no warnings |
| `git diff --check` | exit 0 |
| `tests/test_*.py`, `scripts/check_no_game_data.py` | 11/11, exit 0 |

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
  (the dense route) sane by eye;
- **the two new numbers** on the heap-pass line (§5.2, note 5): `cbv` (slots noted as holding a
  constant buffer view) and `wide` (strides at or above the sentinel, published as 0). `cbv` at 0 is
  the clean reading — no heap-indexed constant buffers exist, so nothing could have been emptied — and
  `wide` at 0 says no buffer view's stride had to be refused a publish.

Falsifiers that would void the run: a cull pass at 0 instances; any DRED page fault past the view
heap; the draw count per frame below the pre-lane band at the same route.

## 5. The verifiers' rounds (PASS WITH NOTES)

Two rounds of notes are gathered here; the third's are §5.2 items 3–6 and the mutation row 8.
Round two: six notes, five fixed, one a record correction — the two that mattered were tests that did
not die with the code they pinned.

### 5.1 The mutations, measured

Each guard reverted on its own, `cargo test -p larp-shader --lib slot_kind`, then the tree restored:

| mutation | result |
|---|---|
| `cbv_slot` reverted to `cmp(eq, stride, 0)` (its body before the port, sited in the fixed code) | `a_heap_slots_data_read_...` **FAILED**: `eq sentinel: [(33, 0), (33, 1073741823), (32, 0), (33, 0)]` — the `eq` now compares against 0. 7 passed, 1 failed |
| the plain raw load's guard deleted (site 3) | `a_heap_slots_dword_load_...` **FAILED**: `ne sentinel: [(33, 0)]`. 7 passed, 1 failed |
| the narrow read's guard deleted (site 2) | `a_heap_slots_byte_load_...` **FAILED**: `ne sentinel: [(33, 0)]`. 7 passed, 1 failed |
| the plain raw store's guard deleted | `a_heap_slots_store_...` **FAILED**: `ne sentinel: [(33, 2)]`. 7 passed, 1 failed |
| the atomic's guard deleted | `a_heap_slots_atomic_...` **FAILED**: `ne sentinel: [(33, 0), (33, 0), (32, 4), (33, 0)]`. 7 passed, 1 failed |
| the narrow read's block capture as at `270ac629` (`b = c`) | `a_heap_slots_byte_load_...` **FAILED**: `panicked at bitcode.rs:1187: forward reference outside a phi`. 7 passed, 1 failed |
| the typed-format read's guard deleted (site 7) | `a_heap_slots_typed_format_load_...` **FAILED**: `ne sentinel: [(33, 0)]`. 8 passed, 1 failed |
| the narrow read-modify-write store's guard deleted (site 5) | `a_heap_slots_narrow_store_...` **FAILED**: `ne sentinel: [(33, 0)]`. 9 passed, 1 failed |

Each fails exactly one test, and the test that fails is the one that names its site.

**The `b = c` row is a defect `270ac629` shipped.** The narrow read's guard split the block, and the
loads were emitted into `c` — the block *before* the split — so any program reaching that path built a
module the writer refuses (a value laid out after its user: record 47 read 46, which came out at 84).
No gate caught it; the `buffer_load_ubyte` program does. `16d6ad94` emits them into the block the
guard opened (`b = self.cur`) and says so in a comment.

### 5.2 The notes

1. **`cbv_slot` unpinned** — fixed: the comparison's constant is resolved (§2), and the reverted
   `cbv_slot` fails (§5.1 row 1).
2. **Sites 2 and 3 never exercised** — fixed: four more synthetic programs (MUBUF dword load, byte
   load, store, atomic), one test each; deleting any one guard fails its own test (§5.1 rows 2–5).
3. **The atomic and store paths still raw through a heap-picked slot** — fixed for both, and for the
   narrow read-modify-write: every raw site now goes through `Lower::heap_raw_guard`. No deliberate
   omission is claimed, because none is needed: a write through a slot that is not a buffer view is a
   descriptor type the hardware does not take, so the console would not have made it either, and the
   guard drops it rather than letting it write bytes that are not the program's. The second verifier
   round then found a **sixth** raw path in the same class, the `tbuffer_load_format_*` branch, and it
   is guarded and tested with the rest (§0, §5.1 row 7).
4. **A stride at or above the sentinel** — fixed: `note_buffer` counts it (`WIDE_STRIDES`) and
   publishes a stride of `0` for it (the view's kind marks kept, as every dword has them), so such a
   view is read by neither path rather than by the constant buffer one. The mirror of this lane's
   fault, closed the same way (fail closed, counted, reported).
5. **A counter for CBV slots** — fixed: `CBV_SLOTS` counts slots noted as holding a `View::Constant`,
   and both counters print on the heap-pass line beside `HEAP_PASS_WHY` — the line that begins
   `heap buffer views picked by index per frame:` in `crates/larp-gpu/src/host.rs`, whose tail reads
   (as shipped, not as first written):

   ```
   … slots noted as holding a constant buffer view, so far: {cbv} (read with cbufferLoadLegacy
   through their slot, and not made by the pass: a null CBV, so a read there gives 0 unless a draw
   mirrored it); buffer views whose stride was at or above the CBV sentinel, published with stride 0,
   so far: {wide}
   ```

   With that, a run's cull-instance reading has a companion: `cbv` at 0 says no heap-indexed constant
   buffers exist, so nothing was emptied; `cbv` above 0 with the cull pass still drawing says those
   reads either do not matter or the slots were made by a draw's mirror.
6. **Record** — `58727ea0` corrected to `872567ed`, and the set notation to a disjoint union
   (`{0} ⊔ {sentinel} ⊔ {1..=2048}`).

**On a refusal counter, said plainly: none exists, and none is added here.** A refused store or atomic
is a per-lane decision on the card — the host never sees it, and the previous text credited a counter
(the slot-kind ones) with bounding something it does not count.

What those numbers *do* bound, and what they miss: `cbv` (slots holding a constant buffer view) and
`wide` (buffer views whose stride was refused a publish), with `placed` and `objects` (slots written
with a placed texture view, or with a view of a texture object), cover the SRV textures — the slot
kinds whose descriptor a heap-indexed access would misread. They do **not** cover a typed or placed
**UAV** texture: `View::Unordered(_, _, Some(d))` whose `d[1]` is not a buffer, and
`View::Placed(true, …)`, have no `view_elements` either, so `note_buffer` publishes `0` for them, a
`buffer_slot` test is false, and their raw accesses are refused like any other non-buffer slot —
**unseen by those four counts**. So the four bound the SRV texture exposure; a refused access to a UAV
texture's slot would leave no trace in them, nor anywhere else.

The only channel a real count could use is the faults root UAV (`SLOT_FAULTS`/`MEMORY_FAULTS`, whose
dword 0 is a sink nothing reads back), which would mean a root UAV on every shader with a heap store, a
second region in `crate::memory`'s buffer, a read-back and a number on the line — plumbing that needs a
run to be worth anything, and so its own lane rather than a sentence in this one.

### 5.3 The third round's notes

1. **A seventh guarded access had no test**: the narrow read-modify-write store (`buffer_store_byte`,
   `buffer_store_short`) is guarded by the same helper, and deleting its guard left 9/9 green. Fixed: a
   synthetic `buffer_store_byte` through a heap slot,
   `a_heap_slots_narrow_store_is_guarded_on_a_buffer_view`, and the mutation that kills it (§5.1 row 8).
2. **The bound the refusal text claimed was false.** "A slot in none of them is a buffer view and is
   never refused" does not hold for a typed or placed **UAV** texture: `View::Unordered(_, _, Some(d))`
   with a non-buffer `d[1]`, and `View::Placed(true, …)`, have no `view_elements`, so `note_buffer`
   publishes 0 for them, `buffer_slot` is false, and their raw accesses are refused while appearing in
   none of `cbv`, `wide`, `placed`, `objects`. The text now says what those four see (the SRV textures)
   and what they miss.
3. **§5.2 item 5 quoted the heap-pass line as first written.** It now quotes the shipped string, with
   the "unless a draw mirrored it" and "published with stride 0" clauses `3b256435` put in.
4. **A pointer by position** ("the last row") went stale the moment a row was added. It names the row
   (`b = c`) instead.
5. **Three stale cross-references**: §0's line numbers are `3b256435`'s (site 7 did not exist at
   `270ac629`), the commit table has a row for `3b256435` (and for this round), and `16d6ad94`'s row
   says the guard went to "the five sites the code then had".

## 6. What could not be verified here

- **No run.** The three readings above are the run's, not this lane's; this lane launched nothing.
- **No Wine gate** for `larp-gpu` — the host-side arm is compiled, not exercised.
- **No evaluation of the emitted predicates at run time.** Seven synthetic programs reach the seven
  guarded sites — the data read, the narrow d8/d16 read, the plain raw read, the plain raw store, the
  narrow read-modify-write store, the atomic and the typed-format read — and each site has a test whose
  mutation kills it (§2, §5.1). What no test does is *evaluate* the emitted predicate: that a slot's
  dword of `0` makes every path fall through in the hardware is the run's to show, not the host's.
- **Whether the title's heap-indexed CBVs are materialized at all** on the paths that matter (a draw
  mirroring the slot vs. not). If they are not, the risk above is live for CBV reads and the run's
  cull-instance reading is what settles it. Upstream's `5414ec2` carries the same shape, with the same
  open question.
- **A refused store or atomic leaves no count** (§5.2, note 4): the refusal is a per-lane decision on
  the card, and nothing in this lane observes it.
