# Lane s32-copy-submit — copy-wait classes, GPU_UPLOAD staging, barrier read skip, indirect parts, heapfeed merge, RT descriptor batching (fleet s31 wave 2)

Branch `lane/s32-copy-submit`, worktree `worktrees/s32-copy-submit`, cut at `integ/s31-wave1` `c1cca64f`.
Brief: `../run-dirs/fleet/s31/s32-copy-submit-brief.md`. Files: `crates/larp-gpu/src/host.rs`,
`crates/larp-gpu/src/cardzones.rs`, `crates/larp-gpu/src/staging.rs`, `crates/larp-gpu/src/barriers.rs`,
`crates/larp-gpu/src/list.rs`, `crates/larp-gpu/src/draw.rs`, `crates/larp-gpu/src/indirect.rs`,
`crates/larp-gpu/src/pipeline/manifest.rs`, `crates/larp-gpu/src/heapfeed.rs`,
`crates/larp-gpu/src/bvh.rs`, `crates/larp-gpu/src/rt.rs`.

Nothing was launched: no game run, no Wine, no Windows test binary, no play.sh/run.sh, no cargo build.
Only `cargo check` (five arms listed in §3), the docs tests and `check_no_game_data.py`. `TODO.md`, the
work register and the tracker untouched; nothing merged or pushed; no game data; `crates/larp-shader`
and `shader_cache.rs` untouched.

## 1. Commits

| sha | subject | files and counts |
|---|---|---|
| `8d6be59e` | `cherry-pick(gpu): split copy-queue wait by unfinished copy classes (upstream 4009a7ec, #6532)` | `crates/larp-gpu/src/cardzones.rs`, `crates/larp-gpu/src/host.rs`; 449 insertions(+), 13 deletions(-) |
| `b8a6f4de` | `cherry-pick(gpu/staging): back staging upload arenas with GPU_UPLOAD ReBAR memory under Wine within VRAM budget (upstream 27deb6d0)` | `crates/larp-gpu/src/staging.rs`; 93 insertions(+), 1 deletion(-) |
| `57853999` | `cherry-pick(gpu): skip BarrierX buffer reads covered by a full wait (upstream 8b7cb1b5, #211)` | `crates/larp-gpu/src/barriers.rs`, `crates/larp-gpu/src/host.rs`, `crates/larp-gpu/src/list.rs`; 352 insertions(+), 18 deletions(-) |
| `316b7af4` | `cherry-pick(gpu): skip empty indirect dispatch tails and keep four parts by default (upstream cb9f97dc, #219)` | `crates/larp-gpu/src/draw.rs`, `crates/larp-gpu/src/host.rs`, `crates/larp-gpu/src/indirect.rs`, `crates/larp-gpu/src/pipeline/manifest.rs`; 387 insertions(+), 63 deletions(-) |
| `1595d095` | `cherry-pick(gpu): merge draw-record uploads in the fed heap (upstream 85e4df3c, #140)` (partial, heapfeed only) | `crates/larp-gpu/src/heapfeed.rs`; 134 insertions(+), 8 deletions(-) |
| `4d9622c1` | `cherry-pick(gpu/rt): batch contiguous RT and BVH descriptor reads (upstream c68ecc2f, #200)` | `crates/larp-gpu/src/bvh.rs`, `crates/larp-gpu/src/rt.rs`; 1252 insertions(+), 128 deletions(-) |
| `08ced028` | `fix(gpu): finish test arms of the s32-copy-submit picks` | `barriers.rs`, `cardzones.rs`, `indirect.rs`; 7 insertions(+), 7 deletions(-) |
| `3ef4eae2` | `fix(gpu): ACCESS_RENDER_TARGET is 0x8 in the enhanced-barrier access map` | `crates/larp-gpu/src/barriers.rs`; 3 insertions(+), 3 deletions(-) |
| `5a5eb39a` | `fix(gpu): gate ACCESS_RENDER_TARGET to the test/diagnostics builds that use it` | `crates/larp-gpu/src/barriers.rs`; 1 insertion(+) |

## 2. Upstream accounting

### Pick 1 — larp `4009a7ec` (#6532), card-times copy-class wait attribution

Read in full. **Production hunks taken: all in cardzones.rs and host.rs (adapted where our tree has the
copy-wait-smart path); tests: 8/10 taken.**

- cardzones.rs: `AtomicU16` wait word, `QueueWaitWord` + record/take/clear helpers, `behind_copies`,
  `Sending.copies`, `SENT` initializer, single-word `take_queue_waits`, `Gaps` manual `Default` with
  `copy_by`/`copy_late`, `copy_wait_set_index`, `between` attribution, report line block — all taken.
  Tests `copy_wait_sets_preserve_all_class_and_truncation_bits` and
  `intra_submission_reset_clears_stale_copy_wait_classes` taken.
- host.rs: `COPY_PENDING`, `CopySignalled` bounded history, `COPY_BEHIND_TILES`, `COPY_WAIT_TRUNCATED`,
  `COPY_WAIT_SETS`, `copy_wait_classes`, `copy_wait_classes_name`, `classes_not_run`, `copy_signalled`,
  `copy_pending_bits`/`copy_pending`, `copy_pending(&local)` at both copy-send paths, recording in
  `signal_copies`, `classes_not_run` in both `behind_copies` and our `behind_copies_for_lists`, and
  `COPY_BEHIND_TILES` in `copies_behind_tiles` — taken. 6 `copy_wait_classes_tests` taken.
- NOT taken: the `loom` dev-dependency and its two `loom::model` concurrency tests
  (`concurrent_copy_wait_and_snapshot_keep_flags_with_their_classes`,
  `concurrent_copy_wait_and_clear_keep_flags_with_their_classes`): adding loom would change Cargo.lock
  and the brief scoped this to the host classification + report; single `AtomicU16` primitives are
  covered by the non-loom tests. No new switch (uses existing `LARP_CARD_TIMES`).

### Pick 2 — larp `27deb6d0` (12-10 row 11), staging GPU_UPLOAD ReBAR arenas

Read in full. **Production hunks 2/2, test 1/1 taken**: `allocate_staging` gate
(`on_wine && cardmem::may_place` -> `Host::card_mapped_buffer(Pool::Upload)` else
`Host::upload_buffer(Pool::Upload)`), `Want::make` call site, and
`allocate_staging_gates_card_mapped_on_wine_budget_and_falls_back_to_upload`. Upstream's vkd3d
note is kept verbatim in the function doc. No switch.

### Pick 3 — `46ee3524` (GitHub #2253), copy-queue uploads ahead of texture_send

**BLOCKED — upstream source absent.** Verified `git cat-file -t 46ee3524` fails in the larp clone
(all 278 refs), vodka and larp-amd; no ref `refs/pull/2253/head` exists locally; `git ls-remote
origin` fails with GitHub's DMCA takedown notice (`Repository unavailable due to DMCA takedown`).
No hunk or test could be read; nothing ported and no speculative reimplementation.

### Pick 4 — larp `8b7cb1b5` (#211), skip BarrierX buffer reads covered by a full wait

Read in full. **Production hunks and 6 tests taken, hand-adapted to our tree (no `read.direct`
field, extra card-copy buffer barrier path, mock vtable).** Proof note:

- DirectX-Specs Enhanced Barriers: an adjacent full global barrier `ALL/COMMON -> ALL/COMMON`
  orders every producer and makes writes visible to every buffer access; "Single-Queue Simultaneous
  Access" makes concurrent buffer reads unordered, and "Access Transitions"/"Sequential Barriers"
  let a read pair extend a prior write's visibility. A buffer group whose entries are all pure read
  pairs (known; no `SYNC_NONE`; not `orders_indirect`; both accesses non-`COMMON` subsets of
  `PURE_READ_ACCESSES` = vertex/constant/index/shader/indirect/copy-source/resolve-source) after
  such a barrier records nothing. Writes, `COMMON`, `NO_ACCESS`, unknown values, split halves and
  indirect-ordering entries always go through `take`/`FULL`.
- Coverage is true only when `after_full` and every group in the batch is a buffer group (texture
  groups can insert twin copies). `after_full_barrier` is set only by `sync_wait` and `title_groups`
  ending solely `[FULL]` with no trailing `twin_in`, preserved across a truly empty batch only when
  neither `twin_out` nor `twin_in` ran, and cleared on list reset, `host_list()` handoff (including
  `with_recording`), `defer_write_on`, our layer `wait()` (never FULL), and `record_buffers` (our
  extra card-copy path). `record()` returns early on zero groups.
- Also taken: diagnostics batched `READS_ELIDED`/`SPLIT_BEGINS_KEPT` counters + report wording,
  mock `Barrier` op/vtable, `only_barrier_groups_can_reuse_a_full_wait` test. Upstream's
  `mock_get_type` was not needed because our `title_groups` has no `GetType` query.

### Pick 5 — larp `cb9f97dc` (#219), skip empty indirect dispatch tails, four parts default

Read in full. **Production hunks taken; tests 9/9 pure taken; new ignored hardware test not taken.**

- `indirect.rs`: prepended `SPLIT` per mode, `SplitMode` (Wine/Native four, native
  `LARP_INDIRECT_PARTS=6` Extended six), `SplitPlan` + `split_plan` with output-size prefix and
  count-buffer gating for tails, `split_records`, `execute_split`, `PART`/`PART_BYTES` from D3D12
  constants, `OVER` grid table, `bounded`/`Bound` cfg(diagnostics)-gated, `make_for` uses the mode
  source. Tests: `default_dispatches_record_four_calls`, `four_parts_hold_the_final_gather_at_supported_sizes`,
  `only_a_native_opt_in_records_six_calls`, `screen_dispatches_count_only_the_tail`,
  `content_keeps_the_full_clamp_and_exempt_programs_stay_exempt`,
  `wine_runs_four_parts_without_a_count_buffer_even_with_opt_in`,
  `a_smaller_output_never_suppresses_nonempty_parts`, `shader_splits_as_the_host_executes`,
  `every_group_runs_once_while_the_parts_hold_the_dispatch`; compile helper updated.
- `draw.rs`: plan/split-signature path, bound_split with plan, `execute_split` + base restore,
  `split_signature()`. Dropped upstream's `list.leave_mesh()` call (our `HostList` has no such method).
- `host.rs`: our base had no `OUTPUT_SIZE`; added `OUTPUT_SIZE` + `output_size()` + `record_output_size`
  called at swap chain creation and successful `ResizeBuffers` (upstream's helper came from an
  earlier upstream commit; upstream's `is_oversized(output_size(), ..)` call is absent here (`switch_borderless` itself exists at host.rs:21133)). Used only for the
  unconditional prefix estimate; tail correctness uses count buffers.
- `manifest.rs`: `LARP_INDIRECT_PARTS` in `RUNTIME_ONLY` + the two manifest guard cases (also added
  to the runtime-knobs list).
- NOT taken: upstream's new ignored hardware test
  `the_card_writes_and_executes_every_group_in_one_part` (needs `read_back_buffer`/`alone_in_process`
  helpers this base lacks); the existing ignored `clamp_shader_executes_bit_exact_on_hardware` test
  remains.

### Pick 6 — larp `d659cb9a` (#149), join pre-sends / pool sender lists / split only under 32 lists

Read in full. **NOT LANDED (blocker note).** The commit is 4 files / 1546 insertions / 474 deletions
(96 hunks); our tree predates the `host/sendprep.rs` split (no `sendprep.rs`; monolithic `host.rs`
with `T30-31` ahead-fold and `AheadFold`/`texture_send`), has no `Summary`/`MIN_WEIGHT`/`plan_bounds`
splitter and no `in_flight_lists()` mirror. Every separable part the brief named (split gate at 32
lists in flight; one list for pre-sent uploads; constant fills batched) lives in conflicting
`host.rs` hunks against our ahead-fold, and the small files (`host/sendprep.rs`, `copyback/buffers.rs`,
`cardzones.rs` layer marks) do not exist in our tree in upstream's shape. Left for a follow-up lane
against our `submit`/`send_groups` path; no speculative reimplementation.

### Pick 7 — larp `85e4df3c` (#140), merge draw-record uploads and trim queue work

Read in full. **PARTIAL: heapfeed.rs hunks + 5 tests taken; barriers.rs/list.rs/queue.rs hunks NOT
taken.** Taken: `COALESCE_GAP` 512 -> 1024 bytes, `MAX_BRIDGED_GAP_BYTES` 512 KiB -> 1 MiB, tests
`draw_record_writes_merge_up_to_the_span_cap`, `a_gap_merges_at_the_limit_and_not_one_byte_past_it`,
`the_cards_own_range_inside_a_record_gap_blocks_the_merge`,
`the_flushs_gap_budget_holds_a_frame_of_records_and_stops_past_its_share`,
`a_late_write_inside_a_bridged_record_gap_wins_over_title_memory`. Not taken (conflicts on our older
tree, and pick 6 did not land): held-submission joining across met waits, `detach()` range
representation, `scope_cut()` single pass, plus the barriers/list/queue hunks.

### Pick 8 — larp `a89c9146` (#231), heap_buffers index / relay releases / pooled RT clears / stall logs

Read in full (10 files, 1488 insertions). **NOT LANDED (blocker note).** Only
`crates/larp-gpu/src/descriptor/host.rs` (3-line `retire_reference` switch) applies cleanly, and it
depends on the commit's conflicting `host.rs` hunks that introduce `retire_reference`; the new
`barriers/scope_hardware_test.rs` file is absent in our base; the other files conflict. No separable
piece was landable without hand-porting the host.rs additions first.

### Pick 9 — larp `c68ecc2f` (#200), batch contiguous RT and BVH descriptor reads

Read in full. **All production hunks and all tests ported** (rt.rs 1116 lines, bvh.rs 264 lines;
6 rt tests and 4 bvh tests, including `for_each_geometry_desc` 64-entry chunk parity, build/rehydrate
/post-build fallback page-boundary tests, packed-header/alloc-failure/vtable decoders).

Adaptations: `range_at` keeps our older `Option<(resource, range, sparse)>` shape and calls
`bvh::arena_place`; `built` keeps our `placed()`/`title_scratch` shape without the newer
`refuse_build`/`clear_destination` helper and uses `read_build_batch_with` + `job_with_header`;
`job` became `job_with_header` (pre-decoded header) with `built`/`rehydrated` updated; `prebuild`
uses `for_each_geometry_desc` and masks `PERFORM_UPDATE` from prebuild inputs. Only rt.rs
descriptor-read helpers were touched; no rt.rs barrier logic. No transient UAV pool (upstream
omitted it in the same commit).

## 3. Gate commands and exact results

Environment from `AGENTS.md`/brief (`PATH`, `clang-cl-xwin` for `CC_`/`CXX_`,
`AR=llvm-lib`, `CARGO_TARGET_..._LINKER=lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`,
`CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`), at HEAD `5a5eb39a`:

| gate | exact result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | `Finished dev profile ... in 8.18s`, rc 0; `^error`/`^warning`: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | `Finished dev profile ... in 34.54s`, rc 0; 0 errors/warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | `Finished dev profile ... in 1.66s`, rc 0; 0 errors/warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | `Finished dev profile ... in 8.61s`, rc 0; 0 errors/warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | `Finished dev profile ... in 37.70s`, rc 0; 0 errors/warnings |
| `for t in tests/test_docs_*.py tests/test_check_no_game_data.py; do python3 -I "$t"; done` | all 10 scripts rc 0 |
| `python3 -I scripts/check_no_game_data.py` | rc 0 |

No warnings appeared in any final arm. `-p larp --tests` does not compile larp-gpu's `#[cfg(test)]`
modules, so the `-p larp-gpu --tests` arms were run for both features; no test binary was run.
Compile-only; no runtime behaviour was measured.

## 4. Owed to the orchestrator (Wine gate / runs)

- **Wine gate** (`larp-gpu` test binary): new tests — 6 `copy_wait_classes_tests` and 2
  `cardzones::copy_wait_tests`; 1 staging `allocate_staging_*`; 6 barrier adjacency tests + 1
  `stats::elisions` + 1 `list::pix_table_tests::only_barrier_groups_can_reuse_a_full_wait`; 7
  indirect split tests plus shader compile (and existing ignored hardware clamp test); 5 heapfeed
  `coalesce_tests`; 4 bvh decoder/arena tests and 6 rt descriptor battery tests; existing suites
  for regression.
- **Runs**: with `LARP_CARD_TIMES=1`, the `the card's time by what ran` line now adds
  `of the waits for the copy queue, for copies ...` per class set (and the copy line still prints
  the class table); with `LARP_COPY_WAIT_SMART` also check `behind_copies` attribution.
- **Staging**: `LARP_FED_GPU_UPLOAD` interplay — under Wine within `cardmem::may_place` staging
  arenas now use `GPU_UPLOAD`; watch VRAM headroom on small adapters and the upload-fallback log/
  behaviour when near budget.
- **Indirect**: `LARP_INDIRECT_PARTS=6` only on native (Wine keeps four plain calls); verify
  `LARP_INDIRECT_PARTS` stays out of pipeline cache identity and tail dispatches still run.
- **Barriers**: with diagnostics, `covered reads` / `kept split begins as full barriers` counters
  should show reads elided after full waits and no ordering regressions.
- **Runs**: heapfeed coalescing and RT descriptor batching are on by default; compare frame time and
  `rt`/`bvh` counters.

## 5. Open questions / blockers

- **Pick 3** cannot be ported until `46ee3524` is supplied (not in any clone; forge/PR ref
  unavailable due to DMCA takedown).
- **Pick 6** and **Pick 8** need follow-up lanes against our older `host.rs` (post-T30-31 ahead
  fold) — upstream's `host/sendprep.rs`, `retire_reference`, `in_flight_lists`, `refuse_build`,
  `BlockRange` shapes are absent here.
- **Pick 7** remains partial (heapfeed only); the queue/list/barrier trimming parts await the
  pick-6-era host shape.
- `crates/larp-gpu/src/pipeline/manifest.rs` is shared with other lanes; this lane adds one
  `RUNTIME_ONLY` entry (`LARP_INDIRECT_PARTS`) and three test-list lines.
- Our `host.rs` intentionally gained `OUTPUT_SIZE`/`output_size()` for pick 5 because that snapshot
  comes from an upstream commit not in this base; if a later lane cherry-picks upstream's present
  changes, reconcile those names.
