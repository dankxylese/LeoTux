# Lane s36-l4a-recorder — read-only route recorder (LARP_SCRIPT_ROUTE_RECORD)

Branch `lane/s36-l4a-recorder`, worktree `worktrees/s36-l4a-recorder`, base master `1753cca7`
(s36 L3 merged). Brief: `run-dirs/fleet/s36/s36-l4a-recorder-brief.md`; common brief
`run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l4a-recorder-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/script_hook.rs` (`rendered_camera`, native tables) and
`../pengvin/crates/pengvin-core/src/measurement/view.rs`.

Nothing was launched: no title, no Wine, no Windows test binary. `cargo check` (Windows target) and
host `cargo test -p larp-game --lib` only; no build, merge, push or history rewrite.
`crates/larp-shader` untouched; `TODO.md`, the register, the tracker and `performance.jsonl`
untouched. No game data committed; no title or publisher named.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `cbfb55df` | `test(game,larp): the route recorder's CSV layout, native call wrappers, table entries and path switch` | 5 files, **374 insertions(+)** — `crates/larp-game/src/script_route.rs` (new, tests only), `crates/larp-game/src/lib.rs` (+`pub mod script_route;`), `crates/larp-game/src/hooks.rs` (new table-entry test), `apps/larp/src/script_route.rs` (new, tests only), `apps/larp/src/main.rs` (+`mod script_route;`) |
| `5bb4b641` | `feat(game): route recorder's pure pieces — CSV sample, native call wrappers, verified camera table entries` | 2 files, **252 insertions(+), 5 deletions(-)** — `crates/larp-game/src/script_route.rs` (`CSV_HEADER`, `ROUTE_NATIVES`, `Sample`/`Vehicle`/`Camera`, `row`, `handle`, `speed`, `heading`, `coords`, `velocity`, `camera_yaw_pitch_deg`, the seven call wrappers, `rate_hz`, `header_needed`, and the `Gate`/`Skip`/`decide`/`unpack` re-exports), `crates/larp-game/src/hooks.rs` (four new public native id constants, table 57 -> 59 entries, the two new camera handlers) |
| `4e7c5883` | `feat(larp): route recorder — LARP_SCRIPT_ROUTE_RECORD CSV of player, vehicle and camera per frame on the probe's detour` | 3 files, **395 insertions(+), 48 deletions(-)** — `apps/larp/src/script_route.rs` (switch, append CSV, header into an empty file, sample writer, periodic log lines, flush at exit), `apps/larp/src/script_probe.rs` (combined install gate for both switches, one detour, seven-handler scan when the recorder asks, tick samples when recording, probe lines/counters only when `LARP_SCRIPT_PROBE` asked), `apps/larp/src/run.rs` (comment, `script_route::report()` at exit) |
| `74e80ddf` | `chore(manifest,docs): classify LARP_SCRIPT_ROUTE_RECORD runtime-only and document its CSV and lines` | 2 files, **5 insertions(+)** — `crates/larp-gpu/src/pipeline/manifest.rs` (`RUNTIME_ONLY` with a comment), `docs/environment-variables.md` (one row) |
| `410a63b4` | `test(scripts): the script route lines are not host lines` | 1 file, **10 insertions(+)** — `scripts/tests/test_larp_run.py` (`test_parse_ignores_the_script_route_lines`) |
| `84251f15` | `test(game,larp): the route recorder refuses relative and in-repo output paths` | 2 files, **54 insertions(+), 3 deletions(-)** — `crates/larp-game/src/script_route.rs` (path-policy test), `apps/larp/src/script_route.rs` (path tests: accepted path is absolute outside the tree, relative and in-repo refused) — verifier 1, test first |
| `0dfffd55` | `fix(larp,game,docs): route CSV path must be absolute and outside a source tree (ensure_outside_repo)` | 3 files, **58 insertions(+), 10 deletions(-)** — `crates/larp-game/src/script_route.rs` (`PathRefusal`, `check_output_path`), `apps/larp/src/script_route.rs` (`route_path_from` and `open` refuse with one warning before any file is created), `docs/environment-variables.md` (row updated) |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat); the
verifier-1 fix commits `84251f15` and `0dfffd55` above are listed with the original six, and this
text corrects the record under a later commit whose own stat a commit cannot cite.

## 2. Measured RED (tests first)

- Original RED at `cbfb55df`: host `cargo test --locked -p larp-game --lib --no-run` — predicted
  unresolved `crate::script_route` items and the four new `NATIVE_*` constants; measured **53
  errors** (`E0422`, `E0425`, `E0432`, `E0433`), `could not compile larp-game (lib test)`, exit
  **101**. Windows `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`:
  predicted unresolved `super::route_path_from`; measured
  `error[E0432]: unresolved import super::route_path_from` at `apps/larp/src/script_route.rs:5:9`,
  `could not compile larp (bin "larp" test)`, exit **101**.
- After `5bb4b641` / `4e7c5883`: both arms exit 0, zero warnings (section 3).
- Verifier-1 fix RED at `84251f15`: predicted unresolved `check_output_path` / `PathRefusal`;
  measured host `cargo test --locked -p larp-game --lib --no-run`: **10 errors** (`E0425`,
  `E0433`), `could not compile larp-game (lib test)`, exit **101**. After `0dfffd55`: host 89
  passed, both `-p larp` arms exit 0, zero warnings.

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty before every cargo
command.

- `cargo test --locked -p larp-game --lib` (host, pure crate, no Wine/Windows): **89 passed,
  0 failed** — the 76 existing plus 13 new (`script_route::tests` 12: CSV header/columns, row
  formatting with and without vehicle/camera, handle, speed, result decoding including rotation
  order 2 yaw/pitch, fake-handler layout checks for all seven call wrappers, gate parity with
  `script_probe::decide`, rate and header rules, and the path-policy refusal test; plus
  `hooks::tests::script_hook_natives_cover_the_route_recorder`).
- `cargo check --locked -p larp-game --target x86_64-pc-windows-msvc --tests`: **exit 0**,
  0 errors, 0 warnings (39.95s).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**,
  0 errors, 0 warnings (12.22s).
- The same `-p larp` arm with `--features diagnostics` appended: **exit 0**,
  0 errors, 0 warnings (14.15s).
- Re-run after the verifier-1 fix `0dfffd55`: host `cargo test --locked -p larp-game --lib`
  **89 passed, 0 failed**; `-p larp --target x86_64-pc-windows-msvc --tests` **exit 0**, 0
  warnings (15.05s); the same with `--features diagnostics` **exit 0**, 0 warnings (9.08s).
- Docs and no-game-data checks (`python3 -I`): 11 of 11 `tests/test_*.py` files pass
  (check_no_game_data 8, cli_flags 4, design_rows 4, links 7, list_items 3, pr_template 2,
  repeated_lines 2, repo_paths 3, table_ids 2, table_rows 2, run_log 14);
  `python3 -I scripts/check_no_game_data.py` exit **0**;
  `python3 -I scripts/tests/test_larp_run.py` **68 tests OK** (the new
  `test_parse_ignores_the_script_route_lines` included).
- Static read-only scan of the retail executable (L1 method, script not committed): the four
  route native ids each occur once as `48 B9 <id>` in `.text`, in a `.pdata` function starting at
  the expected RVA and passing `handler_shape` — `GET_ENTITY_HEADING` `0x91D0AAF83DCF226A` @
  `0x3c09ed0`, `GET_ENTITY_VELOCITY` `0x27306B56B7FA2D4E` @ `0x3c0aab0`,
  `GET_FINAL_RENDERED_CAM_COORD` `0x13D4BE90ACAD1FDA` @ `0x3cd2f10`,
  `GET_FINAL_RENDERED_CAM_ROT` `0x7A22D9359FD97A42` @ `0x3cd3090`.

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- `apps/larp` unit tests `the_route_recorder_path_is_unset_by_default`,
  `the_route_recorder_path_is_the_value_given` and
  `the_route_recorder_refuses_a_relative_or_in_repo_path` (the binary needs Windows; no Windows
  test binary may be run here). The path parsing (`route_path_from`) is the same
  `larp_core::switch::unquoted` the probe switch uses and calls the same
  `larp_core::ensure_outside_repo` check `LARP_LOG_FILE` does; the refusal logic itself is
  host-tested in `larp-game::script_route::tests::a_route_output_path_must_be_absolute_and_outside_a_source_tree`.
- The installed detour and recording itself: an `LARP_SCRIPT_ROUTE_RECORD=<path>` run driven by the
  owner, its CSV rows, the `script route:` INFO lines, and whether the seven getters are safe and
  meaningful at `script_call` entry in the live title.
- `larp-gpu` manifest guard tests: `larp-gpu` does not compile on the Linux host, so only the
  `-p larp` cargo-check arms compiled the manifest here.

## 4. What changed

### Switch and install

- `LARP_SCRIPT_ROUTE_RECORD=<path>`: runtime-only, off when unset, empty or all whitespace; one
  pair of surrounding double quotes and whitespace stripped as the runtime switches do; the path
  must be **absolute** and **outside every source tree** (`larp_core::ensure_outside_repo`, the
  same rule `LARP_LOG_FILE` follows — rule #1: game-derived data never lands in the repo). A
  relative path or one inside a source tree is refused with one warning naming the reason
  (`the path is not absolute` or the policy's `refusing to use ... inside the larp source tree`
  text) **before any file is created**, `route_path_from` returns `None`, and nothing is installed.
  `LARP_SCRIPT_PROBE=1` is **not** required and `LARP_SCRIPT_ROUTE_RECORD`
  does not turn the probe's log lines on. One switch, one install: when either asks, `script_probe::install`
  runs the `find_handlers` scan and places the one `script_call` detour; the recorder's scan covers
  the seven `ROUTE_NATIVES` (the probe's three first, then `GET_ENTITY_HEADING`,
  `GET_ENTITY_VELOCITY`, `GET_FINAL_RENDERED_CAM_COORD`, `GET_FINAL_RENDERED_CAM_ROT`), the
  probe-only scan still covers exactly its three. Any missing id or RVA mismatch warns and installs
  nothing. An unwritable CSV path warns once and installs nothing (the header is written into an
  empty file before the detour is placed). Probe-only behaviour and its lines are unchanged.
  `open()` re-checks the same path policy before `OpenOptions::create/append` as belt-and-braces.
- `SCRIPT_HOOK_NATIVES` grows 57 -> 59: the two camera handlers (`GET_FINAL_RENDERED_CAM_COORD`
  `0x3CD2F10`, `GET_FINAL_RENDERED_CAM_ROT` `0x3CD3090`) join the existing `GET_ENTITY_HEADING`
  `0x3C09ED0` and `GET_ENTITY_VELOCITY` `0x3C0AAB0` entries (now referenced through the four new
  `NATIVE_*` constants).

### Per-frame sample and CSV

One sample per world frame under the probe's gate (`decide`, unchanged): frame new in
`FRAME_NUMBER`, outermost script call on the script thread, TLS VM-ready, instance and script id
present, `THIS_SCRIPT` finding the script; the same TLS set/restore and `TICKING` re-entry guard.
The tick reuses the ped handle, ped coordinates and vehicle handle the probe already read; the
recorder adds entity heading, vehicle coordinates/heading/velocity, and the rendered camera's
position and rotation. A null ped writes a row of zeros without calling an entity or camera
native; a null vehicle writes zero vehicle fields. No native that writes game state is called.

CSV columns (23, header written only into an empty file; append; flushed every 60 samples and at
exit):

| column | source |
|---|---|
| `frame` | `FRAME_NUMBER` (title world frame) |
| `seconds` | wall-clock seconds since the recorder's start (the install, before the title runs), 3 decimals |
| `script_id` | the gate's script id |
| `ped` | raw two-cell handle `0x<lo>:0x<hi>` (from `PLAYER_PED_ID`) |
| `ped_x`, `ped_y`, `ped_z` | `GET_ENTITY_COORDS(ped, true)` |
| `ped_heading` | `GET_ENTITY_HEADING(ped)`, degrees |
| `in_vehicle` | 1 when the vehicle handle is non-zero, else 0 |
| `vehicle` | raw two-cell handle from `GET_VEHICLE_PED_IS_USING(ped, 0)` |
| `vehicle_x`, `vehicle_y`, `vehicle_z` | `GET_ENTITY_COORDS(vehicle, true)` |
| `vehicle_heading` | `GET_ENTITY_HEADING(vehicle)`, degrees |
| `vehicle_vx`, `vehicle_vy`, `vehicle_vz` | `GET_ENTITY_VELOCITY(vehicle, u32::MAX)`, m/s |
| `vehicle_speed` | velocity magnitude in m/s |
| `cam_x`, `cam_y`, `cam_z` | `GET_FINAL_RENDERED_CAM_COORD()` |
| `cam_yaw_deg`, `cam_pitch_deg` | `GET_FINAL_RENDERED_CAM_ROT(2)` rotation order 2 `[pitch, roll, heading]` radians; yaw is heading |

Real values print with 4 decimals; handles `0x<lo>:0x<hi>`; null vehicle/camera fields are zero.

### Logging

At `INFO` on the `larp::script_route` target under the `script route:` prefix: one start line in
the install (path, `natives=7`), a `first sample` line, one `samples` line every 600 samples with
`samples`, `hz` (samples over seconds since start) and a `last=` summary (frame, raw ped handle,
ped coords/heading, vehicle handle/coords/heading/speed or `none`, camera coords/yaw/pitch or
`none`), and a `recording flushed at exit` line (`run.rs` calls `script_route::report()`). A write
failure warns once and stops writing; a bad path warns once before any install.

### Manifest / docs / scripts

- `LARP_SCRIPT_ROUTE_RECORD` in `RUNTIME_ONLY` only (read in `apps/larp`, like `LARP_SCRIPT_PROBE`).
- `docs/environment-variables.md`: one row (path semantics, seven natives, exact CSV columns, log
  lines, read-only, runtime-only).
- `scripts/tests/test_larp_run.py`: `malformed_lines` stays 0 with the three `larp::script_route`
  INFO lines.

## 4b. Verifier-1 correction: CSV output path policy (F1)

The fresh-context verifier (report `run-dirs/fleet/s36/s36-l4a-recorder-verify-1.md`) found one
blocking policy issue: the recorder passed `LARP_SCRIPT_ROUTE_RECORD` straight to
`OpenOptions::create/append/open`, with no absolute-path requirement and no
`larp_core::ensure_outside_repo` check (compare `LARP_LOG_FILE`'s `open_log` in
`crates/larp-core/src/logging.rs`). A relative path resolved against cwd and a path inside the
repository was accepted, so title-derived route data could be written into the repo — against
`crates/larp-core/src/policy.rs` rule #1 and `AGENTS.md`.

What changed (`84251f15` test first, `0dfffd55` fix):

- `crates/larp-game/src/script_route.rs`: new `PathRefusal` (`Relative` / `InsideRepo`) with a
  display reason and `check_output_path(&Path)`: a non-absolute path is `Relative`; otherwise it
  calls `larp_core::ensure_outside_repo(path)` (the same policy `LARP_LOG_FILE` uses).
- `apps/larp/src/script_route.rs`: `route_path_from` runs `check_output_path` on the stripped
  value; on refusal it logs one warning naming the reason
  (`LARP_SCRIPT_ROUTE_RECORD: <path>: <reason>; recording nothing`) and returns `None`, so the
  install sees no route request and installs nothing. `open()` also re-checks the policy before
  `OpenOptions::create/append` (defence in depth; it warns once and returns `None`). The path
  policy is checked **before any file is created or opened**.
- Tests: host `script_route::tests::a_route_output_path_must_be_absolute_and_outside_a_source_tree`
  (relative `route.csv` and `../route.csv` refused with a reason mentioning `absolute`; paths
  under the crate and repo root refused with the policy's `source tree` reason; a path under
  `std::env::temp_dir()` — the scratch dir outside the tree — accepted, no file created); the
  apps path tests updated (accepted path is an absolute outside tree; relative, parent-relative
  and in-repo paths refused).
- `docs/environment-variables.md`: the row's value column now states an absolute path outside
  every source tree and the refusal before any file is created.

The verifier's N1 note stands as recorded and is kept fail-closed per the brief: the CSV is still
opened (and its header written) before the detour is placed, so a failed detour can leave a
header-only CSV; an unwritable route path still suppresses the probe when both switches are on.
The refused-path warning happens before any file is opened/created, unlike the unwritable-path
case where `open` fails without a file. `vehicle_speed` remains the 3D velocity magnitude in m/s
(N5); roll/target remain open questions.

## 5. Notes for the fresh-context verifier

- Check the detour sharing: `script_probe::install` gates on either switch, scans seven ids only
  when the recorder asks, places one detour, and logs the probe line only when `LARP_SCRIPT_PROBE`
  asked; probe-only behaviour and lines must match L3 (`probe.asked` gates the tick lines and exit
  summary). An unwritable path warns once and installs nothing, even if the probe also asked.
- Check the seven call layouts against the reference: `GET_ENTITY_HEADING(entity)` = two cells,
  1 result; `GET_ENTITY_VELOCITY(entity, u32::MAX)` = three args, 2 results; camera coord no args,
  2 results; camera rot `[2]`, 2 results; vehicle `[ped0, ped1, 0]`; coords `[entity0, entity1, 1]`;
  `PLAYER_PED_ID` no args, 2 results — the host fake-handler tests pin each one.
- Check the CSV stays 23 columns for every path (null ped/vehicle/camera rows included), that the
  header goes only into an empty file, and that `seconds`/`hz` are computed from the recorder's
  start `Instant` (initialized at install).
- Check read-only: only the getters above are called; a tick writes only the TLS current script
  thread/id (restored) and the CSV; the only title memory patched is `script_call`'s first 14 bytes
  at install.
- Check the new camera table entries: ids/RVAs against the reference `CAMERA_NATIVES`
  (`0x13D4_BE90_ACAD_1FDA` @ `0x3CD_2F10`, `0x7A22_D935_9FD9_7A42` @ `0x3CD_3090`), uniqueness and
  the static scan result in the findings file.
- Check the path policy (verifier-1 F1): `check_output_path` requires absolute and calls
  `larp_core::ensure_outside_repo`; `route_path_from` refuses with one warning before any file is
  created; `open` re-checks; refusal returns `None` so the install places nothing.
- `vehicle_speed` is the 3D velocity magnitude; the reference's `rush_hour` log uses horizontal
  speed in km/h. Confirm the replay lane wants magnitude in m/s (stated in record and module doc).

## 6. Open questions

- Whether the seven getters are safe and return meaningful values at `script_call` entry in the
  live title (the reference calls them from its `script_interpret`/route path); the orchestrator's
  `LARP_SCRIPT_ROUTE_RECORD=<path>` run with the owner driving is the evidence.
- Whether a route CSV should also carry camera roll or the `IS_GAMEPLAY_CAM_RENDERING`/
  cutscene state (the reference's `View` also tracks a forward vector and target; the brief asked
  for yaw/pitch and position, and roll is dropped).
- `GET_ENTITY_SPEED` exists in the reference table (`0x5ACC_207E_0494_5AEF` @ `0x3C0_A900`,
  statically verified here) but the reference route does not call it; `vehicle_speed` is derived
  from `GET_ENTITY_VELOCITY` instead.
- If the recording path's directory does not exist the install refuses and logs one warning; the
  owner/orchestrator should create the session directory first (the brief says keep the CSV under
  a run-dirs path, not the repo).
