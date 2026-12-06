# Decision — the runtime is larp (2026-12-06)

The tree was replaced with larp, imported whole without upstream history. The previous LeoTux
runtime is frozen on `old-leotux-base` (3f1b07c3) and remains the reference and instrument library.

## The measurement that decided it

Same title build (exe BLAKE3 `b99f876b…`), same console output (`series-x`, 3840×2160), the title's
own upscaler on both, no frame generation, no binding cap:

| | old tree, run143 | larp v1.1.8, run 1 |
|---|---|---|
| Frame | 87.2 ms (median) | **30.7 ms** (median of 87 one-second samples, printed ~5 s apart; interval mean 33.8 ms) |
| Draws | 3,383 | 3,318 |
| Copies | 26.1 ms, 44 MB | **0.1 ms, 0.2 MB** |
| Copy-back | 21.5 ms | 0.0 ms |
| Preparing | — (residual 55.0) | 5.2 ms |
| Stutter | — | 18 samples over 60 ms; 10 intervals over 60 ms; longest frame 9.57 s |
| Ray tracing | off (`VICTORY_BVH_BUILDER` unset) | **on** (the layer's default) |

Per draw: 25.8 µs against 9.3 µs. Their frame does more work (RT) and finishes in a third of the
time. larp's coherence model is the difference: a fed graphics heap (the 174 MB heap is one card
buffer fed by title detours), declared-immutable ranges, and a GPU-side hash compare with in-flight
fetch. In the live run the fed heap was the only host copy alive, so the shadow/watch path was idle
— their "0.1 ms copies" is the cost outside the heap; the 45–50 ms figures in their comments are
the pre-fed-heap path.

## Provenance of the binary that was measured

The release package's `BUILD.txt` names source `edc9319` — a merge of the Linux branch into
v1.1.8+, not the v1.1.8 tag. It includes fork commit `44b6a8dd` ("Fix RADV lighting, water, and
facial animation on wide heaps"), whose one shader we carry:
`shaders/replace/0aa793….compute.hlsl` — `CS_FormulaOperation`, the animation graph's binary16
evaluator. On RADV's descriptor-heap path it read stale typed-UAV words between rounds, which is
what deformed mouths; v1.1.8's water and lighting rewrite already covered the rest of that commit.
The import was first taken from v1.1.7 by mistake (the upstream `main` head); it is now v1.1.8 plus
that shader and the two `.interface` files the package carries, verified blob-for-blob against
`edc9319`.

The fork's other work in the release binary — frame pacing above 60 Hz, deferred cached compute,
the BufWriter blob append, `Arc<[u8]>` shader containers, native shaders — is deliberately not in
this base. If a measurement must be like-for-like with that package, that is the next parity gap.

## Why not graft

Two read-only studies, both in `fork-reviews/reports/2026-12-06-*`:

- **Divergence.** The two repos have no common git ancestor (`merge-base` empty): 1,733 commits
  from the VIctory root here, 220 in larp from a squashed import of stock larp. Of 131 common
  relative paths, 3 are byte-identical; 123 files exist only here, 169 only there. `watch.rs` is
  19,070 lines here against 1,862 there; `shadow.rs` 10,284 against 4,806; `crash.rs` 4,165
  against 818. There is no cheap rebase in either direction — it is a choice of base.
- **Graft cost** (`port-memory-model.md`): adopting larp's three decisions at our seams is 22–32
  engineer-days and lands at 45–62 ms (16–22 fps), because the guard economy on the other ranges
  and the submit lane remain ours. A wholesale code graft is 70–95 days and re-imports the
  block-aligned alias bug class T043/T046 fixed.
- **Rebase cost** (`our-delta.md`): 36–56 days to re-apply the ~20% of our delta that survives, and
  it starts at 30.7 ms today. Their delta is smaller and better shaped: 44 MB against 0.2 MB
  copied a frame, ~6,000 lines of guard/journal apparatus that die with the model, and RT on
  against our RT off at the same draw count.

The deciding facts are the copies and the RT state. Staying on the old tree was the more expensive
route to a slower frame.

## What carries over

- **safecopy** — one in-process `rep movsb` instead of ~35,000 kernel calls and 39 ms of
  submit-thread time a frame (old `titlewrite.rs`/`safecopy.rs`).
- **The null-skip family** — five fail-closed guards and a per-site loop breaker; the old tree's
  crash experience with the same title build.
- **PAGEMAP_SCAN** — absent here, and directly on the `GetWriteWatch` critical path under Wine
  (~20 ms/GB).
- **The instruments** — fault book, epoch verifier, per-key attribution; they are how a fast frame
  is proved correct, and this tree has no equivalent.
- **The process** — test-first handoff, fresh-context verification, run approval, the run protocol,
  no game data, no keys.

## Closed by the model change

T004, T008, T010, T011, T017, T019, T028, T034–T043, T046, T047, and the route-1 in-place
renderer, refresh epochs and coalescing work. They optimised or guarded a copy model this tree
does not use. They are preserved on `old-leotux-base` and must not be re-opened here without a
counter showing the same term.

## What was done to the repository

- `old-leotux-base` branched from master at 3f1b07c3 and pushed.
- `victory-7900xtx/` and `runtime/` removed; larp's `apps/`, `crates/`, `shaders/`, `locales/`,
  `Cargo.*` and toolchain files placed at the root; the Linux harness (`linux/`) and
  `README-LINUX.txt` added from the v1.1.8 release.
- Old documentation, the 98 session logs, the strategy, the closed-paths register and the 48-ticket
  queue removed from this tree (all on `old-leotux-base`); `docs/` now holds larp's documentation
  and this knowledge base.
- The queue was re-derived against this base (`TODO.md`): harness, toggles, instruments,
  stutters, then frame generation and RT parity.
- Old tooling (`tests/`, `tools/`, `scripts/`, `game/`, `viewer/`, `mods/`) and the older forks
  (`victory/`, `scarlight/`) are kept frozen; they are not built by this runtime.

## Open risks

- larp's Linux track is younger than ours, and the figure it publishes for itself — 1.47 crashes an
  hour — is the fork's self-reported, unverified number: no sample, no method, nothing to reproduce
  it with, so it is a claim and not this tree's rate. One 38-minute run here was clean. The
  instruments and the skip family are the mitigation.
- Ray tracing is on by default here; the old reference ran it off, so only the draw-count-matched
  comparison above is meaningful.
- The stutters are a larp-side problem (first-use pipelines and streaming), not the coherence path;
  they are the first user-visible issue on this base.
