# The autonomous night — the s13 experiment, three scouts, and two gate-integrity catches (2026-12-15)

Work done while the owner slept, after "no more runs today, get as far as you can with the s13 fix that we
can set tomorrow". **No game run was launched.** Everything below is either a gate, a build, a branch, or a
record. Master never moved in code: `55dfa201` is `9c482dde` (batch with s13 reverted) plus one docs commit.

## The probe run answered the old question, and moved the suspect

`probe-pick-1` (`lane/pick-dump`, throwaway) ran 3–4 minutes and read the three lines. The finding:

- **4,096 slots** are kept in the view-heap table as constant buffer views, **all publishing dword `0`**;
- **all 4,096 left a null CBV** (`made: 4,096 a null of the record's own kind`, `the making: 4,096 By::Write`),
  with 32 zero bytes at every CPU descriptor and `first 8 bytes … no (0x0)`;
- the heap's GPU address is **not readable in this process**, so the CPU words are all there is to read.

So a read through those slots returns zeros, in every tree. **The slot's data was never the slot's.**

## Two repairs, both refuted by the pixel, both now understood

1. Route the data reads through `cbufferLoadLegacy` (lane `s13-fix`): reads an **unmade** CBV — the heap pass
   never makes one for a sentinel slot, and a draw cannot mirror a slot whose index exists only on the card.
2. Make those CBVs (lane `cbv-make`): made them, and the smear was unchanged.

Neither touched the thing that matters, because the thing that mattered turned out not to be a read at all.

## The s13-restore experiment, and what it can and cannot settle

`lane/s13-restore` (head `f72af05d`, binary `f961f6e0…`) splits the fused `slot_stride` into `slot_field`
(kind, sentinel included, every classifying site) and `stride_scale` (the multiplier, **0** for the sentinel),
then restores s13's sentinel, routing and tests — not the two failed repairs. Eight guard fixtures, one per
raw access, assert both that a sentinel comparison exists and that it reads the masked `and`; all seven
guards die under their own mutation.

**And the honest limit, which the last review forced into §5:** at a sentinel slot `buffer_slot` is false and
`begin_guarded` is a real `CondBr`, so the scaled multiply's block **never runs** — in this build and in
s13's. A clean run therefore confirms **the guard and the absent repair, not `stride_scale`**, and because
this branch restores the commit that smeared, **the run can legitimately come back smeared**. The live lead
is that s13 **drops writes and atomics** through CBV slots where master performs them: a dropped write in a
temporal or denoise pass leaves last frame's content, which is the only mechanism that produces a smear
rather than a stable wrong image.

The run's three outcomes, each with its meaning, are in the lane record; the conditions file carries them.
**Treat the run as an experiment, not a confirmation.**

## Three scout lanes, and what upstream actually had

| lane | range | picks | the finding that matters |
|---|---|---|---|
| `scout/larp` `d7da80ab` | `65c6dc55..7a30928f`, 94 commits | **9** | the sampler-sanitise fix (`300595df`) had been deferred on a collision that was not one: 422 of its 436 lines are `sampler.rs`. Three warm-manifest identity fixes followed once five false "no manifest here" verdicts were retracted |
| `scout/larp-amd` `fdd848c0` | **zero** — `main` unmoved since `3b762b7` | 2 | the fork moved to **59 open PRs**; reading `main` will never find anything again. Its thick-3D port fixed a **live bug here** (`slices = 1`, imported from `#1436`), with four golden cases |
| `scout/vodka` `98650291` | `ad61e45..bd9b7c2`, 85 commits, three release squashes carrying **77 %** | 2 + a test | `by_hash/*` is **outside** `sources()`, so porting the `Code` rewrites does not re-key the cache — which is what made the class affordable. The fog tile-list bounds guard now has the test it never had |

`LARP_COPY_SLAB` exists on two branches. **Vodka's `e81f8ccc` lands first**: it joins `RUNTIME_ONLY`, without
which the first A/B arm re-describes the whole pipeline cache (the S20 trap), and `scout/larp-amd` carries no
`manifest.rs` change at all. The two conflict textually in `ownedslab.rs` and the env-doc table; whichever
lands second drops both hunks. Keep amd's *diagnosis* wording beside vodka's figure.

## Gates, and two gate-integrity catches worth remembering

| branch | Wine gate at its head |
|---|---|
| `lane/s13-restore` `f72af05d` | `larp-gpu` **776 / 0 / 35**, `larp-hle` **408 / 0 / 8** (+ host `larp-shader` 68/0/4) |
| `scout/larp` `d7da80ab` | **793 / 0 / 35** — master's 776 plus its 17; `larp-hle` 408 / 0 / 8 |
| `scout/vodka` `98650291` | 776 / 0 / 35 and 408 / 0 / 8 — re-gated with the right refs (see catch 3); 811 and 416 tests compiled, both recompiled ~52 s |
| `scout/larp-amd` `fdd848c0` | 776 / 0 / 35 and 408 / 0 / 8 — same, and correct: neither branch adds `larp-gpu` or `larp-hle` tests (vodka's new test is a `larp-shader` integration test, amd's are `larp-formats` host tests) |

**Two catches, same family, both mine:**

1. A release build inside a Wine script ran **without the cross-compile env**, so cc-rs fell back to the host
   `c++` (`d3d12.h: No such file`), the build silently failed, and a **stale master binary was copied under the
   branch's name**. Caught by sha; rebuilt with the env; the mis-named copy deleted.
2. A loop that gated three branches in sequence read the **wrong test binary twice**: cargo's unit hash changes
   with the package set (`-p larp-gpu` alone → `f36ce281…`; with `-p larp-hle` → `d83bc700…`), and three
   branches share the same exe name, so a "0.05 s" no-op build re-ran the previous branch's binary and reported
   master's counts for a branch that adds 17 tests.

3. A three-branch loop used `git checkout scout-larp` where the branch is **`scout/larp`**. The checkout failed
   on every iteration, HEAD stayed on master, and the loop gated **master's binary three times** and printed
   master's counts as each branch's. Caught from the notification's own error line, and re-run with the right
   refs, after which the reflog (`master → scout/vodka → scout/larp-amd → master`) and two ~52 s recompiles are
   the proof the branches were built at all.

4. A gate script detached three worktrees and its re-attach step failed silently ("already used by worktree"),
   leaving them on **detached HEAD** while two fixing agents were about to commit there — a commit made in that state
   lands off the branch. Caught by reading `rev-parse --abbrev-ref` per worktree after the run, and re-attached at the
   same commits.

**The rule that follows:** build and run in the same step, delete the exe first, take the path from the build's
own `Executable` line, and **check the "running N tests" line against the count the branch is supposed to
have**, and **print the branch and the HEAD sha the gate was built from** — a gate that reports a number you did
not predict is not a pass, it is a question; a gate whose checkout silently failed is not a gate; and a script
that detaches state must prove it restored it.

## Staged for the owner

- `lane/s13-restore` `f72af05d`, binary `f961f6e0…` at the launcher path and in `bin/`,
  `conditions-s13restore-1.txt` — an **experiment**, with the three outcomes named.
- `scout/larp` `d7da80ab` (9 picks, 22 new tests), `scout/vodka` `98650291` (2 picks + the fog test),
  `scout/larp-amd` `fdd848c0` (2 picks, one of which fixes a live bug here) — all gated, none merged.
- The reports: `../upstream-checks/2026-12-15-scout-{larp,larp-amd,vodka}.md`, with the next scout's starting
  commit in each.

## Verification, closed

Every branch went through the fresh-context loop: each round a new reviewer with no memory of the previous one.

- **`scout/larp-amd`** — final round **NO ISSUES**, its two facts checked against the PR diffs fetched from GitHub
  rather than the report's own quotations.
- **`scout/larp`** — code cleared as faithful; every remaining finding was in the record, and the last round closed
  with a tree-identical message amend plus two nits.
- **`scout/vodka`** — code and the ported test cleared; five documentation defects closed, including one worth
  remembering: `include!` proves the guard's **words** cannot drift, but the entry offsets are literals in the test, so
  a moved entry would not be caught.
- **`lane/s13-restore`** — four rounds, all in the record; §5 states exactly what one run can and cannot settle.

The gates above were re-confirmed from the runs' own output — `scout/vodka @ 98650291` and `scout/larp-amd @ fdd848c0`,
each with the branch printed and a real 52-second recompile — after a loop had reported master's counts as theirs.

## Still needing a human

1. **Does s13 get restored at all?** The run decides. A smeared result means its routing is not restorable
   as-is; the next step is then to count the dropped writes in a `--diag` arm and route the console's access
   as a counted refusal rather than a silent skip.
2. **`LARP_COPY_SLAB`'s merge order** (vodka first) and the doc row's wording (vodka's figure, amd's diagnosis).
3. **`scout/larp`'s two gaps**: `View::Sampler` is still unsanitised (upstream parity), and the device test
   prints a skip without a device — a headless gate reports green with the OPTIONS19 query unproven.
4. **`scout/larp-amd`'s empty range is a standing finding**: its work is all in PRs now, so its watch row needs
   to say *PRs*, not `main`.
