# Lane small-send-parts — `small_send` split into seven parts a stall line can name

Branch `lane/small-send-parts`, worktree `worktrees/small-send-parts`, from `master` `701ac805`.
It extends the `texsend-parts2` lane's pattern (`docs/knowledge-base/logs/2026-12-11-lane-texsend-parts2.md`)
to the third coarse stage the stutter hunt named: `run-dirs/fleet/queue-2026-12-11-stutter.md` L1.

The evidence is run `stutter-instr-1`, frame 26408: `the submitting thread is preparing a submission
(of 1 lists) for 1092.0 ms, in 'submit: small_send' for 905.6 ms`. `small_send` is the stage that
packages and submits the coalesced small-copy list, and it had no parts, so 905.6 ms of a 1092.0 ms
prepare was attributed to nothing finer than its own name. The second and third runs of that day kept
the stage small, so this is the car-entry burst's stage and not the travel class.

Nothing was launched, no Windows test binary was run from this lane, no game data is in any commit
(`python3 -I scripts/check_no_game_data.py` clean), and `docs/knowledge-base/TODO.md` was not touched.

## Commits

| commit | what |
|---|---|
| `dd35bad3` | `test(gpu/submitzones)`: the seven parts' names and glue list, every part's publication, the stage's whole for `small_send`, a chain bounded at both ends, the stray part, the stage line (the measured RED) |
| `4e07ac9b` | `feat(gpu/submitzones)`: the seven `Place` variants and `part()` at twelve call sites over seven places, `whole_since`/`short_name` for the whole-stage figure, and the chain of parts charged up from one clock read |

The record's own commit is not in the table — it cannot name itself.

## The measured RED

`dd35bad3` alone, `CARGO_BUILD_JOBS=1 nice -n 19 cargo check --locked -p larp-gpu --target
x86_64-pc-windows-msvc --tests` (the `xwin` env of `AGENTS.md`): **45 errors, nothing compiled,
nothing ran**.

- `no variant, associated function, or constant named … found` (E0599), 18: `Place::SmallCopies` 7,
  `SmallTake` 2, `SmallRetire` 2, `SmallReadback` 2, `SmallHeap` 2, `SmallSignal` 2, `SmallTiles` 1 —
  the one that is not one of mine is the host test's `Place::SmallCopies.name()`.
- `cannot find value …` (E0425), 21: `whole_since` 13, `set_published_whole_for_test` 4,
  `SMALL_PARTS` 4.
- `mismatched types` (E0308), 4: `submitting_line`'s fifth argument, still `Option<f64>` where the
  tests pass the stage's word and its seconds.

No test body was executed, so the RED is a compile RED only — the shape the sibling lane measured,
and the only one available for a Windows-target crate from this box.

## The seven parts

| part | work site | what it covers |
|---|---|---|
| `submit: small_send / take` | `host.rs:8201`, `host.rs:8362` | what waits is gathered and split into the readback objects and the rest: `crate::pieces::take`, `crate::shadow::owned_sends` (its lock and the take), `Heapfeed::take_for_send`, and the partition between the two |
| `submit: small_send / copies` | `host.rs:8231`, `host.rs:8374` | the copy queue's list: the runs planned (`copy_runs`/`copy_stream::prepare`), every `CopyBufferRegion` recorded, the list claimed from the allocator, closed and run — one `copy_send_refs`, one `copy_send` |
| `submit: small_send / retire` | `host.rs:8271`, `host.rs:8392` | the buffers let go behind the list: `pieces::sent`, the retired set built and `retire_release`'d, or one `retire` a buffer with batching off |
| `submit: small_send / readback` | `host.rs:8307`, `host.rs:8406` | the readback objects' own list: `graphics_send`'s ordering behind the flights that wrote them, the list claimed (`small_list`), the barrier and the copies recorded, the close and the execute, `card_sent`, and `keep_small` |
| `submit: small_send / heap` | `host.rs:11650` | the fed heap's copies, to the copy queue, where copy batching is off (`crate::heapfeed::send`) |
| `submit: small_send / tiles` | `host.rs:8224`, `host.rs:11665` | the tile mappings of reserved buffers (`crate::sparse::send`, once ahead of the pieces and once for the submission) and, ahead of the pieces, `copies_behind_tiles` |
| `submit: small_send / signal` | `host.rs:11658` | the copy queue's fence signalled behind everything it was sent (`signal_copies`) |

The line numbers are `lane/instrument-followups`'s HEAD, which is `master` `5b3148f8` plus the
follow-ups' seam: 16 lines had landed above these sites by the merge (`827ade58`), and the seam's
`second_reports` module 33 more. The seven places are twelve `part()` calls.

`SMALL_PARTS` is seven long and `parts(Place::SmallSend)` is it, so the stage row behind
`LARP_CARD_TIMES` carries the seven rows beside it and `small_send / other` for the glue — the stage's
own row less theirs — with the stage counted once, through the parent. A part is printed at 0.00 ms
where it cost nothing, which is `/ heap`'s row in every default run (copy batching is on, so the heap
is part of `/ take` and `/ heap` wraps nothing there) and `/ tiles`' where no mapping waited.

Both paths of the stage are instrumented, and that is deliberate: the stage is one stage whatever
`LARP_OPT_COPY_BATCH` says. With batching on — the default, and what `stutter-instr-1` ran — the work
is `small_and_heap_send`: the pieces, the buffer objects' bytes and the fed heap go up in one copy
list, so `/ take` and `/ copies` carry the three together. With it off, `small_send` sends the buffer
objects' bytes alone and the fed heap gets `/ heap` of its own.

`copy_send_refs` is shared by four other sends (`pieces_send`, the texture drain, the fed heap, the
copy-back), so no part was put inside it: a part of `small_send` opened under another stage publishes
`submit: small_send / …` while the thread is in that stage, and a stall line would lie. The work
between `small_send` and its copy list is one part, and the calls it is made of — the allocator
claimed, the list `Reset`, the list `Closed`, the `ExecuteCommandLists` — are already timed and
counted one by one in `crate::cardcalls`, printed beside these rows at the same switch. That is the
division the two lines were built for: a stage row says *where* the second was, `cardcalls` says
*which call* it was.

## The whole-stage figure on the stall line

A part's `for` restarts at every boundary, so 0.4 ms inside `/ copies` reads as innocent beside a
1092.0 ms prepare unless the stage's own seconds are carried with it. The mechanism was the send's
alone: `send_since` walked `part_of` up to `TextureSend` and `submitting_line` printed the constant
word `texture_send`. It is now general:

- `whole_root(place)` is the stage a place's chain of parts ends at, where that stage has parts —
  `mips / trim`'s is `texture_send`, `small_send / copies`'s is `small_send`. `None` for a stage with
  no parts: nothing of it is lost between parts, so its own `for` is its whole.
- `whole_since(place) -> Option<(Place, u64)>` answers with that stage and the moment it began, also
  `None` when the published root is not the place's own root — another stage's whole is never read as
  this one's, which the send's version did not check.
- The moment is published with every place that belongs to such a stage (`leave_for`), and recorded
  on entering the stage itself (`to`) for each stage with parts — `texture_send`, `preludes`,
  `small_send`. `preludes` gets its whole figure for free.
- `Place::short_name` is the word the line prints (`small_send`, not `submit: small_send`), and a test
  holds it equal to the row's name without its prefix for every stage that has parts.

With only `LARP_STALL_S=1`, a stall inside one of `small_send`'s parts now reads:

```
the submitting thread is preparing a submission (of 1 lists) for 1092.0 ms,
in 'submit: small_send / copies' for 0.4 ms, small_send 905.6 ms in all of it
```

The parts publish in every build (the sums are the `LARP_CARD_TIMES` switch's; publication never was),
so nothing here needs a diagnostics build.

One corner is unchanged from the send's version: a *stray* part — opened under a stage that is not its
parent — whose chain's whole was published earlier on the same thread reads that earlier moment, so a
miswired `part()` would print a figure from before. No path opens one there: `small_send`'s seven are
all opened inside `small_send`, and a stray one is a wiring bug a run would show as a part row out of
its stage.

## The chain, charged up from one clock read

The sibling lane's parent charge (`leave_for_charging` with `part_since`) recomputed the parent's share
from the part's own start and ended it at `SINCE` — right for a `to` inside a part, wrong for a nested
part's drop: the time between the nested drop and the outer one was charged to the outer part's row and
to no ancestor, so `mips` could exceed `texture_send`. That is the one-microsecond inversion its
Wine gate found, and the fix it landed (`a part's row and its parent's charge end at one clock read`)
only made one level agree; the loss stayed, and its chain test passed by luck, twice — once alone, once
in the gate.

This lane removes the recomputation: `leave_for` charges the row of the stage being left **and the row
of every stage above it in the chain** the same `spent` value, from one `now_us` read. Every level
therefore receives exactly the same microseconds, so `texture_send >= mips >= mips / send` and
`small_send >= any of its seven` are monotone **by construction**, and each parent's row less its
part's is exactly the glue it spent outside the part — no more (which is the ceiling the new test
asserts). `CHAINING`, a thread-local set by `part()` where the stage it interrupts is its parent, says
the stage being left is a part; a `to` inside a part clears it after charging, so the part's row and
its parents' stop at the `to` and what comes after is the entered stage's alone — the rule the
existing `a_to_inside_a_part_does_not_cut_the_parent_charge` test holds, and the reason the line's
total does not count the post-`to` seconds twice. Each guard saves and restores it, so a nested part's
drop returns the thread to the chain it was in. `part_since` and the guard's `part_of` field are gone.

The reproduction is in this lane's record on purpose: the copied host harness below, run against the
tree's code before this change, failed `a_part_of_a_part_is_charged_up_the_whole_chain` with `send`
3,061 us against `mips` 3,062 us on its first run — the same one-microsecond inversion, from a
different pair of numbers. It passes now, 100 consecutive runs.

## What it costs, per part per submission

- `part()`: two `now_us()` reads (enter and drop), one `published_word` store, and — where the place
  belongs to a stage with parts — two more stores for the whole (its stage's id and its start). The
  same two reads the sibling lane's parts cost; nothing extra at the work site.
- Seven `part()` opens a submission — batched: `/ take`, `/ tiles`, `/ copies`, `/ retire`,
  `/ readback`, `/ signal` and the stage's own `/ tiles`; unbatched the same seven with `/ heap` in
  place of the pieces' `/ tiles` — so ~14 clock reads, each `Instant::elapsed` (tens of nanoseconds).
- `to()`: one extra `now_us()` read for each stage with parts other than `texture_send` (`preludes`,
  `small_send`) — two a submission.
- `whole_root`: at most two `part_of()` arms, inside the `LARP_CARD_TIMES` branch and in `whole_since`
  (once a stall line).
- The chain walk in `leave_for`: two `add_spent`s (`mips`' boundary), inside the `sums_on()` branch.
- `CHAINING`: one thread-local read per boundary, one save and one restore per guard.
- `parts()` and the `/ other` row: one array lookup and a small sum per named parent, in the formatter
  that runs once a second.

Nothing is added to the submission's hot path: no allocation, no lock, no new atomic.

## Tests

`submitzones` (they compile under `--tests`; their execution is the Wine gate's):

- `a_part_of_small_send_is_named_with_its_whole_path` — the seven names, each `part_of()` `SmallSend`,
  the stage no part of another, `SMALL_PARTS` and `parts(SmallSend)` seven long.
- `a_stages_whole_is_named_with_the_stages_own_word` — every stage that has parts and is no part of
  another answers the word the stall line prints (its row's name without `submit: `), and the three
  roots answer `texture_send`, `preludes`, `small_send`. A new root added without a `short_name` arm
  fails it.
- `every_part_of_small_send_is_published_with_its_own_name` — each of the seven, opened in turn under
  `small_send`, is what `stage_now` publishes and carries `small_send` as its whole; each returns to
  the stage on its drop.
- `a_part_of_small_send_is_charged_up_its_stage_with_a_bound_at_both_ends` — the part is its own row
  (>= 2 ms of a 3 ms sleep), the stage never under it **by any microsecond**, and the stage at most the
  part plus the glue measured around the glue itself (`Instant` from just after the part to the `to`,
  +50 us); a never-opened part has no row. Both ends, because the sibling lane's floor let an inverse
  through.
- `a_part_of_a_part_is_charged_up_the_whole_chain` (strengthened) — the same, one level deeper:
  `send >= mips >= mips / send`, and `send - mips` no more than the glue measured under it.
- `a_stray_part_of_small_send_charges_only_itself` — `small_send / copies` opened under `pieces_send`
  keeps its row, leaves `small_send` at 0 and the interrupted stage's row under 1 ms.
- `stage_text_counts_every_part_of_small_send_and_names_the_glue_once` — a named stage prints all seven
  rows (two at 0.00), `/ other` is the stage less the seven, and the total is the stage's alone.
- `the_whole_of_a_stage_with_parts_is_read_from_any_depth_and_no_other` (from the send's version) —
  a part of a part reads its stage's whole; `preludes` is its own; a whole published for another root
  is not read by these parts; a stage with no parts reads none.
- `a_whole_that_began_at_microsecond_zero_is_still_published` (renamed) — 0 is a moment, not the
  sentinel.
- `part_publishes_the_part_it_opens_and_the_stage_it_belongs_to` (renamed) — the part is published
  while it runs and the stage it belongs to with it.

`host`:

- `submitting_line_names_a_part_of_small_send_with_the_whole_stage` — the line for `Place::SmallCopies`:
  `in 'submit: small_send / copies' for 0.4 ms, small_send 905.6 ms in all of it` — the part's own name,
  the stage's word beside it.

The existing tests that describe the old shape were left as they were and still hold: the send's six
parts, its `/ other`, the stray part, the `to()` inside a part, the floor, and the two other
`submitting_line` shapes (their fifth argument now carries the word too).

## Gate

From the worktree root, the `xwin` env of `AGENTS.md`, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, `cargo check --locked -p larp-gpu --target
x86_64-pc-windows-msvc` in four shapes — all clean, no warnings:

| shape | result |
|---|---|
| (no features) | `Finished dev profile … in 2.76s` |
| `--features diagnostics` | `Finished … in 3.63s` |
| `--tests` | `Finished … in 0.03s` (fresh from the same run's cache) |
| `--tests --features diagnostics` | `Finished … in 4.43s` |

A host harness of the module's pure side (scratch, outside the tree:
`~/.hermes/cache/scratch/ssz/harness.rs`, generated from `submitzones.rs` with only the clock, the
submitter and the profiler's zones stubbed, so the real `Instant` clock drives the charging): **30
tests, 100 runs — 60 serial and 40 parallel — none failed.** That is the only execution this lane has,
and it is a copy: it caught the chain inversion above, which is the one thing it exists for.

Docs and backstops from the worktree: `python3 -I scripts/check_no_game_data.py` → rc 0; the nine
`tests/test_docs_*.py` and `tests/test_check_no_game_data.py` → all pass. No game unit was running.

## What this lane could not verify

- **No test was executed on the target.** `larp-gpu`'s tests are Windows-target; running them is the
  orchestrator's Wine gate. The host harness above is a copy and does not compile the host side.
- **No run.** Whether the car-entry burst's 905.6 ms lands in `/ copies`, `/ readback` or `/ take` is a
  measurement, not a claim.
- **The work sites in `host.rs` open their parts by hand.** A mutant that deletes one of the twelve
  `part()` lines, or moves the `drop` of the batched path's `_copies` across the retire block, is
  caught only by reading the diff or by a run: there is no `Host` without a D3D12 device, so no host
  test can drive `small_send`, `small_and_heap_send` or the stage's own site.
- **The chain fix changes accounting the whole suite shares.** The Wine gate must pass in full; the
  chain tests are the ones that would catch a regression, and they were the ones that caught the
  sibling lane's.

## What the next run must read

Release at this branch's HEAD with `LARP_STALL_S=1 LARP_CARD_TIMES=1`, the owner's save, and the same
car entry that produced frame 26408:

1. the next multi-second `small_send` stall names exactly one of the seven, with `small_send … ms in
   all of it` beside it — that figure is the 905.6 ms the stage used to be, and the part is where it
   went;
2. the stage line carries `submit: small_send` followed by `/ take`, `/ copies`, `/ retire`,
   `/ readback`, `/ heap`, `/ tiles`, `/ signal` and `/ other`, so the seconds are attributed inside
   the stage and no glue is left unnamed;
3. with `LARP_CARD_TIMES` also on, the `cardcalls` line names the calls those rows are made of.

Read it together with the counters:

- `/ copies` large **and** `allocators::open` or `ExecuteCommandLists` large in the same second → the
  copy list's claim or its execute is the stall, named by `cardcalls`, not by the stage row.
- `/ copies` large with every `cardcalls` row small → the time is the planning or the recording
  (`copy_runs`, the `CopyBufferRegion` loop), which is the layer's own CPU, not the driver's.
- `/ readback` large → the readback objects' list: `graphics_send`'s ordering, the claim, or the
  close/execute of that one list.
- `/ take` large → the gather's locks or the partition, not the submission.
- `/ tiles` large → `sparse::send`'s `UpdateTileMappings`, ahead of the copies.
- `/ signal` large → the copy queue's `Signal` blocking.
- `/ other` large → a cost between the parts, which is where a part is missing: the row is exactly the
  stage's time less its seven, so it is the figure to read before adding an eighth part.
- `/ heap` at 0.00 is expected with copy batching on, as `mips / trim` was expected at 0.00 on that
  memory state: it is a row for a path this run does not take.
