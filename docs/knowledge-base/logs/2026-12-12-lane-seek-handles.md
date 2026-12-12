# Lane seek-handles — `auto` takes the arm the device fits, and says why

Branch `lane/seek-handles`, worktree `worktrees/seek-handles`, from master `b8e558b6`. Brief: the
read-only dig `run-dirs/fleet/2026-12-12-stream-freeze-dig.md` §*why_slow* (iv) — the live run's pool
start line reads

```
staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB; 10 workers from LARP_DSTORAGE_WORKERS;
priority normal; seek penalty auto: one handle for the pool
```

on a dump that is a SATA SSD, and the arm that fits an SSD (`none`, a handle per worker) is never
selected by `auto` on this host.

Nothing was built, nothing was run, no game was launched, nothing in `run-dirs/` was executed.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged,
pushed or rewritten.

## What `auto` asked, and what it did with no answer

Three sites, as they stood at `b8e558b6`:

* **The ioctl** — `seek_penalty` (`crates/larp-hle/src/modules/dstorage.rs:596-652`): takes the file's
  volume GUID path (`GetFinalPathNameByHandleW`/`VOLUME_NAME_GUID`), opens `\\?\Volume{…}\` with no
  access asked, and sends `IOCTL_STORAGE_QUERY_PROPERTY` with
  `StorageDeviceSeekPenaltyProperty`, reading `DEVICE_SEEK_PENALTY_DESCRIPTOR.IncursSeekPenalty`.
  It is a *volume* query: it asks the device under the volume whether reads side by side pay for
  seeks. Under Wine the `DeviceIoControl` returns 0 (`ERROR_NOT_SUPPORTED`, measured 2026-12-09,
  `docs/knowledge-base/TODO.md:197-199`), so the function returns `None` — and it
  returns `None` for every failure the same way (`GetFinalPathNameByHandleW` failing, the volume
  `CreateFileW` failing, a short answer), with no distinction and no log line of its own.
* **The fallback** — `SeekArm::Auto` (`:386-399`) and `SeekArm::opens_readers` (`:414-418`): `Auto`
  was the read path "exactly as it was", `opens_readers()` was `matches!(self, NoSeek)`, so with the
  switch at `auto` (the default, and what every run used) `File::new` (`:551-553`) latched
  `no_readers = true` on every file: **one handle for the whole pool**. The failure was not an error
  and not a fallback with a warning — it was the arm, silently, per file.
* **The per-worker handle path** — `File::reader` (`:558-585`) and `read_from` (`:2116-2145`): a
  worker takes a returned reader or `ReOpenFile`s the file (read-only, `FILE_SHARE_READ`), reads with
  `seek_read`, and gives the handle back to the per-file pool. With the latch set, `reader()` returns
  `None` on the first relaxed load and every read goes through `state.file`. The struct's own comment
  (`:534-536`) says what that means: *"A synchronous handle runs one read at a time, so workers
  sharing `file` would wait for each other's reads."*

What the failure produced in the log was one INFO line at the first open
(`dstorage read handles: the volume under G:\appdata0.rpf could not be asked whether it pays for
seeks (the ioctl failed); the pool reads through the one handle (LARP_DSTORAGE_SEEK_PENALTY=auto)`),
then the pool's start line quoting the switch word `auto` and the arm — `one handle for the pool` —
with nothing saying the volume had been asked at all, let alone twice. The dig measured the
consequence in the device-bound windows: 19.9 ms a pread at 17:07:09.900 against a ~0.3 ms floor and
a 3.6 ms p90, 5.8 of 10 workers inside `pread` at 16:28:10, 64 MB/s aggregate.

## The change

`auto` is now a decision with a reason, not a name for the old path:

* **`resolve_seek(arm, answer, device, probe) -> ResolvedSeek`** (`dstorage.rs:581-601`) is pure and
  is the whole decision: `Handles` (`One`/`PerWorker`) and `SeekWhy` (why it took them). `auto` asks
  the host's device class first (`DeviceClass::SolidState` → a handle per worker,
  `Rotational` → one handle), then the volume's own answer (`Some(false)` → a handle per worker,
  `Some(true)` → one handle), then — with neither — **a handle per worker**, `SeekWhy::QueryFailed`.
  A failed query says nothing about the device, and the arm it used to leave behind is the one that
  serialises every worker on an SSD. `none` and `seek` are untouched: the device neither moves nor
  silences them.
* **Fail-closed on handles**: when the arm wants a handle per worker, the first file's open probes
  one (`reopen`, the same `ReOpenFile` the read path uses) and keeps it as the pool's first reader.
  If the host refuses (an open-handle limit), `resolve_seek` returns `One` + `SeekWhy::ReaderLimit`,
  the open logs a warning that names the limit, and the run starts. For `auto` the pool settles on
  that one handle and the *start line* says so (`a handle per worker would not open (the host's
  handle limit)`); `none` keeps the per-file fallback it has always had — the refused file reads
  through its own handle, the next file tries again — so the forced arm's behaviour and its start
  line (`none, forced: a handle per worker`) are unchanged.
* **A host-readable signal, and no new question inside the guest**: the layer itself reads no host
  files — verified, `grep -rn '/proc' --include='*.rs' crates/` finds nothing, and `/sys` is not
  read anywhere in `crates/` either, outside these comments (the `/proc` figures in the fleet docs are the orchestrator's external
  samplers, and `third-party/libdeflate` opens `/proc/self/auxv` on ARM only). What does cross the
  Wine boundary for host facts is the bash launcher, which already converts every host path to `Z:`
  and exports every `LARP_*` value the layer reads. So the question is asked there:
  `larp_device_class` (`linux/common.sh:44-84`) takes the game folder, `findmnt` names its
  filesystem's source, `/sys/block/<disk>/queue/rotational` answers 0 or 1 (a partition's disk via
  `lsblk -no PKNAME`,  `lsblk -o ROTA` as the fallback), and `linux/run.sh:220-226` exports
  `LARP_DSTORAGE_DEVICE=ssd|hdd|unknown`. It is cheaper than the ioctl in the only way that matters
  here: Wine cannot lose the call, and it is the same fact the ioctl was trying to obtain.
  `unknown` (tmpfs, overlay, a network mount, no `findmnt`) is no answer, not a guess.
* **`LARP_DSTORAGE_DEVICE`** is read once (`applied_device_class`, `dstorage.rs:607-624`), accepts
  `ssd`/`hdd` (case and surrounding space ignored) and nothing else — anything else is no answer and
  is warned about once, so a typo cannot become an arm.
* **The resolution is one per pool**: the first file's open settles it (`resolution_for`,
  `dstorage.rs:213-246`, `RESOLVED` a `OnceLock`), every later file is given the same handles, and
  the pool's start line prints that resolution rather than the switch word alone.

## What the pool's start line reads after this

On this host (dump on `sda1`, `ROTA=0`; the ioctl still failing under Wine), the same run's line
becomes:

```
dstorage pool start (once a run): staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB; 10 workers from
LARP_DSTORAGE_WORKERS; priority normal (LARP_DSTORAGE_PRIORITY); seek penalty auto: a handle per
worker, LARP_DSTORAGE_DEVICE says the store is on an SSD (LARP_DSTORAGE_SEEK_PENALTY)
```

A start outside `linux/run.sh` (no device class, ioctl failing) reads the requested shape:

```
...; seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY)
```

and the other resolved arms read `... one handle for the pool, the volume reports a seek penalty`,
`... one handle for the pool, LARP_DSTORAGE_DEVICE says the store is on a spinning disk`, and the
fail-closed case `... one handle for the pool, a handle per worker would not open (the host's handle
limit)`. `seek` and `none` print what they printed before (`seek penalty none, forced: a handle per
worker`, `seek penalty seek, forced: one handle for the pool, the control`), so the A/B lever and
its negative control are unchanged. The first open's line also names the host's class now:
`dstorage read handles: the volume under <path> could not be asked whether it pays for seeks (the
ioctl failed); the host's device class is ssd; seek penalty auto: a handle per worker, ...`.

## Tests (pure; the files are the title's)

| test | what it pins |
|---|---|
| `auto_resolves_to_the_arm_the_device_answers_for` | query ok + rotational → one handle; query ok + not → a handle per worker; query failed (no device class) → a handle per worker; the host's class over both volume answers; fd refused → one handle + `ReaderLimit` |
| `the_forced_arms_ignore_the_device` | `seek`/`none` unchanged over every answer and class; a refused handle turns `none` into one handle, recorded |
| `the_device_class_reads_two_words_and_no_others` | `ssd`/`hdd` and no other word; `unknown` is no answer |
| `the_resolved_arm_is_the_arm_the_file_reads_through` | the resolved `Handles` is what `File::new` gives the file, and `open_file` hands the pool the arm `resolved_seek` names |
| `the_start_line_names_the_read_handle_arm_and_why_it_took_it` | each resolved arm's clause, the refused word's clause, and that all six are different strings |

The shell helper was exercised by hand (no run, no Wine): `larp_device_class
/run/media/manse/Misiats` → `ssd`; `/tmp` → `unknown` (tmpfs); `/home` → `ssd`; no argument and a
path that does not exist → `unknown`, exit 0 under `set -e`.

## Commits

| commit | what |
|---|---|
| `33bda895` | `fix(launcher)`: `larp_device_class` — the device's rotational bit, asked on the host, exported as `LARP_DSTORAGE_DEVICE` |
| `52f7eefd` | `docs`: `LARP_DSTORAGE_SEEK_PENALTY`'s new contract and the new `LARP_DSTORAGE_DEVICE` row |
| `b8f840cf` | `fix(hle/dstorage)`: `auto` resolves on the host's device class, then the volume's answer, then a handle per worker; fail-closed on the handle limit; the start line names the arm and why; pure tests |
| `ac79a228` | `fix(hle/dstorage)`: `none` keeps its per-file handle fallback — only `auto` settles the pool on the refused arm |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

## Predicted RED (not measured)

This lane may not run cargo (a game unit is live). On the tree before `c3` the tests cannot build
and the clause assertions fail, and that is the state the test text names:

```
error[E0425]: cannot find function `resolve_seek` in this scope
error[E0433]: failed to resolve: use of undeclared type `DeviceClass`
error[E0433]: failed to resolve: use of undeclared type `Handles`
error[E0433]: failed to resolve: use of undeclared type `ReaderProbe`
error[E0599]: no variant or associated item named `PerWorker` found for enum `SeekArm`   (the old `File::new(…, SeekArm::NoSeek, …)` call sites)
error[E0061]: this function takes 6 arguments but 7 arguments were supplied          (`start_line`, `start_line_for`)
```

and, with the signature patched out by hand, the three start-line assertions that expect
`seek penalty auto: a handle per worker, query failed` fail against the old formatter's
`seek penalty auto: one handle for the pool`. **Not measured**: the compiler's predicted errors, not
an observed `cargo check`.

## Gates — not run (orchestrator's)

| gate | result |
|---|---|
| `cargo check -p larp-hle --tests` | **not run** (lane rule) |
| Wine test gate | **not run** (orchestrator's) |
| `bash -n linux/common.sh`, `bash -n linux/run.sh` | exit 0 (parse only, nothing launched) |
| docs gates (`test_docs_*.py`, `check_no_game_data.py`) | **not run** (lane rule) |

## What this lane could not verify

* That the crate compiles and the new tests pass — no cargo here. Both files parse under
  `rustfmt --check` (which reports diffs, not errors), and every changed line was re-read; the
  orchestrator's `cargo check --tests` is the first real compiler.
* That the `ReOpenFile` probe succeeds on this host at the first file (it should: the read path
  already reopens the same file per worker under `none`, and no recorded run has hit the fallback's
  warning). If it fails, the run still starts and the start line reads the `ReaderLimit` clause.
* That the dump's device is the archives' device in every run: `larp_device_class` asks about
  `GAME_DIR`, and the store's files (`G:\appdata0.rpf` in the recorded log) live with the title. A
  layout that keeps archives on one device and the exe on another would hand the layer the wrong
  class — the volume's own answer, when a host gives it, would then be right and the host's class
  wrong; nothing in this change can detect that, and nothing in the log would show it.
* That asking `/sys/block/<dev>/queue/rotational` from *inside* the guest (through Wine's `Z:`) would
  work: it is not attempted — a file handle cannot be followed to a block device from the guest, so
  the class comes from the host, and the sysfs text is read before `larp.exe` starts.
* Whether a handle per worker actually moves the 19.9 ms pread figure: that is the run the dig asks
  for (`LARP_DSTORAGE_SEEK_PENALTY=none` was already the cheapest arm before this change). This lane
  only makes `auto` take it, and makes the log say so.
