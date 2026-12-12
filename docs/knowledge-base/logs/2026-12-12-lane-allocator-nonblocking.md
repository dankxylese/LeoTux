# Lane allocator-nonblocking — an open takes a landed allocator or makes one

Branch `lane/allocator-nonblocking`, worktree `worktrees/allocator-nonblocking`, from master
`49ce9b70`. Brief: `run-dirs/fleet/queue-2026-12-12-allocator-nonblocking.md` — the 1,236.3 ms
`list.Reset (inside an open)` of run `play-1212f` (2026-12-12, 36 minutes, release), taken on the
thread that held the submission lock while the card was ~1.2 s behind.

The read-only dig this rests on is `run-dirs/fleet/2026-12-12-submitpath-quadratic-dig.md`: the
lease accounting is sound (`claim` enforces one recorder; leases hold a reset off a live list), so
this is not a correctness bug. What the dig did not carry — it was written before the call was
timed and named — is *where* the second was: not in `free`'s `allocator.Reset` but inside the
command list's `Reset` onto an allocator `claim` had picked without asking whether the pool's earlier
lists had landed.

Nothing was built, nothing was run, no game was launched. `docs/knowledge-base/TODO.md`, the work
register and the tracker are untouched; nothing merged, pushed or rewritten.

## Commits

| commit | what |
|---|---|
| `bfc5f628` | `test(gpu/allocators)`: the policy a free allocator is taken by, and the reset rule |
| `40385f0b` | `feat(gpu/allocators)`: an open takes a landed allocator or makes one, and never resets under a live list |
| `8616f112` | `fix(gpu/allocators)`: the growth call's guard deref written out rather than left to a coercion (a compile risk, no behaviour) |
| this file's commits | `docs(knowledge-base)`: the record (it cannot name itself) |

## Measured RED

Predicted in the test commit, before the production one; with the tree at `bfc5f628` the module does
not compile, and that is the failing state the tests name:

```
error[E0432]: unresolved imports `super::Choice`, `super::Seen`, `super::State`, `super::choose`, `super::may_reset`
error[E0599]: no method named `allocator_for_test` found for struct `Lease`
error[E0425]: cannot find function `resets_for_test` in module `allocators`
```

**Not measured**: this lane may not run cargo (AGENTS.md, and a game unit may be live). The errors
above are the compiler's predicted ones, not an observed `cargo check` — the orchestrator's gate is
where they become observed. Everything else in this record is either read from the tree and
vkd3d-proton 3.2's source (see the fleet report for the `file:line` evidence) or reasoned from the
record's own counters.

## The change, in one paragraph

`open` no longer takes the first allocator of the thread's set that is not recording. It takes, in
order: one whose every list has landed (`allocators.rs:583`, `choose`), its pool reset at claim
(`claim_landed`, `:729`) so the list's own `Reset` finds the command buffers the pool already holds;
else one taken for the open alone while the caps leave room — 8 direct / 4 copy a thread
(`MOST_HELD`, `:108`), 64 alive (`MOST_ALIVE`, `:115`); else the allocator with the fewest lists out,
counted and named (`Where::Shared`, `allocators::line` at `:952`). A set every member of which is
recording grows whatever the caps say: a list cannot wait, and `claim` never hands one to two
recorders. The reset rule is now one predicate — `may_reset` (`:243`), the gate `reset_if_safe`
(`:263`) checks, the only call into a host allocator's `Reset` — and `free` (`:280`) checks it
where it previously only asserted it in a comment, dropping a pool that fails rather than resetting
under a list that may be live.

## Gates

| gate | result |
|---|---|
| `cargo check … -p larp-gpu --tests` | **not run** (lane rule); see Measured RED |
| Wine test gate | **not run** (orchestrator's) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `python3 -I tests/test_docs_repo_paths.py` | exit 0 |
| `python3 -I tests/test_docs_links.py` | exit 0 |

The device test (`a_list_open_while_another_is_out_takes_another_allocator_and_the_landed_one_comes_back`)
is marked `#[ignore = "requires D3D12; three host command lists, no title"]`, as the tree marks its
others; it will show in the gate's ignored count (34 → 35 for `larp-gpu`).

## What this lane could not verify

* That the crate compiles, and that the five pure tests pass — no cargo here. The file is
  rustfmt-parseable and was read line by line; the orchestrator's `cargo check … --tests` is the
  first real compiler.
* The ignored device test's three assertions (another allocator while one is out; the landed one
  taken back; its pool reset first).
* Which driver call inside `list.Reset` took the 1.2 s. The fleet report names the candidates and
  the evidence that it is none of our fences.
* That no `ID3D12CommandAllocator::Reset` of ours is skipped by vkd3d's `internal_refs` workaround
  (`command.c:2949`), which returns `S_OK` without resetting. See the fleet report's residual risk.
