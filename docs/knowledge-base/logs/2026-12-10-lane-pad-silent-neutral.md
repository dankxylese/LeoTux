# Lane pad-silent-neutral — 2026-12-10 — a quiet pad must not read as a disconnected one

Branch `lane/pad-silent-neutral`, worktree `worktrees/pad-silent-neutral`, from master `adff5399`.
Full walk-through with the consumer table: `run-dirs/fleet/pad-silent-neutral-findings.md`.

| commit | what |
|---|---|
| `f812a561` | test-first, tests alone. Five tests: (a) a quiet pad stays listed with its id and a neutral state, (b) a held button/stick/trigger is not held after the silence, (c) a pad that has not reported yet is still skipped (renamed from `..._and_skips_silent_pads`), (d) the slot stays connected across the quiet window through the real `State::update`, and the neutral state is all zero. Predicted RED: `error[E0599]: no associated function or constant named 'neutral' found for struct 'gameinput::PadState'`, 7 sites, `error: could not compile 'larp-hle' (lib test)` — the test target does not build, so none can run. Measured: exactly that, with the fix stashed. |
| `7ca5d9e6` | `PadState::neutral()` (every button released, sticks centred, triggers 0; written field by field so a new field must say what a released pad holds) and the quiet path wired to it: `set(None, Some(None))` → `set(Some(PadState::neutral()), Some(None))`. `touchpad.reset()` and the cleared pulse stay. The 'not answering' path and every read-failure exit are untouched. |
| `07910bb9` | test-first, on the verifier's finding: the five above built the post-quiet pad by hand, so mutating the reader back to `set(None, …)` left them all green. One test drives the quiet path's decision through `quiet_state(dongle)`: a real pad is `Some(neutral)` and holds nothing, the DualShock 4 adapter is `None`. Predicted RED: `error[E0425]: cannot find function 'quiet_state' in this scope`, 2 sites. Measured: exactly that. |
| `290ddcb5` | the seam and two narrow fixes it exposed: `quiet_state(dongle)` above `mod host`, called by the reader, so an adapter that goes quiet is not relisted as a phantom pad (master listed nothing for it, and the keyboard's stand-in pad went with it); and the quiet path keeps `set`'s return, so a rumble the title asks for during a silence is sent with the next read instead of sitting in `Pad.rumble` until the pad reports. |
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
the read-failure exits, and Sony's adapter — an empty one reporting with no pad paired
(`dongle_empty`), and any adapter that goes quiet, since its reports are the only place that says
whether a pad is on it. A pad paired on an adapter is therefore still unlisted by a silence, as on
master; telling it apart needs a field fed by every report, which is wider than this fix.

Consumers checked (file:line in the findings file): `fill_states_at`, `pads_into`'s ordering,
`Pad.state`'s doc, `slots()`, `present()`, `rumble`/`PS_SLOT_IDS`/`Host::rumbler`/`Pad.rumble`/
`wanted`, `haptics`, `ACTIVITY`, `taps`, `any_pad`/`fallback`, `stats::changed`, the reading history,
the touchpad reset and pulse, and every `on_pad_disconnected` path. Two consequences worth naming: a
quiet pad no longer shifts another pad's slot (`ps_cache.get(empty_before)` indexes the HID list), and
a quiet pad keeps the slot id its rumble is addressed to.

## Tests

Six. The five of `f812a561` as above, plus
`playstation::tests::a_quiet_pad_reports_a_neutral_state_and_a_quiet_adapter_does_not` in
`07910bb9`: the decision the reader calls, both cases. The reader's call site stays a review fact —
nothing short of a HID handle reaches `read` — so what is pinned is the decision and the list the
state feeds.

The crate cannot be tested on the host at all — `cargo test -p larp-hle --lib` on Linux fails in
`windows-future 0.3.2` (`cannot find function 'submit' in crate 'windows_threading'`) — so all six
are Wine-gate tests: they compile for `x86_64-pc-windows-msvc` (`--tests` clean) and the orchestrator
runs them.

Measured instead, on the host: `PadState`, `Pad` and `fill_states_at` copied verbatim into a `rustc`
harness with the quiet path as master writes it and as the fix writes it, plus the hub's
`connected = value.is_some()` as a function. All assertions hold, including, executed, the bug (no
state → not listed → slot disconnected) and the fix (neutral → listed, same id, all zero, the held
button gone). Mutants killed: the quiet path keeping the last state; the listing dropping a pad that
holds nothing; `quiet_state` returning `None` for every pad; `quiet_state` returning `Some(neutral)`
for the adapter.

## `QUIET_MS`

Left at 500 ms. It now decides only "release what was held" rather than "hide the pad". A pad that
really leaves still leaves: a read failure breaks out at once and never consults `QUIET_MS`, while a
pad that stops answering leaves one `QUIET_MS` wait later, since the `full_reports` check sits inside
the quiet branch. Nothing here shows 500 ms is wrong, and only a pad with a real >500 ms stall can
say.

## Gate

`cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` clean at `290ddcb5`, clean with
`--features diagnostics`, clean with `--tests` and no warnings. No game unit was active during any
cargo run of this lane; nothing was run under Wine, no game launched.

Only a pad can settle that a connected, lit pad pauses its reports for >500 ms while still answering
feature reports, that the title then stays in the game with its slot, id and rumble intact, that a
rumble asked for during the silence is felt when the pad reports again, and whether a pad that is
really gone can still answer `full_reports` (if one can, it now stays listed as neutral — by design).
