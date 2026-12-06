# S2 — Pipeline coverage: which prologue pipelines the menu precompile misses

Date: 2026-12-06 · Tree: LeoTux master `1b2ff042` (read-only; nothing here was run)
Evidence: source `crates/larp-gpu/src/pipeline/{make,created,blobs,host}.rs`, `pipeline.rs`,
`draw.rs`; logs `run-dirs/leotux-larp/run{1..7}/run*.log`; cache
`run-dirs/cnf-comparison/home/cache/pipelines/`; the box's `~/.cache/mesa_shader_cache`.

---

## 0. Headline

1. **Nothing the title creates is missing from the list.** The list holds 88,528 records
   (56,035 vertex+pixel, 25,171 mesh+pixel, 4,587 mesh-only, 2,682 compute, 53 vertex-only), all
   with shaders in the store (`without_a_stored_shader=0` in runs 1-7), and every listed pipeline
   finds a blob: `created_without_blob=0` in runs 3-7.
2. **What the menu "precompiles" is blobs, not pipelines.** Of 88,527 listed + 190 quad variants in
   run5, **2,687 were created (the 2,682 compute, kept) and 86,027 were passed over** after one
   `stat()` each — the graphics host pipelines are released the moment they are made
   (`make.rs:154-191`, by design: 11.7 GB otherwise). Every graphics pipeline is therefore created
   **again, from its blob, on the title's thread, at its first draw** (`make.rs:331-363` →
   `claim`/`make_here` → `blobs::pipeline`).
3. **The second batch is fully covered in these runs.** `queued_at_its_start=0 ms=0` at the phase
   build in runs 2-7; run1, whose list predated it, shows the mechanism plainly:
   `queued_at_its_start=1387 ms=1163`.
4. **Each run's largest in-world frame is its first in-world interval** — run3 6,109.9 ms,
   run4 978.3, run5 738.9, run6 367.2, run7 1,107.7 — the one exception being run6's second spike
   (474.6 ms) in its last interval, at a new view. (run4's 978 ms frame draws 191 draws: almost
   nothing but first uses.) In-world, `dropped per frame … (0 being made)` in every interval of
   runs 3-7 except **one** drop in run6 (19:43:38), which is exactly what
   `LARP_PIPELINE_WAIT_MS=8` does when a first use needs more than 8 ms.
5. **So S2 is not a lookup bug; it is a cost that was moved, not removed.** The residual
   "first use still stalls" is (a) the per-first-draw blob create, summed over the first frame's
   new pipelines, plus (b) a handful of pipelines that are genuinely absent at their first draw
   each run: quad-mask variants not yet in `quad-pipelines.txt` (+6/+5/+4/+1/+3 per run; 196 now),
   and the +1..+3 creations per run that the list does not name.
6. **run3's 6.11 s is not a pipeline event by the log evidence**, but run3's 0.70-0.75 s cluster at
   18:05:42-58 coincides with ~5,777 Mesa shader-cache writes at 18:05:45-56 — a bulk driver
   compile. That one observation is the only thing pointing at driver-side compilation, and it has
   a confounder (§3, H2).

---

## 1. The mechanism, with timings

### 1.1 Three files and one thread

`created-pipelines.bin` (tag `VICPSOS1`, one record per creation: stages + container hashes + the
stream's subobjects), `created-shaders.bin` (the containers), `quad-pipelines.txt` (keys a draw
asked a quad-mask variant of) — `created.rs:55-62`. Every title creation is noted from
`hand_out` (`pipeline.rs:744`), keyed by `key_of(shaders, graphics state)` (`make.rs:239-247`,
`created.rs:512-516`), and only written by whoever saves: the blobs writer at most every 20 s from
the 1 Hz sweep (`blobs::save_soon`, `blobs.rs:769-783`) and at the end (`blobs.rs:787-793`).
The first save parses the 54.6 MB list and hashes the 197 MB container file on the writer thread
(`created.rs:220-237`, `created.rs:388-420`).

### 1.2 The menu hold: creations, not draws

- The title's **first creation** starts the hold: `created()` → `Once` → `listed()`
  (`make.rs:858-865`, `make.rs:878-920`). `listed()` sets `HOLD=true`, then on its own thread
  reads the list + containers (measured 2.1-3.1 s of CPU for 197 MB, `ms=` field of the
  `those of the title's creations … are queued` line), builds a `Pending` per record, and queues
  each — plus one quad variant per key found in `quad-pipelines.txt` (`make.rs:900-903`).
- While `HOLD`, `gameinput` swallows input (`larp-hle/src/modules/gameinput.rs:790`). The hold
  ends when the queue has been empty for `HOLD_EMPTY = 3 s` **and** the list is fully queued
  (`make.rs:941`, `make.rs:1010-1024`), which prints
  `pipelines: every queued one is made, the title gets its input`.
- Each listed pipeline is made by a worker through `Pending::make`: if nothing has asked for it and
  it is not a compute pipeline, `blobs::unless_on_disk(warming=true, …)` checks the blob and, if it
  is there, **aborts the creation** — `PASSED_OVER` (`blobs.rs:549-553`) — and the `Pending` is
  marked `warmed`, `queue_state = NOT_QUEUED` and dropped (`make.rs:154-173`). If it had to be
  made, it is dropped again right after its blob is written (`make.rs:184-191`, `RELEASED`).
  Only compute pipelines are kept (`make.rs:26-30`, `KEPT_COMPUTE`).

**Consequence, and the whole of S2's "why does first use still stall":** after the hold the layer
holds a host pipeline for the ~2,687 compute pipelines and for whatever a draw has asked for; for
~85,800 graphics pipelines it holds a *blob*, and the first draw with one creates it — blob read
(`blobs.rs:430-451`), then `vkCreateGraphicsPipelines` from `D3D12_CACHED_PIPELINE_STATE`
(`blobs.rs:556-576`) — on the title's thread, inside the frame (`make.rs:504-508`, `make.rs:700-720`).
That is by design and documented (`make.rs:16-24`); S2 should stop treating it as a miss.

Measured hold: run5 19:31:25.34 → 19:31:48.96 = **23.6 s** for 88,720 made; run4 attempt 1
18:20:42.92 → 18:21:15.70 = **32.8 s** for 88,715; run1 14:48:44.39 → 14:52:59.95 = **255 s**,
with 82 of them having no blob and being compiled (the drain alone would be ~30 s). Drain rate from
the frame line's `(N being made)`
in the attempt-1 log: 85,332 → 61,534 → 30,515 → 23,923 → 12,864 → 0 in 27 s ≈ 3,100/s, i.e. a
`stat()` every ~2.5 ms per worker, not a compile.

### 1.3 The second batch and the 23 s

The title creates its second batch (~23,500, 21,984 with a mesh stage) in the constructors of
`frame_render_phases_create`, then calls `wait_until_all_made` at the end of that routine
(`make.rs:947-973`). Here each creation returns at once, so the title's own wait is over
immediately and it spends ~20 s building phases and loading before the world's first frame —
which is why the batch is created ~23 s before the world in a run whose list is cold. In our runs:

| run | hold ends | phases built | first in-world interval | `queued_at_its_start` |
|---|---|---|---|---|
| run1 | 14:52:59.95 | 14:54:01.76 | — | **1,387 / 1,163 ms** |
| run2 | 16:36:08.33 | 16:37:58.97 | — | 0 / 0 |
| run3 | 18:01:43.33 | 18:02:14.42 | 18:03:03 | 0 / 0 |
| run4 | 19:23:50.48 | 19:24:19.65 | 19:25:0x | 0 / 0 |
| run5 | 19:31:48.96 | 19:32:09.31 | 19:32:19.62 | 0 / 0 |
| run6 | 19:43:00.02 | 19:43:22.64 | 19:43:33 | 0 / 0 |
| run7 | 19:49:12.03 | 19:49:39.49 | 19:49:56 | 0 / 0 |

### 1.4 First use after the hold

`ready()` on the first ask (`asked == MAX`) does three things (`make.rs:331-363`): if it is a quad
variant it **notes the base key for the next run** (`created::note_quad`, `created.rs:187-196`);
it queues the pipeline as `REQUESTED`; and it waits — `LARP_PIPELINE_WAIT_MS` budgeted wait if
set, else `waits_for_all()` (on for this build) → `wait_for`, unbounded, which `claim`s the
pipeline and makes it on the title's thread. A missing pipeline is therefore a **frame-length
stall, not a drop** — the `dropped per frame: 0 without a host pipeline` counter cannot see it.
Quad variants are asked only from `State::quad_pipeline` when the draw's quad sample mask leaves
pixels out (`draw.rs:2326-2345`), and when the variant is not ready the draw is recorded with the
whole pipeline instead (`draw.rs:2341-2350`) — so a quad miss costs a wait, not a drop.

---

## 2. What the logs show was compiled when

Only INFO is compiled into a release build (`larp-core/src/logging.rs:49-60`, `CAP = INFO`), so
every `tracing::debug!` counter — `host pipelines: all made` (`make.rs:1449`), the wait-episode
lines (`make.rs:550`, `make.rs:582`), `pipeline creations: listed for the next start`
(`blobs.rs:239`), the blobs counts (`blobs.rs:815`) — is **absent from all seven logs**. There are
no per-second compile lines and no per-pipeline timings at INFO; the only pipeline signal in a
frame line is `(N being made)` (`host.rs:13135-13141`), sampled once per 5 s.

What the INFO lines do say, per run:

| run | listed | quads | made | loaded_with_blob | skipped_with_blob | **compiled** |
|---|---|---|---|---|---|---|
| run1 | 83,522 | 175 | 83,698 | 2,603 | 81,003 | **82** |
| run2 | 88,526 | 181 | 88,710 | 2,684 | 86,017 | **1** |
| run3 | 88,526 | 181 | 88,708 | 2,687 | 86,015 | **0** |
| run4 | 88,526 | 186 | 88,715 | 2,687 | 86,022 | **0** |
| run5 | 88,527 | 190 | 88,720 | 2,687 | 86,027 | **0** |
| run6 | 88,527 | 191 | 88,721 | 2,687 | 86,028 | **0** |
| run7 | 88,528 | 194 | 88,725 | 2,687 | 86,032 | **0** |

- `made − (listed + quads)` = **+1, +3, +1, +3, +3, +3, +3**: the title created a handful of
  pipelines the list did not name, each run, all of them while held (so all made at the menu).
- `loaded_with_blob = 2,687` is stable: the 2,682 compute, plus 5 graphics that a draw at the menu
  asked for (the menu's intervals show 13 draws/frame, so a handful of host pipelines are kept).
- **The precompile completed before the world in all seven runs**, with the queue empty ≥3 s before
  input and `queued_at_its_start=0` 20 s later. In run1 it did *not* complete cheaply: 82 compiles
  stretched the hold to 255 s, and 1,387 pipelines arrived after it.
- `skipped_with_blob` (86,027 in run5) is the count of graphics pipelines that exist only as blobs.
  On disk today: **76,680 blob files, 4.25 GB** — fewer than 86,027 because pipelines whose
  containers differ only in padding translate to the same blob name (`created.rs:32-34`,
  `blobs::name` `blobs.rs:364-371`).
- `without_a_stored_shader=0` in every run, and `quad-pipelines.txt` has **196** keys today
  (190 queued in run5, 194 in run7 — the last two runs added keys faster than the file was read).

In-world frames, everything ≥120 ms, from the `times between presents` companion lines:

| run | in-world intervals | ≥120 ms frames | when | draws/frame | drops | being made |
|---|---|---|---|---|---|---|
| run3 | 48 | 6,109.9 at **entry**; then 1,937/1,009/748/702/702/502/377/347/337/303 … | entry, +5 s, and 18:05:42-58 | 8,062 at entry | 0 | 0 |
| run4 | 51 | **978.3 at entry** (19:24:33, 191 draws); 389.7 (19:25:09, 557 draws); 264.2, 263.0, 206.4 | entry, then two new views | 191 | 0 | 0 |
| run5 | 50 | **738.9 at entry**; 175, 145 (mid-play) | first interval | 3,521 | 0 | 0 |
| run6 | 53 | **367.2 at entry**; **474.6 in the last interval** (19:47:57, 5,765 draws) | entry, end | 3,739 / 5,765 | 0 / 0 | 0 |
| run7 | 47 | **1,107.7 in the first in-world interval**; 160, 153 | 19:49:56 | 3,728 | 0 | 0 |

Every run's largest in-world frame is its **first in-world interval** (run6 also has one at the
end); run4, whose accounting was on, puts that frame at 978 ms with only 191 draws — a frame doing
almost nothing but creating what it draws with.

The single in-world drop in runs 3-7 is run6 at 19:43:38 (3617 draws, one draw dropped
`without a host pipeline`, 0 being made at print) — the budgeted wait ending without the pipeline
made, and `dropped_once` guarantees it can happen only once per pipeline (`make.rs:340-352`).

---

## 3. Ranked hypotheses

Ranked by how much of the residual they can account for, with what would falsify each.

### H1 — The world's first frames create hundreds of host pipelines from blobs, one by one, on the title's threads (rank 1; explains the entry tails in run5/6/7 and most of run3's)

**For.** 86,027 of 88,720 listed pipelines are blobs only after the hold (§1.2, measured). 0
compiles at the menu in runs 3-7 means every graphics pipeline drawn in the world is created
*after* the hold. The tails are exactly where this predicts: run5 738.9 ms, run6 367.2 ms, run7
1,107.7 ms — all in the first in-world interval — and run5's 779.5 ms sits in the loading dip
before it. A first in-world frame draws 3,521-8,062 draws (§2 table) with ~600 distinct pipelines
in a 150-frame interval (`cardzones` "heaviest thirty of 596/618"); a few hundred first uses in one
frame at 1-3 ms each is 0.3-1.5 s. Runs after a warm run (run5 after run4) are shorter than the first
one after the cache was filled (run3 at 8,062 draws: 6.1 s), and draw count alone scales 2.3×.
**Against.** With the same blob set, run7's entry frame is 3× run5's and 2.3× run6's, and the only
difference is the staging buffer (run7) — so part of the entry tail is not pipeline work. Nothing
in the logs times a single first use, so the split is inferred, not measured.

**Falsifier (free):** the sum over the frame of `LOADED` deltas × a per-create time. Not printed —
so: promote `create_with_blob` (already a `Timed`, `blobs.rs:501`, `blobs.rs:831`) to the info
"every queued one is made" line; if its `longest` is tens of ms the tail is volume (H1); if it is
hundreds of ms, H2.

### H2 — The blob is a hit for vkd3d-proton but not for the driver, so `create(Some(blob))` compiles in RADV (rank 2; the candidate for run3's 0.70 s cluster — it does *not* explain the 6.1 s frame)

**For.** run3, run5 have the *same binary* (`478de504…`) and the same list with
`created_without_blob=0`, yet run3's entry is 6.1 s and its play has a 0.70/0.75/0.70 s cluster at
18:05:42-58. In that window Mesa wrote **5,777** shader-cache entries (18:05:45-56, 480/s) — a bulk
driver compile. During run5/6/7's play the same cache gained ~10 entries a minute (15 at 19:31, 11
at 19:32, 8 at 19:43, 7 at 19:51, 9 at 19:52), i.e. essentially nothing compiled. So driver
compilation explains a run3-class tail and not a run5-class one, which is the direction the numbers
point.
**Against.** The 6.1 s frame itself has **one** Mesa entry in its second (18:03:01) — the 6.1 s and
the 18:05 burst are 2 minutes apart, so the 6.1 s cannot be that burst. And the box has another
Mesa-cache consumer: 7,108 entries appeared at 19:19, when no run in `run-dirs/leotux-larp` was
running. Blob creates go through `d3d12_cached_pipeline_state_validate` with a folder per host
(`blobs.rs:178-232`), so cross-version refusal should not happen — a refusal would also be counted
(`REFUSED`, `blobs.rs:526-592`) and would show as `no_entry`/`refused` in the counts line, which is
debug-only.

**Falsifier (free, no code):** run with `MESA_SHADER_CACHE_DIR` pointed at a private empty folder,
then histogram its file mtimes against the run's frame log. Zero entries in the stall second
kills H2 for that stall; a burst in it confirms H2 and names the shaders' count. Repeat with the
same private folder to see the steady state.

### H3 — Quad-mask variants that the file does not yet name are compiled at the draw, in play (rank 3; explains isolated mid-play frames with an empty queue)

**For.** A quad variant is prewarmed only if its base key is already in `quad-pipelines.txt`
(`make.rs:900-903`); otherwise it is created on the first ask in `ready` (`make.rs:337-339`,
`pipeline.rs:588-594`) and noted for the *next* run only. A new key has no record and no blob, so
it is a full translation + driver compile on a title thread — measured ceiling for graphics is
2.1 s, 90% under 0.45 s (`make.rs:690-693`). The file grows **every** run at one fixed spot:
175 → 181 → 186 → 190 → 191 → 194 (+6/+5/+4/+1/+3), 196 now. Run3's mid-play 0.70-0.75 s cluster
and run6's 367 ms entry frame have the right magnitude. A quad variant of a pipeline with no pixel
stage also depends on `quad_mask_stage` (`pipeline.rs:358-384`), which can refuse (WARN
`quad mask variant: no pixel stage made`, absent from all logs).
**Against.** No log line counts new quad keys, and the growth could be new *base* keys (each run
creates +1..+3) rather than new draw paths.

**Falsifier (free):** `wc -l quad-pipelines.txt` before and after the next run, diffed against the
run's window. That is exactly the number of quad variants compiled in play. (Counter version:
`created::NEW_QUADS`, §4.)

### H4 — Creations the list does not name, made after the hold, are waited for in full at their first draw (rank 4; small in these runs, large when the list is cold)

**For.** `made − (listed + quads)` is +1..+3 per run — those are created during the hold and made
there, so they cost nothing in-play; but run1 shows the same mechanism when the list is cold:
`queued_at_its_start=1387 ms=1163`, i.e. 1,387 pipelines arrived after the hold and the title stood
for 1.16 s at `wait_until_all_made`. A draw that asks for one of those first pays the whole make
(`make.rs:340-360`), and a compute one can be 14 s (`make.rs:690-693`).
**Against.** In runs 2-7 nothing arrives after the hold (`queued_at_its_start=0`), and the in-world
`(N being made)` is 0 in every interval — so at most a few pipelines can be in this class in play.

**Falsifier (free):** the same two numbers per run (already printed). They are +1..+3 and 0/0.

### H5 — The list is up to 20 s stale, so the last creations (and quad notes) of every run are lost and re-paid next run (rank 5; none observed)

**For.** The list and the quad file are only appended by `save_soon`, at most every 20 s
(`blobs.rs:769-783`), and at the end — which a harness kill skips. Whatever is noted in the last
20 s of a run is simply not there next time: a creation becomes a menu compile, a quad note becomes
another in-play compile.
**Against.** The list grew by 1-4 records per run (88,525 → 88,528 over runs 4-7) and the menu
compiles stayed 0, so nothing expensive was lost in these runs; the quad file, however, grew every
run, which is consistent with H5 as well as H3 and cannot be separated without a marker.

**Falsifier (free):** record the list's record count and the quad file's line count at start and
at the stop, and confirm the end path ran (`save_pipeline_cache` → `blobs::end` + `created::save`,
`pipeline.rs:987-990`, `blobs.rs:787-793`). If the deltas exceed the run's own creations,
something is being written twice.

### H6 — AMD glass prepass left out (rank 6; recorded so S2 does not absorb it)

Six pipeline keys are refused in **every** run, at the same point (just after the drain):
`c44d456e…`, `7c211406…`, `45085b01…`, `172d48ae…`, `decc0096…`, `a607c07b…`, reason
`AMD amdxc64 breakable-glass prepass crash workaround` (`make.rs:1476-1512`, hash
`cad3ecfdcdcf2a7d` in the pixel stage). These are **permanent drops**, not stalls: `left_out`
answers `None` once and the draws with them are lost every frame. They are part of the missing
coverage, not of the tail, and turning them on (`LARP_AMD_GLASS_PREPASS=1`) is a crash risk on
`amdxc64` — this box is RADV, where the workaround is not needed for the compiler but has not been
A/B'd.

### Falsified outright

- **Mesh-stage pipelines refused** — 29,758 list records carry a mesh stage and were made from
  blobs with 0 compiles; `host pipeline: none for this pipeline, the host GPU has no mesh shaders`
  (`host.rs:601-603`, `host.rs:543-552`) appears in **no** log.
- **Stored-shader gaps** — `without_a_stored_shader=0` in all seven runs.
- **The 23 s window as a miss in these runs** — `queued_at_its_start=0` in runs 2-7; only run1
  shows it, and its 1.16 s is 1/5 of run3's worst frame.
- **Drop-based misses in play** — 0 in-world drops in runs 3, 4, 5, 7; 1 in run6, caused by the
  8 ms budget, not by a missing pipeline.
- **State-less records (the plain `CreateGraphicsPipelineState` path)** — the 2,682 records with no
  stream are exactly the compute pipelines (`pipeline.rs:761-774`); every graphics pipeline came
  through the stream path with its state.

---

## 4. Measurement plan, cheapest first

### Step 0 — free, from artifacts already on disk (done here; do it per run from now on)

| check | what it falsifies | result now |
|---|---|---|
| `made − (listed + quads)` from the two INFO lines | H4's magnitude in play | +1..+3 per run |
| `queued_at_its_start` at the phase build | H4/23 s window | 0 in runs 2-7 |
| `wc -l quad-pipelines.txt` before/after a run | H3 vs H5 | 196 and rising every run |
| record count of `created-pipelines.bin` before/after | H5 | 88,526 → 88,528 over four runs |
| in-world `(N being made)` and drop counts, per interval | any sustained in-play queue | 0 everywhere but run6's one drop |
| `du`/`find` of `blobs-<host>` vs `skipped_with_blob` | blob coverage | 76,680 files vs 86,027 passed over (padding-shared names) |

### Step 1 — one variable, no code: a private Mesa shader cache

`MESA_SHADER_CACHE_DIR=<run8>/mesa-cache` (empty at start), same config, same spot, 60-90 s of
world. Afterwards: per-second mtime histogram of the folder against the frame log. This is the
only cheap way to separate "blob create is a cache hit" from "blob create compiles in RADV" (H2),
and it needs nothing from the layer.

### Step 2 — one small code change, still a comparable release build

Four additions, all INFO-level so a release run reports them (`CAP = INFO`, `logging.rs:49-53`):

1. **`blobs::COUNTS.with_blob` longest, in the hold's line.** Add
   `create_with_blob_longest_ms` (graphics and mesh) and `no_entry`, `damaged`, `refused` to the
   `pipelines: every queued one is made, the title gets its input` line — `make.rs:1014-1020`, the
   counters already exist at `blobs.rs:483-523` and `blobs.rs:797-838`. Falsifies/confirms H1 vs H2
   without a diagnostics build.
2. **`make::FIRST_USE`** — next to `KEPT`/`KEPT_MS` (`make.rs:809-812`): count, total µs, longest
   µs and count over 50 ms of *first asks*, recorded in `ready` around the first-ask branch
   (`make.rs:331-362`), split by whether the pipeline came from a blob (`LOADED` delta) or a make
   (`MADE` delta). Printed per interval in the frame line (`host.rs:13135-13145`) as
   `first uses: N, X ms, longest Y`. This is the counter that decides H1 (many small) vs H2 (few
   large) and it pins the stall to the exact frame.
3. **`blobs::SLOW_LOAD`** — in `pipeline_in` after `create(Some(&blob))` succeeds
   (`blobs.rs:556-576`): if it took over 100 ms, log once per pipeline at INFO with the label, the
   ms and the blob's bytes. Names the individual pipeline that hurts, which no existing line does.
4. **`created::NEW_QUADS`** — in `note_quad` (`created.rs:187-196`): count keys that were **not** in
   the file read at start (`created::quads()`); print with the hold's line. Separates H3 from H5
   without touching the quad file by hand.

(A fifth, only if the above is ambiguous: `created::UNMATCHED` — records whose key no creation in
the run asked for — printed with the same line; it measures list bloat from stale keys, which is
the failure mode an upgrade would hit, `created.rs:23-26`.)

### Step 3 — the single diagnostic run

Run8: steps 1 + 2, `LARP_LOG=info`, otherwise run5's configuration, stopped 90 s after the world's
first frame. It answers, in one shot:

- **the entry frame's composition**: `first uses: N, X ms, longest Y` in the interval that holds the
  tail, plus `create_with_blob` longest — H1 says N ≈ few hundred, Y ≈ few ms; H2 says N small,
  Y ≈ hundreds of ms;
- **whether anything was still being made at that frame**: the wait-episode line (`make.rs:550`)
  if it is promoted with the same change, or `KEPT`/`KEPT_MS` (`make.rs:805-806`) if the lasting
  path was taken;
- **new quad keys in that run** (`NEW_QUADS`) and thus how much of the mid-play tail is H3;
- **Mesa entries in the stall second**, which closes H2 either way;
- **whether the 1.1 s run7 tail reproduces at all** with staging back at 32 MiB — if the entry tail
  is 0.7 s with pipelines and 1.1 s with a 128 MiB staging buffer, the difference belongs to S3.

---

## 5. What in run6/run7 contradicts the pipeline hypothesis (so S3 is not crowded out)

- **run7's entry tail is the largest of the three arms (1,107.7 ms) with the *fewest* pipeline
  changes** — identical list, identical `skipped_with_blob`, and the only difference from run5 is
  `LARP_DSTORAGE_STAGING_MB=128` (`run7/conditions.md`), which is a streaming knob. run5's same
  frame was 738.9 ms. ~370 ms of run7's entry tail is therefore not pipeline work.
- **run6's worst in-world frame (474.6 ms) is in its last interval** (19:47:57, 5,765 draws/frame,
  the run's highest draw count and highest `preparing` at 20.9 ms/frame), two seconds before the
  harness closed the window — a new view or the stop, not world entry. A pipeline that had never
  been drawn would have to be a new creation, and the run's `made − (listed + quads)` is +3, all
  consistent with creations during the hold (not provable either way from INFO lines).
- **In-world `(N being made)` is 0 in all 249 in-world intervals of runs 3-7**, and in-world drops
  are 0 (run6: 1). If pipelines were the general cause of the 0.5-1.1 s frames, some interval would
  catch a queue or a drop; none does, at 5 s sampling.
- **run3's tail is a *distributed* one** (6.1 s at entry, then 1.9/1.0/0.5 s in the next 30 s,
  then a separate 0.70 s cluster 3 minutes in at 18:05:42-58), while run5's is a single entry frame.
  A single pipeline mechanism would not move a bulk compile (5,777 shaders, ~2,900 pipelines) three
  minutes into play; a streaming/asset-order mechanism would — that is the run whose 8,062-draw
  entry frame shows the world's biggest first view.
- **`preparing` rises with the tail frames** (run7 7.2 ms/frame in the entry interval, run6 20.9
  ms/frame at the end, run5 6.4 ms) — that is recording/copying, not `wait_for`, which is counted
  in no field of the frame line.

Net: the pipeline evidence is confined to (a) the first in-world frame(s), (b) one dropped draw in
run6 at entry, (c) a handful of unlisted creations and quad variants per run. Everything that moves
between arms at the same spot — run7's extra 370 ms, run6's end-of-run spike, run3's 3-minute-in
cluster — points at streaming (S3), exactly as the tracker's S1 close-out suspected.

---

## Appendix — numbers derived from the cache on disk (read-only)

- `created-pipelines.bin`: 88,528 complete records, 54,647,122 B; stages: 56,035 vertex+pixel,
  25,171 mesh+pixel, 4,587 mesh-only, 2,682 compute, 53 vertex-only; 85,846 carry stream state,
  2,682 do not (the compute ones).
- `created-shaders.bin`: 197,227,396 B (read+hashed in 2.1-3.1 s at every start, `make.rs:882-884`).
- `quad-pipelines.txt`: 196 keys, 6,468 B.
- `blobs-6ce595769368cdbe`: 76,680 files, 4.25 GB — the same host folder in runs 1-7
  (`build=cae8353ed7959c40 interface_key=ba3a5edb9559e8dc cache_uuid=073deef06a…`), so no blob was
  refused for a host change across these runs.
- `~/.cache/mesa_shader_cache`: 155,229 files, 1.1 GB; writes per minute during play: run3 5,798 at
  18:05, runs 5/6/7 ≈ 10/min; a 7,108-entry burst at 19:19 with no run in `run-dirs` (confounder,
  §3 H2).
