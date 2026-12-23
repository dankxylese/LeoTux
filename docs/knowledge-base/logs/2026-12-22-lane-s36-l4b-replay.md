# Lane s36-l4b-replay — scripted route playback (`LARP_SCRIPT_ROUTE_PLAY=<csv>`)

Branch `lane/s36-l4b-replay`, worktree `worktrees/s36-l4b-replay`, base master `d5b0bc4c`
(s36 L4a merged). Brief: `run-dirs/fleet/s36/s36-l4b-replay-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4b-replay-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/{route/rush_hour.rs,route/rush_hour/lane.rs,route/mod.rs,route/downtown.rs,script_hook.rs}`,
`../pengvin/crates/pengvin-core/src/measurement/rush_hour.rs` and `native_catalog.rs`. The recorded
CSV `run-dirs/leotux-645cc19/route-ourpath-2.csv` (under the project's run-directories) was read for
shape only and not committed.

Nothing was launched: no title, no Wine, no Windows test binary. `cargo check` (Windows target) and
host `cargo test -p larp-game --lib` only; no build, merge, push or history rewrite.
`crates/larp-shader` untouched; `TODO.md`, the register, the tracker and `performance.jsonl`
untouched. No game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `e8684b16` | `test(game,hle,larp): the route playback's track, steering, teleport, re-sync, lane and pad-merge tests and native table cover` | 7 files, **623 insertions(+)** — `crates/larp-game/src/script_play.rs` (new, tests only: parse, cursor, interpolation, teleports, steering geometry, foot/drive commands, re-sync, lane corridor, constants), `crates/larp-game/src/hooks.rs` (new table-cover test), `crates/larp-game/src/lib.rs` (+`pub mod script_play;`), `crates/larp-hle/src/modules/gameinput/route.rs` (new, tests only: pad merge), `apps/larp/src/script_play.rs` (new, tests only: path policy), `apps/larp/src/main.rs` (+`mod script_play;`), `crates/larp-hle/src/modules/gameinput.rs` (+`mod route;`, re-export) |
| `ee7937fb` | `feat(game,hle): route playback's pure pieces — track parse/cursor, steering, teleports, re-sync, lane corridor, 17 verified natives and the route pad channel` | 5 files, **806 insertions(+), 4 deletions(-)** — `crates/larp-game/src/script_play.rs` (pure pieces), `crates/larp-game/src/hooks.rs` (34 public `NATIVE_*` constants, 17 new table entries, table 59 -> 76), `crates/larp-game/src/script_route.rs` (`check_input_path` alias of the output path policy), `crates/larp-hle/src/modules/gameinput/route.rs` (`RoutePad`, `buttons`, `set_route_pad`, `Routed` wrapper), `crates/larp-hle/src/modules/gameinput.rs` (re-export, HUB chain route over script over host) |
| `bddfe131` | `feat(larp): route playback — LARP_SCRIPT_ROUTE_PLAY on the shared script_call detour (pad + physics writes, vehicle spawn/seat/exit, teleports, traffic clearing, re-sync)` | 4 files, **1327 insertions(+), 21 deletions(-)** — `apps/larp/src/script_play.rs` (switch, path/CSV validation, install, state machine, spawn via `VI_CREATE_VEHICLE_ASYNC`, lane clearing, pad channel, logs, tests), `apps/larp/src/script_probe.rs` (play request in the one install gate, native-union scan, 39 playback ids, play tick on the shared gate), `apps/larp/src/run.rs` (`script_play::report()` at exit), `apps/larp/Cargo.toml` (`windows-sys` `Win32_System_Diagnostics_Debug`/`Win32_System_Threading` for `ReadProcessMemory`) |
| `671203d3` | `chore(manifest,docs): classify LARP_SCRIPT_ROUTE_PLAY runtime-only and document its playback, natives and pad precedence` | 2 files, **5 insertions(+)** — `crates/larp-gpu/src/pipeline/manifest.rs` (`RUNTIME_ONLY` with a comment), `docs/environment-variables.md` (one row) |
| `0fb11407` | `test(scripts): the script play lines are not host lines` | 1 file, **11 insertions(+)** — `scripts/tests/test_larp_run.py` (`test_parse_ignores_the_script_play_lines`) |
| `b0aeb440` | `test(game): route playback headings are radians — steering, lerp wrap and spawn block pins` | 1 file, **76 insertions(+), 30 deletions(-)** — `crates/larp-game/src/script_play.rs` (tests only: radian steering/wrap/foot/drive pins, 1.5708 rad +90°, 6.2 -> 0.1 rad short wrap, spawn-block heading pin) |
| `5896c26f` | `fix(game,larp,docs): route playback headings are radians — no re-conversion, ±pi wrap, spawn block extracted; clear route pad at end; reference 300 m street clear` | 6 files, **131 insertions(+), 77 deletions(-)** — `crates/larp-game/src/script_play.rs` (`wrap_radians`/`heading_error`/`direction_heading`/`lerp_angle`, `world_to_stick`/`foot_command`/`drive_command` take radians, `spawn_cells`, clear-radius constants), `crates/larp-game/src/script_route.rs` (headings doc radians), `apps/larp/src/script_play.rs` (spawn/steer radians, pad `None` at end/exit, `clear_streets` 300 m once + 40 m/tick), `apps/larp/src/script_probe.rs` (play-only warning label), `apps/larp/src/script_route.rs` (headings doc radians), `docs/environment-variables.md` (units, pad restore, clearing) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat).

## 2. Measured RED (tests first)

The RED commit `e8684b16` carries the test modules only (production removed from the new files;
`hooks.rs` only the new test). Predicted unresolved items across the new modules.

- Host `cargo test --locked -p larp-game --lib --no-run`: **122 errors** (`E0422`, `E0425`,
  `E0432`, `E0433`, `E0689`), `could not compile larp-game (lib test)`, exit **101**.
- Windows `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **11 errors** in
  `larp-hle` (`E0432 unresolved imports route::RoutePad/buttons/set_route_pad`, `E0425` missing
  `PadState`/`ROUTE`/`Rumbler`, `E0405` missing `Source`, `E0422` missing `PadState`), exit **101**.
- After `ee7937fb`/`bddfe131`: host **101 passed, 0 failed**; both `-p larp` arms exit 0, zero
  warnings (section 3).
- Verifier-1 fix RED at `b0aeb440` (tests only, pure crate): predicted missing radian helpers
  (`wrap_radians`, `heading_error`, `direction_heading`, `lerp_angle`), `spawn_cells` and the
  clear-radius constants; measured host `cargo test --locked -p larp-game --lib --no-run` **22
  errors** (`E0425`), exit **101**. (Only pure-crate tests changed in this RED commit, so the
  Windows `-p larp` arm was not the RED gate here.) After `5896c26f`: host 102 passed, both
  `-p larp` arms exit 0, zero warnings.

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty before every cargo
command.

- `cargo test --locked -p larp-game --lib` (host, pure crate): **102 passed, 0 failed** — the 89
  existing plus 13 new (`script_play::tests` 12: parse/refusals, cursor/interpolation/radian wrap
  and end-of-route, teleports, radian steering geometry, foot and drive commands, re-sync, lane
  corridor, constants/`PLAY_NATIVES` and the spawn-block heading pin; plus
  `hooks::tests::script_hook_natives_cover_the_route_playback`; the 3 new app tests are not
  host-run).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings (4.99s).
- The same arm with `--features diagnostics` appended: **exit 0**, 0 errors, 0 warnings (4.74s).
- `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0
  warnings (compiles the `route.rs` merge test; not run on Windows).
- Docs and no-game-data checks (`python3 -I`): **11 of 11** `tests/test_*.py` files pass
  (check_no_game_data 8, cli_flags 4, design_rows 4, links 7, list_items 3, pr_template 2,
  repeated_lines 2, repo_paths 3, table_ids 2, table_rows 2, run_log 14);
  `python3 -I scripts/check_no_game_data.py` exit **0**;
  `python3 -I scripts/tests/test_larp_run.py` **69 tests OK** (the new
  `test_parse_ignores_the_script_play_lines` included).
- Static read-only scan of the retail executable (L1 method, script not committed): all 17 new
  native ids occur exactly once as `48 B9 <id>` in `.text`, each inside a `.pdata` function
  starting at the expected RVA and passing `handler_shape`; the 22 existing playback ids already
  in the table were re-scanned and pass. Table 59 -> **76**. The two non-native spawn helpers
  `PIN` `0x381a110` and `UNPIN` `0x205d410` are `.pdata` function starts with the reference's
  prologues (`41 57 41 56 41 54 56 57 53 48 83 ec 38 48 89 d7` / `... 28 83 39 00`).
- Recorded CSV shape read (not committed): 12,758 rows, `seconds` 58.388..469.027 (duration
  410.639 s), 5 vehicle segments, 10 transitions, and **11 teleport points** under the rule
  (> 50 m between same-state samples, or distance beyond recorded speed coverage with a 4 m
  floor): 6 over 50 m including the 8,431.6 m mission jump at 379.2 s, plus 5 speed-coverage snaps
  (22.3 m, 7.3 m, 48.8 m, 13.6 m, 9.4 m).

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- `apps/larp` unit tests `the_route_play_path_is_unset_by_default`,
  `the_route_play_path_is_the_value_given`, `the_route_play_refuses_a_relative_or_in_repo_path`
  (the binary needs Windows; the same `unquoted` + `ensure_outside_repo` path policy is
  host-tested in `larp-game::script_route::tests`).
- `crates/larp-hle` unit test `the_route_pad_overlays_slot_zero_and_keys_pass_through` (compiled
  for the Windows target, not run).
- The playback itself: an `LARP_SCRIPT_ROUTE_PLAY=<route-ourpath-2.csv>` run through the Wine gate,
  its `script play:` lines, spawn/seat/exit behaviour, pad steering and traffic clearing.
- `larp-gpu` manifest guard tests: `larp-gpu` does not compile on the Linux host, so only the
  `-p larp` cargo-check arms compiled the manifest here.

## 4. What changed

### Switch and install

- `LARP_SCRIPT_ROUTE_PLAY=<absolute csv path>`: runtime-only, default off; unset/empty is off;
  one pair of surrounding double quotes and whitespace stripped. The path must be absolute and
  outside every source tree (`check_input_path` = the same policy as L4a's
  `check_output_path`/`ensure_outside_repo`). A bad path, unreadable file or unparsable CSV logs
  one warning naming the reason (`script play: ...; playing nothing`) and installs nothing for the
  playback; probe/recorder requests still install if they are valid.
- Reuses the one shared `script_call` detour/install/gate: `script_probe::install` takes the play
  request alongside probe and recorder, scans the union of the asked native sets (probe 3,
  recorder 7, playback 39) with `find_handlers`, verifies every expected RVA, and places one
  detour. The tick gate (`decide`), TLS set/restore, `TICKING` guard and probe lines are
  unchanged. On the same tick, after the recorder writes its row, `script_play::tick` runs the
  state machine; `run.rs` calls `script_play::report()` at exit.

### Playback state machine (`apps/larp/src/script_play.rs` + pure `larp_game::script_play`)

- CSV: exact 23-column recorder header; every row 23 columns, finite numbers, `in_vehicle`
  0/1, non-decreasing `seconds`, at least 2 rows; errors name the row and column.
- Clock: first recorded `seconds` + active elapsed wall time (1:1); paused during a vehicle spawn
  at the transition's recorded time, absorbing any overrun.
- Cursor/interpolation: monotone row cursor; positions linear, headings (radians) shortest-angle
  (`lerp_angle`, wrapping at ±pi), velocities/speeds linear; duplicate timestamps never divide by
  zero; a state transition holds the previous row's pose until the transition row's timestamp. End
  clamps to the last row.
- Events precomputed: `EnterVehicle` (0->1), `ExitVehicle` (1->0), `Teleport` (same-state jump
  > 50 m, or on vehicle > recorded `speed*dt + max(speed*dt, 4 m)`).
- On foot: pad left stick toward the recorded point 0.35 s ahead in the entity's heading frame
  (`world_to_stick`: x right, y forward, heading 0 = +y / 90 = -x), magnitude from the recorded
  ped speed (cap 6.5 m/s); `SET_ENTITY_VELOCITY` via the reference's `velocity` (keeps current z);
  above 4 m/s `SET_PED_MIN_MOVE_BLEND_RATIO(2.1)` + `SET_PED_DESIRED_MOVE_BLEND_RATIO(2.2)`
  every tick, `_CLEAR_*_MOVE_BLEND_RATIO` on a running/walking change.
- Vehicle: the reference's `drive()` formulas exactly (`drive_command`): `SET_ENTITY_ANGULAR_VELOCITY`
  z `= (turn(atan2(-nx, ny) - heading) * 9).clamp(-1.6, 1.6)` with the velocity 0.12 s ahead;
  `SET_ENTITY_VELOCITY` x/y `= recorded v + 3*position_error*correction` (correction
  `1/max(|3e|/8, 1)`) via the reference's z-preserving `velocity`; pad left_x
  `(-yaw*2).clamp(-1,1)`, triggers from acceleration (`-acc*0.085` clamp 0..0.9,
  `0.28+acc*0.09` clamp 0..1). No `SET_ENTITY_HEADING` during normal driving (the reference
  drives by angular velocity; heading is set on teleport/snap).
- Spawn at 0->1: pauses the clock; reads the live script program (`thread+0x48 -> frame+8`),
  finds the vehicle task token (`0xB160382E3F59FF92`, program+0x148/0x144, module records
  `[module+0x30]` 136-byte entries hash at +0x10); calls `VI_CREATE_VEHICLE_ASYNC` with the
  reference's 14-cell block (model `TEMPESTA` `0xc5dfeb180225a12a`, no setup -1 at +0x1C,
  position at +0x20, heading radians at +0x30, flags 0x10100, -1.0f at +0x54, token at +0x50);
  pins the task with the title's pin helper (`title+0x381a110`); polls the strong handle
  (`resolve_strong`: TLS block+0x1470 -> +0x1610 slots, stride +0x161c) to status 5 at +0x12;
  unpins (`title+0x205d410`); error at +0x20, entity at +0x28..+0x30; then `SET_VEHICLE_DOORS_LOCKED(1)`,
  `_SET_VEHICLE_NEEDS_KEYS(0)`, `_SET_VEHICLE_NEVER_UNLOCKS(0)`, invincible on, and
  `SET_PED_INTO_VEHICLE(ped, veh, -1)` (args `[ped0,ped1,car0,car1,u32::MAX]`); mode
  `InVehicle`, clock resumes. 30 s timeout or any failure logs and continues on foot.
- Exit at 1->0: `CLEAR_PED_TASKS_IMMEDIATELY(ped, 0, 0)` (the reference's release layout),
  invincible off, `SET_ENTITY_AS_NO_LONGER_NEEDED` with a pointer to the handle (the car is left
  in the world, not deleted), then ped placed at the recorded pose/heading with collision request.
- Teleports: `SET_ENTITY_COORDS_NO_OFFSET` with the reference's `put` layout
  `[a,b,xy,z,0,0,0,0]` + `SET_ENTITY_HEADING` + `REQUEST_COLLISION_AT_COORD`, on the ped or on
  ped and vehicle when in one; counted and logged. (`SET_ENTITY_COORDS` is not in the table and
  the reference's `tour.rs` records it hanging/crashing the title from a tick ~1 call in 20; the
  reference's `put` is the `_NO_OFFSET` native and teleports here are rare, only at
  discontinuities.)
- Traffic/peds: every tick all five density multipliers 0.0 (the reference's `no_population`);
  one-time reference `clear_streets` at start (`CLEAR_AMBIENT_ROAD_POPULATION` +
  `CLEAR_AREA_OF_PEDS` radius 300 m, `hold.rs` `CLEAR_RADIUS`); per tick
  `_CLEAR_AMBIENT_ROAD_POPULATION`, `CLEAR_AREA_OF_PEDS` radius 40 m around the player, and
  `CLEAR_AREA` with the reference flag `0x0B5C0583` radius 10 at the player and at the recorded
  pose 0.5 s and 1.0 s ahead. Every 0.08 s the ported reference `lane::reserve`: 26 corridor samples at 0.08 s
  along the recorded path, nearby vehicles via `GET_PED_NEARBY_VEHICLES` (title array header
  40 bytes, count at +16, 16-byte items, up to 48) with driver scouting via
  `GET_DRIVER_OF_VEHICLE`, `intercepts` test (ported constants: dz 3, 10 m radius, along
  -5.5..9, lateral < 2.95, stationary < 4.5), ambient test (`GET_ENTITY_POPULATION_TYPE` != 7
  mission, `GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS`, `GET_PED_IN_VEHICLE_SEAT` over -1..seats,
  `IS_PED_A_PLAYER`), deferral 65 m underground with `_SET_ENTITY_COORDS_NO_OFFSET_DEFERRED`
  `[a,b,xy,below,1,1,0,-1.0]`; pending cars are counted cleared once absent or 30 m below the
  deferral height and logged `script play: lane`. Player invincible at start, spawned car
  invincible on creation.
- Camera: left untouched (no camera writes; the title's follow camera is the recording's). The
  reference only holds a follow view mode; the brief accepts either and timing is the comparison.
- Pad channel: `gameinput::RoutePad` set once per script tick via `set_route_pad(Some(..))`;
  `route::wrap` sits outside `script::wrap(host())`. **Precedence: route over script over host**
  on slot 0 — the route's whole pad state replaces slot 0 for the tick; the input script's held
  keys still reach the title (so a key can be held to skip cutscenes), its pad steps are
  overridden only while the route is active, and `None` hands slot 0 back; the playback calls
  `set_route_pad(None)` at the route's end and in `report()` at exit; slots 1-3 stay the host's.
  Button bits exposed via `gameinput::buttons`.
- Divergence: each tick compares the controlled entity's actual coords to the recorded pose;
  `Resync` fires when error > 15 m continuously for > 1 s, re-snaps to the recorded pose and
  counts; bounded at 50 per run, then one warning. Teleport/transition/resync reset the divergence
  clock.
- Logs (`larp::script_route` target, `script play:` prefix): `route loaded` at install (path,
  rows, duration, vehicle segments, teleports), `start` on the first tick, `teleport`, `enter
  vehicle`, `spawning the vehicle`, `vehicle ready, ped seated`, `exit vehicle`, `lane`, `re-sync`,
  `ticks` every 600 ticks (frame, t, recorded vs actual, error_m, cleared, teleports, resyncs),
  `end` at the last sample, `end at exit` from `report()`.

### Native table

17 new entries (59 -> 76), all static-scanned (id once in `.text`, `.pdata` handler start ==
RVA, `handler_shape` pass):

| native | id | RVA |
|---|---|---:|
| `SET_PED_MIN_MOVE_BLEND_RATIO` | `0x966C42A658E1B4E8` | `0x4bda030` |
| `_CLEAR_PED_MIN_MOVE_BLEND_RATIO` | `0xE15FC0E50D632A34` | `0x4bc8200` |
| `_CLEAR_PED_DESIRED_MOVE_BLEND_RATIO` | `0xE0B32438927A18FF` | `0x44bd390` |
| `SET_PED_DESIRED_MOVE_BLEND_RATIO` | `0x8E96ED3AE167D537` | `0x44c3900` |
| `SET_VEHICLE_DOORS_LOCKED` | `0xF8A2AA2669087595` | `0x4a92fe0` |
| `_SET_VEHICLE_NEEDS_KEYS` | `0xE0EF4FFB6A7C23C7` | `0x4a93ea0` |
| `_SET_VEHICLE_NEVER_UNLOCKS` | `0xEF7185CF3B34C7C6` | `0x4a93f00` |
| `DOES_ENTITY_EXIST` | `0xD1F0E9882BD42914` | `0x3c07510` |
| `GET_PLAYERS_LAST_VEHICLE` | `0xF4F4E615D069188D` | `0x4501530` |
| `GET_ENTITY_POPULATION_TYPE` | `0x492847A4521D779D` | `0x3c0a5a0` |
| `GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS` | `0xEA19D1F9563AA0E3` | `0x4a84370` |
| `GET_PED_IN_VEHICLE_SEAT` | `0x8F49AC9944BF22DD` | `0x4a85110` |
| `IS_PED_A_PLAYER` | `0x73934974EDACB3CB` | `0x4bcfb50` |
| `GET_DRIVER_OF_VEHICLE` | `0x9C8175D8D69C4A3E` | `0x4a82e70` |
| `GET_PED_NEARBY_VEHICLES` | `0x05DEF27D30079634` | `0x4bcb6a0` |
| `SET_ENTITY_AS_NO_LONGER_NEEDED` | `0xE9D4698BB68E2D07` | `0x3c13010` |
| `CLEAR_PED_TASKS_IMMEDIATELY` | `0x834CDF67555CB075` | `0x44bd5c0` |

`PLAY_NATIVES` (39 ids) covers the 17 above plus the 22 existing pose/density/spawn getters and
writers; the install requires all of them. `PIN_RVA`/`UNPIN_RVA` are verified function starts, not
native table entries.

### Manifest / docs / scripts

- `LARP_SCRIPT_ROUTE_PLAY` in `RUNTIME_ONLY` (read in `apps/larp`, like the probe/recorder).
- `docs/environment-variables.md`: one row (path policy, CSV validation, 39 natives, playback
  writes, fixed model, teleports, clearing, lane deferral, pad precedence, camera choice,
  divergence/re-sync, log lines, runtime-only).
- `scripts/tests/test_larp_run.py`: `malformed_lines` stays 0 with the four `larp::script_route`
  `script play:` INFO lines.

## 4b. Verifier-1 correction: heading units (radians)

Verifier report `run-dirs/fleet/s36/s36-l4b-replay-verify-1.md`: FAIL, one defect class — the
recorded `ped_heading` / `vehicle_heading` columns are **radians** (0..2pi, the raw
`GET_ENTITY_HEADING` result; verified in the recorded CSV: values 0..6.28 and vehicle heading
matches `atan2(-vx, vy)`), but the playback converted them again as degrees in three places and
interpolated headings with a ±180 wrap. Tests fed degrees, masking it. No wrong native layout and
no stray memory write were found.

Fixed test first (`b0aeb440`, RED host 22 errors, exit 101), then `5896c26f`:

- **F1 spawn heading**: `SpawnState.heading_deg` -> `heading_radians`; the create block is now pure
  `larp_game::script_play::spawn_cells(model, pose, heading_radians, token)` and the app passes the
  recorded radian value with no `.to_radians()`. Pinned by
  `the_spawn_block_carries_the_recorded_heading_radians` (cell 6 bits == 1.5708 and a parsed CSV
  heading unchanged).
- **F2 on-foot steering**: `world_to_stick(direction, heading_radians, scale)` uses
  `heading_radians.sin_cos()`; `foot_command` takes radians; the app passes
  `GET_ENTITY_HEADING` directly.
- **F3 vehicle steering**: `drive_command(actual, heading_radians, ...)` computes
  `wrap_radians((-nx).atan2(ny) - heading_radians)`; the app passes `GET_ENTITY_HEADING` directly.
- **F4 interpolation**: `wrap_degrees`/`heading_error_deg`/`direction_heading_deg`/`lerp_degrees`/
  `turn_radians` replaced by `wrap_radians`/`heading_error`/`direction_heading`/`lerp_angle`
  wrapping at ±pi; the CSV headings interpolate the short way through 0 (pinned with
  6.2 -> 0.1 rad through 0, not pi). All heading variables and docs renamed to radians.
- **Tests**: radian inputs throughout; pins for 1.5708 rad (+90 deg) in `world_to_stick`,
  `foot_command` and `drive_command` (facing west/east variants give ±1.6 angular_z and ∓1
  stick_x), the 6.2 -> 0.1 rad wrap, and the spawn block.
- **Units documentation at the origin**: `crates/larp-game/src/script_route.rs` column doc and
  `apps/larp/src/script_route.rs` now state `ped_heading`/`vehicle_heading` are radians (0..2pi)
  while `cam_yaw_deg`/`cam_pitch_deg` stay degrees; `docs/environment-variables.md` L4a and L4b
  rows corrected; the CSV header names are unchanged and the existing evidence CSV still parses.
- **Non-blocking notes**: (a) the playback now calls `set_route_pad(None)` at route end and in
  `report()` at exit, handing host slot 0 back; (b) street clearing matches the reference: a
  one-time `clear_streets` at start with `CLEAR_AREA_OF_PEDS` radius 300 m (`hold.rs`
  `CLEAR_RADIUS`), plus the per-tick 40 m local ped clear and the lane corridor ahead (the
  reference only calls the 300 m clear once; per-tick 300 m is not repeated); (c) `script_probe.rs`
  `who` labels a play-only failure `script play`; (d) this record's test count is 12
  `script_play::tests` + 1 hooks test (102 total) and its CSV path no longer carries the project
  directory name. The route-units note about 11 teleports (6 over 50 m + 5 speed-coverage snaps)
  stands; the verifier accepted the coverage clause as sanctioned by the brief.

## 5. Notes for the fresh-context verifier

- Pad precedence decision: **route over script over host** (documented in `gameinput/route.rs`,
  `gameinput.rs` re-export and docs row). Check `route::wrap(script::wrap(host()))` ordering, that
  keys pass straight through, slots 1-3 untouched, and `None` restores script+host.
- Argument layouts against the reference: `SET_ENTITY_COORDS_NO_OFFSET` 8 cells; `set_velocity_xy`
  (GET_ENTITY_VELOCITY 3 args ret 2, SET_ENTITY_VELOCITY 4 cells); `SET_ENTITY_ANGULAR_VELOCITY`
  `[a,b,0,f(z)]`; move blend `[a,b,f(x)]`; `SET_PED_INTO_VEHICLE` 5 cells with `u32::MAX` seat;
  density `[f(0.0)]`; `CLEAR_AREA_OF_PEDS` `[xy,z,r,0,0,0]`; `CLEAR_AREA` `[xy,z,r,0x0B5C0583]`;
  deferred coords 8 cells `[a,b,xy,below,1,1,0,f(-1)]`; `CLEAR_PED_TASKS_IMMEDIATELY`
  `[ped0,ped1,0,0]`; `SET_ENTITY_AS_NO_LONGER_NEEDED` one cell pointer to the 16-byte handle;
  `VI_CREATE_VEHICLE_ASYNC` 14 cells with the 96-byte block offsets; pin/unpin signature
  `extern "win64" fn(*mut u64, u64)` at `base+PIN_RVA`/`base+UNPIN_RVA`.
- State-machine edges: transition rows hold the previous pose until their timestamp; a jump's
  teleport applies the row's exact pose; spawn pauses the clock at the event time and resumes
  after seating; exit places the ped at the row pose; end clamps to the last row; re-sync bounded
  at 50; cleared count is the lane's `cleared` set size.
- Traffic choice: density multipliers are **0.0** for all five (the reference's `no_population`),
  not the rush-hour `traffic()` 0.38/1.0 values, because the owner requires no unscripted
  collisions; lane deferral and `CLEAR_AREA` flags are the reference's.
- Teleport write: `SET_ENTITY_COORDS_NO_OFFSET` (reference `put`) instead of the brief's
  `SET_ENTITY_COORDS`; see the reference `tour.rs` note. No camera writes.
- New table entries and `PLAY_NATIVES` uniqueness/coverage (host test
  `script_hook_natives_cover_the_route_playback`).
- Path policy reuses `check_input_path` (same absolute + `ensure_outside_repo` rule as the
  recorder); bad CSV returns `None` before any install.

## 6. Open questions

- Vehicle exit relies on `CLEAR_PED_TASKS_IMMEDIATELY(ped, 0, 0)` (the reference's route release
  layout) detaching the ped from the vehicle; the Wine gate must confirm
  `GET_VEHICLE_PED_IS_USING(ped, 0)` becomes null after the exit event. If it does not, a
  dedicated leave/task native (e.g. the catalogue's `TASK_LEAVE_VEHICLE` or
  `_WARP_PED_OUT_OF_VEHICLE`) needs a verified layout.
- The spawn path reads live title memory via `ReadProcessMemory` and calls the title's pin/unpin
  helpers (`0x381a110`/`0x205d410`) copied from the reference; the program/token offsets
  (`thread+0x48`, `frame+8`, `program+0x148/+0x144`, records `[module+0x30]` +0x10) are the
  reference's and are unverified until a live spawn runs.
- The on-foot path has no vault/jump/aim/button intent from the recording (the CSV carries only
  poses/headings/speeds); the mission teleport and vehicle segments are covered, cutscene keys
  are expected through `LARP_INPUT_SCRIPT` keyboard holds (route pad leaves keys alone). If the
  recorded on-foot path traverses a vault gate like the reference rush-hour route, a button
  channel is exposed (`gameinput::buttons`) but not yet driven by the recorder.
- The recorded CSV's 11 teleport points include five sub-50 m speed-coverage snaps; if the owner
  wants only the > 50 m jumps (6), the coverage clause is a one-line change in `is_jump`.
- `set_route_pad` is process-global in `gameinput`; with `LARP_INPUT_SCRIPT` also set the route
  overrides the script's pad state while active (documented), and the script's keys still hold.
- No live run was possible here; all playback timing, steering and clearing figures are claims
  owed to the Wine gate.
