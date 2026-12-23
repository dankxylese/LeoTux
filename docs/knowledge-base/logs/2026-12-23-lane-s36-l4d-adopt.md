# Lane s36-l4d-adopt — route playback adopts the title's own teleports; the final exit released through the title's vehicle read

Branch `lane/s36-l4d-adopt`, worktree `worktrees/s36-l4d-adopt`, base master `d9e299b9`
(L4c). Brief: `run-dirs/fleet/s36/s36-l4d-adopt-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4d-adopt-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/route/{mod.rs,rush_hour.rs,downtown.rs,flight.rs}`
(`vehicle_of`, `seat`, `board`, `release`).

Evidence read and not committed: `run-dirs/leotux-645cc19/home/s36-play-3.play.log`,
`route-play-3.csv`, `route-ourpath-2.csv`.

Nothing was launched: no title, no Wine, no Windows test binary. `cargo check` (Windows target)
and host `cargo test -p larp-game --lib` only; no build, merge, push or history rewrite.
`crates/larp-shader` untouched; `TODO.md`, the register, the tracker and `performance.jsonl`
untouched; no game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `baa9ffa3` | `test(game): route playback adoption of a recorded pose ahead, forward cursor seek, exit release and seating rules` | 1 file, **138 insertions(+)** — `crates/larp-game/src/script_play.rs` (tests only: `a_recorded_pose_ahead_matching_the_actual_position_is_adopted`, `the_cursor_seeks_forward_only_and_the_events_jumped_over_are_skipped`, `the_ped_is_seated_only_when_it_is_not_already_in_the_car`, `the_exit_release_waits_for_the_ped_to_leave_the_vehicle_and_is_bounded`, `the_adoption_and_seating_constants_are_the_brief_values`) |
| `281313b8` | `feat(game): route playback pure pieces for L4d — adopt a recorded pose ahead (adopt_teleport, forward Cursor::seek, next_event_after), the 4 m seat plan and the bounded exit release/hold rules` | 1 file, **173 insertions(+), 1 deletion(-)** — `crates/larp-game/src/script_play.rs` (`ADOPT_ERROR_M`, `ADOPT_RADIUS_M`, `ADOPT_WINDOW_S`, `Adopted`, `adopt_teleport`, `Cursor::seek`, `next_event_after`, `SEAT_RADIUS_M`, `SEAT_RETRIES`, `Seat`, `seat_plan`, `EXIT_RELEASE_LIMIT`, `EXIT_HOLD_M`, `EXIT_HOLD_LIMIT`, `ExitStep`, `ExitRelease`, `exit_hold_again`; also the one-line correction of the RED test's ahead-only assertion, which had used a t where a later row still matched — `adopt_teleport(&track, 8.0, …)` with no row ahead) |
| `db894d71` | `feat(larp): route playback adopts the title's own teleport (cursor and clock move to the matching recorded pose ahead, events skipped, nothing written), seats the ped through the 4 m seat plan at teleports and in-vehicle ticks instead of writing a seated ped's coordinates, and releases the exit through GET_VEHICLE_PED_IS_USING with a bounded repeat and a re-checked placement` | 1 file, **277 insertions(+), 25 deletions(-)** — `apps/larp/src/script_play.rs` |
| `c50a533d` | `docs(environment): LARP_SCRIPT_ROUTE_PLAY L4d — adopt the title's teleport, seat plan (4 m) at teleports and in-vehicle ticks, verified exit release and re-checked placement, adoptions in the counts` | 1 file, **1 insertion(+), 1 deletion(-)** — `docs/environment-variables.md` (the one row) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat).

## 2. Measured RED (tests first)

- RED commit `baa9ffa3` (tests only, pure crate): host
  `cargo test --locked -p larp-game --lib --no-run` — **60 errors**: `E0425` x38
  (`adopt_teleport`, `seat_plan`, `exit_hold_again`, the `EXIT_*`/`SEAT_*` constants),
  `E0433` x15 (`ExitStep`, `Seat`), `E0422` x4 (`Adopted`), `E0599` x3 (`Cursor::seek`);
  `could not compile larp-game (lib test)`, exit **101**.
- After the assertion correction (folded into `281313b8`): host
  `cargo test --locked -p larp-game --lib` — **109 passed, 0 failed** (104 before + 5 new).
- After `db894d71` / `c50a533d`: both `-p larp` check arms exit 0, zero warnings (section 3).

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` gave **0 lines** before every
cargo command (the worktree's target directory was cold: the first arm took ~5 min to compile
dependencies, then the arms re-check `larp` in under 1 s).

- `cargo test --locked -p larp-game --lib` (host, pure crate): **109 passed, 0 failed** — the 104
  existing plus 5 new (section 1).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings. During the lane the first run failed with one `E0425`
  (`NATIVE_GET_VEHICLE_PED_IS_USING` not imported in `apps/larp/src/script_play.rs`'s hook list;
  the native itself was already in `PLAY_NATIVES` from L4b); the import was added and both arms
  re-run green.
- The same arm with `--features diagnostics` appended: **exit 0**, 0 errors, 0 warnings (26.18 s).
- Docs and no-game-data checks: **11 of 11** `tests/test_*.py` files pass (`python3 -I`);
  `python3 -I scripts/check_no_game_data.py` exit **0**;
  `python3 scripts/tests/test_larp_run.py` **69 tests OK**.
- `PLAY_NATIVES` unchanged at **36**; no native added, no RVA changed (`GET_VEHICLE_PED_IS_USING`
  and `SET_PED_INTO_VEHICLE` were already verified entries).

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- The `run-4` replay of the same route: that the ped stays `in_vehicle` per the recorder's
  `GET_VEHICLE_PED_IS_USING` through a recorded teleport (no longer ejected by the ped coordinate
  write), that the `t=420.02` existing-vehicle entry seats the ped (seat plan: place at the car
  when beyond 4 m, then `SET_PED_INTO_VEHICLE`), and that the exit at `t=424.82` then holds
  (`CLEAR_PED_TASKS_IMMEDIATELY` on a ped the title reports in the car, placement after
  `GET_VEHICLE_PED_IS_USING` is null, re-checked once per tick up to 3 repeats).
- That the seat re-assert in the in-vehicle tick (a `vehicle_of` read and up to two natives per
  tick while the ped is out of the car, bounded at 60 ticks) does not cost frames or fight the
  title's own seating.
- That `Cursor::seek` + `Clock::skip` on an adopted teleport leaves the route in step (the cursor
  and the recorded clock move together; `t` after adoption is the matched recorded time).

## 4. What changed

### 1. Adopt the title's teleport (brief item 1)

- Pure `adopt_teleport(track, t, error_m, actual, in_vehicle)`: when the error is beyond
  `ADOPT_ERROR_M = 100.0`, a recorded row of the **same in-vehicle state** in
  `t .. t + ADOPT_WINDOW_S` (`120 s`, strictly after `t`) within `ADOPT_RADIUS_M = 25.0` of
  `actual` (the recorded `ped` column on foot, the `vehicle` column in a car) is where the title
  already moved the player; the **nearest** such row (the earliest on a tie) is returned as
  `Adopted { time, error_m }`. No match returns `None`, leaving the re-sync snap as the fallback.
- Pure `Cursor::seek` (forward only, lands on the last row at or before the time) and
  `next_event_after` (first event strictly after a time; the event at the adopted time is
  skipped too).
- App: after the tick's drive and before the re-sync, `adopt_teleport` on the same `actual` and
  error: `cursor.seek`, `next_event = next_event_after`, `clock.skip(adopted.time - t)` (the
  route clock carries on from the matched recorded time), `adoptions += 1`, `resync.reset()`,
  **no write**; logs `script play: adopted the title's teleport` with `from`, `t`, `error_m`,
  `was_error_m`, `events_skipped`, `adoptions`; the tick's `ticks` line, `end` and `end at exit`
  carry `adopted=N`.

### 2. The final exit (brief item 2) — measured cause and fix

What play-3 measures (details and the timeline in the findings file):

- `route-play-3.csv` `seconds` is wall-clock from the recorder's install, not the route clock;
  the offset `csv_seconds - playback_t` grows at each spawn and is **7.54 s** after 374.5 (from
  the log's `ticks frame=F t=T` lines matched to CSV rows).
- The `t=333` "7.2 km" episode: the log's `actual` there is **(0, 0, 0)** — in a vehicle the
  playback reads `coords_of(car)` and the car handle no longer resolves
  (`|recorded| = 7126.4` is the +7,126..7,225 "error"). The ped is at `(-6582.54, 3915.91)`, the
  title's mission spot, 223 m from the nearest row of the whole recorded track; it alternates
  between that spot and the recorded pose our 1 Hz re-sync writes. The literal adoption rule
  (a recorded pose ahead within 25 m of the actual) therefore matches nothing in that episode.
- **The exit at t=424.82 failed because the ped was never in the car it was driven in**: the
  existing-vehicle entry at `t=420.02` (`distance_m=9.73`) did not seat it (recorder `in_vehicle`
  / `vehicle` are 0/x0 from 420.0 to the end; the ped's height is 10.5-10.8 m against the car's
  8.6-8.9 m where a seated ped reads +0.1..0.2 m; it walked ~1.6 m to the driver's door and
  stopped). Every recorded teleport while the ped was seated **ejects** it — the three in-vehicle
  intervals end exactly at a teleport (237.79, 313.78, 376.66), the `Teleport` arm writing the car
  and then the ped's own coordinates. At `t=421.93` the teleport moved the car 60 m from the ped
  at the door; from there the ped travelled with the car (its coords follow at 13-16 m/s) with
  `GET_VEHICLE_PED_IS_USING` null, so at the exit `CLEAR_PED_TASKS_IMMEDIATELY` + the coordinate
  write did not hold: 0.5 s later the ped was back at the car's stopping point, 883.75 m from the
  recorded pose, and the three re-syncs read back 884.6 / 874.6 / 875.3 m. The title then
  re-placed the player itself to `(-2582.44, -3199.54)` at ~428.85 (re-asserted at ~431.23 after
  the 428.96 re-sync held ~2.2 s) and to `(-3279.98, -2961.49)`, the recorded tail, at ~435.24 —
  which is why play-3 read 0.00 m from 439.84 to the end. Contrast the exit at 122.10, where the
  ped was `in_vehicle=1` up to the exit and the placement held (2.98 m). The recording's own exit
  rows are 883 m (row 11043 -> 11044) and 449 m (row 8732 -> 8733) placement jumps `is_jump`
  never flags because the state changes.

Fixes, with the reference's layouts (`vehicle_of`, `seat`, `board`, `release`):

- Pure `seat_plan(in_car, ped_at, car_at)` + `SEAT_RADIUS_M = 4.0` (the reference's `board`:
  "Missed the driver's door"): `Seated` (no write at all), `Seat` (at the car:
  `SET_PED_INTO_VEHICLE`), `PlaceAndSeat` (further: place the ped at the car's pose and heading,
  then seat). App `seat_at` applies it with `vehicle_of(ped) == car`.
- A recorded **teleport in a vehicle writes the car only**; a ped the title reports out of the car
  is placed at the car and seated (`script play: the teleport re-seated the ped in the car`).
  A seated ped is carried by the car and is never written.
- The existing-vehicle entry seats through the seat plan instead of a bare
  `SET_PED_INTO_VEHICLE(ped, car, -1)` (the entry log carries `plan`).
- In-vehicle ticks re-assert the seat while `vehicle_of(ped) != car` (place + seat), at most
  `SEAT_RETRIES = 60` ticks per segment: one info `script play: the ped is not in the car; seating
  it` on the first, one warning `…driving it anyway` at the limit; reset when seated or on a
  teleport / entry / exit.
- Exit `1 -> 0`: after the clear / invincibility off / handle release, the title's
  `GET_VEHICLE_PED_IS_USING(ped)` is read; the ped is placed on the exit row's recorded pose
  immediately only when it is null. While it names a vehicle, mode becomes `Mode::Exiting { car,
  pose, release }` and each tick repeats `CLEAR_PED_TASKS_IMMEDIATELY` and re-reads
  (`ExitRelease::step`: `Place` / `Retry` / `GiveUp`, at most `EXIT_RELEASE_LIMIT = 20` ticks;
  the lane keeps skipping the car; the clock and events carry on; one warning at the limit, then
  placed anyway). Logs `script play: exit vehicle … in_vehicle=…` and
  `script play: the exit released the ped and placed it … tries=…`.
- After any exit placement, the next ticks re-check it: a ped out of any vehicle further than
  `EXIT_HOLD_M = 2.0` from the pose it was placed on is placed again on the current recorded
  pose, at most `EXIT_HOLD_LIMIT = 3` times (`exit_hold_again`, one info line
  `script play: the exit placement did not hold; placing the ped again`).
- The re-sync snap in a vehicle writes the car only and seats an out-of-car ped the same way.

### 3. Docs / tests

- `docs/environment-variables.md`: the `LARP_SCRIPT_ROUTE_PLAY` row — adoption rule and
  constants, the seat plan in the entry and at teleports, the exit release and the re-checked
  placement, adoptions in the log counts, the new log lines and warnings.
- Pure tests (section 1); the L4b/L4c tests unchanged. `scripts/tests/test_larp_run.py`
  unchanged (the `script play:` lines still parse; the `ticks` line gained `adoptions`).

## 5. Notes for the fresh-context verifier

- Pure rule shapes: `adopt_teleport` matches on the recorded `vehicle` column when `in_vehicle`
  and the `ped` column otherwise, ignores rows at or behind `t`, and only in
  `t < s <= t + 120`; the error threshold is strict (`error_m > 100.0`).
- `Cursor::seek` never moves back; `next_event_after` skips the event at the adopted time.
- `seat_plan`: `in_car` wins over distance; `<= 4.0 m` is `Seat` (a distance exactly at the
  radius seats in place).
- `ExitRelease::step`: `Place` as soon as `in_vehicle` is false (no retry counted); otherwise
  `Retry` until `tries >= limit`, then `GiveUp` for ever.
- `exit_hold_again`: false in a vehicle, false at or under 2 m, false at `repeats >= 3`.
- Natives used: `GET_VEHICLE_PED_IS_USING` (already verified, the reference's `vehicle_of`
  `[ped0, ped1, 0]`), `SET_PED_INTO_VEHICLE` (`[ped0, ped1, car0, car1, u32::MAX]`),
  `CLEAR_PED_TASKS_IMMEDIATELY` (`[ped0, ped1, 0, 0]`), `SET_ENTITY_COORDS_NO_OFFSET` through
  `snap_to`. No new native, no table change.
- `Mode::Exiting` is handled before the spawn poll and returns early on `Retry` with the route
  pad defaulted; `clear_world` skips the car while `Exiting`.

## 6. Open questions

- (Answered before merge — see §7.) The adoption rule as briefed fires **0 times** on play-3's
  evidence. Measurements, to read plainly: the recorded mission teleport at `t≈333 s` put the ped
  at `(-6582.54, 3915.91)`, which is **223 m from the nearest row of the whole recorded track**
  (`route-ourpath-2.csv` row 9040, `t=357.80`), so the adoption rule **cannot** match it under the
  25 m radius — the rule simply will not fire there. What was actually compared at `t=333.66`
  was the car's `(0, 0, 0)` read (the title had taken the car away: the log's `actual=(0.00, 0.00,
  0.00)`, `error_m=7126.12 = |recorded|`), not the ped 7.2 km away. The owner's answer: use the
  ped's own position instead of the `(0, 0, 0)` read when the in-vehicle car handle no longer
  resolves — implemented in §7; the adoption rule then sees the ped's real position and still
  does not fire (223 m > 25 m), so that episode ends where it did before, without the bogus
  7,152-7,225 m errors. The `t=424.82` exit is 883 m off and no recorded row is within 25 m there
  either.
- The `t=424.82` failure combined two things — an unseated ped dragged by the car and the title's
  mission re-placing the player at 428.85 / 435.24. The seat fix addresses the first; the second
  is the title playing itself and is only answered by the adopted-teleport rule when the mission
  lands on the recorded track (here it does not).
- Whether `SET_PED_INTO_VEHICLE` warps from a distance on this build is still open: play-3 shows
  a seat from 9.73 m not taking; the seat plan now places the ped at the car first whenever it is
  further than 4 m, so the Wine gate should show whether that is sufficient.
- No live run was possible here; the adoption, seat re-assert, exit release and re-checked
  placement are claims owed to the Wine gate.

## 7. Follow-up before merge: the unresolved-car position fallback (owner's answer)

Owner's answer to open question 1: when a tick is in an in-vehicle segment but the tracked car
handle no longer resolves (`[0, 0]` or `DOES_ENTITY_EXIST` false), the playback's tracked
position — the one the adoption, re-sync and divergence checks use — falls back to the ped's own
position (`GET_ENTITY_COORDS(ped)`) instead of the `(0, 0, 0)` read that produced the bogus
7,152-7,225 m errors on play-3; the fallback is logged once per occurrence and counted.

Measured statement for the orchestrator: the recorded mission teleport at `t≈333 s` put the ped
at `(-6582.54, 3915.91)`, **223 m from the nearest row of the whole recorded track**
(`route-ourpath-2.csv` data row 9014, `t=357.013`, `(-6365.60, 3864.54, 17.62)`; the verifier's
figure is 222.94 m; row 9040 at `t=357.80` is later on the same stationary plateau with the same
coordinates and distance, and the first version of this record cited that one); under the 25 m
`ADOPT_RADIUS_M` the adoption rule **cannot** match it and simply does not fire there — with the
fallback the ped's real position is what the checks see (still 223 m off, so the episode ends in
the re-sync loop as before, without the bogus `(0, 0, 0)` errors). At `t=424.82` the ped is
883 m from the recorded pose and no recorded row is within 25 m either.

Commits (counts from `git show --stat`):

| sha | subject | files and counts |
|---|---|---|
| `19a7294f` | `test(game): the tracked position falls back to the ped when the in-vehicle car handle no longer resolves, and stays the car while it does` | 1 file, **17 insertions(+)** — `crates/larp-game/src/script_play.rs` (`the_tracked_position_is_the_car_while_it_resolves_and_the_ped_when_it_does_not`: in-vehicle + car resolved → the car; in-vehicle + unresolved → the ped; on foot → the ped either way) |
| `3a7c0a74` | `feat(game): the tracked-position rule for the divergence checks — the ped's position when the in-vehicle car handle no longer resolves (Tracked, tracked_entity, tracked_position)` | 1 file, **37 insertions(+)** — `crates/larp-game/src/script_play.rs` (`Tracked { Car, Ped }`, `tracked_entity`, `tracked_position`) |
| `84d158e2` | `feat(larp): the divergence checks track the ped's own position when an in-vehicle tick's car handle no longer resolves (counted, logged once per occurrence) instead of the (0, 0, 0) read` | 1 file, **56 insertions(+), 6 deletions(-)** — `apps/larp/src/script_play.rs` (`tracked_in_vehicle`, `State::fallbacks`/`fallback_open`, the tick's `actual` in `Mode::InVehicle` both at the top and at the end of the drive arm, `fallbacks=N` in the `ticks`/`end`/`end at exit` lines; warning `script play: the tracked car no longer resolves; tracking the ped's position` with `t`, `car`, `ped_at`, `fallbacks`, once per occurrence) |
| `740ce867` | `docs(environment): LARP_SCRIPT_ROUTE_PLAY — the tracked-position fallback (ped when the car handle no longer resolves), fallbacks in the counts` | 1 file, **1 insertion(+), 1 deletion(-)** — `docs/environment-variables.md` |

RED: `19a7294f` (tests only) host `cargo test --locked -p larp-game --lib --no-run` — **10 errors**
(`E0425` x7 for `tracked_entity`/`tracked_position`, `E0433` x3 for `Tracked`), exit 101. After
`3a7c0a74`: host **110 passed, 0 failed**.

Gates on the final tree (0 active `leotux*` units before each; same environment as §3):

- `cargo test --locked -p larp-game --lib`: **110 passed, 0 failed**.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings.
- same arm + `--features diagnostics`: **exit 0**, 0 errors, 0 warnings.
- docs loop `for t in tests/test_*.py; do python3 -I "$t"; done`: **11 of 11 OK**;
  `python3 -I scripts/check_no_game_data.py` exit **0**; `python3 scripts/tests/test_larp_run.py`
  **69 tests OK**.
- No native added; `PLAY_NATIVES` 36; `DOES_ENTITY_EXIST` and `GET_ENTITY_COORDS` already in the
  set and used by `entity_exists`/`coords_of`.

Owed to the Wine gate: that the fallback fires on an in-vehicle tick whose car handle dies (one
warning, `fallbacks` incremented once), and that `coords_of(ped)` is the ped's real position in
that state.

## 8. Verifier finding F1 and the fix (verify-1, before merge)

Verifier report `run-dirs/fleet/s36/s36-l4d-adopt-verify-1.md`: **FAIL**, one blocking finding.
F1: the per-tick in-vehicle seat re-assert (`Mode::InVehicle(car)` in `tick`) had no
car-resolution guard. In the exact play-3 `t≈333` state this lane is fixing (mode `InVehicle`,
car handle dead, `coords_of(car) == (0, 0, 0)`, `vehicle_of(ped) == 0`) `seat_at` got
`car_at = (0, 0, 0)`, `seat_plan` returned `PlaceAndSeat`, and `snap_to` wrote the ped to the
origin; the second `tracked_in_vehicle` read then returned `(0, 0, 0)`, so the bogus
7,152-7,225 m error and the `(0, 0, 0)` tracking came back. The record's claims in §4 and §7
(that the episode now ends without those errors) were therefore false on that tree. The verifier
also noted (non-blocking) a double clear on the exit tick (the exit event stepped `ExitRelease`
and the same tick's `Exiting` block stepped it again) and that `fallback_open` was not reset when
the mode left `InVehicle`.

What changed:

- Pure `seat_plan(in_car, car_resolved, ped_at, car_at)` now takes the car's resolution and
  returns `Seat::Unresolved` first — no seat step and no write at all for a dead handle (a handle
  that is `[0, 0]` or fails `DOES_ENTITY_EXIST`; its `GET_ENTITY_COORDS` read is `(0, 0, 0)` and
  a `PlaceAndSeat` against it would move the ped to the origin). `Seat::Seated`/`Seat`/
  `PlaceAndSeat` are unchanged for a resolved car.
- App: `car_resolves(handlers, car)` (`car != [0, 0] && entity_exists`) is the one resolution
  test, used by `seat_at` and `tracked_in_vehicle`. `seat_at` returns `Seat::Unresolved` with no
  `snap_to` and no `SET_PED_INTO_VEHICLE` (and does not even read the ped's coordinates) when the
  car does not resolve — so the entry, teleport, re-sync and per-tick callers are all covered.
  The per-tick re-assert is skipped outright while the car does not resolve (and its counters
  reset); the tick then takes the ped-position fallback (`tracked_in_vehicle`). The teleport log
  no longer says "re-seated" for an `Unresolved` plan.
- Non-blocking fixes taken with it: the exit event now only logs and enters `Mode::Exiting`
  with a fresh `ExitRelease` — the `Exiting` block makes the single first clear + read in the
  same tick (one clear per tick, `tries` counted once); `fallback_open` is reset on any tick
  that is not `Mode::InVehicle`, so a later unresolved occurrence is counted and logged again.
- Not changed (accepted, as the verifier noted): the adoption rule's coincidental-proximity /
  transition-row risk (the briefed rule); the `Exiting` `Retry` early return skipping the ticks
  counter and `finished()` check for that tick; `seat_tries` resetting when seated (the bound is
  per ejection episode, which is how the comments now word it).

Measured statement kept as §7 states it: the recorded mission teleport at `t≈333 s` put the ped
223 m from the nearest row of the whole recorded track, so the 25 m adoption rule cannot match
and does not fire there; the ped's real position is what the checks see. The first nearest row
is data row 9014 (`t=357.013`); the earlier reference to row 9040 (`t=357.80`) is the same
stationary point (corrected in §7).

Commits (counts from `git show --stat`):

| sha | subject | files and counts |
|---|---|---|
| `a6eb7d1e` | `test(game): the seat plan takes the car's resolution and never places or seats a ped into a car that no longer resolves (the play-3 t≈333 dead-handle case)` | 1 file, **20 insertions(+), 5 deletions(-)** — `crates/larp-game/src/script_play.rs` (new `the_seat_plan_never_places_or_seats_a_ped_into_a_car_that_no_longer_resolves`, existing seat test moved to the four-argument signature) |
| `0546dcde` | `feat(game): the seat plan takes the car's resolution — Seat::Unresolved, no seat step and no write into a dead car handle` | 1 file, **22 insertions(+), 9 deletions(-)** — `crates/larp-game/src/script_play.rs` (`Seat::Unresolved`, `seat_plan(in_car, car_resolved, ped_at, car_at)`) |
| `198bfbdb` | `fix(larp): never seat or place a ped against a car handle that no longer resolves — the per-tick seat re-assert, seat_at (teleport, entry, re-sync) and the teleport log skip a dead handle; the exit event hands its first clear to the Exiting block; fallback_open resets out of a vehicle` | 1 file, **40 insertions(+), 25 deletions(-)** — `apps/larp/src/script_play.rs` (`car_resolves`, `seat_at`, `tracked_in_vehicle`, the tick's `actual` arm, the exit event / `Exiting` block, the teleport log) |
| `00f9385d` | `docs(environment): LARP_SCRIPT_ROUTE_PLAY — Seat::Unresolved (no seat step or write into a dead car handle), per-tick seat re-assert skipped for an unresolved car` | 1 file, **1 insertion(+), 1 deletion(-)** — `docs/environment-variables.md` |

RED: `a6eb7d1e` (tests only) host `cargo test --locked -p larp-game --lib --no-run` — **12
errors** (`E0061` x10 wrong argument count, `E0599` x2 `Seat::Unresolved`), exit 101. After
`0546dcde`: host **111 passed, 0 failed**.

Gates on the final tree (0 active `leotux*` units before each; same environment as §3):

- `cargo test --locked -p larp-game --lib`: **111 passed, 0 failed**.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings.
- same arm + `--features diagnostics`: **exit 0**, 0 errors, 0 warnings.
- docs loop `for t in tests/test_*.py; do python3 -I "$t"; done`: **11 of 11 OK**;
  `python3 -I scripts/check_no_game_data.py` exit **0**; `python3 scripts/tests/test_larp_run.py`
  **69 tests OK**.
- No native added; `PLAY_NATIVES` 36.

Owed to the Wine gate: that in the `t≈333` state (dead car handle) no seat step or ped write is
issued (no ped at the origin), the one `fallbacks` warning fires with the ped's real position,
and the resolved-car seat path still seats as before.
