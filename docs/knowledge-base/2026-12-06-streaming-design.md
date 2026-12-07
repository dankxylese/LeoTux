# Texture arrival at repeated scene cuts — the smallest safe lever

Date: 2026-12-06 · Tree: LeoTux (read-only; nothing here was run, no game launched)
Reads with: [`2026-12-06-streaming-limit.md`](2026-12-06-streaming-limit.md) (the analysis that named
the limits — its ranking is used here, its arithmetic corrected in §1.6), and
[`2026-12-06-preparing-spike.md`](2026-12-06-preparing-spike.md) §6 (what may leave the submit thread).
Code read for this note: `crates/larp-hle/src/modules/dstorage.rs` and `dstorage/{store,stats,
destinations}.rs`, `crates/larp-gpu/src/mips.rs` (landed / detile / the kept store),
`crates/larp-gpu/src/host.rs` `texture_send`/`texture_drain`, `apps/larp/src/mips.rs`
(`residency_update`, `commit_levels`), `linux/run.sh`. The `run-dirs/` logs the analysis cites are not
in this tree at write time, so every number quoted is from that document or `performance.jsonl`;
everything else is code.

---

## 0. Headline

1. **No option in the brief's (a)–(d) can win the seconds.** The path a texture takes inside the layer
   costs at most *one batch makespan plus the drain* — 40-250 ms of service at 4,095 requests on the
   effective 10-worker pool, plus 1-2 frames (§2). The symptom is 1-3 s. The gap is the title's own
   schedule: which `wanted` count it asks for and when (`apps/larp/src/mips.rs:611-731`).
2. **The one layer mechanism aimed exactly at *repeated* cuts is the kept-texture store**, and it is the
   only one that can remove a read, a detile, an upload and a card copy *per texture* instead of
   milliseconds per batch: `mips.rs:569-606` (`open_change` → `Store::find`), skipped at the front end
   by `wants_reads` (`mips.rs:705-710`). Its signals already exist in the diagnostics line
   (`mips.rs:2687-2708`): `from a kept one`, `reads not made`, `dropped for the limit`, `now K kept
   textures`. It has never printed at a cut.
3. **Ruled out on code evidence, not taste:** (a) extending the store to zlib — the store's key already
   distinguishes kinds, so the change is ~6 lines, but every hit then reads *decoded* bytes (≥ the
   source) plus a CRC where inflate would have read less, which is precisely why the gate exists
   (`store.rs:437-440`), and the store has **no eviction** (§1.2) so new classes only consume the cap;
   (b) detile off the completion path — detile is already on 10 parallel workers, already off the
   submit thread, and the status entry *must* follow it by construction (`mips.rs:1110-1127`'s
   `c.open -= 1` → `advance` → `Shows`), so a detile pool changes neither total work nor the barrier;
   (c) worker scheduling — the title's reads are one lane at one priority, so WRR never chooses
   between anything, and reordering for the tail (LPT) trades a bounded makespan win against the
   overlap ordering `cover()`/`twice` assumes (`mips.rs:1013-1024`); (d) is largely true, and §4 is
   the run that proves it.
4. **Ranked:** R0 measure (two ~10-line counters) · R1 kept-store retention at repeats (if
   `dropped for the limit` > 0) · R2 `LARP_DSTORAGE_WORKERS` (a launcher default, 10 → 16) · R3
   staging head-of-line skip in `Lanes::start` (only if `staging refusals` > 0) · R4 LPT (only if the
   size histogram is heavy-tailed) · R5 drain a frame earlier (bounded, ordering risk) · R6 the store
   beyond BCPack (no) · R7 a detile pool (no) · R8 the honest case (title-late: nothing here to do).
5. **Recommendation (§5):** ship R0, run it once at the prologue cut, and let its numbers pick between
   R1 (my expectation) and R2/R3 (the layer-bound branch). Do not build R4–R7.

---

## 1. The mechanism, and what bounds each stage

A request: `enqueue_request` (`dstorage.rs:779-788`, on the title's thread, which also asks
`mips::destination` for the destination's memory) → `queue()` (`835-868`, blocks only when the lane is
full) → the title's `Submit` (`870-882`) moves the whole lane's commands into `reads` with **one shared
`Stamp`** (`595-605`) → `Lanes::start` (`530-560`) picks a class, a lane, and that lane's **front**
request, if staging allows → worker: `execute` (`910-1012`) reads, decodes or serves from the store,
writes the destination → `landed` (`mips.rs:979-1128`, still on the worker: detile, upload queued,
change advanced) → `stats::finished` → `Lanes::finish` (`562-571`) → `Lane::flush` (`632-650`) writes
the single status entry → the title's `Sleep(1)` poll sees it (`311-325`) → the **next** submission's
`texture_send` sends the uploads (`host.rs:7072-7105`, `7108-7188`).

### 1.1 One buffer per read, one detile per buffer, before the status

`read_into` gives **every read its own** heap buffer (`mips.rs:782-790`, `Memory::zeroed`), so a
buffer completes on the worker that lands that read's last byte and is detiled there
(`mips.rs:1025-1027` → `1074-1087`). The status entry is written only after `finish()`, i.e. after the
detile. That order is not an accident of the current code: `landed` decrements the open change
(`1125`), `advance` (`1406-1413`) completes it into a `Shows` op (`Op`, `521-532`), and the title,
having seen the status, writes views that must already name resident levels. **Status after detile is
a contract**, and it is why (b) cannot shorten the batch.

What it costs is unmeasured in every existing run: the detile runs with no `Phase` open
(`stats.rs:139-144`; the stretch from end-of-`Write` to `finished` is charged to nothing), so
`workers busy` understates occupancy by exactly the detile time.

### 1.2 The store, precisely

- **Keys on** `Key::of` (`store.rs:411-429`): file path hash + file size + mtime, offset,
  `source_size`, `intermediate_size` (only when zlib), `destination_size`, and the decoding bits.
  Kinds are already distinguished by the key — a zlib-only entry would not collide with a BCPack one.
- **Costs** one data record (`RECORD_HEAD` 56 B + path, then the decoded bytes) and one 60 B index
  record (`47-60`). Mean entry = 839 MB / 7,976 = **105 KB**, matching the analysis's per-request
  figure.
- **Cap and eviction:** appended until `LARP_DSTORAGE_CACHE_GB` (64 GB here, `linux/run.sh:211`;
  the code default is 256 GB, `store.rs:60`), then `FULL` is set **for the run** and nothing more is
  stored (`335-344`); `FULL` is never cleared. There is **no LRU and no eviction** anywhere in the
  file. Serving is unaffected by the cap (`494-524`).
- **Staleness:** impossible by construction short of a same-size-same-mtime rewrite (size and mtime
  are in the key), and a bad record is caught by the CRC and dropped (`528-554`, `515-522`).
- **Gate:** `wanted()` returns `None` unless `BCPACK` is set (`441-444`), with the reason in the doc
  comment at `437-440`.

### 1.3 The drain is one frame behind

`landed` queues `Op::Upload` when the detile finishes (`mips.rs:1113-1115`); `take()` is called only
from the next submission's `texture_send` (`host.rs:7077-7079`). So the last thing between a landed
texture and a visible one is one submission — unless the worker's `Op` lands after that submission's
drain, in which case it is two.

### 1.4 The kept store: the only repeated-cut mechanism

A texture is named by `(mip file path hash, texinfo index, first title level)` (`mips.rs:332-339`).
Found at `open_change` (`569-606`), the change makes **no read, no detile, no upload, no card copy**
and completes when issued (`wants_reads` at `705-710` makes the front end skip the read entirely;
`not_read` at `714-717` counts the bytes saved). Kept side = textures with no user, LRU by "least
recently kept", dropped when the card budget asks for free space (`1669-1702`, `1706-1716`).

Two consequences that matter for a *repeated* cut:

- The `first` level is **part of the name**, so a texture kept at `first=0` is not found when the same
  texture is later asked for at `first=3`. A repeat is only a hit if the title asks for the same level
  set again — exactly the "cut back to the scene we just left" case, and exactly not the within-scene
  LOD ramp.
- If the budget drops it in between, the second visit re-reads everything and the store's own line says
  so (`dropped for the limit N (M MB)`, `2689`).

### 1.5 What the title actually asks for

`residency_update` (`apps/larp/src/mips.rs:611-731`) walks the job's ring for *this* tick only and
issues, per entry, one read for a whole set or one per new level-slice (`commit_levels`, `769-855`).
`entry.wanted()` is the LOD count **the title** chose; nothing in the layer can raise it, and the layer
never sees a job before the tick that runs it.

### 1.6 Correction: the effective knobs are the launcher's, not the defaults

`linux/run.sh` exports `LARP_DSTORAGE_WORKERS=$((nproc*2/3))` clamped 4..16 (`179-181`, `209`),
`LARP_DSTORAGE_STAGING_MB=128` (`210`) and `LARP_DSTORAGE_CACHE_GB=64` (`211`). run9's store line
reports `cap_gb=64`, i.e. the launcher's default was in effect, so the same launch almost certainly had
**10 workers** (nproc = 16) and **128 MiB** staging, not the 16 workers the analysis assumes from
`available_parallelism()` (`dstorage.rs:449-455`). Two things follow:

- A 4,095-request batch on 10 workers at the analysis's 0.1-0.6 ms/request is **41-246 ms of pure
  service** before the barrier — the right order to explain the one 250.4 ms "preparing" sample, and
  the reason R2/R3 are worth one arm each.
- `run5` (32 MiB) was an explicit override of a 128 MiB default, which is consistent with run7 being
  "the only change".

The `dstorage: workers N` and `staging buffer size` lines that would settle the worker count are
`debug` (`dstorage.rs:464`, `247`) and have never printed. They print in the first diagnostics run.

---

## 2. The ceiling: what any layer change can win

At a cut the title submits ≤4,095 requests, polls **one** status entry, and fills the next batch only
after it completes (`811-834`). So the layer's own contribution to "time until the last texture of a
batch is visible" is

`E[batch] + drain ≈ (N / workers) · service + tail + 1-2 frames`

With N = 4,095, workers = 10, service 0.1-0.6 ms: **41-246 ms**, plus a tail bounded by the largest
single request (a 4-16 MiB read at 200-500 MB/s = 8-80 ms) and one to two frames of drain (33-66 ms).
Call it **0.1-0.3 s per batch, ~2 frames of drain, and no more than that** — against a 1-3 s symptom.

That ceiling is the whole argument for the ranking: every option that only touches dstorage is worth
tens of milliseconds, and only the kept store can take *whole textures* out of a repeat.

---

## 3. Options, ranked, with what each touches and what it risks

### R0 — Measure the two blind spots (do this first, ~20 lines, no behaviour change)

| What | Where | Lines |
|---|---|---|
| `Phase::Land`, wrapping `landed()` | `stats.rs:14-26` (enum + `PHASES` 5→6, `90`), the format string at `296-300`, and `dstorage.rs:513-515` (`stats::timed(Phase::Land, \|\| …)`) | ~11 |
| age of the oldest unstarted request: one `AtomicU64` max, set in `Lanes::start` when a request is taken (`530-560`), printed on the waits line (`stats.rs:302-309`) | `dstorage.rs` + `stats.rs` | ~9 |

Neither changes behaviour, neither touches the store's identity (it hashes `FORMAT` + the BCPack
decoder + the BC7 switch, `store.rs:169-179`), so the 7,976-entry store survives the instrumented
build — the run is comparable with run9 on every number that matters.

`Phase::Land` also fixes the accounting error the analysis flagged: today detile is charged to no
phase, so `workers busy` reads low exactly when detile owns the pool.

### R1 — The kept store's retention at repeats (rank 1 for the actual symptom)

- **If** `dropped for the limit` > 0 around the cut **and** cut 2's `reads not made` is ≈0 while cut 1
  needed thousands of reads, the store is thrashing on the card budget and this is the largest
  available win: each avoided texture is a read + detile + upload + card copy.
- **Touches:** `Store::trim` (`mips.rs:1669-1702`) and `drop_oldest` (`1706-1716`); the budget itself
  is `crate::cardmem`/`crate::texheap` (`1670-1684`), not dstorage.
- **Size:** zero lines if the lever is the card budget knob (it is reported, not set, by this module —
  `figures()`/`budget`); ~30-60 lines if it is a policy change (e.g. keep a working set for the previous
  scene, or drop by "not used in the last K frames" instead of by keep-tick).
- **Risk:** memory. The module comment (`mips.rs:153-174`) records a driven run where a 15 GB limit
  emptied 3.4 GB of kept textures in six seconds with the use unchanged — the drop path has already
  bitten once. Any policy change here needs its own `dropped`/`kept` numbers compared across two runs.
- **Why it can be big where the others cannot:** it removes work *per texture*, not per batch.

### R2 — Worker count (knob only, no code)

- **Touches:** `linux/run.sh:179-181` only; the code clamp is 1..64 (`dstorage.rs:450-455`).
- **Why it is now interesting:** §1.6 — the pool is 10, not 16, while 8 recording threads and 12
  pipeline workers already share 16 hardware threads (`preparing-spike` §6's note on oversubscription).
- **Expected:** if the batch makespan is the layer's cost, 10 → 16 buys up to ~40% of it (41 → 25 ms at
  0.1 ms/request); if the box is CPU-saturated, **fewer** may be better, and 6 is the other arm.
- **Risk:** none beyond the run; reversible; already a documented knob.
- **Cost:** one A/B pair, same build, same store, same spot.

### R3 — The staging head-of-line refusal (conditional, ~25 lines)

- **Touches:** `Lanes::start` (`530-543`): today, if the chosen lane's **front** request does not fit,
  every worker stops, even when other lanes' fronts would fit; and a request larger than the buffer
  starts only when `staged == 0`.
- **Gate:** `staging refusals` (`stats.rs:201-204`) > 0 with a 4-16 MiB bucket in the size histogram.
  At 128 MiB and ~55 KB mean source (≈550 requests in flight for 10 workers) this should read 0 — which
  the same run proves.
- **Risk:** it breaks the byte fairness between lanes that WRR exists for. The console's staging is a
  hardware buffer, not a scheduling rule, so the departure is in the layer's discretion — but it is a
  departure.

### R4 — LPT within a batch (conditional, ~25 lines) — the only barrier-shortening code change

- **Touches:** `Lanes::start` (`533-544`): choose the largest `destination_size` among a bounded prefix
  of the chosen lane's `reads` instead of `pop_front`. `Lane::flush` (`632-650`) stays correct without
  change: a skipped request keeps its smaller seq in `reads`, so the status still cannot pass it.
- **Gate:** the size histogram (`stats.rs:267-272`) shows a heavy right tail. If sizes are homogeneous
  (mean 105 KB, most in 64-256 KiB) the makespan is count-shaped and LPT changes nothing.
- **Risk:** overlapping requests into one buffer are anticipated and counted (`cover`'s `twice` premise,
  `mips.rs:1013-1024`), and their result depends on write order. In practice one buffer = one read
  (§1.1), so the hazard is an anomaly path — but it is a real semantic change on a path the console
  orders, for a win that the histogram probably says is ~0.

### R5 — Drain a frame earlier (~40 lines, bounded win)

- **Touches:** `host.rs:7072-7105`/`7108-7188` plus a fence; the `Op` queue is `mips.rs:536-545`.
- **Expected:** removes up to 1-2 frames of latency per completed change — 33-66 ms, uniformly, which is
  2-5% of the symptom and the largest *unconditional* code win available.
- **Risk:** the ordering that makes a found texture safe (`mips.rs:137-151`) is exactly "uploads ahead
  of the lists that can read the texture". A premature drain needs its own fence and is the kind of
  change that produces a rare wrong-order bug. Only worth it after R1/R2/R3 are dead.

### R6 — The store beyond BCPack — **out**

The change is small (drop the `BCPACK` gate at `store.rs:442-444`; the non-BCPack path in `execute`
already flows through `wanted`/`get`/`keep` at `971-1004`, and `Key::of` keeps kinds apart, so no
`FORMAT` bump is strictly required). It is still wrong here:

1. **It adds I/O at the moment I/O is scarce.** A hit reads the *decoded* bytes (≥ the source) plus a
   CRC over them (`528-554`); inflate of the same source is the cheap stage the gate's own comment
   names. For BCPack the trade is right (decode ≫ read); for zlib it is backwards.
2. **It cannot affect textures.** Every texture request is BCPack and is already stored. The textures
   the owner watches arrive slowly either way. Whatever zlib-only traffic exists is not what pop-in is
   made of.
3. **No eviction, so it competes with what works.** `FULL` is permanent for a run (`335-344`); new
   classes only consume the 64 GB cap in arrival order. At 839 MB today this is theoretical, but the
   store's whole value is that it converged — spending cap on a class that does not pay is a
   one-way ratchet by design.
4. **Staleness:** none beyond the BCPack case (same key material, same CRC check). That is the one part
   of the brief's question whose answer is "safe", which is why the objection has to be the other three.

**Verdict: out.** Test it only as a diagnostic: `by kind:` in the same run says whether there is any
zlib-only traffic at a cut at all.

### R7 — Detile off the completion path — **out**, both variants

- **Parallel detile pool:** detile is *already* parallel (10 workers, each detiling its own read's
  buffer) and *already* off the submit thread. A separate pool re-divides the same 10 slots between
  reading and detiling; it cannot reduce total work, and it cannot shorten the barrier, because the
  status entry must still follow the last detile (`mips.rs:1110-1127`). It would only help if workers
  were idle waiting on disk while detiles queued — which the same pool already averages out.
- **Detile after the status entry:** breaks the contract in §1.1 (the title may write a view naming
  levels that are not resident, `mips.rs:896-905`'s `UNLANDED` premise is the tripwire) and, to keep it
  safe, the status would have to wait for the detile anyway — i.e. it becomes the pool above.
- **What would make it matter:** `Phase::Land` ≥ ~0.5 ms/request with `workers busy` ≈ 10 and queue
  waits ≥ 10 ms — i.e. detile as a *throughput* limit, not a barrier limit. The fix for that is
  R2 (more slots) before it is new machinery. The measurement is R0's; the machinery is not justified
  by anything we can currently see.

### R8 — The honest case: the title asked late

If the cut's windows show `queue now 0 waiting, 0 running`, queue-wait median < 1 ms, oldest-unstarted
age < 1-2 ms, and `reads into transient buffers` of 7-21 per frame over 100+ frames, then the layer was
idle for the seconds and nothing in this file is the answer. The remaining latency is then bounded by
one batch makespan plus one drain (§2), and the levers are the title's `wanted` ramp and the kept
store — not dstorage. This is the outcome I expect, and the run in §4 is designed so that it cannot be
mistaken for a layer problem.

---

## 4. The measurement: one run, cut-frozen, and the numbers to read

### 4.1 The run

- Build `--features diagnostics` (log cap rises to TRACE, default filter `info,larp=debug`,
  `larp-core/src/logging.rs:49-62`). Nothing else changed from run9: same FSR quality, FG off, cap 60,
  RT auto, same 7,976-entry store, same spot. Capture from the loading screen to ~30 s after the cut
  settles.
- Do **not** add `R5`/`R4` for this run. Add only R0's two counters, which are `diagnostics`-only and
  behaviour-free.
- Absolute times are not comparable with run9 (different build); every comparison below is either
  within-run (cut window vs steady windows) or a count, never a cross-build millisecond.
- Optional cross-check with no code at all: a `--features tracy` build with `tracy-capture -a
  127.0.0.1` already has zones for `dstorage: request`, `mips: detile a read`, `texture_send` and
  `dstorage: the title submits` (`dstorage.rs:911`, `mips.rs:1275`, `host.rs:7073`, `dstorage.rs:871`).
  Use it to confirm `Phase::Land`, not to compare runs.

### 4.2 The counters, and what each is for

| Counter (line) | Source | Settles |
|---|---|---|
| `dstorage waits: … queue now N waiting, M running … staging refusals R` | `stats.rs:302-309` | layer idle vs behind; R3's gate |
| + `oldest unstarted X ms` (R0) | new | the same, unambiguously, without relying on a window average |
| `dstorage time per request, ms by phase (workers busy on average U)` + `land` (R0) | `stats.rs:296-300`, `14-26` | R7/R2: is detile material, is the pool the limit |
| `dstorage requests, last X s: … by kind: …` | `stats.rs:257-266` | R6: is there any zlib-only traffic at a cut |
| `dstorage destination sizes: …` | `stats.rs:267-272` | R4's gate; R3's gate |
| `dstorage store (on): BCPack requests served H (MB), not found M …` | `store.rs:626-647` | whether the store is doing anything at the cut at all |
| `mip handles per frame: … reads into transient buffers R, MB; detiled D MB …` | `mips.rs:2623-2646` | the title's request rate as the layer sees it; detile amplification (D/R) |
| `kept mip textures per frame: … from a kept one, not found; reads not made X, MB; … dropped for the limit N (M MB); now K kept textures, M MB` | `mips.rs:2687-2708` | **R1, and the honest case** |
| frame line `preparing` / `copystat` per-thread split | `host.rs`, `copystat.rs:1396-1412` | the submit burst, for completeness |
| `dstorage: submit` at `LARP_LOG=larp_hle=trace` | `dstorage.rs:879` | the title's own batch cadence: `commands` = batch size, timestamps = fill intervals |

### 4.3 The comparison, in numbers

Windows: `W0` = the two 5 s in-world windows before the cut; `Wcut` = the 5 s window holding it; `W2` =
the 5 s window of the *second* visit to the same scene (the repeated cut — this is the window the whole
question is about, and the analysis's run9 numbers are all first-visit).

| Quantity | Layer idle (title-late) | Layer behind |
|---|---|---|
| `queue now N waiting` in `Wcut` | 0-50 in bursts, often `0 waiting, 0 running` | hundreds through the window |
| queue wait median / worst | < 1 / < 20 ms | 10-100 / 100-500 ms |
| `oldest unstarted` | < 2 ms | > 50 ms |
| `workers busy U` | < 4 | ≈ 10 (the pool) |
| `land` ms/request | < 0.2 | ≥ 0.5 |
| `reads into transient buffers` per frame | 7-21, sustained over 100+ frames | a short burst then 0 |
| `reads not made` in `W2` | ≥ 30-50% of `Wcut`'s read count **if retention holds**; 0 with `dropped for the limit` > 0 **if it thrashes** | — |

**The decisive number for "can the layer win the seconds":** if `U ≤ 4` and queue-wait median < 1 ms
across the cut's windows, the pool was idle for ≥ 60% of the cut and no dstorage change can return more
than §2's ceiling (~0.1-0.3 s per batch, ≤ 2 frames of drain). If `U ≈ 10` with waits of tens of ms, the
layer *is* the throughput limit at 10 workers and R2 is the first arm.

### 4.4 The metric the fix has to move (define it once, use it for every arm)

`T_arrive(cut)` = frames from the cut's first in-world frame to the first frame after which
`reads into transient buffers` (the per-frame mips line) has stayed below `max(2, 10% of the cut's
peak)` for three consecutive frames. It is computable from the diagnostics log alone, it needs no new
code, and it is the number the owner's symptom is measured in (run9's pop-in was ~2 s ≈ 60 frames).

Acceptance for whichever fix survives:

- **R1:** `T_arrive` at `W2` ≤ half its value in the same run's first visit; `dropped for the limit` = 0
  in `W1`/`W2`; `reads not made` ≥ 30% of the first visit's read count; and the kept store's `MB`
  fits under the card's reported target with the budget line's reserve still positive. If instead
  `reads not made` = 0 with `not found` high and drops 0, the names differ (the LOD ramp asks for
  another `first`) and the store cannot help — that is a title-side answer, not a regression.
- **R2:** `Wcut`'s `T_arrive` and the worst frame over 60 ms in the cut's windows, 10 vs 16 vs 6
  workers, same build, same store, same spot. Keep the winner only if the difference exceeds the
  window-to-window spread of two identical repeats (run a control pair first; the analysis's run5/run7
  pair shows ~1 ms of interval-mean drift, so a 10% band is not noise at the frame level but is at the
  interval level).
- **R3:** only meaningful if the control run shows `staging refusals` > 0; then the same `T_arrive`
  plus `refusals` = 0.

---

## 5. Recommendation, and the fallback

**Do R0 now (≈20 lines, diagnostics-only), then one cut-frozen run.** That run answers the whole
question at once, and it is the only thing in this document that is currently worth spending a game
launch on.

**Expect the run to say the layer was idle** (`U < 4`, sub-millisecond waits, 7-21 reads/frame over a
hundred frames). In that case the honest, smallest, safest change that measurably shortens texture
arrival **at repeated cuts** is **R1 — keep the previous scene**: let the kept-texture store retain the
level sets of the scene just left, and read `reads not made` at the second visit to prove it. It is the
only mechanism in the layer that removes whole textures' work from a repeat, it is measured by lines
that already exist, and its risk (card memory) is visible in the same line's budget figures. Everything
else in dstorage is worth tens of milliseconds and should be left alone.

**Fallback if the run says the layer was behind** (`U ≈ 10`, waits of tens of ms): R2 first
(`LARP_DSTORAGE_WORKERS` 10 → 16, then 6, no code at all), then R3 only if `staging refusals` > 0, then
R4 only if the size histogram is heavy-tailed. A detile pool (R7) and a zlib store (R6) stay out either
way: the first cannot shorten the barrier by construction, and the second adds I/O where the cheap stage
already runs.

**One line:** measure `Phase::Land` + oldest-unstarted in one diagnostics run; do not extend the store
or move detile — at repeated cuts the only lever that removes whole textures is the kept-texture store's
retention, and everything in dstorage is bounded by one batch and one drain.

---

## 6. What would overturn this

- `workers busy ≥ 8` with queue-wait median ≥ 10 ms through three consecutive cut windows → the layer is
  the throughput limit and R2/R3 climb above R1. (§2's ceiling stops applying; the batch makespan is then
  the thing to cut, and R4's gate becomes the size histogram.)
- `land` ≥ 1 ms/request **and** `detiled` MB/frame ≥ the read MB/frame → detile is doing a second full
  pass over every streamed byte; R7's throughput argument comes alive, but R2 (more slots) is still the
  cheaper first test.
- `dropped for the limit` = 0 and `reads not made` = 0 at the second visit with `from a shown texture`
  high → the textures never left the card at all, the repeat was already free, and the pop-in is purely
  the title's LOD ramp: nothing in this file applies, and the next document should be about `wanted`.
- `by kind:` showing a large zlib share **whose destination sizes are in the MiB range** at a cut →
  re-open R6, because then the decode of those requests is real work and its cache would pay. (Not
  expected: the texture path is BCPack through and through.)
- A `dstorage: workers` line in the first diagnostics run contradicting §1.6 (e.g. 16 workers because
  the run did not come through `linux/run.sh`) → the makespan arithmetic in §2 and §1.6 moves by 60%,
  but the ranking does not: it only makes R2 less attractive and R3/R4 more so.

## 6. The run (2026-12-06, run12)

One diagnostics build (`Phase::Land`, oldest unstarted) at the same save, driving into the prologue
cut. The build is roughly twice as slow (15-16 fps against ~30): the stats code takes a lock per
request. The numbers, from the windows around and after the cut:

- **The pool is idle**: `workers busy on average 0.08-0.38` of 10, `queue now 0 waiting, 0 running`,
  `staging refusals 0`, in-queue wait median 0.20 ms, worst 13.6 ms, `oldest unstarted 13.6 ms`.
- **The kept store already holds the cut**: `reads not made 1.22` a frame (0.13 MB), `from a kept
  one 1.39`, `dropped for the limit 0.00`, 18,720 kept textures / 1,833.9 MB.
- **The card is at its budget**: 13,981 MB in use against a target of 13,556 MB (budget 14,460, the
  reserve 903), host heaps 4,160 MB with 1,328 MB asked free.
- Per request (decoded, 617 in the window): read 0.39 ms, inflate 0.18, land 0.03; from the store
  (77): store 0.57, land 0.02.

So at this cut **R1, R2 and R3 are not indicated**: the store is not thrashing, the workers are not
the limit, staging never refuses. The layer's path is idle while the title waits — R8, with the
addition this run found: the card is at its texture budget, which is what its streamer/LOD ramp is
working against. The levers left are the title's own texture settings, the layer's texture-drop
(`cardmem`, coarser for headroom), or less VRAM pressure (output size, RT) — not dstorage.
