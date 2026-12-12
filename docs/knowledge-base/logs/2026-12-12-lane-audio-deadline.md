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
| `6c7aab98`, `e159da09`, and this commit | `docs(knowledge-base)`: this record, and where the feed is not (`apu`, `dsp`) |

## The RED

`662449e9` is the tests and nothing else. Predicted failure, as committed: `ring_us`, `late`,
`pack_ring`, `unpack_ring`, `ring_words`, `deadline_of`, `note_feed`, `take_begun`, `take_window`,
`deadline_line`, `deadline_on`, `DeadlineWindow`, `WorstTake`, `DEADLINE_TESTS`,
`reset_deadline_for_test`, `set_deadline_on_for_test`, `thread_of_this` and `larp_gpu::SubmissionState`
did not exist, so `larp-hle`'s test module could not compile (E0425/E0433 class) — the crate's tests
fail before any of them runs. Not run from this lane (the gate is the orchestrator's); the harness
below is the evidence that they then pass.

## What the instrument is

**A take** is the title issuing `ADVANCE_XMA_READ` for a voice — `Xma::advance_read`
(`crates/larp-hle/src/modules/audio.rs:933`), the mixer draining that voice's output ring. It is the
one call in the tree that means "the mixer just consumed audio", and it is already the place the
ring-offset and read-block fixes were found from real runs. Under the switch a take reads the clock
twice (entry, exit), swaps the moment of the take before it, and makes a handful of relaxed atomic
stores. No lock, no allocation, no formatting — and with the switch off, `take_begun` is one relaxed
load of a `OnceLock<bool>` and returns `None`, so no clock is read and nothing is stored.

**The deadline is derived, not chosen**: the ring the take came from, at the voice's own format. The
title's context words give the block count (word 0, bits 22–26), the channel count (word 1, bit 29)
and the rate (word 1, bits 27–28 → 24, 32, 44.1 or 48 kHz), and a block is 256 bytes of 16-bit
samples, 128 samples across the channels:

```
deadline = size blocks x 128 samples / channels / rate          (ring_us, audio.rs:1489)
```

A 4-block ring at 48 kHz is **5.3 ms stereo**, **10.7 ms mono**; 2 blocks mono at 32 kHz is 8.0 ms; 32
blocks stereo at 44.1 kHz is 46.4 ms. A take that arrives longer than that after the take before it
has let the buffer it reads run out: **late**. A voice whose format could not be read gets a deadline
of 0 and a 0 deadline judges nothing — the instrument fails closed rather than reporting a miss it did
not measure (`late`, `audio.rs:1498`).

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
audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: 2744 mixer takes, 3 late, the longest gap 1204.6 ms;
0.11 ms in the take path; the worst miss is a gap of 1204.6 ms against 5.3 ms (the ring it took from:
4 blocks of 128 samples at 48 kHz stereo), on thread 6120 "title: mixer", and the layer then: the
submitting thread is preparing a submission (of 32 lists) for 1236.9 ms, on thread 740 "title: submits"
```

A window with nothing late still names the deadline the last take implied (`late would mean past
5.3 ms: the ring of the last take, …`), so a quiet line is not an unarmed instrument. A window with
**no** take keeps printing, with how long ago the last one was (`no mixer take in the window; the last
was 3456.7 ms ago`) — a mixer that stopped is the reading this line exists for. Before audio starts
nothing prints. One INFO line at start says the switch took
(`audio deadline: every mixer take is timed against the ring it takes from … (LARP_AUDIO_DEADLINE)`),
because an instrument whose arming a release log cannot show is not one — three in this tree had to be
fixed for exactly that.

**The window's totals** are the line's first half: takes, late takes, longest gap (µs, microsecond
clock, monotonic), and the microseconds the take path held. The gap and the last take cross a
window's edge rather than restarting at it, so a 1.2 s gap that spans the tick is measured once, in
the window it ends in.

## Where the feed is not

`crates/larp-hle/src/modules/apu.rs` (the Opus decoder) and
`crates/larp-hle/src/modules/dsp.rs` (the convolution DSP) were read for the feed and are not its
home: both complete a command when it is queued and hand their results back on the title's own call,
so a blocked mixer stops calling them exactly as it stops reading, but neither has a cadence of its
own to be late against — they are consequences of the same block, not a second clock. The XMA read is
the one call where the layer can see the mixer's clock directly, so the instrument sits there.

## The two limits to read it with

1. **A one-frame slip can count as late.** At this title's rings the mixer's own frame is about one
   ring long (a 4-block stereo ring at 48 kHz is 5.3 ms; the mixer's frame is 256 samples a channel,
   also 5.3 ms — `crates/larp-hle/src/modules/gameinput/haptics.rs:60-63`). So the late *count* will
   not be zero in a healthy run, and it is not the figure that answers the crackle: the **longest
   gap** and the **worst miss with its context** are. The count is there as a rate beside them.
2. **If the title never issues `ADVANCE_XMA_READ`** the line says `no mixer take in the window` for
   ever and the audio feed is somewhere else. That is a result, and the start line distinguishes it
   from an instrument that never armed.

## Evidence from this lane

- **A stub harness** (the cardcalls lane's pattern): the instrument block and the five tests lifted
  **verbatim** from `audio.rs` into `~/.hermes/cache/scratch/audio-deadline-check.rs`, with stubs for
  `larp_gpu` (`SubmissionState`, `submission`, `submission_words`, `thread_name`, `on_second`),
  `windows_sys::…::GetCurrentThreadId`, `tracing::info!`, `SAMPLES_PER_BLOCK` and a `Context` that
  reads live words. `rustc --edition 2024 --test` → **0 errors**; the test binary →
  **5 passed, 0 failed** (`the_deadline_is_the_ring_s_own_duration_at_the_title_s_format`,
  `a_ring_packs_its_blocks_channels_and_rate_for_the_line`,
  `a_series_of_takes_counts_the_late_ones_and_the_longest_gap`,
  `the_line_says_the_gaps_the_deadline_and_what_the_layer_was_doing`,
  `the_deadline_is_off_until_asked`).
- **It found a real defect** (`2a3df6a1`): `LAST_RING` was stored in `take_done` while the counting
  lives in `note_feed`, so a window read the last take's ring only when the whole take path ran — the
  series test saw `last_ring` 0 against a 4-block stereo ring. The store moved to `note_feed`, the one
  place a take is counted, and the test covers it. That is the harness earning its keep: the
  compiler would not have said so.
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
- Cheap host checks: the three above; plus `rustfmt --edition 2024 --emit stdout` on
  `crates/larp-hle/src/modules/audio.rs`, `crates/larp-gpu/src/host.rs` and
  `crates/larp-gpu/src/lib.rs` → each parses, exit 0 (a syntax check only, not a type check).

## What could not be verified without building or running

- That the tree compiles: `advance_read` gained a call, `Context` gained two methods that now share
  `channels_of`/`rate_of` with `ContextWords` (whose `rate` table moved to the free function), and
  `larp-gpu` gained three public items and a `stall::name_of` re-export.
- That the title's mixer issues `ADVANCE_XMA_READ` in the car-entry scene. The tree's own comments
  and the read-block/ring-offset fixes found in real runs say it does; only a run says how often.
- That a late take lands **inside** a `list.Reset`. The state is noted at the late take, so a run with
  `LARP_STALL_S=1` should show the two lines in the same second; that they line up is a timing
  question for a run, not for a test.
- The cost with the switch on. Two clock reads a take plus ~6 relaxed stores; not measured, and a run
  with it on should not be compared against a baseline as if it were free. Off, the path is one extra
  relaxed load.
- The `larp-gpu` half of the change: `submission()` and `submission_words` compile-checked only by
  reading `host.rs` (the harness stubs them).

## What a run will read

One drive with `LARP_AUDIO_DEADLINE=1`, in a scene with a known stall (the car entry is the reliable
one), and these three readings:

- the **longest gap** in the seconds around the stall against the ring's 5.3/10.7 ms;
- the **worst miss** clause: does the submission state say `preparing a submission … for 1,200+ ms`
  on the submitting thread (`title: submits`) when the mixer went quiet?
- the **late count** as a rate beside them, and whether it moves at the stall at all.

A crackle with no late take and a gap of a few ms means the deadline is wrong (the mixer's buffers sit
deeper than its ring) or the crackle is elsewhere; a stall with a 1.2 s gap, no submission in flight
and the submitting thread between submissions means the block is on another thread than the one the
layer's own line names. Both are results and both belong in the next record.

## Next

1. One run with the switch on at the car entry; the three readings above.
2. If the ring-based deadline proves too tight to read (limit 1), derive the next one from the mixer's
   own cadence measured in the same run (its frame is 5.3 ms; the ring holds about one) rather than
   from the ring alone — the line already prints what would be needed to check that.
3. The allocator supply-vs-demand job from `2026-12-12-entry-reset-and-allocators.md` is unchanged and
   still the main priority: this lane measures the crackle's mechanism, it does not remove it.
