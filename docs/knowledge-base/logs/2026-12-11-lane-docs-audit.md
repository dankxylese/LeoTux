# Lane docs-audit — the stale documentation brought up to the tree

Branch `lane/docs-audit`, worktree `worktrees/docs-audit`, from `master` `25fcf679`. Documentation
only: no code, crate, script or `performance.jsonl` change in any commit. The authority for every
edit was the tree — the audit (`run-dirs/fleet/2026-12-11-stale-docs-audit.md`) was itself checked
against `ac69dbf4` and drifts; where it was wrong or unverifiable the edit was not applied and the
reason is below.

`25fcf679` is three docs commits past `ac69dbf4` (`c7bfae48`, `5f358eac`, `25fcf679`), and those had
already applied ranks 1, 9, 10, 11, 12, 13, 15 partly, and 2-7 partly. Every one of those was
re-verified here rather than assumed; what was still wrong is what this lane fixed.

## Commits

| commit | what |
|---|---|
| `4c8501d7` | `docs`: README — the cherry-pick count, 435.5 ms, the car burst's 4.4 s |
| `2516d08f` | `docs(knowledge-base)`: the 2026-12-11 table carries the columns its legend defines |
| `5b1d47f5` | `docs(knowledge-base)`: TODO — closed instruments, the seen keys, every re-grepped line |
| `79ec6d67` | `docs`: the stall watcher's row, the map mouse family, the switches our launcher sets |
| `8f538711` | `docs(releases)`: name only the switches this tree has |
| `02b4cc44` | `docs(knowledge-base)`: three over-long TODO lines re-wrapped (cosmetic) |

`TODO.md` is the orchestrator's file; this lane's brief delegates its entries for this pass, which is
why the TODO edits are here and not in an integration commit.

## Edits, and the evidence each was verified against

| file:line | edit | evidence in the tree |
|---|---|---|
| `README.md:6-10` | the delta is "`645cc19` plus ~25 upstream cherry-picks, nine in the 2026-12-10/11 batch alone", with the policy pointing at TODO and the batch's record at the handoff | `TODO.md:136-146` (the 2026-12-10 import list); `logs/2026-12-10-instruments-and-imports.md:13-30` (eleven *lanes*, eight of them upstream commits); `logs/2026-12-11-stutter-handoff.md:14-18` (`60cf468e`) |
| `README.md:23` | worst frame 436 → **435.5 ms** (the sample and interval counts were already right) | `performance.jsonl` `f3-long-run`: `worst_frame_ms = 435.5`, `samples_over_ms.count = 0`, `intervals_over_ms.count = 0` |
| `README.md:29-30` | car burst: "`texture_send`'s parts, 0.1–0.5 s each, with one 4.4 s burst"; **"a mip-store trim" removed** | handoff `:46-53` (`stutter-still` 4,431.9 ms inside `submit: texture_send`; `texsplit-car` `mips` 100–530 ms, `preludes` 333, one `small_send` 167) and `:63-66` (the dig: `mips` is **not** the store trim) |
| `run-performance-tracker.md:83-101` | the 2026-12-11 table gains `Worst ms`, `>60 S/I`, `Draws`, `prep · copies · GPU`; the two prose lines under it replaced | every `Worst` and `>60 S/I` from the ten records (`worst_frame_ms`; `samples_over_ms.count` / `intervals_over_ms.count` = 3/3, 12/12, 7/7, 26/26, 8/9, 2/2, 3/3, 3/3, 4/4, 7/7). `Draws` and the split have **no field** in the record (`scripts/larp_run.py` does not parse them; the page says so at `:39-41`), so they are em dashes with a note |
| `TODO.md:29-39` (N2) | header now "F7, F11 and F12 seen in runs, F8's panel not"; "Three of the four"; every line reference re-grepped | `gameinput.rs:451-459` (F8/F9 panel, key call 458), `:466` (`generation_key`), `:480-481` (recorder), `:2091` (`mod key_tests`); `settings.rs:993`; `menu.rs:27`; `vehicle.rs:139`, `:159`; `settings/menu.rs:484-491` (F11's live path) |
| `TODO.md:47-50` (N5) | `settings.rs:201-221` (`env()` at `:225`), the word tests at `:591-623` | `settings.rs:201` (`fn parse`), `:225`, `:591`/`:617` (first and last of the six word tests); `run.sh:226,250` unchanged and still resolve |
| `TODO.md:51-61` (N6) | `settings.rs:993` / `:1011` / `:1045-1049` / `:1062`, `gameinput.rs:2120-2183`, `menu.rs:27`/`:1077`/`:1223`, `3-Play-SeriesX-KBM.bat:56` | each grepped: `next_frame_generation` `:993`, `frame_generation_key` `:1011`, the ask `:1049`, the F7 print `:1062`; the test `f7_is_taken_and_f8_and_f9_step_the_panel` `:2120`; `menu.rs:1077` the vehicle row, `:1223` the footer; the banner `:56` |
| `TODO.md:94-99` (I3) | "closed at zero": `run-askonce-diag` (2026-12-10 21:41, worst frame 3.59 s) read `ask_once` at 0 calls | the record `worst_frame_ms = 3585.2`; `run-performance-tracker.md`'s row "`ask_once` 0 calls (I3 closed at zero)"; handoff `:59` |
| `TODO.md:101-110` (I4) | names the runs: `run-instruments-live` for the three readings, `run-feed-control-writeback` as the control; the undeclared sweep named as the one still unread | both records exist with those verdicts; handoff `:55-59` |
| `TODO.md:299-302` (A7) | worker count **10**, not 12, with where it comes from | `linux/run.sh:179-181` (`nproc*2/3`, clamped 4..16), `:209` (export); `environment-variables.md:152` says 10 on this 16-thread box |
| `TODO.md:341-348` (S2) | `make.rs:154-191` → `pipeline/blobs.rs:180-190` (the one `stat`) + `pipeline/make.rs:204-240`; `make.rs:331-363` → `pipeline/make.rs:145` and `:492-505` | `pipeline/blobs.rs:185` (`metadata(...).is_ok_and(...)`), `pipeline/make.rs:145` (`fn make`), `:204` (`warm_or_make` call), `:492-505` (`warm_or_make`, the `host()` arm) |
| `environment-variables.md:113-115` | new rows `LARP_MAP_DRAG_SENS`, `LARP_MAP_DRAG_INVERT`, `LARP_MAP_WHEEL_INVERT` beside `LARP_MAP_MOUSE` | `mapmouse.rs:16-17` (the doc comment), `:93-95` (2.5, clamped 0.05..50), `:147-148` (the two inverts), `:150-156`, `:497` (the ratio) |
| `environment-variables.md:134` | new row `LARP_SUBRENDER_WORKERS` | `apps/larp/src/subrender.rs:1-2`, `:52` (`BUILT = 5`), `:623-637` (`asked`: 5 keeps it, the table's range else a warning) |
| `environment-variables.md:156` | new row `LARP_DSTORAGE_CACHE_GB` (256 in the layer, 64 from our launcher) | `dstorage/store.rs:62` (`DEFAULT_CAP_GB = 256`), `:173-177` (value × 1 GiB), `:182` (read once), `:465` (the full line); `linux/run.sh:211` |
| `environment-variables.md:157` | new row `LARP_STALL_S` — the threshold, the three-times cadence, and the stall line's holder/stage fields | `stall.rs:11` (module doc), `:313-323` (`after_s`, `parse_stall_s` 20); the stage word `host.rs:1862-1871`; the lock word `stall.rs:821` |
| `environment-variables.md:167` | new row `LARP_ONE_QUEUE` | `queues.rs:90-104` (`for_kind`'s `one()`, the parse is exactly `"1"`, the start line) |
| `troubleshooting-and-crashes.md:118` | beside the 30 s watchdog: `LARP_STALL_S` and the stall line's state/stage/holder, `LARP_STALL_STACKS=each` or seconds | the observed line in `texsplit-car.stdout` (frame 26408: `preparing a submission (of 1 lists) … in 'submit: texture_send / mips'`); `stall.rs:326-375` (the three stack modes), `:700-720` |
| `releases.md:10,17` | the AMD channel names only `LARP_NO_LIVE_QUADS` and `LARP_EVEN_PACING`; a line says the other four are not in this tree | `grep` of `apps/`+`crates/`: `LARP_HEAP_FIRST_LANE`, `LARP_COMPILER_GUARD`, `LARP_ANTILAG2`, `LARP_LOOP_EXIT` — no hit; `LARP_NO_LIVE_QUADS` in `larp-shader`/`larp-gpu`, `LARP_EVEN_PACING` in `larp-gpu/src/frame.rs` |

## Audit items not applied, or corrected

- **Rank 7 (I1's split) — not applied; the audit's premise is false.** It says `run-instruments-live`
  "is that run" and that the split's reading is in `run-dirs/fleet/stutter-holders-findings.md`.
  `run-dirs/leotux-645cc19/env-run-instruments-live.txt` sets three switches (`LARP_FEED_CHECK`,
  `LARP_UNDECLARED`, `LARP_READ_COST`) and not `LARP_SAFECOPY_SPLIT`; no run's environment in
  `run-dirs/` sets it (the string appears only inside binaries and in findings docs), and
  `run-dirs/fleet/i1-safecopy-findings.md:36` says the in-place share is "unmeasured in every"
  recorded run. `TODO.md`'s I1 line ("which no recorded run has yet") is therefore **true** and was
  left as written.
- **Rank 3's count — corrected from 11 to nine.** The nine commit names in the audit are the nine
  upstream commits of the 2026-12-10/11 batch; "eleven" is the number of *lanes* that batch merged
  (`logs/2026-12-10-instruments-and-imports.md:13`), three of them ours. Both README and TODO now
  say nine.
- **Rank 5's replacement citation — corrected.** The audit names `settings.rs:1036` /
  `firstperson.rs` as F11's print site; `settings.rs:1036` is a comment about the repaint, and
  `firstperson.rs` is the title hook. F11's live path is `settings/menu.rs:484-491` and its printed
  line comes from `menu::change`'s `println!` at `settings/menu.rs:913`. The record cites those.
- **Rank 2's prose was wrong on its own terms.** The two lines under the table said "samples over
  60 ms were **zero** in every run whose record carries the field"; the ten records carry 3, 12, 7,
  26, 8, 2, 3, 3, 4 and 7 of them. Replaced by the note that says what the columns are and why two
  are em dashes.
- **Ranks 1, 9, 10, 11, 12, 13 already applied** in `c7bfae48`/`5f358eac`; each verified and left
  (rank 1 tightened to 435.5, its record's exact figure).
- **`docs/linux.md:114` needs no edit** — it already says 88,527 queued, 2,687 loaded, 86,027
  skipped, 23.6 s, and `TODO.md:341-348` carries the same figures.
- **`docs/environment-variables.md:71` needs no edit** — it already says measured, the origin polled
  one poll a frame, the gate closed; `TODO.md:197-198` and the tracker's `cardtimes-polls` row agree.
- **`LARP_WHEEL_SENS` and the `LARP_RECORD_*` family** (audit §d) were left out: the brief named the
  switches a reader needs and these were not among them. They still have no row.
- **AGENTS.md was not edited.** The three owner-approved edits (rank 3's delta, rank 4's `/resume`
  step 4, rank 17's caches) were refused by the runtime's protected-file guard — the write to
  `AGENTS.md` was denied, not by me choosing to skip it. Proposed text, for the owner to apply:

  > `:41-46` — "This tree is larp plus our work only. The runtime is larpcity/larp `645cc19`
  > (`origin/main`, 2026-12-08); this tree was moved to it on that day, with our delta re-applied on
  > top. Since then ~25 upstream commits have been cherry-picked onto that base — nine in the
  > 2026-12-10/11 batch alone — and the policy is cherry-picks, never a base move (TODO.md's base
  > policy, and the batch's record in `docs/knowledge-base/logs/2026-12-11-stutter-handoff.md`)."

  > `:115` — "Read the live queues `../run-dirs/fleet/queue-*.md`
  > (`queue-2026-12-11-stutter.md`, `queue-2026-12-10-post-batch.md`) and restore every active lane's
  > branch, worktree and uncommitted diff rather than guessing from a branch name.
  > `../run-dirs/review-queue/queue.md` is the pre-rebase VICTORY queue: record only, not live work."

  > `:139` — "The caches are **outside** the prefix on this harness: `~/.cache/larp`, or
  > `$LARP_HOME/cache` (`linux/common.sh:77-81`), exported by `linux/run.sh:193` as
  > `LARP_CACHE_DIR`; `play.log` and the prefix sit under the data dir (`~/.local/share/larp`, or
  > `$LARP_HOME`, `linux/common.sh:76-79,101`). `LARP_HOME` and `LARP_CACHE_DIR` are the movers."

## Gates

Run from the worktree root at close; all green, verbatim in the hand-back:

```
for t in tests/test_docs_*.py tests/test_check_no_game_data.py; do python3 -I "$t"; done
python3 -I scripts/check_no_game_data.py
python3 scripts/tests/test_larp_run.py
./play.sh --self-test
```

No run was launched, no Windows test binary was run, no game data is in any commit
(`scripts/check_no_game_data.py` clean).

## Still the owner's

- AGENTS.md's three edits (above) need a write this lane is not permitted to make.
- `LARP_WHEEL_SENS` and the twelve `LARP_RECORD_*` names still have no row, against
  `docs/README.md:11`'s "every `LARP_*` switch".
- The ten 2026-12-11 rows' `Draws` and `prep · copies · GPU` stay em dashes until someone computes
  them from the logs as the page's legend defines them; a fresh parse here did not reproduce the
  page's own figures for `f3-long-run` (4,550 draws / 6.0 ms preparing against the page's 5,375 /
  5.0), so no number was invented.
