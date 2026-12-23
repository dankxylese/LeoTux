#!/usr/bin/env python3
"""Tests for scripts/larp_run.py — the larp run harness (N1).

Run from the repository root:

    python3 scripts/tests/test_larp_run.py -v

The fixtures are synthetic: every value is invented in the shape of the two
lines the layer writes (the `times between presents` line and the frame line
that follows it). No value is copied from a game log, and nothing outside a
temporary directory is written. `TIP_LOG` is the same thing for larpcity
645cc19's line shapes (see below).

Two populations, and the names say which is which:

- a **sample** is one printed frame line. How much one line covers is the
  layer's age: on v1.1.8 the counters reset about once a second and the line
  reports that second, a ~1 s mean; larpcity `3990964` makes it a mean of every
  second since the last print — a ~5 s aggregate at the ~5 s print. Both are
  the meter in `host.rs` (the per-second bucket and the ~5 s print, whose line
  numbers move between bases). `--frame-line-mean-seconds` says which, and the
  record carries the answer.
- an **interval** is the ~5 s between prints. Its frame count and longest
  frame come from the companion `times between presents over N frames` line;
  `interval_ms = interval_seconds * 1000 / presents`.

One fixture interval deliberately has a companion count that contradicts its
printed ms (150 frames at 30.1 ms is 4.5 s, not the 5.0 s interval), because
that is what the real log does.

**The tip's shapes** (larpcity 645cc19, `crates/larp-gpu/src/host.rs`): the
frame line is an aggregate and `f9d5a35` appends the card's busy share after
the counted fields (`TIP_BUSY`, or the no-clock wording `TIP_BUSY_UNKNOWN`);
`d5b8b74` logs the card-memory line at INFO after each frame line; `4e27c79`
logs the copy queue per frame at INFO once a second when `LARP_CARD_TIMES` is
set, which is between the frame lines; and the run opens with the build banner
at INFO in the same target. None of those is corruption and none is a sample.
`TIP_LOG` holds all of them, so a tip log parses end to end — measured against
the orchestrator's own `645cc19` log, where the banner was the one line left
counted as malformed. The banner and the busy share are also the two marks that
date a log as a tip's when it is read as a ~1 s line: `TIP_LOG[1:]` is the same
log with the banner scrolled out of it, and the tail alone still warns.
`TIP_LOG_NO_CLOCK` is the other wording with no "about N% busy" anywhere in it,
so the no-clock tail is dated on its own, with the banner and past it.
"""

import contextlib
import hashlib
import io
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
sys.path.insert(0, SCRIPTS)

import larp_run  # noqa: E402

HOST = "larp_gpu::host"
TAIL = (
    "; dropped per frame: 0 without a host pipeline (0 being made), "
    "0 indirect executions"
)
COMMIT = "0123456789abcdef0123456789abcdef01234567"


def t(second):
    """A synthetic timestamp; second is the one-second index in the fixture."""
    return "2026-01-02T03:04:%02d.000000Z" % second


def window(
    stamp,
    fps,
    ms,
    draws,
    longest,
    presents=100,
    preparing=5.0,
    copy_ms=0.1,
    copy_mb=0.2,
    gpu_ms=1.0,
    back_ms=0.0,
    back_mb=0.0,
    ansi=False,
    suffix="",
):
    """The two lines one print interval writes (values are invented)."""
    intervals = (
        f"times between presents over {presents} frames: shortest 0.3 ms, "
        f"median 15.9, 95th percentile 29.3, 99th percentile 120.0, "
        f"longest {longest}; change from one to the next: median 1.1 ms, "
        f"95th percentile 24.2, largest 118.7"
    )
    reported = (
        f"{fps} fps, {ms} ms/frame "
        f"({preparing} ms preparing: copies {copy_ms} ms {copy_mb} MB; "
        f"{gpu_ms} ms on the GPU; {back_ms} ms copying back {back_mb} MB), "
        f"{draws} draws/frame" + TAIL + suffix
    )
    if ansi:
        head = (f"\x1b[2m{stamp}\x1b[0m \x1b[32m INFO\x1b[0m "
                f"\x1b[2m{HOST}\x1b[0m\x1b[2m:\x1b[0m ")
        return [head + intervals, head + reported]
    return [f"{stamp}  INFO {HOST}: {intervals}",
            f"{stamp}  INFO {HOST}: {reported}"]


def menu(stamp, draws=19, ansi=False, suffix=""):
    return window(stamp, 57.8, 17.3, draws, longest=31.0, presents=85,
                  ansi=ansi, suffix=suffix)


def frame_only(stamp, fps, ms, draws, preparing=5.0, copy_ms=0.1, copy_mb=0.2,
               gpu_ms=1.0, back_ms=0.0, back_mb=0.0):
    """A printed frame line whose companion line was lost (a cut write)."""
    return [
        f"{stamp}  INFO {HOST}: {fps} fps, {ms} ms/frame "
        f"({preparing} ms preparing: copies {copy_ms} ms {copy_mb} MB; "
        f"{gpu_ms} ms on the GPU; {back_ms} ms copying back {back_mb} MB), "
        f"{draws} draws/frame" + TAIL
    ]


# Five in-world print intervals of five seconds, one menu interval before them
# and four while the scene is out of the world. Every layer term differs from
# its mean. The first and fourth printed samples disagree with their own
# companion count, as the real log's do.
WORLD_LOG = (
    menu(t(0))
    + window(t(5), 33.2, 30.1, 3000, longest=45.0, presents=150, preparing=5.0,
             copy_ms=0.1, copy_mb=0.2, gpu_ms=1.0, back_ms=0.0, back_mb=0.0)
    + window(t(10), 20.0, 50.0, 3200, longest=250.0, presents=100,
             preparing=6.0, copy_ms=0.3, copy_mb=0.4, gpu_ms=2.0,
             back_ms=0.1, back_mb=0.5)
    + window(t(15), 10.0, 100.0, 3400, longest=900.0, presents=50,
             preparing=7.0, copy_ms=0.5, copy_mb=0.6, gpu_ms=3.0,
             back_ms=0.2, back_mb=1.0)
    + window(t(20), 40.0, 25.0, 4000, longest=20.0, presents=250,
             preparing=20.0, copy_ms=2.0, copy_mb=3.0, gpu_ms=10.0,
             back_ms=1.0, back_mb=4.0)
    + menu(t(25))
    + menu(t(30))
    + menu(t(35))
    + menu(t(40))
    + window(t(45), 5.0, 200.0, 3800, longest=1500.0, presents=25,
             preparing=9.0, copy_ms=0.4, copy_mb=0.5, gpu_ms=4.0,
             back_ms=0.3, back_mb=1.5)
)

MENU_ONLY = menu(t(0)) + menu(t(5), draws=21)

# The same five intervals, but the second world window's companion line is
# missing (a cut write the parser tolerates). Its seconds are not counted in
# the span, because its frames are not counted.
MISSING_COMPANION = (
    menu(t(0))
    + window(t(5), 33.2, 30.1, 3000, longest=45.0, presents=150)
    + frame_only(t(10), 20.0, 50.0, 3200)
    + window(t(15), 10.0, 100.0, 3400, longest=900.0, presents=50)
    + window(t(20), 40.0, 25.0, 4000, longest=20.0, presents=250)
    + menu(t(25)) + menu(t(30)) + menu(t(35)) + menu(t(40))
    + window(t(45), 5.0, 200.0, 3800, longest=1500.0, presents=25)
)


# The first in-world window has no companion line; the four that follow do.
# Its seconds stay out of span and its frames out of frames_counted, and it
# contributes nothing to the gap's coverage inside the span.
FIRST_UNPAIRED = (
    menu(t(0))
    + frame_only(t(5), 33.2, 30.1, 3000)
    + window(t(10), 20.0, 50.0, 3200, longest=250.0, presents=100)
    + window(t(15), 10.0, 100.0, 3400, longest=900.0, presents=50)
    + window(t(20), 40.0, 25.0, 4000, longest=20.0, presents=250)
    + menu(t(25)) + menu(t(30)) + menu(t(35)) + menu(t(40))
    + window(t(45), 5.0, 200.0, 3800, longest=1500.0, presents=25)
)


# --- the tip's line shapes (larpcity 645cc19) ------------------------------
# The frame line is f9d5a35's: its busy share after the counted fields. Both
# wordings the layer writes, invented values.
TIP_BUSY = "; the card about 97% busy"
TIP_BUSY_UNKNOWN = "; the card's busy share unknown (no card clock)"


def copy_queue(stamp):
    """4e27c79: the copy queue per frame, at INFO once a second on LARP_CARD_TIMES."""
    return (
        f"{stamp}  INFO {HOST}: the copy queue per frame: copies sent (MB) of "
        "the fed graphics heap 12.5 (0.06), of buffer objects 0.4 (0.01), of "
        "taken buffers 0.0 (0.00), of pieces 3.1 (0.02); 2.0 lists, 2.0 fence "
        "signals; host submissions put behind it 0.0, of them 0.0 it had not "
        "reached"
    )


def build_banner(stamp):
    """The tip's once-a-run banner: an INFO line in the same target, a build name, not a report."""
    return (f'{stamp}  INFO {HOST}: LarpCity (github.com/larpcity/larp): larp '
            'build dev build="dev"')


def card_memory(stamp):
    """d5b8b74: the card-memory line after a frame line, indented as its continuation."""
    return (
        f"{stamp}  INFO {HOST}:   card memory, the system's count: the card's "
        "own in use 12043 MB of a budget of 16368 MB, the PC's shared with the "
        "card in use 812 MB of 8177 MB"
    )


def display_mode(stamp):
    """The once-a-run line when LARP_DISPLAY_MODE names borderless or fullscreen; both eras."""
    return (
        f"{stamp}  INFO {HOST}: display mode: borderless fullscreen queued on "
        "window thread"
    )


def tip_interval(stamp, fps, ms, draws, longest, presents=100,
                 suffix=TIP_BUSY, seconds=5):
    """One print interval at the tip: a copy line a second, the pair, the card memory."""
    return (
        [copy_queue(stamp) for _ in range(seconds)]
        + window(stamp, fps, ms, draws, longest, presents=presents,
                 suffix=suffix)
        + [card_memory(stamp)]
    )


# A tip log: the same five in-world intervals as WORLD_LOG, with the tip's
# extra lines between the frame lines, and the no-clock wording on the last.
TIP_LOG = (
    [build_banner(t(0))]
    + tip_interval(t(0), 57.8, 17.3, 19, longest=31.0, presents=85)
    + tip_interval(t(5), 33.0, 30.3, 3000, longest=45.0, presents=150)
    + tip_interval(t(10), 20.1, 49.7, 3200, longest=250.0, presents=100)
    + tip_interval(t(15), 10.0, 100.0, 3400, longest=900.0, presents=50)
    + tip_interval(t(20), 40.0, 25.0, 4000, longest=20.0, presents=250)
    + tip_interval(t(45), 5.0, 200.0, 3800, longest=1500.0, presents=25,
                   suffix=TIP_BUSY_UNKNOWN)
)

# A tip log from a host whose card clock never answered (`busy_text()`'s None
# wording, which `card_clock_line` reaches while `CARD_CLOCK_WATCHED` is unset):
# every frame line carries the no-clock tail and no "about N% busy" appears
# anywhere in the file, so the tail alone has to date it.
TIP_LOG_NO_CLOCK = (
    [build_banner(t(0))]
    + tip_interval(t(0), 57.8, 17.3, 19, longest=31.0, presents=85,
                   suffix=TIP_BUSY_UNKNOWN)
    + tip_interval(t(5), 33.0, 30.3, 3000, longest=45.0, presents=150,
                   suffix=TIP_BUSY_UNKNOWN)
    + tip_interval(t(10), 20.1, 49.7, 3200, longest=250.0, presents=100,
                   suffix=TIP_BUSY_UNKNOWN)
    + tip_interval(t(15), 10.0, 100.0, 3400, longest=900.0, presents=50,
                   suffix=TIP_BUSY_UNKNOWN)
    + tip_interval(t(20), 40.0, 25.0, 4000, longest=20.0, presents=250,
                   suffix=TIP_BUSY_UNKNOWN)
)


class Harness(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.tmp = self._tmp.name
        self.addCleanup(self._tmp.cleanup)

    def write(self, name, lines):
        path = os.path.join(self.tmp, name)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")
        return path

    def cli(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = larp_run.main(list(argv))
        return code, out.getvalue(), err.getvalue()

    def parse(self, *argv):
        code, out, err = self.cli("parse", *argv)
        self.assertEqual(code, 0, err)
        return json.loads(out)


class ParsePopulations(Harness):
    def test_parse_counts_samples_and_intervals(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        self.assertEqual(summary["scope"]["samples"], 5)
        self.assertEqual(summary["scope"]["intervals"], 5)
        self.assertEqual(summary["source"]["frame_lines"], 10)
        self.assertEqual(summary["scope"]["filtered_out"], 5)

    def test_parse_min_draws_is_exclusive(self):
        log = self.write("run.log", WORLD_LOG)
        # Exactly 3000 draws exists; the filter is strictly greater.
        self.assertEqual(self.parse(log, "--min-draws", "3000")["scope"]["samples"], 4)
        self.assertEqual(self.parse(log, "--min-draws", "0")["scope"]["samples"], 10)

    def test_parse_without_world_samples_exits_2(self):
        log = self.write("menu.log", MENU_ONLY)
        code, out, err = self.cli("parse", log)
        self.assertEqual(code, 2)
        self.assertEqual(out, "")
        self.assertIn("no in-world samples", err)

    def test_parse_reports_totals(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        scope = summary["scope"]
        self.assertEqual(summary["first_timestamp"], t(5))
        self.assertEqual(summary["last_timestamp"], t(45))
        self.assertAlmostEqual(scope["span_seconds"], 25.0, places=3)
        self.assertAlmostEqual(scope["elapsed_seconds"], 40.0, places=3)
        self.assertAlmostEqual(scope["first_interval_seconds"], 5.0, places=3)
        # The first interval starts before the first timestamp, so the gap is
        # the elapsed span minus the four intervals inside it.
        self.assertAlmostEqual(scope["gap_seconds"], 20.0, places=3)

    def test_parse_gap_is_zero_for_one_interval_after_a_menu(self):
        log = self.write("one.log", menu(t(0))
                         + window(t(10), 33.2, 30.1, 3000, longest=45.0,
                                  presents=300))
        scope = self.parse(log)["scope"]
        self.assertEqual(scope["samples"], 1)
        self.assertAlmostEqual(scope["elapsed_seconds"], 0.0, places=3)
        self.assertAlmostEqual(scope["first_interval_seconds"], 10.0, places=3)
        self.assertAlmostEqual(scope["gap_seconds"], 0.0, places=3)


    def test_parse_span_uses_paired_intervals(self):
        log = self.write("missing.log", MISSING_COMPANION)
        summary = self.parse(log)
        scope = summary["scope"]
        self.assertEqual(scope["samples"], 5)
        self.assertEqual(scope["intervals"], 4)
        self.assertEqual(summary["frames_counted"], 475)
        self.assertAlmostEqual(scope["span_seconds"], 20.0, places=3)
        self.assertAlmostEqual(summary["frame_ms"]["mean"], 42.105, places=3)
        self.assertAlmostEqual(
            scope["span_seconds"] * 1000.0 / summary["frames_counted"],
            summary["frame_ms"]["mean"], places=3)
        # 40 s elapsed, 15 s of paired intervals inside the span: the missing
        # interval's 5 s and the 20 s of menu are covered by no paired interval.
        self.assertAlmostEqual(scope["gap_seconds"], 25.0, places=3)

    def test_parse_gap_with_unpaired_first_window(self):
        log = self.write("first-unpaired.log", FIRST_UNPAIRED)
        summary = self.parse(log)
        scope = summary["scope"]
        self.assertEqual(scope["samples"], 5)
        self.assertEqual(scope["intervals"], 4)
        self.assertEqual(summary["frames_counted"], 425)
        self.assertAlmostEqual(scope["span_seconds"], 20.0, places=3)
        # The unpaired first interval starts at first_timestamp, so the whole
        # paired span is inside the elapsed span and nothing is subtracted:
        # 40 s elapsed - 20 s covered = 20 s uncovered. Subtracting the first
        # paired interval here would wrongly report 25 s.
        self.assertAlmostEqual(scope["gap_seconds"], 20.0, places=3)
        self.assertAlmostEqual(summary["frame_ms"]["mean"], 47.059, places=3)
        self.assertAlmostEqual(
            scope["span_seconds"] * 1000.0 / summary["frames_counted"],
            summary["frame_ms"]["mean"], places=3)


class ParseSamples(Harness):
    def test_parse_sample_statistics(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        ms = summary["sample_ms"]
        self.assertAlmostEqual(ms["median"], 50.0, places=3)
        self.assertAlmostEqual(ms["mean"], 81.02, places=3)
        # Lower-neighbour rank: sorted[int(0.9 * (n - 1))], as the tracker and
        # scripts/frame_budget.py define p90.
        self.assertAlmostEqual(ms["p90"], 100.0, places=3)
        self.assertAlmostEqual(ms["max"], 200.0, places=3)
        fps = summary["sample_fps"]
        self.assertAlmostEqual(fps["median"], 20.0, places=3)
        self.assertAlmostEqual(fps["mean"], 21.64, places=3)
        self.assertAlmostEqual(fps["p90"], 33.2, places=3)
        self.assertAlmostEqual(fps["max"], 40.0, places=3)

    def test_parse_samples_over_threshold(self):
        log = self.write("run.log", WORLD_LOG)
        over = self.parse(log)["samples_over_ms"]
        self.assertAlmostEqual(over["threshold_ms"], 60.0, places=3)
        self.assertEqual(over["count"], 2)
        self.assertAlmostEqual(over["fraction"], 0.4, places=3)
        self.assertAlmostEqual(over["longest_ms"], 200.0, places=3)
        self.assertEqual(len(over["samples"]), 2)

    def test_parse_sample_seconds_is_a_stated_estimate(self):
        log = self.write("run.log", WORLD_LOG)
        seconds = self.parse(log)["scope"]["sample_seconds"]
        self.assertEqual(seconds["nominal"], 1.0)
        self.assertEqual(seconds["count"], 5)
        self.assertAlmostEqual(seconds["estimated"], 5.0, places=3)
        # sum(printed fps x nominal 1 s), rounded: 33.2+20+10+40+5 = 108.2.
        self.assertEqual(seconds["frames"], 108)


class ParseIntervals(Harness):
    def test_parse_interval_statistics(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        ms = summary["interval_ms"]
        # 5 s over 150, 100, 50, 250 and 25 presents: 33.33, 50, 100, 20, 200.
        self.assertAlmostEqual(ms["median"], 50.0, places=3)
        self.assertAlmostEqual(ms["p90"], 100.0, places=3)
        self.assertAlmostEqual(ms["max"], 200.0, places=3)
        self.assertAlmostEqual(ms["mean_unweighted"], 80.667, places=3)
        seconds = summary["scope"]["interval_seconds"]
        self.assertEqual(seconds["nominal"], 5.0)
        self.assertAlmostEqual(seconds["median"], 5.0, places=3)

    def test_parse_interval_mean_is_frame_weighted(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        # 25 000 ms of interval over 575 counted frames.
        self.assertAlmostEqual(summary["interval_ms"]["mean"], 43.478, places=3)
        self.assertEqual(summary["frames_counted"], 575)
        self.assertAlmostEqual(summary["frame_ms"]["mean"], 43.478, places=3)
        self.assertAlmostEqual(
            summary["scope"]["span_seconds"] * 1000.0
            / summary["frames_counted"],
            summary["frame_ms"]["mean"], places=3)

    def test_parse_sample_and_interval_diverge(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        # The first sample says 30.1 ms; its own companion count says 150
        # frames in 5 s, i.e. 33.33 ms. The printed counters see far fewer
        # frames (sum of fps x 1 s) than the intervals count.
        self.assertEqual(summary["scope"]["sample_seconds"]["frames"], 108)
        self.assertEqual(summary["frames_counted"], 575)
        self.assertLess(summary["scope"]["sample_seconds"]["frames"],
                        summary["frames_counted"])
        self.assertNotAlmostEqual(summary["sample_ms"]["mean"],
                                  summary["interval_ms"]["mean"], places=3)

    def test_parse_intervals_over_threshold(self):
        log = self.write("run.log", WORLD_LOG)
        over = self.parse(log)["intervals_over_ms"]
        self.assertEqual(over["count"], 2)
        self.assertAlmostEqual(over["fraction"], 0.4, places=3)
        self.assertAlmostEqual(over["longest_ms"], 200.0, places=3)

    def test_parse_worst_frame_from_companion_line(self):
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        self.assertAlmostEqual(summary["worst_frame_ms"], 1500.0, places=3)
        self.assertEqual(summary["intervals_with_frame_over_ms"],
                         {"600": 2, "1000": 1})

    def test_parse_basis_names_each_population(self):
        log = self.write("run.log", WORLD_LOG)
        basis = self.parse(log)["basis"]
        for key in ("sample", "print_interval", "span_seconds", "gap_seconds",
                    "intervals_with_frame_over_ms", "sample_fps_mean"):
            self.assertIn(key, basis)
            self.assertIsInstance(basis[key], str)

    def test_parse_gate_counts_samples(self):
        log = self.write("run.log", WORLD_LOG)
        gate = self.parse(log)["scope"]["gate"]
        self.assertEqual(gate,
                         {"required_samples": 32, "samples": 5, "met": False})

    def test_parse_gate_can_be_lowered(self):
        log = self.write("run.log", WORLD_LOG)
        gate = self.parse(log, "--min-samples", "5")["scope"]["gate"]
        self.assertTrue(gate["met"])


class ParseRobustness(Harness):
    def test_parse_strips_ansi_colour_codes(self):
        log = self.write("run.log", window(t(0), 33.2, 30.1, 3000,
                                           longest=45.0, ansi=True))
        self.assertEqual(self.parse(log)["scope"]["samples"], 1)

    def test_parse_counts_malformed_host_line(self):
        broken = (
            f"{t(2)}  INFO {HOST}: 19.0 fps, 50.0 ms/frame (6.0 ms preparing: "
            "copies 0.3 ms 0.4 MB; 2.0 ms on the GPU; 0.1 ms copying back 0.5 MB, "
            "3200 draws/frame"
        )
        log = self.write("run.log", WORLD_LOG[2:4] + [broken])
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 1)

    def test_parse_counts_truncated_frame_line(self):
        truncated = f"{t(3)}  INFO {HOST}: 33.2 fps, 30.1 ms/fram"
        log = self.write("run.log", WORLD_LOG[2:4] + [truncated])
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 1)

    def test_parse_counts_line_cut_before_fps(self):
        truncated = f"{t(3)}  INFO {HOST}: 31.0 fp"
        log = self.write("run.log", WORLD_LOG[2:4] + [truncated])
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 1)

    def test_parse_refuses_zero_frame_companion(self):
        zero = (
            f"{t(3)}  INFO {HOST}: times between presents over 0 frames: "
            "shortest 0.0 ms, median 0.0, 95th percentile 0.0, 99th percentile "
            "0.0, longest 0.0; change from one to the next: median 0.0 ms, "
            "95th percentile 0.0, largest 0.0"
        )
        log = self.write("run.log", [zero] + frame_only(t(10), 20.0, 50.0, 3200))
        code, out, err = self.cli("parse", log)
        self.assertEqual(code, 2)
        self.assertEqual(out, "")
        self.assertIn("0 frames", err)
        self.assertNotIn("Traceback", err)

    def test_parse_ignores_host_lifecycle_lines(self):
        lifecycle = [
            f"{t(4)}  INFO {HOST}: host device: mesh shaders supported=true",
            f"{t(4)}  INFO {HOST}: swap chain: presenting to a window",
            f"{t(4)}  INFO {HOST}: card memory the CPU maps supported=true",
        ]
        log = self.write("run.log", WORLD_LOG[2:4] + lifecycle)
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)

    def test_parse_names_every_excused_line(self):
        """The excuse list is a decision with a name, not a pattern that happens to match."""
        self.assertEqual(larp_run.excused_by(build_banner(t(4))), "build")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO {HOST}: host device: mesh shaders supported=true"),
            "lifecycle")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO {HOST}: swap chain: presenting to a window"),
            "lifecycle")
        self.assertEqual(larp_run.excused_by(display_mode(t(4))), "display mode")
        self.assertEqual(larp_run.excused_by(card_memory(t(4))), "card memory")
        self.assertEqual(larp_run.excused_by(copy_queue(t(4))), "copy queue")
        self.assertEqual(
            larp_run.excused_by(f"{t(4)}  INFO {HOST}: memory gates: none"),
            "memory gates")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO {HOST}:   mip handles' textures made ahead since the last line: 3"),
            "mip ahead")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO {HOST}: native 16-bit translation: on, the host device passed the check (1.0 ms)"),
            "native 16-bit")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  WARN {HOST}: host device: no native 16-bit shader operations (D3D12_OPTIONS4.Native16BitShaderOpsSupported): the shader replacements"),
            "native 16-bit")
        self.assertEqual(
            larp_run.excused_by(
                f'{t(4)}  INFO larp_gpu::host::sendprep: send as prepared: groups planned and timed, behaviour unchanged (report) mode="report" parts=3'),
            "send as prepared")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO larp_gpu::host::sendprep: send as prepared (LARP_SEND_AS_PREPARED=report, report only) at exit: frames=1"),
            "send as prepared")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO {HOST}:   texture drains since the last line: 1 host textures made by them (1 of them for mip handles); 366 made ahead for mip handles"),
            "texture drains")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO larp_gpu::host::closing: perf: async command-list close worker (LARP_ASYNC_CLOSE) on=false"),
            "async close")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  INFO larp_gpu::host::closing: closes a frame: async 4.00, stolen 0.00, waited 0.00, join 0.4 us"),
            "async close")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  WARN {HOST}: hitch: frame interval exceeded threshold dt_ms=67.2 prep_ms=2.5 pre_prep_ms=0.2 gpu_wait_ms=0.0 draws=1 making=50322"),
            "hitch")
        self.assertEqual(
            larp_run.excused_by(
                f"{t(4)}  WARN {HOST}: submission detail for long frame: waited for memory 12.3 ms"),
            "hitch")
        # A frame line is not an excuse, and neither is a frame line cut short.
        self.assertIsNone(larp_run.excused_by(window(
            t(5), 33.2, 30.1, 3000, longest=45.0, presents=150)[1]))
        self.assertIsNone(larp_run.excused_by(
            f"{t(3)}  INFO {HOST}: 33.2 fps, 30.1 ms/fram"))

    def test_parse_excuses_the_copy_queue_line(self):
        log = self.write("run.log", window(
            t(5), 33.2, 30.1, 3000, longest=45.0, presents=150)
            + [copy_queue(t(5))])
        summary = self.parse(log)
        self.assertEqual(summary["source"]["malformed_lines"], 0)
        self.assertEqual(summary["scope"]["samples"], 1)

    def test_parse_excuses_the_card_memory_line(self):
        log = self.write("run.log", window(
            t(5), 33.2, 30.1, 3000, longest=45.0, presents=150)
            + [card_memory(t(5))])
        summary = self.parse(log)
        self.assertEqual(summary["source"]["malformed_lines"], 0)
        self.assertEqual(summary["scope"]["samples"], 1)

    def test_parse_excuses_the_display_mode_line(self):
        """LARP_DISPLAY_MODE=borderless writes one INFO line here; it is not corruption."""
        log = self.write("run.log", window(
            t(5), 33.2, 30.1, 3000, longest=45.0, presents=150)
            + [display_mode(t(5))])
        summary = self.parse(log)
        self.assertEqual(summary["source"]["malformed_lines"], 0)
        self.assertEqual(summary["scope"]["samples"], 1)

    def test_parse_counts_mangled_tip_frame_line(self):
        """The busy suffix does not rescue a frame line mangled in its counted fields."""
        mangled = (
            f"{t(50)}  INFO {HOST}: 33.0 fps, 30.3 ms/frame (5.0 ms preparing: "
            "copies 0.1 ms 0.2 MB; 1.0 ms on the GPU; 0.0 ms copying back 0.0 "
            "MB, 3000 draws/frame" + TIP_BUSY   # the closing parenthesis is gone
        )
        self.assertIsNone(larp_run.FRAME_RE.match(mangled))
        log = self.write("tip.log", TIP_LOG + [mangled])
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 1)

    def test_parse_ignores_other_targets_ms_per_frame(self):
        other = (
            f"{t(5)}  INFO larp_gpu::copystat: copied from 0x1000+0x40 "
            "(memory 0x3): 4.0x/frame, 2.0 MB/frame, 0.5 ms/frame"
        )
        log = self.write("run.log", WORLD_LOG[2:4] + [other])
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)

    def test_parse_ignores_the_script_probe_lines(self):
        """`LARP_SCRIPT_PROBE=1` logs `script probe:` at `larp::script_probe`, not the host target."""
        probe = [
            f"{t(5)}  INFO larp::script_probe: script probe: first tick frame=10 "
            "player_ped=0x0 thread_calls=0 instance_id=7 script_id=7 tls_block=0x1234",
            f"{t(5)}  INFO larp::script_probe: script probe: tick frame=70 "
            "ped=0x1:0x0 coords=(1.00, 2.00, 3.00) vehicle=0x0:0x0",
        ]
        log = self.write("run.log", WORLD_LOG[2:4] + probe)
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)

    def test_parse_ignores_the_script_route_lines(self):
        """`LARP_SCRIPT_ROUTE_RECORD=<path>` logs `script route:` at `larp::script_route`, not the host target."""
        route = [
            f"{t(5)}  INFO larp::script_route: script route: script_call hooked; one CSV sample per world frame path=/tmp/route.csv natives=7",
            f"{t(5)}  INFO larp::script_route: script route: first sample samples=1 hz=0.0 last=frame=10 ped=0x1:0x0 coords=(1.00, 2.00, 3.00) heading=90.0 vehicle=none camera=(-1.00, 2.00, 3.00) yaw=180.0 pitch=-12.5",
            f"{t(10)}  INFO larp::script_route: script route: samples samples=600 hz=59.9 last=frame=609 ped=0x1:0x0 coords=(4.00, 5.00, 6.00) heading=45.0 vehicle=0x2:0x0 (10.00, 20.00, 30.00) heading=45.5 speed=5.00 camera=(-1.00, 2.00, 3.00) yaw=180.0 pitch=-12.5",
        ]
        log = self.write("run.log", WORLD_LOG[2:4] + route)
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)

    def test_parse_ignores_the_script_play_lines(self):
        """`LARP_SCRIPT_ROUTE_PLAY=<path>` logs `script play:` at `larp::script_route`, not the host target."""
        play = [
            f"{t(5)}  INFO larp::script_route: script play: route loaded path=/tmp/route.csv rows=12758 duration_s=410.6 vehicle_segments=5 teleports=6 traffic=moving site=0x3de2550",
            f"{t(5)}  INFO larp::script_route: script play: start frame=10 t=58.388 path=/tmp/route.csv",
            f"{t(15)}  INFO larp::script_route: script play: ticks frame=610 t=78.20 recorded=(1.00, 2.00, 3.00) actual=(1.10, 2.10, 3.00) error_m=0.14 cleared=3 teleports=0 resyncs=0",
            f"{t(20)}  INFO larp::script_route: script play: end ticks=12758 t=469.03 cleared=12 teleports=6 resyncs=1 failed_spawns=0",
        ]
        log = self.write("run.log", WORLD_LOG[2:4] + play)
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)

    def test_parse_ignores_the_script_play_traffic_switch_lines(self):
        """`LARP_SCRIPT_ROUTE_TRAFFIC` is reported on the `script play:` lines at `larp::script_route`, not the host target."""
        play = [
            f"{t(5)}  INFO larp::script_route: script play: route loaded path=/tmp/route.csv rows=12758 duration_s=410.6 vehicle_segments=5 teleports=6 traffic=off site=0x3de2550",
            f"{t(6)}  INFO larp::script_route: script play: route loaded path=/tmp/route.csv rows=12758 duration_s=410.6 vehicle_segments=5 teleports=6 traffic=density site=0x3de2550",
            f"{t(7)}  INFO larp::script_route: script play: lane t=69.36 gap=1.0 removed=true",
            f"{t(8)}  INFO larp::script_route: script play: lane t=73.11 gap=0.6 removed=false",
        ]
        log = self.write("run.log", WORLD_LOG[2:4] + play)
        self.assertEqual(self.parse(log)["source"]["malformed_lines"], 0)


class ParseEras(Harness):
    """What one printed line covers: v1.1.8's second, or the tip's ~5 s aggregate."""

    def test_parse_v118_log_is_unchanged(self):
        """The default is v1.1.8's one-second line, and its numbers do not move."""
        log = self.write("run.log", WORLD_LOG)
        summary = self.parse(log)
        self.assertEqual(summary["scope"]["frame_line_mean_seconds"], 1.0)
        self.assertEqual(summary["scope"]["sample_seconds"]["nominal"], 1.0)
        self.assertIn("~1 s", summary["basis"]["sample"])
        self.assertEqual(summary["scope"]["samples"], 5)
        self.assertEqual(summary["frames_counted"], 575)
        self.assertAlmostEqual(summary["sample_ms"]["mean"], 81.02, places=3)
        self.assertEqual(summary["source"]["malformed_lines"], 0)

    def test_parse_tip_log_end_to_end(self):
        """A tip log parses whole: aggregate line, busy suffix, every extra INFO line."""
        log = self.write("tip.log", TIP_LOG)
        summary = self.parse(log, "--frame-line-mean-seconds", "5")
        self.assertEqual(summary["source"]["malformed_lines"], 0)
        self.assertEqual(summary["scope"]["samples"], 5)
        self.assertEqual(summary["scope"]["intervals"], 5)
        self.assertEqual(summary["source"]["frame_lines"], 6)
        self.assertEqual(summary["scope"]["filtered_out"], 1)
        self.assertEqual(summary["frames_counted"], 575)
        self.assertAlmostEqual(summary["worst_frame_ms"], 1500.0, places=3)
        self.assertEqual(summary["first_timestamp"], t(5))
        self.assertEqual(summary["last_timestamp"], t(45))

    def test_parse_tip_log_states_its_population(self):
        log = self.write("tip.log", TIP_LOG)
        summary = self.parse(log, "--frame-line-mean-seconds", "5")
        self.assertEqual(summary["scope"]["frame_line_mean_seconds"], 5.0)
        self.assertEqual(summary["scope"]["sample_seconds"]["nominal"], 5.0)
        self.assertAlmostEqual(summary["scope"]["sample_seconds"]["estimated"],
                               25.0, places=3)
        sample = summary["basis"]["sample"]
        self.assertIn("~5 s", sample)
        self.assertIn("every second since the last print", sample)
        self.assertNotIn("~1 s", summary["basis"]["sample_ms"])

    def test_parse_warns_when_a_tip_log_is_labelled_one_second(self):
        """Read as v1.1.8, a tip log says so on stderr — with one JSON summary still on stdout."""
        log = self.write("tip.log", TIP_LOG)
        code, out, err = self.cli("parse", log)
        self.assertEqual(code, 0, err)
        self.assertIn("--frame-line-mean-seconds 5", err)
        self.assertEqual(json.loads(out)["scope"]["frame_line_mean_seconds"], 1.0)

    def test_parse_warns_when_a_tip_log_has_scrolled_past_its_banner(self):
        """A tail with no banner is still dated by the frame line's busy share."""
        log = self.write("tail.log", TIP_LOG[1:])
        code, out, err = self.cli("parse", log)
        self.assertEqual(code, 0, err)
        self.assertIn("--frame-line-mean-seconds 5", err)
        self.assertIn("busy share", err)
        self.assertNotIn("LarpCity", err)
        self.assertEqual(json.loads(out)["scope"]["frame_line_mean_seconds"], 1.0)

    def test_parse_warns_on_the_no_card_clock_tail_alone(self):
        """A host whose clock never answered writes the other tail; it dates a log too."""
        banner = self.write("noclk.log", TIP_LOG_NO_CLOCK)
        tail = self.write("noclk-tail.log", TIP_LOG_NO_CLOCK[1:])
        for path in (banner, tail):
            with open(path, encoding="utf-8") as handle:
                # Nothing else in the file could date it: this is the tail alone.
                self.assertNotIn("the card about", handle.read())
            code, out, err = self.cli("parse", path)
            self.assertEqual(code, 0, err)
            self.assertIn("--frame-line-mean-seconds 5", err)
            self.assertIn("busy share", err)
            self.assertEqual(json.loads(out)["scope"]["frame_line_mean_seconds"], 1.0)
        # The second file kept no banner, so the no-clock tail is its only mark.
        self.assertNotIn("LarpCity", self.cli("parse", tail)[2])

    def test_parse_is_quiet_for_a_v118_log_and_for_a_stated_tip(self):
        v118 = self.write("run.log", WORLD_LOG)
        tip = self.write("tip.log", TIP_LOG)
        tail = self.write("tail.log", TIP_LOG[1:])
        no_clock = self.write("noclk.log", TIP_LOG_NO_CLOCK)
        no_clock_tail = self.write("noclk-tail.log", TIP_LOG_NO_CLOCK[1:])
        for argv in ((v118,), (tip, "--frame-line-mean-seconds", "5"),
                     (tail, "--frame-line-mean-seconds", "5"),
                     (no_clock, "--frame-line-mean-seconds", "5"),
                     (no_clock_tail, "--frame-line-mean-seconds", "5")):
            code, _, err = self.cli("parse", *argv)
            self.assertEqual(code, 0, err)
            self.assertEqual(err, "", argv)

    def test_parse_refuses_a_non_positive_frame_line_mean(self):
        log = self.write("run.log", WORLD_LOG)
        code, out, err = self.cli("parse", log, "--frame-line-mean-seconds", "0")
        self.assertEqual(code, 2)
        self.assertEqual(out, "")
        self.assertIn("frame-line-mean-seconds", err)
        self.assertNotIn("Traceback", err)


class Record(Harness):
    def summary_file(self, log=None, parse_args=()):
        log = log or self.write("run.log", WORLD_LOG)
        code, out, err = self.cli("parse", log, *parse_args)
        self.assertEqual(code, 0, err)
        path = os.path.join(self.tmp, "summary.json")
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(out)
        return path

    def record(self, summary, store, extra=(), run="ref-2026-01-02",
               binary=("--binary-sha256", "f" * 64), blake3=True):
        return self.cli(
            "record", summary,
            "--store", store,
            "--run", run,
            *binary,
            "--base", "larp v1.1.8",
            "--commit", COMMIT,
            "--console", "series-x",
            "--resolution", "3840x2160",
            "--rt", "auto",
            "--fg", "off",
            "--upscaler", "off",
            "--scale", "quality",
            "--cap", "60",
            "--started-at", "2026-01-02T03:00:00Z",
            "--verdict", "valid-world-run",
            "--evidence", "run-dirs/example/run.log",
            *(("--game-exe-blake3", "b" * 64) if blake3 else ()),
            *extra,
        )

    def store_lines(self, store):
        with open(store, encoding="utf-8") as handle:
            return handle.read().splitlines()

    def store_record(self, store):
        return json.loads(self.store_lines(store)[0])

    def test_record_appends_one_jsonl_record(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        code, out, err = self.record(self.summary_file(), store)
        self.assertEqual(code, 0, err)
        lines = self.store_lines(store)
        self.assertEqual(len(lines), 1)
        record = json.loads(lines[0])
        self.assertEqual(set(record), set(larp_run.RECORD_KEYS))
        self.assertEqual(record["run"], "ref-2026-01-02")
        self.assertEqual(record["samples"], 5)

    def test_record_appends_after_an_existing_record(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        earlier = json.dumps({"schema_version": 3, "run": "earlier-run",
                              "samples": 87})
        with open(store, "w", encoding="utf-8") as handle:
            handle.write(earlier + "\n")
        code, _, err = self.record(self.summary_file(), store)
        self.assertEqual(code, 0, err)
        lines = self.store_lines(store)
        self.assertEqual(len(lines), 2)
        self.assertEqual(lines[0], earlier)

    def test_record_carries_conditions(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        self.assertEqual(self.record(self.summary_file(), store)[0], 0)
        record = self.store_record(store)
        self.assertEqual(record["base"], "larp v1.1.8")
        self.assertEqual(record["commit"], COMMIT)
        self.assertEqual(record["binary_sha256"], "f" * 64)
        self.assertEqual(record["game_exe_blake3"], "b" * 64)
        self.assertEqual(record["console"], "series-x")
        self.assertEqual(record["resolution"], "3840x2160")
        self.assertEqual(record["rt"], "auto")
        self.assertEqual(record["fg"], "off")
        self.assertEqual(record["upscaler"], "off")
        self.assertEqual(record["scale"], "quality")
        self.assertEqual(record["cap"], 60)
        self.assertEqual(record["started_at"], "2026-01-02T03:00:00Z")
        self.assertEqual(record["verdict"], "valid-world-run")
        self.assertEqual(record["evidence"], "run-dirs/example/run.log")

    def test_record_mirrors_tracker_fields(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        self.assertEqual(self.record(self.summary_file(), store)[0], 0)
        record = self.store_record(store)
        self.assertEqual(record["schema_version"], 3)
        self.assertEqual(record["basis"]["unit"], "sample over interval")
        self.assertEqual(record["samples"], 5)
        self.assertEqual(record["sample_seconds"]["nominal"], 1.0)
        self.assertEqual(record["sample_seconds"]["frames"], 108)
        self.assertAlmostEqual(record["sample_ms"]["median"], 50.0, places=3)
        self.assertAlmostEqual(record["sample_ms"]["p90"], 100.0, places=3)
        self.assertAlmostEqual(record["sample_ms"]["max"], 200.0, places=3)
        self.assertAlmostEqual(record["sample_fps"]["median"], 20.0, places=3)
        self.assertAlmostEqual(record["sample_fps"]["mean"], 21.64, places=3)
        self.assertEqual(record["samples_over_ms"],
                         {"threshold_ms": 60.0, "count": 2, "fraction": 0.4,
                          "longest_ms": 200.0})
        self.assertAlmostEqual(record["interval_ms"]["median"], 50.0, places=3)
        self.assertAlmostEqual(record["interval_ms"]["mean"], 43.478, places=3)
        self.assertAlmostEqual(record["interval_ms"]["p90"], 100.0, places=3)
        self.assertEqual(record["intervals_over_ms"],
                         {"threshold_ms": 60.0, "count": 2, "fraction": 0.4,
                          "longest_ms": 200.0})
        self.assertAlmostEqual(record["frame_ms"]["mean"], 43.478, places=3)
        self.assertEqual(record["frames_counted"], 575)
        self.assertEqual(record["worst_frame_ms"], 1500.0)
        self.assertEqual(record["intervals_with_frame_over_ms"],
                         {"600": 2, "1000": 1})
        self.assertAlmostEqual(record["span_seconds"], 25.0, places=3)
        self.assertAlmostEqual(record["elapsed_seconds"], 40.0, places=3)
        self.assertAlmostEqual(record["gap_seconds"], 20.0, places=3)
        self.assertEqual(record["first_timestamp"], t(5))
        self.assertEqual(record["last_timestamp"], t(45))
        self.assertEqual(record["gate"],
                         {"required_samples": 32, "samples": 5, "met": False})

    def test_record_carries_the_frame_line_mean_seconds(self):
        """A later reader of the record knows what one printed line covered."""
        store = os.path.join(self.tmp, "performance.jsonl")
        summary = self.summary_file(self.write("tip.log", TIP_LOG),
                                    parse_args=("--frame-line-mean-seconds", "5"))
        code, _, err = self.record(summary, store)
        self.assertEqual(code, 0, err)
        record = self.store_record(store)
        self.assertEqual(record["frame_line_mean_seconds"], 5.0)
        self.assertEqual(record["sample_seconds"]["nominal"], 5.0)
        self.assertIn("~5 s", record["basis"]["sample"])

    def test_record_of_a_v118_summary_carries_one_second(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        self.assertEqual(self.record(self.summary_file(), store)[0], 0)
        record = self.store_record(store)
        self.assertEqual(record["frame_line_mean_seconds"], 1.0)
        self.assertEqual(record["sample_seconds"]["nominal"], 1.0)

    def test_record_reads_a_summary_from_before_the_field(self):
        """A schema-3 summary written without the population was a v1.1.8 log; it is read."""
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        summary["scope"].pop("frame_line_mean_seconds", None)
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        store = os.path.join(self.tmp, "performance.jsonl")
        code, _, err = self.record(path, store)
        self.assertEqual(code, 0, err)
        self.assertEqual(self.store_record(store)["frame_line_mean_seconds"], 1.0)

    def test_record_refuses_a_nominal_that_disagrees_with_the_population(self):
        """One population, one number: the field and its nominal cannot say two things."""
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        summary["scope"]["sample_seconds"]["nominal"] = 5.0
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        store = os.path.join(self.tmp, "performance.jsonl")
        code, out, err = self.record(path, store)
        self.assertEqual(code, 2)
        self.assertEqual(out, "")
        self.assertIn("one population, one number", err)
        self.assertNotIn("Traceback", err)
        self.assertFalse(os.path.exists(store))

    def test_record_hashes_binary_file(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        binary = os.path.join(self.tmp, "larp.bin")
        with open(binary, "wb") as handle:
            handle.write(b"synthetic binary fixture\n")
        code, _, err = self.record(self.summary_file(), store,
                                   binary=("--binary", binary))
        self.assertEqual(code, 0, err)
        expected = hashlib.sha256(b"synthetic binary fixture\n").hexdigest()
        self.assertEqual(self.store_record(store)["binary_sha256"], expected)

    def test_record_refuses_duplicate_run(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        summary = self.summary_file()
        self.assertEqual(self.record(summary, store)[0], 0)
        code, _, err = self.record(summary, store)
        self.assertEqual(code, 3)
        self.assertIn("already recorded", err)
        self.assertEqual(len(self.store_lines(store)), 1)

    def test_record_supersedes_a_record_in_place(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        self.assertEqual(self.record(self.summary_file(), store)[0], 0)
        self.assertEqual(
            self.record(self.summary_file(), store, run="later-run")[0], 0)
        before = self.store_lines(store)
        wider = self.summary_file(parse_args=("--min-draws", "0"))
        code, _, err = self.record(
            wider, store, extra=("--supersede", "ref-2026-01-02"))
        self.assertEqual(code, 0, err)
        after = self.store_lines(store)
        self.assertEqual(len(after), 2)
        self.assertEqual(json.loads(after[0])["samples"], 10)
        self.assertEqual(after[1], before[1])

    def test_record_refuses_supersede_of_missing_run(self):
        store = os.path.join(self.tmp, "performance.jsonl")
        code, _, err = self.record(self.summary_file(), store, run="absent-run",
                                   extra=("--supersede", "absent-run"))
        self.assertEqual(code, 2)
        self.assertIn("not in", err)
        self.assertFalse(os.path.exists(store))

    def test_record_refuses_string_field_summary(self):
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        summary["sample_ms"] = "x"
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        store = os.path.join(self.tmp, "store.jsonl")
        code, _, err = self.record(path, store)
        self.assertEqual(code, 2)
        self.assertIn("sample_ms", err)
        self.assertFalse(os.path.exists(store))

    def test_record_refuses_non_integer_sample_count(self):
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        summary["scope"]["samples"] = "5"
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        store = os.path.join(self.tmp, "store.jsonl")
        code, _, err = self.record(path, store)
        self.assertEqual(code, 2)
        self.assertIn("scope.samples", err)
        self.assertFalse(os.path.exists(store))

    def test_record_refuses_incomplete_basis(self):
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        del summary["basis"]["interval_ms"]
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        code, _, err = self.record(path, os.path.join(self.tmp, "store.jsonl"))
        self.assertEqual(code, 2)
        self.assertIn("basis.interval_ms", err)

    def test_record_refuses_gate_that_disagrees_with_scope(self):
        path = self.summary_file()
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
        summary["scope"]["gate"]["samples"] = 4
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(summary, handle)
        code, _, err = self.record(path, os.path.join(self.tmp, "store.jsonl"))
        self.assertEqual(code, 2)
        self.assertIn("gate.samples", err)

    def test_record_refuses_foreign_summary(self):
        path = os.path.join(self.tmp, "summary.json")
        with open(path, "w", encoding="utf-8") as handle:
            json.dump({"schema_version": 2, "samples": 4}, handle)
        code, _, err = self.record(path, os.path.join(self.tmp, "store.jsonl"))
        self.assertEqual(code, 2)
        self.assertIn("schema", err)

    def test_record_requires_game_exe_blake3(self):
        code, _, err = self.record(self.summary_file(),
                                   os.path.join(self.tmp, "store.jsonl"),
                                   blake3=False)
        self.assertEqual(code, 2)
        self.assertIn("game-exe-blake3", err)

    def test_record_refuses_short_commit(self):
        code, _, err = self.record(self.summary_file(),
                                   os.path.join(self.tmp, "store.jsonl"),
                                   extra=("--commit", "c"))
        self.assertEqual(code, 2)

    def test_record_refuses_a_store_that_is_a_directory(self):
        store = os.path.join(self.tmp, "store.jsonl")
        os.makedirs(store)
        code, _, err = self.record(self.summary_file(), store)
        self.assertEqual(code, 2)
        self.assertIn("directory", err)
        self.assertNotIn("Traceback", err)

    def test_default_store_is_the_tracker_store(self):
        self.assertTrue(
            larp_run.default_store().endswith(
                os.path.join("docs", "knowledge-base", "performance.jsonl")))


class Conditions(Harness):
    def conditions(self, out, *extra):
        return self.cli(
            "conditions", "--out", out,
            "--run", "n3-reference",
            "--base", "larp v1.1.8",
            "--commit", COMMIT,
            "--binary-sha256", "f" * 64,
            "--console", "series-x",
            "--resolution", "3840x2160",
            "--rt", "auto",
            "--fg", "off",
            "--upscaler", "off",
            "--scale", "quality",
            "--cap", "60",
            "--game-exe-blake3", "b" * 64,
            "--gpu", "a synthetic GPU",
            "--driver", "a synthetic driver",
            "--proton", "a synthetic Proton",
            "--started-at", "2026-01-02T03:00:00Z",
            *extra,
        )

    def read(self, path):
        with open(path, encoding="utf-8") as handle:
            return handle.read()

    def test_conditions_writes_required_sections(self):
        out = os.path.join(self.tmp, "conditions.md")
        code, _, err = self.conditions(out)
        self.assertEqual(code, 0, err)
        text = self.read(out)
        for heading in ("## Candidate", "## Environment", "## Configuration",
                        "## Game data identity", "## Measurement",
                        "## Acceptance gates", "## Stop rule", "## Invalidation"):
            self.assertIn(heading, text)

    def test_conditions_names_candidate_and_hashes(self):
        out = os.path.join(self.tmp, "conditions.md")
        self.assertEqual(self.conditions(out)[0], 0)
        text = self.read(out)
        self.assertIn(COMMIT, text)
        self.assertIn("f" * 64, text)
        self.assertIn("b" * 64, text)

    def test_conditions_echoes_configuration(self):
        out = os.path.join(self.tmp, "conditions.md")
        code, _, err = self.conditions(
            out, "--resolution", "2560x1440", "--fg", "2x", "--cap", "40",
            "--console", "series-s", "--set", "LARP_EXAMPLE=1")
        self.assertEqual(code, 0, err)
        text = self.read(out)
        self.assertIn("2560x1440", text)
        self.assertIn("Frame generation: 2x", text)
        self.assertIn("Frame cap: 40", text)
        self.assertIn("series-s", text)
        self.assertIn("LARP_EXAMPLE=1", text)

    def test_conditions_speaks_of_samples_and_their_basis(self):
        out = os.path.join(self.tmp, "conditions.md")
        self.assertEqual(self.conditions(out)[0], 0)
        text = self.read(out)
        self.assertIn("32 in-world samples", text)
        self.assertIn("~160 s", text)
        self.assertIn("~1 s", text)
        self.assertNotIn("five-second window", text)

    def test_conditions_states_a_tip_frame_lines_population(self):
        out = os.path.join(self.tmp, "conditions.md")
        code, _, err = self.conditions(out, "--frame-line-mean-seconds", "5")
        self.assertEqual(code, 0, err)
        section = self.read(out).split("## Measurement")[1].split(
            "## Acceptance gates")[0]
        self.assertIn("~5 s", section)
        self.assertIn("every second since the last print", section)
        self.assertIn("--frame-line-mean-seconds 5", section)
        self.assertNotIn("~1 s", section)

    def test_conditions_gate_flag_adds_to_defaults(self):
        out = os.path.join(self.tmp, "conditions.md")
        code, _, err = self.conditions(out, "--gate", "a synthetic gate")
        self.assertEqual(code, 0, err)
        text = self.read(out)
        section = text.split("## Acceptance gates")[1].split("## Stop rule")[0]
        bullets = [line for line in section.splitlines() if line.startswith("- ")]
        self.assertEqual(len(bullets), len(larp_run.DEFAULT_GATES) + 1)
        self.assertIn("a synthetic gate", text)

    def test_conditions_includes_custom_invalidation(self):
        out = os.path.join(self.tmp, "conditions.md")
        code, _, err = self.conditions(out, "--invalidate", "a synthetic invalidation")
        self.assertEqual(code, 0, err)
        self.assertIn("a synthetic invalidation", self.read(out))


if __name__ == "__main__":
    unittest.main(verbosity=2)
