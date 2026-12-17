# Lane s27-menu-hold — the menu hold gets the same bound and once-per-hold line as the render hold

Branch `lane/s27-menu-hold`, worktree `worktrees/s27-menu-hold`, cut from master `107f1a2d`.
Brief: register row S27 — S16 (`79df535b`) bounded the render-phase hold (`wait_until_all_made`)
and gave it one line through `StuckWatch`/`say_stuck`, but the menu hold in `progress()` still
ended without a line and was unbounded if `WAITING` never reached 0. This lane bounds it, prints
once what is still waiting and why, keeps the `HOLD_EMPTY` release intact, and pins the bound, the
release, the re-arm and the once-per-hold rule with tests.

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was
active, and no game data was read or written. `docs/knowledge-base/TODO.md`, the work register
and the tracker are untouched; nothing merged, pushed or rewritten.

## 1. The change

**The menu hold is a pure tick decision.** `MenuHold` holds the two pieces of state `progress()`
keeps across ticks: when the queue was last empty (`empty_since`) and a `StuckWatch` over waiting
with no making. `MenuHold::tick(listed, made, waiting, now) -> MenuHoldTick` is the whole of it:

* `Keep` — the hold goes on;
* `Release` — `waiting == 0`, the list has queued all it had (`LISTED_QUEUED`), and the queue has
  been empty for `HOLD_EMPTY` (3 s): the existing release, unchanged, including `note_hold_ended`,
  `HOLD.store(false)`, the batch reset and the overlay hide;
* `GiveUp(StuckHold)` — `waiting > 0` and nothing made for `HOLD_STUCK` (180 s), via the S16
  `StuckWatch`, once per hold: the title is released anyway and the report is said once.

The watch re-arms the same way as S16's: on a making (`FINISHED` changed) or on an empty queue (its
look with `waiting == 0` resets it; a queue that fills again begins the hold from that tick). The
bound is reused, not redefined: `HOLD_STUCK` stays the one 180 s constant, already pinned.

**`progress()` uses it.** The inline `empty_since`/`HOLD_EMPTY` branch is replaced by
`MenuHold::new` plus one `tick` call per tick while `HOLD` is true. On `GiveUp`:

1. `say_menu_stuck(report)` — once per hold, the same fields as S16's `say_stuck` (`waiting`,
   `waited_s`, `workers`, `workers_making`, `title_threads_making`, `lanes`);
2. `note_hold_ended()` and `HOLD.store(false)` — the same release the `HOLD_EMPTY` path does, so
   the world-load window opens as it would;
3. `say_hold_ended(made, Some(report))` — the hold-ending summary line gains a still-waiting
   variant carrying `still_waiting`.

The batch reset/hide that followed the old release now runs once when the hold ends on either
path (`!HOLD` and this tick had the hold or an empty queue); it does not run on every later tick
of a batch in play. `Release` keeps printing the `LARP_QUAD_PREWARM` and `LARP_PRELOAD` follow-ups;
`GiveUp` does not, since the batch is not complete. The normal release line is byte-identical to
the old one.

**The line.** `say_stuck_with` is S16's `say_stuck` body with the message as a parameter; both
messages are `INFO` like S16's. The menu hold's says:

```
pipelines: none was made for three minutes while the title is held at its menu; the title gets its input and goes on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)
```

with the same fields as S16's render line, in the same order; `lanes` is the same `Lanes`
snapshot (`requested`, `compute_queued`, `queued`). The hold-ending line after it is:

```
pipelines: the title gets its input with pipelines still waiting, it goes on without them   [made=… still_waiting=… …]
```

**What is not touched.** `wait_until_all_made` and its own `StuckWatch`/`say_stuck` (the render
hold still bounds from its own entry), `wait_for`, `holding_input`, the ask policy, the workers.
No new switch, environment variable or constant.

## 2. Tests, and the measured RED

### 2a. The compile-level RED, the test commit alone (`97b1e1fe`)

Three tests in `make.rs`'s `ask_tests`, no implementation:

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0433]: cannot find type `MenuHold` in this scope                  (×4)
error[E0433]: cannot find type `MenuHoldTick` in this scope              (×19)
error: could not compile `larp-gpu` (lib test) due to 23 previous errors
exit 101                    (164 s; the worktree's first check, warm deps)
```

Measured, not predicted; both names are what `6571fa41` adds.

### 2b. The host run of the same text, and the mutations

As in S16's §2b, the text of `HOLD_EMPTY`/`HOLD_STUCK`/`StuckHold`/`StuckWatch`/`MenuHold` and
the three tests was extracted from the committed file by script and compiled on the host
(`rustc --edition 2021 --test`), no edits to the logic:

```
test ask_tests::the_menu_hold_is_bounded_when_nothing_is_made ... ok
test ask_tests::the_menu_hold_still_ends_when_the_queue_has_been_empty_for_three_seconds ... ok
test ask_tests::the_menu_hold_gives_up_once_and_a_making_begins_another ... ok
test result: ok. 3 passed; 0 failed
```

| mutation of the committed text | result |
|---|---|
| the `said` check removed — said at every look | `the_menu_hold_gives_up_once_and_a_making_begins_another` and `the_menu_hold_still_ends_when_the_queue_has_been_empty_for_three_seconds` fail |
| `made != self.made` removed from the re-arm | `the_menu_hold_gives_up_once_and_a_making_begins_another` fails |
| `listed` ignored in the release check | `the_menu_hold_still_ends_when_the_queue_has_been_empty_for_three_seconds` fails |

Two test corrections were made in the fix commit (`6571fa41`) while pinning the semantics: the
queue-refill tick now carries the making that happened (`made` 1,000 → 1,001) so the test does not
mistake a later re-arm for the bound starting at refill; and the release test now looks past three
seconds with `listed` false, so the `listed` mutation above is red (it passed the first version).

The tests:

| test | what it pins |
|---|---|
| `the_menu_hold_is_bounded_when_nothing_is_made` | with 5 waiting and none made, 179.999 s is not yet and the tick at `HOLD_STUCK` gives `GiveUp` with the count it saw and the time nothing was made |
| `the_menu_hold_still_ends_when_the_queue_has_been_empty_for_three_seconds` | an empty queue stays held while the list is still queueing; releases at `HOLD_EMPTY` (3 s) once listed; a queue that fills before 3 s starts the watch anew; a giving-up tick is not repeated; a queue that refills begins another bound |
| `the_menu_hold_gives_up_once_and_a_making_begins_another` | once per hold however long looked at; a making begins another 180 s from that making; an empty-then-refilled queue begins another — 179 s of waiting does not fire |

What the host run does **not** show: that `progress()`'s thread stops a real stall or releases the
title (the loop reads statics and a real clock), nor that the line's fields are what the counters
hold under 12 workers.

## 3. Gates — what ran, and what did not

From the worktree root, one job at a time (`CARGO_BUILD_JOBS=1 nice -n 19`), under the brief's
xwin environment:

| at | command | result |
|---|---|---|
| `97b1e1fe` | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **RED**, 23 errors, exit 101 |
| `6571fa41` | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **GREEN**, exit 0, 0 warnings (25.7 s) |
| `6571fa41` | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **GREEN**, exit 0, 0 warnings (4 m 23 s) |
| `6571fa41` | the same with `--features diagnostics` | **GREEN**, exit 0, 0 warnings (49.6 s) |
| `6571fa41` | the three tests, host harness of the same text (§2b) | **3 passed, 0 failed**, exit 0 |
| `6571fa41` | `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `6571fa41` | `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |
| this page | the same docs checks | rerun before this commit; all 11 exit 0 and `check_no_game_data.py` exit 0 |
| the Wine test gate (`larp-gpu` unit tests) | **not run** — the orchestrator's |
| a run | **not run** — no launch, no game |

The diagnostics arm was checked against `larp` as the common brief asks; the `larp-gpu` tests
arm is the compile gate for this file's test module. No warning was introduced.

## 4. What could not be verified

* **The three tests, in the crate.** Compiled by the `larp-gpu` tests arm; run only on the host
  harness of §2b. No Windows test binary ran here; the orchestrator's Wine gate is the first
  thing that executes them in the crate.
* **The lines as `tracing` renders them.** No run, so no emitted line; field order and the
  `Lanes` `Debug` shape are read from the code and S16's record, not observed.
* **That a stuck menu recovers.** Reasoning from the code: `HOLD.store(false)` ends
  `holding_input()`, `note_hold_ended()` opens the world-load window, and `ready`'s budget path
  leaves a graphics draw out while a lasting dispatch still waits in `wait_for` (S16 §5). Not
  measured; the lasting path is still unbounded, as S16 says.
* **Whether 180 s is right for the menu hold.** Reused as judged in S16; nothing here measured a
  menu hold that needed longer. The menu's own batch starts seconds after the first creation and
  can be 58,000 pipelines, so a first-start build can be minutes; the bound matches S16's rather
  than a menu-specific measurement.
* **Give-up before the list has queued all it had.** `GiveUp` does not require `LISTED_QUEUED`;
  only `Release` does (as before). If the listing thread queued some pipelines and then a worker
  hung before the listing finished, the bound can fire at 180 s. That is intended — the stall is
  real — but no run has exercised it.
* **The progress thread after a give-up.** It continues (it is an infinite loop), now with `HOLD`
  false; with a large queue the top progress bar still shows through the `of >= SHOWN_FROM` path,
  as it does for any large in-play batch. Reasoned from the code, not observed.
* **A cold check.** All checks here were warm (the earlier lane check left the dependencies in
  the shared target directory); the 4 m 23 s `larp` arm is not a cold figure.

## 5. What a run must read

**In a good run nothing changes.** The line is still
`pipelines: every queued one is made, the title gets its input` with the same fields; neither
`say_menu_stuck` nor the still-waiting variant of the summary line appears. The hold releases on
the same `HOLD_EMPTY` rule (3 s empty after the list has queued).

**In a menu-hold stall**, look for the `say_menu_stuck` line:

```
pipelines: none was made for three minutes while the title is held at its menu; the title gets its input and goes on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)
```

| reads | means | next |
|---|---|---|
| `waited_s` just over 180, `waiting` large, `workers_making` at `workers` | every worker is inside a create that has not returned for three minutes | the driver's side: the take timings name keys and long takes |
| `workers_making: 0` with `waiting > 0` | nobody took the queue: no worker left to take it, or they all left | the `host pipeline workers` lines and `workers` |
| `title_threads_making > 0` | a title thread is inside a make | the frame line's `N with its pipeline still being made` |
| `lanes` front keys / `filled_for` | which pipelines are at the heads and how long each lane has been filled | grep the keys in the cache; a lane filled for the whole `waited_s` points at its front |
| the summary line's `still_waiting` | what was left behind when the title got its input | the frame line's drop figures are the graphics draws among them |
| then `pipeline: a draw or dispatch is still waiting for it` | a lasting ask is waiting in `wait_for` for one of them | S16 §5: the hold bound does not bound that path |

The falsifier: `waited_s` over 180 s with `waiting` growing and `workers_making` moving means the
hold was slow, not stuck, and the bound ended it early.

## 6. Commits

| commit | what |
|---|---|
| `97b1e1fe` | `test(gpu/pipelines)`: the menu hold's bound, release, once-per-hold and re-arm tests alone — the measured RED of §2a |
| `6571fa41` | `fix(gpu/pipelines)`: `MenuHold`/`MenuHoldTick`, `say_menu_stuck`, the release-summary variant, `progress()` wired through the tick; two test corrections while pinning the semantics |
| this page | `docs(knowledge-base)`: the lane record |

Counts from `git show --stat`: `97b1e1fe` — 1 file changed, 139 insertions(+); `6571fa41` — 1 file
changed, 174 insertions(+), 51 deletions(-); this page — 1 file added, 202 insertions (a new
untracked file, counted before its commit).

Nothing was merged, pushed or rewritten; the work register and tracker are untouched. The host
harness and its mutations live outside the tree in
`/home/manse/.hermes/cache/scratch/s27-harness.rs` and `s27-mut-*.rs`.
