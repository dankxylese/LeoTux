# Lane s32-memory-cache — memory and cache picks from larp and vodka (fleet s31, wave 2)

Branch `lane/s32-memory-cache`, worktree `worktrees/s32-memory-cache`, from master `069740d7`.
Brief: `../run-dirs/fleet/s31/s32-memory-cache-brief.md`. Findings: `../run-dirs/fleet/s31/s32-memory-cache-findings.md`.

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`, the work
register and the tracker are untouched; nothing merged or pushed; no game data in any file here or in the
diff. `crates/larp-shader` and `crates/larp-gpu/src/shader_cache.rs` are untouched. No cargo ran while a
game unit was active.

## 1. Commits

| pick | commit | subject |
|---|---|---|
| 5 | `4fa51b5a` | cherry-pick(gpu/finals): scoped range eviction, SmallFinals, batched marks (upstream d6310f96, #1025) |
| 1 (allocators) | `50ec5a8e` | cherry-pick(gpu/allocators): cap per-thread command allocator home pool (upstream 92a9e408, #118) |
| 9 (descriptor/stage) | `44dd3287` | cherry-pick(gpu/descriptor): thread-exit slot return and stopped-mine sweep (upstream vodka 9ae1b88, #2886/#2855) |
| 2 | `979cab39` | cherry-pick(gpu/pipeline): LARP_KEEP_COMPUTE=dispatched selective compute PSO retention (upstream 28722094, #192) |
| 3 | `7a5b22d5` | cherry-pick(gpu/pipeline): bounded per-identity warm manifests (upstream a54a203a, #257) |
| 7 | `bfe1c6cd` | cherry-pick(gpu/pipeline): preload exits non-zero when writes are still pending (upstream 45e647c0, #143) |
| 6 | `280e9cba` | cherry-pick(gpu/sparse): route geometry tile mappings onto copy_queue (upstream 5bcdd98a, #134) |

HEAD `280e9cba224d9b6a1d5c8319835aae6e8660c60c`.

## 2. Upstream accounting, pick by pick

### Pick 5 — larp `d6310f96` (#1025), 1 file, 9/9 hunks, applied clean

Taken whole: `crates/larp-gpu/src/finals.rs` (SmallFinals, overlapping_small, for_each_missing,
mark_batch, scoped range eviction in refresh, and all upstream tests). Nothing left out.

### Pick 1 — larp `92a9e408` (#118), split three ways

- **1a shader-cache fsync/drop: NOT APPLICABLE to this tree, not taken.** Our
  `crates/larp-pipeline/src/cache.rs` is the base `645cc19` version (282 lines): `get_or_convert` writes
  inline in the calling thread (write, close, rename), with no background writer, no per-file `sync_all`,
  no 512-job or 32 MiB queue and no drop path. Upstream built that later (`15e1720e` "sync cache writes",
  `6499127f` "bound background persistence", which also rewrote `shader_cache.rs` by 879 lines); `92a9e408`
  only replaces their per-file fsync with the BLAKE3 trailer and adds the dropped/corrupt counters. The
  trailer cannot be taken alone: this cache hands callers a path, their own `decode` requires the exact
  length, and every read of a trailed file would fail. Pulling `15e1720e` + `6499127f` + `92a9e408`'s
  cache hunks is a separate feature port against our divergent `shader_cache.rs`.
- **1b allocator homes: taken** (`50ec5a8e`). `HOME_MOST = 16` keep cap per thread per kind
  (`Home::keep`), `DROPPED` counter, report line, `home_keeps_below_its_most` and
  `home_gives_back_what_it_does_not_keep_per_kind`. NOT taken: the `keep_all` / Intel
  `keep_command_memory()` exemption — this tree has no `LARP_COMMAND_MEMORY` or `keep_command_memory`;
  its retirement policy is `LARP_ALLOCATOR_RESETS` under Wine only (`retires()` in `allocators.rs`).
  Adapted: our `Home` carries a per-kind `free` count that must agree with the vector; `keep` never
  touches it when it returns the allocator.
- **1c compile concurrency / blob writer / DXIL eviction: NOT TAKEN, blocked on divergence.** The
  upstream hunks are 2102 lines in `pipeline/make.rs`, 1592 in `pipeline/blobs.rs`, 367 in `pipeline.rs`,
  70 in `pipeline/host.rs` on a worker-permit architecture (`PermitState`, `Lane`, `next_paced_in`,
  `WriterQueue::pace`, `report_writer_warnings`) this tree does not have; our make.rs and blobs.rs
  worker/writer code is a different design. It is a rewrite, not a hunk port, and cannot be verified here.

### Pick 2 — larp `28722094` (#192), taken (`979cab39`)

Taken: `pipeline/created.rs` (DISPATCHED_FILE, `Noted::note_dispatched`, `note_dispatched`,
`Disk::save_dispatched`, `save_to` wiring, `write_dispatched_atomic`, `is_valid_dispatched_key`,
`dispatched`, `dispatched_in`, `dispatched_index`), `created/tests.rs` cleanup line (the file is our
`registration_tests` module), `pipeline/make.rs` (`KeepCompute`, `parse_keep_compute`,
`keep_compute_for`, `keep_compute`, the `keep_resident` change, `make::ready` recording a dispatched
compute key), `pipeline/manifest.rs` (`LARP_KEEP_COMPUTE` in `RUNTIME_ONLY` and the
`the_environment_leaves_out_runtime_knobs` list), the `docs/environment-variables.md` row, and all six
upstream tests: `dispatched_keys_leave_out_a_torn_last_line_and_other_records`,
`dispatched_in_returns_empty_for_missing_empty_corrupt_or_unreadable_history`,
`dispatched_compute_keys_save_atomically_deduplicate_merge_and_retry`,
`keep_compute_switch_parsing_defaults_to_all_and_accepts_dispatched`,
`keep_compute_falls_back_to_all_when_history_empty_or_full_wait_disabled`,
`keep_compute_dispatched_warms_drops_unseen_and_reloads_on_demand`.
NOT taken: the `budgeted_wait` / `BudgetedWait` / `NO_DROPPED_FRAME` assert pair inside part 4 of the
last test — this tree has no `budgeted_wait`; the test's queue and warm-decision asserts stand.

### Pick 3 — larp `a54a203a` (#257), taken (`7a5b22d5`)

Adapted to this tree's warm-manifest v1 format (`warm-manifest-v1.bin`, `VICMAN01`, 32-byte key+name
records, no `ShaderFacts` table). Taken: `IDENTITY_FILE_PREFIX`/`SUFFIX`/`MAX_MANIFESTS = 16`,
`DiskSource`, `DiskManifest`, `empty_disk`, `identity_path` (64-bit prefix; `decode` still checks the full
32-byte header), `is_identity_manifest_name`, `touch_modified`, `other_identity_manifest_meta`,
`has_other_identity_manifest`, `load_from_dir`, `prune_manifests`, the `load()` legacy-dirty and log-line
changes, `save_to_path`/`flush_loaded`, the per-process temp name with sequence in `write_whole`,
`docs/environment-variables.md` and `docs/troubleshooting-and-crashes.md` updates, and all four upstream
tests: `per_identity_manifests_survive_config_toggle_round_trip`,
`per_identity_manifest_pruning_enforces_cap_and_preserves_recently_used`,
`per_identity_manifest_rejects_corrupt_and_prefix_colliding_files`,
`legacy_single_file_manifest_loads_as_fallback_without_clobbering`.
NOT taken: nothing of the logic; the tests' `ShaderFacts` assertions and `SCOPE` fields do not exist in
v1 and are omitted.

### Pick 4 — larp `eb32d257` + `e46f0110` (kept-mip ceiling with headroom): NOT TAKEN, blocked

Our `crates/larp-gpu/src/mips.rs` `Store` is the older architecture: `limit: Option<u64>`, `trim()` queries
`cardmem::figures()` once a frame on any keep, and `submission()` is `with_mips(|m| m.store.trim())` with
no submission-trim gate. Upstream's `eb32d257`/`e46f0110` ride on `trim_with`, `trim_store_for_submission`,
`SUBMISSION_TRIMMED`, `high_tier`, `MemoryHeadroom` and `cardmem::figures_with_room_look()`, none of which
exist here, plus `host::physical_memory()` and `host::system_commit()` which this host.rs does not have
(only `available_physical_ram()` and `available_commit_headroom()`). The port is a rewrite of the trim
path plus a new host reading; not attempted without a run to verify memory pressure.

### Pick 6 — larp `5bcdd98a` (#134), taken (`280e9cba`)

Taken: `Host::geometry_tiles_send(unmaps, send)` on `copy_queue` (unmaps wait for the GRAPHICS/COMPUTE
fences at their last signalled value; `COPIES_UNSIGNALLED` makes later submits wait via
`signal_copies`/`behind_copies`), removal of `tiles_fence`/`tiles_sent`/`tiles_waited`,
`geometry_tiles_sent`, `copies_behind_tiles`, the `copies_behind_tiles` calls in `pieces_send` and the
small-copies path, `sparse.rs` routing `Class::Geometry` maps/unmaps to `geometry_tiles_send` (unmaps
then maps) with `uses_copy_queue` and the `only_geometry_tile_mappings_route_to_copy_queue` test, the
`pieces.rs` counter removals (`COPY_WAITS`, `copies_waited`, report field, renumbering), and the comment
updates. Also removed the downstream `LARP_TILES_AFTER_COPIES` workaround (`tiles_behind_copies`,
`tiles_after_copies`) that this change supersedes, with its `RUNTIME_ONLY` and `CODE_READS` entries (no
launcher exports it; it is not in `docs/environment-variables.md`).
NOT taken: `can_inline_small_copies` and the inline-small-copies exclusion with its test — this tree has
no `LARP_INLINE_SMALL_COPIES` inline path; the `host/safe_stamp_tests.rs` deletion — the file does not
exist here.

### Pick 7 — larp `45e647c0` (#143), taken (`bfe1c6cd`)

Taken: `preload_exit_code` (was `flushed`), the `preload_done` loop logging
`made`/`blobs_not_written`/`exit_code` and exiting with the code, and the renamed unit test
`preload_succeeds_when_the_queue_drains_and_fails_if_it_times_out_with_writes_pending`.
NOT taken: the `PRELOAD_EXIT` hook call (this tree has no `PRELOAD_EXIT`/`on_preload_exit`), and the
`blobs.rs` `cfg(test)` `pause_mid_write`/`pause_before_publish` hooks with the 212-line subprocess test in
`blobs/tests.rs` (it uses a `read`/`Found` fixture API this tree's `blobs/tests.rs` does not have).

### Pick 8 — larp `fe2c716a` (#123): NOT TAKEN, blocked

Needs a new `commit_pressure.rs` (461 lines) and 419 lines against a later `texheap.rs` API; conflicts
throughout. Not attempted.

### Pick 9 — vodka `9ae1b88` (#2886/#2855): descriptor/stage.rs part taken (`44dd3287`)

Taken: `FrameSet::drop` empty-set fast drop (counted `EndedSets`, released directly instead of queued
behind a live list), `Mine::new`, `Mine::idle` (the `4 * SWEEP_FRAMES` grace), `sweep_mines` (unique-owner
extraction under the registry lock, unused slots recycled outside both locks, `FrameSet` dropped there),
the `sweep()` wiring, and the tests
`exited_threads_return_unused_slots_once_outside_the_registry_lock` and
`exited_thread_keeps_the_frame_set_until_idle`.
NOT taken from that commit: the `descriptor.rs`, `mips.rs`, `blobs.rs`, `make.rs` and `overlay/` parts
(cache-aware startup shader banner, diagnostic mip footprint gates), the `run_isolated` test refactor,
and `exited_thread_returns_rollback_before_published_slot_retires` (needs the later shadow/rollback
staging model).

### Pick 10 — vodka `2475487` (plain-ZLIB dstorage store): NOT TAKEN, blocked

Our `crates/larp-hle/src/modules/dstorage/store.rs` differs from the commit's parent by 1535 lines; the
persistence (`inflate_cache.rs`, `larp-deflate` uninit path) is a rewrite, not a port. Revisit-route idea,
not a current-frame lever; not attempted.

## 3. Gates

Run in the worktree with the AGENTS.md environment (`CC_x86_64_pc_windows_msvc`/`CXX_...` =
`scripts/clang-cl-xwin`, `AR_...` = `llvm-lib`, linker `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`)
and `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`:

| arm | command tail | rc | warnings |
|---|---|---|---|
| tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 |
| diagnostics + tests | same with `--features diagnostics` | 0 | 0 |
| bare | same without `--tests` | 0 | 0 |

The final run at HEAD `280e9cba` was `Finished dev profile in 0.04 s` on all three arms (incremental,
nothing recompiled since the previous green run at that tree state); the full check of the same tree ran
green in the previous call (tests 6.80 s, diagnostics 7.91 s, bare 0.66 s after the last edit).

Docs and no-game-data checks, from the worktree root:

| check | rc |
|---|---|
| `python3 -I tests/test_docs_cli_flags.py` | 0 (4 tests, OK) |
| `python3 -I tests/test_docs_design_rows.py` | 0 (4 tests, OK) |
| `python3 -I tests/test_docs_links.py` | 0 (7 tests, OK) |
| `python3 -I tests/test_docs_list_items.py` | 0 (3 tests, OK) |
| `python3 -I tests/test_docs_pr_template.py` | 0 (2 tests, OK) |
| `python3 -I tests/test_docs_repeated_lines.py` | 0 (2 tests, OK) |
| `python3 -I tests/test_docs_repo_paths.py` | 0 (3 tests, OK) |
| `python3 -I tests/test_docs_table_ids.py` | 0 (2 tests, OK) |
| `python3 -I tests/test_docs_table_rows.py` | 0 (2 tests, OK) |
| `python3 -I scripts/check_no_game_data.py` | 0 |

## 4. Platform tests owed to the orchestrator (Wine)

Compile-only here; the Windows test binary was not run. Owed at the next Wine gate:

- `larp-gpu`: `pipeline::created::tests` (dispatched keys, atomic save), `pipeline::make::tests` and
  `ask_tests` (`keep_compute_*`, `preload_succeeds_...`), `pipeline::manifest::tests` (per-identity
  manifests, legacy fallback, pruning, `LARP_KEEP_COMPUTE` classification guards),
  `allocators::tests::home_*`, `finals::tests`, `descriptor::stage::tests::exited_thread*`,
  `sparse::span_tests::only_geometry_tile_mappings_route_to_copy_queue`.
- The `LARP_KEEP_COMPUTE=dispatched` path has no observed run: first run writes
  `dispatched-pipelines.txt` (empty history falls back to keeping all), second run is the selective arm.
- Pick 6 needs a measured `behind_copies` / copies-wait read on the next run to confirm the tiles fence is
  gone and the geometry-on-copy-queue ordering holds; the `LARP_TILES_AFTER_COPIES` switch no longer exists.

## 5. Open questions and blockers

- Pick 1a: does the fleet want the whole background-persistence chain (`15e1720e` + `6499127f` +
  `92a9e408` cache hunks) ported to `larp-pipeline` and our `shader_cache.rs`? It is a feature port with
  a different entry encoding, not a cherry-pick.
- Pick 1c, 4, 8, 10 and the rest of 9: blocked on upstream-architecture divergence as noted above; each
  needs a fresh lane sized for a rewrite against this tree's APIs.
- Pick 6 removes a switch (`LARP_TILES_AFTER_COPIES`) the orchestrator may have been A/B-ing; it is
  superseded by the geometry routing and no launcher exports it.
