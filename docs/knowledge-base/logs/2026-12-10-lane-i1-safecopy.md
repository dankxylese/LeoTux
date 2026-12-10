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
(`4aefd0ca`), seven added after a verifier read the two commits (the section at the end of this one).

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

Expected on this branch's tip (master's 452 + this lane's 18): **470 passed; 0 failed; 33 ignored**.

Focused: `… -- safecopy::tests::` should be `18 passed` on the tip and `7 failed; 4 passed` on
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

## Open questions

- Does the title's frame ever read a range in place that the guards' rule allows while the *views*
  would also have allowed it — i.e. is the views/guards precedence load-bearing in practice? Only a
  run's line would say (it prints the two counts apart).
- The kernel's time per read under Wine is the number the lane after this one wants (the 19,592 reads
  a frame figure in the module's header is a *diagnostics* build's); this line is the first way to see
  it in a release run.
