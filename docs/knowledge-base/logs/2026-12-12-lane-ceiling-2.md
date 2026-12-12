# Lane ceiling-2 — the peak frame, and the supply it needs

Branch `lane/ceiling-2`, worktree `worktrees/ceiling-2`, from master `b8e558b6` (the merged four-lane
tree). The brief is the one figure the four-lane merge left open: the supply lane derived
`LISTS_A_FRAME` from a *window mean* and said in the constant's own doc that the per-frame peak printed
beside it was the figure that would **falsify** the constant rather than confirm it. The first run of the
merged tree printed it:

```
the most opens in one frame 588 of 300 direct, 1 of 16 copy (the run's 588 and 1)
```

588 against 300. The falsifier fired, and the lane's job is the one it said it would be: re-derive the
constants from the run's own figures, keep the arithmetic in the record, and make the line's
`may still be on the card … (expected 0)` a claim that is true again.

The evidence is the live run's log, read whole:
`run-dirs/leotux-645cc19/home/fourlanes-2.play.log` (22.3 MB, 38,794 lines, 2,512 `allocators` windows
from frame 25 to frame 81,523). Every figure below was parsed out of that file here, not quoted from the
brief; where the brief's numbers and the log's differ the log's are used and the difference is named.

Nothing was built, nothing was run, no cargo and no Wine was invoked, and the game was live throughout —
so every gate below is the orchestrator's. `docs/knowledge-base/TODO.md`, the work register and the run
tracker are untouched; nothing merged, nothing pushed.

## Commits

| commit | what |
|---|---|
| `d1459718` | `test(gpu/allocators)`: the peak frame's arithmetic (`MERGED_RUN`), the peak frame against a window mean, the advance-only peak driven through the real counters, and the ceiling in pools as the memory it costs — the RED |
| `6934dc86` | `fix(gpu/allocators)`: 588 × 3 = 1,764 direct (was 300 × 3 = 900); the copy queue's 11 of 16 stands; the compile-time floor is the measured literals; `advances` extracted; the module doc, the constant docs and the memory estimate re-derived |
| this file's commit | `docs(knowledge-base)`: the record — it cannot name itself |

## Predicted RED

The test commit is alone against a tree whose constants are still 300/900 and which has no `advances`:

```
error[E0432]: unresolved import `super::advances`
```

and, with that one symbol landed and nothing else changed, the three assertions the change exists for:

```
assertion `left == right` failed: the most opens in one frame the merged run printed
  left: 300
 right: 588
```
```
assertion failed: MERGED_RUN.window_max < LISTS_A_FRAME as f64
  the busiest window's mean (332) is not the demand: the peak frame is
```
```
assertion `left == right` failed: 1,764 direct + 48 copy
  left: 948
 right: 1812
```

`a_stale_open_is_counted_into_the_frame_that_is_current_and_no_bucket_is_restarted` is RED through the
missing `advances` only; against the code it tests it would also be RED on the rule the supply lane
replaced (`at != frame`, which folds the bucket early: 2 where this reads 3), which is the point of
driving the real counters rather than the predicate alone.

**Not measured.** No cargo ran here: a game unit was live and the lane rules forbid it. These are the
compiler's and the harness's predicted messages, not observed output; the orchestrator's gate is where
they become observed. What *was* checked: the file parses — `rustfmt --check` on a copy with the tree's
`rustfmt.toml` reports formatting diffs only, 36 hunks at master and 42 here, all of the same kind (the
tree's style keeps lines past `max_width`, and the new tests are written in it) — and every figure in
this record was computed from the log by a script, twice, with the same answer.

## The arithmetic

### The demand, as the run's own line reads it

| figure | value | how it was read |
|---|---|---|
| one-second windows of the `allocators` line | **2,512** | lines matching `command allocators an open (LARP_CARD_TIMES)` |
| frames those windows cover | **81,523** | Σ `per frame over N frames` |
| opens in them | **18,435,989** | Σ `opens` × the window's frames |
| opens a frame, whole run | **226.1** | the two above |
| the windows' own `opens a frame`: mean / median / p99 / max | **237.6 / 245.0 / 292.3 / 332.0** | the 2,512 rates |
| **`the most opens in one frame`, direct** | **588** | the run's own figure at frame 25; every window's line repeats it |
| the same, copy | **11** | the run's figure grows 1 → 2 → 3 → 9 → 10 → 11 over the run |
| windows whose busiest frame opened **over 300** | **152 of 2,512** (6.1%) | the window's own `the most opens in one frame` |
| …over 436 | 25 | same |

The old constant was not merely close: an actual frame of the run that produced it was already above it,
in 6% of the windows, and the run that was measured *after* it opened 588 in one frame — one thread's
frame, since that window's `a thread's set the most` read 586. The run is also a heavier one than the
300 came from: `host`'s line reads a median of 5,274 draws a frame over 504 windows (max 10,489), against
a run whose per-frame opens were 230.1.

### The ceiling

`LISTS_A_FRAME` × `FRAMES_IN_FLIGHT` = **588 × 3 = 1,764** direct, and `COPIES_A_FRAME` × 3 = **48**
copy — 1,812 pools.

Why the *peak* frame: a pool serves one list and sits out the frames that list is in flight, so the pools
a frame needs are those of every list still in flight — its own plus the two frames before it. It is a
three-frame **sum** the supply must hold, and the instrument measures one frame. A sum of three frames,
none of which is above the peak, is at most the peak times three, so 1,764 is the tightest bound on the
sum the measured figure implies — not a margin over it, and not a guess. The alternatives, and what is
wrong with each:

| candidate | arithmetic | why not |
|---|---|---|
| the mean × 3 | 226.1 × 3 = 678 | the run spent 900 and still shared: it is the share path by construction |
| the busiest window's mean × 3 | 332.0 × 3 = 996 | still under the 1,022 pools the run held at once, and under its 588-open frames |
| the peak × 3 (this) | 588 × 3 = 1,764 | the tightest bound the instrument implies |
| the peak × 4 | 2,352 | *possibly* right (see "could not be verified"), but not measured: it would be a margin |

The bound is robust to the per-thread pools being affine (a thread uses only what it made): each thread
needs its own three-frame sum, and the sum over threads is bounded by the peak frame's opens times three,
because in every frame the threads' opens add up to that frame's count. The run says this is not
academic — the 588-open frame belonged to one thread, so one thread's own sum is 1,758 of the 1,764.

The compile-time floor moved with the constant, and it is a literal on purpose:

```rust
const _: () = assert!(MOST_ALIVE[DIRECT] >= (588 * FRAMES_IN_FLIGHT) as u64, …);
const _: () = assert!(MOST_ALIVE[COPY] >= (11 * FRAMES_IN_FLIGHT) as u64, …);
```

The literals are the measurement, not the constant, so a later lane that lowers either constant under
what a run printed fails the build rather than the run. The copy queue's is new: 11 × 3 = 33 of its 48,
which is the figure that says the copy ceiling is not being carried on the direct one's back.

### The copy queue: not re-derived, and why that is not a rounding-off

`COPIES_A_FRAME` stays 16. Its per-frame peak read **11 of 16** and its alive read at most 15 of 48, and
the earlier run's window figures (mean 8.04, most 10.7) are below both. Lowering it to 11 would size a
ceiling to one scene's copy demand; 16 covers every run measured and 48 pools is 3 MiB.

### The memory

A pool is a vkd3d `ID3D12CommandAllocator`: a `VkCommandPool` plus the buffers recorded into it. This
layer cannot read a pool's bytes (`crate::made::at(…, 0)` charges it nothing), so the count is what the
ceiling bounds and the bytes are an **estimate**, labelled as one:

* 1,812 pools (1,764 direct + 48 copy) at **64 KiB a pool** — RADV's order of magnitude for a command
  pool's first chunk — is **≈113 MiB** (110.25 direct + 3.0 copy). The 948 this replaces was ≈59 MiB
  (56.25 + 3.0), so the ceiling's memory roughly doubles; the count is 1.9× and the bytes follow it.
* Against the same run: process **8,979 MB** private and resident, mip store **1,736 of 2,048 MiB**. 113
  MiB is ~1.3% of the process, and it is a *bound*, not a reservation — pools are made as the working set
  reaches them, and this run's high-water was **1,022 pools, ≈64 MiB**, which is what a run of this shape
  actually spends.
* 1,764 is only reached if three consecutive frames each open 588 lists. Nothing in the run looks like
  that: its busiest three-frame shape implies ~1,075, and its `alive` sat at 929–1,022 from frame ~4,300
  to the end (mean 988 over those windows) because the old ceiling was binding there — it first reached
  900 of its 900 direct at frame 4,272 and never came back under it.

The estimate is now also a test — `the_ceiling_in_pools_is_the_memory_the_record_states` pins 1,812 pools
and 113 MiB, so a change to either constant is read as the memory it costs before it is made.

## What the run proved, and what the change does about it

1. **`alive` reached 1,022 over a ceiling of 948** — 1,007 direct of 900, and **74 pools the forced path
   had to make past it**, because no allocator of the thread's could be shared. The forced path fired in
   23 windows (max 0.3 a frame). The ceiling was not merely reached, it had to be exceeded: the old figure
   was under the working set as well as under the peak.
2. **The share path was spent, not lost**: 2 a frame in **2,149 of 2,512 windows** (mean 2.00, median
   1.60, p99 7.50, max 9.3), with `alive` direct at or above 900 in **2,435 of the 2,512** windows. That
   is the ceiling being hit, not a miscount — and the code says so on its own terms: `choose` takes the
   share path only when there is no room to grow, so a share is reachable **only** when
   `alive >= MOST_ALIVE` for the kind. **Zero of the run's 2,512 windows paired a share with an `alive`
   below the ceiling.** (Window count beside a gauge, as the supply lane's reading rule warns — but with
   the gauge at the ceiling in 97% of the windows, the pairing is not an artefact of that.)
3. **The fail-closed properties held, and the change does not touch them**: `0` windows read
   `let go with a list of theirs possibly still on the card` and `0` read `taken from the kept stock and
   not claimable`; every reset still goes through `may_reset` (`leases == 0`, nothing recording); the
   forced path is still counted apart; the shared pool is still named and timed — the longest share wait
   of the run was **30.5 ms**, p99 2.8 ms, 10 windows over 10 ms.

So the claim the lane restores is this, and it is a rule of the code plus a measurement of the run: **the
share path is zero exactly when the ceiling is above the demand, and the ceiling is now the demand.** The
next run's `may still be on the card` should read `0.0` in the steady state; a residue with `alive` at
1,764 is the reading that says the frames in flight are four, and then the constant is 2,352.

## What the next run reads, in order

1. **`the most opens in one frame N of 588 direct, M of 16 copy`** — the constant *is* the measurement now,
   so there is no headroom and no near-miss: an `N` above 588 is a frame past the ceiling and the next
   derivation. `M` above 16 does the same for the copy figure.
2. **`may still be on the card (expected 0)`** — must read `0.0` across a sustained window (the entry
   frames aside, where the set is being built). A residue with `alive` at the 1,764 ceiling is the
   four-frames answer; a residue with `alive` *below* it would be a defect in the policy and not in the
   supply, and no window of this run shows that shape.
3. **`alive of the ceiling's 1812 (1764 direct, 48 copy)`** — a gauge, read with the window's figures, not
   against them. Expect ~700–1,100 direct in ordinary frames, up to ~1,764 only in a run of consecutive
   peak frames; `made` should be ~0 in the steady state and `let go` should track it.
4. **`the forced path` (`N of those past the ceiling`)** — expected `0.0` now. Non-zero means the ceiling
   was genuinely spent, which is the designed last resort and not a fault, but it is also the falsifier of
   the peak.
5. **`cardmem`** — the one place the ≈113 MiB estimate becomes a measurement. Nothing in this layer can
   price a pool.

## Judgement calls

1. **The peak, not a percentile of the peak.** 152 of 2,512 windows held a frame over 300 and 25 held one
   over 436; a p99-based constant (436) would have left 25 windows sharing and would still have been a
   choice. The peak is the figure the previous doc named as its falsifier, and using anything else would
   be arguing with the instrument that was built for this.
2. **Three frames in flight, unchanged.** The brief's arithmetic is peak × frames in flight, and this run
   cannot re-measure the flight: its ceiling was binding, so `alive` is the ceiling plus the forced
   overshoot, not a demand. Changing it to four here would be exactly the "raise it to be safe" the brief
   forbids. Instead the four-frame reading is written down in the constant's doc with the figure it would
   imply (2,352) and the residue that would prove it.
3. **Zero headroom is deliberate.** 300 had 0.7% over the busiest window it was derived from, which is how
   it came to be wrong by 96%. A constant that *is* the measurement has no headroom by construction, and
   the line's own clause (`N of 588`) is then an exact comparison rather than a near-miss.
4. **The copy ceiling is not lowered to its new peak.** A bound covers the runs measured; one scene's copy
   demand is not all of them, and 48 pools costs 3 MiB.
5. **The advance-only peak got a test it never had.** The supply lane's record says the property was
   "reasoned, not observed" — and now the constant *is* that bucket's maximum, so the direction that hides
   a ceiling too small (reading the peak low) is the one thing that must not be a comment. `advances` is
   the predicate, and the test drives the real counters through a stale open.
6. **The memory figure is in the test, not only the record.** The ceiling's cost is the one thing a reader
   changes without noticing; 1,812 pools and 113 MiB are asserted beside the constants they follow from.

## Gates

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **not run — orchestrator's** |
| the same with `--features diagnostics` | **not run — orchestrator's** |
| the Wine test gate (`larp-gpu`, `--test-threads=1`) | **not run — orchestrator's** |
| `rustfmt --check` on the file (a parser, not a build) | parses; formatting diffs only, 35–36 hunks at master and 41–42 here by edition (2024/2021), all of the same kind — the six new hunks are this lane's new code |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `for t in tests/test_*.py` (11 files) | all exit 0 except `tests/test_docs_cli_flags.py`, which fails on `docs/knowledge-base/logs/2026-12-12-lane-audio-deadline.md:274 --emit` — **pre-existing**: that line is at master unchanged and this lane touches no page but its own |
| a fresh-context verifier | **not held — none was dispatched to this lane**; the orchestrator's round is where the diff gets one |

The tests the change adds or re-derives, and where each lives (all in `allocators`' `tests`):
`the_supply_is_the_lists_in_flight` (588 → 1,764, the copy's 11 of 16 → 48, the floor),
`the_ceiling_is_the_peak_frame_and_not_a_window_mean` (the derivation: the peak above every window
figure, and 152 of 2,512 windows over the old 300),
`a_stale_open_is_counted_into_the_frame_that_is_current_and_no_bucket_is_restarted` (the instrument),
`the_ceiling_in_pools_is_the_memory_the_record_states` (the cost). Unchanged and still holding:
`a_thread_with_no_landed_allocator_grows_while_the_ceiling_leaves_room` and
`at_the_ceiling_an_open_shares_the_allocator_with_the_fewest_lists_out` are the pair that say a share is
chosen only when there is no room — the code property the whole `expected 0` claim rests on.

## What this lane could not verify

* **That the crate compiles, and that the four tests pass.** No cargo here (a run was live). The places I
  would look first if `cargo check` fails: the `advances` call in `note_open` (a plain `bool` predicate,
  inlined), the two `const _: () = assert!(… as u64, …)` blocks (const-evaluable casts), the `f64` fields
  of the test's `MERGED_RUN` const struct, and the widened `use super::{…}` list (six new names, all
  items of the module).
* **That the share path reaches 0.** It is a prediction from a code property (`choose` takes the share
  path only with no room to grow) plus the run's own pairing (no window paired a share with an `alive`
  below the ceiling). What is not established is the *reuse distance*: if a pool claimed in a frame whose
  list lands at the far end of its flight is only reusable at the frame after that landing, the distance
  is four frames and the ceiling needs 588 × 4 = 2,352. This run cannot separate the two, because its
  ceiling was spent in 2,435 of 2,512 windows and its `alive` is therefore the ceiling plus the forced
  overshoot rather than a demand. The next run's residue decides it, and both the constant's doc and the
  reading rule above say which figure follows.
* **That `alive` stays under 1,764.** It is a bound on three-frame sums, not a reading: this run never
  ran with room, so nothing here shows what the working set does when it has some.
* **The ≈113 MiB.** 64 KiB a pool is RADV's order of magnitude, not a measurement; `cardmem` is where it
  becomes one. The count (1,812) is exact; the bytes are not.
* **That a verifier agrees.** This lane had no fresh-context round. The change is small — two constants,
  two compile-time floors, one extracted predicate, docs and tests — but a verifier reading the diff
  against the log is what every production change in this tree gets, and this record does not claim it
  happened.
