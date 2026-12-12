# Handoff — the stutter, and everything around it (2026-12-11, master `ac69dbf4`)

Written at the end of a night session. **Read this in full before touching the stutter.** It carries the
state, the evidence with figures, what is proven versus what is hypothesis, and the four lanes prepared
for you (`run-dirs/fleet/queue-2026-12-11-stutter.md`, worktrees already created).

## Where the tree is

Master `ac69dbf4` = `3367705b` (the night's record) + the `texture_send` split merge + its docs.
Gates: `larp-gpu` **602 / 0 / 34**, `larp-hle` **328 / 0 / 8**, `larp-core` 79, `cargo check -p larp`
clean, docs/no-game-data/self-test green. Published tree: `github.com/dankxylese/LeoTux`, pushed,
history never rewritten. Base policy unchanged: larp `645cc19` + delta, cherry-picks only.

Merged in this session (all verified, all gated): upstream `14f5212c` (Wine `protect_views`),
the shadow chain `549b0dfc`/`cdaa2a7`/`db1f46b`/`1af474ed`, `0605797f` (slot batching), `e0697eb`
(alias-share words) + `14bd1de` (docs), `60cf468e` (**coalescing**, `LARP_HEAP_COALESCE`), the
instruments I1–I4 (§TODO), the pad retry, the pad quiet-neutral fix, the stutter-holders instruments,
and the `texture_send` split. Older detail: `2026-12-10-instruments-and-imports.md`.

## The problem, as the owner lives it

After world entry the game balances at **30–35 fps** at the owner's save. Three stutter shapes remain:

1. **Car entry** — the first big burst: a freeze of 1–4.4 s, then recovery.
2. **Travelling to a new area** — hard stutter, **drops to 15 fps and stays there until it stabilises**.
3. **Standing still at spawn** — occasional 2–3 large stutters without moving (seen once, not
   recreated on demand).

The pad used to show "Controller Disconnected" while lit — **fixed** (see below); the pad itself also
drops off the USB bus (10 times on 2026-12-10, one with `-71` EPROTO on re-enumeration) — that is a
cable/port/controller issue, not the layer.

## The evidence, with figures

Runs are in `run-dirs/leotux-645cc19/` and the tracker (`docs/knowledge-base/performance.jsonl`,
page `run-performance-tracker.md`). Every run below is the owner's save unless said otherwise.

- `stutter-hunt-2` (release 53e9e05d, `LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STACKS=2..240`): **10
  in-world stalls, 1–3 s**; fed-heap copies **median 4,901/frame** (max 13,975, 28.6 MB/frame); the
  per-thread dump at the load stall showed the pipeline workers in `fs::read` and the title in
  `title_sleep`.
- `ab-coalesce-on` (the A/B, coalescing ON, same save): copies **median 1/frame** (p90 148), **4
  in-world stalls, all ~1 s**, worst 1.5 s. So the coalescing cut the copy count ~5,000× and the worst
  stalls by half; the class remains. `vmcalls`: 500 calls, 0.84 ms/frame, none ≥ 10 ms — **Wine's
  memory-map lock is out**.
- `stutter-still` (release, only `LARP_STALL_S=1`): **6 stalls**; one **4,431.9 ms inside `submit:
  texture_send`** at a car entry, GPU idle; the rest `between submissions (of 0 lists)` with dstorage
  workers holding guards.
- `texsplit-car` (release a9f24744, the split, `LARP_STALL_S=1 LARP_CARD_TIMES=1`): the car burst is
  **`texture_send / mips` 100–530 ms** (six windows), **`preludes` 333 ms**, one **`small_send` 167 ms**;
  medians are 0.08 / 0.02 ms, so these are bursts. The travel slowdown shows **898 ms frames with
  `preparing` 215.8 ms but only 37.8 ms in all submit stages over two frames** — i.e. that class is
  mostly *outside* the submit path (title waiting), which matches the `of 0 lists` stalls.

The first instrument runs (`run-instruments-live`, `run-feed-control-writeback`, `run-askonce-diag`)
closed the instrument questions: the feed oracle's 146–474 differing ranges are **benign** (the
expectation lags the CPU until the title's cache write-back; the host does not model a cache), the
`write-back` control proved the oracle sensitive (2 kept → 20,485–21,922 differing), the undeclared
sweep had no subject in that scene, and `ask_once` made **zero** calls (I3 closed at zero).

## What the dig proved (2026-12-11-mips-preludes-dig.md)

- `mips` (958 ms) is **not** the mip-store trim: with 5,099 MB used against a 13,832 MB target the
  free-space loop saturates to zero and could not iterate; the store's ceiling is 512 MiB and release
  trims at every keep. The part wraps op gather/record, `allocators::open` (**list.Reset**), Close +
  ExecuteCommandLists on the raw host queue, retire, and per-slot `descriptor::remake`. Slot arithmetic
  bounds the remakes at ≤ ~1/5 of the time; the rest is **a blocking host call**. The log names the
  shape: `queue ... held by thread 576 "title: submits" for 958 ms` with `of 1 lists` — a drain of one
  held part.
- `preludes` (872 ms) is **not** `run_deferred` (that is `steps`): it is the per-list tail of 35 lists
  (repeat / sync_list / prelude / layers_before / layouts_submitted) plus `copyback::behind`; the
  3-frame average leaves **one ~872 ms outlier** against ~1.8 ms per list — host-call-shaped.
- The store's kept/dropped figures are **unprintable in release** (`cfg(diagnostics)` + `debug!`), so
  no recorded run can say what it held.
- Suspects both stalls share: `allocators::open` handing out an allocator whose list may still be on
  the card (`allocators.rs:219-231` checks `recording` only — its module doc at :19-21 says more),
  then `list.Reset`; `Close`/`ExecuteCommandLists`; and for `preludes`, `layouts_submitted` over a huge
  list and `copyback::behind` (O(n²) dedupes).

## The lanes prepared (none started)

`run-dirs/fleet/queue-2026-12-11-stutter.md` has the full briefs; worktrees and branches are created
at `ac69dbf4`:

- `lane/texsend-parts2` — six more parts (`mips / trim|send|slots`, `preludes / lists|layouts|copyback`),
  `send_since` widened to any parent.
- `lane/alloc-timing` — time `allocators::open`/`list.Reset`, `Close`, `ExecuteCommandLists`, plus a
  ≥10 ms slow-call counter, printed under `LARP_CARD_TIMES`.
- `lane/mips-store-line` — the store's four computed figures to one release INFO line.
- `lane/s3-release` — queue depth, workers busy, read MB/s per worker promoted to a release line
  (`LARP_STORE_STATS=1`) so the travel class can be priced without the diagnostics build.

The run every lane feeds: release at master + L1/L2, `LARP_STALL_S=1 LARP_CARD_TIMES=1`, stand at
spawn, car entry, drive to the 15 fps area. Read the stall lines, the stage rows, the allocator
figures, the store line and (once L4) the S3 line.

## Cards on the table (proven vs hypothesis)

Proven: coalescing cut copies ~5,000× and the worst stalls to ~1 s; the car burst is inside the submit
path in `mips`/`preludes`; that time is a blocking host call, not trim, not remakes alone, not Wine's
mmap lock; the travel slowdown is mostly outside the submit stages; the pad's "disconnected" was the
quiet path reporting absence.

Hypothesis: that the blocking host call is `allocators::open`/`list.Reset` or `Close`; that the
preludes outlier is one list's `sync_list`/`prelude`; that the travel class is the dstorage path
saturated (the S3 dig's cut finding, never measured in gameplay).

## Operational facts to keep

- Saves: `LARP_HOME/data/7952987A/saves` in the session home; `launch-run.sh` now exports the session
  home and prefix, so runs do not start from scratch. Backups: `~/title-saves` and
  `…/0009000000000001.bak-20261210`.
- The diagnostics build is **not playable** (64 MB of log in 25 min, seconds-long frames at the menu):
  release-visible instruments only. Input injection (`xte`) is blocked by the desktop's permission
  prompt; the owner presses Continue.
- `linux/build.sh` refuses on this box (checks for a `cargo-xwin` subcommand that is not installed);
  the AGENTS.md xwin recipe builds. Not fixed.
- The A/B lesson: R1–R4 were heavy-instrument runs and were never the game's experience; the plain
  release is the only one that judges stutter.
- Endings: a display/CRTC change kills Wine (`BadRRCrtc`); the systemd-inhibit wrapper covers idle and
  suspend only. `taskkill /IM larp.exe` on the session's prefix is the clean stop for a scripted run.

## Next session, in order

1. Read this and the queue. 2. Run L1+L2 in parallel, verify, merge, rebuild. 3. One capture at the
owner's save: spawn, car, travel. 4. If the allocator counter names it, fix the allocator reuse
(the claim at `allocators.rs:219-231` vs the doc at :19-21 is the first thing to read). 5. L3/L4 land
on their own. 6. The doc audit's fixes (`run-dirs/fleet/2026-12-11-stale-docs-audit.md`) and the tracker
page are part of this close.

## The docs audit (2026-12-11), what was applied and what is proposed

The audit (`run-dirs/fleet/2026-12-11-stale-docs-audit.md`, 22 ranked edits) found real errors in this
close's own first draft. Applied in `c7bfae48` / `5f358eac`: the README status row now carries the
long run's true figures (0 samples over 60 ms, worst 436 ms, split 5.0 · 0.1 · 0.3 MB) instead of the
v1.1.8 run's; the opening paragraph says "cherry-picks on top of the base" rather than "a small delta";
the tracker's 2026-12-11 table gained the worst-frame figures and the zero-over-60 statement; TODO's
F11/F12 entry records `n2-keys`; TODO's I4 entry records the runs that read the instruments; the stale
`LARP_RT` mentions in TODO and the tracker are gone; `LARP_EVEN_PACING` says it was measured and the
gate closed; `docs/linux.md`'s pre-warm paragraph now says what S2 measured (88,527 queued, 2,687
loaded, 86,027 skipped, 23.6 s) instead of "~60,000 + ~23,500 compiled".

**Proposed but not applied (AGENTS.md is a protected instruction file; the edit needs the owner's
explicit approval):** `/resume` step 4 should read `run-dirs/fleet/queue-*.md` (the live queues) and
not `run-dirs/review-queue/queue.md`, which is the pre-rebase VICTORY queue; the caches line should say
`~/.cache/larp` (this harness) rather than `AppData/Local/larp` in the prefix; and the "five of our
patches" phrasing should name the cherry-pick policy. The audit's remaining line-drift rows in
`claude/` and `docs/releases.md`'s AMD switch list (upstream's own release notes) are left as found.
