#!/usr/bin/env python3
"""larp_run — the run harness for the larp base (N1).

    python3 scripts/larp_run.py parse RUN.log [--min-draws N] [--slow-ms MS]
                                              [--min-samples N]
                                              [--frame-line-mean-seconds S]
    python3 scripts/larp_run.py record SUMMARY.json [--store PATH] [--supersede RUN]
                                              <conditions>
    python3 scripts/larp_run.py conditions --out FILE <conditions>

`parse` reads a larp play.log and prints one JSON summary on stdout.

**Two populations, and every field says which one it is.**

- A **sample** is one printed frame line. How much one line covers is the
  layer's age, and the tool is told rather than guessing: on our base (v1.1.8)
  the counters reset after >= 1 s and the line reports that second, a **~1 s
  mean**; from larpcity `3990964` each second adds its totals to a headline and
  the line divides them out, so it is a **mean of every second since the last
  print** — a ~5 s aggregate at the ~5 s print. Both eras' sites are in
  `crates/larp-gpu/src/host.rs` (the meter's per-second bucket and its ~5 s
  print); the line numbers move between bases, so they are named by what they
  do and never by number. `--frame-line-mean-seconds` states which
  (default 1, the v1.1.8 line; pass 5 for a tip log); the summary records it as
  `scope.frame_line_mean_seconds`, the basis text is written from it, and
  `record` carries it, so a later reader knows the population.
- An **interval** is the ~5 s between prints. Its frame count and longest
  frame come from the companion line the layer prints immediately before each
  frame line, `times between presents over N frames: ... longest X`
  (the meter's `intervals_line()`); `interval_ms = interval_seconds * 1000 /
  presents`.
  That is the five-second mean, and it is the one that agrees with the frame
  count. `worst_frame_ms` and the counts of intervals holding a frame over
  600 ms / 1000 ms come from the same line, because a mean hides a stall.

Lines from the same target that are not reports are excused **by name** in
`EXCUSED`: the build banner, the once-a-run device and swap-chain lines, the
display-mode line (once a run, and only when `LARP_DISPLAY_MODE` names
borderless or fullscreen), the card-memory line, and — with `LARP_CARD_TIMES`
set — the copy-queue-per-frame line. The banner is also one of the two marks
that date a log as a tip's; the other is the busy share `f9d5a35` appends to
the frame line itself, which is no separate line and no excuse — the line it
rides on is a sample. Read either mark as a ~1 s line and `parse` says so on
stderr. Anything else naming `larp_gpu::host:` is corruption and is counted in
`source.malformed_lines`, so a mangled frame line still fails the gate.

The headline `frame_ms.mean` is the true frame mean
`span_seconds * 1000 / frames_counted`, frame-weighted over the intervals; the
sample mean is published separately as `sample_ms.mean` and is not comparable
to it. `percentiles` (p90) are the lower-neighbour rank
`sorted[int(0.9 * (n - 1))]`, the convention `scripts/frame_budget.py` and the
tracker use, over the population they name.

In-world definition: a sample is in-world when its `draws/frame` is greater
than the minimum draw count (`--min-draws`, default 100). The title's menu and
loading screens report tens of draws; the world reports thousands.

`record` appends one schema-stable record to the tracker's JSONL store and
refuses a run name already in it, unless `--supersede RUN` is given: that
replaces the run's record in place, so a wrong durable record can be corrected
without editing the store by hand. The default store is
`docs/knowledge-base/performance.jsonl` (override with `--store` or
`LEOTUX_RUN_STORE`); the page `docs/knowledge-base/run-performance-tracker.md`
is the readable view and is not written by this tool.

`conditions` writes the conditions file a run is briefed with: candidate and
hashes, environment, configuration, game data identity, measurement basis,
acceptance gates, stop rule and the invalidation list.

Standard library only. Nothing is written except the store given to `record`
and the file given to `conditions --out`.
"""

import argparse
import datetime
import hashlib
import json
import os
import platform
import re
import statistics
import sys

SCHEMA_VERSION = 3
DEFAULT_MIN_DRAWS = 100
DEFAULT_SLOW_MS = 60.0
DEFAULT_MIN_SAMPLES = 32
# What one printed frame line covers. v1.1.8 prints the last second's counters
# (1.0); from larpcity 3990964 it prints every second since the last line, a
# ~5 s aggregate. Stated by the operator, never inferred from the counted
# fields: those are worded identically in both eras. Only the tip's extras date
# a log — the build banner, and the busy share `f9d5a35` appends to the frame
# line — and an extra is enough to warn, not to decide the population.
DEFAULT_FRAME_LINE_MEAN_SECONDS = 1.0
NOMINAL_INTERVAL_SECONDS = 5.0
FRAME_OVER_THRESHOLDS = (600, 1000)
DEFAULT_STORE_SUFFIX = os.path.join("docs", "knowledge-base", "performance.jsonl")

ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
NUMBER = r"-?[0-9]+(?:\.[0-9]+)?"
HOST_PREFIX = (
    r"^(?P<timestamp>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?)\s+"
    r"INFO\s+larp_gpu::host:\s+"
)
FRAME_RE = re.compile(
    HOST_PREFIX
    + rf"(?P<fps>{NUMBER}) fps,\s+"
    rf"(?P<sample_ms>{NUMBER}) ms/frame\s+"
    rf"\((?P<preparing_ms>{NUMBER}) ms preparing: copies "
    rf"(?P<copies_ms>{NUMBER}) ms (?P<copies_mb>{NUMBER}) MB; "
    rf"(?P<gpu_ms>{NUMBER}) ms on the GPU; "
    rf"(?P<copy_back_ms>{NUMBER}) ms copying back (?P<copy_back_mb>{NUMBER}) MB\),\s+"
    rf"(?P<draws>{NUMBER}) draws/frame"
)
INTERVALS_RE = re.compile(
    HOST_PREFIX
    + r"times between presents over "
    rf"(?P<presents>[0-9]+) frames: shortest {NUMBER} ms, "
    rf"median {NUMBER}, 95th percentile {NUMBER}, 99th (?:percentile )?{NUMBER}, "
    rf"longest (?P<longest_ms>{NUMBER});"
)
# The same target's other lines: not reports, and not corruption. Each entry is
# named, with what writes it, so that excusing a line is a decision somebody can
# read and test — an unknown line naming the target is still corruption.
#   build:        the once-a-run banner, `LarpCity (github.com/larpcity/larp):
#                 larp build …` (part of the tip; v1.1.8 has no such line).
#   lifecycle:    once a run, when the device and the swap chain are made
#                 (`host device: …`, `swap chain: …`).
#   display mode: once a run, when `LARP_DISPLAY_MODE` names borderless or
#                 fullscreen (`display mode: borderless fullscreen queued on
#                 window thread`); both eras write it, at this target.
#   card memory:  the capability line (`card memory the CPU maps …`) and d5b8b74's
#                 per-print `card memory, the system's count: …`.
#   copy queue:   4e27c79's per-second `the copy queue per frame: …`, at INFO
#                 when LARP_CARD_TIMES is set — which we set.
EXCUSED = (
    ("build", re.compile(
        HOST_PREFIX + r"LarpCity \(github\.com/larpcity/larp\): larp build ")),
    ("lifecycle", re.compile(
        HOST_PREFIX + r"(?:host device:|swap chain:)")),
    ("display mode", re.compile(
        HOST_PREFIX + r"display mode: borderless fullscreen queued on window thread")),
    ("card memory", re.compile(
        HOST_PREFIX + r"card memory\b")),
    ("copy queue", re.compile(
        HOST_PREFIX + r"the copy queue per frame: ")),
    #   memory gates: once a run at startup, `memory gates: …` (`host.rs`).
    ("memory gates", re.compile(
        HOST_PREFIX + r"memory gates: ")),
    #   mip ahead:  every ~5 s in-world, the mip make-ahead figures
    #               (`mip handles' textures made ahead since the last line: …`),
    #               only while the make-ahead pool moved something.
    ("mip ahead", re.compile(
        HOST_PREFIX + r"\s*mip handles' textures made ahead since the last line: ")),
    #   native 16-bit: the startup probe's INFO lines and the WARN that says
    #               the device has no 16-bit shader operations.
    ("native 16-bit", re.compile(
        HOST_PREFIX + r"native 16-bit translation: ")),
    ("native 16-bit", re.compile(
        r"^(?P<timestamp>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?)\s+WARN\s+larp_gpu::host:\s+"
        r"host device: no native 16-bit shader operations")),
    #   send as prepared: once a run at start and at exit, the report-mode line
    #               `send as prepared: groups planned and timed, behaviour unchanged (report)`
    #               (target larp_gpu::host::sendprep).
    ("send as prepared", re.compile(
        r"^(?P<timestamp>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?)\s+INFO\s+larp_gpu::host::sendprep:\s+"
        r"send as prepared")),
    #   texture drains: the 5 s line of the drains since the last line
    #               (`  texture drains since the last line: ...`), at the host target.
    ("texture drains", re.compile(
        HOST_PREFIX + r"\s*texture drains since the last line: ")),
    #   async close: the once-a-run LARP_ASYNC_CLOSE state line (target larp_gpu::host::closing).
    ("async close", re.compile(
        r"^(?P<timestamp>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?)\s+INFO\s+larp_gpu::host::closing:\s+"
        r"(?:perf: async command-list close worker \(LARP_ASYNC_CLOSE\)|closes a frame: )")),
    #   hitch:      the WARN long-frame report (`hitch: frame interval exceeded threshold ...`)
    #               and its detail (`submission detail for long frame ...`) at the host target.
    ("hitch", re.compile(
        r"^(?P<timestamp>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z?)\s+WARN\s+larp_gpu::host:\s+"
        r"(?:hitch: frame interval exceeded threshold|submission detail for long frame)")),
)
# f9d5a35's tail on the frame line, after the counted fields and the dropped
# ones: the card's busy share, or the wording it uses when no card clock answers
# (`host.rs`, `busy_text()`). Both attach to "the card" without a space — the
# share's branch has one before "about", the no-clock branch's "'s" none, and a
# space between them matches neither line the layer writes. v1.1.8's line ends
# at "indirect executions", so a frame line ending here dates the log without
# needing the banner.
BUSY_TAIL_RE = re.compile(
    r"; the card(?: about [0-9]+% busy|'s busy share unknown \(no card clock\))$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
BLAKE3_RE = re.compile(r"^[0-9a-f]{64}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")

SUMMARY_KEYS = (
    "schema_version",
    "source",
    "basis",
    "scope",
    "sample_ms",
    "sample_fps",
    "samples_over_ms",
    "interval_ms",
    "intervals_over_ms",
    "frame_ms",
    "frames_counted",
    "worst_frame_ms",
    "intervals_with_frame_over_ms",
    "first_timestamp",
    "last_timestamp",
)

RECORD_KEYS = (
    "schema_version",
    "run",
    "started_at",
    "recorded_at",
    "base",
    "commit",
    "binary_sha256",
    "game_exe_blake3",
    "console",
    "resolution",
    "rt",
    "fg",
    "upscaler",
    "scale",
    "cap",
    "basis",
    "frame_line_mean_seconds",
    "samples",
    "sample_seconds",
    "sample_ms",
    "sample_fps",
    "samples_over_ms",
    "intervals",
    "interval_seconds",
    "interval_ms",
    "intervals_over_ms",
    "frame_ms",
    "frames_counted",
    "worst_frame_ms",
    "intervals_with_frame_over_ms",
    "span_seconds",
    "elapsed_seconds",
    "first_interval_seconds",
    "gap_seconds",
    "first_timestamp",
    "last_timestamp",
    "gate",
    "verdict",
    "evidence",
    "invalidations",
    "source",
)

BASIS = {
    "unit": "sample over interval",
    "sample": "one printed line: a ~1 s mean; the layer's counters reset at "
              ">= 1 s (host.rs, the meter's per-second bucket; line numbers "
              "move between bases)",
    "print_interval": "one line per ~5 s (host.rs, the meter's print); the "
                      "companion 'times between presents over N frames' line "
                      "covers the print interval and carries its frame count",
    "sample_ms": "the printed ms value, one ~1 s mean per line",
    "interval_ms": "interval_seconds * 1000 / presents",
    "frame_ms_mean": "span_seconds * 1000 / frames_counted, frame-weighted "
                     "over the intervals",
    "sample_ms_mean": "unweighted mean of the printed samples",
    "sample_seconds": "estimated as samples * nominal 1 s; the exact "
                      "per-sample interval is not printed",
    "percentiles": "lower-neighbour rank sorted[int(0.9 * (n - 1))] over the "
                   "population named by the field",
    "in_world": "draws/frame > min_draws",
    "worst_frame_ms": "longest single frame in a print interval, from its "
                      "companion line",
    "span_seconds": "sum of the print intervals that have a companion frame "
                    "count; the time frames_counted were counted over",
    "gap_seconds": "elapsed_seconds minus the paired print intervals inside "
                   "the span (the first is excluded when it starts before "
                   "first_timestamp): time inside the span covered by no "
                   "paired interval",
    "intervals_with_frame_over_ms": "count of print intervals whose longest "
                                    "single frame exceeds N ms; a count of "
                                    "intervals, not of frames",
    "sample_fps_mean": "unweighted mean of the printed per-sample rates; it is "
                       "not 1000 / sample_ms.mean",
}


def sample_words(frame_line_mean_seconds: float) -> str:
    """What one printed frame line covers, in words: v1.1.8's second or the tip's aggregate."""
    if frame_line_mean_seconds == DEFAULT_FRAME_LINE_MEAN_SECONDS:
        return "a ~1 s mean"
    return ("a ~%g s mean of every second since the last print"
            % frame_line_mean_seconds)


def basis_for(frame_line_mean_seconds: float) -> dict:
    """`BASIS` in the words of the era whose printed line covers that many seconds."""
    basis = dict(BASIS)
    if frame_line_mean_seconds == DEFAULT_FRAME_LINE_MEAN_SECONDS:
        return basis
    span = "~%g s" % frame_line_mean_seconds
    basis["sample"] = (
        "one printed line: a mean of every second since the last print (%s, "
        "larpcity 3990964), not the last second's; each second's counters are "
        "added to a headline at >= 1 s and divided out at the ~5 s print "
        "(host.rs, the meter; line numbers move between bases)" % span)
    basis["sample_ms"] = "the printed ms value, one %s mean per line" % span
    basis["sample_seconds"] = (
        "estimated as samples * %s; the exact per-sample interval is not "
        "printed" % span)
    return basis


def default_gates(frame_line_mean_seconds: float) -> tuple:
    """The acceptance gates in the words of the era's printed line."""
    return (
        "At least 32 in-world samples (each %s, printed every ~5 s) at the "
        "reference spot (prologue, standing), spanning at least ~160 s; stopped "
        "rather than played." % sample_words(frame_line_mean_seconds),
        "The printed sample is the measurement, not an overlay average; the print "
        "interval's frame-weighted mean and its longest frame are reported beside "
        "it, because the sample hides stalls.",
        "Ray tracing and frame generation states are recorded here; a number "
        "without them is not comparable.",
        "0 unhandled faults and a clean stop; a crash before the sample count "
        "rejects the run.",
        "The record names sample and interval statistics separately, the preparing, "
        "copy, GPU and copy-back split, the median draw count, the frames counted, "
        "and the longest single frame.",
    )


DEFAULT_GATES = default_gates(DEFAULT_FRAME_LINE_MEAN_SECONDS)

DEFAULT_STOP_RULE = (
    "Stop at the reference spot after at least 32 in-world samples spanning "
    "~160 s of world time, or immediately on a crash, a hang past 30 s, a lost "
    "window, or leaving the world. A crash ends the run as rejected; it is not "
    "retried silently."
)

DEFAULT_INVALIDATIONS = (
    "Menu-only samples (draws at or below the threshold), or the scene left "
    "before the sample count.",
    "Frame generation, a substituted upscaler, or a cap below the measured rate "
    "silently in effect.",
    "A median draw count far from the reference: the workload changed, so the "
    "sample is not comparable.",
    "A layer commit or binary hash different from the one named here.",
    "An environment variable set for the run but not listed under Configuration.",
    "Fewer than 32 in-world samples, or a crash before the sample count.",
)


class HarnessError(Exception):
    """A measured input the tool refuses to guess about."""

    exit_code = 2


class DuplicateRun(HarnessError):
    """The store already holds this run name and no supersede was asked for."""

    exit_code = 3


def now() -> str:
    return (
        datetime.datetime.now(datetime.timezone.utc)
        .replace(microsecond=0)
        .isoformat()
        .replace("+00:00", "Z")
    )


def strip_ansi(line: str) -> str:
    return ANSI_RE.sub("", line)


def moment(text: str) -> datetime.datetime:
    return datetime.datetime.fromisoformat(text.replace("Z", "+00:00"))


def round3(value: float) -> float:
    return round(float(value), 3)


def sha256_file(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def default_store() -> str:
    """The tracker's JSONL store, beside its page; env overrides the default."""
    override = os.environ.get("LEOTUX_RUN_STORE")
    if override:
        return override
    repo = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    return os.path.join(repo, DEFAULT_STORE_SUFFIX)


def excused_by(line: str):
    """The name of the entry that excuses this line, or None when none does."""
    for name, pattern in EXCUSED:
        if pattern.match(line):
            return name
    return None


def read_windows(path: str):
    """Every printed sample, its print interval, its companion line, and the two
    things only a tip-era host writes: a LarpCity build banner and a frame
    line's busy share."""
    windows = []
    malformed = 0
    lines = 0
    tip_banner = False
    tip_busy = False
    pending = None
    previous = None
    with open(path, encoding="utf-8", errors="replace") as handle:
        for lines, line in enumerate(handle, 1):
            plain = strip_ansi(line)
            if "larp_gpu::host:" not in plain:
                continue
            frame = FRAME_RE.match(plain)
            if frame:
                stamp = moment(frame.group("timestamp"))
                windows.append({
                    "timestamp": frame.group("timestamp"),
                    "fps": float(frame.group("fps")),
                    "sample_ms": float(frame.group("sample_ms")),
                    "preparing_ms": float(frame.group("preparing_ms")),
                    "copies_ms": float(frame.group("copies_ms")),
                    "copies_mb": float(frame.group("copies_mb")),
                    "gpu_ms": float(frame.group("gpu_ms")),
                    "copy_back_ms": float(frame.group("copy_back_ms")),
                    "copy_back_mb": float(frame.group("copy_back_mb")),
                    "draws": float(frame.group("draws")),
                    "intervals": pending,
                    "interval_seconds": (
                        (stamp - previous).total_seconds()
                        if previous is not None else None
                    ),
                })
                if BUSY_TAIL_RE.search(plain.rstrip()):
                    tip_busy = True
                pending = None
                previous = stamp
                continue
            intervals = INTERVALS_RE.match(plain)
            if intervals:
                presents = int(intervals.group("presents"))
                if presents < 1:
                    raise HarnessError(
                        "companion line at %s reports 0 frames; the interval's "
                        "mean cannot be formed" % intervals.group("timestamp"))
                pending = {
                    "presents": presents,
                    "longest_ms": float(intervals.group("longest_ms")),
                }
                continue
            excuse = excused_by(plain)
            if excuse:
                tip_banner = tip_banner or excuse == "build"
                continue
            # Any other line naming the target is corruption, including one cut
            # before its "fps," token and one mangled inside the counted fields.
            malformed += 1
    return windows, malformed, lines, tip_banner, tip_busy


def tip_dating(tip_banner: bool, tip_busy: bool) -> str:
    """What dates a log as a tip's, in the words of a sentence, or '' for none.

    Two independent marks, because a log handed to the tool may be an excerpt:
    the build banner can scroll out of the file, and a frame line's busy share
    survives as long as one frame line does.
    """
    if tip_banner and tip_busy:
        return "names a LarpCity build and carries a frame line's busy share"
    if tip_banner:
        return "names a LarpCity build"
    if tip_busy:
        return ("carries a frame line's busy share (f9d5a35's tail, which predates "
                "3990964's aggregate, so check the build)")
    return ""


def statistics_of(values):
    return {
        "mean": round3(statistics.mean(values)),
        "median": round3(statistics.median(values)),
    }


def p90(values):
    ordered = sorted(values)
    return round3(ordered[int(0.9 * (len(ordered) - 1))])


def parse_log(path: str, min_draws: int, slow_ms: float,
              min_samples: int = DEFAULT_MIN_SAMPLES,
              frame_line_mean_seconds: float = DEFAULT_FRAME_LINE_MEAN_SECONDS,
              ) -> dict:
    if min_draws < 0:
        raise HarnessError("--min-draws must not be negative")
    if slow_ms <= 0:
        raise HarnessError("--slow-ms must be positive")
    if min_samples < 1:
        raise HarnessError("--min-samples must be at least 1")
    if frame_line_mean_seconds <= 0:
        raise HarnessError(
            "--frame-line-mean-seconds must be positive: it is what one printed "
            "line covers, and a line covers at least some time")
    try:
        windows, malformed, lines, tip_banner, tip_busy = read_windows(path)
    except OSError as error:
        raise HarnessError("cannot read %s: %s" % (path, error)) from error
    if frame_line_mean_seconds == DEFAULT_FRAME_LINE_MEAN_SECONDS:
        dating = tip_dating(tip_banner, tip_busy)
        if dating:
            # Either extra is something only a tip-era host writes, so it dates
            # the log if not the numbers. Said, not acted on: the population
            # stays what the operator passed, and the record keeps it.
            print(
                "larp_run: %s %s, and a 3990964-or-later build prints a mean of "
                "every second since the last line (a ~5 s aggregate at the ~5 s "
                "print). This summary is labelled a ~1 s line; pass "
                "--frame-line-mean-seconds 5 if this log is from such a build, "
                "or the record will understate what each sample covers."
                % (path, dating), file=sys.stderr)
    world = [window for window in windows if window["draws"] > min_draws]
    if not world:
        raise HarnessError(
            "no in-world samples in %s: %d frame lines, none with draws > %d"
            % (path, len(windows), min_draws)
        )

    sample_ms = [window["sample_ms"] for window in world]
    sample_fps = [window["fps"] for window in world]
    durations = [window["interval_seconds"] for window in world
                 if window["interval_seconds"] is not None]
    interval_pairs = [
        (window["interval_seconds"], window["intervals"]["presents"])
        for window in world
        if window["interval_seconds"] is not None and window["intervals"]
    ]
    interval_values = [1000.0 * seconds / presents
                       for seconds, presents in interval_pairs]
    frames_counted = sum(presents for _, presents in interval_pairs)
    frame_sum_ms = sum(1000.0 * seconds for seconds, _ in interval_pairs)
    frame_mean = frame_sum_ms / frames_counted if frames_counted else None

    over = [window for window in world if window["sample_ms"] > slow_ms]
    over.sort(key=lambda window: window["sample_ms"], reverse=True)
    interval_over = [value for value in interval_values if value > slow_ms]
    longests = [window["intervals"]["longest_ms"] for window in world
                if window["intervals"] is not None]
    first, last = moment(world[0]["timestamp"]), moment(world[-1]["timestamp"])
    elapsed = (last - first).total_seconds()
    # span is the time frames_counted were counted over: only intervals whose
    # companion line gave a frame count. The first window's interval begins
    # before first_timestamp, so it is not inside the span and does not cover
    # any of it; a later first paired interval does lie inside.
    span = sum(seconds for seconds, _ in interval_pairs)
    first_window = world[0]
    first_interval = first_window["interval_seconds"]
    if first_window["intervals"] is not None and first_interval is not None:
        covered_inside = span - first_interval
    else:
        covered_inside = span
    gap = max(0.0, elapsed - covered_inside)

    return {
        "schema_version": SCHEMA_VERSION,
        "source": {
            "path": os.path.abspath(path),
            "sha256": sha256_file(path),
            "lines": lines,
            "frame_lines": len(windows),
            "malformed_lines": malformed,
        },
        "basis": basis_for(frame_line_mean_seconds),
        "scope": {
            "min_draws": min_draws,
            "slow_ms": round3(slow_ms),
            "frame_line_mean_seconds": float(frame_line_mean_seconds),
            "samples": len(world),
            "intervals": len(interval_pairs),
            "filtered_out": len(windows) - len(world),
            "sample_seconds": {
                "nominal": float(frame_line_mean_seconds),
                "count": len(world),
                "estimated": round3(len(world) * frame_line_mean_seconds),
                "frames": round(sum(sample_fps) * frame_line_mean_seconds),
            },
            "interval_seconds": {
                "nominal": NOMINAL_INTERVAL_SECONDS,
                "min": round3(min(durations)) if durations else None,
                "median": (round3(statistics.median(durations))
                           if durations else None),
                "max": round3(max(durations)) if durations else None,
            },
            "span_seconds": round3(span),
            "elapsed_seconds": round3(elapsed),
            "first_interval_seconds": (round3(first_interval)
                                       if first_interval is not None else None),
            "gap_seconds": round3(gap),
            "gate": {
                "required_samples": min_samples,
                "samples": len(world),
                "met": len(world) >= min_samples,
            },
        },
        "sample_ms": {
            "median": round3(statistics.median(sample_ms)),
            "mean": round3(statistics.mean(sample_ms)),
            "p90": p90(sample_ms),
            "max": round3(max(sample_ms)),
        },
        "sample_fps": {
            "median": round3(statistics.median(sample_fps)),
            "mean": round3(statistics.mean(sample_fps)),
            "p90": p90(sample_fps),
            "max": round3(max(sample_fps)),
        },
        "samples_over_ms": {
            "threshold_ms": round3(slow_ms),
            "count": len(over),
            "fraction": round3(len(over) / len(world)),
            "longest_ms": round3(over[0]["sample_ms"]) if over else None,
            "samples": [
                {
                    "timestamp": window["timestamp"],
                    "sample_ms": round3(window["sample_ms"]),
                    "fps": round3(window["fps"]),
                    "draws": round3(window["draws"]),
                }
                for window in over
            ],
        },
        "interval_ms": {
            "median": (round3(statistics.median(interval_values))
                       if interval_values else None),
            "mean": round3(frame_mean) if frame_mean is not None else None,
            "mean_unweighted": (round3(statistics.mean(interval_values))
                                if interval_values else None),
            "p90": p90(interval_values) if interval_values else None,
            "max": round3(max(interval_values)) if interval_values else None,
        },
        "intervals_over_ms": {
            "threshold_ms": round3(slow_ms),
            "count": len(interval_over),
            "fraction": (round3(len(interval_over) / len(interval_pairs))
                         if interval_pairs else None),
            "longest_ms": round3(max(interval_over)) if interval_over else None,
        },
        "frame_ms": {"mean": round3(frame_mean) if frame_mean is not None else None},
        "frames_counted": frames_counted,
        "worst_frame_ms": round3(max(longests)) if longests else None,
        "intervals_with_frame_over_ms": {
            str(threshold): sum(1 for longest in longests if longest > threshold)
            for threshold in FRAME_OVER_THRESHOLDS
        },
        "first_timestamp": world[0]["timestamp"],
        "last_timestamp": world[-1]["timestamp"],
    }


def _is_number(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _need(mapping, key, kind, where):
    if not isinstance(mapping, dict) or key not in mapping:
        raise HarnessError("%s.%s is missing" % (where, key))
    value = mapping[key]
    checks = {
        "dict": lambda v: isinstance(v, dict),
        "list": lambda v: isinstance(v, list),
        "str": lambda v: isinstance(v, str),
        "number": _is_number,
        "int": lambda v: isinstance(v, int) and not isinstance(v, bool),
        "bool": lambda v: isinstance(v, bool),
        "number_or_null": lambda v: v is None or _is_number(v),
    }
    if not checks[kind](value):
        raise HarnessError(
            "%s.%s must be %s, got %r" % (where, key, kind, value)
        )
    return value


def validate_summary(summary: dict) -> None:
    """Refuse a summary whose shape or types are not exactly ours."""
    source = _need(summary, "source", "dict", "summary")
    _need(source, "path", "str", "source")
    sha = _need(source, "sha256", "str", "source")
    if not SHA256_RE.match(sha):
        raise HarnessError("source.sha256 is not 64 lowercase hex digits")
    for key in ("lines", "frame_lines", "malformed_lines"):
        if _need(source, key, "int", "source") < 0:
            raise HarnessError("source.%s must not be negative" % key)

    basis = _need(summary, "basis", "dict", "summary")
    if _need(basis, "unit", "str", "basis") != BASIS["unit"]:
        raise HarnessError("basis.unit must be %r" % BASIS["unit"])
    for key in BASIS:
        if not isinstance(_need(basis, key, "str", "basis"), str):
            raise HarnessError("basis.%s must be a string" % key)

    scope = _need(summary, "scope", "dict", "summary")
    if _need(scope, "min_draws", "int", "scope") < 0:
        raise HarnessError("scope.min_draws must not be negative")
    if _need(scope, "slow_ms", "number", "scope") <= 0:
        raise HarnessError("scope.slow_ms must be positive")
    mean_seconds = _need(scope, "frame_line_mean_seconds", "number", "scope")
    if mean_seconds <= 0:
        raise HarnessError(
            "scope.frame_line_mean_seconds must be positive: it is what one "
            "printed line covers")
    samples = _need(scope, "samples", "int", "scope")
    if samples < 1:
        raise HarnessError("scope.samples must be at least 1")
    intervals = _need(scope, "intervals", "int", "scope")
    if intervals < 0 or intervals > samples:
        raise HarnessError("scope.intervals must be between 0 and scope.samples")
    if _need(scope, "filtered_out", "int", "scope") < 0:
        raise HarnessError("scope.filtered_out must not be negative")

    sample_seconds = _need(scope, "sample_seconds", "dict", "scope")
    nominal = _need(sample_seconds, "nominal", "number", "scope.sample_seconds")
    if nominal != mean_seconds:
        raise HarnessError(
            "scope.sample_seconds.nominal (%r) must be "
            "scope.frame_line_mean_seconds (%r): one population, one number"
            % (nominal, mean_seconds))
    _need(sample_seconds, "count", "int", "scope.sample_seconds")
    _need(sample_seconds, "estimated", "number", "scope.sample_seconds")
    _need(sample_seconds, "frames", "int", "scope.sample_seconds")

    seconds = _need(scope, "interval_seconds", "dict", "scope")
    _need(seconds, "nominal", "number", "scope.interval_seconds")
    for key in ("min", "median", "max"):
        _need(seconds, key, "number_or_null", "scope.interval_seconds")
    for key in ("span_seconds", "elapsed_seconds", "gap_seconds"):
        _need(scope, key, "number", "scope")
    _need(scope, "first_interval_seconds", "number_or_null", "scope")

    gate = _need(scope, "gate", "dict", "scope")
    if _need(gate, "required_samples", "int", "scope.gate") < 1:
        raise HarnessError("scope.gate.required_samples must be at least 1")
    if _need(gate, "samples", "int", "scope.gate") != samples:
        raise HarnessError(
            "scope.gate.samples must equal scope.samples (%d != %d)"
            % (gate["samples"], samples))
    if not isinstance(_need(gate, "met", "bool", "scope.gate"), bool):
        raise HarnessError("scope.gate.met must be bool")

    for name in ("sample_ms", "sample_fps"):
        block = _need(summary, name, "dict", "summary")
        for key in ("median", "mean", "p90", "max"):
            _need(block, key, "number", name)
    interval_ms = _need(summary, "interval_ms", "dict", "summary")
    for key in ("median", "mean", "mean_unweighted", "p90", "max"):
        _need(interval_ms, key, "number_or_null", "interval_ms")
    frame_block = _need(summary, "frame_ms", "dict", "summary")
    _need(frame_block, "mean", "number_or_null", "frame_ms")
    if _need(summary, "frames_counted", "int", "summary") < 0:
        raise HarnessError("frames_counted must not be negative")
    _need(summary, "worst_frame_ms", "number_or_null", "summary")
    frames_over = _need(summary, "intervals_with_frame_over_ms", "dict", "summary")
    for key, value in frames_over.items():
        if not isinstance(value, int) or isinstance(value, bool):
            raise HarnessError(
                "intervals_with_frame_over_ms.%s must be an integer, got %r" % (key, value))

    for name, keys in (
        ("samples_over_ms",
         ("threshold_ms", "count", "fraction", "longest_ms", "samples")),
        ("intervals_over_ms",
         ("threshold_ms", "count", "fraction", "longest_ms")),
    ):
        block = _need(summary, name, "dict", "summary")
        _need(block, "threshold_ms", "number", name)
        if _need(block, "count", "int", name) < 0:
            raise HarnessError("%s.count must not be negative" % name)
        _need(block, "fraction", "number_or_null", name)
        _need(block, "longest_ms", "number_or_null", name)
        if name == "samples_over_ms":
            entries = _need(block, "samples", "list", name)
            for entry in entries:
                if not isinstance(entry, dict):
                    raise HarnessError(
                        "samples_over_ms.samples entries must be objects")

    for key in ("first_timestamp", "last_timestamp"):
        stamp = _need(summary, key, "str", "summary")
        try:
            moment(stamp)
        except ValueError as error:
            raise HarnessError(
                "%s is not ISO 8601: %s" % (key, error)) from error


def fill_missing_era(summary: dict) -> None:
    """Give a schema-3 summary written before the field its era: v1.1.8's second.

    Only the parser that did not know the population could have written one, and
    it only knew the one-second line; the field arrives without a schema bump, so
    an older summary is read rather than refused.
    """
    scope = summary.get("scope")
    if isinstance(scope, dict) and "frame_line_mean_seconds" not in scope:
        scope["frame_line_mean_seconds"] = DEFAULT_FRAME_LINE_MEAN_SECONDS


def load_summary(path: str) -> dict:
    try:
        with open(path, encoding="utf-8") as handle:
            summary = json.load(handle)
    except OSError as error:
        raise HarnessError("cannot read %s: %s" % (path, error)) from error
    except json.JSONDecodeError as error:
        raise HarnessError("%s is not JSON: %s" % (path, error)) from error
    if not isinstance(summary, dict):
        raise HarnessError("%s is not a summary object" % path)
    if summary.get("schema_version") != SCHEMA_VERSION:
        raise HarnessError(
            "summary schema %r is not the supported schema %d"
            % (summary.get("schema_version"), SCHEMA_VERSION)
        )
    missing = [key for key in SUMMARY_KEYS if key not in summary]
    if missing:
        raise HarnessError(
            "summary is missing %s" % ", ".join(missing))
    fill_missing_era(summary)
    validate_summary(summary)
    return summary


def read_store_lines(path: str):
    if os.path.isdir(path):
        raise HarnessError(
            "--store %s is a directory; give a file path" % path)
    if not os.path.exists(path):
        return []
    try:
        with open(path, encoding="utf-8") as handle:
            return [line.rstrip("\n") for line in handle if line.strip()]
    except OSError as error:
        raise HarnessError("cannot read %s: %s" % (path, error)) from error


def find_run(lines, run, path):
    for position, line in enumerate(lines):
        try:
            record = json.loads(line)
        except json.JSONDecodeError as error:
            raise HarnessError(
                "%s record %d is not JSON: %s" % (path, position + 1, error)
            ) from error
        if record.get("run") == run:
            return position
    return None


def binary_digest(binary: str, digest: str) -> str:
    if binary and digest:
        raise HarnessError("give --binary or --binary-sha256, not both")
    if binary:
        try:
            digest = sha256_file(binary)
        except OSError as error:
            raise HarnessError("cannot read %s: %s" % (binary, error)) from error
    if not digest or not SHA256_RE.match(digest):
        raise HarnessError("binary sha256 is not 64 lowercase hex digits")
    return digest


def check_blake3(digest):
    if digest and not BLAKE3_RE.match(digest):
        raise HarnessError("game executable BLAKE3 is not 64 lowercase hex digits")
    return digest


def check_commit(commit: str) -> str:
    if not COMMIT_RE.match(commit or ""):
        raise HarnessError(
            "--commit must be the full 40 lowercase hex digits, got %r" % commit)
    return commit


def write_store(path: str, lines) -> None:
    try:
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")
            handle.flush()
            os.fsync(handle.fileno())
    except OSError as error:
        raise HarnessError("cannot write %s: %s" % (path, error)) from error


def append_store(path: str, line: str) -> None:
    try:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")
            handle.flush()
            os.fsync(handle.fileno())
    except OSError as error:
        raise HarnessError("cannot write %s: %s" % (path, error)) from error


def _relative_source_path(path: str) -> str:
    """A log inside the session's run directory is named relatively.

    `parse` writes an absolute path; the store carries `../run-dirs/...` so the
    tracked page names no absolute home directory. Any other path is kept as
    given.
    """
    marker = "/run-dirs/"
    if os.path.isabs(path) and marker in path:
        return "../run-dirs/" + path.split(marker, 1)[1]
    return path


def record_command(args) -> dict:
    summary = load_summary(args.summary)
    digest = binary_digest(args.binary, args.binary_sha256)
    commit = check_commit(args.commit)
    if not args.game_exe_blake3:
        raise HarnessError(
            "--game-exe-blake3 is required to record a run: the tracker's "
            "comparability rule needs the title build"
        )
    check_blake3(args.game_exe_blake3)
    if args.cap <= 0:
        raise HarnessError("--cap must be positive")
    store = args.store or default_store()
    run = args.run.strip()
    if not run:
        raise HarnessError("--run must not be empty")
    lines = read_store_lines(store)
    position = find_run(lines, run, store)
    if args.supersede:
        if args.supersede != run:
            raise HarnessError(
                "--supersede %r must name the same run as --run %r; a supersede "
                "corrects one record, it does not rename one"
                % (args.supersede, run)
            )
        if position is None:
            raise HarnessError(
                "run %r is not in %s; nothing to supersede" % (run, store))
    elif position is not None:
        raise DuplicateRun(
            "run %r is already recorded in %s; refusing to append it again "
            "(use --supersede %s to correct it)" % (run, store, run)
        )
    started = args.started_at or now()
    try:
        moment(started)  # refuse a timestamp the parser cannot read back
    except ValueError as error:
        raise HarnessError("--started-at is not ISO 8601: %s" % error) from error

    scope = summary["scope"]
    record = {
        "schema_version": SCHEMA_VERSION,
        "run": run,
        "started_at": started,
        "recorded_at": now(),
        "base": args.base,
        "commit": commit,
        "binary_sha256": digest,
        "game_exe_blake3": args.game_exe_blake3,
        "console": args.console,
        "resolution": args.resolution,
        "rt": args.rt,
        "fg": args.fg,
        "upscaler": args.upscaler,
        "scale": args.scale,
        "cap": args.cap,
        "basis": summary["basis"],
        "frame_line_mean_seconds": scope["frame_line_mean_seconds"],
        "samples": scope["samples"],
        "sample_seconds": scope["sample_seconds"],
        "sample_ms": summary["sample_ms"],
        "sample_fps": summary["sample_fps"],
        "samples_over_ms": {
            "threshold_ms": summary["samples_over_ms"]["threshold_ms"],
            "count": summary["samples_over_ms"]["count"],
            "fraction": summary["samples_over_ms"]["fraction"],
            "longest_ms": summary["samples_over_ms"]["longest_ms"],
        },
        "intervals": scope["intervals"],
        "interval_seconds": scope["interval_seconds"],
        "interval_ms": summary["interval_ms"],
        "intervals_over_ms": summary["intervals_over_ms"],
        "frame_ms": summary["frame_ms"],
        "frames_counted": summary["frames_counted"],
        "worst_frame_ms": summary["worst_frame_ms"],
        "intervals_with_frame_over_ms": summary["intervals_with_frame_over_ms"],
        "span_seconds": scope["span_seconds"],
        "elapsed_seconds": scope["elapsed_seconds"],
        "first_interval_seconds": scope["first_interval_seconds"],
        "gap_seconds": scope["gap_seconds"],
        "first_timestamp": summary["first_timestamp"],
        "last_timestamp": summary["last_timestamp"],
        "gate": scope["gate"],
        "verdict": args.verdict,
        "evidence": args.evidence,
        "invalidations": (
            list(DEFAULT_INVALIDATIONS) + list(args.invalidate or ())
        ),
        "source": {
            "path": _relative_source_path(summary["source"]["path"]),
            "sha256": summary["source"]["sha256"],
            "min_draws": scope["min_draws"],
            "slow_ms": scope["slow_ms"],
        },
    }
    unexpected = set(record) - set(RECORD_KEYS)
    if unexpected:  # a schema change must be deliberate, not a typo
        raise HarnessError(
            "record has keys outside the schema: %s" % ", ".join(sorted(unexpected))
        )
    line = json.dumps(record, ensure_ascii=False)
    parent = os.path.dirname(os.path.abspath(store))
    try:
        os.makedirs(parent, exist_ok=True)
    except OSError as error:
        raise HarnessError("cannot make %s: %s" % (parent, error)) from error
    if position is None:
        append_store(store, line)
        print("recorded %s to %s" % (run, store))
    else:
        lines[position] = line
        write_store(store, lines)
        print("superseded %s in %s" % (run, store))
    return record


def conditions_text(args) -> str:
    digest = binary_digest(args.binary, args.binary_sha256)
    commit = check_commit(args.commit)
    check_blake3(args.game_exe_blake3)
    if args.frame_line_mean_seconds <= 0:
        raise HarnessError(
            "--frame-line-mean-seconds must be positive: it is what one printed "
            "line covers, and a line covers at least some time")
    started = args.started_at or now()
    try:
        moment(started)
    except ValueError as error:
        raise HarnessError("--started-at is not ISO 8601: %s" % error) from error
    mean_seconds = args.frame_line_mean_seconds
    gates = list(default_gates(mean_seconds)) + list(args.gate or ())
    invalidations = list(DEFAULT_INVALIDATIONS) + list(args.invalidate or ())
    environment = []
    for assignment in args.set or ():
        if "=" not in assignment or not assignment.split("=", 1)[0]:
            raise HarnessError("--set expects KEY=VALUE, got %r" % assignment)
        environment.append(assignment)

    lines = [
        "# Run %s — conditions" % args.run,
        "",
        "Written by `scripts/larp_run.py conditions` at %s." % now(),
        "",
        "## Candidate",
        "",
        "- Run name: `%s`" % args.run,
        "- Base: %s" % args.base,
        "- Code commit: `%s`" % commit,
        "- Binary: %s" % (args.binary or "given by its SHA-256"),
        "- Binary SHA-256: `%s`" % digest,
        "- Started at: %s" % started,
        "",
        "## Environment",
        "",
        "- Host: %s" % (args.host or platform.platform()),
        "- Kernel: %s" % (args.kernel or platform.release()),
        "- GPU: %s" % (args.gpu or "not recorded — pass --gpu"),
        "- Driver: %s" % (args.driver or "not recorded — pass --driver"),
        "- Proton/Wine: %s" % (args.proton or "not recorded — pass --proton"),
        "- Layer: larp (the Xbox → D3D12 compatibility layer)",
        "",
        "## Configuration",
        "",
        "- Console: %s" % args.console,
        "- Resolution: %s" % args.resolution,
        "- Ray tracing: %s" % args.rt,
        "- Frame generation: %s (generator: %s)" % (args.fg, args.generator),
        "- Upscaler / scale: %s / %s" % (args.upscaler, args.scale),
        "- Frame cap: %d" % args.cap,
        "- Overlay: %s" % args.overlay,
        "- Preload threads: %d" % args.preload,
    ]
    if environment:
        lines.append("- Environment for this run:")
        lines.extend("  - `%s`" % item for item in environment)
    else:
        lines.append("- Environment for this run: nothing outside the settings above.")
    if args.notes:
        lines.append("- Notes: %s" % args.notes)
    lines += [
        "",
        "## Game data identity",
        "",
        "- Title executable: %s" % (args.game_exe or "not named here"),
        "- Title executable BLAKE3: %s"
        % (args.game_exe_blake3 or "not supplied"),
        "- Game data is the player's own copy; nothing from it is in the repository.",
        "",
        "## Measurement",
        "",
        "- Sample: one printed frame line, %s; the layer counts a second at a "
        "time and prints every ~5 s (host.rs, the frame-rate meter: the "
        "per-second bucket and the ~5 s print; line numbers move between "
        "bases)." % sample_words(mean_seconds),
        "- The population is stated, not inferred: parse this run's log with "
        "`--frame-line-mean-seconds %g`, and the record carries the number."
        % mean_seconds,
        "- Interval: the ~5 s between prints. The companion `times between "
        "presents over N frames` line covers it and carries the frame count "
        "and the longest single frame.",
        "- In-world: `draws/frame` greater than the draw cutoff (default 100).",
        "",
        "## Acceptance gates",
        "",
    ]
    lines.extend("- %s" % gate for gate in gates)
    lines += ["", "## Stop rule", "", args.stop_rule or DEFAULT_STOP_RULE, ""]
    lines += ["## Invalidation", ""]
    lines.extend("- %s" % item for item in invalidations)
    lines.append("")
    return "\n".join(lines)


def add_conditions_arguments(parser, binary_required: bool, out: bool = False):
    group = parser.add_mutually_exclusive_group(required=binary_required)
    group.add_argument("--binary", metavar="PATH",
                       help="layer binary; its sha256 is the recorded identity")
    group.add_argument("--binary-sha256", metavar="HEX",
                       help="the binary's sha256, when the file is not here")
    parser.add_argument("--run", required=True, help="run name, unique in the store")
    parser.add_argument("--base", required=True, help="base, e.g. 'larp v1.1.8'")
    parser.add_argument("--commit", required=True,
                        help="full 40-character code commit the run used")
    parser.add_argument("--console", default="series-x")
    parser.add_argument("--resolution", default="3840x2160")
    parser.add_argument("--rt", default="auto")
    parser.add_argument("--fg", default="off")
    parser.add_argument("--upscaler", default="off")
    parser.add_argument("--scale", default="quality")
    parser.add_argument("--generator", default="fsr")
    parser.add_argument("--cap", type=int, default=60)
    parser.add_argument("--overlay", default="0")
    parser.add_argument("--preload", type=int, default=8)
    parser.add_argument("--game-exe", metavar="PATH",
                        help="title executable the run used")
    parser.add_argument("--game-exe-blake3", metavar="HEX",
                        help="the title executable's BLAKE3, as measured elsewhere; "
                             "required by `record`")
    parser.add_argument("--started-at", metavar="ISO8601",
                        help="run start; defaults to now")
    parser.add_argument("--invalidate", action="append", metavar="TEXT",
                        help="extra invalidation, added to the defaults; repeatable")
    if out:
        parser.add_argument("--out", required=True, metavar="FILE",
                            help="conditions markdown to write")
    else:
        parser.add_argument("--verdict", required=True,
                            help="valid-world-run, rejected-crash, menu-only, ...")
        parser.add_argument("--evidence", required=True, metavar="PATH",
                            help="log or journal the record is evidence for")
        parser.add_argument("--store", metavar="PATH",
                            help="JSONL store (default: %s)" % default_store())
        parser.add_argument("--supersede", metavar="RUN",
                            help="replace this run's existing record in place")


def add_conditions_only_arguments(parser):
    parser.add_argument("--frame-line-mean-seconds", type=float,
                        default=DEFAULT_FRAME_LINE_MEAN_SECONDS, metavar="SECONDS",
                        help="what one printed frame line will cover for a run "
                             "briefed by this file: 1 for v1.1.8 (default), 5 "
                             "for a larpcity 3990964 tip build; `record` takes "
                             "it from the summary instead")
    parser.add_argument("--host", help="host description; defaults to this machine")
    parser.add_argument("--kernel", help="kernel; defaults to this machine's")
    parser.add_argument("--gpu")
    parser.add_argument("--driver")
    parser.add_argument("--proton")
    parser.add_argument("--notes")
    parser.add_argument("--set", action="append", metavar="KEY=VALUE",
                        help="environment variable set for the run; repeatable")
    parser.add_argument("--gate", action="append", metavar="TEXT",
                        help="extra acceptance gate, added to the defaults; "
                             "repeatable")
    parser.add_argument("--stop-rule", metavar="TEXT")


def build_parser():
    parser = argparse.ArgumentParser(
        prog="larp_run.py",
        description="The larp run harness: parse the printed sample and its "
                    "interval, record a run, write its conditions.",
    )
    subs = parser.add_subparsers(dest="command", required=True)

    parse = subs.add_parser(
        "parse", help="summarise a larp play.log on stdout as JSON")
    parse.add_argument("log")
    parse.add_argument("--min-draws", type=int, default=DEFAULT_MIN_DRAWS,
                       help="in-world is draws/frame > N (default 100)")
    parse.add_argument("--slow-ms", type=float, default=DEFAULT_SLOW_MS,
                       help="a sample or interval mean is slow above this "
                            "(default 60)")
    parse.add_argument("--min-samples", type=int, default=DEFAULT_MIN_SAMPLES,
                       help="the comparison gate the summary reports "
                            "(default 32)")
    parse.add_argument("--frame-line-mean-seconds", type=float,
                       default=DEFAULT_FRAME_LINE_MEAN_SECONDS, metavar="SECONDS",
                       help="what one printed frame line covers: 1 for a "
                            "v1.1.8 log (default), 5 for a larpcity 3990964 "
                            "tip log, whose line is every second since the "
                            "last print")

    record = subs.add_parser(
        "record", help="append one run record to the tracker's JSONL store")
    record.add_argument("summary")
    add_conditions_arguments(record, binary_required=True)

    conditions = subs.add_parser(
        "conditions", help="write a run's conditions file")
    add_conditions_arguments(conditions, binary_required=True, out=True)
    add_conditions_only_arguments(conditions)
    return parser


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "parse":
            summary = parse_log(args.log, args.min_draws, args.slow_ms,
                                args.min_samples,
                                args.frame_line_mean_seconds)
            print(json.dumps(summary, indent=2, ensure_ascii=False))
        elif args.command == "record":
            record_command(args)
        else:
            text = conditions_text(args)
            parent = os.path.dirname(os.path.abspath(args.out))
            try:
                os.makedirs(parent, exist_ok=True)
                with open(args.out, "w", encoding="utf-8") as handle:
                    handle.write(text)
            except OSError as error:
                raise HarnessError(
                    "cannot write %s: %s" % (args.out, error)) from error
            print("wrote %s" % args.out)
    except HarnessError as error:
        print("larp_run: %s" % error, file=sys.stderr)
        return error.exit_code
    return 0


if __name__ == "__main__":
    sys.exit(main())
