# Lane s36-l2-inputscript — `LARP_INPUT_SCRIPT` held keys, repeat, mouse turn rate + docs

Branch `lane/s36-l2-inputscript`, worktree `worktrees/s36-l2-inputscript`, cut at master
`e69f75d0`. Brief: `run-dirs/fleet/s36/s36-l2-inputscript-brief.md`; findings:
`run-dirs/fleet/s36/s36-l2-inputscript-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no `cargo build`. Only `cargo check`
(worktree-local target, two arms) and the docs/no-game-data scripts. No game data, no title or
publisher names. `TODO.md`, the work register, the tracker and `performance.jsonl` were not edited;
`crates/larp-shader` untouched; nothing merged, pushed or rewritten.

## 1. Commits

| sha | subject | files and counts |
|---|---|---|
| `f7ff4d2b` | `test(larp-hle): LARP_INPUT_SCRIPT key, repeat and mouse grammar (RED)` | `crates/larp-hle/src/modules/gameinput/script.rs` — 1 file changed, 42 insertions(+) |
| `66e58917` | `feat(larp-hle): LARP_INPUT_SCRIPT held keys, repeating steps and mouse turn rate` | `crates/larp-hle/src/modules/gameinput.rs` (+17/−15), `crates/larp-hle/src/modules/gameinput/script.rs` (+544/−58), `docs/environment-variables.md` (+25/−0) — 3 files changed, 586 insertions(+), 73 deletions(-) |
| this record's commit | `docs(knowledge-base): lane record — s36 L2 input script held keys, repeat, mouse turn rate` | this file only |

## 2. What changed

- **Keyboard keys** (`key press <name> [<ms>]`, `key down <name>`, `key up <name>`), names A–Z,
  0–9, SPACE, ENTER, ESCAPE, TAB, BACKSPACE and the arrows UP/DOWN/LEFT/RIGHT (case-insensitive).
  Mapped to Windows VKs (ASCII for letters/digits; SPACE 0x20, ENTER 0x0D, ESCAPE 0x1B, TAB 0x09,
  BACKSPACE 0x08; LEFT 0x25, UP 0x26, RIGHT 0x27, DOWN 0x28). `host::key_states` moved out of
  `mod host` into `gameinput` as a private helper (`gameinput.rs:414`) and is used by both the host
  `keys()` and the script, so there is no duplicated `MapVirtualKeyW` mapping. `Scripted::keys`
  unions the host keys with the script's held keys by `virtual_key`, the script winning on conflict,
  and script-held keys appear even while the host returns none for lack of focus. A key press
  schedules its release like a pad press; the latest step per key decides when it goes up.
- **Repeating steps**: `<when> every <period> until <until> <what>`, e.g.
  `5s every 1s until 60s press A`. `<when>`, `<period>` and `<until>` each accept `<seconds>s` or
  `f<frame>` and must use the same unit; period must be positive and `until >= first` (both checked
  at parse, so a bad line still refuses the whole script with `(line, message)`). Runtime keeps one
  `Step` and advances its `when` to the next occurrence after each firing; an occurrence <= `until`
  fires at the first poll at or after its moment. If several occurrences fall due in one poll, the
  latest is applied once (the same end state as applying all at `now`: press releases count from
  `now` and latest-step-wins per button).
- **Mouse motion**: `mouse <dx> <dy>` is a held turn rate in counts per second (fractional, signed).
  `MouseTurn` integrates elapsed time into integer counts with a fractional carry and returns counts
  through `Scripted::advance_at`; production `Scripted::advance` passes them to
  `crate::mousehook::add_motion`. `mouse 0 0` clears the rate and fraction and stops feeding the
  hook; it does not call `clear_motion` (that would also drop real mouse motion the host user made).
  **Gating relied on**: `add_motion` only accumulates while the mousehook's look hook is installed
  (`BASE != 0`, i.e. direct camera), and `take_motion` drains the accumulator and drops motion when
  the camera was not asked recently. The script accrues only while `camera_live()` is true and
  caps elapsed time at 100 ms per poll (`MOUSE_MAX_STEP`); `last_poll` advances on every poll, so
  idle time in menus, lost focus or a stall never accumulates into a burst when the camera first
  looks. Timing caveat (also in the module doc): rates accrue per input poll and require the direct
  camera (`LARP_MOUSE_CAMERA=direct`); the stick camera path is not driven.
- **Docs**: module doc in `script.rs` is the grammar reference. `docs/environment-variables.md` has
  a new `LARP_INPUT_SCRIPT` row in the Input table and a `### Scripted input (LARP_INPUT_SCRIPT)`
  section with the format table and one example. No new env var; the manifest already lists
  `LARP_INPUT_SCRIPT`.
- **Behaviour compatibility**: lines using only the old grammar parse to the same steps, and old
  pad-only behaviour is unchanged (keys() returns host keys untouched when no script key is held).

## 3. RED / test-first

- RED commit `f7ff4d2b` adds `parse_tests::new_words_parse_and_bad_lines_keep_their_line`, which
  compiles against the old API and fails on the first new line with the old parser's
  `not a step (press, down, up, stick, trigger)`. It covers all new words, BOM handling with new
  words, bad key/hold/mouse-rate lines, repeat bounds (`period`, `until` before first, malformed
  repeat, mixed units) and bad-line numbers.
- **Measured RED was not run**: larp-hle's test binary is a Windows target binary and this lane may
  not run Wine or Windows test binaries. The RED test is compile-clean by construction (it only
  calls the existing `parse`); the final `cargo check --tests` compiles it together with the new
  tests. The runtime assertions are therefore claims owed to the Wine gate.
- New tests in `script.rs` (also only runnable at the Wine gate): repeat firing at first/period/
  until in seconds and frames; key down/up/press release and host-merge (script wins, unfocused
  host-empty case); `MouseTurn` fractional accumulation, non-live no-accrual, 100 ms cap, `0 0`
  stop; and `Scripted` mouse steps driven through injected `advance_at` times. No test sleeps for
  seconds.

## 4. Gates (committed tree, worktree-local target)

Environment per common brief (clang-cl wrapper, llvm-lib, lld-link, cargo-xwin LIB,
`CARGO_BUILD_JOBS=1`, `nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`); no `leotux*` user
unit active before each check.

| arm | command tail | rc | warnings | time |
|---|---|---|---|---|
| `larp`, tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 (final; an earlier run had one `private_interfaces` warning on `key_states`, fixed by making it private) | 3m 45s cold / 3.04s re-check |
| `larp`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 42.61s |

Docs / no-game-data checks (run before the record commit):

- `for t in tests/test_*.py; do python3 -I "$t"; done` — 9 of 11 pass. Two pre-existing failures on
  the cut tree, both in `docs/knowledge-base/logs/2026-12-22-pengvin-comparison-benchmark-pickup.md`
  from master `e69f75d0`: `test_docs_cli_flags.py` flags a CLI option named there that no source
  file mentions, and `test_docs_links.py` flags a relative link `../../../run-dirs/fleet/2026-12-22-pengvin-comparison.md`
  that points outside the repository. Neither file was touched by this lane.
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

## 5. Not verified here / owed to the orchestrator

- **Wine gate**: run `larp-hle` tests (all new `parse_tests`/`tests` in `script.rs`, plus the moved
  `key_states` host test). The lane ran no Windows test binary.
- **Real route run**: the owner's held-X cutscene skip and any route using `key down X` / `key up X`,
  `every ... until ...`, and `mouse <dx> <dy>` are untested against the title. The route file is the
  orchestrator's.
- **Mouse camera live timing**: verified by unit tests with injected `camera_live`; the real
  `camera_live()` window and the 100 ms cap under the title's frame loop are owed to the run.

## 6. Open questions / notes

- `key` names accept only the brief's list (UP/DOWN/LEFT/RIGHT for arrows; no `ESC` alias, no
  `UP_ARROW`). If the route wants aliases, add them to `key()` and the docs table.
- Multiple repeating occurrences due in one poll are collapsed to the latest and logged as one
  `input script:` debug line. If per-occurrence logging is wanted for diagnosing skipped periods,
  that is a small change in `advance_at`.
- `mouse 0 0` hands the camera back by stopping the rate; it leaves the hook's accumulator alone
  (a `clear_motion` would also drop physical mouse motion). If the route expects pending script
  counts to be flushed on stop, say so.
- Script-held keys go through the same `Source::keys` path as host keys, so they also feed the
  existing keyboard-to-pad fallback while no pad is connected; that matches a physically held key.
- The pre-existing `test_docs_cli_flags.py` / `test_docs_links.py` failures from master `e69f75d0`
  remain; they are in the previous session's record, not this lane's to edit.

## 7. Verifier round-1 fixes (follow-up commit)

Master `751ffb58` (docs-gate fix for the previous session's record) was merged into this lane as
merge commit `cd67f3e5`; no conflicts. After that merge the whole docs loop is 11/11 OK.

- **Blocker fixed (tests only):** `MouseTurn::step` caps each call at `MOUSE_MAX_STEP` (100 ms), so
  the two mouse tests that assumed a 125 ms step was uncapped would have failed at the Wine gate.
  The cap stays in `step`; the tests now use capped deltas and pin the cap explicitly:
  `MouseTurn` 100 ms increments at 4 counts/s take three polls to reach 1 count; 125 ms at 8/s is
  `None` (0.8, not the uncapped 1), the next 125 ms poll yields `Some((1, 0))`, and a 30 s stall at
  100 counts/s yields `Some((10, -5))`, not 3000. The `Scripted` mouse test now checks `None` at
  +125 ms, `Some((1, 0))` at +250 ms, no accrual while not live at +375 ms, and `Some((1, -1))`
  at +1 s before the `1s mouse 0 0` step stops the rate (then inactive and `None` at +1125 ms).
- **Doc notes closed:** module doc and `docs/environment-variables.md` now say `<until>` must be
  at or after `<when>`, keywords are lowercase only, and a repeating `mouse` step keeps its rate
  after its last occurrence until the next `mouse` step. `Source::keys`'s doc in `gameinput.rs`
  now says the host's own keys are none while the title's window lacks focus (script keys are not
  gated that way).
- **Record correction, forward:** §3 above originally said the RED test commit `f7ff4d2b` covered
  "bad key/hold/mouse-rate lines, repeat bounds (`period`, `until` before first, malformed repeat,
  mixed units) and bad-line numbers". That was slightly overstated: the frame repeat-bound cases
  (`"f1 every f0 until f10 press A"`, `"f10 every f1 until f5 press A"`) and the bad-line-number
  assert were added in the feat commit `66e58917` (as were the value/code checks and the direct
  mouse/repeat/key tests); `f7ff4d2b` holds the 42-line parser test with the valid new lines, BOM
  with new words, unknown key, bad hold, bad mouse rates, zero period, seconds `until` before
  first, malformed repeat and mixed units. The production change in `66e58917` is unchanged.
- **Gates after this round** (merge `cd67f3e5` + working tree, no `leotux*` unit active):
  - `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` -> rc 0, 0 warnings,
    `Finished dev profile ... in 2.52s`.
  - same with `--features diagnostics` -> rc 0, 0 warnings,
    `Finished dev profile ... in 1.92s`.
  - `for t in tests/test_*.py; do python3 -I "$t"; done` -> 11/11 OK (master `751ffb58` fixed the
    previous session's record).
  - `python3 -I scripts/check_no_game_data.py` -> rc 0, no output.
- Tests are still claims until the Wine gate runs them; the arithmetic above was checked by hand
  against the capped `step`.
