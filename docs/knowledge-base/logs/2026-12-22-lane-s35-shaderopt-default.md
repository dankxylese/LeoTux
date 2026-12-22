# Lane s35-shaderopt-default — `LARP_SHADER_OPT=6271` as a launcher default

Branch `lane/s35-shaderopt-default`, worktree `worktrees/s35-shaderopt-default`, cut from master
`604aed13`. Brief: `s35-shaderopt-default-brief.md` (outside the repo). Findings file:
`run-dirs/fleet/s35/s35-shaderopt-default-findings.md`. Pattern: the s34-launcher-defaults lane
(`docs/knowledge-base/logs/2026-12-21-lane-s34-launcher-defaults.md`; the shader-opt half of
`c744545f`, deferred there by `ee2df751`, re-applied here on top of the `mips=3072` default).

Nothing was launched: no game, no Wine, no Windows test binary, no `play.sh --run` / `linux/run.sh`.
No game data, no keys. Scripts and docs only — no Rust source touched, no cargo run, no manifest edit.

## 1. Why this lands now

The owner approved the lane on 2026-12-22 after the clean combined repeat `s34-combined-1`
(`1067d0bf`, `mips=3072` + `LARP_SHADER_OPT=6271`, binary `e1e5c261…`): 64 in-world samples, median
32.35 ms (buckets 4–6k 31.2 / 6–8k 33.3 / 8k+ 41.1) against `s34-default-1` 33.15 (30.2 / 34.0 /
40.2); 29 >60 ms hitch WARNs (default run: 30); the shader cache re-keyed at launch (19,549 files)
then none; native-16 line `off (LARP_SHADER_OPT lacks 1024)`; owner: picture looked good. The s33 arm
`s33-opt6271` read 32.75 ms (owner: felt good). 6271 = the established passes `127` + bits `2048`
(diamond folding) + `4096` (sinking); bit `1024` (native-16) is not in it — its device probe fails
on this host.

## 2. Commit table (counts from `git show --stat`)

| commit | subject | stat |
|---|---|---|
| `a47df5c9` | `test(launcher): assert LARP_SHADER_OPT=6271 as a launcher default` | `play.sh` 1 file, 10 insertions(+), 4 deletions(-) |
| `c8444359` | `feat(launcher): LARP_SHADER_OPT=6271 as a launcher default` | `README.md` 6 (+5/-1), `docs/environment-variables.md` 5 (+3/-2), `linux/run.sh` 6 (+6), `play.sh` 20 (+14/-6) — 4 files, 28 insertions(+), 9 deletions(-) |
| (this commit) | `docs(knowledge-base): lane s35-shaderopt-default record — LARP_SHADER_OPT=6271 launcher default, gates, owed A/B run` | this file, 1 file, 135 insertions(+) |

## 3. What changed

- **`play.sh`**
  - `LARP_SHADER_OPT=6271` added to the launcher-default loop in `compose()` beside
    `LARP_HOST_FLOAT=24 LARP_FED_GPU_UPLOAD=1 LARP_SUBMIT_AHEAD=1 LARP_INPLACE_OBJECTS=1` — same
    precedence (environment > `linux.env` > default). Header comment and the `compose()` comment
    updated: 6271 is 127 + bits 2048/4096, bit 1024 (native-16) is not part of it and its probe
    fails on this host; `LARP_SHADER_OPT=127` turns the two extra bits off. The `--show` view does
    not print the dense switches, so no show line was added.
  - `--self-test`: `shader_opt_default` (`LARP_SHADER_OPT=6271`), `shader_opt_env_wins` (`=127`
    from the environment), `shader_opt_env_file_wins` (`=127` from `linux.env`),
    `shader_opt_shell_beats_env_file` (`=1151` shell vs `=127` env file), folded into the existing
    dense-switch env/linux.env blocks.
- **`linux/run.sh`**
  - `export LARP_SHADER_OPT="${LARP_SHADER_OPT:-6271}"` beside the dense-scene exports, with a
    comment naming the arm and bit 1024; `--print-env` prints `LARP_SHADER_OPT:` beside the
    dense-scene lines. `larp_load_config` runs at the top of run.sh and preserves caller env, so
    environment/`linux.env` > run.sh default, as for the switches.
- **`docs/environment-variables.md`**
  - Launcher section intro names the shader optimiser mask with the dense switches; new launcher
    table row `LARP_SHADER_OPT` (default `6271`, the s33 and `s34-combined-1` evidence, bit 1024 opt-in
    only with the probe failure, `LARP_SHADER_OPT=127` turns the extra bits off, `linux/run.sh`
    repeats the default, and the cache re-key note: the mask is part of the shader cache key so the
    first launch after the default changes re-keys the cache and re-translates every shader once).
  - `LARP_SHADER_OPT` layer row: default column `127` (layer's own) / **`6271` from the launcher**
    (`play.sh` and `linux/run.sh`), notes carry the launcher default, bit 1024 opt-in only, env /
    `linux.env` wins, and the cache re-key.
- **`README.md`** — launcher-defaults paragraph names `LARP_SHADER_OPT=6271` (127 + bits 2048/4096,
  bit 1024 not in it, the s33 and `s34-combined-1` figures, `=127` turns the extra bits off).
- **`AGENTS.md`** — **not edited here**: the write was refused by the protected-file guard
  (`BLOCKED: write to protected agent-instruction file(s) (AGENTS.md)`). Owed to the owner /
  orchestrator, see §6.
- **`README-LINUX.txt`** — states no launcher defaults; nothing to change.

## 4. Test-first (predicted RED, measured RED, GREEN)

Predicted before the test commit: with the four new assertions in `play.sh --self-test` and
`compose()` still not exporting the mask, `shader_opt_default`, `shader_opt_env_wins`,
`shader_opt_env_file_wins` and `shader_opt_shell_beats_env_file` fail, and the nested
`selftest_bad_conf` fails with the propagated exit code; the base tree (`604aed13`) passes.

Measured at `a47df5c9` (before `c8444359`):

```
FAIL shader_opt_default: no token 'LARP_SHADER_OPT=6271' in: env … LARP_INPLACE_OBJECTS=1 … linux/run.sh ''
FAIL shader_opt_env_wins: missing 'LARP_SHADER_OPT=127' in: env … LARP_INPLACE_OBJECTS=0 … linux/run.sh ''
FAIL shader_opt_env_file_wins: missing 'LARP_SHADER_OPT=127' in: env … LARP_INPLACE_OBJECTS=0 … linux/run.sh ''
FAIL shader_opt_shell_beats_env_file: missing 'LARP_SHADER_OPT=1151' in: env … LARP_HOST_FLOAT=8 … linux/run.sh ''
FAIL selftest_bad_conf: exit 1: ok   run_name_unset
self-test: FAILED
rc=1
```

Base `604aed13` with the same command: `self-test: ok`, rc 0. After `c8444359`: `self-test: ok`, rc 0,
all four `ok`.

## 5. Gates (exact commands and result lines)

- `bash -n play.sh` — rc 0.
- `bash -n linux/run.sh` — rc 0. run.sh itself was not run (rule).
- `env -u WINEDLLOVERRIDES -u WINEPREFIX ./play.sh --self-test` — `self-test: ok`, rc 0 (the four
  `ok   shader_opt_*` lines present).
- `for t in tests/test_*.py; do python3 -I "$t"; done` — 11 tests (9 `test_docs_*` + `test_check_no_game_data.py` + `test_run_log.py`), all rc 0:
  `test_check_no_game_data.py`, `test_docs_cli_flags.py`, `test_docs_design_rows.py`,
  `test_docs_links.py`, `test_docs_list_items.py`, `test_docs_pr_template.py`,
  `test_docs_repeated_lines.py`, `test_docs_repo_paths.py`, `test_docs_table_ids.py`,
  `test_docs_table_rows.py`, `test_run_log.py`.
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.
- `env -u WINEDLLOVERRIDES -u WINEPREFIX ./play.sh --print` — contains `LARP_SHADER_OPT=6271`;
  with `LARP_SHADER_OPT=127` in the shell the same command contains `LARP_SHADER_OPT=127`.

## 6. Owed to the orchestrator / owner

- **Merge** this branch, then the **launcher-defaults A/B run** (defaults now carry 6271; the first
  launch after landing re-keys the shader cache and re-translates the shader set once, as
  `s34-combined-1` did at 19,549 files).
- **`AGENTS.md`** (protected; the lane's write was refused): the traps bullet at lines 180–183 still
  lists the launcher's defaults without the mask. Intended minimal edit (launcher-defaults statement
  only) is quoted below:

  ```diff
  - The launcher (`play.sh`) sets `LARP_DSTORAGE_WORKERS=4`, `LARP_DSTORAGE_PRIORITY=below` and
    `LARP_KEPT_MIPS_MB=3072` (`mips=3072`, the s33-mips3072 arm — supersedes `tenlanes-1`'s 2048); `linux/run.sh` separately sets
  + The launcher (`play.sh`) sets `LARP_DSTORAGE_WORKERS=4`, `LARP_DSTORAGE_PRIORITY=below`,
    `LARP_KEPT_MIPS_MB=3072` (`mips=3072`, the s33-mips3072 arm — supersedes `tenlanes-1`'s 2048) and
    `LARP_SHADER_OPT=6271` (the s33-opt6271 arm — 127 + bits 2048/4096; bit 1024, native-16, is opt-in
    and its probe fails on this host); `linux/run.sh` separately sets
  ```
- **Manifest/guard tests**: no manifest edit needed — `LARP_SHADER_OPT` is already in
  `DESCRIPTION_INPUTS` in `crates/larp-gpu/src/pipeline/manifest.rs` (the shader cache and warm
  manifest already key it), so `every_switch_our_launchers_export_is_classified` (which scans
  `play.sh`'s `compose()` for `LARP_…=` words and `linux/run.sh` for `export LARP_…` lines) stays
  green. Not run here (needs the Windows test binary / Wine gate).
- `docs/knowledge-base/TODO.md` header and the work registers name launcher defaults; registers are
  the orchestrator's to update.

## 7. Open questions / notes

- This box's `~/.config/larp/linux.env` sets no `LARP_SHADER_OPT` (only `LARP_DISPLAY_MODE`,
  `LARP_KEPT_MIPS_MB=3072`) and `~/.config/leotux/play.conf` has no shader-opt setting, so both the
  launcher and a direct `linux/run.sh` launch on this box will get `6271` after the merge; an env
  file value, if the owner adds one, wins over both defaults.
- The layer's own `LARP_SHADER_OPT` default remains `127` — only the launchers' default changed, as
  for the dense switches.
- No Rust touched, so no `cargo check` arm was run; nothing in this lane needs the Wine gate.
