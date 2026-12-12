# Lane audio-late — a late take means a ring that ran out while the voice was playing

Branch `lane/audio-late`, worktree `worktrees/audio-late`, from master `b8e558b6`.
The lane before this one built the instrument: `docs/knowledge-base/logs/2026-12-12-lane-audio-deadline.md`.
Nothing here changes what a run does: with `LARP_AUDIO_DEADLINE` unset the take path is what it was
plus the one relaxed load it already made. `docs/knowledge-base/TODO.md`, the work register and the
tracker are untouched; nothing merged, pushed, rebased or rewritten; no game data, no keys, nothing
online. A run was live on the box throughout, so no cargo, make, test binary, Wine or launcher was
started — the stub harness under `~/.hermes/cache/scratch` (`rustc --test`) is the only thing that
ran, and it builds nothing for the tree.

## The reading this lane answers

From the live run, `run-dirs/leotux-645cc19/home/fourlanes-2.play.log` (2,422 windows with a line):

- **1,010,283 mixer takes and 122,387 of them late — 12.1 % of every take in the run**, a mean of 50.5
  late a window, over 30 % of the takes in 560 windows, and a worst window of 60 of 114;
- the worst late take's gap over the run: **92.3 ms at its minimum, 155.3 ms at the median, 231.1 ms
  at p90, 760.0 ms at p99, 45,039.7 ms at the maximum** — against a ring of **92.0 ms** (every one of
  the 1,602 worst-take records says `23 blocks of 128 samples at 32 kHz mono`);
- the worst late take lands on a different voice nearly every window (those 1,604 records spread over
  hundreds of indices up to 318) while the **mixer's own longest gap** in the same windows is
  20–30 ms.

A voice taken every 130 ms while a 92 ms ring plays would be audibly broken *all the time*; the owner
reports crackle only in the stutters. So those takes are voices the mixer was not taking from —
paused, muted, abandoned, or waiting to be reused — and a voice the mixer is not taking from is not
playing, so its ring is not draining and it has no deadline to miss. The count was unreadable for the
crackle question, and the worst-take record picked the longest *idle* gap (45 s) rather than the
worst starvation.

## What `late` means now, and why this signal

**The judged quantity is unchanged**: a take's gap to that voice's previous take, against the duration
of the ring it took from. What is new is the gate: the gap is only a deadline for a voice that was
**in play** across it.

The ring's own words cannot answer that, and this is the finding worth keeping — the brief pointed at
the ring's positions, and they are not there to be used:

- the **read position** (word 9) moves only when the mixer takes, and there are no takes of this voice
  between two of its takes by definition;
- the **write position** (word 0, bits 27–31) advances by exactly what the previous take freed: the
  writer publishes on the credit each take leaves (`advance_read` sets word 1 bit 31, `publish` clears
  it at full), so an idle take and a playing one leave the same words. "The slot was fed" is therefore
  not a discriminator either — every live voice is topped up after every take, whether or not it is
  played again.
- what remains of the ring at the take is a full ring in both cases.

What does answer it is **the mixer's own clock**, which the instrument already keeps for its second
figure. Every voice in play is fed from the mixer's takes, so a stop of the mixer leaves all of them
together; a voice the mixer kept serving others past for longer than its ring was not in the mix.
`in_play` is exactly that: the wait the mixer's own absence cannot account for — `voice gap − mixer
gap` at the take — must be within the ring.

```
late(take) = gap > ring_us  AND  gap - mixer_gap <= ring_us  AND  the slot was active at the take
```

Read it as what it is: a take is late when **the mixer's own absence is what carried it past its
ring**. A window with a 1.2 s mixer stop and a 92 ms ring is late; a voice that waited 45 s while the
mixer took from other voices every 25 ms is not. A take on a slot that is not active at all
(`SLOT_INACTIVE`, so nothing is playing there) is not judged either.

The takes the gate declines are **counted apart**, `N of them to voices out of play`, so a window
says what it did not judge instead of hiding it. The interval still resets on such a take (the voice's
last-take word is swapped on every take), so the take after a silence is measured from the silence's
end — the brief's first option, and the one that needs no second flag.

The **mixer's own longest gap** is untouched and still printed apart: it is the blocked-worker figure,
and it is where a stop's magnitude lives now that a stop shows as one late take (the first ring the
mixer comes back to) rather than as every voice's resume.

The take path keeps its budget: one relaxed load of the slot's state, inside the switch's own closure
(so with the switch off it is still one relaxed load and no clock), no lock, no allocation, no
formatting. The switch is still read once through `OnceLock`, so it is release-visible as before.

## The commits

| commit | what |
|---|---|
| `a5021dd3` | `test(hle/audio)`: the three tests, alone, with the predicted failure |
| `19a5b562` | `fix(hle/audio)`: `in_play`, the idle count, the line's new figure, the start line, the block comment |
| `cbc4bbb2` | `docs(environment-variables)`: the row says what makes a take late, and names the new figure |
| `a398d2a7` | `docs(knowledge-base)`: this record |
| this commit | `style(hle/audio)`: the blank line under `advance_read` that this lane's own splicing dropped, restored, and its row here |

## The RED

`a5021dd3` is tests and nothing else: the three new tests, the series test and the line's tests carried
over to the new figure, `a_voice_re_enabled_has_no_gap_to_answer_for` unchanged in behaviour. Predicted
failure, as committed: `in_play` and the window's `idle` did not exist and `note_feed` still took five
arguments, so `larp-hle`'s `#[cfg(test)]` target could not compile before a test ran.

Measured, and on the harness rather than on the crate (a run was live): the stub harness built with
**HEAD's implementation and these tests** — `rustc --edition 2024 --test` →
**22 errors**: `E0425 cannot find function in_play` ×7, `E0061 this function takes 5 arguments but 6
were supplied` ×4, `E0560 struct DeadlineWindow has no field named idle` ×5, `E0609 no field idle on
type DeadlineWindow` ×6. The harness is a type check of the logic and a runner of the pure tests; the
shipped test target is still the orchestrator's `cargo check --tests` (the previous lane's blocker was
a struct literal only the shipped target could see).

## The tests, and what each one pins

- `a_voice_taken_after_a_long_silence_is_not_late` — through the real `advance_read`: 50 ms of silence
  on a 5.3 ms ring while the mixer took from another voice 1 ms ago. `late = 0`, `idle >= 1`, no
  worst-take record, and the take after the silence is measured from it (in time, so the window says
  two takes and one of them out of play). This is the 45,039.7 ms case in miniature.
- `a_voice_the_mixer_left_past_its_ring_is_late` — the positive case, still per voice: the mixer away
  35 ms, voice 0 (4 blocks, 48 kHz stereo, 5.3 ms) taken 30 ms into it, voice 1 (2 blocks, 32 kHz mono,
  8.0 ms) taken just after voice 0. One late take, voice 0's index and ring, `idle = 0`, and the
  mixer's figure at 35 ms. A judging that mixed the voices up fails on index or ring.
- `a_take_is_judged_only_for_the_wait_the_mixer_did_not_spend_away` — the gate's boundaries, including
  `in_play(45_039_700, Some(500), 92_000) == false`, the figure the run printed.
- `a_voice_re_enabled_has_no_gap_to_answer_for` — unchanged; now also asserts the re-enabled voice is
  not counted out of play, because it had no gap to answer for at all.
- The series and line tests — the two gaps still counted apart, `idle = 0` where nothing was idle, and
  the line's five shapes with `N of them to voices out of play` in each.

## Evidence from this lane

- The stub harness (`~/.hermes/cache/scratch/audio-late-check.rs`, built by `ad-late-build.py` out of
  `audio.rs`: `advance_read`, the whole deadline section and the deadline tests, verbatim, against the
  harness's stubs): `rustc --edition 2024 --test` → 0 errors; the binary → **11 passed, 0 failed**.
  The harness caught nothing this round — the line shapes and the six-argument calls were right on the
  first run — which is worth saying plainly rather than as a habit.
- `python3 -I scripts/check_no_game_data.py` → exit 0. `python3 -I tests/test_docs_repo_paths.py` → 3
  tests OK. `python3 -I tests/test_docs_links.py` → 7 tests OK.
- No line added by this lane is over the 100 columns `rustfmt.toml` sets; the file is not
  `rustfmt --check`-clean at HEAD either (43 pre-existing hunks under this toolchain), so that is not a
  gate and is not claimed as one.

## What this cannot see, and the two readings that follow from it

1. **Only the first take after a mixer-wide stop is counted late.** The mixer takes from its voices in
   a burst, so the second and later takes of a post-stop burst see a mixer gap of microseconds and are
   counted out of play, though their wait was the same stop. The stop's size is not lost — it is the
   `longest gap between two takes` figure, printed apart — but the **late count is not the count of
   voices a stop starved**. If a run needs that, the fix is to carry the stop's length to the whole
   burst (the stop's end time and length as two more words), not to loosen the gate.
2. **A voice skipped while the mixer runs is out of play by construction, not by measurement.** If the
   title ever stops taking from one voice for longer than its ring *while playing it*, this instrument
   will call it out of play. That is deliberate: nothing was draining the ring, so nothing ran out, and
   the alternative was the third-of-takes-late count this lane removed. What would tell the two apart is
   the ring's fill, and the ring is refilled to full after every take, so a voice with a starving
   *decoder* — a third failure, not this one — is invisible here. That is the next instrument, if a run
   wants it: `blocks > fill` at the take, from the read and write words.

## What could not be verified without building or running

- That the crate compiles. `cargo check`, `cargo check --tests` and the Wine gate are the
  orchestrator's. The change adds `in_play`, `IDLE_TAKES`, one field on `DeadlineWindow`, one argument
  on `note_feed`/`take_done`, one atomic load in `advance_read`'s switch closure, and the line's clause.
- What the new numbers are in a real run: whether `late` is now 0–2 a window in ordinary play and moves
  only at the stutters, and what `N of them to voices out of play` is — on this lane's reasoning it
  takes most of the old count (a mean of 50.5 late a window, 12.1 % of all takes). Only a run says.
- Whether the title ever takes from a voice that is `SLOT_INACTIVE`. If it does, those takes are now
  counted out of play rather than judged; no reading so far shows the count, because the figure is new.

## What a run reads next

One drive with `LARP_AUDIO_DEADLINE=1` at the car entry, and the same three readings as the lane
before, with the count now meaning something:

- **`N late for their voice`** — expected near zero in ordinary play, and at least one at each stutter,
  with its gap in the worst-take clause;
- **`N of them to voices out of play`** — the takes the gate declined; if this is in the hundreds a
  window, the title abandons a lot of voices (or `SLOT_INACTIVE` takes are common), and that is a fact
  about the title worth having;
- **`the longest gap between two takes`** — the blocked-worker figure, unchanged, and the one that
  prices a stop now that the count is one per stop.

A stutter with `late` moving and a mixer gap of 1.2 s is the crackle's mechanism arrived at; a stutter
with the mixer gap moving and `late` at 0 is a ring that was still full when the mixer came back, and
the loss is downstream of this layer.
