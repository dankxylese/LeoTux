# Lane i4f-feedcheck — the feed read oracle at INFO in a release build (I4.1)

Branch `lane/i4f-feedcheck`, worktree `worktrees/i4f-feedcheck`, base `032f0e15`. Two commits: the
tests alone (4af181d3), then the production change (643f065b). No game data, no run, no launch.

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
| work per submission | every byte of every ask, plus a whole-heap scan per flip | one ask in `n`, one 4 KiB page of it, capped at 4,096 asks / 8 MiB a report (sampled); the exhaustive mode is the diagnostics build's |

Decisions, and why:

- **Extend, do not duplicate.** The orchestrator's correction: the check already existed. So
  `Mode::{Off, Sampled(n), Exhaustive}`, one `check_on()`, and the existing `Reads`/`compare`
  grew a sampling branch instead of a second oracle appearing next to them.
- **One span an ask, sampled.** `checked_span` reads the ask's first 4 KiB (`PAGE`) and an
  exhaustive check reads all of it. The rotation is `sampled(i, n, turn)` = `i % n == turn % n`
  with `turn` the submission's number, so each place in a list's asks is checked once in `n`
  submissions — a list that submits 60 times a second has every place checked twice a second at
  `1 in 32`.
- **`Ask` carries `who` in release** (two bytes, not zero). Without it a release check cannot tell
  a table SRV from a UAV: `Kind` asks read what the card writes, and judging them against the model
  would flood WARNs with false differences. The declared size stays a diagnostics field; the width
  cap (`WIDEST` = 1 MiB) stands in for it, so a release check never cuts an ask by a declaration it
  does not have. `size_of::<Ask>() <= 2` still holds (I4.3's planned test).
- **The model is `Vec<u8>` + a page bitset**, exactly the bytes the check already kept, so the
  sample costs no second mechanism. It is allocated only when a switch asks for it.
- **The accounting moved into a `Tally` under the feed's lock**, so the printed identity is one
  instant's (`figures()` takes it under the lock) and `judged`/`checks` own every increment. A
  function that counts into a struct the line then prints is what makes a test able to pin it.
  Consequence, stated because it changes a diagnostics number: an ask is counted **at the
  submission**, once per distinct range in its list — so a list that records and is reset without
  submitting counts nothing, and a range a list binds twenty times counts once. That is what the
  identity means (`seen` = the reads the check took), and it is the price of the identity holding.

## The finding this lane fixed (the dig's §3a)

`take()` filled zeros for a read that failed and the check wrote them **into the model**
(`heapfeed.rs:321-332` vs `:393-401`), so a faulted page was zeros in the model and zeros in the
upload: the submission check reported "0 bytes differ" while the card held zeros, and only a bare
`FAULTED` count survived. Now `take` returns whether the bytes are title memory's, `Model::mark`
records the pages of a range that were not, and `Model::expect` returns **nothing** for a page that
holds such bytes. An ask that touches one is counted `unchecked` (`no expectation`), never as a
difference and never as the same. `0 differing` over a run now means every checked byte was
readable and the same.

## Tests (first commit, `4af181d3`, tests alone)

Nine pure tests, no device, in `heapfeed::tests`:

1. `model_records_a_failed_take_as_unread_and_never_as_equal`
2. `judged_reports_equal_bytes_as_same_and_a_differing_byte_at_either_end`
3. `judged_counts_a_page_with_no_expectation_as_unchecked_never_as_differing`
4. `checks_samples_one_ask_in_n_rotating_so_every_place_is_checked_within_n_submissions`
5. `checks_counts_the_budget_and_stops_at_the_cap`
6. `the_drop_control_takes_one_named_class_out_of_the_expectation`
7. `the_counters_reconcile_seen_equals_checked_plus_unchecked_plus_not_checked`
8. `differing_keeps_the_first_runs_and_counts_the_rest`
9. `a_differing_byte_outside_the_checked_window_is_not_checked`

**Predicted and measured RED**: `cargo check -p larp-gpu --tests --target x86_64-pc-windows-msvc`
fails to build the test target — 151 error lines, all `cannot find ... in this scope` / `no method
named recorded`, naming the items the branch does not have (`PAGE`, `Model`, `mark`, `Diff`,
`differing`, `sampled` via `checks`, `Budget`, `Tally`, `Leave`, `Judged`, `checks`, `judged`,
`checked_span`, `Event::ALL/named/recorded`). No test runs.

**GREEN, as far as this lane can measure it**: the nine tests cannot be run here (a Windows test
binary under Wine is the orchestrator's, never an agent's). The pure items and the nine test bodies
were extracted verbatim into a host program and run on the Linux host: **9 passed, 0 failed**. That
is evidence about the logic, not a substitute for the orchestrator's run.

## Gates

| gate | result |
|---|---|
| `cargo check -p larp-gpu` (release) | clean, no warnings |
| `cargo check -p larp-gpu --features diagnostics` | clean, no warnings |
| `cargo check -p larp-gpu --tests` (both feature sets) | clean |
| `cargo check -p larp` (release), per AGENTS.md's build-check | clean |
| `cargo check -p larp --features diagnostics` | clean |
| `tests/test_docs_*.py`, `tests/test_check_no_game_data.py`, `check_no_game_data.py` | all OK but one, named below |

Named pre-existing failure, not mine: `tests/test_docs_cli_flags.py::test_docs_name_existing_flags`
fails **at this lane's base** `032f0e15` on `docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92`
(`--tests` in prose, no source file naming it). Master has moved to `87733976`
("`--tests` joins the foreign flags …") which fixes exactly that; the lane did not take it, since a
lane commits on its own base. Integration should expect it green after the rebase.

## The line, exactly

Two `info!` lines from one report (a third only when some asks went unchecked), produced by the
real format string with 300 frames and a plausible 28,800 reads a report:

```
fed graphics heap reads checked per frame (frame 4123): 96.0 reads (0.39 MB), 1 in 32; 0.0 differing (0 bytes), expected 0
  since the last line: seen 921600 = checked 28800 + unchecked 0 + not checked for the budget 892800 (by the sample's turn 892800, by the cap 0); by reader: none
```

With the control armed, line 2 also carries
`; the control (LARP_FEED_DROP=flip) kept <n> announcements out of the expectation, expected more than 0`,
and a difference adds the dig's WARN, one per differing range, at most 8 per heap part between two
lines and 1,024 a run:

```
the fed graphics heap at a list's submission (frame N, submission M to the graphics queue, 0 flips after its binds were recorded): the 4096 bytes at 0x… in the material constants that a table SRV reads differ from what went up in 12 bytes, in 2 runs (bytes under 16 apart are one run), the first +0x4 (4 bytes), +0x20 (8 bytes); at +0x4: went up 00…, there now 3f…; the ask was 10000 bytes at 0x…; not followed (the check is sampled)
```

`by reader` names the bind's kind, the heap's part, the queue, whether the list was a released part
and whether it was submitted after a flip since its binds were recorded. A release build does not
name the program (that costs a hash parse at every stage bind); a diagnostics one does.

## The run that would read it

Release build, the N3 reference spot, 60 s in world:

1. `LARP_FEED_CHECK=1`, nothing else changed. The startup line
   `the fed graphics heap's check (LARP_FEED_CHECK=1): one ask in 32, …` must be there, and the
   heap's own `the title's graphics heap …: one buffer in the card's memory` line too (an unfed heap
   never reaches the check).
2. Live means, per report: `reads` > 0 and `checked` > 0 in the identity, and
   `not checked … by the sample's turn` non-zero (the rotation is doing the skipping). A `0` for
   `seen` is the instrument not running (no fed binds, or the heap was not fed).
3. Verdict: `0.0 differing (0 bytes), expected 0` on every line, `unchecked 0`, over ≥ 12 lines.
   Any `unchecked` reason with a non-zero count is read as a caveat on the verdict, which is why the
   line prints them.
4. **Negative control, mandatory**: the same run with `LARP_FEED_DROP=flip` (or `write-back`,
   `material`) must read `differing` > 0 within a few lines and name the class in the startup line
   plus `kept <n> announcements` in the identity. Without that, a `0` proves nothing — the old fault
   book's failure mode.

## Open questions for the orchestrator

- **Model memory**: 174 MiB (`0xae00000`) is the heap in every recorded run on disk. It is
  allocated only when a switch is on, and the sampled check needs it (the expectation is the bytes
  that went up). A page-store variant would cost ~16 MiB and lose the exhaustive mode's exactness;
  not done, because it would be a second mechanism beside the one the dig says to extend. If 174 MiB
  in a release run is judged too much for the N3 spot, that is the design decision to make, not a
  bug to fix here.
- **`LARP_HEAP_CHECK` is still undocumented** in `docs/environment-variables.md` (it was before this
  lane too); the `LARP_FEED_CHECK` row now names it in passing. The doc owner should decide whether
  it gets a row of its own.
- **Which class to drop**: the control proves a class was dropped, not that the sample would have
  hit it. `flip` and `write-back` are the safe names (their ranges are read by lists every frame);
  a rare class (`layer`) can leave the line at 0 and waste a run.
- Integration order from the dig stands: i1 (the read primitive) froze `copy_known`/`read_title`
  before this lane; `host.rs` merges are the collision to sequence (this lane touches four hunks).
