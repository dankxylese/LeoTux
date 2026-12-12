#!/usr/bin/env python3
"""larp_mem_sample — one CSV row a second on what a run's memory costs it.

    python3 scripts/larp_mem_sample.py --output RUN.memory.csv \\
        [--pid PID | --process larp.exe [--wait-sec 300]] \\
        [--duration-sec 0] [--interval-sec 1] [--disk NAME ...]

Started **before** the title so it is running when the title's first frame is,
and read afterwards against the run's `play.log`. Nothing here starts, stops or
controls the game: it reads procfs and writes its own CSV and a sibling
`.summary.json`. No game data is read and nothing in the repository is written.

**What it is for.** The 2026-12-12 dig (`run-dirs/fleet/
2026-12-12-stream-freeze-dig.md`) could not separate two stalls that look the
same from inside the process — major faults on title pages that are in swap
(5.65 GB of the process were, with 4.38 M major faults and `vm.swappiness` 80
on a 34 GB swap) and queueing at the one SATA SSD the dump lives on — because
the run's own log has no memory counters. This adds them, once a second, on the
clock the log already stamps:

- `process_majflt_per_sec` and `process_minflt_per_sec`: the fault budget a
  stop would have to fit into. Measured on the live process at rest
  (2026-12-12T17:28:55Z → 17:29:05Z, 131 threads, 3.30 GB RSS, 5.55 GB swap):
  **+2 major faults and +507,375 minor faults in 10 s** — 0.2 major a second
  against 50.7 k minor a second. The copy path's steady churn is therefore
  *minor* faults on resident pages, and a stop is a fault-in stop only if the
  **major** column jumps: a 54 MB streaming burst into title pages is 13.8 k
  pages — 34× the 407 a second the dig measured while the run was still
  settling, 69,000× the 0.2 a second it shows at rest, and still only a quarter
  of the idle *minor* rate for one second. A verdict cannot be read from
  `minflt`.
- `pswpin_bytes_per_sec`, `pswpout_bytes_per_sec` and the process's
  `process_swap_bytes`: whether the pages a burst needs came back from swap or
  from the page cache (`pswpin` flat + major faults up = file-backed misses,
  which are residency too, but not the lever `swappiness` moves).
- `psi_some_avg10_percent` / `psi_full_avg10_percent`: whether the whole
  process was stalled on memory (`full`) or one task (`some`) over the last ten
  seconds, in the second that stalled.
- `disk_<device>_ios_in_progress` and `disk_<device>_reading_percent`: the
  other wall, in the same second — the queue depth at the device and the share
  of the interval it spent serving reads. A stop with no requests in progress
  and reading under ten percent is not the device.
- `sample_ms`: what the sampler itself cost to take the row, so "invisible" is
  a measurement rather than a claim.

**Why it has to be started at launch.** The 2026-12-11 attempt attached
mid-run and missed every burst (`logs/2026-12-11-run-stutter-sda.md`, "Next"
1); a stop is a two-to-four second event and a session has a handful. So
`--process larp.exe` polls for a process that did **not** exist when the
sampler started — a match present at start is the previous run's, and is
ignored, which is exactly the mistake that voided the earlier attempt. That
lets a launcher put the sampler in its own background before it execs the game.
The launcher snippet is in `docs/linux.md` ("Sampling memory pressure during a
run").

**Why `smaps_rollup` is off by default.** It walks the target's page tables
under the mapping's lock at 9 GB and 131 threads. A sampler that takes that
lock every ten seconds, while the title is faulting into those same mappings,
is a candidate cause of the thing it measures; `--smaps-interval-sec N` turns it
on when the composition of the 9 GB (Pss by anon/file/shmem) is worth a run of
its own, and `smaps_age_sec` then says how stale the last read is.

Every cell is a number or empty. Empty means "not read", never zero: a field
the kernel does not print stays empty, and a counter that resets — or a first
row with nothing to subtract from — gives an empty rate rather than a negative
one. Standard library only; Python 3.8 or newer.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
import os
import signal
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

SCHEMA = "leotux-memory-pressure@1"

#: `/proc/<pid>/status`, kB-valued, as bytes. The five composition fields say
#: whether the 9 GB is anonymous (heap, the mip store, a copy), file-backed
#: (the title's own mapped data) or shared.
STATUS_FIELDS = {
    "VmPeak": "process_vm_peak_bytes",
    "VmSize": "process_vm_size_bytes",
    "VmRSS": "process_rss_bytes",
    "VmHWM": "process_rss_peak_bytes",
    "RssAnon": "process_rss_anon_bytes",
    "RssFile": "process_rss_file_bytes",
    "RssShmem": "process_rss_shmem_bytes",
    "VmSwap": "process_swap_bytes",
}

#: `/proc/meminfo`, kB-valued, as bytes.
MEMINFO_FIELDS = {
    "MemTotal": "system_mem_total_bytes",
    "MemAvailable": "system_mem_available_bytes",
    "SwapTotal": "system_swap_total_bytes",
    "SwapFree": "system_swap_free_bytes",
    "CommitLimit": "system_commit_limit_bytes",
    "Committed_AS": "system_commit_used_bytes",
}

#: `/proc/vmstat` counters, cumulative. `oom_kill` is there for the arm that
#: trades a slow stop for the OOM killer (`swapoff`, a smaller swap): its
#: first firing is the falsifier of that arm, and it must not be missed.
VMSTAT_FIELDS = (
    "pswpin",
    "pswpout",
    "pgmajfault",
    "pgscan_kswapd",
    "pgscan_direct",
    "pgsteal_kswapd",
    "pgsteal_direct",
    "oom_kill",
)

#: `/proc/<pid>/stat` fields the sampler needs, by the number in proc(5).
#:
#: - 10 `minflt`, 12 `majflt`: the process's own faults, the pair a stop has to
#:   fit into (the title's steady churn is tens of thousands of minor faults a
#:   second, so only a delta can tell a burst from it);
#: - 14 `utime`, 15 `stime`: clock ticks, so worker CPU is ruled in or out in
#:   the same row as the faults;
#: - 20 `num_threads`, 22 `starttime`, 24 `rss` (pages).
STAT_FIELDS = {
    "minflt": 10,
    "majflt": 12,
    "utime": 14,
    "stime": 15,
    "num_threads": 20,
    "starttime": 22,
    "rss_pages": 24,
}

#: `/proc/diskstats` fields, by position after the device name (proc(5)).
DISK_FIELDS = {
    "reads_completed": 4,
    "sectors_read": 6,
    "ms_reading": 7,
    "writes_completed": 8,
    "sectors_written": 10,
    "ms_writing": 11,
    "ios_in_progress": 12,
    "ms_doing_io": 13,
}

PSI_KINDS = ("some", "full")
PSI_METRICS = ("avg10", "avg60", "avg300", "total")

SECTOR_BYTES = 512

PROC = Path("/proc")
SYS_BLOCK = Path("/sys/class/block")

#: Set by a signal, read by the capture loop: the row in hand is written and
#: the summary closed, so a stopped sampler leaves complete evidence.
STOP = []


# ---------------------------------------------------------------- parsing

def parse_integer(value):
    try:
        return int(value)
    except (TypeError, ValueError):
        return None


def parse_finite(raw):
    """A float that is not NaN or infinite, else `None`."""
    try:
        value = float(raw)
    except (TypeError, ValueError):
        return None
    return value if math.isfinite(value) else None


def parse_kb_fields(text, keys):
    """kB-valued procfs fields as bytes; a field not printed stays `None`."""
    values = {key: None for key in keys}
    for line in text.splitlines():
        name, separator, raw = line.partition(":")
        if not separator or name not in keys:
            continue
        parts = raw.split()
        if len(parts) < 2 or parts[1].lower() != "kb":
            continue
        number = parse_integer(parts[0])
        values[name] = None if number is None else number * 1024
    return values


def parse_counter_fields(text, keys):
    """Integer procfs counters (`name value`, a trailing `:` allowed)."""
    values = {key: None for key in keys}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) < 2:
            continue
        name = parts[0].removesuffix(":")
        if name in keys:
            values[name] = parse_integer(parts[1])
    return values


def parse_stat(text):
    """`/proc/<pid>/stat`'s fields by name; a short or absent file is all None.

    Field 2 is the command name in parentheses and may hold spaces and
    parentheses of its own — `(larp.exe)`, and Wine's window threads read
    `("title: presents")` — so the line is split at the **last** `)` and the
    field numbers continue from field 3.
    """
    out = {name: None for name in STAT_FIELDS}
    close = text.rfind(")")
    if close < 0:
        return out
    rest = text[close + 1:].split()
    for name, field in STAT_FIELDS.items():
        index = field - 3
        if index < len(rest):
            out[name] = parse_integer(rest[index])
    return out


def psi_key(kind, metric):
    """`psi_some_avg10`, `psi_some_total_us`: the unit is in the name, because
    a percentage and a count of microseconds in one column would be read as one
    quantity."""
    return f"psi_{kind}_{metric}_us" if metric == "total" else f"psi_{kind}_{metric}"


def parse_pressure(text):
    """`/proc/pressure/memory`: averages are percentages, `total` microseconds."""
    out = {psi_key(kind, metric): None
           for kind in PSI_KINDS for metric in PSI_METRICS}
    for line in text.splitlines():
        parts = line.split()
        if not parts or parts[0] not in PSI_KINDS:
            continue
        kind = parts[0]
        for item in parts[1:]:
            name, separator, raw = item.partition("=")
            if not separator or name not in PSI_METRICS:
                continue
            out[psi_key(kind, name)] = (
                parse_integer(raw) if name == "total" else parse_finite(raw))
    return out


def parse_diskstats(text, names):
    """One entry per requested device, by exact name (`sda` is not `sda1`)."""
    wanted = set(names)
    out = {name: {field: None for field in DISK_FIELDS} for name in names}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) < 3 or parts[2] not in wanted:
            continue
        fields = out[parts[2]]
        for field, position in DISK_FIELDS.items():
            index = position - 1
            if index < len(parts):
                fields[field] = parse_integer(parts[index])
    return out


def disk_identities(text):
    """Every device in a diskstats text, as name → (major, minor)."""
    identities = {}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) < 3:
            continue
        major, minor = parse_integer(parts[0]), parse_integer(parts[1])
        if major is not None and minor is not None:
            identities[parts[2]] = (major, minor)
    return identities


def parse_swaps(text):
    """Device names of a `/proc/swaps` text, minus the header."""
    names = []
    for line in text.splitlines():
        parts = line.split()
        if not parts or parts[0] == "Filename":
            continue
        names.append(parts[0])
    return names


def block_name(path):
    """`/dev/sdd3` → `sdd3`: the name `/proc/diskstats` and `/sys/class/block`
    use. Anything else (a mapper path) is asked of `/sys/class/block` by this
    name and dropped with a note if it is not there."""
    return os.path.basename(path.rstrip("/"))


def device_for(st_dev, identities):
    """The diskstats name a `st_dev` is, if one of them is."""
    pair = (os.major(st_dev), os.minor(st_dev))
    for name, identity in identities.items():
        if identity == pair:
            return name
    return None


def read_text(path):
    try:
        return path.read_text(encoding="ascii", errors="replace")
    except OSError:
        return ""


# ---------------------------------------------------------------- rates

def delta_rate(before, after, elapsed_sec):
    """`(after - before) / elapsed`, or `None` for no data, no time, a reset."""
    if before is None or after is None or elapsed_sec <= 0 or after < before:
        return None
    return (after - before) / elapsed_sec


def vmstat_rates(previous, current, elapsed_sec, page_size):
    """Cumulative vmstat counters → per-second rates (bytes for swap pages)."""
    out = {field: None for field in (
        "pswpin_bytes_per_sec",
        "pswpout_bytes_per_sec",
        "pgmajfault_per_sec",
        "pgscan_kswapd_per_sec",
        "pgscan_direct_per_sec",
        "pgsteal_kswapd_per_sec",
        "pgsteal_direct_per_sec",
        "oom_kill_per_sec",
    )}
    if previous is None:
        return out
    for counter, field in (
        ("pswpin", "pswpin_bytes_per_sec"),
        ("pswpout", "pswpout_bytes_per_sec"),
        ("pgmajfault", "pgmajfault_per_sec"),
        ("pgscan_kswapd", "pgscan_kswapd_per_sec"),
        ("pgscan_direct", "pgscan_direct_per_sec"),
        ("pgsteal_kswapd", "pgsteal_kswapd_per_sec"),
        ("pgsteal_direct", "pgsteal_direct_per_sec"),
        ("oom_kill", "oom_kill_per_sec"),
    ):
        rate = delta_rate(previous.get(counter), current.get(counter), elapsed_sec)
        if rate is not None:
            out[field] = rate * page_size if counter in ("pswpin", "pswpout") else rate
    return out


def cpu_ticks(fields):
    utime, stime = fields.get("utime"), fields.get("stime")
    if utime is None or stime is None:
        return None
    return utime + stime


def process_rates(previous, current, elapsed_sec, clock_ticks):
    """The process's own fault and CPU deltas per second."""
    out = {"process_minflt_per_sec": None,
           "process_majflt_per_sec": None,
           "process_cpu_per_sec": None}
    if previous is None:
        return out
    out["process_minflt_per_sec"] = delta_rate(
        previous.get("minflt"), current.get("minflt"), elapsed_sec)
    out["process_majflt_per_sec"] = delta_rate(
        previous.get("majflt"), current.get("majflt"), elapsed_sec)
    if clock_ticks > 0:
        rate = delta_rate(cpu_ticks(previous), cpu_ticks(current), elapsed_sec)
        if rate is not None:
            out["process_cpu_per_sec"] = rate / clock_ticks
    return out


def disk_rates(previous, current, elapsed_sec):
    """Per-device rates from cumulative counters, plus the instantaneous queue.

    `ios_in_progress` is the kernel's own count at the sample, so it needs no
    previous row: a non-zero value in the second a frame stopped is the device
    holding the work, and no amount of averaging afterwards recovers it.
    """
    out = {}
    for name, fields in current.items():
        was = (previous or {}).get(name) or {}
        entry = {"ios_in_progress": fields.get("ios_in_progress"),
                 "mb_read_per_sec": None,
                 "reading_percent": None,
                 "io_percent": None}
        sectors = delta_rate(was.get("sectors_read"), fields.get("sectors_read"),
                             elapsed_sec)
        if sectors is not None:
            entry["mb_read_per_sec"] = sectors * SECTOR_BYTES / 1e6
        reading = delta_rate(was.get("ms_reading"), fields.get("ms_reading"),
                             elapsed_sec)
        if reading is not None:
            entry["reading_percent"] = min(100.0, reading / 10.0)
        doing = delta_rate(was.get("ms_doing_io"), fields.get("ms_doing_io"),
                           elapsed_sec)
        if doing is not None:
            entry["io_percent"] = min(100.0, doing / 10.0)
        out[name] = entry
    return out


# ---------------------------------------------------------------- columns

PROCESS_COLUMNS = (
    *STATUS_FIELDS.values(),
    "process_threads",
    "process_minflt",
    "process_majflt",
    "process_minflt_per_sec",
    "process_majflt_per_sec",
    "process_cpu_per_sec",
)

SYSTEM_COLUMNS = (
    *MEMINFO_FIELDS.values(),
    "system_swap_used_bytes",
    "system_commit_headroom_bytes",
    *(f"vmstat_{name}" for name in VMSTAT_FIELDS),
    "pswpin_bytes_per_sec",
    "pswpout_bytes_per_sec",
    "pgmajfault_per_sec",
    "pgscan_kswapd_per_sec",
    "pgscan_direct_per_sec",
    "pgsteal_kswapd_per_sec",
    "pgsteal_direct_per_sec",
    "oom_kill_per_sec",
    *(psi_key(kind, metric) for kind in PSI_KINDS for metric in PSI_METRICS),
)

SMAPS_COLUMNS = (
    "smaps_pss_bytes",
    "smaps_pss_anon_bytes",
    "smaps_pss_file_bytes",
    "smaps_swap_bytes",
    "smaps_locked_bytes",
    "smaps_age_sec",
)

DISK_COLUMNS = (
    "reads_completed",
    "sectors_read",
    "ms_reading",
    "ios_in_progress",
    "ms_doing_io",
    "mb_read_per_sec",
    "reading_percent",
    "io_percent",
)


def disk_columns(disks):
    """The per-device columns, in the order the devices were resolved."""
    return tuple(f"disk_{name}_{field}"
                 for name in disks for field in DISK_COLUMNS)


def csv_fields(disks, smaps=False):
    """The header, in order. `sample_ms` is the sampler's own cost for the row."""
    return (
        "timestamp_utc",
        "elapsed_sec",
        "pid",
        *PROCESS_COLUMNS,
        *SYSTEM_COLUMNS,
        *(SMAPS_COLUMNS if smaps else ()),
        *disk_columns(disks),
        "sample_ms",
    )


def blank_row(fields):
    """A row with every column present and empty: the shape is the header's."""
    return {field: None for field in fields}


# ---------------------------------------------------------------- one sample

def collect_sample(pid, proc_root, state, elapsed_sec, page_size, clock_ticks,
                   disks, smaps=None, smaps_columns=False):
    """Read one row's worth of procfs.

    `state` is the previous sample's cumulative counters (or `None`, the first
    row, whose rates are empty by construction); the returned state is this
    one's, for the next call. A missing target `status` raises
    FileNotFoundError — the process is gone.
    """
    row = blank_row(csv_fields(disks, smaps_columns))
    process_root = proc_root / str(pid)
    try:
        status_text = (process_root / "status").read_text(
            encoding="ascii", errors="replace")
    except PermissionError:
        status_text = ""
    status = parse_kb_fields(status_text, set(STATUS_FIELDS))
    probe = parse_stat(read_text(process_root / "stat"))
    meminfo = parse_kb_fields(read_text(proc_root / "meminfo"), set(MEMINFO_FIELDS))
    vmstat = parse_counter_fields(read_text(proc_root / "vmstat"), set(VMSTAT_FIELDS))
    psi = parse_pressure(read_text(proc_root / "pressure" / "memory"))
    disk_fields = parse_diskstats(read_text(proc_root / "diskstats"), disks)
    elapsed = 0.0 if state is None else elapsed_sec - state["elapsed"]

    row.update({output: status[source] for source, output in STATUS_FIELDS.items()})
    threads = parse_counter_fields(status_text, {"Threads"})["Threads"]
    row["process_threads"] = threads if threads is not None else probe["num_threads"]
    row["process_minflt"] = probe["minflt"]
    row["process_majflt"] = probe["majflt"]
    row.update(process_rates(None if state is None else state["stat"], probe,
                             elapsed, clock_ticks))
    row.update({output: meminfo[source] for source, output in MEMINFO_FIELDS.items()})
    total, free = row["system_swap_total_bytes"], row["system_swap_free_bytes"]
    if total is not None and free is not None:
        row["system_swap_used_bytes"] = max(0, total - free)
    limit, used = row["system_commit_limit_bytes"], row["system_commit_used_bytes"]
    if limit is not None and used is not None:
        row["system_commit_headroom_bytes"] = limit - used
    row.update({f"vmstat_{name}": vmstat[name] for name in VMSTAT_FIELDS})
    row.update(vmstat_rates(None if state is None else state["vmstat"], vmstat,
                            elapsed, page_size))
    row.update(psi)
    if smaps is not None:
        row.update(smaps)
    rates = disk_rates(None if state is None else state["disk"], disk_fields, elapsed)
    for name, entry in rates.items():
        for field, value in entry.items():
            row[f"disk_{name}_{field}"] = value
    for name, entry in disk_fields.items():
        for field in ("reads_completed", "sectors_read", "ms_reading",
                      "ios_in_progress", "ms_doing_io"):
            if entry[field] is not None:
                row[f"disk_{name}_{field}"] = entry[field]
    new_state = {"elapsed": elapsed_sec, "stat": probe, "vmstat": vmstat,
                 "disk": disk_fields}
    return row, new_state


def smaps_sample(pid, proc_root, age_sec):
    """`/proc/<pid>/smaps_rollup`'s composition — off unless asked for."""
    parsed = parse_kb_fields(read_text(proc_root / str(pid) / "smaps_rollup"),
                             {"Pss", "Pss_Anon", "Pss_File", "Swap", "Locked"})
    return {
        "smaps_pss_bytes": parsed["Pss"],
        "smaps_pss_anon_bytes": parsed["Pss_Anon"],
        "smaps_pss_file_bytes": parsed["Pss_File"],
        "smaps_swap_bytes": parsed["Swap"],
        "smaps_locked_bytes": parsed["Locked"],
        "smaps_age_sec": age_sec if parsed["Pss"] is not None else None,
    }


# ---------------------------------------------------------------- the target

#: Substrings that identify this tool's own command line, whatever it is
#: called: its own `--process` pattern matches itself otherwise.
OWN_MARKS = ("larp_mem_sample",)


def choose_target(candidates, already, own_pid, name):
    """The pid of a *new* process matching `name`, else `None`.

    `candidates` is `[(pid, command line)]`. A pid in `already` existed before
    the sampler started and is the previous run's — the 2026-12-11 attempt
    attached to exactly such a process and measured nothing. This tool's own
    command line contains its own pattern, so it is excluded by name as well as
    by pid. An exact basename match wins over a substring one; ties go to the
    lower pid, so two runs of the same shape pick the same one.
    """
    best = None
    for pid, cmdline in candidates:
        if pid in already or pid == own_pid or pid <= 1:
            continue
        if any(mark in cmdline for mark in OWN_MARKS):
            continue
        if name not in cmdline:
            continue
        argv0 = cmdline.split(" ")[0]
        base = os.path.basename(argv0.replace("\\", "/"))
        score = (0 if base == name else 1, pid)
        if best is None or score < best[0]:
            best = (score, pid)
    return None if best is None else best[1]


def running(proc_root=PROC):
    """Every process as `(pid, command line)`: one read of /proc per call."""
    out = []
    try:
        entries = list(proc_root.iterdir())
    except OSError:
        return out
    for entry in entries:
        if not entry.name.isdigit():
            continue
        try:
            raw = (entry / "cmdline").read_bytes()
        except OSError:
            continue
        if raw:
            out.append((int(entry.name),
                        raw.replace(b"\0", b" ").decode("ascii", "replace").strip()))
    return out


def wait_for_target(name, proc_root, already, wait_sec, clock=time.monotonic,
                    sleep=time.sleep):
    """Poll for a new matching process until `wait_sec`; `None` if none came."""
    deadline = clock() + wait_sec
    while True:
        pid = choose_target(running(proc_root), already, os.getpid(), name)
        if pid is not None:
            return pid
        if clock() >= deadline or STOP:
            return None
        sleep(min(0.2, max(0.0, deadline - clock())))


# ---------------------------------------------------------------- devices

def resolve_disks(output, proc_root, sys_block, paths=()):
    """The devices to watch: the swap devices, then one per path given.

    The path is a directory whose filesystem is worth watching — the game-data
    store, say — and it is resolved through `stat`'s `st_dev` to the name
    `/proc/diskstats` uses, so the launcher can name a mount point and not a
    kernel device that may move between boots. With no path the output's own
    directory is used, which is the run directory when the launcher writes the
    CSV beside the log.

    Returns `(names, notes)`: the names, and one line per device that could not
    be resolved — which is not fatal, the row still carries everything else.
    """
    notes = []
    identities = disk_identities(read_text(proc_root / "diskstats"))
    names = []
    for device in parse_swaps(read_text(proc_root / "swaps")):
        name = block_name(device)
        identifier = sys_block / name / "dev"
        try:
            major, _, minor = identifier.read_text(encoding="ascii").strip().partition(":")
        except OSError:
            notes.append(f"swap device {device}: no {identifier}")
            continue
        if (parse_integer(major), parse_integer(minor)) in identities.values():
            names.append(name)
        else:
            notes.append(f"swap device {device}: {major}:{minor} not in diskstats")
    places = list(paths) or [str(Path(output).parent or ".")]
    for place in places:
        try:
            own = device_for(os.stat(place).st_dev, identities)
        except OSError as error:
            notes.append(f"{place}: {error}")
            continue
        if own is None:
            notes.append(f"{place}: not a device in /proc/diskstats")
        elif own not in names:
            names.append(own)
    return names, notes


# ---------------------------------------------------------------- the summary

#: Row column → summary key, and the scale (MiB for bytes).
PEAK_FIELDS = (
    ("process_majflt_per_sec", "peak_process_majflt_per_sec", 1),
    ("process_minflt_per_sec", "peak_process_minflt_per_sec", 1),
    ("pswpin_bytes_per_sec", "peak_pswpin_mib_per_sec", 1 / 2**20),
    ("pswpout_bytes_per_sec", "peak_pswpout_mib_per_sec", 1 / 2**20),
    ("psi_some_avg10", "peak_psi_some_avg10_percent", 1),
    ("psi_full_avg10", "peak_psi_full_avg10_percent", 1),
)

#: Row column → summary key, in MiB (the figure a reader compares with 9 GB).
MIB_PEAKS = (
    ("process_rss_bytes", "peak_process_rss_mib"),
    ("process_swap_bytes", "peak_process_swap_mib"),
    ("system_swap_used_bytes", "peak_system_swap_used_mib"),
)


def note(peaks, floors, row, disks):
    """Fold one row into the running peaks and floors the summary reports."""
    for column, field in MIB_PEAKS:
        if row.get(column) is not None:
            peaks[field] = max(peaks.get(field, 0.0), row[column] / 2**20)
    for column, field, scale in PEAK_FIELDS:
        if row.get(column) is not None:
            peaks[field] = max(peaks.get(field, 0.0), row[column] * scale)
    if row.get("system_mem_available_bytes") is not None:
        floors["min_system_mem_available_mib"] = min(
            floors.get("min_system_mem_available_mib", math.inf),
            row["system_mem_available_bytes"] / 2**20)
    for name in disks:
        reading = row.get(f"disk_{name}_reading_percent")
        if reading is not None:
            peaks["peak_disk_reading_percent_any"] = max(
                peaks.get("peak_disk_reading_percent_any", 0.0), reading)
        in_flight = row.get(f"disk_{name}_ios_in_progress")
        if in_flight is not None:
            peaks["peak_disk_in_flight_any"] = max(
                peaks.get("peak_disk_in_flight_any", 0), in_flight)


def summarize(pid, samples, elapsed_sec, stop_reason, peaks, floors, cost, disks):
    """The sibling JSON: what the capture saw at its worst, for the record."""
    summary = {"schema": SCHEMA,
               "pid": pid,
               "samples": samples,
               "elapsed_sec": round(elapsed_sec, 3),
               "stop_reason": stop_reason,
               "process_exited": stop_reason == "process_exited",
               "devices": list(disks),
               "sampler_ms_mean": round(cost["sum"] / samples, 3) if samples else None,
               "sampler_ms_max": cost["max"]}
    for _, field in MIB_PEAKS:
        summary[field] = round(peaks.get(field, 0.0), 1) if field in peaks else None
    for _, field, _ in PEAK_FIELDS:
        summary[field] = round(peaks.get(field, 0.0), 3) if field in peaks else None
    summary["peak_disk_reading_percent_any"] = round(
        peaks.get("peak_disk_reading_percent_any", 0.0), 2)
    summary["peak_disk_in_flight_any"] = peaks.get("peak_disk_in_flight_any", 0)
    summary["min_system_mem_available_mib"] = (
        round(floors["min_system_mem_available_mib"], 1)
        if "min_system_mem_available_mib" in floors else None)
    return summary


# ---------------------------------------------------------------- the capture

def run_capture(output, pid=None, name=None, wait_sec=300.0, duration_sec=0.0,
                interval_sec=1.0, smaps_interval_sec=0.0, disks=(), paths=(),
                proc_root=PROC, sys_block=SYS_BLOCK, clock=time.monotonic,
                sleep=time.sleep):
    """Sample once an interval into `output`, with a sibling `<stem>.summary.json`.

    `duration_sec` 0 means "until the target exits"; the summary's
    `stop_reason` says what ended the capture: `process_exited`,
    `duration_reached`, `stopped` (SIGTERM or SIGINT) or `no_process` (the
    wait ran out with nothing to attach to, which is a named failure and not an
    empty CSV pretending to be a measurement).
    """
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    summary_path = output.with_name(f"{output.stem}.summary.json")
    names = list(disks)
    if not names:
        names, notes = resolve_disks(output, proc_root, sys_block, paths)
    else:
        notes = []
    fields = csv_fields(names, smaps=smaps_interval_sec > 0)
    page_size = os.sysconf("SC_PAGE_SIZE") if hasattr(os, "sysconf") else 4096
    clock_ticks = os.sysconf("SC_CLK_TCK") if hasattr(os, "sysconf") else 100
    started = clock()
    already = set()
    if pid is None:
        already = {found for found, _ in running(proc_root)}

    with output.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        stream.flush()
        if pid is None:
            pid = wait_for_target(name, proc_root, already, wait_sec, clock, sleep)
        attached = None if pid is None else clock() - started
        stop_reason = "duration_reached"
        if pid is None:
            stop_reason = "no_process"
        state = None
        samples = 0
        peaks, floors = {}, {}
        cost = {"sum": 0.0, "max": 0.0}
        next_at = started
        smaps_values, smaps_at = None, None
        smaps_on = smaps_interval_sec > 0
        while pid is not None:
            now = clock()
            if STOP:
                stop_reason = "stopped"
                break
            if duration_sec and now - started >= duration_sec and samples:
                break
            if smaps_on and (smaps_at is None
                             or now - smaps_at >= smaps_interval_sec):
                smaps_values, smaps_at = smaps_sample(pid, proc_root, 0.0), now
            smaps = None
            if smaps_values is not None:
                smaps = dict(smaps_values)
                smaps["smaps_age_sec"] = round(now - smaps_at, 3)
            took = clock()
            try:
                row, state = collect_sample(
                    pid, proc_root, state, now - started, page_size, clock_ticks,
                    names, smaps, smaps_columns=smaps_on)
            except (FileNotFoundError, ProcessLookupError):
                stop_reason = "process_exited"
                break
            row["timestamp_utc"] = datetime.now(timezone.utc).isoformat(
                timespec="milliseconds").replace("+00:00", "Z")
            row["elapsed_sec"] = round(now - started, 3)
            row["pid"] = pid
            row["sample_ms"] = round((clock() - took) * 1000.0, 3)
            writer.writerow(row)
            stream.flush()
            samples += 1
            cost["sum"] += row["sample_ms"]
            cost["max"] = max(cost["max"], row["sample_ms"])
            note(peaks, floors, row, names)
            next_at += interval_sec
            after = clock()
            if next_at < after:
                # A tick was missed (the box was stalled, not the sampler):
                # say so with the gap in `elapsed_sec` and do not catch up.
                next_at = after + interval_sec
            if not STOP:
                sleep(max(0.0, next_at - after))

    summary = summarize(pid or 0, samples, clock() - started, stop_reason, peaks,
                        floors, cost, names)
    summary["device_notes"] = notes
    summary["attached_after_sec"] = (None if attached is None
                                     else round(attached, 3))
    summary["interval_sec"] = interval_sec
    summary["smaps_interval_sec"] = smaps_interval_sec
    summary_path.write_text(json.dumps(summary, indent=2) + "\n",
                            encoding="utf-8", newline="\n")
    return summary


# ---------------------------------------------------------------- the tool

def build_parser():
    parser = argparse.ArgumentParser(
        prog="larp_mem_sample.py",
        description="Sample a game process's memory, swap and memory pressure "
                    "from procfs once a second, beside a run's other artefacts.")
    who = parser.add_mutually_exclusive_group(required=True)
    who.add_argument("--pid", type=int,
                     help="host Linux PID of the game process (not the launcher)")
    who.add_argument("--process", metavar="NAME",
                     help="wait for a process of this name that did not exist when "
                          "the sampler started, e.g. larp.exe: start the sampler "
                          "before the title, not after it")
    parser.add_argument("--output", required=True, type=Path,
                        help="CSV path; a sibling <stem>.summary.json is written")
    parser.add_argument("--wait-sec", type=float, default=300.0,
                        help="how long --process waits for the title (default 300)")
    parser.add_argument("--duration-sec", type=float, default=0.0,
                        help="stop after N seconds; 0, the default, is until the "
                             "process exits")
    parser.add_argument("--interval-sec", type=float, default=1.0,
                        help="sample interval (default 1)")
    parser.add_argument("--smaps-interval-sec", type=float, default=0.0,
                        help="also read smaps_rollup every N seconds (default 0, "
                             "off: it takes the target's mapping lock)")
    parser.add_argument("--disk", action="append", default=[], metavar="NAME",
                        help="a /proc/diskstats device to watch, repeatable; "
                             "default: the swap devices and --path")
    parser.add_argument("--path", action="append", default=[], metavar="DIR",
                        help="a directory whose filesystem to watch, e.g. the "
                             "game-data store, repeatable; resolved to its "
                             "diskstats device. Default: the output's own")
    return parser


def main(argv=None):
    args = build_parser().parse_args(argv)
    for value, label in ((args.interval_sec, "--interval-sec"),
                         (args.wait_sec, "--wait-sec")):
        if not math.isfinite(value) or value <= 0:
            print(f"larp_mem_sample: {label} must be a positive number",
                  file=sys.stderr)
            return 2
    for value, label in ((args.duration_sec, "--duration-sec"),
                         (args.smaps_interval_sec, "--smaps-interval-sec")):
        if not math.isfinite(value) or value < 0:
            print(f"larp_mem_sample: {label} must be 0 or more", file=sys.stderr)
            return 2
    if args.pid is not None and args.pid <= 0:
        print("larp_mem_sample: --pid must be positive", file=sys.stderr)
        return 2

    for signum in (signal.SIGTERM, signal.SIGINT):
        signal.signal(signum, lambda _signum, _frame: STOP.append(True))

    try:
        summary = run_capture(
            args.output, pid=args.pid, name=args.process, wait_sec=args.wait_sec,
            duration_sec=args.duration_sec, interval_sec=args.interval_sec,
            smaps_interval_sec=args.smaps_interval_sec, disks=tuple(args.disk),
            paths=tuple(args.path))
    except (OSError, ValueError) as error:
        print(f"larp_mem_sample: {error}", file=sys.stderr)
        return 2
    print(f"larp_mem_sample: {summary['samples']} samples for PID "
          f"{summary['pid']} ({summary['stop_reason']}); summary "
          f"{args.output.with_name(args.output.stem + '.summary.json')}")
    if summary["stop_reason"] == "no_process":
        return 3
    return 0 if summary["samples"] else 4


if __name__ == "__main__":
    sys.exit(main())
