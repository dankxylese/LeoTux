# Lane texsend-split — the send's four parts, named in a release stall line

Branch `lane/texsend-split`, worktree `worktrees/texsend-split`, from `master` `3367705b`
(the brief's `3f6495ed` plus the docs commit on top). Evidence: `run-dirs/leotux-645cc19/stutter-still.stdout`
(a release run with only `LARP_STALL_S=1`), frame 3496: one submission stalled 4,431.9 ms with
`in 'submit: texture_send' for 4431.8 ms` while the GPU was idle, when the owner got into a car.
Findings: `run-dirs/fleet/texsend-split-findings.md`.

Nothing was launched, no Windows test binary was run from this lane, no game data is in either
commit (`scripts/check_no_game_data.py` clean).

## Commits (test first)

| commit | what |
|---|---|
| `e589d4a2` | `test(gpu/texture_send)`: six tests, no production change |
| `4c243202` | the four parts in `submitzones`, the `texsend` counts, the call sites, and the four-row shape |

## The intentional RED

Measured on `e589d4a2` alone (`cargo check --locked -p larp-gpu --tests
--target x86_64-pc-windows-msvc`), 27 errors, no test compiled or ran:

- `no variant … TextureDrain` ×6, `TextureMips`/`TextureFlips`/`TextureLinger` ×3 each (E0599);
- `no method named part_of` ×2 (E0599), `cannot find function part` ×1 (E0425);
- `cannot find value COUNTS` ×2, `cannot find function text` ×2, and one each of
  `MADE_TEXTURES`, `MADE_BYTES`, `UPLOAD_BUFFERS`, `COPIED_BYTES`, `SLOTS_SHOWN` (E0425).

Test names, by file:

- `submitzones.rs`: `a_part_of_texture_send_is_named_with_its_parent`,
  `a_part_is_its_own_row_and_part_of_its_parent`,
  `a_send_that_opens_no_part_shows_the_parent_alone`,
  `stage_text_names_a_part_under_its_parent_and_counts_the_parent_once`,
  and — added with the change, pinning the four-row shape rather than part of the measured RED —
  `stage_text_prints_the_four_parts_of_a_named_send`
- `texsend.rs`: `counts_text_gives_textures_uploads_mb_and_slots_a_frame`,
  `counts_text_is_empty_when_nothing_was_made`
- `host.rs`: `submitting_line_names_the_part_of_texture_send_a_stall_is_in` (pins the release
  line's shape; it compiles against the old function and is not part of the 27 errors)

**Their execution is the orchestrator's** — Windows-target tests, not run here under Wine.
`cargo check --tests` compiles them; the formatter expectations were checked by hand against the
format strings.

## What changed

- **Stages.** `submitzones::Place` gains `TextureMips`, `TextureDrain`, `TextureFlips`,
  `TextureLinger`, named `submit: texture_send / mips|drain|flips|linger` in both `name()` and
  the profiler's `of()`, and `ALL` keeps id == index (the existing identity test still holds).
- **Nesting.** `Place::part_of` names `TextureSend` as their parent. The new
  `submitzones::part(place)` is `enter(place)` plus a parent: on drop, while the thread is inside
  and holds the submission lock and the sums are on, it adds the part's elapsed time to the
  parent's slot before `leave_for` charges the part's own. The published stage is the part while
  it runs, so `submitting_line` names it without a change. The stage line's total counts a part
  once, through its parent (`text()` filters `part_of().is_some()` out of the sum), and prints
  all four parts of a named send — at 0.00 ms where one cost nothing — so the split is never a
  missing row.
- **Call sites.** `Host::mips_send` opens `/ mips` around `mips::submission`/`take` and the
  handles' copies; `texture_send` opens `/ drain` when `texevents::take()` has a `Drained`,
  `/ flips` when `due()` is non-empty, `/ linger` when `lingered()` is non-empty.
- **Counts.** New `crate::texsend`: per frame under `LARP_CARD_TIMES`, textures made while a send
  ran and their allocation MB (hooked in `Hosted::texture`), distinct upload buffers, MB copied
  from the copy footprints, slots shown (drain mirrors, mip remades, flips). One INFO line,
  printed after `submitzones::line`. Nothing is incremented with the switch off.
- **Hot path.** With the switch off, `part` is an `enter` with no atomic add and the counters
  return before touching `FRAME`; the per-send upload loops exist only inside
  `if crate::cardzones::times()`.

## Gate

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc`, `CARGO_BUILD_JOBS=2
nice -n 19`, the `xwin` env of AGENTS.md:

- without features: clean, no warnings;
- `--features diagnostics`: clean, no warnings;
- `--tests` (release and diagnostics): clean — the seven tests compile.

Docs/backstops, from the worktree: `python3 -I scripts/check_no_game_data.py`, the nine
`tests/test_docs_*.py` and `tests/test_check_no_game_data.py` all pass. `pgrep -af` before the
checks matched only the shell's own command line; no game unit was running.

## Decisions

- **One mechanism, the existing stage table.** The parts are `Place`s, not a second timer, so the
  release stall line, the trace and the `LARP_CARD_TIMES` sums all name the same thing.
- **A part is double-booked on purpose.** Its time is its own row and its parent's; the parent
  row answers "how long did `texture_send` take", the part answers "where in it". The line's
  total subtracts the parts so it does not exceed wall time.
- **`part_of` is on `Place`, not a separate nesting table.** A part's parent is a property of
  the stage, and the formatter and the drop path both read it from there.
- **Parts open only where the work is** (drain/flips/linger), except `/ mips`, which wraps
  `mips::submission`'s store trim too — an empty send's mips row is a few microseconds and stays
  under the print floor, and a stall inside the trim is named rather than attributed to the whole
  send.
- **Textures made by delta, not by call site.** `Hosted::texture` increments a process-wide count
  and a send reports the difference, so every path that makes one (drain, mips, slot remake) is
  covered without touching each `Maker` site. Imprecise only in that a texture the texture thread
  makes during the send's window is charged to it.
- **Slots shown counts handles for the drain's mirrors**, not each descriptor slot a mirror
  writes; the per-slot figure is not available at that call site without a second counter.

## For the next run

Release candidate `4c243202`, the same save and the car entry that produced frame 3496, with
`LARP_STALL_S=1 LARP_CARD_TIMES=1`:

1. the next multi-second prepare's `WARN larp_gpu::stall` names the part
   (`in 'submit: texture_send / drain' for … ms`);
2. the `the submitting thread's stages of a submission (LARP_CARD_TIMES)` line carries the part's
   row and its parent's;
3. the `what texture_send made (LARP_CARD_TIMES)` line beside it says whether it was a few big
   textures or thousands of small ones.

## Pending

- The tests' GREEN under Wine is the orchestrator's measurement.
- The parts are boundaries: inside `texture_drain`, the upload list's `small_list` hand-off and
  the `CopyTextureRegion` loop are one zone; inside `mips_send`, the detile work is one zone.
- The remaining 684.7 ms stall (`between submissions`) in the same file is not this lane's.
