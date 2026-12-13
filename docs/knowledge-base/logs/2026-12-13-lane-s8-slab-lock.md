# Lane s8-slab-lock — owned-copy heaps are made, and let go, outside the slab mutex

Branch `lane/s8-slab-lock`, worktree `worktrees/s8-slab-lock`, cut from master `c0940b50` (which already
carries s2's `place_locked`). Brief: port upstream `8a16dd97` (#6433, *create owned-copy slab heaps outside
the slab mutex*, superseding #5476) onto the newest shape of the file, test first, and keep s2's
drop-after-unlock.

Why here: an owned copy opens a slab on the same path as the frame's 4,302 `CopyBufferRegion` calls, and a
miss made its heap — 1 to 3 ms of `CreateHeap` — with `SLABS` held, so every other recording thread placing
a copy waited for a 16 MiB kernel allocation. Now the heap is made with the lock let go, and a growth-budget
reservation keeps a burst of misses from committing heaps past the cap while nothing is counted in flight.

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was active (none
existed on the box during the lane), and no game data was read or written. `larp-gpu` is the Windows target
only, so its tests were **compiled** — the gate is `cargo check --tests` — and their behaviour was read on a
**host harness of the same text** (§2b). Nothing merged, pushed or rewritten; the main checkout, `AGENTS.md`,
`TODO.md`, the work register and the run tracker are untouched.

## 1. The change, in three commits

**`5c7bd6af` — the tests of the decision, alone.** Four tests over what a placement must ask the budget
before it makes a heap: `pressure` is what a budget check reads as kept, a burst of misses near the bound
takes the one heap of headroom it has, a reservation given back restores the budget, and a factory that
unwinds leaves nothing behind. No implementation: this is the RED (§2a).

**`4b391c3e` — the decision, alone.** `Counts` grows `reserved` (the bytes of heaps being made now);
`pressure(kept, reserved)` is the sum a check reads, saturating; `reserve(slabs, size)` is the take — the
`may_grow` check and the `fetch_add` are one step because it takes `&mut Slabs`, which is reachable only
through the guard (`1edd617c`, the verifier's round) — and returns a `Reservation` whose `Drop` gives `HEAP`
bytes back, so a `?`, an early return or a panic all release it. Committed before any call site: the decision
the placement makes is the thing under test here, and `place_in` still holds the mutex across `make` at this
commit.

The lib arm carries four dead-code warnings at this commit alone (`reserved`, `Reservation`, `pressure`,
`reserve` have no caller yet). They are the price of committing the decision before its use; the next commit
is where they go, and HEAD has none.

**`7ab79587` — the call sites.** `Slabs::place` (which returned `Placing { placed, gone }`) is gone:

- `Slabs::try_fit(bytes)` is the hit half — a placement in the heap placed in now, or `None`.
- `place_locked` becomes **`place_in`** (upstream's name; same signature, same role, same one function over
  the guard): take the mutex, `try_fit`; on a miss retire a drained current heap, `reserve` one heap of
  budget, **let the guard go**, `make`, take the mutex again, drop the reservation, `try_fit` again (a
  concurrent thread may have installed a heap whose tail fits), else retire the current heap if drained,
  check the budget, install the heap and place in it. A candidate nobody used is dropped on the early
  return. The charge (`kept`) follows the install, so the statement after the made heap is re-bound is the
  move into `Now` itself and no `return`, `?` or panic can sit between them and release it under the guard.
- `place(size)` is `place_in(&SLABS, size, make)`; its signature is unchanged, so `crate::shadow` — the only
  caller — is untouched.

**Hand-fit, not a patch.** `ownedslab.rs` drifts 17/67 lines from upstream's parent (s2's `Placing`, `gone`,
`place_locked`, its `Stand`/`Probe` test, and the prose). What that changed in the port:

| upstream | here | why |
|---|---|---|
| the `kept + reserved` read and the `fetch_add` inline in `place_in` | `reserve` / `pressure` calls | this lane's brief commits the decision as a pure, tested piece first |
| `place_in`'s body, `try_fit`, the ten new tests | verbatim, adapted only where our prose or `Stand`/`Probe` differs | upstream's shape is the point of the port |
| `the_heap_let_go_is_handed_back` test | deleted with `Placing` | there is no hand-back any more: a heap is retired or replaced, and both drop after the unlock inside `place_in` |
| `Place`/`gone` never existed | s2's `the_heap_let_go_is_released_after_the_lock` kept, re-pointed at `place_in` | s2's guard against a drop under the lock must survive the change (§4) |

`make` now runs on the caller thread without `SLABS`, and still takes the locks it took before
(`crate::hostmem::heap` → `crate::clears`, `crate::host::name`). Only the outer lock is removed, so no new
lock ordering appears; two threads may now be inside `CreateHeap` at once, which is what the budget
reservation bounds.

## 2. The tests, and the measured RED

### 2a. The compile-level RED, at `5c7bd6af`

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0425]: cannot find function `reserve` in this scope            (×7)
error[E0425]: cannot find function `pressure` in this scope           (×4)
error[E0425]: cannot find type `Reservation` in this scope            (×1)
error: could not compile `larp-gpu` (lib test) due to 12 previous errors
exit 101                                          (18:58:17 → 19:00:08, cold)
```

Twelve, every one in the lane's four new tests. `rustc` also noted that
`crate::allocators::reserve(count, ceiling)` exists and is inaccessible — a different decision over a
different counter, not reused: its ceiling is a hard cap, this one is a bound that moves with the copies
alive.

### 2b. The behavioural RED, on a host harness of the same text

A compile error says the function is missing, not that the budget holds under a burst. As in s2's §2b, the
module's text from `/// The bytes of a heap.` to the last item before `static SLABS` — every item the
Windows target alone needs (`SLABS`, `make`, `place`) is after it — plus the committed `tests` module
verbatim, compiled on the host with no stand-in anywhere in the allocation code. Then:

| text | result |
|---|---|
| `4b391c3e` onward, as it stood | **13 passed** (decision alone), **22 passed** (whole module), 0 failed |
| mutation: `reserve` reads `kept` only — nothing counted in flight | **3 failed by name**: `a_burst_of_misses_takes_the_budget_for_one_heap` (*one heap of headroom, taken once*: 5 taken), `a_reservation_given_back_leaves_the_budget_as_it_was`, `concurrent_misses_near_the_budget_create_at_most_one_heap` |
| mutation: `Reservation::drop` never gives the bytes back | **8 failed by name**, among them `a_reservation_given_back_leaves_the_budget_as_it_was`, `a_reservation_released_by_a_panic_frees_the_budget`, `a_panicking_heap_factory_releases_its_reservation` |
| mutation: the slab mutex held across `CreateHeap` | **`slabs_mutex_is_released_across_heap_creation` failed by name** — *SLABS mutex must not be held during CreateHeap* (21 filtered out: the nested placement inside a factory would deadlock by design) |
| mutation: the post-make retirement overwrites the pre-make one (`retired = vec![…]`) | **`both_retirement_sites_drop_their_heaps_after_the_mutex_is_released` failed by name** — *a heap was dropped with the SLABS mutex held*; 21 passed |
| mutation: the replaced heap dropped before the guard is let go | **2 failed by name** — `replaced_and_unused_heaps_are_dropped_after_slabs_mutex_is_released` and s2's `the_heap_let_go_is_released_after_the_lock`, the first on *a heap was dropped with the SLABS mutex held*; 20 passed |
| mutation: a fallible step inserted between the made heap's re-binding and its move into `Now` (finding 2's window) | **11 failed by name**, 11 passed — a step there is not silent |
| mutation: no pre-make retirement of a drained heap | **2 failed by name** — `a_drained_full_current_heap_is_retired_before_the_budget_check` and `the_heap_let_go_is_released_after_the_lock` |

Restored after each: 22 passed. Every row is a named failure in one process with the rest of the suite
reported; nothing aborts (§2c, the third finding).

**The tests** (all in `ownedslab.rs`'s `tests` module; `place_in` or `Slabs::try_fit` is the code under
test, not a copy of it):

- the decision, four: `a_heap_being_made_counts_against_the_budget`, `a_burst_of_misses_takes_the_budget_for_one_heap`,
  `a_reservation_given_back_leaves_the_budget_as_it_was`, `a_reservation_released_by_a_panic_frees_the_budget`.
- the mutex let go: `slabs_mutex_is_released_across_heap_creation` (a `try_lock` inside the factory),
  `failed_creation_can_still_use_a_concurrent_placement`, `concurrent_heap_creation_reuses_winner_without_double_counting_kept`.
- which heap dropped, by name: `retired_heap_is_dropped_after_slabs_mutex_is_released`,
  `replaced_and_unused_heaps_are_dropped_after_slabs_mutex_is_released`,
  `both_retirement_sites_drop_their_heaps_after_the_mutex_is_released` — a `DropProbe` per heap id whose
  `Drop` reads `try_lock` and counts the drop `under` the slab mutex or `outside` it, each test asserting
  `under == 0` (and that it saw every heap's drops) at its end. `the_heap_let_go_is_released_after_the_lock`
  is s2's, re-pointed at `place_in`, its second half now driving the retire-and-refuse path.
- the burst: `concurrent_misses_coalesce_on_one_heap_without_a_deadline` (barrier, no wall clock),
  `concurrent_misses_near_the_budget_create_at_most_one_heap` (48 MiB kept: at most one `CreateHeap`, and
  `kept + reserved` never above four heaps inside a factory).
- the ordering and the unwind: `a_drained_full_current_heap_is_retired_before_the_budget_check`,
  `a_panicking_heap_factory_releases_its_reservation`.

### 2c. The verifier's round: four findings

Verdict pass with notes; two real. Closed in `1edd617c` (code and tests) and this page.

1. **A wrong hash in a doc comment** — `place_in` credited s2's `place_locked` to `4b391c3e`, which is this
   lane's decision commit; it is `f77f29d3`.
2. **The made heap's release was positional.** `let Some(heap) = heap else { return None };` re-binds the
   heap into a local declared after the guard, so any `return`, `?` or panic between that line and the move
   into `Now` would drop it with `SLABS` held. Only the infallible `fetch_add` sat between, so nothing was
   reachable — the one accidental link in an otherwise positional invariant. The charge now follows the
   install: the statement after the re-binding is the move itself, so there is no window to close. Both
   statements still run under the guard, the replaced `Book` still dies after it, and `kept` is unchanged at
   every point a check can read it (the only readers are under the same guard, and a debug line).
3. **A `Drop` that panicked became an abort.** `DropProbe` counted a drop under the lock by panicking inside
   `Drop`; with two heaps in flight the second drop panicked during the same unwind, and the binary aborted
   — no named test, the other results lost. The verifier's own mutations hit this three times. It counts
   `under`/`outside` now, like s2's `Probe`, and the three tests assert `under == 0` at their ends: every
   mutation in §2b is a named failure with the suite intact.
4. **"One step" held only by the caller's discipline.** `reserve(counts, size)` now takes `&mut Slabs<H>`, so
   it is reachable only through the guard; the two tests that drive it directly take the lock they already
   construct.

Finding 2's window after the change: the mutation that inserts a fallible step between the re-binding and the
move is the §2b row that reds eleven tests by name; the window itself holds nothing but the move, so no path
reaches a drop there.

## 3. The gates

From the worktree root, one job at a time (`CARGO_BUILD_JOBS=1 nice -n 19`), under the xwin environment of
the brief; every cargo run `--locked`.

| at | command (all `-p larp-gpu --target x86_64-pc-windows-msvc`) | result |
|---|---|---|
| `5c7bd6af` (tests only) | `--tests` | **RED**: 12 × `E0425`, exit 101, 1 m 51 s (the worktree's first check, so the graph was built here) |
| `4b391c3e` (decision) | `--tests` | **GREEN**: exit 0, 17.12 s, 4 dead-code warnings in the lib arm (§1) |
| `7ab79587` (call sites) | `--tests` | **GREEN**: exit 0, 5 s, 0 warnings |
| `7ab79587` | (no `--tests`) | **GREEN**: exit 0, 13 s, 0 warnings |
| `7ab79587` | `--tests --features diagnostics` | **GREEN**: exit 0, 30 s, 0 warnings |
| `7ab79587` | `--features diagnostics` | **GREEN**: exit 0, 14 s, 0 warnings |
| `1edd617c` (§2c) | `--tests` | **GREEN**: exit 0, 0 s, 0 warnings |
| `1edd617c` | (no `--tests`) | **GREEN**: exit 0, 3 s, 0 warnings |
| `1edd617c` | `--tests --features diagnostics` | **GREEN**: exit 0, 8 s, 0 warnings |
| `1edd617c` | `--features diagnostics` | **GREEN**: exit 0, 3 s, 0 warnings |
| `1edd617c` | `--release --tests` | **GREEN**: exit 0, 22 s, 0 warnings |
| `1edd617c` | `--release` | **GREEN**: exit 0, 8 s, 0 warnings |
| HEAD (this page) | `--tests`, `--release --tests` | **GREEN**: exit 0, 0 warnings — docs only, no code differs from `1edd617c` |
| `1edd617c`, HEAD | `rustfmt --edition 2024 --check crates/larp-gpu/src/ownedslab.rs` | clean |
| HEAD | `python3 -I scripts/check_no_game_data.py` | exit 0 |
| HEAD | `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |

No check of this lane ran cold except the first: everything after it is incremental, and the seconds above
say nothing about a cold tree. The release arms were the only ones that compiled the graph a second time
(the 22 s), and they were warm from the first.

## 4. How the reservation sits with s2's drop-after-unlock

s2's invariant is that a heap's **last reference** is dropped only after the guard is gone, because its
release can wait in the driver while every other placement waits on the lock. Three things keep it here,
and one of them is new:

1. **The `Book` still goes under the lock, the heap after it.** A retired heap's `Book` is an atomic
   (`kept` drops at once, so the budget below reads the truth); only the heap waits. That split is s2's and
   is unchanged.
2. **Every heap drop is after `drop(s)`.** With two retirement sites plus the replaced heap in one call, the
   drops accumulate in a `Vec` — the post-make site must not *overwrite* the pre-make retirement, because
   the overwrite would drop the first retired heap at the assignment, under the guard. That is upstream's
   `both_retirement_sites_drop_their_heaps_after_the_mutex_is_released`, ported.
3. **The hand-back mechanism is gone, and nothing replaced it.** s2 threaded `Placing::gone` out of `place`
   so that the one function holding both sides of the guard could drop it after the unlock. `place_in` *is*
   that function now — the guard's lifetime and the drops are in one body, so the retired and replaced heaps
   are simply dropped after `drop(s)`.

How the reservation couples to it: a heap that cannot serve the copy must stop pinning budget **before**
`reserve` runs, or a drained heap's own `kept` share would refuse the placement that would replace it — hence
the pre-make retirement sits above `reserve`, and hence its `Book` is dropped there and not with the heap.
The reservation is taken under the same guard as that check, so the ordering is
`retire → reserve → unlock → make → lock → retire → budget → install`; every drop in it is after the guard.

## 5. What a run must read

One release run, same save, `LARP_CARD_TIMES=1 LARP_STALL_S=1`, against the run the register holds as this
lane's baseline. The change moves a wait and adds one atomic pair; it removes no work.

| what | where | what it must show |
|---|---|---|
| `preparing` — the frame line's `N ms preparing` | the frame line (`{cpu} ms preparing: copies …`) | median **holds**. A drop is the claim (a `CreateHeap` no longer serializes the other recording threads); a *rise* is the reading that matters, since the heap is now made on the calling thread with the lock free, and a thread that used to wait on the lock while another made a heap now makes its own |
| `copies` — the same line's `copies N ms M MB` | the frame line | median **holds or falls**; MB unchanged (same copies, same sizes) |
| the opens that waited | the allocator line (`allocators.rs`): `<n> of the window's opens onto one over <bar> ms` | **no growth**. `SLABS` is *not* that pool, so a rise here is not this lane's wait moving and the lane's claim does not hold |
| the budget itself | the `host copies: a heap made …` debug line's `live_mb` / `kept_mb` | `kept_mb` stays within `2 × live_mb + 64 MiB` (+ 16 MiB for the heap being made). A `kept_mb` above it means a reservation leaked (a `Reservation` not dropped) or a `Book` went twice |
| the fail-closed path | the `host copies: no heap to place them in` warning (said once) | **absent**. If it appears, `CreateHeap` is failing and every copy fell back to a committed buffer — the lane's numbers then mean nothing |
| the worst frame | the frame line's `interval longest` | unchanged. A lane that removes a stall from the middle cannot lower a worst frame made elsewhere; if it rises, the heap's making moved onto a path it was not on |

**Falsifiers.** `preparing` rising with `copies` flat means the making moved into the prepare window, which
would be the opposite of the port's claim. The allocator line rising means the placement path got slower for
another reason and this lane cannot be read from this run. `kept_mb` over the bound with the store line
unchanged means a reservation is stranded — the one way this change can lose memory where the old code could
not, and the reason `a_panicking_heap_factory_releases_its_reservation` exists.

## 6. What could not be verified

- **The 22 tests, in the crate.** Compiled, not executed: a subagent may not run a Windows test binary. They
  read green on a host harness of the same text, and the five mutations above red the tests that name the
  behaviour — but the harness is the module compiled on the host, not the crate's test binary, and it is not
  the gate.
- **That `CreateHeap` outside the lock shortens any wait.** The shape is read, not measured: nothing here
  prices a 1–3 ms kernel allocation, and only a run's `preparing` median says whether the lock was the wait.
- **Real device concurrency.** Two threads can now be inside `CreateHeap` at once (the budget allows up to
  `SLACK / HEAP + 1` in flight, seven with today's constants). `ID3D12Device` is free-threaded by contract
  and upstream shipped this shape, but no run here exercised it against the driver.
- **The concurrency tests' interleavings.** They pin invariants, not schedules: five host threads on a
  many-core box are not five recording threads on the title's frame, and a Windows scheduler can interleave
  where the host did not.
- **The stall the lane is for.** Whether the 4,302 `CopyBufferRegion` calls a frame ever *hit* a miss
  holding the lock is a run question; this lane only makes the making unlocked.
- **The charge-after-install ordering.** No test can observe the gap: `kept` is read under the same guard or
  by `make`'s debug line, which takes no lock and only prints a rounded MB figure. That the gap is empty of
  observers is read from the code, not measured — which is why the window it exists for is pinned by a
  mutation (§2b), not by a test.
- **A cold check.** The first check built the graph in 1 m 51 s on this box, well under the 20–40 min the
  brief allows for; every later arm was incremental and says nothing about a cold tree.

## 7. Commits

| commit | what |
|---|---|
| `5c7bd6af` | `test(gpu/ownedslab)`: the growth budget counts a heap being made, taken once per burst — four tests, the measured RED (§2a) |
| `4b391c3e` | `cherry-pick(gpu)`: `Counts::reserved`, `Reservation`, `pressure`, `reserve` — the decision alone, GREEN |
| `7ab79587` | `cherry-pick(gpu)`: `Slabs::try_fit`, `place_in` releasing the mutex across `make` and across every heap drop, `place(size)` on it, and the ten ported tests |
| `1edd617c` | `fix(gpu/ownedslab)`: the charge after the install, `reserve` on the guard, `DropProbe`'s counters, the wrong hash — the verifier's round (§2c) |
| this page | `docs(knowledge-base)`: the lane record, with §2c |

Nothing was merged, pushed or rewritten; the work register and the tracker are untouched. The host harness
(`mk_harness.py`, `mutations.py`) lives outside the tree, in the session's scratch directory, and is not
committed.
