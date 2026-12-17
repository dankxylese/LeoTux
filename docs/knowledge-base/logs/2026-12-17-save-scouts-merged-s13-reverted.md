# /save — the scouts merged, s13 reverted, and the session's answer on s13 (2026-12-17)

What this session did, from the drift fix and the checkpoint runs on 2026-12-14 to the s13 experiment and the
scout merges on 2026-12-15–17. Every branch, gate and run below is recorded in its own page; this one is the index.

## Done

- **Drift fixed** at the start: TODO, the register and AGENTS.md's gate totals moved to the then-current master;
  TODO's tree-stands section is moved again here to `8303a986`.
- **Checkpoint A–D** (pages of 2026-12-14): **A** `pass-name-1` — the dense pass named (`pixel 4a399c417a239bc8`,
  5.762 ms at 109 indirect draws), the read path at 377 µs against 2,649; **B** positive — `LARP_KEEP_WORLD_LOAD`
  entry 145.6 against 532.0 ms, worst frame 173.9 against 432.3, +66 MB RSS; **C** void for good reason (Wine
  reports a 32 MB working set however much is asked, `VirtualLock` refused — the crackle is the title's mixer);
  **D** answered (s17 exonerated by the bisect, s6 clean by eye).
- **The visual regression** (cloth shadow overlay, car/puddle reflections) bisected across five arms to **s13**,
  reverted in `9df63837`. Two repairs inside s13's own explanation failed (unmade CBV; then making them).
- **`probe-pick-1`** (`lane/pick-dump`, run once then the branch deleted per the owner's decision): 4,096
  constant-buffer slots, all publishing dword `0`, **all holding null CBVs** (32 zero bytes, `By::Write`). The
  slot's data was never the slot's; the probe is a throwaway and its branch is gone.
- **warm-on-create** merged (`9c482dde`): marks = makes = kept = 256, `created_without_blob = 0`, entry 265.7 →
  117.0 ms; one worse tail frame (405 vs 186 ms) noted and left to watch.
- **The s13 experiment** (`lane/s13-restore`, `f72af05d`, binary `f961f6e0…`): the stride theory is dead — at a
  sentinel slot the scaled multiply is in a block that never runs — and the run `s13restore-1` (2026-12-17) came
  back **smeared**. So **s13 is not restorable as-is**; it stays reverted as a known issue. The live lead, if it is
  ever revisited: s13 drops writes and atomics through a constant-buffer slot where master performs them, and the
  next step is to count the drops in a `--diag` arm and route the console's access as a counted refusal instead
  of a silent skip. The owner's call: not worth pursuing now — it protects a fault class never observed on this
  title and buys no measurable performance.
- **Three scout branches merged** (decisions 2a/3a): `scout/vodka` (2 picks + the `by_hash` data class + the
  fog-guard test), `scout/larp` (9 picks, 22 new tests), and `scout/larp-amd` by cherry-pick — thick-3D slab fix
  (a live `slices = 1` bug here) plus records, with its duplicate `LARP_COPY_SLAB` dropped and its diagnosis
  wording folded into vodka's row. The upstream watch rows now read larp `7a30928f`, vodka `bd9b7c2`,
  larp-amd **PRs, not `main`** (its `main` is frozen at `3b762b7`, 59 open PRs carry the work).
- **`scouts-regress-1`** on the merged tree: 46 samples, median 34.9 ms, p90 45.5, **zero over 60 ms**, worst
  frame 250.8, **0 device removals, 0 faults**, picture clean; the owner's dense busy spot read 44–46 ms against
  42–44 pre-merge — in family. One startup stall (frame 237, during the load).

## Decisions, with reasons

1. s13: run the experiment (1a) — it decides cheaply; it came back smeared, so s13 stays reverted.
2. `LARP_COPY_SLAB` on two branches (2a): vodka's first — it joins `RUNTIME_ONLY`, without which the first A/B
   re-describes the whole pipeline cache (the S20 trap); amd's had no `manifest.rs` change.
3. Scout branches (3a): merge all three, gate, one regression run — done, clean.
4. warm-on-create (4a): keep merged, watch the tail.
5. `scout/larp` gaps (5a): leave documented (`View::Sampler` unsanitised, upstream parity; the device test skips
   headless, so the OPTIONS19 query stays unproven under a headless gate).
6. Watch rows (6a): updated, including larp-amd's PRs-not-main rule.
7. `pick-dump` (7b): branch deleted; finding recorded.

## Pending runs

None requiring a green light. Nothing is queued and nothing is armed (zero `leotux*` units active; zero live
subagents; working tree clean). If s13 is ever revisited: a `--diag` build (a `build.sh --diag` arm, with
`LARP_SHADER_LOOP_LIMIT`, `LARP_LOOP_REPORT`, `LARP_SHADER_OPT` all unset so its picture matches the release arm)
to count the dropped CBV-slot writes, then a lane to route them.

## Active lanes, worktrees and their gates

| branch | worktree | head | state |
|---|---|---|---|
| `lane/s13-restore` | `worktrees/s13-restore` | `f72af05d` | **not merged** — experiment, smeared; gated 776/408 |
| `scout/larp` | `worktrees/scout-larp` | `adc7f5fa` | **merged** (`0c2181f2`) — 793/0/35, 413/0/8 |
| `scout/vodka` | `worktrees/scout-vodka` | `04935ebb` | **merged** (`cf4a0200`) |
| `scout/larp-amd` | `worktrees/scout-larp-amd` | `fdd848c0` | **cherry-picked** onto master minus `e25564f9` |
| `lane/warm-on-create` | `worktrees/warm-on-create` | `987b0154` | **merged** (`9c482dde`) |
| `lane/pick-dump` | — | deleted | throwaway, run once, removed |
| `bisect/no-s6`, `bisect/no-s6-no-s13`, `probe/heap-cbv`, `revert/s13` | — | — | kept branches, evidence for the s13 bisect |

Master `8303a986` (code `4b7b0973`). Binaries kept in `../run-dirs/leotux-645cc19/bin/`: the merged release is
`fa61f772…`.

## Gates run for this save

The tree since the merge commit is documentation only (`4b7b0973`, `8303a986`, and this commit), so: all eleven
`tests/test_*.py` docs/invariant tests and `check_no_game_data.py` (passing). The code gates were run on the merged
tree when it was built: `larp-gpu` 793 / 0 / 35, `larp-hle` 413 / 0 / 8, host `larp-shader` 56 + 6, `larp-core`
96, `larp-formats` 56, both Windows check arms 0 warnings. No pre-existing failures. No Rust gate is re-run here
because no Rust changed.

## Gate-integrity lessons worth keeping (from the night's page)

Build and run in one step; take the exe path from the build's own `Executable` line; check the *running N tests*
count against what the branch should have; print the branch and HEAD sha the gate was built from; and prove a
worktree is back on its branch after a script detaches it. Four catches in one night were all of this family.
