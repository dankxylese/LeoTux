# Lane pad-silent-neutral — 2026-12-10 — a quiet pad must not read as a disconnected one

Branch `lane/pad-silent-neutral`, worktree `worktrees/pad-silent-neutral`, from master `adff5399`.
Full walk-through with the consumer table: `run-dirs/fleet/pad-silent-neutral-findings.md`.

| commit | what |
|---|---|
| `f812a561` | test-first, tests alone. Five tests: (a) a quiet pad stays listed with its id and a neutral state, (b) a held button/stick/trigger is not held after the silence, (c) a pad that has not reported yet is still skipped (renamed from `..._and_skips_silent_pads`), (d) the slot stays connected across the quiet window through the real `State::update`, and the neutral state is all zero. Predicted RED: `error[E0599]: no associated function or constant named 'neutral' found for struct 'gameinput::PadState'`, 7 sites, `error: could not compile 'larp-hle' (lib test)` — the test target does not build, so none can run. Measured: exactly that, with the fix stashed. |
| `7ca5d9e6` | `PadState::neutral()` (every button released, sticks centred, triggers 0; written field by field so a new field must say what a released pad holds) and the quiet path wired to it: `set(None, Some(None))` → `set(Some(PadState::neutral()), Some(None))`. `touchpad.reset()` and the cleared pulse stay. The 'not answering' path and every read-failure exit are untouched. |
| this commit | this log. |

## What it fixes

The reader's quiet path — a `QUIET_MS` (500 ms) overlapped wait that ran out with the read still
pending — wrote `set(None, Some(None))`. `Pad.state` went `None`, `fill_states_at` (`:1379`,
`pad.state?`) lists a pad only when it has a state, and the hub's slot is
`connected = value.is_some()` (`gameinput.rs:1065`), so a connected pad whose reports paused read as
a disconnected controller: the title's 'Controller Disconnected' screen, with one button press (one
report) bringing the pad back for a few seconds. The kernel log had no USB event and the layer logged
one connect and no disconnect.

The clearing the quiet path exists for is kept: a button or stick held when the reports stop is not
held afterwards. It is now a neutral state under the same connection id, so silence is not a removal.
Only the paths that mean a pad is gone still drop it: `full_reports` failing (`why="not answering"`),
the read-failure exits, and Sony's adapter reporting with no pad paired (`dongle_empty`).

Consumers checked (file:line in the findings file): `fill_states_at`, `pads_into`'s ordering,
`Pad.state`'s doc, `slots()`, `present()`, `rumble`/`PS_SLOT_IDS`/`Host::rumbler`, `ACTIVITY`,
`taps`, `any_pad`/`fallback`, `stats::changed`, the reading history, the touchpad reset and pulse, and
every `on_pad_disconnected` path. Two consequences worth naming: a quiet pad no longer shifts another
pad's slot (`ps_cache.get(empty_before)` indexes the HID list), and a quiet pad keeps the slot id its
rumble is addressed to.

## Tests

Five, as above. The crate cannot be tested on the host at all — `cargo test -p larp-hle --lib` on
Linux fails in `windows-future 0.3.2` (`cannot find function 'submit' in crate
'windows_threading'`) — so all five are Wine-gate tests: they compile for `x86_64-pc-windows-msvc`
(`--tests` clean) and the orchestrator runs them.

Measured instead, on the host: `PadState`, `Pad` and `fill_states_at` copied verbatim into a `rustc`
harness with the quiet path as master writes it and as the fix writes it, plus the hub's
`connected = value.is_some()` as a function. All assertions hold, including, executed, the bug (no
state → not listed → slot disconnected) and the fix (neutral → listed, same id, all zero, the held
button gone). Mutants killed: the quiet path keeping the last state; the listing dropping a pad that
holds nothing.

## `QUIET_MS`

Left at 500 ms. It now decides only "release what was held" rather than "hide the pad"; a pad that
really leaves still leaves at once through the 'not answering' and read-failure paths, which do not
consult it. Nothing here shows 500 ms is wrong, and only a pad with a real >500 ms stall can say.

## Gate

`cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` clean at `7ca5d9e6`, clean with
`--features diagnostics`, clean with `--tests` and no warnings. No game unit was active during any
cargo run of this lane; nothing was run under Wine, no game launched.

Only a pad can settle that a connected, lit pad pauses its reports for >500 ms while still answering
feature reports, that the title then stays in the game with its rumble and slot intact, and whether a
pad that is really gone can still answer `full_reports` (if one can, it now stays listed as neutral —
by design).
