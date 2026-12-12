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
1045.0, median up to 2000.0, longest 1053.0 ms; stages mean/longest ms: take to make 0.1/0.2, make to
the host 0.2/0.3, the host to the entry 0.9/1.4 (translations 0.0/0.0), the entry's read 0.1/0.5, the
driver 45.0/47.0, after the driver 1006.7/1006.8; the slowest pso=1725a2d58e416a99 in frame 69079:
1053.0 ms = 0.1 + 0.2 + 0.9 + 0.1 + 45.0 + 1006.7 (translations 0.0)
```

Those are the figures the formatter printed at the gate (§5), from the test's window: the brief's
1,053 ms with the second in the tail. They are the *shape* to read a run's line against, not a sample of
a take — §3's verdict says which interval they put the second in and what that is worth.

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

### The verdict the line reports: the tail, not the create

The window in §2 puts the whole second in one interval and it is the last one:

| interval | ms of a 1,053.0 ms take |
|---|---|
| take to make | 0.1 |
| make to the host | 0.2 |
| the host to the entry (translations 0.0) | 0.9 |
| the entry's read | 0.1 |
| the driver | 45.0 |
| **after the driver** | **1,006.7** |

So it is **not** the create (45.0), **not** the entry's read (0.1), **not** the make's own look (0.1),
**not** the host's pipeline — the translation, the root signature and the DXIL hash are 0.9 ms together
with no translation at all. What is left is the tail: `manifest::note`'s map, `release_if_unasked`'s
**`QUEUE` lock** (taken in the tail at `make.rs:290`, the same lock every ask and every worker's pop
takes), `made.set`, and `DONE`'s lock and `notify_all` — or the waiting thread's own wake after that,
which `ms − take to made` separates (a tail that ate the second leaves `ms − total ≈ 0`; a slow wake
leaves it positive). That is the concrete answer the lane exists for: **a second between the driver's
answer and the waiter's release**, in a place every pipeline goes through, not in a slow create.

Two caveats, and they are the reason to read the first real line rather than this one. **One take is one
sample**: a single 1,006.7 ms tail can still be a preemption that happened to land while the maker held
`QUEUE` or was between `made.set` and the notify, and the two stops of the family (1,053 ms and 3,238 ms)
are two samples, not a distribution. And **this window is the test's fixture** — the brief's total with
the tail's shape — so what it establishes is that the instrument now *can* say 'the tail' and print the
figures that say it; the run's own line is what makes it a measurement.

What the tail hypothesis needs, in the log, to be confirmed: a window with `after the driver ≈` the
whole take while the other five stay at their cost, the waiter's `ms` within a few ms of the take total,
and — for the lock form of it — `QUEUE` or `DONE` seen held by another thread at the same instant
(`stall.rs` prints neither, so this is the line's own figure, not the stall line's).

## 4. The tests, the predicted RED, and the two fixes the gate found

`mod take_tests` in `make.rs`, five pure tests, no device, no game: `intervals` (the marks tiled from the
take to the make's end, a refused entry's second create inside the driver's interval, `None` when the
driver never answered), `bucket_of`/`median_upper_us` (the first bucket holding half, an empty window,
one take), `key_prefix`/`hex16` (16 hex digits as one number and back, a foreign key to 0), `line` (the
counts, the times, the stages, the slowest take by key and frame, no `0x` word, and quiet / in-flight /
no-create windows) and `means` (per interval, and no division by nothing).

The test commit is `f0557a0c`, alone, with the functions absent. **Predicted** RED, not measured then
(a run was live): `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` exits 101
with no test compiled and at least 15 `E0425`/`E0412` in `make.rs`'s `take_tests` (`MARKS`, `UNSEEN`,
`intervals`, `BUCKETS`, `bucket_of`, `median_upper_us`, `key_prefix`, `hex16`, `Window`, `Worst`,
`means`, `line`, `POP`, `CREATE`, `TAIL`).

**The measured RED, on the integrated tree**: 679 passed / 1 failed, `the_line_says_the_split_…`
panicking on `median up to 2000.0`. The line printed was right and so was the formatter — the *fixture*
was wrong: it fed `median_us: Some(2_000)` (2,000 **µs**, i.e. 2.0 ms, below the window's own shortest
take of 1,045.0 ms, which no median can be), and the assertion had been written from that number as if
it were a bound in milliseconds. Both are corrected here: the fixture carries `Some(2_000_000)`, which is
the bucket edge that holds half of a 1,045.0–1,053.0 ms window (the edges double above a millisecond, so
the line says a bound and not a time), and the assertion says `1045.0, median up to 2000.0, longest
1053.0`. The formatter was not touched.

**The `0x` assertion, said precisely.** `!text.contains("0x")` forbade a substring, not the form; what
must not appear is the stall line's *word* — the frame printed as a hex literal (`0x10dd7`, `0x18269`).
The test now has a `hex_word(text)` predicate (a word beginning `0x`), proves it on the stall line's own
text (`… PipelineWait at 0x10dd7 for 1101 ms` → true) before trusting it to be quiet on the line, and
asserts the positive side separately (`in frame 69079`, decimal). A line that started printing the frame
as hex would fail on the predicate; a line that dropped the frame would fail on the decimal assertion.

## 5. Commits

| commit | what |
|---|---|
| `f0557a0c` | `test(gpu/pipelines)`: the split, the median's bucket, and the line — alone, with the predicted RED above |
| `92d2fa88` | `feat(gpu/pipelines)`: the marks, the statics and the line; three one-line marks in `pipeline/host.rs` and `pipeline/blobs.rs`, the re-export in `pipeline.rs`, and the call beside `reflex::line()` in `host.rs` |
| `350fbfc9` | `fix(gpu/pipelines)`: the median's last bucket printed as a bound (`8000.0+`), not as a time |
| `140055a0` | `fix(gpu/pipelines)`: the window's fixture carries a bucket edge, and the forbidden form is a predicate proved on the stall line |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

## 6. The gate, measured

Run in `worktrees/maker-gap` on `lane/maker-gap`, one Wine process at a time, with the box's pinned
toolchain (`rustup run 1.98.1`, via `PATH`), the clang-cl xwin wrappers and the vkd3d-proton prefix
(`victory-proton/pfx`, `d3d12,d3d12core=n`), logs under the review-gates directory:

- **Build**: `cargo test --locked -p larp-gpu --target x86_64-pc-windows-msvc --no-run` → `EXIT=0`,
  `larp_gpu-8aa5663c84e8c4b7.exe` (sha256 `ef207763364ff642…`), 38.7 s incremental.
- **The fixed test, alone**: `--test-threads=1 --exact
  pipeline::make::take_tests::the_line_says_the_split_and_never_the_hex_word_the_stall_carries` →
  `running 1 test` / `1 passed; 0 failed` (`714 filtered out`), `EXIT=0`.
- **Its module**: `pipeline::make::take_tests` → `5 passed; 0 failed` (`710 filtered out`).
- **The whole suite**: `680 passed; 0 failed; 35 ignored` in 18.3 s, `EXIT=0` — master `7118393b`'s
  `675 / 0 / 35` plus this lane's five, with the ignored count unchanged.
- The docs loop: `test_docs_repo_paths`, `test_docs_links` and `check_no_game_data` pass.
  `test_docs_cli_flags` is **red on this branch and not on master**, and not from this lane:
  `docs/knowledge-base/logs/2026-12-12-lane-audio-deadline.md:274` still quotes
  `rustfmt --edition 2024 --emit stdout`, which master's `d8148d6c` already reworded. This lane
  branched from `b8e558b6`, before that fix, and is not rebased (no merges in a lane). The failure
  list holds exactly that one entry, so this record adds no flag of its own.

What is still the orchestrator's: the `--features diagnostics` build and suite (`noted` is called from
`timed` in both, and the diagnostics-only blocks in `make` are untouched — but this lane built only the
default arm), the release build, the merged-tree gate, and the run that reads the line: the same
conditions as `fourlanes-2` **with `LARP_CARD_TIMES=1`**, into an interior the blob cache holds and
`created-pipelines.bin` does not (§3's baseline needs the menu hold's windows too).

## 7. What could not be verified

- **That any of this is a take.** Every figure in §2's window is the fixture's; the instrument has not
  yet timed a pipeline in a run. Which of the six intervals holds the second at 17:03:03 (and at 17:19:36)
  is exactly what the next run has to say — §3's verdict says what to look for and what each outcome
  means.
- **The tail's own split.** `after the driver` is one interval by design; the line cannot say whether a
  1,006.7 ms tail was `manifest::note`, `release_if_unasked`'s `QUEUE`, `made.set`, `DONE`'s notify, or
  the waiter's wake. If a run puts the second there, the next step is to mark inside the tail — and that
  is a change this lane did not make, because the tail was not yet measured to be the place.
- **That `LARP_CARD_TIMES` is the run's switch of choice for this.** It is the switch the log's stage
  rows name and this run had on; an argument from consistency, not from a measurement of the line's own
  noise.
- **The 40–60 ms disagreement between the stall's age and `ms=`** (§0) is unexplained here. It is not
  needed for the split — the maker's own clocks are what the line prints — but it means the two
  waiter-side figures should not be added to or subtracted from each other without care.
- **Whether a compiled (no-entry) make behaves as the split assumes.** Its `GetCachedBlob` and `keep`
  fall in `after the driver`, not in `the driver`; a run that compiles anew (an empty blob folder) will
  show that interval large and should be read as the blob write, not as a wait.
