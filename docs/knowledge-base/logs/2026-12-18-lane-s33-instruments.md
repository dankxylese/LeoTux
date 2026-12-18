# Lane s33-instruments — the four release-visible instruments

Branch `lane/s33-instruments`, worktree `worktrees/s33-instruments`, base `d4fc2c1b`.
Brief: `run-dirs/fleet/s33/s33-instruments-brief.md`. Findings:
`run-dirs/fleet/s33/s33-instruments-findings.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (the `-p larp` gate both arms + bare and `-p larp-gpu --tests` both
arms after each pick), `cargo test -p larp-core --lib` (host), the docs tests and
`check_no_game_data.py` ran. Nothing was merged, pushed or rewritten; no game data, no
shader contents; `crates/larp-shader` and `shader_cache.rs` untouched (no cache-key move).

## 1. Commits

| SHA | Subject | Source |
|---|---|---|
| `cc936707` | `cherry-pick(gpu/diag): texture-drain line on the 5 s frame line` | larp `971cea52`, `#6456` |
| `be3a9da8` | `feat(gpu/diag): kept-mips store state on the 5 s frame line (every build)` | this tree (`mipstore`/`mips`) |
| `0f930aa0` | `feat(gpu/diag): log effective LARP_TEXEVENT_THREADS readers at startup` | this tree (`texevents`) |
| `954c4e5d` | `feat(gpu/diag): port vodka PR #1530 long-frame submission detail (LARP_LOG_HITCH_DETAIL)` | vodka `079e5cd1` (PR #1530) + base `360e65a` |
| `822e0fc9` | `docs(knowledge-base): lane record for s33-instruments` | — |
| `937c3af3` | `fix(gpu/diag): s33-instruments round-1 verification fixes` | verifier findings 1–6 |

Delta over base (code, excluding this record): 7 files, +714 / -109 (host +256/-49, mipstore +118/-15, mips +27/-2)
(`host.rs` +253/-49, `host/hitch_detail.rs` +133 new, `texevents.rs` +171/-40,
`mipstore.rs` +96/-3, `mips.rs` +25, `manifest.rs` +5/-1,
`docs/environment-variables.md` +4/-2).

### Round-1 verification fixes

Verifier round 1 (`run-dirs/fleet/s33/s33-instruments-verify-1.md`) returned FAIL on two
substantive points plus four cosmetic ones; all six are fixed in the fix commit:

1. `host::meter_tests::the_drain_line_says_what_the_drains_did_and_nothing_while_idle`:
   the `ahead` fixture is `..busy` (`made: 2`) plus `made_handles: 5`, so `drain_line`
   sums `made = 7`; the expected string now says `7 host textures made by them (5 of
   them for mip handles)` (matches upstream main's equivalent case).
2. `pre_prep_ms` is now measured whenever `LARP_HITCH_MS != 0` in release builds, not
   only with `LARP_LOG_HITCH_DETAIL=1`: non-diagnostics `submit()` takes the lock clock
   when `hitch_threshold_us() != 0` (default 65; 0 keeps the clock off), so the ordinary
   hitch warn's `pre_prep_ms` is real and matches `docs/environment-variables.md`.
3. `mipstore.rs` module docs updated: both lines (unconditional 5 s `release_line` and
   `LARP_CARD_TIMES` `line`), two drop counters, and the always-on two relaxed adds a
   drop.
4. `mips.rs` `AHEAD_NO_PLACE` doc no longer references removed `texevents::ahead_totals`
   (now `texevents::drain_totals` / the drain line).
5. Lane record test-module paths corrected to `texevents::make_ahead_tests::
   drain_stats_since_an_earlier_snapshot_is_what_came_between` (including the Wine-gate
   filter).
6. `mipstore` release-line test no longer hardcodes `to frame 0` against the global
   `frame::current()`; it asserts the stable prefix/suffix with the figures. Test-module
   names in the record tightened (`mipstore::tests::…`).

## 2. Pick 1 — larp `971cea52` (#6456), the drain line — done (hand port, folded with ahead)

Full upstream commit read (`git show 971cea52`), 2 files (`host.rs`, `texevents.rs`).
Enumerated hunks:

- `texevents.rs`: `MADE_BY` 3→4 and `Maker::Handles` (this tree already had both, from
  the s32-mips-send lane's dependency port; `MADE_BY` is five figures here with
  `Maker::Ahead = 4`); `take()`'s final timer changed to nanoseconds + `record_drain_ns`;
  `elapsed_ns` / `record_drain_ns` / `record_drain_submission`;
  `DrainCounts`/`DRAIN`/`drain_totals`; `DrainStats` + `DrainStats::since`;
  diagnostics report `three(&MADE_BY)` → `kinds(&MADE_BY)` (already `kinds`, five makers
  here); `texevents::make_ahead_tests::drain_stats_since_an_earlier_snapshot_is_what_came_between`.
  Taken: all have a target; the timing counters and `record_drain_ns` are compiled only
  under `diagnostics` (the final state of `971cea52`), while `DrainStats` and
  `record_drain_submission` stay in every build with the counters at 0 in release.
- `host.rs`: `drain_line` (upstream 971cea52's text, folded with the ahead figures as
  upstream main does: `; N made ahead for mip handles, L left to the drains (P with no
  place in the queue, M the host had no memory for)`); `texture_send` captures
  `did_mips`/`did_events` and calls `record_drain_submission`; `texture_drain` and
  `mips_send` timed under `diagnostics`; `mips_send` returns `bool` (early `false` on no
  ops, `true` after the send); `Meter::drains_at_line` + init + 5 s print;
  `meter_tests::the_drain_line_says_what_the_drains_did_and_nothing_while_idle`.
  Taken: all. The old per-second `host::ahead_line` + its `static LAST` snapshot are
  removed (folded into `drain_line`, now on the 5 s meter line, before
  `submitahead::line`). `Maker::Handles` in `mips_send`'s `find` was already in base.
  The existing `submitzones` `mips / send / make` and `/ copies` rows are untouched.

Tests adapted: the s32 ahead snapshot test became
`texevents::make_ahead_tests::drain_stats_since_an_earlier_snapshot_is_what_came_between` (upstream's
seven fields), and the old ahead-line test's cases are folded into upstream's
`the_drain_line_says_what_the_drains_did_and_nothing_while_idle`. Both arms compile.

Not taken: `998ef26a` (#6575), which later gated the whole drain line behind
`diagnostics`; the brief requires a release-visible line, so the shape is `971cea52`'s
(line at INFO on the 5 s line in every build; `drains`/`drain_ns` are diagnostics-only,
as the final upstream commit deliberately made them after the per-upload timer was
reverted). Note against the brief's gloss "read/upload/copy/make": `971cea52` final
reports one total per submission window (`drains`, `drain_ns`) plus the made-by counts;
the per-stage split is the existing `submitzones` rows, not a sub-timer in this commit.

## 3. Pick 2 — kept-mips store state on the 5 s line — done

No upstream commit; extended this tree's `crates/larp-gpu/src/mipstore.rs` and
`mips.rs::store_line` family:

- `mipstore`: `DROPS_ALWAYS` counts every dropped texture in every build, separate from
  the `LARP_CARD_TIMES` `DROPS` counters (which still swap/zero every second);
  `release_line` / `release_text` print
  `  mip store since the last line, per frame over N frames, to frame F: K kept at the
  frame (M MiB of a C MiB ceiling), D dropped a frame (B MiB a frame)`, quiet only while
  no store exists or nothing has been kept/dropped/limited yet. `text` keeps the exact
  old `LARP_CARD_TIMES` wording, sharing `figures_text`.
- `mips::store_release_line` uses `existing_mips` (does not start the ahead worker pool
  just to read figures); called from `host`'s 5 s meter block with `line_frames`.
- Existing `store_line` (LARP_CARD_TIMES, per second) is unchanged.
- Test: `mipstore::tests::the_release_line_reports_the_store_in_every_build_and_only_once_touched`
  (switch off: drops counted for the 5 s line while `take_dropped()` stays `(0,0)`;
  exact text with 16,972 kept / 1,938 of 2,048 MiB / 0.04 dropped a frame; quiet cases;
  no ceiling yet vs ceiling).
- `docs/environment-variables.md` `LARP_KEPT_MIPS_MB` row notes the default 5 s line.

## 4. Pick 3 — LARP_TEXEVENT_THREADS startup witness — done

No upstream commit; `crates/larp-gpu/src/texevents.rs`: `readers_line` (pure) and
`start_line`, called once from `Host::create` beside `allocators::start()`. It brings the
shard pool up there and logs one INFO line:
`texture event readers: 2 requested on 16 logical threads (LARP_TEXEVENT_THREADS unset),
2 shards arrived` — effective count, logical threads, setting source (unset / valid /
invalid with default used) and spawned shard count. Tests extended in
`texture_shard_tests::texture_reader_sizing_and_routing` (default, trimmed override,
invalid override, arrived < requested). `docs/environment-variables.md`
`LARP_TEXEVENT_THREADS` row updated. No new switch (already in `RUNTIME_ONLY` and
guarded).

## 5. Pick 4 — vodka PR #1530 `LARP_LOG_HITCH_DETAIL` — done (adapted)

Read the saved patch `/home/manse/A.Projects/GTA6-Emulation/run-dirs/fleet/s33/patches-vodka-1530.diff`
(head `079e5cd1`). Hunk/test accounting:

- **Taken**:
  - `crates/larp-gpu/src/host/hitch_detail.rs` new (133 lines, both tests:
    `report_wait_sources_per_interval_and_rank_accumulated_reasons`,
    `separate_lock_and_queue_and_exclude_each_async_wait_once`).
  - `host.rs`: `mod hitch_detail`; `relay_wait` detail hook; `submit()` hooks for the
    lock wait, the two `prepared` checkpoints, `t.sent(prepared.elapsed())` after the
    async `send_groups`, and synchronous `gpu_us`; `Meter::frame_at` takes the sample per
    present and logs the `submission detail for long frame` warn with all PR fields
    (`dt_ms`, `submit_lock_ms`, `prep_setup_ms`, `prep_refresh_ms`, `prep_send_ms`,
    `async_submit_ms`, `sync_submit_ms`, `relay_wait_ms`, `top_relay_reason`,
    `top_relay_ms`).
  - `pipeline/manifest.rs`: `LARP_LOG_HITCH_DETAIL` in the runtime-only env test list
    (prefix `LARP_LOG_` already classifies it) and `LARP_HITCH_MS` added to
    `RUNTIME_ONLY`, `CODE_READS` (sorted) and that env test list.
  - README/docs: rows added to `docs/environment-variables.md` for `LARP_HITCH_MS` and
    `LARP_LOG_HITCH_DETAIL`.
- **Adaptation for this tree**: our base had no `LARP_HITCH_MS`/hitch report at all
  (vodka's base `360e65a` added it; larpcity did not). Ported the threshold and a
  reduced hitch warn from `360e65a`: `LARP_HITCH_MS` default 65 ms, 0 disables; a frame
  at/over it logs `hitch: frame interval exceeded threshold` with the slots this tree
  measures (`dt_ms`, `prep_ms`, `pre_prep_ms`, `gpu_wait_ms`, `draws`, `making`).
  Vodka's other slots (present, DLSS-FG, thin wait, reflex, frame wait, heapfeed, PSO
  wait) and `holding_input()` are not in this tree and are not logged. In a test binary
  with `LARP_HITCH_MS` unset the threshold reads 0 so the meter's synthetic 100 ms
  frames stay quiet; `parse_hitch_ms` is tested. `pre_prep_ms` is taken whenever
  `LARP_HITCH_MS != 0` in release (round-1 fix), not only under the detail switch.
  `hitch_detail::enabled()` is unchanged (`LARP_HITCH_MS != 0 &&
  LARP_LOG_HITCH_DETAIL == "1"`).
- **Not taken, and why**:
  - `CopyOrder` struct + its two tests, `signal_copies`' load fast path, the
    `behind_copies` per-queue rewrite, and the `host/wait_test_support.rs` updates:
    these change submission/copy-wait behaviour regardless of the logging switch, are
    outside an instrument lane and violate "nothing here may change measured behaviour
    when its switch is off".
  - `.gitattributes`, `README.md` (superseded by our docs row), `dlss/nr/runtime.rs`
    test fixture, `launcher/src-tauri/src/shortcut.rs`, `linux/tests/launcher.sh`,
    vodka's scripts/check.ps1 and scripts/ci-dxc.ps1: unrelated CI/test fixes in the PR branch,
    not part of the logger.

## 6. Tests brought

- `texevents::make_ahead_tests` (existing 4) + `drain_stats_since_an_earlier_snapshot_is_what_came_between`.
- `texevents::texture_shard_tests::texture_reader_sizing_and_routing` (readers_line cases added).
- `mipstore::tests::the_release_line_reports_the_store_in_every_build_and_only_once_touched`.
- `host::meter_tests::the_drain_line_says_what_the_drains_did_and_nothing_while_idle`,
  `the_hitch_threshold_reads_larp_hitch_ms_and_keeps_the_default`.
- `host::hitch_detail::tests::*` (2, from the PR).

## 7. Gate commands and exact results

Env from AGENTS.md (`PATH`, `CC_x86_64_pc_windows_msvc`, `CXX_x86_64_pc_windows_msvc`,
`AR_x86_64_pc_windows_msvc=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`,
`LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=2 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.

Final tree (after round-1 fixes):

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | Finished 5.77s, no warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished 5.51s, no warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | Finished 0.44s, no warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | Finished 10.05s, no warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished 11.41s, no warnings |
| `cargo test --locked -p larp-core --lib` (host) | 0 | 115 passed; 0 failed |

Per-pick `larp-gpu --tests` both arms were also run after each commit and returned 0
(35.75s/53.80s pick 1; 18.85s/18.93s pick 2; 17.54s/17.89s pick 3; 7.93s/10.27s pick 4).

Docs/no-game-data (final):
- `python3 -I tests/test_docs_*.py` — all 9 files OK (4+4+7+3+2+2+3+2+2 tests, rc 0 each).
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

Nothing was run under Wine; the platform tests and a run are owed to the orchestrator.

## 8. Platform tests / work owed

- Wine `larp-gpu` gate (`--test-threads=1` with `DISPLAY`), especially:
  `host::hitch_detail::tests::*` (pure), `texevents::make_ahead_tests::drain_stats_since_an_earlier_snapshot_is_what_came_between` (pure),
  `mipstore::tests::the_release_line_reports_the_store_in_every_build_and_only_once_touched` (pure), `host::meter_tests::the_drain_line_says_what_the_drains_did_and_nothing_while_idle` and
  `the_hitch_threshold_reads_larp_hitch_ms_and_keeps_the_default` (pure), `texevents::texture_reader_sizing_and_routing` (pure).
  Also the existing `Meter` tests: the hitch threshold is 0 in a test binary with
  `LARP_HITCH_MS` unset, so no synthetic hitch warns.
- **Run checks**: the start log must show `texture event readers: 2 requested on 16
  logical threads (LARP_TEXEVENT_THREADS unset), 2 shards arrived` (or the arm's value);
  the 5 s line must carry `texture drains since the last line: …` when drains made
  texture(s) and `mip store since the last line, …` once the store is in use; an arm
  with `LARP_LOG_HITCH_DETAIL=1 LARP_HITCH_MS=30` should print the submission detail warn
  on long frames (the dips) and name `top_relay_reason`/`prep_*`/`sync_submit_ms`. A/B
  owed: default arm vs `LARP_TEXEVENT_THREADS=1` with the new reader witness.
- `start_line` now spawns the texture shard threads at `Host::create` rather than at the
  first texture event; worth confirming under Wine that starting them that early (their
  `frame_thread` bind runs before the device is fully set up) does not deadlock or race.

## 9. Open questions / notes

- Upstream `971cea52` final keeps the drain *timing* diagnostics-only (only the made
  counts and ahead figures are in release); if the fleet wants drain time on the
  release line, that is `971cea52`'s earlier shape (timers in every build), deliberately
  reverted upstream after the per-upload timer cost — not taken here.
- `LARP_HITCH_MS` is new to this tree (vodka base `360e65a`); its default 65 ms is
  vodka's. This is the only new switch besides `LARP_LOG_HITCH_DETAIL` (prefix-covered);
  both are in `CODE_READS` and the runtime-only lists/guards, and documented.
- CopyOrder from PR #1530 remains unported; it is a behavioural change, not an
  instrument, and should be its own lane if wanted.
