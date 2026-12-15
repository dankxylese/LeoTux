# Lane scout-larp-amd — 2026-12-15

Read-only scout of `iceboerg00/larp-amd` over the range the brief named, `3b762b7..origin/main`. Worktree
`worktrees/scout-larp-amd`, branch `scout/larp-amd`, from `master` `9c482dde`. Nothing launched, no Windows test binary
built, no game data read, nothing merged or pushed.

The report with the full triage table is beside the repository: `../upstream-checks/2026-12-15-scout-larp-amd.md`.

## Range

`git -C ../larp-amd fetch --all` — exit 0, `FETCH_HEAD` 2026-12-15 03:58Z. `origin/main` is `3b762b7`, **the commit we had
already read**, and `git rev-list --count 3b762b7..origin/main` is **0**. `stable` (`257438a3`) and `strides-keep`
(`b5eeab8b`) have 0 commits of their own above `main`; not scouted, per the brief. Every tag is an ancestor of `main`.

The fork is not idle, though: 59 **open pull requests against itself**, last updated 2026-12-14T23:38Z. Its work moved from
merge commits to PRs, so this range will stay empty. That is the finding that changes the watch, and it is why the picks
below come from PR diffs rather than from `git log`.

## Commits

| Commit | What | Provenance |
|---|---|---|
| `871edf1c` | `test(formats)`: four addrlib golden cases for thick 3D slabs — **RED alone** | larpcity `98afe781` (#3845/#4123), via larp-amd #1320 |
| `295d6716` | `fix(formats)`: each thick 3D depth slab holds the whole mip chain | larpcity `98afe781`, same |
| `e25564f9` | `cherry-pick(gpu)`: `LARP_COPY_SLAB` commits each owned copy on its own | larp-amd #1272 (unmerged, head `91f3661`) |

### Why the formats pick is a fix and not an idea

`#1436` made a thick 3D texture one logical slice, with each mip's 16-slice slabs packed next to each other. addrlib places
slab `s` at `s * sliceSize * blockSlices + macroBlockOffset`, every slab holding the whole chain. Our `texture.rs` carried
the first model — `slices = 1` for thick, three separate `if thick` slab strides — and larpcity's own bisect of #3845 has
that model breaking the clouds. `98afe781` (2026-12-11) is the fix, it sits inside the larpcity range read on 2026-12-13
(below `65c6dc55`), and it is in neither our tree nor the register's S rows. The fork's open PR #1320 is the same change;
the merged commit was taken because it is merged, and its golden tests came with it.

## Measured RED

`cargo test -p larp-formats --lib thick_3d` on `871edf1c`, host target, the crate having no dependencies:

```
thick_3d_slabs_repeat_the_whole_chain_like_addrlib ... FAILED   left: 1  right: 2   (slices)
thick_3d_partial_last_slab_takes_a_whole_slab       ... FAILED   left: 1  right: 2   (slices)
thick_3d_deep_tail_repeats_in_every_slab            ... FAILED   left: 2  right: 0   (first_tail_mip)
thick_3d_shallower_than_a_block_takes_one_slab      ... ok       (a guard, not a red)
test result: FAILED. 3 passed; 3 failed
```

GREEN after `295d6716`: 56 passed, 0 failed, 4 ignored — the 52 that were there plus the four, with `#1436`'s old
expectations rewritten to the slab-per-chain ones by the same patch.

## Gates

Environment per AGENTS.md (rustup 1.98.1, `cargo-xwin` LIB paths, `scripts/clang-cl-xwin`, `lld-link`), `CARGO_BUILD_JOBS=2`
and `nice -n 19` throughout. Two other lanes had cargo running; nothing of theirs was touched.

| Command | Result |
|---|---|
| `cargo check --locked --tests -p larp-gpu -p larp-formats --target x86_64-pc-windows-msvc` | exit 0, 0 warnings |
| the same, `--features diagnostics` | exit 0, 0 warnings |
| `cargo test -p larp-formats` (host, pure crate) | 56 passed, 0 failed, 4 ignored |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `for t in tests/test_*.py` (11 files) | all OK |

**Shader cache**: neither pick re-keys it. The key hashes `larp_shader::sources()` and `include_str!("shader_cache.rs")`
(`shader_cache.rs:62`); no file in that set changed.

## What could not be verified

- **No run.** Nothing was launched, so the formats fix is verified as *arithmetic and golden cases*, not as clouds on the
  card. The claim that our tree was showing the cloud bug is larpcity's bisect plus the fact that our code is that
  pre-image — it is not something this scout measured on screen.
- **The `LARP_COPY_SLAB` switch has no test.** It is a process-global `OnceLock` read once, and its default leaves the
  behaviour `place_in` already had; there is nothing to assert without a process of its own. Its gate is the Windows check
  above and, later, a run that reads the heap feed with it set and unset.
- **The Windows test binaries were not built or run** (hard rule). The `larp-gpu` gate is `cargo check --tests`, which
  type-checks the test code without linking a binary.

## Left for a human

1. **`#1291` and `#1251` are blocked by the in-flight lane.** `s13-restore` has `descriptor/host.rs` modified and an
   unresolved `UU` in `crates/larp-shader/src/emit/lower.rs` with 23 mentions of `SLOT_STRIDE_CBV`. `#1291` rewrites
   `write_shift`/`Shifts` in `descriptor/stage.rs` and `descriptor/host.rs`; `#1251` edits `lower.rs` and re-keys the cache.
   Both were read and deliberately not ported. Nothing in this lane touches the sentinel or slot-kind routing.
2. **The watch table's refresh line for this fork no longer reaches the work.** It says `6b5c936..origin/main`; that range
   has been empty since 2026-12-13. A lane may not edit the tracker.
3. **The larpcity row's "read" was not a judgement of every commit it covered**: `98afe781` was inside the range and never
   became a row.

## Next scout

`main` is still `3b762b7`, so the commit range is still empty — start with `pulls?state=open` on the fork, sorted by
`updated`, and anything above 2026-12-14T23:38Z is new. Where a PR re-ports a larpcity commit, diff it against `../larp`
first and take the merged source: that is the only thing that paid in this batch.
