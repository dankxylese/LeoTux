# Lane s30-defaults — the three dense-scene switches are the launcher defaults (T30-27)

Branch `lane/s30-defaults`, worktree `worktrees/s30-defaults`, cut at master `da264dc3`.
Task T30-27 (the owner's decision, after the 2026-12-17 batch-4 dense arms in the run tracker —
rows `dense-fasts-1`, `dense-fed-1`, `dense-ahead-1`): make three switches the launcher's defaults
now.

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` are untouched; nothing was merged,
pushed or rewritten; no game data or title/publisher name is in any file or commit.
`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty before each cargo
command. `AGENTS.md` was not edited (the write was refused as a protected agent-instruction file);
its Traps bullet still lists only the launcher's `workers`/`priority`/`mips` defaults — left for
the orchestrator.

## 1. What changed, and why each place was chosen

The defaults, all three from the measured arms:

| switch | default | measured arm (dense scene) |
|---|---|---|
| `LARP_HOST_FLOAT` | `24` (bits 3+4 = plain `legacy_mul` product + `f16_bits_rne` NaN arm dropped, a documented fast-math lowering) | `dense-fasts-1`: heavy pair 6.56 → 4.89 ms, 30.1 fps at 6–7k draws |
| `LARP_FED_GPU_UPLOAD` | `1` (fed heap written in place where the GPU supports `GPU_UPLOAD`; falls back to staging on `GPUUploadHeapSupported=false`) | `dense-fed-1`: 87.28 % in place, preparing 5.6 → 4.6 ms |
| `LARP_SUBMIT_AHEAD` | `1` (title queue calls on a layer thread) | `dense-ahead-1`: unsent gap gone, present wait 0.057 ms |

**`LARP_COPY_WAIT_SMART` is deliberately NOT defaulted — it stays off.** `dense-copywait-1`
skipped 0.0 in the dense scene (no frame change) and its failure mode is a race, so it remains an
opt-in arm only; the docs row says so and the record notes it here.

Why the defaults live in two places, following the existing patterns:

- **`linux/run.sh`** — the `export LARP_X="${LARP_X:-default}"` block beside `LARP_FRAME_RATE` and
  the dstorage defaults now exports `LARP_HOST_FLOAT="${LARP_HOST_FLOAT:-24}"`,
  `LARP_FED_GPU_UPLOAD="${LARP_FED_GPU_UPLOAD:-1}"` and
  `LARP_SUBMIT_AHEAD="${LARP_SUBMIT_AHEAD:-1}"`. A direct `linux/run.sh` launch gets them; a value
  set in the caller's environment or in `~/.config/larp/linux.env` wins, because
  `larp_load_config` sources `linux.env` before these lines and restores caller env over it. The
  three values also joined the `--print-env` block so a run directory capture shows them.
- **`play.sh`** — `compose()` adds the three to `ENVV` so `./play.sh --run` and `--print` carry
  them. Resolution order matches `run.sh`: the caller's environment first, then `linux.env` (read
  the same way by the new `linux_env_value` helper — the file is sourced in a subshell, `/dev/null`
  skipped, exactly as `larp_load_config` does), then the default. `play.sh` did not already
  export or unset any of these names; the header documents the three and that `0` turns each off.
  This is why a hand-set value from either the environment **or** `linux.env` still beats the
  default through the launcher too.

`linux/run.sh` repeats the same defaults so a launch outside the launcher is identical.

**Cache-key consequence:** `LARP_HOST_FLOAT` is part of the translation identity — listed in
`larp_shader::SWITCHES`, hashed as its resolved bits by `shader_cache::build` and the warm
manifest's `translation_settings`. The new default of `24` changes the resolved bits from `0`, so
every shader cache / warm manifest made under the old default is a different key: **one
retranslation of every shader on the first launch after this change**, then cached. The batch-4
dense arms already ran with `LARP_HOST_FLOAT=24`, so their caches are already the new key.

Docs updated: `docs/environment-variables.md`'s rows for `LARP_HOST_FLOAT`,
`LARP_FED_GPU_UPLOAD` and `LARP_SUBMIT_AHEAD` (Default column now names the launcher default and
the off switch; the notes carry the measured arm, the fast-math caveat and the one-retranslation
cost), the launcher table gains the three rows and `LARP_COPY_WAIT_SMART`'s row records that it is
not a launcher default; `README.md`'s "That run's arms are the launcher's defaults" paragraph adds
the three, the fast-math caveat, and that `LARP_HOST_FLOAT=0` etc. still turn them off.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `1e332553` | `test(launcher): the three dense-scene switches default on (T30-27) (RED)` | 2 files, **66 insertions(+), 1 deletion(-)** — `play.sh` +21/-1 (`self_test` ten new checks plus `LARP_LINUX_CONFIG=/dev/null` in the harness), `tests/test_run_log.py` +45 (three `--print-env` default/override tests) |
| `65d87912` | `feat(launcher,linux): the three dense-scene switches default on (T30-27)` | 2 files, **50 insertions(+)** — `linux/run.sh` +12 (three default exports, three `--print-env` rows), `play.sh` +38 (header, `linux_env_value`, compose loop) |
| `689b31f1` | `docs: the launcher's three dense-scene switch defaults (T30-27)` | 2 files, **16 insertions(+), 6 deletions(-)** — `README.md` +8/-1, `docs/environment-variables.md` +8/-5 |
| this file's commit | `docs(knowledge-base): the record for lane s30-defaults (T30-27)` | 1 file, **124 insertions(+)** — this record |

## 3. The RED (measured)

At `1e332553` (tests only, production untouched), from the worktree root:

```
$ bash -n play.sh
(exit 0)
$ ./play.sh --self-test
103 ok / 11 FAIL, "self-test: FAILED", exit 1
failed: host_float_default (no token 'LARP_HOST_FLOAT=24'),
        fed_upload_default (no token 'LARP_FED_GPU_UPLOAD=1'),
        submit_ahead_default (no token 'LARP_SUBMIT_AHEAD=1'),
        host_float_env_wins, fed_upload_env_wins, submit_ahead_env_wins,
        host_float_env_file_wins, fed_upload_env_file_wins, submit_ahead_env_file_wins,
        host_float_shell_beats_env_file (each missing its token in --print),
        selftest_bad_conf (the nested self-test exited 1 because of the above)
$ python3 -I tests/test_run_log.py
Ran 14 tests ... FAILED (failures=3)
  test_run_sh_exports_the_dense_scene_switch_defaults
  test_a_hand_set_switch_in_the_environment_beats_the_default
  test_linux_env_beats_the_default_and_the_environment_beats_linux_env
  (each: LARP_HOST_FLOAT missing from --print-env)
```

At `65d87912`/`689b31f1` (GREEN): self-test **114 ok / 0 FAIL** (`self-test: ok`), `test_run_log.py`
**14 tests OK**, including the new `--print-env` default, environment-override and
linux.env-override cases.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit
active before each cargo command:

| gate | result |
|---|---|
| `bash -n play.sh` and `bash -n linux/run.sh` | both exit 0 |
| `./play.sh --self-test` | exit 0, `114 ok`, `self-test: ok` (was 103 ok / 11 FAIL at the RED) |
| `./play.sh --print` (this box's `play.conf`, no `LARP_LINUX_CONFIG` override) | composes `LARP_HOST_FLOAT=24 LARP_FED_GPU_UPLOAD=1 LARP_SUBMIT_AHEAD=1`; with `LARP_HOST_FLOAT=0` in the environment it composes `LARP_HOST_FLOAT=0` and the other two at `1` |
| `python3 -I tests/test_run_log.py` | Ran 14 tests, `OK` (incl. direct `linux/run.sh --print-env` defaults, env override, linux.env override, env > linux.env) |
| `python3 -I scripts/tests/test_larp_run.py` | Ran 66 tests, `OK` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all `OK` (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 3m 00s`, 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished dev profile ... in 24.94s`, 0 warnings |

**Not verified here:** no Windows test binary was run (owed to the Wine gate), and no Rust source
changed so no new Windows tests are owed; no game run was performed, so the combined default
configuration (all three on at once, `T30-25`) is still the orchestrator's run. The single-switch
arms `dense-fasts-1`, `dense-fed-1` and `dense-ahead-1` are the measurement basis recorded above.
