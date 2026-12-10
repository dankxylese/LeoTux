# Lane i4c-readcost — a frame's copies by key, conserved against the frame line

2026-12-10 · branch `lane/i4c-readcost` · worktree `worktrees/i4c-readcost` · base master `dc2787de`,
rebased onto `7fc09232` before hand-over, after `lane/i2-nullskip` and `lane/i1-safecopy` merged (the
dig's order: i1, then I4.3); every gate below was re-run on that tree.
Built from `run-dirs/fleet/2026-12-10-i4-instruments-dig.md` §4.3 ("per-key read cost in a release
build"); the lane's own record of what it found is `run-dirs/fleet/i4c-readcost-findings.md`.

## What it does

`LARP_READ_COST=1` charges every byte the frame line's `copies N MB` counts to one key as it is
copied, and prints an INFO line after the frame line:

```
copies by key per frame (300 frames): 6 keys of 0.1 MB or more, 0.90 MB attributed of 0.90 MB copied (within 1%); the heaviest: 0x7f2c0000+0x64000 0.41 MB a table CBV, 0x7f300000+0x10000 0.22 MB copied whole, a fill of upload memory 0.18 MB, …
```

The line's shape is the dig's; the frame token is the frame count the figures were divided by (the
same `frames` the headline averages over). A tally that does not conserve within 1% prints
`(0.30 MB unaccounted, 25.0% off, not within 1%)` instead of `(within 1%)` and WARNs once a run — a
broken tally must not read as a clean breakdown.

1. **Pure logic** (`crates/larp-gpu/src/readcost.rs`): `top(&[Entry], n) -> Vec<Entry>` (most bytes
   first, ties in key order, so the list is the same whatever order the map was walked in and a tie
   at the cut keeps the same keys) and `conserved(attributed, total) -> bool`
   (`abs_diff <= total / 100`, either way, no multiplication that a large total would overflow).
2. **The tally** charges three families, each byte once:
   - `Key::Bind { start, len, who }` — a refresh of a host copy that a bind asked for: the range the
     refresh covered in that copy, and the bind's kind;
   - `Key::Whole { src, len }` — of such a refresh, the bytes copied whole because the title
     announces nothing about their memory (`Shadow::update_free`), charged to their source instead
     of the bind, so a bind's entry holds its watched bytes alone and one range can be both;
   - `Key::Class` — a copy no bind asked for: the title's own buffer copy, a fill of upload memory,
     the by-size path (`Shadow::take_exact`), and (should it ever happen) a refresh with no asker
     recorded.
3. **The charge sites are the three that add to `PREPARING[1]`** — the figure `Meter::frame` reads
   as the frame line's `copies N MB`. That is what makes conservation a check of the sites rather
   than of a second total: `host.rs` charges beside each `PREPARING[1].fetch_add` (the title's buffer
   copies and fills, `Batch::update`'s refresh, its by-size path). `Gathered` carries the first
   refresh's `Who` (an `Option<Who>`, set only when the switch is on);
   `Shadow::update_free` calls `readcost::whole` where it copies whole, and reads the clock for it
   only when a line divides by it.
4. **`Ask` carries `Who` in every build** (`askwhy.rs`): two bytes (`Who` is `repr(u8)`, plus the
   byte saying whether a size was declared), asserted at compile time and by a test. A key cannot
   name a bind without it. `Who` gains `Ord` for `top`'s tie-break; `askwhy::words` is the free
   function both the `Ask` method and the line use.
5. **INFO promotions under the switch**: `heapfeed::line` ("the fed graphics heap per frame") and
   `copystat::log`'s "copied whole" top-N print (diagnostics builds). The first is not decoration —
   see the accounting below.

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

## Commits

- `c091b153` test: the three tests alone in `readcost.rs`, with `mod readcost;` declared in
  `lib.rs` (RED measured: 31 errors — E0425 `conserved` 9, `top` 5, `CLASS_TITLE_COPY`/`CLASS_FILL`
  1 each; E0433 `Key` 6, `Who` 3; E0422 `Entry` 6).
- `03483cf2` the change: `readcost.rs`, `askwhy.rs`, `host.rs`, `shadow.rs`, `heapfeed.rs`,
  `copystat.rs` (with one wording fix in the line's WARN).
- this commit: the `LARP_READ_COST` row in `docs/environment-variables.md` and this log.

## Gates measured (Windows target, `CARGO_BUILD_JOBS=2 nice -n 19`, xwin env as AGENTS.md gives it)

| Check | Result |
|---|---|
| `cargo check --locked -p larp-gpu` | clean, no warnings |
| the same with its test targets (`--tests`) | clean |
| the same with `--features diagnostics` | clean |
| the same with `--features diagnostics --tests` | clean |
| `cargo check --locked -p larp-gpu --release` | clean |
| the same with `--release --features diagnostics` | clean |
| `cargo build --locked --release -p larp` (the app, Windows target) | built; `larp.exe` 18,041,856 bytes |
| the line in that release binary | `strings -a larp.exe` holds every piece of the format string (`copies by key per frame (`, ` frames): `, ` keys of `, ` MB attributed of `, `); the heaviest:`, `% off, not within 1%`), the switch-on line, the WARN, and `the fed graphics heap per frame` — the line is compiled into a release build and no `cfg` gates it; only the switch decides whether it prints |

No Windows test binary was run (AGENTS.md: that is the orchestrator's), and nothing was launched: what is
**not** proven here is the line as it prints in a run — the binary carries it, the A/B below is what reads it. The pure logic and its four
tests were copied verbatim out of `readcost.rs` into a standalone `rustc --test` file and run on the
**host**: `4 passed; 0 failed` — `conservation_is_within_one_percent_either_way`,
`top_is_the_same_list_whatever_order_the_keys_arrive_in`,
`a_bind_and_a_whole_copy_of_the_same_bytes_are_two_entries`,
`a_key_reads_as_its_range_and_its_megabytes_and_what_it_was`. `size_of::<Ask>()` in a release build
is **2** (a `const` assertion in `askwhy.rs` holds it at `<= 2`, and
`ask_is_two_bytes_and_keeps_who` asserts exactly 2) — the same fact lane i4f needs for the same
reason.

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

**Decision rule.** If B's lines all conserve, the keyed breakdown is a number I5 can use: its
heaviest `0x…+0x…` entries are the ranges a 1-in-32 sample has to reach, and its split by bind kind
says which binds pay. A single line off by more than 1% fails the instrument, not the layer.

## Next gate

Orchestrator measures the intentional RED on `a3d9dbc1`, runs `cargo test -p larp-gpu` (Windows
target, its own), launches the A/B, and merges after i1 (the dig's order: i1, then I4.3, then I4.1,
then I4.2) — the only file shared with i1 is `host.rs`, and its hunks are in another region.
