# Lane s36-l4c-playfix — route playback after s36-play-2: keep the save's cars, enter existing vehicles, tick at the inner interpreter call

Branch `lane/s36-l4c-playfix`, worktree `worktrees/s36-l4c-playfix`, base master `c7b95362`
(density-only per-tick clear). Brief: `run-dirs/fleet/s36/s36-l4c-playfix-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4c-playfix-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/{route/downtown.rs,route/rush_hour.rs,route/rush_hour/lane.rs,route/mod.rs,route/hold.rs,script_hook.rs,native_catalog.rs}`.
Evidence read and not committed: `run-dirs/leotux-645cc19/home/s36-play-2.play.log`,
`s36-play-1.play.log`, `run-dirs/leotux-645cc19/route-ourpath-2.csv` (12758 rows, 58.388..469.027 s,
5 vehicle segments, 11 teleports).

Nothing was launched: no title, no Wine, no Windows test binary. `cargo check` (Windows target) and
host `cargo test -p larp-game --lib` only; no build, merge, push or history rewrite.
`crates/larp-shader` untouched; `TODO.md`, the register, the tracker and `performance.jsonl`
untouched. No game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `2a3943aa` | `test(game): route playback inner-call gate, existing-vehicle choice and the 36-native set (no clear natives)` | 1 file, **86 insertions(+), 4 deletions(-)** — `crates/larp-game/src/script_play.rs` (tests only: `the_inner_call_gate_ticks_only_inside_script_call_on_a_new_frame`, `an_existing_vehicle_is_chosen_only_within_the_radius_and_not_the_previous_car`; the constants test pins `ENTER_RADIUS_M == 10.0`, `PLAY_NATIVES.len() == 36` and that `CLEAR_AREA`/`CLEAR_AREA_OF_PEDS`/`NATIVE_CLEAR_AMBIENT_ROAD_POPULATION` are not in it) |
| `e6025495` | `feat(game): route playback pure pieces for L4c — inner-call gate (decide_inner), existing-vehicle choice (choose_vehicle, 10 m) and the 36-native set with no clear natives` | 1 file, **124 insertions(+), 15 deletions(-)** — `crates/larp-game/src/script_play.rs` (`InnerSkip`, `InnerGate`, `decide_inner`, `choose_vehicle`, `ENTER_RADIUS_M`; `PLAY_NATIVES` 39 -> 36 with the three clearing ids removed; `CLEAR_STREETS_RADIUS`/`CLEAR_PEDS_RADIUS` removed) |
| `7a0a7232` | `feat(larp): route playback ticks on its own script_interpret detour (inner-call gate, live program for the spawn), keeps the save's cars, enters an existing vehicle near the recorded pose and stops cleanly when a segment gets no car` | 2 files, **372 insertions(+), 124 deletions(-)** — `apps/larp/src/script_play.rs` (no one-time clear, `script_interpret` detour + `tick_inner` + `script_interpret_hook` + `InterpretContext`/`Ticking`, existing-vehicle entry, spawn token wait, `finish()` stop on a segment with no car, lane `previous_car` exclusion), `apps/larp/src/script_probe.rs` (playback tick removed from the `script_call` gate; `script_play::start` given the `ScriptHook`; docs of the install) |
| `a9bd6711` | `docs(environment): LARP_SCRIPT_ROUTE_PLAY L4c — script_interpret inner-call tick, existing-vehicle entry, density-only clearing (no 300 m clear), stop on a segment with no car, 36 playback natives` | 1 file, **1 insertion(+), 1 deletion(-)** — `docs/environment-variables.md` (the one row) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat).

## 2. Measured RED (tests first)

- RED commit `2a3943aa` (tests only, pure crate): host
  `cargo test --locked -p larp-game --lib --no-run` — **40 errors** (`E0425` for `ENTER_RADIUS_M`,
  `choose_vehicle`, `decide_inner`; `E0422`/`E0433` for `InnerGate`, `InnerSkip`),
  `could not compile larp-game (lib test)`, exit **101**. The `PLAY_NATIVES.len() == 36` and
  "no clearing native" assertions were unmeasurable behind those compile errors; they pass only
  after `e6025495` (39 -> 36).
- After `e6025495`: host `cargo test --locked -p larp-game --lib` — **104 passed, 0 failed**
  (102 before + the two new tests).
- After `7a0a7232`/`a9bd6711`: both `-p larp` check arms exit 0, zero warnings (section 3).

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty before every cargo
command.

- `cargo test --locked -p larp-game --lib` (host, pure crate): **104 passed, 0 failed** — the 102
  existing plus 2 new (`the_inner_call_gate_ticks_only_inside_script_call_on_a_new_frame`,
  `an_existing_vehicle_is_chosen_only_within_the_radius_and_not_the_previous_car`), the constants
  test updated to 36 natives and no clearing native.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings (cold 2m48s; re-run on the final tree 0.58s, `Compiling larp`).
- The same arm with `--features diagnostics` appended: **exit 0**, 0 errors, 0 warnings (26.03s
  first, 0.04s on the final tree).
- Docs and no-game-data checks (`python3 -I`): **11 of 11** `tests/test_*.py` files pass
  (`check_no_game_data` 8, `cli_flags` 4, `design_rows` 4, `links` 7, `list_items` 3,
  `pr_template` 2, `repeated_lines` 2, `repo_paths` 3, `table_ids` 2, `table_rows` 2, `run_log`
  14); `python3 -I scripts/check_no_game_data.py` exit **0**;
  `python3 -I scripts/tests/test_larp_run.py` **69 tests OK**.
- Static read-only scan of the retail executable (L1 method, script not committed):
  - `script_interpret` `0x3de_2550` prologue is the 19 bytes in `hooks.rs`
    (`41 57 41 56 41 55 41 54 56 57 55 53 48 81 ec d8 04 00 00`), which is exactly
    `larp_loader::detour`'s `MAX_DISPLACED = 19`.
  - **One** direct call reaches `script_interpret`: `call 0x3de2540` at `0x3de204f` inside
    `script_call` (`0x3de2540` is `jmp 0x3de2550`); no other `e8` in `.text` targets
    `0x3de2550` or `0x3de2540`.
  - `script_call` does `incl 0x60(%rsi)` at `0x3de1fe2` before the frame builder
    (`call 0x3de2390` at `0x3de2021`) and `mov %rsi,0x1478(%r14)` at `0x3de2048` before the
    interpreter call; `decl 0x60(%rsi)` at `0x3de20a0`. At `script_interpret` entry the interior
    call therefore sees `tls_thread == thread` and `thread_calls == 1`, and a re-entry through a
    native reads `2`.
  - `script_interpret` reads only `rcx` (`mov %rcx,%rbp` at `0x3de257a`, `cmpb $0x1,0x10(%rcx)` at
    `0x3de256c`); its caller ignores the return value.
  - `GET_CLOSEST_VEHICLE` (pengvin `native_catalog.rs`: id `0xC9BAE7E4AD0BA2FC`, RVA `0x04A824C0`):
    unique `48 B9 <id>` site at `0x4a8252a`, inside `.pdata` function start `0x04a824c0` with the
    handler shape — verified statically, **not added** (see section 4).

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- The playback's `script_interpret` detour itself: that `larp_loader::detour` moves the 19-byte
  prologue at `title+0x3de_2550`, that the hook fires once per world frame with the inner-call
  gate, and that `current_program`/`find_token` (unchanged ports) find the program and the
  vehicle task token on that tick.
- Existing-vehicle entry at the first `in_vehicle` 0 -> 1 (t=103.73): the save's car survives the
  load, is within 10 m of the recorded vehicle pose, and `SET_PED_INTO_VEHICLE` seats the ped in
  it; that driving it from `Mode::InVehicle` follows the recorded segment.
- Spawn at the segments where the previous car is excluded (3-5) or nothing is near: the
  `VI_CREATE_VEHICLE_ASYNC` task completes at the inner-call tick and the ped is seated.
- The clean stop: a segment with no car logs one warn and one `end` with `reason`, the route pad
  cleared.
- `apps/larp` unit test `the_hook_has_the_title_script_call_signature` and the path-policy tests
  (Windows binary; compiled by both check arms, not run).

## 4. What changed

### 1. No start clear; the save's cars survive

- `clear_world` (`apps/larp/src/script_play.rs`) no longer calls `clear_streets`
  (`CLEAR_AMBIENT_ROAD_POPULATION` + `CLEAR_AREA_OF_PEDS` radius 300 m, the reference `hold.rs`
  `CLEAR_RADIUS`). The reference clears 300 m because its routes lay the world out themselves;
  this route starts from the owner's save. Per tick only the reference's five density multipliers
  at 0.0 (`no_population`) and the lane corridor deferral remain.
- The three clearing natives left `PLAY_NATIVES` (39 -> 36); `CLEAR_STREETS_RADIUS` and
  `CLEAR_PEDS_RADIUS` are gone. `hooks.rs`'s table is unchanged (76 entries).
- Reference `ambient` exclusions verified against `rush_hour/lane.rs` **exactly**: the car's
  `GET_ENTITY_POPULATION_TYPE != 7` (mission), every seat's `GET_PED_IN_VEHICLE_SEAT` occupant not
  the player's ped, not `IS_PED_A_PLAYER`, not mission-population; `lane.rs::reserve` also skips
  `first` (the ped) and `original` (`GET_PLAYERS_LAST_VEHICLE` at `Lane::new`). LeoTux's
  `ambient()` already matched; `lane_reserve` now excludes `lane.original`, `current_car` and
  (new) `previous_car`.
- Each recorded segment's car and whether the deferral would take it:
  segment 1 (t=103.73) is the save's own car = `GET_PLAYERS_LAST_VEHICLE` at the first tick
  (`lane.original`) -> excluded, and `current_car` once seated; segments 2-5 (170.2, 305.2,
  374.5, 420.0) are either a car this playback spawned (mission script -> non-ambient if mission
  population, and `current_car` while in it / `previous_car` just after) or an ambient car entered
  at its transition (`current_car`).

### 2. Enter an existing vehicle before spawning

- At `in_vehicle` 0 -> 1 the playback calls `existing_vehicle`: the nearby list around the ped
  (`GET_PED_NEARBY_VEHICLES`, `DOES_ENTITY_EXIST`, `GET_ENTITY_COORDS` — verified getters, the
  same ones the lane reads) filtered by the pure `choose_vehicle` (nearest by 3-D distance within
  `ENTER_RADIUS_M = 10.0`, `previous_car` skipped, non-finite distance skipped).
- If found: `SET_ENTITY_INVINCIBLE(car, 1)` and `SET_PED_INTO_VEHICLE(ped, car, -1)` (the
  reference's `seat` layout `[ped0, ped1, car0, car1, u32::MAX]`), `Mode::InVehicle(car)`, the
  clock is not paused, no spawn; logs `script play: entering an existing vehicle` with the
  distance. `GET_CLOSEST_VEHICLE` was checked statically (above) but not added: it is not in the
  reference's hook tables, the reference route never calls it, and its argument layout is
  unverified, while the nearby list is already in the table the install verifies (fail-closed).
- Recorded ped↔vehicle pose distance at the 5 transitions: 0.43, 0.39, 1.41, 0.53, 0.47 m — the
  recording walked up to a parked car each time. The previous segment's car sits 1.0, 7.9 and
  3.6 m from the next enter pose at segments 3-5, so the brief's `previous_car` exclusion sends
  those three to the spawn path.

### 3. Tick with a live program: the `script_interpret` detour

- The playback places **its own** detour on `script_interpret` (`0x3de_2550`, the reference's
  route hook site) via `larp_loader::detour` with the 19-byte prologue; a failed detour warns
  `script play: script_interpret at title+... not placed: ...; playing nothing` and installs
  nothing for the playback. Probe and recorder stay on the shared `script_call` detour, unchanged;
  `script_probe::tick` no longer calls the playback.
- Gate: pure `larp_game::script_play::decide_inner` — `tls_thread == thread && thread_calls == 1`
  (the reference's inner-call form at that site; 0 would be a `script_call` entry, 2 a nested
  re-entry through a native), plus non-null thread, TLS block, VM-ready byte, instance, script id
  and a new frame, one tick per frame. `tick_inner` sets and restores the TLS current script
  thread/id (`InterpretContext`), holds the `TICKING` guard, calls `THIS_SCRIPT` and
  `PLAYER_PED_ID` (verified handlers) and then `tick`.
- Gate/site decision: **own detour on `script_interpret`, reference inner-call gate**, rather than
  trying to find the program at the `script_call` site, because the frame builder runs inside
  `script_call` after the hook point (verified above: `0x3de2021` is before `0x3de204f`) — the
  program cannot exist at the `script_call` entry. `current_program`/`find_token` are unchanged.
- Spawn: `progress_spawn` now waits up to `SPAWN_WAIT_S` (30 s) for the program/token (the
  reference's `SpawnTokenWait`; one `script play: waiting for the vehicle task token` info line),
  then creates; the task poll's 30 s starts at the create. The create block, `PIN_RVA`/`UNPIN_RVA`,
  `resolve_strong` and the post-create lock/keys/never-unlocks/invincible/seat layout are
  unchanged from L4b.

### 4. No re-sync storm on a missing vehicle

- Any `progress_spawn` `Err` (no live program or token after 30 s, create refused or gapless, the
  car not made in 30 s, no spawn state) logs one
  `WARN script play: no vehicle for the segment; stopping the route` and calls `finish()`:
  `ended = true`, `set_route_pad(None)`, `script play: end` with `reason`; no on-foot
  continuation and no re-syncs. `ExitVehicle` records `previous_car` (now also excluded by the
  lane).

### 5. Docs / tests

- `docs/environment-variables.md`: the `LARP_SCRIPT_ROUTE_PLAY` row — `script_interpret` tick and
  inner-call gate, 36 playback natives (three clearing natives removed), existing-vehicle entry
  with the 10 m radius, the spawn token wait, the clean stop, density-only clearing and the lane
  exclusions, the updated log lines.
- Pure tests in `crates/larp-game/src/script_play.rs` (above); the L4b tests are unchanged
  otherwise. `scripts/tests/test_larp_run.py` unchanged (the `script play:` lines still parse).

## 5. Notes for the fresh-context verifier

- Argument layouts: existing-vehicle entry uses `SET_ENTITY_INVINCIBLE [car0, car1, 1]` and the
  reference `seat` `SET_PED_INTO_VEHICLE [ped0, ped1, car0, car1, u32::MAX]`; the spawn path is
  L4b's unchanged; the lane deferral layout is unchanged.
- The detour: the hook signature `unsafe extern "system" fn(usize)` forwards only `rcx` (the
  thread), verified from the image as the body's only argument; the stack is balanced (our call
  enters the moved prologue with the same `rsp ≡ 8 (mod 16)` the title's `call` gives it).
- `decide_inner` vs the probe's `decide` (in `script_probe.rs`) are deliberately different gates:
  `script_call` sees `thread_calls == 0` before the `incl`; `script_interpret` sees `1`.
- `PLAY_NATIVES` 36 and the "no clearing native" assertion (host tests); `hooks.rs` table 76
  unchanged, its table-cover test loops `PLAY_NATIVES` and still passes.
- Stop path: `finish()` clears the route pad, logs `end` with `reason`; the warning precedes it
  once.

## 6. Open questions

- At segments 3-5 the previous segment's car is 1.0 / 7.9 / 3.6 m from the next enter pose (the
  recording may have re-entered the same car at 305.2 where it is 1.0 m away). The brief asks to
  skip the previous segment's car, so those three spawn instead. If the owner prefers re-entering
  a car the playback itself just left, `choose_vehicle`'s `previous` argument can be dropped for
  near cars or narrowed.
- The `script_interpret` detour and the inner-call gate are verified statically only; the Wine
  gate must confirm the hook fires once per frame and the spawn finds the program/token (the
  original `s36-play-2` failure).
- `GET_CLOSEST_VEHICLE` is statically verified at `0x04a824c0` (catalog) but its argument layout
  is unverified in the reference; left out of the table.
- Existing ambient cars entered at a transition are made invincible (like the spawned car) but
  their doors are not locked/needs-keys/never-unlocks (the reference's `spawn_car` set is for its
  created car only). If a transition enters a car with an ambient driver, nothing removes that
  driver before seating.
- No live run was possible here; the playback's entry, spawn, clean stop and clearing behaviour
  are claims owed to the Wine gate.
