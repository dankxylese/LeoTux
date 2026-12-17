# Lane scout-vodka — the fork since `ad61e45`: three picks, and the triage of 85 commits

Branch `scout/vodka`, worktree `worktrees/scout-vodka`, cut from master **`9c482dde`** (the sixteen-lane
batch with s13 reverted). Brief: fetch `skuza-oss/vodka` (read-only clone at `../vodka`), read
`ad61e45..origin/HEAD`, triage every item as *port now / port later / read-only idea / not for us*, port
the small ones one commit at a time with provenance, and write the scout report.

Nothing launched, no Windows test binary built or run, no game data, shader dump or disassembly read or
written. `AGENTS.md`, `TODO.md`, the work register and the run tracker are untouched. Nothing merged,
pushed or rewritten; the main checkout was not touched.

**Outcome: three picks (5 commits — the data pick's test was ported after it, see §5 — one RED measured
in-lane and one by mutation), eleven items left `port later` with their reading, five read-only ideas,
the rest closed as not-for-us in the areas the report's §6 names. Report:
`../upstream-checks/2026-12-15-scout-vodka.md` (paths here are from the repository root, as the register's
are).**


## 1. The range

`git -C ../vodka fetch --all` moved `main` `ad61e45` → **`bd9b7c2`** (2026-12-14) and added tags
`v0.7.1`, `v0.7.2`, `v0.7.3`. **85 commits, 417 files, +106,107 / −22,529**, and the churn is three
release squashes (`0585b40`, `60e4ffd`, `8ae22b0`) carrying **99,306 of the 128,636 changed lines, 77 %**
(44,919 + 41,058 + 13,329). Files by area: `launcher/`
162, `crates/` 186, `shaders/replace/` 24, `apps/` 11, `linux/` 11, `scripts/` 10. The two largest single
files are `crates/larp-shader/src/emit/lower.rs` (+11,306 lines touched) and `emit/bitcode/opt.rs`
(+7,307) — the first is this week's in-flight lane's file and the second is an optimizer upstream rewrote
to 19,308 lines at `bd9b7c2`, where ours is 1,874, so neither could be ported even if it were wanted. Four
of the range's merges carry the items the report triages: `0439dc8` (#1634, `LARP_COPY_SLAB`), `0673050`
(#1158, the branch fold), `1261f8f` (#1161, the glass gate), `1891845` (#1159, the classifier tile flags).

**The shader cache is not re-keyed wholesale by this branch.** No file of the translator's identity
(`crates/larp-shader/src/lib.rs`'s `sources()`) and no `shader_cache.rs` changes: the branch touches
`crates/larp-core/src/logging.rs`, `crates/larp-gpu/src/ownedslab.rs`,
`crates/larp-gpu/src/pipeline/manifest.rs`, `docs/environment-variables.md`, and adds data entries to
`crates/larp-shader/src/emit/by_hash/code.rs` (with `fog_tile_bounds.rs`) and the test that decodes them
(`crates/larp-shader/tests/fog_tile_bounds.rs`, §5). `emit/by_hash/*.rs` and
`emit/sites/table.rs` are deliberately outside `sources()` (`lib.rs:44-56`) and keyed per program instead
(`emit::rules_for`): those entries change the key of the two programs they name and of no other.

## 2. The commits

| # | commit | what | files |
|---|---|---|---|
| 1 | `a9d0c2f6` | `test(larp-core)`: the log's file mirror, asserted against the file it writes (RED) | `logging.rs` |
| 2 | `b5afc975` | `feat(larp-core)`: `LARP_LOG_FILE` mirrors the run's events to a file of its own | `logging.rs`, `docs/environment-variables.md` |
| 3 | `e81f8ccc` | `feat(larp-gpu)`: `LARP_COPY_SLAB`, the owned-copy slabs' arm | `ownedslab.rs`, `manifest.rs`, `docs/environment-variables.md` |
| 4 | `54608da7` | `feat(larp-shader)`: the water resolve's and the fog bounds' code rewrites, data only | `by_hash/code.rs`, `by_hash/fog_tile_bounds.rs` |
| 5 | `e1b08d26` | `docs(knowledge-base)`: the scout-vodka record — the range, the triage, the two picks and their gates | this log |
| 6 | `d41f038d` | `docs`: the record's corrections — the by_hash class, the cost model, the gate, the four figures | this log, `docs/environment-variables.md` |
| 7 | `142a8e3f` | `test(larp-shader)`: the fog guard's masks, decoded and run on synthetic grids | `crates/larp-shader/tests/fog_tile_bounds.rs` |
| 8 | `43a40cab` | `docs`: the record's four corrections — the test, the 77 %, the line, the nine | this log |
| 9 | `dbd65ffe` | `docs`: §5 names the test in what landed, so the record's account of the pick matches the branch | this log |
| 10 | `98650291` | `docs`: the job table names the commit that names the test | this log |
| 11 | this commit | `docs`: the fork's `reflection_tests.rs:96` (not `:91`), the early exit said as *exercised*, the `include!` said to cover the words only, and this table completed | this log; the report, outside the tree |

Ten commits before this one: rows 1–4 and 7 are the three picks (the fog guard's test was ported onto the
data pick after it), row 5 is the record, and rows 6, 8, 9 and 10 are docs; row 11 is this commit. Each
carries its provenance in the body: `Adapted from vodka <hash> (…, #<pr>)`, or `Ported from` where the
commit is that file's rather than an adaptation of it (the test, row 7).

## 3. Pick 1 — `LARP_LOG_FILE` (`60e4ffd`, v0.7.2, #1890 @YusufDemirtasGit)

**Why it earned it.** The name was already in this tree and read nowhere: `RUNTIME_ONLY`'s prefix list
covers `LARP_LOG_`, and the manifest's own test names `LARP_LOG_FILE` among the names that must not
invalidate the manifest — so the tree had decided where the switch belongs and never wrote the reader. It
is small (69 lines with its tests), it is in `larp-core` (a pure crate: the one place the host gate can
prove it), and it answers a real failure of our own environment: `linux/run.sh` captures the console to
`LARP_LINUX_LOG`, but a start outside the harness (`wine larp.exe run …`, which the env doc documents as
a supported path) leaves no file at all, and a wrapper that eats the console leaves none either.

**What landed.** `init` reads `LARP_LOG_FILE` and hands it to `subscriber(filter, path)`, which adds a
second `fmt` layer under the same `CAP`, the same `EnvFilter`, target names, no ANSI, through a
`Mutex<File>` that `File::create` truncated. The path is checked before it is trusted: absolute, outside
every source tree (`policy::ensure_outside_repo` — the same guard every other game-derived output passes),
non-empty, not a directory. Any refusal prints one stderr line and leaves a subscriber whose console layer
is untouched, so **the switch can never take the log away**: an arm whose log is empty because of its own
instrument is a void arm, and this one cannot be.

**What deviates from upstream.** Upstream's `File::create` calls sit in the layer's own module and its test
uses a `crate::Scratch` helper this tree does not have; the tests here use the temp-dir naming
`config.rs`'s tests already use (`larp-core-logging-<name>-<pid>`). The refusal's message is ours, in this
tree's voice (subject first, then what happened — `logging: cannot open …; the console keeps the run's
log`). Nothing else differs.

**The RED, measured.** The test was committed alone, against a `subscriber` that took the destination and
ignored it, with `init` passing `None`:

```
---- logging::tests::the_named_file_mirrors_the_filtered_events_of_the_run stdout ----
thread '…' panicked at crates/larp-core/src/logging.rs:111:9: "previous run"
test result: FAILED. 1 passed; 1 failed
```

That is the predicted failure: the file still holds the *previous* run's line, so the mirror is proven
absent rather than merely unimplemented. The second test (stderr keeps the level for every refused
destination) passes before and after by construction in its first half and cannot fail in the RED, so it
is asserted with the code it covers — said here rather than dressed up as a second RED.

## 4. Pick 2 — `LARP_COPY_SLAB` (`11a5c0c`, #1634)

**Why it earned it.** `ownedslab::place` puts each owned copy of the title's GPU-owned memory in a range
of a 16 MiB heap that stays, instead of a committed buffer each — the module's own doc records what it
replaced: a kernel call of 1–3 ms on an RTX 5060, on the title's render thread, 210 in one frame reset,
2,320 at the world's entry. This tree carries the mechanism and no way to turn it off, so it is a
mechanism we cannot A/B. Upstream's gate is nine lines.


**What landed, and the half that matters.** `place` returns `None` when the switch is off; unset is on, so
**no run changes unless it sets the switch**. The second half is `LARP_COPY_SLAB` joining `RUNTIME_ONLY`:
without it, the first A/B of the new switch would have re-described every pipeline and thrown the warm
manifest away — the S20 defect (62,335 pipelines described again, 506 ms → 4,594 ms at the entry) paid
again for the sake of adding a switch. The manifest's `the_environment_leaves_out_runtime_knobs` now
carries the name, and the doc row says what the arm is.

**No new test, and why.** The switch is one early return over `perf_flags::flag_on`, whose words and
parse are already tested (`unset_or_other_values_leave_the_optimization_on`,
`zero_or_off_turn_it_off_even_with_spaces`). A test of the *arm* would have to fake an environment this
process reads once in a `OnceLock`, which is a test of `std`, not of the slab. The arm's evidence is its
log line at start (`perf: owned-copy slab heaps (LARP_COPY_SLAB)`, with `on`), which is the tree's own
rule — an arm whose switch cannot be read in the log is void.

**What deviates from upstream.** Upstream gates `place` for a pool it later split by queue type; this tree
has one pool (`SLABS`) and one caller (`shadow.rs`), so the gate covers the whole mechanism here. Their
commit message calls it an opt-out for "owned-copy slab placement"; the wording here follows the module.

## 5. Pick 3 — the `by_hash` code rewrites (`bd9b7c2`'s `emit/by_hash/code.rs`)

**Why it earned it.** Two programs' stretches of title code, data only: five for
`CS_TemporalResolve2_Water` (`9a33a94e28209a2f`) — the same code vodka calls `PoolBoyVI` — and four for
`CS_GenerateRayCoords` (`022eb4531da1421b`), the atmospheric fog classifier's tile-list bounds guard. The
water ones fix the half-resolution dispatch, the 0.5 scale a skipped reconstruction must not apply, and a
one-store/four-store join whose extra stores race at full resolution; the fog one stops a padded lane past
the visible grid from taking a list slot away from a valid fog tile. These are rendering-correctness
rewrites of the kind this tree's `CODE` table exists for, and they cost a table entry each.

**What landed.** Entries in `emit/by_hash/code.rs` (+141) and one new data file, `by_hash/fog_tile_bounds.rs`
(7 lines), then the test that decodes them, `crates/larp-shader/tests/fog_tile_bounds.rs` (178 lines). No
code changed: `emit/by_hash.rs`'s `code_rules` already reads the table, keys each program on
its code's length and FNV, and spells the stretch out word by word. Both are `every_host`, so they hold on
this AMD host as well as the fork's.

**Does this tree translate those shaders?** No table here names either program, and the branch does not
claim it. What the record holds is the family — `VS_WaterResolveTiled_Variant` in `CODE`,
`CS_TemporalResolve2_Opaque_FrameStatistics` in `idle_lds_reads` and `indirect.rs` — and the same title
build in both trees (`b99f876b74d4a77f`, 1.0.2.1), which is the one our tables were made against.

**Why it does not re-key the cache, and what that says about §5.1.** `emit/by_hash/*.rs` is deliberately
outside `crate::sources()` (`crates/larp-shader/src/lib.rs:44-56`); `emit::rules_for` builds each program's
key from the rules that apply to it, so these entries change the key of the two programs they name and no
other translation's. A **source** file in that crate (the branch fold's `opt.rs`, §5.1 of the report) is in
`sources()` and does re-key everything: the report said "every file under `crates/larp-shader/src/` is
hashed into the key", which is false and misstates this very cost model — corrected there.

**What deviates from upstream.** Upstream ships the same data inside a larger v0.7.2/v0.7.3 by_hash rework
(`WATER_TAPS` and `SUN_TILE_PACK` A/B arms, the `OptProfile` mechanism, a water ray-ID lowering in
`lower.rs`) — those are §4.7–§4.10 of the report, left `port later` with reasons; only the unconditional
`Code` data is here.

**The test, ported, and what it proves.** The earlier draft of this record said the entries were values
and that the one thing they carry could not be checked on the host. That was wrong for the fog: the guard
is three words, so they can be decoded and run. `crates/larp-shader/tests/fog_tile_bounds.rs` (3 tests) is
vodka `0585b40`'s same-named file, kept case for case and run on this tree's `gfx10::decode` on a
synthetic program. It asserts the decode (two `v_cmpx_gt_u32` masks, `s12 > v0` = width > x then
`s13 > v5` = height > y, and one `s_cbranch_execz` exiting before the atomic and the store — the mapping
the rewrite depends on, read out of the encoding rather than trusted from the comment); then that mapping
as an EXEC mask over every 2x2 group of grids {1, 2, 159, 160, 161} on a side with one padded group
included, at every class split {0, 1, 2, n−1, n, n+1} — each visible tile in exactly one list exactly
once, and no padded tile taking a slot; that `u32::MAX` (−1) and `1<<31` (INT_MIN) never pass a bound
and that the bound's sign bit is the lane's limit; and that the largest D3D12 grid (16384 texels = 2048
tiles a side) keeps both lists inside a signed 32-bit stride (last index 8,388,607).
**The RED is a mutation RED, and that is the honest label**: the entries were committed before the test
(`54608da7`), so nothing failed first. Changing the width register `s12`→`s13`
fails 2 of 3; deleting the exit branch fails all 3 (the decode yields 3 instructions, not 5); both
mutations were reverted, the guard is `git diff`-clean.

**The early exit is exercised, not asserted.** A wholly padded group is in the grids, so the model's
early exit runs on it, but nothing asserts the outcome: `append_lanes` returns `None` when no lane survives,
and returning `None` and returning an all-false grid are the same value to the grid's checks — every
visible tile in exactly one list, no padded tile in one, nothing missing — so an all-false mask would
pass them too, and production pads with `s_nop` rather than erroring, so an all-false group is a shape
no caller sees. What proves the branch exists and sits before the atomic and the store is the **decode
assertion** (one `s_cbranch_execz`, its offset the guard's own length), not the grid.

**What the `include!` shares, and what the test pins by hand.** `include!`ing
`../src/emit/by_hash/fog_tile_bounds.rs` makes the three words the table's own, so an edit to the guard
cannot leave the test decoding a stale copy — **but only the words**: `from: 0x750` and `to: 0x75c` in
the `CODE` entry, and the `0x7b4` branch target, are literals in the test (`bounds_compares`'s
`end = 0x7b4 - 0x750`), so an entry moved to another offset, or a branch re-targeted, would not be caught.

**What the test does not cover, in either tree.** `replace_code` and `code_key` themselves. This tree's
only test in `emit/by_hash.rs` is `tables_name_each_program_once` — that no table names a program twice,
`CODE` excluded because it legitimately holds several stretches of one program — so nothing exercises the
splice or the FNV here; the fork's `crates/larp-shader/src/emit/by_hash/reflection_tests.rs:96` calls
`replace_code` on the zero buffer `vec![0; len]` built at `:94`, and `:97` asserts it is left alone — a
negative only. The call sites are `crates/larp-shader/src/native.rs:175` and
`apps/larp/src/shader.rs:132`. The five water stretches have no test at all: their claim
(half-resolution dispatch, no 0.5 scale after a skip, the join's stores) is reachable only in a run of
the title.

## 6. The rest of the triage

The full table, item by item, with reasons, is §2 of the report. In counts: **3 ported** (two mechanisms,
one data pick), **11 port later** (adaptive mip limits; the dstorage overflow burst workers;
`LARP_DSTORAGE_PRIORITY=match`; the fence-wait CPU totals; the async mip placement worker;
`LARP_TEXTURE_AT_CACHE`; and the five `by_hash` items not taken — `OptProfile`, `WATER_TAPS`,
`SUN_TILE_PACK`, the water ray-ID lowering, the third shadow lane-pair route), **5 read-only ideas** (the
branch-condition fold, which does not apply to our 1,874-line optimizer; R32_UINT classifier flags, which
we already take unconditionally; the cache-publication test technique; two analysis scripts), and the rest
not for us in the report's eleven areas (§6.1–§6.11: launcher/i18n 162 files; NVIDIA-only graphics;
`amdxc64`-specific gates; their shader-replacement packs and the promoted-bindings rewrite of `lower.rs`,
the in-flight lane's file; RT lifetime, barriers and the release paths; VRAM and heap policy; input;
`xmem`/`xasync` placeholders; one build's watchdog call site; a decompressor swap).


Two findings worth naming here because they save a future reader time:

- **#1873 (warm-manifest reuse when the frame cap or memory logging changes) is already answered here.**
  Both lists have `LARP_FRAME_RATE`; ours has `LARP_MEMORY_USED_MB` (which `host.rs` reads) where theirs
  has `LARP_MEM_LOG`, a switch this tree does not read. The lists are curated against different launchers:
  ours carries 60 names + 3 prefixes, 33 of them names theirs does not have (`LARP_DSTORAGE_SEEK_PENALTY`,
  `LARP_PASS_NAME`, `LARP_TEX_DEDUPE`, …), and theirs carries 105 we do not (`LARP_THIN_*`,
  `LARP_CAPTURE_*`, `LARP_REPLAY_*`, the DLSS/RT arms). Nothing to port.

- **The R32_UINT classifier default is already taken here, in the stronger form.** Our `by_hash` sets
  `uint_buffer` unconditionally on the same three program hashes, with no switch at all, where upstream
  kept a switch because of an RTX 5060. There is nothing to port, and the switch only becomes interesting
  if this tree is ever run on a non-AMD host.

## 7. Gates, and their results

All from the worktree root, at the branch's head: nothing but docs has landed since `142a8e3f`, the
test's commit (`sources()` does not hash a test file), and the two `cargo test` totals were re-run at
`98650291`; the other rows were run at `54608da7`, where the code changed, and at `d41f038d`:

| gate | result |
|---|---|
| `cargo test -p larp-core` (host, pure crate) | **96 passed, 0 failed, 0 ignored** — 94 at base; the two logging tests are this branch's |
| `cargo test -p larp-shader` (host, the crate pick 3 changes) | **56 passed, 0 failed, 4 ignored** (the four `#[ignore]` benchmarks), 4 integration binaries **6 passed**; this branch is why there are four and not three — §5's test is the three new ones |
| `cargo check --locked -p larp-shader --target x86_64-pc-windows-msvc --tests` | **exit 0**, no warnings, 28.36s — the new test compiles for the target as well as the host |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | clean (11 files, no failure) |
| `python3 -I scripts/check_no_game_data.py` | **exit 0** |
| `./play.sh --self-test` | `self-test: ok` |
| `python3 scripts/tests/test_larp_run.py` | `Ran 66 tests … OK` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, no warnings — with the AGENTS environment, `CARGO_BUILD_JOBS=2 nice -n 19`, no unit live when it started and none killed (1m 44s at `e81f8ccc`; 7.79s incremental at `54608da7`) |
| `… --tests --features diagnostics` (the second arm) | **exit 0**, no warnings (21.77s at `e81f8ccc`; 7.47s incremental) |

The first check's own tail, for the record:

```
    Compiling larp v0.1.0 (…/worktrees/scout-vodka/apps/larp)
    Checking larp-hle v0.1.0 (…/worktrees/scout-vodka/crates/larp-hle)
    Checking walkdir v2.5.1
    Checking clap v4.6.9
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 44s
```

## 8. What could not be verified

- **The Wine gate.** `larp-gpu`'s tests were compiled, never run — a lane may not run a Windows test
  binary. The gate is the **`pipeline::manifest` module**, not one test in it: the entry
  `LARP_COPY_SLAB` joined `RUNTIME_ONLY`, and three tests read that list —
  `two_configs_differing_only_by_a_launcher_knob_share_the_identity` (`manifest.rs:951-1000`, the
  identity-and-decode sweep that actually proves a launcher knob leaves the manifest's identity and its
  entries alone), `the_environment_leaves_out_runtime_knobs` (`:720`, the weakest of the three, and the
  one named here before), and `runtime_knobs_never_name_a_description_input` (`:756`, which holds the list
  against `DESCRIPTION_INPUTS`). Run the module, or all three by name:
  `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine cargo test --locked -p larp-gpu --lib --target
  x86_64-pc-windows-msvc -- --exact pipeline::manifest::tests::two_configs_differing_only_by_a_launcher_knob_share_the_identity
  pipeline::manifest::tests::the_environment_leaves_out_runtime_knobs
  pipeline::manifest::tests::runtime_knobs_never_name_a_description_input --test-threads=1` — or drop
  `--exact` and the names to run the whole `pipeline::manifest` module. Nothing in any of the three picks
  is behind `cfg(windows)` beyond that list, and no `larp-gpu` test exercises the slab arm itself.
- **Pick 2's arm, in a run.** Whether the slabs' arm is faster or slower here has not been measured; the
  lane only made it measurable. The figures in the doc row are `ownedslab`'s own doc (upstream's
  measurement), not ours.
- **Pick 3's water stretches.** The fog guard is now decoded and run on the host (§5); the five water
  stretches are not, and `replace_code`/`code_key` have no test in either tree — so what holds them is
  the table's provenance and a revert, not a check.
- **Pick 1's value under our own harness.** `linux/run.sh` already captures the console to
  `LARP_LINUX_LOG` and tails it, so on a launcher run the file is redundant; its value is the start
  outside the harness and the wrapper that eats the console. Whether the file layer costs anything
  measurable at `info` in a run (one open, one mutex per line) is not known and is not expected to be.
- **The `LARP_LOG_FILE` naming a *different* file from `LARP_LINUX_LOG`.** Left as a launcher decision
  (the layer truncates, `run.sh` appends: one file for both is a defect, not a default). Nothing in this
  branch exports it.

## 9. What a run must read

**Pick 2 (`LARP_COPY_SLAB=0` against the default).** The perf start line names the arm
(`perf: owned-copy slab heaps (LARP_COPY_SLAB)`); then the thing the mechanism was for: a frame reset and
the world's entry. `LARP_STALL_S=1` for the reset's stall (the change's own claim is 190–370 ms of it and
640 ms at the entry, upstream's figures, on an RTX 5060), the allocators line under `LARP_CARD_TIMES=1` for
where an open found its allocator, and the heap feed for the VRAM the heaps keep (never past twice the
copies alive plus 64 MiB). Off is the negative control; a steady-state frame difference is not expected and
would be this item's, not noise.

**Pick 1.** Nothing in the frame. The evidence is the file: the same lines, the same filter, in the file
the switch named, on a start whose console is gone.

**Pick 3.** Nothing on a counter either: the reading is the artifact each rewrite fixes — the water's edge
at half resolution and the sky's rectangles while panning past a bright sky — with `54608da7` reverted as
the negative control. Neither is reachable without the scene that shows it.

## 10. Left for a human

1. **The Wine gate: the `pipeline::manifest` module** (three tests read `RUNTIME_ONLY`, and
   `two_configs_differing_only_by_a_launcher_knob_share_the_identity` is the one that proves the claim),
   and, if it is wanted, the `linux/run.sh`/`play.sh` export of `LARP_LOG_FILE` to a file of its own beside
   `play.log`.
2. **The port-later queue.** `adaptive mip limits` (vodka `cac12de`, #1296) is the most finished
   mechanism left — 218 lines and six good tests — but it is inert without a detour of the title's
   `tex_mip_request_eligible_q` whose ABI this tree has in a different shape, and it *raises* the title's
   own allowance, so it must be measured. The dstorage overflow burst workers (vodka `8ae22b0`) are the
   bigger prize and the bigger job, in our most-diverged file, and want a numbered row and a run of their
   own. Neither can be read without an instrument already in the log; §4 of the report says which.
3. **The next scout's starting commit is `bd9b7c2`** — the head of this range. The tracker's
   "Upstream watch" row for vodka should move from `ad61e45` to it.
