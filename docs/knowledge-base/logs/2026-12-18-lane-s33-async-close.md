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
| this record's commit | `docs(knowledge-base): lane record for s33-async-close` | — |

Delta over base (code, excluding this record): 4 files, +511 / -5 (`host.rs` +479/-4,
`list.rs` +4/-1, `manifest.rs` +29/-2, `docs/environment-variables.md` +1).

## 2. Upstream accounting

Upstream clone `/home/manse/A.Projects/GTA6-Emulation/vodka`, `git show f226c2b` read in
full. `f226c2b` bundles six unrelated changes (6 files, +1507/-206):

| part | files | taken? |
|---|---|---|
| **`LARP_ASYNC_CLOSE`** — closer worker (`mod closing`, `close_state`, `close_parked_async`/join, line) | `host.rs` | **taken**, adapted (hand port; see below) |
| `LARP_CBV_SCRATCH_REUSE` (`CachedCbv`/`CbvFill`, `prepare_cbv_cache`/`cached_cbv`/`cbv_fill_range`) | `draw.rs`, `manifest.rs` | no — not this lane's pick |
| burst promotion (`pending.len() >= 16` block of `promote_pending`) | `list/thin.rs` | no |
| fixed-size `Front::put<const N>` command encoding | `list/thin.rs` | no |
| idle bind/indirect trims (`Spare::trim`, `CardConstPool::trim`, `trim_idle_bind_spares`, `IdlePool`/`IDLE_INDIRECT_BYTES`) | `host.rs`, `list.rs` | no |
| `DIRTY_WROTE`/`for_each_wrote`, `FillDisposition`/`defer_fill` return, `card_flights`, `replay_plans`, `CopyRuns`, `Batch::take_pending`/`take_indexed`, runtime GPU driver logging | `host.rs`, `copyback/buffers.rs` | no |

The upstream `manifest.rs` hunk only adds `LARP_CBV_SCRATCH_REUSE`; `LARP_ASYNC_CLOSE` was
already in upstream's `RUNTIME_ONLY`/test list before `f226c2b` (an earlier upstream commit,
not in this tree), so the manifest rows here are written fresh for this switch.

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
  counted and timed in `cardcalls`, now on the `larp-close` thread); `closer()` (`OnceLock`,
  `std::env::var("LARP_ASYNC_CLOSE").is_ok_and(|v| v.trim() == "1")`, start line
  `perf: async command-list close worker (LARP_ASYNC_CLOSE)` with `on`, thread `larp-close`;
  a failed spawn yields the cached `None` → inline close); `STATS`/`enqueue`/`join` (counts
  the join, the steal and the wait, `join` ns; a negative `hr` calls `fail` with the
  close-failure text and the `HRESULT` in hex — upstream's `last_notes(&[owner])` clause
  dropped, no such helper here)/`line(frames)` (`closes a frame: async N, stolen N, waited
  N, join N us`, only when a close joined).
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
  `LARP_ASYNC_CLOSE=1` `closing::enqueue(&self.list)` and `state = Closing(ticket)`;
  otherwise (switch off, queue full, no worker) `close_inline` and `Closed`.
- **`HostList::finish_pending_close()`** — `close_state().finish(closing::join,
  || self.closed_side(LEASE_LIST))`: joins the ticket, then tells the lease the recording
  closed and sets `Closed`; repeated calls do nothing. Called from **`open_side`**
  (`side == LEASE_LIST`, before `leases` is locked), **`release`** (before `clear`),
  **`Host::submit`** (top of the per-run loop, before `run_deferred` and before
  `lists.push(list.list.cast().ok())` — the "ticket join before ECL", on the
  `larp-submit-ahead` worker for detached lists) and **`Host::execute_own`** (before the
  list is pushed).
- **`open_side`** sets `close_state = Open` after the allocator open succeeds.
- **`closing::line(frames)`** called beside `late_line(frames)` in the frame metre.

Not taken from upstream's async-close part, with reasons:
- `State::Parked`, `PENDING_CLOSES` increment/decrement, `pending_close()`,
  `close_parked_async()` — no parked-list base in this tree; the 209-229 title closes a
  frame are the measured hot set and go through `list.rs::close` → `close_async`.
- `recording_list()`/`mark_recording()` and their debug assert at `mark_recording`/
  `record_prelude`: this tree reads `HostList.list` directly in many modules (no single
  seam); `State::assert_recording` is kept and asserted in `close_async` (debug) instead, so
  the "recording after enqueue" invariant still trips in a debug build.
- the post-ECL "steal from the back while the closer drains the front" loop
  (`for list in runs.iter().rev() { list.finish_pending_close(); }`): not needed here — the
  join sits at the top of the submit loop before any list is cast for ECL.
- `#[cfg(windows)] #[ignore]` `open_side_joins_outstanding_close` is adapted (below).

### Upstream tests brought (all in `host::closing::tests`)

`pipelined_close_done_steal_and_wait`, `close_ticket_panic_marks_done_and_thread_survives`,
`close_failure_reported_by_joiner`, `close_join_runs_bookkeeping_once` (adapted to
`State::{Closing, Open, Closed}` — the `Parked` case replaced by `Open`/`Closed` no-ops),
`recording_after_enqueue_asserts` (`#[cfg(debug_assertions)]`, `#[should_panic]` on
`State::Closing(..).assert_recording()`), `bounded_queue_and_concurrent_steals_run_each_
close_once` (10,000 closes, 8 submitters + worker, each once), and
`open_side_joins_outstanding_close` (`#[cfg(windows)] #[ignore = "requires an isolated D3D12
device"]`, adapted to `close_async()` → `finish_pending_close()` → `open_side(LEASE_LIST,
Opened::Title, …)` → asserts `Open`).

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
  an allocator reset while the list holds it, and `Lease::drop` still clears `recording`.
  `open_side` joins before locking `leases` (so the join's `closed_side` cannot recurse on
  the lock `open_side` is about to take); `open_side` drops `leases` before locking
  `close_state`. Lock order everywhere: `close_state` → `leases`, never the reverse.
- **T30-35 `mips/send` rows**: untouched (`texture_send`/`mips`/`send` code not changed).
  The join sits under the per-run loop's `steps` `submitzones` row, so a real wait would
  show there and in `closes a frame … waited … join`.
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
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 errors / 0 warnings; `Finished` 19.94s after the cold dep build (~4 min) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | 0 errors / 0 warnings; `Finished` 48.74s |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 errors / 0 warnings; `Finished` 1m 14s (re-check 7.55s) |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | 0 | 0 errors / 0 warnings; `Finished` 26.48s (re-check 6.99s) |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | 0 | 0 errors / 0 warnings; `Finished` 1.46s (re-check 0.66s) |

`larp-gpu --tests` both arms were re-run after the last test edit (8.74s / 10.26s, rc 0);
the `-p larp` rows above are the final tree.

Docs / no-game-data:

- `for t in tests/test_docs_*.py; do python3 -I "$t"; done` — all 9 rc 0
  (`cli_flags`, `design_rows`, `links`, `list_items`, `pr_template`, `repeated_lines`,
  `repo_paths`, `table_ids`, `table_rows`).
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

No Wine / no host test binary was run: `larp-gpu` compiles only for
`x86_64-pc-windows-msvc`.

## 5. Platform tests / work owed to the orchestrator

- **Wine `larp-gpu` gate** (`--test-threads=1`, `DISPLAY`): `host::closing::tests::*` (6
  runnable: the concurrent one spawns 8 submitters + 1 worker for 10,000 closes; one
  `#[ignore]` device test `open_side_joins_outstanding_close`), `pipeline::manifest::tests::
  async_close_switch_preserves_the_warm_manifest`, and the existing host list tests that
  now walk `close_state`: `host::pix_tests` / mock-list `close` tests and `list.rs`'s
  `close(this)` mock-list tests (the mock HostList is `Open` for them).
- **A/B arm (owed)**: launcher defaults with `LARP_ASYNC_CLOSE=1` vs unset (both with
  `LARP_SUBMIT_AHEAD=1`, and one arm with `LARP_SUBMIT_AHEAD=0`), same conditions. Read:
  the start line `perf: async command-list close worker (LARP_ASYNC_CLOSE) on=true`, the
  per-second `closes a frame: async N, stolen N, waited N, join N us`, `cardcalls`'
  `list.Close` (count/microseconds unchanged, slow call naming `larp-close`), the
  submit-ahead worker's ms/frame and `unsent` at the dip; falsifier: no fall in the worker's
  time or `unsent`, or any new missing texture / DRED / close failure.

## 6. Blockers / open questions

- No blocker; the pick is complete as a port. `cargo check` both arms + bare, the manifest
  guard test and the adapted unit tests compile clean.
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
