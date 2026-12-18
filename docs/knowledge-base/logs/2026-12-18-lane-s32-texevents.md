# Lane s32-texevents — texevents reader shards, HeldSet, descriptor yield, watch PageBits

Branch `lane/s32-texevents`, worktree `worktrees/s32-texevents`, cut from
`integ/s31-wave1` at `c1cca64f`. Brief: `run-dirs/fleet/s31/s32-texevents-brief.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (both feature arms, bare lib arm, and `larp-gpu` test target both arms) and
the docs/no-game-data checks ran. `docs/knowledge-base/TODO.md`, the work register and the
tracker were not edited; nothing was merged, pushed, or rewritten. No game data, no shader
contents, no cache-key move; `crates/larp-shader` and `shader_cache.rs` untouched.
`LARP_TEXEVENT_THREADS` is the one new runtime switch (added to `RUNTIME_ONLY`, `CODE_READS`
and `docs/environment-variables.md`).

## 1. Commits

| SHA | Subject | Upstream |
|---|---|---|
| `d8f37b81` | `cherry-pick(gpu): sharded texture event readers with SplitMix64 routing and per-address HoL deferral` | `f95c0ab`, `24c529a`, `#2796` (`ddd1941`, `1928301`), sizing `3ab56a9` |
| `00f76074` | `cherry-pick(gpu): 64-set x 2-way HeldSet and hashed slot for held_lately copies` | `3f1f5ef` |
| `8e7c6b91` | `cherry-pick(gpu): yield at 64 retries and cut the read_record spin budget to 128` | `4d323f0`, #1419 intent |
| `286c5edc` | `cherry-pick(gpu): 3-level PageBits radix sets and SmallVec alias lists in watch.rs` | `24c529a` |
| this record's commit | `docs(knowledge-base): lane record for s32-texevents` | — |

Delta over base: 10 files, +1070 / -210 (`texevents.rs` +512/-71, `watch.rs` +452/-118,
`host.rs` +62/-10, `descriptor.rs` +18/-10, `descriptor/read_tests.rs` +19/-1,
`manifest.rs` +2, `docs/environment-variables.md` +1, `Cargo.toml` +2, `larp-gpu/Cargo.toml` +1,
`Cargo.lock` +1).

## 2. Upstream accounting

Upstream clone: `/home/manse/A.Projects/GTA6-Emulation/vodka`. PR `#2796` was not in the clone;
it was read from `refs/pull/2796/head` (fetched into `refs/tmp/pr2796`), commits `ddd1941`
("eliminate texevents shard HoL stalls") and `1928301` ("Scan deferred texture reads only after
an external wake").

### Pick 1 — texevents reader shards (`f95c0ab`, `24c529a`, `#2796`, `3ab56a9`) — taken

Hunks ported into `crates/larp-gpu/src/texevents.rs` (our `Late` had one state mutex, no
`Shard`/`ReadBy`/`DetileQueued`/`filled_read`; hand port, not a patch):

- imports `VecDeque`; `Late` gained `read_by: ReadBy`, `shard: OnceLock<Weak<Shard>>`,
  `Bytes::Cancelled` + `Bytes::pending()`, and `read_with` / `try_read_background` /
  `wake_shard` / `notify_settled` (24c529a + #2796 full shape, including the 1928301
  wake-gated scan).
- `read_late` split into the wrapper and `read_bytes(late, by_drain) -> Bytes`; the refusal,
  over-bound (`Bytes::Waiting`), released-while-reading (`Cancelled`/`Dropped`) and detile
  results are returned as `Bytes` exactly as upstream; diagnostics `read_for_copy` and
  `not_there` kept.
- `Shard` (`waiting: Mutex<VecDeque<Arc<Late>>>`, `deferred_woken: AtomicBool`,
  `ready: Condvar`) with `push`, `wake_deferred`, `pop` (test-only), `drain_unblocked`,
  `run_with`, `run`; a `DrainOnly` (`ours`) or BOUND-deferred upload holds only later events
  of its address, unrelated addresses keep detiling on that shard.
- `texture_threads(logical, setting)`: `LARP_TEXEVENT_THREADS` 1..=8 else `if logical <= 16
  { 2 } else { (logical / 6).clamp(3, 4) }` (3ab56a9 sizing; this tree has no
  `mips::pool_workers`, so the formula is inlined and `mips.rs` is untouched).
- `shard_index`: SplitMix64 finalizer on `address >> 12` (f95c0ab), `count <= 1 -> 0`.
- `texture_shards`: `OnceLock<Vec<Arc<Shard>>>`, threads `larp-textures-{i}`, each calls
  `host::frame_thread()` then `reader.run()`; failed starts are logged and skipped (drain
  still owns unread uploads).
- `Queue::enqueue(late, frame, shards)` under the registry lock; `placed()` uses
  `ReadBy::Either`, `ours()` uses `ReadBy::DrainOnly` and now takes a shard place so later
  same-address placements cannot overtake it; `release()` marks `Reading -> Cancelled` and
  calls `notify_settled`; `take()` filters with `Bytes::pending()` and calls
  `notify_settled` after taking.
- `Hosted::for_test()` added under `#[cfg(test)]` for the shard tests.
- `LARP_TEXEVENT_THREADS` in `RUNTIME_ONLY` + `CODE_READS` (manifest.rs) and documented in
  `docs/environment-variables.md`.

Tests taken/adapted (in `mod texture_shard_tests`):
- `texture_reader_sizing_and_routing` (upstream f95c0ab/3ab56a9; 16T now expects 2).
- `texture_shards_spread_aligned_addresses_across_available_readers` (f95c0ab).
- `texture_shards_keep_same_page_fifo_for_one_and_two_readers` (brief's 1-vs-2-reader form of
  upstream's 2-shard FIFO test, with repeated same-address events).
- `texture_queue_without_shards_still_queues_for_the_drain` (adapted upstream empty-pool
  drain-fallback test; no host device needed).
- `drain_only_and_bound_deferred_do_not_block_unrelated_addresses_on_same_shard` (#2796
  `ddd1941` test, adapted to our `Hosted::for_test` and no diagnostics-only `read_for_copy`).

Not taken, with reasons:
- `f95c0ab`'s `regions.rs` lock-free paged `RangeSet` — out of this lane's files (RangeSet is
  ruled out/already ours per the scout log).
- `24c529a`'s other files (list, draw, heaps, rt, watch — watch picked separately below) —
  out of scope.
- `24c529a` `filled_watch` hunk and `filled_read` — no `LARP_FILLED_LEVELS` in this tree.
- `start_texture_worker`'s `host::background_thread(true)` / `larp_tracy::thread_name` —
  this tree's worker setup is `host::frame_thread()` only (kept as it was).
- `DetileQueued` bookkeeping in `Shard` — absent in this tree.
- `f95c0ab`'s `texture_worker_panic_hands_back_to_drain_and_cancelled_read_is_discarded` test
  — the panic/cancel path is ported (`read_with`/`try_read_background` catch panics,
  `Cancelled` is discarded), but the test was not added in this pass.

### Pick 2 — `3f1f5ef` CPU-prep leftovers — partially taken

- Taken: `HELD_LATELY` 8 direct-mapped atomics -> `HeldLately = [HeldSet; 64]`, two ways per
  set (`contains`/`remember`), `held_lately_set(copy)` multiply-shift, `clear()` empties both
  ways, construction/mock use `array::from_fn`, plus upstream's
  `held_lately_retains_two_colliding_copies` test.
- Not taken: `USED_LATELY = 32` — this tree has no `used_lately`/`uses` fast cache in
  `HostList` (`uses` locks `named` directly), so there is nothing to resize.
- Not taken: `query::prewarm(8)` + `detile_gpu::prewarm()` at host init — this tree has no
  `require_gameplay_device` hook (`host()` creates on first use), no `detile_gpu.rs`, and
  query chunks are kept per list across resets (no `ChunkPool`/prewarm); porting would add
  query.rs/detile_gpu.rs infrastructure outside the brief's files.
- Not taken: single-flush `CopyBatch` — our tree already has the unified
  `LARP_OPT_COPY_BATCH` `small_and_heap_send` path; the upstream batching is not separable
  without disturbing its semantics (skipped per the brief's instruction).

### Pick 3 — `4d323f0` descriptor spin yield — taken

- `descriptor.rs`: `READ_SPINS = 2048` -> `READ_RECORD_YIELD = 64` +
  `READ_RECORD_SPINS = 128`; `read_record` calls `yield_now()` at 64 retries, otherwise
  `spin_loop()`, and sleeps 1 ms from 128 retries on. Keeps #1419's intent (no 1 ms park on
  ordinary writers) while yielding once for preempted writers.
- `descriptor/read_tests.rs`: instrumented `yield_now` (`Step::Yielded`); contended test now
  asserts yield at `READ_RECORD_YIELD` spins and the 1 ms sleep after `READ_RECORD_SPINS - 1`
  spins; added `read_record_spin_policy_spins_yields_then_sleeps` pinning the constants.
- Not taken: 4d323f0's `subrender.rs` mixer timer and `larp-hle/src/runtime.rs` hunks — out of
  this lane's files.
- **A/B owed**: the 128-spin + yield policy against the old 2048-spin arm on a <=16T host
  (the brief's note).

### Pick 4 — `24c529a` watch.rs PageBits subset — taken (hand port)

- Added `PageBits` (root[512] -> dirs[512] -> 2 KiB leaves; 9/9/14 split of the 32-bit
  64 KiB-page number; `insert/remove/insert_range/clear_range/drain/for_each/visit/all`, plus
  `missing_runs` with the zero-alloc all-clean fast path). Replaced the `BTreeSet` fields
  `protected`, `clean`, `absent`, `views`.
- `alias` / `alias_of` are `BTreeMap<usize, Aliases>` with
  `Aliases(smallvec::SmallVec<[usize; 2]>)`, sorted and unique; `release_aliases`,
  `protect_aliases`, `unguarded`, `open_into` adapted (drain `protected` directly when no
  aliases; `unguarded` clears ranges and reclaims alias links).
- Removed `first_missing` and replaced `missing_runs(&BTreeSet)` with the PageBits method
  (used by `guard_view_locked`); `read_only_why` uses `protected.all(first, last)`.
- `smallvec 1.16.6` added to workspace + `larp-gpu` dependencies (already in `Cargo.lock`
  via `tracing-subscriber`; lock updated for `larp-gpu`).
- Tests: upstream's four PageBits tests ported verbatim
  (`page_bits_sparse_addresses_and_boundaries`,
  `page_bits_range_removal_prunes_empty_nodes_after_sparse_churn`,
  `page_bits_partial_words_overlap_and_drain`, `page_bits_match_ordered_set`); adapted
  `missing_runs_match_reference`, guard bit assertions, `empty_guards`, `open_into` test
  (insert_range), and the ignored benchmark.

Not taken, with reasons:
- `covered` / `dirty` page sets and `is_covered` / `mark_covered` / `uncover` — this tree's
  `Guards` has no `covered`/`dirty` fields or `publish_clean`; those hunks have no target.
- `PUBLISHED.clear(block)` and `bump_region_epochs(...)` in `open_into`, and `dirty`
  bookkeeping — absent in this tree.
- The rest of `24c529a` — out of this lane's files.

## 3. Gate commands and exact results

Env from AGENTS.md (`PATH`, `CC_x86_64_pc_windows_msvc`, `CXX_x86_64_pc_windows_msvc`,
`AR_x86_64_pc_windows_msvc=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`,
`LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=2 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, logs in `/home/manse/.hermes/cache/scratch/s32tex/`:

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 1m 31s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished in 27.26s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | Finished in 1.55s, no `^error`/`^warning` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 7.75s, no `^error`/`^warning` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished (fresh after the cfg(test) `any` fix; the arm compiled cleanly in the earlier 48.99s run), no `^error`/`^warning` |

An intermediate `larp-gpu` test check warned `method any is never used`; `PageBits::any` was
put behind `#[cfg(test)]` (it is only used by tests here) and the final arms are warning-free.

Docs/no-game-data (run after the commits):

- `python3 -I tests/test_docs_*.py` — all 9 files OK (4, 4, 7, 3, 2, 2, 3, 2, 2 tests),
  each rc 0.
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

Nothing was run under Wine; the platform tests below are owed to the orchestrator.

## 4. Platform tests / work owed to the orchestrator

- Wine `larp-gpu` gate (`--test-threads=1` with `DISPLAY`), especially:
  - `texture_shard_tests::*` (sizing/routing, spread, 1-vs-2-reader FIFO, no-shard drain
    fallback, cross-address deferral) — the deferral test relies on timing (60 ms timeouts)
    and on `Shape::base` for the test key.
  - `held_lately_tests::held_lately_retains_two_colliding_copies`.
  - `descriptor::read_tests::read_record_spin_policy_spins_yields_then_sleeps` and
    `contended_reader_retries_until_the_record_is_published` (now expects a `Yielded` step
    before the `Slept` step).
  - `watch::tests::page_bits_*` (including the 10k-step model test) and
    `missing_runs_match_reference`, `open_into_single_block_and_multi_block_match`, the two
    real-memory guard tests.
  - `larp-gpu` `pipeline::manifest` tests (`every_switch_*`, `the_code_side_list_*`) — a new
    switch was classified; the 16T expectation (`texture_threads(16, None) == 2`) is
    asserted in `manifest`-adjacent texevents tests, not in the manifest module.
- **Measure / A/B owed**:
  - descriptor spin policy (128 spins + yield vs old 2048-spin) on a <=16T host;
  - sharded texture readers (`larp-textures-0..1` on <=16T) on the room-exit route
    (`texture_send` / drain, 1.04 ms weighted / 1.85 ms peak at scout time);
  - watch PageBits + SmallVec aliases (behaviour-preserving port; CPU side unmeasured) and
    HeldSet (HeldSet twice the ways; collision fast path).

## 5. Blockers / open questions

- No blockers prevented any pick from compiling or being committed.
- `USED_LATELY`, `query::prewarm`/`detile_gpu::prewarm`, and `CopyBatch` from `3f1f5ef` are
  absent/conflicting in this tree (documented above); if the fleet wants them, they need a
  tree with `require_gameplay_device`/`detile_gpu.rs`/`ChunkPool` (or a separate query.rs
  lane).
- PR `#2796` was fetched from GitHub (`refs/pull/2796/head`); it is still an open PR, so its
  wake-gated deferral shape is taken as-is and may change upstream.
- `Shard::pop` is `#[cfg(test)]`; production only uses `run_with`. Fine, noted if future code
  wants to pop directly.
