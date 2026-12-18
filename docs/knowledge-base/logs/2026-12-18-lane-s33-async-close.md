# Lane s33-async-close — opt-in async title-list close worker (LARP_ASYNC_CLOSE)

Branch `lane/s33-async-close`, worktree `worktrees/s33-async-close`, cut from
`d4fc2c1b` (master). Brief: `run-dirs/fleet/s33/s33-async-close-brief.md`.
Findings: `run-dirs/fleet/s33/s33-async-close-findings.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`run.sh`.
Only `cargo check` (in the worktree's own `target`, cold) and the docs/no-game-data scripts
ran. No new launcher default; `docs/knowledge-base/TODO.md`, the register and the tracker
were not edited; nothing merged, pushed or rewritten. No game data, no shader contents;
`crates/larp-shader` and `shader_cache.rs` untouched.

## 1. Commits

| SHA | Subject | Upstream |
|---|---|---|
| `a41dcc39` | `cherry-pick(gpu): opt-in async title-list close worker (LARP_ASYNC_CLOSE)` | `f226c2b` (vodka; the `LARP_ASYNC_CLOSE` part only) |
| `a2896398` | `fix(larp-gpu): join the pending async close on drop; pin open_side's join (s33-async-close verify-1)` | — (verification round 1) |
| this record's commit | `docs(knowledge-base): lane record corrections (s33-async-close verify-1)` | — |

Delta over base (code, excluding this record): 4 files, +591 / -5 (`host.rs` +558/-1,
`list.rs` +4/-1, `manifest.rs` +28/-3, `docs/environment-variables.md` +1). The pick commit
alone was `host.rs` +478/-1, `list.rs` +4/-1, `manifest.rs` +28/-3, docs +1 (+511/-5); the
fix commit is `host.rs` +100/-20 and the docs row one line changed (insertion and deletion
counts from git's numstat, not changed-line totals).

## 2. Upstream accounting

Upstream clone `/home/manse/A.Projects/GTA6-Emulation/vodka`, `git show f226c2b` read in
full. `f226c2b` bundles six unrelated changes (6 files, +1507/-206):

| part | files | taken? |
|---|---|---|
| **`LARP_ASYNC_CLOSE`** — closer worker (`mod closing`, `close_state`, `close_parked_async`/join, `Drop` join, line) | `host.rs` | **taken**, adapted (hand port; see below) |
| `LARP_CBV_SCRATCH_REUSE` (`CachedCbv`/`CbvFill`, `prepare_cbv_cache`/`cached_cbv`/`cbv_fill_range`) | `draw.rs`, `manifest.rs` | no — not this lane's pick |
| burst promotion (`pending.len() >= 16` block of `promote_pending`) | `list/thin.rs` | no |
| fixed-size `Front::put<const N>` command encoding | `list/thin.rs` | no |
| idle bind/indirect trims (`Spare::trim`, `CardConstPool::trim`, `trim_idle_bind_spares`, `IdlePool`/`IDLE_INDIRECT_BYTES`) | `host.rs`, `list.rs` | no |
| `DIRTY_WROTE`/`for_each_wrote`, `FillDisposition`/`defer_fill` return, `card_flights`, `replay_plans`, `CopyRuns`, `Batch::take_pending`/`take_indexed`, runtime GPU driver logging | `host.rs`, `copyback/buffers.rs` | no |

The upstream `manifest.rs` hunk only adds `LARP_CBV_SCRATCH_REUSE`; `LARP_ASYNC_CLOSE` was
already in upstream's `RUNTIME_ONLY`/test list before `f226c2b` (an earlier upstream commit,
not in this tree), so the manifest rows here are written fresh for this switch.

Upstream's added tests in `f226c2b` are 25 (7 in `mod closing` — taken/adapted here; 18 in
the parts not taken, none taken, each part with its reason):

| part (not taken here) | upstream tests not taken |
|---|---|
| `LARP_CBV_SCRATCH_REUSE` (`draw.rs`, 4) | `deferred_cbvs_revalidate_independently_and_raw_slots_expire`, `disabled_cbv_revalidation_always_misses_stale_epoch_entries`, `cbv_scope_and_epoch_reuse_invalidate_all_entries`, `cbv_revalidation_rejects_ambiguous_sources_and_uses_exact_bytes` |
| idle bind/indirect trims (`host.rs`, 3; `list.rs`, 1) | `spare_trim_preserves_lifo_hot_end_skips_pc_chunks_and_keeps_alive_exact`, `spare_demand_requires_two_cold_windows_after_burst_reuse`, `card_const_spare_trim_drops_cold_front_off_lock_down_to_floor`, `idle_list_sheds_oversized_indirect_off_lock_and_retains_64kib_hot` |
| burst promotion + fixed encoding (`list/thin.rs`, 4) | `burst_promotion_matches_scalar_order_and_wake_count`, `racing_promotions_and_worker_claim_each_entry_once`, `fixed_writer_matches_slice_encoding_for_mixed_commands`, `fixed_commands_cross_the_chunk_boundary_as_a_unit` |
| `DIRTY_WROTE`/`FillDisposition`/`Batch`/`CopyRuns`/`card_flights` (`host.rs`, 5) | `for_each_wrote_empty_after_clear`, `card_flights_exclude_waited_work_and_preserve_unknown_dependencies`, `take_pending_repairs_first_middle_and_last_and_allows_readding`, `replay_preserves_wait_only_and_mixed_plans`, `copy_runs_accumulate_bytes_and_exclude_gaps` |
| runtime GPU driver logging (`host.rs`, 1) | `selected_driver_labels_preserve_raw_umd_and_adapter_identity` |

(`copyback/buffers.rs` and `manifest.rs` add no tests in `f226c2b`.)

### Why it is a hand port

Upstream's async close rides on the **parked-list base**: `LARP_DEFER_CLOSE`,
`PENDING_CLOSES`/`MOST_PENDING_CLOSES`, `pending_close: AtomicBool`,
`prepare_close`/`finish_pending_close`/`close_native`/`close_parked_async`. **None of that
exists in this tree** (`grep pending_close|PENDING_CLOSES|MOST_PENDING_CLOSES|defer_close|
prepare_close` over `crates/` is empty; the tree's close is synchronous:
`list.rs:1025` `close` → `host.close()` → `host.rs:14366` `cardcalls::close(&self.list, ||
self.list.Close())` — the same conclusion as `s33-dig-backlog-report.md:164`). So the
`closing` module is taken as upstream wrote it and the state machine is built for a
synchronous close:

- **`closing` module** (`host.rs`, ~365 lines incl. tests): constants `QUEUED`/`RUNNING`/
  `DONE`/`CAP = 128`/`UNEXPECTED`; `State<T = ID3D12GraphicsCommandList> { Open,
  Closing(Arc<Ticket<T>>), Closed }` (**no `Parked`**) with `assert_recording` (cfg debug)
  and `finish(join, retired)` (joins once; `Open`/`Closed` do nothing); `Ticket<T> { state,
  hr, list }`; `Closer<T>` (`queue: Mutex<VecDeque<Arc<Ticket<T>>>>`, `work`/`done`
  condvars, `done_lock`, `alive`, test-only `waiting`) with `new`/`enqueue` (returns `None`
  past `CAP` or when the worker exited)/`run` (CAS `QUEUED→RUNNING`,
  `catch_unwind(AssertUnwindSafe(close))` publishing `UNEXPECTED` on a panic, `DONE` under
  `done_lock`, `notify_all`)/`join` (`Ready` when already `DONE`, `Stolen` when the joiner
  ran it, `Waited` on the condvar)/`worker` (sets `alive` false on exit via `Exit` drop);
  `native` (wraps `crate::cardcalls::close(list, || unsafe { list.Close() })`, returning the
  `HRESULT` — adapted: upstream calls `list.Close()` bare, this tree keeps `list.Close`
  counted and timed in `cardcalls`, now on the `larp-close` thread); `enabled()` (the
  `LARP_ASYNC_CLOSE` trimmed-`"1"` read, overridable in tests by `force_for_test`/`ON_TEST`,
  `#[cfg(test)]` only); `closer()` (`OnceLock`, start line `perf: async command-list close
  worker (LARP_ASYNC_CLOSE)` with `on`, thread `larp-close`; a failed spawn yields the
  cached `None` → inline close); `STATS`/`enqueue`/`join` (counts the join, the steal and
  the wait, `join` ns; a negative `hr` calls `fail` with `close_inline`'s exact text:
  `windows::core::Error::from_hresult(HRESULT(hr))` formatted as `{e}`, so one log phrase
  matches both paths — upstream's `last_notes(&[owner])` clause dropped, no such helper
  here)/`line(frames)` (`closes a frame: async N, stolen N, waited N, join N us`, only when
  a close joined; `async` counts every join, `stolen`/`waited` its two subsets).
- **`HostList.close_state: Mutex<closing::State>`** (new field): `make_list` sets `Open`
  when made open else `Closed`; the test mock `mock_host_list` is `Open` (it records PIX
  events onto `list`).
- **`HostList::close()`** split into **`record_close()`** (the bookkeeping verbatim:
  `query::close`, `card_budget_out`, `deferred().at_close.run(true)`, `own_back`,
  `cardzones::close`, PIX `EndEvent`s, diagnostics timestamps) and **`close_inline()`**
  (`cardcalls::close` + `closed_side(LEASE_LIST)`); it now closes no further when the list
  is not `Open` (a list already closed or with a pending async close is joined instead).
  The synchronous internal paths (`rt`, `passrec`, `draw`, `capture`, `cut`/`end_at_write`
  parts) are unchanged.
- **`HostList::close_async()`** — what `list.rs`'s `ID3D12GraphicsCommandList::Close` now
  calls (`list.rs:1025`): `assert_recording` in debug; bookkeeping here; with
  `LARP_ASYNC_CLOSE=1` **and a title-owned list** (`self.title`; the test mocks close
  inline) `closing::enqueue(&self.list)` and `state = Closing(ticket)`; otherwise (switch
  off, queue full, no worker, non-title list) `close_inline` and `Closed`.
- **`HostList::finish_pending_close()`** — `close_state().finish(closing::join,
  || self.closed_side(LEASE_LIST))`: joins the ticket, then tells the lease the recording
  closed and sets `Closed`; repeated calls do nothing. Called from **`open_side`**
  (`side == LEASE_LIST`, before `leases` is locked), **`release`** (before `clear`),
  **`reset`** (before `clear`, upstream's order), **`Drop`** (below), **`Host::submit`**
  (in the per-run loop, after the fill-late waits and before `run_deferred` and before
  `lists.push(list.list.cast().ok())` — the "ticket join before ECL", on the
  `larp-submit-ahead` worker for detached lists; upstream's order) and
  **`Host::execute_own`** (before the list is pushed). `Host::submit` also carries
  upstream's guard as a `debug_assert!(!matches!(*list.close_state(), Closing(_)))` right
  before `lists.push(...)`.
- **`impl Drop for HostList`** — upstream's drop-join (`f226c2b:13155`, pre-existing at
  `f5377c8:12551`): `drop` calls `finish_pending_close()`, so a title list closed through
  the closer and then dropped without a submission or reset (the title's `Release`) joins
  before its `leases` field drops — the lease cannot clear the allocator's `recording`
  while the closer thread is inside the native `Close`, and a failed `Close` still reaches
  `fail`. Upstream's `return_card_constants(&self.card_constants)` has no counterpart: this
  tree's list owns its constants buffer and drops it with the field.
- **`open_side`** sets `close_state = Open` after the allocator open succeeds.
- **`closing::line(frames)`** called beside `late_line(frames)` in the frame metre.

Not taken from upstream's async-close part, with reasons:
- `State::Parked`, `PENDING_CLOSES` increment/decrement, `pending_close()`,
  `close_parked_async()` — no parked-list base in this tree; the 209-229 title closes a
  frame are the measured hot set and go through `list.rs::close` → `close_async`.
- `recording_list()`/`mark_recording()` and their debug assert: this tree reads
  `HostList.list` directly in many modules (no single seam on the recording path).
  `State::assert_recording` is kept and called at `close_async`'s entry (debug) instead,
  which pins only a **second `Close`** on a list already closing or closed — **not**
  recording after enqueue. Nothing in this layer (debug included) checks that a title does
  not record into a list after `Close` returned with `LARP_ASYNC_CLOSE=1`; see §6.
- `last_notes(&[owner])` in the join failure (no such helper; the bare text is
  `close_inline`'s).
- the post-ECL "steal from the back while the closer drains the front" loop
  (`for list in runs.iter().rev() { list.finish_pending_close(); }`): not needed here — the
  join sits in the submit loop before any list is cast for ECL.
- upstream's `#[cfg(windows)] #[ignore]` `open_side_joins_outstanding_close` shape
  (real-device, no explicit finish) is adapted to a non-ignored mock test (below).

### Upstream tests brought (all in `host::closing::tests`)

`pipelined_close_done_steal_and_wait`, `close_ticket_panic_marks_done_and_thread_survives`,
`close_failure_reported_by_joiner`, `close_join_runs_bookkeeping_once` (adapted to
`State::{Closing, Open, Closed}` — the `Parked` case replaced by `Open`/`Closed` no-ops),
`a_second_close_while_closing_asserts` (upstream's `recording_after_enqueue_asserts`,
renamed: `#[cfg(debug_assertions)]`, `#[should_panic]` on
`State::Closing(..).assert_recording()`, which is what `close_async`'s entry assert pins),
`bounded_queue_and_concurrent_steals_run_each_close_once` (10,000 closes, 8 submitters +
worker, each once), and `open_side_joins_outstanding_close`: adapted to a mock list and
**no longer ignored** — the closer is forced on by the `cfg(test)` hook, the list is put in
`Closing` with a ticket made by hand that is in no closer queue, `open_side(LEASE_LIST,
Opened::Title, …)` is called with no explicit `finish_pending_close()`, and the test asserts
the ticket is `DONE`, `hr == 0` and the mock recorded exactly one `Close`. Only
`open_side`'s own join can finish that ticket, so deleting that join leaves it `QUEUED` and
the test fails (it also handles `open_side`'s open failing without a host device, or
resetting the mock when a host exists).

### Guard / manifest / docs

- `pipeline/manifest.rs`: `LARP_ASYNC_CLOSE` in `RUNTIME_ONLY` (beside `LARP_SUBMIT_AHEAD`,
  comment updated) and in `CODE_READS` (sorted between `LARP_ASK_WHY` and
  `LARP_AUDIO_DEADLINE`); new guard test `async_close_switch_preserves_the_warm_manifest`
  (values `0` and `1` read the manifest written without the switch; module-level
  `two_configs_differing_only_by_a_launcher_knob_share_the_identity` and
  `every_switch_the_crates_read_is_classified` cover it through `RUNTIME_ONLY`/`CODE_READS`).
- `docs/environment-variables.md`: new `LARP_ASYNC_CLOSE` row after `LARP_SUBMIT_AHEAD`
  (values, default off, what moves, the join points, the start and per-second lines,
  what it does not touch, falsifier).

## 3. Interactions checked (brief's list)

- **Submission order**: unchanged. The join is a wait, not a reorder; a list is only named
  to `ExecuteCommandLists` after its `Close` returned (`join` returns only after `DONE` or
  after the joiner ran the close). No `Close` is issued twice (a second `close_async`/
  `close` on a non-`Open` list only joins).
- **Allocator leases**: `closed_side(LEASE_LIST)` now runs after the join (or after the
  inline close) instead of right after `self.list.Close()`; the `Lease` itself stays in
  `HostList.leases` until `open_side`/`release` as before, so `Pooled.leases` still blocks
  an allocator reset while the list holds it. `Lease::drop` clears `recording`, so a list
  dropped with a ticket in flight would make its allocator reset-eligible while the closer
  thread is in `Close` — `impl Drop for HostList` joins before the `leases` field drops
  (upstream's drop-join), so the lease only goes after the close finished; `reset` joins
  before `clear`, and `release`/`open_side` join before dropping leases.
  `open_side` joins before locking `leases` (so the join's `closed_side` cannot recurse on
  the lock `open_side` is about to take); `open_side` drops `leases` before locking
  `close_state`. Lock order everywhere: `close_state` → `leases`, never the reverse.
- **T30-35 `mips/send` rows**: untouched (`texture_send`/`mips`/`send` code not changed).
  The join sits under the per-run loop's `steps` `submitzones` row (after the fill-late
  waits, upstream's order), so a real wait would show there and in `closes a frame …
  waited … join`.
- **`LARP_SUBMIT_AHEAD`**: independent switch; with it on the local `Close` returns after
  the bookkeeping + enqueue, the title detaches the list at `ExecuteCommandLists`, and the
  `larp-submit-ahead` worker joins the ticket inside `Host::submit` before its
  `ExecuteCommandLists`; with it off the join runs on the title thread in the same
  `Host::submit`. Nothing in the closer depends on `late()`. `LARP_GPU_TIMING` still
  disables `LARP_SUBMIT_AHEAD` only.
- **Copy-wait class attribution**: untouched (`behind_copies`/`cardzones` classes, the
  close's fills and `card_budget_out` stay in `record_close` on the closing thread).
- **`cardcalls`/stall attribution**: `list.Close` stays instrumented (`cardcalls::close`),
  so the `cardcalls` row keeps its count and microseconds and its slow-call name carries
  the `larp-close` thread.

## 4. Gate commands and exact results

Env from AGENTS.md (`PATH` with `$HOME/.cargo/bin`, `CC_x86_64_pc_windows_msvc`/
`CXX_x86_64_pc_windows_msvc` = `$PWD/scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc=
llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=2 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, run in `worktrees/s33-async-close` (its own `target/`,
cold; logs in `/home/manse/.hermes/cache/scratch/s33ac/`):

| command | rc | result |
|---|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 errors / 0 warnings; `Finished` 20.87s after the fix, re-check 0.12s |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | 0 errors / 0 warnings; `Finished` 26.19s |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 errors / 0 warnings; `Finished` 12.76s |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | 0 errors / 0 warnings; `Finished` 13.68s |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | 0 errors / 0 warnings; `Finished` 1.15s |

All five rows above are the final tree (after the verification-round-1 fix commit). The pick
commit's own run of the same five was rc 0 too (0 errors / 0 warnings; cold dep build ~4 min,
then `larp-gpu --tests` 19.94s, diagnostics 48.74s, `-p larp --tests` 1m 14s, diagnostics
26.48s, bare 1.46s). Logs: `f_gpu_tests.log`, `f_gpu_diag.log`, `f_larp_tests.log`,
`f_larp_diag.log`, `f_larp_bare.log` (final), `fix_gpu.log` (the 20.87s compile), and the
pick-round logs beside them.

Docs / no-game-data:

- `for t in tests/test_docs_*.py; do python3 -I "$t"; done` — all 9 rc 0
  (`cli_flags`, `design_rows`, `links`, `list_items`, `pr_template`, `repeated_lines`,
  `repo_paths`, `table_ids`, `table_rows`).
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

No Wine / no host test binary was run: `larp-gpu` compiles only for
`x86_64-pc-windows-msvc`.

## 5. Platform tests / work owed to the orchestrator

- **Wine `larp-gpu` gate** (`--test-threads=1`, `DISPLAY`): `host::closing::tests::*` (7
  runnable: the concurrent one spawns 8 submitters + 1 worker for 10,000 closes; the
  `#[cfg(debug_assertions)]` `#[should_panic]` one; `open_side_joins_outstanding_close` is
  now a mock test, not ignored — it forces the closer on for the process and zeroes its
  stats at the end), `pipeline::manifest::tests::
  async_close_switch_preserves_the_warm_manifest`, and the existing host list tests that
  now walk `close_state`: `host::pix_tests` / mock-list `close` tests and `list.rs`'s
  `close(this)` mock-list tests (the mock HostList is `Open` for them and closes inline,
  non-title).
- **A/B arm (owed)**: launcher defaults with `LARP_ASYNC_CLOSE=1` vs unset (both with
  `LARP_SUBMIT_AHEAD=1`, and one arm with `LARP_SUBMIT_AHEAD=0`), same conditions. Read:
  the start line `perf: async command-list close worker (LARP_ASYNC_CLOSE) on=true`, the
  per-second `closes a frame: async N, stolen N, waited N, join N us`, `cardcalls`'
  `list.Close` (count/microseconds unchanged, slow call naming `larp-close`), the
  submit-ahead worker's ms/frame and `unsent` at the dip; falsifier: no fall in the worker's
  time or `unsent`, or any new missing texture / DRED / close failure.

## 6. Blockers / open questions

- No blocker; the pick is complete as a port, and the verification round-1 findings are
  fixed in `a2896398` (`Drop` join, the `open_side` test really exercising `open_side`'s
  join, the `assert_recording` wording, the join/reset order and the guard, the failure
  text, the doc and record counts). `cargo check` both arms + bare, the manifest guard test
  and the adapted unit tests compile clean.
- **Residual race with no layer check (open question).** With `LARP_ASYNC_CLOSE=1` the
  native `Close` can still be in flight when the title's `Close` returns; a title that
  records into that list before its next `ExecuteCommandLists`/`Reset` is a data race with
  the closer thread's native `Close` (base had no such window: the close completed before
  `Close` returned). This tree has no seam on the recording path that reads `close_state`
  (its `record_*` entries, `note*` and `pix_*` write `self.list` directly), so nothing —
  debug builds included — flags it. Upstream has the same window after `Close` returns
  until the submitter's join; its `recording_list()`/`mark_recording()` assert covers only
  the few record paths that go through them. A `debug_assert!(matches!(*list.close_state(),
  Open))` on the main recording dispatchers (`crate::list::with_state` and the `host_list`
  callers) would catch most of it in a debug build, but that has not been tried in the Wine
  gate and was left out rather than risk a debug panic from a host list that is legitimately
  read while closed; a title that follows D3D12 (no recording on a closed list) never hits
  it. Worth adding if an arm ever shows a close-order fault.
- **Where the gain lands (honest note).** The brief places the 1.5-1.9 ms/frame
  `list.Close` "in the submit-ahead worker". In this tree the ~208 title list `Close` calls
  a frame run on the **title** thread (`list.rs:1025` → `close_async`), not on the worker
  (the worker never calls `HostList::close`; its own closes — `send_ahead`, `sync_list`,
  `small_send` — are the 0.1 ms class in `small_send / copies`), and the dig's stage report
  puts the `cardcalls` rows outside `preparing` and the worker's running time
  (`s33-dig-stages-report.md` §(d)). What this port moves off the closing thread is the
  native `Close` (the title's 1.5-1.9 ms/frame); the ticket is joined on the
  `larp-submit-ahead` worker just before `ExecuteCommandLists` (or on the title thread in
  `Host::submit` without submit-ahead). The A/B above must show whether that shrinks the
  exposed gap (title's remaining work overlapping the close) or is a net zero there — the
  switch is off by default and the line's `stolen`/`waited`/`join` figures say which.
- `HostList::close()`/`close_async()` are now no-ops on a list whose state is not `Open`
  (previously the native `Close` would be issued again; a valid title never does that).
  `close_async` asserts `Open` in debug builds, so the Wine gate's debug build would catch a
  title closing a closed list as a debug assertion rather than an inline `Close` failure.
- `closing::native` keeps `cardcalls::close`, so the `cardcalls` row still reports
  `list.Close` after the switch (its slow call names `larp-close`); an arm that reads only
  the row's total will not see the move — read the worker/`unsent` rows and the `closes a
  frame` line.
- If upstream's parked-list base (`LARP_DEFER_CLOSE`/`PENDING_CLOSES`) is ported later,
  `close_async`/`finish_pending_close` map onto `close_parked_async`/`finish_pending_close`
  directly (the `closing` module is unchanged); the enqueue point would then be the
  submitter, not `list.rs::close`.
