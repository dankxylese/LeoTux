# N1 — the run harness (2026-12-06)

State: **GREEN after the third verifier's PASS**, residuals applied; branch `lane/n1-harness`, based
on master `d6239329`. No runtime was launched.

## What landed

- `scripts/larp_run.py` — standard-library-only harness, **schema 3**:
  - `parse LOG [--min-draws 100] [--slow-ms 60] [--min-samples 32]` prints one JSON summary.
    **A sample is the printed line: a ~1 s mean.** The layer resets its counters on any frame with
    ≥ 1 s elapsed (`host.rs:12806-12814`) and prints that value every ≥ 5 s (`host.rs:12972`).
    **An interval is the ~5 s between prints**, whose frame count comes from the companion
    `times between presents over N frames` line; `interval_ms = interval_seconds * 1000 /
    presents`.
  - `record SUMMARY [--store PATH] [--supersede RUN]` writes one schema-stable record; duplicate
    run names exit 3 unless superseded in place. The summary's shape and types, every `basis`
    key and `gate.samples == scope.samples` are validated before any write; `--store` at a
    directory exits 2; `--commit` must be the full 40 hex; `--game-exe-blake3` is required.
  - `conditions --out FILE` writes the briefing: candidate/hashes, environment, configuration,
    game data identity, measurement basis, gates, stop rule, invalidations.
- `scripts/tests/test_larp_run.py` — 47 unittest cases, one behaviour each.
- `docs/knowledge-base/performance.jsonl` — `cnf-compare-run1` re-issued as schema 3 by
  `--supersede` (one line, sha256 `90843e2c…`; earlier objects exist only in git history).

## After the third verifier's residual list

- **V3-1** — `span_seconds` is the sum of the *paired* print intervals, so
  `frame_ms.mean == span*1000/frames_counted` holds on a log with a missing companion; the gap
  subtracts the paired intervals inside the span (the first only when it starts before
  `first_timestamp`). A fixture with a missing companion pins 4 intervals, 475 frames, span 20 s
  and gap 25 s.
- **V3-2** — `gap_seconds`, `span_seconds`, `intervals_with_frame_over_ms` and `sample_fps_mean`
  are defined in `BASIS`.
- **V3-3** — `frames_over_ms` → `intervals_with_frame_over_ms`; it counts intervals, not frames.
- **V3-4** — a companion line reporting 0 frames exits 2 with a message, never a traceback.
- **V3-5** — the record carries `first_timestamp` and `last_timestamp`.
- **V3-6** — the sample fps mean stays but is defined as the unweighted mean of printed rates;
  the lane log no longer pairs it with the sample ms mean.

## Measured on `run-dirs/cnf-comparison/run1.log`

87 in-world samples / 87 intervals (445 frame lines, 358 filtered, 0 malformed). Sample cadence
5.02 s min, 5.10 s median, 10.223 s max. **Samples:** median 30.7 ms / 32.5 fps, mean frame time
54.339 ms (the sample mean fps, 29.349, is the unweighted mean of the printed rates and is *not*
1000/54.339), p90 111.2, max 365.2; 18 samples over 60 ms; ~87 s of sample time (2,553 printed
frames) inside a 459.455 s span. **Intervals:** median 32.257 ms, frame-weighted mean 33.796 ms
(13,595 frames / 459.455 s), p90 72.525, max 365.097; 10 intervals over 60 ms. **Longest frame**
9,570.6 ms; 22 intervals hold a frame over 600 ms, 10 over 1,000 ms. Totals: span 459.455 s
(sum of the paired intervals), elapsed 610.657 s, first interval 10.223 s, gap 161.425 s (time
inside the span covered by no paired interval). Preparing 5.2 ms; copies 0.1 ms / 0.2 MB; GPU
0.9 ms; copy-back 0.0 ms / 0.0 MB; draws 3,318.

## What the second verifier changed

- **S1-a** — the basis: `samples`/`sample_ms`/`sample_seconds` for the printed ~1 s means;
  `intervals`/`interval_seconds`/`interval_ms`/`frames_counted` for the ~5 s between prints.
  `span_seconds` is the sum of the in-world print intervals, not an observation time;
  `sample_seconds` states its estimate instead of implying measurement.
- **S1-b** — interval statistics from the companion frame count: median 32.257, frame-weighted
  mean 33.796, 10 intervals over 60 ms (the 18 was the sample count).
- **F2** — headline `frame_ms.mean` = `span*1000/frames_counted`; sample mean published
  separately and never paired with it as one measurement.
- **F4** — re-issued under schema 3.
- **F15** — `gap_seconds` subtracts the first interval (it begins before the first timestamp),
  so it is the non-world time inside the span and cannot go negative; a one-interval-after-menu
  fixture pins 0.
- Residuals: a store that is a directory exits 2; `basis` is validated key by key; `gate.samples`
  is tied to `scope.samples`; `--commit` is the full 40 hex; malformed counts a line cut before
  `fps,` (lifecycle lines are recognised separately, not counted).

## Gates

- `python3 scripts/tests/test_larp_run.py -v` → 47 tests, OK.
- `python3 -I scripts/check_no_game_data.py scripts/larp_run.py scripts/tests/test_larp_run.py`
  → exit 0; fixtures are synthetic.
- Store: one record, `cnf-compare-run1`, schema 3.

## For the orchestrator — the row to mirror

- Samples: 87 in-world samples (~1 s means printed ~5 s apart), 13:00:21.374–13:10:32.031Z;
  span 459.455 s, elapsed 610.657 s, gap 161.425 s; sample time ~87 s.
- Sample frame: median 30.7 ms / 32.5 fps; sample mean frame time 54.3 ms (do not print it beside
  the 29.3 fps sample mean — that mean is an unweighted mean of printed rates, not the
  reciprocal); p90 111.2; max 365.2; 18 samples over 60 ms.
- Interval frame: median 32.3 ms; frame-weighted mean 33.8 ms (13,595 frames / 459.455 s);
  p90 72.5; max 365.1; 10 intervals over 60 ms.
- Longest frame 9,570.6 ms; 22 intervals over 600 ms, 10 over 1,000 ms.
- Preparing 5.2 ms; copies 0.1 ms / 0.2 MB; GPU 0.9 ms; copy-back 0.0 ms / 0.0 MB; draws 3,318.
- Gate: 32 samples required, 87 recorded, met.
- Still the page's to word (the lane does not edit it): V3-7 "measured time" (32 samples are ~32 s
  of printed sample inside ~160 s of span), V3-8 the `upscaler` row (the record's `off` means no
  layer override; the title's own upscaler is what ran), and the aborted-N3 line at page `:85`
  still says "windows".
- N3's controlled reference run still needs the owner's green light.
