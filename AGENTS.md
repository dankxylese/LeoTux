# Guide for coding agents

Read this before changing anything. The runtime is **larp** (the Xbox → D3D12 compatibility
layer) imported whole on 2026-12-06; the previous LeoTux runtime is frozen on the
`old-leotux-base` branch and is not built here. No game files are in the repository.

## What this is

A Linux/AMD path for the Xbox Series build of a game, built on the player's own copy. The layer
loads the console executable, translates its RDNA2 GPU programs to DXIL and runs them on host
D3D12 through vkd3d-proton under Proton. The shader compiler is `dxc`; the runtime is in
`apps/larp` and `crates/larp-*`.

## Hard rules

- **No game data, ever**: no archives, executables, carved files, shaders in any form (DXBC,
  FSSM, disassembly, DXIL, SPIR-V), textures, audio, or logs and reports that quote them, in
  commits, issues, pull requests or fixtures. `scripts/check_no_game_data.py` from the old tree
  still reads the first bytes of a file and is the backstop.
- **No keys, decryption or protection workarounds.** If a format turns out to be encrypted, write
  that down and stop.
- **Nothing online**: no Xbox Live or Rockstar services or domains.
- **Fix, don't skip.** A title path the layer cannot serve gets a mechanism that answers it
  correctly, not a skip list. A skip that survives a crash must be fail-closed (exact
  instruction shape, exact register state, a fault address near null, a title image only), counted,
  and reported.

## Where things are

- `apps/larp/` — the executable: launch, hooks, heap events, capture, run loop.
- `crates/larp-gpu/` — D3D12 recording, coherence (fed heap, guards, finals), present, overlay,
  frame generation. `crates/larp-shader/` — the RDNA2 → DXIL translator.
- `crates/larp-hle/` — the console API modules (xmem, xg, d3d12_xs, input, settings).
- `docs/` — larp's own documentation (setup, environment variables, troubleshooting, releases);
  `docs/knowledge-base/` — our queue, process and decision record.
- `linux/` — build/setup/run harness for Proton; `docs/linux.md` is the long form.
- `scripts/` — `larp_run.py` (run records), `check_no_game_data.py`, the `clang-cl-xwin` wrapper,
  their tests; `tests/` — the documentation, link and no-game-data checks; `tools/audio-tests/` —
  larp's native audio harness; `tools/descriptor_locks.rs` — larp's descriptor-lock contention
  benchmark (standalone `rustc`, no game files).
- This tree is larp plus our work only. The runtime is larpcity/larp `645cc19` (`origin/main`,
  2026-12-08); this tree was moved to it on that day, with our delta re-applied on top. Since then
  ~25 upstream commits have been cherry-picked onto that base — nine in the 2026-12-10/11 batch
  alone — and the policy is cherry-picks, never a base move (`docs/knowledge-base/TODO.md` holds
  the base policy; the batch's record is `docs/knowledge-base/logs/2026-12-11-stutter-handoff.md`).
  Before that it was larp `v1.1.8` (`33974a0b`), where this repository's history begins. The old LeoTux runtime,
  its forks and tooling were removed on 2026-12-06 and survive only in the history. **The repository
  is published** at `github.com/dankxylese/LeoTux`, with a flattened history: one commit holding the
  v1.1.8 import and the work on top; the move to `645cc19` lands as its own import and delta. The
  earlier development history is kept locally and is not published.

## Build and check

The toolchain is pinned by `rust-toolchain.toml`: Rust 1.98.1 with the
`x86_64-pc-windows-msvc` target, cross-compiled with `cargo-xwin` (a 631 MB SDK/CRT cache),
`clang-cl`, `lld-link` and `dxc`. `./linux/build.sh` does it. A check by hand:

```bash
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

`scripts/clang-cl-xwin` exists because cc-rs looks up `CXXFLAGS_x86_64-pc-windows-msvc`
with dashes, which bash cannot export; the wrapper adds the `-imsvc` paths before the
`--` cc-rs puts before each source. Without it `D3D12MemAlloc.cpp` fails on `d3d12.h`.


`cargo test -p larp-core` (and the other pure crates) runs on the host. Windows-target tests are
the orchestrator's: agents never run a Windows test binary under Wine, and never invoke cargo
while a <game> unit is active.

Checks that need no game, run from the repository root:

```bash
python3 scripts/tests/test_larp_run.py      # the run harness and its schema
for t in tests/test_docs_*.py tests/test_check_no_game_data.py; do python3 -I "$t"; done
./play.sh --self-test                       # the launcher
python3 -I scripts/check_no_game_data.py    # no game data in any tracked file
```

## Work protocol

- **Test first**: write the failing test, commit it alone, report the exact test names and the
  predicted failure. The orchestrator measures the intentional RED, then the lane implements the
  minimal production change and commits separately.
- **Fresh-context verification is mandatory** for every production change: a verifier reads the
  diff and the measured evidence. One clean or cosmetic-only verdict suffices; substantive
  findings return to the lane and need another independent verifier.
- **Lanes**: one worktree, one branch, one owner agent, one unique session log. Agents do not edit
  `docs/knowledge-base/TODO.md`; the orchestrator updates it on integration. Interacting guard,
  descriptor, present or emitted-code work is reviewed as one combined change.
- **The orchestrator** owns builds, Wine test execution, game launches, runtime evidence and
  sequential merges, and does not lead implementation except for unusually sensitive work or a
  one-file fix with an existing failing test.
- **Runs**: a queued request is not approval. Each launch needs the owner's explicit green light,
  with the exact candidate, commit/hash and complete conditions. Only the orchestrator launches.
  After every run, record commit, workload, mean/median fps, the layer's own frame-line split and
  a correctness verdict, and relay the report.
- **Commit after every accepted change** and push it: the repository is published at
  `github.com/dankxylese/LeoTux`. Its history was flattened deliberately (one commit); do not
  rewrite published history again without the owner asking for it.

## Session commands

### /resume

1. Read `docs/knowledge-base/TODO.md` in full.
2. Read `docs/knowledge-base/2026-12-06-rebase-to-larp.md` (why this tree, what closed, what is
   being ported).
3. Read the most recent session logs under `docs/knowledge-base/logs/` (if any).
4. Read the live queues — `../run-dirs/fleet/queue-2026-12-11-stutter.md` and
   `../run-dirs/fleet/queue-2026-12-10-post-batch.md` — and restore every
   active lane's branch, worktree and uncommitted diff rather than guessing from a branch name.
   (`../run-dirs/review-queue/queue.md` is the pre-rebase VICTORY queue: record only, never live work.)
5. Summarize the state and what is left.

### /save

1. Stop every live agent; confirm none is running; record active game units.
2. Write a session log at `docs/knowledge-base/logs/YYYY-MM-DD-description.md` with what was done,
   decisions, pending runs (ticket, candidate, next gate, blocker, green light still needed), and
   every active lane's HEAD, worktree and next gate.
3. Run the relevant gate; name every pre-existing failure instead of calling it new.
4. Propose the commit unless the owner said "without committing"; commit it, and push (the
   repository is published at `github.com/dankxylese/LeoTux`).

## Traps

- `crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are hashed verbatim for the shader cache
  key; `.gitattributes` pins them to LF for that reason. Do not reformat them.
- `.larp-root` marks the source tree; tools refuse to write game-derived output below it. Keep
  caches and logs outside the repository.
- The first launch after a translator change recompiles the pipeline cache. On a warm start the menu
  hold (~24 s) is a blob scan of ~86,000 cached pipelines plus the compute set loaded; every
  graphics pipeline is created from its blob at its first draw, so the first in-world frame carries
  that cost (S2, `docs/knowledge-base/2026-12-06-s2-pipeline-coverage.md`).
- The caches are outside the prefix on this harness: `~/.cache/larp`, or `$LARP_HOME/cache`
  (`linux/common.sh:77-81`), which `linux/run.sh:193` exports as `LARP_CACHE_DIR`; `play.log` and the
  prefix sit under the data dir (`~/.local/share/larp`, or `$LARP_HOME`). `LARP_HOME`/`LARP_CACHE_DIR`
  move them.
