# Lane B — the sampler record in a heap of views, imported

`lane/up-samplerview`, worktree `worktrees/up-samplerview`, from `master` `26065db5`.
Upstream `c5afd02` (larpcity/larp, read here as `refs/remotes/larpcity/main`) applied
clean, one file, two of its three hunks offset by our delta. Nothing was built, nothing launched; the cargo gates
below are the orchestrator's.

## Commits

| commit | what |
|---|---|
| `2aeaba31` | `c5afd02` by cherry-pick (`-x`), upstream's own message and co-authors kept: `descriptor/host.rs`, +77/−1 |
| `a296daa5` | the decision in one place and a device-free test of it (ours) |

## The change

A `View::Sampler` / `View::ConsoleSampler` record can sit in a slot of a **view** heap
(the title's view heap lies in its frame allocator's memory, so a slot can hold a
sampler record left from an earlier use). `make()` calls `CreateSampler` for those
records, which D3D12 allows only in a sampler heap; on the AMD driver it wrote over a
CPU descriptor entry and the later copy faulted. A sampler is never read through a
view slot, so such a slot now takes the null view instead, at both paths that write a
view-heap entry from a record:

- `make_held` — a list's single slot (a list entry reaching `Got::Direct`/`Got::Other`
  is handed to it, samplers included).
- `make_from` — a title slot mirrored, remade or made for a draw (all of `By::Write`,
  `By::Draw`, `By::Drain` go through it, as do `remake`, `mirror`, `mirror_by`).

The guard is off in a sampler heap (`self.sampler`), where `CreateSampler` is right.
`sampler_in_views` logs the first 16 and then each power of two, naming the place.

## Adaptations (ours, none of upstream's lines dropped)

`a296daa5` only: the two call sites now ask one function, `null_instead_of_make(sampler,
view, place)` = `!sampler && sampler_in_views(...)`. Reason: the imported tests cover the
predicate (`only_sampler_records_are_samplers_in_a_heap_of_views`) and, ignored, the
device behaviour, but nothing that runs covers the decision *as the call sites apply it*
(the `!self.sampler` half included). With one named decision a device-free unit test can
ask exactly what `make_held` and `make_from` ask. Behaviour is unchanged.

## Tests

Imported with `2aeaba31`:

- `descriptor::host::tests::only_sampler_records_are_samplers_in_a_heap_of_views` — the
  predicate: `Sampler` and `ConsoleSampler` yes; `Constant`, `Shader`, `Unordered` no.
- `descriptor::host::tests::a_sampler_record_in_a_heap_of_views_makes_no_sampler` —
  **`#[ignore]`** ("requires D3D12 with the debug layer (Graphics Tools); run alone"):
  on a real device with `LARP_D3D12_DEBUG=1`, `Sampler` and `ConsoleSampler` through
  `make_held` and `make_from` by each `By`, the layer silent and the device still there,
  then a control that proves the layer was on. Upstream measured it ending the process
  (exit 2173) on an RX 9070 XT with the two checks removed.

Added in `a296daa5`:

- `descriptor::host::tests::a_sampler_record_in_a_view_heap_is_null_and_in_a_sampler_heap_made`
  — device-free: for `Sampler` and `ConsoleSampler`, the decision is "null" in a view heap
  and "made" in a sampler heap, and the null kind the slot is left with is
  `NULL_KIND_OTHER`, i.e. `null_for`'s last arm, the plain `null_view` (not a buffer SRV
  or UAV null); for `Constant`, `Shader`, `Unordered` the decision is "made" in both.

## Gate command

Build and run the module's tests for the Windows target; the orchestrator runs the test
binary under Wine (env per `AGENTS.md`: xwin `LIB`, `CC`/`CXX`/`AR` wrappers, `lld-link`,
`rustup run 1.98.1`):

```
cargo test --locked -p larp-gpu --target x86_64-pc-windows-msvc --lib descriptor::host::tests -- --test-threads=1
```

The ignored device test, only on a machine with the D3D12 debug layer, alone:

```
cargo test --locked -p larp-gpu --target x86_64-pc-windows-msvc --lib \
  descriptor::host::tests::a_sampler_record_in_a_heap_of_views_makes_no_sampler -- --ignored --test-threads=1
```

## Coherence check (read, not run)

- Every writer of a view-heap entry from a record goes through the guard: `make_held`
  and `make_from` are the only two `make()` call sites in a view heap. The others:
  `make`'s own recursion for a placed texture (`placed_texture_with` yields a `Shader`
  view, never a sampler); `stage.rs` `make_kept` and `Mine::frame`, which call
  `host::make` directly but are reached only for `Got::Direct`/placed-buffer views —
  samplers are `is_other` (`Constant`, `Sampler`, `ConsoleSampler`) and become
  `Got::Other`, made through `make_held`. The two `CopyDescriptorsSimple` calls are
  `fill_null`'s, filling from the null region only. `raw_at`/`raw_uav_at` write raw
  buffer views of a live buffer. Sampler heaps keep `self.sampler`, so nothing there
  changed.
- The null the guard leaves is `null_for`'s: `Sampler`/`ConsoleSampler` hit its last
  arm, `null_view`, and `null_kind_for` says `NULL_KIND_OTHER`, so `make_from`'s
  `opt_view_mirror` skip (which requires a buffer kind) cannot suppress it.
- Null reasons: nothing added, nothing duplicated. `crate::nullviews`' reasons are
  placed-texture and buffer reasons (23 of them, `buffer_null`'s after `CREATION`), and a
  sampler record is neither; `make_held` stores `last()` after `clear()`, which is 0
  ("reads nothing, no reason recorded"), as it already does for any slot the host does
  not make. No existing reason says or implies anything about this case.

## Unverified

- Nothing compiled, no test run, no Wine, no run: both commits are static. The imported
  ignored test has never been run in this tree, and needs Microsoft's D3D12 debug layer,
  which the Wine prefix on this box does not have.
- The fault itself is not reachable for a measurement here: it is an `amdxc64` write over
  a CPU descriptor entry, and nothing loads that DLL under Proton/vkd3d-proton. The
  guard's effect under vkd3d is a null view where a slot held a sampler record — worth a
  log read on the next run (`"a sampler's record in a heap of views: a null view there
  instead"`, count and place), not a frame-rate claim.

## Risk

- Low for behaviour: a sampler is never read through a view slot, so a null view there
  changes nothing a shader reads; a sampler heap is untouched. The one asymmetry is the
  WARN line: it is emitted per occurrence above 16, so a title that re-writes a sampler
  record into a view slot every frame would be noisy (the `seen.is_power_of_two()` cap
  keeps it to ~1 per doubling).
- `make_from` keeps `made[index] = key` for such a slot, so a later `unmake` nulls it by
  the record's own kind (`null_for` again) and a repeated write of the same record
  short-circuits — no re-make, no repeated `CreateSampler`, no repeated warning.
- The review table (`2026-12-08-upstream-tip-review.md`, §3) says `clean — 2 files`; the
  commit changes one file (`crates/larp-gpu/src/descriptor/host.rs`). Applied clean all
  the same.
