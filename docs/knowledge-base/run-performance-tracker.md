# Performance tracker

Every accepted run gets one record here: the conditions, the layer's own frame split and the
verdict. The record is the evidence behind any claim in the README or the queue; a run without a
record does not count.

The machine-readable store is `docs/knowledge-base/performance.jsonl` (one JSON object a line,
appended by `scripts/larp_run.py record`); this page is its readable view. The old tree's store
(`run-dirs/performance.jsonl`, 57 records, victory-trace schema) is not extended any more.

**Every run, one table per base, is under [Every run at a glance](#every-run-at-a-glance)** —
run name, start, commit, launch configuration and levers, the sample statistics, the layer's split
and the verdict, with *N/T* where a field did not exist when the run was taken. The detailed
entries below the tables stay the long form of each record.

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

## Every run at a glance

One table per base, so the defaults in the configuration column only change where a lever does.
**N/T** means *not tracked*: the field did not exist when the run was taken, and no value is
invented for it. Every row is a record in `performance.jsonl` unless its verdict says *not
recorded*; those exist only as logs and are named by their file. Times are UTC, the run's start.

Columns: **median** is the printed sample's median (each printed line is a mean — of the last
second on v1.1.8, of every second since the previous print on larpcity `3990964`; the span column
says which line the run had). **p90** is over samples, not frames. **S/I** is samples over 60 ms /
intervals (the ~5 s between prints) over 60 ms. **Draws** is the median over in-world samples,
computed from the log; it follows the scene the operator stood in, so it is not a control between
runs. **prep · copies · GPU** are the medians of the layer's own split, in ms, with the copies' MB.
**Worst** is the longest single frame in the run; a number over 600 ms is an entry or load stall
unless the note says otherwise.

### Base larpcity/larp `645cc19` + our delta — the instrument batch, the stutter hunt and the lanes (2026-12-11 → 13, masters `b88388cc` … `a03ab279`)

The arc this table exists for: the instruments' first live runs and the coalescing A/B on 12-11; the
allocator and pipeline lanes, the uncapped baseline and the contention arm on 12-12/13.
Read the rows for the *shape*, not as a comparison — the launch config differs per row (switches), and
the instrument runs are not the game's experience. The stutter itself: see
`docs/knowledge-base/logs/2026-12-11-stutter-handoff.md`.

| Run | Started | Commit | Launch config and levers | Median ms | fps | Samples | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| run-instruments-live | 2026-12-10 21:29 | `b88388cc` | release; `LARP_FEED_CHECK=1 LARP_UNDECLARED=1 LARP_READ_COST=1` | 35.9 | 27.9 | 1,324 | 3/3 | — | — | diagnostic — the three instruments live; feed oracle's differing ranges benign; read cost within 1% |
| run-feed-control | 2026-12-10 21:29 | `b88388cc` | `LARP_FEED_CHECK=1 LARP_FEED_DROP=flip` | 53.5 | 18.7 | 5,374 | 12/12 | — | — | void control — `flip` kept 0 announcements |
| run-feed-control-writeback | 2026-12-10 21:34 | `b88388cc` | `LARP_FEED_CHECK=1 LARP_FEED_DROP=write-back` | 44.6 | 22.5 | 3,664 | 7/7 | — | — | diagnostic — control fired (2 kept); differing jumped to 20k+/report |
| run-askonce-diag | 2026-12-10 21:41 | `b88388cc` | diagnostics build | 82.2 | 12.2 | 3,585 | 26/26 | — | — | diagnostic — `ask_once` 0 calls (I3 closed at zero) |
| stutter-hunt-2 | 2026-12-10 22:29 | `b88388cc` | release; stall notes + card times; **pre-coalescing** | 33.4 | 30.0 | 2,108 | 8/9 | — | — | diagnostic — 10 stalls 1–3 s; copies 4,901/frame |
| ab-coalesce-on | 2026-12-10 23:26 | `b88388cc` | release; same; **coalescing on** | 35.9 | 29.0 | 2,976 | 2/2 | — | — | diagnostic — copies 1/frame; 4 stalls ~1 s |
| play-2026-12-11-pad | 2026-12-11 01:06 | `3f6495ed` | release, no switches (pad fix) | 67.6 | 14.9 | 2,335 | 3/3 | — | — | play session — pad stable; short |
| play-2026-12-11-release | 2026-12-11 01:06 | `3f6495ed` | release, no switches | 28.0 | 35.8 | 2,028 | 3/3 | — | — | play session — the honest experience |
| stutter-still | 2026-12-11 01:06 | `3f6495ed` | release; `LARP_STALL_S=1` only | 30.4 | 32.9 | 3,083 | 4/4 | — | — | valid-world-run — 6 stalls, one 4.4 s in `texture_send` at the car |
| texsplit-car | 2026-12-11 02:45 | `ac69dbf4` | release; `LARP_STALL_S=1 LARP_CARD_TIMES=1` | 32.5 | 30.8 | 3,510 | 7/7 | — | — | valid-world-run — the car burst is `mips`/`preludes` (see the handoff) |
| stutter-instr-1 | 2026-12-11 13:26 | `5aaf8f83` | release; `LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1` | 27.8 | 36.0 | 6,310 | 4/4 | — | — | valid-world-run — the four instruments engaged; the travel class is the dstorage queue (1,354 deep, 10/10 workers, ~86 MB/s), the submit path 5–17 ms of the frame |
| stutter-workers16 | 2026-12-11 16:09 | `5aaf8f83` | the A/B arm: `LARP_DSTORAGE_WORKERS=16`, same switches | 30.4 | 32.8 | 3,117 | 6/6 | — | — | valid-world-run — the pool is not the cap: aggregate 71 vs 83 MB/s, per worker 4.4 vs 8.1; the device does 520 MB/s |
| stutter-staging128 | 2026-12-11 16:25 | `5aaf8f83` | the read-shape arm: `LARP_DSTORAGE_STAGING_MB=128`, 10 workers | 36.1 | 27.8 | 5,312 | 7/7 | — | — | **void** — the launcher already defaults that switch to 128, so both arms ran 128; read size untested |
| stutter-phases | 2026-12-11 18:27 | `7a54a25f` | the phase split: `LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1` | 42.1 | 23.7 | 2,752 | 6/6 | — | — | valid-world-run — one read is 33 KB and 4.36 ms timed (read 61 %, inflate 17 %, land 16 %); the pool saturates (occupancy 1.0) and the disk does 15,079 reads/s at 66 µs |
| stutter-cpu2 | 2026-12-11 20:49 | `cdfc16b0` | the CPU arm: `LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1` | 64.0 | 15.7 | 2,240 | 10/10 | — | — | valid-world-run — **I/O-blocked**: worker CPU 4 % of wall, occupancy 0.40, 26 % of thread samples in `D`, process 4.2 of 16 cores |
| stutter-sda | 2026-12-11 21:26 | `cdfc16b0` | the dump on a second SSD (`sda`), same switches | 36.0 | 27.9 | 2,338 | — | — | — | valid-world-run — **the move helps**: median 27.9 vs 15.7 fps, worst 14.5 vs 7.7, 3,002 vs 3,765 µs a read; the bursts are still I/O-bound (4 % worker CPU) |
| stutter-prio | 2026-12-11 21:54 | `baaec588` | the pool at `NORMAL` priority (default), same switches | 40.4 | 24.8 | 2,955 | — | — | — | valid-world-run — read path **better** (1,718 vs 3,002 µs a read, `D` 17 % vs 26 %, 1,488 vs 977 reads/s), frames not better; two stall classes (saturated pool vs idle pool) |
| stutter-allin | 2026-12-11 22:34 | `586c6024` | every shipped fix: four-class scheduler, store guard, allocator affinity, mimalloc, libdeflate | 39.1 | 25.7 | 1,847 | — | — | — | valid-world-run — best ceiling (49.2 fps), **floor unchanged** (p10 9.5, worst 9.0); route-confounded, the two VODKA leads need same-binary A/Bs |
| ab-inflate-zlib | 2026-12-11 22:44 | `586c6024` | `LARP_INFLATE=zlib`, same binary | 42.6 | 23.4 | 3,337 | — | — | — | valid-world-run — the zlib-rs arm of the inflate A/B |
| ab-inflate-deflate | 2026-12-11 22:48 | `586c6024` | libdeflate (then the default), same binary | 48.2 | 20.8 | 5,093 | — | — | — | valid-world-run — libdeflate is 34 % cheaper per inflated read and the run was **worse in every percentile**; default moved to zlib-rs |
| ab-mimalloc-on | 2026-12-11 23:15 | `5b3148f8` | mimalloc allocator, same route, back to back | 48.8 | 21.4 | 2,538 | — | — | — | valid-world-run — mimalloc leg; RSS 3.1 GB, swap peak 17.7 GB |
| ab-mimalloc-off | 2026-12-11 23:19 | `5b3148f8` | system heap (`--no-default-features`) | 40.7 | 24.6 | 1,436 | — | — | — | valid-world-run — **the system heap reads better at every percentile below the max**; mimalloc is now opt-in |
| store-mips1024 | 2026-12-11 23:40 | `756ce772` | `LARP_KEPT_MIPS_MB=1024` (default 512) | 46.6 | 25.8 | — | — | — | — | valid-world-run — cache +65 %, evictions to 0, reads −15 %; **sustained 25–34 fps, best max of the night (34.3)**; the 7.4 dip was the world entry, not the area. Kept; the `~/.config/larp/linux.env` default from 2026-12-11 to 2026-12-13, then superseded by `2048` when `play.sh` gained the setting (`fccb6756`) |
| entry-twice | 2026-12-11 23:55 | `756ce772` | the double-entry experiment, 1024 cache default | 40.3 | 24.9 | 5,862 | — | — | — | valid-world-run — the entry burst **repeats per entry** (not first-use) and is one long `ExecuteCommandLists` (120 ms then 1,069 ms); the mid-run 6.5 fps dip had 0 slow host calls |
| stutter-mips1024 (entry) | 2026-12-12 01:02 | `756ce772` | release; `LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1` | 38.4 | 26.0 | 194 | — | 5,400 | 4.0 · 0.2 · 0.1 | not recorded — read live from `home/play.log`, which the next launch overwrote; the baseline the GPU question was asked of: card **93.5 % busy** median in-world, so the floor is pixels, not the layer |
| play-1212d-stock | 2026-12-12 01:17 | stock `645cc19` (`a1f4dca1…`) | plain upstream binary in place, same save, no switches | 41.5 | 24.1 | — | — | 7,592 | — · — · — | not recorded — read live, log overwritten; the control: ours 26.0 fps against this 24.1 on a *denser* route (5,400 against 7,592 draws); not a win, not a loss |
| entry-clears | 2026-12-12 01:26 | `2a56f9dd` | release; the `clears` instrument's first read | 39.0 | 25.6 | — | — | 5,400 | 5.1 · 0.2 · 0.1 | not recorded — read live, log overwritten; the entry flush is **2,259 clears of 178 MB in one submit, costing 29 ms**; the flush is not the spike |
| entry-named | 2026-12-12 01:32 | `49ce9b70` | release; `clears` + slow-call naming + `ce8bda10` | 32.8 | 30.5 | 3,010 | 4/4 | 5,700 | 5.1 · 0.2 · 0.1 | valid-world-run — 36 min, 403 in-world samples; **`ce8bda10`'s fill batching may be why no entry spike appeared**; one 1,272 ms `list.Reset (inside an open)` mid-city |
| **alloc-fix-1** | 2026-12-12 02:37 | `b89d7b8f` | release; same switches; **the allocator policy** (a pool whose lists landed, reset at claim, grown past the caps) | **31.0** | **32.2** | 1,511 | 9/9 | 5,795 | 5.1 · 0.2 · 0.1 | **best run so far** — 2 h, 1,511 in-world samples, p1 17.6 fps, 8 samples under 15 fps, worst frame 3,109.9 ms; one 1,356 ms `list.Reset` in two hours; the allocator line still reads **218 of 230 opens/frame onto a pool whose lists may still be on the card**, so the mechanism is rarer, not gone |
| keptmips2048-3 | 2026-12-12 15:32 | `b89d7b8f` | release, the same binary as `alloc-fix-1`; `LARP_KEPT_MIPS_MB=2048` and the three switches | 32.3 | 31.0 | 21 | 2/2 | 6,151 | 5.1 · 0.3 · 0.1 | **partial** — the player stopped it after 3.3 min (a 6.1 s world-entry stall, then travel stutter; worst frame 4,286.4 ms); the store arm is the reading: **2,047 MiB of 2,048 with zero drops while filling**, 3.6 a frame in the last third against `alloc-fix-1`'s (1,024 MiB) 6.75 mean / 201 max. `keptmips2048-1` and `-2` are void: a switch was never exported, then a stray launch truncated the log |
| **fourlanes-2** | 2026-12-12 16:22 | `7118393b` | release; four lanes merged (alloc-supply, alloc-demand, audio-deadline, run-log); `LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1 LARP_AUDIO_DEADLINE=1 LARP_KEPT_MIPS_MB=2048` | **33.0** | **30.4** | 670 | 15/15 | 4,854 | 5.1 · 0.1 · 0.2 | **valid-world-run** — 2 h 45 m; p90 41.3 ms, worst frame 3,506.5 ms, 12 stall reports in two families (new-area pipeline waits; process-wide streaming stops with the pool idle). **The supply lane read its falsifier**: peak **588** opens in one frame against the 300 constant, `alive` **1,035** over 948, share path non-zero in 3,200 of 9,486 windows (max 9.3). Mip store pinned at 2,048 MiB: drops mean 1.80, max 456, 1,071 windows. Eight slow `list.Reset` 83–588 ms. Audio `late` up to 241/window under the old (idle-counting) rule |
| eightlanes-1 | 2026-12-12 20:22 | `43debaf3` | release; eight lanes; `LARP_KEPT_MIPS_MB=512` (the mem arm) + `LARP_TEX_DEDUPE=1 LARP_DSTORAGE_COALESCE=1 VKD3D_DEBUG=err` + all instruments | **33.0** | 30.3 | 485 | 5/5 | — | — | **the arm is falsified**: the store at 509-512 of 512 threw away 15-134 mips a frame continuously (2,048's mean was 1.80) and road textures stayed low-resolution for seconds while those minutes read 17-24 fps. Sampler: up to **14,490 major faults/s**, PSI some 7 %, 5.0-5.3 GB in swap at swappiness 80. Coalescing did merge (1,000→952 etc.); dedupe did not (4.2-4.7 laid out per byte, above the 3.7 baseline) |
| **eightlanes-2** | 2026-12-12 22:00 | `43debaf3` | release; eight lanes; mip ceiling 2,048 + `LARP_TEX_DEDUPE=1 LARP_DSTORAGE_COALESCE=1 VKD3D_DEBUG=err`, all instruments, sampler | **30.4** | **32.9** | 2,017 | 13/13 | — | — | **best gated run so far** — 2 h 30 m. Three questions settled: **`may still be on the card` read 0.0 in all 12,019 windows** (218 a frame on 2026-12-10), peak **588** opens/frame against the 588 constant, alive 1,252 under 1,764, forced path never fired; the 2,048 mip ceiling holds (drops mean 3.64, max 262, vs 512's 15-134 and the road blur); coalescing is inert on this traffic (median merge 1.008). Worst frame 4,312.9 ms, 12 stalls; audio late ≤23/window under the per-voice rule |
| **ninelanes-2** | 2026-12-13 01:39 | `50b1534e` | release; nine lanes; **first uncapped run** (a systemd user scope, `memory.max=max`); mips 2,048, dedupe+coalesce, `LARP_PIPELINE_WAIT_MS=8`, sampler, `VKD3D_DEBUG=err` | **33.4** | **29.9** | 729 | **0/0** | 7,348 | — | **the day's baseline, and the tail is clean**: worst frame **435.9 ms**, zero samples over 60 ms (capped `eightlanes-2`: 13 over 60 ms, worst 4,312.9). Two stalls, both at world entry; no PipelineWait stall, budget bounded at 8.7 ms with 6 windows of dropped draws; supply zero in 1,109 windows; sampler swap 0, PSI 1 %, RSS 8.2 GB. The 4 GiB Hermes scope was the memory family all along |
| **tenlanes-1** | 2026-12-13 02:52 | `a03ab279` | release; the 12-12/13 lane batch; **contention arm** — `LARP_DSTORAGE_WORKERS=4 LARP_DSTORAGE_PRIORITY=below`, everything else as `ninelanes-2`; uncapped scope | **31.1** | **32.2** | 364 | **0/0** | 4,777 | — | **best run so far** — p90 37.8, p99 42.2, max 44.6 ms, zero samples over 60 ms, worst single frame 547.3 ms once at entry; one stall at entry (3.0 s, reported at 1 s and 3 s); no pipeline or reset stall; supply 0.0 in 1,956 windows; preparing 4.6 ms median (`/emit` 0.85 of `copies` 1.15 = the driver's per-copy floor). Audio late median 3/s with a FULL ring (23/23) at the late takes — the title's mixer's cadence. **Its arms are the launcher's defaults since 2026-12-13** (`play.sh`: `workers=4 priority=below mips=2048 coalesce=1`; texture dedupe was on in this run and is off by default — the owner's call the same day, measured inert), so a run started from the launcher carries these switches apart from texture dedupe; the uncapped scope and the instruments are the run harness's, not the launcher's |
| launcher-defaults-1 | 2026-12-13 15:30 | `a03ab279` | release; **the launcher's own defaults** (`play.sh` 6a1d0cd1: workers 4, priority below, mips 2,048, coalesce 1, texture dedupe **0**), instruments, uncapped user unit | **31.8** | 31.5 | 121 | **0/0** | 5,372 | 5.3 · 0.20 · 1.0 | **valid-world-run, cut short** — the read-back is proven from the start lines (4 workers, priority below, seek penalty auto: a handle per worker, `mb=2048`, coalesce on, no dedupe line, `memory.max=max`); stopped at 12 min 36 s by a stale timer from attempt 1 (the unit-name collision, fixed: pid in the unit name, invocation-id check before the stop). Entry interval 790.6 ms, after a warm-manifest re-describe (62,335 pipelines being made) — see this table's last paragraph |
| launcher-defaults-2 | 2026-12-13 15:47 | `a03ab279` | the same launcher defaults, driven into the mission's dense area; 9 min, stopped early by the orchestrator | **43.6** | 22.9 | 120 | **0/0** | 8,594 | 5.3 · 0.20 · 8.8 | valid — **card-bound, not layer-bound**: card 100 % busy on every line, per draw 5.0 µs against `tenlanes-1`'s 5.4, and **one pixel program (`4a399c41…`) is 15.5 ms of the 43.6 ms frame (35 %)**, drawn 22–41 times, the next pixel program 0.95 ms; the reference run's heaviest pixel program is 0.48 ms |
| keep-world-load-1 | 2026-12-13 15:58 | `a03ab279` | the launcher defaults + `LARP_KEEP_WORLD_LOAD=1`; 8 min | **34.6** | 28.9 | 80 | **0/0** | 7,780 | 5.5 · 0.30 · 0.0 | **the entry shrinks**: `world_load_kept=136` of 256 marked; the entry interval is **187.3 ms** against 506.3 (`-2`) and 790.6 (`-1`), and RSS peak 7,250 MiB against 7,679 — no memory cost. Confirmation needs a back-to-back keep on/off pair (the routes between runs differ) |
| audio-lock-1 | 2026-12-13 16:07 | `a03ab279` | the launcher defaults + `LARP_AUDIO_LOCK=1`; 8 min | **37.2** | 26.9 | 82 | **0/0** | 7,104 | 5.7 · 0.20 · 1.1 | **arm void, not negative**: the switch took, but Wine refused the heap's real block — `VirtualLock … refused size=420720544`, 2 MB of ~403 MB locked — so the heap was never made resident. Still read: `late` median 4 a window (tenlanes-1: 3), the fewest blocks a late take found **23 of 23 (full)**, worst late gap 100.2 ms against a 92 ms ring on voice 163, thread 484 `title: mixes` |
| transfer-queue-1 | 2026-12-13 16:18 | `a03ab279` | the launcher defaults + `LARP_RADV_TRANSFER_QUEUE=1` (RADV gets a transfer queue); 8 min | **32.1** | 31.1 | 83 | **0/0** | 5,233 | 5.1 · 0.20 · 0.2 | **negative on its gate**: copies unchanged at 0.20 ms (max 0.30) against 0.20–0.30 in the other four, so at this scene's 0.2 ms the copy queue is not what the frame waits behind; the best tail of the batch (worst frame 133.2 ms) |
| pass-name-1 | 2026-12-14 16:28 | `ed8fa207` | the launcher defaults + `LARP_PASS_NAME` and the usual instruments; prologue, an interior, then the dense area, 7 min 20 s in world, no timer | 35.4 | 28.3 | 87 | **0/0** | 6,587 | 5.2 · 0.2 · 3.1 | **A of the handoff's checkpoint, the first run on the batch**: s24's line named the dense pass — `pixel 4a399c417a239bc8`, 5.762 ms a frame at 109 indirect draws, the same program `launcher-defaults-2` measured at 15.5 ms of its 43.6; the read path reads **377 µs a read** (median of the 160 windows with 500 reads or more, max 1,373) against `stutter-phases`' 2,649; s16's hold line never printed; worst frame 262.9 ms. The binary carries the s13 CBV regression found the same day — visual terms only, no frame effect |
| entry-keep-on-1 | 2026-12-14 22:53 | `9df63837` | the launcher defaults + `LARP_KEEP_WORLD_LOAD=1`; the same short route as the off arm, ~6 min, no timer | 34.0 | 29.4 | 49 | **0/0** | 6,493 | 5.1 · 0.2 · 3.2 | **B on**: `world_load_kept=136` of 256, the entry window **145.6 ms** (longest frame in it 3,498.3 ms) and the run's worst frame 173.9 ms; RSS peak 7.65 GB; 90.2 s translated before the entry. Against the off arm this is the confirmation row 2 needed — the arm that won translated *more*, so manifest warmth is not the explanation |
| entry-keep-off-1 | 2026-12-14 23:00 | `9df63837` | the launcher defaults, `LARP_KEEP_WORLD_LOAD` deliberately unset; same route | 38.8 | 25.8 | 34 | **0/0** | 7,459 | 5.3 · 0.2 · 4.0 | **B off**: the entry window **532.0 ms** (longest 5,170.2 ms), worst frame 432.3 ms, RSS peak 7.57 GB, 62.7 s translated. Caveats: the route was longer (34 samples against 49, 7,459 draws against 6,493), so the medians are a scene comparison and only the entry and worst-frame figures are the switch's; `manifest_skipped=0` on both arms |
| audio-quota-1 | 2026-12-14 23:06 | `9df63837` | the launcher defaults + `LARP_AUDIO_LOCK=1`; the dense area, ~8 min | 42.2 | 23.7 | 49 | **0/0** | 9,090 | 4.9 · 0.2 · 6.6 | **arm void, and the reason is final**: the working set was asked for (553 MB min, 1,074 MB max) and Wine reports **32 MB**, so `VirtualLock` refused the heap block (420,720,544 bytes, retried). It still read `late` 5 of 513 takes (~1 %) and the ring **23 of 23** at a late take, longest gap 25.7–35.4 ms against `audio-lock-1`'s 100.2 — so the crackle is the title's mixer under CPU pressure, closed pending a Wine change |
| warmload-base-1 | 2026-12-15 03:40 | `9df63837` | the launcher defaults, warm-on-create absent — the base arm of the A/B; ~5 min | 39.45 | 25.3 | 30 | **0/0** | 7,201 | 5.9 · 0.2 · 1.9 | **base arm of the warm-on-create A/B**: `skipped_warmed=22521`, `queued_at_its_start=0`, `preloaded_on_creation=0`; entry window **265.7 ms** with the longest frame 6,738.8 ms at 0.2 ms preparing; worst frame 185.9 ms; 30 samples, below the 32 gate |
| warmload-1 | 2026-12-15 03:45 | `9c482dde` | the same launcher defaults with warm-on-create merged; ~5 min | 39.4 | 25.4 | 29 | **0/0** | 7,120 | 5.6 · 0.2 · 1.9 | **the mechanism fires**: `warmed_at_load=256`, `world_load_marked=256`, `world_load_kept=256` (marks are makes and the cap bound them), `created_without_blob=0` so no mark paid a compile, `skipped_warmed` 22,521 → 20,542 (−1,979); entry **265.7 → 117.0 ms**, longest frame 6,738.8 → 4,130.1 ms; worst frame 405.2 ms; consistent with checkpoint B but not attributable on a non-identical route; 29 samples, below the gate |
| instr-read-1 | 2026-12-17 13:58 | `7faf51ac` | the launcher defaults + `LARP_CARD_TIMES=1 LARP_HEAP_LINE=1 LARP_READ_COST=1 LARP_UNDECLARED=1 LARP_SAFECOPY_SPLIT=1`; the first launch after S14's coherent views (the pipeline cache re-translated ~4.5 min before the world); driven by the owner | 37.05 | 26.95 | 42 | **0/0** | 6,667 | 5.8 · 0.3 · 1.8 | **the instrument reading for the 2026-12-17 lane batch**: worst frame 1,394.5 ms (the re-translate entry); `GPUUploadHeapSupported=true`; alias pool host sharing on (budget 14,052 MB, threshold 16,384, Wine true — S7 unmasked); the I-S17 line prints under `LARP_CARD_TIMES` (1,725.7 kept as global barriers, 985.9 dropped, a frame); heap gauge 59,163 of 1,245,184 title slots, refused writes 0; `heapfeed` 1,961.7 copies a frame, 127 blocks, 28 % within 4 KB; safecopy split in place 18,500 copies 58.86 MB 8.404 ms, views 0, guards 0; `LARP_UNDECLARED` on with no finding; no crash or device removal; picture not read by the orchestrator |
| fed-upload-1 | 2026-12-17 14:07 | `7faf51ac` | the launcher defaults + `LARP_FED_GPU_UPLOAD=1 LARP_CARD_TIMES=1`; driven by the owner | 37.5 | 26.6 | 37 | **0/0** | 7,307 | 4.2 · 0.2 · 3.1 | **S15 arm, live and positive on its own line**: the init line reads `GPUUploadHeapSupported=true`, `LARP_FED_GPU_UPLOAD is on … written in mapped GPU_UPLOAD memory`; `heapfeed::direct`: 8,910 ranges a frame (29.86 MB), **90.78 % in place**, 888.5 queued into a stripe still pending (0.176 MB), 16.5 seen by a submission in flight; frame-line copies 0.2 ms against `instr-read-1`'s 0.3 (scene differs); worst frame 182.2 ms; no fallback warning, no crash, no device removal; picture not read by the orchestrator |
| submit-ahead-1 | 2026-12-17 14:13 | `7faf51ac` | the launcher defaults + `LARP_SUBMIT_AHEAD=1 LARP_CARD_TIMES=1`; driven by the owner | 40.5 | 24.7 | 37 | **0/0** | 7,832 | 5.1 · 0.2 · 4.7 | **S19 arm, the mechanism is live**: `submitahead`: 8.0 title submissions (206.9 lists) a frame; on the title's threads 0.854 ms taking the lists and 10.146 ms waiting at present; on its own thread 16.310 ms running them, begun 2.976 ms after enqueue on average (13.976 at most), 318 runs over 8 ms late; worst frame 575.1 ms; the median against the other two runs is a scene comparison (7,832 draws); no crash, no device removal, no deadlock |
| dense-default-1 | 2026-12-17 21:15 | `18af3314` | the launcher defaults (`LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`, `LARP_SUBMIT_AHEAD=1`) + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1` | 35.35 | 28.35 | 32 | **0/0** | — | 4.5 · 0.2 · 0.0 | **T30-25/T30-9 proof run on the defaults**: 32 samples (gate met), p90 40.0, zero over 60; heavy pair **4.88 ms** (max 6.33), direct 9,010 ranges 90.29 % in place, submit-ahead 0.803 ms lists + 0.211 ms present wait; graphics queue 29.49 ms; between lists 5.063 this route; buckets 6–7k 38.5 (n=4), 7–8k 36.1, 8–9.5k 37.0 (27.1 fps), 9.5k+ 35.7; only big frame the load 4,589.2 ms; reproduces `dense-fasts-1` within noise — ~2 ms short of 30 fps at the heaviest |
| dense-levers-2 | 2026-12-18 01:33 | `9c079212` | the launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1` on the four merged lever lanes (`s30-copy-instr`, `s30-fed-stripe`, `s30-ahead-fold`, `s30-bufobj`); redo of the void `dense-levers-1` (a background game held ~6.5 GB of VRAM: card budget 7,709 MB vs 14,329, median 43.1 ms); driven to the dense spot | 34.0 | 29.4 | 49 | **0/0** | 7,862 | 3.4 · 0.2 · 0.0 | **T30-9/T30-33 arm on the levers**: p90 37.4, max 48.1, worst frame 815.6 ms; dense spot (≥6000 draws, n=32) per-sample median 34.8 vs `dense-default-1`'s 36.45; buckets 6–7k 34.55 (p90 48.1), 7–8k 36.80, 8–9.5k 34.60, 9.5k+ 34.60; prepare 3.4 vs 5.6 ms (`submit: bufobj uses` 0.36 its own row, `texture_send / other` 0.01 vs 0.47–0.59, `copies / emit` 0.62, direct 92.24 % in place, 449.6 fed copies vs 836.8); between lists 4.512 vs 5.063 (snb 1.664 vs 2.368, stretches 10.0 vs 13.1; unsent 2.259 vs 2.129); pair 4.801 vs 4.785; graphics queue 29.96 vs 29.49; copy-queue wait 1.536 vs 1.571; card budget 14,365–14,377 MB. **29–30 fps at the busy spot, ~0.7–1.5 ms short**; the room-exit part read 44–48 ms (texture streaming burst + title unsent gaps; dig) |
| refused-write-1 | 2026-12-18 02:21 | `9c079212` | the diag build (`0cab2585…`, diagnostics feature) + `LARP_REFUSED_WRITE_REPORT=1 LARP_HEAP_LINE=1 LARP_CARD_TIMES=1` + launcher defaults | 30.65 | 32.55 | 32 | **0/0** | 6,691 | 0.2 · 0.0 · 0.0 | **G-1 done**: the switch took (translations re-made, 19,548 shader-cache files) and the heap-pass line printed at INFO (86 lines): **"heap stores or atomics through a slot the guard would refuse, so far: 0"** in every line, and refused views 0; heap tails 552,455 placed, 465,597 of objects; p90 38.2, max 41.1, worst frame 216.9 ms; diagnostics build, not a perf arm |
| dense-float25-1 | 2026-12-18 03:54 | `17c4edf2` | launcher defaults + `LARP_HOST_FLOAT=25` (bit 0 on bits 3+4) + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1`; retranslated at launch | 31.7 | 31.5 | 47 | **0/0** | 7,275 | 4.3 · 0.2 · 0.0 | **null shader arm (bit 0)**: dense spot ≥6000 draws (n=32) 34.10 ms vs `dense-levers-2`'s 34.8 (scene mix: kinds 1608 vs 1478); heavy pair **4.888 vs 4.801 — no gain** (dig's ~0.15 ms not seen); buckets 6–8k 32.00 (n=22), 8–9.5k 37.35 (n=8), 9.5k+ 39.55 (n=2); last window graphics queue 28.87, between lists 7.050 (unsent 4.380 during the drive), snb 2.102; p90 37.6, max 43.1, worst frame 195.8 ms; picture clean — keep default 24 |
| dense-inplace-1 | 2026-12-18 03:43 | `17c4edf2` | the launcher defaults + `LARP_INPLACE_OBJECTS=1` + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1` | 32.65 | 30.55 | 42 | **0/0** | 7,807 | 3.2 · 0.2 · 0.0 | **T30-36 arm — the in-place lever lands: 30+ fps at the dense spot**: p90 35.6, max 39.2, worst frame 902.3 ms (load); dense spot ≥6000 draws (n=32) **33.00 ms / 30.3 fps vs `dense-levers-2`'s 34.8**; buckets 6–8k 32.35 (n=12), 8–9.5k 33.05 (n=20); inplace line: buffer objects 67.4 ranges (17.81 MB), taken 9.8 (8.12 MB), **96.29 % in place**; copy queue buffer objects **2.7 copies (0.51 MB) vs 70.6 (18.41)** and taken **0.2 (0.11) vs 10.0 (8.23)**, 6.6 lists vs 7.5; between lists 3.468 vs 4.512 (snb 1.320, copy-wait 1.113 vs 1.536); graphics queue 28.77, pair 4.67; owner: clean, 30–31 fps |
| fleet-1-warm-base | 2026-12-18 11:21 | `8b4d3fe2` | the launcher defaults (warm+baseline); driven scripted route, 64 samples | 31.70 | 31.5 | 64 | **0/0** | 5,708 | 3.5 · 0.2 · 0.0 | valid-world-run — fleet baseline: inplace on, native-16 off, 0 malformed; diagnostics-only fields absent |
| fleet-2-off-bundle | 2026-12-18 11:29 | `8b4d3fe2` | the launcher defaults + `LARP_DEPTH_ONLY_WAIT=0 LARP_EXP_WINDOW_CULL_ORDER=0 LARP_ALLOCATOR_RESETS=0 LARP_TEXEVENT_THREADS=1 LARP_ALIAS_DIRECT=0 LARP_ZEROED_HEAPS=0 LARP_KEEP_WORLD_LOAD=0` (bundle) | 31.85 | 31.4 | 64 | **0/0** | 6,425 | 3.8 · 0.2 · 0.0 | valid-world-run — 7 default-on switches off: depth-only/window-cull lines off, allocator line absent; alias/zeroed lines untriggered, reader-thread count unsampled (partial); slightly faster at every bucket |
| fleet-3-report-bundle | 2026-12-18 11:35 | `8b4d3fe2` | the launcher defaults + `LARP_MESH_EXACT=report LARP_SEND_AS_PREPARED=report LARP_RQ_GUARDS=1 LARP_RETIRED_RAY_WALKS=1 LARP_DENORMALS=flush LARP_TITLE_PRIORITY_MAX=1 LARP_CARD_TIMES=1` (bundle, instrument) | 34.05 | 29.4 | 64 | **0/0** | 6,004 | 4.0 · 0.2 · 0.0 | valid-world-run (instrument: card-times clocks) — MESH-COUNTS 6,694 lines; sendprep report start line; replacements usable=82 (7 ray-walkers retired) no refusal; denormals flush; priority clamp+boost; visual clean |
| fleet-4-shader-all | 2026-12-18 11:57 | `8b4d3fe2` | the launcher defaults + `LARP_SHADER_OPT=7295 LARP_WIDE_JOINS_ANY_GROUP=1 LARP_SHADER_D2=1` (bundle) | 32.80 | 30.5 | 64 | **0/0** | 5,814 | 3.6 · 0.2 · 0.0 | **VOID** — owner saw one black texture at the town entrance; native-16 probe FAILED on host (fused a*b+c gave 0x3c02 not 0x3c01 -> bit 1024 off); split: wide-joins + D2 both bad, 6271 clean |
| fleet-5-kc-a1 | 2026-12-18 12:03 | `8b4d3fe2` | the launcher defaults + `LARP_KEEP_COMPUTE=dispatched` (first launch) | 31.00 | 32.2 | 64 | **0/0** | 5,554 | 3.8 · 0.2 · 0.0 | **VOID** — owner saw lighting too bright/dim, delayed light change with RT delayed/broken and one dialogue line missed (music fine); listed count=1171; run 6 stopped on report (attempt-1) |
| fleet-7b-capped-base | 2026-12-18 12:16 | `8b4d3fe2` | cap 30 via play.conf (`play.sh --set cap=30`) + defaults; spin 0, even pacing off | 33.90 | 29.5 | 64 | **0/0** | 5,901 | 3.9 · 0.2 · 0.0 | valid-world-run — capped control: 29.5 fps median, 33.9 ms; framewait planned/blocked/late fields diagnostics-only (absent in release) |
| fleet-8b-capped-bundle | 2026-12-18 12:22 | `8b4d3fe2` | cap 30 via play.conf + `LARP_FRAME_SPIN_US=1500 LARP_EVEN_PACING=1` | 33.80 | 29.6 | 64 | **0/0** | 5,982 | 3.8 · 0.2 · 0.0 | valid-world-run — even-pacing + spin lines print; p90 38.0 vs 39.1; no measurable gain at this route |
| fleet-4a-wj | 2026-12-18 12:31 | `8b4d3fe2` | the launcher defaults + `LARP_WIDE_JOINS_ANY_GROUP=1` (bisect of run 4) | 31.30 | 32.0 | 58 | **0/0** | 6,040 | 3.8 · 0.2 · 0.0 | DIAGNOSTIC bisect — **wide-joins alone reproduces the missing-texture class** (counter and another texture missing earlier on the path); clean exit at 58 samples |
| fleet-4b-d2 | 2026-12-18 12:47 | `8b4d3fe2` | the launcher defaults + `LARP_SHADER_D2=1` (bisect of run 4; attempt-1 abandoned for pad read failures) | 29.00 | 34.5 | 23 | **0/0** | 5,248 | 3.2 · 0.1 · 0.0 | DIAGNOSTIC bisect — **D2 alone is bad**: texture pop-in, owner closed early at 23 samples; clean exit |
| fleet-4c-opt6271 | 2026-12-18 12:52 | `8b4d3fe2` | the launcher defaults + `LARP_SHADER_OPT=6271` (bisect of run 4; bits 2048/4096 on 127) | 31.90 | 31.4 | 64 | **0/0** | 6,249 | 3.5 · 0.2 · 0.0 | DIAGNOSTIC bisect — **6271 alone is clean** (owner: no artefacts); 64 samples, 31.9 ms |
| s33-warm-base | 2026-12-20 03:10 | `9b82a749` | the launcher defaults on the s33 tree (first launch, re-translated); driven scripted route | 36.85 | 27.1 | 64 | **0/0** | 6,177 | 4.3 · 0.2 · 0.0 | valid-world-run — warm+baseline: readers 2/16, drain line, mip-store line; 36.85 ms median; owner: worse-feeling, pop-in; regression suspicion vs 8b4d3fe2 |
| s33-oldbase-1 | 2026-12-20 03:27 | `8b4d3fe2` | pre-s33 binary (rebuilt today, sha 4519ae60), defaults; same-day control | 34.65 | 28.9 | 64 | **0/0** | 6,105 | 4.0 · 0.2 · 0.0 | valid-world-run — same-day control: 34.65 ms; 4-6k 33.6 = new 33.7, 6-8k +2.0 / 8k+ +3.3 vs new; day/ scene drift ≈ +2-3 ms (heavy 22 fps on old too) |
| s33-mips3072 | 2026-12-20 21:45 | `9b82a749` | the launcher defaults + `mips=3072` in play.conf (`LARP_KEPT_MIPS_MB=3072`) | 32.90 | 30.4 | 64 | **0/0** | 5,870 | 3.9 · 0.2 · 0.0 | valid-world-run — **POSITIVE**: 32.90 ms; buckets 31.9/34.9/40.2 vs base 33.7/38.0/44.7; store held 2547/3072 MiB, dropped 0.00/frame (base 89.9/frame at 2048); owner: no pop-in, no defects |
| s33-gap-bundle | 2026-12-20 22:03 | `9b82a749` | the launcher defaults + `LARP_ASYNC_CLOSE=1 LARP_SCOPED_COPY_BARRIER=1` (bundle) | 33.35 | 29.9 | 64 | **0/0** | 5,741 | 4.7 · 0.2 · 0.0 | valid-world-run (2nd attempt; attempt-1 cutscene-heavy, attempt-2 startup crash kept): both switch lines print; 33.35 ms; buckets 31.9/37.2/43.7 — ~baseline at high draws, behind mips3072 |
| s33-widejoins | 2026-12-20 22:39 | `9b82a749` | the launcher defaults + `LARP_WIDE_JOINS_ANY_GROUP=1` (re-test after 5abd782a guard fix) | 33.25 | 30.1 | 64 | **0/0** | 5,577 | 4.0 · 0.2 · 0.0 | valid-world-run — owner: all textures fine; 33.25 ms; buckets 32.0/36.1/41.0 vs base 33.7/38.0/44.7; fix validated visually |
| s33-hitch | 2026-12-20 22:45 | `9b82a749` | the launcher defaults + `LARP_LOG_HITCH_DETAIL=1 LARP_HITCH_MS=30` (instrument) | 34.55 | 28.9 | 64 | **0/0** | 5,873 | 4.2 · 0.2 · 0.0 | valid-world-run (instrument) — 7002 hitch+detail pairs (threshold below ~33 ms nominal); 62 frames >= 60 ms: prep_send median 16.7 ms max 99.7, prep_refresh 1.6; 34.55 ms |
| s33-off2 | 2026-12-20 22:52 | `9b82a749` | the launcher defaults + `LARP_TEXEVENT_THREADS=1 LARP_ALLOCATOR_RESETS=0 LARP_DEPTH_ONLY_WAIT=0` | 34.45 | 29.1 | 64 | **0/0** | 5,846 | 4.0 · 0.2 · 0.0 | valid-world-run — witnesses correct (readers 1/1, allocator line absent, depth-only off); 34.45 ms; buckets 32.4/37.0/43.0 — slight gain |
| s33-opt6271 | 2026-12-21 03:51 | `9b82a749` | the launcher defaults + `LARP_SHADER_OPT=6271` (bits 2048/4096 on 127) | 32.75 | 30.6 | 64 | **0/0** | 5,825 | 3.9 · 0.2 · 0.0 | valid-world-run — **POSITIVE**: owner felt good; 32.75 ms; buckets 29.9/34.6/40.5 vs base 33.7/38.0/44.7 (-3.4..-4.2 ms); native-16 off |
| s34-default-1 | 2026-12-22 15:42 | `1067d0bf` | the launcher defaults on the s34 tree (`mips=3072` in play.conf, the new launcher default); driven scripted route | 33.15 | 30.2 | 64 | **0/0** | 5,820 | 3.7 · 0.2 · 0.0 | valid-world-run — s34 defaults: 33.15 ms, buckets 4-6k 30.2 / 6-8k 34.0 / 8k+ 40.2 vs s33-mips3072 31.9/34.9/40.2 and s33-opt6271 29.9/34.6/40.5; mip store at the 3072 ceiling 3071 MiB, drop bursts on 32/67 lines (max 48.8/frame, median 0.00) same shape as s33-mips3072; meshreport silent (off); card budget 14,757 MB; 0 faults; owner: textures clean |
| s34-meshexact-1 | 2026-12-22 15:55 | `1067d0bf` | the launcher defaults + `LARP_MESH_EXACT=1` (exact lowering + the s34 host meshreport binder) | 34.10 | 29.4 | 64 | **0/0** | 6,252 | 4.2 · 0.2 · 0.0 | **VOID** — owner: one black texture at the end of the run; the same binary/route with the switch off (`s34-default-1`) was clean -> attributed to `LARP_MESH_EXACT=1`; binder line present (`slot=4`); mesh exact 6,694 (100.0 %), fallback 0 []; 34.10 ms, buckets 31.8/35.0/38.8 |
| s34-combined-1 | 2026-12-22 16:07 | `1067d0bf` | the launcher defaults + `LARP_SHADER_OPT=6271` (`mips=3072` via play.conf; re-translates) | 32.35 | 30.9 | 64 | **0/0** | 6,015 | 3.5 · 0.2 · 0.0 | valid-world-run — clean repeat of the void s33-mips3072-opt6271 (no 117-hitch stall): 32.35 ms, buckets 31.2/33.3/41.1 vs `s34-default-1` 30.2/34.0/40.2 and `s33-opt6271` 29.9/34.6/40.5; 29 hitch WARNs (`s34-default-1` 30); cache re-key 19,549 files then none; native-16 off (lacks 1024); 0 faults; owner: picture looked good |
| ref-ahead-off-1 | 2026-12-18 02:16 | `9c079212` | `LARP_SUBMIT_AHEAD=0` (LARP_FED_GPU_UPLOAD=1, LARP_HOST_FLOAT=24) + `LARP_CARD_TIMES=1`; the reference route | 31.8 | 31.4 | 43 | **0/0** | 6,671 | 3.4 · 0.2 · 0.0 | **T30-8 off arm**: submitahead line absent (0 lines); draw-matched vs `ref-default-1`: 6–8k 34.60 (n=12) vs 34.80 (n=9), 8–9.5k 34.70 (n=10) vs 34.50 (n=14), 9.5k+ 34.95 (n=2) — within noise of the on arm at this route; p90 36.1, max 40.6, worst frame 185.7 ms; between lists 4.18 (unsent 1.94, snb 1.68 / copy wait 1.54), pair 4.91, graphics queue 30.00, direct 91.98 % in place |
| ref-fed-off-1 | 2026-12-18 02:10 | `9c079212` | `LARP_FED_GPU_UPLOAD=0` (LARP_SUBMIT_AHEAD=1, LARP_HOST_FLOAT=24) + `LARP_CARD_TIMES=1`; the reference route; the first attempt aborted (owner died in-game; kept as `ref-fed-off-1.attempt-1`) | 31.35 | 31.85 | 36 | **0/0** | 6,016 | 5.0 · 0.3 · 0.0 | **T30-8 off arm**: the fed heap's "is on" line absent; copy queue fed class **1,702.8 copies (29.69 MB)** vs `ref-default-1`'s 575.3 (0.27 MB); preparing median 5.15 vs 3.75 ms. Whole-run median scene-confounded (draws 6,016 vs 7,346); draw-matched 8–9.5k **36.05 (n=6) vs 34.50 (n=14) — ~1.5 ms worse off**; p90 36.6, max 38.6, worst frame 185.6 ms |
| ref-default-1 | 2026-12-18 02:00 | `9c079212` | the launcher defaults (both levers on) + `LARP_CARD_TIMES=1`; the reference route (mission entrance, building exit, the drive); the first attempt aborted at the entrance (kept as `ref-default-1.attempt-1`) | 34.0 | 29.4 | 36 | **0/0** | 7,346 | 3.7 · 0.2 · 0.0 | **T30-8 baseline arm**: p90 37.5, max 41.3 (24.2 fps), worst frame 195.7 ms; graphics queue 30.51 ms, heavy pair 4.92, between lists 4.53 (unsent 2.22, snb 1.71 / copy wait 1.55), direct 89.84 % in place, submit-ahead 0.147 ms present wait; the owner: the building-exit drop ~25–26 fps (was ~21); pairs with `ref-fed-off-1` / `ref-ahead-off-1` |
| dense-dump-1 | 2026-12-18 01:41 | `9c079212` | the launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1 LARP_SHADER_SAVE=…/shader-dump-dense-dump-1`; the reference spot, a drive, then the dense spot | 31.4 | 31.9 | 109 | **0/0** | 4,901 | 3.1 · 0.2 · 0.0 | **T30-18/T30-9 follow-up: the fresh post-bits-3+4 shader dump, and a frame read on the four lever lanes**: p90 36.0, max 43.1 (23.2 fps), worst frame 420.3 ms; route: the reference spot (~4,800 draws, 01:45:19–01:49:33) at 31–33 ms (31–32 fps), a drive (1k–8k draws, 22–32 ms), the dense spot (8–10k draws) at 33–36 ms; dense spot ≥6000 draws (n=32) median **34.9 ms / 28.7 fps**, buckets 6–7k 38.0 (n=3), 7–8k 36.1, 8–9.5k 34.4, 9.5k+ 35.6; entry drop worst sample 43.1 ms / 23.2 fps vs `dense-levers-2`'s 48.1 / 20.8 (owner: 25 fps vs 21); **dump: pixel `4a399c417a239bc8.dxil` 25,709 → 22,785 B, vertex `5d627391703fcb4c.dxil` 43,640 → 37,792 B** — post-bits-3+4 shapes, a dig reads them |
| dense-fasts-1 | 2026-12-17 19:18 | `a792e161` | the launcher defaults + `LARP_HOST_FLOAT=24` (bits 3+4) + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1`; retranslated at launch | 34.2 | 29.3 | 37 | **0/0** | 6,524 | 5.9 · 0.3 · 0.0 | **T30-24a, the fast bits — the pair drops 6.56 → 4.89 ms (max 6.59, −25 %)**: buckets 6–7k 33.4 ms (30.1 fps), 7–8k 38.3, 8–9.5k 37.5, 9.5k+ 36.1 — 29.3 fps median; graphics queue 30.89 ms; worst 1,440.9 ms is the owner's alt-tab out and back at the start (ignored); picture not read by the orchestrator; no crash |
| dense-fed-1 | 2026-12-17 19:32 | `a792e161` | the launcher defaults + `LARP_FED_GPU_UPLOAD=1 LARP_PASS_NAME=1 LARP_CARD_TIMES=1` | 35.5 | 28.2 | 33 | **0/0** | 7,659 | 4.6 · 0.2 · 0.0 | **T30-24b: the mechanism ran, the frame is within noise of `dense-verify-1`** — `heapfeed::direct` 7,667 ranges (28.76 MB), 87.28 % in place; prepare 4.6 ms (was 5.6); behind-copy-queue 0.829 (was 1.303); graphics queue 33.23; worst 163.3 ms; no crash |
| dense-ahead-1 | 2026-12-17 19:41 | `a792e161` | the launcher defaults + `LARP_SUBMIT_AHEAD=1 LARP_PASS_NAME=1 LARP_CARD_TIMES=1` | 34.3 | 29.1 | 35 | **0/0** | 7,198 | 5.6 · 0.2 · 0.0 | **T30-24c: the telemetry is healthy and the unsent gap is gone** — 8.0 submissions (206.9 lists), 0.898 ms lists + **0.057 ms present wait** (not the old build's 10.15), between lists 1.782 (vs 2.27), sent-not-begun 1.221; buckets 36.1 / 40.6 / 34.8 (28.8 fps) / 44.1 (n=2); median slightly under `dense-verify-1`, within scene noise; no deadlock, worst 189.0 ms |
| dense-copywait-1 | 2026-12-17 19:46 | `a792e161` | the launcher defaults + `LARP_COPY_WAIT_SMART=1 LARP_PASS_NAME=1 LARP_CARD_TIMES=1` | 36.0 | 27.8 | 33 | **0/0** | 7,125 | 5.7 · 0.2 · 0.0 | **T30-24d: no change (0.0 skipped in the dense scene; 1.5–1.8/frame only in the menu/loading)**; the owner saw 1–2 big stutters: the worst frame 1,073.3 ms was **1,056.2 ms preparing** in a one-frame window at 5,039 draws with the mip store at 1,966 of 2,048 MiB and 0.48 dropped — a layer preparing/mip-store stall, not the switch (skips 0.0 then); earlier 5,907.1 ms frame is the world load |
| dense-hostfloat-1 | 2026-12-17 18:09 | `38541b78` | the launcher defaults + `LARP_HOST_FLOAT=1` (bits 0–2) + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1`; retranslated at launch | 35.35 | 28.25 | 44 | **0/0** | — | — | **T30-19 arm: no measurable change** — heavy pair 6.61 ms median (max 8.76) against `dense-verify-1`'s 6.56; frame buckets 35.3/37.2/35.5/37.9 ms vs 34.9/39.2/37.9/35.9 — same family, scene differs (the dig predicted ~1.3 % for bit 0, ~0 for bits 1/2); graphics queue 32.15 ms; no validator/refusal warnings, no crash |
| dense-probe-1 | 2026-12-17 18:02 | `38541b78` | the launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1 LARP_SHADOW_PS_PROBE=1` + `LARP_SHADER_SAVE` — the measurement-only pixel probe (shadows wrong by design); ~6 min, owner at the dense spot | 35.8 | 27.9 | 34 | **0/0** | — | 5.7 · 0.3 · 0.0 | **T30-18 PS-share read**: the probe replaced `4a399c417a239bc8` pixel; the heavy pair **vanished from the card-time list** (top-8 sum 0.43 ms against 6.564 ms in `dense-verify-1`) — **the whole 6.56 ms was the pixel stage**. The graphics queue fell **32.51 → 26.87 ms**, but the frame stayed 35.8 ms: the card is now starved — between-lists gaps **9.407 ms** (submission not yet sent 5.065, sent and not begun 3.744, copy-queue wait 3.079). `dense-verify-1` was GPU-near-saturated (32.5 of 35 ms); with the PS cut, CPU/submission pacing binds. Fresh post-f16 dumps saved (38,180); no crash |
| dense-verify-1 | 2026-12-17 17:38 | `38541b78` | the launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1` on the batch-2 build (f16 #3825, cfg-opt, legacy-mul; all probes off); a short sitting ~3 min at the dense spot | 35.0 | 28.6 | 33 | **0/0** | 6,885 | 5.6 · 0.2 · 0.0 | **T30-9 dense A/B of the f16 build**: draw-matched against `dense-profile-1`, the heavy pair (5d627391 + 4a399c41) summed across its four keys fell **12.91 → 6.56 ms median** (max 8.4) — down 49 %; frame by draw bucket 6000–7000 39.4 → 34.9 ms (28.6 fps), 7000–8000 43.0 → 39.2, 8000–9500 42.4 → 37.9, 9500+ 43.5 → 35.9 — **22–24 → 26–28.6 fps**. Depth clause identifies the four keys (write all, func less, cull none, clip off, bias 0, clamp 0.00225/0.003/0.003/0.00375, slope 2.084/1.813/2.266/2.266). prep 5.6 ms (was 4.0–5.2), GPU column ~0 (was 4.9–7.4) — watch. Not yet 30 fps: ~3–6 ms to find; picture not read by the orchestrator |
| dense-profile-1 | 2026-12-17 15:49 | `bec81250` | the launcher defaults + `LARP_PASS_NAME=1 LARP_CARD_TIMES=1 LARP_PASS_COUNTS=1` + `LARP_SHADER_SAVE` (the first launch after the cfg-opt retranslate, 18,710 shaders saved); the owner sat at one spot ~22 min, camera auto-panned after a while | 41.95 | 23.85 | 260 | **0/0** | 8,258 | 4.8 · 0.2 · 4.6 | **T30-1, the dense read**: dense window 16:03:26–16:25:06 (126 lines at 22–24.5 fps, >6,000 draws) median 42.15 ms; the heavy pair is still vertex `5d627391703fcb4c` + pixel `4a399c417a239bc8` (targets none, depth D16_UNORM, triangle list) across **four pipeline keys** (336dd8e0, 180abb3d, c47b8254, 30d905f9): **12.24 ms a frame median** (max 23.2) — 29 % of the frame; last line 5.343 + 5.123 + 2.983 + 0.640 ms. `LARP_PASS_COUNTS`: ~375 indirect executions a frame for the pair (four variants summed), **argument records not read** (no CPU-readable host copy). Mapping line printed; `4a399c417a239bc8.pixel.dxil` and `5d627391703fcb4c.vertex.dxil` dumped; topology raw 3 and 19; worst frame 177.1 ms; no crash |
| topology-1 | 2026-12-17 14:31 | `6104703c` | the launcher defaults + `LARP_PASS_NAME=1`; driven by the owner | 41.2 | 24.3 | 34 | **0/0** | 7,913 | 5.2 · 0.2 · 4.0 | **S26 arm**: the topology line read two raw subobject-14 values — raw **3** → host 3 (triangle), rectangle geometry stage branch not taken; raw **19** → host 3 (triangle), rectangle geometry stage branch taken; raw 17 never appeared, raw 32 not seen in this route (the quad PSO type stays unobserved); zero rectangle fallback warnings; worst frame 237.5 ms; no crash, no device removal |
| scouts-regress-1 | 2026-12-17 12:38 | `4b7b0973` | the three scout merges on master — `LARP_LOG_FILE`, `LARP_COPY_SLAB`, the `by_hash` data, the sampler sanitise, three warm-manifest identity fixes, zh-CN/TW, the D3D12 spec guards, the fed-heap runtime write, alias-view refresh, `SetThreadAffinityMask`, the thick 3D slab layout; the owner's route, ~5 min | 34.9 | 28.7 | 46 | **0/0** | 5,783 | 4.8 · 0.2 · 2.9 | **the regression check for the merged scouts**: no crash, no device removal, 0 faults, the picture clean; the dense busy spot read 44–46 ms to the owner against 42–44 pre-merge dense — in family; one startup stall (frame 237, during the load) |

**The 2026-12-13 batch (the five rows above)** ran the launcher's own defaults, uncapped, 8–12 minutes
each, with the instruments on. Three things came out of it. The launcher's read-back holds in every run.
`LARP_KEEP_WORLD_LOAD=1` shortens the entry interval 2.7× at no memory cost — but one entry in the batch
followed a warm-manifest re-describe (62,335 pipelines being made) and another did not, because the
manifest's identity list does not name the switches we export: that is the confound the vodka scout found
and it must be fixed before any entry comparison is trusted. And the dense area's frame is one pixel
program, not the layer — which is where the next build has to aim.

**Samples** is the run's in-world sample count (each a ~1 s mean); every row's worst single frame is
in its verdict, and the record's `worst_frame_ms` is the authority. **>60 S/I** is the record's
`samples_over_ms` / `intervals_over_ms` counts: the stall runs do sample over 60 ms, because a 5 s mean
carrying a 3 s freeze is over it — the
stall notes, not the sample statistics, say what the frame was. The em dashes in **Draws** and
**prep · copies · GPU** are *not tracked* for these rows: the harness reads both from the run's log and
the record has no field for either, so neither is invented here (see
[What a record contains](#what-a-record-contains)).

**2026-12-17 — diagnostic arms dropped.** The bisect, probe and experiment arms that never went
into the store stay out of it and off this page by the owner's decision: `barrier-merge-on-1`,
`barrier-merge-off-1`, `s13fix-1`, `cbvmade-1`, `nos6-1`, `nos6-nos13-1`, `probe-heap-cbv-1`,
`probe-pick-1`, `s13reverted-1`, `s13restore-1`, and the older unrecorded arms `fourlanes-1`,
`keptmips2048-2`, `ninelanes-1`, `prebatch-1`, `stutter-all-in`, `stutter-cpu`. Each keeps its
log and conditions file under the session's run directory; the s13 arms' outcomes are written up in
the 2026-12-15 and 2026-12-17 session logs.

### Base larpcity/larp `645cc19` + our delta (2026-12-08, master `c3321854`, binary `81a7c64c…` from `cd6c9620`)

| Run | Started | Commit | Launch config and levers | Samples · span · line | Median ms | fps | p90 ms | Worst ms | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| base-645cc19-validation | 2026-12-08 15:34 | `669b86ef` | series-x 3840×2160 · RT auto · FG off · upscaler off · scale quality · cap 60 · preload 8 · pipeline wait 8 · **cold pipeline cache** | 24 · 122 s · 5 s | 29.4 | 34.0 | 30.8 | 320 | 0/0 | 3,933 | 5.1 · 0.1 · 0.3 (0.2 MB) | exploratory — 24 samples, under the gate |
| base-645cc19-rebaseline | 2026-12-08 19:28 | `da272d9b` | as above, **warm cache** | 18 · 92 s · 5 s | 30.0 | 33.3 | 32.2 | 125 | 0/0 | 3,690 | 5.1 · 0.1 · 0.6 (0.2 MB) | exploratory — 18 samples |
| u4-rebaseline | 2026-12-08 21:12 | `cd6c9620` | defaults · **borderless** (`LARP_DISPLAY_MODE=borderless`) | 42 · 213 s · 5 s | 27.8 | 36.0 | 29.6 | 286 | 0/0 | 5,115 | 4.8 · 0.1 · 0.7 (0.3 MB) | valid-world-run — U4 anchor; window closed, no title-exit line |
| u1-entry-default-1 | 2026-12-08 21:19 | `cd6c9620` | defaults · borderless | 53 · 269 s · 5 s | 28.3 | 35.3 | 29.1 | 236 | 0/0 | 5,690 | 4.5 · 0.1 · 0.7 (0.3 MB) | valid-world-run — U1 A/1; the entry interval is the worst |
| u1-entry-default-2 | 2026-12-08 21:26 | `cd6c9620` | defaults · borderless | 51 · 259 s · 5 s | 28.9 | 34.6 | 31.4 | 929 | 0/0 | 6,789 | 5.2 · 0.1 · 0.4 (0.3 MB) | valid-world-run — U1 A/2; entry worst, one interval over 600 ms |
| u1-entry-keepworld-1 | 2026-12-08 21:31 | `cd6c9620` | defaults · borderless · `LARP_KEEP_WORLD_LOAD=1` | 39 · 198 s · 5 s | 28.5 | 35.1 | 31.0 | 348 | 0/0 | 5,125 | 5.3 · 0.1 · 0.6 (0.3 MB) | valid-world-run — U1 B/1; kept 217 of 256 world-load PSOs, entry not worst |
| u1-entry-keepworld-2 | 2026-12-08 21:37 | `cd6c9620` | defaults · borderless · `LARP_KEEP_WORLD_LOAD=1` | 42 · 213 s · 5 s | 28.4 | 35.1 | 32.9 | 313 | 0/0 | 5,394 | 5.2 · 0.1 · 0.4 (0.3 MB) | valid-world-run — U1 B/2; kept 217/256, entry worst, no interval over 600 ms |
| u6-present-1 | 2026-12-08 21:42 | `cd6c9620` | defaults · borderless | 37 · 189 s · 5 s | 28.1 | 35.5 | 31.4 | 990 | 0/0 | 5,352 | 5.4 · 0.1 · 0.1 (0.3 MB) | valid-world-run — U6 pair 1; interval medians 24.2 / p90 28.1 |
| u6-present-2 | 2026-12-08 21:48 | `cd6c9620` | defaults · borderless | 57 · 290 s · 5 s | 29.8 | 33.5 | 33.0 | 558 | 0/0 | 5,576 | 5.4 · 0.1 · 1.0 (0.3 MB) | valid-world-run — U6 pair 2; interval medians 25.9 / p90 29.5 |
| u5-keptmips-cut | 2026-12-08 21:55 | `cd6c9620` | defaults · borderless · `LARP_KEPT_MIPS_MB=256` | 47 · 239 s · 5 s | 28.8 | 34.7 | 30.5 | 422 | 0/0 | 5,389 | 5.1 · 0.1 · 0.4 (0.3 MB) | valid-world-run — U5; ceiling line `mb=256`; no streamed-memory refusals; VRAM peak 12,976 of 14,531 MB (cut not confirmed reached) |
| u7-refusals-cold | 2026-12-08 22:17 | `cd6c9620` | defaults · **cold pipeline cache** (`cold-u7`, empty at start) | 57 · 290 s · 5 s | 29.3 | 34.2 | 30.7 | 298 | 0/0 | 5,790 | 4.6 · 0.1 · 1.3 (0.3 MB) | valid-world-run — U7; **0 refusals**, `made=6062`, 5.7 GB of blobs written |
| n2-keys | 2026-12-08 22:23 | `cd6c9620` | defaults · borderless · keys F8 ×2, F11, F12 ×5 | 42 · 214 s · 5 s | 30.5 | 32.8 | 35.4 | 1,505 | 0/0 | 5,422 | 5.7 · 0.1 · 1.7 (0.3 MB) | valid-world-run — F11 printed `first_person off -> on` (written to settings.ini), F12 printed five cycles; F8's panel prints nothing (visual only) |
| a5-paused-loan-2 | 2026-12-08 22:24 | `cd6c9620` | defaults · borderless · `--stream-budget 2000` | 42 · 213 s · 5 s | 29.0 | 34.6 | 32.0 | 213 | 0/0 | 5,888 | 5.5 · 0.1 · 0.8 (0.3 MB) | valid-world-run — A5; pool lowered 6236 → 2000 MB, refusals counted (243,423 at the start), and on the Esc pause `lending past the budget in_use_mb=1999 … loan_mb=384`, ended on unpause |
| features | 2026-12-08 19:32 | `da272d9b` | defaults + `LARP_NO_LIVE_QUADS=1` · `LARP_AMD_SPLIT_JOINS=1` · `--stream-budget 2000` | 42 · 213 s · 5 s | 29.4 | 34.0 | 31.6 | 280 | 0/0 | 4,723 | 4.6 · 0.1 · 2.0 (0.3 MB) | not recorded — lever exercise; the lowered pool refused 37,902 requests / 4,817 MB (quality visibly down) |
| features-nobudget | 2026-12-08 19:42 | `da272d9b` | as above, the title's own budget | 72 · 365 s · 5 s | 28.3 | 35.4 | 30.1 | 150 | 0/0 | 5,099 | 3.7 · 0.1 · 0.5 (0.3 MB) | not recorded — same levers clean, quality back to normal; the budget was the whole cause |
| fsr-fg | 2026-12-08 19:52 | `da272d9b` | `LARP_UPSCALER=fsr` · `LARP_FSR_PATH=…/Larp/bin/fsr` · generator FSR · F7 → 2x → off | 29 · 148 s · 5 s | 36.6 | 27.3 | 39.6 | 232 | 0/0 | 4,807 | 6.0 · 0.1 · 1.1 (0.3 MB) | not recorded — 2x presented 50.4 fps; artifacts on quick camera moves, FG stays off (F1) |

Not in the table, for the record: `u4-rebaseline-attempt0` (windowed, stopped on the switch to borderless after 37 in-world samples, killed, unrecorded — `u4-rebaseline-attempt0-windowed.log`) and `a5-paused-loan` attempt 1 (the budget lever did not take; its content is the `n2-keys` row, and the arm itself is answered by `a5-paused-loan-2`).

### Master after the seven imports (2026-12-09, master `190df544`, binary `8fdd3860…` from `5785794b`)

| Run | Started | Commit | Launch config and levers | Samples · span · line | Median ms | fps | p90 ms | Worst ms | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| sparse-on-tiles-default | 2026-12-09 01:16 | `5785794b` | series-x 3840×2160 · RT auto · FG off · upscaler off · cap 60 · preload 8 · borderless · **`LARP_WINE_NO_SPARSE=0`** | 43 · 219 s · 5 s | 29.9 | 33.5 | 34.9 | 253 | 0/0 | 6,644 | 6.5 · 0.1 · 1.3 (0.3 MB) | valid-world-run — payload arm A: sparse on, reserved buffers mapped; the mission moved the scene (draws 1,493 → 11,391) |
| sparse-on-tiles-off | 2026-12-09 01:24 | `5785794b` | as above + **`LARP_TILES_AFTER_COPIES=0`** | 51 · 259 s · 5 s | 29.3 | 34.1 | 31.5 | 324 | 0/0 | 5,138 | 5.8 · 0.1 · 0.6 (0.3 MB) | valid-world-run — arm B; pair within 2 % median and 10 % p90; no corruption, no faults |

| play-2026-12-09 | 2026-12-09 01:42 | `190df544` | series-x 3840×2160 · RT auto · FG off · upscaler off · cap 60 · preload 8 · borderless · default stack | 917 · 4,669 s · 5 s | 31.7 | 31.5 | 42.6 | 1,451 | 0/0 | 4976 | 8.3 · 0.1 · 0.4 (0.3 MB) | valid-world-run — 78 min unscripted play; VRAM plateaued at 16.96 GB of a 16.37 GB budget; ended when the display slept (X BadWindow, see the note), not by a layer fault |

| f3-long-run | 2026-12-10 12:47 | `ce2e63ae` | default stack · `LARP_ALIAS_SHARE=1` · stage sweep | 1,379 · 6,994 s · 5 s | 28.2 | 35.5 | 35.2 | 436 | 0/0 | 5,375 | 5.0 · 0.1 · 0.4 (0.3 MB) | valid-world-run (aborted by X11 at 4h17m) — first 20 min: median 28.9, p99 38.3, longest med 43.2; last 20 min: median 25.6, p99 29.4, longest med 31.1; VRAM flat 13.15 of 15.15 GB; RSS plateaued ~7.3 GB; ended on `BadRRCrtc` (Wine RandR), no layer fault |

The pair decides `be97eb5` only: both are sparse-on, so their difference is the tile-map wait, not
sparse itself. The anchor above (`u4-rebaseline`, sparse off) is a different scene and is not
subtracted from them.

### Master after the night lanes (2026-12-09/10, binary `07a9f693…`)

| Run | Started | Commit | Launch config and levers | Samples · span · line | Median ms | fps | p90 ms | Worst ms | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| cardtimes-polls | 2026-12-09 15:07 | `78d6f2e9` | default stack · **`LARP_CARD_TIMES=1`** | 128 · 651 s · 5 s | 35.0 | 28.6 | 42.4 | 440 | 0/0 | 8,109 | 10.7 · 0.1 · 0.0 (0.3 MB) | valid-world-run — answered the pacing question: the origin is *polled* (1 poll/frame), so `LARP_EVEN_PACING` cannot act; the 30-fps A/B is cancelled. Its median includes the per-call timing overhead |
| alias-share-on | 2026-12-09 15:24 | `78d6f2e9` | default stack + **`LARP_ALIAS_SHARE=1`** | 5,815 · 29,369 s · 5 s | 16.7 | 60.0 | 35.0 | 1,808 | 0/0 | 227 | 0.9 · 0.1 · 0.0 (0.2 MB) | valid-world-run — 9h18m of play; **VRAM peak 14,632 MB of ~15,000 (97.5%)**; the median is the locked cutscene/TV band: windows at 3k+ draws read 31.0 ms, 5k+ 33.6, 7k+ 35.9 |
| alias-share-off | 2026-12-10 00:47 | `78d6f2e9` | default stack (control) | 1,223 · 6,222 s · 5 s | 32.9 | 30.4 | 39.8 | 1,557 | 0/0 | 5,598 | 8.3 · 0.1 · 0.3 (0.3 MB) | valid-world-run — the control: VRAM climbs **932 → 11.9 → 15.0 → 15.5 → 16.1 → 16,800 MB**, over its 16,368 budget (102.6%) |
| slots-respawn | 2026-12-10 12:03 | `78d6f2e9` | default stack | 77 · 392 s · 5 s | 31.3 | 32.0 | 39.0 | 338 | 0/0 | 5,580 | 6.0 · 0.1 · 0.3 (0.3 MB) | valid-world-run — the slot walk fired twice: `slots=20 … textures=2`, `slots=30 … textures=3`, `not_counted_made=0`; no faults |

The alias pair is the arm that matters: two default-stack sessions (this control and the earlier
78-minute play) both ended **above** their budgets, and the one sharing session stayed **under** it
for nine hours. The caveats are the differing durations and the moving reported budget; the
direction matches issue #4053.

### Base larp v1.1.8 (2026-12-06/07), the tree's history before the rebase

| Run | Started | Commit | Launch config and levers | Samples · span · line | Median ms | fps | p90 ms | Worst ms | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| cnf-compare-run1 | 2026-12-06 12:36 | `84241f6d` | series-x 3840×2160 · RT on (layer default) · FG off · upscaler off · cap 60 · cold cache | 87 · 459 s · 1 s | 30.7 | 32.5 | 111.2 | 9,571 | 18/10 | 3,318 | 5.2 · 0.1 · 0.9 (0.2 MB) | valid-world-run — exploratory (prologue, scene moves) |
| run2-main-prologue | 2026-12-06 16:35 | `5e8833d4` | RT on · FG off · upscaler auto · cap 60 | 13 · 76 s · 1 s | 29.0 | 34.4 | 133.7 | 7,332 | 4/2 | 726–5,361 (moving) | 5.7 · 0.1 · 0.7 (0.3 MB) | exploratory — under the gate, scene moving |
| run3-halvesum | 2026-12-06 17:57 | `98fbc9ff` | + `half_sum` + `0aa793` replacement | 48 · 248 s · 1 s | 27.6 | 36.2 | 68.2 | 6,110 | 6/4 | 3,066 | 5.3 · 0.1 · 1.6 (0.3 MB) | valid-world-run — first cold run with the new programs |
| run5-n3-reference | 2026-12-06 19:37 | `1b2ff042` | reference spot | 50 · 254 s · 1 s | 27.4 | 36.6 | 32.5 | 739 | 0/0 | 3,168 | 5.5 · 0.1 · 1.2 (0.3 MB) | valid-world-run — **the v1.1.8 reference** |
| run6-pipeline-wait | 2026-12-06 19:54 | `1b2ff042` | `LARP_PIPELINE_WAIT_MS=8` | 53 · 269 s · 1 s | 27.4 | 36.5 | 33.6 | 475 | 0/0 | 3,200 | 5.4 · 0.1 · 1.9 (0.3 MB) | valid-world-run — halved the one large frame |
| run7-staging-128 | 2026-12-06 19:54 | `1b2ff042` | `LARP_DSTORAGE_STAGING_MB=128` | 47 · 239 s · 1 s | 28.0 | 35.7 | 32.3 | 1,108 | 0/0 | 3,116 | 5.4 · 0.1 · 2.2 (0.3 MB) | valid-world-run — the worst tail of the three |
| run10-dip-probe | 2026-12-06 | N/T | `LARP_STALL_S=1` · `LARP_CARD_TIMES=1` | N/T · N/T · 1 s | N/T | N/T | N/T | 1,102 | N/T | N/T | N/T | not recorded — diagnostic probe; a pipeline made on the title's thread |
| run11-pipeline-budget | 2026-12-06 | N/T | `LARP_PIPELINE_WAIT_MS=8` | 19 · N/T · 1 s | N/T | N/T | N/T | 270 | N/T | N/T | N/T | not recorded — mitigation, 2 dropped draws |
| run14-texture-full | 2026-12-07 00:08 | `2f31dd8f` | `texture_detail=full` | 49 · 249 s · 1 s | 28.2 | 35.4 | 31.6 | 553 | 0/0 | 4,736 | 4.6 · 0.1 · 0.0 (0.3 MB) | valid-world-run — A/B pair with run15 |
| run15-texture-1down | 2026-12-07 00:15 | `2f31dd8f` | `texture_detail=1 level down` | 23 · 117 s · 1 s | 29.7 | 33.7 | 33.1 | 315 | 0/0 | 3,987 | 4.7 · 0.1 · 0.0 (0.3 MB) | exploratory — under the gate, 16% lighter scene |

### Old base, for the copies

| Run | Started | Commit | Launch config | Samples · span · line | Median ms | fps | p90 ms | Worst ms | >60 S/I | Draws | prep · copies · GPU | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| run143 (old tree) | 2026-12-06 | `3f1b07c3` | series-x 3840×2160 · **RT off** · upscaler the title's own · no cap | 34 · N/T · N/T | 87.2 | N/T | 98.0 | N/T | N/T | 3,383 | N/T · 26.1 · N/T (44 MB) · copy-back 21.5 | valid (old instrumentation) |

The old tree's own store (`run-dirs/performance.jsonl`, 57 records on the victory-trace schema) is
not extended and is not tabulated here; `run143` is the one number it contributes to this page.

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
run, which one 4-minute run per arm cannot resolve. **Defaults as of that night stayed** (wait budget unset, staging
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

## Upstream watch — the upstreams and rivals we scout for cherry-picks

The tree's policy is cherry-picks, never a base move (`TODO.md`, `2026-12-08-upstream-take.md`), so
scouting the upstreams is recurring work. This table is the record of the last look at each, so the next
session starts where the last one stopped instead of re-cloning. **Refresh before reading**: the
upstreams are clean clones beside the repository since 2026-12-13, and the rival `../pengvin` since
2026-12-22 (`../larp`, `../larp-amd`, `../vodka`, `../pengvin` — the map is `../NOTES.md`), so `git -C ../larp fetch origin` then the range `645cc19..origin/main`, and
`git ls-remote <url> HEAD` for the other two; update the row with the scouted commit and date.

| Repository | What it is | **Last scouted** | To refresh | What we know is in it | Taken / queued |
|---|---|---|---|---|---|
| [`larpcity/larp`](https://github.com/larpcity/larp) | the base this tree is built on | **`3f9b8d5c`, 2026-12-22 — forge `git.larpcity.xyz/larpcity/larp` main; 261 commits / +102k −6.7k since `68c00690`, new tag `v1.4-rc.3` at `5b93652c` (2026-12-22); GitHub still 451/403; PR catalogue issue #4765 unchanged since 12-15; 2,358 `refs/pull/*` heads. 2026-12-22 scout read the range at code `1067d0bf` — report 2026-12-22-scout-larp.md** | `git -C ../larp fetch https://git.larpcity.xyz/larpcity/larp main:refs/remotes/mirror/main`, then `68c00690..mirror/main` | picks (apply-checked at `1067d0bf`): `3c67d698` (#433) xasync queue-termination self-deadlock (3 rejects, ~120 lines); `5fa4c848` (#412) global UAV barrier ahead of RT decode/instance passes (AMD correctness, ~40 lines into `record_jobs`); `a14db0e1` (#320) skip piece overlap scans when diagnostics off (~15 lines; coordinate with `s35` pieces); `0e0c84d2`+`28141822` (#665/#707) mip completion mask + incomplete-upgrade chain guard (needs `Store::deferred`); `c3208d14` (#438) mips `cover()` alloc-free (CLEAN); `9c0d8586` (#552) release submission lock before `WHY_MOST` wait (coordinate with `s35-prepsend`); `49a3c743` (#445) root constants inline (CLEAN); `1c87fcab` (#306) sparse off-lock tile allocation + coalesced `UpdateTileMappings` (CLEAN, 290 lines); shader: `b55d47b4` (#309) `perm.rs` indexed-read/M0 fold, `5c252054` (#313) shadow-ray replacement tile sync (CLEAN), `471dcdfa` (#601) ubfe opcode 52 fix (14 lines — our tree has the wrong literal), `eb62e889` (#460) plane bytecode cache, `435bdeda` (#549) replacement-shader atomics (CLEAN); also `93c1b0f8` (#706) D16_S8→D24_S8 depth-bias rescale, `b252695e` (#338) descriptor-change runs for the dense heap pass, `b33f5e78` (#594) CLEAN — **owner triage pending** | earlier: **queued** as S1–S9, S11, S12 (closed 2026-12-22); **taken**: the six fixes and the sampler; **read and closed**: `2e1e205`, `58a733c`, `fdfe2bd` |
| [`iceboerg00/larp-amd`](https://github.com/iceboerg00/larp-amd) | AMD-focused fork of `larpcity/larp`; only `main` moves — `stable` and `strides-keep` are 248 and 237 commits behind `6b5c936` with nothing of their own | **`b6f89491` (`main`), 2026-12-22 re-read — unchanged**: the mirror `git.gtahub.st/github/iceboerg00--larp-amd` answers but is frozen at 2026-12-16 (fetch = `b6f89491`, 0 new commits; 19 releases latest amd-4.7.4; 145 open PRs / 168 closed / 184 open issues — identical to 12-18); GitHub still 451. Report 2026-12-22-scout-larp-amd.md: no new pick; correction — #1460/#1447 `LARP_MESH_DRAIN` programs ARE dispatched in our dense run (all five), still not a pick (Windows driver-timeout class), kept as the contingency recipe | `git -C ../larp-amd fetch https://git.gtahub.st/github/iceboerg00--larp-amd main` (GitHub 451/403), then the mirror's PRs/issues | three transferable hunks: **CBV-vs-buffer-view slot discrimination** (reading a texture/null descriptor as a CBV **faults on RDNA**, and our `lower.rs` carries the pre-fix code verbatim), **globally coherent UAVs across `s_barrier`** (names our own `0aa793`), **`LARP_FED_GPU_UPLOAD`** (the fed heap written in mapped memory — deletes the 4,302 copies a frame); plus a 180 s give-up guard for an unbounded hold, and `LARP_BARRIER_MERGE` | **2026-12-22: nothing new** (frozen); the ranked 12-18 list stays closed; #1324/#1394 facial gate N/A (our replacement has no vendor/Wine gate), #1293 PCIe check N/A-if-x1, #1456 gives the prep_send lane a shape (0.6–2.0 s copy bursts right after a save/loading screen) |
| [`skuza-oss/vodka`](https://github.com/skuza-oss/vodka) | Windows/NVIDIA-first fork of `larp`, now with Radeon and Linux support; "high-performance" | **`e71f45ab` (v0.9.0), 2026-12-22** — range `6a4f304..origin/main` = 555 commits / 517 files (tags v0.8.0, v0.8.1, v0.9.0); report 2026-12-22-scout-vodka.md | `git -C ../vodka fetch origin` then `6a4f304..origin/main` | picks (new since `6a4f304`): `72b2921`+`a9ddea7` pieces system copy in place (`LARP_PIECES_READ_IN_PLACE`; 0.36 CPU-ms/frame; our `go_up` still uses `read_title`; same file as `s35-pieces-wait`); `b114e86` (#3431) per-thread watch read slots instead of global `SPANS` mutex (F3 9/9, single file `watch.rs`); `c54de2c` core (`LARP_UNLOCK_COPY_OFFLOCK`, ~1.3 CPU-ms/frame serialized; hand port ~250 lines, needs `a9ddea7`'s shadow per-copy lock); `a389ba2` sharded CPU texture-layout cache (F3 6/6); `82200c5` resource.rs lazy depth twins (#3748, F3 10/11); `c21b51c` pager shared 4 KiB slot resting; `3377e4e` CPU-mip detile once per slice; `7d50450` 2-line `texevents::left` lock skip. Tracker 2026-12-22: 1,320 open PRs / 2,250 open issues; new open PRs on hot paths: #5276 (`view_at` lock-free), #5273 (`HOST_WRITTEN_AT` scans), #5275 (card-constants cache), #5279 (`card_before` idle locks), #5282 (mip footprint batching), #5350, #5349, #5365/#5377, #5390, #5348, #5295, #1980; #3472 open — **owner triage pending** | earlier: **queued** as S18–S21 (closed 2026-12-22); **not applicable**: DLSS/RR/Frame Warp, `drivercache.rs`, amdxc64 guards, their Linux scripts |
| **PengVIn** (`rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b`, clone `../pengvin`, `https://oak.radicle.garden/z2K8fticzSEZb5PF9YDFk2GHY3V3b.git`) | Linux-native **rival re-implementation** (own Vulkan layer `pengvin-vk`, own GFX10→SPIR-V translator, own RADV fork; no Wine, no vkd3d), RDNA 2/3/4, optimised for RDNA4; no PR/issue tracker (Radicle) | **`2aba0df3` (v0.3.1), 2026-12-21 — first scan 2026-12-22** (26 commits, whole tree read; report 2026-12-22-scout-pengvin.md) | `git -C ../pengvin fetch origin` then `2aba0df3..origin/main` | ranked: a hand-written HLSL replacement for the dense shadow-caster PS `4a399c41` (the pair is 29 % of the dense frame; PengVIn's `native/` GLSL set is the semantic reference), five standalone Mesa fixes in `patches/upstream/` to check against our RADV 26.3.1 (ACO postRA mask-to-exec wave64, precise f2f16/FMA folding, lshl carry, uadd_carry), a GFX10 ISA interpreter + differential harness as a translator oracle, precompile from the title's shipped pipeline DB (`shaders.rpf` PS0), word-level `s_code_end` tail-patch technique | **first scan read — nothing taken**; not a cherry-pick source (different architecture), methods only |

Scouting notes for the series: `run-dirs/fleet/2026-12-11-vodka-scout.md` (vodka, in full), and the
commit lists in this table. A scout is read-only: nothing from these repositories is ever committed here
except a cherry-pick with its provenance in the message.

**2026-12-13 — the three ranges were read.** Three read-only scouts walked `94d17b1..65c6dc55`
(594 commits), `6b5c936..3b762b7` (3) and `8c65543..ad61e45` (43); the reports are
`run-dirs/fleet/2026-12-13-scout-{larp,larp-amd,vodka}.md` and the picks are the S rows of
[`work-register-2026-12-13.md`](work-register-2026-12-13.md). The finding that changes a previous
conclusion: `3771517c` (#6267) fixes a `metadata()`-per-read cost that the range check **we** took
(`2983973f`, upstream `9344c6e`, #5914) put under the read path — so the S1–S3 programme closed on a
binary carrying it, and C2 is re-openable by one run. The RDNA 2 world-entry crash fix the range is
famous for (`1a4d2dc5`) is already in our base, and the forks' amdxc64 / RX-6000 work is not ours to
take. **2026-12-18 — the three upstreams were read again.** GitHub blocks both larpcity/larp and iceboerg00/larp-amd (HTTPS 451, same 2026-12-15 notice; git 403). larp is live on its own forge (`git.larpcity.xyz/larpcity/larp`, main `68c00690`, 2026-12-17; 178 commits past `7a30928f`, 910 open PRs catalogued in issue #4765) and was read from there; larp-amd's mirror `git.gtahub.st/github/iceboerg00--larp-amd` still sits at `b6f89491` (0 new commits; 145 open PRs / 329 open issues unchanged) and was read for unpicked work; vodka fetched `bd9b7c2..6a4f304` (86 commits, v0.7.7) with its PR/issue tracker live. Reports: `run-dirs/fleet/2026-12-18-scout-{larp,larp-amd,vodka}.md`. **2026-12-22 — the three upstreams and the rival were read again.** larp forge main `3f9b8d5c` (261 commits since `68c00690`, tag `v1.4-rc.3`), larp-amd mirror unchanged at `b6f89491` (frozen 2026-12-16), vodka `e71f45ab` (v0.9.0, 555 commits since `6a4f304`), PengVIn first scan `2aba0df3` (v0.3.1, rival re-implementation). Reports: `run-dirs/fleet/2026-12-22-scout-{larp,larp-amd,vodka,pengvin}.md`.

`../NOTES.md` carries the same last-scouted rows.

## Closed queue (2026-12-22)

- **Dropped by the owner (2026-12-22): F1 — frame generation and F2 — RT parity**, with the rest of the
  old queue: not worth taking. New work comes only from the scout passes (starting 2026-12-22) and
  the four s35 lanes (`TODO.md` §Status).
- **S1 — closed at the variable level (2026-12-06).** Three runs at the reference spot (50/53/47
  samples) each show 0 samples over 60 ms; what remains is one frame of 0.5–1.1 s, varying run to
  run. `LARP_PIPELINE_WAIT_MS=8` cut it 739 → 475 ms for ~1 ms of frame-weighted mean;
  `LARP_DSTORAGE_STAGING_MB=128` had the worst tail of the three (1,108 ms). Defaults stayed then; the pipeline
wait budget's launcher default became 8 ms with the 2026-12-12 pipeline-wait lane. The
  remaining first-use events are S2/S3 work, not an environment variable.