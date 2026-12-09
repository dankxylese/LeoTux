# Lane G — 2026-12-09 — upstream input: flight-claimed triggers and IJKL isolated from the fallbacks

Branch `lane/up-flightin`, worktree `worktrees/up-flightin`, from master `b8312692`.
Lane G of the upstream-import batch: one larpcity commit (`43620b3`, in the tree as
`refs/remotes/larpcity/main`) cherry-picked, its test read and named, the result logged.
No cargo, no launch, no run in this lane.

## Commits

- `ad4b6f53` — `fix(input): isolate flight-claimed triggers and IJKL from throttle and camera fallbacks (#3212)`,
  cherry-pick of `43620b3` with `-x` (origin recorded in the body). 2 files, +77 −21
  (`crates/larp-hle/src/modules/gameinput/mouse.rs`, `docs/controls-and-input.md`).
- No second commit was needed: the port brings its own test for exactly the isolation this lane
  exists to import (see Tests). Nothing else was added or adapted.

## Change

`crates/larp-hle/src/modules/gameinput/mouse.rs`, `mnk_pad` and two helpers split out of it:

- **Before:** two unconditional fallbacks read keys and mouse buttons in the pilot's seat as well
  as on foot. `bound_trigger` turned a held `LMB` / `RMB` into `RT` / `LT` whenever the trigger was
  not itself bound to a mouse button, and the right-stick fallback turned `I/J/K/L` into the look
  stick whenever the direct camera had not already pushed it. A control also claimed by a `flight`
  bind (e.g. `flight_fire = MOUSE1`, `flight_yaw_left = X`, `flight_pitch_down = I`) therefore did
  two things at once in the pilot's seat.
- **After:** `trigger_for_seat(keys, mb, vk, hard_bit, hard_vk, flying, flight)` skips both the
  configured bind and the hard mouse-button bit when `flying && flight.claims(...)` — so a claimed
  `LMB` / `RMB` no longer bleeds into throttle / brake (`RT` / `LT`), and a claimed key (the `X` of
  `shoot_key` when `flight_yaw_left = X`) no longer does either. `ijkl_right_stick(...)` applies the
  same `flying && flight.claims(vk)` exclusion per axis before `normalize_unit_circle`, so a claimed
  `I` / `J` / `K` / `L` no longer also spins the camera. The unclaimed fallback is untouched: `RMB`
  still drives `LT`, `LMB` still drives `RT`, and IJKL still steer the right stick on foot.
- `flight.claims(vk)` is `FlightBinds::all()` (`mouse.rs:505`) — a pure read of the resolved
  bindings; the commit adds no state.

Our delta in the same files is untouched. `git diff 43620b3 -- crates/larp-hle/src/modules/gameinput/mouse.rs
docs/controls-and-input.md` shows only our own hunks and nothing of the port's:

- `mouse.rs:2786-2791` the `F12` comment and `mouse.rs:2817` the `0x7B /* VK_F12 */` auto-center
  arm (moved off `F8`), byte-identical to master;
- `docs/controls-and-input.md:36-52`, our `F7` / `F8`(+`F9`) / `F11` / `F12` rows and their note.

The port's own hunks are at `mouse.rs:3150`, `:3193`, `:3228`, `:3303`, `:3404` and `:5288` — none
of them within 350 lines of the `F12` arm or the `gameinput.rs` `F7`/`F8`/`F9`/`F11` work, and
`gameinput.rs` is not in the commit.

The cherry-pick reported an *automatic merge* of both files (master carries our `F12` and doc
rows where the fork's parent did not). Adaptation: none — the merged file is upstream's post-commit
version in every region the commit touches, and only our hunks differ against `43620b3`.

## The mnk gap this closes

On PC mouse & keyboard the pilot's seat had two fallbacks that ignored the flight bindings:

1. `LMB` / `RMB` were hard-wired to `RT` / `LT`. A player who binds the aircraft's fire to the
   mouse (`flight_fire = MOUSE1`, the natural PC choice) fired *and* opened the throttle on the
   same click; the same for `LMB` bound to yaw or roll.
2. `I` / `J` / `K` / `L` were the arrow-style right-stick fallback with no seat awareness. Bind
   pitch or roll to those keys and the aircraft pitched / rolled *and* the camera swung.

Neither fires from any default profile (`controls.ini` Classic PC preset binds the flight keys to
`W/S/A/D`, `Q/E`, `Space`, `G` and the numpad, none of them `LMB`/`RMB` or `I/J/K/L`), so the
visible default behaviour is unchanged — this is a gap for anyone who rebinds flight onto a mouse
button, `X` (the `shoot_key`), or `I/J/K/L`. It is fixed only where it must be, by seat.

## Tests

The port adds one test — no other test in the commit, and none needed to be added here:

- `modules::gameinput::mouse::tests::flight_claimed_mouse_trigger_and_ijkl_do_not_bleed_into_throttle_or_camera`
  (`mouse.rs:5289`). One `#[test]`, ten assertions, over a bind map it parses itself
  (`flight_throttle_up = W`, `flight_pitch_down = I`, `flight_pitch_up = K`,
  `flight_roll_left = A, J`, `flight_roll_right = D, L`, `flight_yaw_left = X`,
  `flight_fire = SPACE, MOUSE1`) and `build_bindings`:
  - **On foot** (`flying = false`): `LMB` still drives `RT` through the hard fallback, and `X`
    (the default `right_trigger_vk`) still drives `RT`. This is the regression half — the
    fallbacks must not be narrowed on the ground.
  - **Flying**: `LMB` (claimed by `flight_fire`) drives nothing on `RT`; `X` (claimed by
    `flight_yaw_left`) drives nothing on `RT`; `RMB`, unclaimed, still drives `LT`.
  - **IJKL**: `I` steers the right stick on foot (`(0.0, 1.0)`), and `I`, `J`, `K`, `L` each yield
    `(0.0, 0.0)` while claimed by a flight bind.

  It pins the isolation in both directions (claimed → silent, unclaimed → unchanged) and would fail
  on the pre-commit code at two flying trigger assertions (`LMB`→`RT`, `X`→`RT`) and the four `ijkl_right_stick`
  ones. It exercises the helpers directly, so it needs no hook, no window, no capture and no game
  state — no `cfg(feature)`, no host, no device.

Checked before committing: `ks`, `parse_ini_text`, `build_bindings`, `FlightBinds::claims`,
`bound_vk_held`, `is_mouse_vk` and `normalize_unit_circle` all exist at this head with the
signatures the test uses, and `build_bindings`' defaults (`right_trigger_vk = b'X'`,
`left_trigger_vk = b'Z'`) make the on-foot assertions true rather than vacuous. Read, not compiled.

Nothing in the port resets or remembers a "claimed" flag, because no such flag exists to reset:
`flying = cfg.flight.any() && seat == AircraftPilot` is recomputed on every `mnk_pad` call from the
live `crate::vehicle::seat()`, and both helpers take it as a parameter, so on the first frame after
the pilot leaves the seat (or `F5` forces on-foot mode, or no flight key is bound) `flying` is
false and both guards short-circuit to master's behaviour. No leak between flights and none into
the on-foot profile.

## Gate command (the orchestrator's; not run here)

`larp-hle` is a Windows-target crate, so the test needs the target and the Wine runner, not a host
`cargo test`:

```sh
mkdir -p <project>/run-dirs/review-gates/lane-up-flightin && \
cd <repo>/worktrees/up-flightin && \
export PATH="$HOME/.cargo/bin:$PATH" && \
export WINEPREFIX="$HOME/.hermes/cache/scratch/wine-larp-hle" WINEDEBUG=-all && \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
  cargo test --locked -p larp-hle --lib --target x86_64-pc-windows-msvc -- --test-threads=1 \
  modules::gameinput::mouse::tests::flight_claimed_mouse_trigger_and_ijkl_do_not_bleed_into_throttle_or_camera
```

Expected shape (prediction, not a measurement): `running 1 test` … `test result: ok. 1 passed;
0 failed; 0 ignored`. The name is the filter, so a green total of 1 against this exact filter is
the whole claim; for a wider read, drop the filter to `--test-threads=1 gameinput::mouse` and add
this name to master's `larp-hle` lib serial (`git diff master..lane/up-flightin -- '*.rs' |
grep -c '^+.*#\[test\]'` reads 1).

Away from the gate, the repo checks that need no cargo were run on this head and pass:
`python3 -I scripts/check_no_game_data.py` (exit 0) and the nine `tests/test_docs_*.py` files
(all `OK`) — those cover the new log's links, table rows and list items. They say nothing about
the Rust.

## Unverified

- **Nothing in this lane was compiled or run** — no cargo, no Wine, no test (lane rule). The test
  is read, not measured; its RED against the pre-commit code is argued from the code.
- The gate has not been measured on this head, so the name has no green yet.
- **The seat itself** (`vehicle::seat()` reading `AircraftPilot`) is what turns the isolation on.
  If the seat probe never reports `AircraftPilot` on this platform, the fix is inert and so is the
  bleed it fixes. That is the same probe the `F12` auto-center and the flight keys already depend
  on, and it is unproven here.
- The aircraft pad mapping (`RT`/`LT`, `X`/`B` yaw, `RB` fire, `L3` gear) is the scheme of upstream
  PRs #482 and #794 and is documented as not yet verified in game. This lane only adds the claim
  exclusion around it; it does not verify the mapping.

## Risk

- **Low.** Two pure helpers plus a call-site swap, no new state, no new binding, no config or file
  format change. The narrowing is gated by `flying`, so on foot and in a car every path is exactly
  master's; in the pilot's seat the only change is that a control *also* bound to a flight action
  stops driving the fallback it duplicated.
- **Behavioural, not correctness:** someone who relied on `LMB` firing *and* throttling while
  flying loses the second action. That was the bug, and the unclaimed `RMB`/`LMB` path still works
  — but it is a change a player can feel, so it belongs in the notes at integration.
- Rolling back is one commit (`git revert ad4b6f53`); the docs row reverts with it.
- `rustfmt.toml` says `max_width = 100` and the five new assertions are 112–115 columns. The
  commit's code is kept byte-identical to upstream on purpose: the tree has no `cargo fmt --check`
  gate and 57 lines of this file already exceed the width on master. Not reformatted here.
