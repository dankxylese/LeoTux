# Session — the stutter instrument programme, and what it proved (2026-12-11 → 12-12)

One long session, from `/resume` on the morning's tree to a measured answer about the stutter. This log is
the narrative; the **checklist** is `work-register-2026-12-11.md`, the **runs** are in
`run-performance-tracker.md` and `performance.jsonl`, and each lane and arm has its own record under
`logs/2026-12-1*.md`.

## Where it started

`/resume` found master `25fcf679`, four lanes prepared and unstarted, and the stutter described as two
classes: a car-entry burst inside the submit path and a travel class "15 fps until stable" outside it. The
instruments were the suspicion and the priorities were unknown.

## What was built (all merged, all gated)

| lane / commit | what it made visible |
|---|---|
| `lane/texsend-parts2` (+ the gate fix `5aaf8f83`) | `mips` and `preludes` split into six release-visible parts; the gate's own 1 µs chain inversion fixed by charging a part and its ancestors from one clock read |
| `lane/alloc-timing` | `cardcalls`: `allocators::open`, `list.Reset`, `Close`, `ExecuteCommandLists` counted, slow calls and the longest named |
| `lane/mips-store-line` | the mip store's kept/dropped figures on a release line, and the "no ceiling yet" distinction |
| `lane/s3-release` | `LARP_STORE_STATS`: queue depth, busy workers, read MB/s per worker |
| `lane/phase-split` | the read path's per-phase cost (read, inflate, unpack, write, store, land) in a **release** build |
| `lane/cpu-split` | worker CPU against the wall, and the process against one core |
| `lane/worker-priority` | `LARP_DSTORAGE_PRIORITY`, default `normal` — the pool was running a step below the title |
| `lane/small-send-parts` | `small_send` split into seven parts (take, copies, retire, readback, heap, tiles, signal) |
| `lane/upstream-cherrypicks` | four queue classes with real-time preserved (`56ddf359`), the store's free-space guard, allocator thread-affinity |
| `lane/cherrypicks-2` | read range validated before its allocation, `IDStorageFile` retained, a panicking request fails instead of killing its worker |
| `lane/libdeflate` | libdeflate 1.27 vendored (MIT) behind `LARP_INFLATE`, host tests proving both inflaters agree byte for byte |
| `lane/mimalloc` | mimalloc behind a cargo feature, both arms buildable |
| `lane/instrument-followups` | the start line pinned to its tick, the hung `for`-head shape made uncompilable, `Level`'s figures made unswappable |

Twenty-four lane commits plus the merges; the Wine gate ends at **`larp-hle` 367 / 0 / 8**, **`larp-gpu`
639 / 0 / 34**, **`larp-deflate` 4 / 0** on the host.

## What was measured (19 runs recorded today)

The arc, in order: the submit path is 5–40 ms of the frame (`instr-1`); the pool is not the cap
(`workers16`); the read-size "arm" was void because the launcher already forced 128 MiB
(`staging128`); a read is 33 KB and 4.36 ms timed while the disk does 15,079 reads/s at 66 µs
(`phases`); the workers are blocked in I/O at 4 % CPU with ten cores idle (`cpu2`); the dump on a second
SSD is worth **+78 % on the median** (`sda`); the pool at `normal` priority reads 43 % faster and the
frames do not move (`prio`); every fix at once holds the best ceiling of the night and the floor unchanged
(`allin`); libdeflate is 34 % cheaper per inflated read and the run is worse (`ab-inflate-*`); mimalloc is
7 % cheaper per read and the run is worse (`ab-mimalloc-*`); twice the mip cache cuts reads 15 % and
**delivers the best sustained window of the night** (`store-mips1024`, median 27.9, max 34.3); and the
entry burst **repeats per entry** as one long `ExecuteCommandLists` (`entry-twice`).

## Decisions taken, with the reason

- **`LARP_DSTORAGE_PRIORITY=normal` is the default** — the pool was unfairly scheduled; the read path is
  43 % faster and the change costs nothing.
- **zlib-rs is the default inflater**, libdeflate opt-in — the same-binary A/B read worse with libdeflate
  at every percentile, and the library is only 19 % faster on equal data.
- **The system heap is the default**, mimalloc behind `--features mimalloc` — the A/B read better at every
  percentile below the maximum at equal memory.
- **`LARP_KEPT_MIPS_MB=1024` is the launcher default** (`~/.config/larp/linux.env`) — the one arm with a
  sustained-window win; the entry/sustained split had to be made before it could be seen.
- **The launcher's staging default (128 MiB) is not the layer's (32)** — found by the new start line; it
  voided one arm and is now documented.

## What the layer cannot fix (the session's main result)

Four independent read-path fixes — priority, decompression, allocator, cache — all made the read path
cheaper and none moved the tail. What the floor is made of, by measurement: the title asleep on its own
timers (`Sleep(1000)`/`Sleep(16)`, `cardzones` "a submission not yet sent"), the title uploading ~32 MB in
bursts, and memory (14–18 GB of swap, a ~25 GB title on 31 GB). The remaining stutter is **one 0.1–2 s
`ExecuteCommandLists` per entry to a new area**, proven on re-entry not to be first-use work.

## Open, in the register

Row 17 (`larp-amd`'s AMD correctness commits, parked), rows 15/16 (swap placement; the 209 GB original
dump, both the owner's), and the one code idea left — splitting the entry's large submission so its spike
spreads across frames, which first needs the list identified (the `small_send`/`texture_send` parts are
already in the log for that).

## Repo hygiene found while saving

- **`LeoTux/AGENTS.md` is inherited from the old tree and points at a knowledge base that is not here**:
  it names `STANDARDS.md`, a `claude/` topic tree, a cycle-phases directory under the old tree's
  docs/planning, a `knowledge-base/permanent/` phase file and a tests README — none of which exist in this
  repository (see the check below). A fresh session following it is misdirected. The fix is a rewrite
  against what this tree has (`docs/knowledge-base/`, the build rules, `linux/`, the docs tests); it needs
  the owner because it is a protected instruction file.
- `tests/test_docs_repo_paths.py` read only `git ls-files`, so it failed whenever a page named a page
  written in the same change — fixed in `b3cf2a2b` to include untracked-but-present files. That was the
  "flaky" docs failure, twice.
- The phase-split and CPU lanes carry their own records; the two A/Bs and the store/entry runs do too.
  Nothing from this session lives only in chat.

## Gates run at save time

Tree clean, `master` in sync at `71e9b470`. The eleven Python suites (ten docs/invariant files plus the
harness's `test_larp_run.py`) all pass. The Rust gates that matter were run at each merge: `larp-hle`
367/0/8 and `larp-gpu` 639/0/34 under the vkd3d-proton prefix, `larp-deflate` 4/0 on the host. No code is
uncommitted, so no diff review or fresh-context subagent was required for this save.
