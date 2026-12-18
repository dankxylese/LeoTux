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
| `c12aa977` | `docs(knowledge-base): lane record for s32-texevents` | — |
| `a5068644` | `fix(gpu): start texevents shard pool only when ours() meets an entry` | verification round 1, F3 |
| `b5e57062` | `test(gpu): port upstream panic/cancel and same-address FIFO publication tests` | verification round 1, F1 |
| `53f8ff58` | `test(gpu): restore partial-pool drain-fallback loop for texevents queue` | verification round 1, F2 |
| `a628f7ff` | `fix(gpu): yield on the 64th read_record backoff, matching upstream` | verification round 1, F4 |
| this record's commit | `docs(knowledge-base): lane record for s32-texevents (round-1 fixes)` | — |

Delta over base (code, excluding this record): 10 files, +1296 / -210 (`texevents.rs`
+733/-71, `watch.rs` +452/-118, `host.rs` +62/-10, `descriptor.rs` +22/-10,
`descriptor/read_tests.rs` +20/-1, `manifest.rs` +2, `docs/environment-variables.md` +1,
`Cargo.toml` +2, `larp-gpu/Cargo.toml` +1, `Cargo.lock` +1).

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

Tests taken/adapted (in `mod texture_shard_tests`; every upstream texevents test is accounted
for):
- `texture_reader_sizing_and_routing` — f95c0ab + 3ab56a9 (`texture_threads`); 16T expects 2
  (upstream 24c529a had 4 before 3ab56a9).
- `texture_shards_spread_aligned_addresses_across_available_readers` — f95c0ab verbatim.
- `texture_shards_keep_same_page_fifo_for_one_and_two_readers` — f95c0ab's
  `texture_shards_read_in_address_order_even_with_collisions` adapted to the brief's 1-vs-2
  readers + repeated same-address events (drives `Queue::enqueue`/`Shard::pop`).
- `texture_queue_keeps_drain_fallback_for_empty_and_partial_pools` — f95c0ab verbatim loop
  `for count in [0, 3]`, asserting per-shard `shard_index(address, count)` routing, FIFO pops,
  drain reads, and empty shards after.
- `texture_worker_panic_hands_back_to_drain_and_cancelled_read_is_discarded` — f95c0ab
  verbatim test of `read_with(by_drain = false)`: panic leaves `Waiting` for the drain and
  `Cancelled` becomes `Dropped`. `read_with(by_drain = false)` has no production caller now
  (shards use `try_read_background`, the drain calls `read_late(.., true)`); it is kept as
  the reader state machine's single-entry form and is exercised here and by the
  `drain_and_shard_*` test's `read_late(&older, false)` path.
- `texture_shard_panic_hands_back_to_drain_and_cancelled_read_is_discarded` — same two cases
  through the production shard path `Late::try_read_background` (panic returns `false` /
  `Waiting`, drain reads it; `Cancelled` returns `true` / `Dropped`).
- `ours_blocks_same_address_placed_until_the_drain_publishes` — 24c529a, adapted:
  `Hosted::for_test()`; our diagnostics-only, unit-returning `read_for_copy` is replaced by a
  test-local `publish()` swap over `shape.held` (values 2 then 1, `u32::MAX` before any read),
  calling `read_for_copy` too under `diagnostics` and asserting `hosted.present == 1` there.
- `drain_and_shard_publish_same_address_reads_in_fifo_order` — 24c529a, same adaptation,
  both `deferred = false/true` cases; drives `read_late(&older, false)` and
  `read_with(false, ..)` against a drain read.
- `drain_only_and_bound_deferred_do_not_block_unrelated_addresses_on_same_shard` — #2796
  `ddd1941` test, adapted to `Hosted::for_test` and `read_for_copy` as above.

Not taken, with reasons:
- `f95c0ab`'s `regions.rs` lock-free paged `RangeSet` — out of this lane's files (RangeSet is
  ruled out/already ours per the scout log).
- `24c529a`'s other files (list, draw, heaps, rt, watch — watch picked separately below) —
  out of scope.
- `24c529a` `filled_watch` hunk and `filled_read` — no `LARP_FILLED_LEVELS` in this tree.
- `start_texture_worker`'s `host::background_thread(true)` / `larp_tracy::thread_name` —
  this tree's worker setup is `host::frame_thread()` only (kept as it was).
- `DetileQueued` bookkeeping in `Shard` — absent in this tree.

Round-1 fixes to this pick: F1 (the three skipped tests above + `try_read_background`
coverage), F2 (`[0, 3]` partial-pool loop restored), F3 (`texture_shards()` moved inside
`with_registry` after the `hit.is_empty()` check in `ours()`, so an `ours()` write that meets
no entry no longer starts the pool).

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
  `READ_RECORD_SPINS = 128`. The retry count is incremented before comparing, as upstream
  4d323f0 does, so the 64th backoff yields once (after `READ_RECORD_YIELD - 1` = 63
  `spin_loop`s); retries 65..=128 spin, and the 129th and later sleep 1 ms.
- `descriptor/read_tests.rs`: instrumented `yield_now` (`Step::Yielded`); contended test now
  asserts `Yielded { spins: READ_RECORD_YIELD - 1 }` then `Slept { spins: READ_RECORD_SPINS - 1,
  duration: 1 ms }`; `read_record_spin_policy_spins_yields_then_sleeps` pins the constants.
- Not taken: 4d323f0's `subrender.rs` mixer timer and `larp-hle/src/runtime.rs` hunks — out of
  this lane's files.
- **Sleep-path note (round-1 F4)**: our `read_record` has no `WaitOnAddress` park; from the
  129th retry it sleeps 1 ms on every retry and does **not** reset the count or yield again.
  Upstream 4d323f0's `read_striped` parks in `wait_for_writer` and resets `spins`, yielding
  once per cycle. So the "no 1 ms park on ordinary writers" statement is true only within the
  128-retry window: ordinary contention that exceeds ~128 backoffs now parks where the
  2048-spin arm did not. This is the adaptation the brief asked for (constants + yield);
  the measurement decides whether 128 is too low.
- **A/B owed**: the 128-spin + yield policy against the old 2048-spin arm on a <=16T host
  (the brief's note), watching park/sleep counts as well as frame time.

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

First landing (before verification round 1):

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 1m 31s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished in 27.26s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | Finished in 1.55s, no `^error`/`^warning` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 7.75s, no `^error`/`^warning` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished (fresh after the cfg(test) `any` fix; the arm compiled cleanly in the earlier 48.99s run), no `^error`/`^warning` |

Round-1 fix commits (`a5068644`, `b5e57062`, `53f8ff58`, `a628f7ff`; logs `fix_*.log`):

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 14.46s, no `^error`/`^warning` |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished in 12.97s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | Finished in 8.57s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished in 7.50s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | Finished in 0.65s, no `^error`/`^warning` |

An intermediate `larp-gpu` test check warned `method any is never used`; `PageBits::any` was
put behind `#[cfg(test)]` (it is only used by tests here) and the final arms are warning-free.

Docs/no-game-data (run after the commits):

- `python3 -I tests/test_docs_*.py` — all 9 files OK (4, 4, 7, 3, 2, 2, 3, 2, 2 tests),
  each rc 0.
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

Nothing was run under Wine; the platform tests below are owed to the orchestrator.

## 4. Platform tests / work owed to the orchestrator

- Wine `larp-gpu` gate (`--test-threads=1` with `DISPLAY`), especially:
  - `texture_shard_tests::*` (sizing/routing, spread, 1-vs-2-reader FIFO, `[0, 3]`
    empty/partial-pool drain fallback, reader panic/cancel via `read_with(false)` and
    `try_read_background`, same-address publication FIFO through `read_late`/`read_with`,
    cross-address deferral) — the timed tests use 50–60 ms timeouts and `Shape::held`/`base`
    for the test key, so a slow/loaded Wine host could make them flaky.
  - `held_lately_tests::held_lately_retains_two_colliding_copies`.
  - `descriptor::read_tests::read_record_spin_policy_spins_yields_then_sleeps` and
    `contended_reader_retries_until_the_record_is_published` (expects
    `Yielded { spins: 63 }` then `Slept { spins: 127, 1 ms }`).
  - `watch::tests::page_bits_*` (including the 10k-step model test) and
    `missing_runs_match_reference`, `open_into_single_block_and_multi_block_match`, the two
    real-memory guard tests.
  - `larp-gpu` `pipeline::manifest` tests (`every_switch_*`, `the_code_side_list_*`) — a new
    switch was classified; the 16T expectation (`texture_threads(16, None) == 2`) is
    asserted in `manifest`-adjacent texevents tests, not in the manifest module.
- **Measure / A/B owed**:
  - descriptor spin policy (128 spins + yield vs old 2048-spin) on a <=16T host, including
    park/sleep counts (the 1 ms sleep from retry 129 on does not reset or yield again; the
    "no park on ordinary writers" window is 128 retries, not 2048);
  - sharded texture readers (`larp-textures-0..1` on <=16T) on the room-exit route
    (`texture_send` / drain, 1.04 ms weighted / 1.85 ms peak at scout time);
  - watch PageBits + SmallVec aliases (behaviour-preserving port; CPU side unmeasured) and
    HeldSet (HeldSet twice the ways; collision fast path).

## 5. Blockers / open questions

- No blockers prevented any pick from compiling or being committed. Verification round 1
  failed only on test-port completeness (production code faithful); the four fix commits
  above close F1–F4; only compile checks and docs checks were run here, no tests.
- `Late::read_with(by_drain = false)` has no production caller in the sharded design (the
  shard uses `try_read_background`, the drain calls `read_late(.., true)`). It is kept as the
  single-entry state machine and is covered by the ported f95c0ab panic/cancel test and by
  `read_late(&older, false)` in the FIFO publication test; if a future change makes it truly
  unreachable, removing `wait_for_drain`/the post-loop wait is the cleanup.
- `USED_LATELY`, `query::prewarm`/`detile_gpu::prewarm`, and `CopyBatch` from `3f1f5ef` are
  absent/conflicting in this tree (documented above); if the fleet wants them, they need a
  tree with `require_gameplay_device`/`detile_gpu.rs`/`ChunkPool` (or a separate query.rs
  lane).
- PR `#2796` was fetched from GitHub (`refs/pull/2796/head`); it is still an open PR, so its
  wake-gated deferral shape is taken as-is and may change upstream.
- `Shard::pop` is `#[cfg(test)]`; production only uses `run_with`. Fine, noted if future code
  wants to pop directly.
