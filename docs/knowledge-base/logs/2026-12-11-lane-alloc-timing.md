# Lane alloc-timing — the host calls both multi-second stalls share, named

Branch `lane/alloc-timing`, worktree `worktrees/alloc-timing`, from `master`
`ac69dbf4`. Brief: `run-dirs/fleet/queue-2026-12-11-stutter.md` (L2); evidence:
`run-dirs/fleet/2026-12-11-mips-preludes-dig.md` (the 958 ms `mips`, the 872 ms
`preludes`, and Wine's memory-map lock ruled out by `vmcalls`).

Nothing was launched, no Windows test binary was run from this lane, no game
data is in any commit (`python3 -I scripts/check_no_game_data.py` clean).

## Commits

| commit | what |
|---|---|
| `5779ce1c` | `test(gpu/alloc)`: six tests and `mod cardcalls`, no production change (the measured RED) |
| `56ff3229` | the counter, the two helpers, `allocators::open`'s two timings, 33 call sites, the line |
| (this file) | the lane's record |

## The intentional RED

Measured on `5779ce1c` alone, `cargo check --locked -p larp-gpu --tests
--target x86_64-pc-windows-msvc`: **63 errors**, no test compiled or ran.

- 26 × E0433 cannot find type `Call` (every `Call::X` in the tests);
- 7 × `KINDS`, 4 × `SLOW_US`, 4 × `timed`, 4 × `text`, 4 × `take_calls`,
  4 × `counted`, 3 × `take_longest`, 3 × `set_on_for_test`, 2 × `reset_for_test`,
  2 × `on` (E0425);
- one warning: unused `super::*`, which is the RED's own shape (nothing
  resolved to import).

## What it measures

Four calls at the host boundary, counted by kind in every build and printed
behind the frame line with `LARP_CARD_TIMES`:

| row | the call | sites |
|---|---|---|
| `allocators::open` | the whole hand-out: the claim of one of the thread's allocators, a taking from the reset pool (or a `CreateCommandAllocator`), and the `Reset` of the list onto it | inside `allocators::open`, so all 3 call sites (`host.rs:8067`, `:8361`, `:12275`) |
| `list.Reset (inside an open)` | the `ID3D12GraphicsCommandList::Reset` alone | the same |
| `list.Close` | every host list's close | 18 sites in `host.rs` |
| `ExecuteCommandLists` | every submission on a raw host queue (`self.queues[..]`, `self.copy_queue`) | 15 sites in `host.rs` |

`open` and its `Reset` are **not** added together: an open of 958 ms with a
0.4 ms reset is the claim, the pool and the locks, not the call into the
driver. The rows are printed in that order for exactly that reading, and
**corrected 2026-12-11** (lane `instrument-fixes`, finding B) the line's
totals enforce it: they are the rows without `list.Reset`, which the headline
says in its own words (`list.Reset left out of both (an open's figures contain
it)`). As first printed the totals added every row, so one driver-blocked
reset was charged twice and one blocked open read as "2 slow"; the rows of a
line now add up to its totals.

The line (pure formatter, one call site a second, beside the stage rows at
`host.rs:15164`) reads, from the host harness below (**corrected 2026-12-11**:
these are the formatter's output for the figures named, illustrative and not a
run's — the first cut's samples came from no code path and one of them, `1.0`
opens beside `35.0` resets, cannot arise, since a reset is at most one per
open):

```
the host calls on our lists and queues (LARP_CARD_TIMES), per frame over 60 frames, to frame 101930: 1.8 calls, 1.00 ms a frame, list.Reset left out of both (an open's figures contain it); 0 slow of 108 calls at 10 ms or more (0.00 ms a frame), the longest 0.7 ms (list.Close); allocators::open 0.6 calls 0.40 ms, list.Reset (inside an open) 0.6 calls 0.30 ms, list.Close 0.6 calls 0.20 ms, ExecuteCommandLists 0.6 calls 0.40 ms
```

and, with one 960 ms open in the window and the 958.3 ms reset inside it:

```
... per frame over 1 frames, to frame 26408: 36.0 calls, 960.70 ms a frame, list.Reset left out of both (an open's figures contain it); 1 slow of 36 calls at 10 ms or more (960.00 ms a frame), the longest 960.0 ms (allocators::open); allocators::open 1.0 calls 960.00 ms, 1 slow, list.Reset (inside an open) 1.0 calls 958.30 ms, 1 slow, list.Close 35.0 calls 0.70 ms
```

One blocked reset is one slow call: the reset's row still says what it cost,
inside the open whose figures already contain it.

Decisions taken in the shape, each with the reason it has to be that way:

- **A table beside the stage rows, not stages.** `submitzones`' stages are the
  submission-lock holder's and are summed only inside a submission
  (`HOLDING`, `submitzones.rs:397-427`). These calls are made by the sends
  that run *ahead* of a submission (`small_list`, `object_send`,
  `copy_send_refs`), by a drain under a held part, and by the title's own
  threads; four `part()` calls would have charged nothing in most of those and
  would have mixed the counter into the switch's accounting. The counters are
  global and blind to all of that.
- **Every call counted, not only the slow ones.** A quiet second says
  `0 slow of 140 calls at 10 ms or more` — that is the measurement the
  decision rule needs ("the counter shows nothing" has to be distinguishable
  from "the counter was not running").
- **10 ms bar, `>=`.** As `vmcalls` has it (`SLOW_US`), and the test asserts a
  call *at* the bar is slow and one microsecond under it is not.
- **The longest call of the window**, with its kind, over *all* calls, not
  only the slow ones: in a stall-free second "the longest 0.3 ms
  (list.Close)" is the same measurement, and a 958 ms call cannot hide under
  the bar.
- **A call is charged whether it succeeds or fails** (`timed` wraps the call,
  not its `Ok`; the test drives an `Err` and an `Ok` and counts both).

## What it costs

- Switch off: one atomic load per call (`crate::cardzones::times()` reads its
  `OnceLock`) and nothing else — no clock read, no counter touched. The
  texsend lane's rule, matched: its `add` returns before touching an atomic
  too, and its two relaxed loads per send are here one load per call.
- Switch on: two `Instant::now()` reads and four relaxed adds per call; ~50-110
  calls a frame across all threads in a submission-heavy second.
  (**Corrected 2026-12-11**, findings C and D: the four adds and the longest
  are one charge under the window's mutex, `cardcalls::WINDOW`, taken after the
  clock has been read and the call has returned, and once a second for the
  take. A call therefore pays one uncontended lock turn on the timed path
  instead of four independent atomics; nothing else changed, and with the
  switch off nothing is touched.)
- The formatter is pure and runs once a second; `line()` returns before it
  reads a counter when the switch is off.

## `allocators.rs:219-231` against the module doc at :19-21

**Yes, `open` can hand out an allocator whose command list is still on the
card.** Read, not measured; no behaviour was changed.

The doc's rule (`allocators.rs:19-21`): *"The lists the card may still run
hold their leases, and only those: that is what keeps an allocator from being
reset under them, whichever thread recorded, submitted or landed them."* That
is true of the one `ID3D12CommandAllocator::Reset` the pool makes — `free`
(`:109-118`) is reached only from `Lease::drop` (`:93`) and `Taken::let_go`
(`:161`) where `leases == 0`, and an in-flight list holds its lease until its
flight lands (`keep_small`/`keep_copy`/`HostList::open_side` keep it in their
own tables). So the allocator is never *reset* under a list the card may run.

`claim` (`:219-231`) asks a different question, and only that one:

```rust
fn claim(pooled: &Pooled, frame: u64) -> bool {
    let mut state = lock(pooled);
    if state.recording {
        return false;
    }
    state.recording = true;
    state.leases += 1;
    ...
}
```

`recording` is the flag `Lease::closed` (`:79-83`) clears — and `closed()` is
called at *close* time, not at landing: `keep_small` (`host.rs:518-521`) calls
`lease.closed()` on the line before it parks `(number, Some(lease), list)` in
`SMALL_LISTS`, i.e. **after** `ExecuteCommandLists`, with the flight still in
the air. The allocator stays in `TAKEN.by_kind` (`taken == true`), so the next
`open` on that thread finds it with `claim` true and resets a *different*
list onto it (`open_with:195`, `open:262-270`).

The path inside one submission: `mips_send` submits its small list and keeps
it (`host.rs:8910`); the same submission's `preludes` then calls `sync_list` →
`small_list()` → `open` (`host.rs:8082` → `:8067`), which is the same thread,
the same frame and the same `kind`, with `FINISHED` not yet past that
submission's number. The prelude list is therefore reset onto the allocator the
mip list was recorded on, while the card may still be reading it.

So: the doc's promise holds for the pool's own `Reset` and says nothing about
the reuse a `list.Reset(allocator)` performs, which is the same memory.
Whether vkd3d-proton rejects that, serializes it (waits for the flight), or
quietly allocates past it is exactly what the new counter distinguishes: an
`allocators::open` row of ~1 s with a `list.Reset` row of ~1 s is the driver's
call waiting; the same open with a near-zero reset is the claim, the two
`Mutex`es (`Pooled::state`, `FREE`) or a `CreateCommandAllocator`.

The same double duty appears in `Lease::closed`'s doc ("The list was closed:
the allocator may take another list", `:78`) — which is what the code does, and
is not the same statement as "the allocator is free to be reused".

## Gate

Exact commands, from the worktree root with the AGENTS.md `xwin` environment
and `CARGO_BUILD_JOBS=1 nice -n 19`:

```
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --features diagnostics
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics
```

All four: clean, no warnings (11.49 s, 12.91 s, 11.13 s, 13.83 s; the target
directory was warm after the RED's cold build, 8 min 27 s).

Docs/backstops, from the worktree: `python3 -I scripts/check_no_game_data.py`
exit 0.

**The tests off the Wine gate.** A host harness of the module's own code —
`Call`, the counters, `timed`/`counted`, the switch and `text`, with
`cardzones::times()` stubbed false and the D3D12-only `execute` and the
`tracing`-only `line` left out — compiled with `rustc --edition 2021 --test`
and run serially, twice in a row: **6 passed, 0 failed**, both runs. The
test bodies are the module's, verbatim. The two printed lines above come from
the same harness, so the formatter's output is evidence and not a claim.

## Tests

- `text_names_every_call_the_total_the_slow_ones_and_the_longest` — the
  formatter: the switch's name, the frames and the frame, the per-frame call
  and millisecond totals, `1 slow of 2280 calls at 10 ms or more`, the longest
  with its kind, and one row per kind that was called at its own figures.
  (**Corrected 2026-12-11**, finding B: the totals no longer add the nested
  `list.Reset`, so this test's figures are `37.0 calls, 1.70 ms` and `1 slow
  of 2220 calls` for a window of 2,280 calls with 60 resets among them; the
  rule has its own test,
  `the_totals_leave_out_the_reset_an_open_already_contains`, in
  `docs/knowledge-base/logs/2026-12-11-lane-instrument-fixes.md`.)
- `text_names_the_slow_call_of_a_kind_and_the_bar_it_crossed` — the stall's
  case: a 958.3 ms open is `allocators::open … 958.30 ms, 1 slow`, `1 slow of
  36`, and `the longest 958.3 ms (allocators::open)`; a kind with no call has
  no row.
- `text_is_empty_when_no_call_was_made` — no calls, no line; a stale
  microsecond figure with no call behind it is not a window either.
- `every_call_is_counted_and_a_call_at_the_bar_is_slow` — the counter: every
  call in its kind's calls and microseconds, exactly the call *at* `SLOW_US`
  and the one over it in the slow ones, the microseconds of those, and the
  longest call with its kind.
- `a_call_is_counted_whether_it_succeeds_or_fails` — `Ok` and `Err` both
  charged; the value passes through.
- `nothing_is_counted_while_the_switch_is_off` — with the switch forced off
  the call is still made and its value given, the counters stay zero and no
  line prints; with it on the same call lands and the line names it.

The `host.rs` and `allocators.rs` work sites have no host test: there is no
`Host` without a D3D12 device, so a mutant that deletes one `close(`/`execute(`
wrapper is caught by reading the diff or by a run, not by a test. Said plainly.

## What it does not cover (named, so the next reader does not read a zero as a fact)

- The two `Reset`s of a **devoted** allocator in the bottom-of-pipe writes
  (`host.rs:9948`, `:10403`: `allocator.Reset()` + `list.Reset(&allocator,
  None)`) — not the pool's, and not instrumented.
- `crates/larp-gpu/src/dlssfg.rs:1348`, `:1379`: frame generation's own two
  lists, off the stall path.
- `CreateCommandList1`/`CreateCommandList` (`allocators::closed_list`,
  `allocators::create`), `Host::signal`'s `Signal`, and the queue `Wait`.
  `Signal` is the next candidate on this axis if `ExecuteCommandLists` is fast
  and the submission still blocks.
- The counters are global, not per-submission or per-thread: a slow call from
  another thread inside the same second lands in the same line. The kind's row
  and the frame number are what separates them, coarsely.

## What I could not verify

- The tests' GREEN under Wine — the orchestrator's.
- That the counter's line reaches a release log at the cadence expected: it is
  a `tracing::info!` beside `submitzones::line`'s, which the 2026-12-11 run
  printed, so the shape is proven, not this line.
- Whether vkd3d-proton blocks, rejects or works around the in-flight reuse
  above: that is the run's question.
- Nothing was measured about the stalls themselves — this lane adds no
  evidence to the 958/872 ms figures.

## For the next run

Release candidate at this branch's HEAD merged into master, the owner's save,
the car entry that produced frame 26408/26757, `LARP_STALL_S=1
LARP_CARD_TIMES=1`, nothing else changed. Read, in this order:

1. the stall line's part (`/ send`, `/ slots`, `/ trim` once L1 lands) and the
   stage row for the second it names;
2. the cardcalls line for that second, by kind.

The decision rule:

- **`allocators::open` ≥ 100 ms in that second names the allocator.** Then
  the `list.Reset (inside an open)` row decides where: ≥ 100 ms too → the
  driver's `Reset` blocked on an allocator the card was still reading (the
  `claim` path above); a small reset with a large open → the claim, the reset
  pool's two mutexes, or a `CreateCommandAllocator` on the way in.
- **`list.Close` or `ExecuteCommandLists` carry it** → the queue's own call is
  the stall; the next arm is `Host::signal` and vkd3d-proton's
  `ExecuteCommandLists`.
- **`0 slow of N` (or no line: no call) in that second** → none of these four
  calls is the stall, and the seconds are inside vkd3d-proton's own work for
  the submission or outside the window; the next arm is
  `LARP_KEPT_MIPS_MB=1024` for the trim path (dig action 5), with L1's
  `/ send`, `/ slots` and `/ trim` rows carrying the rest.

## Pending

- L1's six parts (`/ trim`, `/ send`, `/ slots`, `/ lists`, `/ layouts`,
  `/ copyback`) are the stage half of the same read; this lane's rows are the
  call half, and the two are meant to be read together.
- The `claim` finding is a fix direction (defer a claim until the allocator's
  `FINISHED` flight has landed, or keep one spare per thread), not this lane's:
  it needs the measured `Reset` first.
