# Lane K — upstream `e33e369`: the stage-table sweep walks a quarter a call, before the submit lock

Imported onto `master` (`cf9b1db5`, one docs commit past `eed64679`) in its own worktree. Branch
`lane/up-stagesweep`, worktree `worktrees/up-stagesweep`. Upstream `larpcity/main` `e33e369`
("perf(gpu): sweep descriptor stage tables incrementally outside submit lock (#3986)") applied
textually clean with `-x`; the second commit is this lane's (the walk's list named so a test can read
it, a doc line under `sweep()`, and three tests), and it changes no behaviour.

| commit | what |
|---|---|
| `a23193bf` | the cherry-pick of `e33e369`, 2 files, +488/−56: `crates/larp-gpu/src/descriptor/stage.rs` (the walk, the batched retirement, three tests, one ignored benchmark) and `crates/larp-gpu/src/host.rs` (the sweep moved out of `self.submitted.lock()`, a try-lock against a second sweep, one test, one ignored benchmark). |
| `6f311510` | `test(larp-gpu)`: three tests — the idle window's exact boundary, the return to a page the cursor passed, and that both tables are in the walk's list — plus the walk's list lifted to a named `SWEEP_TARGETS` so the last of them can see it, and two sentences in `sweep()`'s doc saying a page is looked at once every four calls. No behaviour changed. |

The review (`docs/knowledge-base/2026-12-08-upstream-tip-review.md`, the MEASURE row) judged this one
only takeable after a descriptor-heavy baseline exists, because it moves descriptor retirement under
load. Nothing here has built or run: **no cargo, no test binary, no launch** — the gate and the
measurement arm below are the orchestrator's.

## What the change does

- **The walk is incremental.** `sweep_table_incremental(table, ranged, let_go, cursor, now, retired)`
  (`stage.rs:2152`) walks `ceil(allocated_pages / 4)` *allocated* pages from a per-table cursor,
  wrapping round `0..PAGES`, and stops when it has walked that many. Pages that were never made cost
  nothing and do not count toward the budget, so every allocated page is reached within one turn —
  four calls — however sparse the table is. Before, `sweep()` walked both tables whole every call.
- **The retirement is batched.** Entries are pushed into one `retired: Vec<Ended>` and stamped once
  by `Order::retire_batch` (`stage.rs:422`) at the end of the sweep, instead of one `retire` per view
  each taking `ORDER`. The `SHARED` maps (views kept by address) still push into the same batch; the
  last `Arc` of a view is now held until that call, which the diff's comment says explicitly.
- **The range index is touched only when it can be.** `ranged.remove(index)` used to run after every
  entry the sweep cleared; it now runs only when the kept view taken had a range. Read as
  equivalent: an entry's range-index row exists exactly when its kept view's `range` is `Some` — a
  making with `range: None` calls `ranged.remove` under the same entry lock (`stage.rs:1524-1527`), and
  a make that is met while made returns before inserting. So the sweep cannot leave a row behind.
- **The sweep is called before the lock.** `Host::sweep` (`host.rs:10802`) no longer takes
  `&mut submitted`; `submit` calls it after `Place::Sweep` and before `enter_submit_guard`
  (`host.rs:10860-10863`), and `execute_own` before its `enter_submit_guard` (`host.rs:10745-10747`).
  A `try_enter_sweep` flag (`host.rs:15873`) makes a second sweep, on another submitter's thread,
  skip rather than wait. The submit zones now read `Sweep` then `Lock` instead of `Lock` … `Sweep`.
- **Retirement decisions are unchanged.** What holds a view is still (a) `IDLE_FRAMES` (4) since the
  entry's last use and (b) `Order`'s rule that nothing ends whose stamp is at or above a live list's
  serial — and a list is live from its first bind to the end of its submission:
  `draw::State::tables_done` on the waited paths (`queue.rs:332`, `queue.rs:809`), and for an unwaited
  flight the list's state comes back when it is settled (`queue.rs:315-320`, `list.rs:718`); a reset
  ends it too (`draw.rs:2373`). The commit changes *when the walk looks*, not what it may take.

## What it can now delay — and what it could miss

- **The cadence on the `submit` path changed, not only the width.** `behind` is `late && flying()`,
  and it is now read *before* the settle that used to empty the line. Before, a late submission
  settled, found nothing in the air and swept; now the same submission finds flights in the air and
  takes the other branch of `should_sweep_before_submit`, `now > last_swept + SWEEP_SETTLE_MS` — so
  sweeps that ran every submission (bounded only by `stage`'s four-frame gate) now run at most every
  **`SWEEP_SETTLE_MS` = 5 s** while flights stay in the air (`host.rs:6000`).
- **Worst case per entry: four sweeps.** An entry that becomes retirable just after its page was
  walked waits for the cursor to come round: four calls, i.e. ~16 frames when nothing flies and up to
  **~20 s (4 × 5 s)** under continuous unwaited flights. The review's "up to four sweeps later" is
  that, and the 5 s leg is this lane's reading of the call site.
- **What it cannot miss.** Nothing is skipped permanently: the walk scans forward from the cursor
  through the whole table each call, and only allocated pages stop it. `SHARED` is still walked whole.
  A page, once made, is never dropped, so `alloc_count` is the table's high-water mark and the budget
  grows with it (a quarter of 1024 pages = 256 pages a call at the worst).
- **The one new freedom, and the risk to measure.** The sweep now runs while another thread is inside
  a submission, which it never did while it held the lock. Everything it touches is either try-locked
  (an entry being made is skipped, its `kept` lock held by the maker) or behind a mutex the makers
  also take (`SHARED`, `RANGED`, `RANGED_ENTRIES`, `RANGED_PLACED`, `MINES`), and the sweeping thread's
  own submission has not begun, so it names nothing yet. What it can do that it could not before is
  hand a staging slot back to the heap (`Staged::drop` → `heap.free`, `stage.rs:271`) while flights are
  in the air, at a moment no settle aligned. Descriptor lifetime under load is exactly that, and the
  arm below is what decides it.

## Tests

**Shipped by the import** (`a23193bf`), 3 passing and 2 ignored:

- `descriptor::stage::tests::sweep_incremental_cursor_sweeps_quarter_and_wraps_cleanly` — eight sparse
  pages, two a call, the batches in order, the cursor wrapping to 0 after the last page, and the range
  index emptied.
- `descriptor::stage::tests::sweep_skips_ranged_lock_when_range_none_and_batches_past_reaped_from` —
  holds `ranged` across a walk of range-less entries (so the walk must not take it), and that 40 ended
  views go through one `retire_batch` and wait as one batch while a list is live.
- `descriptor::host::tests::sweep_guard_rejects_concurrent_reentry_and_unwinds_cleanly` — the sweep
  flag: a second entry is refused rather than stalled, and a panic unwinds it.
- ignored: `benchmark_stage_incremental_sweep`, `benchmark_submit_lock_narrowing` (manual, print only).

**Added by this lane** (`6f311510`), `descriptor::stage::tests`, all on plain tables and cursors:

- `sweep_holds_an_entry_inside_its_idle_window_and_lets_it_go_after` — the window is exactly
  `used + IDLE_FRAMES >= now`: at `10 + IDLE_FRAMES` the walk leaves key, kept view and range; one
  frame later it clears all three.
- `sweep_comes_back_to_a_page_it_passed_before_its_view_was_idle` — eight pages, two a call; the view
  on page 1 is inside its window when the cursor passes it, and is still held through the three walks
  that finish the turn, then ended by the fourth: the quarter delays a retirement and neither loses
  one nor makes it early.
- `sweep_walks_both_stage_tables_by_their_own_cursor` — the list holds `TABLE`/`RANGED`/`LetGo` first
  and `PLACED_TABLE`/`RANGED_ENTRIES`/`LetGoPlaced` second, with distinct cursors.

**Their limit, stated plainly.** The wiring test pins the list, not the loop's slice: a
`for target in &SWEEP_TARGETS[..1]` would still be green (measured, below). A test of `sweep()` itself
would have to plant entries in the two global tables and would race every other test in the binary.

**Evidence without cargo** — the walk and all five tests were extracted into a standalone
`rustc --edition 2024 --test` harness (`~/.hermes/cache/scratch/stagesweep_harness/main.rs`, the shape
`lane/up-evenpace` used), with the functions copied verbatim from the file: **`5 passed; 0 failed`**
(the import's two and this lane's three). Mutations of the extracted copy, each run:

| mutation | result |
|---|---|
| the idle-window guard dropped (retire everything cleared) | the two window tests fail; the import's two stay green |
| the cursor frozen (`next_cursor` not stored) | the import's wrap test and this lane's revisit test fail |
| the budget widened to the whole table | the import's wrap test and this lane's revisit test fail |
| a table dropped from the list | **compile error** — the wiring test indexes `SWEEP_TARGETS[1]` |
| the loop truncated to `&SWEEP_TARGETS[..1]` | all green — the limit above |

This is evidence for the walk's arithmetic and for the tests, not for the crate: the harness is a
cut-down copy, and nothing here compiled `larp-gpu` itself.

## Gate command (the orchestrator's; a Windows target runs only under Wine)

The `larp-gpu` lib suite under the vkd3d-proton prefix, serial:

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/up-stagesweep
export PATH="$HOME/.cargo/bin:$PATH"
export CC_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export CXX_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export AR_x86_64_pc_windows_msvc=llvm-lib
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
X="$HOME/.cache/cargo-xwin/xwin"
export LIB="$X/crt/lib/x86_64;$X/sdk/lib/ucrt/x86_64;$X/sdk/lib/um/x86_64"
WINEPREFIX=/home/manse/A.Projects/GTA6-Emulation/victory-proton/pfx \
WINEDLLOVERRIDES='d3d12,d3d12core=n' WINEDEBUG=-all \
MESA_VK_DEVICE_SELECT=1002:747e DRI_PRIME=1 VKD3D_CONFIG=ignore_shared_fence \
MESA_SHADER_CACHE_DIR=/home/manse/A.Projects/GTA6-Emulation/mesa-cache \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
    --target x86_64-pc-windows-msvc -- --test-threads=1
```

**Pass shape:** master's serial total **+ 3 passed** (this branch's tests) and **+ 2 ignored** (the
two benchmarks), the same failure names as master, 0 failed. A `0 filtered out` beside a pass is a
filter failure, not green. Focused — the stage module's five that run (the import's two, this lane's
three) and the host sweep test:

```sh
… cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1 \
  descriptor::stage::tests:: descriptor::host::tests::sweep_guard_
```

Expected `6 passed; 0 failed` with one ignored (`benchmark_stage_incremental_sweep`).

## The measurement arm — a long session

One session of at least 40 minutes, RT on, FG off, the descriptor-heavy scene the baseline used, no
input for the stretches compared, everything else at the reference settings; and the **baseline run
of `cf9b1db5` itself** on the same scene, because the review takes this commit only against a
descriptor-heavy baseline and because every figure below is a comparison, not an absolute.

Read from `play.log`, in the first 20 minutes and the last 20 minutes of the session:

- **The 5 s window's p99 and its longest.** The layer writes, every 5 s,
  `times between presents over N frames: shortest … 95th percentile …, 99th percentile …, longest …;
  change from one to the next: median …, 95th percentile …, largest …`
  (`Meter::intervals_line`, `host.rs:14647`, printed on the 5 s tick at `host.rs:14890`). 240 windows
  per 20 minutes. Report the per-window p99 and the per-window longest as distributions and pairwise
  against the baseline, first window set against last window set — **a p99 or a longest that grows
  with session length is this arm's failure**, and is also what a retirement that never happens
  (the table filling with views whose slots never come back) would look like.
- **The descriptor counters.** In a `diagnostics` build, the per-second
  `staged views per frame: … let go N kept views of table entries and N kept by address (idle 4
  frames, or cleared); now N kept views of table entries (N with a range), N kept by address (N with a
  range), N of N staging slots handed out (N given back)` (`stage::line`, `host.rs:14814`). The two
  numbers that must not drift from the baseline are **`now … kept views of table entries`** (a level
  that climbs with session time is the miss this change risks) and **`staging slots handed out /
  given back`** (a gap that grows is slots the sweep is not returning). `let go` should stay of the
  same order as the baseline, not collapse.
- **Memory.** RSS from `memory: process N MB private and resident; host copies of title memory …
  placed textures kept …` (`shadow.rs:1693`) and VRAM from `  card memory, the system's count: the
  card's own in use N MB of a budget of N MB …` (`host.rs:2203`), sampled over both windows. Flat
  across the session is the pass; a slow climb in either is the failure, and for this change the VRAM
  climb is the more likely of the two (a kept view holds its host resource).
- **Any descriptor fault.** No `device removal` line, no vkd3d-proton fault report on exit
  (`VKD3D_CONFIG` fault reporting), exit code 0, and — the review's phrase — **no "a view was made
  where none was"**: this tree has no log line of that name, so the observables are the counters above
  (a view answered after it ended shows as `moved`/`cleared at the event`/`named by its words` moving
  where the baseline's did not), a debug build's `debug_assert!(live.serial() != 0, "a staged view
  taken for a list not live")` aborting, and the eye on the picture.
- **The window's own cost.** `Meter` splits each submission into stages; `submit: sweep` should stay
  short of `submit: the submission lock` in the trace, which is the whole point of the move, and the
  `settles for the sweep (at least N ms apart): N a frame, N ms a frame` in the diagnostics settle
  line (`host.rs:7376`) is the settle the old call site needed and this one does not: it should be
  rare or zero where the baseline had one every 5 s.

## Unverified

- **No compile of `larp-gpu`, no test binary, no run.** The cherry-pick was read hunk by hunk against
  this tree's `stage.rs`/`host.rs`; the walk and the tests were exercised only as the standalone
  extraction above. `rustfmt` was not run (no cargo), so the added lines are hand-wrapped to the
  file's width.
- **The cadence claim** (`behind` read before the settle) is read from the call sites, not measured;
  the counters in the arm above are what would show it.
- **Whether the sweep ever actually runs with flights in the air at this title's frame shape** is
  unknown: `flying()` counts `Late::Run` entries, and with frame generation off and every present
  waited for, the line may be empty at every submission — in which case this change's cadence leg is
  inert here and only the quarter-per-call walk is live.

## Risk

- **Descriptor lifetime under load** is the risk the review named, and the arm is the judge. A slot
  given back early shows as a fault at a descriptor heap address, or as corruption; both are
  intermittent, and one clean run is weak evidence.
- **Up to 20 s to retire** a view under continuous unwaited flights. Nothing here reads that delay as
  wrong (the holds are unchanged), but a scene that allocates staging slots faster than a quarter of
  the table per 5 s would see `staging slots handed out` climb where the baseline was flat — that is
  the counter to watch, not the frame time.
- **The `ranged.remove` condition** is a behaviour change in the diff even though the read above says
  it is equivalent; if a path ever leaves a range row without a kept view, this sweep will no longer
  clean it, where the old one would.
- **Two submitter threads** now sweep concurrently; the loser skips, so on a frame with both a
  present copy and an execute in flight the sweep rate is halved again. The counters would show it as
  a slower `let go` rate, not as a fault.

## The verifier's round (2026-12-10)

Verdict PASS WITH NOTES; fidelity exact (body-identical cherry-pick, no adaptation), no blocker. It
corrected the *reason* the change is safe, which matters for reading the run:

- **The staging slot was never gated by the submit lock.** `Staged::drop` (`stage.rs:268-277`)
  returns a slot under `Order::ready` (`stage.rs:436-446`) alone, and the present-copy path never
  settled. What the move really changes: the sweep now runs concurrently with another thread's
  submission machinery (try-locks and leaf mutexes only; lock order `e.kept -> RANGED` preserved,
  no inversion found), and it can now take the idle retire gate (`reg_count == 0`,
  `host.rs:220-226`), so sweep drops can be inline on the submitting thread instead of deferred to
  RETIRED. `ORDER` is the lock that serialises retirement against `Live::begin/end` - the actual
  safety mechanism - and the note should name it.
- **`ranged.remove` conditional is equivalent today**: the row and the entry's held view are
  created and removed under the same entry lock, and every other key-clearing path leaves the row
  for the sweep; a failed `held.try_lock` leaves `used != 0`, so nothing is skipped permanently.
- **The three added tests are weaker than the commit message reads**: test 1 is a regression pin
  (it passes on master's semantics), test 2 is the only true discriminator (its "fourth walk"
  comment is off by one), and test 3 pins the array, not the loop (`&SWEEP_TARGETS[..1]` stays
  green). Also, if the `ranged` conditional regresses, `sweep_skips_ranged_lock_...` deadlocks
  rather than fails - under `--test-threads=1` that reads as a hang.
- **Cost**: at a full 1024-page high-water mark the sweep walks 256 pages x 4096 entries (~1M
  `used` loads) per call on the submitting/presenting thread - outside the submit lock now, but
  still on that thread's path.
- **The arm, sharpened**: add the counters that react first to a slow handback - `made at a single
  slot (no staging slot)` and the `refused` block (`stage.rs:2539-2552`) - read the in-use staging
  figure as `next - free.len()`, not `back`, and **record `flying()`**: `!behind` is true for every
  non-late submission (`host.rs:1203`), so the 5 s cadence leg only ever bites the late path, and
  if the line is never in the air the run tests only the quarter-per-call walk.
