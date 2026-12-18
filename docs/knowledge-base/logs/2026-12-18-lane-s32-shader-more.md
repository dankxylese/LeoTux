# Lane s32-shader-more — picked shader/core/hle/FG fixes (fleet s31 wave 2)

Branch `lane/s32-shader-more`, worktree `worktrees/s32-shader-more`, cut from master
`1f8dd222`. Brief: `s32-shader-more-brief.md` (outside the repo); findings file
`run-dirs/fleet/s31/s32-shader-more-findings.md` (outside the repo).

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh/run.sh.
No game data, no keys. `docs/knowledge-base/TODO.md`, the work register and the
tracker are untouched; nothing merged or pushed. `crates/larp-shader/src/**` was
edited by hand only (no rustfmt); its source digest changed (Cache: FULL), so the
first launch re-keys the pipeline cache once.

All ports target this tree's base (larp `645cc19` plus the LeoTux delta). Upstream
commits sit on a much later larp state; every pick below records what was taken,
what was adapted and what was left out with evidence.

## 1. Commits

| SHA | Subject | Pick |
|---|---|---|
| `27a624db` | cherry-pick(shader): recognize mask-terminated counted loops up to 10k passes natively (upstream 4a7c61ec, #169) | 1 |
| `ed114e6a` | cherry-pick(shader): read a heap word's bytes 4, 8 or 12 bytes into a unit (upstream 0e1f8649) | 2 |
| `a197490d` | cherry-pick(core): keep slow periodic stderr reports off the presenting thread (upstream 65de5065, #229) | 4a |
| `26ee1f9c` | cherry-pick(hle,core): flush MXCSR FTZ/DAZ, cap title priority max & intercept priority boost (upstream 2aae93b7, #198) | 4b |
| (this commit) | docs(knowledge-base): lane s32-shader-more record | — |

Picks 3 (FG correctness, three commits) and 5 (s31 leftovers) are blocked — see §3.

## 2. Per pick

### Pick 1 — upstream 4a7c61ec (#169), applied clean

- `crates/larp-shader/src/emit/counted.rs`: 4/4 hunks; the local pre-image matched
  upstream's except `std::collections::HashMap` vs `FxHashMap`, so the diff applied
  verbatim: `immediate_half` (64-bit inline constants sign-extend into the high
  half, 32-bit literals zero-extend), `counter_bounds` factored out of `passes`,
  `mask_terminated_passes` + `MaskEval` (mask-word/SCC evaluator), and 5/5 upstream
  tests (`wave64_mask_terminated_10k_march_with_cselect_andn2_is_counted`,
  `wave64_literal_u32_max_in_64bit_mask_does_not_cover_high_half`,
  `wave64_early_exit_chained_exec_cselect_is_counted`,
  `asymmetric_andn2_or_exec_y_minus_exec_stays_uncounted`,
  `wave64_partial_32bit_exec_clear_stays_uncounted`).
- `shaders/replace/136986812880cead.compute.hlsl` and
  `shaders/replace/7c1419b5888b6d38.compute.hlsl` deleted as upstream (the native
  recognition retires both replacements; `by_hash/whole.rs` and `indirect.rs`
  still name the hashes as upstream does). 582 + 4164 lines removed.
- NOT taken: `apps/larp/tests/packaged_replacements.rs` test
  `retired_atmospheric_gather_shaders_are_not_packaged` — that upstream test file
  does not exist in this tree.
- Gate after pick: host `cargo test -p larp-shader --lib` 146 passed / 0 failed /
  4 ignored.

### Pick 2 — upstream 0e1f8649, hand port (5 files conflict)

- Taken: `BYTES_PLACE = 0x3000_0000` and the `BYTES_IN_HEAP` doc (shader.rs) and
  re-export (mod.rs); `heap_bytes` in lower.rs = `(entry << 4) | ((entry >> 26) &
  0xC)` used by `listed_shift` for raw SRVs; `in_heap` (constants) unchanged
  (`entry << 4`) as upstream. `view_shift_placing(src, allow_in_heap)` threads
  upstream's allow_in_heap split through this tree's single `listed_shift` (raw
  SRVs true; raw UAVs false, keeping the old `entry << 4` offset — a UAV word never
  carries the place bits), with the flag added to the `shifts` cache key as
  upstream's key includes it.
- Test: host test `heap_bytes_tests::a_raw_srv_table_word_places_its_bytes_at_bits_28_and_29`
  lowers a raw `s_buffer_load_dword` through a table SRV and asserts the emitted
  DXIL computes the offset with `entry << 4`, `entry >> 26`, `& 0xC` and an `or`.
- The allow_in_heap split was required: without it the `host_float_tests` master
  goldens (a table-UAV program) changed, because this tree's `listed_shift` serves
  raw UAVs too; with it, raw-UAV DXIL is byte-identical to before.
- NOT taken: upstream's GPU `buffer_tests` hunks (`pure_reading`, `SRC_DATA`,
  `src_dword`, the `run_p3c1` place loop) and the opt.rs UMin-guard test
  (`umin_folding_and_blackwell_hang_guard_safety`): neither harness exists here (no
  `run_p3c1`/`pure_native` table harness; no UMin guard folding pass in opt.rs).
- Host side untouched: the host writes no place bits today (`draw.rs` `bytes_word`
  sets units only), so behaviour is unchanged until a host pick emits them.
  Raw-SRV dense pixel paths gain three ops (static floor: measure owed).
- Gate after pick: host `cargo test -p larp-shader --lib` 147 passed / 0 failed /
  4 ignored.

### Pick 4a — upstream 65de5065 (#229), hand port

- `crates/larp-core/src/logging.rs` (upstream's hunks conflict: this tree's
  logging.rs is the older single-subscriber form): `REPORT` thread-local batch,
  `InfoWriter`, `frame_report()` guard, off-thread `submit` (8-deep queue,
  skipped-report count); the stderr fmt layer sends non-INFO levels directly
  (`with_filter`) and INFO to `InfoWriter`. Upstream's test
  `nested_frame_reports_keep_one_batch_until_the_outer_scope_ends` taken verbatim.
- `crates/larp-gpu/src/host.rs`: `let _report = larp_core::logging::frame_report();`
  at the top of `Meter::frame_at`'s periodic report (after the 1 s gate).
- `crates/larp-loader/src/stacks.rs`: each thread's report formatted into a String
  and the stderr lock taken once per thread.
- Adaptation: this tree has no `larp_core::out`; the skipped-report notice writes
  with `writeln!(stderr().lock(), ...)` and the error dropped (upstream's
  `crate::out::stderr` semantics).

### Pick 4b — upstream 2aae93b7 (#198), hand port

- `larp-core/src/switch.rs`: `number`/`number_in`, `unquoted`, `match_word` (module
  doc updated); the upstream `unquoted_strips_one_quote_pair`,
  `word_warns_on_unknown_values_and_ignores_them` and number tests taken.
- `larp-hle/src/modules/kernel.rs`: `LARP_TITLE_PRIORITY_MAX`
  (`parse_title_priority_max`, `title_priority_max`, `clamped_title_priority`,
  `boost_disable_arg`), exported `SetThreadPriority` and `SetProcessPriorityBoost`
  with host forwards, and the three upstream tests.
- `larp-hle/src/modules/placement.rs`: `FTZ_DAZ` (0x8040), `parse_denormals`,
  `flush_denormals` (default `keep`), `apply_thread_denormal_mode`, 16-byte aligned
  `set_thread_float_mode` (CONTEXT floating-point flags); `title_thread` applies the
  mode first; `CreateThread` creates suspended when binding or the float mode is
  needed, binds and sets the float mode before resuming. Upstream's denormals parse
  test and `ftz_daz_tests` (child-process keep/flush probes) taken.
- `larp-hle/src/modules/audio.rs`: XMA decoder worker calls
  `apply_thread_denormal_mode` first.
- `larp-gpu/src/pipeline/manifest.rs`: `LARP_DENORMALS` and
  `LARP_TITLE_PRIORITY_MAX` in `RUNTIME_ONLY` and `CODE_READS`, plus the
  warm-manifest preservation test `title_scheduler_and_denormal_switches_preserve_the_warm_manifest`
  (adapted to this tree's `env_of` helper).
- `docs/environment-variables.md`: both rows.
- NOT taken: the upstream `resume_created_thread` / terminate-on-resume-failure
  hunks and the thread group-affinity rework (`place_group_affinity_mask`,
  `host_group_affinity`, SetThreadGroupAffinity dropped-group validation,
  `Mode::Ccd`) — they belong to the newer placement tree (390b460b and later) this
  branch does not have; this tree's CreateThread resumes inline. The ftz_daz probe
  drops upstream's Wine start-address query (`larp_core::wine::on_wine` does not
  exist here); it checks the created thread's MXCSR and subnormal result.
- New switches: `LARP_DENORMALS` (default `keep`, opt-in `flush`),
  `LARP_TITLE_PRIORITY_MAX` (default `off`, clamp `-1..=2`); both runtime-only and
  in the manifest guard tests' lists.

## 3. Picks not taken (blocked)

### Pick 3 — FG correctness: 7e525d66 (#122), 7a13e445 (#242), 3e602471 (#187)

Blocked: the three commits sit on a frame-generation stack several thousand lines
ahead of this branch. Upstream pre-images vs this tree: `dlssfg.rs` 5599–6916 lines
vs 2763; `slfg.rs` 1860–2454 vs 1159; `ffx.rs` 702–1720 vs 438; `fsr.rs` 613–1300
vs 555; `fsrfg.rs` 1022 vs 380. They edit structures that do not exist here: no
`dlssfg::Proxy`/`Midframe`, no `Drained`/`take_drained`/`wait_for_lists`, no
`slfg::PresentSync`/`drain_present_queue`/`retire_presenter`/`LARP_SL_PRESENT_QUEUE`,
no FFX-proxy swapchain (`fsrfg` uses the direct `ffx::Library` shim here), no
`ffx::resource_usage`/`History`/`sanitize_*`/provider-fallback helpers (local
`ffx.rs` is the 438-line provider loader). This tree's `dlssfg::Presenting`
(`dlssfg.rs:1234`) and its `COPIES`/`SUBMITTED`/`input_copies` (`dlssfg.rs:775-863`)
are the older single-slot copy form, before upstream's newer presenting/queue
rework. A hand port would be a rewrite of the FG stack, not a pick. Prerequisite: port the newer FG
stack (FDX12 proxy swapchain 13c76577 and the DLSS-FG presenting rework) first, then
re-apply these three. Nothing in this commit touches non-FG behaviour (no FG files
changed).

### Pick 5 — s31-shader-opt leftovers

The s31 lane record's only unported shader behaviour is pick 6's raw-SRV widening
half (upstream d77e3a67), blocked on the `coalesce_raw_loads` pass
(`coalesce_raw_loads`, `CoalesceHandle`, `coalesce_handle_kind`,
`decompose_raw_offset`, `known_align` — verified absent from this tree's
`bitcode/opt.rs`; its `struct FixedFuncs` at `opt.rs:370` is the unrelated
FIXED-pass flag struct) and its tests.
Its 7e525d66 leftover is the FG stack blocked in pick 3 above. No new work.

## 4. Gates and results

Toolchain and env exactly as the brief (cargo-xwin cache, `clang-cl-xwin`,
`lld-link`, `CARGO_BUILD_JOBS=1 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`),
all in the worktree. Every log has 0 `^error` and 0 `^warning` lines:

```sh
cargo check --locked -p larp     --target x86_64-pc-windows-msvc --tests                          # rc 0
cargo check --locked -p larp     --target x86_64-pc-windows-msvc --tests --features diagnostics   # rc 0
cargo check --locked -p larp     --target x86_64-pc-windows-msvc                                   # bare lib, rc 0
cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests                          # rc 0
cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics   # rc 0
```

Extra (the new tests live in these crates' test modules):
`cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` → rc 0,
and with `--features diagnostics` → rc 0;
`cargo check --locked -p larp-shader --target x86_64-pc-windows-msvc --tests` → rc 0.

Host tests: `cargo test --locked -p larp-shader --lib` → 147 passed / 0 failed /
4 ignored (base 141; +5 pick 1, +1 pick 2). `cargo test --locked -p larp-core --lib`
→ 115 passed / 0 failed (round-1 state; 108 was the count before pick 4b's tests).

`for t in tests/test_docs_*.py`: all exit 0. `python3 -I scripts/check_no_game_data.py`
→ exit 0. `git diff --check`: clean.
- NOT run (owed to the orchestrator): the Wine test binaries — the new
  `larp-hle` tests (`modules::placement::ftz_daz_tests` child-process probes,
  `modules::kernel::tests`, `modules::placement::tests::denormals_*`), the
  Windows-only shader GPU tests, and any A/B run (`LARP_DENORMALS=flush`,
  `LARP_TITLE_PRIORITY_MAX=1`, the counted-loop / heap-place shader translation on
  the hardware adapter).

## 5. Open questions and notes for the orchestrator

- Picks 3 and 5 are blocked by missing prerequisite upstream work (FG stack; the raw
  load coalescing pass); no speculative code was written for them.
- `LARP_DENORMALS` defaults to `keep`; `flush` is opt-in, as upstream's final state.
  `LARP_TITLE_PRIORITY_MAX` defaults to `off`; a cap keeps
  `SetProcessPriorityBoost` dynamic boost enabled and preserves
  `THREAD_PRIORITY_TIME_CRITICAL` and background-mode flags.
- Pick 2's raw-SRV dense pixel paths gain three ops (`Lshr 26`, `And 0xC`, `Or`);
  static-floor measurement is owed. The translator source digest changed, so the
  first launch re-keys the pipeline cache once.
- The lane's `larp-hle` test binary runs the two child-process probes in one test
  (`title_threads_flush_and_keep_denormals_in_isolated_processes`); they need the
  test exe path to work under the Wine gate.

## 6. Round-1 verification fixes (verify-1.md)

Fresh-context verification round 1 returned PASS WITH NOTES; fixes on top of
`a5ed0495`:

| SHA | What |
|---|---|
| `b783288e` | fix(core,hle,shader,docs): round-1 verification fixes (F1, F4, F6, F7) — `said()` unquotes (F1), `LARP_DENORMALS` doc row (F4), EOF blank lines (F6), `match_word` test + OR join tied to places (F7) |

- F5 (documented deviation, left as a note): this tree's `CreateThread` calls
  `ResumeThread` and discards its result, returning the handle even if the
  suspended thread was not resumed; upstream's `2aae93b7` wraps this in
  `resume_created_thread` (terminate + close + return null, propagate LastError,
  terminate-on-resume-failure), which this tree does not have. The new
  `need_float` path inherits the existing silent failure; no regression on the
  bind path.
- F8 (operational, noted/owed): `apps/larp/build.rs` compiles replacement sources
  into `target/shader-replace` but does not delete outputs whose source was
  removed, and `shader_replace.rs` loads every file there; a stale build tree can
  keep the retired `136986812880cead`/`7c1419b5888b6d38` `.dxil` files and still
  install them. This worktree's `target/shader-replace` holds neither; the
  orchestrator should clear that folder before an A/B or a build over an old tree
  (or prune deleted sources in `build.rs`). Upstream has the same build behaviour.
- Re-run gates after the round-1 fixes: the five `cargo check` arms as §4, plus
  `larp-hle` and `larp-shader` `--tests`; host `cargo test -p larp-shader --lib`
  (147 passed / 0 failed / 4 ignored) and `-p larp-core --lib` (115 passed / 0
  failed); every `tests/test_docs_*.py` and `scripts/check_no_game_data.py` exit 0;
  `git diff --check` clean.
