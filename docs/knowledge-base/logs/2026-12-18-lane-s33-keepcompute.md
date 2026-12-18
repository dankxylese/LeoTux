# Lane s33-keepcompute — `LARP_KEEP_COMPUTE=dispatched` (disabled: the first-dispatch remake)

Branch `lane/s33-keepcompute`, worktree `worktrees/s33-keepcompute`, from master `d4fc2c1b`.
Brief: `../run-dirs/fleet/s33/s33-keepcompute-brief.md`. Findings:
`../run-dirs/fleet/s33/s33-keepcompute-findings.md`. Verify round 1:
`../run-dirs/fleet/s33/s33-keepcompute-verify-1.md` (FAIL, four findings).

Nothing was launched: no game run, no Wine, no Windows test binary, no `play.sh`/`linux/run.sh`.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged or pushed;
no game data in any file here or in the diff. `crates/larp-shader` and `shader_cache.rs` untouched.
Line numbers are at base `d4fc2c1b` unless marked HEAD.

## 1. Commits

| commit | subject |
|---|---|
| `eda71c2a` | fix(gpu/pipeline): keep compute pipelines dispatched or made in play (round 1 — superseded by `806f54b4`) |
| `86dc60c2` | docs(knowledge-base): lane s33-keepcompute record (round 1) |
| `806f54b4` | fix(gpu/pipeline): disable LARP_KEEP_COMPUTE=dispatched in this tree (verify-1 findings 1-4) |
| `9e884e5a` | fix(gpu/pipeline): keeps_resident, the compute-kept term tested at Pending::make's wiring |
| record (HEAD) | docs(knowledge-base): lane s33-keepcompute record — round 2 |

No upstream commit follows `28722094` on `keep_compute` (`git log -S keep_compute 68c00690 --
crates/larp-gpu/src/pipeline/` returns only `28722094`), so this is downstream, not a cherry-pick.
`Cache: NONE`.

## 2. What the logs show (corrected in round 2)

- `fleet-5-kc-a1` (`=dispatched`, listed 1,171): start `waits=true`, `count=1171`; warmup line
  `made=89774 resident_graphics=5682 loaded_with_blob=8364 skipped_with_blob=81404
  created_without_blob=0`; render-phases line (12:04:11) `loaded_with_blob=9225 skipped_warmed=20948
  warmed_at_load=861 world_load_marked=1024 world_load_kept=861`, next line `world_load_cap=1024`.
- `fleet-2-off-bundle`: warmup line the same (`loaded_with_blob=8364 skipped_with_blob=81404`);
  render-phases `loaded_with_blob=8620 skipped_warmed=23425 warmed_at_load=256 world_load_marked=256
  world_load_kept=256` — the 256 floor cap.
- `fleet-1-warm-base` is the cold first run: `loaded_with_blob=2407` at warmup, `3268` at the render
  phases, `created_without_blob=24106`; it never reads 8620.
- 9225 − 8620 = 605 = `world_load_kept` 861 − 256: the world-load-keep cap (Windows commit headroom),
  **graphics only** — `world` and `marks_at_creation` exclude compute (make.rs:193-194, 1920-1958), and
  each kept graphics pipeline reads its blob (blobs.rs:696). Round 1's "+605 = released compute PSOs
  made again" is withdrawn; the graphics term accounts for the whole 605. `fleet-6-kc-a2` (listed
  1,194, +23) reads the same 9225: the figure does not move with the compute list.
- `dispatched-pipelines.txt`: 1,205 keys after both runs (39,765 bytes); a2 read 1,194 → a1 wrote
  1,194.
- In-play present gaps in a1: 278.5 ms (12:04:25), 660.7 ms (12:06:42); the 620.9 ms gap is at
  12:03:24, during the hold. At the 660.7 ms window the frame line reads `(0 being made)`.
- No `pipeline: a draw or dispatch waited for its pipeline in play` line (a single wait ≥ 250 ms in
  play) and no dropped dispatch in a1/a2. `loaded_with_blob` is printed only on the warmup and
  render-phases lines, i.e. before play, so it cannot witness an in-play remake.

## 3. Root cause — a code reading, not a logged event

- make.rs:201-203: for compute `keep_resident` is `keep_compute(&self.key)`; `keep_compute_for`
  (1002-1012) / `keep_compute` (1022-1047) decide from `LISTED`, a `OnceLock` snapshot of
  `created::dispatched()` (created.rs:954). `created::note_dispatched` (created.rs:226-232, from
  `ready()`, make.rs:693-694) only queues a key for the next save; this run's set is never consulted.
- With `keep_resident=false`: `needs_blob_only` (312-314) → made for its blob; `release_if_unasked`
  (234, 259, 299-310) drops it, leaving `made` unset. `blobs.rs:696` excludes compute (`kind !=
  "compute"`) from the manifest pass-over, so an unseen compute PSO is loaded from its blob at the
  hold (round 1's "passed over, `Warm::Skip`" was the graphics half and is withdrawn).
- The first dispatch then takes `ready()` (680-733) → compute `lasting()` (335-341) → `Ask::Full`
  (716-723) → `wait_for` (1126) → `claim` (1398) + `make_here` (1417): the PSO is created **again from
  its blob, synchronously on the title thread, with no wait budget**. `LONGEST_WAIT_US` is written only
  by `wait_budgeted` (2610), so the frame line reads `0.0 ms` meanwhile.
- No per-use loop: `SHARED` (1552-1558) keeps one `Pending` per key, `release_if_unasked` refuses once
  `asked != u64::MAX` (303-310). Round 1's fix kept a key dispatched this run and every compute
  pipeline made once the hold was over; it left this first-dispatch remake in place (verify-1 finding
  3), and its evidence claim was wrong (§2).

## 4. Fix: `=dispatched` is disabled in this tree (brief's fallback, `806f54b4` + `9e884e5a`)

The word is still accepted and parsed (`parse_keep_compute`, words `all`/`dispatched` unchanged);
`resolve_keep_compute` warns once per process —

`pipelines: LARP_KEEP_COMPUTE=dispatched is disabled in this tree: selective compute retention makes a
compute pipeline the history does not name again on the title thread at its first dispatch, with no
wait budget, and the 2026-12-18 run showed delayed/broken RT lighting with it; every compute pipeline
is kept, as with all`

— and every word acts as `all` (`effective_keep_compute`, `SELECTIVE_COMPUTE_RETENTION_ENABLED =
false`). `keep_compute()` reads `LARP_KEEP_COMPUTE` once and answers keep; `Pending::make`'s
`keep_resident` is `keeps_resident(compute, keep_quad, keep_graphics, keep_drawn, world)` with
`keeps_compute_resident(compute) = compute && keep_compute()`.

Round-1 wiring that only served the selective path is removed (`keep_compute_for`, `LISTED`, the
`holding`/`dispatched` arguments, `queue_skips_warmed`'s `computes_in_play` arm, `created::dispatched_now`,
`created::dispatched()`; `dispatched_in` is `#[cfg(test)]`). `queue()`/`queue_skips_warmed` are
upstream's again. `note_dispatched` and the `dispatched-pipelines.txt` writing stay — the switch-unset
behaviour of this tree's port, the history kept for a fixed re-enable. `docs/environment-variables.md`:
the `LARP_KEEP_COMPUTE` row rewritten (word accepted and disabled, the warning, why, what stays
written) and the `LARP_PRELOAD_ON_CREATION` tail (the word changes nothing).

## 5. Tests

- `keep_compute_dispatched_is_disabled_and_acts_as_all` (new): `!SELECTIVE_COMPUTE_RETENTION_ENABLED`
  (fails if selective retention is re-enabled without closing the remake); the word table
  (`parse → effective` is `All` for every word; `dispatched` spellings parse as `Dispatched`); the
  wiring, `keeps_compute_resident(true/false)` and `keeps_resident(...)` term by term (a flip or drop
  of the compute term there fails this test).
- `keep_compute_dispatched_warns_once_that_selective_retention_is_disabled_here` (new): `warn_lines`
  subscriber capture over three `dispatched` resolves, `DISPATCHED`, `all` and unset → exactly one
  WARN, with its text, and `All` returned (no `Once`: four lines).
- `keep_compute_switch_parsing_defaults_to_all_and_accepts_dispatched`: kept, message updated (the
  word names selective retention, accepted, disabled here).
- Removed with the disabled path: `keep_compute_falls_back_to_all_when_history_empty_or_full_wait_disabled`,
  `keep_compute_dispatched_warms_drops_unseen_and_reloads_on_demand` (upstream tests of the selective
  decision), `keep_compute_dispatched_keeps_a_key_used_again_and_releases_a_one_shot`, and
  `a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it`'s round-1 third argument.

Tests compile only here; the Wine gate runs them.

## 6. Gates (round 2, HEAD `9e884e5a`)

Worktree, AGENTS.md environment (`CC_x86_64_pc_windows_msvc`/`CXX_...` = `scripts/clang-cl-xwin`,
`AR_...` = `llvm-lib`, linker `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`), `CARGO_BUILD_JOBS=1
nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`:

| arm | command tail | rc | warnings | s |
|---|---|---|---|---|
| `larp`, tests | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 5 |
| `larp`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 5 |
| `larp`, bare | same without `--tests` | 0 | 0 | 0 |
| `larp-gpu`, tests | `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | 0 | 0 | 10 |
| `larp-gpu`, diagnostics + tests | same with `--features diagnostics` | 0 | 0 | 13 |

(A warm target dir: the same five were run cold in round 1 at `eda71c2a` — 205 / 35 / 3 / 60 / 37 s,
rc 0, 0 warnings.) Docs and no-game-data checks from the worktree root, after this record:
`tests/test_docs_cli_flags.py`, `test_docs_design_rows.py`, `test_docs_links.py`,
`test_docs_list_items.py`, `test_docs_pr_template.py`, `test_docs_repeated_lines.py`,
`test_docs_repo_paths.py`, `test_docs_table_ids.py`, `test_docs_table_rows.py` all OK;
`scripts/check_no_game_data.py` rc 0.

## 7. Owed to the orchestrator

- Wine gate for `pipeline::make`: `keep_compute_switch_parsing_defaults_to_all_and_accepts_dispatched`,
  `keep_compute_dispatched_is_disabled_and_acts_as_all`,
  `keep_compute_dispatched_warns_once_that_selective_retention_is_disabled_here` (and the `created`
  `dispatched_*` tests still compiled with `dispatched_in` under `cfg(test)`).
- A defaults run is unaffected (the default was always `all`); a run with `LARP_KEEP_COMPUTE=dispatched`
  must now log the one WARN line and keep every compute pipeline (falsifier: the WARN line present,
  no release for the switch; the old `pipelines: only compute pipelines dispatched in earlier runs
  are kept` info line gone).
- A re-enable decision needs a valid witness for an in-play compute remake: the `pipeline: a draw or
  dispatch waited for its pipeline in play` line with `compute=true`, or a diagnostic-build
  `pipelines: title threads waited for pipelines being made` line — not `loaded_with_blob` on the
  render-phases line (prints before play) and not `world_load_kept` (graphics, follows commit
  headroom).

## 8. Open questions

- Whether the switch is worth a fixed re-enable at all: the selective release at the hold makes the
  first dispatch of an unseen compute pipeline a synchronous, unbudgeted remake on the title thread.
  Closing that means keeping a compute pipeline the title may dispatch — in practice not releasing at
  the hold — which is most of the switch's memory win.
- The owner's RT/lighting and dialogue-line report has no logged drop or ≥ 250 ms wait in a1/a2; the
  code reading explains it, and the fallback removes the mechanism rather than proving the link.
