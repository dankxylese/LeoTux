# AGENTS.md — this tree, its gates, and how work is done here

A compatibility layer for one console title: it loads the title's own executable from a copy the owner
supplies, translates its RDNA2 GPU programs to DXIL, and runs them on the host's Direct3D 12 through
vkd3d-proton under Wine/Proton on Linux. **No game files are in this repository, ever.**

The runtime is `larpcity/larp` at `645cc19` plus our delta, kept current by **cherry-picks, never a base
move** (`docs/knowledge-base/2026-12-08-upstream-take.md`; the tracker's "Upstream watch" table lists the
three upstreams we scout and the last commit scouted from each). The repository is published at
`github.com/dankxylese/LeoTux` with a flattened history.

## Hard rules

- **No game data**: no archives, executables, carved files, shaders in any form (DXBC, DXIL, SPIR-V,
  disassembly), textures, audio, saves, or logs/reports that quote them — not in commits, not in issues,
  not in fixtures. `python3 -I scripts/check_no_game_data.py` is the backstop and must exit 0.
- **No keys, decryption or protection workarounds.** If a format is encrypted, write that down and stop.
- **Nothing online**: no console or publisher services or domains.
- **Fix, don't skip.** A title path the layer cannot serve gets a mechanism that answers it correctly, not
  a skip list; a skip that survives a crash must be fail-closed, counted and reported.
- **Windows test binaries run only under Wine, and only the orchestrator runs them.** Agents run
  `cargo check`, host tests of pure crates, and nothing else.
- **Agents never launch the game**, and never invoke cargo while a game unit is active.

## The tree

- `crates/` — `larp-core` (switches, logging), `larp-pe`, `larp-loader`, `larp-hle` (the console's kernel,
  DirectStorage, input, audio, filesystem), `larp-gpu` (D3D12 host: heaps, submissions, pipelines, mips),
  `larp-shader` (the RDNA2 → DXIL translator), `larp-pipeline`, `larp-formats`, `larp-game` (title-side
  hooks), `larp-tracy`, and `larp-deflate` (libdeflate 1.27 — vendored C at `third-party/libdeflate-1.27`,
  MIT, built by its `cc` script).
- `apps/larp` — the binary. `mimalloc` is a cargo feature, **off by default** (the system heap measured
  better, 2026-12-12); `--features mimalloc` builds that arm.
- `linux/` — `build.sh` (release/diag), `run.sh` (sets the environment, detects the GPU, runs the title
  under umu/Proton), `common.sh` (paths, and `~/.config/larp/linux.env` for local defaults), `setup.sh`.
  `docs/linux.md` is the long form.
- `play.sh` — the launcher: settings in `~/.config/leotux/play.conf`; `--print` composes the command,
  `--show` lists the settings, `--set k=v` changes one, `--warm` compiles the pipeline cache only,
  `--self-test` checks the launcher.
- `scripts/` — `larp_run.py` (the run harness: `parse`, `record`, `conditions`), `check_no_game_data.py`,
  `clang-cl-xwin` (why it exists: below), `scripts/tests/`.
- `tests/` — the invariants: `test_docs_*.py` and `test_check_no_game_data.py`.
- `docs/knowledge-base/` — the project's memory: `TODO.md`, the dated work register, the run tracker, the
  records (`performance.jsonl`) and `logs/`. `docs/` elsewhere is the layer's own documentation.
- `third-party/` — vendored MIT C only. Read it as third-party code in any audit.

## Build and check

The toolchain is pinned by `rust-toolchain.toml` (1.98.1, `x86_64-pc-windows-msvc`), cross-compiled with
`cargo-xwin` (a ~631 MB SDK/CRT cache in `~/.cache/cargo-xwin`), `clang-cl` and `lld-link`. From the
repository root:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CC_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export CXX_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export AR_x86_64_pc_windows_msvc=llvm-lib
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
X="$HOME/.cache/cargo-xwin/xwin"
export LIB="$X/crt/lib/x86_64;$X/sdk/lib/ucrt/x86_64;$X/sdk/lib/um/x86_64"
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo check --locked -p larp --target x86_64-pc-windows-msvc
```

`scripts/clang-cl-xwin` exists because cc-rs looks up `CXXFLAGS_x86_64-pc-windows-msvc` with dashes,
which bash cannot export; the wrapper adds the `-imsvc` paths before the `--` cc-rs puts before each
source. Without it `D3D12MemAlloc.cpp` fails on `d3d12.h`.

- **Check** (either party): `cargo check … --tests`, and again with `--features diagnostics`. A cold check
  of one crate can take 20–40 minutes; do not kill it.
- **Build** (orchestrator): `cargo build --release --locked -p larp --target x86_64-pc-windows-msvc`, or
  `linux/build.sh` (it passes features through; `linux/build.sh -- --no-default-features` drops mimalloc).
- **Host tests of pure crates** (either party): `cargo test -p larp-deflate` is the current example — its
  tests prove both inflaters agree byte for byte.
- **The Wine gate** (orchestrator only):

```sh
WINEPREFIX=<project>/victory-proton/pfx WINEDLLOVERRIDES='d3d12,d3d12core=n' WINEDEBUG=-all \
VKD3D_CONFIG=ignore_shared_fence DISPLAY=:0 \
wine target/x86_64-pc-windows-msvc/debug/deps/<crate>-<hash>.exe --test-threads=1
```

  `larp-hle` needs `DISPLAY` (one window test fails without it) and, on this box, `XAUTHORITY`
  (point it at `/run/user/1000/xauth_*`: without it the same window test fails with
  `CreateWindowExA failed`, os error 0). Current totals at the gate (the s35 merge, code
  `1067d0bf` + the four s35 lanes): `larp-gpu` 1093 passed / 0 failed / 41 ignored, `larp-hle`
  418 / 0 / 10; host `larp-shader` 166 / 0 / 4, `larp-core` 116 passed.

Checks that need no game, from the repository root:

```sh
python3 scripts/tests/test_larp_run.py      # the run harness and its schema
for t in tests/test_*.py; do python3 -I "$t"; done
./play.sh --self-test                       # the launcher
python3 -I scripts/check_no_game_data.py    # no game data in any tracked file
```

`tests/test_docs_repo_paths.py` checks that backticked repository paths exist — including files written in
the same change, since it reads untracked files too. `tests/test_docs_links.py` checks the links.

## Runs

A run is a measurement with a protocol; none of it happens by accident:

1. **Conditions first** — `run-dirs/<session>/conditions-<run>.txt`: candidate commit and binary hash, the
   exact switches, what will be read, and the falsifiers that would void the run. Written before launch.
2. **Green light** — a queued run is not approval. The owner launches; the orchestrator drives it.
3. **Capture** — `launch-run.sh <name>` in the session directory writes the log, the command, the settings
   and the environment beside it, and holds the display awake for the duration.
4. **Record** — `python3 scripts/larp_run.py parse --frame-line-mean-seconds 5 <log> > summary.json`, then
   `record … --run <name> --commit <full-sha> --binary … --evidence …`, a row in
   `docs/knowledge-base/run-performance-tracker.md`, and a `logs/2026-…-run-<name>.md` page.
5. **Read the classes apart** — the burst seconds (card idle, pool occupied), the title-asleep seconds
   (`framewaits`' own `Sleep`, "a submission not yet sent" ≈ the frame), and the sustained window. A single
   median over all three says nothing.

**The switches that matter** (the full table is `docs/environment-variables.md`):

| switch | what it prints, and where |
|---|---|
| `LARP_STALL_S=1` | the stall watcher: the stage, and inside it the part, with who held what |
| `LARP_CARD_TIMES=1` | per-second stage rows, `cardcalls` (host calls, the slow ones, the longest), the mip store, the heap feed |
| `LARP_STORE_STATS=1` | streaming (queue depth, busy workers, MB/s a worker), the read path's phase split, and CPU per window |
| `LARP_INFLATE=libdeflate` | opt in to libdeflate; the default is zlib-rs (measured better, 2026-12-12) |
| `LARP_DSTORAGE_PRIORITY=below` | the pool priority; `play.sh` defaults to `below` (the best run's arm, `tenlanes-1`), the layer's own default is `normal` |
| `LARP_KEPT_MIPS_MB=<MiB>` | the mip cache ceiling; `3072` is the launcher's default (`play.sh` `mips=3072`, the s33-mips3072 arm — superseding 2048; owner, 2026-12-21) and the local default in `~/.config/larp/linux.env` |
| `LARP_DSTORAGE_WORKERS=<n>` | the pool's read/decompress workers; `play.sh` defaults to `4` (`tenlanes-1`), `workers=auto` is run.sh's two thirds of the cores |

## Work protocol

- **One lane, one worktree, one branch**: `git worktree add worktrees/<lane> -b lane/<lane> master`, and
  work only inside it.
- **Test first**: the failing test committed alone with the exact predicted failure, then the minimal
  production change, then a lane record at `docs/knowledge-base/logs/…-lane-<lane>.md` — the commit table,
  the measured RED, every gate command and its result, and what could not be verified.
- **Fresh-context verification** for every production change: a verifier reads the diff and the evidence.
  One clean verdict suffices; substantive findings return to the lane.
- **The orchestrator merges**, builds, launches, runs the Wine gate and keeps the register. A lane never
  merges, never pushes, never rewrites history.
- **Cherry-picks carry provenance**: `cherry-pick(<scope>): <what> (upstream <hash>, #<pr>)`.
- **Do not edit** `docs/knowledge-base/TODO.md`, the work register or the tracker from a lane; do not
  reformat `crates/larp-shader/src/**/*.rs` or `shader_cache.rs` (LF-pinned, hashed for the cache key).
- **Instrument before switching.** An arm whose switch cannot be read in the log is void, not negative;
  the instruments are cheap and they are why the answers hold.
- **Record the negative.** A change that made the read path faster and left the frame alone is a result;
  it belongs in the lane record and the register.

## Session commands

### /resume

1. Read `docs/knowledge-base/TODO.md` in full, then the newest dated work register it names.
2. Read `docs/knowledge-base/2026-12-06-rebase-to-larp.md` (why this base, what closed, what carries over).
3. Read the most recent pages under `docs/knowledge-base/logs/`.
4. Read the live queue under `../run-dirs/fleet/` and restore every active lane's worktree, branch and
   uncommitted diff rather than guessing from a branch name.
5. Summarize the state, what is left, and what needs the owner.

### /save

1. Stop every live agent; confirm nothing of ours is running; note any game unit.
2. Write a session log at `docs/knowledge-base/logs/YYYY-MM-DD-description.md`: what was done, the
   decisions with their reasons, pending runs (candidate, next gate, green light still needed), and every
   active lane's HEAD, worktree and next gate.
3. Run the gates that apply; name every pre-existing failure instead of calling it new. A
   documentation-only tree runs the docs and no-game-data checks and no Rust gate.
4. Commit and push (the repository is published), unless the owner said otherwise.

## Traps

- `crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are hashed verbatim for the shader cache key;
  `.gitattributes` pins them to LF. Do not reformat them.
- `.larp-root` marks the source tree; tools refuse to write game-derived output below it. Keep caches and
  logs outside the repository.
- The first launch after a translator change recompiles the pipeline cache. On a warm start the menu hold
  is a blob scan of ~86,000 cached pipelines plus the compute set loaded; every graphics pipeline is
  created from its blob at its first draw, so the first in-world frame carries that cost (S2,
  `docs/knowledge-base/2026-12-06-s2-pipeline-coverage.md`).
- Caches live outside the prefix: `~/.cache/larp`, or `$LARP_HOME/cache` (`linux/common.sh`), exported by
  `linux/run.sh` as `LARP_CACHE_DIR`; `play.log` and the Wine prefix sit under the data dir
  (`~/.local/share/larp`, or `$LARP_HOME`). `LARP_HOME`/`LARP_CACHE_DIR` move them.
- The launcher (`play.sh`) sets `LARP_DSTORAGE_WORKERS=4`, `LARP_DSTORAGE_PRIORITY=below`,
  `LARP_KEPT_MIPS_MB=3072` (`mips=3072`, the s33-mips3072 arm — supersedes `tenlanes-1`'s 2048) and
  `LARP_SHADER_OPT=6271` (the s33-opt6271 arm — 127 + bits 2048/4096; bit 1024, native-16, is opt-in
  and its probe fails on this host); `linux/run.sh` separately sets
  `LARP_DSTORAGE_STAGING_MB=128`, and on its own gets two thirds of the cores clamped 4–16 and the
  layer's `normal` priority. The layer's default for staging is the title's 32, so an arm that
  believes it is comparing 32 against 128 through `linux/run.sh` is comparing 128 against 128. The pool
  start line prints all of them, with their source; read it before believing any arm.
- Everything the title needs — its files, the run artefacts, the Wine prefixes, the warm caches — lives
  outside this repository, by design. Records written before 2026-12-12 spell those paths out; this tree's
  pages now write the project directory as `$PROJECT` and the title's copy as `the-title-dump`.
