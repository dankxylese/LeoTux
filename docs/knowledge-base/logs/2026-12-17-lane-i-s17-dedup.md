# Lane i-s17-dedup — the barrier merge's figures print in a release build

Register item **I-S17**: "s17's dedup counter — the `GLOBAL_ENTRIES`-per-call line prints on no line under
any switch set, so s17's accept line cannot be read from a log at all."

Branch `lane/i-s17-dedup`, worktree `worktrees/i-s17-dedup`, cut from master `107f1a2d`.
Nothing was launched, no game was run, no Windows test binary was built or run, nothing merged, pushed
or rewritten. `docs/knowledge-base/TODO.md`, the work register, the performance tracker and
`performance.jsonl` are untouched; the register's row stays as the orchestrator keeps it.

## Why no switch reached the line

The counter s17 added — `stats::GLOBAL_ENTRIES` at `crates/larp-gpu/src/barriers.rs` (added at the
merge pass's call site, `title_groups`) — lives in `barriers::stats`, and the whole module is
`#[cfg(feature = "diagnostics")]`. Its report line, `title barriers per frame`, is a `tracing::debug!`
in `stats::report`, and `stats::report` is called from one place only — `crate::barriers::stats::report`
inside `crate::copystat::log` (`crates/larp-gpu/src/copystat.rs`), and `copystat::log` is called only
from the meter's report block in `crates/larp-gpu/src/host.rs`, which is itself
`#[cfg(feature = "diagnostics")]`. Three gates stand in series:

1. **The counter and the line are compiled out of a release build.** `stats` does not exist without
   the `diagnostics` feature, and `copystat::log` is not called there either.
2. **`LARP_BARRIER_MERGE` is the pass's switch, not a reporting switch**: it selects the merge arm and
   has no bearing on whether the report prints (both of the 2026-12-14 arms were release builds, and
   neither printed it).
3. **`LARP_LOG=debug` cannot lift the level in a release build.** `crates/larp-core/src/logging.rs`
   caps the subscriber at `LevelFilter::INFO` unless the `diagnostics` feature is on, and the default
   filter is `info` there — so the `debug` line is dropped even if the filter asks for it.

In a `--features diagnostics` build the line did print (its default filter is `info,larp=debug` and
the cap is TRACE), so the defect is that the s17 acceptance arm — read from a recorded (release) run —
had no reachable instrument at all: the only way to see the figures was a diagnostics build, which no
environment switch selects. That is the register's "prints on no line under any switch set".

## The fix

A small always-compiled `barriers::merged` module, in the same instrument family as the other
release-readable counter lines (`clears`, `texsend`, `cardcalls`, `mipstore`): an `on()` predicate that
is the card-times family's (`crate::cardzones::times()`, i.e. `LARP_CARD_TIMES` — already documented
and already in `RUNTIME_ONLY` in `crates/larp-gpu/src/pipeline/manifest.rs`, so no new switch and no
manifest change), three relaxed counters (`calls`, `kept` before the pass, `recorded` after it), and
one `INFO` line a report tick.

- `barriers::merged::call(before, after)` is called in `title_groups` on the values immediately before
  and after `dedup_globals(&mut read.kept)` — the same two figures the diagnostics line reads
  (`PASSED` is `read().kept.len()` before `widen`/`host_access`, neither of which changes its length,
  so `kept` here equals `PASSED` and `recorded` equals `GLOBAL_ENTRIES`). With `LARP_BARRIER_MERGE=0`
  the pass is the identity, so `kept == recorded` by construction.
- `barriers::merged::line(line_frames)` is called in the meter's five-second report block of `host.rs`,
  right after `crate::cardzones::report()`, so it divides by the same frame count the report's lines
  use. One line per report tick, nothing per barrier; nothing counted and no line when the switch is
  off (one cached test a title call); and no line for a window in which the title read no barrier call.
- The line's words carry the s17 record's two phrases, so the acceptance text reads off it directly:
  `title barriers merged (LARP_CARD_TIMES), per frame over {frames} frames, to frame {frame}: {calls}
  calls; of the buffer entries {kept} kept as global barriers, {recorded} of them recorded after the
  merge pass ({dropped} dropped), {kept} kept and {recorded} recorded a call`.
- The diagnostics report's `title barriers per frame` line is unchanged; `GLOBAL_ENTRIES`'s doc
  comment names the release-build line as carrying the same two figures. `docs/environment-variables.md`
  rows for `LARP_CARD_TIMES` and `LARP_BARRIER_MERGE` name the line and the switch.

## The measured RED

Commit `80f7168a` — the five tests alone (`mod merged_tests`, end of `barriers.rs`), ahead of the
module they name.

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`:

```
rc=101
error[E0432]: unresolved import `super::merged`
    --> crates/larp-gpu/src/barriers.rs:2260:16
     |
2260 |     use super::merged::{self, Figures};
     |                ^^^^^^ could not find `merged` in `super`
error: could not compile `larp-gpu` (lib test) due to 1 previous error
```

The same arm at the same commit with `-p larp --tests` instead was **rc=0** (cold, 5 m 07 s, 0
warnings): `--tests` applies to the selected package only, and `larp-gpu` is a dependency there, so its
`#[cfg(test)]` modules are not compiled by the brief's `-p larp --tests` arm. The arm that exercises a
test module in `larp-gpu` is `-p larp-gpu --tests`, and that is the one the RED above was measured on.

## The tests

Five tests in `barriers::merged_tests`, pinning the reporting predicate and the line:

| test | pins |
|---|---|
| `the_line_names_both_figures_the_savings_and_the_switch` | the line carries `(LARP_CARD_TIMES)`, `per frame over 100 frames, to frame 4887`, the call rate, both figures, their difference as `dropped`, and the per-call pair |
| `the_switch_off_reads_the_two_figures_equal` | `kept == recorded` reads equal and `dropped` is `0.0` — the `LARP_BARRIER_MERGE=0` arm is readable in the words |
| `a_window_with_no_title_call_is_no_line` | an empty window formats to `""`, so nothing prints rather than a line of zeros |
| `the_reporting_switch_is_the_card_times_family` | `on()` left to the environment equals `crate::cardzones::times()` — not always on, not a switch of its own |
| `the_line_is_the_switches_and_the_switch_off_counts_nothing` | off: `call` counts nothing and `take` is all zeros; on: each call adds before/after; a line takes the window it printed |

**Native harness.** As in s17's lane, the `merged` module and `merged_tests` were lifted out of the
committed `barriers.rs` **by marker** (not by hand) into a host harness at
`/home/manse/.hermes/cache/scratch/i-s17-lift.py`, with `crate::cardzones::times()` stubbed false,
`crate::frame::current()` stubbed 1 and `tracing::info!` turned into a `let`, and run as `#[test]`s on
the host:

```
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Against the test-only commit the harness cannot be built (the module is absent) — the RED there is the
`cargo check` error above.

## Gates — what ran

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc=llvm-lib`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, the three `LIB` paths), `CARGO_BUILD_JOBS=1 nice
-n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`, `--locked`, no `leotux*` unit active before any run:

| gate | tree | result |
|---|---|---|
| `cargo check -p larp --tests` | `80f7168a` (RED arm) | **rc=0**, 0 warnings, `Finished` in 5 m 07 s (cold; does not build `larp-gpu`'s test target) |
| `cargo check -p larp-gpu --tests` | `80f7168a` (RED) | **rc=101**, 1 error, `E0432` on `super::merged` at `barriers.rs:2260` |
| `cargo check -p larp-gpu --tests` | working tree = `d28f4eb3` | **rc=0**, 0 warnings, 24.86 s |
| `cargo check -p larp --tests` | working tree = `d28f4eb3` | **rc=0**, 0 warnings, 14.78 s |
| `cargo check -p larp --tests --features diagnostics` | working tree = `d28f4eb3` | **rc=0**, 0 warnings, 38.13 s |
| `cargo check -p larp-gpu --tests --features diagnostics` | working tree = `d28f4eb3` | **rc=0**, 0 warnings, 40.29 s |
| the same four arms at HEAD `c762a7fb` | `c762a7fb` | all **rc=0**, 0 warnings (fingerprints cached, 0.05–0.15 s each) |

The docs checks, run after the docs row and again after this record was written:
`for t in tests/test_*.py; do python3 -I \"$t\"; done` — all eleven OK;
`python3 -I scripts/check_no_game_data.py` — exit 0.

## Commits

| commit | files | what |
|---|---|---|
| `80f7168a` | `crates/larp-gpu/src/barriers.rs` +104 | `test(gpu/barriers)`: the five tests alone — the measured RED above |
| `d28f4eb3` | `crates/larp-gpu/src/barriers.rs` +128, `crates/larp-gpu/src/host.rs` +5 | `feat(gpu/barriers)`: the always-compiled `merged` module, the call site in `title_groups`, the line in the report tick, the `GLOBAL_ENTRIES` doc pointer |
| `c762a7fb` | `docs/environment-variables.md` +2/−2 | `docs`: the `LARP_CARD_TIMES` and `LARP_BARRIER_MERGE` rows name the release-readable line |
| this file's commit | `docs/knowledge-base/logs/2026-12-17-lane-i-s17-dedup.md` | `docs(knowledge-base)`: this record (it cannot name itself) |

## What a run must read

Any build, release included, with `LARP_CARD_TIMES=1`: once a report tick (five seconds) beside the
card-times line, one INFO line:

```
title barriers merged (LARP_CARD_TIMES), per frame over N frames, to frame F: C calls; of the buffer
entries K kept as global barriers, M of them recorded after the merge pass (D dropped), X kept and Y
recorded a call
```

The same two arms s17's record names, now readable from a release run's log:

1. `LARP_BARRIER_MERGE` unset and `0`, same save and spot: with `0`, `M` must equal `K` and `D` must
   read `0.0` (the pass is the identity); with the switch unset, `M` must be below `K` and `D` is the
   pass's saving. If `M` equals `K` with the switch unset, the pass is not running: check the arm's
   environment first.
2. A diagnostics build still prints the same figures on `title barriers per frame` at debug; the two
   lines' `K` and `M` must agree over the same tick.

## What this lane could not verify

- **That the five tests pass as the crate's own `#[test]`s.** No Windows test binary may be built or
  run here; what is measured is that the test target fails to compile on `80f7168a` (rc=101, `E0432`)
  and compiles warning-free on the fix in both feature sets, plus the same test bodies and the same
  module text run on the host through the marker-lifted harness (5 passed; the harness stubs
  `crate::cardzones::times()` false, so it pins the line and the counters but not the real switch's
  wiring — that half is the `cargo check` green and the equality assertion in
  `the_reporting_switch_is_the_card_times_family`).
- **That the line prints in a real run.** Nothing was launched. That `on()` is `LARP_CARD_TIMES` is read
  from `cardzones::times()`, the same predicate `clears::line` and `texsend::line` use; that the call
  site runs every title barrier call is read from `title_groups`; that `line` is called once a report
  tick is read from `host.rs` beside `cardzones::report()`. None of it was exercised under a device.
- **The figures themselves.** No run was taken, so there is no measured `K` against `M`; the defect
  being fixed is the instrument, the measurement is s17's pending A/B.
