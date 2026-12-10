# Lane I1 — safecopy tested, and its in-place-vs-kernel split readable in a normal build

Branch `lane/i1-safecopy`, worktree `worktrees/i1-safecopy`, base master `032f0e15`.
Two commits: the tests first (`4aefd0ca`), then the change they were written for (`ea819287`).

| commit | what |
|---|---|
| `4aefd0ca` | `test(larp-gpu)`: eleven tests in `safecopy.rs`'s first test module, and the two seams they name — `fit` (the decision, pure) and `Split`/`split_text` (the line's figures) — as `unimplemented!()`. |
| `ea819287` | `feat(larp-gpu)`: `fit` implemented and `read` rewritten around it (behaviour unchanged), the split's counters, `split_line` as an INFO line behind the frame line, one inserted line in `host.rs`, the kernel's timing hooked in `vmcalls::timed`, and the switch's row in `docs/environment-variables.md`. |

The brief's line numbers were stale by a whole reordering of `host.rs`; the facts were not. `read` is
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
  `in_place` and in `faulted` (its bytes are in both: attempted in place, then read by the kernel).
  All of it is touched only with the switch on.
- **The line**: `split_line` prints, as INFO, once a second behind the frame line
  (`host.rs:14833`, the call inserted after `copy_line(frames);` in `Presenter::frame_at`, which is not
  behind any feature): copies, bytes and milliseconds in place, the same by each way one is known
  readable, the faulted count, and copies, bytes and milliseconds through the kernel, "per frame over
  N frames, to frame F" — the frame count the siblings carry and `crate::frame::current()`.
- **The kernel's time**: taken in `vmcalls::timed`, where the `ReadProcessMemory` call is made (`Vm::Read`
  is passed at exactly one site, `host.rs:14149`), because the read happens in `host.rs` and not in
  `safecopy`. In a diagnostics build the same call times it too, so the line reads alike in both; the
  feature's own report lines are untouched.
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

`safecopy.rs` has a test module for the first time. Eleven tests.

**Predicted FAIL on `4aefd0ca` (7) — the finding is an absence, so they fail as named panics of the
`unimplemented!()` seams, not as wrong numbers.** Said plainly rather than dressed up: no RED at
assertion level exists for "there is no in-place counter and no INFO line", because nothing computes
the value that would be wrong.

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

**Expected on `ea819287`:** all eleven pass, 0 failed.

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
behaviour and have not been run.

## Gate (the orchestrator's)

`cargo check` for the crate, from the worktree root, with the xwin environment of `AGENTS.md`:

```sh
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc
```

Measured: **clean, no warning**, `Finished dev profile in 5.12s` (after `ea819287`). The same with
`--features diagnostics`: clean. The same over the package's own test targets: clean.

Checks that need no game, run in the worktree: `python3 -I scripts/check_no_game_data.py` exit 0;
`tests/test_docs_*.py` — nine of ten OK, and `test_docs_cli_flags.py` **fails on master too**
(`--tests` in `docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92`, a pre-existing row).

**The RED and GREEN themselves are the orchestrator's** — no test binary of this lane has been run,
here or under Wine:

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/i1-safecopy
… xwin environment …
WINEPREFIX=… CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
  rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
  --target x86_64-pc-windows-msvc -- --test-threads=1
```

- on `4aefd0ca`: master's totals **+ 11 tests, of them 7 failed** (the panics above) and 4 passed;
- on `ea819287`: master's totals **+ 11 passed**, 0 failed, the same failures as master for the rest.
  A `0 filtered out` beside a pass is a filter failure, not green.

Focused: `… -- safecopy::tests::` should be `11 passed` on `ea819287` and `7 failed; 4 passed` on
`4aefd0ca`.

One risk in the target tests, named: `a_fault_part_way_through_the_copy_…` provokes a real access
violation on a page of its own. If the vectored handler is not reached under Wine (or the fault's
`RIP` is not the label's address there), the binary dies at that test instead of failing it — which is
itself the finding the test exists to make, but it reads as a crash, not as a red test.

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

- **Nothing ran.** Both commits are read and check-built, not executed: the four target tests'
  behaviour (byte-for-byte, overlap, the fault and the resume, the kernel fallback) rests on the
  routine's documented semantics and on `ReadProcessMemory`.
- **One `Instant::now` pair per copy and per kernel read with the switch on** is the only cost added to
  a run; with it off, the added work is one cached-`bool` load beside a copy and one per virtual-memory
  call in `vmcalls::timed`. Not measured: it is small against the calls it sits beside, but the arm
  below is where a run would show it if it were not.
- **`rustfmt` was not run**: the file is not clean at the repository's own width (master's lines are
  hand-wrapped past 100 columns), and reformatting it is not this lane's business. The added lines
  follow the file's habit.
- **The `--features diagnostics` line's kernel time** now comes through the same hook: the feature's
  `CALLS` table is unchanged, and the added `split_kernel` call is a no-op unless the switch is set.

## Open questions

- Does the title's frame ever read a range in place that the guards' rule allows while the *views*
  would also have allowed it — i.e. is the views/guards precedence load-bearing in practice? Only a
  run's line would say (it prints the two counts apart).
- The kernel's time per read under Wine is the number the lane after this one wants (the 19,592 reads
  a frame figure in the module's header is a *diagnostics* build's); this line is the first way to see
  it in a release run.
