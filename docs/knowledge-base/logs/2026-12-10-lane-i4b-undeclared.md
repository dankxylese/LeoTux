# 2026-12-10 — lane I4.2, the undeclared-write sweep

Branch `lane/i4b-undeclared`, worktree `worktrees/i4b-undeclared`, from master `dc2787de`.
Findings: `run-dirs/fleet/i4b-undeclared-findings.md`. Queue entry: the I4 instruments dig
(`run-dirs/fleet/2026-12-10-i4-instruments-dig.md` §4.2), instrument rank 2 of that wave.

## What was built

The measurement `crates/larp-gpu/src/shadow.rs:240-243` states as an assumption, turned into a line:

> "What it assumes: shaders write a copy only in ranges declared as written. A write outside them is
> seen by later shaders, as before, and goes back to the title the next time a declared range holds its
> piece (before: never)."

`Host::card_before`'s compare list now, when `LARP_UNDECLARED` takes the submission, hashes the **whole
span of every copy the submission declares a range in** with the compare shader's `compare = 1`
(compare, store nothing), into the results area past the declared ranges' dwords. `Host::card_done`
reads the flags and `crate::undeclared::uncovered` subtracts the pieces the declared ranges hold. The
rest are pieces that changed where no declared range lay — a shader write the layer never copies back.

The line, at the frame line's cadence, INFO, in a release build:

```
card copies: pieces changed where no declared range lay per frame: 0 (0 MB) of 1024 MB hashed, expected 0
```

with a second line naming the piece, the copy and the submission when it is not 0.

New module `crates/larp-gpu/src/undeclared.rs` (the pure logic, the tally, the switch, the line);
`crates/larp-gpu/src/host.rs` (four hooks: `:9360`, `:9431`, `:9529`, `:15101`); one row in
`docs/environment-variables.md`.

## Decisions, and what they cost

- **Ahead of the declared compare**, not behind it. A relayed (`flown`) plan's declared compare uses
  `compare = 2` (compare and store); behind it the sweep would compare a copy with itself and print a
  permanent 0.
- **`compare = 1`, never `2`.** Storing would overwrite the baseline the same copy's declared compare
  reads next: that compare would find nothing, no piece would ever be fetched back, and the instrument
  would have changed the system it measures.
- **Dwords from the existing watermark, into the free half only.** `u64::from(at + pieces) * 8 <=
  work.differs.2` is the same rule `card_results_low` uses, so a sweep can never be why a declared
  compare is skipped for room. Relay-safe for free: the dwords are reserved until `card_done`, which
  is where they are read.
- **Read in `card_done`, not `card_back`.** `relay_card_back` returns early on its inflight path
  without touching `differs`; `card_done` is the one place every plan passes through after its
  submission has run.
- **`=1` means the default cadence (300 submissions), not one submission.** A sweep hashes whole
  copies (up to the card's 1,024 MB); at one a submission that is a per-frame cost nobody asked for.
  An unreadable value leaves the instrument off with one WARN.
- **A zero it cannot justify is not printed.** A stretch that set out for pieces and hashed none prints
  a WARN, for that stretch only, with the counts and their causes: "0 pieces hashed is not a verdict".
  (On this stack the twin is made for every copy a submission declares a range in before the sweep is
  planned, so that WARN is the device-out-of-memory path and is not demanded of a run.)
- **The tally reconciles, in release**: `wanted = hashed + skipped + noroom + untwinned` and
  `hashed = covered + undeclared`; `swept()` WARNs and the line says "not a verdict" when a tally does
  not add up, and `wanted` is counted at plan time from the copies themselves, not from the buckets.
- **A count, never a rate.** The verdict is `{changed} of {wanted} pieces changed ({bytes} bytes)`;
  `changed / frames` at `{:.0}` would print `0` for one piece in a 300-frame stretch — the same false
  clean by arithmetic. The line's text is a pure function (`line_words`) and is pinned by a test at 0,
  1, 14 and 15 pieces.
- **A UAV barrier between the sweep and the declared compare** (`flown`, i.e. `late`, the default): the
  sweep reads the copies' piece hashes and the declared compare stores them, and an honest ordering
  needs the barrier, not merely the order of the list.
- **Every cause on the line**: cap and results-room are separate buckets (the first version reported
  the room as the cap), and both, with `untwinned`, are on the INFO line whenever they are not zero.

## Test first

`66f464c4` — nine pure tests alone, no production item in the branch (three more came with the
verifier's fixes in `4927e5df`). Predicted and measured RED:
`cargo check -p larp-gpu --tests --target x86_64-pc-windows-msvc` fails to build with **36 errors**
over seven missing items (8 `takes`, 7 `uncovered`, 7 `cadence_of`, 6 `Swept`, 4 `first_undeclared`,
2 `EVERY`, 2 `covered`), no test runs.

The production change follows in the next commit (`0bff83bc`), the fixes in `4927e5df`. GREEN evidence
this lane may produce without running a Windows test binary: the pure half of the module plus its tests
compiled and run **on the host** (`rustc --test`), 13 passed, 0 failed — and with the mutations put
back, the covering without its `next += 1` kills exactly the two new disjoint-span tests while the
other eleven pass, and a rate in the headline kills the pinned text. `cargo check -p larp-gpu` clean
with and without `--features diagnostics`, and with `--tests` in both shapes, before and after the
rebase onto `a6c0dab6`.

## What the run must show (pending — the orchestrator launches)

Any five-minute in-world run, release build, `LARP_UNDECLARED=1`. Three shapes, and the run is read by
which of them it prints (the findings' §6 spells them out):

- clean: `0 of N pieces changed (0 bytes), M MB hashed, expected 0` on every line, `M` non-zero, and
  the second row adding up;
- defective: any non-zero count, with the third line naming the piece, the copy and the submission;
- capped: the second row's `left by the cap` or `left for want of room` non-zero, so that line's zero
  covers the rest only.

The proof that the instrument ran is a non-zero `of N MB hashed`, not a WARN.

## Open, for the integrator

- Merge order in the dig's §5 puts I4.2 last among the `host.rs` lanes (after i1, I4.3, I4.1). This
  branch touches `host.rs` in four hunks, none of them in `card_back`/`relay_card_back`, `card_before`'s
  head, or the frame line's INFO block beyond one call — the cheapest rebase of the four, but still a
  rebase. Rebased once already, onto `a6c0dab6` (master + `lane/i4f-feedcheck`), without a conflict.
- The sweep has not been seen to run. Everything above is static + host-side reasoning; the first
  in-world run is what turns the assumption into a number.
