# Lane maker-gap — the second between a worker's take and the driver's create

Branch `lane/maker-gap`, worktree `worktrees/maker-gap`, from master `b8e558b6`. Brief (the parent
dispatch, no queue file): two title threads waited **1,001 and 1,101 ms** in `PipelineWait` for one
pipeline whose blob was on disk and whose create the log's own report makes 45.3 ms, and nothing
instruments the gap. Read first: `run-dirs/fleet/2026-12-12-hospital-spike-dig.md`
§2 (the event, the eliminations) and `run-dirs/fleet/2026-12-12-stream-freeze-dig.md` §1 (the second
stop of the same family, frame 98921, 3,135 ms).

Nothing was built, launched or executed from this lane: a game run was live throughout. No `cargo`, no
Windows test binary, nothing under `run-dirs/` run. No game data is in any commit or in this record
(`python3 -I scripts/check_no_game_data.py` clean). `docs/knowledge-base/TODO.md`, the work register and
the tracker are untouched; nothing merged, pushed or rewritten.

## 0. What the log says before any new instrument, corrected in two places

| the brief / the dig | the log |
|---|---|
| the driver's create for that pipeline was 45.3 ms | `from_blob_driver_ms=47.5 from_blob_longest_ms=45.3` is `blobs::COUNTS.in_play_from_blob`, which only `make_here` (a **title thread's** own make) increments (`blobs::in_play`, `make.rs:1152`). Both 17:03 lines say `made_by_this_thread=false`, and the pair reads *identically* at 17:19:37 — 16 minutes and ~2,000 creations later — as do `created_in_play=2` and `created_in_play_from_blob=2`. It describes two earlier title-thread creations, not the waited-on pipeline. **The pipeline's own create time is not in this log.** |
| one event of this family | two: frames 69079 (1,001/1,101 ms, `ms=1045`/`1053`) and 98921 (2,736 then 3,135 ms, `ms=3238`), plus a 434 ms and an 838 ms wait at frames 96673 and 96696 (`nth=3`–`6`). |
| the stall line's age and the report's `ms` agree | they differ by ~50 ms for both threads of 17:03 (stall 1,101/1,001 at 17:03:03.978; report `ms=1053`/`1045` at 17:03:03.991), in opposite directions, and the stall line does not print the pipeline's key, so the two figures cannot be paired 1:1. A third reason the split must come from the maker's own clocks. |

The stall watcher also cannot see the maker: its notes cover only the waits it knows
(`stall.rs:24-52` — guards' lock, journal, reads in place, a mapping change, the card, the line of
flights, a wide refresh, `PipelineWait`, `PipelineMake`). `2 threads of ours noted a wait (8 more idle)`
therefore says nothing about the worker in `make`; a worker inside `HostPipeline::new` or the driver's
create is "idle" to that count.

## 1. Where a pipeline sits between "a worker took it" and the create

`Queue::pop` (under `QUEUE`) hands the worker the pipeline and sets `maker`; `CreateGraphicsPipelineState`
is called from `HostPipeline::new` → `blobs::pipeline` → `create`. Between them:

| interval | what runs in it | timed before? |
|---|---|---|
| `take to make` | the worker's own work after the pop: `boost_on_pop` (its priority lock and `SetThreadPriority`), `set_own_priority` (again), `BUSY`, `Making::new` | **no** |
| `make to the host` | `Pending::make`'s look: `made`, `left_out` (`LARP_LEAVE_OUT`, the AMD glass workaround), `keep_drawn_pipeline` → `drawn_before`, `keeps_quad_variant`, the commit guard, `needs_blob_only`, `manifest::expected`/`warm_decision`, `forget_described` | **no** |
| `the host to the entry` | `HostPipeline::new`: the stage scan, `host()`, `Shader::translated` per stage (the translation itself, or a `OnceLock` another thread is inside), the root signature's assembly and `CreateRootSignature`, the static samplers, and `blobs::name` — a blake3 over the root blob plus every stage's DXIL | **partly**: `TRANSLATION_NS[0]`/`[1]` (`translating_s` / `waiting_for_translations_s` in "host pipelines: all made") and the shader cache's own counts; nothing per take |
| `the entry's read` | `blobs::read`: the store's `pending` lock, `std::fs::read` of the entry (348,152 bytes for this pipeline), the TAG/length/blake3 check of the payload | **aggregate only**, and only in the diagnostics build's "pipeline blobs since the start" line (`COUNTS.read`); not release-visible |
| `the driver` | `CreateGraphicsPipelineState`/`CreateComputePipelineState`, from the entry or compiled, a refused entry's second call included | **partly**: `COUNTS.with_blob`/`without` by kind (diagnostics line), and `in_play_*` for **title threads only**. `cardcalls`' `ExecuteCommandLists` is a different call |
| `after the driver` | the manifest's note, `samplers::take_run_own`, `release_if_unasked` (takes `QUEUE`), `made.set`, then `DONE`'s lock and `notify_all`; on a compiled make also `GetCachedBlob` and `keep` under the store's `pending` lock | **no** |

So of the six, one is half-timed in aggregates, one is half-timed in a diagnostics-only line, and four
are untimed — and none of the existing figures is per pipeline on the thread that made it.

## 2. What was added

`crates/larp-gpu/src/pipeline/make.rs`, a section "What a take costs", with seven marks in thread-local
storage and one INFO line per report. The marks: `took` (a worker's pop, or a title thread's `claim`),
`making` (`Pending::make`'s first line), `building` (`HostPipeline::new`'s first line), `reading_entry`
(`blobs::pipeline_in` before the read), `calling_driver` (before `create`), `driver_returned` (after it,
the last one standing, so a refused blob's second call stays inside `the driver`), and the make's end
(`Took`'s `Drop`, which is why every exit path is counted, including the ones that never reach the
driver).

The line, one per report, only when a take happened or one is in flight (wrapped here; in the log it
is one line):

```
pipelines: a take, from a worker taking one to the driver's create (LARP_CARD_TIMES), since the last
line: 2 taken (0 by a title thread), 2 back, 0 without a create, 0 in flight; take to made shortest
1045.0, median up to 2048.0, longest 1053.0 ms; stages mean/longest ms: take to make 0.1/0.2, make to
the host 0.2/0.3, the host to the entry 0.9/1.4 (translations 0.0/0.0), the entry's read 0.4/0.6, the
driver 45.3/47.0, after the driver 1.0/1.1; the slowest pso=1725a2d58e416a99 in frame 69079: 1053.0 ms
= 0.1 + 0.2 + 0.9 + 0.4 + 45.3 + 1006.1
```

These figures are the shape the brief's event would print if the second were in the last interval; they
are the line's arithmetic, not a measurement (§7).

**The switch: `LARP_CARD_TIMES`, not a new one.** Every per-report stage row in this log already names
it (`submitzones`, `cardzones`, `texsend`, `mips`, `framewait`), the measured run had it on
(`LARP_CARD_TIMES=1`), and there is no pipeline-specific per-report switch to extend — the per-second
line that mentions pipelines at all is the headline's `(N being made)` clause, which lives in
`host.rs` and is not a pipeline report. Riding the existing switch means the next run reads this line
with no new environment, and because the line is emitted only when a take happened, an idle second
costs nothing.

**The cost, and the hot path.** Off: one `OnceLock` load per mark. On: seven `Instant::now()` reads
(one per mark, one at the end) and about twenty relaxed atomic adds per pipeline, all in
`thread_local!` `Cell`s — no lock, no allocation, nothing for a take to wait on. The slowest take's key
is kept as a `u64` (its first 16 hex digits parsed), not as a `String`, so even the "worst" path
allocates nothing. The window's line allocates, on the report thread, as every other line does.

**How the worst is kept, and its one race.** The total, its split, its key and its frame are separate
atomics written before `WORST_US` and read after it, so a reader gets the split of *some* take of the
window. Two takes that each break the other's record inside the same microsecond can mix one's key
with another's intervals; that needs two takes finishing that close together, and the case this line
exists for — one take in flight for a second — cannot have it. The line prints the total beside the
split so a mixed pair is visible as one (the intervals do not add to the total).

**Why the frame and not the `0x…` word.** The stall line prints the frame the wait began in as
`0x10dd7`/`0x18269` through a general formatter (`stall.rs:846-852`); this line prints the same frame as
`69079`/`98921` and pairs it with the pipeline's own key, which is what a dig needs to join it to the
"waited in play" line and to the entry.

## 3. The four hypotheses and the figure each would print

Read against the run's own baseline, which the same line prints from the start: the menu hold makes
83,929 pipelines in 30 s (`pipelines: every queued one is made`, 16:27:13), so the per-interval means of
those windows are this run's cost of each interval, and a 1 s take is judged as an outlier or a cost by
comparison with them.

| hypothesis | the figure that confirms it | what the log already says |
|---|---|---|
| **(a) worker starvation** (a worker at below normal priority — `priority 7 (base -1)`, raised only by `boost_maker`/`boost_on_pop` — behind the title's threads and ten dstorage workers on 16 logical processors) | `take to make` or `make to the host` at ~1,000 ms for the one take while the run's baseline for that interval is microseconds; the other five intervals fast; and `1 taken … 0 back … 1 in flight` repeating for a report before the take lands | the stall line's `8 more idle` cannot speak for the maker (§0); `0 being made` in the headline at 17:03:00 and 0 draws dropped says nothing either way |
| **(b) a lock** | one interval at ~1,000 ms, and **two takes in the same window showing it** (the store's `pending`, the manifest's map, `QUEUE` in `release_if_unasked`, or a `OnceLock` translation another thread was inside); for this event most likely `the entry's read` with `the driver` at 45 ms | `guards' lock free (last taken by thread 680 "larp-relay" 1001 ms ago)` and `journal's free (… 588 "title: submits" 1001 ms ago)` name no pipeline lock; the shader cache wrote nothing in that minute, but a *hit* still takes its lock |
| **(c) the driver's first call** | `the driver` at ~1,000 ms on the window holding the first take for that kind of pipeline and ~45 ms on every later one; refuted for the process as a whole by the take's own count (the run had made 84,638 pipelines before 17:03) | `cardcalls: 0 slow of 4224 calls at 10 ms or more` in that window is our list calls, not the create; nothing else in the log times a create for a worker at all (§0) |
| **(d) the title's own wait** | `take to made longest` of tens of milliseconds while `ms=1053` — the second lies between `made.set` and the waiter's wake (`DONE`'s `notify_all`, or the title thread itself preempted), not in the maker | the stall line's `the submitting thread is between submissions (of 0 lists) for 1024.6 ms` and the absence of any other note are consistent with it; the 17:19 stop is process-wide (dstorage 0/10 busy, 1 % CPU, a 3,764 ms audio gap), which is the kernel, not the maker |

The instrument decides between (a)–(c) by *interval*, and between those and (d) by the difference
`ms − take to made`. It does not decide (a) versus (b) in a window with one take in it; it decides them
across windows, which is why the means and the longest of all six intervals are printed every report and
not only the worst take's split.

## 4. The tests, and the predicted RED

`mod take_tests` in `make.rs`, five pure tests, no device, no game: `intervals` (the marks tiled from the
take to the make's end, a refused entry's second create inside the driver's interval, `None` when the
driver never answered), `bucket_of`/`median_upper_us` (the first bucket holding half, an empty window,
one take), `key_prefix`/`hex16` (16 hex digits as one number and back, a foreign key to 0), `line` (the
counts, the times, the stages, the slowest take by key and frame, no `0x`, and quiet / in-flight /
no-create windows) and `means` (per interval, and no division by nothing).

The test commit is `f0557a0c`, alone, with the functions absent. **Predicted** RED, not measured — this
lane may not run cargo while a run is live: `cargo check --locked -p larp-gpu --target
x86_64-pc-windows-msvc --tests` exits 101 with no test compiled and at least 15 `E0425`/`E0412` in
`make.rs`'s `take_tests` (`MARKS`, `UNSEEN`, `intervals`, `BUCKETS`, `bucket_of`, `median_upper_us`,
`key_prefix`, `hex16`, `Window`, `Worst`, `means`, `line`, `POP`, `CREATE`, `TAIL`).

## 5. Commits

| commit | what |
|---|---|
| `f0557a0c` | `test(gpu/pipelines)`: the split, the median's bucket, and the line — alone, with the predicted RED above |
| `92d2fa88` | `feat(gpu/pipelines)`: the marks, the statics and the line; three one-line marks in `pipeline/host.rs` and `pipeline/blobs.rs`, the re-export in `pipeline.rs`, and the call beside `reflex::line()` in `host.rs` |
| `350fbfc9` | `fix(gpu/pipelines)`: the median's last bucket printed as a bound (`8000.0+`), not as a time |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

## 6. Gates — not run, the orchestrator's

A game run was live; this lane edits and commits only. What the orchestrator has to run:

- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`, and again with
  `--features diagnostics` (`noted` is called from `timed` in both, and the `dropped` field's
  `#[cfg(feature = "diagnostics")]` blocks are untouched).
- The Wine gate: `larp-gpu` was 639 passed / 0 failed / 34 ignored; this adds 5 tests and no ignored one.
- The run that reads it: the same conditions as `fourlanes-2` **with `LARP_CARD_TIMES=1`**, into an
  interior the blob cache holds and `created-pipelines.bin` does not (§3's baseline needs the menu
  hold's windows too).

## 7. What could not be verified

- **Every figure in §2's example line.** That line is the formatter's arithmetic on the brief's own
  numbers (1,053 ms total, a 45 ms create); no take has been timed. Which of the six intervals held the
  second at 17:03:03 is exactly what the next run has to say.
- **That the code compiles.** No `cargo` (a run was live). Braces balanced, names checked against the
  module, but the RED and the GREEN are the orchestrator's to measure; if the gate finds a mistake the
  test commit is still the right place for it to show.
- **That `LARP_CARD_TIMES` is the run's switch of choice for this.** It is the switch the log's stage
  rows name and this run had on; that is an argument from consistency, not from a measurement of the
  line's own noise.
- **The 40–60 ms disagreement between the stall's age and `ms=`** (§0) is unexplained here. It is not
  needed for the split — the maker's own clocks are what the line prints — but it means the two
  waiter-side figures should not be added to or subtracted from each other without care.
- **Whether a compiled (no-entry) make behaves as the split assumes.** Its `GetCachedBlob` and `keep`
  fall in `after the driver`, not in `the driver`; a run that compiles anew (an empty blob folder) will
  show that interval large and should be read as the blob write, not as a wait.
