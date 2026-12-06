# What "preparing" is, and the 250 ms burst at 22:19:48 in run9

Read-only spike. Source: `crates/larp-gpu` at `81dd091e` (host.rs has 14,589 lines in this
checkout; the line numbers in `run9/conditions.md` refer to an earlier tree). Evidence:
`run-dirs/leotux-larp/run9/run9.log` (release build, FSR upscaler, FG off, 87 in-world samples).

**Verdict: unproven; two mechanisms left, one of them cheap to test.** The 250.4 ms is CPU time
inside a window the frame line measures but does not break down, and run9's own numbers rule out
every *counted* component of it. The best-fitting mechanism is a burst of copies recorded on the
submit thread (the fed heap's queued announcements after a 2.27 s stall), with the submission's one
write-watch asking over a wide span second. `LARP_LOG=larp_gpu::host=debug` at the same checkpoint
separates them with no new code — see §5.

---

## 1. What the number contains

`N ms preparing` on the frame line is `SUBMISSION_US[0] / frames` (host.rs:12879-12881). It is
accumulated at exactly two places, and they are not the same window:

| Where | What it covers | Divider |
|---|---|---|
| host.rs:9713 (submitted ahead — the default, `late()` is on unless `LARP_GPU_TIMING` is set) | `prepared - started`, **minus** the relay waits summed in `settled` | frames in the ≥1 s window |
| host.rs:9840 (submission waited for) | `prepared - started`, **no** subtraction | same |

`started` is host.rs:9380, `prepared` is host.rs:9650. Everything between belongs to "preparing":

- **Counted, under `copies` (`PREPARING[0]`, host.rs:1581)** — `Step::Copy` (a title buffer copied
  on the CPU), `Step::Fill`, `Step::Run/Host/HostRead` (host.rs:11831-11832); the refreshes of host
  copies, plain and exact (host.rs:11981, 11998); the flush's ask-ahead (12029); and the wall time
  of a flush spread over the kept threads, after subtracting the jobs' own sums (12067-12068).
- **Not counted, but the same thread and the same window** — the one write-watch asking
  (`crate::watch::ask_once`, 9448), `recheck_plan`/`stale_under_flights`, each list's
  `run_deferred` loop overhead and `deferred.at_close.run(false)` (fills held for a close that never
  came, 11621), `list.prelude()`, `copyback::behind` (9555), `ask_once_end`, `take_snapshots`
  (9573), `pieces_send`/`small_and_heap_send` → `copy_send` (record, sort, coalesce, take a copy
  list), `sparse::send`, `texture_send` → `mips_send` + `texture_drain` + due slots + descriptor
  slot remakes (7072-7082), `card_before` (7625 — which first takes `QUEUE_ORDER`, 7684, **before**
  it checks whether it has anything to do, 7690), `sends_signal`.
- **Outside the window, though "preparing a submission" to the stall reporter** — the submission
  lock, `plan_card_order`, the settle of earlier flights (9307/9314), the sweep,
  `descriptor::make_waiting` (9343), `slotfree::send` (9345), and everything after `prepared`
  (the sends, the wait for the card — `SUBMISSION_US[1]` — and the copy-back, `COPY_BACK`).

So the field is *not* "copies + detiles + recording". `copies` is a sub-field of it; the rest of it
is about ten different calls, none of which has a counter in the shipped binary.

Two structural facts that matter for reading the log:

1. **The frame line prints one window in five.** The counters are swapped at every ≥ 1 s window
   (12880-12888), but the print sits inside `if self.logged.elapsed() >= 5 s` (13037, line at
   13138). Four of five one-second windows are computed and thrown away. The window that holds the
   2.27 s frame therefore has no frame line of its own - which is why the log shows a 2,267.6 ms
   longest frame and no number beside it.
2. **The frame line and the interval line cover different populations.** Same present, same 5 s
   gate, but the frame line describes the last ~1 s and the interval line the whole ~5-6.5 s. At
   22:19:48 they read `2.8 fps / 356.0 ms/frame` and `over 137 frames ... longest 2267.6`, and both
   are correct: 137 presents over 6.556 s, of which the last window was 3 presents.

## 2. Evidence table (run9)

| Fact | Value | Source in run9.log |
|---|---|---|
| frame lines / in-world (draws > 100) | 98 / 87 | — |
| preparing: median, mean, p90, max | 5.60, 8.56, 9.06, **250.4** ms | 87 samples |
| distribution | 0-5 ms: 35 · 5-10: 46 · 10-15: 5 · 15-100: 0 · **100+: 1** | bimodal, not a ramp |
| copies (`PREPARING[0]`) | 0.05-0.1 ms in 79/87, ≤ 0.6 MB, max 0.2 MB at the spike | e.g. 22:19:48 |
| copying back | **0.0 ms, 0.0 MB in all 87** | every sample |
| snapshot buffers kept | **0 MB** in all 9 memory lines | 22:12:35 … 22:20:44 |
| GPU (`on the GPU`) | > 1 ms in 37/87; 0.0 at the spike | 22:19:48 |
| preparing vs draws | corr = −0.01, slope −0.2 µs/draw, median 1.89 µs/draw | 87 samples |
| the 7,277-draw sample | 5.9 ms preparing (0.81 µs/draw) | 22:20:44 |
| the spike's window | 2.8 fps, 356.0 ms/frame, 250.4 ms preparing, 2,311 draws | 22:19:48.263398 |
| its interval | 137 frames, 6.556 s, median 30.4, p99 76.1, longest **2,267.6** | 22:19:48.262411 |
| flights in the air at the spike | **12** submissions started and not finished, 1,604 objects waiting | memory line 22:19:41 |
| world entry | 10.7 s interval, 0.2 fps, **preparing 1.4 ms** | 22:12:49 |
| the other 718 ms frame | interval longest 718.0, **preparing 6.7 ms** | 22:13:40 |
| pipelines made in play / shaders translated | 0 (`0 being made` in every frame line) | — |
| sparse | off — `LARP_WINE_NO_SPARSE=1` | 22:12:38.958 |
| stall reporter | silent — `LARP_STALL_S` unset, default 20 s | no `no frame begun` line |

Three readings of these numbers:

- **Preparing is normally ~9% of a frame and never tracks draws.** The whole run's preparing sums to
  ~0.75 s over 444 s of play. At 5-7 k draws it is 5-8 ms; at 2.3 k draws at the spike it is 250 ms.
  Whatever costs 250 ms is per-submission or per-event, not per-command.
- **The 250 ms is not one of the counted things.** Copies 0.1 ms, copy-back 0.0, GPU 0.0. The refresh
  path (`Batch::update`) and the wide flush are *inside* `PREPARING[0]`, so they are excluded by the
  line itself; so are the CPU copies of title buffers and fills.
- **The other, larger stalls in the same run are not preparing** (1.4 ms at a 10.7 s frame, 6.7 ms at
  a 718 ms frame). The 250 ms is a distinct mechanism from the general stutter.

Window arithmetic: 356.0 ms/frame at 2.8 fps fixes `elapsed / frames = 0.356`, and the window is the
first present at or past 1 s, so the smallest consistent window is **3 frames in 1.07 s** - i.e.
either ~250 ms on each of three consecutive submissions, or one 751 ms submission plus two fast
ones. The frame line cannot tell these apart; nothing else in the log can either.

## 3. Ranked mechanisms

Costs quoted from the code's own measurements. "Existing line" means a line the **release** build
already prints (unless marked diagnostics).

### R1 - a burst of copies recorded on the submit thread (likely)

`small_and_heap_send` (host.rs:9627) → `copy_send_refs` (6853): `copy_runs`, then
`sort_unstable_by_key` per run when `LARP_OPT_COPY_BATCH` is on (6868, on in this run), then one
`CopyBufferRegion` per copy through vkd3d-proton. The fed heap's copies are queued by the title's
own threads during play (`heapfeed`: "the bytes are taken from title memory into upload memory at
once, on the caller's thread") and sent here; so are pieces, taken buffers and mip/texture uploads.
During the 2.27 s stall nothing stops the title's streaming threads from announcing heap writes, and
the next submissions must record what piled up.

- Fits: cost is per copy *recorded*, unrelated to draws; nothing lands in `PREPARING[0]`;
  no GPU time; a backlog can span two or three submissions; it ends when streaming ends
  (22:19:53 back to 3.7 ms).
- Numbers: 250 ms at ~12-20 µs per recorded command (vkd3d-proton under Wine) is 12-20 k copies in
  one second. Plausible at a checkpoint whose content is arriving; testable directly.
- **Existing line that moves:** `copy_line` (host.rs:561, `tracing::debug`) - "the copy queue per
  frame: copies sent (MB) of the fed graphics heap N, of buffer objects N, of taken buffers N, of
  pieces N; N lists, N fence signals". In the same window it would read tens of thousands instead of
  hundreds. With `LARP_CARD_TIMES=1`, `heapfeed::line` (heapfeed.rs:1584) prints "N sends of M
  copies" per frame at INFO.
- New counter not needed to test it. If one is wanted later, `COPY_COUNTS` already exists
  (host.rs:202) - only its line is at debug.

### R2 - the submission's one write-watch asking over a wide span (plausible)

`host.rs:9402-9448`: for every copy the submission refreshes, the asking takes **one span, the
lowest to the highest refreshed address in that copy** (9416-9419), then `watch::ask_once` →
`ask_ahead`, which merges spans up to `AHEAD_MAX` = **1 GiB** (watch.rs:72) and makes one
`GetWriteWatch` per merged range (`ask_kernel`, watch.rs:275-297). The span asked about and the bytes
copied are unrelated: 0.2 MB of refreshes can span 100+ MB.

- Fits: one-shot; nothing in `PREPARING[0]`; no GPU; repeats while the scattered writes continue
  (three frames), then stops; under Wine each of these calls takes the process's one memory-map lock
  (vmcalls.rs module doc).
- Against it: the code's own cost model for `AHEAD_GAP` (watch.rs:70) says a call that resets written
  pages costs "30-70 microseconds whatever the range", i.e. the page walk is cheap. 250 ms would
  need either ~3,500 such calls (which the refresh count rules out - 0.1 ms of copies means a nearly
  empty batch) or a page-walk cost of ~1.4 µs/page under Wine (174 MB ≈ 44 k pages), which that note
  does not support. This is why it is second, and why the first thing to measure is ms per MB
  walked.
- **Existing line that moves:** diagnostics only - `watch::calls::report` prints "write watch calls
  by the range asked … 0.33 a frame 0x…+0x… (region; copies …)" (watch.rs:1827-1861), i.e. the
  span, the rate and the copies it covers; `copystat`'s "watches N, X ms, Y MB checked" and
  "askings of a millisecond or more … the longest asking"; `vmcalls`' "submission: one asking: write
  watch N calls X ms (Y of a ms or more, Z ms)". All need the `diag` build.

### R3 - the mip/texture drain at submission (plausible, smaller)

`texture_send` → `mips_send` (7214): `mips::take()` returns the level changes completed since the
last submission, each becoming card copies, barriers and **"slots made again"** (descriptor work),
then `texture_drain` and `texevents::due()` for held slots. A checkpoint completes streamed textures
in a burst. Cost is per change and per slot, recorded on the submit thread.

- **Existing line:** none at INFO. `mips::line` and `texevents::report` are diagnostics/debug, and
  `tablefill`'s `LARP_CARD_TIMES` line counts tables made from the *title's* fills, not the layer's
  remakes - so nothing would move, which is exactly why it needs the split in §4.
- Distinguishes from R1 by: R1 moves `copy_line`, R3 does not (slot remakes are not copies).

### R4 - a wait, inside the window, on a lock another thread holds (possible)

`card_before` takes `QUEUE_ORDER` (7684) on **every** submission before it knows whether it has
work; the relay thread takes the same lock around `ExecuteCommandLists` + `Signal` for its fetch
(8247-8262) and again after copy-back (9921). Also `CARD_WORK` (7697) and the guards/journal locks
inside the asking. Any of these is charged to "preparing" and none of it is subtracted as `settled`.

- Fits: zero copies, zero GPU, one-shot; 12 flights in the air at the time.
- Against it: the lock is *not* held across the relay's card wait (dropped at 8262, wait at 8266), so
  the exposure is one `ExecuteCommandLists` plus a few short critical sections.
- **Existing line that moves:** the stall report's `Doing` slots name `GuardsLock`, `JournalLock`,
  `CardWait`, `LineWait` (stall.rs:57-68) - but only on a stall of `LARP_STALL_S` or more, and
  nothing marks the asking or `QUEUE_ORDER` yet. The card clock's "stood waiting for the card" vs
  "nothing of ours queued … while the submitting thread was working" (host.rs:1568, debug) splits it
  in two.

### R5 - ruled out by run9's own numbers

| Mechanism | Why it is out |
|---|---|
| refreshes of host copies (`Batch::update`) | counted in `copies`, 0.1 ms and 0.2 MB |
| flush spread over the kept threads (`wide`) | its wall time is folded into `PREPARING[0]` (12067) |
| snapshots of declared ranges (`take_snapshots`) | carded copies take no snapshot (shadow.rs:2204); copy-back is 0.0 MB and no snapshot buffer was ever kept |
| copy-back / merge of shader writes | `0.0 ms, 0.0 MB` in all 87 samples |
| detiling of streamed textures | done "on the thread that landed the last bytes" (mips.rs module doc), not the submit thread |
| pipelines / shader translation | 0 made, 0 translated in play |
| sparse tile mappings | `LARP_WINE_NO_SPARSE=1`, logged |
| the GPU being slow | 0.0 ms on the GPU in the spike window |
| settle double-counting (the "250 ms for 135" note at 9393) | that is what `settled` at 9713 now subtracts, and this run takes the ahead path |

## 4. Which new counter separates them cheapest

Ordered by cost. (1) is free and needs no build; (4) is the one that would have answered this
question from run9's log alone.

1. **`copy_line` at debug** (`crates/larp-gpu/src/host.rs:561`, already written, already counted in
   `COPY_COUNTS`). Nothing to add: `LARP_LOG=larp_gpu::host=debug` prints it with every frame line.
   R1 is right if copies sent jump by two orders of magnitude in the spike window.
2. **`heapfeed::line`** with `LARP_CARD_TIMES=1` (heapfeed.rs:1584): "N sends of M copies" per frame,
   plus the split by where the copies lie (which names *what* was being fed).
3. **One self-reporting line for a slow asking** - `crates/larp-gpu/src/watch.rs`, in `ask_kernel`
   (275): when a single `GetWriteWatch` takes ≥ 20 ms, `tracing::warn!` the span
   (`last - first` pages, MB), the pages found written, the region (`crate::regions::describe`) and
   the copies covered (`calls::covering`). Two clock reads per asking (~1 per submission), zero cost
   otherwise, works in the release build, and answers the per-call vs per-page question on the spot.
   Name: `ASK_SLOW` (a rate limiter) + the warn in `ask_kernel`.
4. **The split of the window** - `crates/larp-gpu/src/host.rs`, next to `SUBMISSION_US` (1294):
   `static PREPARE_US: [AtomicU64; 10]` (steps · preludes · flushes · asking · snapshots ·
   texture/mips · copies sent · card before · signals · whole) filled with one `Instant` per stage
   between 9380 and 9650, plus `static PREPARE_MOST: [AtomicU64; 3]` (µs, stage, submission number)
   as a `fetch_max`. Nine clock reads and one max per submission against ~14 k deferred steps: free.
   Printed as extra fields on the frame line behind `LARP_PREPARE_SPLIT=1`, and - for the *worst*
   window of the five-second block - unconditionally, which also fixes the dropped-window hole in
   §1. This is the counter that would have named the answer from run9.
5. **A `Doing` slot for the two waits that already exist unnamed** - `crates/larp-gpu/src/stall.rs`
   (`Doing::Asking`, `Doing::QueueOrder`, + guards in `watch::ask_kernel` and around host.rs:7684).
   Only pays off at stalls ≥ 1 s, but it is five lines and makes the next 2.27 s frame say where the
   submit thread stood.
6. **A memory-line field** - `crates/larp-gpu/src/shadow.rs:1562`: "N of them M MB in the card's
   memory" (iterate `card.is_some()`), so the share of the 6,203 copies that are carded is visible
   once a minute. Cheap, and it is the number that decides whether R2 and R5 can even apply.

## 5. Measurement plan

The run to do **first** needs no new build and answers R1 (and splits the 2.27 s frame):

```
LARP_STALL_S=1
LARP_CARD_TIMES=1
LARP_LOG=larp_gpu::host=debug,info
```

Same checkpoint, same configuration, FSR, FG off, played into the same cut. Three corrections to the
brief's suggestion:

- **`LARP_STALL_S=3` will not fire.** The threshold is whole seconds without a frame begun
  (stall.rs:244/294) and this frame is 2.27 s. Use `1`; the second report (stacks, three times the
  threshold) still comes at 3 s.
- **`LARP_LOG` must name the target.** `larp_gpu::host=debug` is where `copy_line`, the card clock
  line and `presents sent ahead` live; plain `debug` drowns in `larp_hle` and vkd3d logging.
- Nothing else may change: `LARP_STALL_S=1` adds a 100 ms poll thread and a stack dump at the second
  report, `LARP_CARD_TIMES=1` two clock threads per queue.

What to read, in order, in the interval that holds the spike:

| Line | Right if |
|---|---|
| `the copy queue per frame: copies sent … of the fed graphics heap N (X MB) …` | **R1**: N and MB spike with `preparing`, and the class (heap / pieces / taken) names the producer |
| `the fed graphics heap's copies by where they lie … N sends of M copies` | R1 through the heap, rather than through pieces or mip uploads |
| `the card's clock per frame: nothing of ours queued X ms … Y ms of that while the submitting thread was working (the card idle behind us) … stood waiting for the card Z` | Y ≈ 250 ms ⇒ CPU or a lock, not the card; Z ≈ 250 ms ⇒ a wait for the card mis-labelled, and then it is R4 |
| `presents sent ahead: … earlier presents the card had not finished at each …` | a deep ahead queue at the spike (12 flights in the air at 22:19:41) |
| `the card's time by what ran …` and `the title's frame in the layer … its calls as ms inside` | whether the 2.27 s was the title's own call, the card, or a layer wait - this is the companion question, not the 250 ms |
| `write watch …` lines | R2 needs the diag build; nothing in the release build moves for it |

If `copy_line` stays flat in the spike window, the next run is the **diag** build
(`cargo build --profile diag -p larp --features diagnostics`, Cargo.toml:72) with
`LARP_LOG=larp_gpu::watch=debug,larp_gpu=debug,info`, where the lines that answer R2 and R3 already
exist: "write watch calls by the range asked" (span, rate, copies), "memory-map calls per frame,
submission: one asking", "mip handles per frame … slots made again N", and
"descriptor tables from the title's fills". The diag build's absolute times are not comparable to
run9 - use it only for attribution.

Add the split of §4.4 before the second run so the answer survives in the release profile.

## 6. What can move off the submission thread, and what it costs

The submission lock serialises preparation to copy-back on purpose (snapshots and declared ranges
are per host copy), so "off the submit thread" is only available where the work does not need that
lock.

| Work | Movable? | Cost |
|---|---|---|
| refreshes of host copies, snapshots | **already moved** - `crate::shadow::wide` with `WIDE_FROM = 4` (host.rs:11849), 2-6 kept threads | precedent that per-copy work parallelises safely; the wall time is what the frame line reports |
| copies sent to the copy queue (R1) | **yes** - the copy queue has its own allocator, its own lists and `keep_copy`/`FINISHED` retirement, and ordering is already a fence (`behind_copies`) | needs its own send thread and a cap on lists in flight; the submissions' `behind_copies` must then order against a sender that is not the submit thread, and a copy list must never be sent after the submission that reads it. Bounded work, one fence, but it is the kind of change that produces a rare wrong-order bug |
| the asking (R2) | **only narrowed or batched** | it must stand before the first refresh of the submission (watch.rs:169-186). Narrowing (ask the actual ranges, not the span, above some size) trades fewer pages walked for more calls at 30-70 µs; keeping it across submissions trades the asking away in steady state for a weaker guarantee - the doc at watch.rs:180 names exactly what changes: title writes during preparation would be seen one submission late |
| mip/texture drain, descriptor slot remakes (R3) | **no** - needs the submission lock's view of texture states and the slot registry | batch it: a budget per submission (e.g. stop remaking slots after N ms, keep the rest for the next), at the price of a frame or two of delay before a streamed texture appears |
| `card_before` (R4) | **no** - it numbers the sends in `QUEUE_ORDER` | only shrink it: take the lock after the emptiness check (three lines), and stop taking it at all for submissions with no carded work |
| detiling | already on the landing (dstorage) worker | - |
| pipeline work | already on the pipeline workers | - |

One caveat that applies to every "move it to another thread" option here: under Wine the calls that
dominate this path - `GetWriteWatch`, `VirtualProtect`, `VirtualQuery`, `ReadProcessMemory` - all take
the process's single memory-map lock (vmcalls.rs module doc), so moving *those* buys nothing in wall
time; only pure `memcpy` and command recording parallelise.

## 7. Improvement options, in the order they should be taken

1. **Measure the worst window** (host.rs, `Meter::frame`) - keep the maximum of the one-second windows
   and print it with the five-second line. Today four of five windows are computed and discarded,
   including the one that holds a 2.27 s frame. No behaviour change, no cost.
2. **`card_before`: take `QUEUE_ORDER` only when there is work** (host.rs:7684/7690). Three lines,
   removes a cross-thread lock from the front of every submission's preparing window.
3. **The split + `PREPARE_MOST`** (§4.4), printed always for the worst window, behind an env for the
   full breakdown. This is what turns "250 ms preparing" into a named stage.
4. **Then, by what the split says:**
   - R1: coalesce at the producer (announcements already have a flip/flush structure in
     `heapfeed`) and/or send from a worker; failing that, bound the copies recorded per submission
     and let the rest follow - they are already ordered behind `behind_copies`, so a partial send is
     correct, only later.
   - R2: cap the span per asking (the page walk is the cost) or ask over the real ranges; measure
     ms/MB from the diag line before choosing, because the code's note says the per-call cost is
     flat.
   - R3: a per-submission budget on slot remakes.
   - R4: 2. above, plus a `Doing` slot so the next occurrence names itself.
5. **Only then** touch the frame-line wording: `preparing` currently mixes copies, recording, kernel
   calls and (on the synchronous path only) waits, and `copies` sits inside it as a sub-field. If the
   split lands, the line should read `preparing (steps X ms, sends Y ms, asking Z ms, copies C ms
   M MB)` and the honest name for the whole field is "submitting on the CPU".

## 8. What this spike did not settle

- Whether the 250 ms is one 751 ms submission or three of ~250 ms. `PREPARE_MOST` (§4.4) answers it;
  nothing in run9 does.
- Whether `GetWriteWatch` costs per call or per page under Wine. The diag line answers it; the code's
  `AHEAD_GAP` note implies per call, which is what keeps R2 out of first place.
- Whether the copies queued during the 2.27 s stall are sent in one submission or three. `copy_line`
  in the planned run shows which.
