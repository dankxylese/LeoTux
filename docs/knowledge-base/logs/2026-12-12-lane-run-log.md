# Lane run-log — one log a run, by construction (N4)

Branch `lane/run-log`, worktree `worktrees/run-log`, base master `2f7cdcb7`. Five commits and
this record:

| commit | what |
|---|---|
| `4842c27e` | `test(linux)`: `tests/test_run_log.py`, seven tests that drive `linux/run.sh` end to end on the host against a throw-away repository, data dir, Proton and a stand-in `umu-run`. Committed alone, with the RED below measured on it. |
| `44d57641` | `feat(linux)`: the mechanism — `larp_run_log_name`/`larp_run_log_path`/`larp_truncate_log` in `linux/common.sh`, the naming and the guarded truncation in `linux/run.sh`, `LARP_RUN_NAME` handed on by `play.sh` and checked by `--self-test`. |
| `f6328330` | `docs`: the launch paragraph in `docs/linux.md` and the row in `docs/environment-variables.md`. |
| `7d2542b0` | `fix(linux)`: `--print-env` no longer needs `LARP_PRELOAD_THREADS` set — found by the new print-env test (below). |
| `1d57540b` | `test(linux)`: the "never fails a run" arm — a named log that cannot be opened falls back to `play.log` with a warning. |

The record's own commit is the lane's HEAD; `git log lane/run-log` has it.

## The defect

`linux/run.sh` wrote the layer's output to `$LARP_LINUX_DATA/play.log` and truncated it at every
launch (`: > "$LARP_LINUX_LOG"`, the old line 305). `run-dirs/<session>/launch-run.sh` captured the
launcher's *stdout* (`<run>.stdout`) and the environment, never the layer's log, so a run's only
evidence was whatever had been copied by hand before the next launch — three rows of
`docs/knowledge-base/run-performance-tracker.md` read "not recorded — read live, log overwritten",
and `run-dirs/leotux-645cc19/alloc-fix-1.play.log` (61 MB) exists only because it was copied at the
end of that session.

## The home chosen, and why not the other one

**The name is given at launch, in `linux/run.sh`, keyed on `LARP_RUN_NAME`.** With a name the run's
log is `<name>.play.log` beside the unnamed `play.log`, and it is named *before anything is
written*, so the file is that run's from its first byte.

The three candidates and what killed the other two:

- **copy at exit, from the launcher** — `launch-run.sh` ends in `exec systemd-inhibit … ./play.sh
  --run`, so the shell that could have copied is gone by design; giving that up (no `exec`) costs
  the run its single process to signal and still copies 61 MB after the fact.
- **copy/rename in the harness** (`scripts/larp_run.py`) — the harness runs *later*, by hand, from
  the session's notes; a log is lost exactly when the next launch comes first, which is what
  happened three times. It also cannot fire for a run nobody parses.
- **rotate at start** (rename the previous `play.log` to `<name>.play.log`) — the brief's fallback
  shape, and it works; but it moves 61 MB at the moment a run starts and needs the failure path
  ("keep going, say where the log went"). Naming the file from the start has nothing to move, no
  window in which both launches could race, and nothing that can fail at any size — so the failure
  path becomes about *writing* the log rather than *keeping* it.

Behaviour, in the terms of the brief's requirements:

1. **No name: exactly as before.** `./play.sh --run` still writes `play.log`, truncated at launch.
   `play.sh --print` composes the same command as before when `LARP_RUN_NAME` is unset (the
   self-test's `run_name_unset` case pins it).
2. **60+ MB**: nothing is copied or read at all; a named launch does not open the previous log. The
   test seeds a 64 MiB `play.log` and asserts it is byte-for-byte still 64 MiB after a named launch.
3. **Never fails a run**: a named log that cannot be opened falls back to the unnamed log and says
   so on stderr (`larp_truncate_log`); only when *both* cannot be opened does the launch stop, which
   is the pre-existing condition (there is then nowhere to put the log).
4. **One obvious place**: the rule is three functions in `linux/common.sh` — the name and its
   refusal, the path, the truncation — called from the two places in `linux/run.sh` that write it,
   and named in `docs/linux.md` + the `docs/environment-variables.md` row.
5. `launch-run.sh` in the run directories exports the name (below).
6. The host-only test is `tests/test_run_log.py`, wired like the other `tests/test_*.py` (a
   `unittest.main()` module run as `python3 -I tests/test_run_log.py`).

A name is a **file name and nothing else**: `^[A-Za-z0-9][A-Za-z0-9._-]*$`, at most 120 characters.
Anything else (a path, a leading `.` or `-`, a name too long) is refused with one warning on stderr
and that run writes `play.log` — the variable cannot write outside the log's own directory, and a
bad name costs the run nothing. Launching the same name twice replaces that name's earlier log; that
is the one way to lose a named log, and it is deliberate (a re-run of the same run is the same
evidence slot).

## What changed

- `linux/common.sh` — three functions after `larp_load_config` (which still owns `LARP_LINUX_LOG`'s
  default): `larp_run_log_name` (may this be a file name), `larp_run_log_path` (the path this run
  writes, with the refusal), `larp_truncate_log` (the truncation, with the fallback and the warning).
- `linux/run.sh` — the path is resolved right after `larp_load_config`, before anything is written,
  so `--print-env`, the batch file's redirect and the `tail` all follow it; `: > "$LARP_LINUX_LOG"`
  became `larp_truncate_log …` plus the `LOG_WIN` that the batch and the tail use; `--print-env`
  gained a `LARP_RUN_NAME:` row.
- `play.sh` — `compose()` hands `LARP_RUN_NAME` on when it is set, so a run directory's captured
  `--print` names the log; `--self-test` gained `run_name_env` and `run_name_unset`.
- `docs/linux.md`, `docs/environment-variables.md` — the paragraph and the row.
- `docs/knowledge-base/logs/2026-12-12-lane-run-log.md` — this record.

Nothing else reads the log by name: `scripts/larp_run.py parse` takes a path, and the tracker's rows
name the file their record was parsed from.

## The measured RED

Run on `4842c27e` (the test commit, alone), in the worktree:

```
$ python3 -I tests/test_run_log.py
FFFFFFFF.FF
…
Ran 7 tests in 2.903s

FAILED (failures=10)
```

Ten failures across six of the seven tests; **one passed**, and it is the one that pins today's
behaviour (`test_an_unnamed_launch_still_writes_and_truncates_play_log`). The failures are the
mechanism's absence, and each says which file it looked for:

```
FAIL: test_a_named_run_writes_the_log_under_its_name
AssertionError: False is not true : no …/data/first-run.play.log; the data dir holds ['play.log']

FAIL: test_two_consecutive_named_launches_leave_two_logs
AssertionError: False is not true : no …/data/first-run.play.log; the data dir holds ['play.log']

FAIL: test_an_unnamed_launch_cannot_truncate_a_named_log
AssertionError: False is not true : no …/data/kept-run.play.log; the data dir holds ['play.log']

FAIL: test_a_large_previous_log_is_neither_copied_nor_truncated
    self.assertEqual(previous.stat().st_size, 64 * 1024 * 1024)
AssertionError: 51 != 67108864

FAIL: test_a_refused_name_warns_and_still_runs_on_play_log (name='../escape') … (name='sub/dir')
      … (name='.hidden') … (name='-leading-dash') … (name='aaa…')
AssertionError: 'LARP_RUN_NAME' not found in 'warning: native d3dcompiler_47.dll is not installed …' : no warning for '../escape'

FAIL: test_print_env_names_the_log_the_run_will_write
AssertionError: 'first-run.play.log' not found in 'GPU vendor: amd\n…\nLOG_WIN: Z:\\…\\data\\play.log\n'
```

The 51 bytes are the whole defect in one number: the 64 MiB previous log truncated at launch, as
three tracked runs' logs were. Every one of these runs `linux/run.sh` for real (exit 0) — the
fixture is the same script, copied, with a stand-in `umu-run` that writes the two lines the batch
file writes.

## Tests, and what each pins

`tests/test_run_log.py`, 8 tests, all passing on `1d57540b`:

| test | what it pins |
|---|---|
| `test_a_named_run_writes_the_log_under_its_name` | a named launch writes `<name>.play.log` and nothing else — `play.log` is not created at all |
| `test_two_consecutive_named_launches_leave_two_logs` | two launches, two logs, each with its own line and neither with the other's |
| `test_an_unnamed_launch_still_writes_and_truncates_play_log` | today's behaviour, unchanged: `play.log`, one launch's worth of lines |
| `test_an_unnamed_launch_cannot_truncate_a_named_log` | the defect itself: two unnamed launches after a named one leave the named log byte-identical |
| `test_a_refused_name_warns_and_still_runs_on_play_log` | five bad names (`../escape`, `sub/dir`, `.hidden`, `-leading-dash`, 200 chars): warning naming `LARP_RUN_NAME`, run continues on `play.log`, nothing created outside the data dir |
| `test_a_large_previous_log_is_neither_copied_nor_truncated` | 64 MiB `play.log` is still 64 MiB after a named launch (no copy, no read, no truncation) |
| `test_a_named_log_that_cannot_be_opened_falls_back_and_says_so` | the named path is a directory, so the truncation fails: warning on stderr, the run writes `play.log` |
| `test_print_env_names_the_log_the_run_will_write` | `--print-env` (the capture a run directory takes) names the file, and works with no `LARP_PRELOAD_THREADS` set |

The fixture copies `linux/run.sh` and `linux/common.sh` into a temporary "repository", so it tests
the committed bytes with no path through the real tree; if `run.sh` ever sources another file, that
copy list has to grow (a failure would be a missing function, not a silent pass).

## Docs and the run directories

- `docs/linux.md`, Quickstart step 3: "**One log a run.**" — what `LARP_RUN_NAME` does, that the
  unnamed path is unchanged, what a name may be, and that `--print-env` prints the path under
  `LOG_WIN`.
- `docs/environment-variables.md`, the launcher table (the home the brief names for a new variable),
  a row after `LARP_LINUX_GPU`: what it is read by (`linux/run.sh`, not the layer), what it does, and
  that the refusal is `run.sh`'s rather than the launcher's — `play.sh` only hands its own value on.
- `run-dirs/leotux-645cc19/launch-run.sh` (outside this repository, so not in any commit here) now
  has `export LARP_RUN_NAME="${LARP_RUN_NAME:-$RUN}"` beside its `LARP_HOME`: the log lands as
  `$LARP_HOME/<run>.play.log` = `run-dirs/leotux-645cc19/home/<run>.play.log`, written by the run
  itself. It is the only `launch-run.sh` under `run-dirs/`. **It runs `./play.sh` from the master
  checkout**, so it takes effect when this lane merges — until then a run dir launch gets the old
  behaviour (`play.log`), because master's `run.sh` ignores the variable.

No game data is in any commit: the fixture writes its own two synthetic lines, and `.gitignore`'s
`*.log` covers `*.play.log` (`git check-ignore -v docs/x.play.log` → `.gitignore:57:*.log`).

## Gates

From the worktree root, all run here, all green:

```
$ python3 -I tests/test_run_log.py
Ran 8 tests in 3.842s
OK

$ ./play.sh --self-test
self-test: ok                      (run_name_env and run_name_unset among the ok lines)

$ for t in tests/test_*.py; do python3 -I "$t"; done
test_check_no_game_data.py ok   test_docs_cli_flags.py ok   test_docs_design_rows.py ok
test_docs_links.py ok           test_docs_list_items.py ok  test_docs_pr_template.py ok
test_docs_repeated_lines.py ok  test_docs_repo_paths.py ok  test_docs_table_ids.py ok
test_docs_table_rows.py ok      test_run_log.py ok

$ python3 -I scripts/check_no_game_data.py ; echo rc=$?
rc=0

$ python3 scripts/tests/test_larp_run.py
Ran 66 tests in 0.426s
OK

$ bash -n linux/run.sh linux/common.sh play.sh
(bash -n: ok)                      shellcheck is not installed on this host
```

No `cargo`, no build, no Wine, no test binary and no launch: those are the orchestrator's gates and
this lane does not need them.

## Notes from the way

- **`--print-env` needed `LARP_PRELOAD_THREADS` set** — `LARP_PRELOAD_THREADS: $LARP_PRELOAD_THREADS`
  under `set -u` exits 1 with `LARP_PRELOAD_THREADS: unbound variable` for anyone whose
  `linux.env` does not set it, which is the default the launcher deliberately leaves alone
  (`play.sh` exports it only when the setting names one). Found because the new print-env test ran
  without it; fixed in `7d2542b0` with `${LARP_PRELOAD_THREADS:-}`, and the test now runs without the
  variable rather than around it. Pre-existing, not introduced here.
- The tracked run directories' `cmd-<run>.txt` captures will gain the `LARP_RUN_NAME:` row, so a
  future reader sees the name beside the `LOG_WIN` it produced.

## What I could not verify, and what needs the orchestrator

- **No run was launched and nothing was built.** `cargo check`, the Wine gate and a real launch are
  the orchestrator's; this lane's change is shell, and the shell is exercised end to end here.
- **The layer writing into the named file under Proton** is not measured. The batch redirect goes to
  `Z:\…\<name>.play.log`, and the path is in the same directory as before, so
  `PRESSURE_VESSEL_FILESYSTEMS_RW` (built from `LARP_LINUX_DATA`) still covers it — but only a run
  proves it. **The first real run after the merge is the evidence**: `run-dirs/<session>/home/` must
  gain `<run>.play.log` without a manual copy.
- **`launch-run.sh`'s new line is not exercised** — it launches, which is not mine. Its shape is one
  assignment above the `LARP_HOME` it relies on.
- **The same name twice** replaces that log (deliberate, above). If a session ever wants both, the
  fix is a name per run, not a mechanism change.
- The tracker's three "not recorded — read live, log overwritten" rows are the orchestrator's to
  close (N4 in `docs/knowledge-base/TODO.md`, which a lane does not edit); nothing in this lane
  changes them.
