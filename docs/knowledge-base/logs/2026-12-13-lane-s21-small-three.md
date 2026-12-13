# Lane s21-small-three — three small vodka fixes: the idle pool's type, a first fence's wait, an audit

Branch `lane/s21-small-three`, worktree `worktrees/s21-small-three`, cut from master `b806bc5e`. Brief:
three small fixes from vodka `ad61e45` (v0.7.0), each its own test, each its own commit — the idle list
pool split by type (`list.rs`), `mark_waiting` for a queue's first fence (`queue.rs`), and
`behind_copies` on `execute_own` submissions (`host.rs`, vodka `a446760`) **after an audit**, which the
brief said might end in a skip.

Nothing was launched, no Windows test binary was run, no game data was read or written. `larp-gpu` is the
Windows target only, so its tests were **compiled** (`cargo check --tests`) and the REDs are the seam each
test names (§5). `AGENTS.md`, `TODO.md`, the work register and the run tracker are untouched; nothing
merged, pushed or rewritten; the main checkout was not touched.

**Outcome: two fixes landed (4 commits, test before fix for each), the third audited and skipped with its
evidence (§3).**

## 1. Fix 1 — the idle pool kept by the list's type (`list.rs`)

`IDLE` was one `Vec<Idle>`: a host list given back by a compute title list's submission was handed to the
next graphics title list that needed a spare, and the other way round. It is `[Vec<Idle>; 2]` now,
graphics then compute, and the type travels on the list so that the pool it is given back to is known at
`recycle` — `HostList::compute`, set where the list is made:

- `queues::allocator_kind(compute_queue)` answers the type a submission to that queue is given;
  `for_kind` (the title's queue kind to the host queue) is now its caller, so the routing has one home.
- `Host::new_list_for(compute)` / `new_closed_list_for(compute)`; `new_list()` stays the graphics type,
  which is every internal layer list's (present, rt, capture, passrec's, the small/copy lists').
- `list`: `idle_list`/`fresh_list`/`spare_list` take the type; `compute_for(kind)` answers it for a title
  list by asking the queue (`queues::for_kind`), so the pool's key and the submission's queue cannot be two
  readings of the title's kind — `kind == 2` is written once, in `for_kind`; `detach`/`detach_parts` read
  the type off the list's own host list (or its queue's, where it has none); a cut's part after the wait,
  and a part after a bottom-of-pipe write, are of the part before it's type
  (`cut_with`/`end_at_write_with` take `FnOnce(bool)` now, so their tests still inject the list).

**Where this deviates from upstream, and why.** Upstream's `allocator_kind` returns the *allocators* kind
(`crate::allocators::DIRECT` or `COMPUTE`) and the pool is keyed on that. This tree has one allocator kind
for a list: both host queues take direct allocators and direct lists (`queues::COMPUTE_TYPE` — the compute
host queue is a second direct queue). Keyed on the allocator kind, the split would be inert here — a second
pool that could never be filled, and a test of it that asserts nothing. So the key is the **queue's** type,
which is the same partition upstream's sentence names ("a list is only ever given to a title list of its
own type, which is its queue's") and which is live in this tree: the title's compute lists (kind 2, and
not under `LARP_ONE_QUEUE`) are given compute-typed host lists and take the compute pool. The day the
compute queue takes `D3D12_COMMAND_LIST_TYPE_COMPUTE` lists, `queues::allocator_kind` is the one function
that says so, and `host::make_list`'s allocator kind (one line, commented) is the other half.

**The count is the pool's whole.** `kept` sums both pools and `room` holds the count and the byte budget
against that sum, in both of `recycle`'s paths and in the take: per-type limits would have let twice
`IDLE_MOST` through (`IDLE_MOST.0` = 1024 lists, `IDLE_MOST.1` = 256 MB), which is the bug a naive split
writes.

Scale note, ours: the pool exists because 104 host lists made 21.2 ms a frame here (upstream's run, in our
`IDLE` doc already), and this is the pool they come back to. Nothing in this lane changes how many lists a
frame makes — it changes which type each is given back to.

## 2. Fix 2 — one registration of a waiting queue (`queue.rs`)

Two places put a queue on the list `release_held` reads: a submission given parts it holds (`submit_cut`)
and a wait for a fence not reached (`wait`). Each had its own copy of the same three lines; they are
`mark_waiting` now, one function, which is upstream's change (`vodka-rdna 66a9a94`).

**The upstream defect cannot bite in this tree, and that is the honest reading of this item here.**
Upstream's `release_held` fast path read `WAITING_LEN`, an atomic kept beside the list, and `wait_now`
registered a queue without updating it — so a queue whose *first* wait was registered was invisible to the
fast path and its held work was not looked at until the next call of the title's (a stall of seconds, not
a slow frame). This tree never had the counter: `release_held`'s fast path is `lock(&WAITING).is_empty()`
(`queue.rs:619` at this record) — the list itself, read under its own lock — so a registration is seen at
once and no count can drift behind it. There is therefore **no behavioural RED available for this item
here**; the port is the single registration point (so that a third source of waits cannot add a hold
without registering the queue) and the test that pins the invariant, and both are worth having for that.

`QUEUE_TEST` comes with it (upstream added it for the same reason): the list of waiting queues is the
process's, and two tests' queues in it at once answer each other's questions — a second queue makes
`WAITING` non-empty for the first, and a pass of one test's drains the other's. The two existing tests
that create a queue take it, as the new one does.

## 3. Fix 3 — `behind_copies` on `execute_own`: audited, skipped

**Conclusion: an own submission cannot register a copy-side hold in this tree today, so there is nothing
to port; and the wait it would add has no work to order and would sit on the present's path, where a wrong
wait is a stall.** The evidence, walked in order:

1. **`execute_own` is not `submit`.** `host.rs:11633`: `late_threads`, `sweep(true)`, the submission
   guard, `object_send(number)` (11642), `graphics_lists` (ordering waits only), `send_lists` (one
   `ExecuteCommandLists` on `GRAPHICS` and its signal), then the line's flight. It calls none of
   `pieces_send`, `small_send`, `small_and_heap_send`, `texture_send`, `heapfeed::send`.
2. **Those five are the only ways copy work is queued.** `copy_send`/`copy_send_refs`
   (`host.rs:8927`/`8945`) are called from `small_and_heap_send` (8699),
   `small_send` (8820), `pieces_send` (9143) and `crate::heapfeed::send` (`heapfeed.rs:3277`); each of
   those is reached only from `submit` (`host.rs:11734`, at 12065/12108/12111/12118). `keep_copy`
   (`host.rs:525`), the copy-queue allocator lease tied to a submission number, is called only from
   `copy_send_refs` (9027, 9065). An own submission passes through none of them.
3. **`submit` already has upstream's fix, unconditionally.** The copy sends at 12065-12118 are not under
   an `own` guard, and `behind_copies(queue)` follows them unguarded on both paths (12200 late, 12277
   synchronous). The file's two remaining `if !own`/`&& !own` blocks (11988, 12024) guard the skip of
   untouched lists and the readback copyback — not the copies. Upstream's removed `if !own` has no
   counterpart here: the `own` parameter is vestigial, and both call sites of `submit` pass `false`
   (11040, 11548).
4. **The only hold an own submission registers is a graphics one.** `object_send` (`.take_objects`, then
   `keep_small(number, …)` at 9593) records its layer list from a `small_list()` and executes it on
   `GRAPHICS` ahead of the own list, so its completion precedes the own flight's fence on the same queue:
   a hold tied to a number that this submission's lists run after, which is sound.
5. **The present's own list never enters the pool.** It is made by `new_list()` (18253: the ahead slot) or
   is `p.copy`, and is reset in place at each present (`copy.reset(Opened::Made)`, 18266) — never given
   back through `list::recycle`, so it holds no idle-pool type to get wrong (its type is graphics, which
   is right: `execute_own` submits on `GRAPHICS`).
6. **The copies the copy queue makes are buffer-to-buffer** (`CopyUp`, `host.rs:566`: bytes from an
   upload buffer to a buffer in the card's memory). The present's copy list reads the swap chain's back
   buffer and the textures shown. A `behind_copies(GRAPHICS)` there would order the present behind
   copies sent by a *compute* submission — copies nothing the present reads writes — and would be a wait
   on the present's path for no work. That is the stall this lane is told not to write blind.

Left as is; recorded so that the day `execute_own` gains a copy send (a present-side upload, say) the
audit is redone rather than the wait added.

## 4. Commits

| commit | what |
|---|---|
| `af63adcd` | `test(larp-gpu/list)`: the pool's test — a list given back is taken only for its own type, and the count and budget are both types'. No production change; the tree fails to compile, which is the RED |
| `98068bea` | `fix(larp-gpu/list)`: the pool split, `HostList::compute`, `new_list_for`/`new_closed_list_for`, `queues::allocator_kind`, `kept`/`room` |
| `df11d927` | `test(larp-gpu/queue)`: a queue's first fence wait is on the list `release_held` reads, registered once and taken off when the fence is reached. RED: `mark_waiting`/`QUEUE_TEST` do not exist |
| `7ca4bafc` | `fix(larp-gpu/queue)`: `mark_waiting`, both registration sites on it, `QUEUE_TEST`, and the two tests that create a queue taking it |
| `671de917` | verifier round: `compute_for` asks `for_kind` instead of re-deriving the routing, and the pool's second test asserts the key (a compute title list's host lists are compute ones, a graphics list's are not) |
| this record | `docs(knowledge-base)`: this file, with the docs loop and `check_no_game_data` in §5 |

Fix 3 has no commit (§3).

## 5. Gate

From the worktree root, with the xwin environment exported (`CC_x86_64_pc_windows_msvc` = `CXX…` =
`scripts/clang-cl-xwin`, `AR…=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, the three
`$X/…` `LIB` paths, `PATH` with `~/.cargo/bin` first), `CARGO_BUILD_JOBS=1 nice -n 19`:

`rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc <arm>`

| tree | arm | result |
|---|---|---|
| `671de917` (this record's code) | `--tests` | `Checking larp-gpu v0.1.0` … `Finished in 6.88s` — `EXIT=0`, 0 warnings |
| same | `--tests --features diagnostics` | `Checking larp-gpu v0.1.0` … `Finished in 9.09s` — `EXIT=0`, 0 warnings |
| same | library | `Checking larp-gpu v0.1.0` … `Finished in 2.79s` — `EXIT=0`, 0 warnings |
| same | library `--features diagnostics` | `Checking larp-gpu v0.1.0` … `Finished in 3.63s` — `EXIT=0`, 0 warnings |
| `7ca4bafc` (before the verifier round) | `--tests` / `--tests --features diagnostics` / library / library `--features diagnostics` | 7.08 s / 9.57 s / 13.53 s / 12.94 s — `EXIT=0`, 0 warnings each |
| baseline `b806bc5e`, before any commit | `--tests` | `Finished in 1m 49s` — `EXIT=0` |

The checks that need no game, at the same tree (`AGENTS.md`'s list):

| check | result |
|---|---|
| `for t in tests/test_*.py; do python3 -I "$t"; done` (the docs loop) | 11 files, `OK` each — 11 OK, 0 failed |
| `python3 -I scripts/check_no_game_data.py` | `rc=0` — no game data in any tracked file |

`diagnostics` is not a default feature, so the four arms are two feature sets × (`--tests`, library). Both
feature sets matter here: `new_closed_list()` is the pass recorder's and compiles only under
`diagnostics`, and it was moved onto `new_closed_list_for(false)` (it is `#[cfg(feature = "diagnostics")]`
now, which is the only thing that used it — the plain build warned about it before that).

**Measured REDs** (each at its test commit, `--tests`, both from the `lib test` unit — so the `--tests` arm
really compiles these modules, the probe the s4 record needed a planted type error for):

`af63adcd`:

```
error[E0425]: cannot find function `kept` in this scope        --> list.rs:3292
error[E0308]: mismatched types                                 --> list.rs:3244  (expected `Vec<Idle>`, found `[Vec<_>; 2]`)
error[E0599]: no method named `len` found for struct `Idle`     --> list.rs:3251  (twice, both pools)
error[E0609]: no field `compute` on type `host::HostList`       --> list.rs:3258, 3279, 3281
error[E0061]: this function takes 0 arguments but 1 was supplied --> list.rs:3278, 3280, 3285  (`idle_list`)
error: could not compile `larp-gpu` (lib test)   EXIT=101
```

`df11d927`:

```
error[E0425]: cannot find value `QUEUE_TEST` in this scope     --> queue.rs:2028
error[E0425]: cannot find function `mark_waiting` in this scope --> queue.rs:2061
error: could not compile `larp-gpu` (lib test) due to 2 previous errors   EXIT=101
```

Both REDs are compile-level, and that is the honest shape of these two items: the concept each test asks
about (a list's type in the pool; a registration function) does not exist before the fix, so behaviour
cannot be measured against it. For fix 2 there is no behaviour to measure at all (§2).

## 6. What could not be verified

- **The crate's own tests, run.** Compiled only — a lane may not run a Windows test binary. Nobody has
  read `1 passed` for `list::idle_pool_tests::*` or
  `queue::tests::a_queues_first_fence_wait_is_registered_for_release_held`. Their GREEN is the
  orchestrator's:
  `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --exact list::idle_pool_tests::a_list_given_back_is_kept_by_its_queues_type_and_taken_only_for_it --test-threads=1`
  (and the same for the other two, or without `--exact` for the two modules).
- **That the two new tests do not race each other or the rest of the binary.** `QUEUE_TEST` covers the
  queue tests; the pool test's `POOL` mutex covers the list tests, and both clear the state they use. A
  test run on a device machine is what proves it, and the pool test's `recycle` path touches no D3D12
  call by construction (mock lists, `HostList::release`/`clear` are CPU-side) but that is a reading, not
  a run.
- **That `compute_for` routes as intended with `LARP_ONE_QUEUE=1`.** It follows `queues::one()`, which is
  read once per process from the environment, so the test can only pin the arm it runs in: the key's
  assertions are under `LARP_ONE_QUEUE` unset (`compute_for(2)` true, `compute_for(0)`/`(1)` false), and
  skip themselves when it is set. The one-queue arm — a compute title list recorded on the graphics host
  queues, and so pooled with them — stays review-only.
- **That the key reaches the lists.** The test asserts `compute_for`; the call site that uses it
  (`list::new_list`'s `new_list_for(compute_for(kind))`) needs a host and is reached by no test here, so a
  `false` hardcoded there would still be green (the test says so beside the assertion).
- **Fix 2's item has no behavioural evidence on this tree** (§2): whether upstream's stall was ever
  reachable here is unanswered, and this lane's answer is that the mechanism it names (a count kept beside
  the list) does not exist.
- **Fix 1's effect.** Nothing about a list's type changes how many lists a frame makes; whether keeping
  compute lists apart helps or hurts the pool's hit rate is a run's measurement (§7), not this lane's.
- **`is_empty` on `[Vec<T>; 2]`-shaped state under `LARP_OPT_LIST_REUSE=0`**: the pool's off-path is
  unchanged (`recycle` returns before it looks at `IDLE`), and the pool test returns early under that flag
  rather than asserting anything about it.

## 7. What a run must read

**Fix 1 (opens a frame and the pool stays alive).** In a `diagnostics` build the frame line already
carries the figures (`crate::copystat`): `N host lists made … ms`, `… dropped at their landing as not run by
their submission and … as over the idle pool's bounds`. Expected across the change: **host lists made per
frame no higher than before** (a lower figure is the win — a list kept is a list not made), and **`over the
idle pool's bounds` no higher** (the total cap is unchanged; a per-type cap would have shown up here as a
jump). A frame that opens and a process that stays up for a session is the first gate; a rise in lists made
means a type's pool is being starved, which is the one way this split can cost something.

**Fix 2 (stall notes and `list.Reset` outliers).** `mark_waiting` is a registration change, so its evidence
is the absence of the stall it names: the stall report's lines (`crate::stall` — a title thread blocked in a
call of ours, with the queue's held line and its hold time) and the allocators line's
`the longest open onto one whose lists may still be on the card {longest}` / `the longest open onto a pool
we believed clean {clean}`. Expected: no stall note whose held line is a wait for a fence already reached,
and no `list.Reset` outlier (the 2026-12-12 record's 1,236 ms open) that follows a first-fence wait. A rise
in either is this item's, not noise, because nothing else in this lane touches the queue's line.

**Fix 3 (nothing to read).** Skipped, so a run proves nothing about it. If someone ports it anyway, the
figure to watch is the crash class, not a time: the present's copy finishing while a copy-queue allocator
is still in DMA is `0x887A0006` (device removed) with the copy list and the present in the same DRED
report — and the stall to watch for is a present that waits on `behind_copies` with nothing to order.
