# Lane mem-gates — the gates read the run's cgroup, not the box

Branch `lane/mem-gates`, worktree `worktrees/mem-gates`, from master `d89d1aaa`. Brief: the read-only
dig `run-dirs/fleet/2026-12-13-memory-split-dig.md` §5(f2) — the layer's memory gates ask the OS how
much RAM is available and believe it, and inside a cgroup with `memory.max` set the answer is the
**host's**.

Nothing was built, nothing was launched, no game run was touched, nothing in `run-dirs/` was executed.
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged, pushed
or rewritten.

## The defect, in the numbers it was found by

`available_physical_ram()` (`crates/larp-gpu/src/host.rs`) was
`GlobalMemoryStatusEx().ullAvailPhys` — the whole box — and it feeds two gates: `ram_idle_ms` (the
idle sweep that lets go of host copies of title memory: 10 s normally, 5 s under 4 GiB, 2 s under
2 GiB) and `host_ram_ok()` (the `LARP_HOST_RAM_FLOOR_MB` floor, `768` MiB, below which a new card-side
shadow copy is not made).

Measured on the capped runs the dig read (`eightlanes-1/2`, `ninelanes-1`, all in a
`hermes-worker-proc_<session>.scope` with `memory.max = 4294967296`):

| the run, as the kernel saw it | what the gate read |
|---|---|
| `memory.current` 4,294,766,592 B — pinned at the 4 GiB cap | **20 GB available** |
| `memory.swap.current` 5,733,380,096 B — 5.7 GB of the process's own pages in swap | — |
| `memory.events max` 773,239 — that many charges throttled at the cap | — |
| direct reclaim in 40–63 % of rows while 15–20 GB of the box was free | — |
| 14 of the run's 17 stops inside a permanent reclaim/refault loop | the idle sweep stayed at 10 s, the floor said there was room |

Uncapped, the same code is right: the same binary on the same route read 7.5 GB RSS at 419 s and
8.4 GB at 706 s with **0** rows of swap, 0 major-fault bursts, 0 % PSI. So the figure is correct where
there is no cgroup and a lie where there is one — and the two cases are indistinguishable from inside
Wine, because `GlobalMemoryStatusEx` answers about the host either way.

## The change, in three parts

**The launcher asks the host** — the `larp_device_class` / `LARP_DSTORAGE_DEVICE` pattern, for a fact
the guest cannot read: `linux/common.sh` gains `larp_memory_cgroup_dir` (`/proc/self/cgroup`'s unified
`0::…` line — this box also lists a v1 `net_cls` — below the cgroup2 mount read from
`/proc/self/mountinfo`, `/sys/fs/cgroup` when that names none) and `larp_memory_cgroup_facts`, which
reads the scope's `memory.max` and `memory.current`. `linux/run.sh` exports what they found:

| variable | what | absent when |
|---|---|---|
| `LARP_MEMORY_LIMIT_MB` | the scope's `memory.max` in MiB, or the word `max` when it caps nothing | no cgroup, no cgroup2 mount, no readable `memory.max` |
| `LARP_MEMORY_USED_MB` | `memory.current` in MiB at the launch — the fallback used figure | no readable `memory.current` |
| `LARP_MEMORY_CGROUP_DIR` | the scope's directory as a path the guest opens (`Z:\sys\fs\cgroup\…`), so the used figure is re-read live | the scope could not be resolved |

A value set by hand wins over the probe, as for `LARP_DSTORAGE_DEVICE` (`LARP_MEMORY_LIMIT_MB=0`
ignores any ceiling — the arm that restores today's behaviour). `--print-env` shows all three.
**Nothing here can fail a launch:** every step of both functions returns 0, a field that could not be
read is simply left out, and the layer then behaves exactly as it did.

**The layer uses the smaller figure, one function, one home.** `available_physical_ram()` is now
`gate_ram(host_available_ram(), memory_ceiling(), cgroup_used().bytes)`, where `gate_ram` is
`min(host available, ceiling − used)` with the difference floored at zero, and both gates
(`ram_idle_ms`, `host_ram_ok_for` through `host_ram_ok`) read that one function as before. The
resolution is three pure pieces — `ceiling_from` (`LARP_MEMORY_LIMIT_MB` → `Unread` / `Max` /
`At(bytes)`), `cgroup_bytes` (`memory.current`'s text), `used_mb_from` — and `gate_ram` over them.

*Fail-open, always.* No variable, an empty or junk value, a negative number, `0`, the word `max`, an
unreadable scope: every one is `Ceiling::Unread` or `Ceiling::Max`, which is the host's figure alone,
byte for byte what the gates used before. A launch never fails over any of it, and a parse never
panics: junk is `None`, not an `unwrap`.

*The used figure is live, and cached only for a second.* A ceiling with the launch's used figure
pinned to it would answer "4 GiB free" for a scope that had been at its cap for an hour — the dig's
arithmetic is that the interesting term is `memory.current`. So the layer reads `<dir>\memory.current`
itself through the launcher's path, re-read at most once a second (20.7 µs a read, measured on this
box over 2,000 reads of a scope's file; the gates' own thresholds are 2–10 s, so a second-old figure
cannot outlive the decision it feeds, and a cache that lived longer would carry a load's peak into the
quiet minute after it). The file is read only when there **is** a ceiling, so an uncapped run pays
nothing. Where the file cannot be read, `LARP_MEMORY_USED_MB` stands in, and the line says which of
the two it used.

**Instrumentation.** One release line at the run's first frame (`crate::host::memory_gates_say()`,
said once) and the same clause on the existing once-a-minute `memory:` line — so a log says, from one
line, whether the run was capped and which figure every gate used. See "What a run must read" below.

## What a run must read

At the first frame, and as the `; the RAM gates: …` clause of the `memory:` line:

```
memory gates: host available 20480 MB, cgroup limit 4096 MB of 3900 MB used (memory.current), the gates use 196 MB
memory gates: host available 20480 MB, cgroup limit 4096 MB of 12 MB used (LARP_MEMORY_USED_MB: memory.current could not be read), the gates use 4084 MB
memory gates: host available 20480 MB, cgroup limit max (the scope caps nothing), the gates use 20480 MB
memory gates: host available 20480 MB, cgroup limit unknown (no cgroup, or none the launcher could read), the gates use 20480 MB
```

The first is a capped run and the one this lane exists for; the second is the same run where the guest
could not re-read the scope (the fallback, named as such); the third is an uncapped `systemd-run
--scope -p MemoryMax=infinity`; the fourth is no launcher, no cgroup, or nothing readable — today's
behaviour, and it must never be mistaken for the third.

**Falsifiable in the next capped run:** the gates' figure is `ceiling − used` (196 MB in the example),
so `ram_idle_ms` is 2,000 ms rather than 10,000 and `host_ram_ok()` is false under the 768 MiB floor.
Read it as the `sweep: N host copies of windows of title memory let go (… KiB)` lines arriving sooner,
and as the run's `cgroup_memory_current` peak not being pushed at the cap by copies that should not
have been made. A capped run whose line reads `cgroup limit unknown` is a launcher regression, not an
uncapped run.

## Tests (pure; the crate's tests run only under Wine by the orchestrator)

| test | what it pins |
|---|---|
| `no_ceiling_is_the_hosts_figure_alone` | `Unread` and `Max` both leave the host's figure, whatever the used figure says; an unanswerable host stays `None` |
| `a_ceiling_leaves_only_what_it_has_not_used` | 20 GiB host + 4 GiB ceiling + 3,900 MiB used → 196 MiB; the smaller of the two wins either way round; an unreadable host → what the ceiling leaves; an unreadable used → the whole ceiling |
| `a_scope_at_or_past_its_ceiling_has_nothing_to_give` | used == ceiling → 0; used > ceiling (pages already in swap) → 0, with and without a host figure |
| `the_ceiling_is_a_megabyte_count_the_word_max_or_nothing` | `max` any case → `Max`; a count → `At`; empty, spaces, junk, negative, `0`, `"4096 MB"`, `"maxx"` → `Unread` |
| `the_used_figures_are_bytes_or_nothing` | `memory.current`'s text (with its newline) → bytes; `max`, empty, junk, negative → `None`; the MiB fallback likewise |
| `the_floor_is_a_floor_under_a_ceiling` | the dig's state → no new card copy under a 768 MiB floor; uncapped → room; a scope with room → room; at the ceiling → the measured death state |
| `ram_idle_ms_follows_the_figure_the_gates_got` | 196 MiB left → 2 s; 3 GiB of 4 GiB left → 5 s; nothing used → 10 s; no ceiling → 10 s |

The launcher's resolution was exercised by hand (no run, no Wine, nothing in `run-dirs/`):

| case | answer |
|---|---|
| this box's own scope (`hermes-gateway.service`) | `dir=…`, `limit=max`, `used=3492` |
| `systemd-run --user --scope -p MemoryMax=4G` | `limit=4096`, `used=1` — a real capped scope, resolved from `/proc/self/cgroup` |
| `systemd-run --user --scope -p MemoryMax=infinity` | `limit=max` |
| fixture trees: `memory.max` 4294967296 / `max` / junk, `memory.current` 4294766592 / junk | `limit=4096 used=4095`; `limit=max`; no `limit`; no `used` |
| a scope whose files are not there; no cgroup at all | `dir=` only; nothing — and `run.sh` exports nothing |

## Commits

| commit | what |
|---|---|
| `2009fdec` | `test(larp-gpu)`: the gates must see a cgroup's ceiling — the tests alone, and the predicted RED below |
| `3f3e838c` | `feat(larp-gpu)`: `available_physical_ram()` = `min(host available, ceiling − used)`, fail-open, the ceiling from the launcher's facts, `memory.current` re-read once a second, the start line and the `memory:` clause |
| `669f0180` | `feat(launcher)`: `larp_memory_cgroup_dir` / `larp_memory_cgroup_facts` in `linux/common.sh`, the three exports and `--print-env` in `linux/run.sh` |
| `b621f650` | `docs`: the three variables' rows and the floor's row in `docs/environment-variables.md`, and the launch-side paragraph in `docs/linux.md` |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

## Predicted RED (not measured)

This lane may not run cargo (a game unit is live). `2009fdec` is the test commit and it does not
build — by construction, which is the RED:

```
error[E0425]: cannot find function `gate_ram` in this scope
error[E0425]: cannot find function `ceiling_from` in this scope
error[E0425]: cannot find function `cgroup_bytes` in this scope
error[E0425]: cannot find function `used_mb_from` in this scope
error[E0433]: failed to resolve: use of undeclared type `Ceiling`
```

and with the seam stubbed to today's expression (the host's figure alone, as `ceiling.bytes()` →
`None`), the assertions read 20 GiB where 196 MiB is asserted, and 10,000 ms where 2,000 ms is. That
is the defect: a 4 GiB scope at its cap, and a gate that answers "20 GB free". **Not measured**: the
compiler's predicted errors, not an observed `cargo check`.

## Gates — what ran, and what did not

| gate | result |
|---|---|
| `cargo check -p larp --tests` (and `--features diagnostics`) | **not run** (lane rule: a run is live) |
| Wine test gate for `larp-gpu`'s tests | **not run** (orchestrator's) |
| `bash -n linux/common.sh`, `bash -n linux/run.sh` | exit 0 (parse only, nothing launched) |
| `rustfmt --edition 2024 --check` on the three changed Rust files | parsed with 0 syntax errors (it reports the tree's pre-existing formatting diffs, which this lane does not reformat) |
| the shell helpers, by hand + a 4 GiB `systemd-run --scope` | as the table above |
| `python3 -I tests/test_docs_repo_paths.py`, `python3 -I tests/test_docs_links.py` | 3 and 7 tests, OK |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

## What this lane could not verify

* **That the crate compiles and the tests pass** — no cargo here. All three files parse under
  rustfmt, and every changed line was re-read; the orchestrator's `cargo check --tests` is the first
  real compiler, and its first act after this merge is expected to be the only one that can fail.
* **That a Windows process under Wine can open `Z:\sys\fs\cgroup\…\memory.current`.** This is the one
  unproven link in the chain, and it is why the launch-time figure exists: if Wine refuses that path,
  the gates still read `ceiling − used_at_launch` (the whole ceiling, essentially), and the start
  line says so in the same breath (`LARP_MEMORY_USED_MB: memory.current could not be read`). That is a
  weaker fix than this lane intends but still not the host's 20 GB — and a capped run's line would
  name it, so the next reader knows which arm they got instead of inferring it.
* **That the gates fire where the dig wants them to.** The arithmetic says a scope at its cap puts
  `ram_idle_ms` at 2 s and `host_ram_ok()` false; the proof is a capped run's copy count and its
  `cgroup_memory_current` peak, which needs a run this lane may not take. The conditions for that run:
  launch under `systemd-run --user --scope -p MemoryMax=4G`, read `memory gates:` first, and the
  falsifier is a line reading `cgroup limit unknown`.
* **That the ceiling cannot change mid-run.** `LARP_MEMORY_LIMIT_MB` is read once (a launch fact): a
  scope whose `MemoryMax` is adjusted while the run is live keeps the ceiling it started with. The
  used figure, which is what moves in practice, is re-read every second; the ceiling is not, and this
  is the one staleness the change accepts.
* **Whether the 1 s refresh is worth its 20.7 µs.** The alternative — reading `memory.current` on
  every call — is 1,000 reads a second under load; the cache makes the gate's own cost lost beside the
  `GlobalMemoryStatusEx` call it already made per submission. Nothing here measured the run's cost of
  either, and the gates' decisions are 2–10 s grains, so this is a judgement, not a measurement.
