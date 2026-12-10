# Session 2026-12-08/10 — twelve imports, five lanes, five runs, and the base policy

Close of a long session that began on the rebased larp tree (`645cc19` + our delta) and ended with
the policy settled, thirteen imports (fourteen commits), six lanes merged, five measurement runs, and F3's
long-run gate passed. No base move: the owner's rule, recorded in `2026-12-08-upstream-take.md`, the
tip review and both skills, is **cherry-pick only**. The numbers behind it: our delta is 80 files /
4,098 insertions, only 4 of the last 30 upstream commits were wanted, 11 of 14 candidates applied
clean, and a base move re-applies the whole delta and re-verifies every feature in it. The issue
scan added the decisive argument — our two measured symptoms (stutter, VRAM plateau) have *open*
upstream PRs, so a rebase would buy instruments, not fixes. Drift is the cost, and it showed:
`3db0348` was unreachable and `b2d5415` needed a hand port.

## Imports (thirteen, all on master, each through its own lane and verifier)

| commit | what | gate |
|---|---|---|
| `6e1c82a` | fence references for held waits/signals (the set's only use-after-free) | gpu lib suite |
| `c5afd02` | a sampler record in a heap of views becomes the null view | gpu lib suite |
| `e94d3ce` | packed index-buffer sizing scans all block records — a **guard**: DECODE addresses records 0–2047, so the under-copy was unreachable | gpu lib suite |
| `9adc437` | saturating input-element running offset | gpu lib suite |
| `b53f699` | atomic placement-budget reservation (fork; 3 lines + race tests) | gpu lib suite |
| `7e48417` | the seqlock test's flake — *taken because it was the gate's only failure* | test-only |
| `9b3d8db` | a reciprocal that feeds a quantiser is rounded (SSR 4x4 squares) | `larp-shader` 52 lib |
| `43620b3` | flight-claimed triggers/IJKL no longer fall back to mouse/stick | `larp-hle` 315 |
| `be97eb5` | tile maps go behind the copies already sent (sparse path) | sparse pair, identical |
| `b2d5415` | `LARP_EVEN_PACING=1` — **ported, then found inert here** (see below) | gpu lib suite |
| `4385d73` | gfx10 decode: operandless VOP1 lengths, VOP3 CMPX destination | shader 2 decode (host) |
| `88c323f`+`5c926aa` | descriptor slots stop pinning textures released at a frame reset | gpu lib suite |
| `e33e369` | descriptor stage-table sweep incremental, outside the submit lock | gpu lib suite |

Measured and deliberately **not** merged: `447b9cb` (Wine never answers the seek-penalty ioctl —
probe: `ERROR_NOT_SUPPORTED` on a file, a directory and `C:\windows\win.ini`) and `3db0348` (our
`copy_into_block` never resolves a host layout; the bug does not exist here).

## Lanes and verifiers

Six lanes, each one worktree/branch, no cargo in the lane, a fresh verifier after the gate. Every
verifier returned PASS WITH NOTES, and their notes changed the work in four places worth recording:

- the even-pacing port's `held = hr == S_OK` let a *poll* landing on a tick anchor a begin **ahead**
  by up to one interval — fixed (`held = even && hr == S_OK`) with a test;
- the same port's `max(asked, took)` and slept subtraction provably never lengthen a wait — the
  anti-catch-up property is the saturating difference, and the comments now say so;
- the slot walk's three adaptations are right, and two are **stronger than the fork** (`Stripes::at`
  is the only correct lane mapping; `host::retire` repairs a real hazard the fork's own-thread drop
  carried because the idle gate is global);
- the stage sweep's safety rests on `Order`/live-list serials, not the submit lock, and the sweep's
  *cadence* moved too (it can now be inline on the submitting thread).

Compile catches the gates made: the pacing guard's name collided with the D3D12 `schedule` export
(`E0428`/`E0603`, fixed as `schedule_guard`); the lane's standalone harness had hidden it.

## Runs

| run | result |
|---|---|
| `u4-rebaseline` (anchor, earlier) | 27.8 ms / 36.0 fps, 0 over 60 ms, worst 286 |
| `cardtimes-polls` | the origin is **polled** (1 poll a frame, ~0 ms) and the flip is the blocking wait — `LARP_EVEN_PACING` cannot act on this title; A/B cancelled |
| `alias-share-on` | 9h18m, VRAM peak **14,632 MB of ~15,000 (97.5%)**, flat; median 16.7 (locked cutscene/TV band; gameplay at 3k+ draws 31.0 ms, 5k+ 33.6, 7k+ 35.9) |
| `alias-share-off` | 1h44m control: VRAM **16,800 MB of 16,368 (102.6%)**, over budget |
| `slots-respawn` | the slot walk fired twice: `slots=20 … textures=2`, `slots=30 … textures=3`, `not_counted_made=0` |
| `f3-long-run` | 4h17m: 1,379 in-world samples, 28.2 ms / 35.5 fps; first 20 min median 28.9 / p99 38.3 / longest 43.2, last 20 min **25.6 / 29.4 / 31.1**; VRAM flat 13.15 of 15.15 GB; RSS plateaued ~7.3 GB; no faults, no refusals. Ended on an X11 error, not the layer |

The alias pair is the result of the session: two default-stack sessions over budget, the sharing
session under it for nine hours. `LARP_ALIAS_SHARE=1` is now a local default in
`~/.config/larp/linux.env` and a recorded launcher-default candidate.

## The two X11 shapes (harness, not layer)

1. **Paused session, display sleep**: connector hotplug on wake → KWin reconfigures → Wine unmaps a
   window that no longer exists → Xlib's fatal `BadWindow`, exit 0. `launch-run.sh` now wraps the
   launcher in `systemd-inhibit` (idle, sleep, lid switch).
2. **F3, `BadRRCrtc`** on `RRGetCrtcInfo`: a display-configuration change with no idle sleep; the
   inhibitor does not cover a CRTC change. Long runs must keep the output configuration stable.

Both are written up in `logs/2026-12-09-note-paused-display-death.md`.

## Scans (read-only, reports beside the older upstream checks)

`report-scan-fork-remainder.md` (174 unjudged fork commits; the two TAKEs above came from it),
`report-scan-upstream-issues.md` (our stutter's twin is #3003, open, no fix; the VRAM lead was
#4196/#4053, now measured; streaming's structural causes are #3692/#3691 with open PRs), and
`report-scan-switches.md` (the releases page's AMD switch list has no source in either tree beyond
what we carry; `LARP_LOOP_EXIT`/`LARP_JOIN_EDGES` are documentation only).

## Corrections made along the way

- the tip review's file counts were wrong for four commits (the lanes measured the real ones);
- the slot lane said "F10 Quality->Native": the F10 menu has no such row — the quality entry is
  `graphics_preset` (`performance`/`restore`), and native/quality is the launcher's `scale`, inert
  with `upscaler=off`;
- two doc-test breakages of my own making (`--tests` and the inhibitor's option names as bare
  flags), both fixed;
- a fabricated commit hash in one run record, superseded with the real one the same minute.

## Pending / next

- Upstream fixes for both measured symptoms are **open PRs**, not commits: #4010/#4413 (warm-cache
  PSO waits) and #3635/#3629 (streaming). Watch, do not port.
- Conditional candidates not taken: `a832093` (placed-view logging), `58a733c` (only if we set
  `lod_scale`), `fdfe2bd`'s blobs half (only after a build-side crash), `4cca8375` (a controls
  decision — it would put IJKL on the classic preset), `LARP_DSP_REVERB`.
- The slot walk's 2 s scan of every view heap is a hitch risk on large heaps; if a 2 s cadence
  shows up in play, that is the walk before anything else.
- Staging descriptors are debug-only, so the stage sweep is judged by time, memory and faults —
  a diagnostics build would be needed to read its counters.

## Gates at close

`scripts/tests/test_larp_run.py` OK; all nine `tests/test_docs_*.py` OK; `check_no_game_data.py` OK
on the tree; `./play.sh --self-test` ok; `cargo check -p larp` clean; `larp-shader` 52 lib + 2
decode (host); `larp-hle` 315 under Wine with `DISPLAY` set; `larp-gpu` **452 passed / 0 failed /
33 ignored** under the vkd3d-proton prefix. Master is clean and pushed; the release binary is
`59272aab…`, which carries the stage sweep (F3 ran on it).

No `claude/` file applies — this tree's knowledge base is `docs/` and `docs/knowledge-base/`; the
two pages that carry this session are `2026-12-08-upstream-tip-review.md` and the tracker.
