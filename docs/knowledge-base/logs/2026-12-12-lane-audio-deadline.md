# Lane audio-deadline — the mixer's deadline, timed against the ring it takes from

Branch `lane/audio-deadline`, worktree `worktrees/audio-deadline`, from master `2f7cdcb7`. Brief:
`run-dirs/fleet/queue-2026-12-12-audio-deadline.md`.

The owner hears **crackle during the small stutters**. The mechanism now measured is a title worker
blocked inside a host call for 0.7–2 s (`docs/knowledge-base/logs/2026-12-12-entry-reset-and-allocators.md`:
the 1,356 ms `list.Reset` on "thread 584, `larp-image.dll+0x2215ea0`, priority 9 base 1"). A blocked
engine worker stopping the audio feed and a cracked buffer are the same event seen from two sides —
but the tree printed no feed, no gap and no deadline, so the reading was a hypothesis and no fix
could be judged against it. This lane adds the one instrument that turns it into a measurement.

Nothing here changes what a run does: with `LARP_AUDIO_DEADLINE` unset (the default) the mixer's take
path is what it was plus one relaxed load, and nothing is registered with the frame line's reports.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged,
pushed, rebased or rewritten; no game data, no keys, nothing online.

## The commits

| commit | what |
|---|---|
| `662449e9` | `test(hle/audio)`: the five tests, alone, with the predicted failure |
| `310383ea` | `feat(hle/audio)`: the instrument, and `larp-gpu`'s submission state / words / thread name |
| `44ed7ad0` | `docs(environment-variables)`: the switch's row |
| `2a3df6a1` | `fix(hle/audio)`: the last ring stored in the take's one home (found by the stub harness) |
| `6c7aab98`, `e159da09`, `0f76951c` | `docs(knowledge-base)`: this record, where the feed is not (`apu`, `dsp`), and its commit table |
| `2134de20` | `fix(hle/audio)`: the verifier's two majors and four minors — per-voice gaps, word 1 under the ring, the unreadable ring, the window's claim, the restart/seed notes, three more tests |
| `1fe009b5` | `docs(knowledge-base)`: the verifier's findings and what changed |
| `8d92e35c` | `fix(hle/audio)`: the delta verifier's blocker, two majors, four minors — the test target compiles, a reused voice starts afresh, the miss names its voice, the record's claim made atomic |
| this commit | `docs(knowledge-base)`: the delta round, and what the round-2 claim about the harness hid |

## The delta verifier's findings, and what changed (`8d92e35c`)

A second verifier returned **RETURN** on `1fe009b5`: one blocker, two majors, four minors. All seven
were taken.

1. **BLOCKER — the shipped test target did not compile.** `Slot` lost `#[derive(Default)]` and gained
   `last_take_us`, and two pre-existing test literals still listed three fields. `#[cfg(test)]` failed
   with **E0063 (missing field `last_take_us`)** before a single test ran. Both literals now name it
   (`AtomicU64::new(NEVER)`). **What this hid, and the record's own fault**: `1fe009b5` said "8
   passed" and meant the *stub harness*, which has its **own** `Slot` — so the one defect a shipped
   test could have, a struct literal the compiler rejects, was the one thing the harness structurally
   could not see. From here: a shipped-test claim rests on the orchestrator's gate and on nothing in
   this record; what this lane can and does claim without the gate is that every struct literal the
   change touches was found by `grep` and read (`Slot` at `audio.rs:2304` and `:2458`, `WorstTake` and
   `DeadlineWindow` in the tests), and that the file parses.
2. **MAJOR — a reused voice was judged against its last life.** `Xma::enable` reset the slot's `Taken`
   but not `last_take_us`, so the first take of a re-enabled voice could read a seconds-long gap and
   take the worst-late slot with it — the exact false positive the per-voice change exists to remove,
   on a path a title with dozens of voices takes constantly. The reset now sits beside the ring's, in
   the same guard, where the voice starts again; `disable` needs none of its own, since a voice comes
   back only through `enable`. `a_voice_re_enabled_has_no_gap_to_answer_for` takes, disables, enables
   and takes again, and requires late = 0.
3. **MAJOR — the worst late take could not name its voice.** The ring's format is identical across a
   dozen voices, so `WorstTake` now carries the context index (threaded through `take_done`/
   `note_feed` from `advance_read`'s own `index`), the line prints `on voice {n}`, and the
   starved-voice test asserts `worst.index == 0`.
4. **MINORS.** (a) The gap is the record's publication: `take_window` now reads it **first**, then the
   figures, then clears it by compare and swap and reports only if that swap won — a record a newer
   take stamps meanwhile is left whole for the next window — and the writer raises it in a compare and
   swap loop, so two racers can no longer leave the smaller gap in place. The residual limit (a
   winning tick can still print figures stamped between its load and its swap) is written in the code
   as a limit, not argued away as impossible. (b) The starved-voice test gave both voices one ring and
   one thread, so a wrong attribution passed: voice 1 now has **two blocks at 32 kHz mono (8.0 ms)**
   and is taken 6 ms after its own last — in time against its own ring, late against voice 0's — and
   the test asserts voice 0's index *and* ring. (c) The ring packing read word 1 twice; it is one
   volatile load now (`channels_of`/`rate_of` split it), and the two `Context` methods added for the
   old form are gone. (d) The block comment and the start line still described a process-wide interval;
   both now say **that voice's** previous take, name the mixer gap as the separate second figure, and
   the start line says a take is judged against its own voice's ring.

The harness earned its keep again, twice, and the record says what it caught: a doubled comma where
`on voice {n}` met the thread clause, and a `last_ring` assertion written for the wrong take order.
Both were in this round's new work; neither was in the tree when the tree was read.


## The verifier's findings, and what changed (`2134de20`)

A fresh-context verifier passed the lane with two majors and four minors. All six were taken; none was
argued down.

1. **MAJOR — the interval judged was process-wide, the deadline per-voice.** `LAST_TAKE_US` held the
   last take from *any* voice, so with a dozen voices taken in one pass the healthy gap is a fraction
   of a millisecond against a 5.3 ms ring: "late" could essentially only fire when the whole mixer
   stopped, and a single starved voice — the event `LARP_AUDIO_LOCK` documents and the crackle this
   lane chases — read **none late**. Each `Slot` now carries `last_take_us`, and a take is judged
   against its own voice's gap and its own ring. The mixer's gap is kept as a **second** figure (the
   longest gap between any two takes) because that is the blocked-worker question, and the two are
   printed apart: a mixer that stops for 1.2 s with every voice in time moves the second and not the
   count, and a starved voice is late in a window whose mixer never waited. The series test asserts
   both directions, and `a_starved_voice_is_late_while_the_mixer_moves_on` drives the real
   `advance_read` over two voices to prove it end to end.
2. **MAJOR — word 1 was read outside the ring lock.** `take_done` read the format through the new
   `Context::channels`/`rate` after the guard was dropped, and word 1 carries the writable bit the
   mixer sets **under** that lock (the protocol the `Slot` comment states; no tear on x86-64 today,
   but a protocol break in the hot path). The ring is now packed beside `let size` inside the guard
   and `take_done` takes `ring: u64`. With the switch off the packing closure never runs, so the take
   path is still one relaxed load.
3. **MINOR — the raw ring size reaches the instrument.** `size` was `field(0,22,5).max(1)`, so a voice
   whose word 0 reads 0 ("not decodable yet", `step`'s own state) was judged against a one-block ring
   and could win the worst-take slot. The instrument now sees the raw field (`span = size.max(1)`
   keeps the existing arithmetic bit-identical), a 0 ring judges nothing, and the line says
   `the ring of the last take could not be read, so no take was judged against a deadline` instead of
   printing "past 0.0 ms".
4. **MINOR — the worst-take window could half-consume a record.** It swapped the gap to 0 and then
   loaded the fields, so a newer record stamped in between was destroyed. It now reads the fields
   first and clears the gap with a compare and swap: a newer record survives to the next window.
5. **MINOR — tests.** Added: the wiring test above, the format word's four rates and both channels
   (one bit off is a 2x deadline and nothing else would say so), and the tick with the switch off
   (it returns before reading or resetting a figure). Eight tests then; the harness runs **copies** of
   them against copies of `Slot`, which is exactly why the next round's blocker escaped it — see the
   delta section above.
6. **MINOR — docs and cosmetics.** The example line no longer invents the mixer thread's name (only
   `submits`/`presents` are named in a release run; the test still exercises the named form); the row
   says the switch is read once at startup (`takes effect on restart`) and that any value other than
   `0`/`off`/`false` enables it; and `REPORTED_AT` is seeded where the instrument starts, so the first
   line is not labelled "last 1.0 s" after a minute of loading.

The harness also failed on the new wiring test before the tree did, and that failure was the
**test's**: a synthetic "30 ms ago" needs 30 ms of clock, and at the epoch's start it saturates to 0.
The test now starts the clock, sleeps 50 ms and asserts the span it needs before it stores.


## The RED

`662449e9` is the tests and nothing else. Predicted failure, as committed: `ring_us`, `late`,
`pack_ring`, `unpack_ring`, `ring_words`, `deadline_of`, `note_feed`, `take_begun`, `take_window`,
`deadline_line`, `deadline_on`, `DeadlineWindow`, `WorstTake`, `DEADLINE_TESTS`,
`reset_deadline_for_test`, `set_deadline_on_for_test`, `thread_of_this` and `larp_gpu::SubmissionState`
did not exist, so `larp-hle`'s test module could not compile (E0425/E0433 class) — the crate's tests
fail before any of them runs. Not run from this lane (the gate is the orchestrator's); the harness
below is the evidence that they then pass.

The three tests this lane gained after the verifier (the starved voice through `advance_read`, the
format word's bits, the silent tick) came **with** their fix in `2134de20` rather than before it, and
the record says so: they pin behaviour the verifier's findings created (per-voice judging, the raw
ring size, a tick that consumes nothing), so there was nothing to predict before the fix existed. The
five original tests are the ones that were written against a not-yet-existing instrument.

## What the instrument is

**A take** is the title issuing `ADVANCE_XMA_READ` for a voice — `Xma::advance_read`
(`crates/larp-hle/src/modules/audio.rs:949`), the mixer draining that voice's output ring. It is the
one call in the tree that means "the mixer just consumed audio", and it is already the place the
ring-offset and read-block fixes were found from real runs. Under the switch a take reads the clock
twice (entry, exit), swaps the moment of that voice's take before it **and** the moment of any voice's
(the two figures below), and makes a handful of relaxed atomic stores. No lock, no allocation, no
formatting — and with the switch off, `take_begun` is one relaxed load of a `OnceLock<bool>` and
returns `None`, so no clock is read, no word is packed from the format and nothing is stored.

**The deadline is derived, not chosen**: the ring the take came from, at the voice's own format. The
title's context words give the block count (word 0, bits 22–26), the channel count (word 1, bit 29)
and the rate (word 1, bits 27–28 → 24, 32, 44.1 or 48 kHz), and a block is 256 bytes of 16-bit
samples, 128 samples across the channels. Both words are read under the same ring lock the mixer
writes them under — word 1 carries the writable bit — so the packing happens inside the guard:

```
deadline = size blocks x 128 samples / channels / rate          (ring_us, audio.rs:1520)
```

A 4-block ring at 48 kHz is **5.3 ms stereo**, **10.7 ms mono**; 2 blocks mono at 32 kHz is 8.0 ms; 32
blocks stereo at 44.1 kHz is 46.4 ms. A take that arrives longer than that after **that voice's** take
before it has let the buffer it reads run out: **late**. A voice whose ring could not be read (word 0
is 0, which `step` treats as not decodable yet) gets a deadline of 0 and a 0 deadline judges nothing —
the instrument fails closed rather than reporting a miss it did not measure, and the line says so
(`late`, `audio.rs:1529`).

**The two gaps.** A take yields two intervals, and both are printed because they answer different
questions. The **voice's** own gap, to that voice's previous take, is what is judged against its ring:
one starved voice is what a crackle is, and with a dozen voices taken in a pass the mixer's own gap
would hide it. The **mixer's** gap, to any voice's previous take, is the blocked-worker figure: a
mixer stopped inside a `list.Reset` for 1.2 s moves it even when every voice's own take is in time
against its ring. A window with a 2 s mixer gap and no late take is a mixer that stopped and a ring
that was still full when it came back; a window with late takes and a short mixer gap is voices being
starved selectively. The series test holds the two apart in both directions.

**What the layer was doing at the miss**: at the worst late take of the window, `larp_gpu::submission`
is read — four relaxed loads, and no clock read while nothing is submitted: the phase (between
submissions / preparing one / waiting for the card / copying back), the lists of that submission, the
microseconds it had been in the phase (how long the submission had been open), and the thread holding
the submission lock. Both that thread and the thread that took the audio are named on the line from
the report tick (`larp_gpu::thread_name`, the stall's own `name_of`), and the phase's words are
`larp_gpu::submission_words` — `submitting_line`'s sentence, one home for it, so the audio line and
`LARP_STALL_S`'s line read alike and a run can cross-reference them.

**The line**, once a second, at INFO in **every build** (release included), registered with
`larp_gpu::on_second` beside the frame line's own lines, and formatted there:

```
audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: 2744 mixer takes, 3 late for their voice, the
longest gap between two takes 1204.6 ms; 0.11 ms in the take path; the worst late take is a gap of
30.1 ms against 5.3 ms (the ring it took from: 4 blocks of 128 samples at 48 kHz stereo) on voice 12,
on thread 6120, and the layer then: the submitting thread is preparing a submission (of 32 lists) for
1236.9 ms, on thread 740 "title: submits"
```

A window with nothing late still names the deadline the last take implied (`late would mean past
5.3 ms: the ring of the last take, …`), so a quiet line is not an unarmed instrument; a window whose
last ring could not be read says so instead of naming a deadline of 0 (`the ring of the last take
could not be read, so no take was judged against a deadline`). A window with **no** take keeps
printing, with how long ago the last one was (`no take in the window; the last was 3456.7 ms ago`) —
a mixer that stopped is the reading this line exists for. Before audio starts nothing prints. One INFO
line at start says the switch took
(`audio deadline: every mixer take is timed against the ring it takes from … (LARP_AUDIO_DEADLINE)`),
because an instrument whose arming a release log cannot show is not one — three in this tree had to be
fixed for exactly that. The window's own length is the tick's, seeded where the instrument starts, so
the first line is not labelled "last 1.0 s" after a minute of loading.

**The window's totals** are the line's first half: takes, late takes, the mixer's longest gap (µs,
microsecond clock, monotonic), and the microseconds the take path held. Both gaps and the last take
cross a window's edge rather than restarting at it, so a 1.2 s gap that spans the tick is measured
once, in the window it ends in, and a record a newer take stamps while the tick is reading it is left
for the next window rather than half consumed (the gap is cleared by a compare and swap).

## Where the feed is not

`crates/larp-hle/src/modules/apu.rs` (the Opus decoder) and
`crates/larp-hle/src/modules/dsp.rs` (the convolution DSP) were read for the feed and are not its
home: both complete a command when it is queued and hand their results back on the title's own call,
so a blocked mixer stops calling them exactly as it stops reading, but neither has a cadence of its
own to be late against — they are consequences of the same block, not a second clock. The XMA read is
the one call where the layer can see the mixer's clock directly, so the instrument sits there.

## The two limits to read it with

1. **The ring is a voice's buffer, not the device's.** The late count counts rings that were let run
   out, which is the layer's side of the crackle and not the count of audible dropouts: the title's
   own mix buffers sit between the ring and the speaker, so a late take is a warning that a buffer was
   drained and not proof that a pop was heard. Read the count beside the **worst late take's gap** (a
   30.1 ms gap against a 5.3 ms ring is one thing; a 5.4 ms gap against it is another) and beside the
   **longest gap between two takes**, which is the mixer that stopped outright.
2. **If the title never issues `ADVANCE_XMA_READ`** the line says `no take in the window` for ever and
   the audio feed is somewhere else. That is a result, and the start line distinguishes it from an
   instrument that never armed.

## Evidence from this lane

- **A stub harness** (the cardcalls lane's pattern): the instrument, `advance_read`, `enable` and
  `disable` and the tests lifted **verbatim** from `audio.rs` into
  `~/.hermes/cache/scratch/audio-deadline-check.rs`, with stubs for `larp_gpu` (`SubmissionState`,
  `submission`, `submission_words`, `thread_name`, `on_second`), `windows_sys::…::GetCurrentThreadId`,
  `tracing::info!`/`debug!`, `xma`'s constants, and its own `Slot`/`Xma`/`Taken`/`Context`/
  `ContextWords`/`Voice`/`Trace`. `rustc --edition 2024 --test` → **0 errors**; the test binary →
  **9 passed, 0 failed**: the derivation, the packed ring, the series of takes, the starved voice
  through the real `advance_read`, a voice re-enabled having no gap to answer for, the format word's
  bits, the line's four shapes, the switch off until asked, and the tick touching nothing with it off.
- **What the harness cannot prove, and once seemed to**: it holds the tree's *code*, but its own
  stubs — including its own `Slot`. A shipped test whose struct literal is wrong is invisible to it,
  and that is how the `8d92e35c` blocker got past the round-2 claim of "8 passed". The harness is a
  type check of the logic and a runner of the pure tests; the shipped test target is the
  orchestrator's `cargo check --tests` and the Wine gate, and nothing here is a substitute.
- **It found a real defect** (`2a3df6a1`): `LAST_RING` was stored in `take_done` while the counting
  lives in `note_feed`, so a window read the last take's ring only when the whole take path ran — the
  series test saw `last_ring` 0 against a 4-block stereo ring. The store moved to `note_feed`, the one
  place a take is counted, and the test covers it.
- **It found a defect in a test** (this commit): `a_starved_voice_is_late_while_the_mixer_moves_on`
  first failed with `late 0` because it stored "30 ms ago" before the clock's epoch had run 30 ms —
  `now.saturating_sub(30_000)` was 0, which reads as a take at the epoch. The test now starts the
  clock, sleeps 50 ms and asserts the span it needs. The tree's own first take is `NEVER`, so no take
  is judged until its voice's second, and the bug never existed off the test.
- **What the harness does not prove**: nothing about the crate. `host.rs` and `lib.rs` are edited but
  not compiled here; the harness's `submission_words` is a copy that mirrors `submitting_line`'s
  format string (the real one is pinned by its own tests in `host.rs`), so the exact sentence in the
  line test is verified against the mirror, not against the shipped function.
- `python3 -I scripts/check_no_game_data.py` → exit 0, no output.
- `python3 -I tests/test_docs_repo_paths.py` → 3 tests, OK. `python3 -I tests/test_docs_links.py` →
  7 tests, OK.

## Gates

- `cargo check`, `cargo check --tests`, `cargo check --features diagnostics`, the Wine test gate for
  `larp-hle` and `larp-gpu`: **not run — orchestrator's**. No cargo, make, test binary, Wine or game
  was launched from this lane (a game run may be live; the owner's rule).
- Cheap host checks: the three above; plus `rustfmt --edition 2024` parsing to stdout on
  `crates/larp-hle/src/modules/audio.rs`, `crates/larp-gpu/src/host.rs` and
  `crates/larp-gpu/src/lib.rs` → each parses, exit 0 (a syntax check only, not a type check).

## What could not be verified without building or running

- That the tree compiles — and after `8d92e35c`, the specific reason the record will not claim it: the
  shipped `#[cfg(test)]` target failed once on a struct literal (`Slot`'s missing `last_take_us`), and
  only the orchestrator's `cargo check --tests` can say it does not now. The change: `advance_read`
  gains the timing and packs the ring inside the guard (one volatile read of word 1, split by
  `channels_of`/`rate_of`, which `ContextWords` shares), `Slot` gains `last_take_us` with a
  hand-written `Default` and its two pre-existing literals are updated, `Xma::enable` resets the gap,
  `WorstTake`/`DeadlineWindow` gain the voice index and the mixer gap, and `larp-gpu` gained three
  public items and a `stall::name_of` re-export.
- That the title's mixer issues `ADVANCE_XMA_READ` in the car-entry scene. The tree's own comments
  and the read-block/ring-offset fixes found in real runs say it does; only a run says how often.
- That a late take lands **inside** a `list.Reset`. The state is noted at the late take, so a run with
  `LARP_STALL_S=1` should show the two lines in the same second; that they line up is a timing
  question for a run, not for a test.
- The cost with the switch on. Two clock reads a take plus ~7 relaxed stores and one more swap (the
  per-voice moment); not measured, and a run with it on should not be compared against a baseline as
  if it were free. Off, the path is one extra relaxed load and no volatile read of the format.
- The `larp-gpu` half of the change: `submission()` and `submission_words` compile-checked only by
  reading `host.rs` (the harness stubs them).

## What a run will read

One drive with `LARP_AUDIO_DEADLINE=1`, in a scene with a known stall (the car entry is the reliable
one), and these three readings:

- the **longest gap between two takes** in the seconds around the stall against the ring's 5.3/10.7 ms
  — the mixer that stopped;
- the **worst late take** clause: **which voice** was late, by how much against its ring, and does the
  submission state say `preparing a submission … for 1,200+ ms` on the submitting thread
  (`title: submits`) at that moment?
- the **late count** as a rate beside them, and whether it moves at the stall at all.

A crackle with no late take and a mixer gap of a few ms means the deadline is wrong (the title's own
mix buffers sit deeper than the ring) or the crackle is elsewhere. A stall with a 1.2 s mixer gap, no
late take and no submission in flight means the ring was still full when the mixer came back and the
loss is downstream of us; a stall with late takes and a submission in flight on another thread means
the block reached the rings. Both are results and both belong in the next record.

## Next

1. One run with the switch on at the car entry; the three readings above.
2. If the per-voice ring proves too shallow or too deep to read (limit 1), compare it in the same run
   against the mixer's own cadence: the per-voice gaps of a healthy window say what the title's
   cadence is, and the ring can then be set from both rather than from the words alone.
3. The allocator supply-vs-demand job from `2026-12-12-entry-reset-and-allocators.md` is unchanged and
   still the main priority: this lane measures the crackle's mechanism, it does not remove it.
