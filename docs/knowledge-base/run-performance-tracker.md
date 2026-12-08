# Performance tracker

Every accepted run gets one record here: the conditions, the layer's own frame split and the
verdict. The record is the evidence behind any claim in the README or the queue; a run without a
record does not count.

The machine-readable store is `docs/knowledge-base/performance.jsonl` (one JSON object a line,
appended by `scripts/larp_run.py record`); this page is its readable view. The old tree's store
(`run-dirs/performance.jsonl`, 57 records, victory-trace schema) is not extended any more.

## What a record contains

- Run name, date, base and commit, binary SHA-256, game executable BLAKE3.
- Console, output size, ray tracing, upscaler and scale, frame generation, frame cap.
- Samples: the layer counts its frame rate a second at a time and prints one line about every five
  seconds (`host.rs`, the meter's per-second bucket and its ~5 s print; the line numbers move
  between bases), so **each printed line is a mean**. How much one line covers is the base's:
  v1.1.8 prints the second it just closed (a ~1 s mean, so 87 lines cover 87 s of measurement
  inside the run's in-world span), while larpcity `3990964` prints every second since the previous
  line (a ~5 s aggregate, so 87 tip lines cover about 435 s). The record's
  `frame_line_mean_seconds` says which — the operator states it with `--frame-line-mean-seconds`
  when parsing, and the harness never infers it from the counted fields, which both eras word
  identically. It does read the two marks only a tip writes — the build banner, and the busy share
  `f9d5a35` appends to the frame line, in both wordings the layer has (`; the card about N% busy`,
  and `; the card's busy share unknown (no card clock)` where no card clock answers) — and warns on
  stderr when a log carrying either is read as a ~1 s line. The busy share is the older mark: it
  came before `3990964`'s aggregate, so a log carrying it is dated at `f9d5a35` or later and the
  warning asks the operator to check the build rather than deciding it. Records written before the
  field existed carry none, and every one of them was taken on v1.1.8's ~1 s line. The companion
  line ("times between presents over N frames ... longest") covers the whole print interval and
  carries the frame count; interval statistics are computed from it, and a record states which
  population it reports: **sample** (the printed means) or **interval** (the ~5 s between prints).
- Fps and frame ms: sample median/mean/p90/max, interval median/mean (frame-weighted), samples over
  60 ms, intervals over 60 ms, the longest single frame, and the frames actually counted. The
  preparing, copies, GPU and copy-back split and the draw count are read from the run's log: the
  harness does not parse them into the record.
- Percentiles over 87 printed samples are not percentiles over 13,595 frames; the record says
  which it is, and `frame_line_mean_seconds` says what one sample covers.
- Verdict (`valid-world-run`, `rejected-crash`, `menu-only`, ...), evidence path (log, journal),
  and what would have invalidated it.

## Acceptance

- At least 32 in-world samples for a controlled comparison — about 160 s of in-world span, of
  which ~32 s is printed sample time on a ~1 s line (the whole span on a ~5 s one) — from the
  reference spot (prologue, standing); a first look at a new base may be a shorter exploratory run
  and says so.
- Stopped, not played; the window closed by the owner counts as a stop.
- The layer's printed mean is the sample — a ~1 s mean on v1.1.8, a ~5 s aggregate from larpcity
  `3990964`, whichever `frame_line_mean_seconds` says — and the companion line's frame count and
  longest frame are the interval; both are reported because the sample hides stalls.
- Ray tracing and frame generation are stated; a number without them is not comparable.
- A run that crashes before the sample count is a rejected run, not a slow one.

## Runs on this base (larp)

### run base-645cc19-rebaseline — 2026-12-08 — warm cache, the tree's first stable frame

| | |
|---|---|
| Base | master `da272d9b`: larpcity/larp `645cc19` plus our delta and A1-A5 |
| Binary | `45bdabad…` (18,224,640 B, `-C target-cpu=x86-64-v3`) |
| Configuration | series-x, 3840×2160, the title's own upscaler, FG off, cap 60, `budget=8`, preload 8, overlay off |
| Samples | **18** in-world (gate 32 not met; the operator stopped at ~3 minutes), span 91.5 s, 3,073 frames, 0 malformed |
| Frame | sample median **30.0 ms / 33.3 fps**; interval median 30.0 ms; frame-weighted mean **29.8 ms** |
| Stutter | 0 samples over 60 ms; 0 intervals over 600 ms; worst frame **125.0 ms** |
| Shaders | zero refusals, zero `does not translate` |
| Verdict | **exploratory** — under the sample gate; warm cache, so the first in-world frame is not first-use |
| Evidence | `run-dirs/leotux-645cc19/{play-rebaseline.log,conditions-rebaseline.md}` |

With the cache warm, the worst frame fell from 319.5 ms (the cold validation run) to 125.0 ms and
the median moved 0.6 ms (30.0 against 29.4) — the entry cost is cache, not the tree. Against the
v1.1.8 reference at 1 s samples (27.4 ms) the difference is 2.6 ms and the two populations are not
the same measurement. A 32+ sample stretch is still owed for a controlled record.

### run base-645cc19-validation — 2026-12-08 — the rebased tree's first start

| | |
|---|---|
| Base | master `669b86ef`: larpcity/larp `645cc19` plus our delta |
| Binary | `c2e5ee05…` (18,171,904 B, `-C target-cpu=x86-64-v3`) |
| Configuration | series-x, 3840×2160, the title's own upscaler, FG off, cap 60, `budget=8`, preload 8, overlay off |
| Samples | **24** in-world (gate 32 not met), span 121.7 s, 4,245 frames, 0 malformed |
| Frame | sample median **29.4 ms / 34.0 fps**; interval median 29.4 ms; frame-weighted mean **28.7 ms** |
| Stutter | 0 samples over 60 ms; 0 intervals over 600 ms; worst frame **319.5 ms** |
| Shaders | replacements `usable=87 refused=0`; zero `does not translate` lines |
| Verdict | **exploratory** — cold pipeline cache, so its first in-world frames are first-use, and the frame line is a ~5 s aggregate; not comparable with the v1.1.8 ~1 s baseline |
| Evidence | `run-dirs/leotux-645cc19/{play.log,conditions.md}` |

It starts, reaches the world (draws up to 6,435) and stops cleanly (window closed). F7 reacts but
prints `off: no frame generation in this run` because the title's own upscaler leaves the layer
with no generator to offer — that is the designed answer, not a dead key; F8 and F9 both drive
the panel. A re-baseline with a warm cache and 32+ samples is the next run on this base.

*The records below it are the v1.1.8 tree's.*

### diagnostic pair run10-dip / run11-pipeline-budget — 2026-12-06 — a checkpoint freeze and its bound (not a record)

| | run10 (probe) | run11 (budget 8 ms) |
|---|---|---|
| Play | from the reference save into a further checkpoint | the same stretch |
| Worst in-run frame | **1,101.8 ms** — `stalls.log`: 1 s, `thread 732 PipelineMake … 100 ms`, the submitting thread between submissions 397 ms | **269.8 ms**, then 194.2, 140.2, 133.7, 96.8 |
| In-run windows over 600 ms | not visible to the old meter (means only) | none |
| Dropped draws | 0 | **2**, one each at a new pipeline's first use |
| Configuration | upscaler off, FG off, `LARP_STALL_S=1`, `LARP_CARD_TIMES=1` | upscaler off, FG off, `LARP_PIPELINE_WAIT_MS=8` |
| Verdict | diagnostic: a first-use pipeline compiled on a title thread, not a lock, not textures | mitigation: the same class costs at most 270 ms plus one dropped draw |

Both runs' largest windows are load, not play: 9,019 / 10,481.7 ms at world entry and 711.8 ms just
after. The meter gained the window line in this pair (commits `e2df87da`, `86a03114`): it fires on a
window whose longest frame is over 600 ms, so a dip now has a line of its own instead of vanishing
between the five-second prints.

No record is claimed for either: run10 was a probe, and run11's own conditions say it is not a
performance record (`run11/conditions.md`), with 19 in-world samples against the gate of 32.

### A/B run14-texture-full / run15-texture-1down — 2026-12-06 — texture detail against the tail

| | run14 (`texture_detail=full`) | run15 (`1 level down`) |
|---|---|---|
| Samples / in-world span | 49 / 248.6 s | 23 / 116.9 s |
| In-world draws median | 4,736 | 3,987 |
| Sample median / mean / p90 | 28.2 / 29.3 / 31.6 ms | 29.7 / 30.2 / 33.1 ms |
| Worst in-world interval | **552.8 ms**, then 368.1, 299.4 | **315.3 ms**, then 309.2, 211.4, 168.8 |
| Longest frame in the log | 721.6 ms, at 12 draws and 55.3 ms preparing | 343.6 ms, at 11 draws — both in the load, outside the in-world set |
| Intervals over 600 / 1,000 ms | 0 / 0 | 0 / 0 |

Both arms are records in `performance.jsonl`: `run14-texture-full` (49 samples, `valid-world-run`,
the draw count noted as the pair's own stretch rather than the reference's) and
`run15-texture-1down` (23, `exploratory` — under the 32-sample gate, which is why this pair reads as
suggestive).

The coarser arm's tail is about half, and its worst three intervals all sit under the finer arm's
second — but it also ran a 16% lighter scene (3,987 against 4,736 draws) and for half the time, so
this is suggestive, not conclusive. Both arms are free of intervals over 600 ms: the 8 ms pipeline
budget is doing most of that work, and the texture-detail lever only moves what is left. Default
stays `full` (sharpness) until a draw-matched pair says otherwise; `1 level down` is a reasonable
choice for VRAM headroom, not a proven fix.

### run run5-n3-reference — 2026-12-06 — the controlled reference; the stutter did not recur

| | |
|---|---|
| Base | master `1b2ff042`: v1.1.8 + `0aa793` shader + `44b6a8dd`'s `half_sum` + our keys, launcher and harness |
| Binary | `478de504c8a3c0aa7198df5d91991f27a69d8ccbff73b5192178101e4cdf0f4a` (16,253,952 B) |
| Configuration | series-x, 3840×2160, RT on, FG off, upscaler auto, cap 60, overlay off, preload 8 |
| Samples | **50** (gate 32 met), span 254.1 s of 249.1 s elapsed (gap 0.0), 9,763 frames |
| Frame | sample median **27.4 ms / 36.6 fps**; sample mean 27.2, p90 32.5, max 37.6; interval median 27.0 ms; frame-weighted mean **26.0 ms**; interval p90 30.7 |
| Stutter | **0 samples over 60 ms, 0 intervals over 60 ms**; 1 interval with a frame over 600 ms, 0 over 1,000; longest frame **738.9 ms** (a second, 779.5 ms, lies in a loading dip at 10 draws and is filtered) |
| Draws | median **3,168** (p10 1,304, p90 3,996); run3 3,066 |
| Verdict | **valid-world-run** — the reference number this base is judged against |
| Evidence | `run-dirs/leotux-larp/run5/{run5.log,summary.json,conditions.md}` |

The mean is now *below* the run3 median: 26.0 ms frame-weighted against 30.3, and the tail that
defined run3 (a 6.11 s frame, six intervals over 600 ms, six samples over 60 ms) is gone — no
sample over 60 ms at all. Run3 was the first run carrying the `half_sum` programs, with no
pipelines for them in the cache; run4 and run5 reuse the warm cache the same binary filled. That is
consistent with S1's finding below: the multi-second freezes are first use, not a lock.

### probe run4-stall-probe — 2026-12-06 — S1 diagnostics (not a record)

`LARP_STALL_S=3 LARP_CARD_TIMES=1`, same spot and configuration; 51 in-world samples, span 259.7 s,
draws median 3,148. Not quotable against run3 (the accounting is on), but: sample median 29.3 ms,
mean 28.9, p90 35.1; worst in-run frame **390 ms**; 0 samples over 60 ms. `stalls.log` holds two
notes, both at frame 281 during load — 3.06 s and 9.08 s, submitting thread between submissions,
**no thread of ours noting a wait** — and none after the world. Card split over 202 frames: GPU
21.3 ms of a 28.3 ms frame, submissions sent and not begun 3.2 ms, between lists 3.7 ms,
ExecuteCommandLists 6.06 ms, present 0.11 ms, the title's fence wait ~21 ms.

### arms run6-pipeline-wait / run7-staging-128 — 2026-12-06 — S1 isolation

| | run5 (reference) | run6 (`LARP_PIPELINE_WAIT_MS=8`) | run7 (`LARP_DSTORAGE_STAGING_MB=128`) |
|---|---|---|---|
| Samples / span | 50 / 254 s | 53 / 269 s | 47 / 239 s |
| Sample median | **27.4 ms** | 27.4 | 28.0 |
| Sample mean | 27.2 | 28.1 | 27.8 |
| Interval frame-weighted mean | **26.0** | 27.0 | 27.3 |
| Sample p90 / max | 32.5 / 37.6 | 33.6 / 53.9 | 32.3 / 38.2 |
| Samples over 60 ms | 0 | 0 | 0 |
| Worst frame | 738.9 ms | **474.6 ms** | 1,107.7 ms |
| Intervals over 600 / 1,000 ms | 1 / 0 | 0 / 0 | 1 / 1 |
| Draws median | 3,168 | 3,200 | 3,116 |

No arm beats the reference beyond the run-to-run spread (medians 27.4-28.0 across the three). The
wait budget cut the one large frame by a third and removed the >600 ms interval, at about 1 ms of
frame-weighted mean; the 128 MiB staging buffer produced the worst tail of the three. With zero
samples over 60 ms in each of three consecutive runs at this spot, the class S1 was opened for is
now rare here; what is left is a single frame in the 0.5-1.1 s range whose presence varies run to
run, which one 4-minute run per arm cannot resolve. **Defaults stay** (wait budget unset, staging
32); the budget would have to win two more alternating pairs before it is worth its mean.

### run run3-halvesum — 2026-12-06 — the masked wave-sum port; mouth correct

| | |
|---|---|
| Base | master `98fbc9ff`: v1.1.8 + `0aa793` shader + `44b6a8dd`'s `half_sum` port + our keys + N5/N6 |
| Binary | `478de504c8a3c0aa7198df5d91991f27a69d8ccbff73b5192178101e4cdf0f4a` (16,253,952 B) |
| Configuration | series-x, 3840×2160, RT on, FG off, upscaler auto, cap 60, overlay off |
| Refusals | **0** — `a26a38…` and `b22a16…` translated; `0aa793…` replaced on the wide heap |
| Samples | **48** (gate 32 met), span 248.1 s, 8,186 frames |
| Frame | sample median **27.6 ms / 36.2 fps**; sample mean 166.0 (the stalls); interval median 28.7 ms; frame-weighted mean 30.3 ms; interval p90 45.3 ms |
| Stutter | 6 samples / 4 intervals over 60 ms; 6 intervals with a frame over 600 ms, 3 over 1,000 ms; longest frame **6,109.9 ms** |
| Draws | median 3,066 (reference 3,383) |
| Verdict | **valid-world-run** — the owner reports no defects; the mouth is correct |
| Evidence | `run-dirs/leotux-larp/run3/{run3.log,summary.json,conditions.md}` |

### run run2-main-prologue — 2026-12-06 — first run with the animation shader (exploratory)

| | |
|---|---|
| Base | master `5e8833d4`: larp v1.1.8 + `44b6a8dd`'s `0aa793….compute.hlsl` + our keys + N5/N6 |
| Binary | `4b730a1d4badcabd650d8e40651da45e51914a4910269cef8f28a9c24e0dfdbd` (16,248,832 B) |
| Configuration | series-x, 3840×2160, RT on, FG off, upscaler auto, cap 60, overlay off |
| Shader set | `usable=86`, `with_interface=7`, `refused=0`, `0aa793…` replaced on the animation graph's first dispatch, `missing_wide_variants=0` |
| Samples | **13** (gate 32 not met), span 76.2 s, 1,906 frames |
| Frame | sample median **29.0 ms / 34.4 fps**; sample mean 102.6 ms (the stalls); interval median 30.9 ms; frame-weighted mean 40.0 ms |
| Stutter | 4 samples / 2 intervals over 60 ms; 5 intervals with a frame over 600 ms, 4 over 1,000 ms; longest frame **7,331.9 ms** |
| Verdict | **exploratory** — scene moving (draws 726–5,361), not the standing reference spot; the gate was not met |
| Evidence | `run-dirs/leotux-larp/run2/{run2.log,summary.json,conditions.md}` |

### run cnf-compare-run1 — 2026-12-06 — the base's first measurement

| | |
|---|---|
| Base | larp v1.1.8, binary SHA-256 `58ffa64b334d6ed1363106fe675bf487b6d67ae12792121748ecf0937de99ac9` (16,390,656 B) |
| Runner | umu-run, GE-Proton 11-14, fresh prefix, cold pipeline cache |
| Console / output | series-x, 3840×2160 |
| Ray tracing / FG / upscaler / cap | on (layer default) / off / off — the layer does not override, the title's own runs / 60 (not binding) |
| Game | `GTA6.Xbox.v1.0.2.1-CYBERLEEK`, exe BLAKE3 `b99f876b…`, `ttdb_graphics.ttpf` 34,411,776 B |
| Samples | **87** in-world samples (~1 s means printed ~5 s apart), 13:00:21–13:10:32Z; span 459.5 s, 2,553 printed frames, 161.4 s covered by no paired interval (a 166.5 s menu excursion, 5.1 s of it inside an interval) |
| Frame | **sample median 30.7 ms / 32.5 fps** (sample mean 54.3 ms); interval median 32.3 ms; interval frame-weighted mean 33.8 ms (13,595 frames / 459.455 s); sample p90 111.2 ms; sample max 365.2 ms |
| Longest frame | **9,570.6 ms** (in an interval whose sample mean was 365.2 ms) |
| Preparing | 5.2 ms |
| Copies | **0.1 ms / 0.2 MB** |
| GPU (layer passes) | 0.9 ms |
| Copy-back | 0.0 ms / 0.0 MB |
| Draws | **3,318** median |
| Stutter | **18 samples over 60 ms**; 10 intervals average over 60 ms; 22 intervals contain a frame over 600 ms, 10 over 1,000 ms |
| Verdict | valid-world-run; exploratory (prologue, not the controlled spot; scene moves) |
| Evidence | `run-dirs/cnf-comparison/{conditions.md,report.md,run1.log}` |

### Reference — old base run143 (not this base)

| | |
|---|---|
| Base | LeoTux `3f1b07c3`, binary at `9bf04f64`; branch `old-leotux-base` |
| Console / output | series-x, 3840×2160 |
| Ray tracing / FG / upscaler / cap | **off** / off / the title's own / none |
| Samples | 34 in-world, reference spot |
| Frame | **87.2 ms median**, mean 88.3, p90 98.0 |
| Copies / copy-back | 26.1 ms (44 MB) / 21.5 ms |
| Draws | 3,383 |
| Verdict | valid (old instrumentation) |
| Evidence | `run-dirs/leotux-t047/run143-merged2/` |

Same title build, same console output and effectively the same draw count: 30.7 ms against
87.2 ms, with ray tracing **on** here and off there. The gap is the coherence model (copies 0.1 ms
against 26.1 ms), not the shader path.

## Pending

- **S1 — closed at the variable level (2026-12-06).** Three runs at the reference spot (50/53/47
  samples) each show 0 samples over 60 ms; what remains is one frame of 0.5–1.1 s, varying run to
  run. `LARP_PIPELINE_WAIT_MS=8` cut it 739 → 475 ms for ~1 ms of frame-weighted mean;
  `LARP_DSTORAGE_STAGING_MB=128` had the worst tail of the three (1,108 ms). Defaults stay. The
  remaining first-use events are S2/S3 work, not an environment variable.
- **F1 — frame generation** and **F2 — LARP_RT=0 / RT parity** runs, each stating the switch state.
