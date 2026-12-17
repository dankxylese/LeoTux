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
| `cargo check --locked -p larp-gpu -p larp-formats --target x86_64-pc-windows-msvc` — plain library, no `--tests` | exit 0, 0 warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --features diagnostics` — plain library with the feature (`larp-formats` has none) | exit 0, 0 warnings |
| `cargo check --locked --tests -p larp-gpu -p larp-formats --target x86_64-pc-windows-msvc` | exit 0, 0 warnings |
| the same, `--features diagnostics` | exit 0, 0 warnings |
| `cargo test -p larp-formats` (host, pure crate) | 56 passed, 0 failed, 4 ignored |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `for t in tests/test_*.py` (11 files) | all OK |

The plain library arms are here because a `--tests`-only gate misses a helper that only tests read: it compiles there and warns `never used` in the
library `linux/build.sh` carries. Both were re-run, with the two `--tests` arms, when the report was corrected.

**Port B still owes a gate that is not a check.** `cargo check` never links, so no exe came out of any arm above, and `LARP_COPY_SLAB` has no test of
its own: its gate is the `larp-gpu` Wine serial (`cargo test -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1`, vkd3d-proton
prefix) read against the baseline, and then a run that reads the heap feed with the switch set and unset. The link and the exe are the orchestrator's.

**Shader cache**: neither pick re-keys it. The key hashes `larp_shader::sources()` and `include_str!("shader_cache.rs")`
(`shader_cache.rs:62`); no file in that set changed.

## What could not be verified

- **No run.** Nothing was launched, so the formats fix is verified as *arithmetic and golden cases*, not as clouds on the
  card. The claim that our tree was showing the cloud bug is larpcity's bisect plus the fact that our code is that
  pre-image — it is not something this scout measured on screen.
- **The `LARP_COPY_SLAB` switch has no test.** It is a process-global `OnceLock` read once, and its default leaves the
  behaviour `place_in` already had; there is nothing to assert without a process of its own. Its gate is the `larp-gpu` Wine
  serial named above (still owed) and, later, a run that reads the heap feed with it set and unset.
- **The Windows test binaries were not built or run** (hard rule). The four `cargo check` arms type-check the test and library
  code without linking a binary; none of them is a build gate.

## Left for a human

1. **`#1291` and `#1251` are blocked by the in-flight lane.** `lane/s13-restore` is not in conflict — clean at `12de22ab` when
   this was read, one test commit on since (`81f17042`) with only its lane log touched — but it owns the region: it redefines the
   stride dword in `crates/larp-gpu/src/descriptor/host.rs` (a buffer view's stride; the CBV sentinel `SLOT_STRIDE_CBV` for a
   genuine constant buffer; `0` for neither path) and writes it from `note_buffer`. `#1291` widens `Shifts<B>::new` and adds
   `null_for_retired`/`write_null` in that same file, and rewrites `Ended::drop`/`Kept::drop` in `crates/larp-gpu/src/descriptor/stage.rs`
   to null a returning slot's view and *zero that dword* — the one value the lane gave a meaning to; of its two ignored device
   tests, the second asserts the zero, so both must be re-derived once s13 lands. It leaves
   `write_shift` (`crates/larp-gpu/src/descriptor/host.rs`) and
   `SLOT_STRIDES_COUNT` alone. `#1251` edits `crates/larp-shader/src/emit/lower.rs` and re-keys the cache. Both were read and
   deliberately not ported. Nothing in this lane touches the sentinel or slot-kind routing.
2. **The watch table's refresh line for this fork no longer reaches the work.** It says `6b5c936..origin/main`; that range
   has been empty since 2026-12-13. A lane may not edit the tracker.
3. **The larpcity row's "read" was not a judgement of every commit it covered**: `98afe781` was inside the range and never
   became a row.

## Corrections after review

A fresh-context reviewer read the branch: **no code defect** — both ports are line-for-line faithful to their sources and the test-first
history is honest. Four reporting defects, corrected here and in the report; the code is untouched.

1. **`#1256`'s rationale was inverted.** The fork's change *is* the `b != ACCESS_COMMON` clause, which our `barriers.rs` already carries;
   the guard it keeps and we dropped is `b != ACCESS_NO_ACCESS`, inert against our non-zero `NO_ACCESS` sentinel. "Nothing to take"
   over-claimed by one test: the fork's dedup-level both-orders case has no twin here, and the report now names it as the one thing
   worth taking. The PR also re-adds the access-level `assert!(access_covers(ACCESS_COMMON, ACCESS_COMMON))`, which our block lacks:
   harmless, one line pinning the `a == b` arm, and not a test the verdict counts.
2. **`#1291`'s subject was misnamed.** It does not rewrite `write_shift` or `SLOT_STRIDES_COUNT`; it widens `Shifts<B>::new`'s visibility
   and adds `null_for_retired`/`write_null`, rewriting the two staging drops. Two `#[ignore]`d device tests come with it, not one
   (`retired_slots_clear_the_descriptor_after_the_last_list`, behind `#[cfg(feature = "diagnostics")]`, and
   `retired_per_frame_slot_goes_back_with_no_shift`, which is the one asserting `shift() == 0`). The real collision is stronger
   than "same crate": the stride
   dword `lane/s13-restore` redefines is the one `#1291` zeroes to clear a retired slot. The stale claim that the worktree was mid-merge-conflict
   is gone — it is clean.
3. **The tag count is 18, not 14**, local and remote.
4. **The gate table now carries the plain library arms** (default, and `--features diagnostics`) beside the `--tests` ones, for the two
   crates the picks touch, and names the `larp-gpu` Wine serial as the gate port B still owes: a check is not a build gate.

## Next scout

`main` is still `3b762b7`, so the commit range is still empty — start with `pulls?state=open` on the fork, sorted by
`updated`, and anything above 2026-12-14T23:38Z is new. Where a PR re-ports a larpcity commit, diff it against `../larp`
first and take the merged source: that is the only thing that paid in this batch.

## What landed on master, and the one commit that did not

Merged by cherry-pick: `871edf1c`/`295d6716` (the thick 3D slab layout — the live `slices = 1` bug) and the three
record commits. **`e25564f9` (`LARP_COPY_SLAB`) was dropped as a duplicate**: `scout/vodka` landed the same switch
first (`e81f8ccc`), and it is the superset — it also joins `RUNTIME_ONLY`, without which the first A/B arm would
re-describe the whole pipeline cache (the S20 trap). This branch carried no `manifest.rs` change, so landing it
first would have shipped exactly that. Its diagnosis wording ("a device-removed blamed on a slab's heap") was kept
and folded into that switch's `docs/environment-variables.md` row instead.
