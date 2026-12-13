#!/usr/bin/env python3
"""Tests for scripts/larp_mem_sample.py — the 1 Hz memory-pressure sampler.

Run from the repository root:

    python3 scripts/tests/test_larp_mem_sample.py

The fixtures are synthetic: every number is invented in the *shape* the kernel
prints (`/proc/<pid>/status`, `/proc/<pid>/stat`, `/proc/vmstat`,
`/proc/pressure/memory`, `/proc/diskstats`, `/proc/swaps`), and no value is
copied from a live process or a run. Nothing outside a temporary directory is
written and no process is started, signalled or attached to.

Three kinds of test, and the reason each kind exists:

- **the parsers**, because a stop's verdict is read off four numbers and a
  parser that is quietly wrong (a kB not converted, `majflt` read from
  `minflt`'s position, `sda` matching `sda1`) produces a plausible answer that
  is not the measurement. The `/proc/<pid>/stat` case is deliberate: field 2 is
  the command name in parentheses and Wine's threads have spaces and
  parentheses in theirs;
- **the row's shape**, because a CSV whose columns move between rows is not
  evidence. Every row must have exactly the header's keys, in the header's
  order, with empty for "not read" and never a zero standing in for it;
- **the capture**, on a throw-away procfs tree and a fake clock: the header is
  written before anything is sampled (so the file exists at launch), a target
  that appears after the sampler started is the one attached to (an older
  process of the same name is the previous run's — the mistake that voided the
  2026-12-11 attempt), a target that exits stops the capture with the rows it
  had, and a stall of the box is left in `elapsed_sec` as a gap rather than
  papered over with a burst of catch-up rows.
"""

import csv
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import larp_mem_sample as sampler  # noqa: E402

STATUS = (
    "Name:\tlarp.exe\n"
    "State:\tS (sleeping)\n"
    "VmPeak:\t  122095964 kB\n"
    "VmSize:\t  121657372 kB\n"
    "VmHWM:\t    3895252 kB\n"
    "VmRSS:\t    3304260 kB\n"
    "RssAnon:\t   3159668 kB\n"
    "RssFile:\t     65380 kB\n"
    "RssShmem:\t     79212 kB\n"
    "Threads:\t131\n"
    "VmSwap:\t    5551296 kB\n"
)

#: Field 2 holds parentheses in Wine's thread names, which is the case a
#: split-on-space parser gets wrong: `minflt` would be read from `state`.
#: Fields 3..14 are state, ppid, pgrp, session, tty, tpgid, flags, minflt,
#: cminflt, majflt, cmajflt, utime.
STAT = ("2180609 (larp.exe (x64)) S 1 2180609 2180609 0 -1 4194560 "
        "90657334 0 4403381 0 3022444 209562 0 0 20 0 131 0 98412345 "
        "121657372 803600 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 0 17 "
        "0 0 0 3022444 0 0")


def stat_text(minflt=90657334, majflt=4403381, threads=131):
    """A stat line with the two counters a test moves, and the rest fixed."""
    return ("2180609 (larp.exe (x64)) S 1 2180609 2180609 0 -1 4194560 "
            f"{minflt} 0 {majflt} 0 3022444 209562 0 0 20 0 {threads} 0 "
            "98412345 121657372 803600 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0")

MEMINFO = (
    "MemTotal:       32777704 kB\n"
    "MemFree:         1048576 kB\n"
    "MemAvailable:   21174984 kB\n"
    "CommitLimit:    52448484 kB\n"
    "Committed_AS:   48212740 kB\n"
    "SwapTotal:      36059632 kB\n"
    "SwapFree:       22105556 kB\n"
)

VMSTAT = (
    "pgpgin 123\n"
    "pswpin 15771398\n"
    "pswpout 57306532\n"
    "pgmajfault 90316042\n"
    "pgscan_kswapd 984635324\n"
    "pgscan_direct 567778808\n"
    "pgsteal_kswapd 822641374\n"
    "pgsteal_direct 408509039\n"
    "oom_kill 3\n"
)

PRESSURE = (
    "some avg10=0.25 avg60=0.09 avg300=0.54 total=1315768196\n"
    "full avg10=0.25 avg60=0.09 avg300=0.48 total=1225858848\n"
)

DISKSTATS = (
    "   8       0 sda 9328979 255771 1195068930 12557260 140354 138646 "
    "515670608 25497666 0 5750538 38159824 0 0 0 0 4581 104898\n"
    "   8       1 sda1 9328900 255000 1195000000 12557000 140000 138000 "
    "515600000 25490000 0 5750000 38150000 0 0 0 0 4581 104898\n"
    "   8      48 sdd 60686293 6088600 5203010034 35940411 84779322 16839655 "
    "4484716982 46150877 0 26998756 83858685 0 0 0 0 781093 1767396\n"
    "   8      51 sdd3 60686200 6088000 5203000000 35940000 84779000 16839000 "
    "4484700000 46150000 0 26998000 83858000 0 0 0 0 781093 1767396\n"
)

SWAPS = (
    "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n"
    "/dev/sdd3                               partition\t36059628\t13946036\t-1\n"
)

#: `/proc/<pid>/cgroup` on a hybrid host: one v1 line per controller, then the
#: unified one. Only the last is where `memory.max` lives.
CGROUP = (
    "1:net_cls:/\n"
    "0::/user.slice/user-1000.slice/user@1000.service/app.slice/"
    "hermes-worker-proc_98a3648f.scope\n"
)

#: The cap the 2026-12-13 runs were launched under, and the state it left them
#: in: memory.current at the cap, 5.7 GB of the process's own pages in swap.
MEMORY_MAX = "4294967296\n"
MEMORY_CURRENT = "4294766592\n"
MEMORY_SWAP_CURRENT = "5733380096\n"
MEMORY_EVENTS = (
    "low 0\n"
    "high 0\n"
    "max 773239\n"
    "oom 0\n"
    "oom_kill 0\n"
    "oom_group_kill 0\n"
)

SMAPS = (
    "555dc65dc000-555dc6600000 rw-p 00000000 00:00 0                          [anon:title heap]\n"
    "Size:              16384 kB\n"
    "Rss:                8192 kB\n"
    "Pss:                8192 kB\n"
    "\n"
    "7f0000000000-7f0000400000 r--s 00000000 08:11 42                        /run/media/x/game/data.000\n"
    "Size:            4194304 kB\n"
    "Rss:              262144 kB\n"
    "Pss:              131072 kB\n"
    "\n"
    "7f8000000000-7f8000100000 rw-s 00000000 00:01 7                          [anon:card memory]\n"
    "Size:              1024 kB\n"
    "Rss:                512 kB\n"
    "Pss:                512 kB\n"
    "\n"
    "7ffd00000000-7ffd00010000 rw-p 00000000 00:00 0                          [stack]\n"
    "Size:                64 kB\n"
    "Rss:                  0 kB\n"
    "Pss:                  0 kB\n"
)


class Clock:
    """A monotonic clock that only `sleep` moves, and `jump` for a stall."""

    def __init__(self, now=1000.0):
        self.now = now

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds

    def jump(self, seconds):
        self.now += seconds


def write_procfs(root, pid=2180609, old_pid=None, cgroup=None):
    """A throw-away procfs tree in the shape the sampler reads.

    `cgroup` is the `/proc/<pid>/cgroup` text to give the target; `None` (the
    default) leaves the file out, so a test that is not about the cap never
    touches the host's real cgroup tree.
    """
    root = Path(root)
    (root / "pressure").mkdir(parents=True, exist_ok=True)
    (root / "meminfo").write_text(MEMINFO, encoding="ascii")
    (root / "vmstat").write_text(VMSTAT, encoding="ascii")
    (root / "pressure" / "memory").write_text(PRESSURE, encoding="ascii")
    (root / "diskstats").write_text(DISKSTATS, encoding="ascii")
    (root / "swaps").write_text(SWAPS, encoding="ascii")
    process = root / str(pid)
    process.mkdir(exist_ok=True)
    (process / "status").write_text(STATUS, encoding="ascii")
    (process / "stat").write_text(STAT, encoding="ascii")
    (process / "smaps").write_text(SMAPS, encoding="ascii")
    if cgroup is not None:
        (process / "cgroup").write_text(cgroup, encoding="ascii")
    (process / "smaps_rollup").write_text(
        "Rss: 3226 kB\nPss: 2048 kB\nPss_Anon: 1500 kB\nPss_File: 500 kB\n"
        "Pss_Shmem: 48 kB\nAnonHugePages: 1024 kB\nSwap: 5421 kB\nLocked: 4 kB\n",
        encoding="ascii")
    if old_pid is not None:
        old = root / str(old_pid)
        old.mkdir(exist_ok=True)
        (old / "cmdline").write_text("larp.exe", encoding="ascii")
    return process


def write_cgroup(root, path, maximum=MEMORY_MAX, current=MEMORY_CURRENT,
                 swap_current=MEMORY_SWAP_CURRENT, events=MEMORY_EVENTS):
    """A throw-away cgroup v2 tree: the four files the sampler reads, at
    `root/path`. `maximum` `None` writes the kernel's literal `max`."""
    base = Path(root) / path.lstrip("/")
    base.mkdir(parents=True, exist_ok=True)
    (base / "memory.max").write_text("max\n" if maximum is None else maximum,
                                     encoding="ascii")
    (base / "memory.current").write_text(current, encoding="ascii")
    (base / "memory.swap.current").write_text(swap_current, encoding="ascii")
    (base / "memory.events").write_text(events, encoding="ascii")
    return base


def sys_block(root, devices):
    """A throw-away /sys/class/block, `<name>/dev` holding `major:minor`."""
    root = Path(root)
    for name, pair in devices.items():
        (root / name).mkdir(parents=True, exist_ok=True)
        (root / name / "dev").write_text(pair + "\n", encoding="ascii")
    return root


class CgroupTests(unittest.TestCase):
    """The cap, which no other column can see (2026-12-13).

    Three runs were read as the layer's memory cost because nothing in their
    artefacts said the process was inside a 4 GiB `memory.max`. These pin what
    the sampler now says instead: the cap, the level against it, the swap the
    cap forced, and the count of times a charge was throttled at it.
    """

    def test_the_unified_line_is_the_path_and_v1_lines_are_not(self):
        self.assertEqual(
            sampler.parse_cgroup_path(CGROUP),
            "/user.slice/user-1000.slice/user@1000.service/app.slice/"
            "hermes-worker-proc_98a3648f.scope")
        # A host with no unified hierarchy has no cgroup v2 path at all, and
        # that is `None`, not the root: the root's `memory.max` would be the
        # wrong answer to "was this process capped?".
        self.assertIsNone(sampler.parse_cgroup_path("1:net_cls:/\n"))

    def test_max_is_no_cap_and_zero_is_a_cap(self):
        self.assertEqual(sampler.parse_memory_max(MEMORY_MAX), 4294967296)
        self.assertIsNone(sampler.parse_memory_max("max\n"))
        self.assertEqual(sampler.parse_memory_max("0\n"), 0)
        self.assertIsNone(sampler.parse_memory_max(""))

    def test_the_four_figures_come_from_the_scope_the_process_is_in(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg-") as temp:
            path = sampler.parse_cgroup_path(CGROUP)
            write_cgroup(Path(temp) / "cgroup", path)
            figures = sampler.cgroup_sample(path, Path(temp) / "cgroup")
        self.assertEqual(figures["cgroup_memory_max_bytes"], 4294967296)
        self.assertEqual(figures["cgroup_memory_current_bytes"], 4294766592)
        self.assertEqual(figures["cgroup_memory_swap_current_bytes"], 5733380096)
        self.assertEqual(figures["cgroup_memory_events_max"], 773239)

    def test_an_unlimited_scope_says_so_without_a_zero(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg2-") as temp:
            write_cgroup(Path(temp) / "cgroup", "/s.scope", maximum=None,
                         swap_current="0\n",
                         events="max 0\n")
            figures = sampler.cgroup_sample("/s.scope", Path(temp) / "cgroup")
        # Empty is "no cap"; a zero would be a cap of nothing. The level
        # beside it is what tells unlimited from unread.
        self.assertIsNone(figures["cgroup_memory_max_bytes"])
        self.assertEqual(figures["cgroup_memory_current_bytes"], 4294766592)

    def test_a_path_that_is_not_there_is_empty_and_not_an_exception(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg3-") as temp:
            figures = sampler.cgroup_sample("/gone.scope", Path(temp))
            self.assertTrue(all(value is None for value in figures.values()))
        self.assertTrue(all(value is None
                            for value in sampler.cgroup_sample(None).values()))

    def test_the_cap_is_in_the_summary_and_in_every_row(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg4-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root, cgroup=CGROUP)
            path = sampler.parse_cgroup_path(CGROUP)
            write_cgroup(Path(temp) / "cgroup", path)
            clock = Clock()
            output = Path(temp) / "capped.memory.csv"
            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=2.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, cgroup_root=Path(temp) / "cgroup",
                clock=clock.monotonic, sleep=clock.sleep)
            with output.open(encoding="utf-8", newline="") as stream:
                rows = list(csv.DictReader(stream))
        self.assertIn("cgroup_memory_max_bytes", rows[0])
        self.assertEqual([row["cgroup_memory_max_bytes"] for row in rows],
                         ["4294967296"] * 2)
        self.assertEqual(rows[0]["cgroup_memory_swap_current_bytes"], "5733380096")
        self.assertEqual(rows[0]["cgroup_memory_events_max"], "773239")
        self.assertEqual(summary["cgroup_memory_max_bytes"], 4294967296)
        self.assertTrue(summary["cgroup_limited"])
        self.assertEqual(summary["cgroup_path"], path)
        self.assertFalse(summary["cgroup_memory_events_max_climbed"])
        self.assertEqual(summary["peak_cgroup_memory_current_mib"],
                         round(4294766592 / 2**20, 1))

    def test_an_uncapped_run_says_so(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg5-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root, cgroup="0::/leotux-ninelanes-2.scope\n")
            write_cgroup(Path(temp) / "cgroup", "/leotux-ninelanes-2.scope",
                         maximum=None, current="9283477504\n",
                         swap_current="0\n", events="max 0\n")
            clock = Clock()
            output = Path(temp) / "free.memory.csv"
            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=1.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, cgroup_root=Path(temp) / "cgroup",
                clock=clock.monotonic, sleep=clock.sleep)
        self.assertIsNone(summary["cgroup_memory_max_bytes"])
        self.assertFalse(summary["cgroup_limited"])
        self.assertEqual(summary["cgroup_path"], "/leotux-ninelanes-2.scope")

    def test_a_charge_throttled_at_the_cap_is_visible_as_it_climbs(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg6-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root, cgroup=CGROUP)
            path = sampler.parse_cgroup_path(CGROUP)
            base = write_cgroup(Path(temp) / "cgroup", path, events="max 773239\n")
            clock = Clock()
            output = Path(temp) / "climb.memory.csv"

            def sleep(seconds):
                clock.sleep(seconds)
                (base / "memory.events").write_text("max 773260\n",
                                                    encoding="ascii")

            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=3.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, cgroup_root=Path(temp) / "cgroup",
                clock=clock.monotonic, sleep=sleep)
        self.assertTrue(summary["cgroup_memory_events_max_climbed"])
        self.assertEqual(summary["cgroup_memory_events_max"], 773260)

    def test_the_cap_stands_after_its_scope_stops_answering(self):
        """A scope that goes away when the process does must not erase the cap.

        The summary is written after the last row, and a run's cgroup is
        removed with it; reading "no cap" off the summary of a run that spent
        two hours pinned would be the same mistake in the other direction.
        """
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg7-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root, cgroup=CGROUP)
            path = sampler.parse_cgroup_path(CGROUP)
            base = write_cgroup(Path(temp) / "cgroup", path)
            clock = Clock()
            output = Path(temp) / "gone.memory.csv"

            def sleep(seconds):
                clock.sleep(seconds)
                for name in ("memory.max", "memory.current",
                             "memory.swap.current", "memory.events"):
                    (base / name).unlink(missing_ok=True)

            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=3.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, cgroup_root=Path(temp) / "cgroup",
                clock=clock.monotonic, sleep=sleep)
        self.assertEqual(summary["cgroup_memory_max_bytes"], 4294967296)
        self.assertTrue(summary["cgroup_limited"])
        self.assertTrue(summary["cgroup_read"])

    def test_a_scope_that_was_never_read_is_not_an_unlimited_one(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cg8-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root)          # no /proc/<pid>/cgroup at all
            clock = Clock()
            output = Path(temp) / "none.memory.csv"
            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=1.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, clock=clock.monotonic,
                sleep=clock.sleep)
        self.assertIsNone(summary["cgroup_path"])
        self.assertFalse(summary["cgroup_read"])
        self.assertFalse(summary["cgroup_limited"])


class MappingsTests(unittest.TestCase):
    def test_each_mapping_is_read_with_its_resident_bytes(self):
        parsed = sampler.parse_smaps_mappings(SMAPS)
        self.assertEqual([one[3] for one in parsed],
                         ["[anon:title heap]", "/run/media/x/game/data.000",
                          "[anon:card memory]", "[stack]"])
        self.assertEqual(parsed[0][2], 8192 * 1024)
        self.assertEqual(parsed[1][0], int("7f0000000000", 16))
        self.assertEqual(parsed[2][1] - parsed[2][0], 1024 * 1024)

    def test_the_largest_by_rss_are_named_largest_first(self):
        named = sampler.top_mappings(sampler.parse_smaps_mappings(SMAPS), 2)
        self.assertEqual([one["name"] for one in named],
                         ["/run/media/x/game/data.000", "[anon:title heap]"])
        self.assertEqual(named[0]["rss_bytes"], 262144 * 1024)
        self.assertEqual(named[0]["size_bytes"], 4 * 1024 * 1024)
        self.assertEqual(sampler.top_mappings(sampler.parse_smaps_mappings(SMAPS), 0),
                         [])

    def test_a_mapping_with_no_rss_keeps_its_place_and_sorts_last(self):
        parsed = sampler.parse_smaps_mappings(
            "1000-2000 rw-p 0 00:00 0\nSize: 4 kB\n")
        self.assertEqual(parsed, [(4096, 8192, None, "")])
        named = sampler.top_mappings(sampler.parse_smaps_mappings(SMAPS) + parsed, 1)
        self.assertEqual(named[0]["name"], "/run/media/x/game/data.000")

    def test_top_mappings_is_off_unless_asked_for_and_writes_beside_the_csv(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-top-") as temp:
            root = Path(temp) / "proc"
            root.mkdir()
            write_procfs(root)
            clock = Clock()
            plain = Path(temp) / "plain.memory.csv"
            sampler.run_capture(plain, pid=2180609, duration_sec=1.0,
                                interval_sec=1.0, disks=["sda"], proc_root=root,
                                cgroup_root=None, clock=clock.monotonic,
                                sleep=clock.sleep)
            self.assertFalse(plain.with_name("plain.memory.mappings.log").exists())

            output = Path(temp) / "named.memory.csv"
            summary = sampler.run_capture(
                output, pid=2180609, duration_sec=2.0, interval_sec=1.0,
                disks=["sda"], proc_root=root, cgroup_root=None,
                top_mappings_count=2, mappings_every_sec=60.0,
                clock=clock.monotonic, sleep=clock.sleep)
            lines = output.with_name("named.memory.mappings.log").read_text(
                encoding="utf-8").splitlines()
            with output.open(encoding="utf-8", newline="") as stream:
                rows = list(csv.DictReader(stream))
        # Once a minute, not once a row: the read walks every page table.
        self.assertEqual(len(lines), 1)
        first = json.loads(lines[0])
        self.assertEqual(len(first["mappings"]), 2)
        self.assertEqual(first["mappings"][0]["rss_bytes"], 262144 * 1024)
        self.assertEqual(summary["top_mappings"], 2)
        self.assertEqual(rows[0]["mappings_age_sec"], "0.0")
        self.assertEqual(rows[1]["mappings_age_sec"], "1.0")


class FlagTests(unittest.TestCase):
    def test_smaps_is_off_by_default_and_ten_seconds_when_asked_for(self):
        parser = sampler.build_parser()
        off = parser.parse_args(["--pid", "1", "--output", "x.csv"])
        self.assertEqual(sampler.smaps_interval(off), 0.0)
        on = parser.parse_args(["--pid", "1", "--output", "x.csv", "--smaps"])
        self.assertEqual(sampler.smaps_interval(on), 10.0)
        every = parser.parse_args(["--pid", "1", "--output", "x.csv",
                                   "--smaps", "--smaps-interval-sec", "2"])
        self.assertEqual(sampler.smaps_interval(every), 2.0)
        # The interval on its own still turns the split on: it is the shape
        # the docs and launchers already have.
        alone = parser.parse_args(["--pid", "1", "--output", "x.csv",
                                   "--smaps-interval-sec", "5"])
        self.assertEqual(sampler.smaps_interval(alone), 5.0)

    def test_the_split_carries_the_three_kinds_and_the_huge_pages(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-split-") as temp:
            write_procfs(temp)
            values = sampler.smaps_sample(2180609, Path(temp), 0.0)
        self.assertEqual(values["smaps_pss_anon_bytes"], 1500 * 1024)
        self.assertEqual(values["smaps_pss_file_bytes"], 500 * 1024)
        self.assertEqual(values["smaps_pss_shmem_bytes"], 48 * 1024)
        self.assertEqual(values["smaps_anon_huge_bytes"], 1024 * 1024)
        self.assertEqual(values["smaps_rss_bytes"], 3226 * 1024)


class ParserTests(unittest.TestCase):
    def test_status_kib_fields_become_bytes_and_missing_stays_empty(self):
        parsed = sampler.parse_kb_fields(STATUS, set(sampler.STATUS_FIELDS))
        self.assertEqual(parsed["VmRSS"], 3304260 * 1024)
        self.assertEqual(parsed["VmSwap"], 5551296 * 1024)
        self.assertEqual(parsed["RssAnon"], 3159668 * 1024)
        self.assertIsNone(sampler.parse_kb_fields(STATUS, {"VmPin"})["VmPin"])

    def test_status_value_without_kb_is_not_a_byte_count(self):
        parsed = sampler.parse_kb_fields("VmRSS:\t1234 pages\n", {"VmRSS"})
        self.assertIsNone(parsed["VmRSS"])

    def test_stat_reads_faults_past_a_parenthesised_command_name(self):
        parsed = sampler.parse_stat(STAT)
        self.assertEqual(parsed["minflt"], 90657334)
        self.assertEqual(parsed["majflt"], 4403381)
        self.assertEqual(parsed["utime"], 3022444)
        self.assertEqual(parsed["stime"], 209562)
        self.assertEqual(parsed["num_threads"], 131)
        self.assertEqual(parsed["starttime"], 98412345)
        self.assertEqual(parsed["rss_pages"], 803600)

    def test_stat_faults_are_the_fields_the_kernel_prints(self):
        # After the `)` the fields run 3, 4, 5 … so field 10 is `parts[7]`.
        line = "1 (x) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22"
        parsed = sampler.parse_stat(line)
        self.assertEqual(parsed["minflt"], 7)        # field 10
        self.assertEqual(parsed["majflt"], 9)        # field 12
        self.assertEqual(parsed["num_threads"], 17)  # field 20
        self.assertEqual(parsed["rss_pages"], 21)    # field 24

    def test_short_or_absent_stat_is_all_empty_not_an_exception(self):
        self.assertEqual(set(sampler.parse_stat("")),
                         set(sampler.STAT_FIELDS))
        self.assertIsNone(sampler.parse_stat("1 (x) S 1")["majflt"])

    def test_vmstat_counters_parse_and_missing_stays_empty(self):
        parsed = sampler.parse_counter_fields(VMSTAT, set(sampler.VMSTAT_FIELDS))
        self.assertEqual(parsed["pswpin"], 15771398)
        self.assertEqual(parsed["pgmajfault"], 90316042)
        self.assertEqual(parsed["oom_kill"], 3)
        self.assertEqual(parsed["pgsteal_direct"], 408509039)

    def test_pressure_keeps_percent_and_microseconds_apart(self):
        parsed = sampler.parse_pressure(PRESSURE)
        self.assertEqual(parsed["psi_some_avg10"], 0.25)
        self.assertEqual(parsed["psi_full_avg300"], 0.48)
        self.assertEqual(parsed["psi_some_total_us"], 1315768196)
        self.assertEqual(parsed["psi_full_total_us"], 1225858848)

    def test_pressure_non_finite_and_missing_are_empty_not_zero(self):
        parsed = sampler.parse_pressure("some avg10=nan avg60=inf avg300=inf\n")
        self.assertIsNone(parsed["psi_some_avg10"])
        self.assertIsNone(parsed["psi_some_total_us"])
        self.assertIsNone(parsed["psi_full_avg10"])

    def test_diskstats_matches_the_whole_name_and_reads_by_position(self):
        parsed = sampler.parse_diskstats(DISKSTATS, ["sda"])
        self.assertEqual(parsed["sda"]["reads_completed"], 9328979)
        self.assertEqual(parsed["sda"]["sectors_read"], 1195068930)
        self.assertEqual(parsed["sda"]["ms_reading"], 12557260)
        self.assertEqual(parsed["sda"]["ios_in_progress"], 0)
        self.assertEqual(parsed["sda"]["ms_doing_io"], 5750538)
        # `sda1` is a different device, and asking for it must not answer
        # with `sda`'s numbers.
        self.assertEqual(
            sampler.parse_diskstats(DISKSTATS, ["sda1"])["sda1"]["reads_completed"],
            9328900)
        self.assertIsNone(
            sampler.parse_diskstats(DISKSTATS, ["nvme0n1"])["nvme0n1"]["ms_reading"])

    def test_swaps_skips_the_header_and_keeps_the_device_paths(self):
        self.assertEqual(sampler.parse_swaps(SWAPS), ["/dev/sdd3"])
        self.assertEqual(sampler.block_name("/dev/sdd3"), "sdd3")

    def test_a_st_dev_is_looked_up_among_the_diskstats_names(self):
        identities = sampler.disk_identities(DISKSTATS)
        self.assertEqual(identities["sdd3"], (8, 51))
        st_dev = os.makedev(8, 51)
        self.assertEqual(sampler.device_for(st_dev, identities), "sdd3")
        self.assertIsNone(sampler.device_for(os.makedev(259, 0), identities))


class RateTests(unittest.TestCase):
    def test_a_counter_that_resets_gives_no_rate_rather_than_a_negative_one(self):
        self.assertIsNone(sampler.delta_rate(100, 4, 1.0))
        self.assertIsNone(sampler.delta_rate(None, 4, 1.0))
        self.assertIsNone(sampler.delta_rate(1, 4, 0.0))
        self.assertEqual(sampler.delta_rate(100, 104, 2.0), 2.0)

    def test_vmstat_rates_are_per_second_and_swap_pages_are_bytes(self):
        before = {"pswpin": 100, "pswpout": 200, "pgmajfault": 30, "oom_kill": 0}
        after = {"pswpin": 104, "pswpout": 206, "pgmajfault": 36, "oom_kill": 0}
        rates = sampler.vmstat_rates(before, after, 2.0, 4096)
        self.assertEqual(rates["pswpin_bytes_per_sec"], 4 * 4096 / 2.0)
        self.assertEqual(rates["pswpout_bytes_per_sec"], 6 * 4096 / 2.0)
        self.assertEqual(rates["pgmajfault_per_sec"], 3.0)
        self.assertEqual(rates["oom_kill_per_sec"], 0.0)
        self.assertIsNone(rates["pgscan_direct_per_sec"])

    def test_vmstat_rates_on_the_first_row_are_all_empty(self):
        rates = sampler.vmstat_rates(None, {"pswpin": 1}, 1.0, 4096)
        self.assertTrue(all(value is None for value in rates.values()))

    def test_the_process_fault_rates_are_the_pair_a_stop_must_fit_into(self):
        before = {"minflt": 1000, "majflt": 10, "utime": 100, "stime": 100}
        after = {"minflt": 6000, "majflt": 3010, "utime": 130, "stime": 110}
        rates = sampler.process_rates(before, after, 1.0, 100)
        self.assertEqual(rates["process_minflt_per_sec"], 5000.0)
        self.assertEqual(rates["process_majflt_per_sec"], 3000.0)
        self.assertEqual(rates["process_cpu_per_sec"], 0.4)  # 40 ticks of 100

    def test_disk_rates_carry_the_queue_depth_and_the_read_share(self):
        before = {"sda": {"sectors_read": 1000, "ms_reading": 500,
                          "ms_doing_io": 800, "ios_in_progress": 0}}
        after = {"sda": {"sectors_read": 3000, "ms_reading": 1500,
                         "ms_doing_io": 1800, "ios_in_progress": 7}}
        rates = sampler.disk_rates(before, after, 1.0)
        self.assertEqual(rates["sda"]["ios_in_progress"], 7)
        self.assertEqual(rates["sda"]["mb_read_per_sec"], 2000 * 512 / 1e6)
        self.assertEqual(rates["sda"]["reading_percent"], 100.0)  # capped
        self.assertEqual(rates["sda"]["io_percent"], 100.0)

    def test_disk_rates_on_the_first_row_still_report_the_instantaneous_queue(self):
        rates = sampler.disk_rates(None, {"sda": {"ios_in_progress": 3,
                                                  "sectors_read": 5}}, 1.0)
        self.assertEqual(rates["sda"]["ios_in_progress"], 3)
        self.assertIsNone(rates["sda"]["mb_read_per_sec"])


class ColumnTests(unittest.TestCase):
    def test_the_header_is_the_same_columns_every_run_and_per_device(self):
        fields = sampler.csv_fields(["sda", "sdd3"])
        for column in ("timestamp_utc", "elapsed_sec", "pid",
                       "process_rss_bytes", "process_swap_bytes",
                       "process_majflt_per_sec", "process_minflt_per_sec",
                       "pswpin_bytes_per_sec", "psi_some_avg10",
                       "psi_full_avg10", "sample_ms"):
            self.assertIn(column, fields)
        self.assertEqual([f for f in fields if f.startswith("disk_sda_")],
                         [f"disk_sda_{field}" for field in sampler.DISK_COLUMNS])
        self.assertEqual(len([f for f in fields if f.startswith("disk_sdd3_")]),
                         len(sampler.DISK_COLUMNS))
        self.assertFalse(any(f.startswith("smaps_") for f in fields))

    def test_smaps_columns_are_absent_unless_the_capture_asks_for_them(self):
        with_smaps = sampler.csv_fields(["sda"], smaps=True)
        self.assertIn("smaps_pss_bytes", with_smaps)
        self.assertIn("smaps_age_sec", with_smaps)

    def test_a_row_has_exactly_the_header_columns(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-row-") as temp:
            write_procfs(temp)
            row, _ = sampler.collect_sample(
                2180609, Path(temp), None, 0.0, 4096, 100, ["sda"])
            self.assertEqual(list(row), list(sampler.csv_fields(["sda"])))
            for value in row.values():
                self.assertTrue(value is None or isinstance(value, (int, float)))


class SampleTests(unittest.TestCase):
    def test_a_row_carries_the_process_system_and_psi_figures(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-sample-") as temp:
            write_procfs(temp)
            row, _ = sampler.collect_sample(
                2180609, Path(temp), None, 0.0, 4096, 100, ["sda", "sdd3"])
        self.assertEqual(row["process_rss_bytes"], 3304260 * 1024)
        self.assertEqual(row["process_swap_bytes"], 5551296 * 1024)
        self.assertEqual(row["process_threads"], 131)
        self.assertEqual(row["process_majflt"], 4403381)
        self.assertEqual(row["system_mem_available_bytes"], 21174984 * 1024)
        self.assertEqual(row["system_swap_used_bytes"],
                         (36059632 - 22105556) * 1024)
        self.assertEqual(row["system_commit_headroom_bytes"],
                         (52448484 - 48212740) * 1024)
        self.assertEqual(row["vmstat_pgmajfault"], 90316042)
        self.assertEqual(row["psi_some_avg10"], 0.25)
        self.assertEqual(row["psi_full_total_us"], 1225858848)
        self.assertEqual(row["disk_sda_ms_reading"], 12557260)
        self.assertEqual(row["disk_sdd3_ios_in_progress"], 0)

    def test_the_second_row_carries_deltas_and_the_first_does_not(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-delta-") as temp:
            write_procfs(temp)
            root = Path(temp)
            first, state = sampler.collect_sample(
                2180609, root, None, 0.0, 4096, 100, ["sda"])
            self.assertIsNone(first["process_majflt_per_sec"])
            self.assertIsNone(first["pswpin_bytes_per_sec"])
            (root / "vmstat").write_text(
                VMSTAT.replace("pgmajfault 90316042", "pgmajfault 90317042")
                      .replace("pswpin 15771398", "pswpin 15771498"),
                encoding="ascii")
            # 13.8 k major faults in one second is the signature a 54 MB burst
            # into swapped pages leaves, and it is the column the stop's
            # verdict is read from.
            (root / "2180609" / "stat").write_text(
                stat_text(minflt=90657334 + 507375, majflt=4403381 + 13800),
                encoding="ascii")
            second, _ = sampler.collect_sample(
                2180609, root, state, 1.0, 4096, 100, ["sda"])
            self.assertEqual(second["process_majflt_per_sec"], 13800.0)
            self.assertEqual(second["process_minflt_per_sec"], 507375.0)
            self.assertEqual(second["pgmajfault_per_sec"], 1000.0)
            self.assertEqual(second["pswpin_bytes_per_sec"], 100 * 4096)

    def test_a_missing_status_is_the_process_being_gone(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-gone-") as temp:
            with self.assertRaises(FileNotFoundError):
                sampler.collect_sample(9999, Path(temp), None, 0.0, 4096, 100, [])

    def test_smaps_values_are_repeated_with_their_age_between_reads(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-smaps-") as temp:
            write_procfs(temp)
            smaps = sampler.smaps_sample(2180609, Path(temp), 0.0)
            smaps["smaps_age_sec"] = 7.5
            row, _ = sampler.collect_sample(
                2180609, Path(temp), None, 0.0, 4096, 100, [], smaps,
                smaps_columns=True)
        self.assertEqual(row["smaps_pss_bytes"], 2048 * 1024)
        self.assertEqual(row["smaps_swap_bytes"], 5421 * 1024)
        self.assertEqual(row["smaps_age_sec"], 7.5)


class TargetTests(unittest.TestCase):
    def test_an_older_process_of_the_same_name_is_not_the_run(self):
        candidates = [(700, "larp.exe"), (900, "Z:\\x\\larp.exe run Z:\\y")]
        # 700 existed before the sampler started: the previous run's.
        self.assertEqual(sampler.choose_target(candidates, {700}, 1, "larp.exe"), 900)

    def test_the_sampler_itself_is_not_the_run(self):
        candidates = [(900, "python3 scripts/larp_mem_sample.py --process larp.exe")]
        self.assertIsNone(sampler.choose_target(candidates, set(), 1, "larp.exe"))
        self.assertIsNone(sampler.choose_target(candidates, set(), 900, "larp.exe"))

    def test_an_exact_name_wins_over_a_command_line_that_merely_mentions_it(self):
        candidates = [(800, "wine Z:\\x\\larp.exe run"),
                      (810, "Z:\\x\\larp.exe")]
        self.assertEqual(sampler.choose_target(candidates, set(), 1, "larp.exe"), 810)
        self.assertEqual(sampler.choose_target([(900, "wine larp.exe")], set(), 1,
                                               "larp.exe"), 900)
        self.assertIsNone(sampler.choose_target([(900, "notepad.exe")], set(), 1,
                                                "larp.exe"))

    def test_the_wait_runs_out_without_a_process(self):
        clock = Clock()
        with tempfile.TemporaryDirectory(prefix="larp-mem-wait-") as temp:
            self.assertIsNone(sampler.wait_for_target(
                "larp.exe", Path(temp), set(), 1.0, clock.monotonic, clock.sleep))

    def test_the_wait_attaches_when_the_process_appears(self):
        clock = Clock()
        with tempfile.TemporaryDirectory(prefix="larp-mem-wait-") as temp:
            root = Path(temp)
            process = root / "4242"
            process.mkdir()

            def sleep(seconds):
                clock.sleep(seconds)
                (process / "cmdline").write_text("Z:\\x\\larp.exe run",
                                                 encoding="ascii")

            self.assertEqual(
                sampler.wait_for_target("larp.exe", root, set(), 5.0,
                                        clock.monotonic, sleep), 4242)


class DeviceTests(unittest.TestCase):
    def test_the_watched_devices_are_the_swap_devices_and_the_paths(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-dev-") as temp:
            proc = Path(temp) / "proc"
            proc.mkdir()
            (proc / "swaps").write_text(SWAPS, encoding="ascii")
            # The test's own filesystem, named by the major/minor this host
            # gives it, so the resolution rule is exercised without assuming
            # which device a temporary directory is on.
            dev = os.stat(temp).st_dev
            (proc / "diskstats").write_text(
                DISKSTATS + f"{os.major(dev):8d}{os.minor(dev):8d} thetest 0 0 0 0 "
                            "0 0 0 0 0 0 0\n", encoding="ascii")
            block = sys_block(Path(temp) / "block", {"sdd3": "8:51"})
            names, notes = sampler.resolve_disks(Path(temp) / "run.memory.csv",
                                                 proc, block)
        self.assertEqual(names, ["sdd3", "thetest"])
        self.assertEqual(notes, [])

    def test_a_path_given_to_the_sampler_is_watched_instead_of_the_outputs_own(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-path-") as temp:
            proc = Path(temp) / "proc"
            proc.mkdir()
            store = Path(temp) / "store"
            store.mkdir()
            (proc / "swaps").write_text(SWAPS, encoding="ascii")
            dev = os.stat(store).st_dev
            (proc / "diskstats").write_text(
                DISKSTATS + f"{os.major(dev):8d}{os.minor(dev):8d} thestore 0 0 0 0 "
                            "0 0 0 0 0 0 0\n", encoding="ascii")
            block = sys_block(Path(temp) / "block", {"sdd3": "8:51"})
            names, notes = sampler.resolve_disks(
                Path(temp) / "run.memory.csv", proc, block, [str(store)])
        self.assertEqual(names, ["sdd3", "thestore"])
        self.assertEqual(notes, [])

    def test_a_swap_device_the_kernel_does_not_list_is_a_note_not_a_failure(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-dev-") as temp:
            proc = Path(temp) / "proc"
            proc.mkdir()
            (proc / "swaps").write_text("/dev/mapper/swap none\n", encoding="ascii")
            (proc / "diskstats").write_text(DISKSTATS, encoding="ascii")
            names, notes = sampler.resolve_disks(Path(temp) / "x.csv", proc,
                                                 Path(temp) / "block")
        self.assertNotIn("swap", names)
        self.assertNotIn("mapper", names)
        self.assertTrue(any("swap" in note for note in notes))

    def test_a_device_the_fixture_does_not_know_becomes_a_zero_filled_denial(self):
        parsed = sampler.parse_diskstats('   7       0 loop0 1 2 3 4 5 6 7 8 9 10 11\n',
                                         ["sda", "loop0"])
        self.assertIsNone(parsed["sda"]["reads_completed"])
        self.assertEqual(parsed["loop0"]["reads_completed"], 1)
        self.assertEqual(parsed["loop0"]["ms_doing_io"], 10)


class CaptureTests(unittest.TestCase):
    def run_on(self, temp, pid=2180609, **kwargs):
        root = Path(temp) / "proc"
        root.mkdir(parents=True, exist_ok=True)
        write_procfs(root)
        clock = Clock()
        output = Path(temp) / "run.memory.csv"
        options = {"duration_sec": 3.0, "interval_sec": 1.0, "disks": ["sda"]}
        options.update(kwargs)
        summary = sampler.run_capture(output, pid=pid, proc_root=root,
                                      clock=clock.monotonic, sleep=clock.sleep,
                                      **options)
        return output, summary, clock

    def test_the_capture_writes_a_header_and_one_row_a_second(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-cap-") as temp:
            output, summary, _ = self.run_on(temp)
            with output.open(encoding="utf-8", newline="") as stream:
                rows = list(csv.DictReader(stream))
                stream.seek(0)
                header = next(csv.reader(stream))
            on_disk = json.loads(output.with_name(
                "run.memory.summary.json").read_text(encoding="utf-8"))
        self.assertEqual(header, list(sampler.csv_fields(["sda"])))
        self.assertEqual(len(rows), 3)
        self.assertEqual(summary["samples"], 3)
        self.assertEqual(summary["stop_reason"], "duration_reached")
        self.assertEqual([row["timestamp_utc"][-1] for row in rows], ["Z"] * 3)
        self.assertEqual([row["pid"] for row in rows], ["2180609"] * 3)
        self.assertEqual([float(row["elapsed_sec"]) for row in rows], [0.0, 1.0, 2.0])
        self.assertEqual(summary["peak_process_swap_mib"], round(5551296 / 1024, 1))
        self.assertEqual(summary["min_system_mem_available_mib"],
                         round(21174984 / 1024, 1))
        self.assertEqual(summary["devices"], ["sda"])
        self.assertIsNotNone(summary["sampler_ms_mean"])
        # The summary on disk is the summary returned, field for field.
        self.assertEqual(on_disk, summary)

    def test_a_target_that_exits_keeps_its_rows_and_says_so(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-exit-") as temp:
            root = Path(temp) / "proc"
            root.mkdir(parents=True)
            process = write_procfs(root)
            clock = Clock()
            output = Path(temp) / "gone.memory.csv"

            def sleep(seconds):
                clock.sleep(seconds)
                (process / "status").unlink(missing_ok=True)

            summary = sampler.run_capture(output, pid=2180609, duration_sec=0.0,
                                          interval_sec=1.0, disks=["sda"],
                                          proc_root=root, clock=clock.monotonic,
                                          sleep=sleep)
            with output.open(encoding="utf-8", newline="") as stream:
                rows = list(csv.DictReader(stream))
        self.assertEqual(len(rows), 1)
        self.assertEqual(summary["samples"], 1)
        self.assertEqual(summary["stop_reason"], "process_exited")
        self.assertTrue(summary["process_exited"])

    def test_no_process_at_all_is_a_named_failure_with_a_header(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-none-") as temp:
            root = Path(temp) / "proc"
            root.mkdir(parents=True)
            write_procfs(root, old_pid=700)
            clock = Clock()
            output = Path(temp) / "none.memory.csv"
            summary = sampler.run_capture(output, name="larp.exe", wait_sec=1.0,
                                          duration_sec=0.0, interval_sec=1.0,
                                          disks=["sda"], proc_root=root,
                                          clock=clock.monotonic, sleep=clock.sleep)
            with output.open(encoding="utf-8", newline="") as stream:
                header = next(csv.reader(stream))
                rows = list(csv.reader(stream))
        self.assertEqual(header, list(sampler.csv_fields(["sda"])))
        self.assertEqual(rows, [])
        self.assertEqual(summary["samples"], 0)
        self.assertEqual(summary["stop_reason"], "no_process")
        self.assertFalse(summary["process_exited"])

    def test_a_process_that_appears_after_the_start_is_the_one_sampled(self):
        """The header is written at launch; the row waits for the title.

        The old process (700) is there with a matching command line and must be
        ignored — that is the 2026-12-11 mistake. The new one (4242) has no
        command line when the sampler starts, so it is not a candidate yet, and
        gets one on the first wait poll: the shape of a title starting after the
        launcher has already put the sampler in the background.
        """
        with tempfile.TemporaryDirectory(prefix="larp-mem-late-") as temp:
            root = Path(temp) / "proc"
            root.mkdir(parents=True)
            write_procfs(root, pid=4242, old_pid=700)
            clock = Clock()
            output = Path(temp) / "late.memory.csv"
            polls = []

            def sleep(seconds):
                clock.sleep(seconds)
                polls.append(seconds)
                (root / "4242" / "cmdline").write_text(
                    "Z:\\x\\larp.exe run Z:\\y", encoding="ascii")

            summary = sampler.run_capture(output, name="larp.exe", wait_sec=5.0,
                                          duration_sec=2.0, interval_sec=1.0,
                                          disks=["sda"], proc_root=root,
                                          clock=clock.monotonic, sleep=sleep)
            with output.open(encoding="utf-8", newline="") as stream:
                rows = list(csv.DictReader(stream))
        self.assertEqual(summary["pid"], 4242)   # not 700, the previous run's
        self.assertEqual(len(rows), 2)
        self.assertGreater(summary["attached_after_sec"], 0.0)
        self.assertEqual(rows[0]["pid"], "4242")

    def test_a_stall_of_the_box_is_a_gap_and_not_catch_up_rows(self):
        with tempfile.TemporaryDirectory(prefix="larp-mem-stall-") as temp:
            root = Path(temp) / "proc"
            root.mkdir(parents=True)
            write_procfs(root)
            clock = Clock()
            output = Path(temp) / "stall.memory.csv"
            stalls = [1]

            def sleep(seconds):
                clock.sleep(seconds)
                if stalls:
                    stalls.pop()
                    clock.jump(4.0)   # the box, not the sampler, stopped

            summary = sampler.run_capture(output, pid=2180609, duration_sec=6.0,
                                          interval_sec=1.0, disks=["sda"],
                                          proc_root=root, clock=clock.monotonic,
                                          sleep=sleep)
            with output.open(encoding="utf-8", newline="") as stream:
                elapsed = [float(row["elapsed_sec"])
                           for row in csv.DictReader(stream)]
        self.assertEqual(summary["stop_reason"], "duration_reached")
        self.assertGreaterEqual(max(b - a for a, b in zip(elapsed, elapsed[1:])), 4.0)
        # Never more rows than seconds: a catch-up burst would be the sampler
        # inventing detail for a window it slept through.
        self.assertLessEqual(len(elapsed), 7)


if __name__ == "__main__":
    unittest.main()
