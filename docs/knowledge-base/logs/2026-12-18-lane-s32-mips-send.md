# Lane s32-mips-send — mip handles' textures ahead, indexed/wave-batched mips_send, WorkQueue pool

Branch `lane/s32-mips-send`, worktree `worktrees/s32-mips-send`, cut from
`integ/s31-wave1` at `1f8dd222`. Brief: `run-dirs/fleet/s31/s32-mips-send-brief.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (the `-p larp` gate both arms + bare, and `-p larp-gpu --tests` both arms
after each pick) and the docs/no-game-data checks ran. `docs/knowledge-base/TODO.md`, the work
register and the tracker were not edited; nothing was merged, pushed, or rewritten. No game
data, no shader contents, no cache-key move; `crates/larp-shader` and `shader_cache.rs`
untouched. No new runtime switch.

## 1. Commits

| SHA | Subject | Upstream |
|---|---|---|
| `431f4cf9` | `cherry-pick(gpu/mips): make mip handles' textures ahead of the drain, off the submitting thread` | `3bb6c427`, `#6457` (and `Maker::Handles` from unported `971cea52`, `#6456`) |
| `2e807dbc` | `cherry-pick(gpu/mips): index large texture batches and group independent mip barriers` | `4321006b`, `#4404` |
| `d9687916` | `cherry-pick(gpu): parallelize mip pre-creation onto a bounded MPMC WorkQueue pool` | `58f4edc2`, `#6797` |
| this record's commit | `docs(knowledge-base): lane record for s32-mips-send` | — |

Delta over base (code, excluding this record): 5 files, +1074 / -112 (`host.rs` +406/-64,
`texevents.rs` +250/-44, `mips.rs` +148/-4, `work_queue.rs` +269 new, `lib.rs` +1).

## 2. Upstream accounting

Upstream clone: `/home/manse/A.Projects/GTA6-Emulation/larp`
(`refs/remotes/mirror/main`). All three source commits were read in full (`git show`).

State of this tree when the lane started (why the ports are hand work): `texevents.rs` has
the per-address **sharded** texture readers from lane s32-texevents (`Shard`,
`texture_shards`, `texture_threads`, no single texture `THREAD`/`send_late`), `MADE_BY` has
three makers (Thread/Drain/Slot) and there is **no `DrainStats`/`drain_totals`/`drain_line`**
(upstream `971cea52` / `#6456`, not in this brief or base); `host.rs` is instrumented with
`submitzones` (the T30-35 `mips/send`, `/ make`, `/ copies` rows) and `texsend` (per-frame
line behind `LARP_CARD_TIMES`).

### Pick 1 — `3bb6c427` (#6457) ahead of the drain — taken (hand port; 18/27 hunks)

Enumerated: 27 hunks in 3 files (`mips.rs` 6, `texevents.rs` 15, `host.rs` 6), 7 tests
(`make_ahead_tests` × 3 in mips.rs, × 4 in texevents.rs). Taken: 18 (mips 6, texevents 11,
host 1); 9 have no target (texevents 4 `DrainStats` hunks, host 5 `drain_line`/meter hunks).

**mips.rs — 6/6 hunks taken, verbatim in substance:**
- `Weak` import; `with_mips` calls `ahead_thread()` before taking `MIPS`; `queue`/`exchange`/
  `hand_out_loaded` go through `put`.
- `put` (hands each op's target texture to `ahead`, skipping a repeat of the same `Arc`),
  `AHEAD_PLACES = 16384`, `ahead` (`settled()` short-circuit, `try_send(Arc::downgrade)`, full
  channel counted in `AHEAD_NO_PLACE`), `ahead_thread` (the `larp-mips-ahead` thread, started
  once by a `OnceLock`, its start failure logged), `ahead_no_place`, `make_ahead_of`.
- 3/3 tests of `make_ahead_tests` taken verbatim.

**texevents.rs — 11/15 hunks taken; 4 have no target:**
- Taken: `Hosted` doc and `ahead: OnceLock<Option<(ID3D12Resource, u64)>>` field (+ its two
  initialisers); `MADE_BY: [AtomicU64; 5]`, `AHEAD_FAILED`, `Maker::Handles = 3` and
  `Maker::Ahead = 4` (see the dependency note below); `try_ahead`/`ahead_or_now`;
  `Hosted::texture` via `ahead_or_now` + `make_texture` + `count_made`; `Hosted::make_ahead`,
  `make_texture`, `count_made`, `settled`; the report's `kinds` closure generalised to
  `&[AtomicU64]` and the per-maker line grown to five figures plus "makes ahead the host had
  no memory for" (`AHEAD_FAILED`); 4/4 `make_ahead_tests` taken verbatim.
- Adaptation: `count_made` keeps this tree's `crate::texsend::texture_made(bytes)` call (moved
  from the old `texture` body) so the `LARP_CARD_TIMES` texsend line means what it did.
- `Maker::Handles`: upstream's per-maker accounting at `3bb6c427` assumes `971cea52` (#6456),
  which added `Maker::Handles` and moved `Host::mips_send`'s `find` from `Maker::Drain` to
  `Maker::Handles`. That commit is not in this brief or base; the variant and the
  `Host::mips_send` switch are taken here as the dependency the pick's report figures need
  (`Host::texture_drain`'s upload path stays `Maker::Drain`, as upstream).
- Not taken, with reasons: `DrainStats` struct fields (`made_ahead`, `ahead_no_place`,
  `ahead_no_memory`), `DrainStats::since`, `drain_totals` and the `drain_stats_since_…` test —
  there is no `DrainStats` in this tree (`971cea52` absent). Hand-ported instead as
  `texevents::AheadStats` / `AheadStats::since` / `ahead_totals` + one test
  (`ahead_stats_since_an_earlier_snapshot_is_what_came_between`).

**host.rs — 1/6 hunks taken; 5 have no target (plus one dependency hand port):**
- Taken: `frame_thread`'s doc names the ahead thread.
- Dependency hand port: `Host::mips_send`'s `find` calls `Maker::Handles` (upstream
  `971cea52`, #6456 — not one of `3bb6c427`'s host.rs hunks; taken so the handles' copies are
  counted apart, as upstream's drain line assumed).
- Not taken: the two `drain_line` hunks and the three `meter_tests` drain_line hunks (one is a
  `DrainStats` literal) — no `drain_line`/`DrainStats` here. Hand ported as `host::ahead_line`
  (pure formatter: "  mip handles' textures made ahead since the last line: N[, L left to the
  drains (P with no place in the queue, M the host had no memory for)]", nothing while nothing
  moved), printed per second in every build beside `texsend::line` from an `AheadStats::since`
  difference over a `static LAST`; one meter test
  (`the_ahead_line_says_what_was_made_ahead_and_what_was_left_to_the_drains`).
- Preserved: the T30-35 `mips/send` make+copies `submitzones` rows (untouched by pick 1) and
  the texevents unsent-entry handling (`handle_shows`/`handle_sent` untouched).

### Pick 2 — `4321006b` (#4404) indexed seen table + wave barriers — taken (3/3 hunks, 6 tests)

- `host.rs` 3/3 hunks: `SEEN_MAP_THRESHOLD = 96` and `find(seen, seen_idx, hosted)` (linear
  scan below the threshold, lazy `HashMap<usize, usize>` by `Arc::as_ptr` above it); the
  `steps`/`step_ops` pre-pass building `MipsStep::Upload`/`MipsStep::Copy` and the same-resource
  self-copy refusal (`SAID_SELF_COPY` once + `debug_assert_ne!`); the wave emission in the list
  closure and the rest-state pass; `MipsStep`, `MipsWaveSlot`, `emit_mips_waves` at module
  level.
- All 6 tests of `mips_send_wave_tests` taken verbatim. (The brief said 8 tests; the upstream
  commit has 6 — `git show 4321006b`.)
- Adaptation: `Op::Upload` here carries `tight` (patterns use `..`); the T30-35
  `submit: texture_send / mips / send / copies` `submitzones` row wraps each step's copy
  emission inside the wave closure so that split row still measures copy emission; `find`
  uses `Maker::Handles` (pick 1).
- Preserved: Shows-only batches build no `steps`, so they take the rest-state path with no
  wave setup (upstream's second sub-commit behaviour).

### Pick 3 — `58f4edc2` (#6797) MPMC WorkQueue pools — partially taken (11/24 hunks, 4 tests)

Enumerated: 24 hunks in 4 files (`work_queue.rs` 1 new file, `lib.rs` 1, `mips.rs` 5,
`texevents.rs` 17), 4 tests (all in `work_queue.rs`).

- `work_queue.rs` (269 lines) taken **verbatim** from upstream, with its 4 tests
  (`pool_workers_scales_conservatively_across_cpu_counts`,
  `bounded_queue_rejects_past_cap_and_accepts_after_pop`,
  `unbounded_pool_processes_all_items_exactly_once_across_workers`,
  `spawn_pool_handles_partial_and_total_spawn_failures`); `lib.rs` declares `mod work_queue;`.
- `mips.rs` 5/5 hunks taken: `AHEAD_MAX_WORKERS = 4`, `ahead_thread()` returns
  `Option<&'static AheadQueue>` from `spawn_pool("larp-mips-ahead", pool_workers(available_parallelism(),
  AHEAD_MAX_WORKERS), Some(AHEAD_PLACES), frame_thread, …)`, `ahead()` pushes onto the
  `WorkQueue` (no place → `AHEAD_NO_PLACE`), docs say worker pool, test comment says worker.
  Adaptation: `AHEAD_NO_PLACE` (and `AHEAD_FAILED`) stay counted in every build here, as pick
  1 left them at `3bb6c427`; upstream's later `#[cfg(feature = "diagnostics")]` gating
  (`998ef26a` / #6575, not in this brief) is not applied, because `host::ahead_line` reads
  them in every build.
- `texevents.rs`: 4/17 hunks taken (doc wording of this lane's ahead code: `AHEAD_FAILED`,
  `Maker::Ahead`, `Hosted::make_ahead`, and the `AheadStats` doc/fields renamed to worker
  pool). **13 not taken**, because this tree's texture readers are not upstream's:
  - `send_late()` and its single `larp-textures` `THREAD` do not exist here — lane
    s32-texevents replaced them with per-address sharded `Shard` readers
    (`texture_shards`, `texture_threads` 2 on <=16T / 3–4 above, `LARP_TEXEVENT_THREADS`).
    So the `late_pool()` / `LATE_MAX_WORKERS = 3` / `spawn_pool("larp-textures", …)` hunk and
    the `placed()` initialisation hunk have no target; the detiling path keeps its sharded
    readers (a shared MPMC pool without per-address FIFO would undo that lane's ordering).
  - The remaining texevents hunks are doc wording ("the texture thread" → "a texture worker")
    over the old single-thread readers, `take()`'s comment and the `DrainStats` docs — no
    target or not this lane's wording to rewrite.
- No tests were dropped: the commit has none outside `work_queue.rs`.

### Tests brought by this lane (all compile under `larp-gpu --tests`, both arms)

Pick 1: `mips::make_ahead_tests::*` (3), `texevents::make_ahead_tests::*` (4 +
`ahead_stats_since_an_earlier_snapshot_is_what_came_between`), `host::meter_tests::
the_ahead_line_says_what_was_made_ahead_and_what_was_left_to_the_drains`. Pick 2:
`host::mips_send_wave_tests::*` (6). Pick 3: `work_queue::tests::*` (4).

## 3. Gate commands and exact results

Env from AGENTS.md (`PATH`, `CC_x86_64_pc_windows_msvc`, `CXX_x86_64_pc_windows_msvc`,
`AR_x86_64_pc_windows_msvc=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`,
`LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=1 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, logs in `/home/manse/.hermes/cache/scratch/s32ms/`:

Per pick, `-p larp-gpu --tests` (lib + test target):

| pick | command | rc | result |
|---|---|---|---|
| 1 | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | Finished 1m 51s cold (re-check 10.09s), no `^error`/`^warning` |
| 1 | `… --tests --features diagnostics` | 0 | Finished 41.13s, no `^error`/`^warning` |
| 2 | `… --tests` | 0 | Finished 23.73s, no `^error`/`^warning` |
| 2 | `… --tests --features diagnostics` | 0 | Finished 38.25s, no `^error`/`^warning` |
| 3 | `… --tests` | 0 | Finished 9.19s (re-check), no `^error`/`^warning` |
| 3 | `… --tests --features diagnostics` | 0 | Finished 10.09s (re-check), no `^error`/`^warning` |

The brief's gate on the final tree (`-p larp`, both arms + bare) is recorded below once it
finished:

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | Finished 2m 11s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | Finished 27.39s, no `^error`/`^warning` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | Finished 1.37s, no `^error`/`^warning` |

Docs/no-game-data (run after the commits):

- `python3 -I tests/test_docs_*.py` — all 9 files OK (`cli_flags`, `design_rows`, `links`,
  `list_items`, `pr_template`, `repeated_lines`, `repo_paths`, `table_ids`, `table_rows`),
  each rc 0.
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

Nothing was run under Wine; the platform tests below are owed to the orchestrator.

## 4. Platform tests / work owed to the orchestrator

- Wine `larp-gpu` gate (`--test-threads=1` with `DISPLAY`), especially the new tests:
  - `mips::make_ahead_tests::*` (3; pure).
  - `texevents::make_ahead_tests::*` (5; the thread test waits on channels with a 60 s
    bound).
  - `host::mips_send_wave_tests::*` (6; pure), `host::meter_tests::
    the_ahead_line_says_what_was_made_ahead_and_what_was_left_to_the_drains` (pure).
  - `work_queue::tests::*` (4; the unbounded-pool test spawns 4 threads and 400 items).
  - Existing `larp-gpu` tests most exposed to pick 1/2: anything that exercises `Host::
    mips_send`, `crate::mips` hand-out/exchange paths and `texevents::Hosted::texture`.
    Pick 1 starts a process-wide `larp-mips-ahead` thread on the first `with_mips` call
    (cheap, but a fixture calling `mips` now spawns it); pick 2 changes the barrier record
    order for mip sends (fewer, batched `ResourceBarrier` calls) — the Wine gate and a real
    run are what prove the copy-state ordering on the card.
- **Measure / A/B owed**: (a) the ahead pool moving `CreatePlacedResource` off the
  submitting thread — read `submit: texture_send / mips / send / make` (should drop), the new
  per-second ahead line (made ahead vs left to the drains, no place / no memory), and the
  diagnostics "made by who needed them first" fifth figure; (b) pick 2's wave batching and
  the 96-texture HashMap crossover on a large streaming burst (the room-exit route, T30-34's
  `mips/send` 6.71 ms on 123 textures / 566 copies); (c) pick 3's worker count
  (`pool_workers`: 4 on >=16T for `larp-mips-ahead`), expecting more threads on <=16T hosts
  than the single thread it replaces.
- No new switch, so no manifest/switch-list update; `tests/test_docs_*.py` unchanged.

## 5. Blockers / open questions

- No pick was blocked. All three compile both arms and bare; only compile checks and docs
  checks were run here, no tests.
- **Drain accounting (`971cea52` / #6456) is not in this tree**, so pick 1's `host.rs`
  `drain_line` and `texevents.rs` `DrainStats`/`drain_totals` hunks have no target and were
  hand-ported as `AheadStats`/`ahead_totals` + `host::ahead_line` (a new per-second info line
  in every build, quiet while nothing moved). If #6456 is ported later, `drain_line`'s
  `made_ahead`/`ahead_no_place`/`ahead_no_memory` fields can be filled from
  `texevents::ahead_totals()` and this ahead line retired.
- **Pick 3's texevents half does not apply** because lane s32-texevents replaced the single
  texture thread with per-address sharded readers. If the fleet wants `LATE_MAX_WORKERS = 3`
  MPMC detiling later, it is a redesign of that sharding (FIFO per address would have to move
  into the pool), not a cherry-pick.
- `AHEAD_NO_PLACE`/`AHEAD_FAILED` are counted in every build here (pick 1's state); upstream
  later gated them behind `diagnostics` (#6575). Left ungated because the ahead line reads
  them in every build; a follow-up could gate them and have the line print only from
  diagnostics.
- `Hosted::make_ahead`'s `let _ = self.texture(Maker::Ahead);` (upstream: bare call) avoids
  an unused-`Option` lint.
- The brief's "8 tests" for pick 2 and "~340 lines" match only loosely: upstream `4321006b`
  has 6 tests and the port is ~300 lines (helper + tests).
