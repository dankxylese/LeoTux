# Lane s30-small-max — raise the fed-heap coalescer's `SMALL_MAX` behind a switch (T30-7 / C-1)

Branch `lane/s30-small-max`, worktree `worktrees/s30-small-max`, cut at master `9e92e2fe`.
Item T30-7 / C-1 of the 30 fps plan (`docs/knowledge-base/TODO.md`): the per-copy-floor dig's
(`../run-dirs/fleet/2026-12-17-per-copy-floor-dig.md`) cheapest sound change — put the
small-write coalescer's ceiling behind a documented switch so a same-route arm can raise it
without changing master's default behaviour.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register,
the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any
file here or in the diff. `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before every cargo command below. `crates/larp-shader` and `shader_cache.rs` are untouched.

## 1. What changed

- **Switch:** `LARP_HEAP_SMALL_MAX` (`crates/larp-gpu/src/heapfeed.rs`), a decimal byte count
  read once: `0..=MAX_SPAN_BYTES` (262,144). Unset, empty, junk or a larger value keeps master's
  `SMALL_MAX = 4096`; `0` buffers nothing (same direct path as `LARP_HEAP_COALESCE=0`). A value
  that differs from 4,096 logs one INFO line at start, so the arm is legible in the log.
- **Decision:** `Feed::queue` now asks `buffers_small(byte_len, coalesce_on(), small_max())`; the
  predicate is unchanged apart from the ceiling (`coalesce && byte_len <= ceiling`). The small
  path still snapshots into `scratch`, bridges gaps `<= COALESCE_GAP` (512 B) only outside
  `cards_own` and with a nonzero `gap_budget` (0 while the check holds the model), caps spans at
  256 KiB and bridged gaps at 512 KiB, and flushes on the unchanged 4 MiB `SCRATCH_CAP` /
  8,192-write `MAX_PENDING_WRITES`. A raised ceiling only admits medium ranges to those rules;
  larger ranges stay one direct staging cut.
- **Warm manifest (S28 guard):** `LARP_HEAP_SMALL_MAX` joined `RUNTIME_ONLY` beside
  `LARP_HEAP_COALESCE`/`LARP_HEAP_LINE` (it moves heap-copy staging, not a pipeline description)
  and `CODE_READS` in sorted position (`crates/larp-gpu/src/pipeline/manifest.rs`).
- **Docs:** new row in `docs/environment-variables.md` beside `LARP_HEAP_COALESCE`, whose row now
  points at the ceiling switch for the default 4 KiB wording.
- **Tests (`coalesce_tests` in `heapfeed.rs`):** four tests pin the default 4,096 cliff and parse
  fallbacks (off arm), that a 16 KiB medium range is buffered only with the raised ceiling, that
  medium writes still honour the gap / check-zero-gap / `cards_own` / 256 KiB span rules, and that
  the 4 MiB scratch cap flushes medium writes in order with the exact cap boundary.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `73af82fb` | `test(larp-gpu): pin the fed-heap small-write ceiling and its raised arm tests (T30-7)` | 1 file (`crates/larp-gpu/src/heapfeed.rs`), **146 insertions(+)** |
| `8f3324ff` | `feat(larp-gpu): put the fed-heap small-write ceiling behind LARP_HEAP_SMALL_MAX (T30-7)` | 3 files, **43 insertions(+), 4 deletions(-)** — `heapfeed.rs` 42 changed, `manifest.rs` 2 insertions, `docs/environment-variables.md` 3 changed |
| this file's commit | `docs(knowledge-base): the record for lane s30-small-max` | 1 file, this record |

## 3. The RED, measured

`larp-gpu` has no host build (its tests are Windows binaries a lane may not run), so the RED was
measured the way lane s28 measured its guard: a host `rustc --test` probe built **by text** from
`73af82fb:crates/larp-gpu/src/heapfeed.rs`, slicing the pure items (`SMALL_MAX`..caps,
`SmallWrite`, `CoalescedBlock`, `pending_over_cap`, `gap_budget`, `intersects_sorted`,
`coalesce_spans_into`) and the four new tests. At the test-only commit:

```
$ rustc --edition 2021 --test probe_red.rs -o probe_red
error[E0425]: cannot find function `small_max_from` in this scope
error[E0425]: cannot find function `buffers_small` in this scope
error: aborting due to 27 previous errors
exit 1
```

The same probe built from `8f3324ff` (helpers present) runs the four tests on the host:

```
$ ./probe --test-threads=1
test coalesce_tests::medium_writes_bridge_only_within_the_gap_span_and_cards_own_rules ... ok
test coalesce_tests::scratch_cap_flushes_medium_writes_in_order ... ok
test coalesce_tests::the_default_ceiling_keeps_masters_four_kilobyte_cliff ... ok
test coalesce_tests::the_raised_ceiling_buffers_a_medium_range_that_was_one_direct_cut ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### Mutations run in scratch (each test killable)

One mutation at a time on the extracted probe; `KILLED by` names the test(s) that failed:

| mutation | result |
|---|---|
| decision reverted to `byte_len <= SMALL_MAX` | KILLED by `scratch_cap_flushes_medium_writes_in_order`, `the_raised_ceiling_buffers_a_medium_range_that_was_one_direct_cut` |
| decision boundary `<=` → `<` | KILLED by `the_default_ceiling_keeps_masters_four_kilobyte_cliff`, `the_raised_ceiling_buffers_a_medium_range_that_was_one_direct_cut` |
| `small_max_from` ignores its input (always `SMALL_MAX`) | KILLED by `scratch_cap_flushes_medium_writes_in_order`, `the_raised_ceiling_buffers_a_medium_range_that_was_one_direct_cut` |
| `small_max_from` drops the `<= MAX_SPAN_BYTES` filter | KILLED by `the_default_ceiling_keeps_masters_four_kilobyte_cliff` |
| gap rule check removed (`gap <= max_gap`) | KILLED by `medium_writes_bridge_only_within_the_gap_span_and_cards_own_rules`, `scratch_cap_flushes_medium_writes_in_order` |
| span rule check removed (`w_end - last.start <= max_span`) | KILLED by `medium_writes_bridge_only_within_the_gap_span_and_cards_own_rules` |
| `cards_own` intersection check bypassed | KILLED by `medium_writes_bridge_only_within_the_gap_span_and_cards_own_rules` |
| `gap_budget` ignores the check | KILLED by `medium_writes_bridge_only_within_the_gap_span_and_cards_own_rules` |
| `pending_over_cap` ignores `SCRATCH_CAP` | KILLED by `scratch_cap_flushes_medium_writes_in_order` |
| `SCRATCH_CAP` boundary `>` → `>=` | KILLED by `scratch_cap_flushes_medium_writes_in_order` |

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit
active:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | cold `Finished dev profile [unoptimized + debuginfo] target(s) in 2m 47s`; rerun on the final tree `Finished ... in 0.52s`; `grep -in warning` on the captured log: none |
| same with `--features diagnostics` | `Finished dev profile [unoptimized + debuginfo] target(s) in 24.23s`; `grep -in warning`: none |
| host `rustc --test` probe of the pure coalescer + the four new tests | 4 passed, 0 failed (above) |
| host `cargo test` of pure crates | none run — no pure crate was touched; `larp-gpu` is not host-buildable |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 11) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check (python over `manifest.rs`) | `CODE_READS` 235 names, sorted and repeat-free, contains `LARP_HEAP_SMALL_MAX`; `RUNTIME_ONLY` 219 names, contains it, no duplicates |

**Not verified here (owed to the Wine gate):** the four new Windows test binaries themselves
(`cargo test -p larp-gpu` under Wine) including the manifest guard tests
`every_switch_the_crates_read_is_classified` / `the_code_side_list_names_the_known_reads`; the
host probe proves the pure logic and the classification was checked by text, not compiled into
that binary.

## 5. The same-route A/B that would accept it

One route, two runs back to back, identical launcher settings and scene window, differing only
in the switch (the default arm needs nothing exported):

- **baseline:** `LARP_HEAP_SMALL_MAX` unset (4,096 B, master's behaviour);
- **arm:** `LARP_HEAP_SMALL_MAX=65536` (64 KiB; optionally a 16,384 B arm to find the knee);
- optionally a diagnostic pair with `LARP_FEED_CHECK=1` (sampled check, gaps disabled by design)
  to see `0 differing` on both arms — the check is a correctness gate, not the performance arm.

Read the same window's lines on both arms (`LARP_CARD_TIMES=1` for the copy-queue/lie lines and
`LARP_READ_COST=1` for the per-`Event` fed-heap line the dig asks for):

- **copies:** fed-heap copies sent/frame and the per-`Event` queued copies (expected to fall for
  the medium announcement classes; the lie line's blocks figure alongside);
- **emit ms:** submitzones `small_send / copies / emit` (and `/emit` per emitted copy), against
  the same frame count/draw window — the dig's ceiling is `/emit` itself;
- **gap bytes:** fed-heap MB sent against the announced payload from the `LARP_READ_COST` line
  (or `block span − payload`), to confirm the raised ceiling did not buy copies with runaway
  bridge reads; the 512 B gap / 256 KiB span / 512 KiB bridged-gap rules bound it;
- **no fault:** no device-removed/`0x887A0005`/fault lines, frame times not regressed by the
  doubled CPU copy of buffered medium ranges (title→scratch at announcement, scratch→staging at
  flush), and the sampled `LARP_FEED_CHECK` pair reading `0 differing`.

Accept if the arm lowers fed-heap copies and `/emit` ms on the same route with bounded gap bytes
and no fault or check difference; reject (or try 16,384 B) if the extra CPU copy/cap flushes cost
more than the driver calls saved.
