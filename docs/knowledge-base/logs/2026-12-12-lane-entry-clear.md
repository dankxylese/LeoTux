# Lane entry-clear — the clears vkd3d queues, what we make them out of, and the last door that makes them

Branch `lane/entry-clear`, worktree `worktrees/entry-clear`, from master `d5103f1a`. Brief:
`run-dirs/fleet/2026-12-12-vkd3d-ecl-dig.md` (read in full) and the lane brief beside it. The dig established
that `ExecuteCommandLists` does not submit at all — it enqueues (`command.c:24065`, `:26466`) — so the
1,970.7 / 1,061.5 / 120.6 ms measured on the calling thread at area entries is a **block**, and named the
memory-transfer flush at its head (`command.c:24094` → `memory.c:322-553`) as the first candidate: O(k²) in
the zero-fill clears queued since the last submission.

**Nothing was built, nothing was launched, no Wine binary was run.** A game run is live and cargo is held
for it. This lane is read, edit and `git` only.

## Commits

| commit | what |
|---|---|
| `2260a159` | `instrument(larp-gpu)`: `crate::clears`, the line and its hooks |
| `798d1998` | `perf(larp-gpu)`: card buffers from a heap that stays, behind `LARP_CARD_BUFFERS_PLACED` |
| this file's commit | `docs(knowledge-base)`: the record |
| its follow-up | `docs(larp-gpu)`: `heaps`' module doc names the switch's card buffers among what is cut from a piece, and the record's table names it |
| its second follow-up | `docs(knowledge-base)`: the record's `#[test]` count, corrected from nine to eleven |

## What is measured

`crates/larp-gpu/src/clears.rs`, one INFO line behind `LARP_CARD_TIMES`, beside `cardcalls` and `texsend`
(`host.rs:15307`). It counts, per second and per frame: what we made (committed, heaps, placed in heaps
that stay), the bytes of each, and — of the creations that take an allocation — how many vkd3d must clear
by a command, split into the ones queued for the next `ExecuteCommandLists` (device-local) and the ones a
memset here clears (host-visible), with the allocations of their own (2 MiB and over, which the driver
zeroes) and an unclassified bucket. Its last clause is the figure nothing in the tree could give before:
**the most clears one `ExecuteCommandLists` had to flush, and the frame it was at.**

The rule is vkd3d 3.2's, not a guess: under `VKD3D_VA_BLOCK_SIZE` (2 MiB, `vkd3d_private.h:332-333`) an
allocation is suballocated (`memory.c:2205`), a suballocation never gets the driver's zero clear
(`memory.c:2234-2236`), so it queues one `CLEAR_ALLOCATION` (`memory.c:2238-2241`); host-visible memory is
memsets instead (`memory.c:568-572`); a placed resource has no allocation to clear (`resource.c:4551`).

Hooks are at `hostmem::committed`, `hostmem::heap`, `hostmem::heap_of_pieces` and `heaps::buffer` — the
account's four doors, which every creation in the layer goes through — plus `cardcalls::execute`, which is
every production `ExecuteCommandLists` the layer makes. The doc names what is **not** counted (textures
placed in D3D12 Memory Allocator's heaps: no allocation; the diagnostics and `#[ignore]`-test one-offs) so
the line cannot be read for more than it holds.

Cost: with the switch off, one `OnceLock` load and a return. With it on, two to four relaxed adds a
creation and two swaps a submission, and no allocation ever — the instrument cannot be part of what it
measures.

## What the fix is

`Host::uav_buffer` (`host.rs:18519`) is the layer's last door that makes a device-local buffer as a
committed allocation of its own. `LARP_CARD_BUFFERS_PLACED=1` asks `crate::heaps::buffer` for a piece of a
heap that stays first, exactly as `Host::upload_buffer`, `Host::read_back_buffer` and
`HostList::indirect_scratch` already do, and falls back to the committed path unchanged. Off by default:
a placed piece does not start zeroed, so only a taker that writes every byte it reads later may be served
from one, and `uav_buffer`'s callers were not audited one by one from this lane (`shadow.rs:319`'s
"before" buffer is the one that would read stale bytes instead of zeros if that assumption is wrong).

Four candidates were priced in the fleet report: placed pieces (ranked first, written), a few large
committed resources with offsets (the right answer only where zeroes matter, and worse than a piece
otherwise), recycled upload rings (already the tree — `crate::heaps` is that ring), and layer-side zeroing
so `memory_allocator_skip_clear`'s semantics hold (rejected: device-local memory has no `cpu_address`, so
the layer could only zero it with the same command, and the flag is vkd3d's own environment).

## The honest limit of the fix

The class the dig models may already be closed in this tree: `crate::texheap` places every streamed
texture (its doc records 171,774 committed textures in 150 s before it), and `crate::heaps` places every
buffer under 32 MiB. In the runs on hand, the `made` debug line reads 3.8 objects a frame at its busiest
and 0.14–0.24 `card buffer` creations a frame. So k is probably in the units per submission, and the fix
is hygiene that closes the last door in the class rather than a claim that it is the 2 s. The gate's line
turns that from a hypothesis into a number.

## Gate — what was run here, and what was not

Run from the worktree, at `798d1998`:

| command | result |
|---|---|
| `rustfmt` (1.98.1, edition 2024) over `clears.rs`, `heaps.rs`, `hostmem.rs`, `cardcalls.rs`, `host.rs`, `lib.rs`, its output discarded | exit 0, empty stderr, all six parse |
| `rustfmt` (1.98.1, edition 2024) writing `clears.rs` | clean at the house width; the neighbours are hand-formatted and are not rustfmt-clean, so only the new file was formatted |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| the ten `tests/test_*.py` | all pass |

Not run, and this is the whole of the gate: **no `cargo check`, no `cargo test`, no Wine, no run.** Twelve
`#[test]`s are written and unexecuted — eleven in `clears` (the line's figures; the classification by size
and by heap type, including `GPU_UPLOAD` and the custom write-back/write-combine/L1 cases; the peak keeping
the heaviest flush and its frame; a flush with nothing queued not being a peak of zero; the clears pending
taken once and the peak emptied by the line; the unclassified bucket, and a heap of pieces under the block
counted as a gap rather than guessed; the switch off; a heap of pieces over the block as an allocation of
its own; nothing made being no line) and one in `heaps` (`asked`, the switch's parse). The three shapes most likely to need a fix at the gate: `matches!` over `Option<&str>` in
`heaps::asked`, the `let`-chain in `uav_buffer`, and `[0, 1, 2].map(…)` over the peak statics.

Docs and backstops after the second commit: the same ten suites and the no-game-data check pass; the new
row in `docs/environment-variables.md` is inside the existing table (`test_docs_table_rows.py`).

## Risks, said plainly

- **The classification is vkd3d 3.2's, on RADV.** `vkd3d_driver_can_zero_clear_alloc` is true for RADV
  (`memory.c:2149-2158`), which is why an allocation of 2 MiB and over needs no clear; on a driver it does
  not know, the same allocation *would* be cleared and the line's "allocations of their own" row would
  undercount the clears. The tree ships to RADV and the line says which switch it needs, but the rule is
  the host's too.
- **A texture's allocation size is `GetResourceAllocationInfo`'s**, not vkd3d's own layout: within a row
  pitch of the 2 MiB boundary, so a texture classified one way where vkd3d took the other is possible at
  the margin. Every committed texture in the tree passes `D3D12_HEAP_FLAG_NONE`, which keeps the
  buffer rule (2 MiB) rather than the image one (8 MiB).
- **The peak is taken before the call**, so it is what a submission flushed and not what raced it; two
  submissions at once can split a count from its bytes across two swaps. Every clear is in exactly one
  flush, which is what the peak is for.
- **The fix changes what a buffer's bytes are before it is written.** Off by default; the audit is the
  gate's, not this lane's.
- **`clears::heaps` does not know a heap's type**, only its size, so a heap of pieces under the block
  would be counted unclassified rather than guessed — none is today (all 128 MiB).

## Pending

- The `cargo check` pair (`--tests`, and with `--features diagnostics`) and the Wine gate's ten tests.
- One run with `LARP_CARD_TIMES=1` at an area entry: read `the most one ExecuteCommandLists flushed: K
  clears …`. `K ≥ 2,000` makes the flush the stall and the `LARP_CARD_BUFFERS_PLACED=1` arm its price;
  `K < 100` sends the next run to the dig's `memory_allocator_skip_clear` one-liner, and from there to the
  queue mutex (`memory.c:497` against `command.c:25701`–`25968`) — vkd3d's side, not this tree's.
