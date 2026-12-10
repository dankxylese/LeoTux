# Lane stutter-holders — the stall line names the holder, the prepare, the switch

Branch `lane/stutter-holders`, worktree `worktrees/stutter-holders`, from `master` `b88388cc`.
Answers `run-dirs/fleet/2026-12-10-stutter-hunt-dig.md` (read in full first), whose evidence is
`run-dirs/leotux-645cc19/stutter-hunt-2.stdout` (release `53e9e05d`, `LARP_STALL_S=1
LARP_CARD_TIMES=1 LARP_STACKS=2,4,…,240`). Findings: `run-dirs/fleet/stutter-holders-findings.md`.
Nothing was launched and no Windows test binary was run from this lane; no game data is in any
commit (`scripts/check_no_game_data.py` clean).

## Commits (test first, then one per class)

| commit | what |
|---|---|
| `c31da0bb` | `test(larp-gpu, larp-loader)`: 13 tests, no production change |
| `f5101063` | the queue's `held` lock names its holder and the hold time (item 1) |
| `f32bfb68` | the prepare's stages, published and summed (item 2) |
| `53a91ac9` | the submit thread carries a name in a release build (item 3) |
| `c13e72a2` | `LARP_STACKS` in every build, and a dump that can repeat (item 4) |
| `5f8265e0` | the guards'/journal's word names the thread inside the lock (item 5) |
| `5a15be20` | a release count of memory-map calls of 10 ms or more (item 6) |

Every commit after the tests compiles on its own (`cargo check -p larp-gpu -p larp-loader
--target x86_64-pc-windows-msvc`, checked at each commit of the series, no warnings).

## The intentional RED

Measured on `c31da0bb` alone (`cargo check --locked --tests -p larp-gpu -p larp-loader
--target x86_64-pc-windows-msvc`), 21 errors, no test in either crate compiled or ran:

- `larp-gpu` (20 errors): `cannot find function held_locked_line` (×3), `cannot find function
  lock_word` (×3), `no method named id` on `Place` (×3), `no method named name` (×3),
  `no variant, associated function, or constant named from_id` (×2), `ALL` (×1), `STAGES` (×1),
  `cannot find function text` (×1), `unresolved import super::submitting_line` (×1),
  `unresolved import super::slow_text` (×1), `unresolved imports super::{parse_stall_stacks,
  stacks_line, StackDumps}` (×1).
- `larp-loader` (1 error): `unresolved import super::times_of`.

Test names, by file:

- `queue.rs`: `held_locked_line_names_the_holder_its_thread_and_how_long_it_has_held_the_queue`,
  `held_locked_line_says_when_no_thread_stamped_the_lock`
- `host.rs`: `submitting_line_names_the_stage_a_prepare_is_in_and_its_ms`,
  `submitting_line_leaves_the_stage_out_between_submissions`
- `submitzones.rs`: `every_stage_has_its_own_id_and_its_printed_name`,
  `stage_text_gives_the_send_stages_their_ms_a_frame`
- `stall.rs`: `parse_stall_stacks_reads_once_each_and_a_threshold_of_seconds`,
  `stack_dumps_happen_at_the_report_the_switch_names`, `stacks_line_says_whether_the_dump_repeats`,
  `lock_word_names_the_current_holder_of_a_lock_that_is_not_free`
- `vmcalls.rs`: `slow_calls_of_ten_ms_are_counted_and_named`,
  `slow_text_is_none_when_no_call_took_ten_ms`
- `larp-loader/stacks.rs`: `stacks_times_reads_the_seconds_list_and_refuses_an_empty_one`

**Their execution is the orchestrator's**: they are Windows-target tests and this lane does not run
those under Wine. `cargo check --tests` compiles them; the expected strings were additionally
exercised on the host from verbatim copies of the formatters (all 13 assertions' text and the two
`None` cases).

## Gate

`cargo check --locked --target x86_64-pc-windows-msvc`, `CARGO_BUILD_JOBS=2 nice -n 19`, the
`xwin` env of AGENTS.md: clean, no warnings, in all four shapes — `-p larp-gpu -p larp-loader
-p larp`, the same with `--features larp/diagnostics`, and `--tests` for the two crates with and
without `larp-gpu/diagnostics,larp-loader/diagnostics`. No game unit ran during any of them
(`pgrep -af 'gta6|larp\.exe'` before each). Docs: the nine `tests/test_docs_*.py`,
`tests/test_check_no_game_data.py`, `scripts/tests/test_larp_run.py` and
`scripts/check_no_game_data.py` all pass.

## Decisions

- **The queue's holder is a stamped note, not a lock with a wrapper.** `Queue::holder` is written by
  `holding(&Queue)` and cleared by its guard, and every take of `held` goes through it — including
  `drain_held_with`, the site the dig identified as holding the lock across a whole prepare.
- **The stage of a prepare is published in every build** and only *summed* behind
  `LARP_CARD_TIMES`: the stall line needs the stage always, the per-stage milliseconds are a
  report and the accumulator costs a clock read per stage transition.
- **`LARP_STALL_STACKS` rather than reusing `LARP_STACKS`**: the watcher's dump is a different
  trigger from a time schedule, and the dig's defect was that one dump a run is spent early. `once`
  keeps today's behaviour byte for byte.
- **The guards' holder is separate from the last taker.** `TAKER` stays as it was (quantised,
  "how long ago"); `HOLDER` is stamped/cleared and answers "who is inside it now". `watch.rs`'s
  `Held<G>` clears the note *after* the guard is let go, so a lock found held always has a holder.
  It also closed a real gap: `read_only_why` took the guards' lock with no note at all.
- **The 10 ms vmcalls counter is on in every release build, with no switch.** A switch would have
  made the answer depend on remembering to set it, which is exactly how `LARP_STACKS` was lost.
  Cost: two clock reads per memory-map call (~2,400 a frame while the world streams).

## The verifier's round (substantive)

Five findings came back on the first pass, four of them real. Fixed on the branch, one commit per
class of defect (`01d74219`, `28c2eae7`, `23a25fc9`, `6033ee83`, `a59d17c5`):

- **The published stage was whichever submitter wrote last.** `submission()` is entered before the
  submission lock, `execute_late` runs `submit` from the relay too, so the *waiting* submitter
  published `submit: the submission lock` over the multi-second stage of the one inside it — the
  exact misreport the lane exists to end. The word is now `{tid, place}` in one atomic (with `since`
  beside it), written only by the thread that took the lock (`preparing`/`prepared`, driven from
  `host::submitting`'s phase 1, so `execute_own` is covered), and read only while `SUBMITTING[3]`
  names that same thread. The per-stage sums are the lock holder's alone.
- **A 10 ms per-call bar could not rule Wine's memory-map lock in or out**, and the line's absence
  proved nothing (it printed only when a call was huge). `timed` now counts every call: total calls
  and microseconds, and apart from the total the calls at or over the bar. The line prints whenever
  any call was made.
- **A lock found held with no thread noted printed "thread 0 … for <process uptime>".** It now says
  `the thread holding it is not noted`, the queue line's words, and `no take noted` for a taker that
  was never stamped. The journal's note is the readers': a count, cleared by the last one out.
- **`SPENT_US` was sized by `ALL` and indexed by a discriminant**, so a place added to the enum and
  left out of `ALL` panicked inside `leave_for` on the submit path. `Place::Count` now sets `STAGES`
  and `ALL` is typed by it (compile-time), and the index goes through `get` (no abort even then).
- **The tests pinned rendering, not wiring.** Added: the publisher driven without a device (a
  waiting submitter publishes nothing, another thread's word is not the submitter's, nothing
  survives the lock), the sums (holder-only, off with the switch, a stage at/under the floor), the
  holder note (first reader in, last out), the counter (`>=` at the bar, every call counted), the
  report schedule (1/3/6/9 s, a threshold at 6 s), and the thread naming (three cases on a real
  description). What stays review-only: the one-line `stacks_each()` environment read and the
  `preparing()`/`prepared()` call sites in `host::submitting`.

Cosmetics taken: the queue's gatherer clears its note after the lock is let go (as `watch.rs`'s
`Held` does), the holder notes are one packed word each (no torn tid/moment pair), the layer may
replace a name it gave itself (a thread that presented first is still `title: submits`), and the
watcher keeps reporting every `3 x LARP_STALL_S` while a stall lasts — so
`LARP_STALL_STACKS=<seconds>` above the second report is now reachable.

## The Wine gate's rounds on the lane's own tests

The gate's first run was 569 passed / 2 failed, both in `submitzones`'s wiring
(`8e49257d`):

- `the_stage_sums_count_the_lock_holder_only` slept *after* entering `PiecesSend`
  and asserted the time was in `PiecesSend`. `leave_for` charges the stage it is
  leaving — exclusive time, which is what a stage's cost is — so the 3 ms landed
  in `Plan` and the test was wrong, not the code. The sleep sits between
  `to(PiecesSend)` and `to(CardBefore)` now, and the array is exact: index 10 at
  3 ms, every other slot 0.
- `with_the_sums_off_the_stage_is_still_published` read `take_spent()` with no
  slate of its own, so it saw the preceding test's leftovers — the 51 µs in
  `PiecesSend` that the gate reported was the panicking test's own unwind
  (`Opened`'s drop charges its last stage after the array was consumed). The
  three wiring tests now take a `Clean` guard that resets `SPENT_US`,
  `PUBLISHED`, the switch's test override, `SUBMITTING[3]` and the thread's stage
  on entry and on the way out, panics included.

Proved order-independent off-target: the module's state machinery and the three
bodies, lifted verbatim, run in six orders — including `sums` twice, and after a
panicker that also leaves 51 µs in `PiecesSend` with the switch forced on. All
pass; the arrays measured are `[0;26]` while only waiting for the lock,
`[0,…,0,≥2000 at 10,…,0]` for the holder, and `[0;26]` with the switch off at
every transition.

The delta verifier's second round (`e96a9e14`, `273c2ac1`): both holder notes
cleared unconditionally, which could erase a note stamped in the window between
letting the lock go and clearing it — a *live* hold then reading "the thread
holding it is not noted". The queue's guard now clears only the word it wrote
(`compare_exchange` of its own word to 0), and `stall::released` reads the word
before lowering the count and clears through `clear_note`, the same
compare-exchange — so a reader counted in between keeps its word.

## For the next run

`LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STALL_STACKS=each` (`LARP_STACKS` may stay unset, and now
works if set), same save and area as the dig; `LARP_WINE_NO_SPARSE=1` as before. What the stall line
should now be able to say: the stage the prepare was in, who holds the graphics queue's `held` (by
thread and name, for how long), the thread holding each of the guards' locks, `title: submits` in
place of `""` for thread 740, stacks at each report, and — by the presence or absence of the
`memory-map calls of 10 ms or more` line — whether Wine's memory-map lock was in play at all.

## Pending

- The tests' execution and their GREEN are the orchestrator's measurement.
- The send/allocation stages are boundaries; inside one of them (`heaps::take`, `CreateHeap`,
  `CreatePlacedResource`, `Map`) stays unmeasured — the dig's follow-up, with `made::at`'s counts on
  the same line.
- `Doing::QueueHeld` at `submit_cut`'s first `holding` (the dig's §6.1 second half) was not taken:
  the brief's item 1 asked for the report line, and a new `Doing` variant needs its slot word, its
  zone and a test of its own.
