# Lane texsend-parts2 — `mips` and `preludes` split into six parts a stall line can name

Branch `lane/texsend-parts2`, worktree `worktrees/texsend-parts2`, from `master` `ac69dbf4`.
Brief: `run-dirs/fleet/queue-2026-12-11-stutter.md` L1. Evidence: `run-dirs/fleet/2026-12-11-mips-preludes-dig.md`
(the release run `a9f24744`, frame 26408: `submit: texture_send / mips` 958.3 ms and `submit: preludes`
872.3 ms, neither located inside itself).

The dig's verdict is the reason for this lane: `mips` wraps the kept store's trim, the op recording, a host
list's open/close/execute and up to ~2000 descriptor remakes; `preludes` is each list's tail (35 times) plus
`copyback::behind`. A stall in either said only `mips` or `preludes`.

Nothing was launched, no Windows test binary was run from this lane, no game data is in any commit
(`python3 -I scripts/check_no_game_data.py` clean), and `docs/knowledge-base/TODO.md` was not touched.

## Commits

| commit | what |
|---|---|
| `9e9c05e8` | `test(gpu/submitzones)`: the six parts' names, their glue lists, the chain and the stall line (the measured RED) |
| `3be18b51` | `feat(gpu/submitzones)`: the six `Place` variants, `part()` at six work sites, the chain walk, every stage's `/ other` |

The record's own commit is not in the table — it cannot name itself.

## The measured RED

`9e9c05e8` alone, `CARGO_BUILD_JOBS=1 nice -n 19 cargo check --locked -p larp-gpu --tests
--target x86_64-pc-windows-msvc` (the `xwin` env of AGENTS.md): **32 errors, nothing compiled, nothing ran**.

- `no variant, associated function, or constant named … found for enum submitzones::Place` (E0599), 21:
  `MipsTrim` 3, `MipsSend` 8, `MipsSlots` 2, `PreludeLists` 3, `PreludeLayouts` 2, `PreludeCopyback` 3 — the
  last of them the host test in `host.rs`.
- `cannot find value …` / `cannot find function …` (E0425), 11: `MIPS_PARTS` 2, `PRELUDE_PARTS` 2, `parts` 7.

No test body was executed, so the RED is a compile RED only — the shape the sibling lane measured, and the
only one available for a Windows-target crate from this box.

## The six parts

| part | work site | what it covers |
|---|---|---|
| `submit: texture_send / mips / trim` | `host.rs:8787` (`mips::submission`) | `Store::trim`: the card's use, the ceiling, the drops |
| `submit: texture_send / mips / send` | `host.rs:8792-8940` (to the `drop(send)`) | `mips::take`, the op loop, `Close` + `ExecuteCommandLists`, retire, the counts |
| `submit: texture_send / mips / slots` | `host.rs:8945-8951` | `slots_showing_batch` and one `descriptor::remake` per slot |
| `submit: preludes / lists` | `host.rs:11392-11409` | `repeat`, `sync_list`, `prelude`, `layers_before` — once per list |
| `submit: preludes / layouts` | `host.rs:11432-11435` | `list.layouts_submitted()` |
| `submit: preludes / copyback` | `host.rs:11455-11459` | `copyback::behind` |

`/ lists` ends at `layers_before`, before the skip test and the hudless take, so `preludes / other` is exactly
that glue: the released test, the skip test's flags, `take_hudless`, `ends_at_write` and the `to()` calls
between lists. `/ send` ends after `drop(ops)`; `/ slots` is opened after it, so the slot work is `mips`' and
not the send's.

`part_of()` names the **immediate** parent (`MipsTrim → TextureMips → TextureSend`, `PreludeLists →
Preludes`), which is what makes `part()` charge a part of a part to `mips` and `mips`, in turn, to the send.

## The stall line

`send_since`'s lookup is the chain walk `belongs_to(place, TextureSend)`, and the send is published on entering
any stage that belongs to it (it was published only for the send and its direct parts before). With only
`LARP_STALL_S=1`, a stall inside a part of a part now reads:

```
... preparing a submission (of 1 lists) for 958.3 ms, in 'submit: texture_send / mips / send' for 958.0 ms,
texture_send 958.3 ms in all of it
```

The suffix is still the **send's** whole, not `mips`': the part's own `for` restarts at the boundary and so does
`mips`', and the send is the figure a reader compares with the prepare's 958.3 ms. The part's name carries the
path, so the reader sees `mips` in it. (The dig's §3 sketched `mips 958.3 ms in all of it`; carrying a second
figure would mean a second clock read on every part and a second number on the line for a stage whose whole is
already `<=` the send's — not done here.)

## The stage line (`LARP_CARD_TIMES`)

Every stage that has parts now names its glue, not only the send: `/ other` follows the stage's row and is
that stage's own time less its parts'. A stage printed at 0.00 only because *its* parent was named gets no
glue row (there is nothing to attribute), which keeps a named-but-empty `mips` from printing four zero rows.
Rows are printed in `Place::ALL` order, so a parent is followed by its glue and then by its parts. Two lines
from the host harness (§ Gate):

```
... to frame 7: submit: texture_send 0.10 ms, submit: texture_send / other 0.05 ms,
submit: texture_send / mips 0.05 ms, submit: texture_send / mips / other 0.01 ms,
submit: texture_send / mips / trim 0.00 ms, submit: texture_send / mips / send 0.04 ms,
submit: texture_send / mips / slots 0.00 ms, submit: texture_send / take 0.00 ms,
submit: texture_send / drain 0.00 ms, submit: texture_send / due 0.00 ms,
submit: texture_send / flips 0.00 ms, submit: texture_send / linger 0.00 ms; 0.10 ms in all of them
```

```
... to frame 7: submit: preludes 0.10 ms, submit: preludes / other 0.01 ms,
submit: preludes / lists 0.05 ms, submit: preludes / layouts 0.03 ms,
submit: preludes / copyback 0.01 ms; 0.10 ms in all of them
```

The total is unchanged: a part is counted once, through its parent, and a stray part (one charged while its
parent was no stage) still counts on its own. Parts print at 0.00 ms wherever their parent is named, so a
reader gets "not this part" rather than a missing row.

## What it costs

- `part()` at the new sites: two `now_us()` reads each (enter, drop). `mips` opens three, `preludes` opens two
  per list — 35 lists is ~70 opens a submission, ~140 clock reads, each `Instant::elapsed` (tens of ns).
- One extra store per part while it publishes (the send's moment) and the same two stores as before.
- `belongs_to` is a walk of at most three `part_of()` arms, in `send_since` (once a stall line) and on entering
  a stage.
- `parts()` and the `/ other` row: one array lookup and a small sum per named parent, in the formatter that runs
  once a second.
- Nothing is added to the submission's hot path: no allocation, no lock, no atomics beyond the existing ones.

## Gate

From the worktree root, the `xwin` env of AGENTS.md, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run
1.98.1-x86_64-unknown-linux-gnu`, `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` in four
shapes — all clean, no warnings:

| shape | result |
|---|---|
| (no features) | `Finished dev profile … in 12.44s` |
| `--features diagnostics` | `Finished … in 13.61s` |
| `--tests` | `Finished … in 0.04s` (fresh from the same run's cache) |
| `--tests --features diagnostics` | `Finished … in 14.76s` |

Host harnesses of the module's pure side (scratch, outside the tree: `~/.hermes/cache/scratch/parts-harness.rs`,
`parts-accounting.rs`; copies of `submitzones.rs`' `Place` tables, `parts`, `belongs_to`, `shown`, `text`,
`leave_for`, `part`, `Opened`'s drop and `send_since`, with only the clock and the profiler's zones stubbed):

- formatter/table checks — `all pure checks passed`, with the two lines quoted above;
- accounting checks — `spent: mips/send 3055us, mips 3055us, send 3055us`, `spent: preludes/list 2054us,
  preludes 2054us`, `all accounting checks passed` (a part of a part keeps its own row, `mips` and the send
  carry it, nothing is charged to a parent that was not the stage, and `send_since` answers from any depth).

Docs/backstops from the worktree: `python3 -I scripts/check_no_game_data.py` → rc 0; the nine
`tests/test_docs_*.py` and `tests/test_check_no_game_data.py` → all pass. No game unit was running.

## Tests added

`submitzones` (they compile under `--tests`; their execution is the Wine gate's):

- `a_part_of_a_part_is_named_with_its_whole_path` — the six names (`… / mips / trim|send|slots`,
  `preludes / lists|layouts|copyback`), each `part_of()` its immediate parent, `mips` still the send's part,
  `preludes` a stage of its own, and both lists three long.
- `every_part_of_a_stage_is_in_that_stages_glue_list` — for every place, a part is in its parent's `parts()`
  list and every listed entry is that parent's part; the send's list is six, `mips`' and `preludes`' three,
  `pieces_send`'s empty. This is what keeps `/ other` from subtracting a part twice or missing one.
- `a_part_of_a_part_is_charged_up_the_whole_chain` — `part(TextureMips)` then `part(MipsSend)`: the leaf is
  published and carries the send (`send_since`), the drop returns to `mips` and then to the send, and the rows
  satisfy `send >= mips >= leaf >= 2 ms`, with an unopened part at 0.
- `the_send_moment_is_read_through_every_depth_of_its_parts` — `send_since` answers for the send, `mips` and
  both depths of its parts, and for none of `preludes`, its parts or `pieces_send`.
- `stage_text_counts_a_part_of_a_part_once_and_names_every_glue` — a named `mips` prints `trim`/`send`/`slots`
  (two at 0.00), `mips / other` is `mips` less them, the send's `/ other` is the send less `mips` and the other
  five, and the total is the send's alone.
- `stage_text_counts_a_stray_part_of_a_part_on_its_own` — `MipsSend` charged with `mips` and the send at zero:
  it has its row, it is in the total, and no `/ other` is printed (no parent ran).
- `stage_text_names_the_glue_of_every_stage_that_has_parts` — `preludes` with its three parts prints the three
  rows and `preludes / other` (the remainder), counted once.

`host`:

- `submitting_line_names_the_part_of_a_part_of_texture_send` — the line for `Place::MipsSend.name()` says
  `in 'submit: texture_send / mips / send' for 0.4 ms, texture_send 958.3 ms in all of it`: the part's name is
  the whole path and the figure beside it is still the send's.

The existing tests that describe the old shape were left as they were and still hold: the send's six parts,
its `/ other`, the stray part, the `to()` inside a part, the floor, and the two `submitting_line` shapes.

## What this lane could not verify

- **No test was executed here.** `larp-gpu`'s tests are Windows-target; running them is the orchestrator's Wine
  gate. The host harnesses above are the only execution this lane has, and they are copies.
- **No run.** Whether a stall now lands in `/ trim`, `/ send` or `/ slots` is a measurement, not a claim.
- **The work sites in `host.rs` open their parts by hand.** A mutant that deletes one of the six `part()` lines
  (or moves a `drop(send)` across the slot work) is caught only by reading the diff or by a run: there is no
  `Host` without a D3D12 device, so no host test can drive `mips_send` or the list loop.

## For the next run

Release at this branch's HEAD with `LARP_STALL_S=1 LARP_CARD_TIMES=1`, the owner's save, the same car entry
that produced frame 26408:

1. the next multi-second `mips` stall names `/ trim`, `/ send` or `/ slots`, with `texture_send … in all of it`;
2. `preludes`' 872 ms names `/ lists`, `/ layouts` or `/ copyback`;
3. the stage line carries `mips`' three rows and `preludes`' three, each stage's `/ other`, and the send's six —
   so the seconds the run spends in `mips` are attributed inside it.

Read the answer with the dig's §5: `/ trim` at 0.0 ms is the expected reading on that memory state (asked
saturates to 0), so a 958 ms stall showing there would mean the trim's inputs changed; `/ slots` small and
`/ send` large points at `allocators::open`/`list.Reset`/`Close`/`ExecuteCommandLists` (the L2 lane's counters);
`preludes / copyback` alone would make `copyback::behind` the whole stall.

## Pending

- The tests' GREEN under Wine is the orchestrator's measurement (`cargo test -p larp-gpu --lib`, expected 602 +
  the eight added: seven in `submitzones`, one in `host`).

## The Wine gate (orchestrator, 2026-12-11)

`619 passed; 0 failed; 34 ignored` at the merge, but not at the branch: the first run read **618 passed; 1
failed**, `submitzones::tests::a_part_of_a_part_is_charged_up_the_whole_chain`, `send >= mips` by one
microsecond (send 3,091, mips 3,092). It passed when run alone, which is the tell: the accounting, not the
test, could invert.

The cause: a part's parent charge ended at its own `now_us()` read while its own row's charge ended at
`leave_for`'s later read, so each nested level could carry a microsecond the level above it did not. Fixed in
the merge commit `fix(gpu/submitzones): a part's row and its parent's charge end at one clock read`: `drop`
hands the parent and the part's start to `leave_for_charging`, and both rows are charged from the same `now`.
The chain is monotone by construction now — and a boundary costs one clock read instead of two.

- Inside the parts: `mips / send` still wraps the `Close` + raw-queue `ExecuteCommandLists` with the op loop;
  splitting those two is L2's counters, not this lane's.
- `mips / other` is expected to be ~0.00 ms (three opens, no glue work); if a run shows it large, a cost is
  hiding between the parts.
