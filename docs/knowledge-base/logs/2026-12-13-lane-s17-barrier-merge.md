# Lane s17-barrier-merge — a call's global barriers, deduplicated and merged

Branch `lane/s17-barrier-merge`, worktree `worktrees/s17-barrier-merge`, cut from master `b806bc5e`.
Port of larp-amd `5414ec2`'s `LARP_BARRIER_MERGE` — that function and its tests only, out of a 697-file
re-base. Register row **S17**.

Nothing was launched, no game was run, no Windows test binary was built or run, no game data was read or
written, nothing merged, pushed or rewritten. `docs/knowledge-base/TODO.md`, the work register and the
performance tracker are untouched; the register's row for this lane stays `queued` and this is the text it
gets instead.

## The state before

`crates/larp-gpu/src/barriers.rs` had no dedup at all. Every buffer entry of a title call became a global
barrier on the host, as stated: the same four values twice, two entries differing only in their access
masks, and an entry that a broader entry in the same call already ordered on both sides. The file's own
module doc said so in as many words — "one per entry with its four values unchanged". The file matched
the fork's pre-4.7 shape far better than any other large file, but it is still 428 changed lines from
upstream `7ef5a17b`'s parent (this is the figure lane s5 measured for the same file), so what follows is a
hand-fit, not a paste.

## The rules, one line each

| rule | function | test |
|---|---|---|
| an entry identical to one already kept goes; the first of two stays | `dedup_globals_with` step 2 | `dedup_globals_removes_duplicates_and_collapses_under_full` |
| two entries with identical sync masks union both access slots into one barrier, taken only if the combined pair still passes `Global::global_takes()` | `merge_access`, step 1 | `dedup_globals_merges_same_sync_and_prunes_subsumed_safely` |
| `COMMON` absorbs a specific access on either side | `merge_access` | `sync_and_access_covers_are_conservative`, `dedup_globals_subsumes_via_aggregates_and_common` |
| the converse does not hold: a specific mask never covers `COMMON` ("any access"), which is the widest side and implied by no narrower one | `access_covers` | `sync_and_access_covers_are_conservative`, `a_specific_access_never_covers_any_access` |
| a `NO_ACCESS` side is never unioned away — it flushes and invalidates nothing, so unioning invents work — and an entry naming it is covered only by itself, never subsumed, `FULL` included | `merge_access`, `access_covers` | `dedup_globals_preserves_no_access_and_split_entries` |
| coverage needs *both* sync slots (`ALL`, or the spec's aggregates expanded: `DRAW` over INDEX_INPUT/VERTEX/PIXEL/DEPTH_STENCIL/RENDER_TARGET, `ALL_SHADING` over VERTEX/PIXEL/COMPUTE) and every bit of both access slots | `expand_sync`, `sync_covers`, `covers` | `expand_sync_covers_draw_and_all_shading_aggregates`, `sync_and_access_covers_are_conservative` |
| an aggregate's constituents do not claim the aggregate bit back, so coverage stays conservative | `expand_sync` | the same test (DRAW must not claim compute shading; ALL_SHADING must not claim depth-stencil) |
| split halves (`SYNC_SPLIT` either slot) are never merged, never coverers, never dropped, and keep their pairing beside a `FULL` | `has_split` | `dedup_globals_preserves_no_access_and_split_entries` |
| `FULL` drops what it covers and nothing else: an entry naming `NO_ACCESS` is kept beside it | `dedup_globals_with` | `dedup_globals_preserves_no_access_and_split_entries`, `dedup_globals_removes_duplicates_and_collapses_under_full` |
| two entries that cover each other (`DRAW` against `DRAW\|RENDER_TARGET`) leave one behind, never none | `dedup_globals_with` step 2 | `dedup_globals_keeps_one_of_two_entries_that_cover_each_other` |
| no call loses a flush: every dropped entry is covered by a kept one, over a seeded walk of the space the pass sees | `dedup_globals_with`, `covers` | `dedup_globals_never_drops_an_entry_nothing_covers` |
| the switch off is the identity, duplicates and a `FULL` beside others included | `barrier_merge_setting`, `barrier_merge_enabled` | `barrier_merge_kill_switch_restores_todays_behaviour` |

The pass runs in `title_groups` after `read.widen()` and `read.host_access()`, so it merges the values that
will actually be recorded and that `host_access` already forced to a pair D3D12 takes; a merged candidate
is then re-checked against `global_takes()` before it is accepted.

The **risk** this carries, stated plainly: a wrong subsumption drops a real flush, which is missing pixels,
or a race where the host is strict. RADV is strict. Every rule above that could widen a drop is therefore
written to fail closed (coverage on all four slots, aggregates not claimed back, `NO_ACCESS` and split
entries excluded), and the switch below exists so a run can be taken both ways.

## What the kill switch restores

`LARP_BARRIER_MERGE=0` (trimmed; anything else, unset included, leaves the pass on) makes
`dedup_globals_with` return without touching `kept`. Every entry is then recorded exactly as the call
stated it — **this tree's** behaviour before the pass existed. That is a deliberate difference from
`5414ec2`: the fork's off arm still ran its exact-duplicate removal and its `FULL` collapse, because its
tree had those already; this tree's off arm has nothing to leave on, so off is the identity. One variable,
one arm, nothing else different.

## What was not a paste (five deviations, each deliberate)

1. **Off is the identity.** The fork's off arm kept dedup and the `FULL` collapse (above).
2. **Step 2 does not drop a pair that covers itself.** See the measured section below. This is a
   correctness fix, and it is the only change to the algorithm the brief asked to lift.
3. **The call site is after `host_access`, not after a `coalesce`.** The fork called `read.coalesce()`
   before `host_access()` and `dedup_globals()` after it. This tree has no `coalesce` (the fork added it in
   the same re-base, for a different problem, and none of it is ported); the pass lands after
   `host_access()` on the values as they will be recorded.
4. **The tests are `mod merge_tests`.** `5414ec2` added a second `#[cfg(test)] mod tests` to the same file,
   which is a duplicate module name and cannot compile; this file has one `tests` module already.
5. **A counter, `stats::GLOBAL_ENTRIES`** (`COUNTERS` 36 → 37), added to the `title barriers per frame`
   line as `… kept as global barriers, <M> of them recorded after the merge pass …`. Without it a run
   cannot read the pass's effect at all, and the acceptance below would be unverifiable from a log. And
   `LARP_BARRIER_MERGE` joins `RUNTIME_ONLY` in `crates/larp-gpu/src/pipeline/manifest.rs`, so the A/B arm
   does not invalidate the warm pipeline manifest — the defect lane s20 fixed, and an A/B of this pass
   would otherwise pay a full re-describe on one arm.

## The measured RED

Commit `d289fe01` — the eight tests alone, ahead of the pass they pin. Two measurements, because the
tree's gate cannot run a Windows test binary and a compile failure alone says only that the names are
absent:

**1. The tree's gate** — `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`:
**rc=101, 66 errors, lib test target only**, each one the pass's absence:

| missing | errors |
|---|---|
| `dedup_globals_with` | 16 |
| `SYNC_DRAW` | 8 |
| `sync_covers` | 6 |
| `access_covers` | 6 |
| `SYNC_VERTEX_SHADING` | 5 |
| `barrier_merge_setting` | 5 |
| `SYNC_SPLIT`, `SYNC_PIXEL_SHADING`, `merge_access`, `expand_sync` | 4 each |
| `SYNC_RENDER_TARGET` | 3 |
| `SYNC_INDEX_INPUT` | 1 |

**2. The rules run natively** — `/home/manse/.hermes/cache/scratch/s17/extract.py` lifts the committed
test module and the committed implementation out of `barriers.rs` **by marker, not by hand** (so the
harness cannot drift from the file: line ranges are re-read on every run), compiles them for the host, and
runs them as `#[test]`s. The *before* arm has no pass — `dedup_globals_with` is a no-op, which is exactly
what `title_groups` did before the pass — and the tests that name the pass's own helpers are dropped from
it (they cannot be expressed against an absent API). **That arm belongs to `d289fe01` only**: once the
pass is committed the file has no "absent API" version left to build, so a before arm at a later commit is
not this measurement. It reported:

```
test result: FAILED. 0 passed; 5 failed; 0 ignored      [at d289fe01]
  dedup_globals_keeps_one_of_two_entries_that_cover_each_other
  dedup_globals_merges_same_sync_and_prunes_subsumed_safely
  dedup_globals_preserves_no_access_and_split_entries
  dedup_globals_removes_duplicates_and_collapses_under_full
  dedup_globals_subsumes_via_aggregates_and_common
```

Each fails with its diff, e.g. the dedup test with five entries left where it wants two, the subsumption
test with `[(VERTEX_SHADING, PIXEL_SHADING), (DRAW, DRAW)]` where it wants `[(DRAW, DRAW)]`. The *after*
arm at the same commit, same test bodies:

```
test result: ok. 8 passed; 0 failed; 0 ignored           [at d289fe01]
```

The equivalent measurement for a later commit runs the *new* tests against the *old* implementation —
`extract.py` takes a second file for the implementation region alone — which is how the verifier round's
RED below was taken.

### The fork's step 2 drops both, measured on its own algorithm

`5414ec2`'s step 2 tests every entry against every other and drops an entry when any other covers it;
mutual coverage is closed by an equality special-case (`!(g == other && i < j)`), which only holds for
*identical* entries. Two distinct entries can cover each other — `DRAW` and `DRAW|RENDER_TARGET` expand to
the same scope set — and then both are dropped. A third harness (`fork.rs`, the extracted implementation
with only step 2 substituted by the fork's pairwise version) shows it:

```
dedup_globals_keeps_one_of_two_entries_that_cover_each_other ... FAILED
  assertion `left == right` failed: one of two mutually covering entries must survive: []
  left: 0   right: 1
test result: FAILED. 7 passed; 1 failed
```

That is a `Barrier` call that records **no** global barrier for either entry — the dropped-flush case the
brief named. Step 2 here walks the entries once, drops an entry only when a *kept* entry covers it, and
drops a kept entry only in favour of one that covers it, so the recording is never emptied and every
dropped entry's flush is still named by one that is kept.

## The verifier round: `access_covers` read "any access" as covered by anything

The first cut of this lane shipped a default-on correctness defect, found by the verifier before the
merge. `access_covers`'s bitwise clause was `a & b == b`, which is **trivially true when `b` is
`ACCESS_COMMON`** (0), so every specific access mask was read as covering "any access". Measured on
`34a76dc5` with a probe over the committed text:

```
access_covers(SR,  COMMON) = true
access_covers(UAV, COMMON) = true
dedup([DRAW/any, ALL/SR])  = [Global { sync: [1, 1], access: [128, 128] }]
the any-access entry survived: false
```

A call stating `{[DRAW,DRAW],[COMMON,COMMON]}` beside `{[ALL,ALL],[SR,SR]}` recorded only the shader-read
entry: a strictly weaker barrier dropped the one that names any write before and any access after — the
dropped-flush class this pass exists not to produce, and the opposite of what `merge_access` does, where
`COMMON` absorbs. `Read::host_access` produces `[COMMON,COMMON]` entries on any call whose pair D3D12
refuses, so this was routine, not exotic.

The fix is the one the verifier specified: `a == b || (a == ACCESS_COMMON && b != ACCESS_NO_ACCESS) ||
(a != ACCESS_NO_ACCESS && b != ACCESS_COMMON && a & b == b)`.

Three more things the round changed, each with the measurement that shows it:

1. **The pins the suite lacked.** `access_covers` had no case with the covered side any access; the
   `FULL` branch dropped every non-split entry without consulting `covers`, so a `NO_ACCESS` entry went
   beside a `FULL` (unreachable — `host_access` rewrites the pair first — but the opposite of the rule
   stated in three places). `FULL` now keeps what it does not cover, and `{NO_ACCESS}` beside `FULL` is a
   test.
2. **The split guard was unpinned.** The old case put the narrow entry first and its split could not cover
   anything, so deleting `!has_split(a)` from `covers` left all eight tests green. The pair is now a broad
   split (`sync: [ALL, ALL|SPLIT]`, `access: [COMMON, COMMON]`) on either side of a narrower entry, and the
   mutation is red: deleting the guard drops the narrower entry and the test fails
   (`9 passed; 1 failed`, `left: [ALL, ALL|SPLIT]` alone where both are expected).
3. **A walk of the space the pass sees.** `dedup_globals_never_drops_an_entry_nothing_covers` builds 4000
   calls from a fixed-seed xorshift walk over `SYNC_IMAGE`'s bits (one to three a side, as the title ORs
   its pending ones) and access pairs put through `Read::host_access`'s rewrite, asserts no call records
   nothing, and asserts every dropped entry is covered by a kept one. Run against the pass as committed
   before the fix — `extract.py` with the implementation region from `96f6dca5`'s parent — it reported
   **13 of 4000 calls dropping an entry nothing kept covers**, and 1946 entries dropped in all; after the
   fix, **0 uncovered** and 1272 dropped. The 674-entry difference is what the defect was silently
   discarding.

The same harness on the two trees:

```
before the fix (34a76dc5's pass, this round's tests):  FAILED. 6 passed; 4 failed
    a_specific_access_never_covers_any_access                     (the any-access entry dropped)
    sync_and_access_covers_are_conservative                       (!access_covers(SR, COMMON))
    dedup_globals_preserves_no_access_and_split_entries            ([FULL] alone, NO_ACCESS gone)
    dedup_globals_never_drops_an_entry_nothing_covers              (13 of 4000 uncovered)
after the fix (96f6dca5):                              ok. 10 passed; 0 failed
```

## Gates — what ran

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc=llvm-lib`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, the three `LIB` paths), `CARGO_BUILD_JOBS=1 nice
-n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`, `--locked`, no `leotux*` unit active (checked before
every run):

| gate | tree | result |
|---|---|---|
| `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests` | `d289fe01` (RED) | **rc=101**, 66 errors (above) |
| the same | `34a76dc5` | **rc=0**, 0 warnings, `Finished` in 17.26 s (first run) |
| the same, no `--tests` | `34a76dc5` | **rc=0**, 0 warnings, 14.22 s |
| the same, `--tests --features diagnostics` | `34a76dc5` | **rc=0**, 0 warnings, 32.76 s |
| the same, `--features diagnostics` | `34a76dc5` | **rc=0**, 0 warnings, 15.01 s |
| `--release`, no `--tests` | `34a76dc5` | **rc=0**, 0 warnings, 32.64 s |

All five green arms were re-run after the `RUNTIME_ONLY` line landed: 8.03 s, 4.23 s, 8.52 s, 3.58 s and
32.64 s (the release arm). At this record's tree (`96f6dca5`'s source, the fix in), forced past the
fingerprint so `Checking larp-gpu` prints, the five arms came back **rc=0, 0 warnings** in 6.46 s
(`--tests`), 2.77 s (library), 10.87 s (`--tests --features diagnostics`), 3.68 s (library, diagnostics)
and 8.29 s (`--release`). A second run at this record's HEAD read 6.82 s, 2.40 s, 6.35 s, 2.83 s and
9.83 s with the same rc and warnings (wall-clock, so the seconds move between runs; the rc and the warning
count do not).

The native harness at this record's source: **10 passed, 0 failed** — the eight of the first round, the
specific-access pin and the walk (which reports `4000 calls, 13837 entries, 1272 dropped by the pass, 0
uncovered`). The same harness against the pass as committed before the fix: **6 passed, 4 failed**
(`13` uncovered). The before-arm `0 passed; 5 failed` figure is `d289fe01`'s, as stated above.

The nine `tests/test_docs_*.py` gates were run after the docs row and again after this record was written:
all OK.

Tests' names, for the gate run:
`barriers::merge_tests::expand_sync_covers_draw_and_all_shading_aggregates`,
`barriers::merge_tests::sync_and_access_covers_are_conservative`,
`barriers::merge_tests::dedup_globals_merges_same_sync_and_prunes_subsumed_safely`,
`barriers::merge_tests::dedup_globals_subsumes_via_aggregates_and_common`,
`barriers::merge_tests::dedup_globals_preserves_no_access_and_split_entries`,
`barriers::merge_tests::dedup_globals_keeps_one_of_two_entries_that_cover_each_other`,
`barriers::merge_tests::a_specific_access_never_covers_any_access`,
`barriers::merge_tests::dedup_globals_never_drops_an_entry_nothing_covers`,
`barriers::merge_tests::barrier_merge_kill_switch_restores_todays_behaviour`,
`barriers::merge_tests::dedup_globals_removes_duplicates_and_collapses_under_full` — ten in all;
`a_specific_access_never_covers_any_access` and `dedup_globals_never_drops_an_entry_nothing_covers` are the
verifier round's.

`rustfmt --check` is not this file's gate: master's own lines do not pass it. The added lines follow the
file's wrapping.

## Commits

| commit | what |
|---|---|
| `d289fe01` | `test(gpu/barriers)`: the eight tests alone — the measured RED above |
| `34a76dc5` | `feat(gpu/barriers)`: the pass, the six sync bits, the call site, the counter and its figure, the module doc, `LARP_BARRIER_MERGE` in `RUNTIME_ONLY` |
| `1272891a` | `docs`: the switch's row in `docs/environment-variables.md` |
| `e3ef4d18` | `test(gpu/barriers)`: the verifier round's pins and the walk of the space — 6 passed, 4 failed against `34a76dc5`'s pass |
| `96f6dca5` | `fix(gpu/barriers)`: `access_covers` never lets a specific mask cover any access; the `FULL` branch keeps what it does not cover; both doc comments |
| `2d8f311a` | `docs`: the switch's row states the invariant, not inputs that cannot reach the pass |
| this file's commit | `docs(knowledge-base)`: this record (it cannot name itself) |

## What a run must read

A diagnostics build (`--features diagnostics`), the same save and the same spot, twice: `LARP_BARRIER_MERGE`
unset, then `0`.

1. **The pass's effect, from the two figures of the `title barriers per frame` line**: `… kept as global
   barriers <N>, <M> of them recorded after the merge pass …`. With the switch unset `M` must be below `N`
   (the pass's saving is their difference); with `0` **`M` must equal `N`, and both must equal the `N` a
   build of master reads** at the same spot — that is what "restores today's behaviour" means in a log.
   If `M` equals `N` with the switch unset, the pass is not running: check the arm's environment before
   anything else.
2. **Barriers per frame falls.** The unit is the recorded global barriers, i.e. `M` in item 1, and the
   per-frame `host barrier calls` need not move (the pass changes entries inside a call, not the number of
   calls). The diagnostics report's `title barrier entries per frame by their values` table counts what was
   **read**, before the pass, so it will not fall and must not be read as the measure.
3. **No tearing, no missing pixels, at a fixed viewpoint.** The same viewpoint and the same frame number in
   both arms, images held against each other: the pass must be invisible. This is the only check that
   speaks to the risk the merge carries, and it is the one a wrong subsumption breaks first.
4. **Nothing new in the log.** No `host GPU device removed after a submission of …`, no D3D12 debug-layer
   report of an invalid barrier (id 1331 and its neighbours), and no new `any access` count: `ANY_ACCESS`
   (`of them given any access`) must not rise with the pass on — a merge is not allowed to create entries
   that `global_takes()` refuses.

## What this lane could not verify

- **That the ten tests pass as the crate's own tests.** No Windows test binary may be built or run here.
  What is measured is that the test target does not build on `d289fe01`, builds on `34a76dc5` and on the
  fix (five arms, both feature sets, warning-free), plus the same test bodies and the same implementation
  text run natively for the host: `d289fe01`'s before arm 0 passed / 5 failed, the first round's pass 8
  passed, the fix round 10 passed (and 4 of the 10 failing against `34a76dc5`'s pass). Nothing ran as the
  crate's own `#[test]`s.
- **That the walk's space is the title's.** It is the *pass's* input space as `Read::take` and
  `Read::host_access` leave it — sync bits from the title's mapping, access pairs D3D12 accepts. It cannot
  say the title's calls have the distribution the walk assumes, and it says nothing about `NO_ACCESS` or
  `SYNC_SPLIT` inputs, which it never generates (they cannot reach the pass); those two are held by unit
  pins instead, which is why the `FULL`-beside-`NO_ACCESS` case is a test and not part of the walk.
- **That the pass helps anything on this box.** No run was taken, so there is no figure for how many
  entries a call holds before and after. The claim is structural: the title states duplicate and
  overlapping buffer entries per call (the diagnostics' value table is where a run reads it), and the pass
  removes them. Whether that is a measurable frame-time change is exactly what items 1 and 2 of the
  acceptance are for.
- **That a merged pair is legal for the runtime.** Every merged candidate passes `Global::global_takes()`,
  which is this file's model of the runtime's two known refusals, not the specification and not the debug
  layer; nothing in this lane ran either. A merge that `global_takes()` accepts and the runtime refuses
  would be a new failure mode introduced here, and no gate can see it without a device.
- **That subsumption through `expand_sync` is safe on this runtime.** It takes the spec's aggregate scopes
  at their word (Microsoft's `D3D12EnhancedBarriers.md`, "Aggregate Synchronization Scopes"), and
  vkd3d-proton translates those bits; if a stage the aggregate names is not in fact ordered by the host,
  dropping the narrower entry loses that ordering. Similarly, a kept `DRAW` entry stands in for a dropped
  `DRAW|RENDER_TARGET` one on the strength of that expansion.
- **That dropping an entry never removes the only ordering for `orders_indirect`.** `Read::orders_indirect`
  is set when an entry is read, before the pass, and is left as it was: a coverer always covers the
  dropped entry's sync-after slot and its access-after mask, so the flag stays conservative either way —
  but this is an argument, not a test. No test pins it and no run has.
- **That the settings and the launcher need nothing.** `LARP_BARRIER_MERGE` is read straight from the
  environment, so no launcher change was needed; but neither `play.sh` nor `linux/run.sh` knows the name, so
  an A/B through the launcher means setting it in the environment the launcher inherits. That this is
  passed through to the layer is read at `linux/run.sh`, not tested.
