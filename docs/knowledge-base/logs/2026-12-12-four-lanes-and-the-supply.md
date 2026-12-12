# Four lanes, one merge, and the allocator supply (2026-12-12, evening)

Master at the close of this session: `7118393b` (the gate's fix) on top of
`190113ef` (four lane merges). Everything below is committed; nothing was pushed from a lane.

## The fleet

Four implementation lanes in parallel worktrees from `2f7cdcb7`, each with a fresh-context verifier
after it, and each verifier returning findings into the same implementation session until the verdict
was cosmetic or clean. The rounds are in each lane record; the counts:

| lane | what it is | verification rounds | verdict at merge |
|---|---|---|---|
| `lane/run-log` | `LARP_RUN_NAME` names a run's log; `play.log` unchanged when unnamed (TODO N4) | 2 (PASS WITH NOTES; 1 major + 4 minors, then 2 minors + a nit) | clean |
| `lane/alloc-supply` | the supply is the lists in flight: 900 direct / 48 copy, an exact alive count, opened from the kept stock | 2 (10 findings, then 8) + a third delta (1 major, records only) | PASS WITH NOTES |
| `lane/alloc-demand` | the 230 lists a frame are the title's and cannot be merged; the opens now split by kind | 2 (PASS WITH NOTES; 1 major, then 5 minors) + a RETURN on the tripwire | PASS WITH NOTES |
| `lane/audio-deadline` | `LARP_AUDIO_DEADLINE`: the mixer's deadline per voice, against the ring it takes from | 2 (PASS WITH NOTES; 2 majors) + a RETURN (test target did not compile) + a third delta (clean) | PASS WITH NOTES |

The two allocator lanes both rewrote parts of `crates/larp-gpu/src/allocators.rs`, so the supply merge
conflicted in four places and was resolved by hand: the demand lane's `Opened` kinds, its `OPENED_BY`
counter and its `split()` live inside the supply lane's restructured open path, a title list's open
counts both (the split's part and the frame's peak), and the one `LARP_CARD_TIMES` line prints both
clauses — 23 positional arguments against 23 placeholders, counted by hand and by parser.

## The gate, and what it caught

`cargo check --tests` for `larp`, `larp-gpu` and `larp-hle`, plain and with the diagnostics features:
green on master after every merge.

The Wine gate on the merged tree (victory-proton prefix, `--test-threads=1`):

```
larp-hle  383 passed / 0 failed / 8 ignored      (3.79 s)
larp-gpu  675 passed / 0 failed / 35 ignored     (20.92 s)
```

**It hung first**, and the hang was a defect in a new test rather than in the layer:
`a_home_counts_exactly_what_it_holds_while_a_landing_pushes` drained the home "until empty" while its
landing thread refilled it faster than Wine's mutex let it drain, so an empty vector never arrived —
13 minutes of 137 % CPU and no output, invisible because the runner's output was piped through `tail`.
The drain is now bounded (512 a kind), the pusher yields, and the whole suite takes 21 seconds. That is
the gate doing the job the stub harness cannot: a test that compiles, reads correctly, and hangs.

Also caught by the round-two verifiers and fixed in-lane or in the merge: the audio lane's
`#[cfg(test)]` target did not compile (`Slot` literal missing its new field — the stub harness carried
its own copy of `Slot`, so its "8 passed" proved nothing); the demand lane's tripwire rejected
`Opened::Made` on the lease-list side, which every present uses; and the supply lane's peak counter
could move backwards, biasing the one figure that can falsify a 2.1-open headroom.

## The run, and the two voids

`keptmips2048-1` is **void**: the conditions named four switches and the launch exported one
(`LARP_KEPT_MIPS_MB`), so no `cardcalls` and no store line existed. The lesson is in the conditions file
of the next attempt: the child process's own environment is checked before the first in-world sample.

`keptmips2048-2` is **void**: the run-log lane's verifier executed the live `launch-run.sh` while a run
was active — for a locale probe, with a fixture name — and its log redirect truncated the run's log.
The lane records the rule break as its own; the artefacts (`café.stdout`, `cmd-café.txt`) are left
beside the runs. Both attempts were stopped inside three minutes.

`keptmips2048-3` is a **partial** and is recorded as one: 3.3 minutes, 21 in-world samples, median
32.3 ms / 31.0 fps, a 6.1 s world-entry stall and travel stutter the player declined to sit through. Its
store arm is the reading it was taken for — at 2,048 MiB the store filled to **2,047 with zero drops
while filling**, then dropped 3.6 a frame against the ceiling in the last third, where the 1,024 MiB
control (`alloc-fix-1`) runs 6.75 mean and 201 max. Directional, not established: the A/B asks for 300
samples and 45 minutes, and the player's time is the constraint, not the instrument.

## Decisions

- **The static-spot calibration is dropped** (owner, 2026-12-12): stationary fps is already good
  (30–35, 45–50 at the sky) and is not the complaint; the complaint is stutter while moving, and there
  is no repeatable route. What replaces it is a **stall census** — stalls over 200 ms / 600 ms / 1 s per
  hour of in-world time, grouped by the cause the log itself names — which is route-independent because
  the denominator is world time. Proposed as the next harness command; not built.
- **The 2,048 MiB mip ceiling stays** as the local default candidate: it more than halves the evictions
  and costs host memory the box has (the run sat at ~7.5 GB RSS).
- **Lazy open is the register's next allocator item**, deferred with its price: 38.2 of 226.5 opens a
  frame (16.9 %), ~0.47 ms/frame, 115 sites in 13 modules behind a private field.

## What the next run reads, in order

1. **`the most opens in one frame N of 300 direct, M of 16 copy`** — the supply lane's constants are
   unmeasured until a run prints this; above 300 the constant is re-derived before anything else in the
   allocators line is read.
2. **`may still be on the card`** — the supply's claim is that 218 of 230 goes to ~0. If it does not,
   the lane was wrong about the demand and the line says by how much.
3. **`LARP_AUDIO_DEADLINE=1` at the car entry** — the longest gap between two takes, the worst late
   take with its voice, and whether the submitting thread was inside a submission then.
4. **`<run>.play.log` exists with no manual copy** — N4's proof is an artefact, not a promise.

## Instrument Pending

- The peak-opens figure (above) and the per-pool driver memory (the ceiling's ≈59 MiB is an estimate
  for `cardmem` to price).
- The audio line's late count has never been read; it is the instrument that would turn "the audio
  crackles when it stutters" from a report into a measurement.
- The stall census is proposed, not built.
