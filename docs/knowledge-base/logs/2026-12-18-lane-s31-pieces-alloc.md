# Lane s31-pieces-alloc — pieces PENDING split, allocator retirement, landable guard, #1404, #1071, texheap retry (fleet s31)

Branch `lane/s31-pieces-alloc`, worktree `worktrees/s31-pieces-alloc`, cut at master `7548613b`.
Brief: `../run-dirs/fleet/s31/s31-pieces-alloc-brief.md`. Files: `crates/larp-gpu/src/pieces.rs`,
`crates/larp-gpu/src/allocators.rs`, `crates/larp-gpu/src/texheap.rs`, `crates/larp-gpu/src/host.rs`
(landable only), `shaders/replace/3592426e3e9142d8.compute.hlsl`, plus the required one-line manifest
entries for `LARP_ALLOCATOR_RESETS` in `crates/larp-gpu/src/pipeline/manifest.rs` (shared file — see §6).

Nothing was launched: no game run, no Wine, no Windows test binary; no `cargo build`; no test binary
executed. Only `cargo check` (both arms, `-p larp` and `-p larp-gpu --tests` so the new `#[cfg(test)]`
code is type-checked), the docs tests, and `check_no_game_data.py`. `TODO.md`, the work register, the
tracker and `performance.jsonl` untouched; nothing merged or pushed; no game data; `crates/larp-shader`
and `shader_cache.rs` untouched.

## 1. Commits

| sha | subject | files and counts |
|---|---|---|
| `50f06360` | `cherry-pick(pieces): split pending uploads into a PENDING lock and reuse take vectors (upstream f5377c8, d0ac26f, #3009)` | 2 files: `crates/larp-gpu/src/pieces.rs` (+386/−93), `crates/larp-gpu/src/host.rs` (+38/−23); **424 insertions(+), 116 deletions(-)** |
| `b7f318b1` | `cherry-pick(allocators): retire idle command allocators under Wine after 600 resets (upstream 19c68e6, #2375)` | `crates/larp-gpu/src/allocators.rs`, `crates/larp-gpu/src/pipeline/manifest.rs`; **107 insertions(+), 9 deletions(-)** |
| `6fee368f` | `cherry-pick(host): landable returns Option and fails device-removed on the u64::MAX fence sentinel (upstream d0ac26f)` | `crates/larp-gpu/src/host.rs`; **21 insertions(+), 3 deletions(-)** |
| `a6e99156` | `cherry-pick(pieces): keep makings-in-progress bytes across a drain and wake waiters on give-back (larp-amd #1404 / LarpCity PR 6855)` | `crates/larp-gpu/src/pieces.rs`; **72 insertions(+)** (tests + reconciliation note) |
| `c39ad916` | `cherry-pick(shaders): bound the site-7 RayQuery Proceed() loop at 4096 passes (larp-amd #1071)` | `shaders/replace/3592426e3e9142d8.compute.hlsl`; **5 insertions(+), 3 deletions(-)** |
| `71e7aa0c` | `fix(texheap): retry a failed host allocator make instead of caching it (upstream 47207067, #4950)` | `crates/larp-gpu/src/texheap.rs`; **493 insertions(+), 32 deletions(-)** |

## 2. Upstream accounting

### Pick 1 — vodka `f5377c8` + `d0ac26f`, pieces.rs (#3009)

Read in full: `git -C vodka show f5377c8 -- crates/larp-gpu/src/pieces.rs` (7 hunks),
`git -C vodka show d0ac26f -- crates/larp-gpu/src/pieces.rs` (16 hunks, 6 tests).
`f5377c8`'s pieces.rs hunks (State `preparing/queued` + `PreparingGuard` + `reserve` + `take`
lock-free fast path removed) were an intermediate state that `d0ac26f` replaced with the PENDING
mutex; the final port is `d0ac26f`'s shape, so **`f5377c8`: all 7 hunks' intent taken via `d0ac26f`,
intermediate state not kept; its 3 upload tests were evolved into `d0ac26f`'s 6 and those are taken**.

`d0ac26f` pieces.rs hunks — **16/16 taken, 6/6 tests taken**:

1. module doc (`take_into`, PENDING lock, queued copy pins sparse mapping) — taken.
2. `Piece.id` doc — taken.
3. `Piece.span: Option<Arc<Span>>` — taken.
4. `Rest::Units(..., Option<Arc<Span>>)` — taken; `SettledDrop::Span(Arc<Span>)` adapted (local
   `settle()` returns `SettledDrop` to reap after the lock, vodka has no such delta).
5. `State` loses `copies`/`bytes` — taken.
6. `static PENDING: Mutex<PendingUploads>` + DRAINED doc — taken.
7. `State::current(address, id)` — taken.
8. `upload()` doc — taken.
9. `make()` live-overlap `meeting()` scan + `OVER_LIVE/OVER_BYTES` diagnostics-gated — taken.
10. `make()` `span.map(Arc::new)` — taken.
11. `go_up` rewritten (validate under STATE, publish via guard, pin span) — taken, keeping the local
    `CopyUp.dest` computation (`crate::copywait::Dest` from `SHADOWS`, using `piece.slot`/`piece.offset`).
12. `PendingUploads<R = ID3D12Resource, S = Span>` + `PreparingGuard` + `reserve` + `try_settle` +
    `take_into` + `drain_into` — taken; `try_settle` returns `Vec<SettledDrop>` and `take_into` calls
    `host::reap_now(0, settled_drop)` (local delta); `unsafe impl Send for PendingUploads` added with a
    SAFETY comment.
13. `mod upload_tests` — 6/6 taken, adapted: `CopyUp` keeps a `dest` field (`dest: None` in `copy()`).
14. `tests::insert` made `pub(super)`, added as `mod tests` (this tree had no pieces tests module).
15. `at::OVER_LIVE` / `at::OVER_BYTES` cfg diagnostics — taken.
16. `report()` reads waiting bytes from `PENDING.lock().outstanding()` — taken.

LeoTux deltas deliberately dropped/adapted: `HAS_COPIES` and `NEXT_REST` lock-free mirrors removed
(`try_settle`'s `try_lock` replaces them; a global `NEXT_REST` fast path would have skipped the
settle a test or a drain depends on); `take()` replaced by `take_into`; host.rs `pieces_send` now
retires per copy in both arms (the `retire(Vec)` batch branch is gone — upstream shape) and retires
the pinned `holds` as one `Vec<Arc<Span>>`; `small_and_heap_send` carries `piece_pins` in its
`retire_release` tuple.

### Pick 2 — vodka `19c68e6`, allocators.rs (#2375)

**Hunks taken: 8/8 (allocators.rs), 2/2 tests; the manifest edit is the two required entries.**

- module doc paragraph on Wine/RADV retirement + `LARP_ALLOCATOR_RESETS` — taken.
- imports (`AtomicU32`, `OnceLock`) — taken.
- `Pooled.resets: AtomicU32` — taken, constructor updated in `take()`.
- `RETIRE_AFTER_WINE = 600`, `retirement_limit`, `retire_after` (OnceLock, info line),
  `RETIRED_AT`, `claim_retirement`, `retires` — taken verbatim (Relaxed orderings).
- `free()`: retirement check before the reset and Home push — adapted to this tree's Home-based
  `free()` (vodka's `free()` pushes to a global `FREE` vector): `home.upgrade()` first (a dead
  thread's Home already drops the allocator), then `retires(&pooled)` →
  `COUNTS[RETIRED] += 1` and the `Arc` is dropped without `Reset`.
- `COUNTS[RETIRED] = 13` (`COUNTS_LEN = 14`) and the `log()` line prints `{retired} released for
  their age since the start` — taken, worded into this tree's line.
- tests `retirement_defaults_to_wine_and_respects_explicit_limits`,
  `retirement_allows_one_release_per_frame_even_with_late_callers` — taken (plus one
  `assert_eq!(RETIRE_AFTER_WINE, 600)`).

NOT taken from `19c68e6` (other files, outside this lane's picks): `cardmem.rs`, `detile_gpu.rs`,
`host.rs` (`completed_leases`, list take paths), `list.rs`, `list/thin.rs`, `mips.rs`,
`pipeline/make.rs`, `pipeline/manifest.rs` other switch entries, `texevents.rs`,
`larp-hle/src/modules/dstorage*`.

### Pick 3 — vodka `d0ac26f`, host.rs landable part

**Hunks taken: 3/3, 1/1 test.** `landable -> Option<usize>` (None when `completed` contains
`u64::MAX`), `relay_worker` fails with `"device removed while checking relay fences"`,
`indirect_budget_rejects_removed_fences_before_landing` taken (placed just after `landable`, with
`#[cfg(test)]`).
NOT taken from `d0ac26f`: the indirect-budget placement hunks (`CardBudget`, `make_card_budget`,
`budget_with_notes`, `BUDGET_FALLBACKS`, `heaps.rs`, `indirect_budget_tests`) and the pieces
`pieces_send` rewrite (that part landed in pick 1, adapted to this tree's `copy_send`).

### Pick 4 — larp-amd PR #1404 (`larp-amd-1404.diff`, LarpCity PR 6855)

**Production fix: subsumed by pick 1's PENDING split — no separate production hunk needed; 3/3 test
scenarios taken adapted.** Hunk mapping:

- doc hunk ("waits for a submission to take them or a making to give its bytes back") — taken in
  pick 1's module doc and `PendingUploads`/`DRAINED` docs.
- `release_room(state(), len)` on the no-upload and stale-piece returns — equivalent to dropping the
  `PreparingGuard` without `publish()` (`go_up` returns; `Drop` subtracts `preparing` and notifies
  `DRAINED`).
- `take()` subtracting only the taken copies' bytes rather than clearing `s.bytes` — `drain_into`
  now swaps out `queued` and leaves `preparing` untouched; `PreparingGuard::publish` moves bytes from
  `preparing` to `queued` only when the copy is appended.
- tests: the global-state `Alone` serialization is unnecessary with a local
  `Mutex<PendingUploads<u64, ()>>`; the three scenarios are kept as
  `a_making_waiting_for_room_wakes_when_another_gives_its_bytes_back`,
  `giving_bytes_back_signals_the_waiters`, `take_keeps_the_bytes_of_makings_not_yet_queued`.

### Pick 5 — larp-amd PR #1071 (`larp-amd-1071.diff`)

The fork diff is a CRLF whole-file rewrite; only the semantic change exists: site 7's
`if (site7_count == 4294967295u)` → `if (site7_count >= 4096u)` (console bound `0xffffffff` at
0x79a4-0x79ac never reached). Hand edit applied; the header site-7 bullet and the in-place comment
now name the 4096-pass host bound. **1/1 semantic hunk; no tests exist for a replacement HLSL.**

### Pick 6 — larp `47207067`, texheap.rs (#4950)

No cherry-pick possible (this tree's texheap predates `CHOSEN`/`block_for`); the idea ported:

- `MAKE_FAILURE_LOGGED` (first failure of a run at error, retries at debug, reset on a successful
  make) — taken.
- `RETRY_AFTER_MS = 1000`, `MAX_RETRY_AFTER_MS = 60_000`, `retry_delay_ms`, `retry_due` — taken
  verbatim.
- `MakingGuard`, `AllocatorCell` (OnceLock + non-blocking `making: Mutex<bool>` + `last_fail_ms` +
  `failures`), `get_or_make` (cooldown check before and inside the making slot, failure stamped from
  `now().max(1)` after the make), `static ALLOCATOR: AllocatorCell` — taken verbatim.
- `allocator()` → `ALLOCATOR.get_or_make(host::now_ms, || make_allocator(host))`;
  `make_allocator` extracted from the old `get_or_init` closure with this tree's `BLOCK` and create
  call — taken.
- `allocator_ready()` — taken, `#[allow(dead_code)]` because its only upstream caller is
  `texevents.rs` (not taken, see below).
- `bytes()`/`blocks()` read `ALLOCATOR.get()?` (was `.get()?.as_ref()?`) — taken.
- tests: **7/7 taken** — `a_failed_make_rests_before_the_next_try`,
  `a_failed_make_is_retried_after_the_rest_and_a_made_one_is_kept`,
  `a_slow_failed_make_rests_a_full_rest_from_its_failure`,
  `a_failure_at_zero_rests_before_the_next_try`, `concurrent_arrivals_make_and_publish_once`,
  `a_panicking_make_releases_the_making_slot`,
  `a_failing_make_does_not_block_placements_and_backs_off`.

NOT taken from `47207067`: `crates/larp-gpu/src/texevents.rs` (the `Hosted::making` reservation,
`allocator_failure_is_permanent`, `reserve_hosted_make` and 3 tests, 164 lines) — not in this lane's
file list; the `CHOSEN`/`block_for` context hunks (absent in this tree). Open question: the texevents
half is what makes an unavailability miss retry instead of settling `None`; it is a separate file and
should get its own lane/brief.

## 3. Gates

Environment exactly per `AGENTS.md` / the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`,
`llvm-lib`, `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1 nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root, at committed HEAD
`71e7aa0c`:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | `Finished dev`, exit 0; `^error`/`^warning`: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0; `^error`/`^warning`: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare) | exit 0; `^error`/`^warning`: 0 |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (checked the new `#[cfg(test)]` code) | exit 0; 0 errors/warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0; 0 errors/warnings |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 scripts `OK` (test_check_no_game_data 8, docs_cli_flags 4, docs_design_rows 4, docs_links 7, docs_list_items 3, docs_pr_template 2, docs_repeated_lines 2, docs_repo_paths 3, docs_table_ids 2, docs_table_rows 2, test_run_log 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

No warning appeared in any arm (none to appear then disappear). Note `-p larp --tests` does not compile
a dependency's `#[cfg(test)]` modules, so the `-p larp-gpu --tests` arms were added to type-check the
new tests; no test binary was run.

## 4. Owed to the orchestrator (Wine gate / runs)

- **Windows test binary** (`larp-gpu` under the Wine gate): the 9 `pieces::upload_tests`
  (`submission_only_releases_queued_bytes_while_producer_prepares`,
  `cancellation_wakes_blocked_producer_on_oom_stale_piece_and_unwind`,
  `lone_oversize_and_soft_timeout_keep_later_batch_charged`,
  `paused_table_owner_cannot_block_ready_drain_and_late_publication`,
  `empty_drain_reclaims_finished_releases_without_another_make`,
  `released_sparse_mapping_survives_reuse_and_fifo_drain_until_retirement`,
  `a_making_waiting_for_room_wakes_when_another_gives_its_bytes_back`,
  `giving_bytes_back_signals_the_waiters`, `take_keeps_the_bytes_of_makings_not_yet_queued`); the 2
  `allocators::tests::retirement_*`; `host::indirect_budget_rejects_removed_fences_before_landing`;
  the 7 `texheap::tests::*`.
- **Run**: a Wine run should show the `command allocators:` start line naming the 600-reset
  retirement when `LARP_ALLOCATOR_RESETS` is unset (and none with `=0`), the allocators line's
  `N released for their age since the start` rising over a long session, and pieces/allocator
  behaviour otherwise unchanged; a missing allocator make should log once at error and retry with
  backoff (debug thereafter).
- **Shader**: the site-7 HLSL change alters a replacement shader's content; the first launch
  recompiles the affected pipeline(s). An in-world check that site-7 rays still resolve (cap flag
  path: the count stopping at 4096 `Abort()`s the query with the cap flag as a hit, the same
  semantics the console's `0xffffffff` stop had).
- **A/B**: pieces PENDING split and allocator retirement are both steady-state memory/lock changes;
  record `pieces` frame lines' `waits for upload memory` / `MB up waiting` and the allocators line's
  `alive`/`free`/`released`.

## 5. Verification notes (compile-only vs measured)

All claims above are compile-time (cargo check, both arms) or read from upstream source; no runtime
behaviour was measured and no test was executed here. The pieces tests' `alive()` timing assertions
(750 ms / 1 s) are upstream's and are owed to the Wine gate.

## 6. Open questions / coordination

- `crates/larp-gpu/src/pipeline/manifest.rs` is listed in other s31 lanes' files too
  (twins-barriers, shader-opt). This lane touches only: 4 lines in `RUNTIME_ONLY` (after
  `LARP_COPY_SLAB`) and 1 line in the test-only `CODE_READS` (between `LARP_ALIAS_SHARE` and
  `LARP_ALLOW_NO_RT`). Expect a trivial conflict at merge.
- The texevents half of `47207067` is not taken (file outside the lane); without it
  `texheap::allocator_ready` has no caller in this tree (`#[allow(dead_code)]`) and a hosted
  texture's failed make still settles `None` permanently — a follow-up lane on `texevents.rs`.
- `LARP_ALLOCATOR_RESETS` is not documented in `docs/environment-variables.md` (the brief did not
  list that file; `play.sh` does not export it — it is a developer override).
- The allocator retirement counter advances on every `free()` call, not only on a proved reset
  (this tree's `Reset` is "asked for", not proved — see the module doc); consistent with upstream.
