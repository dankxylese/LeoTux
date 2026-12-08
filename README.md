# LeoTux

Running the Xbox Series build of GTA VI on Linux and AMD with **larp**, the Xbox → D3D12
compatibility layer, through Proton/vkd3d-proton. No game files are in this repository; you need
your own copy of the game.

The runtime is larp **`645cc19`** (`larpcity/larp` `origin/main`, *docs: rules for maintaining the
backlog issues*, 2026-12-08; GPL-3.0 — a fork of VIctory by Marvisak), imported whole from that
commit on 2026-12-08. This repository's history began at larp `v1.1.8` (`33974a0b`) on the same
repository; the tree was moved to `645cc19` and our work re-applied on that base. Our work on top is
small and named: the keys — `F7` frame generation, `F8` the performance overlay (`F9` also), `F11`
first person, `F12` vehicle camera auto-center, `F4`/`F3` capture and recorder in diagnostics builds
— with their texts (`crates/larp-hle/src/modules/gameinput{,/mouse}.rs`, `settings{,/menu}.rs`,
`vehicle.rs`, `crates/larp-game/src/settings.rs`, `locales/`), `asked_frames`
(`larp-gpu/src/dlssfg.rs`), `showing()` (`larp-gpu/src/overlay/perf.rs`), the `half_sum` translator
fix from `44b6a8dd` with its tests (`crates/larp-shader/src/emit/halves_tests.rs`), the `0aa793…`
replacement shader with the `.interface` files for `6871d6e4b3ac9a10` and `926c46bab3b86bd6`, the
window caption's `leotux` tag after larp's own build name (the window class stays larp's `larp`;
only the caption is ours), the frame-window meter that stands in for
the R0 instrumentation we did not port, and this repository's launcher, run harness and docs. The
rest of `crates/` — the fed heap, the in-place reads in `safecopy.rs`, the streamed-memory arena, the
first-use pipeline wait budget (`LARP_PIPELINE_WAIT_MS`), the warm pipeline manifest and the tip's
own pipeline diagnostics — is larp's own `645cc19`, not ours. The previous LeoTux runtime is kept
locally as the reference tree (87.2 ms median, 3,383 draws, 26.1 ms of copies); it is not published.

## Where it stands (2026-12-06)

One machine: Ryzen 7 5800X3D, 31 GB RAM, Radeon RX 7800 XT 16 GB (Navi 32, RADV), Arch with Mesa
RADV, GE-Proton 11-14 through umu-launcher; Wine 11.23 is installed separately.

Measured on the prologue, in-world, `series-x` output (3840×2160), the title's own upscaler, ray
tracing on (the layer's default), frame generation off, 60 fps cap not binding. **These figures are
the v1.1.8-based tree's.** A plain `645cc19` build was started on this box (`upstream-tip-u0`: host
and title devices made, the menu at 62-63 fps at 13 draws a frame), but **this delta tree has not
been run**: the tip's frame line is a mean over about five seconds where this one was a single
second, so nothing here can be compared with a run on it until a run re-baselines the same spot.

| | |
|---|---|
| Frame | **27.4 ms / 36.6 fps** median of 50 one-second samples (printed ~5 s apart); frame-weighted mean **26.0 ms** |
| Draws | **3,168** a frame (median) |
| Preparing | 3.6 ms |
| Copies | **0.1 ms / 0.2 MB** a frame |
| Copy-back | 0.0 ms |
| Stutter | **0 samples over 60 ms**; one frame over 600 ms (739 ms, at world entry) |
| Menu hold | 23.6 s: a scan of 86,027 cached pipeline blobs plus the 2,687 compute pipelines loaded |

Same title build (exe BLAKE3 `b99f876b…`) and effectively the same draw count as the frozen
reference tree, which read 87.2 ms with 26.1 ms of copies and 21.5 ms of copy-back. The layer's
coherence model — a fed graphics heap, declared-immutable ranges and a GPU-side compare — is what
removes that cost; the shader path (RDNA2 → DXIL) is shared by both trees.

## Known issues

- **Mouth animation — fixed (2026-12-06).** The release's `0aa793` animation-graph shader removed
  most of the deformation, and porting `44b6a8dd`'s masked 16-bit wave sum (`half_sum`) removed the
  rest: with both, the animation-graph computes translate instead of being dropped. Run 3 at the
  prologue: zero refusals, mouth correct, owner reports no defects.
- **Stutters on scene changes and streaming.** Every run's largest in-world frame is its first
  in-world interval (1.1 s in the last run, 6.1 s in the first after a shader change), when the
  first draws create their pipelines from the cached blobs on the title's thread; cold caches add
  multi-second compiles. A diagnostic run with `LARP_STALL_S=3` found no in-run stall at all — the
  multi-second gaps were load-time first use.
  Texture arrival at the end of the intro is still slow; the queue's S3 carries it.
- **End-of-intro streaming.** Textures arrive slowly and some characters are low-poly for a few
  seconds after the intro.
- **Stability.** The fork's own unverified, self-reported fleet figure is **1.47 crashes an hour**
  — a number the fork publishes without a measurement method or sample, so treat it as a claim and
  not as this tree's measured rate. Our single 38-minute run was
  clean. Our fault book and epoch verifier are not ported yet, so a long run's correctness is not
  yet guarded the way the old tree guarded it.
- **Instruments.** `safecopy` is in this tree, not pending: `larp-gpu/src/safecopy.rs` copies in
  place with one `rep movsb`, decides the source readable before the copy (a heap the title committed
  at its reservation, a view the runtime mapped show whole, or the guards' rule) and keeps the
  kernel as the fallback, with a vectored handler on the copy instruction as the backstop; it is on
  the layer's read path (`host.rs:12393`) and the known-readable one (`copy_known`, in `heapfeed.rs`
  and `draw.rs`). Not in this tree: the old tree's null-reference skip family — the handlers here
  commit an alias pool's page, wait out a change of mapping and serve a demand-committed heap, and
  none of them skips a title instruction — and `PAGEMAP_SCAN`, the write watch still asking
  `GetWriteWatch` (`watch.rs:287`).
- **Toggles.** F8 shows the performance overlay (F9 also), **F7 cycles frame generation** through
  what the active generator offers: off → 2x → 3x → 4x → 5x → 6x → off with MVFG (five generated
  frames), off ↔ 2x with FSR and DittoSR (one), and with DLSS as many generated frames as NGX's own
  `MultiFrameCountMax` reports — one to three (2x to 4x) where it reports four, up to five (6x) on a
  Blackwell card that reports five, with or without the MFG unlocker (`LARP_MFG_UNLOCKER=1` or an
  external one), which changes nothing there but is what raises the ceiling on Ada. F11 is
  first-person view, F12 vehicle camera auto-center; F10 is the settings menu.
  F7's change is a settings change like the menu's: it is written to `settings.ini`, so it survives
  a restart. The `play.sh` launcher sets resolution, upscaler, frame generation, overlay and cap
  before launch. It can also pass a gpu; `gpu` and `upscaler` default to `auto`, which leaves both
  to `run.sh`'s own detection.
- **Comparability.** Ray tracing is on by default here; the old reference ran it off, so old frame
  numbers and this table are not directly comparable outside the draw-count match above.

## Layout

- `apps/`, `crates/`, `shaders/`, `locales/` — the larp runtime.
- `docs/` — larp's own docs (setup, environment variables, troubleshooting, releases) and
  `docs/knowledge-base/` for our queue, tracker, process and decision record.
- `linux/` — the Linux/Proton build and run harness (`build.sh`, `setup.sh`, `run.sh`).
- `play.sh` — the launcher (menu, settings, `--print`, `--self-test`).
- `scripts/` — `larp_run.py` (run records), `check_no_game_data.py`, the `clang-cl-xwin` wrapper,
  and their tests.
- `tests/` — the documentation, link and no-game-data checks.
- `tools/audio-tests/` — larp's native audio test harness; `tools/descriptor_locks.rs` — larp's
  descriptor-lock contention benchmark (standalone `rustc`, no game files).

The old LeoTux runtime, its frozen forks and its tooling were removed on 2026-12-06 and are not part
of this tree. This repository's history starts at the v1.1.8 import; the runtime under it was moved
to `645cc19` on 2026-12-08 with our delta re-applied, and the earlier development history is kept
locally and is not published.

## Build and run

Cross-compile for Windows and run under Proton:

```bash
./linux/build.sh                 # cargo-xwin, 1.98.1 + x86_64-pc-windows-msvc
./linux/setup.sh                 # Proton prefix, native d3dcompiler_47 for ray tracing
./linux/run.sh /path/to/game     # umu-run + Proton; series-x by default
```

Or use the launcher, which keeps its settings in `~/.config/leotux/play.conf`:

```bash
./play.sh                                   # menu: game path, console, resolution,
                                            # gpu, upscaler and scale, frame generation
                                            # and generator, overlay, cap, preload, extra
./play.sh --set game=/path/to/game --run    # save the game path, then start
./play.sh --set cap=30 --run                # one setting, saved, then start
./play.sh --warm --run                      # compile the recorded pipeline list, write
                                            # the blobs, exit before input (one run only)
./play.sh --set resolution=2560x1440 --print   # show the command, save nothing
./play.sh --show                            # the saved settings
./play.sh --self-test                       # check what the script composes
```

`--set` saves unless `--print` is given: `--set cap=30 --run` persists the value and
starts, `--set cap=30 --show` persists it and prints it back, `--set cap=30 --print`
is a dry run that writes nothing. In the menu, `s` saves and `r` saves then runs; `q`
asks before it discards unsaved edits. A hand-edited `play.conf` that holds a value
the launcher cannot use is refused by name (exit 2) on any ordinary run, but `--help`
and `--self-test` still answer. `--set` repairs the keys it names and still exits 2
while any other is bad, so a conf with two bad values needs both in one run
(`--set cap=30 --set resolution=3840x2160`); the tool that fixes a broken setting is
never lost.

`gpu` and `upscaler` default to `auto`, which exports neither `LARP_LINUX_GPU`/`--gpu`
nor `LARP_UPSCALER`/`LARP_UPSCALER_SCALE`, so `linux/run.sh` detects the vendor and
picks DLSS (`nvngx_dlss.dll` present) or FSR (`LARP_FSR_PATH` set) exactly as it does
without the launcher. When frame generation is switched on without an upscaler, the
launcher picks one for the vendor it will pass — `gpu=nvidia` gets `dlss`, `gpu=amd`
gets `fsr` — in either order. `upscaler=off` disables upscaling explicitly;
`upscaler=fsr` and `dittosr` need `LARP_FSR_PATH` / `LARP_DITTOSR_PATH`, and the
launcher warns when they are missing rather than letting the layer refuse quietly. The
five sizes the launcher offers are `3840x2160`, `5120x1440`, `2560x1440`,
`1920x1080` and `3440x1440`; `resolution=title` (and the default, `3840x2160`) export
no `LARP_RESOLUTION` at all. `preload` defaults to `auto`: `LARP_PRELOAD_THREADS` stays
unset so larp's RAM- and CPU-aware worker cap applies. `budget` (`off`, or milliseconds, default
`8`) bounds the wait for a first-use pipeline: that one draw is dropped instead of the frame
freezing (`LARP_PIPELINE_WAIT_MS`; `off` exports nothing). `--warm` composes `LARP_PRELOAD=1` for
that one process and is never written to
`play.conf`. The launcher appends `dxgi=n,b;d3dcompiler_47=n,b` to `WINEDLLOVERRIDES` and keeps
whatever you had set there.

`--self-test` runs the script against a throw-away config and checks the command it
composes: one numeric `LARP_UPSCALER_SCALE` per scale word (`native 1.0`,
`ultra-quality 0.77`, `quality 0.6667`, `balanced 0.58`, `performance 0.5`), the `--`
that separates run.sh's options from larp's, `auto` exporting nothing, that a
hand-edited `play.conf` is validated (a bad value exits 2 naming the file and the key)
without taking `--help`, `--self-test` or the `--set` that repairs it away, that frame
generation follows an explicit `gpu=` whichever order the two are set in, and that
`--print` saves nothing while `--set … --show` does. It starts nothing.

Ray tracing has no launcher toggle and cannot have one: the title receives the layer's own D3D12.X
device, not the host device; that device answers `CheckFeatureSupport` for feature ids 0–4 only
(`E_NOTIMPL` for `D3D12_OPTIONS5`), and ray tracing is inherent to the series-x profile. In game,
**F7** cycles frame generation (the change is written to `settings.ini`, so it survives a restart),
**F8** the performance overlay (F9 also), **F11** first-person,
**F12** vehicle camera auto-center, **F10** the settings menu.

`docs/setup-and-quickstart.md`, `docs/environment-variables.md` and
`docs/troubleshooting-and-crashes.md` are the reference for settings; `README-LINUX.txt` covers the
Linux track. The layer writes its frame line (fps, ms/frame, copies, GPU, copy-back, draws) to
`play.log`, and the overlay shows the same figures on screen.

## Licence

GPL-3.0-or-later. The runtime is larp's; its own README — the credits for VIctory and Marvisak, the
fork's contributors and the licence it is under — is [docs/larp-README.md](docs/larp-README.md),
kept verbatim for attribution. The older LeoTux material is kept locally and is not published.

For interoperability/research purposes only. Not affiliated with or endorsed by Rockstar Games,
Take-Two, or Microsoft.
