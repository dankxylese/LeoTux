# TODO — reanalysed against the larp base (2026-12-06)

The old queue is frozen on `old-leotux-base` and is not carried over: most of it existed to make
the guard/copy model cheaper or safer, and that model is gone. Items return here only if they are
re-derived against this tree.

Reference point: old tree `3f1b07c3`, 87.2 ms at 3,383 draws (copies 26.1 ms, copy-back 21.5 ms);
this tree, 30.7 ms at 3,318 draws (copies 0.1 ms, copy-back 0.0). Decision record:
`2026-12-06-rebase-to-larp.md`.

## Now

- **The open work as one list (2026-12-11): `work-register-2026-12-11.md`.** Every open item — the
  stutter's code arms, the cherry-picks the three upstream scouts produced, the instrument follow-ups and
  the owner decisions — with its evidence, artefact and status, plus the order to run them in. This file
  stays the narrative and the detail; that one is the checklist.

- **N3 — the allocator supply (both halves built and merged 2026-12-12).** `lane/alloc-supply`
  (master `37f5a071`) sizes the supply to the demand: the ceiling is `LISTS_A_FRAME` 300 x
  `FRAMES_IN_FLIGHT` 3 = 900 direct and `COPIES_A_FRAME` 16 x 3 = 48 copy, the alive count is exact
  (a CAS taken before the pool exists), the per-thread caps are gone, an open is served from the
  thread's kept stock, and the release line prints the peak opens a frame per kind — the figure that
  confirms or falsifies the constants on the next run. `lane/alloc-demand` (master `b29ad755`) found the
  demand side **not reducible by merging**: ~95–96 % of the opens are the title's own command lists, one
  host list each, and a closed D3D12 list cannot be concatenated; the one real lever is not opening the
  38.2 a frame that record nothing (16.9 %, ~0.47 ms/frame), deferred with its price as the first
  follow-up. The conflict between the two lanes was resolved by hand in the merge. Records:
  `logs/2026-12-12-lane-alloc-supply.md`, `logs/2026-12-12-lane-alloc-demand.md`.
- **N4 — one log a run (done 2026-12-12, master `cc29dd48`).** `LARP_RUN_NAME` names the log at launch
  (`linux/common.sh` validates it under `LC_ALL=C`, `linux/run.sh` resolves it before anything is
  written), so a run writes `<name>.play.log` from its first byte and an unnamed launch keeps today's
  `play.log`. The run-directory `launch-run.sh` exports it, so the next run proves it in the artefact
  rather than in a promise. `tests/test_run_log.py` drives the real script through a stand-in umu-run.
  Record: `logs/2026-12-12-lane-run-log.md` — which also records the lane's own rule break (it launched
  the title while a run was live, voiding a 25-minute measurement).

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
- **N2 — Toggles (in the tree; F7, F11 and F12 seen in runs, F8's panel not).** F8 shows the
  performance overlay (F9 also, `gameinput.rs:451-459`), F7 cycles frame generation through what the
  run's generator offers (`gameinput.rs:466`, `settings.rs:993`). F11 moved to first-person and F12
  to vehicle camera auto-center (`menu.rs:27`, `vehicle.rs:139`); diagnostics capture/passrec moved
  to F4/F3 (`gameinput.rs:480-481`). The key handler test passes under Wine (`larp-hle key_tests`,
  `gameinput.rs:2091`). Three of the four have been seen live: run8's log carries the whole F7 cycle,
  off -> 2x -> 3x -> 4x -> off, each step printed by the row and written to `settings.ini`
  (`run8.log:244-291`). F11 and F12 have since been seen too: run `n2-keys` (2026-12-08) records
  `F11 printed first_person off -> on` and `F12 printed five cycles` (`settings/menu.rs:484-491` is
  F11's live path, `vehicle.rs:159` F12's log line). Only F8's panel prints nothing at all, so no log
  can settle it: F8's visual check still needs a run.
- **N3 — Controlled reference measurement (done 2026-12-06).** Run `run5-n3-reference` at the
  prologue standing spot, series-x, RT on, no FG, cap 60: 50 in-world samples, sample median
  **27.4 ms / 36.6 fps**, sample mean 27.2, interval median 27.0 ms, frame-weighted mean **26.0 ms**,
  draws median 3,168; **0 samples over 60 ms**, one frame over 600 ms (738.9 ms), none over 1,000.
  Recorded in `performance.jsonl` and the tracker. This is the number every later change is judged
  against.
- **N5 — upscaler-scale words (closed).** `settings.rs` `env()` takes the option's own texts beside
  the float — a choice matched by its text, case-insensitively, else a number in 0.33–1.0
  (`settings.rs:201-221`, `env()` at `:225`) — with a test per word: `native 1.0`,
  `ultra quality 0.77`, `quality 2/3`, `balanced 0.58`, `performance 0.5`,
  `ultra performance 1/3` (`settings.rs:591-623`). So
  `linux/run.sh`'s default `LARP_UPSCALER_SCALE=balanced` (`run.sh:226`, `run.sh:250`) now means
  0.58 on a direct launch, not a value the layer drops. The launcher keeps sending numbers.
- **N6 — F7's state and the stale key texts (closed).** The count starts at one generated frame
  (`next_frame_generation`, `settings.rs:993`: off, then 2x; no `LAST`), and the key goes through
  the menu's own change (`frame_generation_key`, `settings.rs:1011`), so the row and its status line
  follow it, with the ask made when the row was already at that count (`settings.rs:1045-1049`).
  The key test holds the key down and asserts one press (`gameinput.rs:2120-2183`). The key texts are
  current: `menu.rs` carries F10, F11 and F12 (`menu.rs:27`, `menu.rs:1077`, `menu.rs:1223`), the
  frame-generation line says F7 (`settings.rs:1062`), and the six playable banners in
  `docs/launchers/` read F10 = Settings, F8/F9 = Overlay, F7 = Frame gen, F11 = 1st-Person,
  F12 = Camera (`3-Play-SeriesX-KBM.bat:56` and its five siblings). The old `settings/menu.rs:870`,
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
  OPTIONS5 query is its own (answered by the layer itself, never the host's). Ray tracing is inherent to the series-x
  profile, so nothing outside the title's own code can make it take a non-RT path. The vtable mask
  built on `lane/n4-rt` is inert by construction and is not merged; the branch is kept as evidence.
  The launcher keeps `rt=auto`; a layer-side RT-off switch would only drop the layer's RT work
  under a title that still asks for it, which is a diagnostic, not a user option.

## Instruments (the old tree's, re-derived against this base) — done 2026-12-10

- **I1 — safecopy: done.** `crates/larp-gpu/src/safecopy.rs` has 23 tests (a read-only source, an
  overlap, a fault mid-copy, the kernel fallback, and each in-place row through the pure `fit`),
  and the split prints in a **normal** build at INFO behind `LARP_SAFECOPY_SPLIT` — per frame, per
  row (views, guards, heaps, known, faulted) and the kernel's copies/bytes/ms, with the kernel row
  counted once where the read is made. The frame line's copies (0.1 ms / 0.2 MB) remain a
  different figure. Gate: `larp-gpu` suite; a run with the switch answers the in-place/kernel
  split, which no recorded run has yet.
- **I2 — null-skip family: done (default off).** `crates/larp-core/src/nullskip.rs` holds the three
  portable decisions (vtable call, chain load, small write) and the per-site loop breaker as pure,
  tested logic; `crates/larp-loader/src/crash.rs` answers them inside the vectored handler that
  already existed. Fail-closed: every skip needs an exact shape, the faulting Rip inside a
  registered image, and never a write to address 0; counters print per skip and at exit, and on
  the crash path. `scan` and `probe` are recorded as build-specific and not portable (their old
  shapes are whole-function compares; the site that needed the scan now declines by design at the
  8-skip allowance). All three families are OFF by default because this base has taken no null
  fault; a run that shows one arms them.
- **I3 — PAGEMAP_SCAN: closed at zero (a measured negative).** The "~20 ms/GB" was the old tree's
  storm regime, not a rate: the whole host-copy refresh path that reaches `GetWriteWatch` is <= 0.2 ms
  a frame across 9,410 in-world frame lines in 22 runs. The only residual — `ask_once`'s askings
  inside `preparing` — was priced by `run-askonce-diag` (2026-12-10 21:41, diagnostics build, worst
  frame 3.59 s) at **0 calls**: under the rule's 0.5 ms, so it closed at zero (the tracker's row and
  the 12-11 handoff, §"The evidence").
- **I4 — attribution: replaced by three release-visible instruments.** The dig (`run-dirs/fleet/
  2026-12-10-i4-instruments-dig.md`) found the old fault book / epoch verifier are diagnostics-only
  or debug-level here, so none could print in a recorded run, and the refresh epochs died with the
  model change. What landed instead, each behind its own switch and at INFO in a release build:
  `LARP_FEED_CHECK` (the fed heap's read oracle, sampled, with `LARP_FEED_DROP` as its negative
  control and an accounting identity), `LARP_UNDECLARED` (the undeclared-write sweep over whole
  card copies, declared ranges subtracted) and `LARP_READ_COST` (a frame's copies by key, conserved
  against the frame line's own copies MB). All three are default off. Their first reading is
  `run-instruments-live` (2026-12-10 21:29): the feed check's differing ranges benign, the read cost
  within 1%, and the undeclared sweep with no subject in that scene; the negative control
  (`run-feed-control-writeback`) is what proved the oracle sensitive — 2 announcements kept,
  20,485–21,922 differing. The undeclared sweep has no reading yet: a run in a scene that exercises
  it is still owed.
- **I5 — CBV rescue/pattern.** Unchanged: only if `LARP_READ_COST`'s run shows the per-frame
  cross-format copies price.

## Queued — the owner's list after the 2026-12-10 batch (2026-12-10)

The batch this list waited for is merged (master `e50fd858`: I1-I4, eight upstream imports, the
shadow chain, the Wine guard fix, the slot batching, the alias-share words). Full briefs, gates and
sequencing: `run-dirs/fleet/queue-2026-12-10-post-batch.md`. No entry here
is launch approval; the run-gated ones name the run that prices them.

- **Wave A, safe imports (no run to land):** `c9aa30a6` + `bf9ae05f` + `17ee07f4` (bounds/panic
  classes in `resource.rs`, `tablefill.rs`, the twin copy), `1243a7b0` + `e221ce2a` (duplicate
  pipeline compiles; unaligned stream-shader bytecode), `e40a9ebf` + `3fe1d518` (descriptor
  lifetime: the `Shifts` entry's resource, staged descriptors cleared before the slot returns),
  `4cca8375` (classic W/S throttle rebind — the owner queued it, so the IJKL half turns on).
- **Wave B, run-gated:** `b0d219e6` (streamed geometry whole at >=14 GiB — a streamed-zone run,
  peak VRAM must stay inside the alias-share result), `4f8d3968` (AMD root signatures — not inert
  through vkd3d-proton; a run decides win or regression), `7605b88d` (sibling-recorder stall —
  rebase plus a wait counter so a run can read it).
- **Wave C, after a clean long run:** `b99238c7` (lock-free `card_dirty`, 575 lines; its own
  commit after a measured master).
- **Watch only:** #4010 closed unmerged; #4413 excludes Wine, so `LARP_PIPELINE_WAIT_MS` stays our
  lever; #3635/#3629 merged upstream and not ported — #3629 needs the S3 read-rate number first.

## Next — the upstream take (larpcity/larp, tag v1.1.8 `33974a0` → main `645cc19`)

**Imported 2026-12-10, the delta scans' first fruit:** `14f5212c` (under Wine, a guarded run leaves
memory that is no view writable — a crash class on our exact stack; +4 tests), `549b0dfc` +
`cdaa2a7` + `db1f46b` + `1af474ed` in ancestry order (the shadow refresh chain: cached published
spans, per-copy `whole_at`, a relay's reference only for what reached title memory, retirement
outside `BUFFERS.write()`, a carded copy registered before its entry is published; +18 tests, six
of them ours to kill the actual bug mutations), `0605797f` (batches `slots_showing` per drain,
dedupes upload retirement; +6 tests), `e0697eb` (the alias-share switch words and the fringe
workaround row) and `14bd1de` (the RADV compute-ring-timeout row). Reports:
`run-dirs/../upstream-checks/report-delta-2026-12-10-larp{, -amd}.md`. The 2 s window release is
untouched by the chain and still live; `7605b88d` (sibling-recorder stall) and `b99238c7`
(lock-free `card_dirty`) are in the queue, not in this batch.


The plan, the conflicts and the contract changes are `2026-12-08-upstream-take.md`; the evidence
is `upstream-checks/report-larpcity-507.md`. Each item is its own lane and its own run.

**Status 2026-12-08: U0 passed and U3 is merged (master `f2fbe4d1`).** The tree is larpcity/larp
645cc19 plus our delta, so every upstream commit named below is already in it: U1, U2 and U5-U9
are measurement items now, not ports. U4's harness half is merged; what remains is the
re-baseline run. The A items are still patches to write.

**Imported 2026-12-09 (master `5cc903ae`, by cherry-pick, no base move):** `6e1c82a` (fence
references), `c5afd02` (sampler record in a heap of views → null view), `e94d3ce` (packed
index-buffer sizing — a guard: the decode pass selects records 0–2047, so the under-copy was not
reachable), `9adc437` (saturating element offset), `b53f699` from the fork (atomic placement
budget), and `7e48417` (the seqlock test's flake, which was the gate's only failure). Each its own
lane, `cargo check` clean, `larp-gpu` lib under the vkd3d-proton prefix **433 passed / 0 failed /
31 ignored**, six verifiers PASS WITH NOTES. Next in that list: the measurement runs for
`447b9cb` (dstorage handles; needs `seek_penalty=Some(false)`) and `be97eb5` (tile maps behind
copies, A/B `LARP_TILES_AFTER_COPIES=0`); `e33e369` after a descriptor-heavy baseline. The
candidate table is `2026-12-08-upstream-tip-review.md`.

**The two measurement candidates, settled 2026-12-09.** `447b9cb` (dstorage, a handle per worker)
is **inert here and not merged**: a probe under Wine fails the seek-penalty ioctl with
`GetLastError=50` (ERROR_NOT_SUPPORTED), so `seek_penalty()` is `None` and the single handle stays.
`be97eb5` (tile maps behind the copies already sent) is **merged at master `190df544`**: with
`LARP_WINE_NO_SPARSE=0` the layer takes the sparse path on RADV (reserved buffers, mapped) and the
pair read 29.9 vs 29.3 ms median, p90 34.9 vs 31.5, no faults, no corruption with the wait off -
a guard for the sparse configuration, not a proven fix, and the default stack never reaches it.

**Two more at master `5bd26f95` (2026-12-09).** `9b3d8db` (reciprocal rounding for the quantiser;
`larp-shader` host 52 passed / 0 failed / 4 ignored) and `43620b3` (flight-claimed triggers and
IJKL no longer fall back to the mouse/stick; `larp-hle` under Wine 315 passed / 0 failed / 8
ignored, with `DISPLAY` set - without it the window test fails). The first run after this merge
re-translates every shader once. `3db0348` is closed as not our bug: our `copy_into_block` never
resolves a host layout (the title's ranged barrier carries the subresource) and the fork's bracket
shape does not exist upstream. `4cca8375` (upstream's Classic PC W/S throttle rebind) sits on top
of `43620b3` and would turn the IJKL half on by default - a controls decision, not taken.

**Lanes H-J, 2026-12-09.** Even pacing (`LARP_EVEN_PACING=1`, ported from the fork's `b2d5415`;
`larp-gpu` 443/0/31) is merged but its gate is open: the switch only acts on a *blocking* origin
wait, so one run with `LARP_CARD_TIMES=1` must show a blocking wait before the 30-fps A/B means
anything. gfx10 decode (`4385d73`) and the released-texture slot walk (`88c323f`+`5c926aa`) are
merged (shader 52 lib + 2 decode; `larp-gpu` 446/0/31); the slot walk scans every view heap every
2 s, so a hitch at that cadence is the walk. The three scans are in `upstream-checks/report-scan-*`:
next was **`LARP_ALIAS_SHARE=1`**, and that A/B is now run: with it, nine hours of play peaked at
14,632 MB of a ~15,000 budget (97.5%); without it the 1h44m control reached 16,800 MB of 16,368
(102.6%), and the earlier 78-minute play did the same. Set in the local
`~/.config/larp/linux.env` on 2026-12-10 (owner's call) and recorded here as a launcher-default
candidate: the A/B is two default-stack sessions over budget against one sharing session under it
for nine hours, and the var is inert on cards that already share. Issue #3003's stutter shape
has no upstream fix; the streaming PRs #3635/#3629 are open. The pacing gate is also closed:
`LARP_CARD_TIMES=1` shows the origin is polled, so `LARP_EVEN_PACING` cannot act here.

- **U0 — Startup gate (PASSED 2026-12-08).** `de9b7f4` refuses at exit 78 when
  `SV_Barycentrics` or SM 6.6 mesh shaders are unsupported, with no override; `6f89c27` refuses
  DXR below tier 1.1 unless `LARP_ALLOW_NO_RT=1`. A plain `645cc19` build (`a1f4dca1…`) started
  on this box: host device made, the title's D3D12.X device made, `ray-tracing tier tier=1.1`,
  no refusal, menu at 62-63 fps. Evidence `run-dirs/upstream-tip-645cc19/play7.log`. The gate is
  not a blocker; U1 onward is open. Launching needs `DISPLAY=:0 XAUTHORITY=/run/user/1000/
  xauth_RrhzuD WAYLAND_DISPLAY=wayland-1`, or Wine's win32u deadlocks before the app starts.
- **U1 — Entry-frame cost: the pipeline cluster (in the base).** Measure it.
  `0ef11a7` (drawn-PSO residency, default on),
  `ecbd66e` + `111bb0d` + `2d63411` + `19aaf0c`/`1ca23ee`/`832d188` (warm manifest), `d241fd1` +
  `8a945e6` (quad variants no longer hold the frame), opt-ins `e18ef2a` and `19d6bdb`;
  `5850c54`/`0032e3d`/`c060b23` likely retire R0. Gate: persistent cache dir, two runs per
  configuration, first in-world interval no longer the worst, no interval over 600 ms regressed.
- **U2 — RDNA 2 world-entry device-removal (in the base).** `d6fd4bf` with the five `.hlsl` and
  `trace_shadow_rays.hlsli`: a light record's heap slot is traced only when `t253` says
  `SHIFT_STRUCTURE`. Take early; it is the range's only crash fix naming our class of GPU.
- **U3 — Our delta on upstream's terms (merged 2026-12-08, `f2fbe4d1`).**
  `1901609`/`6390a1a`/`6e9d09a`/`ba29a97`/`f9d5a35`
  (three-size panel, busy share), then `perf_key` → `perf::key(f8 || f9)`, `showing()` →
  `size() is not Off`, caption reads **LeoTux only** (no `build_name()` — owner's call, see the
  take doc), F7/F4/F3/F11/F12 re-applied, `capture.rs` /
  `host.rs` / `dstorage.rs` hunks by hand, `LARP_UPSCALER_SCALE` word branch dropped (`244b8de`).
- **U4 — Re-baseline before any number (harness part done 2026-12-08).** `scripts/larp_run.py`
  reads a tip log with `--frame-line-mean-seconds 5`, warns when a tip log is read at the
  default 1 s (by the build banner or the busy-share tail), excuses the tip's `larp_gpu::host`
  INFO lines by name, and records the population in the record. What remains before quoting a
  number: re-baseline at the tip, keep the presents line for interval statistics, and never
  export `LARP_RT` (it does not exist in either revision).
- **U5 — VRAM and streaming (in the base).** Measure it: `524087c` (makes
  `LARP_KEPT_MIPS_MB` work when no card budget is
  reported — our Wine case), then `65f63e3`, `e159429`, `950729d` (refusals at INFO), `6308c71`.
- **U6 — Present and pacing (in the base).** Measure it: `5807999`, `1eba13b`
  (Wine borderless), `95df338`, `c33539a`, and
  the per-frame CPU batch (`d964563`, `3bf768c`, `a7b8618`, `0402057`, `ea831c5`, `1045aa3`,
  `cab474d`, `0bc14e6`, `4775a57`).
- **U7 — Translator, on evidence (in the base; the refusal set to be
  diffed by a run).** Rebuild and diff the refusal set first; then `0a53b79`,
  `4e4e005`, `1903165`/`ca51378`/`b7a19c6`/`eae4837`, `8f45a5c`, `0d2f75b`, `214411c`,
  `11db1ac`, `5598584` and the speed batch (`dc8fb7b`, `2d63cd7`, `17f7c2f`, `efc9db1`,
  `5da0942`). Not the 32-lane-host rules (`3782be1`, `a813d79`, `00779b8`).
- **U8 — Stability sweep (in the base).** F3's long run is the gate:
  `371c2af`, `2b22ff2`, `6410ff7`, `709f863`/`32bd49c`, `7583859`,
  `c023d6e`, `0e5d599`, `f91f97b`, `0cf2a35`/`f9fca02`, `4c16968`; dstorage `a9a94f5`,
  `f9ca48b`, `21c1c03`, `b2e4135`; settings `d1c9460`; input `2cf1ff7`, `bcbd0f1`, `0aa3fc8`,
  `c4bdf63`; audio `fd0e1aa` only on the symptom. Gate: F3's long run.
- **U9 — Frame generation, last (in the base).** Run FG off first:
  `ee741fe` (MVFG to 5) and `6308c71` can turn our artifacts
  into an eviction storm at the VRAM budget; FG off, then 2x, then 4x-6x. Do not take `2502e45`
  (`LARP_HOST_FLOAT`): reverted at the tip by `b81a203`.

## Larp-amd patches (a patch source, never a base)

Its own line forked at `f209756`, before v1.1.8, and is 702 larpcity commits behind: taking it as
a base would drop everything after the fork. Detail and porting hazards:
`2026-12-08-upstream-take.md` §A and `upstream-checks/report-larp-amd.md`.

- **A1 — Device-removal safer forms (merged 2026-12-08, `0a9e8b4e`).** `5d8a17b` (killed lanes
  leave at the kill), `1b44bb3` + `a36fdaf` (five named pixel programs), `4157f79` (learn-from-DRED).
  Upstream has nothing of this class. Ported as the selection only — both forms already existed —
  with a per-program `by_hash` table (tag 8), `LARP_NO_LIVE_QUADS` (off/all/list), the Windows-AMD
  host bit, an INFO witness per taken program, and an ignored test observed under Wine. Inert on
  Wine/Proton by default (the fork's own Linux/RDNA 4 artifacts); the switch is the lever, and the
  DRED learning loop (`4157f79`) is still a follow-up.
- **A2 — Wave32 on a 64-lane host (merged 2026-12-08, `3bfe0072`).** `5f4426e`: `lane_uniform`
  sees implicit VGPR reads, DPP `row_mask` by console lane. A correctness bug for our exact host
  class, not in larpcity main. Both ported halves are gated on `host_uses_wave32()`
  (`WaveLaneCountMax == 32`): this box reports min=32/max=64, so neither runs here and a
  zero-refusal run proves nothing about them (see the take doc's §A2 for what a run can and
  cannot observe).
- **A3 — Byte-view 4 GiB guard (merged 2026-12-08, `82981902`).** `05e4140` + `f5642cc`:
  saturate the element range and make a null view past `0xFFFF_FFC0`; larpcity creates the view
  and only logs the limit. Also the fork's checked multiplications on the byte-offset path — the
  half this box actually runs, since it reports `D3D12_OPTIONS22` byte-offset views and the
  element branch cannot fire (the guard's gate is `LARP_BYTE_VIEWS=0` or a Windows/RDNA 2 device).
- **A4 — Per-lane-skip descriptor on AMD (merged 2026-12-08, `6d6cd3f6`).** `9c7e942`: keep each
  lane's handle after a per-lane skip on an AMD host; refines `0d2f75b`/`214411c`. Gated on A1's
  Windows-AMD bit (the widening is correct under RADV; the fork's evidence is an amdxc64 crash),
  with a `LARP_AMD_SPLIT_JOINS` lever and the join form in the cache identity.
- **A5 — Streamed-memory small categories (merged 2026-12-08, `f8b60d36`).** `730235c`: 32 MiB-and-under
  categories keep the title's budget, and a paused title may pass a lowered one by up to 384 MiB
  (never past its own), with the pause probe wired from larp-hle's menu flags. Reachable here only
  with a lowered budget (`--stream-budget` or the F10 menu's saved `stream_budget`); the automatic
  path needs card-memory figures vkd3d-proton does not report.
- **A6 — HDR display selection (not observable here; do not port now, 2026-12-08).** `877c2b3` reads
  every adapter's outputs and prefers an HDR one (larpcity reads adapter 0 / output 0). On this box
  there is nothing to select: one adapter, which *is* the card (`EnumAdapterByGpuPreference`, our
  run's own line), two displays both SDR (`HDR: incapable` in kscreen-doctor, no CTA-861 HDR block
  in either EDID); `LARP_HDR` is unset so `display_info()` returns before `output_desc()`; the dxgi
  the prefix loads is DXVK's, whose `GetDesc1` colour space is one per-factory global (identical for
  every output); and the swap chain is 8-bit R8G8B8A8, so `apply_swap_chain` would discard any
  luminance. Revisit only with a second adapter or an HDR display **and** `LARP_HDR=1` + `DXVK_HDR=1`
  + the title asking for R10G10B10A2; the better port then is the presenting adapter's own output
  (`Host.adapter` / `EnumAdapterByLuid`, matched by the swap chain's monitor), not a scan of all.
- **A7 — dstorage read cap (do-not-port, 2026-12-08).** `40a2ad9` adds `LARP_DSTORAGE_FILE_READS`
  (a global semaphore on simultaneous archive reads, 1..=64, off by default). This tree already
  bounds the same thing at the same scope: one worker runs read → decode → write end to end, so
  concurrent archive reads cannot exceed `LARP_DSTORAGE_WORKERS` (1..=64, **10 here** —
  `linux/run.sh:179-181,209` exports `nproc*2/3` clamped to 4..16, and `environment-variables.md`
  records the same 10 on this 16-thread box). The port would
  duplicate `WORKERS` and, because the permit would sit below the warm-store hit path, it would
  throttle only the minority of cold reads and miss the store's own reads. `streaming-limit.md`
  already assigns that arm to `LARP_DSTORAGE_WORKERS`, and the diagnostics print per-phase ms finer
  than a read-count cap. Revisit only if a slow-disk I/O-depth symptom appears that `WORKERS`
  cannot separate.
- Not ported: `76d0bb8`, `2d92bfd`, `a8ec6b5`, `45cc4f6`, `663cd53`, `493d193`/`719755d`,
  `3891806` (reverted by `ac1bae2`); ultrawide `f3db608` only as the decal constant.

## Then — the stutters

**2026-12-11 — the stutter is now two named classes, both measured; read
`logs/2026-12-11-stutter-handoff.md` and `run-dirs/fleet/2026-12-11-mips-preludes-dig.md` before
picking S1/S2/S3 up.** (a) **Car entry / area burst, inside the submit path:** `texture_send / mips`
100–530 ms and `preludes` 333 ms in a burst, the coalesced `small_send` 167 ms, and once 4.4 s in
`texture_send`; the dig proved the `mips` time is a blocking host call (not the store trim, not the
slot remakes alone; suspects `allocators::open`/`list.Reset`, `Close`, `ExecuteCommandLists`), and
`preludes` is one list's tail plus `copyback::behind`. (b) **Travel/area load, outside the submit
path:** 15 fps until stable, a 898 ms frame with only 37.8 ms in all submit stages over two frames —
the title waiting (dstorage workers active). The coalescing import (`60cf468e`) cut the fed-heap
copies from 4,901 to 1 a frame and the worst stalls from 3 s to ~1 s. Four lanes are prepared but not
started (`run-dirs/fleet/queue-2026-12-11-stutter.md`): `texsend-parts2`, `alloc-timing`,
`mips-store-line`, `s3-release`.

**2026-12-11, after the run: the four lanes are merged and the capture has answered S3's question.**
Run `stutter-instr-1` (master `5aaf8f83`, `LARP_STALL_S=1 LARP_CARD_TIMES=1 LARP_STORE_STATS=1`,
`logs/2026-12-11-run-stutter-instr-1.md`): travel class = **the dstorage read path saturated** — queue
226 and once 1,354 deep, 10/10 workers busy, 1,989 MB over 23 s (~86 MB/s), the frame at 13.3 fps with
only 5–17 ms in all submit stages; per worker 5–19 MB/s, i.e. per-read cost, not disk bandwidth. The
car burst's stage is **`small_send` (905.6 ms of a 1,092 ms prepare)** — it has no parts yet; one stall
was **`preludes / copyback` 332 ms**, so `copyback::behind` is a live cost. The four host calls tested
clean in every second sampled (0 slow of ~20,000; longest 8.1 ms). The mip store sits **at its 512 MiB
ceiling dropping ~10 a frame** on the owner's save, so the trim does run there and
`LARP_KEPT_MIPS_MB=1024` is a live A/B (it was not reachable in the dig's scene).

**2026-12-11, the pool arm is in and it is negative.** `stutter-workers16` (same binary, same route,
`LARP_DSTORAGE_WORKERS=16` against the launcher's 10; `logs/2026-12-11-run-stutter-workers16.md`): the
burst on arrival reads **1,715 MB over 22 s against 1,989 MB over 23 s — 71 against 83 MB/s** — while
per worker halves (4.4 against 8.1 MB/s) and the busy count rises (12.0/16 against 5.1/10). The pool is
not the cap. The device is not the bandwidth wall either: `dd ... iflag=direct` on `levels.rpf` reads
**520 MB/s** against the ~75 MB/s the layer uses, so the cost is per read — its size, its decompression,
or something serialised — not the disk's width. The store is now churning harder with more reads
arriving: 3,405–4,095 kept of the 512 MiB ceiling, **28–41 dropped a frame** against 10.5. Next, in
order: `LARP_DSTORAGE_STAGING_MB` 32 vs 128 on the same route (does a bigger read per call raise the
rate); `LARP_KEPT_MIPS_MB=1024` (the store is full and evicting); parts for `small_send` (905 ms
un-attributed in the car burst); and the verifiers' findings on the four merged lanes (the `on_second`
guard held across the reports, `cardcalls`' total double-counting `list.Reset` and naming
`allocators::open` for a sub-microsecond longest, `mipstore`'s "0 MiB ceiling" reading rule) as a code
lane.

**2026-12-11, the read-shape arm is in and it is negative too.** `stutter-staging128` (`LARP_DSTORAGE_STAGING_MB=128`
against the title's 32, 10 workers; `logs/2026-12-11-run-stutter-staging128.md`): measured only in the
seconds where every worker is busy — 46 s, 2,753 MB, **53 MB/s**, against the baseline's 50 MB/s over
51 s — so four times the staging buffer moves the rate by 6%, inside the noise. With the pool arm
(10 vs 16, flat at ~50 MB/s, per worker halved) that is two controls held constant: **the layer reads
~50 MB/s of source whatever the pool's width and whatever the read's size, on a device that does
520 MB/s.** The cost is per call and independent of both, i.e. decompression, a serialisation in the
read path, or the title's own submission pattern — the release line cannot separate those three. Next
instrument: the phase split (the diagnostics build's dstorage report, or a release line carrying its
phases), then one drive on it. `LARP_KEPT_MIPS_MB=1024` stays queued (the store evicts 28–41 a frame).
Caveat recorded with the arm: `LARP_DSTORAGE_STAGING_MB`'s effective value is logged at debug only, so a
release log cannot prove the switch took; the fix is one field on the pool's start line.

**2026-12-11 18:40 — that arm was void, and the start line is what said so.** `linux/run.sh:210` has
exported `LARP_DSTORAGE_STAGING_MB=128` since the import, so the baseline and the "128" arm were the same
configuration; the identical figures were a tautology. **Read size is untested**, and the row in the
tracker is marked void. The same is true of any doc row that says the layer's `32` is what a launcher run
gets — it is not.

**2026-12-11, the phases run (master `7a54a25f`).** `stutter-phases`
(`logs/2026-12-11-run-stutter-phases.md`) read the split at the floor (75 s, 3.6–31 fps, median 23.7): one
read is **33.4 KB** and costs **4.36 ms** of timed work — **`read` 60.8 % (2,649 µs)**, `inflate` 17.4 %
(760), `land` 15.9 % (692), `store` 5.7 % (247), `write` 0.3 %. The pool is **fully occupied** in the
bursts (occupancy 1.0–1.24 of 10 workers) at 1,224 reads/s and 41 MB/s of source. The device, probed the
same way (O_DIRECT, 32 KiB, random offsets in `levels.rpf`), does **15,079 reads/s at 66 µs each, 494
MB/s at ten threads** — so the read phase's 2.6 ms for the same read is ~40x the device and cannot be the
disk. Two candidates remain and the line cannot separate them: real CPU in the read path (a 33 KB read
through `File::seek_read` under Wine plus its buffer handling), or the workers being descheduled by the
title on 16 shared cores. **Next instrument: process CPU (user+system, and if cheap the workers' share)
per window**, printed with the same line — worker CPU ≈ occupancy means the read path burns CPU, worker
CPU far below occupancy means preemption, and the lever is priority/cores rather than the read.

**2026-12-11, the phase split is in (master `7a54a25f`).** `lane/phase-split` puts the read path's
per-phase cost on a release line under `LARP_STORE_STATS`: reads, source MB, `us in all` and `us a read`,
then per phase (`read`, `inflate`, `unpack`, `write`, `store`, `land`) the microseconds, the per-read
figure and the count of reads that entered it. The phases were already timed at their call sites; in a
release build `stats::timed` was a no-op, which is why three arms could hold the pool and the read size
constant without saying where the time went. Also in: verifier finding H — the pool's start line now
re-issues when the title changes the staging size, so it can no longer assert "the title set none" while
running with the title's own. Gate: `larp-hle` 342 / 0 / 8, `larp-gpu` 635 / 0 / 34. Candidate
`813205c1…`, conditions `run-dirs/leotux-645cc19/conditions-stutter-phases.txt`. The reading rule: `us a
read` first (tens of thousands -> the read's own work, and the dominating phase names it; a few thousand
with a deep queue -> the cost is before execute, i.e. the queue/lock/wake, not the read), then the
dominating phase picks the arm. Round-2 verifier follow-ups (I, J, K: the start line's wiring untested,
`each_report`'s call site unpinned, `Level`'s kept/bytes still swappable) are queued in
`run-dirs/fleet/queue-2026-12-11-instrument-followups.md`.

**2026-12-11, the CPU arm answers the question the phases raised: the read path is I/O-blocked.**
`stutter-cpu2` (master `cdfc16b0`; `logs/2026-12-11-run-stutter-cpu2.md`, per-thread probe beside it):
1,054 reads/s, 30.4 KB a read; the workers are inside the timed phases for **40 % of their wall** and use
**4 % of that wall as CPU** (user 48 / system 47); the process averages **4.2 of 16 cores**; **26 % of
the worker samples are in kernel `D`**, 67 % `S`, 7 % `R`, with involuntary switches ~0. So it is neither
work nor preemption: nine tenths of the phases' microseconds is waiting on I/O, and the machine has cores
to spare. Everything hot is on one device — the 209 GB dump, **13–17 GB of swap** (same `sdd`), and the
store's writes — while an idle-box probe of the same archive does 15,079 reads/s at 66 µs. That closes
CPU, priority, affinity, pool width (10 vs 16) and read size as levers, and opens **I/O contention**:
(1) swap off the game disk onto `sda` (429 GB free, idle), (2) the dump onto `sda`, (3) less I/O by
design (the store's ceiling, `LARP_KEPT_MIPS_MB`) with the store's own writes measured first. If the
moves are not enough, the next probe is `/proc/diskstats` beside the thread probe, to split the `D` time
between the title's reads, ours and the store's writes — no build needed.

**2026-12-11, the dump on a second SSD: the move is worth +78 % and the class is unchanged.**
`stutter-sda` (same binary and switches, the title's data copied to `sda` and the launcher pointed at it;
`logs/2026-12-11-run-stutter-sda.md`): in-world **median 27.9 fps against 15.7**, worst **14.5 against
7.7**, p10 16.8 against 9.0, **3,002 against 3,765 µs a read** — and at quiet seconds a read costs
110–142 µs, so the read path is fast when the disk is quiet. The bursts are still I/O-bound (occupancy
0.29, worker CPU 4 %), because the title and the layer now share the *other* SSD: both read the same
archives, and this box has no NVMe. Levers left are about **read volume**, not speed: the store's ceiling
and `LARP_KEPT_MIPS_MB` (the store was at 512 MiB evicting 28–41 a frame), or more RAM. Next measurement:
the `/proc/diskstats` sampler must start **at launch** (this run's started two minutes late and missed
every burst) — `sda` at ~100 % busy with a queue during a burst means only fewer reads can help, a
partly idle device with 2.4 ms reads means the cost is elsewhere.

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
  (`pipeline/blobs.rs:180-190` is that one `stat`, `pipeline/make.rs:204-240` the skip it feeds; the
  graphics host pipelines are released by design, 11.7 GB otherwise). So
  every graphics pipeline is created from its blob **on the title's thread at its first draw**
  (`pipeline/make.rs:145`, and the `host()` arm of `warm_or_make` at `:492-505`), and each run's
  largest in-world frame is its first in-world interval
  (6,109.9 / 978.3 / 738.9 / 367.2 / 1,107.7 ms in runs 3-7). Only a few keys are genuinely new per
  run: quad variants (+1..+6, 196 now) and +1..+3 unlisted creations. Report:
  `docs/knowledge-base/2026-12-06-s2-pipeline-coverage.md`. The next lever is a policy, not a
  lookup: keep the world's graphics pipelines resident (created during the post-start load) instead
  of releasing them, which trades memory for the entry frame. Cheapest open question is H2 (blob
  hits vkd3d but misses RADV): one run with `MESA_SHADER_CACHE_DIR` on an empty folder.
- **S3 — Streaming.** The end-of-intro slow textures and low-poly characters: find whether the
  layer's dstorage path or the title's request order is the limit.

## Later

- **F1 — Frame generation (verified 2026-12-08; leave off until upstream fixes the artifacts).**
  FSR FG works: `LARP_UPSCALER=fsr` + `LARP_FSR_PATH`, F7 gives `2x` from FSR
  (`FSR frame generation: on, 1 generated to each frame`, line fps 25-27 → 50.4), and F7 again
  returns to off. But with the camera moved quickly the owner saw a lot of artifacts — the same
  class MVFG showed (smudged subtitles, broken small textures), with performance otherwise fine.
  Decision: **frame generation stays off by default, FSR implementation included**, and is
  revisited when upstream (or larp-amd, whose FSR FG proxy `72e34e0` is not ported) fixes the
  artifacts. The run is `run-dirs/leotux-645cc19/play-fsr-fg.log`; not recorded (a substituted
  upscaler is not comparable).
- **F2 — RT parity.** RT on/off A/B at the same spot; the old reference ran RT off, this base runs
  it on, so correctness and cost must be measured at both.
- **F3 — Long-run stability (DONE 2026-12-10).** 4h17m on the stage-sweep binary with alias
  sharing: 1,379 in-world samples, median 28.2 ms / 35.5 fps, VRAM flat at 13.15 GB of 15.15, RSS
  plateaued at ~7.3 GB, and the last 20 minutes better than the first (median 25.6 vs 28.9, p99
  29.4 vs 38.3). It ended on Wine's X11 RandR query (`BadRRCrtc`) after 4h17m, not on a layer
  fault; keep the output configuration stable for long runs. The staging counters are debug-only,
  so the release run judged this by time, memory and absence of faults. The fork's 1.47-crashes an
  hour remains their unverified claim; ours now has a sample.
- **F4 — Docs.** Keep the README/AGENTS numbers current; the tracker itself was N1's.

## Closed by the model change

T004 (readiness), T008 (GPU write journal), T010 (CBV rescue at source), T011, T017 (ledger),
T019, T028 (card-step copies), T034–T043 (guard economy and give-back), T046 (read-only store
fault), T047 (rescue cost). Also closed: the route-1 in-place renderer, the refresh epochs and the
coalescing work. Their code and evidence are on `old-leotux-base`; do not re-open them here unless
a counter on this base shows the same term.
