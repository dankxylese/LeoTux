# Lane cardcalls-slow-naming — the slow host call, counted once and named

Branch `lane/cardcalls-slow-naming`, worktree `worktrees/cardcalls-slow-naming`, from master
`d5103f1a`. Brief: the `LARP_CARD_TIMES` host-call meter (`crates/larp-gpu/src/cardcalls.rs`) hid
the three calls a stall is most likely inside — `list.Reset`, the `allocators::open` that contains
it, and (by not naming) `list.Close` and `ExecuteCommandLists` — so one run said, in one second,
`framewaits` 1,061 ms and `0 slow of 13,968 calls at 10 ms or more`. The two digs behind that
(`run-dirs/fleet/2026-12-12-submitpath-quadratic-dig.md`, `run-dirs/fleet/2026-12-12-ecl-dig.md`
for `ExecuteCommandLists`) tie every `copyback` outlier to a 390-1,466 ms `list.Reset` in the same
second.

Nothing here changes what a run does, and nothing prints without `LARP_CARD_TIMES`: the three
additions are a bucket and a count (`list.Reset`, and the open that contains it, counted once), the
identity of the slow call with its thread, and the call in flight named on `LARP_STALL_S`'s line.
With the switch off a call still costs one atomic load: every timer returns into `f` before it
reaches a clock, a counter or the flight table.

Nothing was launched, no Windows test binary was run and no game data is anywhere in this change
(`python3 -I scripts/check_no_game_data.py` clean). `docs/knowledge-base/TODO.md`, the work register
and the tracker are untouched; nothing merged, pushed or rewritten.

## The commit

| commit | what |
|---|---|
| `feat(gpu/instruments)` | `list.Reset` in the totals (one wait, one slow call), the slow call named with its allocator/list/queue and its thread, and the stall line naming the call in flight |

This record is in that commit with the change: the brief asks for one, and the files it names are
the files it changed.

## What the change is, in four sentences

1. `list.Reset` is charged like every other kind — calls, microseconds, a `>= 10 ms` bucket, its own
   row — and `allocators::open` is counted once with it: where an open's own part is under the bar
   and its reset is over it, the reset **is** that slow call (`Window::contained` takes the open's
   event off the count and its microseconds off the total), so 960 ms around 958 ms reads one wait
   of 958 ms, not 1,918 ms of two.
2. The window keeps the slowest call with what a reader needs to act on it — `On::Allocator`,
   `On::List`, `On::Queue` (addresses and the queue's index with how many lists), the thread that
   made it and whether that thread held the submission lock (`crate::host::submitting_tid`, the
   owner the stage rows are summed for) — printed on the same INFO line.
3. A call in flight is published in a five-word table per kind when it starts and cleared on drop;
   `crate::host::submitting_now`, which `crate::stall::say` puts in the stall head, appends the slow
   call in flight once it has been there for the bar, naming the reset rather than the open around
   it.
4. `crate::queues::COPY` (2) and its name are added so an `ExecuteCommandLists` on the copy queue
   says so; `queues::name` gained the third name.

## Measured evidence — and what it is not

No `cargo` was run from this lane (no builds while a game unit may be live). Two measurements were
taken, neither of them a build of the tree:

1. **The module type-checks and its 16 tests pass against stubs.** A scratch crate
   (`~/.hermes/cache/scratch/cardcalls-check`) with `windows`/`tracing` stubs and stand-ins for
   `cardzones`, `frame`, `queues`, `host` (`now_us`, `thread_id`, `submitting_tid`) and `stall`
   (`name_of`), including `cardcalls.rs` verbatim: `rustc --edition 2021 --test` → **0 errors**, and
   the test binary → **16 passed, 0 failed**. This proves the module's own types, borrows and
   printed strings; it says nothing about `host.rs` or `allocators.rs`, which are edited but not
   compiled here.
2. **The line a run will print, from that harness** (its thread id is 4711, an unnamed test thread;
   a run prints its own, e.g. `thread 740 "title: submits"`):

   ```
   … 5.0 calls, 1472.30 ms a frame, list.Reset counted as a call with its time in its open's; an open
   whose reset was slow is that one slow call, not two; 1 slow of 5 calls at 10 ms or more (1468.50 ms
   a frame), the longest 1466.0 ms (list.Reset (inside an open)), on the direct allocator
   0x7f2c00401230, made by thread 4711; allocators::open 2.0 calls 1469.20 ms, 1 slow, list.Reset
   (inside an open) 2.0 calls 1466.40 ms, 1 slow, list.Close 1.0 calls 3.10 ms
   ```

   and the stall head's new clause:

   ```
   … ; the slow host call in flight is list.Reset (inside an open), on the direct allocator
   0x7f2c00401230, 1400.0 ms so far, made by thread 4711
   ```

## What could not be verified without building

- That the tree compiles: 33 call sites in `crates/larp-gpu/src/host.rs` moved to
  `cardcalls::close(&list, …)` / `cardcalls::execute(queue, …)`, and `allocators::open` to
  `timed_open`/`timed_inner`. Every `&list` is an `ID3D12GraphicsCommandList` (a `&T` at three
  sites, which coerces), and the queue's index is passed at each site from `crate::queues`, but a
  gate has not said so.
- That the identity printed is the object a reader needs in the real log: allocator addresses are
  not printed by any other line, so cross-referencing an allocator is new — a list's address and the
  queue's name are already legible on their own.
- The cost with the switch on: six atomic stores and two clock reads per timed call where it was
  two clock reads. Not measured; the run that reads this line should not be compared against a
  27.8 fps baseline as if the instrument were free.
- That a real stall's thread is inside a slow call when the watcher fires (the publication is
  correct in the module's own test; the window in a run is a timing question).
- The Wine gate: `larp-gpu` 639 passed / 0 failed at the gate before this change; not re-run here.

## Gates run from this lane

- `python3 -I scripts/check_no_game_data.py` → exit 0.
- `python3 -I tests/test_docs_repo_paths.py` and `tests/test_docs_links.py` → pass.
