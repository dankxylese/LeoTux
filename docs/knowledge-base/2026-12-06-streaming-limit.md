# Streaming at the prologue cut — what limits the layer's DirectStorage path

Date: 2026-12-06 · Tree: LeoTux `81dd091e` (read-only; nothing here was run)
Evidence: `crates/larp-hle/src/modules/dstorage.rs`, `dstorage/{store,stats}.rs`,
`crates/larp-gpu/src/mips.rs`, `host.rs` (`texture_send`, the frame line), `apps/larp/src/mips.rs`
(the residency replacement); logs `run-dirs/leotux-larp/run{1..9}/run*.log`,
`docs/knowledge-base/performance.jsonl`, run5's and run7's `conditions.md`.

Symptom under analysis: at the prologue's quick cuts, textures arrive over seconds and characters
stay low-poly for a few seconds. run9 shows `entries=7976 mb=839 cap_gb=64 bad_records=0` and **no
per-request timing at all** — run9 (and runs 1-8) are release builds, whose log cap is `INFO`
(`larp-core/src/logging.rs:49-53`); the storage stats are `debug` lines and cannot appear in them.

---

## 0. Headline

1. **Nothing here is settled by a measurement — the counters that would settle it have never
   printed.** Every run in `run-dirs/leotux-larp` is a release build; the storage stats lines
   (`stats.rs:234-311`) are `debug` and cannot appear. The decisive measurement is one
   diagnostics-build run, and it needs no new tooling — only §3's two-line counter to be unambiguous.
2. **The store's hit rate is not the limit.** runs 1→9 grew it 0 → 4446 → 5456 → 7450 → 7497 →
   7533 → 7946 → 7964 → **7976** entries: +1010, +1994, then +47, +36, +413, +18, **+12**. The
   prologue's BCPack payload is already decoded on disk; run9 was decoding almost nothing it had
   seen before.
3. **Staging is not the limit, and this has already been tested once.** run5 (32 MiB) vs run7
   (128 MiB, *the only change*, same spot, same warm cache): interval mean 26.0 → 27.3 ms, sample
   median 27.35 → 28.0, worst frame 738.9 → 1107.7 ms. Four times the staging bought nothing. The
   arithmetic says why: staging charges *source* bytes (`dstorage.rs:656-661`) and the store's own
   figure puts a mean request at ~105 KB decoded (~55 KB source), so 32 MiB holds ~550 requests in
   flight — 34× the worker count. It binds only on individually large requests, and then badly (§1.2).
4. **Detile is not on the submit thread.** The detile runs inline on the storage worker that lands
   the last byte of a buffer, *before* the status entry after it is written (`dstorage.rs:506-518`
   → `mips.rs:979-1128`). So the 250 ms "preparing" sample is **not** detile: what the submit thread
   does is `texture_send` (upload recording, barrier moves, descriptor mirroring, slot remakes) plus
   the sweep (`host.rs:7072-7105`). Detile inflates the *title's* wait for the batch status, and it
   is charged to no phase at all, so "workers busy on average" understates worker occupancy by
   exactly the detile time (`stats.rs:139-144`, `126-136`).
5. **The structural cost is batching, not bandwidth.** The title fills ≤4095 requests into a 4159
   queue and waits on **one** status entry for the whole batch (`dstorage.rs:321-325`,
   `811-834`). One batch in flight, completion = the *last* of 4095 requests, and its detile comes
   before that signal. That is a heavy-tail queue, and it is charged once per batch — the shape that
   turns "a few slow requests" into "textures arrive over seconds".
6. **Ranked:** H1 the title's own request schedule and LOD ramp (evidence: 2, 3, and the 2 s scale
   of the pop-in against a warm store) > H2 the submit-path burst (the only large *observed* layer
   cost, 250 ms) > H3 batch-barrier tail latency > H4 detile stealing worker time > H5 kept-texture
   store thrash > H6 workers/decode throughput > H7 staging. §2 gives for/against each.
7. **Prefetch, as such, is not available.** The layer sees requests, never the next tick's
   (`apps/larp/src/mips.rs:606-731` walks the title's job ring for *this* tick only). It already has
   two warm caches — the decoded store across runs, and a kept-texture store by content name within
   a run (`mips.rs:115-176`) — and both are warm in run9. Beyond them, warming means either
   replaying the cut (already converged) or an offline seeder fed by a captured request manifest
   (§5).

---

## 1. What the path is, stage by stage, with the bound on each

A request's life: `enqueue_request` → `queue()` (blocks while the lane is full) → the title's
`Submit` → `Lanes::submit` → `start()` (the staging gate) → worker: read, inflate, BCPack, write the
destination → `landed()` (detile into upload memory if the destination is a transient mip buffer,
upload queued) → `finish()` → `flush()` writes the status entry → the title's poll sees it → the
next submission's `texture_send` sends the queued uploads.

| # | Stage | What bounds it | Figure | Where |
|---|---|---|---|---|
| 1 | Title's batch | ≤4095 reads + 1 status into a 4159 queue, one status entry per batch polled at index 0 | **one batch in flight**, completion = last request | `dstorage.rs:811-834`, `321-325` |
| 2 | Staging | `source_size` (+ `intermediate_size` when zlib→BCPack) of running requests | 32 MiB ≈ 550 mean requests, or **one** large request | `dstorage.rs:363`, `656-661`, `530-560` |
| 3 | Workers | `available_parallelism()` = 16 here | 16 concurrent service slots | `dstorage.rs:449-455`; run9 `placement … processors=0-15` |
| 4 | Decode | inflate and/or BCPack on the worker; a store hit skips both | mean 105 KB decoded/request | `dstorage.rs:991-1011`; store 839 MB / 7976 |
| 5 | Store | BCPack **with a file source** only; hit = read decoded + CRC + copy | hit reads ~1.5-2× the source bytes | `store.rs:437-461`, `494-554` |
| 6 | Detile | CPU pass on the worker that lands the last byte, before the status entry | not counted in any phase | `dstorage.rs:506-518` → `mips.rs:979-1128` |
| 7 | Upload | `Op` queued at detile, sent by the **next** submission's `texture_send` | one frame of extra latency | `mips.rs:1113-1115`; `host.rs:7072-7135` |
| 8 | Submit path | upload recording, barrier moves, descriptor mirror, slot remakes, sweep | 2.6-13.9 ms/frame observed, **250.4 ms once** | `host.rs:7072-7105`, `9713`; run9 |

What run9 measured (release build, no storage counters): 87 in-world samples, median 31.6 ms,
mean 35.7, worst 356.0 ms, and a **2267.6 ms single frame** in the interval ending 22:19:48 — the
same interval whose sample shows `250.4 ms preparing`. In-world draws/frame 2300-4200 against 6-13
before the cut at 22:13:40. Preparing sits at 3-9 ms in ordinary in-world windows.

### 1.1 Bandwidth is not the binding constraint

At a cut the title streams on the order of 10²-10³ MB in 2-3 s. 16 workers at, say, 0.1-0.6 ms per
~55 KB request is 25k-160k requests/s (1.4-9 GB/s of destination) — one to two orders above the
demand of §4.2's arithmetic. That is a prediction, not a measurement — `workers busy on average` in the stats line settles it in one
run — but nothing in the code caps throughput anywhere near the observed need.

### 1.2 Where staging *can* bite (and why it did not in run7)

`Lanes::start()` picks the best class, then the lane with the fewest bytes started **in that class**,
then looks at that lane's *front* request only. If it does not fit, `start()` returns `None` and
**every worker waits** — not just that lane's (`dstorage.rs:530-543`). So one 16-24 MiB request at
the front of the chosen lane idles the whole pool, even when other lanes' small requests would fit,
until something finishes. A request bigger than the buffer does start when nothing else is staged
(`self.staged > 0 &&` guard), which is the other half of the same behaviour: it then holds the gate
alone.

That is a real head-of-line hazard, and it is the one shape in which raising `STAGING_MB` should
help. run7 says the prologue's traffic is not that shape — either no request exceeds the buffer, or
the refusals are too rare to matter. The `staging refusals` counter (`stats.rs:201-204`) is the
direct test, and it has never been printed.

### 1.3 The tail, not the mean

`flush()` writes a batch's status entry only when every read submitted before it has finished
(`dstorage.rs:631-650`), and the detile of each buffer happens before `finish()` for that request
(`506-518`). So the title's observed completion time for a batch is
`max over 4095 requests of (queue wait + service + detile)`, and only then does it fill the next
4095. With 16 workers and a service-time distribution with any tail (a 4 MiB read, a zlib+BCPack
two-stage request holding 24 MiB of staging, a disk seek), E[batch] is set by the extreme, not the
mean. Everything the layer does that adds variance adds to the visible pop-in linearly in batches.

---

## 2. Hypotheses, ranked, with evidence for and against

### H1 — The title's own request schedule and LOD ramp (most likely dominant)

The title decides *which* textures get which levels, in which tick, and how fast a residency climbs
from coarse to full (`apps/larp/src/mips.rs:606-731` walks the ring; `commit_levels` then issues one
read per level-set change, `760-830`). Low-poly characters *are* the title's LOD ramp by
construction — the layer cannot make a polygon appear that the title has not asked to stream.

*For:* the store is warm and still the pop-in happens (runs 7, 8, 9 all have it with +18/+12 new
entries); 4× staging changed nothing; the pop-in lasts seconds while the whole payload would move in
well under a second at any plausible streaming rate; the two symptoms named (slow textures **and**
low-poly) are both LOD-ramp shaped, and the layer feeds no polygons at all unless streamed geometry
comes down this same queue — which the kind line settles: a large `plain` share in the cut's window
(`stats.rs:257-266`) means geometry is in there too, and then a slow queue does show both.
*Against:* the 250 ms and 2.27 s hitches in run9 are real layer-side stalls and would look like the
same symptom from the chair. It is possible for both to be true — H1 sets the seconds, H2/H3 set the
hitches. Not decisive without §3's counters.

### H2 — The submit path's burst (the largest layer cost actually observed)

`texture_send` at a submission drains every mip change completed since the last one: it records a
`CopyTextureRegion` per upload, moves each texture once into and once out of the copy state, mirrors
descriptors per due handle, remakes slots, and runs the sweep (`host.rs:7072-7105`). All on the
title's thread, all inside the number the frame line prints as "preparing".

*For:* 250.4 ms of preparing in one ~1 s sample, in the same interval as a 2267.6 ms frame; 3-9 ms
of preparing sustained through ordinary in-world windows; preparing is already 10-25% of a 30-36 ms
frame at the cut, so any burst of completed changes lands on the critical path.
*Against:* the main accumulation path subtracts the settle for flights (`host.rs:9713`; a second,
`9840`, does not), so 250 ms is probably work — but the frame line cannot tell work from an
unsubtracted settle. The per-thread line in the diagnostics build can (`copystat.rs:1396-1412`).

### H3 — Batch-barrier tail latency

*For:* §1.3, directly from the code: one status entry per ≤4095-request batch, one batch in flight,
detile inside the wait.
*Against:* harmless if the batch's requests are homogeneous and short — which they are if the store
hits and the mip reads are ~55 KB. Then the tail is a handful of ms and invisible. Needs
`Submit to status entry` (median vs worst) to judge.

### H4 — Detile stealing worker time (and being invisible)

*For:* the detile is a second full pass over every streamed byte, on the workers, inside the title's
wait (`mips.rs:56-58` says detiling on the card would save that pass). While a worker detiles it is
not reading; with 16 workers and bursty detiles that is a real occupancy tax.
*Against:* nothing measures it — it is charged to no phase (`stats.rs:139-144`), so neither the
per-phase line nor "workers busy" includes it. Unknown magnitude, cheap to measure (§3).

### H5 — Kept-texture store thrash

The within-run cache of complete mip textures, indexed by content name, dropped LRU against the
card's budget (`mips.rs:115-176`, "The limit"). If it is being dropped for the limit at 4K FSR with
the RT pool, the same cut re-reads and re-detiles textures the run already had.

*For:* the mechanism exists, is budget-driven, and would show exactly as repeated pop-in at revisited
scene boundaries.
*Against:* run9's shadow line reports `placed textures kept 12` — but that is `texheap`, not this
store, and the `kept mip textures … dropped for the limit N (M MB)` line (`mips.rs:2687-2708`) has
never printed.

### H6 — Workers / decode throughput

*For:* 16 workers is not obviously enough on a 16-logical-core box that also runs 8 recording
threads (`run9:25`), 12 pipeline workers (`run9:52`) and the title's own threads; `LARP_DSTORAGE_WORKERS`
clamps 1..64 (`dstorage.rs:450-455`).
*Against:* §1.1's arithmetic; and a store hit skips decode entirely, so a warm store should have made
this hypothesis die — it did not.

### H7 — Staging (32 MiB)

*For:* the gate is real and has a head-of-line mode (§1.2).
*Against:* run7's null result at 128 MiB, and mean request size against 32 MiB. Ranked last on
evidence, though it is the cheapest to re-test properly (§4).

Also ranked out: **the store's hit rate** (headline 2), **disk bandwidth** (the page cache holds the
title's 2 GB storage and the 839 MB store on a 31 GB box; runs 7-9 are all warm and all show it), and
**page-destination requests** (they fail with a warning, `dstorage.rs:914-926`; run9 has no dstorage
warning at all).

---

## 3. Telling "the layer is behind" from "the title asked late"

The discriminator is **occupancy, not throughput**. If, while textures are still appearing, the
submission queue is empty and every request that does arrive starts within a millisecond, then the
layer was idle for the seconds in question and no layer-side change can win them back. The remaining
latency is then bounded by one batch barrier plus one drain — a frame or two, not a second.

**Already exists, in a diagnostics build** (`--features diagnostics`; run with the default
`LARP_LOG=info,larp=debug`, `logging.rs:57-62`):

- `dstorage waits: in the queue {median,99%,worst}; Submit to status entry {...}; queue now N waiting,
  M running, most waiting after a Submit D; staging refusals R` — `stats.rs:302-309`.
- `dstorage requests, last X s: N (MB; file/memory), failed F; by kind: …` and `destination sizes: …`
  — `stats.rs:257-272`. The size histogram is what says whether staging can bind at all.
- `time per request, ms by phase (workers busy on average U): plain/decoded/from the store …`
  — `stats.rs:296-300`. `U` near 16 = workers saturated; near 1 = idle.
- `dstorage store (state): … served H (MB), not found M, … in the store E entries` — `store.rs:614-647`.
- `mip handles per frame: … reads into transient buffers R, MB; detiled D MB; card copies C;` and
  `kept mip textures per frame: … from a shown/kept texture, not found, reads not made, dropped for
  the limit …` — `mips.rs:2623-2708`. Read rate over time is the title's request schedule as the
  layer sees it.
- The frame line's preparing/GPU split, and `copystat.rs`'s per-thread "in them X ms (… waiting for
  the submission lock, … from holding it to the preparing: settles for flights in the air and the
  sweep)" — which splits H2 from "waiting for the card".
- `LARP_LOG=larp_hle=trace` prints `dstorage: submit` with its pending count and a timestamp, and
  `dstorage: request done` per decoded request (`dstorage.rs:879`, `1005-1010`) — a free
  arrival/completion timeline. Caveat: the store-hit path returns at `989` without that trace line,
  so on a warm store the timeline would be empty; one `tracing::trace!` moved to the end of the
  worker closes it.
- The **store's growth between runs** is the cross-run control: +12 entries in run9 means the decode
  side is already amortised, so any remaining time is not decode.

**Cheapest new counter — the age of the oldest unstarted request.** One `AtomicU64` max, updated in
`Lanes::start()` when a request is taken (age = `Stamp::now() - queued`), printed on the waits line
next to `queue now N waiting`. ~10 lines. During a cut it separates the cases without ambiguity:

- stays < 1-2 ms while the queue is often `0 waiting, 0 running` → **the title asked late** (H1);
- climbs to tens or hundreds of ms → **the layer was behind**, and the queue wait spread says for how
  long (H3/H6/H7).

**Cheapest fix to an existing blind spot:** wrap `landed()` in a sixth `Phase::Land`
(`dstorage.rs:513-515`) so detile ms/request appears in the per-phase line and folds into `workers
busy`. Without it, H4 cannot be ranked at all and `workers busy` reads low even when detile owns the
pool.

---

## 4. The measurement plan

### 4.1 One run, cut-frozen

Build with `--features diagnostics` (cap rises to TRACE, `logging.rs:49-52`). Keep everything else as
run9 so the numbers are comparable: FSR quality, FG off, cap 60, RT auto, the same 7976-entry store,
the same spot. Start the capture at the loading screen, stop ~30 s after the cut settles.

That single run answers every hypothesis at once, because the counters are already per-5 s and
per-frame (H1 read rate, H2 preparing + per-thread split, H3 queue wait vs Submit→status, H4 detiled
MB once `Phase::Land` lands, H5 kept-store drops, H6 workers busy, H7 refusals). The knobs are only
for confirming the one that turns out to bind. Adding a stats phase does not empty the store: its
identity hashes the format, the decoder and its A/B switch, not this module's source
(`store.rs:169-179`), so the 7976 entries survive the instrumented build.

The 5 s window is coarser than a 2 s cut, but the wait figures are **per-request distributions**
over the window, not window means (`stats.rs:215-229`), and a window only prints if requests were in
it (`stats.rs:235-243`) — the cut's own report is the one with the data, and the other windows say
`none`. The timeline *inside* the second is what trace gives (§3), not the report.

### 4.2 What the run must show, by hypothesis

| Counter (window = one 5 s report covering the cut) | H1 title-late | H2 submit burst | H3 barrier tail | H4 detile | H6 workers | H7 staging |
|---|---|---|---|---|---|---|
| `queue now N waiting` | 0-50 | 0-50 | hundreds→thousands | hundreds | ≈ depth | ≈ depth, flat |
| queue wait median / worst | <1 / <20 ms | <1 ms | 5-50 / 100-500 ms | 1-10 / 50 ms | 10-100 / 100s | jumps with size |
| `staging refusals` | 0 | 0 | 0 | 0 | 0 | **>0** |
| `workers busy` | <4 | <4 | ≈16 | ≈16 (with Land) | ≈16 | ≈16 |
| `Submit to status` worst | <20 ms | <20 ms | **≫ queue wait** | ≫ queue wait | ≫ queue wait | ≫ queue wait |
| preparing | <10 ms | **≥100 ms, CPU** | <10 ms | <10 ms | <10 ms | <10 ms |
| mips `reads per frame` | 1-10 over **100+ frames** | — | burst | burst | burst | burst |
| store `served / requests` | ≈1 | ≈1 | ≈1 | ≈1 | ≈1 | ≈1 (warm in every case) |

The quantitative read: a cut moving 200-600 MB in 2 s at ~55 KB/request is ~3600-10900 requests, i.e.
**900-2700 requests/s = ~7-21 per frame at 31 fps**. If `workers busy` reads 12-16 and queue waits are
tens of ms, the layer is the limit at ~16 workers × service time; if it reads 2-5 with sub-ms waits,
the title is issuing ~7-21 reads/frame and the layer has nothing to do.

### 4.3 Knob arms, only to confirm the survivor

Each arm 32 in-world samples at the cut, same spot, same store, one variable:

- `LARP_DSTORAGE_STAGING_MB=16` (floor of the clamp, `dstorage.rs:233-242`). **The sharp test is
  downward**: if 16 is no worse than 32 on p90 interval ms and on samples over 60 ms, staging is not
  binding — and we already know 128 is not (run5 vs run7). Only if `staging refusals` > 0 and 16 is
  clearly worse is H7 alive, and then 128 is the arm to run *at the cut* (run7 ran the standing spot,
  a metric that averages the cut away).
- `LARP_DSTORAGE_WORKERS=4` then `=32`. If 4 ≈ 16, workers are not the limit (H6 dead, and 16 is
  oversubscribing a 16-core box). If 32 helps, they are, and the right answer is more workers or less
  work per byte (H4).
- Not `LARP_PIPELINE_*` (irrelevant here: 0 drops, 0 pipelines being made throughout run9's in-world
  windows). Not `LARP_DSTORAGE_CACHE_CHECK=1` in a timing arm — it decodes every hit again by design
  (`store.rs:39-45`).

### 4.4 What would overturn this document's ranking

`workers busy ≥ 12` in three consecutive cut windows **and** queue-wait median ≥ 10 ms in them →
the layer is the limit and H1 falls to third. Conversely `queue now 0 waiting` with sub-ms waits in
≥3 windows while textures are still arriving → H1 stands and the only remaining lever is a code
change on the drain/barrier (§6), worth one frame, not one second.

---

## 5. Prefetch: what is possible, and what warming would take

**Not possible as usually meant.** The layer sees a request when the title builds it, and the title
builds all of a tick's requests in one ring walk *before* it submits (`apps/larp/src/mips.rs:611-731`);
there is no earlier sight of the next tick, and which textures the next tick wants depends on where
the camera goes. Within a tick the order is the ring's, and the layer cannot reorder it without
bypassing the title's pager enqueue — the reads go through the title's own `xmem_stream_read_to_address_q`.

What the layer already has, and why neither helps here:

1. **The decoded store** — cross-run warmth of the *decode* only. 7976 entries, +12 in the last run:
   converged. It saves CPU, not a single byte of I/O, and its hits read *more* bytes than decoding
   would (decoded ≈ 1.5-2× the compressed source).
2. **The kept-texture store** — within-run warmth of the whole texture by content name: a repeat
   residency of the same (mip file, texinfo, first level) does no read, no detile, no upload, no card
   copy (`mips.rs:115-135`, `wants_reads` at `705-707`). This is the only true prefetch-like win the
   layer gets, and at a *first* cut it is by definition empty.

What warming the store would take, cheapest first:

- **Replay the cut once** — already done, five times over. The growth curve (headline 2) says the
  store is saturated for the prologue; more replays buy +12 entries. Free, and no longer useful.
- **Warm the page cache, not the store**: on `open_file` (`dstorage.rs:130-163`), a
  `posix_fadvise(POSIX_FADV_WILLNEED)` or a background sequential read of the archive the title just
  opened. Correct by construction (a newly opened archive is nearly always read next), zero decode,
  and it can only help the *first* pass of a cut. Risk: it competes for I/O with the real requests
  exactly when they are urgent; it needs a bandwidth cap or a lower-priority thread to be safe.
- **Offline seeding from a captured manifest**: a request's store key is
  `(file path hash, size, mtime, offset, source_size, intermediate_size, destination_size,
  decoding bits)` (`store.rs:411-429`). None of that is derivable from the archive alone — but it is
  all *observable* in a run. A trace capture of one cut plus a small tool that replays those keys
  through `bcpack::decode` into `data.bin` would let the store be warmed without the title. That is
  the only way to warm assets a run does not reach. Effort: a capture mode (~30 lines in
  `execute`) plus a seeder (~200). Risk: low (the writer's CRC and identity already guard the store
  against a bad seeder), pay-off bounded by "the decode was never the bottleneck" — which is what
  §4 will most likely show.
- **Prefetch the mip levels the title will ask for next** — not available (above), and the layer
  cannot know a `wanted` count before the title sets one.

---

## 6. Improvement options, knob and code, with risk

Ordered by expected gain per unit of risk, given the ranking in §2.

| Option | Kind | Expected | Risk |
|---|---|---|---|
| Measure first: diagnostics build + `Phase::Land` + oldest-unstarted age (§3) | code, ~25 lines | decides H1..H7 in one run | none (diagnostics only) |
| `LARP_DSTORAGE_WORKERS` 16 → 8 | knob | if workers oversubscribe a 16-core box (8 recording + 12 pipeline threads already), less contention on the title's frame; possibly *negative* if decode is the limit | one A/B run; reversible |
| Longest-first within a batch's start order (LPT instead of FIFO per lane) | code, ~20 lines in `Lanes::start` | directly cuts the batch tail (§1.3) — the metric the title waits on | departs from the console's start order; can starve a lane's small requests behind a big one; must stay inside the priority classes |
| Skip to a lane whose front request fits, instead of idling the whole pool | code, ~25 lines in `start()` | removes the head-of-line mode of §1.2; only pays if `staging refusals` > 0 | breaks the WRR byte fairness between lanes; the console's staging is a hardware buffer, not a scheduler rule |
| Drain uploads immediately on the copy thread when a change completes and nothing is in flight | code, ~40 lines | removes up to one frame of drain latency per change | ordering: uploads must stay ahead of the lists that can read the texture (`mips.rs:66-84`); a premature drain needs its own fence |
| Detile on a thread of its own, not the worker | code, moderate | frees the worker to read while detiling; more parallel detile | the status entry must still come after the detile (`dstorage.rs:506-518`), so it does **not** shorten the batch wait — only throughput, which §4 will probably show is not the limit. High effort, low expected gain. |
| Detile into the texture with a compute shader | code, large | removes the CPU's second pass (`mips.rs:56-58`) | big; needs a layout-correct GPU detile per class layout; regression surface across every streamed texture |
| `LARP_DSTORAGE_STAGING_MB` 32 → 64/128 | knob | **nothing observed** (run5 vs run7) | more memory held; do not |
| Store hits for zlib-only requests | code | would *add* I/O (the store refuses them for this reason, `store.rs:437-440`) | do not |
| Run cold to test whether the store is a tax | move `cache/dstorage` aside (a different identity discards it, `store.rs:236-253`) | if hits read ~2× the bytes and decode is cheap, cold is faster | no cap knob can do this — `LARP_DSTORAGE_CACHE_GB` gates writing, not serving (`store.rs:335-344`); re-warming costs ~4 runs; `store` phase vs `unpack` phase per request answers it in one diagnostics run without this arm |

The one structural change that would matter most is not on this list: **the batch barrier is the
title's**. As long as it waits for the last of 4095 requests, every improvement the layer makes is
worth at most one batch's tail. Cutting that tail (LPT, no head-of-line refusal, cheap detile) is
where the layer's remaining leverage is; the seconds belong to H1.

---

## 7. What would change this analysis

- A diagnostics run showing `workers busy ≥ 12` and 10-100 ms queue waits through the cut (§4.4).
- `staging refusals` > 0 with large destination sizes in the histogram — the head-of-line mode of
  §1.2 is then live and `STAGING_MB` becomes a real knob again.
- `kept mip textures … dropped for the limit` > 0 at the cut — H5 climbs above H3.
- Requests whose `source_size` is a large fraction of the batch, in which case the tail is
  request-shaped rather than count-shaped and `WORKERS` matters more than §1.1 suggests.
