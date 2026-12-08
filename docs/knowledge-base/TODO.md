# TODO — reanalysed against the larp base (2026-12-06)

The old queue is frozen on `old-leotux-base` and is not carried over: most of it existed to make
the guard/copy model cheaper or safer, and that model is gone. Items return here only if they are
re-derived against this tree.

Reference point: old tree `3f1b07c3`, 87.2 ms at 3,383 draws (copies 26.1 ms, copy-back 21.5 ms);
this tree, 30.7 ms at 3,318 draws (copies 0.1 ms, copy-back 0.0). Decision record:
`2026-12-06-rebase-to-larp.md`.

## Now

- **N0 — Launcher (done).** `play.sh`: menu and flags, settings in
  `~/.config/leotux/play.conf`; composes the `LARP_*` environment and runs `linux/run.sh`.
  Game path, console, resolution, gpu, upscaler/scale, frame generation/generator, overlay, cap
  and preload threads (default: auto, i.e. the layer's count); `gpu` and `upscaler` default to
  `auto` so run.sh's own detection stands, and the scale is sent as the number larp parses
  (`native 1.0`, `ultra-quality 0.77`, `quality 0.6667`, `balanced 0.58`, `performance 0.5`).
  `--print`, `--show` and a `--self-test` that checks the composed command. Every value from
  `play.conf` is validated on load. Ray tracing is not a toggle (see N4).
- **N1 — Harness (done).** `scripts/larp_run.py` is the protocol: `conditions` writes the file a run
  is briefed with, `parse` reads the layer's frame line
  (`N fps, M ms/frame (P preparing: copies C ms X MB; G ms on the GPU; B ms copying back Y MB),
  D draws/frame`) into the two populations the tracker reports, and `record` appends one
  schema-checked record to `docs/knowledge-base/performance.jsonl`, mirrored in
  `run-performance-tracker.md`; `scripts/tests/test_larp_run.py` covers the harness. There is no
  separate journal file: a record names its run's log and conditions file. The old
  `track_run.py`/`frame_budget.py` parsers expect the victory trace and do not apply as written.
- **N2 — Toggles (in the tree; F7 seen in a run, the rest not).** F8 shows the performance overlay
  (F9 also, `gameinput.rs:336`), F7 cycles frame generation through what the run's generator offers
  (`gameinput.rs:351`, `settings.rs:871`). F11 moved to first-person and F12 to vehicle camera
  auto-center (`menu.rs:27`, `vehicle.rs:130`); diagnostics capture/passrec moved to F4/F3
  (`gameinput.rs:368`). The key handler test passes under Wine (`larp-hle key_tests`). One of the
  four has been seen live: run8's log carries the whole F7 cycle, off -> 2x -> 3x -> 4x -> off, each
  step printed by the row and written to `settings.ini` (`run8.log:244-291`). No run in
  `run8`-`run15` or `cnf-comparison` has a press of F11 or of F12, both of which would have printed
  (`menu.rs:741`, `vehicle.rs:151`); run16, after them and with no conditions file of its own, does
  cycle the camera auto-center, but its lines name the old key (`F8`), so it is not an F12 check
  under this key map. F8's panel prints nothing at all, so no log can settle it: the live check for
  F8, F11 and F12 still needs a run.
- **N3 — Controlled reference measurement (done 2026-12-06).** Run `run5-n3-reference` at the
  prologue standing spot, series-x, RT on, no FG, cap 60: 50 in-world samples, sample median
  **27.4 ms / 36.6 fps**, sample mean 27.2, interval median 27.0 ms, frame-weighted mean **26.0 ms**,
  draws median 3,168; **0 samples over 60 ms**, one frame over 600 ms (738.9 ms), none over 1,000.
  Recorded in `performance.jsonl` and the tracker. This is the number every later change is judged
  against.
- **N5 — upscaler-scale words (closed).** `settings.rs` `env()` takes the option's own texts beside
  the float — a choice matched by its text, case-insensitively, else a number in 0.33–1.0
  (`settings.rs:195-215`) — with a test per word: `native 1.0`, `ultra quality 0.77`, `quality 2/3`,
  `balanced 0.58`, `performance 0.5`, `ultra performance 1/3` (`settings.rs:495-530`). So
  `linux/run.sh`'s default `LARP_UPSCALER_SCALE=balanced` (`run.sh:226`, `run.sh:250`) now means
  0.58 on a direct launch, not a value the layer drops. The launcher keeps sending numbers.
- **N6 — F7's state and the stale key texts (closed).** The count starts at one generated frame
  (`next_frame_generation`, `settings.rs:871`: off, then 2x; no `LAST`), and the key goes through
  the menu's own change (`frame_generation_key`, `settings.rs:888`), so the row and its status line
  follow it, with the ask made when the row was already at that count (`settings.rs:925`). The key
  test holds the key down and asserts one press (`gameinput.rs:1864-1877`). The key texts are
  current: `menu.rs` carries F10, F11 and F12 (`menu.rs:27`, `menu.rs:901`, `menu.rs:1047`), the
  frame-generation line says F7 (`settings.rs:939`), and the six playable banners in
  `docs/launchers/` read F10 = Settings, F8/F9 = Overlay, F7 = Frame gen, F11 = 1st-Person,
  F12 = Camera (`3-Play-SeriesX-KBM.bat:51` and its five siblings). The old `settings/menu.rs:870`,
  `larp-game/settings.rs:422` and `*.bat` references pointed at the frozen tree and are dropped. The
  live check is N2's.
- **N7 — the mouth (closed 2026-12-06).** Two causes, both fixed: the release's `0aa793`
  animation-graph shader (on the wide heap) removed most of the deformation, and `44b6a8dd`'s
  masked 16-bit wave sum (`half_sum`, lane/n7-halvesum) stopped `a26a38…` and
  `CS_TransposeVecMatMulAlignedOperation` from being refused, so the animation graph's matrix step
  runs. Run 3: zero refusals, mouth correct, owner reports no defects.
- **N4 — ray tracing has no switch, and cannot have one (closed 2026-12-06).** The title receives
  the layer's own D3D12.X device, not the host device; that object answers `CheckFeatureSupport`
  for feature ids 0–4 only and returns `E_NOTIMPL` for `D3D12_OPTIONS5`, and the layer's only
  OPTIONS5 query is its own (skipped by `LARP_RT`). Ray tracing is inherent to the series-x
  profile, so nothing outside the title's own code can make it take a non-RT path. The vtable mask
  built on `lane/n4-rt` is inert by construction and is not merged; the branch is kept as evidence.
  The launcher keeps `rt=auto`; a layer-side RT-off switch would only drop the layer's RT work
  under a title that still asks for it, which is a diagnostic, not a user option.

## Next — instruments (the old tree's, re-derived against this base)

- **I1 — safecopy (in the tree; what is left is its test and its split).**
  `crates/larp-gpu/src/safecopy.rs` is the mechanism itself: one `rep movsb` in place, the source's
  readability decided before the copy (`read`, `safecopy.rs:312` — a heap the title committed at its
  reservation, a view the runtime mapped show whole, or the guards' rule), the kernel as the
  fallback, and a vectored handler on the one copy instruction as the backstop (`safecopy.rs:86`).
  It is on the read path (`host.rs:12393`) and the known-readable one (`copy_known`,
  `safecopy.rs:273`, called from `heapfeed.rs:309`/`662`/`1297` and `draw.rs:6409`), with counters
  for what still went to the kernel (`NOT_IN_PLACE`, `safecopy.rs:123`). Left: nothing tests it —
  the module has no `#[cfg(test)]`, so a read-only source, an overlap and a fault mid-copy rest on
  the runs alone — and the per-step split is printed only under the `diagnostics` feature
  (`host.rs:13007`), which no recorded run builds, so how much of a frame reads in place and how
  much through the kernel is unmeasured here. The frame line's copies (0.1 ms / 0.2 MB) are not a
  safecopy figure: the coherence model is what removed the old tree's 26.1 ms, and no run separates
  the two.
- **I2 — skip family.** The five fail-closed null guards (vtable, chain, scan, small write, probe)
  and the per-site loop breaker, with their counters. Port the decision logic, not the old
  addresses.
- **I3 — PAGEMAP_SCAN.** The old tree's kernel scan is absent here; the layer's `GetWriteWatch`
  path costs ~20 ms/GB under Wine. Port it behind a probe, with the same fallback.
- **I4 — Fault book and epoch verifier.** The old tree's instruments that made a fast frame
  provably correct: per-page fault accounting, epoch checks and the per-key attribution
  (copies, refresh asks, protections). Without them a 30 fps layer can be silently wrong.
- **I5 — CBV rescue/pattern.** Only if a counter shows the per-frame cross-format copies price;
  the old T047 cut its cost from 20.6 to ~2.3 ms, but this tree's fed heap may not have the term.

## Then — the stutters

- **S1 — Quantify (first probe done 2026-12-06; the 60–390 ms class still unnamed).** First-use
  pipeline creation vs texture/geometry streaming on scene cuts; the cold comparison run had 18
  one-second samples and 10 print intervals over 60 ms, 22 intervals with a frame over 600 ms, and
  a longest frame of 9.57 s (run 3: 6.11 s, six intervals over 600 ms). **Result of
  `run4-stall-probe`** (`LARP_STALL_S=3 LARP_CARD_TIMES=1`, same spot): the only stalls ≥ 3 s are
  at frame 281 during load (3.06 s and 9.08 s), with the submitting thread between submissions and
  **no thread of ours noting a wait**; in-run the worst frame after world entry is 390 ms and no
  sample is over 60 ms. So the multi-second freezes are world-load first use, not an in-game lock —
  and run5 (739 ms worst, 0 samples over 60 ms) agrees once the pipeline cache is warm. **Closed at
  the variable level 2026-12-06:** run6 (`LARP_PIPELINE_WAIT_MS=8`) cut the worst frame 739 -> 475 ms
  at ~1 ms of frame-weighted mean, run7 (`LARP_DSTORAGE_STAGING_MB=128`) had the worst tail (1,108 ms),
  and all three runs had 0 samples over 60 ms; defaults stay. What is left is one frame of 0.5-1.1 s
  that varies run to run — S2 (which prologue pipelines the menu precompile misses) and S3
  (streaming) carry it now, not another variable.
- **S2 — Pipeline coverage (answered 2026-12-06; nothing is missing).** The list holds 88,528
  records and every creation appears (`without_a_stored_shader=0`, `created_without_blob=0` in runs
  3-7). The menu "precompile" is a blob scan, not a compile: run5 queued 88,527, **loaded 2,687
  (the compute set, kept) and skipped 86,027** after one `stat()` each, in 23.6 s
  (`make.rs:154-191`; the graphics host pipelines are released by design, 11.7 GB otherwise). So
  every graphics pipeline is created from its blob **on the title's thread at its first draw**
  (`make.rs:331-363`), and each run's largest in-world frame is its first in-world interval
  (6,109.9 / 978.3 / 738.9 / 367.2 / 1,107.7 ms in runs 3-7). Only a few keys are genuinely new per
  run: quad variants (+1..+6, 196 now) and +1..+3 unlisted creations. Report:
  `docs/knowledge-base/2026-12-06-s2-pipeline-coverage.md`. The next lever is a policy, not a
  lookup: keep the world's graphics pipelines resident (created during the post-start load) instead
  of releasing them, which trades memory for the entry frame. Cheapest open question is H2 (blob
  hits vkd3d but misses RADV): one run with `MESA_SHADER_CACHE_DIR` on an empty folder.
- **S3 — Streaming.** The end-of-intro slow textures and low-poly characters: find whether the
  layer's dstorage path or the title's request order is the limit.

## Later

- **F1 — Frame generation.** Verify the FSR FG path on this box: game frames vs presented frames,
  pacing, latency, HUDless separation, and the F7 toggle from N2.
- **F2 — RT parity.** RT on/off A/B at the same spot; the old reference ran RT off, this base runs
  it on, so correctness and cost must be measured at both.
- **F3 — Long-run stability.** A multi-hour run with crash accounting and memory growth; the
  fork's own self-reported, unverified fleet figure is 1.47 crashes an hour (no sample or method
  behind it — ours is the number that counts).
- **F4 — Docs.** Keep the README/AGENTS numbers current; the tracker itself was N1's.

## Closed by the model change

T004 (readiness), T008 (GPU write journal), T010 (CBV rescue at source), T011, T017 (ledger),
T019, T028 (card-step copies), T034–T043 (guard economy and give-back), T046 (read-only store
fault), T047 (rescue cost). Also closed: the route-1 in-place renderer, the refresh epochs and the
coalescing work. Their code and evidence are on `old-leotux-base`; do not re-open them here unless
a counter on this base shows the same term.
