# Lane mem-split — the memory family was a 4 GiB cgroup cap

Branch `lane/mem-split`, worktree `worktrees/mem-split`, base master `d89d1aaa`. Four commits and
this record. Report: `run-dirs/fleet/2026-12-13-memory-split-dig.md` (outside the repository, as the
other digests are). Nothing was built, no test binary or launcher was run: a run was live throughout
and the orchestrator gates. The sampler and its Python tests were the only programs run.

## The correction, first

The brief's premise — "PSI 21 %, 8,607 majors/s, 4 GB swapped in a minute with 20 GB available at
swappiness 10, so the memory family is the biggest unexplained cost" — is **wrong about the cause,
and it was found in the live run's cgroup, not in the log.** Every run of the day was launched from a
Hermes background terminal, which puts the process in `hermes-worker-proc_<session>.scope` with
`memory.max = 4294967296`. In `ninelanes-1`: `memory.current 4294766592` (pinned at the cap),
`memory.swap.current 5733380096`, `memory.events max 773239`. The 4–6 GB of swap, the 8,600–14,490
major faults a second and the 21 % root PSI were the cap. `ninelanes-2`, relaunched under
`systemd-run --user --scope -p MemoryMax=infinity`, at the same 120 s on the same route and switches:
**0 swap, 0 major faults, 0.1 % PSI, 6,949 MiB RSS** (against `ninelanes-1`'s 3,765 MiB swap,
2,191 majors/s, 20.7 % PSI and 2,810 MiB RSS). At 419 s it is 7.5 GB RSS / 7.27 GB anon, and at
706 s **8.4 GB RSS / 8.14 GB anon**, still zero swap, zero major faults and zero PSI — 0 of 701 rows
with either.

So the resident need is real — ≈8.4 GB and rising, twice what the cap allowed — and the *thrash* was
the harness's. Two consequences are binding on the next reader:

1. **Any memory arm must be run uncapped**, and the run must prove it in its own first row
   (`cgroup_memory_max_bytes` empty, `cgroup_limited: false`). A mip ceiling or a staging change
   trialled inside 4 GiB measures the cap.
2. The correlation work is still worth having, and it is in the report §2 with numbers: under the cap
   the stops are the tail of a permanent reclaim loop, not a burst of one thing.

## What was measured (§1–§3 of the report)

- 24 stall lines in the three capped CSVs, which fold into 17 stops (3 load stops — one per run,
  frame < 400, no faults, no swap, no PSI — and 14 memory stops), each joined to the sampler row
  covering the second it ended in. 11 of 14 in a second with >1,000 major faults/s, 8 of 14 with root PSI ≥ 10 %, all 14 in a run
  whose swap was non-zero in 98–100 % of rows, 5 of 14 at a 100 %-reading game-data disk. But >1,000
  majors/s holds in 23–32 % of *all* seconds and PSI ≥ 10 in 1–4 %, so no column is a cause and PSI
  is the only specific marker. Correlations are weak (r = 0.18–0.61) and that is the finding: a stop
  is the tail of a state, not an event with a signature.
- Why it swapped at all: direct reclaim in 40–63 % of the capped rows while 15–20 GB of the box was
  free and `kswapd` at 0 (peak 316,726 pages/s of scanning at 21,656 MiB available); 0 such rows
  uncapped. The swapped pages are anon (RssAnon 96–97 % of RSS; RssFile 71 MiB) so swappiness had
  nothing to prefer; peak swap was 1.7× peak anon RSS; VmSize is 32× RSS (reservations, `VmData`
  8.1 GB of 117 GB); the growth is a step function on the title's loads (+281 MiB in the second the
  load took 37 k minor faults). The cap charges the page cache too, and the uncapped scope holds
  4.99 GB of it — which is why the capped runs re-read game data at 100 % disk.
- The report's §5 prices the arms (mip 1,024 and 0, staging 64, the 1.1 GB of host copies,
  `MADV_DONTNEED`/`PAGEOUT`, zram) with the uncapped precondition, what the sampler must show for
  each, and what each costs if wrong — and names two things the CSVs suggested that nobody had:
  the uncapped run's anon-growth measurement (the one thing that can still make the family real) and
  our own memory gates being blind to a cgroup (`host.rs:1091`, `available_physical_ram()` →
  `GlobalMemoryStatusEx().ullAvailPhys`, which fed `ram_idle_ms` 20 GB while the process was pinned).

## What was committed

| commit | what |
|---|---|
| `feat(scripts)` | `scripts/larp_mem_sample.py`: `cgroup_memory_max_bytes` / `_current_bytes` / `_swap_current_bytes` / `_events_max` every row unconditionally (0.116 ms a row, path re-resolved when it stops answering), the summary's `cgroup_path`, `cgroup_memory_max_bytes`, `cgroup_limited`, `peak_cgroup_*_mib`, `cgroup_memory_events_max(_climbed)` and `cgroup_read` (so an unread scope is never read as an unlimited one); `--smaps` (10 s by default) with `smaps_rss_bytes`, `smaps_pss_shmem_bytes` and `smaps_anon_huge_bytes` added to the split; `--top-mappings M` naming the M largest mappings by `Rss` once a minute into `<stem>.mappings.log` with `mappings_age_sec` in the row |
| `test(scripts)` | 16 new tests (54 in the file): the `0::` line and never a v1 one, `max` vs a cap of zero, the four figures from a fixture tree, an unlimited scope, an absent path, the cap in every row and the summary, an event counter that climbs, the mapping parse (perms `rw-p` — the bug the first draft had, `p` is private), the ranking, off-by-default with no stray file, once a minute, the flag resolution, a cap that stands after its scope stops answering, and a scope that was never read not being an unlimited one |
| `docs` | `docs/linux.md`, "Sampling memory pressure during a run": the cgroup columns first and why, the uncapped launch, `--smaps` and `--top-mappings` with their costs |
| *this commit* | the record |

## Verification

- `python3 scripts/tests/test_larp_mem_sample.py` — 54 tests, OK; `python3 scripts/tests/test_larp_run.py`
   — 66, OK. Neither touches this host's cgroup tree except through a fixture, and
  `write_procfs` writes no `cgroup` file unless a test asks for one.
- Cost measured on the live box, not claimed: `cgroup_sample` 0.116 ms over 2,000 calls,
  `cgroup_path` 0.026 ms once, `collect_sample` 0.40 ms on a small process, `mappings_sample` 1.15 ms
  for a whole `smaps` walk (once a minute when asked for). A real 6-sample capture against the
  gateway's own scope wrote the four columns and the summary's `cgroup_path` /
  `cgroup_limited: false` correctly.
- No Rust was built (a run is live and orchestration gates); none of this lane's changes are in Rust.

## What is left

1. **Run the arms uncapped**, one at a time, with the cgroup columns as the precondition. The order
   the prices suggest: the mip ceiling to 1,024 (1 GiB, with the store's drop rate as the falsifier),
   then the host copies (1.1 GB but a submit-path cost and a design step), and not the staging 64 MiB
   arm on its own.
2. **The uncapped run's anon growth over a full 2.5 h** — plateau means the family is closed;
   a slope means the *system* becomes the cap, and `--top-mappings 10` names the mapping.
3. **`compact_stall` / `compact_fail` / `thp_fault_fallback`** are in the `/proc/vmstat` the sampler
   already reads and would separate cap reclaim from high-order compaction in one row. Three
   counters, one line — deliberately not added here, because this lane's scope was the split, and
   the row's shape should not move for a guess.
4. **Make the layer's own memory gates cgroup-aware** (`host.rs:1091`): `avail = min(ullAvailPhys,
   memory.max − memory.current)`. Under a cap the layer could not see its own ceiling, which is the
   same blindness the sampler had until this lane.
5. **The load stop is not this family** and stays unexplained: 3–6 s at frame 196–382, 3.9–128 k
   minor faults/s, no majors, no swap, no PSI — in all four runs, capped and uncapped.
