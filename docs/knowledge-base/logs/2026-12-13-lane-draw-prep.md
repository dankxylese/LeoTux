# Lane draw-prep — the preparing time was not missing; it was `small_send`, and its inside was one row

Branch `lane/draw-prep`, worktree `worktrees/draw-prep`, from master `d89d1aaa`. Brief: at
**12,635 draws/frame** the frame is 44.5 ms and the submitting thread spends **10.1 ms preparing**
(0.80 µs a draw, 23 % of the frame); the named stages of that second sum to ~2.5 ms, so ~7–8 ms of
every frame is "not attributed to any stage the log prints". Account for it, instrument it, reduce what
is ours if it is provably safe.

Nothing was built, launched or executed from this lane: a game run was live throughout. No `cargo`, no
`make`, no Wine, no test binary, nothing under `run-dirs/` run — the code below was **not compiled**,
and the gate is the orchestrator's (§6). `docs/knowledge-base/TODO.md`, the work register and the
tracker are untouched; nothing merged, pushed or rewritten.

## 0. The 7–8 ms is in the log, in the row the brief's fragment cut off

The brief quotes one stage line with an ellipsis before the end. The line for frame 37,998, at the
frame the brief's figures come from (`run-dirs/leotux-645cc19/home/ninelanes-2.play.log:18988`), is:

```
submit: plan_card_order 0.04, submit: late_blocked 0.01, submit: make_waiting 0.48,
submit: the write-watch asking 0.03, submit: steps 1.04, submit: preludes 0.72 (other 0.13,
lists 0.06, layouts 0.13, copyback 0.40), submit: texture_send 0.58 (other 0.53, mips 0.03),
submit: small_send 7.61 (other 0.01, take 0.40, copies 7.13, retire 0.06, readback 0.00,
heap 0.00, tiles 0.00, signal 0.01), submit: card_before 0.08,
submit: execute and signal 0.38, submit: after the send 0.04; 11.01 ms in all of them
```

and the frame line 11 ms later (`:19000`) says `44.6 ms/frame (10.2 ms preparing …), 12635
draws/frame`. The fragment stops after `texture_send` — at the comma before **`small_send 7.61`**,
which is the whole of the "missing" time. The stages are not missing; one of them was not read.

Parsed over the whole log (343 frame lines with a stage line within 30 lines before them), the printed
top-level rows track `preparing` throughout, and sit *above* it rather than below — they cover the
submission lock's window, which `preparing`'s own clock (`started..prepared`, `host.rs:11438`–`:11749`)
does not, and they carry the settles that `preparing` subtracts:

| over the 38 frames of the 12.6k-draw stretch | ms a frame |
|---|---|
| `preparing` (the frame line) | **9.91** |
| sum of the printed top-level stage rows | **10.76** |
| — `small_send` | **7.44** |
| — of it `/ copies` | **6.92** |
| — `steps` | 1.03 |
| — `preludes` | 0.74 |
| — `texture_send` | 0.60 |
| — `make_waiting` | 0.46 |
| — everything else (7 rows) | 0.51 |
| stages − preparing, median over all 343 paired frames | **+0.79 ms** |
| its largest value (frame 8,308 draws: a settle charged to a stage, `preparing` subtracting it) | +11.6 ms |
| its smallest (the two lines' windows drifting apart) | −3.3 ms |

A hole would be one-signed, repeated, and about the size of the claim. It is none of the three: the
median is *positive* by 0.79 ms — the rows cover slightly more than `preparing`, not less — and the
extremes are a settle and a window drift, each visible in a single frame pair. **The brief's arithmetic
— 10.1 − 2.5 = 7.6 ms unattributed — is the arithmetic of a truncated quote.**

### What is genuinely not attributed, and now is

Two windows really did print nothing, because the sums only run while the submission lock is *held*
(`submitzones.rs`, `HOLDING`) and both run before it is taken:

1. **`submit: sweep`** and **`submit: the submission lock`** — `Host::sweep` and the wait for
   `self.submitted.lock()` (`host.rs:11355`–`:11370`). `Place::Lock` and `Place::Sweep` exist as Tracy
   zones but were never summed: no run's stage line has ever carried either row (checked: all 1,706
   stage lines in this log). The wait is the one place a second submitter's time is *the prepare's*
   cost and the log cannot see it.
2. **The inside of `small_send / copies`**: 6.92 ms of the 9.91, at 0.1 ms grain — the runs planned,
   4,302 `CopyBufferRegion` calls into vkd3d-proton, the copy list claimed, and the list closed and
   executed. One row.

## 1. The arithmetic at 12,635 draws

`small_send / copies` is 6.92 ms for **4,302 copies a frame** (`the copy queue per frame: copies sent
(MB) of the fed graphics heap 4302.0 (37.64)`, `:18999`):

```
6.92 ms / 4,302 copies = 1.61 µs a copy        (~5,000 cycles)
0.80 µs a draw  × 12,635 draws   = 10.1 ms     (the frame line's preparing)
6.92 / 9.91                      = 70 % of the prepare, 16 % of the 44.5 ms frame
37.64 MB a frame / 22.4 fps      = 828 MB/s of uploads
```

The copy count is 0.34 a draw, not one a draw: it is one a *fed-heap piece* (`crate::heapfeed`), and
the pieces scale with what the title writes per draw. The same per-copy figure holds at the other end
of the run — 664 copies a frame (529.9 heap + 81.6 objects + 10 taken + 42.3 pieces, `:22516`) and
0.79–1.43 ms of `/ copies` over the four windows there (8.1k draws) — so 1.2–2.2 µs is a constant per
call, not a per-frame or per-list cost.

**Folding is already exhausted**, which is what makes the calls the floor: of 4,571 queued heap copies a
frame (`the fed graphics heap's copies by where they lie`, same second) 4,302 are recorded. 5.9 %
fold or are dropped, and the rest cannot fold because `copy_stream::send` joins only copies contiguous
in *both* buffers (`host/copy_stream.rs:96`–`:100`) and each queued piece carries **its own upload
buffer** (`heapfeed.rs:3266`–`:3276`, `CopyRef { from: &q.buffer }`). Two destination-contiguous
pieces from two source buffers are two DX12 calls; there is no scatter copy.

So the biggest cost is **the driver's 4,302 calls**, and this lane's split is what says so at 0.1 ms
grain instead of taking it on faith (§5 says what each outcome means).

## 2. What was added

`crates/larp-gpu/src/submitzones.rs`:

- Four places under `small_send / copies` — `CopiesPlan`, `CopiesEmit`, `CopiesOpen`, `CopiesClose`
  (`COPIES_PARTS`) — as parts of `SmallCopies`, so the existing chain charges each of them up to its
  stage, its stage's stage, and names the glue between them as `/ other`. Names:
  `submit: small_send / copies / plan|emit|open|close`.
- The pre-lock window (`PRE_LOCK`): `leave_for` now keeps what this thread spent in `Sweep` and in
  `Lock` before the lock was taken, and `preparing()` sums it — **for the thread that takes the lock,
  once per acquisition**. A submitter that never takes it keeps its figure and `prepared()`/the next
  `submission()` clear it, so a wait cannot be charged to another submission (and a second submitter's
  wait is still charged to nothing, as its stages are).

`crates/larp-gpu/src/host.rs`, `Host::copy_send_refs` (`:8579`): the guards at the four work sites —
around `copy_stream::prepare`, around `copy_list()`, around the run loop's `emit_run` (the
`CopyBufferRegion` calls), and around `close` + `ExecuteCommandLists` — in both the batched single-list
path and the per-run fallback.

Cost when the switch is off: two thread-local reads in `leave_for`'s already-taken path and four
`part()` calls a submission (each a thread-local read and a `Zone::off()`). No behavioural change: no
call is reordered, no copy dropped, nothing gated on a flag.

## 3. The reduction: not taken, and why

The brief allows a reduction *if it is provably safe*. Inside `/ copies` it is not, and the reason is
arithmetic rather than taste:

- The 6.92 ms is 4,302 calls of ours into vkd3d-proton at 1.6 µs each. Our own glue on that path is two
  passes' worth of field reads, a counter array, and a fold that compares four numbers a copy — tens of
  nanoseconds a copy against 1,600.
- The call count is already minimal for what is copied: the planner drops every copy a later one covers
  (`copy_runs_core`) and the fold joins every pair contiguous in both buffers; 5.9 % fold. Raising the
  fold's reach means copying gap bytes that belong to other ranges — a correctness change, out.
  Halving the calls means halving the fed heap's pieces upstream (`heapfeed`'s coalescer, whose gap and
  "the card's own" rules are what keep a merge from overwriting someone else's bytes) — a different
  lane's design change, and not provable from this log alone.
- Cutting the *planning* half is worth at most the `/ plan` row, which does not exist yet: it is 4,302
  items through one linear scan, or a sort and a `BTreeMap` interval walk when the scan fails. Guessing
  which of those a run takes is exactly the mistake this lane exists to stop.

**So this lane adds the measurement and no shortcut**, per "a per-draw shortcut that can miss a state
change, a write-watch or a barrier is out". What the next run reads is in §5; §5 also says what to
change if the split lands where the arithmetic says it will.

## 4. The RED

No build was permitted (a run was live), so the RED is by construction, not by a failing binary:

- `a_part_of_copies_is_named_with_its_whole_path`,
  `stage_text_counts_every_part_of_copies_and_names_the_glue_once`,
  `the_time_before_the_lock_is_summed_when_it_is_taken` and
  `a_wait_that_did_not_take_the_lock_is_not_the_next_submissions` name symbols (`Place::CopiesPlan` …,
  `PRE_LOCK`, `COPIES_PARTS`) that do not exist on master `d89d1aaa` — the first three fail to compile
  there, and the fourth asserts a row (`Sweep` in `SPENT_US`) master never writes.
- `the_stage_sums_count_the_lock_holder_only` is the one **existing** test this lane changes, by design:
  it asserted "one slot, all the others zero" for a prepare's sums, which is exactly the hole §0 names.
  It now expects the lock window's two rows beside the stage it left. Before the change it would fail
  with `Sweep >= 1_000` unmet (0 µs, the row was never written).
- The row arithmetic: `SHOWN_MS` (0.005 ms a frame) still governs a **top-level** row, so `submit: the
  submission lock` and `submit: sweep` print only when a frame's average wait is at least that; the
  copies' four rows print whenever `small_send / copies` is named, at 0.00 where one cost nothing —
  which is how a reader tells "not this part" from "no row".

## 5. What a run must read

Same box, `LARP_CARD_TIMES=1`, uncapped, at 12.6k draws:

1. **`the submitting thread's stages of a submission`** — the two new top-level rows
   (`submit: sweep`, `submit: the submission lock`) and, under `small_send`, `copies` and its four
   `copies / plan|emit|open|close` rows. The question the split answers is the **ratio of `/ emit` to
   `/ copies`**:

   | what the line shows | what it means | what moves next |
   |---|---|---|
   | `/ emit` ≥ 85 % of `/ copies` (≈ 5.9 ms of 6.9) | the 4,302 `CopyBufferRegion` calls are the cost, as §1's arithmetic predicts | the only lever is fewer fed-heap pieces: `heapfeed`'s merge rules, measured first by its own `copies by where they lie` line |
   | `/ plan` ≥ 20 % (≥ 1.4 ms) | `copy_stream::linear` is failing and `copy_runs`' sort + interval walk is the cost | a planner lane: the fast path is provable against `copy_runs_core`, which already has a fuzz test to hold it |
   | `/ open` ≥ 10 % | the copy list's claim (pool lock + allocator open) — the allocators line already reports one 1.1 ms open | the list pool, not the copies |
   | `submit: the submission lock` ≥ 0.5 ms | two submitters are queueing on `self.submitted` — the prepare is waiting on the relay | that contention, not the copies |

2. **`the copy queue per frame`** — copies a frame (4,302 here) and the fed heap's `sends … of … copies`
   line beside it (4,571), so the fold's headroom is re-read at the same time.
3. **`preparing` in the frame line** at the same draw count, against the stage total, so the ±1 ms
   window drift of §0 is confirmed rather than assumed.

If the four rows come back at 0.00 ms with `copies` still 6.9, the split is wrong at the work sites, not
the driver: the guards are four `part()` calls in `copy_send_refs`, and `copies / other` would then be
carrying the whole stage.

## 6. Commits

| commit | what |
|---|---|
| `c0afbf0b` | `feat(gpu/submit)`: the inside of copies and the wait for the lock, as rows — `COPIES_PARTS` and the four `part()` guards in `Host::copy_send_refs`, `PRE_LOCK` and its charge in `preparing()`, and the five tests (§4) |
| *(this file)* | `docs(knowledge-base)`: lane draw-prep — the 7–8 ms was `small_send`, and the split that says what is in it |

Tests and code are one commit because the tests name symbols this commit introduces (no build was
permitted here, so there is no compiling intermediate state to keep).

The gate is the orchestrator's (a run is live; this lane compiled nothing): build, `submitzones`' tests,
the whole suite, `make test-e2e` untouched, then the run of §5.

## 7. What could not be verified

- **That the split compiles.** No build was permitted. The four guards are plain `part()` calls at
  existing statement boundaries, the two `let … else` forms keep their bindings, and every symbol used
  is already imported in both files — but this is a reading, not a `cargo test`.
- **The size of `/ emit`.** §1's 1.61 µs a copy is 6.92 ms ÷ 4,302 copies from the log's own two lines;
  it is not a measurement of the call. A run's `/ emit` row is.
- **Whether the lock wait is ever large.** No run has ever printed it. The stall line's
  "the submitting thread is preparing a submission (of N lists) for X ms" is the only trace of it, and
  X is the *stage's* age, not the wait's.
- **The 4,571 → 4,302 delta as folding alone.** The line does not say how much of the 269 is folded and
  how much is dropped as covered; the split does not separate them either. It bounds the headroom, which
  is what it is quoted for.
- **`sweep`'s own cost.** It is charged from `to(Sweep)` to `to(Lock)` — `tick()`, the settle decision and
  `sweep()` where it runs — but a sweep that lands nothing reports a row under the floor and will not
  print. Absence is not proof it cost nothing.
