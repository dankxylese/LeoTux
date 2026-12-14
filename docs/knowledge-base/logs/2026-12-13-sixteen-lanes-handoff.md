# Sixteen lanes, four waves, and the gate that caught what the lanes could not (2026-12-13, evening)

Handoff. Read this first; `2026-12-13-launcher-defaults-and-the-cleanup.md` is the same day's earlier
half (the launcher, the directory cut, the first five runs, and the wave-by-wave tables), and
`work-register-2026-12-13.md` is the checklist this closes. **Nothing here is a plan; all of it is in
`master` at `6a1889df`, pushed, with the gate green.**

## Where the tree stands

    master        6a1889df, remote in sync; worktrees 16 lanes + the main checkout, build output swept
    gate          larp-gpu 771 passed / 0 failed / 35 ignored
                  larp-hle 408 passed / 0 failed /  8 ignored
    fast suite    tests/test_*.py 11/11, scripts/tests/test_larp_run.py 66, play.sh --self-test ok,
                  check_no_game_data exit 0
    last run      tenlanes-1 (31.1 ms / 32.2 fps), and the 2026-12-13 batch's five runs (tracker)

The runtime is unchanged as a *base*: larpcity/larp `645cc19` plus our delta. What changed is that
sixteen upstream/fork picks from the 2026-12-13 scouts are now in it, each behind its own switch or
behaviour, merged with its verification chain intact.

## What merged, and the one line that matters for each

| lane | upstream | what a run reads |
|---|---|---|
| s1 dstorage-length | `3771517c` #6267 | `dstorage: read the source` µs a read (2,649 before, quiet floor 110-142 — **this re-opens C2**) |
| s2 alloc-unlock | `134918fa` #6276 | `preparing` holds 4.6 ms, opens-that-waited flat |
| s3 texheap-refuse | VMA `59734bb`/its #343 via `8a462bc6` #3700 | the entry frame's split, placement counts unchanged |
| s4 fence-init | `88394f66` #6123 | first-frame time not regressed, `host device:` once |
| s5 rtas-barriers | `7ef5a17b` #5996 | no device loss at entry; the barrier line is **diagnostics-only** |
| s6 rdna2-isa | `d09d7bbb` #2095 | a fixed viewpoint by eye; refusal count must not rise; **cache recompiles** |
| s7 alias-share | `bd6d34c2` #6148 | `alias pool: … threshold 16384 MB … on` (unset `LARP_ALIAS_SHARE`!), VRAM peak −1.5–2 GiB |
| s8 slab-lock | `8a16dd97` #6433 | `preparing`/`copies` medians, opens-that-waited |
| s13 cbv-slot | larp-amd `5414ec2` (CBV hunks) | cull instances non-zero, zero DRED page faults |
| s16 hold-guard | larp-amd `3b762b7` | the 180 s line **never appears** in a good run |
| s17 barrier-merge | larp-amd `5414ec2` (merge only) | `LARP_BARRIER_MERGE=1` vs `=0` at a fixed viewpoint (missing pixels), `GLOBAL_ENTRIES` per call |
| s18 preload-kind | vodka `3db3d95` | `skipped_warmed=`/`preloaded_on_creation=` (0 — the arm cannot fire here) |
| s20 warm-identity | vodka `a446760` | two starts, one config apart: same `identity=`, same `entries=` |
| s21 small-three | vodka `ad61e45` | pool hit rate / "over the idle pool's bounds"; the third item was **audited and skipped** |
| s23 audio-quota | ours | the new "asked for min X (max Y), the process reports …" line, `late`, the ring's fill |
| s24 pass-name | ours | `LARP_PASS_NAME`: the dense area's heavy pass, named |

## THE CHECKPOINT — runs, in order, each with its own green light

Every run: launcher defaults (workers 4, priority below, mips 2048, coalesce 1, dedupe 0), an
**uncapped** systemd user unit, the memory sampler beside it, `XAUTHORITY=/run/user/1000/xauth_RrhzuD`
(the gate and the launcher both need it on this box), and 20 minutes in world unless said otherwise.
Use `run-dirs/leotux-645cc19/timed-run.sh` — its pid-in-name and invocation-id guards are what stopped
a second timer killing a live run; do not hand-roll a stop.

**A — the read path and the instruments (the one that closes a conclusion).**
`LARP_PASS_NAME=1`, plus the usual instruments. Drive the prologue route, then an interior, then a dense
area.
- Accept: `dstorage: read the source` falls from 2,649 µs toward the 110-142 µs floor, the phases' `read`
  share falls, the pass-name line names the dense pass, the s16 line never appears.
- **If the read figure does not move:** the regression was not ours — stop, say so, and C2 stands closed;
  do not re-run the S1-S3 arms on a guess (register row S1's falsifier).
- **If the pass-name line is absent with the switch on:** it prints once per interval after the card-times
  line — check `LARP_CARD_TIMES` is on too (the switch turns its sums on by itself, but the line sits
  behind that path), then treat it as a defect in s24, not a run failure.
- **If anything shows a `0x887A000x` / device loss:** stop the batch. s5 and s13 are the suspects; revert
  by `LARP_BARRIER_MERGE` only if s17 is implicated (it is default-on).

**B — the entry pair (keep on / keep off, same save, back to back).**
`LARP_KEEP_WORLD_LOAD=1` then unset, same route, same first two minutes.
- Accept: entry interval shorter with the switch on (187 ms vs 506 ms in today's rough pair), RSS/VRAM
  not higher.
- **If the entry readings disagree again the way today's batch did:** the manifest is the suspect, not
  the switch — s20 is supposed to have fixed that; check both runs' `identity=` and `entries=` before
  believing either. If they differ for a one-knob change, s20's list is incomplete: that is a defect to
  fix, not a run to repeat.

**C — the audio arm, now that it can be tested.**
`LARP_AUDIO_LOCK=1`.
- Accept: the line reports an achieved minimum near what it asked (`asked for min X (max Y), the process
  reports …`), `late` falls, and a late take no longer always finds a **full** ring.
- **If the line says the call was refused (os error 87):** Wine will not raise the quota; record it, and
  the conclusion is that the crackle is the title's mixer under CPU pressure — accept and close, do not
  chase it again. If it is accepted and `late` is unchanged, the paging hypothesis is dead: close it.

**D — the two visual checks, one run each, fixed viewpoint.**
`s17` with `LARP_BARRIER_MERGE=1` then `=0`; `s6` before/after its four fixes (a cache recompile is
expected on the first launch after the merge — do not compare that launch's frame numbers).
- Accept: no missing pixels, no tearing, and no change by eye between the arms.
- **If either arm shows missing pixels:** s17's merge is the suspect (barrier dedup dropping a flush) or
  s6's masks are wrong. Revert with `LARP_BARRIER_MERGE=0` first to divide the two, then stop the batch
  and report with the viewpoint.

## WHAT IS LEFT AFTER THE RUNS

1. **S24's answer becomes the dense-scene plan.** If the heavy pass is pixel-bound at 4K, the options are
   the upscaler (measured, immediate) or a shader-level cut of that one program (10-30 % realistic); async
   compute is the only free GPU time and carries 4.7's device-loss history. Nothing else on the list
   touches a GPU-bound pass.
2. **Row 3 — warm on create for area loads** (~5 lines in `pipeline/make.rs`, the dig in
   `run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a). s18 built the classification seam it needs and
   showed the compute arm is already our behaviour; what remains is the graphics-drawn arm keyed on a load
   window. Rank with the entry work.
3. **Row 4 — the world-entry frame as a split** (547 ms, still unattributed).
4. **Row 5, the heapfeed dig** — the per-copy floor (`/emit` 0.85 ms, 4,302 copies at 1.61 µs).
5. **S26 — which pair is the console topology** (`host.rs:979` uses 19/32; `draw.rs` 17/19). A run with
   rectangles and quads and the geometry stage logged settles it.
6. **S27 — the menu hold is still silent and unbounded** (`progress`'s `HOLD_EMPTY`); the same watch and
   line fit there.
7. **S25 — a counter for a refused heap write** (diagnostics only, `s13`'s record says what it costs).
8. **The remaining scout picks, unstarted:** `s11` (descriptor stage-table sweep, `e33e369` #3986),
   `s19` (**submit-ahead**, LarpCity #5706 — the riskiest; its own wave and its own A/B), `s15`
   (**fed GPU upload**, probe `D3D12_OPTIONS16::GPUUploadHeapSupported` first, then a hand port). Parked
   with reasons: `s9` (needs the heapfeed dig), `s10`, `s12`, `s14` (after s13, with its own run).
9. **Upstream watch** — last scouted `65c6dc55` / `3b762b7` / `ad61e45`; refresh before the next scout and
   update both the tracker and `../NOTES.md` in the same pass.

## TRAPS THIS SESSION PAID FOR — read before the next one

- **`XAUTHORITY` is required** for the Wine gate and for the launcher on this box; AGENTS' gate command
  omits it and a missing value fails one window test with `os error 0` (and can take the title's window
  down). Not a tree defect.
- **A build script that uses `env!("CARGO_MANIFEST_DIR")` bakes its checkout path** into the compiled
  script (`crates/larp-deflate/build.rs`); a `target/` that ever served a worktree fails in another with
  "no sources at ...". Fix: `rm -rf target/*/build/<crate>-*`, never an env override.
- **Wine tests cannot be run by a lane.** Every lane's tests are compiled, not executed — the
  orchestrator's gate is their first run, and it has now caught three defects a green suite shipped (the
  rectangle topology, a coalescing premise, and an `E0277` left behind).
- **`tests/test_docs_cli_flags.py` reads any double-dash word** in a page as one of this tree's flags; a
  quoted `git` option fails the loop.
- **Four lanes gating in parallel must write per-arm logs** — one read another's output back from a shared
  `/tmp` name.
- **A lane's commit subject carries provenance** (`cherry-pick(scope): … (upstream <hash>, #<pr>)`); when
  it is only in the body, the merge subject carries it. Do not rewrite a lane's history.
- **The pipeline cache is cold after any translator change** (s6 changed it): the first launch recompiles,
  and its first-entry numbers are not comparable.

## What this session could not verify

The executions of every lane's Windows tests before the gate; the visual checks (D); the four RDNA 2 ISA
fixes' values (no DXIL is executed in a test); the barrier merge's legality beyond `Global::global_takes()`
(no debug layer); and the admission the tracker already carries — no run has measured any of the sixteen
lanes' effects yet. The register rows say which run reads which.

## The cross-lane review, and what it changed (the batch's last commit)

A single fresh-context reviewer read the whole batch (`264c7a77..HEAD`) for what per-lane verification
cannot see — shared invariants, lines and accounting changed twice — and found three real interactions,
all fixed before the freeze:

1. **`LARP_PASS_NAME` and `LARP_ALIAS_SHARE` were in neither `RUNTIME_ONLY` nor a prefix.** s20's guard
   test only scans what the launchers export, and neither launcher exports these, so an A/B arm on either
   would have re-described the whole manifest (62,335 pipelines; entry 506 ms -> 4,594 ms). Both added
   with the reason; **the class is still open** — the test should also scan the names the crates read
   (`register`, row below).
2. **`host.rs:978` keys the rectangle geometry-stage on 19 while `topology_type` keys on 17/19**, and
   `topology_type` had stopped mapping 32, so one console value could reach `PrimitiveTopologyType` as an
   invalid enum. 32 is now mapped and pinned by s24's test, with the reading question left to S26 — note
   the trap the fix exposed: the two constant pairs **overlap** (19 is `draw::QUADS` and `host::RECTANGLES`).
3. **`passes::by` had no arms for sites 34/35**, so s5's structure-copy waits printed in the barrier line
   and were counted as "other barrier" one line later. Two causes and two arms added.

Five pairs were checked and found clean, so the next reader need not re-derive them: s2 x s8 (every heap
drop still outside the guard), the hand-resolved s16 x s18 line (no field lost on either arm), s5 x s17
(wait barriers never enter the dedup), s7 x s23 (different address spaces), s13 x s24 (the sentinel
survives the reader's mask).

The batch's last commit is that fix; the gate after it is `larp-gpu` 771 / 0 / 35 with all four cargo arms
at zero warnings.

