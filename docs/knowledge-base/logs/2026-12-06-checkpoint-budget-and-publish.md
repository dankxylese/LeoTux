# Session 2026-12-06 (second) — the public repo, the checkpoint dip, the budget

Started from `/resume` on the larp base (`1b2ff042`), ended with `master` at `fd48b2b8` pushed to a
public repository.

## Headline

- **Published**: `github.com/dankxylese/LeoTux`, public, **one flattened commit**, contributor list
  `dankxylese` only, GPL-3.0 and the larp attribution kept. The pre-flatten history lives locally on
  `archive/pre-flatten` (1,798 commits) and `archive/pre-flatten-final`.
- **N3 reference (run5)**: 50 in-world samples, sample median **27.4 ms / 36.6 fps**, frame-weighted
  mean **26.0 ms**, **0 samples over 60 ms**, worst frame 738.9 ms. Recorded as `valid-world-run`.
- **S1 arms**: run6 (`LARP_PIPELINE_WAIT_MS=8`) worst frame 474.6 ms; run7 (`LARP_DSTORAGE_STAGING_MB=128`)
  worst 1,107.7 ms. Recorded. Neither moved the median; see the budget decision below.
- **S2 answered**: the menu hold is a **blob scan**, not a compile — 88,527 queued, 2,687 compute
  loaded, **86,027 skipped** with a blob, 23.6 s. Every graphics pipeline is created from its blob at
  its first draw (`make.rs:331-363`), which is why each run's largest in-world frame is its first
  in-world interval. The list is complete; the leaks are quad variants and 1-3 unlisted creations
  per run.
- **F1 mechanics landed**: F7 cycles off → 2x → 3x → 4x → off by what the generator offers (MVFG 3,
  FSR 1, DLSS 3, DittoSR 1); the window is `leotux`, including the per-second caption suffix.
  MVFG needs the layer to answer the title's upscaler, so it needs FSR's runtime
  (`LARP_FSR_PATH=run-dirs/cnf-comparison/Larp/bin/fsr` on this box).
- **Checkpoint dips diagnosed and bounded**: run10's `stalls.log` named a 1 s stall at frame 4811
  with `thread 732 PipelineMake` — a first-use pipeline for new content, not a lock and not textures.
  `budget=8` (run11) turned it into a worst in-run frame of **269.8 ms** with **2 dropped draws** in
  the run. Now the launcher default.
- **Streaming measured** (run12, diagnostics build): at the cut the layer is **idle** — workers
  0.08-0.38 of 10, `staging refusals 0`, in-queue wait worst 13.6 ms, kept store serving 1.22 reads
  a frame with no drops — while the card sits at **13,981 MB against a 13,556 MB target**. The title's
  streamer under a full VRAM budget, not the layer's dstorage path.
- **Texture detail A/B**: run14 (`full`) worst in-run 721.6 ms against run15 (`1 level down`) 343.6 ms,
  but the coarse arm ran a 16% lighter scene for half the time: suggestive, not conclusive. Default
  stays `full`.

## Decisions

- Launcher defaults: `upscaler=off` (the title's own), `fg=off`, `budget=8`, `texture_detail=full`.
- The pipeline-keep option is **not landed**: it failed two verification rounds (selection dropped for
  keys the title created first; a keep arriving mid-create released; the accounting identity not
  universal). `lane/pipeline-keep` (`e2a6d511`) holds round 2 and the reviews; the next step is the
  taken-flag redesign.
- The meter keeps the worst window of each logged stretch (`e2df87da`, `86a03114`): a single long
  frame now gets its own line instead of vanishing between five-second prints.
- Diagnostics-only instrumentation (R0: `Phase::Land`, oldest unstarted) is committed; the
  diagnostics build lives outside the play binary and outside the repo.
- Repo identity: `36559972+dankxylese@users.noreply.github.com`, repo-local; commits are normal again
  after the one-time flatten.

## Runs

- run5 N3 reference — recorded (`performance.jsonl`).
- run6/run7 S1 arms — recorded.
- run8 frame generation (MVFG) — functional; **artifacts** (broken textures, smudged subtitles).
- run9 played checkpoint with FSR upscaling — median 31.6 ms, worst 2,267 ms (not a record).
- run10 dip probe — 1,101.8 ms, `PipelineMake` in `stalls.log`.
- run11 budget — 269.8 ms worst, 2 dropped draws.
- run12 streaming diagnostics — layer idle, VRAM at budget.
- run13 texture 1 down — 30.25 ms median, worst 390.3 ms.
- run14/run15 texture-detail A/B — see the tracker.

## Pending

1. **FSR FG quality run**: `generator=fsr`, `fg=2x`, `upscaler=fsr`,
   `LARP_FSR_PATH=Z:\...\run-dirs\cnf-comparison\Larp\bin\fsr`; gate: subtitles/textures against
   MVFG's artifacts, pacing. Green light pending.
2. **Pipeline-keep**: taken-flag redesign on `lane/pipeline-keep`; then one verifier round and a
   `keep=world` run (hold length, entry interval, resident memory).
3. **Instruments I1-I4** (I1 safecopy first; the port plan's order).
4. **F3 long-run stability**: a multi-hour run with crash accounting and memory growth.
5. **Streaming**: nothing layer-side; the remaining levers are the title's settings, `texture_detail`,
   or less VRAM pressure (output size, RT).

## Lanes

- `master` `fd48b2b8` — clean, pushed, `origin/master` the same.
- `lane/pipeline-keep` `e2a6d511` — round-2 keep work + both review docs; no worktree; next: fix.
- `archive/pre-flatten` `ba9d6f2e`, `archive/pre-flatten-final` `cdd83e1d` — the old history.
- The merged lanes from earlier sessions (`n1`, `n4`, `n5n6`, `n7`, `play-fix`, `v118`) are untouched.

## Gates at close

- `play.sh --self-test` ok (warm and budget checks included); harness **48 tests OK**; docs **9 checks
  ok**; `check_no_game_data` ok; `cargo check --release -p larp --target x86_64-pc-windows-msvc` ok.
- The release binary is `b78e7076` (built before the diagnostics-only R0, which compiles to nothing in
  release); the diagnostics binary is `ba322ff6` in `leotux-diag-target`.

## Environment

- `play.conf`: upscaler off, frame gen off, budget 8, preload 8, series-x, 3840x2160.
- The diagnostics build lives at `GTA6-Emulation/leotux-diag-target`; nothing of it is in the repo.
- The repo is published now; `/save` pushes (AGENTS.md updated).
