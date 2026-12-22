# Lane s35-meshexact-fix — the exact lowering's count plan fails closed on non-uniform counts

Branch `lane/s35-meshexact-fix`, worktree `worktrees/s35-meshexact-fix`, base
master `604aed13`. Brief: `run-dirs/fleet/s35/s35-meshexact-fix-brief.md`;
findings `run-dirs/fleet/s35/s35-meshexact-fix-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no `play.sh` /
`linux/run.sh`. No game data, no keys. `crates/larp-shader/src/**/*.rs` edited
by hand only (no rustfmt run). Nothing merged or pushed.

## 1. The defect

s33 ported larp-amd `5414ec2`'s `LARP_MESH_EXACT` lowering (`emit/meshexact.rs`,
`emit/meshcounts.rs`, the `lower.rs` hooks) verbatim; s34 added the host
`meshreport` binder. `s34-meshexact-1` (1067d0bf): binder fires (`slot=4`),
`mesh exact (LARP_MESH_EXACT=1): mesh programs lowered this run 6694: exact
6694 (100.0 %), fallback 0 []`, and the owner saw **one black texture at the
end of the run**; the switch-off run (`s34-default-1`) was clean.

The port is byte-equal to upstream (`diff` of `meshcounts.rs` and the hooks is
empty apart from doc comments and one `super::super::` path; `meshexact.rs`
differs only in the mode/binder code), and upstream never changed it
(`larp-amd` `5414ec2` is the only commit on those files to `b6f89491`; vodka's
`meshcounts.rs`/`meshexact.rs` are unchanged from `0585b40` to `origin/main`).
So nothing was dropped in the port. What the simple plan never checks — and
what larp main's own mesh-count lowering (`find_mesh_alloc` /
`value_is_group_uniform` / `lds_slot`) exists to check or work around — is
**group-uniformity of the two count values**:

- `plan()` accepts `m0 = vertices | primitives << 12` built through `s_mov`,
  `s_or_b32` and one `s_lshl_b32 12`, counting on the values being made in the
  request block's dominator `D`, and never asks whether the two values are the
  same number in every lane.
- The title's count cone ends in `v_cndmask_b32` -> `v_readfirstlane_b32` (the
  Xbox DXC `(1, 1)` oob substitution). A mesh program in this tree never sets
  `exchange` (`Lower::new` builds it only for `StageIo::Cs`), so
  `v_readfirstlane_b32` lowers to the generic `first_lane` ->
  `waveReadLaneFirst` over the **host** wave (32 lanes), while the program
  computes its flat thread id as console wave64 (`wave << 6 | lane`, from
  `MergedWaveInfo` at s3). A 128-thread console wave64 group is four host
  waves of 32: host waves 1 and 3 read their own lane 0 (thread 32 / thread 96)
  where the console's wave-0 scalar is thread 0's value.
- The exact (`Live`) path then uses `i32_of(vertices)` / `i32_of(primitives)`
  in every lane at `D`'s exit for `setMeshOutputCounts(v, p)` — DXIL wants one
  call with the same arguments in every thread of the group — and for the
  vertex/primitive write guards, the pre-cull (`index < p`) and the primitive
  cull (`index >= v`). A count cone that touches a per-lane value (larp main's
  "instanced meshlets reading thread-0's `waveReadLaneFirst`" shape) therefore
  makes the call and the culls disagree with the console for that one program:
  a wrong or empty mesh, which fits one black texture / one missing piece late
  in the run with 6694/6694 "exact" and the switch-off clean.

Upstream evidence for the hazard: larp main (`crates/larp-shader/src/emit/lower.rs`)
only takes dynamic counts without a broadcast when `value_is_group_uniform`
proves the cone group-uniform; a non-uniform cone gets a thread-0 broadcast
through 2 LDS dwords + a group barrier (`lds_slot`, "e.g. instanced meshlets
reading thread-0's `waveReadLaneFirst`"); its
`m1_dynamic_deferred_mesh_alloc_and_fallback` asserts a `MergedWaveInfo` count
is rejected, and `m1_mesh_alloc_oob_phase_b_and_lds_broadcast` reconstructs this
title's mesh program (wave64, 128 threads, maxima 128x128, `v_cndmask_b32` ->
`v_readfirstlane_b32` oob idiom, `tid == 0` guarded allocation block, culled
fallback export) in a uniform and a `flat`-derived variant.

## 2. Commits

| commit | subject | files (from `git show --stat`) |
|---|---|---|
| `80d10040` | `test(shader): exact mesh count plan fails closed on a lane-derived count cone` | `crates/larp-shader/src/emit/mesh_exact_tests.rs` +260, `crates/larp-shader/src/emit/mod.rs` +3 (263 insertions) |
| `52b54624` | `fix(shader): LARP_MESH_EXACT count plan fails closed unless the counts are group-uniform` | `crates/larp-shader/src/emit/lower.rs` +9/-1, `crates/larp-shader/src/emit/mesh_exact_tests.rs` +89, `crates/larp-shader/src/emit/meshexact.rs` +240/-4, `docs/environment-variables.md` +1/-1 (4 files, 339 insertions, 6 deletions) |
| `50f4cddb` | `docs(knowledge-base): lane s35-meshexact-fix record — exact count plan fails closed on non-uniform counts` | `docs/knowledge-base/logs/2026-12-22-lane-s35-meshexact-fix.md` +184 (1 file, 184 insertions) |
| `c662d7c6` | `docs(knowledge-base): lane s35 record — note the translator source digest rekey` | `docs/knowledge-base/logs/2026-12-22-lane-s35-meshexact-fix.md` +3/-1 (1 file, 3 insertions, 1 deletion) |

## 3. What changed

- `crates/larp-shader/src/emit/mesh_exact_tests.rs` (new, `#[cfg(test)] mod
  mesh_exact_tests` in `emit/mod.rs`): host tests on the title's mesh program
  shape (`title_mesh(false)` = the canonical uniform cone; `title_mesh(true)` =
  `v_readfirstlane(v0 + s8)`, the multi-instance shape) and a simple wave32
  shape (`simple_mesh`), with `lower::lower` under
  `meshexact::with_mode(MeshExact::Live, ..)` and `shader::recording`:
  - `the_title_mesh_program_keeps_the_exact_call`: the uniform cone stays
    `exact`, and the `setMeshOutputCounts` call follows the program's own
    `waveReadLaneFirst` (the exact call is at `D`'s exit, not the prologue).
  - `a_mesh_program_whose_counts_depend_on_the_lane_keeps_the_maxima_form`:
    the lane-derived cone is `counts not uniform`, no plan, and the call
    precedes the program's read (the maxima prologue).
  - `user_data_counts_are_exact_and_a_merged_wave_info_count_is_not`:
    user-data counts stay `exact`; a count taken from `s3` (`MergedWaveInfo`)
    is `counts not uniform`.
- `crates/larp-shader/src/emit/meshexact.rs`:
  - `Uniformity` (params, inputs, `Structured::masks`, `highs`, `bools`,
    `guards`), `counts_uniform` + `UniformityCheck`: proves the two count
    values the same number in every lane. Proven: constants, user data
    (`res.params`), hardware inputs `GroupId`/`MeshGroup`, unguarded `Fields::Sop`
    over uniform scalar reads (rejecting `s_getreg_b32`/`s_memtime`/
    `s_memrealtime`/`s_getpc_b64`, vccz/execz operands, VGPR/EXEC/VCC/parked
    reads), `v_readfirstlane_b32`/`v_readlane_b32`/`v_mov_b32` of a uniform
    value, `v_cndmask_b32` over two uniform values whose mask operand's lane
    bit is group-uniform (`Structured::masks` + `Bools::support` with only
    `Atom::Uniform` atoms and whole-mask constants). Never: a lane mask or high
    dword as a number, any other live-in (`MergedWaveInfo`, EXEC, undefined),
    a join, a guarded write, VALU lane ops, or a memory load (conservative).
  - `plan()` takes `&Uniformity` and returns `Err("counts not uniform")` when
    the proof fails, before `Ok(Plan)`; the class is tallied like every other
    fallback reason and printed in the summary's fallback list and the
    `MESH-COUNTS` report lines.
- `crates/larp-shader/src/emit/lower.rs`: builds the `Uniformity` from
  `fixed.params`, `x.io.inputs`, `x.st.{masks,highs,bools,guards}` and passes
  it to `plan`.
- `docs/environment-variables.md`: the `LARP_MESH_EXACT` row names
  `counts not uniform` in the plan's condition list and states the uniformity
  rule and why (`setMeshOutputCounts` is per group; a mesh program never
  exchanges host waves here).
- The fail-safes stay: `Missing -> Off` (`mesh_report_binder`), the mode-name
  cache key, warn-once in the host meshreport binder. No emitted code changes
  for proven-uniform programs (the exact lowering of s34 is unchanged); no LDS
  or barrier added.

## 4. Measured RED

Host (`cargo test --locked -p larp-shader --lib`), at `80d10040` with the
production change stashed:

- `a_mesh_program_whose_counts_depend_on_the_lane_keeps_the_maxima_form`:
  `left: Some("exact") right: Some("counts not uniform")` (at commit `80d10040`).
- `user_data_counts_are_exact_and_a_merged_wave_info_count_is_not`:
  the same mismatch message (same run, before `52b54624`): `Some("exact")`
  where the test wants `Some("counts not uniform")`.
- `the_title_mesh_program_keeps_the_exact_call`: added in `52b54624`; it passes
  before and after (the title's uniform cone must stay exact; its RED at
  `80d10040`'s production code is the recorded `Some("exact")` vs
  `Some("counts not uniform")` of the two tests above).

After `52b54624`: 3 passed.

## 5. Gates (in the worktree)

Host pure-crate tests (Linux, toolchain 1.98.1):

- `cargo test --locked -p larp-shader --lib`: **166 passed, 0 failed, 4
  ignored** (163 s34 + 3 new).
- `cargo test --locked -p larp-core --lib`: **116 passed, 0 failed**.

Windows cross checks (env as AGENTS.md / the common brief; `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`, `CARGO_BUILD_JOBS=1`, `nice -n
19`):

- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: exit
  0, 0 errors, 0 warnings (Finished in 2m 53s).
- the same arm with `--features diagnostics`: exit 0, 0 errors, 0 warnings
  (Finished in 29.83s).
- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`:
  exit 0, 0 errors, 0 warnings (Finished in 1m 02s).
- the larp-gpu arm plus `--features diagnostics`: exit 0, 0 errors, 0 warnings
  (Finished in 39.88s).

Docs and no-game-data checks: `for t in tests/test_*.py; do python3 -I "$t";
done` — all 11 files exit 0 (check_no_game_data 8 tests, cli_flags 4, design_rows
4, links 7, list_items 3, pr_template 2, repeated_lines 2, repo_paths 3,
table_ids 2, table_rows 2, run_log 14); `python3 -I
scripts/check_no_game_data.py` exit 0.

Not run (owed to the orchestrator): the Wine gate (not needed for these host
tests; the changed `larp-gpu`/`larp` code is none, the checks are compile
only), and the **`LARP_MESH_EXACT=1` re-run** (visual + frame): the log line to
read is `mesh exact (LARP_MESH_EXACT=1): mesh programs lowered this run N:
exact E, fallback F [counts not uniform=K ...]`. `K > 0` confirms the shape
was in the title and those programs now keep the maxima form; `K == 0` with the
black texture still present falsifies this hypothesis (then the next read is
`LARP_MESH_EXACT=verify` / `report` for the per-program classes, or a report
buffer compare, and the switch stays off). `larp-shader` sources changed, so
the shader cache's translator source digest changes and the first launch on
this branch re-translates once (warm cache kept).

## 6. Open questions

- The non-uniform-cone programs keep the maxima form (safe, no speed-up).
  larp main's stronger form — proving uniformity or broadcasting thread 0's
  `(out_v, out_p)` through 2 LDS dwords + a group barrier, as `lds_slot` —
  is the follow-up if the next run's `fallback ... [counts not uniform=K]`
  shows programs affected and worth keeping exact.
- The prover refuses scalar memory loads (`s_load_*`/`s_buffer_load_*`) and
  phis conservatively; if a future run's tally shows those cones, they can be
  added (larp main accepts scalar loads with uniform address operands).
- The one black texture in `s34-meshexact-1` is attributed by the run's
  evidence to the exact lowering, not proven to be a non-uniform cone: the
  s34 log has no per-program classes beyond the summary, and no program shape
  beyond the larp/main reconstruction is in this repo. The fail-safe above is
  silent (maxima form) where before it would take a non-uniform count; the
  summary's fallback list is the witness for the next run.
