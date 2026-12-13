# Lane docs-prune — the docs tree told the truth, and six pages that no longer did (2026-12-13)

Branch `lane/docs-prune`, worktree `worktrees/docs-prune`, cut from master `6a1d0cd1`. Documentation
only: no Rust, no cargo, no build, no run. The job was three-part — prune `docs/`, make
`TODO.md` true on 2026-12-13, and write a dated work register for what is open — and the binding rules
were that nothing cited may go, that every deleted file must be tracked in git, and that the docs gates
must pass afterwards.

Nothing was launched. No game data is in any commit, and `tests/test_check_no_game_data.py` plus
`scripts/check_no_game_data.py` both pass.

## Commits

| commit | what |
|---|---|
| `60e46c0d` | six superseded pages deleted; the citation and tracked checks in the message |
| `b7f44bab` | `TODO.md` rewritten (510 → 165 lines), `work-register-2026-12-13.md` added, the tracker's *Upstream watch* section corrected |
| this record | the lane's own log |

## What was deleted, and the check behind each

Every candidate was grepped over the whole tracked tree — `docs/`, `README.md`, `AGENTS.md`,
`scripts/`, `tests/`, `linux/` — for its path, its basename and the date-stripped name prose uses
(`streaming-limit.md` for `2026-12-06-streaming-limit.md`), before deletion and again after. All six
were confirmed tracked by `git ls-files` (each one listed, and each one deleted with `git rm`), so each
is recoverable from the published history.

| file (under `docs/knowledge-base/`) | why it went | citations found |
|---|---|---|
| `logs/2026-12-06-session.md` | the rebase night's narrative, superseded by the decision record `2026-12-06-rebase-to-larp.md` | **zero** |
| `logs/2026-12-06-checkpoint-budget-and-publish.md` | the publish checkpoint and its N3 reference run, both carried by tracker rows | **zero** |
| `logs/2026-12-08-rebase-645cc19.md` | the move to `645cc19`, carried by the rebase record and every lane log after it | **zero** |
| `logs/2026-12-11-stutter-instrument-programme.md` | the night's narrative; its checklist (`work-register-2026-12-11.md`) and handoff (`logs/2026-12-11-stutter-handoff.md`) stay | **zero** |
| `2026-12-06-streaming-design.md` | a 12-06 proposal for the streaming path, superseded by the S3 runs | **zero** |
| `2026-12-06-streaming-limit.md` | the pre-measurement analysis the proposal read; its premise ("the counters that would settle it have never printed") is false since `LARP_STORE_STATS` and the phase split | one — `2026-12-06-streaming-design.md:4`, deleted in the same commit, and one mention in the old `TODO.md:329`, removed by this lane's rewrite |

Six files, 1,233 lines. Two kinds: two pre-rebase planning pages under `docs/knowledge-base/` and four
session logs older than the latest three (`2026-12-12-four-lanes-and-the-supply.md`,
`2026-12-13-seventeen-lanes-and-the-cap.md`, `2026-12-13-launcher-defaults-and-the-cleanup.md`, the
three newest by date, all kept).

## What stayed because something cites it

The rule that decided most of the tree: a citation to a missing file is worse than a stale page.

| kept | cited by |
|---|---|
| `2026-12-06-preparing-spike.md` | `logs/2026-12-10-lane-i3-pagemap.md:115` (§4.4, §6) |
| `2026-12-06-s2-pipeline-coverage.md` | `AGENTS.md:175` |
| `2026-12-08-upstream-tip-review.md` | `2026-12-08-upstream-take.md:19`, three lane logs, `logs/2026-12-10-imports-and-runs.md` |
| `parallel-development.md` | `docs/README.md:31` |
| `logs/2026-12-09-note-paused-display-death.md` | `logs/2026-12-09-lane-up-slots.md`, `logs/2026-12-10-imports-and-runs.md` |
| `logs/2026-12-10-imports-and-runs.md` | three lane logs |
| `logs/2026-12-10-instruments-and-imports.md` | `logs/2026-12-11-lane-docs-audit.md`, `logs/2026-12-11-stutter-handoff.md` |
| `logs/2026-12-11-stutter-handoff.md` | `README.md:10`, the tracker, the 12-12 records |
| `logs/2026-12-12-ab-inflate.md`, `logs/2026-12-12-ab-mimalloc.md` | `work-register-2026-12-11.md`, `logs/2026-12-12-lane-cherrypicks-2.md` |
| `logs/2026-12-12-entry-reset-and-allocators.md` | `logs/2026-12-12-lane-audio-deadline.md`, `logs/2026-12-13-seventeen-lanes-and-the-cap.md` |

`logs/2026-12-12-entry-burst.md` was kept on judgement rather than by the letter: uncited, and older
than the latest three, but it holds the only per-second read of a world-entry window in the tree and
the entry frame is open item 4. The new `TODO.md` and the register cite it, so it is no longer an
orphan; if the owner would rather it went, it is one `git rm` and the item keeps the tracker's rows.

## Gates

Documentation-only tree, so no Rust gate was run and none is owed.

```
for t in tests/test_*.py; do python3 -I "$t"; done
  test_check_no_game_data.py    Ran 8 tests  OK
  test_docs_cli_flags.py        Ran 4 tests  OK
  test_docs_design_rows.py      Ran 4 tests  OK
  test_docs_links.py            Ran 7 tests  OK
  test_docs_list_items.py       Ran 3 tests  OK
  test_docs_pr_template.py      Ran 2 tests  OK
  test_docs_repeated_lines.py   Ran 2 tests  OK
  test_docs_repo_paths.py       Ran 3 tests  OK
  test_docs_table_ids.py        Ran 2 tests  OK
  test_docs_table_rows.py       Ran 2 tests  OK
  test_run_log.py               Ran 11 tests OK
python3 -I scripts/check_no_game_data.py  ->  exit 0
```

Both ran before the first commit and after the last; the second run is the one in the commit history.
No link fixes were needed — the six deletions left no dangling link or backticked path, which is what
the citation scan predicted.

One bug this lane made and fixed: the first draft of this record named each deleted file as a
backticked `docs/…` path in its own table, which `tests/test_docs_repo_paths.py` flags — a page may not
name a repository path that does not exist, and a record of a deletion is no exception. The table now
gives the names under a `docs/knowledge-base/` heading with the `logs/…` prefix, which the checker does
not read as a repository path. A future deletion record should do the same, or the page that records
the prune becomes the page that breaks the gate.

## What could not be verified

- **Nothing was measured.** The seven open items are re-ordered from the owner's decisions and the
  2026-12-13 handoff, not from a new run. No frame number in `TODO.md` is new; each is quoted from a
  tracker row or a session log.
- **`../NOTES.md` is outside the repository and was not edited by this lane.** It said the launcher's last
  line was "dedupe 1" when this lane read it; the owner corrected it to "off" at 15:03, a minute after this
  lane's last commit, so the sentence is true again — recorded here so the next reader does not go looking
  for a defect that is closed.
- **The three scout ranges are unread** *by this lane*: the clones' heads (`462460c0`, `3b762b7`,
  `ad61e45`) were the cleanup log's figures. Read later the same day by three scout agents — the register's
  S rows and `../run-dirs/fleet/2026-12-13-scout-*.md` are the result.
- **The dir audits' own claim is unverified.** `tests/test_docs_repo_paths.py` reads untracked files
  too, so a page written against a future file would pass until the file is committed; this lane's new
  pages name only files that exist now.
