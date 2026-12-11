# Work register — 2026-12-11 (the stutter, and everything the scouts produced)

One ordered list of everything open tonight, each row naming its evidence, its artefact and its status,
so nothing lives only in a session log or in someone's head. **Status** is one of `done`, `running`,
`queued` (ready to start), `blocked` (needs an owner decision) or `parked` (deliberately not now).
Everything here is derived from measurements taken 2026-12-11 under `docs/knowledge-base/logs/`; the runs
themselves are in `run-performance-tracker.md` and their records in `performance.jsonl`.

## The stutter — where it stands

**Four independent read-path fixes and the travel area barely moved** (priority, libdeflate, mimalloc,
the mip cache — the last being the one that did help it, in the sustained window). The layer can read less, decompress faster and be scheduled fairly; the tail does not care. What
the floor *is* made of, measured tonight: the title asleep on its own timers and uploading in bursts, and
memory — 14–18 GB of swap, a 25 GB title on 31 GB. Nothing left in this register that code can move.

Measured tonight, in order: the travel stall is the layer's dstorage read path, not the submit path
(`run-stutter-instr-1`); the pool is not the cap (`run-stutter-workers16`); the read-size "arm" was void
— the launcher already defaulted staging to 128 (`run-stutter-staging128`); a read is 33 KB and 4.36 ms
timed, with the disk 40× faster on an idle box (`run-stutter-phases`); the workers are blocked in I/O at
4 % CPU with ten cores idle (`run-stutter-cpu2`); the dump on a second SSD is worth +78 % on the median
and the class is unchanged (`run-stutter-sda`).

So the wall is I/O the workers cannot get at, and the register below is about giving them a fairer share
of it and about asking for less of it.

## Register

| # | item | kind | evidence | artefact | status |
|---|---|---|---|---|---|
| 1 | **Pool priority `NORMAL`** (was `BELOW_NORMAL`), switch `LARP_DSTORAGE_PRIORITY`, printed on the pool start line | code, merged | VODKA's #185 + our 4 %-CPU/`D`-state runs | `baaec588`, `larp.exe` `59a037fd…` | **done**: `stutter-prio` — read path 43 % faster (1,718 vs 3,002 µs), `D` 26→17 %, 1,488 vs 977 reads/s; **frames flat** |
| 2 | **The `below` control** of #1 | run | #1's fps result is not clean — the route differed (20 vs 12 samples) | `LARP_DSTORAGE_PRIORITY=below` | **parked**: the latency/`D`/throughput columns are route-insensitive and all favour `normal`; a control buys only the fps column, which a hand-driven route cannot hold constant |
| 3 | **Diskstats during a burst** — is sda saturated or partly idle? | measurement | `stutter-prio` caught sda at **7,461 reads/s, 345 MB/s** in a burst: the device is not saturated at 1–3 k reads/s | `~/.hermes/cache/scratch/ioprobe.py` (per-second `busy` needs interval arithmetic — its 393 % rows are a bug) | **done for the burst class**; keep the sampler on every future drive |
| 3b | **The pool-idle stall class** — 4.1 fps with the pool at 0.07 occupancy, 208 reads/s, 240 % of one core; swap storms in the same window (`swapin` 4,093/s, `majflt` 7,269/s) | measurement, new | `stutter-prio` 21:57:05 and 21:57:10 | needs an instrument that is not dstorage: GPU waits, the title's own CPU, page faults | **queued**, and it is the class that would survive every dstorage fix |
| 3c | **The copy storm** — the floor's seconds carry **2,400–3,000 fed-heap copies a frame (32 MB)**, against ~900–1,500 in healthy seconds; the same in all three logs of the night. Coalescing does merge them (4,613 segments → 104 blocks), so this is the title *uploading*, not a bug in our batching | measurement | `stutter-prio`/`-sda`/`-cpu2` heapfeed lines joined to the frame lines | no new instrument needed; the line already exists | **recorded**: it is the same streaming event as the read path, seen from the other side, and no layer change removes the volume — serving it faster (the lanes now running) or asking for less (row 12) is what is left |
| 4 | **Four-class queue priority** (real-time preserved; console weights 1000/100/10/1) | cherry-pick, hand port | upstream `f9d8aee`; our base clamps to three classes | `crates/larp-hle/src/modules/dstorage.rs` | **done**: `56ddf359` (ported, with our instrumentation intact); gate `larp-hle` 356/0/8, `larp-gpu` 637/0/34 |
| 5a | **The libdeflate A/B** — `LARP_INFLATE=zlib` against the default, same binary, same route, back to back; the INFO line proves the arm and the `inflate` row gives the answer | run | `stutter-allin` cannot attribute it: share fell 32→25 % while absolute inflate per read rose (551→677 µs), which is a different scene, not a faster decompressor | switch only, no build | **done**: libdeflate is 34 % cheaper per inflated read yet the run read worse at every percentile; default moved to zlib-rs, libdeflate behind `LARP_INFLATE=libdeflate` (`docs/knowledge-base/logs/2026-12-12-ab-inflate.md`) |
| 5b | **The mimalloc A/B** — `bin/larp-2026-12-12-allin.exe` (mimalloc) against `bin/larp-2026-12-11-allin-system.exe`, same route; the arm is a build fact, so prove it with the binaries' strings and run them back to back | run | both binaries exist and are proven by content | no build | **done**: the system heap reads better at every percentile below the max (median 24.6 against 21.4) at equal memory; `default = []` now, mimalloc behind `--features mimalloc` (`docs/knowledge-base/logs/2026-12-12-ab-mimalloc.md`) |
| 5 | **libdeflate for zlib whole-buffer inflate**, behind `LARP_INFLATE` | code, new crate | VODKA `larp-deflate`; our `inflate` is 25–32 % of the timed wall | new `crates/larp-deflate` + `third-party/libdeflate-1.27` (536 KB, MIT) + `dstorage.rs` call site | **done**: `75e4099d`; libdeflate 1.27 vendored (MIT, 544 KB with COPYING and provenance), host tests 4/0 prove both inflaters agree byte for byte |
| 6 | **mimalloc as the process allocator** | dependency | VODKA `apps/larp/src/main.rs`; ~35 KB allocated per read, ~1,000 reads/s | `apps/larp/src/main.rs` + `Cargo.toml` | **done, default reversed**: `5a94f96b` landed it on by default; the A/B then read worse with it, so `default = []` and `--features mimalloc` is the arm |
| 7 | **Store stops before the drive fills** (free-space guard) | cherry-pick, applies clean | upstream `0f50bf7`; our drive is 76 % full and the store appends blindly | `dstorage/store.rs` | **done**: `51f26af3` (bridge: upstream's `Option<u64>` free space vs our `u64::MAX`) |
| 8 | **Allocators affine to their thread** | cherry-pick, applies clean | upstream `1a0ed80`; our runs show 237 `allocators::open` a frame | `crates/larp-gpu/src/allocators.rs` | **done**: `51f26af3` (bridge: upstream's `Option<u64>` free space vs our `u64::MAX`) |
| 9 | **`IDStorageFile` retention across queued reads** (lifetime bug) | cherry-pick, hand port | upstream `45a1509` | `dstorage.rs` | **done**: `edb0b57a` — a read outliving the title's handle now completes; the file's refcount is read by three tests |
| 10 | **A panicking request fails instead of taking its worker** | cherry-pick, hand port | upstream `4c51d53` | `dstorage.rs` | **done**: `2bb885d7` — both guards (execute and landing) fail the request, free the lane, write `WORKER_PANICKED` |
| 11 | **Read range checked before its size is allocated** | cherry-pick | upstream `9344c6e` | `dstorage.rs` | **done**: `2983973f` — one `metadata()` per plain read, outside `read_into`, so the phases' read µs no longer include it (noted) |
| 12 | **Store ceiling / `LARP_KEPT_MIPS_MB=1024`** — the first arm that attacks read *volume* | run | store at 512 MiB evicting 10–41 mips a frame | switch only, no build | **done, kept**: cache +65 %, evictions ≈0, reads −15 %; the sustained window is the best of the four runs (median 27.9, max 34.3) — the 7.4 dip was world entry. Now the launcher default (`~/.config/larp/linux.env`) |
| 13 | **Instrument follow-ups I/J/K** — start-line wiring untested, `each_report`'s call site unpinned, `Level`'s kept/bytes still swappable | code | round-2 verifier (`run-dirs/fleet/2026-12-11-verifier-findings.md`) | `run-dirs/fleet/queue-2026-12-11-instrument-followups.md` | **done**: `1c17dbb2`, `3a709324`, `55da5a5e`, `ddc3654d` — the start line is now pinned to the tick and to the title's request, the seam is private to its module (the hung shape no longer compiles), `Level`'s two figures are two types; the four cosmetic slips corrected |
| 14 | **`small_send`'s seven parts read in anger** — the car burst's 905 ms is attributable now, never yet read | run | `run-stutter-instr-1` | merged `lane/small-send-parts` | queued, rides any drive with `LARP_STALL_S=1` |
| 15 | **Swap off the game disk** — 13–17 GB of swap on `sdd` beside root, during every run | system, **owner decision** | `run-stutter-cpu2`/`sda` swap figures | `swapon`/`fstab` | blocked on the owner |
| 16 | **Reclaim the 209 GB original dump on `sdd`** once Misiats proves out over a few runs | housekeeping, **owner decision** | `run-stutter-sda` (+78 % median from the copy) | `/home/manse/A.Projects/GTA6-Emulation/GTA6.Xbox…` | blocked on the owner |
| 17 | **AMD cherry-picks from `larp-amd`** (view heap size, 64-lane compute translation, BVH atomic UAV fences) | scout, correctness | `larp-amd` `6b5c936`, 223 commits of its own | tracker's upstream-watch row | parked: correctness on the 7900 XTX, not the I/O wall |
| 18 | **Warm pipeline manifest** (startup, not stutter) | scout | VODKA v0.5.5, upstream `c2f2cc1` | — | parked |

## Order I would run them

1. **#1 + #2 + #3 in one session** — the priority arm and its control, with the disk sampler attached to
   both. If the priority fix holds, it is the cheapest win of the whole night and it also tells us whether
   the `D`-state share moves.
2. **#4, #7, #8, #9, #10, #11** as one cherry-pick lane, smallest first, each gated separately — all are
   upstream-tested against the same base, and two apply to our tree clean.
3. **#5 then #6** — the two VODKA leads, each its own lane and its own drive, because they change
   different halves of the same cost (inflate CPU, allocator time).
4. **#12** — the volume arm, once the above are in and the numbers are quiet enough to see it.
5. **#13, #14** ride along with whatever drive is next; **#15, #16** are the owner's; **#17, #18** are
   parked until the I/O wall is behind us.

## What would make this register wrong

- If #1's start line says `below`, or the workers' `NI` is unchanged from the old arm, the priority
  mechanism is disproved and #2 becomes a formality — then #4 (queue classes) is the next lever, not #5.
- If #3 shows sda at ~100 % busy through every burst, then #5–#8 buy nothing and the answer is #12 and
  #15/#16 (less I/O, more devices), not faster code.
- If the floor disappears on the Misiats copy in the next two runs, #1–#3 are measuring a solved problem
  and the register collapses to the cherry-picks.
