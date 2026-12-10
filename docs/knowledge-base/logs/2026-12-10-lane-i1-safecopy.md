# Lane I1 — safecopy tested, and its in-place-vs-kernel split readable in a normal build

Branch `lane/i1-safecopy`, worktree `worktrees/i1-safecopy`, base master `87733976` (rebased onto it
from `032f0e15`; master added `--tests` to the docs gate's allowlist, which clears the red this log
used to excuse).
Four commits of the lane, and this record:

| commit | what |
|---|---|
| `cfdf8d71` (`4aefd0ca` before the rebase) | `test(larp-gpu)`: eleven tests in `safecopy.rs`'s first test module, and the two seams they name — `fit` (the decision, pure) and `Split`/`split_text` (the line's figures) — as `unimplemented!()`. |
| `1b2b532b` (`ea819287` before the rebase) | `feat(larp-gpu)`: `fit` implemented and `read` rewritten around it (behaviour unchanged), the split's counters, `split_line` as an INFO line behind the frame line, one inserted line in `host.rs`, the kernel's timing hooked in `vmcalls::timed`, and the switch's row in `docs/environment-variables.md`. |
| `4c92c97f` | `test(larp-gpu)`: five tests the verifier's findings 1, 2, 4 and 5 asked for — `fit`'s heap/hold order, the switch's gate and the row mapping, a faulted copy's row, and a fixture the counters can make. |
| `8f3ee8bd` | `fix(larp-gpu)`: the line's kernel row counted at the kernel call (finding 3), so one population, and the diagnostics clock read moved inside the gate (finding 7). |
| `52d20b3f` | `test(larp-gpu)`: the split's switch is three answers in a test build (`On`/`Off`/`Environment`), off unless a test says otherwise — the round-two isolation. |
| `f49bd5d0` | `test(larp-gpu)`: `read`'s own row for every in-place `fit`, both kernel gates with the switch off, the faulted re-read composed, and the two test-only seams. |
| `04e531ab` | `docs`: the split's two figures are lower bounds on a run's reads, not a partition. |

`4aefd0ca` and `ea819287` are the names the orchestrator measured under Wine (below); the rebase
onto `87733976` touched only `tests/test_docs_cli_flags.py`'s allowlist and not the crate, so those
figures are the crate's on the rebased commits too, plus this session's seven tests.

The brief's line numbers were stale by a whole reordering of `host.rs`; the facts were not. `read` was
`safecopy.rs:312`, `copy_known` `:273`, `NOT_IN_PLACE` `:123`, the backstop `:86`, all as said; the
read path is `host.rs:14136` (not 12393) and the per-step diagnostics report `host.rs:14804` (not
13007). `copy_known`'s callers are `heapfeed.rs:322/812/1447` and `draw.rs:6683`.

## What was already true, and what was not

- **The kernel side was already counted, and already formatted — where nothing reads it.** `NOT_IN_PLACE`
  is drained and printed by `late_line` (`host.rs:7485`) in a normal build. But that line is
  `tracing::debug!`, and a build without the `diagnostics` feature caps the log at INFO
  (`crates/larp-core/src/logging.rs:56-60`): **no recorded run can show it**. It is also inside a
  function that returns early unless the late-submission line is on (`host.rs:7307`).
- **The in-place side had no counter at all** outside the `diagnostics` feature: `STEPS`/`count_step`
  and `Step::how()` are behind it (`safecopy.rs:209-220`, `:178`). So "how much of a frame reads in
  place" was unmeasured in every build that gets recorded — the gap this lane closes.
- **The frame line's copies (0.1 ms / 0.2 MB) are not a safecopy figure**, as the brief said: they
  are `PREPARING`/`COPY_BACK` (`host.rs:14713-14721`), the copy queue's own bytes.

## What changed

- **`fit`**: the decision `read` used to carry inline, as a pure function — `heap` first (nothing
  asked), then `held` (the read over the range's mapping), then `shown`, and `why` only where the
  views say no. The answers arrive as lazy closures, not values, because `read_only_why` must not be
  asked unless the hold was taken: dropping that laziness is the one change here that would be
  unsound, and the tests kill it (below). `read` is rewritten as `fit` plus a match; the not-in-place
  rows, the step's `how`, and which ranges are asked what are those of before.
- **The split's counters**: rows for the copies in place by what made them known readable (the
  runtime's views, the guards' rule, a heap committed at its reservation, `copy_known`'s caller's
  word), the ones that faulted, and the reads through the kernel. A copy that faulted is counted in
  `in_place` and in `faulted` (its bytes are in both: attempted in place, then read by the kernel),
  and in no way's row — the fault is what became of it. So `in_place` is the five ways summed, in
  copies, in bytes and in time alike, and `Split`'s doc now says so: it is the only arithmetic a run
  can produce. All of it is touched only with the switch on.
- **The line**: `split_line` prints, as INFO, once a second behind the frame line
  (`host.rs:14833`, the call inserted after `copy_line(frames);` in `Presenter::frame_at`, which is not
  behind any feature): copies, bytes and milliseconds in place, the same by each way one is known
  readable, the faulted count, and copies, bytes and milliseconds through the kernel, "per frame over
  N frames, to frame F" — the frame count the siblings carry and `crate::frame::current()`.
- **The kernel's rows**: all three — copies, bytes and time — counted where the `ReadProcessMemory`
  call is made (`host.rs:14149`, the one site `Vm::Read` is passed at): `kernel_copy(len)` beside it
  and `split_kernel(time)` from `vmcalls::timed`, which is the same call. `not_in_place` keeps
  `NOT_IN_PLACE`'s per-reason counts and counts nothing of the line, because a refusal is not yet a
  read: a copy in place that faulted is re-read by the kernel with no refusal counted, and counting
  at the decision would have printed 0 copies beside 12 ms. In a diagnostics build the same call
  times it too, so the line reads alike in both; the feature's own report lines are untouched.
- **`copy_known`'s overlap rule** is now written down: the copy runs forward, one byte at a time, so a
  destination *below* the source is exact, and one above it would smear as such a copy does — which
  nothing asks for, the destination being ours and the source title memory.
- **The switch**: `LARP_SAFECOPY_SPLIT`, read through `larp_core::switch::on` (the words `1`/`on`/
  `true`/`yes`), cached in a `OnceLock`. Unset: nothing counted, nothing printed, nothing changed.
  Set: two clock reads per copy in place and per kernel read.

Semantics, fallbacks and defaults are unchanged: same decision, same rows for refusals, same
`steps_line` and `vmcalls` output, same behaviour with the switch off but for one atomic bool load
beside a copy.

## Tests

`safecopy.rs` has a test module for the first time. Eighteen tests: eleven written with the change
(`4aefd0ca`), seven added after a verifier read the two commits (the section at the end of this one);
five more closed the second verifier's four gaps (the round-two section below), twenty-three in all.

**Predicted FAIL on `4aefd0ca` (7) — the finding is an absence, so they fail as named panics of the
`unimplemented!()` seams, not as wrong numbers.** Said plainly rather than dressed up: no RED at
assertion level exists for "there is no in-place counter and no INFO line", because nothing computes
the value that would be wrong. Measured: 456 passed; 7 failed; 33 ignored, the seven names below.

| test | why it fails on `4aefd0ca` |
|---|---|
| `safecopy::tests::fit_reads_a_heap_committed_at_its_reservation_without_asking_anything` | `fit` panics |
| `safecopy::tests::fit_sends_a_range_the_runtime_is_changing_to_the_kernel_without_asking_anything` | `fit` panics |
| `safecopy::tests::fit_takes_views_that_show_every_byte_before_the_guards_rule` | `fit` panics |
| `safecopy::tests::fit_reads_in_place_by_the_guards_rule_where_views_do_not_show_every_byte` | `fit` panics |
| `safecopy::tests::fit_sends_memory_the_guards_do_not_keep_to_the_kernel_and_keeps_its_reason` | `fit` panics |
| `safecopy::tests::split_text_names_the_copies_in_place_and_through_the_kernel_with_bytes_and_ms` | `split_text` panics |
| `safecopy::tests::split_text_carries_the_frames_and_the_frame_the_line_is_over` | `split_text` panics |

**Predicted PASS on `4aefd0ca` (4) — characterization, labelled as such.** They say what today's code
already does, on memory of the test's own (no title memory, no device, no game); they need the
Windows target only because the crate is one:

- `copy_known_copies_a_readable_source_byte_for_byte` — 4 KiB of a pattern, sentinels either side of
  the destination: the copy writes exactly its range.
- `copy_known_copies_an_overlapping_destination_below_the_source_exactly` — the forward-copy rule above,
  pinned in the direction that is implementation-independent.
- `a_fault_part_way_through_the_copy_leaves_the_prefix_and_a_resumed_copy_finishes_it` — the second of
  two committed pages taken to `PAGE_NOACCESS`: the copy returns false (the vectored backstop, not a
  crash), the bytes before the page are in place, and a copy resumed there completes.
- `read_sends_memory_the_guards_do_not_keep_to_the_kernel_and_the_kernel_copies_it_whole` — a heap of
  the test's own is refused in place (`NOT_IN_PLACE` row 5 moves), and `host::read_title` then copies
  it whole through the kernel.

**Measured on `ea819287`:** 463 passed; 0 failed; 33 ignored — all eleven pass, the fault test among
them (the vectored handler is reached under Wine).

## Evidence without a Windows test binary

The two pure seams were extracted verbatim into a standalone `rustc --edition 2024 --test` harness
(`~/.hermes/cache/scratch/i1_split_harness/main.rs`) — the seven pure tests and the exact `fit`,
`Split` and `split_text` of the file. Nothing of `larp-gpu` was compiled into it and it touches no
game data.

- Against `ea819287`'s code: **7 passed; 0 failed**.
- Against `4aefd0ca`'s seams (`unimplemented!()` restored in the copy): **0 passed; 7 failed**, the
  seven names above — the RED the orchestrator is asked to measure, reproduced off-target.
- Mutations of the extracted copy, each run:
  - the answers asked eagerly (the order kept, the laziness dropped — unsound, `read_only_why`
    without the hold): **3 failed** (`fit_reads_a_heap_…`, `fit_sends_a_range_…`, `fit_takes_views_…`);
  - the hold ignored (a range the runtime is changing read in place): **1 failed**
    (`fit_sends_a_range_…`);
  - the line's kernel figures taken from the copies in place: **1 failed** (`split_text_names_…`).

The four target tests have no off-target evidence: they were written against the routine's documented
behaviour. Measured under Wine by the orchestrator: 463 passed, 0 failed, 33 ignored on `ea819287`,
`a_fault_part_way_through_the_copy_…` among the passes.

**The seven tests of this session's second read** were run the same way — a second harness
(`~/.hermes/cache/scratch/i1b/build_harness.py`, `harness/`) cuts the module's decision, counters,
line and test module out of `safecopy.rs` by markers and builds them against the real `tracing`
crate on the host, replacing only the Windows copy routine (a memcpy that faults where the test says)
and the tests that need `VirtualAlloc`. **13 passed; 0 failed**, `--test-threads=1`. Ten mutations of
that copy, each one run, each killed by the test named for it (`mutate.py`):

| mutation | failed |
|---|---|
| `fit` consults the hold before the heap | `fit_reads_a_heap_with_no_hold_taken_in_place_…` |
| `split_on` answers true unconditionally | `the_split_is_counted_and_printed_only_with_the_switch_set` |
| `counted` loses its gate | `the_split_is_counted_and_printed_only_with_the_switch_set` |
| `split_line` loses its gate | `the_split_is_counted_and_printed_only_with_the_switch_set` |
| `take_split` reads guards and views into each other's field | `each_way_a_copy_in_place_…`, `the_split_is_…` |
| `copy_in_place` counts a faulted copy in its way's row | `a_copy_that_faults_in_place_…` |
| `copy_in_place` counts every copy in the views' row | `each_way_a_copy_in_place_…` |
| the fixture's `in_place` is not the five ways summed | `split_text_names_…`, `the_figures_of_the_line_…` |
| the fixture's rows collide in count | `split_text_names_…`, `the_figures_of_the_line_…` |
| the kernel's copies counted at the refusal (`not_in_place`) again | `the_kernel_row_is_counted_where_the_kernel_call_is_made_…` |

Two tests have no off-target evidence and are the crate's own read path:
`a_range_read_through_the_kernel_is_one_kernel_row_copy_…` (`host::read_title`) and
`a_copy_that_faults_in_place_…`'s Windows half (`VirtualAlloc`, `PAGE_NOACCESS`) — the harness runs
the same accounting with the fault simulated instead.

## Gate (the orchestrator's)

`cargo check` for the crate, from the worktree root, with the xwin environment of `AGENTS.md`:

```sh
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc
```

Measured: **clean, no warning**, `Finished dev profile in 2.86s` (after `8f3ee8bd`). The same with
`--features diagnostics`: clean (6.33s). The same over the package's own test targets, with and
without the feature: clean.

Checks that need no game, run in the worktree: `python3 -I scripts/check_no_game_data.py` exit 0;
`tests/test_docs_*.py` — **ten of ten OK** after the rebase onto `87733976` (`--tests` was the last
foreign flag the CLI flags test did not allow; master added it, so the red this log used to excuse as
pre-existing is gone and `test_docs_cli_flags.py` passes).

**The RED and GREEN are the orchestrator's** — no test binary of this lane has been run here, and
none is run under Wine by this lane's owner:

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/i1-safecopy
… xwin environment …
WINEPREFIX=… CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
  rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
  --target x86_64-pc-windows-msvc -- --test-threads=1
```

Measured by the orchestrator:

- on `4aefd0ca`: **456 passed; 7 failed; 33 ignored** — the seven panics above, by name;
- on `ea819287`: **463 passed; 0 failed; 33 ignored**, `a_fault_part_way_through_the_copy_…` among
  the passes. A `0 filtered out` beside a pass is a filter failure, not green.

Expected on this branch's tip: **508 passed; 0 failed; 34 ignored** on `84afae7b` (485 + this lane's
23) — measured as 475 / 0 / 33 on the old base `87733976` before the rebase, and the round-two
section below has the sums. The crate's checks and the harness are in this log; the Wine gate is
the orchestrator's.

Focused: `… -- safecopy::tests::` should be `23 passed` on the tip and `7 failed; 4 passed` on
`4aefd0ca`.

The one risk that was named in the target tests is settled: `a_fault_part_way_through_the_copy_…`
provokes a real access violation on a page of its own, and the concern was that if the vectored
handler were not reached under Wine the binary would die there instead of failing. It passes — the
handler is reached, and the fault becomes the failure return.

## What a run would answer, and how that was proved without a test

A non-test reader, as the brief asked: `host.rs:14829-14833`

```
        crate::hostmem::second();
        crate::heapfeed::line(frames);
        copy_line(frames);
        // With `LARP_SAFECOPY_SPLIT`: the reads in place and through the kernel.
        crate::safecopy::split_line(frames);
```

is inside `Presenter::frame_at` (`host.rs:14681`), the function that prints the frame line every
second — no `cfg` on it or on the block. `split_line` (`safecopy.rs:573`) returns at once unless
`split_on()`, which reads `LARP_SAFECOPY_SPLIT` through `larp_core::switch::on` and caches it; when it
is on, the line is `tracing::info!`, and a build without the `diagnostics` feature caps at INFO, so
`play.log` would carry it.

**What one run with `LARP_SAFECOPY_SPLIT=1` would then answer**, per second: how many copies read
title memory in place and how many went through the kernel, their bytes and their milliseconds, the
in-place copies split by what made them known readable (the runtime's views, the guards' rule, a heap
committed at its reservation, `copy_known`'s word), and how often the in-place copy faulted. That
last number has never been readable in a run at all; the split itself has been readable only in a
`diagnostics` build, which no recorded run is.

## Unverified, and what a verifier should look at

- **What was run and what was not.** The crate's binary ran under Wine (the orchestrator's gate:
  463 passed, 0 failed, 33 ignored on `ea819287`, and this session's seven tests off-target at 13
  passed). No *game* run was made with `LARP_SAFECOPY_SPLIT=1`, so the line's figures in a live run,
  and the cost below, are still arguments, not measurements.
- **One `Instant::now` pair per copy and per kernel read with the switch on** is the only cost added to
  a run; with it off, the added work is one cached-`bool` load beside a copy and one per virtual-memory
  call in `vmcalls::timed`. In a `diagnostics` build the kernel read's clock read is inside the gate
  now, so a build with the switch off takes no clock read it would not have taken. Not measured: it is
  small against the calls it sits beside, but the arm below is where a run would show it if it were
  not.
- **`rustfmt` was not run**: the file is not clean at the repository's own width (master's lines are
  hand-wrapped past 100 columns), and reformatting it is not this lane's business. The added lines
  follow the file's habit.
- **The `--features diagnostics` line's kernel time** comes through the same hook: the feature's
  `CALLS` table is unchanged, and the added `split_kernel` call is a no-op unless the switch is set.

## The verifier's findings, and what closed them

A fresh verifier read `4aefd0ca` and `ea819287` and returned PASS WITH NOTES: two substantive test
gaps, four cosmetics, one record to correct. What was done, in `4c92c97f` (tests) and `8f3ee8bd`
(code, plus the two tests that need `kernel_copy` to exist):

| finding | what | closed by |
|---|---|---|
| 1 | `fit`'s heap/hold order unpinned: swapping the two checks left all eleven green, and `read` passes `held = false` exactly where `heap` is true, so the reorder would send every committed-heap read through the kernel as row 2 | `fit_reads_a_heap_with_no_hold_taken_in_place_rather_than_as_the_runtime_changing_it`, both inputs (`held` false and true) |
| 2 | "counters untouched unless the switch is on" had no test; nothing referenced `split_on`, `SPLIT`, `counted`, `take_split`, `split_kernel` or `split_line`, so a swap in `take_split` or a wrong row in `counted` was green | `the_split_is_counted_and_printed_only_with_the_switch_set` (gate both ways, plus the switch's own answer from the environment), `each_way_a_copy_in_place_…`, and a `#[cfg(test)]` thread-local `SPLIT_OVERRIDE` instead of `env::set_var` |
| 3 | the line's kernel group was two populations — copies and bytes from `not_in_place`, milliseconds from `split_kernel` — so a fault's re-read printed 0 copies beside 12 ms | copies, bytes and time all counted at the kernel call (`kernel_copy` in `host::read_to`); `not_in_place` counts none of the line; pinned by `the_kernel_row_is_counted_where_the_kernel_call_is_made_…` and `a_range_read_through_the_kernel_is_one_kernel_row_copy_…` |
| 4 | the fixture's row counts collided (guards/heaps/faulted 60, views/kernel 120), so a column mixup survived | every row's count distinct (15/2/3/4/5/1/6 a frame), asserted by `the_figures_of_the_line_are_the_arithmetic_the_counters_make` |
| 5 | the fixture's arithmetic was one the code cannot make (`in_place` ≠ views+guards+heaps+known+faulted) while 398-401 documents the fault counted in `in_place` and in `faulted` | fixture is what `copy_in_place` produces, `Split`'s doc states the identity, and both are pinned by the same test and by `a_copy_that_faults_in_place_…` |
| 6 | `docs/environment-variables.md` said in place is "one `rep movsb`, with neither the guards nor the kernel asked" — true of the heap and known rows only | the row now names the four ways and says only that the kernel is not asked |
| 7 | a diagnostics build evaluated `started.elapsed()` before the gated `split_kernel`, taking a clock read with the switch off | the read is inside the gate (`vmcalls::timed`) |
| 8 | the knot-9 claim was unevidenced: the log said nothing ran | the measured gate is in this log, and the "not been run" sentences are gone |

The verifier's informational notes and its mutation table needed nothing and were left as they stood.

## Round two — the four test gaps, the isolation, and the doc's partition claim

A second verifier read this branch's tip and returned PASS WITH NOTES: the code accepted, four
substantive test gaps and one doc overstatement, all found by its own mutation run. Four commits
close them — `52d20b3f` and `f49bd5d0` (tests), `04e531ab` (the doc), and this one (the record):

| finding | what its mutation left green | closed by |
|---|---|---|
| 1 SUBSTANTIVE | `read`'s own row mapping (`safecopy.rs:396-399`): `Fit::Heap => (ROW_HEAPS, …)` changed to `ROW_VIEWS`, or `Fit::Views => (ROW_VIEWS, …)` to `ROW_GUARDS`, left 19 of 19 green. `each_way_a_copy_in_place_…` pins `copy_in_place`'s `row` argument, not `read`'s choice of it. | `read_books_a_copy_of_a_heap_committed_at_its_reservation_in_the_heaps_row`, `read_books_a_copy_of_a_range_the_views_show_in_the_views_row`, `read_books_a_copy_the_guards_hold_read_only_in_the_guards_row` — each drives `read` and asserts the row that moves and that no other does; the fourth `fit` (the kernel's) is the no-row case, asserted in `read_sends_memory_the_guards_do_not_keep_…`, which now holds the counters. Two test-only seams make the states without a title: `regions::committed_at_its_reservation` (the real `committed_heap`) and `watch::read_only_by_our_hand` (the real `protect`) |
| 2 SUBSTANTIVE | `kernel_copy`'s and `split_kernel`'s own `if !split_on() { return; }` (the verifier's `safecopy.rs:570` and `:582`; `:596` and `:608` on this tip, the round-two tri-state above them): deleting either left 19 of 19 green, because the one test that touched them held the switch on | `kernel_copy_and_split_kernel_count_nothing_with_the_switch_off` calls both with it off and asserts the row does not move, then with it on (so the silence is not two functions that count nothing) |
| 3 SUBSTANTIVE | isolation: with `LARP_SAFECOPY_SPLIT=1` in the environment the suite was flaky at default parallelism (the verifier: 2 of 5 runs, on `split.kernel == [0;3]`), because `split_on()` was then true on every thread and a test that counted nothing counted beside one that did | the override is an `Ask` — forced on, forced off, or the environment — and **off** is what a thread starts as, so a test that says nothing counts nothing whatever the environment sets; the one test that needs the environment's answer asks for it (`Switch::environment`). Measured below: 30 of 30 green across the environment matrix |
| 4 SUBSTANTIVE | the faulted re-read's composition: `a_copy_that_faults_…` calls `copy_in_place` directly and asserts `split.kernel == [0;3]`; `a_range_read_through_the_kernel_…` covers only the refusal, so nothing tested the two together | `a_copy_that_faults_in_place_is_read_again_through_the_kernel_and_counted_once_in_each` — the guards hold the range read-only, the second page is taken away behind them, `host::read_title` is called: in place +1, faulted +1, kernel +1, each with the bytes it was asked for. It dies under "the kernel read counted nowhere" and "counted twice" (measured) |
| 5 COSMETIC | — | `docs/environment-variables.md:137` said a faulted copy "is counted in place and through the kernel" and then that "each read of title memory is in exactly one of the two groups": a contradiction, and the population was overstated (the row put a partition where the counters put two lower bounds). `04e531ab` |
| 6 COSMETIC | — | `vmcalls.rs:218`'s `&& split_on()` is **not testable by construction**, and nothing here claims it: what it gates is a clock read (`started.elapsed()` and a call that returns at once), not a count — with the gate gone, a diagnostics build with the switch off takes one `Instant::now` more per kernel read and the row is unchanged, because `split_kernel` has its own gate (finding 2's, which *is* tested). Its cost is the thing a run would show, not a test |

The verifier's finding 3 also said the override "can only force ON". Read against the code it could
force either way (`Option<bool>`), but what it could not do was leave a test that said *nothing*
silent: `None` was the only "defer", so on every thread that set no override `LARP_SAFECOPY_SPLIT=1`
counted. That is the state the third `Ask` variant names, and the default is now the opposite of it.

### Measured off-target, and what stays Wine-only

The module and its **whole** test module were cut from `safecopy.rs` by markers
(`~/.hermes/cache/scratch/i1c/build_harness.py`, `harness/`) and run on the host, with only the
Windows boundaries replaced: the copy routine (`rep movsb`) is a copy that stops at a page a test
took away and returns the failure return, the vectored handler's `install` is a no-op, and
`VirtualAlloc`/`VirtualProtect`/`VirtualFree` are memory of the test's own whose `PAGE_NOACCESS`
ranges that copy routine and the kernel read consult; `host::read_title` is `host.rs`'s `read_to`
(counted at the call, then the kernel's read), and `regions`/`watch`/`titleviews`/`vmcalls` answer as
a run's state does.

- **`23 passed; 0 failed`**, the module's 18 tests and the 5 added ones, `--test-threads=1`.
- **The isolation, as the brief asked for it measured**: the environment variable unset, `1` and
  `garbage`, at `--test-threads=1` and `4`, five runs each — **30 of 30 green**. The same module
  with the override defaulting to `Environment` (the old behaviour), four threads and
  `LARP_SAFECOPY_SPLIT=1`: **2 of 20 runs red**, on
  `a_copy_that_faults_in_place_is_read_again_through_the_kernel_and_counted_once_in_each` reading
  `split.kernel` as two copies — another test's kernel read inside the counting test's window, the
  verifier's flake by name.
- **Mutations, each run alone, each killed by name** (`mutate.py`; every replacement asserted to
  apply exactly once):

| mutation | failed |
|---|---|
| `Fit::Heap`'s row → the views' row | `read_books_a_copy_of_a_heap_committed_at_its_reservation_in_the_heaps_row` |
| `Fit::Views`' row → the guards' row | `read_books_a_copy_of_a_range_the_views_show_in_the_views_row` |
| `Fit::Guards`' row → the views' row | `read_books_a_copy_the_guards_hold_read_only_in_the_guards_row` |
| `kernel_copy` loses its gate | `kernel_copy_and_split_kernel_count_nothing_with_the_switch_off` |
| `split_kernel` loses its gate | `kernel_copy_and_split_kernel_count_nothing_with_the_switch_off` |
| the kernel read counted nowhere (`read_to`'s `kernel_copy` deleted) | `a_copy_that_faults_in_place_is_read_again_through_the_kernel_and_counted_once_in_each`, `a_range_read_through_the_kernel_is_one_kernel_row_copy_with_its_bytes_and_its_time`, `read_sends_memory_the_guards_do_not_keep_to_the_kernel_and_the_kernel_copies_it_whole` |
| the kernel read counted twice | the same three |
| the override defaulting to the environment (the isolation before this round) | 2 of 20 runs red, as above |

**What the harness cannot settle, and stays Wine-only**: that `watch::read_only_by_our_hand`'s
`VirtualProtect(PAGE_READONLY)` succeeds on a page of the test's own and that
`read_only_why` answers 0 afterwards (the guards tests' precondition, asserted there so it fails
loudly if not); that the copy in place really faults on a `PAGE_NOACCESS` page and the vectored
handler returns it (the composition test's fault, and `a_fault_part_way_through_the_copy_…`'s);
that `ReadProcessMemory` fails on that page, so the composed `read_title` returns false; and that
`titleviews::shown` agrees with `title_memory_view` for a `Vec`'s bytes. The harness models those
four at the boundary; the counters and the rows it runs are the file's own. So: **the arithmetic of
all five new tests is verified here, their Windows half is the orchestrator's gate.**

Also true of the new tests and worth knowing before reading a red: the heap test **leaks** its
`Vec` on purpose (`regions` keeps a committed heap for the run and has no way to forget one, and a
page given back could be handed to another test, which `read` would then take for a heap), and the
guards and composition tests give their page back — protection, then the guards' note
(`title_memory_view_again`), then `VirtualFree` — because a block left read-only in a set the whole
process shares would follow whatever is mapped there next.

### What the Wine gate caught first, and what the harness had hidden

The orchestrator's gate on `2a8eac57` read **473 passed / 2 failed / 33 ignored**, both reds at the
new seam's own precondition:

```
read_books_a_copy_the_guards_hold_read_only_in_the_guards_row
  the guards do not hold the page read-only, so `read` would not take it in place
a_copy_that_faults_in_place_is_read_again_through_the_kernel_and_counted_once_in_each
  the guards do not hold the range read-only, so `read` would not attempt it in place
```

The seam was right and the tests asked for the wrong unit. `crate::watch::PAGE` is **64 KiB** — the
console's page, the unit `Guards::protected` is keyed by and the unit `protect` makes read-only in
one `VirtualProtect` over `from * BLOCK .. to * BLOCK`. Both tests reserved 4 KiB, so the change
named a 64 KiB range with 60 KiB of it uncommitted: Windows refuses it (`ERROR_INVALID_ADDRESS`),
the per-block retry refuses too, `protect` notes the block **absent** instead of guarded (its own
answer for memory that is not there), and `read_only_why` answers 2 — a block the guards know but
do not hold read-only — not 0. This is not a Wine quirk: a 4 KiB reservation fails the same way on
Windows. `172bd5ca` makes both tests take a whole block (`own_pages` refuses a length that is not
one and a reservation that does not begin at a block's start; the composition test asks for two
kernel pages inside one whole block, and its `PAGE` const is `KERNEL`, which is what it always
was). No assertion was weakened, none was skipped, and the seam is unchanged.

The harness is the part that was wrong, and saying so matters more than the fix: the first
generator shimmed `read_only_by_our_hand` as "note the range's blocks and answer yes", so it passed
a seam it never ran. The second (`build_harness2.py`) models the guards' own machinery — 64 KiB
blocks, the `protected` and `absent` sets, `protect`'s run-then-block-then-absent order, and a
`VirtualProtect` that refuses a range outside its reservation, as Windows does. Against the
unfixed file it fails those two tests with the orchestrator's exact messages (`21 passed; 2
failed`); against this tree, `23 passed; 0 failed`. What a harness cannot do is catch a shim that
is kinder than the API: the crate's own run is what found this, and should have been predicted —
`crate::watch::PAGE` says 64 KiB in the file the tests sit beside.

Net for the gate: **475 passed / 0 failed / 33 ignored** on this branch (452 + 23), the two reds
above gone, nothing else moved.

### What the merge gate caught: the fixtures were not views

With the lane merged, the gate read **506 passed / 2 failed / 34 ignored** — the same two tests, the
same two panics, on a tree where nothing of this lane's code had changed. That is the wineprotect
fix's own boundary, and it invalidates the fixture rather than the assertion: upstream `14f5212c`
("under Wine, leave memory that is no view writable when a run is guarded", #5414) makes `protect`
ask the system what a run is, block by block, and guard only its **views** and holes
(`protect_views`). Committed memory that is *no* view — `MEM_PRIVATE`, which `VirtualAlloc` gives —
deliberately keeps its protection and is in no set of the guards', because a guard run that once
crossed a thread's stack made it read-only and ended the process at the next push. So a fixture of
private pages could no longer reach the state `read`'s guards case is about: the premise "the guards
hold this page read-only" became unreachable, not unlucky.

Both fixtures are now real views (`6ac75979`, rebased): `View`, a pagefile-backed section
(`CreateFileMappingW(INVALID_HANDLE_VALUE, …)` + `MapViewOfFileEx`) of one whole 64 KiB block,
unmapped and its section closed when it drops — `MEM_MAPPED`, which is exactly what
`crate::watch`'s `piece_of`/`is_view` call a view and the only memory its Wine `protect` makes
read-only. Nothing was taken out of the tests: the pattern is still filled in and the copy's bytes
still asserted; the composition test still takes the view's second 4 KiB kernel page to
`PAGE_NOACCESS`, so the copy in place still faults, the vectored handler still returns it, and the
kernel's read of the range still fails. The heap test's deliberate leak is unchanged.

The seam also moved up a step, from `protect` to production's whole entry: `watch::guarded_as_a_view`
calls `guard(at, at + len)` — so `is_view` is asked, the handler is installed and `guard_view_locked`
runs — and answers whether the guards hold every block of the range read-only afterwards. A private
page is refused there, as it is in a run, which is the property the old fixture lacked: the fixture
is now a thing production would guard, and the test cannot pass on memory it would not.

Reproduced off-target against the merged semantics before trusting it (`build_harness3.py`: the shim
now remembers `MEM_PRIVATE` vs `MEM_MAPPED` per reservation, answers `is_view`, and models
`protect_views` leaving no-view memory alone and `VirtualProtect` refusing a range outside its
reservation). With the fixture made private — the code this lane had before `6ac75979` — the two
tests fail with the merged gate's two panics (`21 passed; 2 failed`); with the section, `23 passed;
0 failed`; the isolation matrix is again 30 of 30 green over `LARP_SAFECOPY_SPLIT` unset, `1` and
`garbage` at one and four threads; and every mutation of the row, the gates and the kernel counts is
still killed by name. The harness has now been wrong in a kindness twice (a seam that answered for
itself, then a fixture the API refuses) and the crate's own run found it both times — which is the
argument for the Wine gate being the gate.

Expectation after the rebase onto `84afae7b`: **508 passed / 0 failed / 34 ignored** (master's 485
plus this lane's 23), the two reds above green.

### The gate this branch expects

One total now, because the branch stands on the current master. `84afae7b` reads **485 passed / 34
ignored**: the gates skill's measured 452 on `032f0e15` plus the ten tests of the merges that tree
then carried (462) plus the twenty-four the later merges added (`git diff 76382e5a..84afae7b --
crates/larp-gpu` holds 24 `#[test]`, one `#[ignore = "microbenchmark"]`). The orchestrator's merge
gate pins it from the other end: 506 passed + 2 failed + 34 ignored = 508 = 485 + this lane's 23,
with the same two reds this section's predecessor describes.

So the rebased tip should read **508 passed; 0 failed; 34 ignored** — the branch's own run and the
merged run are now the same number, and the two reds are the two tests above, green. The Wine gate
is the orchestrator's; what was run here is the harness.

The crate's own checks were run here on the rebased tree: `cargo check --locked -p larp-gpu --tests
--target x86_64-pc-windows-msvc` clean, no warning (7.9 s incremental), and the same with
`--features diagnostics` clean (10.6 s) — the new tests compile in the crate they live in, which a
harness cannot prove.

## Open questions

- Does the title's frame ever read a range in place that the guards' rule allows while the *views*
  would also have allowed it — i.e. is the views/guards precedence load-bearing in practice? Only a
  run's line would say (it prints the two counts apart).
- The kernel's time per read under Wine is the number the lane after this one wants (the 19,592 reads
  a frame figure in the module's header is a *diagnostics* build's); this line is the first way to see
  it in a release run.
