# Lane s36-l4e-input — playback: host pad capture + button replay, traffic-clearing switch (moving-only, in-car, 20 m), max wanted level 0

Branch `lane/s36-l4e-input`, worktree `worktrees/s36-l4e-input`, base master `b875d20f` (after
L4d). Brief: `run-dirs/fleet/s36/s36-l4e-input-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4e-input-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/{script_hook.rs,native_catalog.rs,route/mod.rs,route/downtown.rs,route/rush_hour.rs,route/rush_hour/lane.rs,route/flight.rs,route/rush_hour/pursuit.rs}`.

Evidence read and not committed: `run-dirs/leotux-645cc19/home/s35-default-1.play.log`,
`s36-play-4.play.log`, `route-ourpath-2.csv`, `route-play-4.csv` (both CSVs have the old
23-column header). Nothing was launched: no title, no Wine, no Windows test binary. `cargo check`
(Windows target) and host `cargo test -p larp-game --lib` only; no build, merge, push or history
rewrite. `crates/larp-shader` untouched; `TODO.md`, the register, the tracker and
`performance.jsonl` untouched; no game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `b6b5a0c1` | `test(game): L4e pure pieces — pad columns in the route CSV and legacy header, nearest-row button replay, the traffic switch words and moving-only in-car 20 m corridor rule, the wanted-level native ids` | 3 files, **199 insertions(+), 14 deletions(-)** — `crates/larp-game/src/{script_route.rs,script_play.rs,hooks.rs}` (tests only; the existing CSV header/row expectations updated to 26 columns) |
| `7a778588` | `feat(game): L4e pure pieces — pad columns written and parsed (legacy 23-column header still accepted), Track::buttons_at nearest-row replay, Traffic (off\|density\|moving default) with is_moving / lane_may_defer / corridor_ahead, NATIVE_SET_MAX_WANTED_LEVEL and NATIVE_CLEAR_PLAYER_WANTED_LEVEL named and in PLAY_NATIVES (36 -> 38)` | 3 files, **210 insertions(+), 23 deletions(-)** — `crates/larp-game/src/{script_route.rs,script_play.rs,hooks.rs}` (also the one-line correction of the RED test's own tie assertion, §2) |
| `ce19beb4` | `feat(larp,hle): L4e — publish the polled host slot-0 pad (host_pad) and record pad_buttons,pad_lt,pad_rt; replay recorded pad buttons on the route pad each tick; LARP_SCRIPT_ROUTE_TRAFFIC off\|density\|moving (default moving: density 0 each tick plus the lane deferral only for moving ambient cars ahead while in a vehicle, 20 m corridor); SET_MAX_WANTED_LEVEL 0 each tick and CLEAR_PLAYER_WANTED_LEVEL once at start` | 3 files, **328 insertions(+), 48 deletions(-)** — `crates/larp-hle/src/modules/gameinput.rs` (`HostPad`, `host_pad()`, `polled_host_pad`, `publish_host_pad`, the `Published` source wrapper, `HUB` chain, 2 tests), `apps/larp/src/script_route.rs` (`sample` reads `host_pad`), `apps/larp/src/script_play.rs` (`traffic_from`, `Loaded.traffic`, `Play.traffic`, the traffic gate in `clear_world`/`lane_reserve`, `corridor_ahead`, `lane_may_defer`, the wanted natives, the button replay, 1 test) |
| `f2f83f09` | `chore(manifest,docs): classify LARP_SCRIPT_ROUTE_TRAFFIC runtime-only and document the L4e pad columns, button replay, traffic switch and wanted-level natives` | 2 files, **7 insertions(+), 2 deletions(-)** — `crates/larp-gpu/src/pipeline/manifest.rs` (`RUNTIME_ONLY` + 4 comment lines), `docs/environment-variables.md` (the `LARP_SCRIPT_ROUTE_RECORD` and `LARP_SCRIPT_ROUTE_PLAY` rows and the new `LARP_SCRIPT_ROUTE_TRAFFIC` row) |
| `c43396cc` | `test(larp-run): the LARP_SCRIPT_ROUTE_TRAFFIC script play lines (route loaded traffic=, lane) stay non-host in the parser` | 1 file, **12 insertions(+), 1 deletion(-)** — `scripts/tests/test_larp_run.py` (`test_parse_ignores_the_script_play_traffic_switch_lines`; the existing `script play` case's route-loaded line carries `traffic=moving`) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat).

## 2. Measured RED (tests first)

- RED commit `b6b5a0c1` (tests only, pure crate): host
  `cargo test --locked -p larp-game --lib` — **78 errors**, `could not compile larp-game (lib
  test)`, exit **101**: `E0433` x28 (cannot find type `Traffic`), `E0599` x9 (no method
  `buttons_at` on `Track`), `E0425` x28 (`lane_may_defer` x7, `corridor_ahead` x4, `is_moving` x3,
  `NATIVE_SET_MAX_WANTED_LEVEL` x3, `NATIVE_CLEAR_PLAYER_WANTED_LEVEL` x3, `LEGACY_CSV_HEADER` x3,
  `LANE_AHEAD_M` x3, `TRAFFIC_WORDS` x1, `MOVING_MPS` x1), `E0560` x9 (`script_route::Sample` and
  `script_play::Row` pad fields), `E0609` x3 (no field `pad_buttons` on `Row`), `E0432` x1
  (unresolved import `crate::script_route::LEGACY_CSV_HEADER`).
- After `7a778588`: first host run **115 passed, 1 failed** — the new button-replay test's own
  assertion at `t=0.5` expected `0x4` but a tie belongs to the **earlier** row (the 0 s row, `0`).
  The assertion was corrected in the same commit (`a tie lands on the earlier row (the 0 s row)`);
  re-run **116 passed, 0 failed** (111 at master + 5 new).
- After `ce19beb4` / `f2f83f09`: the Windows arms' first run had **11 errors** in
  `apps/larp/src/script_play.rs` — 10 x `E0425` (`route_play_path_from` no longer imported in the
  test module after the import line changed) and 1 x `E0609` (`Play` had no `traffic` field); both
  fixed, both arms then exit 0 with 0 warnings (§3).

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` gave **0 lines** before every
cargo command.

- `cargo test --locked -p larp-game --lib` (host, pure crate): **116 passed, 0 failed** (111 at
  master, measured by running the base files of `crates/larp-game/src/{script_route,script_play,hooks}.rs`
  over the committed tree and restoring from HEAD; plus 5 new).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings.
- The same arm with `--features diagnostics` appended: **exit 0**, 0 errors, 0 warnings.
- `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0
  errors, 0 warnings (the two new `gameinput.rs` tests compile; they are platform tests and are
  owed to the Wine gate, not run here).
- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0
  errors, 0 warnings (the manifest list edit and its tests compile).
- Docs and no-game-data checks: **11 of 11** `tests/test_*.py` files pass (`python3 -I`);
  `python3 -I scripts/check_no_game_data.py` exit **0**; `python3 scripts/tests/test_larp_run.py`
  **70 tests OK** (69 + 1 new).
- `PLAY_NATIVES` 36 -> **38**; `SCRIPT_HOOK_NATIVES` 76 -> **77**.

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- That a re-recorded route taken with the DualShock 4 / a pad has non-zero `pad_buttons` where the
  owner pressed the prompt and zero elsewhere; that the playback then presses the prompt at the
  recorded moment and the mission starts (the follower tracks the recorded poses as before).
- That the new `gameinput.rs` tests (`a_poll_publishes_only_the_host_pad_of_slot_zero`,
  `the_published_source_publishes_and_passes_the_host_pad_through`) and the app test
  `the_traffic_switch_takes_its_three_words_and_keeps_moving_as_the_default` pass.
- That a playback with the default `moving` mode despawns no parked car in a parked-heavy stretch
  within 20 m of the route while in a car, and still defers the moving car that would cross ahead;
  that `LARP_SCRIPT_ROUTE_TRAFFIC=off` calls no clearing native; that `SET_MAX_WANTED_LEVEL(0)`
  each tick plus `CLEAR_PLAYER_WANTED_LEVEL` at start gives no stars when the car bumps traffic.

## 4. What changed

### A. Input capture in the recorder

- `crates/larp-hle/src/modules/gameinput.rs`: new `HostPad` (the same seven fields `PadState` has:
  `buttons` u32, `left_trigger`, `right_trigger`, both sticks x/y), `pub fn host_pad() ->
  Option<HostPad>` (the last polled host slot-0 state, `None` when the host has no pad there), and
  a `Published` `Source` wrapper placed **below** the overlays: `HUB =
  route::wrap(script::wrap(published(host())))`. `Published::pad(0)` publishes the host source's
  state on every poll (`polled_host_pad(slot, pad)` is the pure rule: `None` for another slot,
  `Some(None)` for an empty slot 0, `Some(Some(HostPad))` copied field for field) and returns the
  pad unchanged. Slot 1-3 reads publish nothing. So the state is the host's own (XInput / SDL /
  PlayStation HID), **not** what `LARP_INPUT_SCRIPT` or the route playback puts on slot 0.
- `crates/larp-game/src/script_route.rs`: `CSV_HEADER` gains the three trailing columns
  `pad_buttons,pad_lt,pad_rt` (26 columns); `LEGACY_CSV_HEADER` is the old 23-column header
  verbatim; `Sample` gains `pad_buttons: u32, pad_lt: f32, pad_rt: f32` (zeros when no pad) and
  `row()` writes all 26. `apps/larp/src/script_route.rs` reads `host_pad()` per sample (the
  accessor's triggers; sticks are published but not written to the CSV).
- Old CSVs still parse: `Track::parse` accepts `CSV_HEADER` (26 cells/row) or `LEGACY_CSV_HEADER`
  (23 cells/row, pad fields zero).

### B. Button replay in the playback

- Pure `Track::buttons_at(t) -> u32`: the row **nearest** `t` (a tie lands on the earlier row;
  before the first row the first row's, after the last the last row's). A legacy CSV has no
  buttons: zero.
- App tick: `pad.buttons |= play.track.buttons_at(t)` right before `set_route_pad(Some(pad))`, so
  the recorded prompt presses reach the title on top of the follower's steering; sticks and
  triggers stay the follower's. The two early-return pads (the bounded `ExitStep::Retry` and the
  spawn while waiting for the token/vehicle) also carry the recorded buttons. Old CSVs: no
  buttons, as today.

### C. Traffic-clearing switch `LARP_SCRIPT_ROUTE_TRAFFIC`

- Pure `Traffic { Off, Density, #[default] Moving }` with `TRAFFIC_WORDS = ["off", "density",
  "moving"]`, `Traffic::from_word` (trimmed, case-insensitive; `None` for another word),
  `name()`, `clears_density()`, `clears_lane()`; constants `MOVING_MPS = 1.0` and
  `LANE_AHEAD_M = 20.0`; `is_moving(velocity)` (magnitude strictly above `MOVING_MPS`);
  `lane_may_defer(mode, in_vehicle, velocity, gap_m)` = `mode.clears_lane() && in_vehicle &&
  is_moving(velocity) && gap_m <= LANE_AHEAD_M`; `corridor_ahead(&[CorridorPoint])` keeps the
  points within `LANE_AHEAD_M` (3-D, straight-line) of the corridor's first point, always at least
  the first.
- App `traffic_from(Option<&OsStr>)`: `larp_core::switch::word_in("LARP_SCRIPT_ROUTE_TRAFFIC",
  value, &TRAFFIC_WORDS)` then `Traffic::from_word`, `unwrap_or_default()` — unset, empty or an
  unknown word gives `moving`; an unknown word warns once through `word_in` (the house
  word-switch rule). Resolved word logged on the `route loaded` line as `traffic=<word>`.
- `clear_world`: `off` writes nothing; `density` writes the five density multipliers 0.0 each
  tick; `moving` writes the five density multipliers 0.0 each tick and calls `lane_reserve` with
  the mode and `in_vehicle = matches!(state.mode, Mode::InVehicle(_))`. `lane_reserve`: drains and
  logs the pending deferred cars always (so a car deferred while in the car is still counted once
  gone, on foot too), then returns unless `mode.clears_lane()`; reads `GET_PLAYERS_LAST_VEHICLE`
  once; returns unless in a vehicle; on the 0.08 s step builds `corridor_ahead(&corridor(track, t))`
  and defers a car only when `intercepts(&route, pos, velocity) && ambient(ped, other) &&
  lane_may_defer(mode, in_vehicle, velocity, distance3(route[0].at, pos))` — the reference's
  ambient exclusions and last-vehicle/driven/previous-car skips unchanged.

### D. Wanted level

- Verified from the reference's native table (`script_hook.rs` `Native::SetMaxWantedLevel` /
  `ClearWantedLevel`; `native_catalog.rs:4343` `PLAYER::SET_MAX_WANTED_LEVEL
  0x11DC91E6D75B42D3 0x03E90B70`, `:4296` `PLAYER::CLEAR_PLAYER_WANTED_LEVEL
  0x6D738559B1B46693 0x03E83400`; `route/mod.rs:444-445` layout `&[u64::from(level as u32)]`;
  `vise_game.hpp:2249-2266` layout notes: `SET_MAX_WANTED_LEVEL` 1 cell, `CLEAR_PLAYER_WANTED_LEVEL`
  takes the ped's 16-byte handle = 2 cells) and statically against the retail image (read-only
  scan, findings file table):
  - `SET_MAX_WANTED_LEVEL` `0x11DC91E6D75B42D3` — exactly one `48 B9 <id>` site in `.text`, inside
    the `.pdata` function at **`0x3e90b70`** (already in `SCRIPT_HOOK_NATIVES`; now the named
    `NATIVE_SET_MAX_WANTED_LEVEL`).
  - `CLEAR_PLAYER_WANTED_LEVEL` `0x6D738559B1B46693` — one site, function at **`0x3e83400`** (new
    table entry `NATIVE_CLEAR_PLAYER_WANTED_LEVEL`; table 76 -> 77).
  - Both added to `PLAY_NATIVES` (36 -> 38).
- App: `SET_MAX_WANTED_LEVEL(0)` every tick (the reference's `SetMaxWantedLevel`, `route/mod.rs`
  / `route/downtown.rs:662` / `benchmark_conditions` 0); `CLEAR_PLAYER_WANTED_LEVEL(ped)` once at
  tick 0 next to the already-present `SET_ENTITY_INVINCIBLE(ped, 1)` — the reference's
  `restore` uses `&self.ped` (`route/rush_hour/pursuit.rs:168`), and clearing once at start
  removes any stars the save carried. `benchmark_conditions`' clock/weather are not contact
  protections and were left alone (open question).

### E. Tests and docs

- Pure (host): `a_legacy_23_column_csv_parses_with_no_recorded_buttons`,
  `the_recorded_pad_buttons_column_is_read_and_replayed_at_the_nearest_row`,
  `the_traffic_switch_words_parse_and_moving_is_the_default`,
  `the_moving_traffic_mode_clears_only_moving_cars_ahead_while_in_a_car`,
  `the_small_corridor_ahead_is_the_points_within_the_fixed_distance`; the constants test now
  checks `PLAY_NATIVES` 38 and both wanted ids; hooks tests check 77 table entries and the two
  RVAs; the route CSV header/row tests check 26 columns and the legacy header.
- Platform (checked, owed to the Wine gate): the two `gameinput.rs` publication tests, the app
  `traffic_from` test; `scripts/tests/test_larp_run.py` parses the `traffic=` route-loaded and
  lane lines as non-host.
- `docs/environment-variables.md`: both route rows updated (columns, legacy header, button
  replay, the switch, the wanted natives, 38 natives / 77 table entries, log line) and the new
  `LARP_SCRIPT_ROUTE_TRAFFIC` row; `manifest.rs` `RUNTIME_ONLY`.

## 5. The owner's question, answered plainly

**Was the clearing toggleable?** No. In s35/L4a-L4d the playback cleared unconditionally on
every tick — five density multipliers at 0.0 plus the lane deferral over the reference's full
26-sample corridor (2.08 s ahead, ~85 m at 40 m/s) which also caught stationary cars within
4.5 m of the path. There was no switch.

**Is it toggleable now?** Yes: `LARP_SCRIPT_ROUTE_TRAFFIC=off | density | moving`.

- `off`: no clearing natives at all — no density write, no lane read, no deferral.
- `density`: the five density multipliers at 0.0 each tick only (no new ambient traffic spawns),
  no lane deferral.
- `moving` (**the default**): the five density multipliers at 0.0 each tick plus the lane
  deferral, restricted so that it **never touches parked/stationary cars** (a car is deferred
  only when its velocity magnitude is above 1.0 m/s), **only clears traffic ahead while the
  playback is in a car** (`Mode::InVehicle`; on foot the lane does nothing), and **only within
  20 m ahead** of the recorded route at the current point. The reference's ambient-population
  exclusions stay (never a mission car, never a car with the player/a player/a mission ped in it,
  never the player's last vehicle, the car being driven or the previous segment's car). An
  unknown word warns once and keeps `moving`.

## 6. Notes for the fresh-context verifier

- Pure `Traffic::from_word` trims and matches case-insensitively; `from_word("")` is `None`;
  `Traffic::default()` is `Moving`; `Off` clears neither, `Density` only density, `Moving` both.
- `is_moving` is a **strict** `>` comparison at 1.0 m/s (exactly 1.0 is not moving).
  `lane_may_defer` includes the mode / in-car / moving / `gap_m <= LANE_AHEAD_M` (inclusive at
  20.0 m) terms.
- `corridor_ahead`: straight-line 3-D distance from the corridor's **first** point, filter (not
  break), first point always kept, empty in -> empty out.
- `Track::buttons_at`: nearest row, tie to the **earlier** row; clamped to the first/last row
  outside the range; `0` for every legacy-CSV row.
- `Track::parse` column count follows the header (26 for `CSV_HEADER`, 23 for
  `LEGACY_CSV_HEADER`); a 23-cell row under the 26-column header is refused (`not 26`) and a
  26-cell row under the legacy header is refused (`not 23`); `pad_buttons` must be a u32 decimal,
  `pad_lt`/`pad_rt` finite f32.
- `lane_reserve` still drains `lane.pending` before any mode check; `off`/`density` return before
  the `GET_PLAYERS_LAST_VEHICLE` read; `moving` on foot returns after that read and before the
  corridor/nearby-vehicle reads; `lane.next` advances only when the corridor is actually read.
- Wanted natives: `SET_MAX_WANTED_LEVEL` called each tick with `&[0]` (one cell);
  `CLEAR_PLAYER_WANTED_LEVEL` called once at tick 0 with `&[ped[0], ped[1]]` (two cells, the
  16-byte handle). Both are in `PLAY_NATIVES` (38) so `find_handlers` verifies them at install.
- `Published` wrapper: sits between `host()` and `script::wrap`; `host_pad()` is `None` until the
  first poll with a pad in slot 0 and after a poll where slot 0 is empty; the route recorder
  writes zeros then.
- `pad_buttons` replay: `|=` onto the follower's `RoutePad.buttons` (and onto the default pad at
  the two early returns); no trigger/stick replay.

## 7. Open questions

- The recorder publishes only the **host source's** slot 0 (the brief's wording). The evidence
  runs show a DualShock 4 connected through the PlayStation HID host path, so the owner's pad
  presses land in slot 0 and are recorded. A keyboard-only session is **not** captured: the
  keyboard's stand-in pad is the separate `FALLBACK` device (or keyboard taps merged later in
  `State::poll`), not host slot 0. The owner's "hold X to skip cutscenes" is the input script's
  held **key**, which is untouched by all this anyway. If the owner records with the keyboard
  alone, the pad columns would be zero and the prompt press would not be replayed — worth
  confirming before the re-record (a pad for the prompt press, or a follow-up to publish the
  keyboard stand-in as well).
- The recorder writes only `pad_buttons,pad_lt,pad_rt` (the brief's named columns); sticks are
  published by `host_pad()` but not in the CSV.
- `CLEAR_PLAYER_WANTED_LEVEL` is called once at start; the reference's benchmark prepare only
  sets `max_wanted_level(0)` and uses the clear in its pursuit restore. Clearing every tick was
  not done (the brief asked for max 0 each tick). If the mission itself raises stars, one clear
  at start will not remove them — the per-tick `SET_MAX_WANTED_LEVEL(0)` stops new ones being
  gained.
- The reference's `benchmark_conditions` also sets clock 17:45 and weather sunny; neither is a
  contact protection and both change what is drawn, so they are not ported here.
- Whether the title's own traffic still spawns with the five density multipliers at 0.0 under
  `moving` is unchanged from L4b (that is the reference's `no_population`); `off` is the arm that
  shows the title's traffic as the owner has it.
- No live run was possible here: the capture, replay, traffic mode and wanted natives are claims
  owed to the Wine gate.

## 8. Verifier finding F1 and its fix (verify-1, before merge)

Verifier report `run-dirs/fleet/s36/s36-l4e-input-verify-1.md`: **FAIL**, one blocking finding;
everything else passed (host pad publication, CSV/legacy parse, button replay, wanted natives and
RVAs, no unexpected writes, docs, tests).

**F1 (blocking):** `apps/larp/src/script_play.rs` truncated the lane corridor to 20 m with
`corridor_ahead` (a variable-length `Vec`, shorter than 26 whenever the recorded vehicle covers
more than 20 m in 2 s, i.e. above 10 m/s; measured on `route-ourpath-2.csv`: in-car median
21.09 m/s, first len-13 corridor at t≈110.45 s, 47/87 sampled in-car times at len ≤ 13), but the
reference's driver-scouting loop still indexed it with the fixed full-corridor steps
`route[LANE_SAMPLES / 2]` (`route[13]`) and `route[LANE_SAMPLES - 1]` (`route[25]`). On a shorter
corridor that is `index out of bounds`, caught by the hook (`the tick panicked; later ticks still
run`), so every lane step aborted its tick before the drive/pad/divergence writes — the default
`moving` mode was broken in every in-car stretch above ~19 m/s. The lane record and findings
missed it; the `corridor_ahead` test only checked its own length.

Fix, test first:

| sha | subject | files and counts |
|---|---|---|
| `81c31e0b` | `test(game): the lane scouting steps clamp to the kept corridor (a truncated corridor shorter than LANE_SAMPLES/2 must not index past the end — verifier F1)` | 1 file, **32 insertions(+)** — `crates/larp-game/src/script_play.rs` (`a_scouting_step_never_indexes_past_a_truncated_corridor`: full 26-point corridor gives goals 13 and 25 unchanged; an 8-point corridor gives goal 7 for both steps; every kept length 1..=26 of a `corridor_ahead` result gives a goal that is a kept point; empty corridor -> `None`) |
| `fe5763c1` | `fix(game,larp): lane scouting clamps to the kept corridor (scout_goal — LANE_SAMPLES/2 and LANE_SAMPLES-1 on the 20 m truncated corridor no longer index past the end; verifier F1); docs row notes the clamp` | 3 files, **25 insertions(+), 5 deletions(-)** — `crates/larp-game/src/script_play.rs` (pure `scout_goal(route, step) -> Option<CorridorPoint>`: the goal at `step` clamped to the last kept point, `None` only for an empty corridor), `apps/larp/src/script_play.rs` (`lane_reserve` uses `scout_goal(&route, step)` instead of `route[index]`, and returns early on an empty corridor before the `route[0]` uses; no other fixed-index use of the truncated corridor exists — `intercepts` iterates and the `route[0]` gap reads are behind the guard), `docs/environment-variables.md` (the `LARP_SCRIPT_ROUTE_PLAY` traffic sentence names the clamp) |

RED: `81c31e0b` (test only) host `cargo test --locked -p larp-game --lib` — **7 errors**
(`E0425` cannot find function `scout_goal`), exit 101. After `fe5763c1`: host **117 passed,
0 failed** (116 + 1 new).

Gates on the final tree (0 active `leotux*` units before each cargo command; same environment as
§3):

- `cargo test --locked -p larp-game --lib`: **117 passed, 0 failed**.
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**, 0 errors,
  0 warnings.
- the same arm + `--features diagnostics`: **exit 0**, 0 errors, 0 warnings.
- docs loop `for t in tests/test_*.py; do python3 -I "$t"; done`: **11 of 11 OK**;
  `python3 -I scripts/check_no_game_data.py` exit **0**; `python3 scripts/tests/test_larp_run.py`
  **70 tests OK**.

Corrections to earlier sections (forward, per the verifier's notes):

- §7 first bullet's premise and §3's pad sentence: the evidence runs do **not** use SDL (the logs
  say `host pads: from XInput, which sees no DualShock 4 or DualSense: SDL3.dll not loaded`); the
  owner's DualShock 4 reaches host slot 0 through the **native PlayStation HID fallback**
  (`host::Host::pad` fills `ps_cache` from `playstation::pads_into` and returns `ps_cache[0]` when
  XInput slot 0 is empty). Same conclusion: the DS4's presses land in host slot 0 and are
  recorded; a keyboard-only session still records zeros (the keyboard stand-in is the separate
  `FALLBACK` device, merged after `source.pad`).
- §5's "never touches parked cars" is about **existing** parked cars: the default `moving` writes
  `SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME = 0` each tick like the other four density
  natives, so no new parked/ambient spawns appear while it runs (the reference's `no_population`);
  `off` is the arm that shows the title's traffic as the owner has it.
- `corridor_ahead` filters by straight-line distance from the first point (not a contiguous
  prefix along the route): a hairpin can keep a point > 20 m along the route, and a middle point
  can be dropped while a later one is kept (asserted by its test). `intercepts` keeps the
  samples' own `i * 0.08` dt, so timing stays consistent.
- A recorded vehicle-bound button press (e.g. A) during a car segment is replayed on top of the
  follower's steering/throttle (the brief's plain OR); the follower never writes `pad.buttons`.
  Worth watching when the owner re-records.

Owed to the Wine gate: that the default `moving` lane steps run through the in-car stretches
with no tick panic (the len ≤ 13 stretches of `route-ourpath-2.csv` above ~19 m/s included) and
that the scouting still reaches the cars near the kept end of the 20 m corridor.
