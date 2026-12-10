# Lane i4c-readcost — a frame's copies by key, conserved against the frame line

2026-12-10 · branch `lane/i4c-readcost` · worktree `worktrees/i4c-readcost` · base master `dc2787de`,
rebased before hand-over onto master's tip `56a053aa` — `lane/i2-nullskip`, `lane/i1-safecopy`,
`lane/i4f-feedcheck` and `lane/i4b-undeclared` merged. i4f touched `askwhy.rs`, `heapfeed.rs`, `host.rs`
and `shadow.rs` and is the one merge that needed resolving (below). Every gate below was run on that
final tree.
Built from `run-dirs/fleet/2026-12-10-i4-instruments-dig.md` §4.3 ("per-key read cost in a release
build"); the lane's own record of what it found is `run-dirs/fleet/i4c-readcost-findings.md`.

## What it does

`LARP_READ_COST=1` charges every byte the frame line's `copies N MB` counts to one key as it is
copied, and prints an INFO line after the frame line:

```
copies by key per frame: 3 keys of 0.1 MB or more, 0.96 MB attributed of 0.96 MB copied (within 1%); 1 reader's bytes were all copied whole; the heaviest: 0x7f000000+0x2625a00 0.40 MB copied whole, 0x7f400000+0x1312d00 0.25 MB a table SRV, a fill of upload memory 0.15 MB, a title buffer copy 0.09 MB
```

A tally that does not conserve within 1% prints `(0.30 MB unaccounted, 25.0% off, not within 1%)`
instead of `(within 1%)` and WARNs once a run — a broken tally must not read as a clean breakdown.

1. **The arithmetic** (`crates/larp-gpu/src/readcost.rs`, compiled in every build): `top(&[Entry], n)`
   (most bytes first, ties in key order, so the list is the same whatever order the map was walked in
   and a tie at the cut keeps the same keys) and `conserved(attributed, total)`
   (`abs_diff <= total / 100`, either way, no multiplication that a large total would overflow). The
   line lists the four heaviest keys; the count sentence says how many carry 0.1 MB a frame or more.
2. **The tally** is a value (`Tally`), not a scatter of statics, so the charge sites' arithmetic can be
   driven and read without a device. Three families, each byte once:
   - `Key::Bind { start, len, who }` — a refresh of a host copy that a bind asked for: the bytes it
     copied, under the kind of the **first** ask merged into that copy, and the range those asks
     covered together. A copy is one unit per submission: the key says which copy and whose first ask,
     **not** which binds paid — deterministic within a frame, not stable across frames — and the range is
     the asks' union as the batch gathered it, not the copy's own span, not clipped to the heap inside it.
   - `Key::Whole { src, len }` — of such a refresh, the bytes copied whole because the title announces
     nothing about their memory (`Shadow::update_free`), charged to their source instead of the bind.
     A bind whose bytes were **all** copied whole keeps an entry of zero, so the reader is still named
     (it is the population a sampled read check would spend samples on for nothing); the line counts
     them.
   - `Key::Class` — a copy no bind asked for: the title's own buffer copy, a fill of upload memory, the
     by-size path (`Shadow::take_exact`), and a refresh with no asker recorded (its own class, never
     put under a kind it may not have had).
3. **The charge sites are the three that add to `PREPARING[1]`** — the figure `Meter::frame` reads as
   the frame line's `copies N MB`. That is what makes conservation a check of the sites rather than of a
   second total: `host.rs` charges beside each `PREPARING[1].fetch_add` (the title's buffer copies and
   fills, `Batch::update`'s refresh, its by-size path). `Gathered` carries the first refresh's `Who`
   (an `Option<Who>`, set only when the switch is on); `Shadow::update_free` calls `readcost::whole`
   where it copies whole, and reads the clock for it only when a line divides by it.
4. **The divisor is the report's frame count.** `readcost::line(line_frames, copy_mb * line_frames *
   1e6)`: `line_frames` is the count the frame line's own figures divide by, and the charges were
   drained over that whole stretch. The first cut of this lane passed the last second's `frames`
   instead, which printed 400% off on every line and inflated every key five-fold; the test
   `the_divisor_is_the_report_s_frames_not_the_last_second_s` now prints that 400% line and fails on it.
5. **`Ask` carries `Who` in every build** (`askwhy.rs`): two bytes (`Who` is `repr(u8)`, plus the byte
   saying whether a size was declared), asserted at compile time and by a test. `Who` gains `Ord` for
   `top`'s tie-break; `askwhy::words` is the free function both the `Ask` method and the line use.
6. **INFO promotions under the switch**: `heapfeed::line` ("the fed graphics heap per frame") and
   `copystat::log`'s "copied whole" top-N print (diagnostics builds). The first is not decoration — see
   the accounting below — and it prints **once a second**, because `line()` drains the feed's counters
   every second and that is the only place their megabytes appear at INFO; promoting it at the frame
   line's five-second cadence would need the counters accumulated across calls, which is `heapfeed`'s
   contract and i4f's, not this lane's.

## What is charged, and what is not (the honest denominator)

The line's figure is **the frame line's copies MB**, and only that.

- **Charged**: copies on the processor — the refreshes of host copies a bind asked for, the copies
  of memory nobody announces, the title's own buffer copies, fills that run on the CPU, the by-size
  path.
- **Not charged, because they never reach that figure**: copies taken on the card (the copy queue's
  fed-heap sends, buffer objects, taken buffers and pieces; `copy_on_card` and the fills planned
  into a list's prelude), the fed graphics heap's own takes (the feed copies at the title's
  announcements, not at binds, and `PREPARING[1]` never sees them — its line follows, promoted by the
  same switch), and reads of title memory that copy nothing (`crate::safecopy` in place).

So `attributed of total` is a statement about one population: what the layer copied on the CPU in
that stretch. On a title where the fed heap is where most of the copies go, the frame line's
`copies MB` is **not** the frame's whole copy cost — that is why the fed heap's line is promoted with
it, and why this line does not claim to be the total.

## The merge with i4f (`lane/i4f-feedcheck`)

Both lanes independently made `Ask` two bytes in a release build (`Who` + whether a size was declared),
so the rebase conflicted on `askwhy.rs`'s doc comments and the `const` assertion only — no semantic
conflict. The merged file is a superset of both: i4f's unconditional `declared()` (its release
`Reads::note` needs it, returning `Some(u64::MAX)` when a size was declared) **and** this lane's
`Ord` on `Who` and `askwhy::words` (the line's key and its rendering). i4f's rewritten
`heapfeed::line` keeps this lane's `say!` gate inside it, after the same `made()` guard.

**Nothing of master's is removed.** `git diff master` on the final tree yields sixteen removed lines and
each is one of this lane's own hunks replacing it: three `tracing::debug!` call sites (now
`say!`/`whole_say!`), three `cfg` lines on `Ask`'s field and on the clock in `update_free`,
`WHO_WORDS[self.who as usize]` (now `words`), `let _ = ask;` (the ask is used now), the `#[derive]` line
without `Ord`, `let started = Instant::now()` (now `.then`), `copystat::whole`'s direct call (now through
`readcost::whole`, and still called itself under `diagnostics`), and five doc-comment lines merged into
longer ones.

## Commits

- `9a392746` test: the three tests alone in `readcost.rs`, with `mod readcost;` declared in `lib.rs`
  (RED measured: 31 errors — E0425 `conserved` 9, `top` 5, `CLASS_TITLE_COPY`/`CLASS_FILL` 1 each;
  E0433 `Key` 6, `Who` 3; E0422 `Entry` 6).
- the change: `readcost.rs`, `askwhy.rs`, `host.rs`, `shadow.rs`, `heapfeed.rs`, `copystat.rs`.
- this commit: the `LARP_READ_COST` row in `docs/environment-variables.md` and this log.

## Tests, and the mutations they kill

Six tests; the four that carry the wiring are new since the verifier's pass:

| test | what it pins |
|---|---|
| `conservation_is_within_one_percent_either_way` | §1, both directions, 0/0, exactly 1%, a byte past it, and no overflow |
| `top_is_the_same_list_whatever_order_the_keys_arrive_in` | §1, ties and a tie at the cut |
| `the_frame_s_charges_keep_every_key_the_sites_give_them` | a frame line's charges through the real entry points (`whole`, `refresh`, `class`, `exact`): every key's identity and bytes, the zero-byte reader, one charge per byte, and the line's exact text |
| `the_divisor_is_the_report_s_frames_not_the_last_second_s` | §4: the same charges over 100 frames conserve and read 0.95 MB a frame; against one second's 20 frames the line is the 400%-off one it is here to prevent |
| `a_bind_and_a_whole_copy_of_the_same_range_are_two_entries` | the zero-byte reader again, driven through `whole`/`refresh`, bytes charged once |
| `an_empty_line_conserves_and_names_no_key` | nothing charged, nothing copied; a byte with no key is not conserved |

Mutations applied one at a time to the host copy and run against these tests — **20/20 killed**:

1. `Key::Whole` drops `src` 2. `Key::Whole` drops `len` 3. `Key::Bind` drops `who` 4. `Key::Bind`
drops `start` 5. `Key::Bind` drops `len` 6. `refresh` charges the span instead of the bytes copied
7. `refresh` forgets the whole copy's subtraction 8. `refresh` double counts the whole bytes
9. `refresh` puts an unasked refresh under `CLASS_FILL` 10. `whole` does not record the thread's whole
bytes 11. `class` drops its charge 12. `class` maps every copy to a fill 13. `exact` drops its charge
14. `exact` maps to the fill class 15. `charge` drops a zero 16. `charge` drops the key 17. the heavy
count includes zeros 18. the line divides by a fixed 100 frames 19. the total ignores what was copied
20. `refresh` drops a zero-byte bind.

Reproduce with the lane's harness (not in the tree): `readcost.rs` is copied verbatim into a
`rustc --test` file with only `askwhy::Who`, its words and `tracing` stubbed, and each mutation is a
textual substitution applied to that copy. The charge *sites* in `host.rs` are not reachable from a
pure harness; what it covers is every function they call, and the sites themselves are the three
`PREPARING[1]` additions, each with its charge on the next line.

## Gates measured (Windows target, `CARGO_BUILD_JOBS=2 nice -n 19`, xwin env as AGENTS.md gives it)

| Check | Result |
|---|---|
| `cargo check --locked -p larp-gpu` | clean, no warnings |
| the same with its test targets (`--tests`) | clean |
| the same with `--features diagnostics` | clean |
| the same with `--features diagnostics --tests` | clean |
| `cargo check --locked -p larp-gpu --release` | clean |
| the same with `--release --features diagnostics` | clean |
| `cargo test --locked -p larp-core` (the host crate's suite) | passes on the merged tree |
| `cargo build --locked --release -p larp` (the app, Windows target) | built, 2 m 10 s; `larp.exe` 18,101,248 bytes |
| the line in that release binary | `strings -a larp.exe` holds every piece of the format string, the switch-on line, the WARN, and `the fed graphics heap per frame` — compiled into a release build, no `cfg` gates it, only the switch decides |

No Windows test binary was run (AGENTS.md: that is the orchestrator's), and nothing was launched: what
is **not** proven here is the line as it prints in a run — the binary carries it, the A/B below is what
reads it. `size_of::<Ask>()` in a release build is **2** (the `const` assertion in `askwhy.rs`, and
`ask_is_two_bytes_and_keeps_who` asserts exactly 2).

## The run this lane hands over (not made: only the orchestrator launches)

The dig's run for I4.3: **the reference spot, one A/B**, release build, `run5-n3-reference`
conditions, 60 s in world.

- **A** (control): the build without the switch — the frame line and the heap's lines as they are.
- **B**: the same build with `LARP_READ_COST=1`.

Read: in B, (1) `copies by key per frame` after every frame line — whether it says `within 1%`
(every line must, or the tally is broken and the WARN names the discrepancy); (2) the heaviest
ranges, which are the answer I5 asks for: whether a sampled read check lands on them; (3) `the fed
graphics heap per frame`, now at INFO, for the copies that are not in the keyed figure. In A, no
`copies by key` line and the heap's line back at DEBUG: that is the whole difference the switch
makes, and it is the A/B.

**Decision rule.** If B's lines all conserve, the keyed breakdown is a number I5 can use: its heaviest
`0x…+0x…` entries are the ranges a 1-in-32 sample would have to reach. It says **which copies** are
expensive and whose first ask they were — not which bind paid: a copy's bytes are one unit per
submission, so a copy asking for several binds is its first asker's. A single line off by more than 1%
fails the instrument, not the layer.

## Next gate

Orchestrator measures the intentional RED on `9a392746`, runs `cargo test -p larp-gpu` (Windows
target, its own), launches the A/B, and merges. The dig's order is i1, then I4.3, then I4.1, then
I4.2; i1 and i4f are already on master and this branch is on top of both.
