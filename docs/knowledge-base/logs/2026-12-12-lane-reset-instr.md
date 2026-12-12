# Lane reset-instr — which pool a slow open came from, and the reset we only asked for

Branch `lane/reset-instr`, worktree `worktrees/reset-instr`, from master `b8e558b6`. Brief: the six slow
`list.Reset` calls of the fourlanes-2 run are our open onto an empty vkd3d pool
(`run-dirs/fleet/2026-12-12-reset-skip-dig.md` §0–§3), and the layer cannot say whether vkd3d skipped the
pool's reset (hypothesis A) or the call paged in (hypothesis B) — the two are one answer, `S_OK`, and one
`elapsed`. So this lane adds the signal the release build can print, and stops the line claiming a reset
it may not have got. **No behaviour change**: the policy, the order of `choose`, every reset and every
count that decides something are as they were.

Nothing was built, no test binary was run, no Wine and no launcher: a game unit is live and the brief
forbids it. That is stated where it matters below — the tests are written, not run.

## The commit

| commit | what |
|---|---|
| `feat(gpu/instruments)` | the slow open named with the path it took and the window's slow opens split by path (`cardcalls`); `the longest open onto a pool we believed clean` in the allocators line; the reset figure named as *asked for* in the code, the docs and both lines; and the start line naming `VKD3D_DEBUG=err` as the other detector |

This record is in that commit with the change.

## The RED — what fails on `b8e558b6`, and how it was established

The brief asks for the red first. **It was not executed**: a build or a test binary is forbidden while a
unit is live, so the red below is read off master's code and master's printed strings, not off a run of
the harness. Each line names the assertion, the test it is in, and what master does instead.

1. `crates/larp-gpu/src/cardcalls.rs`, `a_slow_open_is_named_with_the_path_it_took`: asserts the line
   contains `the longest 10.5 ms (allocators::open), from an allocator whose lists had all landed` and
   `; of the slow opens: 1 from an allocator whose lists had all landed`. On master the slow call is
   named with the object and the thread only (`cardcalls.rs:583-591`) and no window field counts slow
   opens by anything — the string does not exist, so the first `contains` fails.
2. `crates/larp-gpu/src/cardcalls.rs`, `the_slow_opens_are_split_by_the_paths_they_took`: asserts
   `window.slow_opens == [2, 1, 0, 0]` and the split in the policy's order. `Window` has no such field on
   master, so this does not compile against it — the red here is a build failure, which is still a red.
3. `crates/larp-gpu/src/allocators.rs`,
   `a_clean_open_under_the_bar_is_no_figure_and_over_it_names_its_ms_allocator_and_frame`: asserts
   `clean_figure(&Wait { count: 3, us: 587_900, at: 0x996b_330, out: 0, copy: false, frame: 75_392 })` reads
   `587.9 ms, on the direct allocator 0x996b330, at frame 75392` and that `Wait::NONE` reads `none`.
   `clean_figure`, `Wait::NONE` and the `frame` field do not exist on master; the allocators line has no
   landed figure at all. Build failure again.
4. `crates/larp-gpu/src/allocators.rs`, `every_path_of_an_open_has_a_place_and_a_name_of_its_own`:
   asserts each of the four `Where` variants has a distinct `place()` and a distinct `said()`.
   `Where` is private with no methods on master — build failure.
5. `crates/larp-gpu/src/allocators.rs`,
   `the_shared_paths_figure_names_the_frame_as_well_as_its_lists_out`: asserts
   `12.4 ms, on the copy allocator 0x7f2c00401230 with 2 of its lists out, at frame 26408`. Master's
   inline formatter stops at `… with 2 of its lists out` (`allocators.rs:1764-1773`), so the `starts/eq`
   fails on the frame clause.

## Was there a cheap honest check that tells a skip from a success?

**No, and this lane did not find one.** What was considered, and what it costs:

| candidate | what it would tell | why it is not that check |
|---|---|---|
| a readback of the allocator's state | whether the reset was made | none exists: vkd3d keeps it in its own bookkeeping (`internal_refcount`, `command.c:2949-2963`), and the app-visible surface (`SetPrivateData`/`GetPrivateData`, `GetDevice`, `QueryInterface`) exposes nothing of it (the dig's §3) |
| vkd3d's own `ERR` ("There are still N pending command lists …") | exactly hypothesis A, per event, with a vkd3d-authored line | it needs `VKD3D_DEBUG=err` in the run's environment (no rebuild) and it prints to a channel that was **off** for the whole 2026-12-12 run; `start()` now says so at the top of every run |
| a major-fault delta across the call (`/proc/self/stat` field 12) | separates a driver wait from a page-in — i.e. A from B | the honest discriminator, but not cheap in this brief's sense: a 10–20 ms sampler thread publishing `MAJFLT` (~1 % of a core, ~50–100 proc reads a second) plus two relaxed loads per slow call, and it is a build of our crate. The dig's §4 prices it; this lane did not build it |
| the probe the dig calls (d2): open one of our closed lists on the pool on the lander, close it, drop its lease | whether *that* pool was empty, by paying the allocation on a thread the frame is not waiting on | it is a fix, not a check: it changes what a run does (an extra open and close per pool reuse, and the lander can block on a page-in). Not this lane's contract |
| "count only an `S_OK` with no allocation" | the thing itself | there is no allocation to observe — the allocation is inside vkd3d's `list.Reset`, and we cannot see the `VkCommandBuffer` it took. Timing is the only proxy, which is what the landed figure is |

So the honest fix is the wording and the doc, and the figure is *resets asked*: the land is that
`reset_if_safe`'s `dirty = false` says "asked for", not "the pool is empty", and the evidence a reader is
pointed at is the landed open's own time.

## What changed, in five sentences

1. `Where` is `pub(crate)` and gained `place()` (0–3, the policy's order), `PLACES` (4) and `said()`
   (`an allocator whose lists had all landed`, `… taken for the open`, `… whose lists may still be on the
   card`, `… taken past the ceiling`). `open_with` hands its `Where` back instead of consuming it, so the
   caller can publish it.
2. `allocators::open` puts that `Where` in a `Cell<Option<Where>>` for `cardcalls::timed_open`, which reads
   it when the call is made. `counted` then (a) keeps the path on the window's slow call — the path
   survives the reset speaking for its open — and (b) adds one to `Window::slow_opens[path.place()]` for a
   slow open. The line names the path after the object (`from an allocator whose …`) and prints the
   split (`; of the slow opens: 2 from …, 1 from …`).
3. The allocators line gains its last clause: `the longest open onto a pool we believed clean`, with the
   ms, the allocator, the frame and how many of the window's landed opens were over 1 ms, followed by
   what it means (`expected under 1 ms … the figure for a reset that was asked for and not made`).
4. That figure reuses the record that existed only for `Where::Shared`: one `Wait` type, one more field
   (`frame`), and a `Waits { shared, landed }` under the same two statics and the same two locks —
   no new lock, no new static pair, no second timer call site. `note_clean` returns before touching a
   lock when the open is under `CLEAN_BAR_US` (1 ms), so the steady state costs one compare.
5. The reset figure is *asked for* everywhere it is named (`log`'s `resets asked (vkd3d answers S_OK to a
   skip)`, the `COUNTS` doc, the module doc's new "what the layer cannot see" section, `reset_if_safe`'s
   doc, `State::dirty`'s doc and the reader's guidance on the line), and `allocators::start()` prints one
   INFO line at device creation naming vkd3d's own `ERR` channel and `VKD3D_DEBUG=err` as the other
   detector — with the dig's measurement that this run's channel was silent (0 `:vkd3d-proton:` lines in
   51 minutes), so its silence proves nothing.

## What the line reads after the change

The shape, with the dig's #3 figures (587.9 ms, allocator `0x996b330`, thread 588 `"title: presents"`,
the dig's frame column 75,392) plugged into the formatters the tests drive — **computed from the code and
the test data, not read from a run**:

```
… 1 of 11471 calls at 10 ms or more …, the longest 587.9 ms (list.Reset (inside an open)), on the direct
allocator 0x996b330, from an allocator whose lists had all landed, made by thread 588 "title: presents",
the submission lock's holder; of the slow opens: 1 from an allocator whose lists had all landed;
allocators::open … calls …, 1 slow, list.Reset (inside an open) … calls …, 1 slow, list.Close …
```

and the allocators line's new tail:

```
… the longest open onto one whose lists may still be on the card none; 0 of them so far; the longest open
onto a pool we believed clean 587.9 ms, on the direct allocator 0x996b330, at frame 75392 (3 of the
window's opens onto one over 1 ms) — expected under 1 ms, because a pool that was reset hands the list a
command buffer out of it and asks the driver for nothing, so an open onto one at or over the bar is the
figure for a reset that was asked for and not made (vkd3d-proton answers S_OK to a skip, and this build
cannot tell the two answers apart)
```

and the start line, once, at INFO, unswitched:

```
command allocators: a pool's reset is asked for and the answer is checked for failure only — vkd3d-proton
returns S_OK without resetting a pool one of its submissions still references, so a skip and a success
are the same answer in this build. The other detector is vkd3d's own error channel (VKD3D_DEBUG=err, no
rebuild), and the next run sets it: the 2026-12-12 run logged 0 `:vkd3d-proton:` lines in 51 minutes, so
the absence of its warning proves nothing. What this build can print is `the longest open onto a pool we
believed clean` (LARP_CARD_TIMES; a landed open at or over 1 ms is an open the pool had no command buffer
to give back to — evidence of a skip or a page-in, and no figure here separates the two).
```

## Cost

- With `LARP_CARD_TIMES` off: nothing new is read. `open_with` evaluates `cardzones::times()` once (it
  did, for `Shared`) and `matches!`; `note_clean` is never reached. `start()` prints once at startup.
- With it on: two clock reads per **landed** open, which is new — the landed path is the steady state
  (~300 opens a frame), so ~600 extra `now_us` calls a frame, the same call the meter already makes twice
  per open. A landed open under 1 ms takes no lock and no atomic after that. Over the bar it takes the two
  `WAITS` locks a share takes, which is the rare case by construction.
- No allocation on the open path: the path is a `Cell<Option<Where>>` (one enum, `Copy`), the tally is
  four `u64`s in a window that already exists, and the new text allocates only inside the once-a-second
  formatter.
- No new lock: `Waits` is behind the same `WAITS`/`WAITS_RUN` statics, taken once each per line.

## Limits — what this still cannot say

- **A landed open at or over 1 ms is evidence, not proof.** It says the timed region (`list.Reset` onto a
  pool we believed clean) paid something a reset pool should not have to pay. Two mechanisms produce it
  and this line cannot tell them apart: vkd3d answered `S_OK` without resetting (hypothesis A:
  `internal_refcount > 1`, `command.c:2949-2963`), or the call touched cold pages (hypothesis B: 5.55 GB
  swapped, 4.4 M major faults in the dig). **It does not choose A over B**, and nothing here measures a
  major-fault delta across the call.
- The dig's own counter-argument stands against reading the figure as A: the run's longest host call was a
  `list.Close` of 757.7 ms that allocates nothing at all, and the reset path is enriched only ~2.2× over
  `Close`. A landed figure that is small in a run where `Close` is still 700 ms points at the OS, not at
  the pool.
- The window's split is of the **slow** opens (≥ 10 ms, `SLOW_US`), while the landed figure's bar is 1 ms.
  A second with a 0.4 ms landed open is `none` in the landed figure and not a slow call anywhere; that is
  the intent (the figure is quiet when the policy works), but the two figures are not the same population.
- `none` is a measurement only of the window it printed in: a run needs several to make "the figure is 0
  over hours" a claim.
- The `Where` a slow open came from is the path the **policy** chose, not a fact about the pool: a
  `Landed` open claims the pool was reset at its landing, which is exactly the belief the reset figure
  exists to test.
- The path is published for the `open` that resets a list onto an allocator. `allocators::create` (a list
  made open) also goes through `open_with` and drops the path — it makes a `CreateCommandList`, not a
  `Reset`, so no slow-call path is lost.
- `start()` says `VKD3D_DEBUG=err` is the other detector; it cannot check whether the variable is set, and
  it does not read the channel. If the next run's log carries no `:vkd3d-proton:` line, that is still not
  evidence either way.
- Nothing here trims the six slow calls. Whatever moves the landed figure is the next lane (the dig's §5:
  give-back slack, a warm on the lander, or memory) — and under hypothesis B none of the allocator shapes
  helps.

## Gates run from this lane

- `python3 -I scripts/check_no_game_data.py` → exit 0.
- `python3 -I tests/test_docs_repo_paths.py` → 3 tests, OK.
- `python3 -I tests/test_docs_links.py` → 7 tests, OK.
- `rustfmt --edition 2024 --check` on the three touched files parses them (no syntax errors); the
  formatting diffs it reports are the tree's pre-existing ones, so nothing was reformatted.
- **Not run, and the gate that must**: `cargo check --locked -p larp --target x86_64-pc-windows-msvc
  --tests` (and again with `--features diagnostics`), for the three edits that are not pure — the new
  `open_with` return type, `timed_open`'s fifth parameter, and `allocators::start()`'s call site in
  `host.rs`. Then the Wine gate for the new tests: `larp-gpu`'s suite is the one that must pass, with
  `Where::PLACES`, `clean_figure`, `wait_figure` and the two `cardcalls` tests among them.
