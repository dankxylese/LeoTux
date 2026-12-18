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
| record | `8912f907` | docs(knowledge-base): lane s32-memory-cache record (round 1) |
| verify-1 fix 1 | `4ac09801` | fix(gpu/allocators): size the home cap to this tree's per-thread supply |
| verify-1 fix 2 | `93c38332` | fix(gpu/pipeline): compile the keep_compute tests |
| verify-1 fix 5 | `504a9a9a` | fix(docs): preload exit status and the KEEP_COMPUTE condition for creation preload |
| verify-1 fix 3 | `331ce0e7` | fix(gpu/pipeline): the per-identity toggle test toggles a description input |
| verify-1 fix 4 | `a2072e91` | fix(gpu/descriptor): ShaderHeaps generation snapshots, no Box::leak, teardown slot lookup (vodka 9ae1b88) |
| verify-1 fix 5 | `9b778564` | fix(gpu/pipeline): LARP_KEEP_COMPUTE in CODE_READS so the guard net covers the read |
| verify-1 record | this commit | docs(knowledge-base): lane record — verification round 1 fixes, gates, corrected premises |

HEAD at verification round 1 was `8912f907` (code `280e9cba`); the round-1 fixes above sit on top of it, and
the round-2 verification reads this record's commit as HEAD.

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
- **1b allocator homes: taken** (`50ec5a8e`, corrected in `4ac09801`). Keep cap per thread per kind
  (`Home::keep`), `DROPPED` counter, report line, `home_keeps_below_its_most` and
  `home_gives_back_what_it_does_not_keep_per_kind`. Upstream's `HOME_MOST = 16` was **wrong for this
  tree** (verification round 1, finding 1): one thread's measured frame of direct opens is 588 times
  three frames in flight = 1,764 (`MOST_ALIVE`), so a 16 cap dropped and remade that thread's pools every
  frame. `HOME_MOST` is now `[MOST_ALIVE[DIRECT], MOST_ALIVE[COPY]]` = `[1764, 48]`, with a compile-time
  guard that each is at least the documented supply (`LISTS_A_FRAME * FRAMES_IN_FLIGHT`,
  `COPIES_A_FRAME * FRAMES_IN_FLIGHT`), and the test
  `a_threads_measured_frame_of_opens_is_kept_and_reused_not_dropped` runs 588 opens a frame for
  `FRAMES_IN_FLIGHT + 1` frames and fails if any allocator is dropped or made again. NOT taken: the
  `keep_all` / Intel `keep_command_memory()` exemption — this tree has no `LARP_COMMAND_MEMORY` or
  `keep_command_memory`; its retirement policy is `LARP_ALLOCATOR_RESETS` under Wine only (`retires()`
  in `allocators.rs`). Adapted: our `Home` carries a per-kind `free` count that must agree with the
  vector; `keep` never touches it when it returns the allocator.
- **1c compile concurrency / blob writer / DXIL eviction: NOT TAKEN, rewrite-sized.** The upstream diff
  is 6,552 changed lines over `pipeline/make.rs` (local 5,693 lines vs upstream parent 6,973), 287 over
  `pipeline/blobs.rs` (local 1,015 vs 1,166), 367 in `pipeline.rs` and 70 in `pipeline/host.rs`, on a
  worker-permit architecture (`PermitState`, `Lane`, `next_paced_in`, `WriterQueue::pace`,
  `report_writer_warnings`) this tree does not have; the local inline path (`claim`/`make_here`) is
  unbounded. A rewrite, not a hunk port; the only small separable candidate would be a minimal inline
  compile cap around `claim`/`make_here`, not attempted here.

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

### Pick 4 — larp `eb32d257` + `e46f0110` (kept-mip ceiling with headroom): NOT TAKEN, feasible as an adaption

Our `crates/larp-gpu/src/mips.rs` `Store` is the older architecture: `limit: Option<u64>`, `trim()` queries
`cardmem::figures()` once a frame on any keep, and `submission()` is `with_mips(|m| m.store.trim())` with
no submission-trim gate. Upstream's `eb32d257`/`e46f0110` ride on `trim_with`, `trim_store_for_submission`,
`SUBMISSION_TRIMMED`, `high_tier`, `MemoryHeadroom` and `cardmem::figures_with_room_look()`, none of which
exist here, and `host::physical_memory()`/`host::system_commit()` which this host.rs does not have (only
`available_physical_ram()` and `available_commit_headroom()`). Not hard-blocked: the host already calls
`GlobalMemoryStatusEx` and `pipeline/make.rs` already has `SystemCommit::sample()` with `ullTotalPageFile`,
so the missing readings are a small helper; the bulk is adapting `kept_limit`/the `Store` fields and
`e46f0110`'s `cardmem` room pairing (about 500 lines). Sized as a follow-up lane, not attempted here.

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

### Pick 9 — vodka `9ae1b88` (#2886/#2855): descriptor/stage.rs (`44dd3287`) and descriptor.rs (`a2072e91`) taken

Taken: `FrameSet::drop` empty-set fast drop (counted `EndedSets`, released directly instead of queued
behind a live list), `Mine::new`, `Mine::idle` (the `4 * SWEEP_FRAMES` grace), `sweep_mines` (unique-owner
extraction under the registry lock, unused slots recycled outside both locks, `FrameSet` dropped there),
the `sweep()` wiring, and the tests
`exited_threads_return_unused_slots_once_outside_the_registry_lock` and
`exited_thread_keeps_the_frame_set_until_idle`.
`descriptor.rs` (ported in `a2072e91` after verification round 1, finding 4, which corrected this
record's earlier mislabel as banner/diagnostic work: those hunks are the ShaderHeaps leak and teardown
fix): `SHADER_HEAPS` becomes `ShaderHeaps { ranges: RwLock<HeapRanges>, generation }`; `SHADER_HEAPS_READ`
and the per-change `Box::leak(Box::new(heaps.clone()))` are gone; `ShaderHeaps::find`/`refresh` with a
per-thread `HeapSnapshot` and a thread-local-teardown fallback in `shader_slot`; `HeapDesc::shader_visible()`
shared by `Heap::host`, `create_heap` and `Heap::drop` (only shader-visible heaps registered/unregistered);
upstream's five tests (`only_shader_visible_views_and_samplers_enter_the_registry`,
`refresh_reuses_storage_and_preserves_first_match_and_bounds`,
`shader_slot_is_available_during_thread_teardown`,
`readers_keep_stable_ranges_and_refresh_reused_addresses`,
`saturated_generation_never_reuses_a_stale_address`).
NOT taken from that commit: the `mips.rs` diagnostic mip footprint gating, `blobs.rs` queued-load
accounting tests, `make.rs`/`overlay/` startup shader banner (unrelated), the `run_isolated` test
refactor, and `exited_thread_returns_rollback_before_published_slot_retires` (needs the later
shadow/rollback staging model).

### Pick 10 — vodka `2475487` (plain-ZLIB dstorage store): NOT TAKEN, blocked

Our `crates/larp-hle/src/modules/dstorage/store.rs` differs from the commit's parent by about 1,370
changed lines (and `dstorage/` has no `inflate_cache.rs`, nor `larp-deflate` an uninit path); the
persistence work is a rewrite, not a port. Revisit-route idea, not a current-frame lever; not attempted.

## 3. Gates

Run in the worktree with the AGENTS.md environment (`CC_x86_64_pc_windows_msvc`/`CXX_...` =
`scripts/clang-cl-xwin`, `AR_...` = `llvm-lib`, linker `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`)
and `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`:

| arm | command tail | rc | warnings |
|---|---|---|---|
| `larp`, tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 |
| `larp`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 |
| `larp`, bare | same without `--tests` | 0 | 0 |
| `larp-gpu`, tests | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 |
| `larp-gpu`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 |

The first round recorded only the three `-p larp` arms: `-p larp --tests` compiles `larp-gpu` as a
dependency without `cfg(test)`, so the `larp-gpu` unit-test target (the added and adapted tests) was never
compiled by that gate. Verification round 1 (finding 2) caught this; the two `-p larp-gpu --tests` arms are
part of the gate from the fix commits on. After the round-1 fixes (HEAD `9b778564`, record commit on top):
`larp` tests 15.70 s, diagnostics 10.24 s, bare 1.06 s; `larp-gpu` tests 8.31 s, diagnostics 7.88 s; rc 0
and 0 warnings on all five. The earlier `larp`-only run at code `280e9cba` was also 0/0.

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

- `larp-gpu`: `pipeline::created::tests` (dispatched keys, atomic save), `pipeline::make::tests`
  (`keep_compute_*`, `preload_succeeds_...`), `pipeline::manifest::tests` (per-identity manifests,
  legacy fallback, pruning, `LARP_KEEP_COMPUTE` classification guards),
  `allocators::tests::home_*` and `a_threads_measured_frame_of_opens_is_kept_and_reused_not_dropped`,
  `finals::tests`, `descriptor::stage::tests::exited_thread*` and
  `thread_churn_returns_every_exited_mines_unused_slots_once`, `descriptor::shader_heap_tests::*`,
  `sparse::span_tests::only_geometry_tile_mappings_route_to_copy_queue`.
- Test coverage caveats: `keep_compute()`'s `OnceLock` env path and `created::save_dispatched`'s
  cross-process merge are not unit-tested (need a subprocess, as upstream's other cache tests do);
  `LARP_PRELOAD_ON_CREATION`'s behaviour under `LARP_KEEP_COMPUTE=dispatched` rests on the same
  `keep_resident` term, not a separate test.
- The `LARP_KEEP_COMPUTE=dispatched` path has no observed run: first run writes
  `dispatched-pipelines.txt` (empty history falls back to keeping all), second run is the selective arm.
- Pick 6 needs a measured `behind_copies` / copies-wait read on the next run to confirm the tiles fence is
  gone and the geometry-on-copy-queue ordering holds; the `LARP_TILES_AFTER_COPIES` switch no longer exists.

## 5. Verification round 1 and its fixes

Fresh-context verification round 1 returned FAIL with four substantive findings and cosmetic notes; all
were fixed in the commits listed in section 1: (1) the `HOME_MOST = 16` cap sized to `MOST_ALIVE`
(`4ac09801`) with a frame-rate reuse test; (2) the `larp-gpu` unit-test target compiled and gated
(`93c38332`, `4ac09801`): `Home::push` call sites in `a_home_counts_exactly_what_it_holds`, the must_use
`keep()` in the landing thread, and the `keep_compute` tests moved beside `pending`; (3) the manifest toggle
test uses a description input, `LARP_SHADER_REPLACE`, instead of runtime-only `LARP_RESOLUTION`
(`331ce0e7`); (4) vodka `9ae1b88`'s `descriptor.rs` ShaderHeaps leak/teardown fix ported with its five
tests (`a2072e91`), and this record corrected; (5) the `LARP_PRELOAD` and `LARP_PRELOAD_ON_CREATION` doc
rows corrected (`504a9a9a`), `LARP_KEEP_COMPUTE` added to `CODE_READS` (`9b778564`), and the pick 1c, 4, 10
premise wording corrected here. No test was executed on the host (the crate targets Windows); all checks
are compile-only for `larp-gpu`.

## 6. Open questions and blockers

- Pick 1a: does the fleet want the whole background-persistence chain (`15e1720e` + `6499127f` +
  `92a9e408` cache hunks) ported to `larp-pipeline` and our `shader_cache.rs`? It is a feature port with
  a different entry encoding, not a cherry-pick.
- Pick 1c, 4, 8, 10 and the rest of 9: blocked on upstream-architecture divergence as noted above; each
  needs a fresh lane sized for a rewrite against this tree's APIs.
- Pick 6 removes a switch (`LARP_TILES_AFTER_COPIES`) the orchestrator may have been A/B-ing; it is
  superseded by the geometry routing and no launcher exports it.
