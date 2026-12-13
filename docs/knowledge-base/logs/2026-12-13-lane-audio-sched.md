# Lane audio-sched — the mixer's thread is the title's, and the layer's hands are off it

Branch `lane/audio-sched`, worktree `worktrees/audio-sched`, from master `d89d1aaa`. Brief (the parent
dispatch, no queue file): in the live run `run-dirs/leotux-645cc19/home/ninelanes-2.play.log` a voice's
92 ms ring runs dry about once a second — worst late take a gap of **104.3 ms against 92.0 ms**, the take
path **0.10 ms** — the player hears crackle, and the late take is always **thread 484**. Find out whether
484 is the title's thread or ours, and if it is the title's, price the contention levers the layer owns;
instrument the scheduling delay only if that is cheap.

Nothing was built, launched or executed from this lane: a game run was live throughout. No `cargo`, no
`make`, no test binary, no Wine, no launcher, nothing under `run-dirs/`. Sources were parsed with
`rustfmt --check --edition 2024` (a parser, not a compiler). Read-only probes of the live process
(`/proc/<pid>/task/*/{stat,schedstat,wchan}`) and of the live log were used for every figure below, and
each is re-derivable from the recipe it names. No game data is in any commit or in this record.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged, pushed or
rewritten.

## 0. Who thread 484 is: the title's own thread, and the registry could not say so

The instrument prints `on thread 484` with no name because the layer never named that thread — and the
log's one thread dump (the stall note's, `larp: stacks of 111 threads`, 01:39:05) settles what it is:

```
  thread 484 "" start larp-image-b99f876b74d4a77f.dll+0x2215ea0 priority 15 (base 15)
  thread 588 "title: presents" start larp-image-b99f876b74d4a77f.dll+0x2215ea0 priority 15 (base 15)
  thread 412 "dstorage store"    start larp.exe+0xab6d00 priority 8 (base 0)
  thread 680 "larp-relay"        start larp.exe+0xab6d00 priority 8 (base 0)
```

| evidence | reading |
|---|---|
| start address `larp-image-b99f876b74d4a77f.dll+0x2215ea0` | the **title's** image. Every thread the layer creates starts at `larp.exe+0xab6d00` (Rust's thread start): `dstorage 0-9`, `larp-pipelines-0-7`, `larp-relay`, `larp-land`, `larp-textures`, `larp-reaper`, `larp-caption`, the card clocks, `larp XMA decoder`. 484 and the other unnamed pool threads (`432`–`480`, `492`, `576`–`584`, `720`–`748`) do not. |
| Windows priority **15**, base 15 | the highest band there is (`THREAD_PRIORITY_TIME_CRITICAL`); the title raised it itself — the layer sets no thread to 15. Its pool peers sit at 10 (above normal) and it is one of three threads in the process at 15 (`424 title-main`, `588 title: presents`). |
| it is the thread that makes the takes | `ADVANCE_XMA_READ` reaches `Xma::advance_read` only through `AcpHalSubmit` — the **title's** call into the layer (`xma_command` ← `submit`). No thread of ours calls it outside tests. Of the 1,374 worst-late windows the log held when this was read, 1,372 name it as the taker (the other two name thread 804, the same pool). |

So the mixer is a title thread doing a title thread's work, and the layer's take path inside it is
`0.10 ms a second` in total. **No priority switch of ours can raise it, and the layer holds nothing of
it** — at the worst late take the line's own clause says so: `the submitting thread is between
submissions (of 0 lists) for 0.0 ms` in 1,094 of the log's 1,380 worst-late windows, and the rest name a
prepare whose **longest was 10.0 ms** (median 0.0) — a tenth of the gap it is standing in.

**The registry could not say this**, and that is the one thing this lane fixes in the instrument: a
release log has no witness of whose thread takes. §3 makes the first take name it.

Reproduce the identification in any future run:

```
grep -a '^  thread 484 ' <play.log>          # name, start address, priority
grep -ac 'on thread 484' <play.log>          # how many windows name it as the taker
```

## 1. The measurement, read whole

From the live log, ANSI-stripped, `LARP_AUDIO_DEADLINE=1` (1,766 windows with takes, 01:38:59–02:05:03;
`scripts/larp_run.py parse` does the same strip). The run is live and the log grows, so the window counts
here are as read at 02:05 and move by a few a minute; every ratio below is stated against its own
denominator for that reason:

| figure | value |
|---|---|
| mixer takes a second | median **580** |
| windows with at least one judged late take | **76 %** (420 of 1,766 had none) |
| late for their voice, a second | median **2**, mean 3.6, p90 9, p99 13, max 23 |
| takes to voices **out of play**, a second (not judged) | median 67, p90 155 |
| the mixer's own longest gap between two takes, a second | median **29.8 ms**, p90 50.2, p99 **106.6**, max 45,426 ms (a load stall) |
| windows whose longest mixer gap exceeded the 92 ms ring | 40 of 1,766 |
| the take path | median 0.09 ms a second, p90 0.14, max 0.84 |
| the worst late take, when there is one | 1,095 windows, 374 distinct values, all just past the ring: 92–136 ms |
| the ring | 92.0 ms in **every** window: 23 blocks of 128 samples at 32 kHz mono |

And the scene, from the same seconds: `22.4 fps, 44.6 ms/frame (10.2 ms preparing …), 12635 draws/frame
… the card about 90 % busy`.

Read together: **the mixer's cadence, not the decoder's, is what crosses the ring.** Its own p99 gap is
106.6 ms — past the 92 ms the ring holds — and the late takes are exactly the excursions past it. The
layer's share of a late take is 0.1 ms of a 104 ms gap.

## 2. Why the 104 ms gap: contention, measured on this box

The box and the process, sampled read-only over 10 s windows while the run was live (16 CPUs):

| figure | value |
|---|---|
| load average | **18.45** on 16 CPUs |
| threads in the process / at Linux nice 0 | 131 / **89** (29 of ours) |
| CPU the process took | **11.1 of 16 cores** (112,829 ms of CPU in 10 s) |
| of that, the title's own threads | 1,009 % of one core (883 % in a second sample) |
| of that, our named threads | **104 %** (61 % in the second sample): `title: submits` 20.5 (our code on the title's thread), 10 dstorage workers 14.9 together, `larp-land` 11.4, `larp XMA decoder` 7.5, `larp-relay` 5.0 |
| runqueue wait across the process | **32.2 s of waiting per 10 s** — about 3.2 threads runnable-and-waiting at every moment |
| runqueue wait, the 89 nice-0 threads | median **188 ms per 10 s**, p90 933 ms, max 1,545 ms |

A nice-0 thread on this box waits of the order of 20 ms a second for a CPU and, in the busy tail, a
hundred-plus. **A 104 ms scheduling delay is inside what this population produces** — the one thread at
nice 19 in that sample took 79 ms of CPU in a 10 s window and waited 1,405 ms for it, which is what a
lower weight costs when 89 threads compete for 16 cores.

### The priority mapping, which is the load-bearing fact

Every thread's Windows priority and its Linux nice, from the log's dump and the live process:

| Windows priority | what sets it | Linux nice | policy |
|---|---|---|---|
| 15 (`TIME_CRITICAL`) | the title's mixer, `presents`, `title-main` | **0** | SCHED_OTHER |
| 8 (`NORMAL`) | main, our dstorage workers, relay, land, textures, the XMA decoder, `title: submits` | **0** | SCHED_OTHER |
| 7 (`BELOW_NORMAL`) | our pipeline workers, `larp-reaper` | 3 | SCHED_OTHER |
| 6 | the title's Bink audio threads | 6 | SCHED_OTHER |
| 1 (`IDLE`) | the title's idle threads | 19 | SCHED_OTHER |

So under Wine **nothing at or above normal gets a Linux scheduling advantage at all**: the title asked
for time-critical and got the same CFS weight as the ten dstorage workers, the relay, the land thread and
every other normal thread. Two consequences, both load-bearing:

- **No switch of ours can help the mixer by raising anything** — including `LARP_XMA_PRIORITY`'s default
  `1` ("above normal"): at 1 and at 2 the thread is at nice 0, exactly where it already is. The comment in
  `wake_decoder()` that credits that level with curing #1970 describes a Windows priority band this host
  does not honour.
- **The switch that does change anything is a lowering.** `LARP_DSTORAGE_PRIORITY=below` moves ten workers
  from nice 0 to nice 3 (the weight our pipeline workers already have); nothing exists to lower `larp-land`
  (11.4 %), `larp-relay` (5.0 %), `larp-textures` or the card clocks at all — those would need a new switch,
  i.e. a build.

### What each lever is worth, before a run

| lever | what it moves on Linux | our share it takes out of the mixer's way | honest expectation |
|---|---|---|---|
| `LARP_DSTORAGE_PRIORITY=below` | 10 workers nice 0 → 3 | ~15 % of one core of 1,113 % | late/s should not move measurably: our whole named share is 6 % of the process's CPU and the mixer competes mostly with the title's own 88 %. |
| `LARP_DSTORAGE_WORKERS=4` | 6 fewer workers | ~9 % of one core | same order; costs read latency in the streaming path. |
| `LARP_XMA_PRIORITY=-2` … `2` | −2 → nice 6, 0/1/2 → nice 0 | ±7.5 % of one core | cannot help if the ring reads full at the late takes (§3's figure), and 1 → 2 changes nothing at all on Linux. |
| lower `larp-land` / `larp-relay` | no switch exists | 16 % of one core between them | a build, not a switch; only worth it if the A/B below shows our share matters at all. |

Whether our ~0.6–1.0 core is *plausibly* the slot: it is 6–9 % of what the process uses and the box is
oversubscribed by ~2.4 threads on average, so removing our share moves the mixer's expected wait by a few
milliseconds out of a hundred — **the 104 ms excursion is the title's own 11 cores and the box's load, not
our one core.** That is a prediction the A/B in §6 tests directly, and it is stated as one.

## 3. What was changed: two witnesses inside the take the line already times

The line could say a ring ran dry and what the layer's submit thread was doing. It could not say **which
side was late**, and it could not say **whose thread took**. Both are now fixed inside the take the
instrument already times (`LARP_AUDIO_DEADLINE`, release-visible, no new switch).

**The blocks the take found waiting.** `advance_read` already reads the ring's size (word 0) and the read
position (word 9) under the ring lock; it now reads word 0 and word 1 **once, at the top, before any of
the take's own writes**, and `held_blocks` takes the decoder's published write position (word 0 bits
27–31) less the read position the take came from. A late take that found the ring full was the mixer's own
absence; one that found it empty was the decoder's. The window keeps the least over its late takes in one
word (`held_words`: the count in the high half, so `fetch_min` is a minimum over the figure and a reader
can never pair one take's count with another's ring), and the line prints:

```
; the fewest blocks any late take found waiting in its ring: 23 of 23
```

Two cases the modulo alone gets wrong, both handled in `held_blocks` and both tested:

- a ring `publish` filled to its end has its write position back on its read position, which is what an
  **empty** ring reads. `publish` clears the writable bit (word 1 bit 31) exactly there and the take sets
  it again, so the bit the take found says which of the two it is — a full ring reads `size`, not 0;
- a ring nothing was ever published into also has a clear bit, so a take that took **no** blocks is the
  decoder's silence, not a full ring.

**Whose thread takes.** The first instrumented take names its own thread `title: mixes`
(`larp_gpu::name_this_thread`, the naming rule in `stall` — a name the title gave stays — reached from
`larp-hle` for the first time). One call per process, on the thread that takes, so the line and the
stall's thread dump both say whose thread the mixer is:

```
… on thread 484 "title: mixes", and the layer then: …
  thread 484 "title: mixes" start larp-image-…dll+0x2215ea0 priority 15 (base 15)
```

**Cost.** The take path already loaded word 0 and word 1; the same two volatile loads are now taken at the
top of the critical section (word 1 was read for the format anyway), plus one relaxed `fetch_min` on a
*late* take (2–9 a second) and one `name_this_thread` per process. No lock, no allocation, no formatting,
and nothing at all with the switch off. The clock reads are unchanged, so the `ms in the take path` figure
stays comparable with every earlier run.

**What was deliberately not added.** The mixer thread's own CPU over the gap (`GetThreadTimes` on each
late take) was considered and rejected: it is a kernel call on the title's mixer thread, and at 580 takes a
second a counter that has to be read on *every* take to be a gap figure would multiply the 0.10 ms take
path the line prints — the instrument would be measuring itself. The block count answers the same question
from the title's own words, for two loads.

## 4. Commits

| commit | what |
|---|---|
| `396a9ad1` | `test(audio)`: three tests alone — `held_blocks`/`held_words` (including the full/empty alias and the took-nothing case), the late take through `advance_read` recording the position **before** it (2 of 4, where reading it after would say 1), and the fresh thread's first take being named `title: mixes`; plus the line-shape test's new clause. Nothing else. Predicted RED in §5. |
| `0e38153e` | `feat(audio)`: `held_blocks`/`held_words`, `MIN_LATE_HELD`, `DeadlineWindow::held`, the line's clause, the take's two words read at the top, the naming call, `larp_gpu::name_this_thread` beside `thread_name`, and the instrument's doc comment with §0's finding. |
| `462d8483` | `fix(audio)`: the switch-off arm reads the ring's second word not at all — the writable bit has to be read before the take sets it, but only when the take is timed, so a take with `LARP_AUDIO_DEADLINE` off stays one load and no clock. |
| `d85aa1b9` | `docs(environment-variables)`: the `LARP_AUDIO_DEADLINE` row quotes the line, so it gains §3's clause, the two witnesses' reading, the taker's ownership, and the two `audio.rs` line numbers the change moved. |
| `7bec96ee`, `fb5f05c9` | `docs(knowledge-base)`: this record; the second says its counts are of a live log and each denominator says so. |

## 5. The predicted RED, and what was not measured

The test commit is `396a9ad1`, alone, with the implementation absent. **Predicted**, not measured (a run
was live, so no `cargo`): `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` fails
with `E0425` on `held_blocks` and `held_words`, `E0560` on `DeadlineWindow`'s `held`, and the line-text
assertion of `a_late_take_records_the_blocks_the_ring_still_held` cannot pass until the clause exists.

What the gate must show, and this lane could not (a run was live — `AGENTS.md`: agents run no `cargo`
while a game unit is active):

- `cargo check -p larp-hle -p larp-gpu --tests` green, default arm **and** `--features diagnostics`;
- the `larp-hle` Wine suite green, with the three new tests passing and every existing deadline test
  still passing (`a_series_of_takes_counts_the_late_ones_and_the_longest_gap`,
  `a_voice_the_mixer_left_past_its_ring_is_late`, `a_voice_taken_after_a_long_silence_is_not_late`,
  `the_line_says_the_gaps_the_deadline_and_what_the_layer_was_doing`);
- mutation checks that should each kill a test: record the read position *after* the take instead of
  before (the 2-of-4 assertion); drop the writable-bit case (the full-ring assertion); drop the
  `took > 0` case (the took-nothing assertion); drop the naming call (the fresh thread's name);
- the release build, so the clause and the name are in the binary a run reads.

**The arithmetic of the take path is byte-for-byte what it was** — `read_before = field % span` then
`read = (read_before + blocks % span) % span` is the old `(field + blocks % span) % span`, and the format
bits (29, 27–28) are not the writable bit (31); the only new work is the two `held_blocks` branches.

## 6. What a run must read — the switch-only A/B the owner can run tonight

One save, one spot, standing still, camera untouched, 60 s an arm, `LARP_AUDIO_DEADLINE=1` in every arm
(nothing else added: the meters already in the run's launcher stay as they are). The figure that answers
the question is **`N late for their voice` per second** — median and p90 over the arm — with the worst-take
gap and the new block count beside it. Not fps: the run's crackle is the reading, and fps moves with the
scene.

| arm | environment | what must move for the lever to be worth anything |
|---|---|---|
| **control** | as the run's launcher has it | baseline: the 2026-12-13 figures — late/s median 2 (p90 9) at ~580 takes/s, worst gaps 92–136 ms, **and the new clause reading `23 of 23`** if the mixer is the late one and our decoder never is |
| **A: our workers lowered** | `LARP_DSTORAGE_PRIORITY=below` | `late`/s falls by more than the scene's own spread; the workers' nice reads 3 (`ps -L -o tid,ni,comm -p <pid> \| grep dstorage`); the pool's start line's word says `below`. If `late` does not move, our share is not the mixer's contention and the lever is dead here. |
| **B: our workers fewer** | `LARP_DSTORAGE_WORKERS=4` | the same figure; the cost is in the streaming line's per-read wall, which this run already prints |
| **C: the decoder** | `LARP_XMA_PRIORITY=-2`, then `2` | **the one that prices §3.** If the control's clause reads `23 of 23` (a full ring at every late take), C must move **nothing** and `late`/s should be identical — say so and stop selling it. If any window prints a low count (`≤ 8 of 23`), the decoder *is* behind in that scene and C (raising it does nothing on Linux; the fix would be pacing, not priority) is the lever to chase. |
| **D (negative control)** | the control repeated | the scene's own spread. Without it a 1–2 late/s delta is noise: the world re-rolls per load. |

Exact values, if the owner wants to paste them:

```
LARP_AUDIO_DEADLINE=1                                   # every arm
LARP_DSTORAGE_PRIORITY=below   LARP_DSTORAGE_WORKERS=10   # arm A
LARP_DSTORAGE_WORKERS=4        LARP_DSTORAGE_PRIORITY=normal  # arm B
LARP_XMA_PRIORITY=-2  /  LARP_XMA_PRIORITY=2            # arm C, two runs
```

**And plainly: `LARP_XMA_PRIORITY` cannot affect this starvation if the ring is full at the late takes, and
its positive arm cannot affect anything on Linux at all** (Wine puts priority 1 and 2 at nice 0, §2). What
can is lowering our own threads, and the honest expectation from §2 is that it moves little: the mixer
competes with the title's own 11 cores, not with our 0.6–1.0.

## 7. What is not claimed

- **That the 104 ms gap is preemption.** The live probes show this box's nice-0 population routinely waits
  20–150 ms a second, which makes a 104 ms wait *plausible*, not proven: the run's own log cannot say
  whether the mixer thread was off-CPU or blocked inside something. What is proven is the layer's side is
  0.10 ms and holds nothing at that instant.
- **That any switch fixes the crackle.** No arm was run (a game run was live). §6 is the A/B, with the
  figure each arm must move and the expectation stated before the run.
- **That the block count is the whole story of a dry ring.** It says whether audio was waiting when the
  mixer arrived; it cannot say how long the ring had been dry on a take that took no blocks — only that
  nothing was published.
- **The priority mapping is this host's.** It was read off this Proton build's own threads (dump priorities
  against live nice). Another Wine build may map differently; the line's behaviour does not depend on it,
  only §2's conclusion does.
- **`title: mixes` is a name, not a proof.** It is attached to the thread that made the *first* take; a run
  whose first take came from a different thread would carry the name on that one. The dump's start address
  (§0) remains the identifier of record.
