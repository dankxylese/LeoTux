# Taking upstream: larpcity/larp 645cc19 and larp-amd's patches (2026-12-08)

Two sources, one rule: nothing enters this tree on a commit subject alone. Each item below is a
lane with its own branch, a test where the change is code, a fresh-context verifier, and a
measured run at the reference spot when it claims a frame cost or fixes a crash. No launch
without the owner's green light for that exact candidate, and every run recorded through
`scripts/larp_run.py`.

**Status 2026-12-08.** U0 passed (a plain 645cc19 build starts; transcript in
`run-dirs/upstream-tip-645cc19/`). U3 is merged at master `f2fbe4d1`: the tree is 645cc19 plus
our delta, verified across four independent verifier rounds, so every upstream commit named below
is already in it: U1, U2 and U5-U9 are measurement items now, not ports. U4's harness half is
merged; what remains is the re-baseline run. The A items are still patches to write.

**How an item arrives: by cherry-pick (owner, 2026-12-08).** The base stays at `645cc19`; nothing
here is taken by moving the base or rebasing our delta. A candidate is fetched into this
repository, cherry-picked in a throwaway worktree on master and staged without committing,
and only then opened as a lane. The 2026-12-08 tip review
(`2026-12-08-upstream-tip-review.md`) holds the current candidate list and which of them apply.

The evidence behind this page:

- `upstream-checks/report-larpcity-507.md` — the 507 commits from our base tag v1.1.8
  (`33974a0`) to `origin/main` (`645cc19`), with the conflicts against our delta and the
  contract changes.
- `upstream-checks/report-larp-amd.md` — the fork `iceboerg00/larp-amd`, its 208 own commits
  against larpcity, and which of them transfer to RADV.
- `upstream-checks/v118/` — a checkout of our own base tag, for every "is this ours or theirs"
  question.

## Where the delta stands

Our work on the layer is small and must survive a rebase: the F7/F8 keys and the F11/F12 moves
(`crates/larp-hle/src/modules/gameinput{,/mouse}.rs`), `asked_frames` (`larp-gpu/src/dlssfg.rs`),
`showing()` (`larp-gpu/src/overlay/perf.rs`), the `half_sum` translator fix
(`crates/larp-shader/src/emit/lower.rs`, with `halves_tests.rs`), the `0aa793…` replacement
shader with its two `.interface` files, the diagnostics-only R0 instrumentation, and the
launcher/harness/docs. Everything else in `crates/` is larp's.

`half_sum` stays: upstream's tip is byte-for-byte v1.1.8's refusal, so ours is the only thing
that makes a partially-active 16-bit wave sum translate on a 64-lane host. The `0aa793` shader
stays too; nothing upstream replaces that hash. `LARP_UPSCALER_SCALE`'s word handling is
superseded upstream (`244b8de` implements the same logic) and is dropped at merge.

## U0 — the startup gate (passed 2026-12-08)

`de9b7f4` refuses the run with `EXIT_UNSUPPORTED_GPU = 78` when the device reports
`SV_Barycentrics` unsupported or no mesh shaders at SM 6.6, with **no environment override**;
`6f89c27` refuses a device below DXR tier 1.1 unless `LARP_ALLOW_NO_RT=1`. Under vkd3d-proton
both answers are the driver's.

Measured: a plain `645cc19` build (`a1f4dca1…`, run `upstream-tip-u0`) starts on this box. The
host device is made, the title's D3D12.X device is made, and the log says
`host ray tracing: the device's ray-tracing tier tier=1.1`. Neither refusal fires; there is no
`unsupported GPU` line. The menu ran at 62-63 fps at 13 draws a frame. Evidence:
`run-dirs/upstream-tip-645cc19/{conditions.md,play7.log}`.

The first attempts were blocked by the launch environment, not the layer: with no
`DISPLAY`/`XAUTHORITY`/`WAYLAND_DISPLAY`, Wine's `win32u` deadlocks in `vulkan_instance_create`
(a recursive `pthread_once`, gdb stack) before the app logs anything. Every launch must export
`DISPLAY=:0 XAUTHORITY=/run/user/1000/xauth_RrhzuD WAYLAND_DISPLAY=wayland-1` on this box.

So the gate is not a blocker, and U1 onward is open. What the tip's world entry actually does is
U1's question.

## U1 — the entry-frame cost: the pipeline cluster

This is the measured win. Every run's largest in-world frame is its first in-world interval
(0.37–6.1 s) because every graphics PSO is created from its cached blob at its first draw,
while the menu "precompile" is a blob scan (23.6 s, 86,027 skipped).

- `0ef11a7` keeps the drawn subset of PSOs resident (`LARP_KEEP_DRAWN_PIPELINES`, default on),
  paused when Windows commit headroom falls below 4 GiB; `e18ef2a` extends that to what the
  title creates during world load (`LARP_KEEP_WORLD_LOAD`, opt-in).
- `ecbd66e` adds the warm manifest: a blob-only pipeline passes over without translating or
  describing it; `111bb0d`/`2d63411` make the catalog zero-copy with a seeded index;
  `19aaf0c`, `1ca23ee`, `832d188` are its supporting work.
- `d241fd1` stops a quad-mask variant from holding the title's frame (was up to 2.7 s;
  `LARP_QUAD_VARIANT_WAIT=1` restores the wait), `8a945e6` is its budget half, `19d6bdb` is
  `LARP_QUAD_PREWARM`.
- `5850c54`, `0032e3d`, `c060b23` are diagnostics aimed at the same question and probably
  retire our R0 `Phase::Land` instrumentation.

Gate: a persistent cache dir (`LARP_HOME`/`LARP_CACHE_DIR` outside the repository), two runs per
configuration — the manifest and `drawn-pipelines.txt` need one run to exist — at the reference
spot, FG off, with the same env. Pass: the first in-world interval stops being the worst frame,
no interval over 600 ms regresses, and RSS stays inside the box's headroom. Watch the
"commit headroom below 4 GiB" warning: the keeps pause there and the win disappears.

## U2 — the world-entry device-removal crash (RDNA 2)

`d6fd4bf` (with the five `.hlsl` replacements and `trace_shadow_rays.hlsli` it changes): a light
record's heap slot (+0x60) was traced as a structure on the strength of a `TITLE_LIMIT` check
alone; at the world's first frames some records name a texture, a buffer or null, and AMD's walk
took those bytes as a node address — page fault or no return, device removed (`0x887A0006`) on an
RX 6950 XT. A slot that is a host structure now carries `SHIFT_STRUCTURE` (`0x80`) in `t253`,
and the replacements trace only such a slot. We ship all five affected replacements unmodified,
so the bug class is ours whether or not we have hit it yet.

Gate: take it early, before the first run that exercises RT shadows; a run that reaches the world
with zero unhandled faults and no device-removed is the evidence.

## U3 — our delta on upstream's terms

`1901609` made the overlay three sizes (`Size::Off/Small/Medium`, `Size::of(n) = n mod 3`,
`perf::key(held)`, the panel polling F9 itself), so:

- `perf_key` becomes `perf::key(f8 || f9)` in `modules/gameinput.rs`;
- `showing()` becomes `size() is not Size::Off` in `overlay/perf.rs`;
- F7 (frame generation), F4/F3 (capture/record), F11 (first person) and F12 (auto-center) are
  re-applied unchanged — upstream still binds F7/F8 to capture/record in diagnostics builds;
- the window caption reads **LeoTux** — the owner's call (2026-12-08): the caption is this
  project's identity and carries no upstream name or build, whatever a future rebase's support
  notes ask for. (The window class stays upstream's `larp`.)
- the `mouse.rs` F12 change is re-applied inside `0aa3fc8`'s capture rewrite;
- the `capture.rs`, `host.rs` and `dstorage.rs` hunks need a hand pass (the frame-window block
  and the caption collide; the dequeue path was rewritten by `a9a94f5`).

Gate: the key test under Wine (`larp-hle key_tests`), then the N2 in-game check for F8/F11/F12,
which no run has settled (see TODO N2).

## U4 — the measurement protocol, before any number is quoted

The frame line still matches `scripts/larp_run.py`'s regex, but `3990964` made it an aggregate
of every second since the last print — a ~5 s mean, not the last second's — so 27.4 ms / 36.6
fps / 3,168 draws cannot be compared with a tip line. Also:

- `4e27c79` logs a per-frame copy line from `larp_gpu::host` at INFO whenever `LARP_CARD_TIMES`
  is set (we set it): the harness counts unknown `larp_gpu::host` lines as malformed, so it must
  be excused before the first tip run, or every run fails the corruption gate;
- `d5b8b74`'s card-memory line is caught by the lifecycle pattern only by accident; test it;
- `f9d5a35` appends the card's busy share after the counted fields — harmless to the anchored
  regex, and one of the two marks that date a log as a tip's, the build banner being the other;
- the presents line is unchanged: interval statistics from it remain comparable.

Plan: re-baseline at the tip (32+ samples, reference spot) rather than converting the old
number, and pin the env across A/B pairs. `LARP_DSTORAGE_STAGING_MB` and `LARP_STALL_S` are
warm-manifest identity inputs; `LARP_PIPELINE_WAIT_MS` and `LARP_CARD_TIMES` are not. `LARP_RT`
does not exist in either revision and must not be exported (master's launcher already refuses
`rt=off`).

## U5 — VRAM and streaming

`524087c` first: `Store::trim`'s no-budget branch used to set the limit to 0, so
`LARP_KEPT_MIPS_MB` did nothing under Wine/RADV, where no card budget is reported — our case.
Then `65f63e3` (the cap, least-recently-kept first), `e159429` (return unused mip and upload
memory sooner), `950729d` (refused streamed-memory hand-outs counted and logged at INFO — the
line that would say whether our end-of-intro at-budget state is the pool refusing), `6308c71`
(tiered residency priorities; also applied to MVFG and sharpen resources), `d8f0dad`.

Gate: one run at the end-of-intro cut with `950729d`'s line read, before and after; the scene's
draw count must match the earlier pair or the comparison is void.

## U6 — present and pacing

`5807999` (execute_own fast path, lock-free idle retirement, zero-alloc submit, present sweep),
`1eba13b` (borderless window no longer trims a pixel and goes topmost under Wine — re-check the
window manager afterwards), `95df338` (re-make the swap chain when its window dies), `c33539a`
(physical pixels), plus the per-frame CPU batch (`d964563`, `3bf768c`, `a7b8618`, `0402057`,
`ea831c5`, `1045aa3`, `cab474d`, `0bc14e6`, `4775a57`). `531e793` is NVIDIA-only.

Gate: a matched pair at the reference spot; present-path work has paid before only in the
interval mean, so judge on interval statistics and correctness, not the sample median alone.

## U7 — translator and shader, on evidence

Rebuild first and diff the refusal set against v1.1.8's log; only then take `0a53b79`,
`4e4e005`, `1903165`/`ca51378`/`b7a19c6`/`eae4837`, `8f45a5c`, `0d2f75b`, `214411c`,
`11db1ac`, `5598584` (Wine's builtin d3dcompiler_47) and the speed batch (`dc8fb7b`,
`2d63cd7`, `17f7c2f`, `efc9db1`, `5da0942`). The 32-lane-host rules (`3782be1`, `a813d79`,
`00779b8`) are not our path on a 64-lane host — do not take them expecting a win.

Gate: zero refusals where v1.1.8 had zero (we are at zero since run 3: `half_sum` and `0aa793`
closed them), plus bit-identical output on the conformance set if one is rebuilt.

## U8 — stability sweep

`371c2af`, `2b22ff2`, `6410ff7`, `709f863`/`32bd49c`, `dee0d4f`, `7583859`, `c023d6e`,
`0e5d599`, `f91f97b`, `0cf2a35`/`f9fca02`, `4c16968`; dstorage `a9a94f5`, `f9ca48b`,
`21c1c03`, `b2e4135`; settings `d1c9460` (with `RENAMED_KEYS`); menu/input `2cf1ff7`,
`bcbd0f1`, `0aa3fc8`, `c4bdf63`; audio `fd0e1aa` only if a run logs spatial-audio COM failures.

Gate: F3 (a long run) is the only honest test for this group.

## U9 — frame generation, last

Nothing in the range targets our MVFG artifacts (`mvfg.hlsl` is byte-identical to v1.1.8; the
MVFG Rust diff is 3 added and 2 removed lines). `ee741fe` raises MVFG's ceiling from 3 to 5
generated frames and `6308c71` marks its resources `Critical` — on a card already at the VRAM
budget that can turn an artifact into an eviction storm. Take them, but run FG off first to
confirm the baseline, then 2x, before 4x–6x.

## Do not take

`2502e45` (`LARP_HOST_FLOAT`) — reverted at the tip by `b81a203`, returns in v1.3.0; it would
put a red herring into the A/B history.

## A — larp-amd, as patches (never as a base)

The fork is a sibling line: it branched at `f209756` (before our tag), 702 larpcity commits
behind, and 73 of its 199 non-merge commits are already upstream in some form. Adopting it as a
base would drop v1.1.8 and everything after it. These transfer as patches:

- **A1 — device-removal safer forms (the largest gap, and upstream has nothing of this class).**
  `5d8a17b` translates a pixel program so killed lanes leave at the kill rather than continuing
  as their quad; `1b44bb3` turns it on for three named programs, `a36fdaf` extends the list to
  five (`35dff73759428365`, `43fc2af1f70920f1`, `59b1ba494f18c894`, `b37565055f2f7d3b`,
  `c10e7d95d8266d2a`) after device removals observed on RX 9000/7000; `4157f79` is the
  learn-from-DRED loop that re-translates the program a stopped list reached.
  Port the mechanism and the list, not the fork's defaults; the list is learned evidence about
  devices, not a proof about ours. Gate: a run with the five programs drawn, zero device
  removals, and no visual change on the programs not in the list.
- **A2 — wave32 on a 64-lane host.** `5f4426e`: `lane_uniform` must see implicit VGPR reads, and
  DPP `row_mask` is indexed by console lane, not host lane. A correctness bug for console code
  the host runs in waves of 32, cited as larpcity PR 2096 and not in larpcity main.
  **Both ported halves are gated on a host that reports 32-lane waves** —
  `host_uses_wave32()`, i.e. `WaveLaneCountMax == 32` from `D3D12_OPTIONS1` (`larp-gpu`
  `host.rs` sets it) or `LARP_HOST_MAX_WAVE=32` on the `larp translate` CLI: `lane_uniform` is
  only computed for an `exchange` lowering (`Lower::new`'s `uniform`), and an `exchange` needs a
  console wave64 program on a host whose widest wave is 32. **This box reports lane counts
  min=32 max=64, so neither half is reachable here and a "zero refusals" run cannot observe
  them** — that gate is a no-observation on this box, not a proof, and the same holds for a
  host that reports 64 (RDNA3 typically). What this box *can* see is the one part added beyond
  the port: a wave32 console wave's DPP row/bank index masked to its own 32-lane wave (`& 31`),
  which a pixel program needs on a 64-lane host because it cannot declare a wave size.
  Port with its tests; the DPP half has no lib-level test (the index shows only in the operands
  of the emitted arithmetic). Gate: the conformance set plus a run under `LARP_HOST_MAX_WAVE=32`
  where the translator draws these programs, and a run with zero refusals.
- **A3 — byte-view range arithmetic.** `05e4140` + `f5642cc`: with no byte-offset views
  (`D3D12_OPTIONS22`), a view ending past a buffer's first 4 GiB is a device removal; the fork
  saturates the element range and substitutes a null view past `0xFFFF_FFC0`. Verified gap:
  larpcity's `byteviews.rs` at the tip logs the limit and creates the view anyway.
  Gate: a test that a view past the limit is null, and a run that never removes the device.
- **A4 — per-lane-skip descriptor on AMD.** `9c7e942`: after a per-lane skip, a joined
  descriptor keeps each lane's own handle (NonUniformResourceIndex) on an AMD host instead of
  being widened, because the widened form crashes amdxc64 while the pipeline is made. Refines
  larpcity's `0d2f75b`/`214411c` with a different rule. Take only with A2 and the shader batch,
  as one translator change, and re-run the refusal set.
- **A5 — streamed-memory policy.** `730235c`: categories of 32 MiB or less keep the title's
  budget instead of being scaled by the pool ratio, and a paused title may pass a lowered one
  (the map and pause menu stay on a blue screen on 8 GB cards). Policy, card-independent.
  Gate: pause-menu and map run at 3840×2160 with no blue frame.
- **A6 — HDR display selection.** `877c2b3`: read the luminance of every display and prefer an
  HDR one; larpcity reads adapter 0 / output 0 only. Small, self-contained, only matters if the
  HDR path is used on this box.
- **A7 — dstorage read cap.** `40a2ad9`: `LARP_DSTORAGE_FILE_READS`, an opt-in limit on
  concurrent archive reads. Cheap; a diagnostic lever for the end-of-intro streaming.
- **A8 — ultrawide.** `f3db608` writes binary site patches into the title gated on stock byte
  matches; only the decal constant is portable beyond build 1.0.2.1, and the rest is
  build-specific patching we do not want in this repository. Do not port wholesale.
- **A9 — FSR FG proxy.** `72e34e0` + `2d8dbef` + `7fdb03c` + `3bf93ae`: wrap the swap chain so
  AMD's runtime generates and paces frames (`LARP_FSR_FG_PROXY=1`, FSR 3.1 pinned because 4.0.2
  removed the device on world entry). Only if F1 decides to use AMD's runtime; no Vulkan
  counterpart, Windows-shaped.

Do not port: `76d0bb8` (amdxc64 worker cap), `2d92bfd`, `a8ec6b5`, `45cc4f6` (superseded by
larpcity's portable view limit), `663cd53` (reverts larpcity's integer `textureLoad` fix),
`493d193`/`719755d` (Anti-Lag 2, no RADV analogue), and `3891806` (reverted by `ac1bae2`).

## Order

U0 → U1 → U2 → U3 → U4 → (U5, U6 in either order) → U7 → U8 → U9, with A1 and A2 taken as
soon as the translator lane is open (they are correctness work, not performance), and A3–A7
following the shader batch. Every step's run is its own green light; a checkpoint lists the
exact candidate, the commit and the conditions.
