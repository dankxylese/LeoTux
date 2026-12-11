# Lane upstream-cherrypicks — three upstream fixes, each with its provenance

Branch `lane/upstream-cherrypicks`, worktree `worktrees/upstream-cherrypicks`, from master `042e4269`.
Policy: cherry-picks, never a base move ([`../2026-12-08-upstream-take.md`](../2026-12-08-upstream-take.md);
the "Upstream watch" row of [`../run-performance-tracker.md`](../run-performance-tracker.md)). Upstream
`larpcity/larp` at `origin/main` `94d17b1`, 769 commits past our base `645cc19`; the three candidates are
rows 4, 7 and 8 of [`../work-register-2026-12-11.md`](../work-register-2026-12-11.md).

Nothing was launched. No Windows test binary was run under Wine. No game data is in any commit
(`python3 -I scripts/check_no_game_data.py`, exit 0).

## Commits

| commit | upstream | PR | what |
|---|---|---|---|
| `56ddf359` | `f9d8aee` | #4014 | `feat(hle/dstorage)`: four queue classes, real-time no longer demoted into `high` — hand port |
| `51f26af3` | `0f50bf7` | #5356 | `cherry-pick(hle/dstorage)`: the decoded-result store stops before the drive fills |
| `6ca2df9e` | `1a0ed80` | #5573 | `cherry-pick(gpu/allocators)`: reset command allocators stay affine to their thread |

`git diff 042e4269..HEAD --stat`: three files, 286 insertions, 29 deletions — `dstorage.rs` (+51/−8),
`dstorage/store.rs` (+119/−1), `larp-gpu/src/allocators.rs` (+116/−20).

## 1 — `56ddf359`, the four queue classes (port of `f9d8aee`)

**What the upstream diff does, and what our base did.** The upstream scheduler has four priority classes
with the console's weights (low, normal, high, real-time = 1000/100/10/1), `Lane::new` clamping the
title's priority to `-1..2`. Our base clamped to `-1..1` over three classes `[100, 10, 1]`, so a
real-time request (priority `2`) was clamped into `high` and shared high's virtual clock: two classes the
console keeps apart were one class here, and real-time work lost to `high` as soon as `high` had started
anything.

**Taken, hunk for hunk:** `PRIORITY_CLASSES = 4` with `COST: [u64; PRIORITY_CLASSES] = [1000, 100, 10, 1]`;
`Lanes::clock` and `Lanes::lane_now` sized by it (and the `[0; PRIORITY_CLASSES]` initialisers in
`scheduler()` and in the `test_lanes` fixture); `Lane::new`'s clamp `-1..2`.

**Our delta, untouched:** `staging_from`/`StagingFrom` in `Lanes`, `store: stats::Store` and the
`stats::timed` phase charges, the pool start line (`stats::start_line`, with staging source, workers and
priority), the `LARP_DSTORAGE_PRIORITY` switch (`worker_priority`/`WorkerPriority`,
`set_own_priority`), the instrumented worker loop and the head-of-line bypass machinery
(`MAX_HOL_BYPASS`, `BlockedWinner`). Only the class count, the two arrays it sizes, the clamp and the
tests are in the diff.

**The one adaptation.** Our `Lanes::finish` takes a third argument, `phases: Split`, for the
instrumentation; upstream's takes two. The ported behavioural test therefore calls
`lanes.finish(&high, Ok(Served::Plain), Split::default())` where upstream calls `finish(&high, Ok(()))`.
The first `--tests` check failed on exactly that (E0308/E0061, four errors, all in the ported test) and
nothing else — the port was otherwise accepted by the compiler unmodified.

## 2 — `51f26af3`, the store stops before the drive fills (`0f50bf7`)

**Taken.** Applied with `git apply`; six hunks, offsets −35 to −27 lines against our `store.rs` (our file
carries additions upstream's does not), no conflict. The writer now asks the drive's free space before
the first entry and again after every 256 MiB stored (`Room`, `KEEP_FREE = 10 GiB`,
`LOOK_EVERY = 256 MiB`), and when storing an entry would leave less than `KEEP_FREE` it stops taking
entries the way the cap does — `FULL` set, so no more copies are queued, one warning, `OVER_CAP` counted —
instead of discovering the full drive when a write fails.

**The adaptation, and why it was necessary.** Upstream's call is
`|| crate::modules::storage::disk_free(&dir)` and upstream's `disk_free` returns `Option<u64>` — that
signature comes from `f2f86d2` (#5065), which our base does not have. Ours returns `u64`, with `u64::MAX`
meaning "unknown", which `storage::space` reads as "no host-disk limit". Passed through unchanged the
patch does not compile (E0308, `expected Option<u64>, found u64`), and "fixed" with `Some(...)` it would
compile and then behave backwards: `u64::MAX` saturates `Room::limit` and the store takes everything,
the opposite of the commit's rule that a drive whose free space cannot be asked takes nothing more.

So the port keeps the rule and bridges the type where the store asks:

```rust
fn asked(free: u64) -> Option<u64> {
    (free != u64::MAX).then_some(free)
}
```

`disk_free` returns `u64::MAX` only when `GetDiskFreeSpaceExW` fails (`storage.rs`: `if ok != 0 { return
free; } u64::MAX`), and no drive has 2^64 bytes free, so the mapping is exact and the guard fails closed
as upstream's does. `storage::disk_free` itself is untouched — changing its signature is `f2f86d2`'s
decision for all its callers, not this lane's. **Correction for the register:** `0f50bf7`'s *text*
applies cleanly, its *build* does not — it needs `f2f86d2` first. Either port that commit or keep this
bridge.

## 3 — `6ca2df9e`, reset allocators affine to their thread (`1a0ed80`)

**Taken.** Applied with `git apply`; twelve hunks, offsets up to +10 lines, no conflict. The single
global `FREE: Mutex<[Vec<Arc<Pooled>>; 2]>` is gone. Each thread that takes allocators owns a `Home`
(per kind, LIFO); each `Pooled` holds a `Weak` back to it, so `free` resets the allocator and returns it
to the thread that created it — from whichever thread landed the flight — and drops it if that thread
has ended; a thread's end drains its home (`Taken::drop`); the free-pool size the report prints is one
`AtomicUsize` (`FREE_COUNT`) instead of a walk of the pool under its lock.

**Why it matters here.** A thread recording dozens of lists a frame was rotating its allocators into
lighter threads' pools and inflating every pool's command-buffer high-water mark. Nothing of ours was in
this file; the patch applied as upstream wrote it, tests included.

**How a run measures it.** Our `cardcalls` instrument counts `allocators::open` — the whole call, the
claim plus a taking from the reset pool (or a `CreateCommandAllocator`) plus the list's `Reset` — and the
2026-12-11 dense-area run printed **237 opens a frame, 3.55 ms a frame, 0 slow of 24,994**
(`2026-12-11-run-stutter-workers16.md`). The opens a frame are the title's own lists and should not move;
what the same row shows is what each open cost, and what `allocators::log`'s debug line shows is the split
it moves: `N alive, {free} of them reset and free`.

## Tests

| test | file | what it asserts |
|---|---|---|
| `queue_priority_preserves_all_four_console_classes` | `dstorage.rs` `queue_tests` | upstream's: `-1, 0, 1, 2` map to classes `0, 1, 2, 3`; `i8::MIN` saturates to `low` and `i8::MAX` to real-time. The old clamp gave `2` → `2` (`high`). |
| `each_class_costs_ten_times_the_next` | `dstorage.rs` `queue_tests` | ours: `COST.len() == PRIORITY_CLASSES`, every weight is exactly ten times the next, and real-time is the unit `1` — a weight that drifts from the console's ratio changes who wins the round robin, silently. |
| `realtime_lane_has_its_own_virtual_clock_after_high_starts` | `dstorage.rs` `queue_tests` | upstream's behavioural one: two high lanes and one real-time lane each want 1 MiB; the first start ties at virtual time 0 and goes to `high`, and once `high`'s class clock has advanced the real-time lane starts next, ahead of the second high lane. Under the three-class clamp the real-time lane was a high lane and this fails. |
| `the_store_leaves_its_drive_keep_free` | `dstorage/store.rs` `tests` | upstream's: 12 GB free with 3 GB stored allows 1 GB and 2 GB−1 bytes is refused; a drive already under `KEEP_FREE` takes nothing. |
| `free_space_is_looked_at_again_after_look_every` | `dstorage/store.rs` `tests` | upstream's: within `LOOK_EVERY` of the last look the old limit still holds (a second `free()` is not called — `unreachable!` would fire); past it the drive is asked again and a drive that filled from elsewhere is refused; exactly two looks. |
| `a_drive_whose_free_space_is_unknown_takes_nothing_more` | `dstorage/store.rs` `tests` | upstream's: `Room::allows` with `None` refuses, at 5 GB stored. |
| `our_unknown_free_space_reads_as_no_answer_not_as_unlimited` | `dstorage/store.rs` `tests` | ours, for the bridge: `asked(u64::MAX) == None`, `asked(10 GiB) == Some(10 GiB)`, a fresh `Room` refuses through `asked(u64::MAX)` and allows 1 byte against 11 GiB free. |
| `home_keeps_allocators_affine_per_thread_and_tracks_free_count` | `larp-gpu/src/allocators.rs` `tests` | upstream's: two homes, four pushes, LIFO pops, a pop from an empty home is `None`, and `FREE_COUNT` goes 0 → 4 → 0. |
| `dropping_home_drains_buffered_items_and_invalidates_weak_return` | `larp-gpu/src/allocators.rs` `tests` | upstream's: `drain_all` empties both kinds in order (`[10, 20]`) and zeroes the count; after the home drops, the `Weak` no longer upgrades. |

The two `allocators` tests are pure `std` and are the module's first besides the drain-capacity one. The
store and queue tests need the Windows target (the crate does not build for the host), so they were run
out of the source as a host harness (below), the technique the worker-priority lane used.

## Gates measured (Windows target, the xwin env of AGENTS.md, `CARGO_BUILD_JOBS=4 nice -n 10`)

Both crates, `--locked`, at `6ca2df9e`:

| check | result |
|---|---|
| `cargo check -p larp-hle -p larp-gpu --target x86_64-pc-windows-msvc` | exit 0, 0 warnings, 6.2 s |
| the same `--features diagnostics` | exit 0, 0 warnings, 15.8 s |
| the same `--tests` | exit 0, 0 warnings, 15.9 s |
| the same `--tests --features diagnostics` | exit 0, 0 warnings, 16.7 s |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| the nine `tests/test_docs_*.py` and `tests/test_check_no_game_data.py` | all pass, exit 0 each |

Per commit, the `--tests` shape of the crate it touches was run before committing: `larp-hle` (twice —
`56ddf359` after the `Split` adaptation, `51f26af3` after the `asked` bridge) and `larp-gpu` once
(`6ca2df9e`). The first `larp-hle` run of the day was the cold one.

**The store's and the queue's tests, run on the host.** The crate builds only for
`x86_64-pc-windows-msvc`, so the six pure tests (`Room`, `asked`, the class formula, `COST`) were cut
verbatim out of the two files by markers (`~/.hermes/cache/scratch/leotux/make_harness.py`) and built
with `rustc --edition 2024 --test`: **6 passed**. Six mutations of that copy, each killed by at least one
test: `KEEP_FREE` off by one (1), `LOOK_EVERY` halved (1), unknown free treated as unlimited (2), no
re-look (3), real-time clamped back into `high` (1), and the weights back to a three-class ratio (1).
The harness is a copy, not the crate: it proves the tests bite the code they name, not that the copy
equals the source.

## What could not be ported, and what is not verified

- **Nothing from the three commits was stopped.** Every hunk of all three applied or was ported; the only
  hunk that did not compile as written is `0f50bf7`'s `disk_free` call, bridged above.
- **`f2f86d2` (#5065) is not ported, deliberately.** Only its `Option` shape is bridged, inside
  `store.rs`. If a later lane takes #5065, that bridge collapses into the call itself.
- **No test ran on the Windows target.** They were compiled (`--tests`, both shapes, both crates) and the
  pure ones ran on the host harness; running the compiled Windows test binaries is the orchestrator's
  Wine gate, and this lane did not do it.
- **Nothing was run.** No launch, so no figure in this record is measured: the four-class claim, the
  store's guard and the allocator affinity are all type-checked and unit-tested logic, not observed
  behaviour.
- **The store's real drive was not asked.** `KEEP_FREE`'s 10 GiB is upstream's number, chosen for a drive
  that also holds logs and a page file; this box's cache volume is 76 % full, so the first drive after
  this commit may stop storing much earlier than 256 GB — which is the point, but it is a change in what
  the cache holds and should be visible in the first run's store line.

## Next drive's reading

Three lines, in this order, on the first release run that carries these commits:

1. **`cardcalls` — `allocators::open`.** Baseline 237 opens a frame, 3.55 ms a frame, 0 slow of 24,994
   (`2026-12-11-run-stutter-workers16.md`, the dense area). The count should stay put; the per-open cost
   is where allocator affinity would show, and a rise in **slow** opens (a `CreateCommandAllocator` waits
   the driver) would say the per-thread pools are now too small to serve a thread and it is making
   allocators instead of taking them.
2. **`command allocators a frame: … N alive, {free} of them reset and free`** (this module's debug line).
   Affinity should raise `alive` (each thread keeps its own) and should not change `free`'s meaning; a
   `free` that grows without bound while `alive` grows says a thread's home is never drained.
3. **The store's line and the cache's size.** The store now sets `FULL` on the free-space rule as it does
   at the cap, with one warning naming the directory, the GB stored and `keep_free_gb`. If that line
   appears on a drive that is not nearly full, `disk_free` answered something unexpected (the bridge
   treats only `u64::MAX` as unknown) and the guard is the wrong place to look.

## Risks

- **The four-class scheduler changes who wins, not only at the top.** Real-time work now preempts `high`
  as it did not before, so a title that floods a real-time queue can starve the high queue — the console's
  weights make that expensive for the flooder (1000:1) but not impossible. Watch the per-class depth in
  `LARP_STORE_STATS` if the read path stalls with a full pool.
- **The store can now stop at any volume size.** On a drive with less than `KEEP_FREE` free the store
  takes nothing at all from the first entry, so the cache never primes and every BCPack read decodes.
  That is the intended trade (a full drive fails far from the store, #5223), but it is a behaviour change
  a run can see as a lower hit rate.
- **Allocators are no longer shared, so a machine with many threads holds more of them.** Each recording
  thread keeps its own allocator per kind until its frame ends; a title with many recording threads on a
  small device may hold more allocators and more command-buffer memory than the shared pool did.
- **The `Home` weak return can drop an allocator mid-flight of nothing.** `free` returns early when the
  owning thread has ended, dropping the `Arc<Pooled>`; that is safe because no lease and no list is on it
  (the same invariant `free` documents), but it is the one path where the old pool never dropped anything.
