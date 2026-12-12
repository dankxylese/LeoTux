# Lane pipeline-wait — the budget bounds every ask, not only the first

Branch `lane/pipeline-wait`, worktree `worktrees/pipeline-wait`, from master `0adbe90c`. Brief (the
parent dispatch, no queue file): in the live run `run-dirs/leotux-645cc19/home/eightlanes-2.play.log`,
a 1,637 ms `PipelineWait` froze a frame on a simple scene, and the maker-gap instrument put **690 ms of
it in the driver's `CreateGraphicsPipelineState`** (422 ms on the next take) — not in the file, not in
the queue. `LARP_PIPELINE_WAIT_MS=8` budgets only a pipeline's **first** ask, so once a draw had been
dropped once every later ask waited unbounded. Read first:
`run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §3, §'what a run would read', and
`docs/knowledge-base/logs/2026-12-12-lane-maker-gap.md`.

Nothing was built, launched or executed from this lane: a game run was live throughout. No `cargo`, no
`make`, no test binary, no Wine, no launcher, nothing under `run-dirs/`. Rust sources were parsed with
`rustfmt --check --edition 2024` (a parser, not a compiler) and the repository's Python checks were run
(`check_no_game_data`, `tests/test_docs_*.py`, `scripts/tests/test_larp_run.py`: all pass). No game data
is in any commit or in this record. `docs/knowledge-base/TODO.md`, the work register and the tracker are
untouched; nothing merged, pushed or rewritten.

## 0. Where the first-ask-only rule lived

In `crates/larp-gpu/src/pipeline/make.rs`, three places, and the third is the defect:

| where | what it did |
|---|---|
| `Pending::dropped_once: AtomicBool` (struct, both constructors) | one bit per pipeline: "a budgeted wait has already dropped a draw with this". The doc comment named the trade it was making: *"a one-time draw unknown to `Pending::lasting` can only be lost once per pipeline, not forever (#335)."* |
| `budgeted_wait(lasting, is_quad_variant, dropped_once, budget, quad_waits)` | `Some(d) if !lasting && !dropped_once => Wait(d)`; anything else → `DefaultPath`. So the budget reached a pipeline exactly once. |
| `ready()`'s `Wait(budget)` arm | after the wait, `if p.made.get().is_none() { p.dropped_once.store(true) }` — the flag was set by the **wait**, not by a draw actually being dropped. |

With `wait_for_all()` on (this build of the title, `pipelines: draws and dispatches wait for every
pipeline being made, however long … on=true`), `DefaultPath` is `wait_for`, which is
`while p.made.get().is_none() { done.wait_timeout(held, 1 s) }` — no bound at all. So the second ask
for a pipeline in flight waited for the whole make. The measured pipeline was `lasting=false`,
`quad=false`, so `dropped_once` was the only route to that path, exactly as the dig's §2 concluded.

To make the budget apply to every ask it is not enough to clear the flag per ask: the flag is what
selects the path, so the decision has to stop reading per-pipeline history at all. Hence the table
(§1), and `dropped_once` is gone from the struct rather than reset.

## 1. What was changed

`ready()` now decides each ask from where the pipeline stands, through one pure function:

```
made_of(Option<&Option<HostPipeline>>) -> Made        Making | Yes | No
ask_of(Made, lasting, is_quad_variant, budget, quad) -> Ask
                                                      Draw | Failed | Skip | Budget(d) | Full
missing_of(Made) -> Option<Missing>                   Unmade | Failed   (the two counts)
```

- **`Made::Yes`** → `Ask::Draw`: unchanged.
- **`Made::No`** (`made` holds `Some(None)` — a shader that does not translate or a host refusal) →
  `Ask::Failed`: decided **before** the budget, the quad variant and lasting work, so no switch can
  turn it into a wait. The draw is dropped once, counted apart, never waited for, never drawn with
  another pipeline's objects. This is what `ready` already did by accident (`made.is_some()` skipped
  the block); it is now stated, tested, and counted.
- **`Made::Making`** → `wait_of`:
  - lasting work (compute, the bake pixel programs) → `Ask::Full`: the unbounded wait, unchanged. A
    dropped bake is **wrong**, not missing (the dig's §4(b) prices widening this and says not to
    without a run that shows lasting waits matter at entry; this run showed none).
  - non-lasting quad mask variant → `Ask::Skip`: its base pipeline draws the frame, unchanged.
  - non-lasting, any other → `Ask::Budget(8 ms)`: **every** ask, with nothing remembered.
  - no budget (`off`, `0`, unset) → `Ask::Full`: today's behaviour, which is the A/B.

The switch is `LARP_PIPELINE_WAIT_MS` — the same one, no new variable. `off` (or `0`, or unset) exports
nothing and gives the unbounded wait for every ask; a number gives the budget for every ask. Both rows
of `docs/environment-variables.md` and `play.sh --show`'s budget text say so now.

**Counting, in release.** Two `AtomicU64`s in `make.rs` (`DROPPED_UNMADE`, `DROPPED_FAILED`) and a
high-water mark (`LONGEST_WAIT_US`), fed by `make::note_missing(&Pending)`, which reads `made` and adds
one to the right counter — no lock, no allocation, two relaxed adds. `crate::pipeline::note_missing_pipeline`
is called at the three places a draw, mesh dispatch or indirect execution finds no host pipeline:
`draw::State::prepare_for` (one call per attempt — the funnel for **draws and mesh dispatches**, and for
the indirect records that reach `prepare`), `draw::State::dispatch`, and `draw::State::execute_indirect`
at its own `host_pipeline` ask. That third one is where **every** indirect execution dropped for want
of a pipeline happens, and it is the only one that can: `made` is a `OnceLock`, so a pipeline found
there is found again at `prepare`, and a pipeline missing there never reaches `prepare` at all. (It was
found by review after this lane's first pass, which counted only the other two.) `run_with_frame_budget`
now returns what the wait took, and `wait_budgeted` keeps it with `fetch_max` — the longest ask of the
window, which is the figure that says whether the switch held.

**A drop is never lost to the read's timing.** `note_missing` looks at `made` a second time, after the
ask was decided, so a make landing in between would fall out of `missing_of` (`Made::Yes` → `None`) and
the drop would vanish from the counters while the frame line's own total still counted it. It goes
through `counted_as` instead: `Made::No` → failed, `Made::Making` *and* `Made::Yes` → in flight, since a
pipeline that was not there when the draw was dropped belongs in a count even if it arrived since. Only
the split can be wrong in that nanosecond, never the total.

**The frame line**, per window (five seconds of seconds, printed in release), now reads:

```
… 3,791 draws/frame; dropped per frame: 37 without a host pipeline (2 being made), 36.4 with its
pipeline still being made and 0.6 whose make failed (the longest pipeline wait 8.2 ms); 120 indirect
executions; …
```

so the three figures the brief asks for are in one place: the drops (`36.4`), the longest wait
(`8.2 ms`, bounded by the switch), and the pipelines still in flight (`2 being made`, the existing
`pipeline::making()` = queued and not made). It was `… 0 without a host pipeline (0 being made),
120 indirect executions` in every one of the live run's 567 lines.

## 2. The trade, plainly

**When the frame stops** (today, after the first dropped draw): the player sees the picture freeze for
the driver's compile — 690 ms measured here, 422 ms on the next take, 1,637 ms in the frame — with no
input responding, on a scene that was otherwise simple. Every thread drawing with that pipeline is
parked on the same condvar until the make lands.

**When the draw is dropped** (now, every ask): the player sees one frame without that draw's pixels —
one object, one effect, or one post-process pass missing for 16 ms — and the next frame has it, because
the worker is still making the pipeline and the draw asks again. At 8 ms a budget, a 690 ms compile
costs the draw for ~40 frames (two thirds of a second of a missing object) instead of stopping the
frame once. The picture keeps moving, the input keeps answering, and the count of what was lost is on
the frame line.

That is the whole trade: **a missing effect for a while, not a frozen picture.** The one class where it
is the wrong trade is work whose loss outlives the frame — compute results later passes read, and the
title's decoration bake — and that class keeps the unbounded wait (`Pending::lasting`). If a run shows a
lasting pipeline's wait mattering at entry, that is a separate change with its own measurement.

**The exception, stated rather than fixed.** "~40 frames" assumes the make completes. It is not
guaranteed: `Pending::make` has no panic guard, and a panic out of it (or out of `HostPipeline::new`)
leaves that pipeline with `queue_state = MAKING` and `made` unset. Its `Pending` may still sit in one of
the queue's deques, where a worker's `Queue::pop` discards it on the way past (it pops until it finds a
`QUEUED`/`REQUESTED` one), and `Queue::push` refuses every later ask for it — `prev >= priority`, with
`MAKING` the highest state. So the pipeline can never be queued again: the effect is then missing for
the rest of the run, not for 40 frames, and nothing on the frame line tells that apart from a slow
compile. This lane does **not** revive it: a title thread's `claim` also sets `MAKING` with `maker == 0`,
so "re-arm a `MAKING` pipeline with no maker" would re-queue pipelines a title thread is legitimately
making, and a real fix has to tell the two apart where the make ends (a drop guard on `make`, or a mark
written when it starts) — a change of its own, on the maker's own state, which is why it is written down
here instead. The panic would also unwind a worker thread, which the run's log would show.

## 3. Commits

| commit | what |
|---|---|
| `081a01f5` | `test(gpu/pipelines)`: `mod ask_tests` alone — the table, the second-and-third-ask regression, fail-closed, the no-budget A/B. Nothing else. Predicted RED in §4. |
| `75525b08` | `feat(gpu/pipelines)`: `Made`/`Ask`/`Missing`, `made_of`/`ask_of`/`wait_of`/`missing_of`, `dropped_once` removed, the two drop counters and the longest wait, the two `note_missing_pipeline` call sites, and the two older tests rewritten to the table. |
| `5b0136ec` | `feat(gpu)`: the frame line's three figures (and the `Meter` fields that carry them), `docs/environment-variables.md`'s two `LARP_PIPELINE_WAIT_MS` rows, `play.sh`'s budget text. |
| `21cefa5a` | `fix(gpu/pipelines)`: the third drop site (`execute_indirect`), `counted_as` so a drop is never lost to the note's own read, the counter test, and `Ask::Skip`'s two routes named. |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself), and the review's findings folded in. |

## 4. The predicted RED, and what was not measured

The test commit is `081a01f5`, alone, with the functions absent. **Predicted**, not measured (a run was
live, so no `cargo`): `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` exits
101 with no test compiled, and `make.rs`'s `ask_tests` fails to resolve five names — `ask_of` (9 uses),
`missing_of` (8), `Made` (18), `Ask` (11), `Missing` (3) — as `E0425`/`E0433`, plus `E0599` on
`Ask::Budget`/`Ask::Full`/… built from the unresolved types.

What the gate must show, and this lane could not (a run was live, `AGENTS.md`: agents run no `cargo`
while a game unit is active):

- `cargo check … --tests` green on the default arm **and** `--features diagnostics`;
- the `larp-gpu` Wine suite green, and `pipeline::make::ask_tests` = 6 passed (the five of §4 and
  `a_drop_is_counted_once_and_the_read_clears_it`), `pipeline::make::tests` still green with the two
  rewritten tests, `pipeline::make::take_tests` untouched;
- the release build, so the frame line's new clause is actually in the binary a run reads.

## 5. What a run must read

Same conditions as the live run (`LARP_PIPELINE_WAIT_MS=8`, `LARP_CARD_TIMES=1`, `LARP_STALL_S=1`),
into a scene the pipeline blob cache holds and `created-pipelines.bin` does not (the case that froze):

1. **The frame line, at the freeze's window**: `dropped per frame: N without a host pipeline (M being
   made), U with its pipeline still being made and F whose make failed (the longest pipeline wait W ms)`.
   The run is answered by the pair (`U`, `W`): `U` large with `W` ≈ 8 says the freeze became N dropped
   draws and the budget held; `W` in the hundreds with `U` ≈ 0 says something still waits unbounded —
   a lasting pipeline, or the switch off.
2. **`pipeline: a draw or dispatch waited for its pipeline in play`** (`ms=…`, only ≥250 ms and only
   with input held): the unbounded path's own line. After this lane it should be rare and should name a
   lasting pipeline (`lasting=true`) when it appears.
3. **`pipeline: a take, from a worker taking one to the driver's create`** (`LARP_CARD_TIMES`): `the
   driver 690.0` should still be there — this lane does not make the compile faster, it stops the frame
   waiting for it. What changes is the wait, not the take.
4. **`LARP_STALL_S=1`**: no `PipelineWait` note of a second or more at the entry; if one appears, its
   frame and the `ms=` line above say which pipeline it was.
5. **The A/B**: `off` (`budget=off`) on the same entry should bring the long `PipelineWait` back and
   `U` to 0, with the freeze. That is the counterfactual that makes the comparison real.

## 6. What is not claimed

- **The figures are a prediction.** Nothing here has been compiled or run. The tests are written and
  parsed, not executed.
- **`U` and `F` are not exactly the frame line's `N`.** They are counted where a draw, mesh dispatch or
  indirect execution found no host pipeline — the three sites in §1 — and every indirect one is counted
  at `execute_indirect`'s own ask, since `made` is a `OnceLock` and such an execution never reaches
  `prepare`. Its drop is an indirect execution in the frame line's own total, not a dropped draw, so in
  an indirect-heavy second `U` can exceed `N`. Nothing is counted twice, no drop is lost, and the two
  totals answer different questions.
- **The split, not the total, is what the note's own read can blur.** `note_missing` looks at `made`
  after the ask; `counted_as` books a pipeline that landed in between as in flight rather than dropping
  it out of the count. Which figure it lands in can still move: a make that lands in that gap counts as
  `Unmade` (what was true when the ask was decided) and one that fails there counts as `Failed` — one
  drop's split, never the total, and the window is a store and a load apart.
- **`LONGEST_WAIT_US` is the longest single ask, not the sum.** A frame that spent 8 ms on forty asks
  reads as 8.2 ms, which is the point (the switch bounds one ask) — the summed cost is `BLOCKED_US`
  and the existing `blocked_ms_total` on the in-play line.
- **`waits_for_all()` still exists and still governs the `Ask::Full` path** (lasting work, and every ask
  with the budget off). This lane did not touch it.
- **The one-wait-per-second caveat** of `wait_for`'s `wait_timeout(held, 1 s)` loop is unchanged: with
  the budget on, a lasting pipeline can still be waited for without bound, and that is deliberate (§2).
