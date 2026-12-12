# Session 2026-12-10 — the instrument batch, eleven imports, and two save scares

A fleet session on the larp base (master `032f0e15` → `e50fd858`): 12 lanes, three read-only digs, two
upstream scouts, 11 merges, one play session, and the first A/B of the merge batch. No game files, no
keys. Written at close; the gates at the end are measured on `e50fd858`.

## The shape

Three waves of subagents, each lane in its own worktree with tests first, `cargo check` only, a fresh
verifier after the gate, and the orchestrator's Wine suite measured centrally (the only run of a
Windows test binary). The digs and scouts were read-only and wrote reports outside the tree.

## Merged (11 lanes)

| lane | what | gate |
|---|---|---|
| up-wineprotect | upstream `14f5212c`: under Wine, `protect()` no longer makes committed non-view memory read-only (a stack, a freed heap) — a crash class on our exact stack; adds `protect_views` | 452+4, RED measured (8 blocks vs 4) |
| up-shadowchain | upstream `549b0dfc` + `cdaa2a7` + `db1f46b` + `1af474ed` in ancestry order: cached published spans, per-copy `whole_at` instead of a global map, a relay's reference only for bytes that reached title memory, retirement outside `BUFFERS.write()`, a carded copy registered before its entry is published | 452+18; six tests ours to kill the real bug mutations |
| up-slotsbatch | upstream `0605797f`: batches `slots_showing` per drain, dedupes upload retirement; retirement ordering proved unchanged | 452+6 |
| up-tail | upstream `e0697eb` + `14bd1de`: `LARP_ALIAS_SHARE` takes true/on/yes; the alias-share fringe workaround and the RADV compute-ring-timeout rows; `share_pool`'s threshold and word/budget precedence as a tested `Rule` | master+5 |
| s3-counters | re-ports `Phase::Land` and "oldest unstarted" from the old base, adds READ_BYTES + MB/s-per-worker to the dstorage report | 315+3 (larp-hle) |
| i3-pagemap | closed as a measured negative (docs only) | — |
| i1-safecopy | 23 tests (read-only source, overlap, fault mid-copy, kernel fallback, each row through the pure `fit`); the split in a normal build behind `LARP_SAFECOPY_SPLIT`; the faulted re-read counted once | 452+23 |
| i2-nullskip | the fail-closed null-skip family: three portable guards + the loop breaker as a pure module, wired into the loader's existing vectored handler; Rip containment before the read; same-base slot reuse via a CAS pair; crash-path counters; a debug invariant "every skip is inside an image" | 79 host tests |
| i4f-feedcheck | the fed heap's read oracle at INFO in a release build (`LARP_FEED_CHECK`, sampled, `LARP_FEED_DROP` as its negative control, an accounting identity); the `take()` zeros-poisoning fixed (an unread page is never equal) | 452+21 |
| i4b-undeclared | the undeclared-write sweep (`LARP_UNDECLARED`): whole card copies compared with the declared ranges subtracted, a UAV barrier between the sweep and the declared compare, counts not rates, per-stretch refusal | 542+13 |
| i4c-readcost | a frame's copies by key (`LARP_READ_COST`), conserved against the frame line's own copies MB; the reader whose bytes were all copied whole is named at zero | 542+7 |

Plus two docs commits of mine: the flags allowlist (`--tests`, `--all-targets`, `--user`, `--no-legend`)
and the i4f line-vs-code drift.

## The digs (read-only, reports in `run-dirs/fleet/`)

- **I4 re-derived** (`2026-12-10-i4-instruments-dig.md`): the old fault book / epoch verifier are
  diagnostics-only or debug-level here, so none could print in a recorded run; the refresh epochs died
  with the model change. Four residual silent-wrongness classes argued from code; three instruments
  specified and then built (the two above and the read-cost line). The fourth (a descriptor silently
  reading null) stays a candidate.
- **I3 negative** (`i3-pagemap-findings.md`): the "~20 ms/GB" was the old tree's storm regime; the
  refresh path that reaches `GetWriteWatch` is <= 0.2 ms a frame over 9,410 in-world frame lines in 22
  runs. Reopening rule written before the run that would price the one residual.
- **S3** (`2026-12-10-s3-streaming-dig.md`): inside the prologue cut's hot windows the dstorage path
  is the limit (10 workers saturated, 141,889 requests / 10,120 MB in 35 s, queue 514 deep), not the
  title's request order; the store cannot help (zlib-only requests dominate). The cheapest next probe
  is the READ_BYTES line now in the tree plus a WORKERS=10 vs 24 pair.

## The scouts (reports in `upstream-checks/`)

`report-delta-2026-12-10-larp.md`: 215 commits scanned (4cca837..b99238c; main has since moved to
`14bd1de`), 52 relevant, 14 ranked; the four pulled and the two tail commits are above. Watched PRs:
#4010 closed unmerged; #4413 excludes Wine, so `LARP_PIPELINE_WAIT_MS` remains the only lever for the
PSO wait class; #3635/#3629 merged and not ported.

`report-delta-2026-12-10-larp-amd.md`: the fork is frozen at `6b5c936`, has not rebased onto larpcity,
and nothing became newly applicable; its one live catch is the `a3c5441` premise (the "2 s at target"
window release the fork reverted after a placed-buffer use-after-free) — our tree still runs it, but
the right fix is upstream's ordering set, which landed here. **Correction to an earlier reading:** the
box is a Radeon RX 7800 XT (Navi 32, `1002:747e`, 16 GB), so the scout's "our exact card" for the
RADV compute-ring-timeout row was right, and that row (and `b0d219e6`'s >=14 GiB threshold) applies
here; an earlier note calling the card a 7900 XTX was wrong.

## Runs

- `play-2026-12-10-evening` — launched by me with the launcher defaults, which was a mistake: no
  `LARP_HOME`, so the title started from scratch in `~/.local/share/larp`. It ended after 8 minutes on
  an X11 `BadRRCrtc` (a connector/CRTC change made KWin reconfigure outputs and Wine's RandR query on
  a gone CRTC exits the process) — not a layer fault. 93 frame lines, 3 in-world samples.
- `play-2026-12-10-restored` — relaunched with the session's own home and prefix; the owner's save
  loaded, 76 in-world samples, median 37.1 ms at 6,850-6,900 draws, clean exit at 20:29 ("window
  closed"). This is the first run carrying the eleven merges.
- `ab-a-premerge` (A/B arm A) — the pre-merge binary (`032f0e15`, sha `613da357`), same save: 31
  in-world samples. Arm B (the merged binary, sha `6519a464`) is **pending**: synthetic input is
  blocked by the desktop's permission prompt, and the arm sat at the menu until stopped.

Performance note from the two sessions: in-world **preparing** is median 10.4 ms in the merged
session against 6.0 in F3, but the pre-merge arm shows preparing rising with draws too (8.5 ms at 6k),
so the scene is part of it; the A/B's band table is the arbiter and is not yet complete.

## Decisions

- **I2's guards stay off by default.** No null fault has been observed on this base; a wrong skip
  hides a real one. A run that shows one arms the family.
- **All three instruments are off by default.** Each is a diagnostic switch with its own printed line;
  a run arms one at a time.
- **I3 closed negative**, with the reopening rule written before its run.
- **The 2 s window release stays as upstream has it**; the ordering set reduces the class, the fork's
  revert is not taken.
- **The owner's queue is recorded** (`queue-2026-12-10-post-batch.md`): the bounds/panic trio, the
  descriptor-lifetime pair, the duplicate-pipeline and bytecode fixes, the controls rebind (owner's
  call, taken), then the run-gated streamed geometry / AMD root signatures / sibling-recorder stall,
  and `card_dirty` only after a clean long run.
- **The session's home is pinned in the launcher harness.** Saves live under `LARP_HOME/data/<title
  id>/saves`, not in the Wine prefix; `launch-run.sh` now exports the session's home and prefix so a
  run cannot silently start from scratch. The owner's saves were restored into the default location
  too, with a backup of the fresh slot, and a copy sits at `~/title-saves`.
- **`linux/build.sh` has a false dependency check** (`cargo-xwin` as a subcommand, which this box does
  not have, while the AGENTS.md recipe builds fine): noted, not fixed.

## Gates at close (master `e50fd858`)

`larp-gpu` lib **549 passed / 0 failed / 34 ignored** under the vkd3d-proton prefix; `larp-core` **79**;
`larp-hle` **318 / 0 / 8**; `cargo check -p larp` clean; all nine `tests/test_docs_*.py`, the no-game-data
check, `scripts/tests/test_larp_run.py` and `./play.sh --self-test` OK.

## Night — the instrument runs, the stutter hunt, and the pad (master `3f6495ed`)

After the batch merged, the owner's queue of run arms was executed, and the runs exposed one real bug in
each of two places the instruments were built to watch.

- **Instruments live.** `run-instruments-live` (release, feed check + undeclared + read cost): the feed
  oracle's identity reconciled on all 49 reports and the read-cost line held `within 1%`. The oracle's
  146-474 differing ranges per report were **benign** (the dig's verdict): the expectation lags the CPU
  until the title's own cache write-back, which is the only announcement class for "elsewhere in the
  heap" and which the host does not model as a cache; the console GPU is behind the same flush. The
  instrument's own held/late falsifier cannot see a not-yet-made announcement. The undeclared sweep
  never had a subject in that scene (no carded copy received a declared write). `run-feed-control`
  (flip) kept 0 announcements — a void control; `run-feed-control-writeback` fired (kept 2) and the
  differing count jumped to 20,485-21,922, proving the oracle's sensitivity. `run-askonce-diag` settled
  I3: `submission: one asking: 0.0 ms; none` — the ask-once path made zero calls, so I3 is closed at
  zero. The diag table also showed the host VM path at 13,269 calls / 23.9 ms per frame in that scene.
- **The stutter.** A/B at the same save (`stutter-hunt-2` pre-coalesce vs `ab-coalesce-on`): copies per
  frame fell from a median **4,901** to **1** (p90 7,038 -> 148) at the same peak MB, and the worst
  stalls from 3 s to 1 s — the coalescing works, the class remains. The stall notes then named the
  stages: `between submissions (of 0 lists)` for ~1 s with `dstorage` workers holding guards (the
  title waiting on its reads), and, in the plain release build with only `LARP_STALL_S=1`
  (`stutter-still`), **4,431.9 ms inside `submit: texture_send`** at the moment the owner entered a
  car, GPU idle, no pipeline waits. Wine's memory-map lock is out: `500 calls, 0.84 ms a frame; 0 took
  10 ms or more`.
- **The pad.** The title showed "Controller Disconnected" while the pad stayed lit and the kernel saw
  no USB event: the reader's quiet path (500 ms without a report) set the pad's state to `None`, and
  `fill_states_at` omits silent pads, so the gameinput slot went `connected = false`. Fixed: a quiet
  pad now reports `PadState::neutral()` under the same id, the empty DS4 adapter still reports `None`
  (no phantom pad), and a rumble asked during the silence is carried. Two DSHid fixes came with it: one
  failed read retries six times over 1.15 s before dropping (the owner's three drops in a minute were
  transient reads; the device path reopened 1.1/5.3/3.3 s later), and `read_timed_out` accepts only 258.
  Confirmed by the owner on the pad.

Gates at this close: `larp-gpu` **586/0/34**, `larp-hle` **328/0/8**, `larp-core` 79, `cargo check -p
larp` clean, docs/no-game-data/self-test green. Master `3f6495ed` (eleven merges + the docs fixes).

## Pending

1. **`texture_send` split: merged** (`lane/texsend-split`, master `7a72b7a3`, `larp-gpu` 602/0/34).
   The send's six parts (`mips`, `take`, `drain`, `due`, `flips`, `linger`) plus the computed `/ other`
   glue are printed per frame under `LARP_CARD_TIMES`, and with only `LARP_STALL_S=1` the stall line
   names the part and the whole send: `in 'submit: texture_send / drain' for 4400.0 ms, texture_send
   4431.9 ms in all of it`. The counts line says what that send made (textures, upload buffers,
   driver-padded MB, slots). Next: the car entry of frame 3496 on `larp-2026-12-11-texsplit.exe`
   (`a9f24744`) with both switches — the run that names where the 4.4 s is.
2. **S3 on a playable binary**: promote queue depth, workers busy and read MB/s to a release line, then
   the workers 10-vs-24 arm (the diagnostics build is unusable as a play experience: 64 MB of log and
   multi-second frames at the menu).
3. **Six run arms** still queued, each needing the owner's green light: read cost A/B, undeclared sweep
   in a scene with declared writes, the two dstorage arms, the slot-walk re-run.
4. **Queue waves A-C** from `queue-2026-12-10-post-batch.md`.

## Lane HEADs (the batch)

`up-slotsbatch 64a184b5 · up-wineprotect fda51293 · s3-counters f62e8c90 · i3-pagemap 3bf524f3 ·
up-shadowchain d0e5ad46 · up-tail 477b308f · i2-nullskip 55988583 · i1-safecopy 067472fa ·
i4f-feedcheck 59958633 · i4b-undeclared dca3b71f · i4c-readcost 640ed8cb`

## Lane HEADs (the night)

`up-heapcoalesce 18f9b75e · pad-reconnect-retry 80197f58 · stutter-holders 8faf57f4 ·
pad-silent-neutral db3e49ed`
