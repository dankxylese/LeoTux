# Lane s30-fed-stripe — the fed-heap's small-write coalescer while a stripe's copy is pending (gap-defaults dig lever 1)

Branch `lane/s30-fed-stripe`, worktree `worktrees/s30-fed-stripe`, cut at master `3ebd9509`
(`crates/larp-gpu/src` unchanged since `18af3314`, so the dig's line numbers hold). The dig
(`../run-dirs/fleet/2026-12-17-gap-defaults-dig.md`, §(c), §(d) lever 1) found the fed heap queues
about 900 tiny copies a frame (0.86 of the 0.94 ms `small_send / copies / emit`): `Feed::put_direct`
flushed `pending_small` on every announcement before asking `direct::may`.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register,
the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any
file here or in the diff. `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before every cargo command below. `crates/larp-shader` and `shader_cache.rs` are untouched.

## 1. Mechanism and change

- **Confirmed in code:** `may_write` (`crates/larp-gpu/src/heapfeed/direct.rs:70-74`) holds a stripe
  while its `COPY` mark has not landed (`copy <= finished`) or the first submission that sees its
  newest in-place write is cut and unfinished (`direct > finished && direct <= cut`); `Marks::check`
  (`:109-122`) returns `Verdict::CopyPending` / `InFlight`, and `Marks::sent` (`:146-154`) pins the
  copy mark to the submission whose cut took it until `host::finished()`. In `heapfeed.rs`,
  `Feed::put_direct` flushed `pending_small` unconditionally before `direct::may` (old line 1194),
  and the flush queues copies that call `direct::queued` (`:135-141`), re-marking the stripes
  `PENDING`. So once a stripe is pending, each small announcement flushes the previous one into its
  own queued copy, re-marks the stripe pending, then fails `may` and buffers itself: one copy per
  announcement. `LARP_HEAP_SMALL_MAX` cannot help while that flush stands.
- **Fix (`crates/larp-gpu/src/heapfeed.rs`):** `put_direct` now asks `direct::may` first through the
  pure decision `direct_plan(may_write, pending_conflict)` (`:611-634`), with the conflict test the
  same `pending_conflicts` the large-write branch of `queue` already uses (`:591-605`, pad
  `COALESCE_GAP` only when `cards_own` is non-empty):
  - `may == false`: return false without flushing — the range will queue whatever the buffered
    writes hold, so the buffered small writes stay buffered and coalesce.
  - `may == true`, no conflict: write in place and leave the buffered writes buffered; their later
    copy does not touch this range.
  - `may == true`, conflict (overlap or within a bridgeable gap): flush the buffered writes first,
    then ask `may` again (the flush has marked their stripes pending); queue if it now holds.
  A range that falls to `queue` is handled as before: small writes buffer (last-writer-wins in
  chronological order at flush), large writes flush on conflict, the cap flushes on its bound, and
  `drain_for_send` flushes once per submission.
- **Why the other routes in the dig were not needed:** the cascade is the per-announcement flush
  policy, not stripe collateral. `SPAN` (`direct.rs:57`, 64 KiB) and the `COPY` mark lifetime
  (`direct.rs:146-154`) are correctness mechanisms for in-place ordering; shrinking the span or
  weakening the mark's hold would change when in-place is safe. The dig's falsifier is `emit`
  staying above 0.5 ms because queued ranges are large; if the orchestrator's run shows that, the
  next lane is `SPAN` / mark lifetime, not this one.
- **Switch:** none added (`LARP_FED_GPU_UPLOAD` stays on). The fix is plain code; no manifest entry
  or environment-variable doc row changed.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `8ba5f456` | `test(larp-gpu): pin the direct path's flush decision on a pending stripe` | 1 file (`crates/larp-gpu/src/heapfeed.rs`), **16 insertions(+)** |
| `e32d2e7e` | `feat(larp-gpu): keep buffered small writes coalescing while a stripe's copy is pending` | 1 file (`crates/larp-gpu/src/heapfeed.rs`), **54 insertions(+), 5 deletions(-)** |
| this file's commit | `docs(knowledge-base): the record for lane s30-fed-stripe` | 1 file, this record |

## 3. The RED, measured

`larp-gpu` has no Linux host build (Windows tests are binaries a lane may not run), so the RED was
measured the way lane `s30-small-max` measured its test-only commit: a host `rustc --test` probe of
the pure items (`SmallWrite`, `pending_conflicts`) plus the new test, without `direct_plan` /
`DirectPlan` as at `8ba5f456`:

```
$ rustc --edition 2021 --test probe_red.rs -o probe_red
error[E0425]: cannot find function `direct_plan` in this scope
error[E0433]: failed to resolve: use of undeclared type `DirectPlan`
error: aborting due to 8 previous errors
exit 1
```

The same probe with `DirectPlan` / `direct_plan` sliced from `e32d2e7e` runs the test on the host:

```
$ rustc --edition 2021 --test probe_green.rs -o probe_green && ./probe_green --test-threads=1
test a_pending_stripe_leaves_buffered_small_writes_buffered ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### Mutations run in scratch (one at a time on the probe; each killed by the new test)

| mutation of `direct_plan` | result |
|---|---|
| conflict checked before `may` (a pending stripe still flushes on conflict) | KILLED at `(false, true)` |
| conflict returns `NotDirect` instead of `FlushThenRecheck` | KILLED at `(true, true)` |
| always `WriteInPlace` | KILLED at `(false, false)` |

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit active:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | `Finished dev profile [unoptimized + debuginfo] target(s) in 3m 27s`; `grep -in warning` on the captured log: none |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | `Finished dev profile [unoptimized + debuginfo] target(s) in 32.30s`; `grep -in warning` on the captured log: none |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 scripts `OK` (`exit=0` each; 8+4+4+7+3+2+2+3+2+2+14 tests) |
| `python3 -I scripts/check_no_game_data.py` | `exit=0` (no output) |

## 5. What could not be verified (owed to the orchestrator)

- **Windows test binary:** `cargo test -p larp-gpu` under the Wine gate, including
  `coalesce_tests::a_pending_stripe_leaves_buffered_small_writes_buffered`; no Windows test binary
  was run here.
- **Correctness and the effect on a run:** this changes which ranges travel as coalesced copies
  instead of one copy each. A same-defaults run with `LARP_FEED_CHECK=1` clean is owed, and a
  **byte-for-byte shadow comparison** is owed (the fed-heap check's expectation vs what went up).
  The dig's predicted effect is unmeasured here: `direct` "queued instead" 999.5 -> tens, "% in
  place" 89.6 -> >98, copy-queue fed copies 900 -> ~30 (bytes unchanged ~0.3 MB), `emit` 0.94 ->
  ~0.11 ms, `preparing` 4.77 -> ~3.9 ms.
