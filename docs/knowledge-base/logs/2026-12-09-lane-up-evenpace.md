# Lane H — the fork's `LARP_EVEN_PACING`, a frame begins one interval after the last

Ported onto `master` (`1b2ce497`) in its own worktree, from the fork's `b2d5415` ("Frame pacing:
`LARP_EVEN_PACING=1`, a frame begins at least one interval after the last, never sooner to catch
up"; from Zelbrad/VIda-LARP `6426a77`, the `wait()` part of it). Lane branch `lane/up-evenpace`,
worktree `worktrees/up-evenpace`.

A port, not a cherry-pick: the fork's `wait()` carries `(tick, wait)` through `next_tick`, ours
carries `(tick, wait, interval)` and times the call with `framewaits::Call`; the trial conflicted
in `frame.rs` and in the env docs row, and the mechanism is re-expressed here rather than patched
in. The variable name is kept.

## Commits

- `ff075a83` — `feat(larp-gpu): LARP_EVEN_PACING=1, a frame begins one interval after the last`:
  `crates/larp-gpu/src/frame.rs` (the `even` module, `next_begin`, the schedule, the switch in
  `wait`), `docs/environment-variables.md` (one row, after `LARP_FRAME_RATE`).
- `6fda9f01` — `test(larp-gpu): even pacing's one interval, its late begin, and the switch off`:
  eight tests in `frame.rs`'s `#[cfg(test)] mod tests` (ten after the verifier's two additions).

## Change

`crates/larp-gpu/src/frame.rs`:

- `even_pacing()` reads `LARP_EVEN_PACING` once (`OnceLock`), `1` after trimming, and logs one
  `frame pacing: even (...)` line. Off unless set.
- `mod even` holds the decisions, pure and testable: `interval(asked, took)` (one interval),
  `wait(now, last_begin, interval)` (how much of it is still to wait), `anchor(now, last_begin,
  interval)` (the begin the schedule counts from), `began(now, last_begin, interval, held)` (that,
  or the actual begin when the title made it early), `SLACK` 2 ms.
- `Schedule { begin, slept }` behind a `Mutex`; `next_begin(on, now, last_begin, interval, grid)`
  returns the even schedule's wait or the grid's untouched.
- In `wait`: for a blocking `origin` wait with the switch on, the grid's tick and its "a tick has
  passed, end at once" shortcut are replaced by the schedule. Off, both run as they did and no lock
  is taken.
- The schedule counts from every begin, including one the title makes early on a time-out
  (`TOKEN_ON_TIMEOUT`): such a begin is its own anchor, because nothing held it. A begin left out
  would have the next frame measured from the begin before it, and one frame's overrun would read
  as two — the one way this could add a frame of delay per frame.
- The frame's own time is measured at the next origin wait as `now - begin - slept`, where `slept`
  is everything the layer slept since that begin (the flip wait's grid remainder, a poll's
  time-out), reset at each begin.

## The semantic answer

**One interval is the interval the title asked for, or the last frame's own time when that is
longer.** With a 60 fps cap at 4K the cap is not binding — frames take about 28 ms — so the port
paces to 28 ms, not to 16.7: the constraint is "no begin sooner than one interval after the last
begin", and at 28 ms the frames already meet it, so at that operating point the switch changes
nothing (it pads nothing and catches nothing up). Where the cap does bind (a 30 cap at 4K is the one - 40 gives 25 ms, shorter than the ~28 ms frames - 60
in menus and at lower output sizes) it is the cap's interval, and the switch removes exactly what
the grid does after a missed tick.

**A frame that overruns delays the next by its own duration and no more.** The next begin waits
`max(0, last_begin + interval - now)`, so an overrun has already spent its interval: the next
frame begins at once, and the schedule re-anchors on the begin it got (later than the target by
more than 2 ms) instead of leaving a debt. It does not delay the next by the nominal interval as
well, and it does not shorten the following interval to pull the grid back — that shortening (12 ms
intervals after 45 ms ones at a 16.7 ms cap) is the judder the switch removes. **A stall behaves
the same way**: the schedule is one timestamp, not a tick count, so five seconds of stall leave one
begin to make at once and one interval after it, not 300 begins owed. **The switch cannot halve
throughput when a frame misses**: the wait is a saturating difference, so it is zero whenever the
frame outran its interval, and the interval it aims at is measured with the layer's own sleeps
subtracted — a padded begin therefore cannot raise the next interval, which is the one way this
mechanism could ratchet a single 45 ms hitch into 45 ms for the rest of the run. The present is not
paced by this switch: the flip wait before each present keeps the grid.

## Where the fork's own implementation does not hold under our numbers

The fork paces to `clock_interval()` — the title's asked interval, 16.667 ms at a 60 cap. At 4K
every frame is late by 11 ms, so its `wait` is always zero and its `LAST_BEGIN` is always `now`:
the switch is a no-op there and cannot do anything about the judder it describes. It is also
interval-blind to what the loop achieves, which is the interval that matters when the cap does not
bind. Hence `even::interval(asked, took)` here: the asked interval as the floor, the frame's own
time when longer. The second departure is the measurement — the fork reads `now - last_begin` at
the next begin, which includes its own pads; at a binding cap that feeds a pad into the next
target (pad → longer interval → longer pad) and one hitch latches. Taking the layer's sleeps out
of the measurement is what makes "one slow frame costs one slow frame" true.

## Coherence in our tree — everyone who reads the interval or the cap

- `crates/larp-gpu/src/frame.rs` — the only reader of the title's asked interval: `set_interval`
  (`length` µs, 0 → `SIXTIETH` 16.667 ms) into `Clock.interval`; `next_tick` makes the grid from
  it; `wait` classifies a poll by `limit < interval` (`framewaits::Call::EventPoll` vs
  `EventWait`). This lane adds `even::interval` and the schedule; nothing else in the file changed
  its reading of the interval.
- `crates/larp-gpu/src/framewaits.rs` — `Call::EventPoll`/`EventWait` and `slept()`; told the
  classification, reads no interval itself.
- `crates/larp-game/src/settings.rs:293` — the `frame_rate` row: `video.frameRateLimit` at
  `0x660`, 30/40/60, env `LARP_FRAME_RATE`; beside it `sync_interval` (`0x664`) and the unread
  `desired_fps` (`0x49c`).
- `crates/larp-hle/src/settings.rs:1299` — writes the cap into the title's settings and logs
  `the title's settings held a cap of N frames a second: made M (LARP_FRAME_RATE)`.
- `crates/larp-hle/src/settings/look.rs:80` — `frame_rate`/`sync_interval` among the settings keys
  it reads.
- `apps/larp/src/hooks.rs:2350` — where the settings that carry the cap reach the title.
- `crates/larp-gpu/src/reflex.rs:82,210` — Reflex's `minimum_interval_us` (0: no driver-side
  limiter): the other pacing knob, untouched.
- `crates/larp-gpu/src/dlssfg.rs:2376` — `LARP_FG_PACE_MADE`, generated frames paced from when the
  GPU made the first; present-side pacing, upstream of this switch.
- `crates/larp-gpu/src/host.rs:14583-14720` — `Meter`: present-to-present gaps, `gap_worst_us`,
  `Window::worst_frame_ms`, and the every-5-second `times between presents … longest {x} ms` line
  the A/B below reads.
- `crates/larp-gpu/src/overlay/perf.rs` — the panel's frame time, fed from `Meter::frame_at`.
- `linux/run.sh:206`, `play.sh:276` — export/write `LARP_FRAME_RATE` (default 60).
- `docs/environment-variables.md:34,70` (launcher row, layer row) and the new row at 71.

## Tests

Eight, in `crates/larp-gpu/src/frame.rs`, module path `frame::tests`, on the pure helpers only:

- `one_interval_is_kept_from_the_last_begin` — the remainder from inside the interval, zero at
  one interval, zero once late, no hold before the first begin.
- `a_late_frame_is_not_caught_up` — a 45 ms begin at a 16.7 ms cap waits nothing; the schedule
  counts from that begin, not from the grid point it missed.
- `an_overrun_delays_the_next_by_its_own_time_not_the_cap` — the interval after a 45 ms frame is
  45 ms, and 28 ms frames then wait nothing.
- `a_stall_leaves_one_begin_to_make` — five seconds give one begin at once, one interval after it.
- `one_interval_is_the_present_interval_when_the_cap_is_not_binding` — 28 ms beats the cap's 16.7;
  under the cap the asked interval stands; no begin yet means the asked interval.
- `a_hitch_does_not_become_the_interval` — a 45 ms gap with 17 ms of layer sleep measures 28; the
  same gap unslept is the 45 that would ratchet.
- `a_begin_the_title_made_early_is_its_own_anchor` — a held begin 4 ms in keeps the target, a begin
  the title made at the same point is its own anchor, and a late begin is its own anchor either way.
- `off_leaves_the_grid_pacing_untouched` — twelve off-cases return the grid's wait unchanged, one
  on-case returns the interval.

Compiled and run here as a standalone extraction of the module and the tests with `rustc` 1.90
(`--edition 2024 --test`), no cargo and no crate: `8 passed; 0 failed`. That is evidence for the
helpers; the crate's own lib binary was not built.

## Gate command (the orchestrator's; a Windows target runs only under Wine)

Not run by this lane — per `AGENTS.md` a lane runs no cargo and no Windows test binary:

```sh
cd <repo>/worktrees/up-evenpace
export PATH="$HOME/.cargo/bin:$PATH"
export CC_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export CXX_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export AR_x86_64_pc_windows_msvc=llvm-lib
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
X="$HOME/.cache/cargo-xwin/xwin"
export LIB="$X/crt/lib/x86_64;$X/sdk/lib/ucrt/x86_64;$X/sdk/lib/um/x86_64"
mkdir -p "$HOME/.hermes/cache/scratch/wine-larp-gpu"
WINEPREFIX="$HOME/.hermes/cache/scratch/wine-larp-gpu" WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
    --target x86_64-pc-windows-msvc -- frame::tests::
```

**Pass shape:** `running 8 tests` … `8 passed; 0 failed`. `0 filtered out` beside a pass is a
filter failure, not green.

## A/B design (not run here)

Two runs of `LARP_EVEN_PACING=1` and two of `=0`, alternating `0,1,1,0` so drift cancels, at a
matched scene: the same save, standing still, camera and time of day untouched, no input for the
stretch, 90 s each, HUD/perf panel on, the same resolution and cap. Judge on **the longest
present-to-present gap in each 5 s window**, which the layer already writes to `play.log` every
fifth second — `times between presents over N frames: shortest … longest {x} ms` (`host.rs`
`Meter::intervals_line`), one number per window; the panel's frame time is the same figure live.
Report the per-window longest gaps as a distribution and pairwise, plus 95th percentile and the
count of windows worse than the run's median frame time × 1.5, and the mean fps of each pair to
catch the failure mode (padding lowers throughput). Do it twice: at 4K with a 60 cap, where this
note predicts **no change** because the cap is not binding, and at 4K with a **30** cap, where it
predicts the effect (28 ms frames under a 33.3 ms cap, the case the grid's catch-up compresses).
The 30 cap pair is the informative one; a null result at 60 is the prediction, not a bug.

## Unverified

- **No compile of the crate, no test binary, no run.** The integration in `wait` (the schedule's
  lock, the `slept` accounting, the `HRESULT` paths) is read, not built; the gate command is the
  measurement.
- **No runtime effect measured.** That 4K/60 is inert and a 30 cap is not is arithmetic from the
  interval (28 ms vs 16.7/33.3), not an observation.
- **The flip is untouched.** Presents still snap to the flip event's grid. If even begins alone do
  not move the per-window worst frame, the next step is a second anchor for the flip (one interval
  after the last present), which is a separate decision and a separate risk.

## Risk

- **A paced begin can land mid-tick**, so the flip wait after it may have a whole grid remainder to
  run: a present that would have been immediate can be delayed by up to one interval. The A/B's
  mean fps and longest-gap columns are what would show it; `=0` is the fallback.
- **`std::thread::sleep` granularity** (about 1 ms, worse under Wine's timer) makes the schedule
  coarse. A sleep that overshoots the target by more than `SLACK` re-anchors on the begin it got,
  so the failure mode is "begins at once" — the behaviour without the switch — not a growing debt.
- **If the title begins its next frame before presenting** (pipelined), the measured time is
  shorter than the frame, and the interval falls back toward the asked interval. That direction is
  safe: the target can only be shorter than the frame, never longer, so it cannot pad.
- **Off is not bit-identical at the instruction level** (one `OnceLock` load per wait) but is
  identical in decisions: no lock, no schedule read, grid and shortcut untouched. The
  `off_leaves_the_grid_pacing_untouched` test states the decision half of that.
- **`docs/releases.md:10` already listed `LARP_EVEN_PACING`** among the AMD test build's switches
  before this lane; nothing in the tree read the variable until now. The row stays true from here
  on.

## Cheap gates at close

Run from the worktree: `tests/test_docs_table_rows.py`, `test_docs_table_ids.py`,
`test_docs_links.py`, `test_docs_repo_paths.py`, `test_docs_list_items.py`,
`test_docs_repeated_lines.py` and `test_check_no_game_data.py` all `OK`, and
`python3 -I scripts/check_no_game_data.py` `rc=0`. `tests/test_docs_cli_flags.py` failed during this lane on the three systemd-inhibit option names
quoted in the paused-display note; that note has since been reworded, and the check is clean. No
cargo gate ran in this lane.

## The crate gate

The lane verified the pacing logic by compiling the pure module standalone, which is not the crate.
Inside `larp-gpu` the helper `fn schedule()` collided with the D3D12 `schedule` export the vtable
test takes by name (`E0428` at frame.rs:79 against :211, and `E0603` from the test's
`frame::schedule as *const ()`); the crate did not build. Fixed by renaming the guard to
`schedule_guard` (commit `99ab1497`) and no logic changed.

Measured after the fix, under the vkd3d-proton prefix:

    cargo test -p larp-gpu --lib --target x86_64-pc-windows-msvc
    test result: ok. 441 passed; 0 failed; 31 ignored          (master's 433 + these 8)

    cargo test ... -- frame::tests::
    running 8 tests ... 8 passed

## The verifier's round (2026-12-09) and what changed

Verdict PASS WITH NOTES, one of them a potential showstopper worth stating before any A/B:

- **The switch only acts on a blocking origin wait.** `even = origin && pacing && limit >= interval`,
  and the module doc says the title *polls* the origin with token-on-timeout. If every origin call
  is a poll, the feature is dead code and a null A/B at 30 fps would be misread as "no effect".
  That is settled before the A/B, without a build: `LARP_CARD_TIMES=1` prints "polls of a frame
  event" and "blocking waits for a frame event" beside each frame line
  (`framewaits.rs:63-64`), so one short run says whether the origin ever blocks. The fork has the
  same gate (`b2d5415`), so this is not a porting slip - it is a property of the mechanism.
- **The `max(asked, took)` and the slept subtraction never lengthen a wait**: a pace the frame
  already outran yields `last + pace <= now`, i.e. zero; the no-catch-up property comes from
  `wait`'s saturating difference. The comments now say that, and the row no longer claims a 12 ms
  interval or "28 not 16.7" - it gives the mechanism that reproduces (after a missed tick the grid
  stops holding the origin and the following frames run unpaced until the lattice re-locks).
- **Fixed: a poll that lands on a tick could anchor a begin ahead.** `held = hr == S_OK` treated a
  poll's S_OK as a schedule-held begin; `began(.., held = true)` could then anchor on a *future*
  target and push the next begin out by up to one interval. Now `held = even && hr == S_OK`, with two tests: `a_begin_the_schedule_did_not_hold_cannot_anchor_ahead`
  and `an_overrun_leaves_zero_wait_and_the_next_interval_from_it`.
- Gate after the fixes: `cargo test -p larp-gpu --lib` under the vkd3d-proton prefix read
  **443 passed / 0 failed / 31 ignored** (master's 433 + these ten), measured after the fix.

## The open question, answered (2026-12-10)

`LARP_CARD_TIMES=1` on the merged master, in world: the counters read **1 poll of a frame event a
frame** (~0 ms, longest 0.02 ms) and **1 blocking wait for a frame event a frame** - and "of the
waits for a frame event 0.0 a frame slept". That is the module doc's shape exactly: the origin is
polled for its token, the flip is the blocking wait. The switch's gate is `limit >= interval` on
the *origin* wait, so `LARP_EVEN_PACING` cannot act on this title at any cap; the 30-fps A/B would
be null. The port stays (off by default, tests green) as the record of the mechanism, and the
A/B is cancelled. Making it act would mean pacing polls too - a different change, with its own
semantics (a poll would stop answering at once).
