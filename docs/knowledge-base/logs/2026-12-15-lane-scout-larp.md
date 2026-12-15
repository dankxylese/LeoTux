# Lane scout-larp — four picks from `larpcity/larp` `65c6dc55..7a30928f`

Branch `scout/larp`, worktree `worktrees/scout-larp`, from master `9c482dde` (the sixteen-lane batch of
2026-12-13 with s13 reverted). The brief: scout the base upstream since the last commit we read, port what
earns a port, and leave the report outside the repository at
`$PROJECT/upstream-checks/2026-12-15-scout-larp.md` (the triage of all 94 commits is there, one row each).

Nothing was launched: no game run, no Wine, no Windows test binary — those are the orchestrator's. No file
under `crates/larp-shader/src/` and not `shader_cache.rs` is touched, so nothing here re-keys the shader
cache. No game data in any file or in the diff. `AGENTS.md`, `docs/knowledge-base/TODO.md`, the work
register and the run tracker are untouched; nothing merged, nothing pushed. No cargo ran while a
`leotux*` unit was active — `systemctl --user list-units 'leotux*' --state=active` said
`0 loaded units listed` before every check below. Master moved nowhere while this lane ran: `9c482dde` is
still the base, and this branch is four commits on it.

## 0. What the range held, in one paragraph

94 commits, no merges, from `65c6dc55` (2026-12-13) to `7a30928f` (2026-12-15). The bulk is not for this
tree: the upstream binary's own settings menu, overlay, upscaler, Safe Mode, warm manifest, Intel/NVIDIA
vendor arms, and input-layer features, none of which exist here. What is left is a correctness harvest:
D3D12 spec guards, a fed-heap write path that was not told, an alias copy that could go stale, a Win32
contract answered wrongly, an RT build that could write past the range the title gave it, a descriptor
lock-order inversion, and a Wine section-mapping race. Four of those are in files this lane could take;
four more collide with the CBV-sentinel lane in flight and were left alone deliberately.

## 1. The four commits

| commit | upstream | files | what it fixes |
|---|---|---|---|
| `7f2e56c0` | `f9b22d54`, #6533 | `crates/larp-gpu/src/list.rs` | four D3D12-invalid inputs from the title now fail closed: a copy onto the same resource, `ClearDepthStencilView` with flags 0, an `ExecuteIndirect` record outside its buffer or with a bad stride, a `ResolveQueryData` range that does not fit or is unaligned |
| `03f26e82` | `8e7b1501`, #6653 | `crates/larp-gpu/src/watch.rs`, `crates/larp-gpu/src/heapfeed.rs` | a runtime write (`kernel_write_begins`/`kernel_wrote`) or an in-memory title copy (`writing`'s guard drop) into the fed heap's range now reaches the card's copy of that heap |
| `7cae7adf` | `98b6413d`, #6697 | `crates/larp-gpu/src/host.rs`, `crates/larp-gpu/src/texture.rs` | an alias view refreshes on the source's write generation, so a source written then read by an SRV before the alias copy no longer leaves stale texels |
| `b9fb4f5e` | `1a5c5002`, #6542 | `crates/larp-hle/src/modules/placement.rs` | `SetThreadAffinityMask` answers the thread's live mask, passes `mask == 0` through, and translates a console mask in `Mode::Title` |

Each is one commit so it can be dropped alone. Each message carries the upstream sha, the PR number, what
the tree had instead, and the run reading that would judge it.

**Where a pick had to be cut down.** Pick 1's `execute_indirect` hunk: this tree reports a `bool` through
`with_state`, upstream a draw `Prepare`, so only the guarded address/counter computation was taken. Pick 2
loses upstream's `#[ignore]`d adapter test and the `host::alone_in_process` visibility change it needs —
the test builds its fed heap with `Shadow::test_fed`, which does not exist here. Pick 3 was re-shaped onto
this tree's `Named` (no `none` field) and `HostList::stated` (upstream's barrier-side writer). Pick 4 loses
`Mode::Ccd`: upstream has that mode, this tree's `Mode` is `Fast | Title | Free`.

## 2. The gates

| gate | command | result |
|---|---|---|
| check, both arms, default features | `cargo check --locked -p larp-gpu -p larp-hle -p larp --target x86_64-pc-windows-msvc --tests` | `Finished dev profile in 1m 00s`, `EXIT=0`, `0` warnings |
| check, both arms, diagnostics | `cargo check --locked -p larp-gpu -p larp-hle -p larp --features diagnostics --target x86_64-pc-windows-msvc --tests` | `Finished dev profile in 33.17s`, `EXIT=0`, `0` warnings |
| no game data | `python3 -I scripts/check_no_game_data.py` | exit `0` |
| the docs and harness tests | `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all `OK` |

The check ran with `CARGO_BUILD_JOBS=2 nice -n 19` under the pinned toolchain
(`rustup run 1.98.1-x86_64-unknown-linux-gnu`) and the environment `AGENTS.md` gives (cargo-xwin's `LIB`,
`scripts/clang-cl-xwin` for `CC`/`CXX`, `llvm-lib`, `lld-link`). Both crates and the `larp` binary were
selected, so the app's own test targets compiled too.

### 2.1 What the two arms are worth

The diagnostics arm compiles the code the `diagnostics` feature gates, which is most of the crash-dump and
per-op paths. Both arms green means the four picks compile in the shape the gate builds, not that they
behave: no test of theirs has run (§3).

## 3. What could not be verified

- **No test has executed.** The unit tests these picks carry (`spec_guard_tests` in `list.rs`,
  `alias_copy_state_tests` in `host.rs`, the three `SetThreadAffinityMask` tests) compile; they run at the
  Wine gate, which is the orchestrator's.
- **Pick 2 has no test at all here**, for the reason in §1: the change is one call and two doc lines,
  verified by reading the two call sites (`kernel_wrote`, and `writing`'s guard drop, both through
  `write_told`) and the callee (`heapfeed::layer_wrote`'s range test).
- **No run was made.** Every "what a run would read" in the report is a prediction. None of the four is a
  performance claim.
- **No fresh-context review.** The lane's brief was scouting and porting; a verifier should read these four
  diffs before the orchestrator merges.

## 4. What was deliberately not taken

Four commits land in the two files the in-flight lane holds, and two of them are the best of the range:

| commit | subject | file |
|---|---|---|
| `300595df` | sanitize sampler descriptors, query `D3D12_OPTIONS19` aniso point-mip | `crates/larp-gpu/src/descriptor/host.rs` |
| `7ad8040b` | hold freed buffer-view host slots until they return to the title's pool | `crates/larp-gpu/src/descriptor/host.rs` |
| `3bc997b1` | a table word's raw-view shift from `t253`, not its packed bits | `crates/larp-shader/src/emit/lower.rs` |
| `61331723` | batch phi retries during lowering | `crates/larp-shader/src/emit/lower.rs` |

The first is the one to queue first once that lane lands. The other 86 commits' dispositions — 28 "port
later" with reasons, 12 read-only ideas, 46 "not for us" with why — are the report's table, not this
record's.

Three that are worth naming here because they are the next lane's candidates rather than mine:
`668486fa` (an RT build writing past the range the title gave it: a corruption class), `ccecf9de` (under
Wine, a view of a section being mapped can be read as zeros or lose a write — it needs a Wine detector this
tree lacks), and `3384f9f0` (a descriptor lock-order inversion that applies cleanly, which means this tree
has it).

**One structural finding, not a commit.** This tree's `pager.rs` and `texheap.rs` are older vintages than
upstream's, so four upstream pager/texheap fixes (`308ebaca`, `252bb4ff`, `5bbbfdb6`, `47207067`) read as
"port later" only because the code they patch is not here yet. If either file is brought forward, they
become one coherent pick.

## 5. Where the next scout starts

`$PROJECT/NOTES.md`'s last-scouted table should move its `larp` row from `65c6dc55` to `7a30928f`
(2026-12-15); the next range is then **`7a30928f..origin/main`**. Both that table and the tracker's
*Upstream watch* row are outside this lane's write scope, so the report is the record until the
orchestrator updates them.
