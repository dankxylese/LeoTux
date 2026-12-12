# Lane run-log — one log a run, by construction (N4)

Branch `lane/run-log`, worktree `worktrees/run-log`, base master `2f7cdcb7`. Eight commits and
this record:

| commit | what |
|---|---|
| `4842c27e` | `test(linux)`: `tests/test_run_log.py`, seven tests that drive `linux/run.sh` end to end on the host against a throw-away repository, data dir, Proton and a stand-in `umu-run`. Committed alone, with the RED below measured on it. |
| `44d57641` | `feat(linux)`: the mechanism — `larp_run_log_name`/`larp_run_log_path`/`larp_truncate_log` in `linux/common.sh`, the naming and the guarded truncation in `linux/run.sh`, `LARP_RUN_NAME` handed on by `play.sh` and checked by `--self-test`. |
| `f6328330` | `docs`: the launch paragraph in `docs/linux.md` and the row in `docs/environment-variables.md`. |
| `7d2542b0` | `fix(linux)`: `--print-env` no longer needs `LARP_PRELOAD_THREADS` set — found by the new print-env test (below). |
| `1d57540b` | `test(linux)`: the "never fails a run" arm — a named log that cannot be opened falls back to `play.log` with a warning. |
| `3b0847f9` | `test(linux)`: round two's four gaps — the stand-in `umu-run` reads the batch's own redirect instead of an environment variable, a collating locale's refusal, one warning and not two from a failed truncation, and `--print-env` claiming a refused name. RED measured on it (below). |
| `20ad5891` | `fix(linux)`: the verifier's major and three minors — `local LC_ALL=C` around the allowlist, `: 2>/dev/null > log` (redirections apply left to right), `--print-env` stating a refused name as refused, `%q` in the warning, and the per-launch/same-name-twice clauses in both docs. |
| `5b922ea9`–`f577bafa` | the lane record, then round two's findings and the run this lane voided. |
| `15c5a962` | `test(linux)`: `--print-env`'s refused name must stay on one line. RED measured on it. |
| `2ae35288` | `fix(linux)`: that branch is built with `printf -v` and `%q`, so a name holding a newline cannot add a line to the printed block. |
| *this commit* | the record: round three's three items, and the wording they correct. |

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

`tests/test_run_log.py`, 11 tests, all passing on `2ae35288` (eight on `1d57540b`, two in
`3b0847f9`, one in `15c5a962`):

| test | what it pins |
|---|---|
| `test_a_named_run_writes_the_log_under_its_name` | a named launch writes `<name>.play.log` and nothing else — `play.log` is not created at all |
| `test_two_consecutive_named_launches_leave_two_logs` | two launches, two logs, each with its own line and neither with the other's |
| `test_an_unnamed_launch_still_writes_and_truncates_play_log` | today's behaviour, unchanged: `play.log`, one launch's worth of lines |
| `test_an_unnamed_launch_cannot_truncate_a_named_log` | the defect itself: two unnamed launches after a named one leave the named log byte-identical |
| `test_a_refused_name_warns_and_still_runs_on_play_log` | five bad names (`../escape`, `sub/dir`, `.hidden`, `-leading-dash`, 200 chars): warning naming `LARP_RUN_NAME`, run continues on `play.log`, nothing created outside the data dir |
| `test_a_large_previous_log_is_neither_copied_nor_truncated` | 64 MiB `play.log` is still 64 MiB after a named launch (no copy, no read, no truncation) |
| `test_a_named_log_that_cannot_be_opened_falls_back_and_says_so` | the named path is a directory, so the truncation fails: one warning naming it on stderr (not bash's own message too), the run writes `play.log` |
| `test_a_non_ascii_name_is_refused_in_a_collating_locale` | `café` and `a½` are refused in a locale whose `[A-Za-z0-9]` really collates (probed, `C.UTF-8` excluded), not only under `LC_ALL=C` |
| `test_print_env_names_the_log_the_run_will_write` | `--print-env` (the capture a run directory takes) names the file, and works with no `LARP_PRELOAD_THREADS` set |
| `test_print_env_does_not_claim_a_refused_name` | a refused name is printed as refused, beside the `LOG_WIN` that really carries the log |
| `test_print_env_keeps_a_refused_name_on_one_line` | a name holding a newline is escaped (`%q`), so the printed block gains no line |

The stand-in `umu-run` reads the **batch file's** `> "<LOG_WIN>" 2>&1` target and writes there, not
an environment variable: `LOG_WIN` is what carries larp's output under Wine (including the one
recomputed when a log falls back), so a `LOG_WIN` that disagrees with the run's log now fails a test
instead of passing one.

The fixture copies `linux/run.sh` and `linux/common.sh` into a temporary "repository", so it tests
the committed bytes with no path through the real tree; if `run.sh` ever sources another file, that
copy list has to grow (a failure would be a missing function, not a silent pass).

## Round two: the verifier's findings, and what each cost

A fresh-context verifier read the diff and the record, ran the tests, `--self-test`, the docs
checks and a two-fixture byte-identical comparison of an unnamed launch against master (the default
path is unchanged), and returned **PASS WITH NOTES**: one major and four minors. All six are fixed
in `3b0847f9` (the tests, RED measured) and `20ad5891` (the fixes).

The round-two RED, measured on `3b0847f9` before the fixes:

```
$ python3 -I tests/test_run_log.py
.F.FF...F..
…
Ran 10 tests in 4.783s

FAILED (failures=4)
```

Four failures, each one of the findings: the fallback's second stderr line (`2 != 1`, with bash's
`common.sh: line 143: … Is a directory` quoted in the message), `café` and `a½` accepted under
`en_GB.utf8` (`'LARP_RUN_NAME' not found in 'warning: native d3dcompiler_47.dll …'`), and
`'refused' not found in '… LARP_RUN_NAME: ../escape … LOG_WIN: Z:\…\data\play.log'`.

### Major — the allowlist was the locale's, not the docs'

`[[ "$name" =~ ^[A-Za-z0-9]…$ ]]` is **collation-based** in a UTF-8 locale: on this box
(`LANG=uk_UA.UTF-8`) `café` and `a½` passed, while `LC_ALL=C` refused them. Path escape was still
impossible — the `/` is refused in every locale — but an accepted name goes verbatim into `LOG_WIN`
inside a `.cmd` that Wine's `cmd.exe` decodes as **ANSI**, so the redirect could create a differently
named file while the `tail` and the exit-code `sed` watched the intended one: an empty log and no
exit code, silently.

Fixed with `local LC_ALL=C` as the first assignment of `larp_run_log_name`, verified by a pure
function call in a UTF-8 sub-shell (`café`, `a½` refused; `ok-1`, `run.2026-12-12_x` accepted; the
caller's `LC_ALL` restored after the call), and pinned by
`test_a_non_ascii_name_is_refused_in_a_collating_locale`, which **probes** for an installed locale
whose ranges really collate — `C.UTF-8` collates like C and cannot show the hazard, so it is sorted
last and skipped if nothing else exists (`skipUnless`, and the reason is printed).

### Minor (a) — `LOG_WIN` was exercised by nothing

The stand-in `umu-run` appended to `$LARP_LINUX_LOG` from the environment, so the batch's
`> "<LOG_WIN>" 2>&1` — the redirect that actually carries larp's output, and the one recomputed when
a log falls back — could regress to the blocked path with all tests green. The stand-in now takes the
batch path (last argument), greps its `> "…" 2>&1` target, translates the `Z:` path and **writes
there**; a `LOG_WIN` that disagrees now fails the run's assertions.

### Minor (b) — two warnings where the design wants one

`> "$log" 2>/dev/null` applies redirections **left to right**, so bash's own `Is a directory` message
— in the operator's language, `linux/common.sh: line 143: … Є каталогом` here — reached the terminal
before stderr was pointed at `/dev/null`. Both sites are `: 2>/dev/null > "$log"`, and the fallback
test counts the stderr lines naming the refused path (one, not two).

### Minor (c) — the one way to lose a named log was undocumented

The same name twice replaces that log, and putting the variable in `linux.env` makes every launch
reuse one name. `docs/linux.md` now says the name is **per launch** and that the same name twice
replaces the log (and why `linux.env` is a poor home for it); the `docs/environment-variables.md` row
says the same in its own words.

### Minor (d) — `--print-env` claimed a refused name

It printed `LARP_RUN_NAME: ../escape` beside a `LOG_WIN` naming `play.log`. It now prints
`../escape (refused: not a file name; this run writes play.log)`, keeping the single stderr warning
as the reason, and `test_print_env_does_not_claim_a_refused_name` pins both halves.

### The two cosmetic items

- The refusal warning uses `%q`, so a name with a newline or a tab stays on one line.
- `launch-run.sh` refuses a `$RUN` its own rule rejects, before it exports the run's name or prefix,
  writes anything, or launches. **It writes the rule out rather than sourcing `larp_run_log_name`**:
  it launches the *master* checkout, which does not have that function yet, and a guard that can be
  absent is not a guard. This is the guard whose first version was inert, and the incident below is
  what that cost. It carries `local LC_ALL=C` for the reason `common.sh` does, and it checks **the
  value it exports** (`${LARP_RUN_NAME:-$RUN}`), not just `$RUN`.

## Round three: the delta verifier's three items

A second pass over the fixes returned **PASS WITH NOTES** — `LC_ALL=C` held in all six locales the
verifier installed, the stand-in was mutation-proven (deleting the post-truncation `LOG_WIN`
recompute fails a test), the redirect order fix was measured, and `launch-run.sh`'s guard runs before
anything is written or launched — with two minors and a nit:

1. **`launch-run.sh` validated `$RUN` but exported `${LARP_RUN_NAME:-$RUN}`** — a pre-set bad
   `LARP_RUN_NAME` stepped around the guard and landed back on the `play.log` fallback the guard
   exists to prevent. The exported value is now computed once (`RUN_NAME="${LARP_RUN_NAME:-$RUN}"`),
   checked, and exported; the `%q` warning names the same variable. Probed as a pure function with
   the script's own assignment: `LARP_RUN_NAME=../escape` and `LARP_RUN_NAME=café` are refused, a
   good pre-set name is accepted. The script itself was not run.
2. **`--print-env`'s refused branch interpolated the name raw**, so a newline in the environment
   value emitted two lines — the `%q` fix had reached the warning only. `printf -v` with `%q` now
   builds the entry, and `test_print_env_keeps_a_refused_name_on_one_line` (RED measured on
   `15c5a962`: `'refused' not found in 'LARP_RUN_NAME:                a'`) pins it.
3. **The record said "before anything else runs"**, which is slightly strong: `LARP_HOME` is
   exported first. Corrected above to "before it exports the run's name or prefix, writes anything,
   or launches".

All ten of round two's tests plus round three's one are green (11) at `2ae35288`; nothing else moved.

## The run this lane voided

**This is the honest account of a rule broken here, not a footnote.** While testing the
`launch-run.sh` guard I ran `run-dirs/leotux-645cc19/launch-run.sh café` from the live run
directory, with a game run active — the hard rule in `AGENTS.md` and in this lane's brief. The guard
I had just written was inert (it sourced the master checkout, `declare -F larp_run_log_name` failed,
and the `if` fell through), so the script went on to `./play.sh --run` against the session's real
data directory: it **truncated `home/play.log`** and started a second `umu-run`/`larp.exe` at
15:30:37. The owner voided a 25-minute measurement because of it. It was killed about a minute in.

What it left in `run-dirs/leotux-645cc19/`: `café.stdout` (4.1 MB), `cmd-café.txt`,
`settings-café.txt`, `env-café.txt` — left in place rather than deleted, as the incident's own
evidence.

What it changed:

- the guard is inline and cannot be absent (above);
- **nothing in this lane executes a `run-dirs` script, `play.sh --run`, or `linux/run.sh` outside the
  test fixture** — the fixture copies the two scripts into a temporary "repository", gives them a
  dummy game exe and a stand-in `umu-run` first on `PATH`, and points every path at the temporary
  directory, so no real Proton and no real data dir is reachable from it;
- the locale finding was re-tested as a **pure function call** (`source linux/common.sh` in a
  sub-shell, `larp_run_log_name` on names), which launches nothing.

A probe that needs a real launch is not a probe; it is a run.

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
  itself. It is the only `launch-run.sh` under `run-dirs/`. It also refuses a `$RUN` the rule rejects,
  with its own copy of the rule and `local LC_ALL=C` (round two: the first version sourced the
  function from a checkout that does not have it yet, so it was inert — see the incident above).
  **It runs `./play.sh` from the master checkout**, so it takes effect when this lane merges — until
  then a run dir launch gets the old behaviour (`play.log`), because master's `run.sh` ignores the
  variable.

No game data is in any commit: the fixture writes its own two synthetic lines, and `.gitignore`'s
`*.log` covers `*.play.log` (`git check-ignore -v docs/x.play.log` → `.gitignore:57:*.log`).

## Gates

From the worktree root, all green at `20ad5891` and after the record:

```
$ python3 -I tests/test_run_log.py          (TMPDIR under the scratch dir)
Ran 11 tests in 4.240s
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

$ bash -n run-dirs/leotux-645cc19/launch-run.sh        (outside the repository)
(ok)                               not executed: it launches
```

No `cargo`, no build, no Wine, no test binary and no launch: those are the orchestrator's gates and
this lane does not need them. The test is the only thing here that starts a process that looks like
a launch, and it starts `bash <temporary copy of linux/run.sh>` with a stand-in `umu-run` first on
`PATH`, a dummy game exe, and every path inside a temporary directory — no real Proton, no real data
dir. `launch-run.sh` was syntax-checked and its name rule exercised **as a pure function in a
sub-shell**; the script itself was not run again after the incident above.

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

- **No run was launched by this lane after the incident, and nothing was built.** `cargo check`, the
  Wine gate and a real launch are the orchestrator's; this lane's change is shell, and the shell is
  exercised end to end by the fixture.
- **The measurement this lane voided has to be re-run.** `run-dirs/leotux-645cc19/home/play.log` was
  truncated at 15:30:37 by a second launch this lane started, and the owner voided the 25-minute
  measurement it belonged to. That is this lane's fault, and no commit undoes it.
- **The layer writing into the named file under Proton** is not measured. The batch redirect goes to
  `Z:\…\<name>.play.log`, and the path is in the same directory as before, so
  `PRESSURE_VESSEL_FILESYSTEMS_RW` (built from `LARP_LINUX_DATA`) still covers it — but only a run
  proves it. **The first real run after the merge is the evidence**: `run-dirs/<session>/home/` must
  gain `<run>.play.log` without a manual copy.
- **The unchanged default path** was checked here only by the fixture's own byte comparison of the
  unnamed launch against master's script; the verifier did the same comparison independently and got
  identical results.
- **`launch-run.sh` was not run again** after the incident — syntax and its pure-function rule only.
- **The same name twice** replaces that log (deliberate, and now documented in both pages). If a
  session ever wants both, the fix is a name per run, not a mechanism change.
- The tracker's three "not recorded — read live, log overwritten" rows are the orchestrator's to
  close (N4 in `docs/knowledge-base/TODO.md`, which a lane does not edit); nothing in this lane
  changes them.
