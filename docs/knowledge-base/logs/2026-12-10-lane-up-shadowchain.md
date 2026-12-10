# Lane up-shadowchain — the four-commit shadow chain (#4178, #5122, #5470, #5561)

Worktree `worktrees/up-shadowchain`, branch `lane/up-shadowchain`, base `032f0e15`. Four upstream
commits from `larpcity/larp` (`git fetch https://github.com/larpcity/larp main`), each its own
`cherry-pick -x` commit. No game launch, no Wine, no Windows test binary.

| ours | upstream | PR | state |
|---|---|---|---|
| `5a8ce168` | `549b0dfc` | #4178 cache `heap_buffers` published spans, skip unchanged slots, replace WHOLE map | applied clean |
| `0dafc81d` | `cdaa2a7` | #5122 a relay's reference takes only what reached title memory | applied clean |
| `3f4051b7` | `db1f46b` | #5470 retire removed/replaced shadows outside `BUFFERS.write()` | applied clean |
| `ba572b24` | `1af474ed` | #5561 register carded copies in `CARDED` before publishing `entry.shadow` | applied clean |

Plus the commit that adds this file. Total: `draw.rs` +521, `shadow.rs` +467, `host.rs` ±10.

## The brief's order is not the chain's order

The four are one lineage: `549b0dfc → cdaa2a7 → db1f46b → 1af474ed` (`git merge-base
--is-ancestor` on every pair), all after our base, none after the tip's own later work. Taking
`1af474ed` second, as the brief lists it, conflicts by construction: its test hunk is appended after
`mod retire_tests`, which `db1f46b` introduces. Taken in ancestry order the conflict never occurs.
That is the only deviation from the brief, and it is a reordering, not a subset.

## Conflicts: one, and it was the order

With `1af474ed` tried in the brief's position, the cherry-pick conflicted at the end of
`shadow.rs` (our side empty, theirs `mod retire_tests` + `mod carded_tests`). Aborted, no
resolution needed. In ancestry order: no conflict in any of the four. `draw.rs` and `host.rs`
auto-merged (`Автоматичне злиття`), `shadow.rs` likewise.

Checked rather than assumed — each commit's diff against upstream's:

```
diff <(git show <upstream> --format='') <(git show <ours> --format='')   # per file
```

Identical for every file except `index` lines and hunk line numbers (ours sit 89–107 lines earlier
because we do not carry upstream's unrelated draw.rs/host.rs drift between `645cc19` and
`549b0dfc^`). **No hunk dropped, none rewritten, no test adapted.**

## Why there was nothing of ours to resolve against

`git diff --stat 645cc19 032f0e15 -- crates/larp-gpu/src/{shadow,draw,host}.rs` → `host.rs` only,
+361/−29. shadow.rs and draw.rs at our base are byte-identical to upstream `645cc19`; the fed-heap
model (`heapfeed`, `Plan::Fed`, `fed_for`) is upstream's own, imported whole on 2026-12-06. So this
lane resolved nothing of ours: the conflicts it could have met were upstream's drift, and there
were none.

Call shapes upstream leans on, checked: `host::write_mapped(...) -> bool` is base-identical here and
our extra caller (`copyback/readbacks.rs:588`) discards the bool, correctly;
`host::retire` here has base's queued-retirement contract (`SUBMIT_WINDOW`/`REGISTERING`, upstream's,
not ours), so #5470's "outside `BUFFERS.write()`" property lands as upstream wrote it;
`Picks`/`Picked`/`Span` gained a generic copy-type parameter used only by tests.

## The 2 s window release is still here, and this set does not close it

`shadow.rs:1655` `let_go_idle()` still runs larpcity `9d68c33`: when
`used + reserve >= target()`, a mapped or card-backed window's idle limit becomes
`idle_ms.min(2_000)` (`:1667-1668`, used at `:1674`). larp-amd reverted this (`a3c5441`) after a
fault in a freed heap of placed buffers (#236). It is **upstream's code at the tip too**
(`git log -S vram_idle_ms 645cc19..FETCH_HEAD -- shadow.rs` is empty; `FETCH_HEAD:shadow.rs:1764` is
the same line), and by our own F3 numbers it is live here (14,440 of 15,014 MB → target 14,076,
used+reserve 15,378 → tight).

None of the four touches that threshold. What they fix is the ordering around it: a carded copy is
in `CARDED` before `entry.shadow` is published (`:4687`, with no map guard held); a removed or
replaced copy is retired with `BUFFERS.write()` released (`insert_entry`/`unregister_from`,
`:4109`/`:4122`); a relay's reference takes only runs that reached title memory (`take_stored`,
`:732`). So the class the fork hit loses three of its staleness/free-under-holder routes, and the
release arm itself fires exactly as before. If the 2 s arm is what faults, this set alone does not
prove it closed — we have never seen a fault, and the release counters are diagnostics-only.

## Tests: 13 added, all upstream's, none run here

`#4178` 7 (cached-span identity and churn, both frame gates incl. saturation, `Picked::same`,
`unheard`, and one `#[ignore]` microbenchmark), `#5122` 2 (`take_stored`, a `VirtualAlloc` store
test), `#5470` 2 (`unregister_from` lock order, `insert_entry` replacement), `#5561` 2
(`note_carded_in`/`card_dirty_from` pruning, and the ordering race test
`carded_registration_is_visible_as_soon_as_shadow_is_published`).

No test of our own: #5561 already carries the "carded copy is in `CARDED` before its
`entry.shadow` is published" property as a race test over the pair production uses, and a pure
predicate over the real table is unreachable without a device (`lookup` makes a `Shadow` through
`window_mapped_for` → D3D12).

## Gate

```
systemctl --user list-units 'gta6-*' --state=running --no-legend    # empty before every check
cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc                        # clean
cargo check … -p larp-gpu --features diagnostics                                        # clean
cargo check … -p larp-gpu --tests                                                       # clean (compiles only)
cargo check … -p larp-gpu --tests --features diagnostics                                # clean
cargo check … -p larp                                                                    # clean
```

No warnings in any of the five. Nothing was executed: the Windows test binary is the
orchestrator's, and none was built or run.

## Next gate for the orchestrator

1. Cherry-pick order and diffs are settled; merge `lane/up-shadowchain` as four commits (each is
   independently revertable; `#5470` before `#5561` is required textually).
2. `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` (+ `--features diagnostics`)
   from the integration branch — already clean here at `ba572b24`.
3. Windows unit run of `larp-gpu`: the 13 new tests, of which the two `#5561` ones are the ones
   that matter (a race test and a mock-table sweep). Expect `store_runs`/`take_stored` to be
   exercised only by the `VirtualAlloc` test.
4. A run is the only thing that can speak to the frame-time claim of #4178 (the pass' cached spans
   and the `whole_due` stamp replace ~80,000 hashed slots and a global map per frame). Watch, on a
   diagnostics build: the heap-pass line (`HEAP_PASS_VIEWS`, pass count per frame), `HEAP_SWEEP_FOUND`
   (must stay 0: the `unheard` sweep now reads the kept slot instead of a taken one), and the
   `sweep: N host copies of windows … let go` trail — that last is the 2 s arm's own counter and the
   one figure that would say whether it ever fires with card-backed windows. No perf claim is made
   here.
5. Adjacent, not taken, tested for applicability: `b99238c7` (#5646, lock-free `card_dirty` fast
   path) applies cleanly on top of #5561 and is the cheapest follow-on; `f22954ef` (#5504) and
   `7605b88d` (#5664, the `WHOLE_PASS` stall between sibling recorders) both conflict on draw.rs and
   need `f22954ef` first plus a manual rebase.
