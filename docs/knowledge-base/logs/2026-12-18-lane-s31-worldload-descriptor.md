# Lane s31-worldload-descriptor — world-load commit guard and staged-descriptor releases

Branch `lane/s31-worldload-descriptor`, worktree `worktrees/s31-worldload-descriptor`, cut from master
`7548613b`. Brief: fleet s31, picks in the order of the brief (upstream source: larp clone
`refs/remotes/mirror/main` at `68c00690`).

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work register, the tracker and `performance.jsonl` are untouched; nothing was merged, pushed or
rewritten. No game data or title/publisher name is in any file or commit. No cargo ran while a
`leotux*` unit was active (checked before the gates: none active). Only `cargo check` ran; the Wine
tests are owed to the orchestrator (section 4).

## 1. Commits

| SHA | Subject |
|---|---|
| `2a09c225` | `cherry-pick(pipeline): stop the commit guard stalling the world's load (upstream 8f9c7e96, #6845)` |
| `148320fb` | `cherry-pick(gpu): retire staged views on resource release outside table locks (upstream 3384f9f0, #6491)` |
| `bf197efb` | `cherry-pick(gpu): clear retired staged descriptors before returning slots to the heap (upstream 3fe1d518, #5145)` |
| `c434a381` | `cherry-pick(gpu/slotfree): hold freed buffer-view host slots until return to title pool (upstream 7ad8040b, #6652)` |
| `52c72d61` | `cherry-pick(pipeline): startup overlap line for drawn pipelines and the commit guard (upstream c27ca4d1, #6455)` |
| `04c03e89` | `cherry-pick(gpu/pipeline): keep the world's load pipelines by default, as many as commit headroom allows (upstream 41ad4993, #6458)` |
| `0ae8ca3d` | `fix(gpu): adapt the held-buffer-slot test's stride read to our strides table (upstream 7ad8040b, #6652)` |
| (this record) | `docs(knowledge-base): lane s31-worldload-descriptor record` |

Order note: `c27ca4d1` was applied before `41ad4993` because upstream `41ad4993` sits on top of
`c27ca4d1`'s `drawn_set()`/`listed_drawn` refactor in `pipeline/make.rs`; its startup-overlap half is
the prerequisite state the `41ad4993` hunks' context expects.

## 2. Picks: hunks and tests, taken and not

### Pick 1 — `8f9c7e96` (#6845), taken (hand port)

- (a) `crates/larp-gpu/src/pipeline/make.rs` `SystemCommit::sample`: `K32GetPerformanceInfo` replaced
  by `GlobalMemoryStatusEx` (`used = ullTotalPageFile - ullAvailPageFile`, `limit = ullTotalPageFile`),
  with the upstream doc text. Upstream's host.rs hunk edits `host::system_commit()`, a helper our base
  predates (no `system_commit`/`CommitLimit` anywhere in `host.rs` here); our tree's only
  `SystemCommit` is this one in `pipeline/make.rs`, so the same change lands there.
- (b) `world_load_admits` calls `world_load_reads_commit(marked, cap)`: at this commit `cap` is
  `WORLD_LOAD_MAX` (256, `u64`); pick 5 then changes it to `cap: usize` and `under_world_load_cap`,
  which is the upstream end shape.
- Tests: upstream `a_full_world_load_stops_reading_the_commit` taken verbatim (its literals infer to
  `usize` after pick 5).
- Hunks 2/2 of make.rs (0/1 host.rs, N/A); tests 1/1.

### Pick 2 — `3384f9f0` (#6491), taken clean 9/9

- `crates/larp-gpu/src/descriptor.rs` (2 hunks): `forget` collects `(entry, generation)` pairs under
  `VIEWS`/`ENDED`, drops both locks, then `stage::retire_released`.
- `crates/larp-gpu/src/descriptor/stage.rs` (4 hunks): `clear_released_key`, `forgot` returning
  `bool`, `forgot_in`, `retire_released`, test helper `put_entry` write order (held, view, key).
- `crates/larp-gpu/src/resource.rs` (3 hunks): `descriptor::forget` moved before releasing
  `host.made` in `Resource::drop`, old call site removed.
- Tests 3/3 taken verbatim: `forget_retires_a_changed_view_outside_views_lock_after_last_live_list`
  (isolated subprocess with `TEST_LARP_FORGET_CHANGED_VIEW`), `forgot_retires_the_kept_view_at_once_instead_of_waiting_for_sweep`,
  `forgot_preserves_reused_entry_of_newer_generation`.

### Pick 3 — `3fe1d518` (#5145), taken clean 6/6

- `crates/larp-gpu/src/descriptor/host.rs` (`null_for` split into `write_null` + `null_for_retired`),
  `crates/larp-gpu/src/descriptor/stage.rs` (`Ended::drop` clears descriptors/shifts before freeing;
  new `Drop for Kept`; ignored diagnostics test), `crates/larp-gpu/src/shows.rs` (test-only
  `shown_object` export).
- Tests 1/1 taken: `retired_slots_clear_the_descriptor_after_the_last_list`, `#[ignore]`d (requires a
  D3D12 device and its own process).

### Pick 4 — `7ad8040b` (#6652), taken with 4 hand-ported hunks

- `crates/larp-gpu/src/descriptor.rs` 3/3 hunks clean: `view_slot_freeing` calls
  `host.buffer_slot_freeing` while `slotfree::active()`; `view_slot_returning` calls
  `host.buffer_slot_returning` before mirroring.
- `crates/larp-gpu/src/descriptor/host.rs`: 4 hunks clean (`buffer_held` field/init, `is_buffer_bit`,
  `buffer_slot_held`/`set_buffer_held`/`buffer_slot_freeing`/`buffer_slot_returning`, `note_buffer`
  `Release` ordering). Hand-ported: (i) `make_from` early return when `view.is_none()` and the slot
  is held — upstream's `!placed_pass` term is omitted because this base has no `Again::Placed` pass
  (our `again` is a `bool`); (ii) test
  `a_held_freed_buffer_slot_keeps_its_view_until_it_returns` with upstream's `Again::No`/`Again::Yes`
  as our `false`/`true`; (iii) `git show 0ae8ca3d` adapts the test's stride read: our
  `HostHeap::strides` third field is the mapped address as `usize`, not upstream's wrapper with a
  `card` field, so it is cast directly as `note_buffer` does.
- `crates/larp-gpu/src/draw.rs`: 1 hunk clean (skip held slots in the buffer-view pass); 1 hand-ported
  (the post-`mirror` check that leaves a slot freed-and-held since the look alone).
- `crates/larp-gpu/src/slotfree.rs` 4/4 hunks clean (`active()`, docs, line text).
- Tests 1/1 taken (adapted as above).

### Pick 6 — `c27ca4d1` (#6455), startup-overlap half only (3 hunks; rest blocked)

- Taken: `drawn_set()` (first read samples the commit guard and logs `paused_by_commit_guard`);
  `keep_drawn_pipeline` shortened to the upstream form; `listed()` counts `listed_drawn` and logs
  `drawn` / `listed` / `not_listed` / `paused_by_commit_guard` once the listed creations are queued
  (3 make.rs hunks, 2 of them applied clean, the `drawn_set` refactor adapted to our existing
  `drawn_keys`/`note_drawn_retention` split, which it replaces).
- Not taken: the in-play split of pipeline waits (`SinceReport`/`InPlaySplit`/`since_report` in
  make.rs, `pipelines_line` in host.rs, and test
  `since_report_gives_the_in_play_split_of_its_stretch_only`). This base predates the 5 s
  `SinceReport` stats line entirely — no `SinceReport`, no `pipelines_line`, no "pipelines since the
  last line" text anywhere in the tree — so those 5 make.rs hunks + 2 host.rs hunks have no anchor.
  The brief asked only for the startup overlap line from this commit.

### Pick 5 — `41ad4993` (#6458), taken 7/7 hunks and 4/4 tests (adapted)

- `LARP_KEEP_WORLD_LOAD` on unless an off word. Upstream reads it through
  `larp_core::switch::asked` (tri-state); `crates/larp-core/src/switch.rs` here has `on`/`word` only,
  and `larp-core` is outside this lane's files, so `parse_keep_world_load(value: Option<&str>)`
  in make.rs keeps the tree's value-based shape and treats unset/blanked as on and `0`/`off`/
  `false`/`no` as off, matching upstream's `asked` + `unwrap_or(true)`.
- Caps: `WORLD_LOAD_FLOOR` 256, `WORLD_LOAD_TIERS` `[(16 GiB, 1024), (8 GiB, 512)]`,
  `world_load_cap(headroom)`, `WORLD_LOAD_CAP` (floor until the hold ends), `take_world_load_place`
  (atomic `fetch_update`, the count never passes the cap), `under_world_load_cap`; `world_load_admits`
  and `world_load_reads_commit`/`world_load_may_mark` take `cap: usize` — now the same shape as
  upstream `68c00690` for these functions.
- `note_hold_ended`: adapts upstream's `if keep_world_load() { … }` to our delta's row 3
  (`warmed_at_load`, a load window marks warmed-and-released creations with the switch off): the clock
  `HOLD_ENDED_MS` is stored in every run as before, and `WORLD_LOAD_CAP` is set only when
  `keep_world_load()` is on (so with the switch off the warmed arm stays at the 256 floor).
- `created`/`queue`/`load_marks`/`marks_at_creation` comments and `docs/environment-variables.md`'s
  `LARP_KEEP_WORLD_LOAD` row updated ("on by default", tier wording). `LARP_KEEP_WORLD_LOAD` was
  already in the runtime-only lists of `crates/larp-gpu/src/pipeline/manifest.rs` (`RUNTIME_ONLY`,
  and the env-omission test list), so no switch-list change is owed.
- Tests: `the_world_load_marks_at_most_its_cap_and_none_when_commit_is_low` (rewritten for three
  caps), `world_load_places_taken_at_once_never_pass_the_cap` (8 threads), `world_load_cap_scales_with_commit_headroom`,
  `keep_world_load_is_on_unless_zero` (adapted to the value parser above). Upstream's hunks for these
  4 tests applied clean or with the parser adaptation.

### Pick 7 — `25f5fdf8` (#6886), NOT taken (blocker)

Applying the upstream patch allowing rejects applies 6/16 hunks and rejects 10 (make.rs `world_admits`
block, `queue` signature/body, `created`, `Pending::make` tail, panic/left-out publish sites, the new
`world_admission` test module, the removed `take_world_load_place` test). The design does not fit this
base without a design decision:

- It builds on upstream refactors absent here: `Pending::publish`, `retain_built_graphics` +
  `GUARDED_BUILDS`, `Pending::make_with`/`catch_make` test seams, the `is_bad_key`/`SKIPPED_BAD`
  memo and its `lost()` publish, and `Always/Again`-era shapes. Our `Pending::make` instead carries
  this tree's `warm_or_make`/manifest decision, `WARMED_AT_LOAD`/`made_at_load` accounting and the
  `kept`-counter guard sampling; its tail would have to be re-derived.
- It replaces `world_load_admits` with `mark_for_world_load`, called from `queue(p, world_load)`
  *after* the empty/shader-skip check, and moves marking out of `created` — which deletes this
  tree's `mark_at_creation`/`marks_at_creation` seam and the tests that pin it
  (`the_mark_is_stored_on_the_creation_it_was_taken_for`, the `marks_at_creation` cases) and changes
  when `SKIPPED_WARMED` is counted.
- Its `world_admission` tests need `make_with`/`catch_make` and a subprocess isolation harness with
  `LARP_TEST_WORLD_ADMISSION`.

Next step if the owner wants it: add the missing seams on a lane after merging, then port
`mark_for_world_load` + `Queue::return_world_place` + `publish` + the `queue(p, world_load)` call
sites, rewriting our admit tests around the new contract.

### Pick 8 — `ebd92b72` (#1642), escalation half NOT taken (premise absent)

The escalation half replaces `dropped_once: AtomicBool` with `dropped_frame: AtomicU64` and adds
`BudgetedWait::SkipInFlight` so a same-frame repeat does not escalate to the full wait. This tree
has no `dropped_once`, no `budgeted_wait`, no `BudgetedWait`/`DefaultPath`: its wait policy was
rewritten as `ask_of`/`wait_of`/`Ask`/`Made`, where every non-lasting ask under a budget gets
`Ask::Budget(d)` and nothing remembers an earlier drop (the comment at `ready` records that the
dropped-once elevation was deliberately lifted after a dropped draw cost a 690 ms compile as a
1,637 ms frame stop). There is no escalation path to remove, and reintroducing dropped-frame state
would reverse that decision. The lock-free peek half (`peek_host_pipeline`, `Prepare::MaskedOut`,
`crates/larp-gpu/src/pipeline.rs`, `crates/larp-gpu/src/draw.rs`, `crates/larp-gpu/src/hudless.rs`,
`crates/larp-gpu/src/list.rs`) was not attempted: `list.rs` belongs to the s31-twins-barriers lane.

## 3. Gates (cargo check only; no test binary was run)

Environment per `AGENTS.md` (`PATH` with `$HOME/.cargo/bin` first, the clang-cl-xwin `CC_`/`CXX_`,
`AR_`, `lld-link`, xwin `LIB`, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`,
`CARGO_TARGET_DIR` unset, own target dir). Logs are per-arm in a scratch dir outside the repo.

| arm | command | result |
|---|---|---|
| 1 | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | Finished in 3m 10s, EXIT=0, 0 `^error`, 0 `^warning` |
| 2 | same with `--features diagnostics` | Finished in 33.07s, EXIT=0, 0 errors, 0 warnings |
| 3 | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | Finished in 1m 02s, EXIT=0, 0 errors, 0 warnings |
| 4 | same with `--features diagnostics` | Finished in 37.60s, EXIT=0, 0 errors, 0 warnings |
| 5 | `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare lib) | Finished in 2.36s, EXIT=0, 0 errors, 0 warnings |

Arms 3-4 are added because `larp-gpu` is a dependency of `larp` and its `#[cfg(test)]` modules
(where every new test in this lane lives) are only compiled by its own `--tests` arm.

Docs/no-game-data checks in the worktree, all exit 0: `tests/test_docs_cli_flags.py`,
`tests/test_docs_design_rows.py`, `tests/test_docs_links.py`, `tests/test_docs_list_items.py`,
`tests/test_docs_pr_template.py`, `tests/test_docs_repeated_lines.py`,
`tests/test_docs_repo_paths.py`, `tests/test_docs_table_ids.py`, `tests/test_docs_table_rows.py`,
`tests/test_check_no_game_data.py`, and `python3 -I scripts/check_no_game_data.py`.

These are compile checks only: no test was executed. Earlier compile-status warnings: none appeared
or disappeared in any arm.

## 4. Owed to the orchestrator (Wine)

- `larp-gpu --lib` test binary under the vkd3d-proton prefix, measuring the count as master plus this
  lane's tests: +4 make (commit guard + the three world-load cap/switch tests), +2
  descriptor::stage (release), +1 descriptor::host (held buffer slot) = +7 runnable, plus 1
  `#[ignore]`d diagnostics test in `descriptor::stage` and the 3
  existing ignored sets; `descriptor::stage::forget_retires_a_changed_view_outside_views_lock_after_last_live_list`
  spawns a child of the test exe (upstream's isolation), so it needs a Wine `WINEPREFIX` where the
  exe can be re-run by itself.
- `larp-hle` unchanged by this lane (should read master's count).
- A link/release build (a `cargo check` never links) and an A/B run with `LARP_KEEP_WORLD_LOAD`
  default on vs `0` to read the world-load lines (`world_load_marked`/`world_load_cap`, the startup
  overlap line's `drawn`/`listed`/`not_listed`/`paused_by_commit_guard`). The commit-guard
  stall (pick 1) and the staged-slot release/clear (picks 2-4) have no device-free behavioural test.

## 5. Open questions

- `WORLD_LOAD_CAP` is set only when `LARP_KEEP_WORLD_LOAD` is on; with the switch off this tree's
  warmed-at-load arm stays at the 256 floor rather than scaling with headroom. Upstream has no
  warmed arm, so either choice is an extrapolation; the conservative one was kept.
- `41ad4993`'s `larp_core::switch::asked` does not exist in this tree's `larp-core`; the local
  parser matches its tri-state reading (unset/blanked → on, off words → off) but will warn about
  neither unknown words nor a non-UTF-8 value the way the owner's future helper may.
- `c27ca4d1`'s in-play split (and the 5 s pipeline-wait line it annotates) is still absent; if a
  later lane adds `SinceReport`, those hunks remain to be taken.
- `draw.rs`, `resource.rs`, `slotfree.rs` and `shows.rs` edits come from the upstream commits of
  picks 2-4 and overlap paths the s31-twins-barriers and s31-rt lanes also touch; textual merges
  there may need both sides kept.
