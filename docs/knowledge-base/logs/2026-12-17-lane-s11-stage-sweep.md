# Lane s11-stage-sweep — S11 is already on master; no second port

Branch `lane/s11-stage-sweep`, worktree `worktrees/s11-stage-sweep`, cut from master `107f1a2d`.
Brief: register row S11 — port upstream `e33e369` (#3986), *descriptor stage tables swept
incrementally outside the submit lock*.

**Outcome: the port is already in this tree**, landed 2026-12-10 on `lane/up-stagesweep` as an exact
`git cherry-pick -x` and merged into master before this lane was cut. This lane adds no code and no
duplicate test; it verifies the existing port against upstream `e33e369`, records the gate decision,
and adds this record only.

Nothing was launched, no Windows test binary was run, no cargo ran, and no game data was read or
written. `AGENTS.md`, `TODO.md`, the work register and the run tracker are untouched; nothing merged,
pushed or rewritten; the main checkout was not touched.

## 1. What is already on master

| commit | what | `git show --stat` |
|---|---|---|
| `a23193bf` | `perf(gpu): sweep descriptor stage tables incrementally outside submit lock (#3986)` — `cherry picked from commit e33e3692b13d3ae0d64a56a85693dbfaa747dc45` | 2 files changed, 488 insertions(+), 56 deletions(-) — `crates/larp-gpu/src/descriptor/stage.rs`, `crates/larp-gpu/src/host.rs` |
| `6f311510` | `test(larp-gpu): the sweep's idle window, its return to a page it passed, and both tables` — three tests, `SWEEP_TARGETS`, two doc sentences; no behaviour change | 1 file changed, 108 insertions(+), 7 deletions(-) — `crates/larp-gpu/src/descriptor/stage.rs` |

The lane record is `docs/knowledge-base/logs/2026-12-10-lane-up-stagesweep.md` (plus the verifier's
round in it). Register row S11 still reads **queued**, low — it predates or missed that merge; this
lane does not edit the register.

## 2. Fidelity check against upstream `e33e369`

`git -C <larp clone> diff e33e369^ e33e369` against the two files on this branch (`107f1a2d`):

- `crates/larp-gpu/src/host.rs`: **123 of 123** added lines are present verbatim.
- `crates/larp-gpu/src/descriptor/stage.rs`: **329** added lines; **322** verbatim. The only 7
  missing verbatim lines are the two `static …_CURSOR` declarations and the four-line array literal
  plus call that `6f311510` replaced with the named `SWEEP_TARGETS` list — same two targets, same
  order, same cursors, plus a doc paragraph. No upstream behaviour is absent.

The behaviour is all present in the current sources:

- `Order::retire_batch` (`stage.rs:422`), used by `retire_all` (`stage.rs:493`);
- `sweep_table_incremental` (`stage.rs:2152`), quarter-of-allocated-pages walk from a per-table
  cursor, batching into `retired` and taking `ranged` only when `kept.range.is_some()`;
- `SWEEP_TARGETS` (`stage.rs:2143`) with `TABLE`/`RANGED`/`LetGo` and
  `PLACED_TABLE`/`RANGED_ENTRIES`/`LetGoPlaced`, each with its own cursor;
- `Host::execute_own` calls `self.sweep(true)` before `enter_submit_guard()` (`host.rs:11697-11700`);
- `Host::submit` sets `submitzones::Place::Sweep`, calls `self.sweep(late)`, switches to
  `Place::Lock` and only then takes `enter_submit_guard()` and `self.submitted.lock()`
  (`host.rs:11812-11826`);
- `Host::sweep(&self, late)` no longer takes the submission lock, is gated by `try_enter_sweep`
  (`host.rs:11755-11774`), and `SweepGuard`/`try_enter_sweep` are at `host.rs:17043-17055`;
- both tables' `ranged` indexes and the `SHARED` maps are walked with retirement batched once per
  call.

## 3. Tests already pinning the semantics (host-free)

Present on master and compiled as part of `larp-gpu`'s lib tests:

- `descriptor::stage::tests::sweep_incremental_cursor_sweeps_quarter_and_wraps_cleanly` (from
  `a23193bf`) — sparse pages, `ceil(allocated / 4)` per call, batches, wrap to 0, range index emptied.
- `descriptor::stage::tests::sweep_skips_ranged_lock_when_range_none_and_batches_past_reaped_from`
  (from `a23193bf`) — range-less entries never take the `ranged` lock, and 40 ended views pass through
  one `retire_batch` and wait as one batch while a list is live.
- `descriptor::host::tests::sweep_guard_rejects_concurrent_reentry_and_unwinds_cleanly` (from
  `a23193bf`) — second sweeper refused non-blocking, flag released on unwinding.
- `descriptor::stage::tests::sweep_holds_an_entry_inside_its_idle_window_and_lets_it_go_after`,
  `…comes_back_to_a_page_it_passed_before_its_view_was_idle`,
  `…walks_both_stage_tables_by_their_own_cursor` (from `6f311510`) — idle-window boundary, cursor
  revisit, both tables wired.
- `benchmark_stage_incremental_sweep`, `benchmark_submit_lock_narrowing` — `#[ignore]` manual
  benchmarks.

No additional test is added by this lane: the brief's test-first requirement is already satisfied by
these six host-free tests, and a second copy would only duplicate them.

## 4. Gate decision

Upstream `e33e369` adds **no environment switch or kill switch**, and the move outside the submit
lock is unconditional. The neighbouring submission-lock work in this tree also carries no switch on
this path, and the already-merged port has none; adding one now would be new behaviour absent from
upstream and would require threading a toggle through `Host::sweep`/`stage::sweep` for a commit that
is already merged. **Decision: no switch added.** The gate remains the existing one recorded in
`2026-12-10-lane-up-stagesweep.md`: the `larp-gpu` lib suite under the Wine target — focused on
`descriptor::stage::tests::` and `descriptor::host::tests::sweep_guard_` (expected `6 passed; 0 failed`
plus one ignored benchmark) — and, for behaviour, the long-session measurement arm (p99/longest,
descriptor counters, RSS/VRAM, no device removal) documented there.

## 5. Commands run and results

Docs-only lane; no code diff was introduced, so no cargo check arm was run here (a cold Windows
target check is 20–40 minutes and would duplicate master's already-merged state; the earlier lane
recorded that its port was never compiled before merge, which is an open verification owed to the
orchestrator, not something this lane can close on Linux). Docs checks on the committed text:

- `for t in tests/test_*.py; do python3 -I "$t"; done` — **11 files, 48 tests, all OK** (listed in
  §6).
- `python3 -I scripts/check_no_game_data.py` — **exit 0**.

## 6. Checks

```
tests/test_check_no_game_data.py    Ran 8 tests  OK
tests/test_docs_cli_flags.py        Ran 4 tests  OK
tests/test_docs_design_rows.py      Ran 4 tests  OK
tests/test_docs_links.py            Ran 7 tests  OK
tests/test_docs_list_items.py       Ran 3 tests  OK
tests/test_docs_pr_template.py      Ran 2 tests  OK
tests/test_docs_repeated_lines.py   Ran 2 tests  OK
tests/test_docs_repo_paths.py       Ran 3 tests  OK
tests/test_docs_table_ids.py        Ran 2 tests  OK
tests/test_docs_table_rows.py       Ran 2 tests  OK
tests/test_run_log.py               Ran 11 tests OK
python3 -I scripts/check_no_game_data.py -> exit 0
```

## 7. Unverified / handlers

- **The Windows test binary and the Wine gate** for the existing port were never run by the earlier
  lane either; the six host-free tests and the two ignored benchmarks compile only under the Windows
  target. Owed to the orchestrator: the `cargo check -p larp --tests` arms (default and
  `--features diagnostics`) and the focused Wine `larp-gpu` lib suite named in §4.
- **Register row S11** still says queued; this lane may not edit the work register, so the
  orchestrator should mark it done-by-earlier-merge (`a23193bf` + `6f311510`).
- **Long-session measurement arm** (counter drift, p99/longest, VRAM) remains owed from the original
  `2026-12-10-lane-up-stagesweep.md` record.
