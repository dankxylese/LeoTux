# Lane scout-vodka — the fork since `ad61e45`: two picks, and the triage of 85 commits

Branch `scout/vodka`, worktree `worktrees/scout-vodka`, cut from master **`9c482dde`** (the sixteen-lane
batch with s13 reverted). Brief: fetch `skuza-oss/vodka` (read-only clone at `../vodka`), read
`ad61e45..origin/HEAD`, triage every item as *port now / port later / read-only idea / not for us*, port
the small ones one commit at a time with provenance, and write the scout report.

Nothing launched, no Windows test binary built or run, no game data, shader dump or disassembly read or
written. `AGENTS.md`, `TODO.md`, the work register and the run tracker are untouched. Nothing merged,
pushed or rewritten; the main checkout was not touched.

**Outcome: two picks (3 commits, one measured RED), six items left `port later` with their reading, five
read-only ideas, the rest closed as not-for-us in five classes. Report:
`../upstream-checks/2026-12-15-scout-vodka.md` (paths here are from the repository root, as the register's
are).**

## 1. The range

`git -C ../vodka fetch --all` moved `main` `ad61e45` → **`bd9b7c2`** (2026-12-14) and added tags
`v0.7.1`, `v0.7.2`, `v0.7.3`. **85 commits, 417 files, +106,107 / −22,529**, and the churn is three
release squashes (`0585b40`, `60e4ffd`, `8ae22b0`) carrying about 95 % of it. Files by area: `launcher/`
162, `crates/` 186, `shaders/replace/` 24, `apps/` 11, `linux/` 11, `scripts/` 10. The two largest single
files are `crates/larp-shader/src/emit/lower.rs` (+11,306 lines touched) and `emit/bitcode/opt.rs`
(+7,307) — the first is this week's in-flight lane's file and the second is an optimizer upstream rewrote
from ~10,600 lines where ours is 1,874, so neither could be ported even if it were wanted.

**The shader cache is not re-keyed by this branch.** No file under `crates/larp-shader/src/`, no
`shader_cache.rs`: `crates/larp-core/src/logging.rs`, `crates/larp-gpu/src/ownedslab.rs`,
`crates/larp-gpu/src/pipeline/manifest.rs`, `docs/environment-variables.md`.

## 2. The commits

| # | commit | what | files |
|---|---|---|---|
| 1 | `a9d0c2f6` | `test(larp-core)`: the log's file mirror, asserted against the file it writes (RED) | `logging.rs` |
| 2 | `b5afc975` | `feat(larp-core)`: `LARP_LOG_FILE` mirrors the run's events to a file of its own | `logging.rs`, `docs/environment-variables.md` |
| 3 | `e81f8ccc` | `feat(larp-gpu)`: `LARP_COPY_SLAB`, the owned-copy slabs' arm | `ownedslab.rs`, `manifest.rs`, `docs/environment-variables.md` |

Each carries its provenance in the body: `Adapted from vodka <hash> (…, #<pr>)`.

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
replaced: a kernel call of 1–3 ms on the title's render thread, 210 in one frame reset, 2,320 at the
world's entry. This tree carries the mechanism and no way to turn it off, so it is a mechanism we cannot
A/B. Upstream's gate is nine lines.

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

## 5. The rest of the triage

The full table, item by item, with reasons, is §2 of the report. In counts: **2 ported**, **6 port
later** (adaptive mip limits; the dstorage overflow burst workers; `LARP_DSTORAGE_PRIORITY=match`; the
fence-wait CPU totals; the async mip placement worker; `LARP_TEXTURE_AT_CACHE`), **5 read-only ideas**
(the branch-condition fold, which does not apply to our 1,874-line optimizer; R32_UINT classifier flags,
which we already take unconditionally; the cache-publication test technique; two analysis scripts), and
the rest not for us in five classes (launcher/i18n 162 files; NVIDIA-only graphics; `amdxc64`-specific
gates; their shader-replacement packs and the promoted-bindings rewrite of `lower.rs`, the in-flight
lane's file; one build's watchdog call site).

Two findings worth naming here because they save a future reader time:

- **#1873 (warm-manifest reuse when the frame cap or memory logging changes) is already answered here.**
  Both lists have `LARP_FRAME_RATE`; ours has `LARP_MEMORY_USED_MB` (which `host.rs` reads) where theirs
  has `LARP_MEM_LOG`, a switch this tree does not read. The lists are curated against different launchers:
  ours carries 59 names + 3 prefixes, 33 of them names theirs does not have (`LARP_DSTORAGE_SEEK_PENALTY`,
  `LARP_PASS_NAME`, `LARP_TEX_DEDUPE`, …), and theirs carries 106 we do not (`LARP_THIN_*`,
  `LARP_CAPTURE_*`, `LARP_REPLAY_*`, the DLSS/RT arms). Nothing to port.
- **The R32_UINT classifier default is already taken here, in the stronger form.** Our `by_hash` sets
  `uint_buffer` unconditionally on the same three program hashes, with no switch at all, where upstream
  kept a switch because of an RTX 5060. There is nothing to port, and the switch only becomes interesting
  if this tree is ever run on a non-AMD host.

## 6. Gates, and their results

All from the worktree root, at `e81f8ccc` (the head of the branch):

| gate | result |
|---|---|
| `cargo test -p larp-core` (host, pure crate) | **96 passed, 0 failed, 0 ignored** — 94 at base; the two logging tests are this branch's |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | clean (11 files, no failure) |
| `python3 -I scripts/check_no_game_data.py` | **exit 0** |
| `./play.sh --self-test` | `self-test: ok` |
| `python3 scripts/tests/test_larp_run.py` | `Ran 66 tests … OK` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, `Finished … in 1m 44s`, no warnings — with the AGENTS environment, `CARGO_BUILD_JOBS=2 nice -n 19`, run 04:00→04:18 UTC while lane `s13-restore` compiled in its own worktree (its two arms finished 04:06, exit 0 both); no unit was live when it started and none was killed |
| `… --tests --features diagnostics` (the second arm) | **exit 0**, `Finished … in 21.77s`, no warnings |

The check's own tail, for the record:

```
    Compiling larp v0.1.0 (…/worktrees/scout-vodka/apps/larp)
    Checking larp-hle v0.1.0 (…/worktrees/scout-vodka/crates/larp-hle)
    Checking walkdir v2.5.1
    Checking clap v4.6.9
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 44s
```

## 7. What could not be verified

- **The Wine gate.** `larp-gpu`'s tests were compiled, never run — a lane may not run a Windows test
  binary. The one that matters for pick 2 is
  `pipeline::manifest::tests::the_environment_leaves_out_runtime_knobs` (it is the test that proves
  `LARP_COPY_SLAB` leaves the manifest alone), and it is the orchestrator's:
  `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine cargo test --locked -p larp-gpu --lib --target
  x86_64-pc-windows-msvc -- --exact pipeline::manifest::tests::the_environment_leaves_out_runtime_knobs
  --test-threads=1`. Nothing else in either pick is behind `cfg(windows)`.
- **Pick 2's arm, in a run.** Whether the slabs' arm is faster or slower here has not been measured; the
  lane only made it measurable. The figures in the doc row are `ownedslab`'s own doc (upstream's
  measurement), not ours.
- **Pick 1's value under our own harness.** `linux/run.sh` already captures the console to
  `LARP_LINUX_LOG` and tails it, so on a launcher run the file is redundant; its value is the start
  outside the harness and the wrapper that eats the console. Whether the file layer costs anything
  measurable at `info` in a run (one open, one mutex per line) is not known and is not expected to be.
- **The `LARP_LOG_FILE` naming a *different* file from `LARP_LINUX_LOG`.** Left as a launcher decision
  (the layer truncates, `run.sh` appends: one file for both is a defect, not a default). Nothing in this
  branch exports it.

## 8. What a run must read

**Pick 2 (`LARP_COPY_SLAB=0` against the default).** The perf start line names the arm
(`perf: owned-copy slab heaps (LARP_COPY_SLAB)`); then the thing the mechanism was for: a frame reset and
the world's entry. `LARP_STALL_S=1` for the reset's stall (the change's own claim is 190–370 ms of it and
640 ms at the entry, upstream's figures), the allocators line under `LARP_CARD_TIMES=1` for where an open
found its allocator, and the heap feed for the VRAM the heaps keep (never past twice the copies alive plus
64 MiB). Off is the negative control; a steady-state frame difference is not expected and would be this
item's, not noise.

**Pick 1.** Nothing in the frame. The evidence is the file: the same lines, the same filter, in the file
the switch named, on a start whose console is gone.

## 9. Left for a human

1. **The Wine gate** (one test, above) and, if it is wanted, the `linux/run.sh`/`play.sh` export of
   `LARP_LOG_FILE` to a file of its own beside `play.log`.
2. **The port-later queue.** `adaptive mip limits` (vodka `cac12de`, #1296) is the most finished
   mechanism left — 218 lines and six good tests — but it is inert without a detour of the title's
   `tex_mip_request_eligible_q` whose ABI this tree has in a different shape, and it *raises* the title's
   own allowance, so it must be measured. The dstorage overflow burst workers (vodka `8ae22b0`) are the
   bigger prize and the bigger job, in our most-diverged file, and want a numbered row and a run of their
   own. Neither can be read without an instrument already in the log; §4 of the report says which.
3. **The next scout's starting commit is `bd9b7c2`** — the head of this range. The tracker's
   "Upstream watch" row for vodka should move from `ad61e45` to it.
