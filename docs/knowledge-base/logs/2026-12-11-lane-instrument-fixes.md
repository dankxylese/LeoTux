# Lane instrument-fixes — the four instrument lanes' verifier findings, repaired

Branch `lane/instrument-fixes`, worktree `worktrees/instrument-fixes`, from master
`701ac805`. Brief: `run-dirs/fleet/2026-12-11-verifier-findings.md` — seven substantive
findings (A–G) the five fresh-context verifiers left on the instrument lanes merged the same
day (`84a45db9`, `7b189787`, `9e111735`, `28066e4d`, `84713889`, `5aaf8f83`). Nothing here
changes what the runtime does: only what the instruments print, and one lock's lifetime (A,
which was a hang). No new switch, no allocation on a read path, no clock read added.

Nothing was launched. No Windows test binary was run from this lane (the orchestrator's). No
game data is in any commit or in this record (`python3 -I scripts/check_no_game_data.py`
clean).

## Commits

| commit | what |
|---|---|
| `3c754ed7` | `test(gpu/instruments)`: the tests for A–F alone, no production change (the measured RED) |
| `d5e2f39d` | `test(hle/dstorage)`: G's formatter test alone (the measured RED) |
| `b151fd26` | `fix(gpu/instruments)`: A–F, and two test bodies corrected (below) |
| `7667b5fc` | `fix(hle/dstorage)`: G — the pool's start line |
| `5da2a745` | `docs(knowledge-base)`: this record, and the two sibling records corrected (B, E) |
| `f5b767b9` | `docs(gpu/cardcalls)`: the one-reset window said in `text`'s doc, not left to read as a defect |
| `561cbb95`, `0517f650` | this table and the gate section, corrected in place (docs only) |

## The intentional RED

Measured with the AGENTS.md `xwin` environment and `CARGO_BUILD_JOBS=1 nice -n 19`, from the
worktree root, each on the test commit alone.

**`3c754ed7`** — `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`,
17:05:45 → 17:05:59, **exit 101, 33 errors, no test compiled or run**:

- 9 × `E0425` cannot find function `take_window` (the window is taken as one);
- 9 × `E0061` `text` takes 4 arguments, 3 supplied (`text(frames, frame, &window)`);
- 4 × `E0308` mismatched types (`Figures.limit`/`Store.limit` as `Option<u64>`);
- 2 × `E0433` + 1 × `E0425` + 1 × `E0422` cannot find type/struct `Window`;
- 2 × `E0422` + 1 × `E0425` cannot find type/struct `Level`;
- 1 × `E0603` `set_on_for_test` is private; 1 × `E0433` cannot find `Clean` in `mipstore`;
- 1 × `E0425` cannot find function `lock`; 1 × `E0425` cannot find function `each_report`.

**`d5e2f39d`** — `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests`,
17:06:56 → 17:07:36, **exit 101, 2 errors, no test compiled or run**: `E0432` unresolved
imports `super::start_line` and `super::super::StagingFrom` (`stats.rs:563-564`).

The gpu test commit's first cut measured 34 errors: the extra one was `E0618`, a
`let text = text(…)` shadow inside a new test — the test's own bug, not the RED's shape. It
was fixed in the test commit before the 33 above; both are reported so the number is not read
as a moving target.

**Two test bodies were still wrong when the RED was measured**, and `b151fd26` corrects them.
Both were found by running the module's pure parts on the host, not by anything else:

1. `text_names_the_slow_call_of_a_kind_and_the_bar_it_crossed` asserted
   `!text.contains("list.Reset")`, which the new headline's own words (`list.Reset left out of
   both`) satisfy — the assertion now looks for the absent *row*
   (`list.Reset (inside an open) 1.0 calls`).
2. `a_call_charged_while_a_window_is_taken_lands_whole_in_one_window` drained 2,000 windows
   while its producers charged 20,000 calls, and stopped before the producers did, so its
   conservation assertion counted 12,463 calls, not 20,000. The fix adds one final
   `take_window()` after the producers have joined — the window the next line would print.

Neither changes the RED's kind: the tests did not compile before the production change in
either version.

## The fixes, one per finding

**A — `on_second` held the list's lock across every report (a hang).**
`crates/larp-gpu/src/host.rs:2460` `fn each_report(list: &Mutex<Vec<fn()>>)` binds the clone
to a local before the loop and says why in its doc: a `for` head's temporary lives to the end
of the statement, and the statement is the loop, so the guard would be held over every body.
The per-second loop now calls it (`host.rs:15316`), with a note at the call. The report that
reaches back into the list is `larp-hle`'s: `store_report` → `scheduler()` → the pool's start
→ `larp_gpu::on_second(store_report)`. `ON_REPORT`'s loop already had the local form; it is
unchanged.
*Test:* `host.rs`'s `second_report_tests::no_report_runs_with_its_lists_lock_held` — a report
that `try_lock`s its own list must succeed. `try_lock`, not `lock`, so a held guard fails the
test rather than hanging the suite.

**B — `cardcalls`' headline double counted `list.Reset`.**
`crates/larp-gpu/src/cardcalls.rs:220` `fn in_the_totals(call)` excludes
`Call::Reset`, and `text` (`:236`) sums calls, microseconds, slow calls and slow microseconds
over it, for all four totals. The line says the rule in its own words: `… calls, … ms a frame,
list.Reset left out of both (an open's figures contain it)`. `docs` for the module and for
`text` state it. Every other row is in the totals, so **the rows of a line add up to its
totals plus the reset row it left out**.
*Tests:* `the_totals_leave_out_the_reset_an_open_already_contains` (one 960 ms open with a
958.3 ms reset inside prints `36.0 calls, 960.70 ms`, `1 slow of 36`, and not `2 slow of 2` or
`1918`) and the corrected `text_names_every_call_…` (`37.0 calls, 1.70 ms` where the sum of
all four rows would be 38.0).

**C — the longest call's kind was misattributed.**
`cardcalls.rs:93` `Window { calls, longest: Option<(u64, Call)> }`: the figure and the kind are
one value, set together (`:186`) and taken together, and `None` means no call of the window
was timed — there is no sentinel kind. `text` prints `the longest {ms} ms ({kind})`, or
`the longest none` where the window holds counts but no charge (a boundary).
*Tests:* `a_window_of_calls_under_a_microsecond_keeps_the_kind_it_timed` (three 0 µs closes
read `the longest 0.0 ms (list.Close)`, never `(allocators::open)`);
`a_window_taken_with_no_call_in_it_names_no_longest` (a taken window invents no kind; the
formatter's `None` is `the longest none`).

**D — the window's drain was not atomic.**
`cardcalls.rs:93-106`: the window is one struct behind one mutex; `counted` (`:186`) charges
its four figures and the longest under it, `take_window` (`:202`) takes the whole window with
one `mem::take`. A call lands wholly in one line or wholly in the next, and a window with no
call is `0` on every kind, so the "empty line after the counters were drained" cannot hide a
slow call. The cost is one turn of the lock per timed call with `LARP_CARD_TIMES` on, taken
*after* the clock has been read and the host call has returned (so it is outside the measured
span), and four adds long; with the switch off nothing is touched, as before.
*Tests:* `a_charge_cannot_land_inside_a_take` (a charge waits while a take holds the window;
it lands, whole, in the next) and
`a_call_charged_while_a_window_is_taken_lands_whole_in_one_window` (4 threads × 5,000 charges
against 2,000 takes: no call lost or doubled, and every window's microseconds are exactly its
calls' — the invariant a split breaks).

**E — `0 MiB ceiling` did not mean what the line said.**
`crates/larp-gpu/src/mips.rs:1608` `Store::limit` is `Option<u64>`: `None` until a trim has
computed one (both assignments are `Some(…)`, `:1706`/`:1710`, and both follow the
`kept.is_empty()` early return), a computed zero meaning nothing may be kept.
`trim_to_limit` (`:1725`) reads `unwrap_or(0)`, so the trim's decision is unchanged.
`crates/larp-gpu/src/mipstore.rs:142` prints `no ceiling yet` for `None` and
`of a N MiB ceiling` for `Some(N)` — including a computed `0`, which is printed as a zero.
*Tests:* `store_text_tells_a_computed_zero_ceiling_from_one_never_computed` (both states, and
the never-computed one must not contain `of a 0 MiB ceiling`) and
`a_store_that_has_kept_nothing_has_no_ceiling_yet` (`Store::default().trim()` leaves `None`).
The sibling record's reading rules 2 and 3 were the opposite of the code and are corrected in
`docs/knowledge-base/logs/2026-12-11-lane-mips-store-line.md`.

**F — a three-`u64` tuple could be permuted silently.**
`mipstore.rs:64` `pub(crate) struct Level { kept, bytes, limit }`, and `line` (`:132`) takes
`impl FnOnce() -> Level`; `mips.rs:1850` `store_line` builds it by field name. `bytes` is a
`u64` and `limit` an `Option<u64>`, so the swap the finding describes cannot compile at all.
*Tests:* `the_level_carries_the_stores_three_figures_by_name` (the line reads each field where
it says) and `a_drop_is_counted_only_when_a_texture_was_dropped` in `mips.rs` (an attempt on an
empty store drops nothing and charges `mipstore::take_dropped() == (0, 0)`; the hook sits after
`pop_first()?`/`by_name.remove()?`). `mipstore`'s test-only switch and serial guard became
`pub(crate)` for that test, since the drops are shared state.

**G — the pool's start must say what the arms set.**
`crates/larp-hle/src/modules/dstorage/stats.rs:232` `fn start_line(staging, from, workers,
workers_from_env)`; `crates/larp-hle/src/modules/dstorage.rs:605` `store_report` prints it on
its first call — one line, once a run, in every build, whatever `LARP_STORE_STATS` says — then
the per-second line as before. `Lanes` gains `staging_from` (`dstorage.rs:405`), written where
`staging` is (`:1617` at the pool's construction, `:245` `set_staging_buffer_size`, where the
environment's override is recorded as winning); `StagingFrom` (`:377`) is `Environment`,
`Title` or `Default`. The worker count's provenance is one static (`:592`) written where the
pool spawns its threads. No per-read cost: the fields are the pool's own, read under the lock
`store_report` already takes, once.
*Test:* `stats.rs`'s `the_start_line_names_the_staging_its_source_and_the_workers` — the three
states as three different strings, and the override winning over the title's request.

The three forms, printed by the host harness below:

```
dstorage pool start (once a run): staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB; 16 workers from LARP_DSTORAGE_WORKERS
dstorage pool start (once a run): staging 32.0 MiB from the title's request; 12 workers from this machine's default
dstorage pool start (once a run): staging 32.0 MiB from the console's default (the title set none); 8 workers from this machine's default
```

## What the lines read now

- **`cardcalls`** (`LARP_CARD_TIMES`): `N calls, X ms a frame` are the totals of every row
  except `list.Reset`, which is in the `allocators::open` row containing it. A driver-blocked
  reset reads as one slow open and one slow row; the reset's own row still says what it cost.
  `the longest …` names the kind of the longest call of the window, including a call under
  1 µs (`0.0 ms`) — and `the longest none` means the window held counters but no completed
  charge, never a call of another kind.
- **the mip store line** (`LARP_CARD_TIMES`): three ceiling states — `of a 512 MiB ceiling`
  (computed), `of a 0 MiB ceiling` (computed as zero: nothing may be kept, so every keep is
  dropped as it is kept), and `, no ceiling yet` (the store has kept nothing yet; the trim
  returns before it computes one). `dropped` counts every drop, from the ceiling's loop **and**
  from the heap-budget loop, so drops > 0 does not prove the ceiling path ran, and kept well
  under the ceiling does not exclude dropping.
- **the pool start line** (every build): the staging buffer in force and its source, the
  workers started and theirs. One line a run, at the first per-second tick after the pool
  starts.

## Off the Wine gate: the pure parts and the mutants they kill

`larp-gpu` and `larp-hle` are Windows-target crates, so their tests are the orchestrator's.
The modules' pure parts do not need it: a harness generated **from the sources' own text**
(the bodies cut out, `crate::cardzones::times`/`crate::frame::current` stubbed, `tracing::info!`
replaced by a `println!`), compiled with the host `rustc --edition 2021 --test`, run with
`--test-threads=1`:

- **15 passed, 0 failed**: the 11 `cardcalls` tests and the 4 `mipstore` tests, verbatim.
  With G's start-line test appended: **16 passed**.
- `main` printed the three start lines above and the two cardcalls lines and three store lines
  quoted here and in the two sibling records — the strings are outputs, not claims.
- Mutants, each killed in the harness: B — `in_the_totals` returning `true` fails
  `the_totals_leave_out_…` and `text_names_every_call_…`; C — `None` printed as `0.0 ms
  (allocators::open)` fails `a_window_taken_with_no_call_in_it_names_no_longest`; E — `None`
  printed as `of a 0 MiB ceiling` fails `store_text_tells_a_computed_zero_ceiling_from_one_never_computed`;
  D — a `take_window` of the old shape (each word swapped on its own) fails
  `a_call_charged_while_a_window_is_taken_lands_whole_in_one_window`.
- A's guard, separately (the loop's two shapes on a `Mutex<Vec<fn()>>`, 20 lines): the
  local-clone form lets the report take the list's lock; the temporary-in-the-for-head form
  does not.

The harness is not in the tree (scratch directory). What it proves is the pure code, the
locking, and the strings; it cannot open a `Host`, a `Store` with a `Hosted` texture, or a
dstorage `Scheduler`.

## Gate — exact commands and results

From the worktree root, the AGENTS.md `xwin` environment, `CARGO_BUILD_JOBS=1 nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`, at `561cbb95`:

| command | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` | exit 0, no warnings, `Finished dev profile in 2.43s` |
| the same `--features diagnostics` | exit 0, no warnings, `3.06s` |
| the same `--tests` | exit 0, no warnings, `2.89s` |
| the same `--tests --features diagnostics` | exit 0, no warnings, `3.88s` |
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` | exit 0, no warnings, `3.25s` |
| the same `--features diagnostics` | exit 0, no warnings, `4.13s` |
| the same `--tests` | exit 0, no warnings, `1.18s` |
| the same `--tests --features diagnostics` | exit 0, no warnings, `1.14s` |

The same eight were first run clean at `7667b5fc`, before the target directory had the
artifacts above: 12.57 / 18.56 / 4.49 / 20.97 s and 7.09 / 21.03 / 1.88 / 4.95 s. Between
`7667b5fc` and `561cbb95` the only touch to a crate is `f5b767b9`, a doc comment in
`cardcalls.rs`.

Docs and backstops, from the worktree: `python3 -I scripts/check_no_game_data.py` exit 0; the
nine `tests/test_docs_*.py` and `tests/test_check_no_game_data.py` all pass, these three
records included. No `cargo build`, no release build, no game unit running.

## What I could not verify

- **The ten new tests' GREEN under Wine** — nine in `larp-gpu` (`cargo test -p larp-gpu --lib`:
  5 in `cardcalls`, 1 in `mipstore`, 2 in `mips`, 1 in a new `host.rs` module) and one in
  `larp-hle` (`cargo test -p larp-hle --lib`: `stats`). Ten `#[test]` functions were added over
  the lane's two test commits — `3c754ed7` 9, `d5e2f39d` 1 — measured by counting them. The absolute counts are the orchestrator's to
  read; the mips-store-line record expected 605 in the gpu suite before this lane and the
  other lanes' additions.
- **The `mips.rs` and `host.rs` tests cannot be run from this lane at all**: no host build of
  a Windows-target crate, and no `Store` with a real `Hosted` texture or a `Host` without a
  device. Their bodies are read, not run; A's *shape* was proven on the host with the 20-line
  guard harness above, and the mips tests are two assertions over `Store::default()`.
- **That the start line prints at all**: it is one `tracing::info!` from `store_report`, which
  the s3-release lane's line already goes through, so the path is proven and this line is not.
  It fires on the first per-second tick *after* the pool starts; a title that sets its staging
  size after that tick would be reported as the default — read the line against the run's
  first second, not against the pool's construction.
- **No behaviour was measured**: no fps, no frame time, nothing about the stalls. The one
  change that could be felt is D's mutex, and only with `LARP_CARD_TIMES` on (below).

## For the orchestrator's Wine gate and the next run

1. `cargo test -p larp-gpu --lib` and `cargo test -p larp-hle --lib` under Wine: the two
   counts above, GREEN.
2. A release run with `LARP_CARD_TIMES=1 LARP_STORE_STATS=1` and no other change: the
   `dstorage pool start` line once, with the arm's staging MiB and worker count; the store
   line's ceiling once textures are kept (`of a N MiB ceiling`, not `no ceiling yet` for the
   whole run); the cardcalls line's totals equal to the sum of its rows without `list.Reset`.
3. The hang path (A): a run in which the dstorage pool starts late (its first queue or read
   after the first per-second tick) must not stop printing; before this lane that tick could
   block the present thread on a lock it held itself.
4. The new lock (D) on the timed path: in the same run, `allocators::open` and `list.Close`
   must not acquire a new slow tail that was not there with `LARP_CARD_TIMES` off. The lock is
   taken after the clock read and the call's return, held for four adds, so a stall inside it
   would be a bug, not a cost.

## Risks, said plainly

- **D puts a mutex on the timed path** (only with `LARP_CARD_TIMES` on). It cannot be held
  across a host call and is outside the measured span, and it is one uncontended acquisition
  in the common case; but it is a new lock in the instrumentation, and the arm that turns it
  on is a diagnostic one, so the figure it protects is the figure it slightly touches.
- **E changes a field's type in the trim path** of the mip store. `unwrap_or(0)` keeps the old
  comparison exactly (`limit == 0` → drop all), and the two new tests pin the states, but no
  run has exercised `trim` since.
- The start line is one line a run: a run shorter than a second after the pool's first use
  prints none.
- `cardcalls::text` is `pub(crate)` over a `pub(crate) Window` with private fields; nothing
  outside the module calls it.

## Pending

- The Wine gate above, and the run that reads the three lines together.
- `docs/knowledge-base/TODO.md`'s note that the staging switch's application is "unconfirmed
  in a release log" (the `stutter-staging128` row) is the orchestrator's to update: this lane
  gives the line that answers it, not the confirmation.
