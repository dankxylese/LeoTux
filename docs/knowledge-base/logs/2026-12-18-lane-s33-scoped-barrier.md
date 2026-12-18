# Lane s33-scoped-barrier — port larp #771 LARP_SCOPED_COPY_BARRIER (fleet s33 wave 2)

Branch `lane/s33-scoped-barrier`, worktree `worktrees/s33-scoped-barrier`, cut from master
`d4fc2c1b`. Brief: `run-dirs/fleet/s33/s33-scoped-barrier-brief.md` in the project directory.
Findings: `run-dirs/fleet/s33/s33-scoped-barrier-findings.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (larp both arms + bare, larp-gpu `--tests` both arms), host `cargo test -p
larp-core`, the docs tests and `scripts/check_no_game_data.py`. `docs/knowledge-base/TODO.md`,
the work register and the run tracker were not edited; nothing was merged, pushed, or rewritten.
No game data, no shader contents, `crates/larp-shader` and `shader_cache.rs` untouched.

## 1. Commits

| SHA | Subject | Upstream |
|---|---|---|
| `f6c6bff7` | `cherry-pick(gpu/barriers): scope buffer-only copy waits away from RT/DS stages (LARP_SCOPED_COPY_BARRIER)` | larp #771: `5b4c8bf4`, `c829cebd`, `98754c58`, `02e069e3` |
| `9154e3fa` | `fix(gpu): let alone_in_process children run ignored tests` | helper shape from upstream `7b84ad19` (verification round 1 fix) |
| this record's commit | `docs(knowledge-base): lane record for s33-scoped-barrier` | — |

Delta over base `d4fc2c1b` (code + docs, excluding records): 9 files, +527 / -50 — `barriers.rs`
+425/-34 (scoped barriers, tests, SDK-bit assertions), `larp-core/src/switch.rs` +53/-1
(`asked`/`asked_in` + test), `host.rs` +17/-7 (cached DXR tier, `supports_ray_queries`,
`require_ray_queries(tier)`, `alone_in_process` visibility and child args/skip passthrough),
`rt.rs` +14/-2 (`copy_scope`, tier-cached `make_ready`), `list.rs` +9/-3 (buffer copy waits),
`pipeline/manifest.rs` +6/-1 (RUNTIME_ONLY, CODE_READS, reuse/env tests), `passrec.rs` +1/-1,
`copyback/readbacks/tests.rs` +1/-1, `docs/environment-variables.md` +1/-0 (row).

Round-1 verification fixes (verifier report `s33-scoped-barrier-verify-1.md`): the substantive
finding — `alone_in_process` child skipped `#[ignore]` tests because its args lacked
`--include-ignored` (and `--nocapture`/skip passthrough) — fixed in `9154e3fa`; cosmetic record
counts and manifest wording corrected; docs row gained the later upstream `f358f320` results
note; the `rt::copy_scope` tier-only test gap is noted in §4.

## 2. Upstream accounting

Read all four commits in full from `/home/manse/A.Projects/GTA6-Emulation/larp`
(`origin/pr/scoped-copy-barriers` head `140e082f`). Ported as one coherent commit because
c2/c3 revise c1's naming and RT gating; the final upstream state is what runs here.

Taken (every production hunk and every test):

- `Wait`: `BufferCopyBefore`/`BufferCopyAfter` (buffer-only, the only waits that consult the
  switch) beside the general `CopyBefore`/`CopyAfter` (always full `SYNC_ALL`).
  `global_for(scoped, raytracing)` + lazy `global_with(scoped, raytracing)`; unknown RT tier
  keeps the full wait; diagnostics reuses the computed `Global`.
- `LARP_SCOPED_COPY_BARRIER` parsed with `larp_core::switch::asked_in` (os-string, default
  off, read once, info line when on); new sync/access constants + const SDK-bit assertions;
  buffer masks include vertex/constant/index/UAV/SRV/STREAM_OUTPUT/indirect/predication/copy
  stages and RTAS build/copy bits only on a supporting tier; RT/DS/RESOLVE never in scope.
- `rt::copy_scope()` keyed to the host's cached device tier (never `bvh::hooked`), so a
  `BufferCopyAfter` recorded before the first builder hook still blocks a same-list first
  build; `Host.raytracing_tier` cached at device creation; `supports_ray_queries` shared by
  `ray_queries`, `require_ray_queries` and `rt::make_ready`.
- Copy sites: `list.rs` `copy_owned` and `owned_footprint_source` -> `BufferCopyBefore/After`
  (`CopyBetween` kept); `passrec.rs` constant copies -> `BufferCopyAfter`;
  `copyback/readbacks/tests.rs` -> `BufferCopyAfter`.
- Manifest: `LARP_SCOPED_COPY_BARRIER` in `RUNTIME_ONLY` and `CODE_READS`; both `0`/`1` in
  the warm-manifest reuse test, and the runtime-knobs env test filters the name out once
  (only the reuse test carries both settings); docs row.
- Tests: `scoped_copy_barriers_env_defaults_off_and_honors_enable_values`,
  `scoped_copy_queries_are_lazy_for_waits_that_cannot_narrow`,
  `scoped_copy_precedes_lazy_rt_setup` (`#[ignore]`, hardware), full-mask assertions,
  `scoped_buffer_copy_waits_cover_stream_output`,
  `scoped_buffer_copy_waits_keep_rt_scopes_before_the_first_hook`; plus the hand-ported
  `larp-core` `asked_reads_three_states`.

Hand adaptations / absent seams:

- `larp_core::switch::asked_in`/`asked` did not exist in this tree's older
  `crates/larp-core/src/switch.rs`; hand-ported the three-state reader (unset/empty/quoted
  empty/unknown -> `None`, unknown warns; on/off words -> `Some(true)`/`Some(false)`) + test.
- `Wait::WindowCull` (larp-amd PR 1127) is kept with its arm; `global_with` treats it as
  non-buffer so it never reads switch/RT state.
- `host.rs` here calls `require_shader_caps` and `require_ray_queries` separately (no
  `Result` verdict); adapted `require_ray_queries(tier: Option<i32>)` and the single call
  site. No `host/safe_stamp_tests.rs` mock `Host` exists in this tree, so the mock
  `raytracing_tier: None` hunk has no seam.
- `alone_in_process::start` predated upstream `7b84ad19`'s helper: the child ran with only
  `--exact <name> --test-threads=1`, so libtest skipped the `#[ignore]` hardware test in the
  child (`0 passed; ... 1 ignored`) and the parent's `"1 passed;"` assert failed without
  touching a GPU. Fixed in `9154e3fa` to upstream's shape: child args add `--include-ignored
  --nocapture`, and the `skipped: no host GPU here` line is forwarded with `eprintln!`; the
  parent assertion stays `out.status.success() && said.contains("1 passed;")`, which is the
  child's real output now that the ignored test actually runs.
- `list.rs` `read_back` already used general `CopyBefore`/`CopyAfter` (c1+c2 net effect), and
  this tree's `copy_into_block` has no `Wait` calls at all (newer shape; c1+c2 also net-zero),
  so those hunks needed no edit.
- `rt.rs` `pool()` returns `Option<u64>` (GPU address, `None` before `Ready`), so the
  hardware test's `rt::pool().is_none()` keeps its meaning.

Checked against the brief's questions (details in the findings file):

- **T30-35 `mips/send` rows**: mips send uses submission-time texture copies with legacy
  `ResourceBarrier` waves in `host.rs`, not `barriers::Wait`; in-place rows/split unchanged.
- **Copy-wait class bits**: `LARP_CARD_TIMES` copy-wait classes (`cardzones`,
  `host::behind_copies*`, `LARP_COPY_WAIT_SMART`) are host-side fence waits between
  submissions; this switch does not alter them. Any gain is on GPU drain around in-list
  copies (`sent and not begun` / card-busy), not the host `copy-wait` class.
- **Legacy/enhanced barrier paths**: `Wait` records an enhanced global barrier
  (`list7.Barrier`); title enhanced `title_groups`/`dedup_globals` and legacy
  `title_transition`/`ResourceBarrier` paths are untouched. Masks follow the enhanced-barriers
  spec (STREAM_OUTPUT paired with ALL_SHADING; SYNC_DRAW excluded because it would drain
  RT/DS).

## 3. Gates and exact results

Env from `AGENTS.md` (`PATH`, `CC_x86_64_pc_windows_msvc`, `CXX_x86_64_pc_windows_msvc`,
`AR_x86_64_pc_windows_msvc=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`,
`LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=2 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, logs in `/home/manse/.hermes/cache/scratch/s33sb/`.

| command | rc | result |
|---|---|---|
| `cargo test --locked -p larp-core` (host, re-run after fix) | 0 | 116 passed, 0 failed, 0 ignored |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (after fix) | 0 | Finished 9.36s, 0 `^warning`/`^error` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` (after fix) | 0 | Finished 16.05s, 0 `^warning`/`^error` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` (after fix) | 0 | Finished 6.12s, 0 `^warning`/`^error` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` (after fix) | 0 | Finished 7.70s, 0 `^warning`/`^error` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare, after fix) | 0 | Finished 1.00s, 0 `^warning`/`^error` |

Original port (`f6c6bff7`) gates, before the round-1 helper fix: larp-core 116 passed; larp-gpu
`--tests` 1m29s / diagnostics 49.57s; larp `--tests` 1m29s / diagnostics 37.81s / bare 2.85s —
all rc 0, 0 warnings/errors.

Docs/no-game-data (run after the commits):

- `python3 -I tests/test_docs_*.py` — all 9 files rc 0 (`cli_flags`, `design_rows`, `links`,
  `list_items`, `pr_template`, `repeated_lines`, `repo_paths`, `table_ids`, `table_rows`).
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

Nothing was run under Wine; Windows test binaries and a real A/B remain with the orchestrator.

## 4. Platform tests / work owed to the orchestrator

- Wine `larp-gpu` gate, especially new/changed tests:
  `barriers::tests::scoped_copy_barriers_env_defaults_off_and_honors_enable_values`,
  `scoped_copy_queries_are_lazy_for_waits_that_cannot_narrow`,
  `scoped_buffer_copy_barriers_exclude_rt_and_ds_while_texture_copy_stays_full`,
  `scoped_buffer_copy_waits_cover_stream_output`,
  `scoped_buffer_copy_waits_keep_rt_scopes_before_the_first_hook`, and the readback writes
  fixture now using `BufferCopyAfter`; the `#[ignore]` hardware
  `scoped_copy_precedes_lazy_rt_setup` now actually runs in its child (after `9154e3fa`)
  and can be run on a D3D12 DXR 1.1 adapter or under the Wine gate without a parent
  `"1 passed;"` failure; without a GPU it prints `skipped: no host GPU here` and passes.
- **Test gap noted (upstream has it too)**: `rt::copy_scope`'s tier-only (never
  `bvh::hooked`) rule has no default/pure test; the derived masks are asserted by
  `scoped_buffer_copy_waits_keep_rt_scopes_before_the_first_hook`, while the actual
  `copy_scope` path is only exercised by the ignored hardware test above, which must be run
  on a DXR 1.1 adapter/Wine gate to cover a regression re-adding the hook gate.
- **A/B arm owed**: `LARP_SCOPED_COPY_BARRIER=1` vs default off on the dense spot / dips.
  Expect movement only in GPU drain around in-list copies (`sent and not begun`, card-busy
  buckets), not in the host-side copy-queue wait class (`LARP_CARD_TIMES` copy-wait bits);
  mips/send rows should stay unchanged. The docs row states this tree has not yet A/B'd it.

## 5. Blockers / open questions

- No pick was blocked; all four upstream commits are ported. Only compile checks, host
  larp-core tests and docs/no-game-data checks were run here.
- `larp_core::switch::asked_in`/`asked` is a small addition to the pure crate (upstream
  already had it); no other crate was touched.
- The docs row keeps the upstream `98754c58` evidence and adds a note on later upstream
  `f358f320` (isolated A/B flat on RX 6700 XT/RADV, +4.2% RTX 4080, neutral busy RTX 4060 Ti,
  promote-or-remove pending); this tree has not run its own A/B yet.
- The brief's "T30-35 mips/send rows" and "copy-wait class bits" were read as analysis
  targets, not code seams: the switch touches neither path.
