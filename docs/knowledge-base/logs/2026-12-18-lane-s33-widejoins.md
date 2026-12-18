# Lane s33-widejoins — `LARP_WIDE_JOINS_ANY_GROUP` missing textures

Branch `lane/s33-widejoins`, worktree `worktrees/s33-widejoins`, cut from master `d4fc2c1b`.
Brief: `s33-widejoins-brief.md` (outside the repo). Findings file updated outside the repo at
`run-dirs/fleet/s33/s33-widejoins-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh/linux/run.sh. No game
data, no keys. `crates/larp-shader/src/**` was edited by hand only (no rustfmt run); the translator's
source digest changed (Cache: FULL — `emit/mod.rs` changed and `emit/wide_joins_tests.rs` joined
`sources()`), so the first launch re-keys the shader cache once.

## 1. Root cause

`LARP_WIDE_JOINS_ANY_GROUP` (upstream larp `143d75f3`, #226; ported in `a97cf1c9`) widens the
one-console-wave gate in `Lower::split_join` (`crates/larp-shader/src/emit/lower.rs`) for three
compute programs. Its own comment states the guarantee it relies on:

> Waves decide independently in a larger group. The retry still rejects a group barrier inside a
> widened region, where other waves might never reach it.

That rejection is `barrier_in_wide` / `BARRIER_IN_WIDE` in `crates/larp-shader/src/emit/mod.rs`,
added by upstream `5abd782a` (#5980, 2026-12-11) — an ancestor of `143d75f3`, so #226 was written
against it. **This tree does not have it**: the base larp is `645cc19` (2026-12-08), before
`5abd782a`, and the s31 port of #226 did not take it (the s31 record's NOT-taken list names only
test machinery — `WIDEN_PASSES`/`static_rules_for`/`ProgramFacts` — not this guard).

So `emit::widen_with` (crates/larp-shader/src/emit/mod.rs) admits any group size for a wave32
program on a wave32 host (the "a program whose waves are the host's meets no one" arm) and never
checks for `s_barrier` in a widened branch's region. With the switch off only one-wave groups reach
`split_join`'s widening; with `LARP_WIDE_JOINS_ANY_GROUP=1` the three named programs' multi-wave
groups reach `widen_with` too. A widened branch whose skipped region holds `s_barrier` is then
taken wave-wide: the waves with a lane in EXEC arrive at the barrier (or its loop), the others skip
past it, and the descriptor joined across the group is marked uniform although waves read it from
different places — the missing-texture class of `fleet-4a-wj` (clean exit at 58 samples, no log
line). The env-var doc row already promised this fallback; the code did not have it.

## 2. Fix

One commit, ported hunk-for-hunk from upstream `5abd782a` (as present at `143d75f3`):

- `crates/larp-shader/src/emit/mod.rs`: `BARRIER_IN_WIDE_WHAT`, `BARRIER_IN_WIDE`,
  `barrier_in_wide(p, st, wide)` (a barrier in a widened branch's region, or at a branch block
  itself that the region's loop header can reach again, or any barrier with an indirect exit),
  `several_waves` in `widen_with` and its refusal on every round (including a seeded round 1),
  `WIDENED.set(0)` on entry and on refusal, and the `widen` doc paragraph explaining the
  multi-wave rule.
- `crates/larp-shader/src/emit/by_hash.rs`: test-only `with_program_hash` / `TEST_HASH` that
  `enter_hash` honours under `cfg(test)` (a synthetic test program cannot carry a named
  container's hash).
- `crates/larp-shader/src/lib.rs`: `emit/wide_joins_tests.rs` in `sources()`.
- `crates/larp-shader/src/emit/wide_joins_tests.rs` (new, host tests; also hosts the `#[cfg(test)]`
  module declaration in `emit/mod.rs`).

No change to the switch's parse, keying or docs row: the row's "A group barrier inside the widened
region still forces the non-uniform fallback" is now true.

## 3. Tests added (host, `cargo test -p larp-shader --lib`)

`crates/larp-shader/src/emit/wide_joins_tests.rs`:

1. `a_group_barrier_in_the_skipped_region_stops_a_multi_wave_join_from_widening` — the regression
   for `fleet-4a-wj`: through `emit`, per-lane skip around a descriptor load, group of 128, each of
   the three named hashes with the switch forced on — no barrier widens (1 branch, uniform handle);
   barrier in the region stays per-lane (0 widened, non-uniform); switch off unchanged; an unnamed
   hash never widens. Verified to fail on the un-fixed retry: with the guard commented out the
   barrier case widened (`WIDENED = 1`, handle `(false, false)` uniform).
2. `the_barrier_guard_allows_a_barrier_after_the_join_and_one_wave_groups` — a barrier after the
   join still widens in a multi-wave group; a one-wave group widens with a barrier in the region
   (unchanged).
3. `barrier_in_wide_finds_a_barrier_in_the_region_and_fails_closed_on_indirect_exit` — the
   predicate itself: finds the barrier in the branch region; false for empty/out-of-range `wide`
   and for a barrier after the join; true with an indirect exit.

## 4. Gates (exact)

Toolchain and env per AGENTS.md (`cargo-xwin` cache, `scripts/clang-cl-xwin`, `lld-link`,
`CARGO_BUILD_JOBS=2 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`), in the worktree:

- Tests arm: `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` — rc 0, 0 warnings, 0 errors.
- Diagnostics arm: `… --tests --features diagnostics` — rc 0, 0 warnings, 0 errors.
- Bare lib arm: `cargo check --locked -p larp --target x86_64-pc-windows-msvc` — rc 0, 0 warnings, 0 errors.
- GPU tests arm: `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` — rc 0, 0 warnings, 0 errors.
- GPU diagnostics arm: `… --tests --features diagnostics` — rc 0, 0 warnings, 0 errors.
- `cargo check --locked -p larp-shader --target x86_64-pc-windows-msvc --tests` — rc 0, 0 warnings, 0 errors.
- Host `cargo test --locked -p larp-shader --lib`: **152 passed, 0 failed, 4 ignored** (base 149;
  +3 new tests). `cargo test -p larp-shader --tests`: `crates/larp-shader/tests/sources.rs` passes (new file listed once).
- `for t in tests/test_docs_*.py`: all 9 exit 0. `python3 -I scripts/check_no_game_data.py`: exit 0.

## 5. Owed to the orchestrator

- Wine gate (unchanged by this lane's host-only tests, but the Windows test binary now compiles the
  new module): `larp-shader` tests, notably `emit::buffer_tests::gpu`
  (`a_join_after_a_skip_holding_a_group_barrier_in_several_waves_falls_back_to_non_uniform` and the
  widened-join tests), and `larp-gpu`'s tests.
- An A/B run of launcher defaults + `LARP_WIDE_JOINS_ANY_GROUP=1` on the driven route
  (`fleet-4a-wj` shape): the missing textures at the town entrance must be gone. Without that run
  the switch's performance claim is still unmeasured.

## 6. Open questions

- Upstream `143d75f3` sits on later shader fixes this tree lacks (`960492f8` wave-uniform joins
  inside per-lane regions, `ba0bd057` compute EXECZ scalar joins / group barrier participation,
  `c35dbc4c`). None is needed for the barrier guard, and this tree's older `joined_alike` is the
  more conservative form; if those are ever ported, the `split_join` gate can move to upstream's
  `plain_wave_form`.
- The three hashes' rules are keyed only by tag 40 under the switch (as ported); the switch's
  perf value on this title remains unverified until the A/B run.
