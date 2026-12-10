# Lane i4f-feedcheck — the feed read oracle at INFO in a release build (I4.1)

Branch `lane/i4f-feedcheck`, worktree `worktrees/i4f-feedcheck`, rebased onto master `87733976`. The
original two commits were the tests alone (`4af181d3`) and the production change (`643f065b`); the
verifier's findings are answered in five commits on top (the divisor, the budget, the mask, the
exhaustive window and the line, the cosmetics). No game data, no run, no launch.

## What the dig asked for, and what was done

I4.1 was "release reachability for one seam that already has an oracle". The seam is the fed
graphics heap's check (`heapfeed.rs`): a model of what went up, held against title memory over the
ranges a list's binds read, at the list's submission. It existed (1,000 lines, `Follow` and all),
and **could not print in a recorded run**: every line was `debug!` behind
`#[cfg(feature = "diagnostics")]`, and a release subscriber caps at INFO (`logging.rs:49-61`).

Nothing was written beside it. The same oracle now runs in a release build:

| | before | after |
|---|---|---|
| switch | `LARP_HEAP_CHECK=1`, diagnostics only | `LARP_FEED_CHECK` in both builds (`1`, `1:<n>`, `all`); `LARP_HEAP_CHECK=1` unchanged |
| reach | `debug!`, capped away in release | `info!`, one report's line in every build |
| work per submission | every byte of every ask, plus a whole-heap scan per flip | one ask in `n`, one 4 KiB page of it, capped at 256 asks / 1 MiB **a submission** (sampled); the exhaustive mode is the diagnostics build's |

Decisions, and why:

- **Extend, do not duplicate.** The orchestrator's correction: the check already existed. So
  `Mode::{Off, Sampled(n), Exhaustive}`, one `check_on()`, and the existing `Reads`/`compare`
  grew a sampling branch instead of a second oracle appearing next to them.
- **One span an ask, sampled.** `checked_span` reads the ask's first 4 KiB (`PAGE`) and an
  exhaustive check reads all of it. The rotation is `sampled(i, n, turn)` = `i % n == turn % n`
  with `turn` the submission's number, so each place in a list's asks is checked once in `n`
  submissions — a list that submits 60 times a second has every place checked twice a second at
  `1 in 32`.
- **The budget is a submission's, not a report's.** `Budget::FULL` = 256 reads / 1 MiB, installed
  by `budget_for()` when the submission's number differs from the one the budget was last set for,
  so every list of one submission shares it and the next submission starts whole. At the
  documented workload (3,000 asks, 1 in 32) a submission spends 94 reads and 376 KiB and the cap
  does not bind; a list of 8,192 asks or more (or a small `1:<n>`) is bounded per submission, which
  is where a stutter would come from. A per-**report** cap cannot do this: spent by the first
  submissions of a window it left the rest of the window unsampled — ~0.2 s of each second at the
  documented rate, an effective ~1 in 170 while the line said `1 in 32`.
- **The line says the rate it delivered, not only the one it asked for.** `Tally::sampled()` is
  `checked + by_turn + by_cap`, so `sampled/checked` is the rate over the window; the line prints
  `1 in 32 asked, 1 in 32.0 delivered (N of M sampled spans checked)`. A cap that binds therefore
  reads as the larger number it is, and `by the cap` in the identity says how many spans it took.
- **The sampled line is the report's line.** `feed_line` is called from the five-second block with
  `line_frames` (the frames the report spans), not from the one-second line with `frames`; its
  tally and its divisor are the same window, and the line prints that frame count beside the
  figures. The heap's copy figures keep their one-second line (`heapfeed::line`).
- **`Ask` carries `who` in release** (two bytes, not zero). Without it a release check cannot tell
  a table SRV from a UAV: `Kind` asks read what the card writes, and judging them against the model
  would flood WARNs with false differences. The declared size stays a diagnostics field; the width
  cap (`WIDEST` = 1 MiB) stands in for it, so a release check never cuts an ask by a declaration it
  does not have. `size_of::<Ask>() <= 2` is now a `const` assertion in a release build and a test
  (`an_ask_is_at_most_two_bytes_in_a_release_build`).
- **The model is `Vec<u8>` + a page bitset**, exactly the bytes the check already kept, so the
  sample costs no second mechanism. It is allocated only when a switch asks for it.
- **The accounting moved into a `Tally` under the feed's lock**, so the printed identity is one
  instant's (`figures()` takes it under the lock) and `judged`/`checks` own every increment. A
  function that counts into a struct the line then prints is what makes a test able to pin it.
  Consequence, stated because it changes a diagnostics number: a span is counted **at the
  submission**, once per distinct range in its list — so a list that records and is reset without
  submitting counts nothing, and a range a list binds twenty times counts once. `seen` counts
  **spans**, not asks: an ask the card's own ranges cut is several.

## The finding this lane fixed (the dig's §3a)

`take()` filled zeros for a read that failed and the check wrote them **into the model**
(`heapfeed.rs:321-332` vs `:393-401`), so a faulted page was zeros in the model and zeros in the
upload: the submission check reported "0 bytes differ" while the card held zeros, and only a bare
`FAULTED` count survived. Now `take` returns whether the bytes are title memory's, `Model::mark`
records the pages of a range that were not, and `Model::expect` returns **nothing** for a page that
holds such bytes. An ask that touches one is counted `unchecked` (`no expectation`), never as a
difference and never as the same. `0 differing` over a run now means every checked byte was
readable and the same.

## The verifier's findings, answered

1. **The divisor.** `feed_line` is now called with `line_frames` from the five-second report, and
   divides the report's tally by the report's frame count; the line prints the count. A test builds
   a five-second tally (56,255 reads over 300 frames) and holds the printed figure to
   `56,255/300 = 187.5`, not `56,255/60 = 937.6`.
2. **The cap and the cadence.** The budget is per submission, so it does not cancel the rotation
   over a window (test: 600 submissions at the documented workload, `by_cap == 0` on every one,
   delivered rate 32.0); and the line prints the rate it delivered beside the one it asked for, so
   a cap that does bind is said.
3. **The impossible example.** Corrected below: with a per-submission budget, 28,128 reads over
   300 frames is 9 full rotations of a 3,000-ask list, 94 reads and 376 KiB a submission — inside
   the cap, where the old `28,800 checked` against a 4,096/8 MiB report cap could not happen.
   `the_printed_figures_obey_the_per_submission_cap` pins it: one list of 4,096 asks at `1:1`
   reads exactly 256 asks / 1 MiB and counts the other 3,840 by the cap.
4. **`check()` and the unread mask.** The flip check now consults `Model::unread`: bytes in a page
   a failed take filled are counted unread (`unread_cover`) and left out of `differing_places`, so
   the case the fix exists for (zeros in the model, zeros in title memory, a page the mask holds
   unread) is a count, not a silent `0 differing`.
   `an_unread_model_page_is_counted_unread_and_never_differing` pins it.
5. **The exhaustive first window.** `budget_for` installs `UNLIMITED` on the first exhaustive
   submission, before any report (and `figures()` no longer installs anything), so
   `LARP_HEAP_CHECK=1` does not silently skip the first window's asks. The report's buckets also
   sum to `seen` again: `no_expectation`, `outside` and `own_all` are printed, and
   `an_exhaustive_check_is_unlimited_from_its_first_window_and_its_buckets_sum` asserts both.
6. **The cosmetics, all taken.** `control` counts an announcement once however many spans it took
   (`Feed::queue` returns whether it kept a span out); a control that fires nowhere WARNs once;
   the line carries the control field even when the class is unknown (armed vs refused vs no
   control); the identity says `spans`; `own` and `model pages unread` are printed; the identity
   WARNs when it does not reconcile (the `debug_assert` is compiled out in release); the WARN's
   submission number is the local the rotation used; `size_of::<Ask>() <= 2` is a `const` assert
   and a test.

## Tests

Nine tests came with the first commit (`4af181d3`, tests alone), all still green:

1. `model_records_a_failed_take_as_unread_and_never_as_equal`
2. `judged_reports_equal_bytes_as_same_and_a_differing_byte_at_either_end`
3. `judged_counts_a_page_with_no_expectation_as_unchecked_never_as_differing`
4. `checks_samples_one_ask_in_n_rotating_so_every_place_is_checked_within_n_submissions`
5. `checks_counts_the_budget_and_stops_at_the_cap`
6. `the_drop_control_takes_one_named_class_out_of_the_expectation`
7. `the_counters_reconcile_seen_equals_checked_plus_unchecked_plus_not_checked`
8. `differing_keeps_the_first_runs_and_counts_the_rest`
9. `a_differing_byte_outside_the_checked_window_is_not_checked`

The verifier's findings added six:

10. `a_report_spans_its_own_frames_not_the_last_second_s` — kills a divisor of the last second's
    frames (the printed 187.5 becomes 937.6).
11. `the_budget_is_whole_for_every_submission_of_a_report_window` — kills a budget that is not
    reset per submission (the old per-report cap: `by_cap` non-zero by the third submission).
12. `the_printed_figures_obey_the_per_submission_cap` — kills a spend that ignores the cap
    (`checked` would pass 256 / 1 MiB) and pins the delivered-rate figure.
13. `an_unread_model_page_is_counted_unread_and_never_differing` — kills an `unread_page` that
    ignores the mask (the cover returns zero and the page reads as an expectation).
14. `an_exhaustive_check_is_unlimited_from_its_first_window_and_its_buckets_sum` — kills a
    `budget_for` that leaves an exhaustive check on `FULL`, and a report missing a bucket.
15. `an_ask_is_at_most_two_bytes_in_a_release_build` — kills a release `Ask` wider than two bytes.

**RED**: `cargo check -p larp-gpu --tests --target x86_64-pc-windows-msvc` on the first commit
fails to build the test target — 151 error lines, all `cannot find ... in this scope` / `no method
named recorded`, naming the items the branch does not have (`PAGE`, `Model`, `mark`, `Diff`,
`differing`, `sampled` via `checks`, `Budget`, `Tally`, `Leave`, `Judged`, `checks`, `judged`,
`checked_span`, `Event::ALL/named/recorded`). No test runs.

**GREEN, as far as this lane can measure it**: the Windows test binary is the orchestrator's. The
pure items and all fifteen test bodies were extracted verbatim into a host program and run on the
Linux host: **15 passed, 0 failed**. Each new test was then run against its named mutation in that
program and read red (the divisor, the missing per-submission reset, the mask, the exhaustive
budget, the `Ask` width; the byte-cap spend is killed by tests 5 and 7). That is evidence about
the logic, not a substitute for the orchestrator's run.

## Gates

| gate | result |
|---|---|
| `cargo check -p larp-gpu --tests` (release) | clean |
| `cargo check -p larp-gpu --features diagnostics --tests` | clean |
| `cargo check -p larp-gpu` (release) | clean |
| `cargo check -p larp-gpu --features diagnostics` | clean |
| `cargo check -p larp` (release), per AGENTS.md's build-check | clean |
| `cargo check -p larp --features diagnostics` | clean |
| `tests/test_docs_*.py`, `tests/test_check_no_game_data.py`, `check_no_game_data.py` | all OK |

The pre-existing `test_docs_cli_flags` failure at `032f0e15` is gone after the rebase onto
`87733976` (`--tests` joins the foreign flags), which is what the lane predicted.

## The line, exactly

Two `info!` lines from one report (a third only when some spans went unchecked), produced by the
real format string with a five-second report of 300 frames, 300 submissions (one a frame), 3,000
asks a submission and 1 in 32:

```
fed graphics heap reads checked per frame (frame 4123, 300 frames): 93.8 reads (0.38 MB) at 1 in 32 asked, 1 in 32.0 delivered (28128 of 900000 sampled spans checked); 0.0 differing (0 bytes), expected 0
  since the last line: seen 900000 spans = checked 28128 + unchecked 0 + not checked for the budget 871872 (by the sample's turn 871872, by the cap 0); 0 asks cut for the card's own memory; 0 model pages unread; by reader: none
```

28,128 is 9 rotations of 3,000 asks plus 12 turns (300 submissions = 9×32 + 12), 94 reads and
376 KiB a submission — under 256 reads / 1 MiB **each**, so `by the cap 0` is possible; the old
figure (28,800 checked against 4,096 reads / 8 MiB a report) was not.

With the control armed, line 2 also carries
`; the control (LARP_FEED_DROP=flip) kept <n> announcements out of the expectation, expected more than 0`
(and `; the control (LARP_FEED_DROP=<word>) is not armed: no such announcement class` when the
word names none — so "no control" and "control refused" are not the same silence), and a
difference adds the dig's WARN, one per differing range, at most 8 per heap part between two lines
and 1,024 a run:

```
the fed graphics heap at a list's submission (frame N, submission M to the graphics queue, 0 flips after its binds were recorded): the 4096 bytes at 0x… in the material constants that a table SRV reads differ from what went up in 12 bytes, in 2 runs (bytes under 16 apart are one run), the first +0x4 (4 bytes), +0x20 (8 bytes); at +0x4: went up 00…, there now 3f…; the ask was 10000 bytes at 0x…; not followed (the check is sampled)
```

`M` is the same submission number the rotation used (`Sent::number`, taken once in `compare`).
`by reader` names the bind's kind, the heap's part, the queue, whether the list was a released
part and whether it was submitted after a flip since its binds were recorded. A release build does
not name the program (that costs a hash parse at every stage bind); a diagnostics one does.

## The run that would read it

Release build, the N3 reference spot, 60 s in world:

1. `LARP_FEED_CHECK=1`, nothing else changed. The startup line
   `the fed graphics heap's check (LARP_FEED_CHECK=1): one ask in 32, …` must be there, and the
   heap's own `the title's graphics heap …: one buffer in the card's memory` line too (an unfed
   heap never reaches the check).
2. Live means, per report: `reads` > 0 and `checked` > 0 in the identity, and
   `not checked … by the sample's turn` non-zero (the rotation is doing the skipping). A `0` for
   `seen` is the instrument not running (no fed binds, or the heap was not fed).
3. Verdict: `0.0 differing (0 bytes), expected 0` on every line, `unchecked 0`, over ≥ 12 lines
   (one a five-second report, 60 s in world). Any `unchecked` reason with a non-zero count is read
   as a caveat on the verdict, which is why the line prints them; `model pages unread` must be 0
   too, since a page a failed take filled is no expectation.
4. **Negative control, mandatory**: the same run with `LARP_FEED_DROP=flip` (or `write-back`,
   `material`) must read `differing` > 0 within a few lines and name the class in the startup line
   plus `kept <n> announcements` in the identity; a `kept 0` line now also WARNs. Without that, a
   `0` proves nothing — the old fault book's failure mode.

## Open questions for the orchestrator

- **Model memory**: 174 MiB (`0xae00000`) is the heap in every recorded run on disk. It is
  allocated only when a switch is on, and the sampled check needs it (the expectation is the bytes
  that went up). A page-store variant would cost ~16 MiB and lose the exhaustive mode's exactness;
  not done, because it would be a second mechanism beside the one the dig says to extend. If 174 MiB
  in a release run is judged too much for the N3 spot, that is the design decision to make, not a
  bug to fix here.
- **The cap's size**: 256 reads / 1 MiB a submission is set so the documented workload (94 reads,
  376 KiB) never binds and an 8,192-ask list at 1 in 32 still fits. A heavier workload (more
  lists, or `1:<n>` with a small `n`) binds by design; the line then says so. If the cost of the
  unbounded aggregate (a submission every frame at 120 a second is ~45 MB/s of 4 KiB reads at the
  documented rate) is judged too much for the N3 spot, the rate, not the window, is the knob.
- **`LARP_HEAP_CHECK` is still undocumented** in `docs/environment-variables.md` (it was before this
  lane too); the `LARP_FEED_CHECK` row now names it in passing. The doc owner should decide whether
  it gets a row of its own.
- **Which class to drop**: the control proves a class was dropped, not that the sample would have
  hit it. `flip` and `write-back` are the safe names (their ranges are read by lists every frame);
  a rare class (`layer`) can leave the line at 0, now with a WARN, and wastes a run.
- Integration order from the dig stands: i1 (the read primitive) froze `copy_known`/`read_title`
  before this lane; `host.rs` merges are the collision to sequence (this lane touches five hunks).
