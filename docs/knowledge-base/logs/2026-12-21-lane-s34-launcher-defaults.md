# Lane s34-launcher-defaults — `mips=3072` and `LARP_SHADER_OPT=6271` as launcher defaults

Branch `lane/s34-launcher-defaults`, worktree `worktrees/s34-launcher-defaults`, cut from master
`51fcc99a`. Brief: `s34-launcher-defaults-brief.md` (outside the repo). Findings file:
`run-dirs/fleet/s34/s34-launcher-defaults-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no `play.sh --run` / `linux/run.sh`.
No game data, no keys. Scripts only — no Rust source touched, no rustfmt, no manifest edit.

## 1. What changed

Owner decision (2026-12-21, from the s33 runs on master `9b82a749`): the two positive s33 levers
become the launcher's defaults, the same way the 2026-12-17 dense switches and
`LARP_INPLACE_OBJECTS=1` were made defaults.

- **`play.sh`**
  - `CFG[mips]` default `2048` -> `3072` (the `s33-mips3072` arm: 32.90 ms median, buckets
    31.9/34.9/40.2 vs 33.7/38.0/44.7, 0.00 mips dropped a frame vs 89.9 at 2,048; owner: no pop-in).
    Header comment, the `CFG` comment and the `--show` `auto` line updated. The setting still wins
    over `linux.env` (it is exported directly, not through the linux.env lookup); `mips=auto`
    exports nothing and run.sh's 3,072 default / `linux.env` decide.
  - `LARP_SHADER_OPT=6271` added to the launcher-default loop beside
    `LARP_HOST_FLOAT=24 LARP_FED_GPU_UPLOAD=1 LARP_SUBMIT_AHEAD=1 LARP_INPLACE_OBJECTS=1` — same
    precedence (environment > `linux.env` > default). 6271 is the established passes (`127`) plus
    bits `2048`/`4096`; bit `1024` (native-16) is **not** in it and its device probe fails on this
    host. Header comment updated (`s33-opt6271`: 32.75 ms, buckets 29.9/34.6/40.5; owner: felt good).
  - `--self-test`: `mips_default` now expects `LARP_KEPT_MIPS_MB=3072`; `show_mips` expects
    `kept mips   3072 MiB`; new assertions `shader_opt_default` (`LARP_SHADER_OPT=6271`),
    `shader_opt_env_wins` (`=127` from the environment), `shader_opt_env_file_wins` (`=127` from
    `linux.env`), `shader_opt_shell_beats_env_file` (`=1151` shell vs `=127` env file).
- **`linux/run.sh`**
  - `export LARP_SHADER_OPT="${LARP_SHADER_OPT:-6271}"` and
    `export LARP_KEPT_MIPS_MB="${LARP_KEPT_MIPS_MB:-3072}"` beside the four dense-scene exports.
    `KEPT_MIPS_MB` had no default here before (only `linux.env` / the layer's card-derived
    128–512 MiB); `larp_load_config` runs at the top of run.sh and preserves caller env, so the
    precedence is environment/`linux.env` > run.sh default — the switches' pattern unchanged.
  - `--print-env` block prints `LARP_SHADER_OPT:` and `LARP_KEPT_MIPS_MB:` beside the dense-scene
    lines.
- **`docs/environment-variables.md`**
  - Launcher section intro names the shader optimiser mask with the dense switches; two new
    launcher-table rows `LARP_SHADER_OPT` (default `6271`) and `LARP_KEPT_MIPS_MB` (default `3072`).
  - `LARP_SHADER_OPT` layer row: default column notes `6271` from the launcher; notes say 127 +
    bits 2048/4096, bit 1024 opt-in (probe fails on this host), env/`linux.env` wins.
  - `LARP_KEPT_MIPS_MB` layer row: default column notes `3072` from the launcher; notes say the
    s33 arm, `mips=auto` -> run.sh 3,072, env/`linux.env` wins, card-derived 128–512 MiB only for a
    start that sets none.
- **`README.md`** — launcher-defaults paragraph: mip ceiling 3,072 MiB (s33, superseding
  `tenlanes-1`'s 2,048), `LARP_SHADER_OPT=6271`, `LARP_INPLACE_OBJECTS=1`.

## 2. Manifest and guard tests

No manifest entries needed: both names are already classified in
`crates/larp-gpu/src/pipeline/manifest.rs` — `LARP_SHADER_OPT` in `DESCRIPTION_INPUTS` (the shader
cache and warm manifest already key it), `LARP_KEPT_MIPS_MB` in `RUNTIME_ONLY`. The guard test
`every_switch_our_launchers_export_is_classified` reads `play.sh`'s `compose()` for `LARP_…=` words
(the new `LARP_SHADER_OPT=6271` in the `for sw` list is found) and `linux/run.sh` for `export LARP_…`
lines (both new exports found), so it stays green without a manifest edit. Not run here (needs the
Windows test binary / Wine gate).

## 3. Gates (exact)

- `bash -n play.sh` — rc 0.
- `env -u WINEDLLOVERRIDES -u WINEPREFIX ./play.sh --self-test` — **`self-test: ok`**, rc 0.
- `bash -n linux/run.sh` — rc 0. run.sh itself was not run (rule).
- `for t in tests/test_docs_*.py tests/test_check_no_game_data.py tests/test_run_log.py`:
  `python -I $t` — all OK (9 docs tests + 2).
- `python -I scripts/check_no_game_data.py` — rc 0, no output.

## 4. Owed to the orchestrator

- **The launcher-defaults A/B run** (new defaults vs previous: 3072 + 6271 together) in the next
  window. `~/.config/leotux/play.conf` on this box already has `mips=3072` saved from s33 and
  `~/.config/larp/linux.env` sets `LARP_KEPT_MIPS_MB=2048` (harmless through `play.sh`: the setting
  exports 3072 itself and `LARP_SHADER_OPT` is absent from the env file, so 6271 applies; a direct
  `linux/run.sh` launch on this box would still get 2048 from the env file, as precedence intends).
- Wine gate: `cargo test -p larp-gpu` manifest guard tests (unchanged classification, read-only
  script scan).
- `docs/knowledge-base/TODO.md` header and the work registers name launcher defaults
  (`LARP_INPLACE_OBJECTS=1` only today); registers are the orchestrator's to update.

## 5. Open questions / notes

- **`AGENTS.md` is write-protected for this lane** (protected agent-instruction file): lines 123
  (`LARP_KEPT_MIPS_MB` row) and 180 (launcher sets …) still say `2048` is the launcher default. The
  owner should update them to `3072` (play.sh and linux/run.sh; env/linux.env wins over run.sh's
  default; this box's env file still sets 2048). Left untouched here rather than written around.
- `LARP_SHADER_OPT=6271` is a new translation key for any cache made with the previous default
  (127): the first launch after this lands re-describes/re-translates the shader set once, as the
  `LARP_HOST_FLOAT=24` default did when it landed.

## Orchestrator amendment (2026-12-21, before merge)

The combined arm run `s33-mips3072-opt6271` (mips=3072 + LARP_SHADER_OPT=6271) was voided by the owner:
some models rendered black and the frame was worse (owner report). So only the `mips` 2048→3072 launcher
default stays in this lane; the `LARP_SHADER_OPT=6271` launcher default is deferred pending a shader-opt
correctness investigation, and this lane's play.sh / linux/run.sh / docs / self-test edits for it were reverted
in the follow-up commit on this branch. The layer's own LARP_SHADER_OPT default remains 127.


## Verifier round-1 fixes (orchestrator, before merge)

Verifier FAIL on leftovers after the deferral: README.md still claimed `LARP_SHADER_OPT=6271` as a launcher
default (removed; `auto` antecedent fixed), dangling "The" in play.sh's comment fixed, the env-table row for
`LARP_KEPT_MIPS_MB` no longer says "not a setting", and AGENTS.md's two launcher-default mentions updated from
2048 to 3072 (orchestrator edit of the protected file).
