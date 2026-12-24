# Lane s36-l4f-yield — playback: yield to the title's own transitions at recorded jumps; no in-vehicle re-sync snap storm

Branch `lane/s36-l4f-yield`, worktree `worktrees/s36-l4f-yield`, base master `0e5731a8` (after L4e
and the s36-play-5 VOID record). Brief: `run-dirs/fleet/s36/s36-l4f-yield-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4f-yield-findings.md`.

Evidence read and not committed: `run-dirs/leotux-645cc19/home/s36-play-5.play.log`,
`route-ourpath-3.csv` (14,917 rows, 497.9 s, 26 columns), `route-play-5.csv`. Nothing was launched:
no title, no Wine, no Windows test binary. `cargo check` (Windows target) and host
`cargo test -p larp-game --lib` only; no build, merge, push or history rewrite.
`crates/larp-shader` untouched; `TODO.md`, the register, the tracker and `performance.jsonl`
untouched; no game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `e7f68455` | `test(game): L4f pure pieces — recorded jump wait sites (> 50 m, transitions included), the waiting/adopt/timeout state machine (30 m radius, 30 s window, 10 s wall), the in-vehicle 100 m re-sync threshold with one re-sync per divergence episode, the wait/vehicle-resync constants` | 1 file, **189 insertions(+)** — `crates/larp-game/src/script_play.rs` (tests only: `a_recorded_jump_over_fifty_metres_is_a_wait_site_and_smaller_jumps_are_not`, `the_waiting_state_adopts_a_recorded_pose_after_the_jump_and_times_out`, `an_in_vehicle_lag_below_the_vehicle_threshold_never_snaps_but_a_real_divergence_snaps_once`, `the_wait_and_vehicle_resync_constants_are_the_brief_values`) |
| `c0b3e8f9` | `feat(game,larp): L4f pure pieces — JumpSite/next_wait_jump (> 50 m ped displacement, transitions included), Waiting/WaitStep with match_transition_pose and wait_step (30 m radius, 30 s recorded window, 10 s wall timeout, match wins over timeout), resync_threshold (100 m in a vehicle, 15 m on foot) and Resync::update_for (one vehicle re-sync per divergence episode, re-armed under the threshold)` | 1 file, **198 insertions(+), 10 deletions(-)** — `crates/larp-game/src/script_play.rs` (constants `WAIT_JUMP_M`, `WAIT_MATCH_RADIUS_M`, `WAIT_WINDOW_S`, `WAIT_TIMEOUT_S`, `VEHICLE_RESYNC_ERROR_M`; `JumpSite`, `next_wait_jump`, `Waiting`, `WaitStep`, `match_transition_pose`, `wait_step`, `resync_threshold`; `Resync::update_for` + `vehicle_spent`, `update` kept as the on-foot form; module doc) |
| `b20f4ac7` | `feat(larp,docs): L4f — wait at recorded jumps over 50 m (freeze route time and cursor at the pre-jump row, stop every player write, replay the recorded pad buttons, adopt a recorded pose within 30 m / 30 s of the jump or time out after 10 s to the recorded teleport; no seat/exit placement or lane clearing while waiting), in-vehicle re-sync at 100 m only (one per divergence episode, adoption first; 15 m on foot), waits counts on the ticks/end lines; docs rows` | 2 files, **203 insertions(+), 9 deletions(-)** — `apps/larp/src/script_play.rs` (module doc, `Clock::wall_s`, `State` waiting fields/counters, the wait entry + waiting tick + adopt/timeout handling in `tick`, `clear_world` skipping the lane while waiting, `Resync::update_for` and `resync_threshold` in the divergence block, `waits`/`wait_adopted`/`wait_timeouts` on the `ticks`/`end`/`end at exit` lines), `docs/environment-variables.md` (the `LARP_SCRIPT_ROUTE_PLAY` and `LARP_SCRIPT_ROUTE_TRAFFIC` rows) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat).

## 2. Measured RED (tests first)

- Predicted failure for RED `e7f68455` (tests only, pure crate): compilation fails against the
  not-yet-existing L4f API — missing types/functions (`JumpSite`/`Waiting`/`WaitStep`,
  `next_wait_jump`, `match_transition_pose`, `wait_step`, `resync_threshold`,
  `Resync::update_for`) and the five new constants.
- Measured: host `cargo test --locked -p larp-game --lib` — **51 errors**, `could not compile
  larp-game (lib test)`, exit **101**: `E0425` x30 (`match_transition_pose` x8, `wait_step` x6,
  `next_wait_jump` x6, `resync_threshold` x2, `VEHICLE_RESYNC_ERROR_M` x3, `WAIT_JUMP_M` x2,
  `WAIT_MATCH_RADIUS_M` x1, `WAIT_TIMEOUT_S` x1, `WAIT_WINDOW_S` x1), `E0433` x7 (`Waiting` x1,
  `WaitStep` x6), `E0599` x14 (no method `update_for` on `Resync`).
- After `c0b3e8f9`: host `cargo test --locked -p larp-game --lib` **121 passed, 0 failed** (117 at
  base + 4 new).
- After `b20f4ac7`: both Windows `-p larp --tests` arms exit 0, 0 errors, 0 warnings (first run of
  the arm was already clean; no app-side fix commit needed).

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` gave **0 lines** before every
cargo command (and before the background arm pair).

- `cargo test --locked -p larp-game --lib` (host, pure crate): **121 passed, 0 failed** (117 at
  master + 4 new).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings.
- The same arm with `--features diagnostics` appended: **exit 0**, 0 errors, 0 warnings.
- Docs and no-game-data checks: **11 of 11** `tests/test_*.py` files pass (`python3 -I`);
  `python3 -I scripts/check_no_game_data.py` exit **0**; `python3 scripts/tests/test_larp_run.py`
  **70 tests OK**.

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- That a playback of `route-ourpath-3.csv` waits at the eight recorded jumps > 50 m (rows 10460,
  10885, 11252, 11310, 11372, 12192, 12233, 13331), writes nothing to the player while waiting,
  adopts when the title's transition lands within 30 m of a row from the jump forward in 30 s,
  and falls back to the recorded teleport after 10 s if it does not.
- That the same run shows no re-sync snap at 34-39 m in-vehicle follower lag and no snap storm
  through the mission's cutscene (one bounded re-sync per divergence episode above 100 m, after
  the existing adoption rule fails).
- That the frozen `pad_buttons` row replay during a wait holds a skip press the recording had at
  the pre-jump row (see §6), and that the owner's held X (the input script) still skips cutscenes
  while the route pad is active.
- That the existing platform tests in `larp-hle`/`larp` (unmodified here) still pass under the
  Wine gate; the Windows test binaries are compile-checked only.

## 4. What changed

### A. Pure pieces (`larp_game::script_play`)

- Constants: `WAIT_JUMP_M = 50.0` (a wait site is a consecutive-row **ped** displacement strictly
  greater than 50 m — state transitions included, so play-5's 440.3 m veh 1 -> 0 jump at t=439.53
  and 878.3 m at t=517.24 are wait sites; the 44.8 m and 42.4 m steps and the 22 m speed-coverage
  teleport at row 8417 are not), `WAIT_MATCH_RADIUS_M = 30.0`, `WAIT_WINDOW_S = 30.0` (recorded
  seconds from the jump row's time, inclusive), `WAIT_TIMEOUT_S = 10.0` (wall seconds,
  `>= 10.0`), `VEHICLE_RESYNC_ERROR_M = 100.0`.
- `JumpSite { before_row, jump_row, from_time, jump_time, jump_m }` and
  `next_wait_jump(track, from_row) -> Option<JumpSite>`: first row at/after `from_row` whose ped
  moved > 50 m from the previous row.
- `Waiting { jump, since_s }` (`Waiting::begin`, `waited_s`) and
  `WaitStep { KeepWaiting, Adopt { time, error_m }, Timeout }`.
- `match_transition_pose(track, jump_row, actual, in_vehicle) -> Option<Adopted>`: scans rows from
  `jump_row` forward while `seconds <= jump_time + 30`; in a vehicle an in-vehicle row is its
  vehicle column and a post-exit on-foot row its ped column; on foot only on-foot rows (ped
  column); nearest within 30 m, earliest on a tie.
- `wait_step(track, waiting, actual, in_vehicle, now_s) -> WaitStep`: a match wins over the
  timeout on the same tick, then `Timeout` at `waited_s >= 10.0`, else `KeepWaiting`.
- `resync_threshold(in_vehicle) -> f32`: 100 m in a vehicle, `RESYNC_ERROR_M` (15 m) on foot.
- `Resync`: `update_for(t, error_m, in_vehicle)` uses that threshold; in a vehicle a fired
  re-sync sets `vehicle_spent` and blocks further vehicle re-syncs until the error comes back
  under 100 m (one per divergence episode), still held `> RESYNC_HOLD_S` (1 s), bounded by
  `RESYNC_LIMIT` (50); `reset()` clears the latch. `update(t, error_m)` is the on-foot form
  (repeating held re-syncs, unchanged).

### B. App wiring (`apps/larp/src/script_play.rs`)

- `Clock::wall_s()`: wall seconds since the playback clock started, the monotonic base for the
  wait timeout.
- `State` gains `waiting: Option<Waiting>`, `wait_after: usize` (the jump row after the last wait
  so a jump is never waited at twice) and counters `waits`, `wait_adopted`, `wait_timeouts`.
- In `tick`, before the events loop (and before `cursor.at`): when not waiting and not in
  `Mode::Spawning`, `next_wait_jump(track, max(wait_after, cursor.index()+1))` finds the next
  jump; once `t >= from_time` the cursor seeks to the pre-jump row, `clock.pause_at(first,
  from_time)` freezes route time there (`t = from_time`), `Waiting::begin(jump, now_s)` starts the
  wait, `resync.reset()`, one `script play: waiting at the recorded jump` info line.
- While waiting: `clear_world` writes the density multipliers if the traffic mode asks but returns
  before `lane_reserve` (no lane read or deferral); the waiting block reads the actual position
  quietly (car coords if `Mode::InVehicle` and the car resolves, else the ped's — no
  `tracked_in_vehicle` fallback log/counter, no writes), calls `wait_step`, and:
  - `KeepWaiting`: replays the recorded `pad_buttons` (`buttons_at` at the frozen route time) on a
    default `RoutePad` (zero sticks/triggers), counts the tick, logs the usual `ticks` line every
    600 ticks with `waiting=true`, and returns before the events loop, `Exiting`/`Spawning`
    handling, the mode writers, divergence/adoption/re-sync and `exit_hold` — no teleport,
    re-sync, seat/re-seat, exit placement or lane write, and no `the ped is not in the car;
    seating it` or `tracked car no longer resolves` handling.
  - `Adopt { time, error_m }`: clears the wait, `wait_after = jump.jump_row + 1`, resumes the
    clock and `skip(time - from_time)`, `cursor.seek(time)`, `next_event =
    next_event_after(track, time)` (events at/behind the adopted time skipped), syncs the mode to
    the adopted row (`Mode::InVehicle`/`Exiting` with an on-foot row -> `Mode::OnFoot`,
    `previous_car = Some(car)`; `Exiting` with an in-vehicle row -> `Mode::InVehicle(car)`), clears
    `exit_hold`, resets the resync latch, logs `script play: adopted the title's transition`
    (`from`, `t`, `row`, `jump_m`, `matched_m`, `in_vehicle`, counts), and falls through to the
    normal tick at the resumed time.
  - `Timeout`: clears the wait, `wait_after = jump.jump_row + 1`, resumes the clock, logs one
    warning `script play: waiting timed out; falling back to the recorded teleport` (`t`, `row`,
    `jump_m`, `waited_s`, `wait_timeouts`), and falls through — the recorded teleport event fires
    as before.
- Divergence block: `state.resync.update_for(t, error_m, matches!(state.mode,
  Mode::InVehicle(_)))`; the limit warning uses `resync_threshold(in_vehicle_mode)`;
  `adopt_teleport` (100 m / 25 m / 120 s) still runs first. The `ticks`/`end`/`end at exit` lines
  add `waits`, `wait_adopted`, `wait_timeouts`.

### C. Docs

- `docs/environment-variables.md`: the `LARP_SCRIPT_ROUTE_PLAY` row describes the waiting state,
  adopt and timeout, the vehicle 100 m threshold with one bounded re-sync per episode and the
  on-foot 15 m threshold; the `LARP_SCRIPT_ROUTE_TRAFFIC` row notes the lane is not touched while
  waiting at a recorded transition. No new environment variable or native.

## 5. Notes for the fresh-context verifier

- Wait sites are computed on the **ped** column between consecutive rows (not `is_jump`, which is
  same-state vehicle distance plus speed coverage): that is what makes the state transitions at
  rows 11372 (t=439.53) and 13331 (t=517.24) wait sites and excludes the 44.8 m step at 513.93 and
  the 22 m teleport at row 8417.
- `WAIT_JUMP_M` is a strict `>` at 50.0; `WAIT_MATCH_RADIUS_M` and the 30 s window are inclusive
  (`seconds <= jump_time + 30`, `distance <= 30`); the timeout is `waited_s >= 10.0`, and a match
  on the timeout tick is an `Adopt`, not a `Timeout`.
- Entry into the wait is before the events loop, so the jump's `Teleport`/`EnterVehicle`/
  `ExitVehicle` event cannot fire while waiting (it is skipped on adopt via `next_event_after`
  and fires on timeout after the clock resumes). `Mode::Spawning` is excluded from wait entry.
- The wait freezes the route clock with the existing `Clock::pause_at`/`resume` and the cursor
  with `Cursor::seek(from_time)`; the recorded pad buttons replay at the frozen time, which holds
  the pre-jump row's button state for the whole wait.
- `clear_world` still writes the five density multipliers while waiting (the brief allows
  `no_population`); it returns before `lane_reserve`, so no lane reads, deferrals or pending
  drains happen during a wait.
- `Resync::update_for` in a vehicle: threshold 100 m (`<= 100.0` is not divergence, matching the
  test), hold 1 s (`t - since > 1.0`), one re-sync per episode (`vehicle_spent` re-armed only by
  an error under the threshold or `reset()`), limit 50 total. On foot `update`/`update_for(...,
  false)` keeps the repeating 15 m rule.
- New pure tests: the four at `crates/larp-game/src/script_play.rs` end; they run on the host
  (`cargo test -p larp-game --lib`).

## 6. Open questions

- **Recorded skip buttons during a wait:** the brief says freeze route time at the pre-jump row
  and keep replaying the recorded `pad_buttons`; with the route time frozen, `buttons_at` replays
  the pre-jump row's state — so a recording that held the skip button at that row holds it for
  the whole wait, but a press recorded at rows *after* the jump (during the title's transition)
  does not replay until adoption. In `route-ourpath-3.csv` `pad_buttons` are zero around all
  eight jump rows, so this recording would have held no pad button during the wait (the owner's
  held X via the input script is separate and untouched). If the gate shows the title's
  transition needs recorded pad presses at post-jump rows to complete, a wall-time button
  playhead during the wait would be the follow-up; the brief's "freeze the route time" was
  followed literally.
- **A 0 -> 1 transition with a > 50 m jump** cannot be adopted: on foot only on-foot rows are
  candidates (an in-vehicle row would leave the mode without a car handle), so it times out and
  the recorded `EnterVehicle` event runs the spawn/entry path. No such jump exists in
  `route-ourpath-3.csv` (the big transitions there are 1 -> 0).
- **A transition adopt from a car to on foot** sets `Mode::OnFoot` and `previous_car = Some(car)`
  but does not write the old car (no invincibility-off/`SET_ENTITY_AS_NO_LONGER_NEEDED`): the
  title's own transition owns it, and the brief asks for no handling writes around the
  transition. Existing `ExitVehicle` still releases its car.
- **In-vehicle adoption when the car handle is dead:** the existing `adopt_teleport` rule still
  compares the vehicle column for `pose.in_vehicle` rows, so a dead-car cutscene falls through to
  the one bounded re-sync (which snaps the stale car handle as before) rather than matching the
  ped; the waiting match does tolerate a dead car (ped column against post-exit on-foot rows).
  Unchanged from L4d and not exercised by a live run here.
- **Timeout warning cadence:** one warning per timed-out wait (each occurrence), not once per run;
  `wait_timeouts` counts them.
- No live run was possible here: the waiting/adopt/timeout behaviour and the absence of the
  in-vehicle snap storm on `route-ourpath-3.csv` are claims owed to the Wine gate.
