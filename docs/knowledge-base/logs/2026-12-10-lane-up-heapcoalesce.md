# Lane up-heapcoalesce — 2026-12-10 — upstream `60cf468e`: small fed-heap writes coalesced before upload staging

Branch `lane/up-heapcoalesce`, worktree `worktrees/up-heapcoalesce`, from master `b88388cc`. Upstream
`60cf468e` "perf(gpu): coalesce small fed-heap writes before upload staging (#936)"
(`crates/larp-gpu/src/heapfeed.rs` +868/−27, one row of `docs/environment-variables.md`), `-x`
cherry-picked. Full walk-through, the per-hunk table and the measurement arm:
`run-dirs/fleet/up-heapcoalesce-findings.md`.

| commit | what |
|---|---|
| `31b29359` | `60cf468e`, one commit: eight of its hunks applied clean, `queue` resolved by hand against `lane/i4f-feedcheck`'s feed oracle, its ten tests kept verbatim, three added for the oracle. +1051/−35 in `heapfeed.rs`; the 35 deletions are the old `queue` body and the two duplicated drains it dedupes. |

## Why this one, in the run's numbers

`run-dirs/leotux-645cc19/stutter-hunt-2.stdout`, 1463 copy-queue lines. A normal frame is
`1.0 (0.13)` copies (MB) of the fed graphics heap; the stall frames are `13975.3 (35.80)`,
`12158.5 (32.01)`, `11644.9 (30.75)`. 13,975 copies carrying 35.8 MB is 2.6 KiB a copy — the small
writes this coalescer exists for — and each one cost a `cut_from`, a `CopyBufferRegion` and a queue
entry. The stutter-hunt dig's rank (1) for the same stall is the send/allocation stage, whose
`of pieces 447.3 (0.17)` line is this path.

## What the import does

A write of `<= 4 KiB` is snapshotted into cached RAM (`Feed::scratch`) instead of being cut from
upload staging at once. At the next flush — a submission's `send`/`take_for_send`, the cap, or a
large write that would overlap the batch — the buffered writes are grouped into strictly disjoint
spans (`coalesce_spans_into`): overlapping ones always merge, touching ones merge, and gaps up to
512 B merge when the card's own ranges are known and the check is off. Each span is written to
upload staging in one sequential pass and copied with one `CopyBufferRegion`. `assemble_block`
replays a span's writes by capture order (`scratch_off`), so last-writer-wins holds per byte.
`SCRATCH_CAP` (4 MiB) and `MAX_PENDING_WRITES` (8192) bound the buffer; `MAX_SPAN_BYTES` (256 KiB)
and `MAX_BRIDGED_GAP_BYTES` (512 KiB, a quarter reserved for `<= 64` B gaps) bound one flush's
amplification. `LARP_HEAP_COALESCE=0` turns it off.

## The one semantic collision: `queue` and the oracle

Our `queue` was rewritten by `lane/i4f-feedcheck` to keep the check's model: bytes taken into the
model, the pages a failed take filled marked (`mark`) and counted, and the negative control
(`LARP_FEED_DROP`) honoured — a dropped class goes up but is not recorded. Upstream's had none of it.
Resolved keeping both contracts:

- **Signature kept**: `event` in, `Ok(kept_out)` out; `kept_out` is worked out before either path, so
  a small write of a dropped class is buffered and sent like any other and left out of the model.
- **The model is given the snapshot at the announcement** (`record_small`), not at the flush: the
  expectation is stated before the send, which is the only order in which a difference means
  something.
- **`Err` still means nothing taken or queued**: the small path can fail only inside `flush_pending`,
  before it buffers, so `written`'s retry-from-`a` loop is untouched.
- **No gap is bridged while the model is on** (`gap_budget`). A bridged gap is read from title memory
  at the flush, which the model was never given, and the check would report the title's own writes as
  the feed's differences for the rest of the run. This is upstream's own `check_active` intent —
  un-gated, because here the model exists in a release build too (the sampled check), so upstream's
  `#[cfg(feature = "diagnostics")]` gate would have bridged gaps behind an active model. It costs the
  gap, not the coalescing: touching writes still merge.

No invariant forced a compromise and nothing collided in a way that needed stopping on. The
diagnostics keep their meanings: no counter, line or rate added, removed or re-worded, and the
check's buckets still count announcements and reads.

## Tests

Ten of upstream's, verbatim, including the x64 metadata assertion (`458_752` B). Three ours:
`a_coalesced_batch_carries_exactly_what_the_model_was_given` (the batch's bytes are the model's, byte
for byte, replayed in the order the writes were made — one write deliberately made at a *lower*
address after a higher one), `the_model_holds_a_buffered_small_write_before_it_is_sent`,
`no_gap_is_bridged_while_the_check_holds_the_expectation` (and touching writes still merge at that
budget).

Mutations killed, name by name: model not given the snapshot → 1 and 2; a failed take left as an
expectation → 2; replay by address instead of capture order → 1 and two of upstream's; `gap_budget`
ignoring the check → 3; coalescing disabled when the gap budget is 0 → 3, 1 and one of upstream's.

## Gate

`cargo check --locked -p larp --target x86_64-pc-windows-msvc` clean at `31b29359`; clean again with
`--features diagnostics`; `cargo check -p larp-gpu --all-targets` clean, no warnings.
`cargo test -p larp-gpu --no-run --target x86_64-pc-windows-msvc` linked the test binary — running it
is the orchestrator's, and nothing was run under Wine, no game launched.

The coalescing block and its tests were extracted verbatim into a host harness (`rustc --test`,
Linux) and run: `13 passed` (10 upstream + 3 ours), and every mutation above flips exactly the named
tests to FAILED. So the byte arithmetic, the order and the budget are executed facts; only the crate's
own test run on the Windows target is outstanding.

Non-cargo: `python3 -I scripts/check_no_game_data.py` passes, `tests/test_docs_*.py` pass.

## Pending

- **A run** (owner's green light, orchestrator only): same scene and save as `stutter-hunt-2`, so the
  A/B is against the numbers above. What it must show is in the findings file: copies at the stalls
  down to the span count with the same MB/frame, the check still `0 differing`, and the stall count —
  which is the hypothesis. If the copies fall an order and the stalls do not, the reading is
  falsified and the next candidate is not a port (rank (2): Wine's map lock inside a vmcalls call).
- **A verifier** on the resolution: the `queue` merge and `gap_budget` are the two places a fresh
  reader should attack, with `record_small` third.
