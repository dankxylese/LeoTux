# Lane s33-keepcompute — `LARP_KEEP_COMPUTE=dispatched`: released compute pipelines remade at first dispatch

Branch `lane/s33-keepcompute`, worktree `worktrees/s33-keepcompute`, from master `d4fc2c1b`.
Brief: `../run-dirs/fleet/s33/s33-keepcompute-brief.md`. Findings:
`../run-dirs/fleet/s33/s33-keepcompute-findings.md`.

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`linux/run.sh`.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged or pushed;
no game data in any file here or in the diff. `crates/larp-shader` and `shader_cache.rs` untouched.

## 1. Commit

| commit | subject |
|---|---|
| `eda71c2a` | fix(gpu/pipeline): keep compute pipelines dispatched or made in play (LARP_KEEP_COMPUTE=dispatched) |
| record | docs(knowledge-base): lane s33-keepcompute record — root cause, fix, gates |

Base `d4fc2c1b`. One code commit; no upstream commit follows `28722094` on `keep_compute`
(`git log -S keep_compute 68c00690 -- crates/larp-gpu/src/pipeline/` returns only `28722094`), so this is
a downstream root-cause fix, not a cherry-pick. `Cache: NONE`.

## 2. Root cause (make.rs)

The switch (`979cab39`, upstream `28722094` #192) decides a compute pipeline's retention **only** from
earlier runs' history:

- `make.rs:201-202` — for a compute pipeline `keep_resident` is exactly `keep_compute(&self.key)`.
- `make.rs:1022-1047` `keep_compute` / `make.rs:1002-1012` `keep_compute_for` — the decision reads `LISTED`,
  a `OnceLock` snapshot of `created::dispatched()` (`dispatched-pipelines.txt`). A key a dispatch asks for
  in **this** run is recorded by `created::note_dispatched` (make.rs:693-694 → created.rs:226-232) only as
  a line for the next save; nothing in make.rs ever consults this run's set.
- With `keep_resident == false`: `make.rs:203` `needs_blob_only` → the pipeline is made for its blob only
  (or passed over, `Warm::Skip`), and `release_if_unasked` (make.rs:234, 259; 299-310) drops it, leaving
  `made` unset, `queue_state = NOT_QUEUED`, `warmed = true`.
- The dispatch that then asks for it reaches `ready()` (make.rs:680-720): `made == None` reads as
  `Making`; compute is `lasting` (make.rs:335-341), so `ask_of` returns `Ask::Full` (make.rs:786-795) →
  `wait_for` → `claim` + `make_here` (make.rs:1126, 1398-1425). The PSO is created **a second time from
  its blob, synchronously on the title thread, with no wait budget**. `LONGEST_WAIT_US` — the frame
  line's "longest pipeline wait" — is written only by the budgeted graphics wait (`wait_budgeted`,
  make.rs:2592-2616), so such a run reports `0.0 ms` while the title thread is stopped.
- `queue_skips_warmed` (make.rs:1668, from `queue()` at 1637) has no compute arm, as the code itself says
  at make.rs:195-200 ("the path that would leave a graphics one to its first draw ([`queue_skips_warmed`])
  has no compute arm at all") — because a compute pipeline was never warmed. The switch broke that
  invariant: a compute PSO the title creates again in play (`warmed` already true, or fresh and unseen) is
  either released again or left to its first dispatch.

### Evidence in the run logs

- `fleet-5-kc-a1`: warmup line identical to `fleet-2-off-bundle` (`made=89774 resident_graphics=5682
  loaded_with_blob=8364 skipped_with_blob=81404`), but the render-phases line reads
  `loaded_with_blob=9225` against **8620** in `fleet-1-warm-base` and `fleet-2-off-bundle`: **+605
  pipelines loaded from their blob a second time** by the end of the hold — released compute PSOs made
  again. Listed count 1,171; `dispatched-pipelines.txt` after a1: 1,205 keys.
- No `pipeline: a draw or dispatch waited for its pipeline in play` line (>= 250 ms single wait) and no
  dropped dispatch in a1/a2: the title-thread waits here are under that threshold each, in clusters; the
  largest in-play present gaps in a1 are 660.7 ms (12:06:42), 620.9 ms and 278.5 ms.
- `fleet-6-kc-a2` (listed 1,194) was stopped on the owner's report; its log ends at world entry with a
  1059 ms frame.

### Corrected premise

The brief's hypothesis — a per-use loop, "re-made on every use this session" — does **not** hold for one
`Pending`: once asked, `asked != u64::MAX` makes `release_if_unasked` refuse (make.rs:304-306) and `made`
is set at make.rs:275, and `SHARED` (make.rs:1552-1558) keeps one `Pending` per key for the process. What
does hold, and is what the run shows, is the release-then-synchronous-remake at first dispatch (each
unseen compute PSO made twice), and that a key dispatched this run is still "unseen" to `keep_compute`.

## 3. Fix (`eda71c2a`)

- `created.rs`: `dispatched_now(key)` — this run's dispatched keys from the `Noted` set (one mutex, no
  disk).
- `make.rs` `keep_compute_for(mode, waits_for_all, listed, dispatched, holding, key)`: `Dispatched` keeps
  the key when `dispatched` (a key a dispatch has used this run is not released between uses) and when
  `!holding` (`holding_input()`, the title's menu hold is over: a compute pipeline made in play is kept,
  so no release puts its remake on the title thread). `keep_compute` passes
  `created::dispatched_now(key)` and `holding_input()`. Default `all`, the `waits_for_all` / empty-history
  fallbacks, the words and the log lines are unchanged.
- `make.rs` `queue_skips_warmed(warmed, marked, computes_in_play)`: a warmed compute pipeline the title
  creates once the hold is over is queued (worker makes it, `!holding` keeps it) instead of being left to
  its first dispatch; `queue()` passes `p.computes() && !holding_input()`. Default mode never sets
  `warmed` on a compute pipeline, so nothing changes there.
- `docs/environment-variables.md`: `LARP_KEEP_COMPUTE` row rewritten to what the switch now does;
  `LARP_PRELOAD_ON_CREATION` row's tail qualified (released at creation only during the hold).

Tests (compile-only here, run at the wine gate):
- `keep_compute_dispatched_keeps_a_key_used_again_and_releases_a_one_shot` (new): a key dispatched this
  run is kept from the making on, never blob-only, never released; a compute pipeline made in play is
  kept; a one-shot pipeline while held is still warmed and released; recreated in play it is not skipped
  by `queue_skips_warmed` and is kept once made.
- `keep_compute_falls_back_to_all_when_history_empty_or_full_wait_disabled`: new arguments plus the
  dispatched-this-run and in-play cases.
- `a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it`: the compute-in-play arm.
- `keep_compute_dispatched_warms_drops_unseen_and_reloads_on_demand`: adapted to the new arguments.

## 4. Gates

Worktree, AGENTS.md environment (`CC_x86_64_pc_windows_msvc`/`CXX_...` = `scripts/clang-cl-xwin`,
`AR_...` = `llvm-lib`, linker `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=1
nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`:

| arm | command tail | rc | warnings | s |
|---|---|---|---|---|
| `larp`, tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 205 |
| `larp`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 35 |
| `larp`, bare | same without `--tests` | 0 | 0 | 3 |
| `larp-gpu`, tests | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 60 |
| `larp-gpu`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 37 |

Docs and no-game-data checks from the worktree root, after the record:

`python3 -I tests/test_docs_cli_flags.py` (4 OK) · `test_docs_design_rows.py` (4 OK) ·
`test_docs_links.py` (7 OK) · `test_docs_list_items.py` (3 OK) · `test_docs_pr_template.py` (2 OK) ·
`test_docs_repeated_lines.py` (2 OK) · `test_docs_repo_paths.py` (3 OK) ·
`test_docs_table_ids.py` (2 OK) · `test_docs_table_rows.py` (2 OK) · `scripts/check_no_game_data.py` rc 0.

## 5. Owed to the orchestrator

- Wine gate for the new/changed tests: `pipeline::make` `keep_compute_*`,
  `a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it`.
- An A/B run of `LARP_KEEP_COMPUTE=dispatched` against the defaults: the falsifier is the `LOADED`
  count on the render-phases line (`loaded_with_blob`, +605 in a1) and the in-world frame gap at a light
  change; the model is unchanged for the first dispatch of a compute key the history does not name (that
  rebuild is the switch's contract — one per key per run), and removed for compute pipelines the title
  creates or recreates once the hold is over. If the first-use rebuild still shows as a scene stop, the
  remaining lever is the switch's own contract (release-before-first-dispatch), not a repeat.
- No unit test covers `created::dispatched_now` (needs a cache dir set for `note_dispatched`); the
  `Noted` set itself is exercised by the existing `dispatched_*` tests.

## 6. Open questions

- Whether `LARP_KEEP_COMPUTE=dispatched` is worth keeping: after this fix it keeps only the compute
  pipelines the history names while the title is held, and everything else from the hold's end on; the
  memory win is the ~1,500 catalog compute PSOs the route never dispatches, the price the first-use
  rebuild for the ones it does. A measured A/B of memory against the scene-stop cost decides it.
- The owner's missed dialogue line has no logged drop or >= 250 ms pipeline wait in a1/a2; the fix
  removes the unbudgeted title-thread rebuild it is most consistent with, but the link is not proven.
