# The launcher became the reference run, and the project directory was cut to what is used (2026-12-13)

Resumed from `2026-12-13-seventeen-lanes-and-the-cap.md` with two open questions from that handoff: the
launcher did not reproduce the best run, and the project directory held 142 GB of retired trees. Both are
closed. Master `fccb6756`, pushed.

## The launcher is the reference configuration (`e4270bc5` RED, `fccb6756` GREEN)

`tenlanes-1` — the best measured run (31.1 ms / 32.2 fps, p90 37.8, zero samples over 60 ms) — was
launched with five arms exported by hand in the shell: `LARP_DSTORAGE_WORKERS=4`,
`LARP_DSTORAGE_PRIORITY=below`, `LARP_KEPT_MIPS_MB=2048`, `LARP_DSTORAGE_COALESCE=1`,
`LARP_TEX_DEDUPE=1`. The launcher's own defaults were the layer's (10 workers via `run.sh`, `normal`
priority, the card-derived 128–512 MiB mip cache, both switches off), so a start from `play.sh` was a
different configuration from the run the README calls best, in three levers that moved the numbers.

- `play.sh` gains `workers`, `priority`, `mips`, `coalesce`, `dedupe` — validated, in the menu (16–20),
  in `--show`, and composed into the environment. `auto` on the first three exports nothing, so
  `run.sh`'s worker count, the layer's `normal` and the card-derived ceiling stand; coalesce and dedupe
  take `0`/`1`. A priority word other than `below`/`normal` is **refused** rather than let into an arm
  the layer would silently read as `normal`.
- Test-first, as the work protocol asks: the self-test assertions were committed alone with the
  measured RED — **18 of its checks failed** (five defaults absent from `--print`, each `--set` of the
  five keys exiting 2 as an unknown setting, no `--show` lines, and a `play.conf` carrying `workers=99`
  or `priority=highest` loading with exit 0). Green after the implementation: **104 ok / 0 failed**.
- `~/.config/larp/linux.env`'s `LARP_KEPT_MIPS_MB` moved 1024 → 2048 so a direct `linux/run.sh` launch
  matches too. `common.sh`'s `larp_load_config` keeps caller-provided `LARP_*` over the env file
  (checked in the shell: an exported 2048 survives sourcing a file that says 1024), so the launcher's
  export is what a run gets either way.
- Docs corrected in the same commit, because they had the old story: `docs/environment-variables.md`
  (five rows), `README.md`'s status, the tracker's `store-mips1024` (superseded) and `tenlanes-1` (now
  the default) rows, and — with the owner in the loop — `AGENTS.md`'s switch table and launcher trap,
  which said the launcher sets only workers and staging.

`./play.sh --print` now composes exactly `tenlanes-1`'s switch set, apart from the run harness's
instruments (which stay the harness's: `LARP_STALL_S`, `LARP_CARD_TIMES`, `LARP_STORE_STATS`,
`LARP_AUDIO_DEADLINE`).

## The project directory: 142 GB → 52 GB, and only what is read

`NOTES.md` at the project root is the new map: the repo, the evidence, the caches, the gate's prefix,
and the three upstream clones. What went, and why:

| removed | size | why |
|---|---|---|
| 122 git worktrees under `LeoTux/worktrees/` | 51 GB | every one merged into master long ago; the **branches stay** in the repository, only build output went |
| `run-dirs/cnf-comparison/home/cache` | 12 GB | the 2026-12-08 comparison's pipeline/shader cache; the live `LARP_HOME` cache is `run-dirs/leotux-645cc19/home/cache`. Its **Wine prefix is kept** — `launch-run.sh` defaults `WINEPREFIX` to it |
| `run-dirs/leotux-645cc19/cold-u7` | 5.7 GB | a cold-cache run's store, finished |
| `.../home/cache/pipelines/blobs-6ce595769368cdbe` | 5.9 GB | a stale cache identity; the current one (`blobs-2ab804739faadbd8`) and both `created-*.bin` are kept |
| `leotux-check-target/` | 5.3 GB | a second, duplicate `CARGO_TARGET_DIR`; `LeoTux/target` is the one in use |
| `fork-reviews/` | 1.2 GB | the fork-divergence study; its conclusions are in `2026-12-06-rebase-to-larp.md` |
| the retired sideline's five Wine prefixes and build patches | 9.4 GB | nothing in this tree reads them |
| its working dirs, logs and the pre-larp runtime's cache | ~75 MB | nothing current reads them |
| `docs/`, `archive/`, the 12-11 cleanup files, three loose `.exe` | ~1 MB + 52 MB | the sideline's pages (three markdown files kept in `retired/`), retired patches, superseded notes; the `.exe` files moved to `run-dirs/leotux-645cc19/bin/` where the A/B binaries live |
| `larpcity-main/` | 835 MB | replaced by clean clones of all three upstreams: `larp/` (`462460c0`), `larp-amd/` (`3b762b7`), `vodka/` (`ad61e45`) — all heads moved since the tracker's last scout, recorded in `NOTES.md` |

Kept on purpose: `LeoTux/target` (31 GB — the build and the Wine gate's test binaries), the live
`LARP_HOME` (20 GB: the title's saves, the pipeline/dstorage/shader caches), `victory-proton/pfx`
(643 MB — the gate), `mesa-cache` (4 MB, `MESA_SHADER_CACHE_DIR`), `upstream-checks` (86 MB, cited by
`TODO.md`), `LeoTux-logs` (418 MB — one pre-larp trace, kept because the owner asked for the directory;
nothing reads it).

The stale queue `run-dirs/fleet/queue-2026-12-12-end-switches.md` gained a dated status block: rows 3
(512 mips — falsified), 4 (seek penalty — in the code), 7 and 8 (dedupe, coalesce — inert), 5
(swappiness — moot at 10 with swap 0) are answered, and only the staging and worker-count rows remain
unread.

## What could not be verified

- The launcher change is shell and docs only: the Wine gates (`larp-gpu` 720/0/35, `larp-hle` 402/0/8)
  were last run on the same code at `a03ab279` and no Rust file changed since; no gate was re-run and
  none is owed.
- No game run was attempted today. The composed command is `tenlanes-1`'s switch set, but nothing has
  been launched with it: the first run after this change is the proof that the launcher's defaults read
  back as the same configuration in the pool's start line and the mip store's line.

## The verifier's verdict: PASS WITH NOTES, five findings, all fixed in the verifier-fix commit

A fresh-context verifier read the diff, replayed the RED (`86 ok / 18 FAIL`, matching the commit) and
mutation-tested the GREEN (a default removed fails 3 checks, a widened validator fails its refusal,
a dropped export fails 2, a reworded `--show` line fails its own check), cross-checked every value
against the layer's parsers, and replayed a pre-change `play.conf` through the new defaults. Its
findings, all applied:

1. **`mips=auto` is not the layer's card-derived ceiling on this install** — auto exports nothing, and
   `~/.config/larp/linux.env` (which this change set to 2048) then decides. The `auto` wording in the
   header, `--show` and the environment table now says what happens: run.sh and its env file choose,
   and the 128–512 MiB applies only when neither sets it. The same caveat covers `workers=auto` and
   `priority=auto`.
2. **AGENTS.md attributed `LARP_DSTORAGE_STAGING_MB=128` to `play.sh`**, which never exports it; the
   sentence now splits: `play.sh` sets workers/priority/mips, `linux/run.sh` sets staging.
3. **"`auto` on any of them"** — coalesce and dedupe have no auto arm. Header and README now say
   "on workers, priority and mips", with 0/1 for the other two.
4. **"a run started from the launcher is the configuration this row measured"** overstated it: the
   row's configuration includes the uncapped scope and the instruments, which are the run harness's.
   README and tracker now say the launcher carries the five switches only.
5. **The mip timeline named the wrong file** — 1024 was `~/.config/larp/linux.env`'s value, not the
   launcher's (it had no mip setting before this change). The tracker row says so now.

## Pending game-run tests (approved by the owner 2026-12-13, run back to back)

- **`launcher-defaults-1`** — no build (binary `a03ab279`, launcher `ec2e655e` + the dedupe default).
  Green light: the owner, 2026-12-13 ("do the pending runs back to back"). Reads the pool start line
  (`4 workers … priority below`), the seek-handle arm, the mip line (`mb=2048`), the coalesce line and
  the dedupe line, against the launcher's own `--show`. Falsifier: any line disagrees.
- **`keep-world-load-1`** — switch only, same binary: `LARP_KEEP_WORLD_LOAD=1`. Reads the entry frame,
  the first in-world seconds and RSS/VRAM (≤256 kept pipelines), against `launcher-defaults-1`.
- **`audio-lock-1`** — switch only: `LARP_AUDIO_LOCK=1`. Reads `late`, the ring's blocks at a late
  take, and the crackle by ear, against `launcher-defaults-1`.

Outcomes are recorded below as each lands.

## The batch, as it ran (2026-12-13, 15:30 → 16:26)

Five runs, all on the launcher's own defaults with `dedupe=0`, uncapped, instruments on. Four records plus
the aborted first attempt; the tracker has the rows.

| run | median | p90 | >60 ms | worst | what it settled |
|---|---|---|---|---|---|
| `launcher-defaults-1` | 31.8 ms | 38.0 | 0 | 790.6 | the launcher's read-back (4 workers, below, seek-handle, `mb=2048`, coalesce on, no dedupe, `memory.max=max`); cut at 12 min 36 s by a stale timer — the unit-name collision, fixed |
| `launcher-defaults-2` | 43.6 ms | 47.9 | 0 | 506.3 | the dense area is card-bound: **one pixel program (4a399c41…) is 15.5 ms of the frame**, the next 0.95; per draw 5.0 µs vs the best run's 5.4 |
| `keep-world-load-1` | 34.6 ms | 37.1 | 0 | 950.3 | **entry 187.3 ms against 506.3**, 136 of 256 kept, RSS peak lower not higher — and the entry readings in this batch disagree about manifest warmth, which is S20 |
| `audio-lock-1` | 37.2 ms | 46.7 | 0 | 376.0 | **arm void**: `VirtualLock` refused 401 MB of the 403 MB heap; `late` 4/window, ring still 23 of 23 (S23) |
| `transfer-queue-1` | 32.1 ms | 39.0 | 0 | 133.2 | **negative on its gate**: copies unchanged at 0.20 ms, so the copy queue is not what this scene waits behind |

Two process faults of my own, both fixed the same way: a stale `timed-run.sh` from the first attempt slept
out its full window and stopped a later run with the same unit name (twice — the second time mid-mission,
which read as a crash). `timed-run.sh` now puts its pid in the unit name and proves the unit's invocation id
before stopping; the guard fired correctly on its next opportunity.

## Wave 1 of the scout lanes (16:36 → 18:20): four lanes, ten verifier rounds

Four implementation lanes, each with a fresh-context verifier that sent work back until the findings were
cosmetic — and three of the four rounds found something a run would have paid for:

| lane | commits | what the verifier caught | gate |
|---|---|---|---|
| `s1-dstorage-length` (S1, `3771517c` #6267) | 4 | the record claimed the test's seam would catch a *second* length ask; it catches a *replaced* call site, not an added one | `larp-hle` **403 / 0 / 8** |
| `s20-warm-identity` (S20, the manifest list) | 7 | a `dead_code` warning on every real build (`DESCRIPTION_INPUTS` read only from tests), and the play.sh scan missing an `export` outside `compose()` | five cargo arms, 0 warnings |
| `s24-pass-name` (S24, the dense-pass instrument) | 8 | a full mark list left the pipeline key in place, so the next draw filed its counts under the previous pipeline — silently wrong numbers in exactly the dense lists the line exists for; and the recording test re-implemented the rule instead of driving it | `larp-gpu` **727 / 0 / 35** after the fix below |
| `s13-cbv-slot` (S13, the CBV sentinel) | 7 | `cbv_slot` unpinned (reverting it left the suite green), sites 2/3 unexercised, then a **sixth** and a **seventh** unguarded raw path, and a false "never refused" bound; the implementer found one of its own: a narrow read whose guard split the block and emitted loads into the pre-split one | `larp-shader` 62 / 0 / 4 host; four arms clean |

What the verifier loop was worth, measured: two defects that would have shipped (the stale-key tally, the
unpinned `cbv_slot`), two real gaps closed as a result (the sixth and seventh raw sites), one module the
writer would have refused (the split narrow read), and a build warning no lane gate could see.

**The gate caught one more that no lane could run.** With all four merged, `larp-gpu`'s suite read
**726 passed / 1 failed**: `a_rectangle_pipeline_is_named_by_the_type_it_was_made_with`. `topology_type`
matched `pipeline/host.rs`'s own `RECTANGLES = 19` / `QUADS = 32` while `draw.rs` — every drawing path —
uses 17 and 19, so a rectangle pipeline was printed as `type 17` and only quads were mapped: the exact
contradiction the round set out to remove. Fixed in `22476823` (draw's pair through `const` items — a cast
cannot sit in a match pattern, which was the first attempt's compile error), plus the now-unused local
`QUADS`. **Which pair a console PSO description carries is not settled by a test**; if 19/32 were right at
`host.rs:979` and 17/19 here, one is wrong — register row S26, and a run with rectangles and quads and the
geometry stage logged settles it.

Merged master at the close of wave 1: `22476823`. `larp-gpu` **727 / 0 / 35**, `larp-hle` **403 / 0 / 8**.
The lesson the batch leaves, in one line: a lane can compile a Windows test but cannot run it, so every
test a lane adds is a claim until the orchestrator's gate executes it — and the gate has now earned that
sentence twice in one afternoon.

## Wave 2 (18:13 → 19:0x): four more lanes, and the gate's third catch

| lane | commits | what the round changed | gate |
|---|---|---|---|
| `s2-alloc-unlock` (S2, `134918fa` #6276) | 7 | the Drop probe drove a hand copy; it now drives `place_locked`, the function `place(size)` calls, and both mutations die on it (guard across the release; retire moved below the bound) | `larp-gpu` in the merged suite |
| `s3-texheap-refuse` (S3, VMA `59734bb`/its #343 via `8a462bc6` #3700) | 5 | the vendored hunk verified byte-identical; a test-shim that cannot reach a release build; the record's "the tests would notice a constant change" was false and is replaced by an added case for the skip's one dangerous edge | 4/4 texheap |
| `s4-fence-init` (S4, `88394f66` #6123) | 4 | 68 of 70 added lines verbatim upstream; the guard census was wrong (two other `host()` sites, not one); the test's own limit now sits beside its assertion | 1 new test |
| `s23-audio-quota` (S23, ours) | 9 | `quota_plan` was never called by the lock path (two dead-code warnings on the lib arm); the once-raise regressed fail-open for a late block; `max` squeezed the ceiling to the floor; the success line did not say per-block growth was off | 5 new tests |

**The gate's third catch.** With everything merged, `a_hole_one_list_above_the_best_fit_is_still_placed`
failed under Wine (`left: 0, right: 65536`). The allocator was right: the shim frees the piece it places,
and the test's two adjacent freed holes **coalesce** into one 130 KiB block at offset 0, where a 65 KiB
request correctly lands. Fixed by keeping the middle of `[64 KiB, 8 KiB, 66 KiB]` allocated (mask `0b101`),
so the holes sit at 0 and 72 KiB; the coalescing rule is now in the test's doc comment and the lane record.

**Wave 2 close**: `larp-gpu` **734 passed / 0 failed / 35 ignored**, `larp-hle` **408 / 0 / 8**, master
`112d42f7`. Three gate catches in one afternoon, all of the same class — a test a lane can compile but
cannot run, believed until the orchestrator executes it.

## Wave 3 (18:56 → 19:4x): the RDNA 2, allocator and alias lanes

| lane | commits | what the round changed | gate |
|---|---|---|---|
| `s7-alias-share` (S7, `bd6d34c2` #6148) | 7 | the info line promised a threshold the override arm cannot print; the decision and its line were split so the tested helper is the one that answers | larp-gpu in the merged suite |
| `s5-rtas-barriers` (S5, `7ef5a17b` #5996) | 4 | 62 barrier lines byte-identical upstream; the record overclaimed what its test pins (the predicate, not the caller), and the barrier line is diagnostics-only | 750/0/35 merged |
| `s6-rdna2-isa` (S6, `d09d7bbb` #2095) | 8 | **both value-level pins were missing**: dropping the bit masks or lowering `calculateLOD` from undef coordinates left the suite green. Added `INST_BINOP` mask assertions and a callee-id lookup for the level query | host 66/0/4, eight arms 0 warnings |
| `s8-slab-lock` (S8, `8a16dd97` #6433) | 6 | every drop outside the mutex, one **positional** window closed (a fallible step there reds 11 tests), `reserve` takes the guard, `DropProbe` counts instead of aborting | six arms incl. `--release` |

**Wave 3 close**: `larp-gpu` **750 passed / 0 failed / 35 ignored**, `larp-hle` **408 / 0 / 8**, master
`6aef4683`. Two process lessons from the wave: `tests/test_docs_cli_flags.py` reads any double-dash word in a
page as one of this tree's flags (a quoted `git` option fails the loop), and four lanes gating in parallel
must write per-arm logs — one lane read another's output back from a shared `/tmp` name.

## Wave 4 (19:33 → 20:3x): the hold, the barrier merge, the preload seam, the small three

| lane | commits | what the round changed | gate |
|---|---|---|---|
| `s16-hold-guard` | 7 | the bound and the once-per-hold line stand; the line's claim was narrowed after the verifier showed a **lasting** (compute/bake) pipeline still waits in `wait_for`, so the stall moves rather than vanishing; the re-arm guards a state only the harness can produce | five arms 0 warnings |
| `s17-barrier-merge` | 8 | **FAIL, then fixed**: `access_covers` let a specific mask cover "any access", dropping any-access barriers in favour of weaker ones — 13 uncovered entries in a 1,946-drop walk; the fix leaves 0 in 1,272, and both the lane's walk and the verifier's independent model reproduce it | merged with a visual check owed |
| `s18-preload-kind` | 4 | the classification seam, and an honest negative: the arm cannot fire here because `keep_resident` keeps every compute pipeline; the env row now says so | four arms 0 warnings |
| `s21-small-three` | 5 | the pool split keyed on the queue's type, `mark_waiting` with its no-RED note, and `behind_copies` audited and skipped with six re-checked claims | four arms 0 warnings |

The wave also produced the batch's first real **merge conflict** (s16 and s18 on the same render-phases
line) — resolved by hand into a two-variant match carrying both counters, with s16's "byte-identical line"
claim corrected rather than left standing.

**Wave 4 close**: `larp-gpu` **771 passed / 0 failed / 35 ignored**, `larp-hle` **408 / 0 / 8**, master
`457fd8eb`. Over the four waves: sixteen lanes merged, ~34 verifier rounds, and the verifier loop caught
four classes of defect a green suite would have shipped — a stale-key tally, an unpinned `cbv_slot`, a
wildcard that covered specifics, and value-level assertions that only proved an absence.

