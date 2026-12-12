# Lane up-shadowchain — the four-commit shadow chain (#4178, #5122, #5470, #5561)

Worktree `worktrees/up-shadowchain`, branch `lane/up-shadowchain`, base `032f0e15` (rebased onto
`87733976`). Four upstream commits from `larpcity/larp` (`git fetch https://github.com/larpcity/larp
main`), each its own `cherry-pick -x` commit. No game launch, no Wine, no Windows test binary.

| ours (after the rebase) | upstream | PR | state |
|---|---|---|---|
| `898a2520` | `549b0dfc` | #4178 cache `heap_buffers` published spans, skip unchanged slots, replace WHOLE map | applied clean |
| `386a80e0` | `cdaa2a7` | #5122 a relay's reference takes only what reached title memory | applied clean |
| `af0e1ad9` | `db1f46b` | #5470 retire removed/replaced shadows outside `BUFFERS.write()` | applied clean |
| `28fb0a0c` | `1af474ed` | #5561 register carded copies in `CARDED` before publishing `entry.shadow` | applied clean |

Plus the commit that adds the tests below, their follow-up (the mock's reference count), and the
commits that add and correct this file. The import is `draw.rs` +521, `shadow.rs` +467, `host.rs`
±10; the tests are a further `shadow.rs` +366 and are ours, not upstream's.

## The brief's order is not the chain's order

The four are one lineage: `549b0dfc → cdaa2a7 → db1f46b → 1af474ed` (each an ancestor of the next,
checked with `git merge-base` on every pair), all after our base, none after the tip's own later
work. Taking `1af474ed` second, as the brief lists it, conflicts by construction: its test hunk is
appended after `mod retire_tests`, which `db1f46b` introduces. Taken in ancestry order the conflict
never occurs. That is the only deviation from the brief, and it is a reordering, not a subset.

## Conflicts: one, and it was the order

With `1af474ed` tried in the brief's position, the cherry-pick conflicted at the end of
`shadow.rs` (our side empty, theirs `mod retire_tests` + `mod carded_tests`). Aborted, no
resolution needed. In ancestry order: no conflict in any of the four. `draw.rs` and `host.rs`
auto-merged (`Автоматичне злиття`), `shadow.rs` likewise.

## The deltas are byte-identical; `draw.rs` is not

Checked rather than assumed — each commit's diff against upstream's, per file, the commit header
taken off and the two compared line by line with `diff`.

The delta of every file is identical but for `index` lines and hunk line numbers (ours sit 89–107
lines earlier because we do not carry upstream's unrelated `draw.rs` drift between `645cc19` and
`549b0dfc^`). **No hunk dropped, none rewritten, no test adapted.** That is a statement about the
deltas.

**It is not a statement about the files, and for `draw.rs` reading it as one would be wrong.**
`shadow.rs` and `host.rs` at our base are byte-identical to upstream's at `549b0dfc^`; `draw.rs` is
not. Our base carries upstream `645cc19`'s `draw.rs`, and upstream's `draw.rs` moved **133 lines
(129 insertions, 4 deletions: `git diff --stat 645cc19 549b0dfc^ -- crates/larp-gpu/src/draw.rs`)**
in five commits before `549b0dfc`:

| upstream | what it puts in `draw.rs` |
|---|---|
| `fab4a9d7` | `vertices_fit` — `rectangles()`'s vertex range bounded in u64 |
| `fe21e45c` | `sized_for` — a table's list built whole when the list before has words or places of another size |
| `adeaab51` | `names_the_same` — the same when the list before is short of records |
| `038c34ec` | the `USER_ZERO` arm — a user-data read counted and zeroed (#433, NVIDIA mesh shaders) |
| `437167f3` | `Merge release/v1.3.0 into main`, the merge that carried the four above to main |

So this lane carries #4178's 521 lines and **not** `names_the_same`/`sized_for`, `vertices_fit`, the
short-of-records build-whole fix or the `USER_ZERO` arm. The cherry-pick applied cleanly because the
two sides' hunks are apart; that is not the same as the file matching upstream's. A later reader must
not think we carry those five: taking one here is its own import, in ancestry order, checked the same
way. (None of the five is needed by #4178 — they are what makes our hunks sit 89–107 lines earlier,
nothing more.)

And at the *tip* of this lane `shadow.rs` is no longer byte-identical to upstream either, for a
different reason: the tests at the end of it are ours (see "The six"), so an upstream commit touching
that region will conflict there. Both are stated so that the next reader checks rather than assumes.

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

## Tests: the 13 imported, and the six that close four of the five

The four commits bring 13 tests of upstream's: `#4178` 7 (cached-span identity and churn, both frame
gates incl. saturation, `Picked::same`, `unheard`, and one `#[ignore]` microbenchmark), `#5122` 2
(`take_stored`, a `VirtualAlloc` store test), `#5470` 2 (`unregister_from` lock order, `insert_entry`
replacement), `#5561` 2 (`note_carded_in`/`card_dirty_from` pruning, and the ordering test).

A fresh verifier then measured five mutations of the actual bugs surviving those tests. Four of them
die below, tests only — no line of the imported hunks changed. The fifth, `whole_at` as a map keyed
by `Shadow::id`, is **declared, not killed**, and cannot be by behaviour (the last bullet below says
why). Two more things are stated where they belong: #5561's order is pinned at the boundary a test
can hold (the test's writer), not inside `lookup`, which no test reaches without a device; and
`insert()`'s deferral, the brief's sixth item, is not pinned. Every gap, with the three-line seam
that would close it, is at the end.

### A copy with no device

`mod test_copies` (bottom of `shadow.rs`) builds the states these decisions act on without a D3D12
device: a `Shadow` whose `buffer` is a mock COM object that answers `AddRef`/`Release` and counts
anything else (`ASKED`, asserted 0 by every test that uses it; the same shape as `host`'s mock
command list in `pix_test_support`), whose `data` and title memory are `VirtualAlloc` pages of the
test's own, and whose snapshot and card side are those of a real copy. A page made `PAGE_READONLY`
stands in for *title memory the title decommitted under us*: readable, so `host::read_into`
succeeds and the merge reaches the store, and not writable, so `host::write_mapped` refuses it —
under Wine by the write check `write_mapped`'s own comment names, on Windows by
`NtWriteVirtualMemory`. The two counters the drop takes back (`SMALL`, `CARD_BYTES`) are added by
the makers, so a test leaves the memory line where it found it.

The mock objects are never freed (`Box::leak`), their reference count is pinned at zero so a second
release is counted instead of wrapping, and one test reads the count around a drop: a copy that kept
its buffer's reference, or gave it back twice, fails rather than passing silently. The mock's own
release is the only thing that could hide that — freeing at zero meant no count to read and a
double release writing into freed memory.

### The six, and the mutation each kills

| test | mutation it kills |
|---|---|
| `store_tests::a_store_counts_the_runs_that_landed_and_names_the_ones_that_did_not` | `store_runs` (`:697`) counting every run stored and keeping no `failed` list: one run lands in a writable page, the next crosses into a read-only one; `stored` must be 8, not 16, `failed` must name `(0x1010, 8)`, and the page must show the first stored and the second not. Also the empty case: no runs, no address touched. |
| `relay_tests::a_relay_keeps_the_snapshots_bytes_where_the_run_did_not_reach_title_memory` | `relay_merge` (`:2586`) back to `held.copy_from_slice(now)`: title memory refuses the run, so the snapshot must keep what it held — and still differ from the card's bytes, which is what makes the next relay store them again. The mutant writes the card's bytes into the reference; the assert fails. |
| `relay_tests::a_relay_takes_the_runs_that_reached_title_memory` | the other direction, so the take cannot be dropped instead of the copy: the run lands, and title memory and the snapshot must both hold it. Also that the copy gives its buffer's one reference back exactly once (count 1 before the drop, 0 after, no release past the last). |
| `relay_tests::a_card_relay_keeps_the_cpu_sides_bytes_where_the_run_did_not_reach_title_memory` | `card_merge_relay` (`:3385`) copying every part unconditionally: the run fails, and `card.dirty` covers the part the title's own bytes hold. The CPU's side must keep its bytes in both. |
| `relay_tests::a_card_relay_takes_the_runs_that_reached_title_memory_and_not_the_titles_bytes` | the same mutation the other way, and a merge that honours neither `failed` nor `skip`: the run is taken, the `card.dirty` part is not. |
| `whole_gate_tests::each_copy_has_its_own_frame_gate` | `whole_at` as **one counter for all copies**, or as a stamp **keyed by the copy's address**: two copies at one address (one let go, one made) are each due in the same frame, one copy admits a frame once, a frame before the last is refused, and `assert_ne!(first.id, second.id)` holds — an id is no name for an address. It does **not** kill a map keyed by id; see below. |

One imported test is rewritten, test-only, and it is the only change to a line upstream wrote:

- `carded_tests::carded_registration_is_visible_as_soon_as_shadow_is_published` was a race: its
  writer published after registering, its reader polled, and with the order restored to
  register-after-publish it still passed 31 runs in 40. It is now a handshake at the publication
  boundary — the writer registers, says so, and publishes only once the reader has looked — so the
  reader's look at `CARDED` cannot be beaten by a lucky schedule: the pre-fix order fails on the
  first of its 8 iterations, every run. The registration still goes through production's
  `note_carded_in` and the sweep through production's `card_dirty_from`.
- One caveat about that measurement: the pre-fix order cannot be written as a bare swap of the two
  lines any more, because the publication now *moves* the `Arc` the registration was made from. A
  mutant needs an `Arc::clone` in the store (`shadow = Some(Arc::clone(&copy))`) to keep the copy
  alive for the registration that follows. So what is measured is the faithful rendition of the
  pre-fix order — published, then registered, with the clone — not a two-line swap.

The other four imported test modules are upstream's, byte for byte — but the file is not. **This
test-only commit ends `shadow.rs`'s byte-identity with upstream at the tip**: everything from
`mod carded_tests`' writer to the end of the file is ours. A future cherry-pick of an upstream commit
that touches that region (a test added at the end of `shadow.rs`, another `#5561`-shaped test) will
conflict there and needs a manual merge, the same way `1af474ed` conflicted when it was taken out of
ancestry order. Nothing above the test modules moved: the four imports' production hunks are still
upstream's, at their own line numbers.

### What is still not pinned, and why

All of these would need either a seam this lane may not add (it is a faithful import, and its worth
is that each of the four commits is still upstream's and independently revertable) or a property no
behavioural test can see.

- **`whole_at` as a map keyed by `Shadow::id`** — the exact shape of the `WHOLE` map #4178 removed —
  is declared, not killed. A per-copy atomic stamp and a per-id map give the same answer to every
  `whole_due` question, because an id is unique for the life of a copy and never reused: the test's
  own `assert_ne!` is what makes the map indistinguishable. What does differ is what no behaviour
  shows — an entry per copy, never removed, and a lock and a lookup per copy per frame. Pinning that
  would be an assertion on the map's size or a counter of its lookups, neither of which exists; a
  test that asserted them would be testing an implementation, not the rule.
- **`lookup`'s own order** (`:4684-4688`). The test above pins the order at the boundary where a
  sweep can see it, but **no test calls `lookup`**: `lookup` makes its copy through
  `mirrored`/`window_mapped_for`/`owned_copy`, all D3D12, and returns `None` before the
  registration when they fail. So a mutant that moves `note_carded_in` after
  `entry.shadow = Some(copy.clone())` *in `lookup`* would still survive this suite. To pin it: a
  `#[cfg(test)]` hook in `lookup` at the publication (or a `publish(entry, copy)` step that
  registers and stores, which `lookup` and a test both call) — three lines, its own review, not
  taken here.
- **`insert()`'s deferral** (`:3736-3738`). `insert` collects `stale` under `BUFFERS.write()` and
  retires after the block, but no test can see the lock state at the moment `host::retire` is
  entered — `host::RETIRE_ENTRY_HOOK` is exactly that hook, and is thread-local and private to
  `host`. A `#[cfg(test)] pub(crate) fn set_retire_entry_hook(…)` there (three lines, in `host.rs`)
  would let a shadow test assert `BUFFERS.try_read().is_ok()` at entry, and kill the mutation that
  moves the retire loop inside the lock. Not taken here, same reason.

`insert_entry` and `unregister_from` stay pinned by upstream's own two tests.

## Gate

```
systemctl list-units 'the launcher's unit'      # in the user session: nothing running before every check
cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc                        # clean
cargo check … -p larp-gpu --features diagnostics                                        # clean
cargo check … -p larp-gpu --tests                                                       # clean (compiles only)
cargo check … -p larp-gpu --tests --features diagnostics                                # clean
cargo check … -p larp                                                                    # clean
```

No warnings in any of the five, at the tip. Nothing was executed: the Windows test binary
is the orchestrator's, and none was built or run. The mock-COM copies and the read-only pages are
reasoned from the code paths (`read_into` → `safecopy`/`ReadProcessMemory`; `write_mapped`'s Wine
write check and `NtWriteVirtualMemory`), not measured here.

## Next gate for the orchestrator

1. Cherry-pick order and diffs are settled; merge `lane/up-shadowchain` as its commits (each is
   independently revertable; `#5470` before `#5561` is required textually; the four imports, the
   tests and this log are separate commits, and the tests' follow-up — the mock's reference count —
   may be squashed into the tests commit at merge if that reads better).
2. `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` (+ `--features diagnostics`,
   and both `--tests` forms) from the integration branch — already clean here at the tip.
3. Windows unit run of `larp-gpu`: the 13 imported tests plus the six above. Watch
   `store_tests` and the two `relay_merge`/`card_merge_relay` pairs first — their failure mode would
   be a page-protection assumption, not the logic — then
   `carded_registration_is_visible_as_soon_as_shadow_is_published`, whose only lock-up mode is a
   channel. `relay_tests::a_relay_takes_the_runs_that_reached_title_memory` also reads the mock's
   reference count: 1 before its copy is dropped, 0 after, none given back twice.
4. A run is the only thing that can speak to the frame-time claim of #4178 (the pass' cached spans
   and the `whole_due` stamp replace ~80,000 hashed slots and a global map per frame). Watch, on a
   diagnostics build: the heap-pass line (`HEAP_PASS_VIEWS`, pass count per frame), `HEAP_SWEEP_FOUND`
   (must stay 0: the `unheard` sweep now reads the kept slot instead of a taken one), and the
   `sweep: N host copies of windows … let go` trail — that last is the 2 s arm's own counter and the
   one figure that would say whether it ever fires with card-backed windows. No perf claim is made
   here.
5. Adjacent, not taken, tested for applicability:
   - `b99238c7` (#5646, lock-free `card_dirty` fast path and zero-alloc watch range scans) applies
     cleanly on top of #5561 — and **is not to be taken here**: 575 lines across `shadow.rs` (454)
     and `watch.rs` (187), its own concurrency change; it belongs after a run has said what the
     frame line's `card_dirty` cost is. One lane, one review, measured.
   - `7605b88d` (#5664, the `WHOLE_PASS` stall between sibling recorders) conflicts on `draw.rs` and
     needs a rebase, and — to be readable in a run — a wait counter first: it moves the frame claim
     in front of `WHOLE_PASS` so siblings return instead of stalling, and neither existing figure can
     show that wait. `HEAP_BUFFER_MICROS` starts *after* `WHOLE_PASS.lock()` and after
     `admit_heap_pass_frame`, so it excludes the wait; `HEAP_BUFFER_PASSES` counts admitted passes
     only, so a thread that returns early counts in neither. A `HEAP_PASS_WAIT_MICROS` taken around
     the lock is what a run would read.
   - `f22954ef` (#5504) still conflicts on `draw.rs`, and `7605b88d` needs it first.
