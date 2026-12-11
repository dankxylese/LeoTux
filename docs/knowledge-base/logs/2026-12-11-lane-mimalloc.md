# Lane mimalloc — the allocator gets a name and an arm to compare it against (2026-12-11)

Branch `lane/mimalloc`, worktree `worktrees/mimalloc`, from master `042e4269`. The brief is the work
register's row 6 (`docs/knowledge-base/work-register-2026-12-11.md`): a sibling project forked from the
same base (`skuza-oss/vodka`, clone at `~/.hermes/cache/scratch/vodka-scout`, `8c65543`) makes Microsoft's
mimalloc the process allocator (`apps/larp/src/main.rs:26-33`, dependency `mimalloc = { version =
"0.1.52", default-features = false }`), and our read path allocates ~35 KB per read (`larp-hle`
`dstorage.rs` `serve`, `vec![0; size]`) around a thousand times a second.

Nothing was launched, no `cargo build` and no Windows test binary was run, no game data is in any commit
(`scripts/check_no_game_data.py` clean), `docs/knowledge-base/TODO.md` and the work register untouched, no
merge, no push, no history rewritten, `crates/larp-shader` untouched.

## What was already there, and what this lane changes

The allocator was **already in the tree** — since the import (`49ed295b import: larpcity/larp 645cc19`),
unconditional, selected only by the `diagnostics` axis: `#[cfg(not(feature = "diagnostics"))] MiMalloc` and
`#[cfg(feature = "diagnostics")] Counting<MiMalloc>`. There was no arm that *did not* use it, so the
question the register asks ("is it worth it here?") had no build that could answer it.

This lane gives it a name and a switch. Nothing about the C library changes: same crate, same version, same
feature set, same `#[global_allocator]` position.

## What it does

- **Workspace** `Cargo.toml`: `mimalloc = { version = "0.1.52", default-features = false }` unchanged in
  version and features, its comment now naming the provenance (`skuza-oss/vodka`, `apps/larp/src/main.rs`
  `HEAP`, version and feature set as they ship it).
- **`apps/larp/Cargo.toml`**: the dependency is `optional`, and the crate gains
  `default = ["mimalloc"]`, `mimalloc = ["dep:mimalloc"]`. A plain build is the mimalloc arm; a build that
  turns defaults off does not even compile `libmimalloc-sys`.
- **`apps/larp/src/main.rs`**: the static is gated on the feature. Four shapes, all compiled below:

  | build | `mimalloc` | `diagnostics` | `HEAP` | process allocator |
  |---|---|---|---|---|
  | `cargo build --profile release -p larp` | on | off | `mimalloc::MiMalloc` | mimalloc |
  | `cargo build --profile diag -p larp --features diagnostics` | on | on | `larp_gpu::Counting<MiMalloc>` | mimalloc, counted |
  | `… --no-default-features` | off | off | none declared | system heap |
  | `… --no-default-features --features diagnostics` | off | on | `larp_gpu::Counting<System>` | system heap, counted |

  The `Counting<System>` arm exists so a diagnostics A/B does not lose `copystat`'s memory lines with the
  allocator it is comparing — the counters keep working, they just wrap the system heap instead.

- **Nothing else moves.** No other crate's allocator is touched (the option is on this binary's dep, not on
  a crate others share), and `linux/build.sh` is unchanged: it passes `--features diagnostics`/`tracy`
  *without* `--no-default-features`, so its release and `--diag` builds keep mimalloc on.

## How to build both ways

On (the default, and what every existing command already builds):

```bash
cargo xwin build --profile release -p larp --target x86_64-pc-windows-msvc --xwin-arch x86_64
./linux/build.sh                       # the same thing, wrapped
```

Off (the other arm):

```bash
cargo xwin build --profile release -p larp --target x86_64-pc-windows-msvc --xwin-arch x86_64 \
  --no-default-features
./linux/build.sh -- --no-default-features   # the same, through the wrapper
```

Off + diagnostics (if the A/B wants the counters):

```bash
cargo xwin build --profile diag -p larp --target x86_64-pc-windows-msvc --xwin-arch x86_64 \
  --no-default-features --features diagnostics
```

Explicitly on, for a build that already turns defaults off for another reason:

```bash
… --no-default-features --features diagnostics,mimalloc
```

**Both arms overwrite the same file** — `target/x86_64-pc-windows-msvc/<profile>/larp.exe`. Copy one aside
before building the other (`cp …/release/larp.exe bin/larp-mimalloc.exe`, then the second build to
`bin/larp-system.exe`), or the A/B runs one binary twice.

**How to tell which arm a binary is:** there is no startup line for it — the arm is a build fact, not a
runtime switch (deliberately: unlike `LARP_DSTORAGE_PRIORITY`, nothing at run time can move it, so a line
would only ever restate the binary). The binary is the evidence: a mimalloc arm links the C library
statically and carries its symbols (`llvm-nm bin/larp-mimalloc.exe | grep ' mi_'`), a system arm carries
none. Not run here (no exe was built).

## Commits

| commit | what |
|---|---|
| `5a94f96b` | the feature: the workspace comment's provenance, the optional dependency, `default = ["mimalloc"]` + `mimalloc = ["dep:mimalloc"]`, the three `#[cfg]` statics and their docs |
| this commit | this record |

**`Cargo.lock` did not change** — `sha256sum` identical before and after the first (unlocked) check. An
optional dependency whose feature is on by default resolves to the same graph the lock already pinned
(`mimalloc 0.1.52` → `libmimalloc-sys 0.1.49`, present since the import), so there was nothing to update
and nothing was hand-edited.

## Gates measured

The xwin env of `AGENTS.md`, from the worktree root, `CARGO_BUILD_JOBS=4 nice -n 10`, at `5a94f96b`:

| check | result |
|---|---|
| `cargo check -p larp --target x86_64-pc-windows-msvc` (no `--locked`: the lock-update pass) | exit 0, `Finished … in 59.06s`; `Compiling libmimalloc-sys v0.1.49` and `Checking mimalloc v0.1.52` in it, so the C library really built for the Windows target |
| the same `--locked` | exit 0, no warnings |
| `--locked … --no-default-features` | exit 0, no warnings |
| `--locked … --features mimalloc` | exit 0, no warnings |
| `--locked … --no-default-features --features diagnostics` | exit 0, no warnings — the `Counting<System>` arm compiles |
| `--locked … --tests` and `--locked … --tests --no-default-features` | exit 0 each |
| `cargo tree -p larp` | `mimalloc v0.1.52` → `libmimalloc-sys v0.1.49`; **zero** such lines with `--no-default-features`, and with `--no-default-features --features diagnostics` |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| the ten `tests/test_*.py` | exit 0 each |

The five-check set ran 22:07:07 → 22:08:26 (79 s of wall); the first was cold for this worktree's target
directory and built the C dependency. No `cargo build`, no release build, no test binary.

## What could not be verified here

- **The effect.** Whether mimalloc buys anything on this wall, and whether it costs anything in memory, is
  a run's measurement. No run happened (the orchestrator's), and the wall is I/O-bound, so nothing here
  predicts it.
- **The `Counting<System>` arm compiled, never executed.** It is a diagnostics-only arm and no binary from
  this commit has started.
- **The binary-symbol check is unrun.** No exe was built, so `llvm-nm` on either arm's `larp.exe` has not
  been done; the statement that a system arm carries no `mi_` symbol is the property of static linking, not
  a measurement of this tree.
- **The premise is still a premise.** That our ~35 KB-per-read allocations and the frame's other
  allocations queue on Wine's heap locks is the register's reasoning and the sibling's, not something this
  tree has profiled. mimalloc under Proton calls `VirtualAlloc`/`VirtualFree` into Wine, and that path was
  already in the shipped allocator; this lane changes whether it is installed, not how it behaves.

## Risks the orchestrator should weigh

- **The two arms are the same file name.** Without the copy-aside step, a "B" run is the "A" binary. This is
  the likeliest way to get a wrong answer out of this lane.
- **`--no-default-features` turns off *every* default.** `mimalloc` is the only one today, but any default
  added to this crate later disappears from a build that passes the flag, and any script that starts using
  the flag to shed a feature silently drops mimalloc too.
- **Memory, on a box that was already swapping.** mimalloc keeps freed pages until `MIMALLOC_PURGE_DELAY`
  (1000 ms) and its per-thread arenas can hold more committed bytes than Wine's heap. `run-stutter-prio`
  caught `swapin` at 4,093 pages/s with 19–20 GB "available", so a memory regression would land on a machine
  already under pressure. Read RSS/committed, not just frame time.
- **The C compile is now optional, so it can rot.** `libmimalloc-sys` builds through `clang-cl-xwin`; the
  off arm would keep checking clean if that wrapper or the SDK broke, and only the on arm would fail. The
  default-on feature means CI's plain check still catches it.
- **Keep-or-drop is not decided by this lane.** mimalloc is the sibling's choice and the register's
  candidate; if the A/B says the system heap is equal or better, the honest move is to drop the default
  (`default = []`, dependency stays behind the feature) rather than keep it for provenance.

## Next run's reading

One release drive, same save, route and length as `stutter-prio`, two binaries from this commit
(`larp-mimalloc.exe` and `larp-system.exe`), switches `LARP_STORE_STATS=1 LARP_STALL_S=1
LARP_CARD_TIMES=1`:

1. **The read path first** — `read` µs a read, reads/s, source MB/s, pool occupancy per arm. The 35 KB
   `vec![0; size]` in `dstorage.rs` `serve` is allocated on exactly this path, so if the allocator matters
   to this layer it shows here, and if it does not, this row says so.
2. **The frame time distribution** — median / p10 / worst over the same window, plus the per-second class
   table (`run-stutter-prio`'s split of pool-idle seconds from saturated ones). The wall is I/O-bound: the
   claim to test is "no regression, maybe a little less CPU", **not** "the stutter is fixed".
3. **Memory on both arms** — RSS, committed, `swapin`/`majflt` from the disk sampler. A memory regression
   counts against the change even if the frames are flat.
4. **Verdict rule, written down before the drive**: keep the default only if the mimalloc arm is no worse on
   the read path and the frame distribution, and no worse on memory. Anything else means the system heap is
   the default and this becomes a feature nobody turns on.
