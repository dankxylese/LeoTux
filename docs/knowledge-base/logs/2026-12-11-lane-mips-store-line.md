# Lane mips-store-line — the store's own figures on one INFO line

Branch `lane/mips-store-line`, worktree `worktrees/mips-store-line`, from `master` `ac69dbf4`.
Brief: `run-dirs/fleet/queue-2026-12-11-stutter.md` L3. Evidence: `run-dirs/fleet/2026-12-11-mips-preludes-dig.md`
§3 (the trim could not have iterated on that run, but nothing in a release log said what the store held) and
`run-dirs/leotux-645cc19/texsplit-car.stdout` (release `a9f24744`, `LARP_STALL_S=1 LARP_CARD_TIMES=1`, frame 26408).

Nothing was launched. No Windows test binary was run from this lane (the orchestrator's). No game data is in
any commit or in this record (`python3 -I scripts/check_no_game_data.py` clean).

## Commits

| commit | what |
|---|---|
| `f8287992` | `test(gpu/mips)`: three tests, no implementation — the measured RED |
| `2153bbec` | `crate::mipstore` (the line's switch, drop counters, pure formatter), the drop hook in `Store::drop_oldest`, `mips::store_line`, the call beside the counts line; and the one-line correction of the switch test's on-phase order (below) |
| (this file) | `docs(knowledge-base)`: the lane record |

## The line

One INFO line a second, beside the send's counts line (`host.rs:15168`), built in `crate::mipstore`:

```
what the mip store held (LARP_CARD_TIMES), per frame over 40 frames, to frame 4242: 4610 kept at the frame
(474 MiB of a 512 MiB ceiling), 0.05 dropped a frame (0.10 MiB a frame)
```

Printed verbatim by the formatter under `LARP_CARD_TIMES` (host harness, below); the frame number is the
run's, not that stub's.

- **kept textures and MiB** are the level at the frame the line is written, read under the handles' lock
  (`Store::kept.len()`, `Store::kept_bytes`), not a rate — the clause says "at the frame".
- **the ceiling** is `Store::limit`, the kept side's cap the store last computed (`kept_limit`: `target/24`
  clamped to 128–512 MiB, or `LARP_KEPT_MIPS_MB`). It is printed so "was the store full?" is readable off
  the line instead of re-derived from the budget. **Corrected 2026-12-11** (lane `instrument-fixes`, finding
  E): the store assigns it only inside a trim that had a texture to keep, so the line has three states, not
  two — `of a N MiB ceiling` computed, `of a 0 MiB ceiling` computed as zero (nothing may be kept), and
  `, no ceiling yet` never computed at all. The record below as first written said a zero was the second.
- **dropped count and MiB** are the drops since the last line, per frame (`{:.2}`), so a drop that happened is
  visible even when its cost is not. `Store::drop_oldest` counts each drop — and **corrected 2026-12-11**: it
  is called from the ceiling's loop *and* from the heap-budget loop (`Store::trim`), so drops > 0 does not
  prove the ceiling path ran, and kept well under the ceiling does not exclude dropping.
- **MiB for all three byte figures** (`>> 20`), not the counts line's decimal MB: the ceiling is set and
  reported in MiB (`LARP_KEPT_MIPS_MB`, `kept_limit`'s bounds, `kept_cap`'s startup line), the kept bytes
  have to compare with it on the line, and the card's own figures in the release log (budget 14754 MB,
  target 13832 MB, use 5099 MB in the dig) are MiB too.
- **shape**: the counts line's — `per frame over N frames, to frame F`. An empty store is printed, not
  suppressed: `0 kept at the frame (0 MiB, no ceiling yet), 0.00 dropped a frame (0.00 MiB a frame)` is the
  answer "the store has kept nothing", where a missing line would read "not measured". **Corrected
  2026-12-11**: as first printed this line said `0 MiB of a 0 MiB ceiling` for that state, which reads as a
  budget the card never reported; the zero is now printed only for a ceiling the store computed as zero.
- the diagnostics lines (`mips::line`'s `debug!` pair, `hostmem`'s DEBUG-gated account line) are unchanged.

## What it costs, exactly

- **Switch off** (`LARP_CARD_TIMES` unset): one compare per drop (`cardzones::times`, a `OnceLock` load in
  `crate::mipstore::dropped`) and nothing added; once a second, the same compare and a return — no string,
  no lock, no store read, because the level is behind a `FnOnce` that only runs once the switch says a line
  is wanted. No clock read on the keep path, and none added to the line.
- **Switch on**: two relaxed adds per drop, one lock and three reads of the store once a second (the same
  lock `crate::hostmem`'s line takes once a minute and `mips::line` takes every second), two relaxed swaps
  once a second, and the format itself.
- The four figures are the store's own and already computed on the keep path: kept count and bytes are
  `Store` fields maintained by `release`/`drop_oldest`, and the drop figure is the drop that
  `drop_oldest` already makes. Nothing is recomputed and no new arithmetic reaches a keep.

## The tests

`crate::mipstore`'s `mod tests`, in `texsend`'s pattern (a test-only switch override, a serial clean slate
that runs again on drop, panics included):

- `store_text_gives_kept_dropped_and_the_ceiling_over_its_frames` — `4610 kept at the frame (474 MiB of a
  512 MiB ceiling)`, `0.30 dropped a frame (1.00 MiB a frame)`, `per frame over 40 frames, to frame 3536`,
  and that the line names the switch it needs.
- `store_text_says_an_empty_store_and_a_zero_ceiling_plainly` — the zero line above, both clauses.
- `the_store_line_is_empty_with_the_switch_off_and_the_figures_with_it` — off: `!on()`, a drop adds
  nothing, `take_dropped() == (0, 0)`, and `line()` is `""` **with a level closure that panics if it is
  called** (the proof that the store is not read with the switch off); on: the same drops reach the line
  (`0.05 dropped a frame (0.10 MiB a frame)`), the line takes what it printed (`take_dropped() == (0, 0)`),
  and a further drop counts alone (`(1, 2 << 20)`).

The one correction `2153bbec` makes to the tests: the first cut asserted `take_dropped() == (2, 4 << 20)`
*before* calling the line, and `take_dropped` zeroes — so the line would have printed `0.00`. The assertion
now sits after the line (which takes the drops) and a separate drop proves the counter. This is the same
shape of slip the sibling lane's Wine gate found in `texsend` (`1.05 MB` vs `1.00`): the test, not the code.

## The intentional RED

Measured on `f8287992` alone, `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`
(the AGENTS.md env, `CARGO_BUILD_JOBS=1 nice -n 19`), 12:52:22 → 12:53:56 (cold target dir, deps included),
**exit 101, 18 errors, no test compiled or run**:

- `E0422 cannot find struct … Figures` ×2 (mipstore.rs:21, :34);
- `E0423 expected function, found macro line` ×2 (:51, :58);
- `E0425` ×14: `text` ×2, `set_on_for_test` ×2, `on` ×2, `reset_for_test` ×2, `take_dropped` ×3,
  `dropped` ×3.

One warning, the test module's `unused import: super::*`, gone with the implementation.

## Gate

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` in the four shapes (the AGENTS.md
xwin env, `CARGO_BUILD_JOBS=1 nice -n 19`, from the worktree root), **all four exit 0, no warnings**:

| shape | at `2153bbec` |
|---|---|
| (default) | `Finished dev profile in 2.08s` |
| `--features diagnostics` | `Finished … 2.69s` |
| `--tests` | `Finished … 2.54s` |
| `--tests --features diagnostics` | `Finished … 3.25s` |

(The round after the RED compiled deps once, 13.00 s; `cargo check` does not link, so the target dir stays
small — no `cargo build`, no release build was run, per the lane rules. The round at the intermediate
`c0a4c4f4`, before the two doc-comment lines the amend added, was the same four clean exits.)

Backstops, from the worktree: `python3 -I scripts/check_no_game_data.py` clean; `python3 -I
tests/test_check_no_game_data.py` (8 tests) and the nine `tests/test_docs_*.py` all pass — the new record
included. No game unit was running.

## Off the Wine gate: the tests and the strings, on the host

`larp-gpu` is a Windows-target crate, so its tests are the orchestrator's. The module's pure parts do not
need it: the harness in the scratch dir (not a repository file) is generated **from `mipstore.rs`'s own
text** — the `crate::` paths stubbed to a `times()` that reads a local atomic and a `current()` returning a
fixed frame — and compiled twice with the host `rustc`:

- `rustc --edition 2021 --test`: the module's real test functions, `3 passed; 0 failed`, run with
  `--test-threads=1`.
- a `main` printing the line: off → `""`; on → the line above; a full store → `4621 kept at the frame
  (511 MiB of a 512 MiB ceiling)`; an empty one → `0 kept at the frame (0 MiB of a 0 MiB ceiling)`.

A polluted run (the switch left on, nine MiB of drops left behind, then reset) starts clean, so the
module's tests are order-independent.

## What could not be verified here

- The tests' GREEN under Wine, and the count it moves (`cargo test -p larp-gpu --lib`): the orchestrator's.
- The wiring itself: `crate::mips::store_line(frames)` is one call in `host.rs`'s per-second block, and
  `crate::mipstore::dropped` one call in `Store::drop_oldest`. A test cannot open a Host (no device, no
  store with real textures), so a mutant that deletes either call is caught by reading the diff or by a run,
  not by a host test. Said plainly.
- That the line prints on the frame thread's thread-local subscriber like the counts line (same block, same
  `tracing::info!`): read, not run.

## For the next release run

Release at the merge of this branch, the owner's save, `LARP_STALL_S=1 LARP_CARD_TIMES=1`, the car entry
that produced frame 26408. The line to read:

1. **at the stall's second**: `kept` against the ceiling. On the dig's numbers (card use 5099 MB of a
   13832 MB target, ceiling 512 MiB) expect a store well under its ceiling and few drops — then the trim
   did not iterate and the 958 ms is not its drop loops (L1's `/ mips / trim` row should read ~0.00 ms,
   which is the same statement from the other side).
2. **if `kept` sits at the ceiling with drops per frame in the hundreds or thousands**, the ceiling's loop
   did run, and its cost — linear in drops — belongs in the stall's account; that is the one condition under
   which `LARP_KEPT_MIPS_MB=1024` (dig action 5) is the next arm. **Corrected 2026-12-11** (finding E): the
   drops alone prove nothing — `Store::drop_oldest` is also called from the heap-budget loop — and kept well
   under the ceiling does not exclude dropping; the pair (`kept` at the ceiling, drops per frame) is the
   ceiling path's signature, either half alone is not.
3. **`0 kept at the frame (0 MiB, no ceiling yet)`** means the store was never used, so no trim has computed
   a ceiling: the stall cannot be the store's, and the premise line (`mip handles: premises`) should say so
   too. **Corrected 2026-12-11** (finding E): as first written this rule read the zero ceiling as "the card
   reported no budget", which was the opposite of the code — a *computed* zero is the different state
   `0 kept at the frame (0 MiB of a 0 MiB ceiling)`, and with it the trim drops every kept texture as it is
   kept, so that line can stand beside `drops > 0` (keep-then-drop churn, the one state in which the trim
   runs on every keep), which is a finding, not an idle store.
4. **the dropped rate against `/ mips / trim`'s row** is the cross-check: a trim row above the drops' cost
   means the time is somewhere else in the trim (the `cardmem::figures()` look, the heaps' bytes).

## Pending

- Wine gate: the three tests' GREEN, and the suite's count (602 + this lane's 3 = 605 expected, minus
  whatever L1/L2/L4 add).
- The line's units (MiB) differ from the counts line's (decimal MB) by design; if a later run reads them
  side by side and wants one unit, changing both is its own change.
- `hostmem`'s DEBUG-gated kept-bytes clause is untouched; with this line in release its `(kept mip textures
  N MB)` is redundant in a diagnostics build, and can be dropped when someone next edits that line.
