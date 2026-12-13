# Lane s16-hold-guard — a hold that makes nothing gives up after three minutes, and says what waits

Branch `lane/s16-hold-guard`, worktree `worktrees/s16-hold-guard`, cut from master `b806bc5e`.
Brief: `wait_until_all_made` (`crates/larp-gpu/src/pipeline/make.rs`) is
`while WAITING > 0 { sleep 50 ms }` — no limit — on the path to the first in-world frame. Bound
it: after 180 s with nothing made, stop waiting, say one line that names what is still waiting,
and let the frame proceed (a draw of a pipeline not made is left out by the wait budget's own
`ready` path). Adapted from larp-amd `3b762b7` (amd-4.7.3), whose other half — a worker that
waits *before* it takes a pipeline, instead of with one in hand — has no target here: this tree
has no `wait_for_commit`, no `COMMIT_ENOUGH`, and its worker loop takes and makes with nothing
in between.

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was
active, and no game data was read or written. `docs/knowledge-base/TODO.md`, the work register
and the tracker are untouched; nothing merged, pushed or rewritten.

## 1. The change

**The decision is a pure function.** `StuckWatch` holds what was made when one was last made, when
that was, whether anything was waiting at the last look, and whether this hold has been given up
on. `StuckWatch::look(made, waiting, now) -> Option<StuckHold>` is the whole of it: `Some` on the
one look that finds nothing made for `HOLD_STUCK` with some still waiting, `None` before it and
after it. A making, a queue that runs empty, or a queue that fills again after being empty begins
the hold anew — so the bound is 180 s **of waiting**, not 180 s since some older making.

**The bound.** `const HOLD_STUCK: Duration = Duration::from_secs(180)` — the only place the
number lives, pinned by a test. Three minutes is far past the gap between two compiles of a batch
(seconds, at the third of a minute the whole set takes) and short of a run given up on by hand.

**The loop.** `wait_until_all_made` keeps its 50 ms sleep and reads `WAITING` and `FINISHED` each
tick — the same counters `progress` prints — and breaks on the look that gives up. `AT_PHASES` is
cleared and `PHASES_DONE` set exactly as after a hold that ended, so the world-load window closes
as it would; the only difference on that path is one line, and one different phrasing of the
"render phases are built" line.

**The lanes.** `Queue` gained `filled: [Option<Instant>; 3]` — when each lane was last empty,
marked in `push` and `pop` (a clock read only on an empty→filled edge; `pop` is now `take` plus
that note, so no other behaviour moves). `Queue::lanes(now)` is the one-look snapshot the line
prints: per lane the count, the key at the front, and how long the lane has been filled — so its
front has waited *at most* that long. `Lanes` order is `requested` (a draw asks for it now),
`compute_queued`, `queued`.

**What is not touched.** `holding_input` and the menu's own hold (`HOLD_EMPTY`, in `progress`)
are unchanged — see §5. No new switch, no environment variable, no change to the workers, the
take, or the wait budget.

## 2. Tests, and the measured RED

### 2a. The compile-level RED, both test commits alone

`5cacf90a` — three tests over the decision, no implementation, same gate as below:

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0425]: cannot find value `HOLD_STUCK` in this scope               (×14)
error[E0422]: cannot find struct, variant or union type `StuckHold`      (×4)
error[E0433]: cannot find type `StuckWatch` in this scope                (×3)
error: could not compile `larp-gpu` (lib test) due to 21 previous errors
exit 101                       (the worktree's first check: 856 s, cold, dependencies included)
```

`248f15ea` — the lane test alone, on top:

```
error[E0599]: no method named `lanes` found for struct `make::Queue`     (×3)
error: could not compile `larp-gpu` (lib test) due to 24 previous errors
exit 101
```

Both measured, not predicted; every unresolved name is one `b1c0dc98` adds.

### 2b. The host run of the same text: one false positive found, and five mutations

A compile error says a name is missing, not that the bound is right. As in s8's §2b, the text of
`StuckWatch`, `Queue` and the four tests was extracted from the committed file by script, with
`Pending` a stand-in data holder (fields only: shaders, key, `queue_state`, `maker`) and nothing
else replaced, and compiled and run on the host (`rustc --edition 2021 -O`).

**The first run failed, and the code was wrong.** The first version reset the watch only when
`saw no making` or `nothing waiting`; a queue that empties at T and fills again at T+179 s then
gave up **one second** into the fresh batch (`waited 181 s`, expected 180 s). `StuckWatch` now
re-arms on the look that first sees something waiting (`waiting: bool`), so what the constant
bounds is continuous waiting. That is the false positive this lane exists to avoid — a batch
queued minutes after the last making would have been abandoned at its first look.

After the fix, and the lane test strengthened (below), on the host:

```
test a_hold_that_makes_nothing_gives_up_after_three_minutes ... ok
test the_given_up_hold_says_what_is_still_waiting_and_for_how_long ... ok
test a_given_up_hold_is_said_once_and_a_making_begins_another ... ok
test a_lane_says_how_many_it_holds_and_how_long_it_has_been_filled ... ok
0 failed
```

| mutation of the committed text | result |
|---|---|
| `HOLD_STUCK` only, 180 s → 120 s | `a_hold_that_makes_nothing_gives_up_after_three_minutes` and `the_given_up_hold_says_what_is_still_waiting_and_for_how_long` fail by name (`left: 120s, right: 180s`) |
| the `said` check removed — said at every look | `the_given_up_hold_says_what_is_still_waiting_and_for_how_long` and `a_given_up_hold_is_said_once_and_a_making_begins_another` fail |
| the re-arm removed (`\|\| !self.waiting`) | `a_given_up_hold_is_said_once_and_a_making_begins_another` fails: `waited 181s` where 180 s is pinned — the bug §2b opened with |
| `note_filled` inverted — time kept while empty, forgotten while filled | the lane test fails: `lane 0 was filled` |
| `lanes` names `back()` instead of `front()` | the lane test fails: `Some("vertexv2")` where `Some("vertexv")` |

**The lane test was strengthened in `b1c0dc98`.** As committed in `248f15ea` it pushed one
pipeline per lane, so `front` and `back` were the same entry and the last mutation above passed.
It now pushes two into `queued` and asserts the first one is named (and that both lanes that
drain forget their time while the one that keeps something keeps it). The mutation is its RED:
it passed the weak test and fails the strengthened one.

The tests (three in `make.rs`'s `ask_tests`, one in `mod tests`):

| test | what it pins |
|---|---|
| `a_hold_that_makes_nothing_gives_up_after_three_minutes` | `HOLD_STUCK` is 180 s; 179.999 s is not yet; the look at 180 s gives up and says the count it saw and the time nothing was made |
| `the_given_up_hold_says_what_is_still_waiting_and_for_how_long` | twelve-second ticks with the title still queuing: the report carries the count at the giving up (40,015, not the hold's 40,000) and 180 s |
| `a_given_up_hold_is_said_once_and_a_making_begins_another` | once per hold however long it is looked at; a making begins another 180 s from that making; an empty queue, and a queue that fills again, begin another — 179 s of waiting does not fire |
| `a_lane_says_how_many_it_holds_and_how_long_it_has_been_filled` | per-lane counts, the front's key (first queued, not last), the age each lane has been filled, and that a drained lane forgets its time |

## 3. The line

One `INFO` (`larp_core::logging` caps a release build at INFO with default filter `info`, so an
`info!` reads there and a `debug!` would not). The message, verbatim:

```
pipelines: none was made for three minutes with some still waiting, so the title's render phases go on without them (a draw of one not made is left out until it is made)
```

Fields, printed by `tracing` after the message in this order: `waiting` (pipelines still queued
or being made), `waited_s` (seconds since the last making — the number `HOLD_STUCK` bounds),
`workers`, `workers_making`, `title_threads_making`, and `lanes`, a `Lanes` value:

```
lanes=Lanes { waiting: [120, 900, 38995], filled_for: [Some(181.66s), Some(178.02s), Some(181.66s)], front: [Some("3f9c…"), Some("8a02…"), Some("c41d…")] }
```

(numbers are an example of the shape, not a measurement; keys are the 32-hex
`Pending::key`, shortened here). The order is `requested`, `compute_queued`, `queued`, and
`filled_for` is `None` for an empty lane.

It is said **once per hold** — the look that fires sets `said`, and the wait returns, so a run
says it at most once for the render-phase wait, and only for a hold that made nothing for three
minutes. It is followed by the phase line, whose text changes only in that case:

```
pipelines: the title's render phases are built with pipelines still waiting, it went on without them   [queued_at_its_start=… still_waiting=… ms=…]
```

In a run that is not stuck, that line is byte-identical to the one before this lane:
`pipelines: the title's render phases are built, it was held until every queued pipeline was made`.

## 4. Gates — what ran, and what did not

From the worktree root, one job at a time (`CARGO_BUILD_JOBS=1 nice -n 19`), under the brief's
xwin environment, every run `--locked -p larp-gpu --target x86_64-pc-windows-msvc`:

| at | arm | result |
|---|---|---|
| `5cacf90a` | `--tests` | **RED**, 21 errors, exit 101, 856 s (cold: the worktree's first check) |
| `248f15ea` | `--tests` | **RED**, 24 errors, exit 101 |
| `b1c0dc98` (before the style pass) | `--tests` | **GREEN**, exit 0, 0 warnings, 16.89 s |
| `b1c0dc98` (before the style pass) | (no `--tests`) | **GREEN**, exit 0, 0 warnings, 13 s |
| `b1c0dc98` (before the style pass) | `--features diagnostics --tests` | **GREEN**, exit 0, 0 warnings, 29 s |
| `b1c0dc98` (before the style pass) | `--release --tests` | **GREEN**, exit 0, 0 warnings, 42 s |
| `b1c0dc98` (final) | `--tests` | **GREEN**, exit 0, **0 warnings**, 6 s |
| `b1c0dc98` (final) | (no `--tests`) | **GREEN**, exit 0, 0 warnings, 3 s |
| `b1c0dc98` (final) | `--features diagnostics --tests` | **GREEN**, exit 0, 0 warnings, 8 s |
| `b1c0dc98` (final) | `--release --tests` | **GREEN**, exit 0, 0 warnings, 19 s |
| `b1c0dc98` | the four tests, host harness of the same text (§2b) | **4 passed, 0 failed**, exit 0 |
| `b1c0dc98` | `rustfmt --edition 2024 --check` on the file | the tree's pre-existing diffs remain (93 hunks, none of them this lane's after the style pass); every line this lane added is rustfmt-clean |
| `b1c0dc98` | `python3 -I scripts/check_no_game_data.py` | exit 0 |
| the Wine test gate (`larp-gpu` unit tests) | **not run** — the orchestrator's |
| a run | **not run** — no launch, no game |

The lib arm (`no --tests`) is reported because it is the arm that catches a decision nothing
calls: `say_stuck`, `stuck_lanes`, `Queue::lanes`, `Lanes` and `StuckWatch` all have callers at
this commit, and the arm has no `dead_code` warning.

## 5. Which hold this bounds — and which it does not

`wait_until_all_made` runs on the title's thread at the end of the routine that builds its render
phases. It is the **second** of the two holds for pipelines. The **first** is the menu's
(`holding_input`, ended by `progress` when the queue has been empty for `HOLD_EMPTY` = 3 s). This
lane does not touch that one, because the brief scoped the frame path:

* a worker wedged before the menu's hold ends leaves `WAITING > 0` for good, the title at its
  menu, and `wait_until_all_made` is never reached — so the 180 s bound **does not fire there**,
  and that stall is as silent after this lane as before it;
* a stall in the render-phase wait — the case a run past the menu shows — is bounded and named.

That asymmetry is the honest limit of this lane; a bound for the menu hold is the same shape (the
watch and the line are already there) and is not in this commit.

Two consequences a stuck run will show, both intended: the progress bar at the top stays (the
`progress` thread hides it only when `WAITING` reaches 0, and the pipelines the title went on
without are still queued), and the frame line's dropped-draw figures grow — `N with its pipeline
still being made` is exactly the draws `ready` left out.

## 6. What could not be verified

* **The four tests, in the crate.** Compiled by the gate, run only on the host harness of §2b. No
  Windows test binary ran here; the orchestrator's Wine gate is the first thing that executes them
  in the crate.
* **The line as `tracing` renders it.** No run, so no emitted line: the field order and the
  `Lanes` `Debug` shape are read from the code and the subscriber's conventions, not observed.
* **That a stuck run recovers into the world.** The path is reasoned from the code
  (`PHASES_DONE` set, `ready`'s budget path leaving draws out, the frame line counting them) and
  not measured; a real wedged driver compile may block somewhere this lane cannot see.
* **That giving up does not block on `QUEUE`.** `say_stuck` takes the queue's lock for its
  snapshot. A worker holds it only briefly (`pop`, `push`, and `release_if_unasked` after a
  make), never across `HostPipeline::new`, so a compile that never returns cannot hold it — read
  from the code, not measured under a real hang.
* **Whether 180 s is the right bound.** A judgement: the gap between two compiles of a batch is
  seconds, and a slow first start is minutes. Nothing here measured a run that needed longer.
* **The menu hold (§5).** Unbounded, as before.
* **A cold check.** Only the first check of the lane was cold (856 s, dependencies included);
  every later arm was incremental, and their seconds say nothing about a cold tree.
* **Real worker counts and lane shapes.** The host tests build one queue on one thread; 12 workers
  and 60,000 pipelines are what a run's line is for.

## 7. What a run must read

**In a good run the line never appears.** That absence is the proof there was no stall: the phase
line reads `pipelines: the title's render phases are built, it was held until every queued
pipeline was made` with `queued_at_its_start` and `ms`, exactly as before this lane. A run that
reaches its world without either new line was held no longer than it was making pipelines.

**In a repro**, the line to look for is:

```
pipelines: none was made for three minutes with some still waiting, so the title's render phases go on without them (a draw of one not made is left out until it is made)
```

| reads | means | next |
|---|---|---|
| `waited_s` just over 180, `waiting` large, `workers_making` at `workers` | every worker is inside a create that has not returned for three minutes | the driver's side: the take timings (`LARP_CARD_TIMES`) name the keys and the longest take |
| `workers_making: 0` with `waiting > 0` | nobody took the queue: no worker is left to take it, or they all left | the `host pipeline workers` lines, and `workers` itself |
| `title_threads_making > 0` | a title thread is inside a make (a draw claimed the pipeline and compiles it) | the frame line's `N with its pipeline still being made` |
| `lanes wait` front keys | which pipelines are at the heads, and in which lane | grep the keys in `<cache>/created` and the pipeline cache: a key present there was being made before, one absent is new |
| `filled_for` on a lane | how long that lane has been continuously filled — the upper bound on its front's wait | a lane filled for the whole `waited_s` says the stall is at its front, not at the tail |
| `still_waiting` in the phase line after it | how many were left behind when the title went on | the frame line's drop figures are those draws |

The falsifier: `waited_s` over 180 s with `waiting` growing and `workers_making` moving (workers
making others) means the hold was not stuck but *slow*, and the lane gave up early — that is the
reading that would have 180 s too short. `workers_making: 0` with `waiting: 0` at the same instant
cannot happen (the wait breaks on `WAITING == 0` first).

## 8. Commits

| commit | what |
|---|---|
| `5cacf90a` | `test(gpu/pipelines)`: the decision's three tests alone — the measured RED of §2a |
| `248f15ea` | `test(gpu/pipelines)`: the lane snapshot's test alone — the second RED |
| `b1c0dc98` | `fix(gpu/pipelines)`: `HOLD_STUCK`, `StuckWatch`, `say_stuck`, the bounded loop and its two phase lines, `Queue`'s lane times and `Queue::lanes`; the lane test strengthened and the re-arm that §2b's host run found missing |
| this page | `docs(knowledge-base)`: the record |

Nothing was merged, pushed or rewritten; the work register and the tracker are untouched. The
host harness and its mutations live outside the tree, in the session's scratch directory
(`s16-harness/build.py` regenerates `harness.rs` from the committed file; `base.rs` is that text).
