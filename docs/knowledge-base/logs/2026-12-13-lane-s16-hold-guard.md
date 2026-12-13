# Lane s16-hold-guard — a hold that makes nothing gives up after three minutes, and says what waits

Branch `lane/s16-hold-guard`, worktree `worktrees/s16-hold-guard`, cut from master `b806bc5e`.
Brief: `wait_until_all_made` (`crates/larp-gpu/src/pipeline/make.rs`) is
`while WAITING > 0 { sleep 50 ms }` — no limit — on the path to the first in-world frame. Bound
it: after 180 s with nothing made, stop waiting, say one line that names what is still waiting,
and let the frame proceed (a graphics draw of a pipeline not made is left out by the wait
budget's own `ready` path). Adapted from larp-amd `3b762b7` (amd-4.7.3), whose other half — a
worker that waits *before* it takes a pipeline, instead of with one in hand — has no target here:
this tree has no `wait_for_commit`, no `COMMIT_ENOUGH`, and its worker loop takes and makes with
nothing in between.

A verifier round returned **pass with notes**: the decision, its re-arm and the once-per-hold
logging stand, and the mutations red the named tests. Three findings, all about what the code and
this record *claim*; one of them — that a lasting ask is not bounded by the giving up — was a real
hole in the wording. All three are answered in `0e7b4ca2` and on this page.

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was
active, and no game data was read or written. `docs/knowledge-base/TODO.md`, the work register
and the tracker are untouched; nothing merged, pushed or rewritten.

## 1. The change

**The decision is a pure function.** `StuckWatch` holds what was made when one was last made, when
that was, whether anything was waiting at the last look, and whether this hold has been given up
on. `StuckWatch::look(made, waiting, now) -> Option<StuckHold>` is the whole of it: `Some` on the
one look that finds nothing made for `HOLD_STUCK` with some still waiting, `None` before it and
after it. A making, a queue that runs empty, or a queue that fills again after being empty begins
the hold anew — so what the constant bounds is *waiting* time, not time since some older making.
(Today's caller never looks across an empty queue — §2b — so the last of those three is a guard
for a future one.)

**The bound.** `const HOLD_STUCK: Duration = Duration::from_secs(180)` — the only place the
number lives, pinned by a test. Three minutes is far past the gap between two compiles of a batch
(seconds, at the third of a minute the whole set takes) and short of a run given up on by hand.

**The loop.** `wait_until_all_made` keeps its 50 ms sleep and reads `WAITING` and `FINISHED` each
tick — the same counters `progress` prints — and breaks on the look that gives up. `AT_PHASES` is
cleared and `PHASES_DONE` set exactly as after a hold that ended, so the world-load window closes
as it would; the only difference on that path is one line, and one different phrasing of the
"render phases are built" line.

**What the giving up does not cover** (the verifier's finding 1, now said in the message, in
`HOLD_STUCK`'s doc and in §5): a **lasting** ask — `Pending::lasting()`, a compute or a bake
dispatch — is `Ask::Full` whatever the switches say, and `wait_for` waits until the pipeline is
made with no bound. So after the 180 s the graphics *draws* go on (left out by the budget path,
counted), and the *first lasting dispatch* that needs a missing pipeline can still stop the frame
in `wait_for`. The message says both halves; §5 says why `wait_for` was not bounded here.

**The lanes.** `Queue` gained `filled: [Option<Instant>; 3]` — when each lane was last empty,
marked in `push` and `pop` (a clock read only on an empty→filled edge; `pop` is now `take` plus
that note, so no other behaviour moves). `Queue::lanes(now)` is the one-look snapshot the line
prints: per lane the count, the key at the front, and how long the lane has been filled — so its
front has waited *at most* that long. `Lanes` order is `requested` (a draw asks for it now),
`compute_queued`, `queued`.

**What is not touched.** `holding_input` and the menu's own hold (`HOLD_EMPTY`, in `progress`) —
§5. `wait_for` and the ask policy. No new switch, no environment variable, no change to the
workers, the take, or the wait budget.

## 2. Tests, and the measured RED

### 2a. The compile-level RED, both test commits alone

`5cacf90a` — three tests over the decision, no implementation, same gate as §4:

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

### 2b. The host run of the same text: what it shows, and what it does not

A compile error says a name is missing, not that the bound is right. As in s8's §2b, the text of
`StuckWatch`, `Queue` and the four tests was extracted from the committed file by script, with
`Pending` a stand-in data holder (fields only: shaders, key, `queue_state`, `maker`) and nothing
else replaced, and compiled and run on the host (`rustc --edition 2021 -O`).

**The first run failed, and the pure function was wrong.** The first version reset only on *a
making* or *nothing waiting*; the harness, looking at 180 s, then at 720 s, then across an empty
queue and a refill at +179 s, got `waited 181 s` where 180 s was pinned — so a batch queued
minutes after the last making would have been given up on at its first look. `StuckWatch` re-arms
on the look that first sees something waiting.

**That sequence is not one the caller produces** (the verifier's finding 2). `wait_until_all_made`
breaks on `WAITING == 0` before it ever calls `look`, so in a run the watch never sees an empty
queue and the re-arm cannot fire. The harness found a latent fault in the pure function, not a
bug a run would have hit; the field, its doc and this page say so, and the re-arm is kept as a
guard for a caller that does look across an empty queue (one `bool`, for a `look` that is right
whatever its caller does).

After the fix and the strengthened lane test, on the host:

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
| the re-arm removed (`\|\| !self.waiting`) | `a_given_up_hold_is_said_once_and_a_making_begins_another` fails: `waited 181s` — the sequence the test drives, which today's caller does not |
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

What the host run does **not** show: that the loop stops a real stall (`wait_until_all_made` reads
statics, the watchdog feeder and the title's thread, none of which the harness has), or that the
line's fields are the ones the counters hold under 12 workers.

## 3. The line

One `INFO` (`larp_core::logging` caps a release build at INFO with default filter `info`, so an
`info!` reads there and a `debug!` would not). The message, verbatim:

```
pipelines: none was made for three minutes with some still waiting; the render phases go on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)
```

Both halves are the code's: `ready`'s `Ask::Skip`/`Ask::Budget` arms leave a graphics draw out
(`note_missing`, counted in the frame line), and `Ask::Full` for a lasting pipeline calls
`wait_for`, whose loop has no bound.

Fields, printed by `tracing` after the message in this order: `waiting` (pipelines still queued
or being made), `waited_s` (seconds since the last making, or since this wait began if nothing has
been made since it began), `workers`, `workers_making`, `title_threads_making`, and `lanes`, a
`Lanes` value:

```
lanes=Lanes { waiting: [120, 900, 38995], filled_for: [Some(181.66s), Some(178.02s), Some(181.66s)], front: [Some("3f9c…"), Some("8a02…"), Some("c41d…")] }
```

(numbers are an example of the shape, not a measurement; keys are the 32-hex `Pending::key`,
shortened here). The order is `requested`, `compute_queued`, `queued`, and `filled_for` is `None`
for an empty lane.

It is said **once per hold** — the look that fires sets `said`, and the wait returns, so a run
says it at most once for the render-phase wait, and only for a hold that made nothing for three
minutes. It is followed by the phase line, whose text changes only in that case:

```
pipelines: the title's render phases are built with pipelines still waiting, it went on without them   [queued_at_its_start=… still_waiting=… ms=…]
```

In a run that is not stuck, that line is byte-identical to the one before this lane — **except after the merge**: `lane/s18-preload-kind` adds `skipped_warmed=` and `preloaded_on_creation=` to the same line, so the merged text carries both changes and a good run's line differs from `b806bc5e`'s only by those two counters (the merge resolved this file by hand, keeping the two-variant match and adding the counters to each):
`pipelines: the title's render phases are built, it was held until every queued pipeline was made`.

## 4. Gates — what ran, and what did not

From the worktree root, one job at a time (`CARGO_BUILD_JOBS=1 nice -n 19`), under the brief's
xwin environment, every run `--locked -p larp-gpu --target x86_64-pc-windows-msvc`:

| at | arm | result |
|---|---|---|
| `5cacf90a` | `--tests` | **RED**, 21 errors, exit 101, 856 s (cold: the worktree's first check) |
| `248f15ea` | `--tests` | **RED**, 24 errors, exit 101 |
| `b1c0dc98` | `--tests`, lib, diagnostics `--tests`, release `--tests` | **GREEN** ×4, exit 0, 0 warnings (16.89 s, 13 s, 29 s, 42 s, before the style pass; 6 s, 3 s, 8 s, 19 s after it) |
| `0e7b4ca2` | `--tests` | **GREEN**, exit 0, **0 warnings**, 6 s |
| `0e7b4ca2` | lib (no `--tests`) | **GREEN**, exit 0, 0 warnings, 3 s |
| `0e7b4ca2` | `--features diagnostics` | **GREEN**, exit 0, 0 warnings, 6 s |
| `0e7b4ca2` | `--features diagnostics --tests` | **GREEN**, exit 0, 0 warnings, 9 s |
| `0e7b4ca2` | `--release --tests` | **GREEN**, exit 0, 0 warnings, 20 s |
| `0e7b4ca2` | the four tests, host harness of the same text (§2b) | **4 passed, 0 failed**, exit 0 |
| `0e7b4ca2` | `rustfmt --edition 2024 --check` on the file | the tree's pre-existing diffs remain (93 hunks); none of them this lane's |
| `0e7b4ca2` | `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `0e7b4ca2` | `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |
| `304e033f` (HEAD) | the same five arms | **GREEN** ×5, exit 0, 0 warnings — docs only, so cargo rebuilt nothing and each arm finished in 0 s; the code they cover is `0e7b4ca2`'s, above |
| the Wine test gate (`larp-gpu` unit tests) | **not run** — the orchestrator's |
| a run | **not run** — no launch, no game |

The lib arm (`no --tests`) is reported because it is the arm that catches a decision nothing
calls: `say_stuck`, `stuck_lanes`, `Queue::lanes`, `Lanes` and `StuckWatch` all have callers at
this commit, and the arm has no `dead_code` warning.

## 5. Which hold this bounds — and which it does not

`wait_until_all_made` runs on the title's thread at the end of the routine that builds its render
phases. It is the **second** of the two holds for pipelines. The **first** is the menu's
(`holding_input`, ended by `progress` when the queue has been empty for `HOLD_EMPTY` = 3 s).

**The menu hold is not bounded.** A worker wedged before the menu's hold ends leaves `WAITING > 0`
for good, the title at its menu, and `wait_until_all_made` is never reached — so the 180 s bound
does not fire there, and that stall is as silent after this lane as before it. The verifier
confirmed this reading. It is a register row, not this lane: the same watch and the same line fit
`progress`'s `HOLD_EMPTY` path, and that is where the rest of it belongs.

**A lasting ask is not bounded by it.** After the giving up, `ready` decides each ask as it always
did: `Ask::Skip`/`Ask::Budget` leave a graphics draw out (counted), and `Ask::Full` — which a
lasting pipeline takes whatever `LARP_PIPELINE_WAIT_MS` says, and every ask takes under
`LARP_PIPELINE_WAIT_ALL=1` — calls `wait_for`, whose loop is `while p.made.get().is_none()`. So the
stall this lane was written for can move from the hold to the first dispatch that needs a lasting
pipeline not made.

**`wait_for` was deliberately not bounded here** (the verifier left the choice open):

1. it is the tree's *chosen* full wait — `Ask::Full`, and the whole of what
   `LARP_PIPELINE_WAIT_ALL=1` asks for; bounding it would silently turn an opt-in full wait into a
   drop;
2. what a dispatch whose pipeline never arrives should do — drop it, and count it where, beside
   the draws the budget leaves out? — is a draw-policy question with its own A/B, and shipping it
   inside a lane that claims nothing changes in play would be an unmeasured change;
3. a lasting pipeline's work is what `lasting()` is named for: lost for good if its dispatch is
   dropped. That decision deserves its own line, its own count and its own run, not a side effect
   of a hold bound.

So the claim is narrowed instead — in the message, in `HOLD_STUCK`'s doc, and here.

Two consequences a stuck run will show, both intended: the progress bar at the top stays (the
`progress` thread hides it only when `WAITING` reaches 0, and the pipelines the title went on
without are still queued), and the frame line's dropped-draw figures grow — `N with its pipeline
still being made` is exactly the graphics draws `ready` left out.

## 6. What could not be verified

* **The four tests, in the crate.** Compiled by the gate, run only on the host harness of §2b. No
  Windows test binary ran here; the orchestrator's Wine gate is the first thing that executes them
  in the crate.
* **The line as `tracing` renders it.** No run, so no emitted line: the field order and the
  `Lanes` `Debug` shape are read from the code and the subscriber's conventions, not observed.
* **That a stuck run recovers.** The graphics path is reasoned from the code (`PHASES_DONE` set,
  `ready`'s budget path leaving draws out, the frame line counting them) and not measured — and
  **the lasting path is not covered at all** (§5): a run that stalls there stops in `wait_for`
  after this lane's line, and its witness is `pipeline: a draw or dispatch is still waiting for
  it` (every 60 s, doubling), not the frame line's drop figure.
* **That giving up does not block on `QUEUE`.** `say_stuck` takes the queue's lock for its
  snapshot. A worker holds it only briefly (`pop`, `push`, and `release_if_unasked` after a
  make), never across `HostPipeline::new`, so a compile that never returns cannot hold it — read
  from the code, not measured under a real hang.
* **Whether 180 s is the right bound.** A judgement: the gap between two compiles of a batch is
  seconds, and a slow first start is minutes. Nothing here measured a run that needed longer.
* **`waited_s` under-reports a stall that began before the wait.** The first hold seeds at
  `wait_until_all_made`'s entry, so a stall that began during the menu's hold reads from the
  entry, not from its true start. The field's doc says which clock it reads; the menu hold's own
  silence (§5) is why the number can be short.
* **The re-arm.** Unreachable from today's caller (§2b); pinned as a property of the pure
  function, not as a path a run takes.
* **The menu hold (§5).** Unbounded and silent, as before.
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
pipelines: none was made for three minutes with some still waiting; the render phases go on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)
```

| reads | means | next |
|---|---|---|
| `waited_s` just over 180, `waiting` large, `workers_making` at `workers` | every worker is inside a create that has not returned for three minutes | the driver's side: the take timings (`LARP_CARD_TIMES`) name the keys and the longest take |
| `workers_making: 0` with `waiting > 0` | nobody took the queue: no worker is left to take it, or they all left | the `host pipeline workers` lines, and `workers` itself |
| `title_threads_making > 0` | a title thread is inside a make (a draw claimed the pipeline and compiles it) | the frame line's `N with its pipeline still being made` |
| `lanes` front keys | which pipelines are at the heads, and in which lane | grep the keys in `<cache>/created` and the pipeline cache: a key present there was being made before, one absent is new |
| `filled_for` on a lane | how long that lane has been continuously filled — the upper bound on its front's wait | a lane filled for the whole `waited_s` says the stall is at its front, not at the tail |
| `still_waiting` in the phase line after it | how many were left behind when the title went on | the frame line's drop figures are the graphics draws among them |
| then, in play: `pipeline: a draw or dispatch is still waiting for it` (`s`, `being_made`, `shaders`, `pso`) | a **lasting** ask is waiting in `wait_for` for one of them — the stall moved, as §5 says it can | the reading that says the hold bound was not enough for this stall; `lasting` and `compute` are that line's own fields |

The falsifier: `waited_s` over 180 s with `waiting` growing and `workers_making` moving (workers
making others) means the hold was not stuck but *slow*, and the lane gave up early — that is the
reading that would have 180 s too short. `workers_making: 0` with `waiting: 0` at the same instant
cannot happen (the wait breaks on `WAITING == 0` first).

## 8. Commits

| commit | what |
|---|---|
| `5cacf90a` | `test(gpu/pipelines)`: the decision's three tests alone — the measured RED of §2a |
| `248f15ea` | `test(gpu/pipelines)`: the lane snapshot's test alone — the second RED |
| `b1c0dc98` | `fix(gpu/pipelines)`: `HOLD_STUCK`, `StuckWatch`, `say_stuck`, the bounded loop and its two phase lines, `Queue`'s lane times and `Queue::lanes`; the lane test strengthened |
| `634ca40f` | `docs(knowledge-base)`: the first record |
| `0e7b4ca2` | `fix(gpu/pipelines)`: the verifier's round — the line says a lasting ask still waits, `wait_for`'s reason for staying unbounded, the re-arm's reachability, `waited`'s clock |
| this page | `docs(knowledge-base)`: the record corrected to match |

Nothing was merged, pushed or rewritten; the work register and the tracker are untouched. The
host harness and its mutations live outside the tree, in the session's scratch directory
(`s16-harness/build.py` regenerates `harness.rs` from the committed file; `base.rs` is that text).
