# Lane texsend-split — the send's parts and gathers, named in a release stall line

Branch `lane/texsend-split`, worktree `worktrees/texsend-split`, from `master` `3367705b`
(the brief's `3f6495ed` plus the docs commit on top). Evidence: `run-dirs/leotux-645cc19/stutter-still.stdout`
(a release run with only `LARP_STALL_S=1`), frame 3496: one submission stalled 4,431.9 ms with
`in 'submit: texture_send' for 4431.8 ms` while the GPU was idle, when the owner got into a car.
Findings: `run-dirs/fleet/texsend-split-findings.md`.

Nothing was launched, no Windows test binary was run from this lane, no game data is in any
commit (`scripts/check_no_game_data.py` clean).

## Commits

| commit | what |
|---|---|
| `e589d4a2` | `test(gpu/texture_send)`: six tests, no production change (the measured RED) |
| `4c243202` | the four parts in `submitzones`, the `texsend` counts, the call sites, the four-row shape |
| `738765cc` | the lane's first record |
| `08ddceeb` | the three gathers get parts (`/ take`, `/ due`, `/ linger`), the send's whole on the stall line, `part_since` |
| `be7725b8` | the line's total counts a stray part on its own, and the send's glue is named `/ other` |
| `e6037799` | the record with the corrected cost claims and line shapes |
| `2d722717` | the crown decisions' tests (publish, every part, charge under a stage, counters' switch) |
| `e30a228b` | the whole send is published with the parent too, from its first instant |
| `88f8f498` | the record: commit table and the parent's whole-send test |
| `52471313` | the counts test's figures are decimal MB (the Wine gate's one failure) |
| `ddac0681` | sentinel `SEND_NOTHING` (0 is a moment), the `to`-inside-part clamp, `/ other` at its parent |
| `4f0e8c8d` | tests: a send at microsecond zero, and the no-double-count total |

## The intentional RED (first round)

Measured on `e589d4a2` alone (`cargo check --locked -p larp-gpu --tests
--target x86_64-pc-windows-msvc`), 27 errors, no test compiled or ran:

- `no variant … TextureDrain` ×6, `TextureMips`/`TextureFlips`/`TextureLinger` ×3 each (E0599);
- `no method named part_of` ×2 (E0599), `cannot find function part` ×1 (E0425);
- `cannot find value COUNTS` ×2, `cannot find function text` ×2, and one each of
  `MADE_TEXTURES`, `MADE_BYTES`, `UPLOAD_BUFFERS`, `COPIED_BYTES`, `SLOTS_SHOWN` (E0425).

The tests added after the change (the verifier's round) compile against the implementation and
have no measured RED of their own; their execution is the Wine gate's.

## What the send now names

Six parts, in run order (`SEND_PARTS`), every one a `Place` in the same table the stall line
reads, so the release line, the trace and the `LARP_CARD_TIMES` rows agree:

```
submit: texture_send / mips    mips_send: the kept store's trim, take, the handles' copies
submit: texture_send / take    texevents::take — the queue's lock, reading every waiting upload
submit: texture_send / drain   texture_drain
submit: texture_send / due     texevents::due — the held slots' lock and a walk of them
submit: texture_send / flips   the mirror of each due handle
submit: texture_send / linger  texevents::lingered (linger list + title memory, Wine's mmap lock) and the unmake pass
```

The gathers were outside every part in the first cut; `take`, `due` and `lingered` are now parts
of their own (`TextureTake`, `TextureDue`, and `TextureLinger` wraps its gather as well as the
loop), so no second of the parent is unattributed. `place.part_of()` names `TextureSend` as the
parent of all six, and `to()`'s doc forbids a `to()` inside a live part (a part's charge to its
parent runs from its own `part_since`, so even that misuse cannot cut the parent short).

### The stall line

`stage_now` names the part; `send_since(place)` publishes the moment `to(TextureSend)` began, so
the line carries the whole send beside the part:

```
... preparing a submission (of 1 lists) for 4431.9 ms, in 'submit: texture_send / drain' for 4400.0 ms,
texture_send 4431.9 ms in all of it
```

A stall between parts also reads `in 'submit: texture_send'` — with the same
`texture_send … in all of it` suffix, because the send's start is published with the parent as
well: the parent's own `for` restarts at every boundary just as a part's does.

### The stage line (`LARP_CARD_TIMES`)

```
the submitting thread's stages of a submission (LARP_CARD_TIMES), per frame over 40 frames,
to frame 3536: submit: texture_send 183.20 ms, submit: texture_send / other 0.10 ms,
submit: texture_send / mips 0.00 ms, submit: texture_send / take 0.10 ms,
submit: texture_send / drain 182.90 ms, submit: texture_send / due 0.00 ms,
submit: texture_send / flips 0.10 ms, submit: texture_send / linger 0.00 ms;
183.20 ms in all of them
```

- Every part of a named send prints, at 0.00 ms where it cost nothing: a missing row would read
  as "not measured".
- The parent's row is the whole send. The parts are its time too (double-booked on purpose), so
  the total counts it once, through the parent.
- `/ other` is the glue: parent minus the six parts (entering and leaving each, the `made` and
  counts ends). It is computed, not a stage, printed at the parent's row so a reader finds it
  beside `texture_send`, and named so the parent and its parts cannot disagree invisibly.
- A part is excluded from the total only where `spent[parent] >= spent[part]`. A stray part
  charged while its parent was no stage counts on its own; a parent with no charge cannot make
  the total 0.00 for a send that cost something.
- The send's published moment is held in `PUBLISHED_SEND` with `SEND_NOTHING` (`u64::MAX`) as
  "no send", not 0: `host::now_us()` is 0 for the first microsecond of the process, and a
  filtered or serial run can have its send be the first clock read.
- A `to()` inside a live part is forbidden, but survives honestly: the parent's charge stops at
  the `to` (`SINCE`), so the post-`to` seconds belong to the new stage only and the line's total
  does not count them twice.

### The counts (`crate::texsend`, same switch)

```
what texture_send made (LARP_CARD_TIMES), per frame over 40 frames, to frame 3536:
3.0 textures (12.50 MB), 2.0 upload buffers, 48.30 MB copied, 12.0 slots shown
```

They are the send's, not a part's: textures made while the send ran (both the drain and mips
paths) and their allocation MB; distinct upload buffers; MB copied as the driver lays the copies
out (footprint `RowPitch` padding included); show work — drain mirror handles (each may make
several descriptor slots), mip remakes, flips.

## What it costs

- `part()`: two `now_us()` reads per part (enter and drop) — `leave_for` reads the clock
  unconditionally; it is not conditional on a prepare. Inside a prepare it also writes the
  published word and moment on entering the part, and the send's moment when the part is
  published (three stores), then two on the way back to the parent.
- `texsend::made()`: two relaxed loads per send, always — the only counter work when
  `LARP_CARD_TIMES` is off. Nothing is incremented: every `add` and `texture_made` returns
  before touching an atomic with the switch off.
- The per-send upload loops in `mips_send`/`texture_drain` run only inside
  `if crate::cardzones::times()`.
- The line's formatter is pure and runs once a second.

## Gate

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc`, `CARGO_BUILD_JOBS=2
nice -n 19`, the `xwin` env of AGENTS.md: clean, no warnings, in four shapes — without features,
`--features diagnostics`, `--tests`, and `--tests --features diagnostics`.

Docs/backstops, from the worktree: `python3 -I scripts/check_no_game_data.py`, the nine
`tests/test_docs_*.py` and `tests/test_check_no_game_data.py` all pass. No game unit was running.

## The Wine gate

`88f8f498`: 600 passed / 1 failed / 34 ignored. The failure was
`texsend::tests::the_counts_are_off_with_the_switch_off_and_on_with_it` at
`texsend.rs:232`, and it was the test, not the switch:

- the off-phase asserts at `:217` and `:218` passed (counts `[0;5]`, line `""`);
- the line printed by the failure carried `1.05 MB` and `3.15 MB`, which is the
  test's own `1 << 20` / `3 << 20` through `text()`'s `bytes / 1e6` — the
  expectation said `1.00` / `3.00`.

So the switch override is read live on every `on()` call (`ON_TEST`), and
`Clean::take`/`reset_for_test` wipe `FRAME`, `MADE_ALL` and the override; no test
latched it. Fixed in `52471313` by handing the counters decimal MB, asserting
`on()` false/true around the phases, and naming each figure.

Proved off the Wine gate with a host harness of the module's switch, counters and
`text`, run twice in one process — clean, then after a "previous test" left the
switch on and both counters dirty: off -> counts `[0,0,0,0,0]`, line `""`; on ->
counts `[1,1000000,2,3000000,4]`, line `what texture_send made (LARP_CARD_TIMES),
per frame over 1 frames, to frame 7: 1.0 textures (1.00 MB), 2.0 upload buffers,
3.00 MB copied, 4.0 slots shown`. The polluted run behaved identically, so the
module's tests are order-independent and pass under `--test-threads=1`.

## Tests (the verifier's round)

- `submitzones`: `part_publishes_the_part_it_opens_and_the_send_it_belongs_to` (the crown
  decision: `stage_now` names the part and `send_since` its send, then both revert on drop);
  `every_part_of_the_send_is_published_with_its_own_name` (drives all six through `part()`);
  `a_part_charges_its_parent_only_while_the_parent_is_the_stage`;
  `a_to_inside_a_part_does_not_cut_the_parent_charge`;
  `stage_text_names_the_sends_glue_and_counts_a_stray_part_on_its_own`;
  plus the first round's name, row, parent-only and total tests, updated to the six.
- `texsend`: `the_counts_are_off_with_the_switch_off_and_on_with_it` (a test-only override, a
  serial clean slate), beside the two formatter tests.
- `host`: `submitting_line_names_the_part_of_texture_send_a_stall_is_in` asserts the
  whole-send suffix; `submitting_line_carries_the_whole_send_with_the_parent_too` pins it for
  the parent's row; `submitting_line_names_the_stage_a_prepare_is_in_and_its_ms` and
  `submitting_line_leaves_the_stage_out_between_submissions` carry the fifth argument.

The work sites in `host.rs` still open their parts by hand; a mutant that deletes one line there
is only caught by reading the diff or by a run, not by a host test — there is no Host without a
D3D12 device. Said plainly rather than claimed.

## For the next run

Release candidate at this branch's HEAD, the same save and the car entry that produced frame
3496, with `LARP_STALL_S=1 LARP_CARD_TIMES=1`:

1. the next multi-second prepare's `WARN larp_gpu::stall` names the part (`/ take`, `/ due`,
   `/ drain`, `/ flips`, `/ linger` or `/ mips`) and carries `texture_send … in all of it`;
2. the stage line carries each part's row and `/ other`;
3. the counts line says whether it was a few big textures or thousands of small ones.

## Pending

- The tests' GREEN under Wine is the orchestrator's measurement.
- Inside the parts: the drain's `small_list` hand-off and copy loop, and the mips detile work,
  are one zone each.
- The 684.7 ms `between submissions` stall in the same file is not this lane's.
