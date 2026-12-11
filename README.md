# LeoTux

Running the Xbox Series build of a game on Linux and AMD through **larp**, the Xbox → D3D12
compatibility layer, on Proton and vkd3d-proton. The tree is larp `645cc19` (GPL-3.0, a fork of
VIctory by Marvisak) with our delta: the keys and window caption, the `half_sum` translator fix, the
`0aa793…` replacement shader, this repository's launcher, run harness and docs, and ~25 upstream
cherry-picks on top of the base — nine of them in the 2026-12-10/11 batch alone. The policy is
cherry-picks, never a base move; the imports are listed in
[docs/knowledge-base/TODO.md](docs/knowledge-base/TODO.md) and the batch's own record is
[docs/knowledge-base/logs/2026-12-11-stutter-handoff.md](docs/knowledge-base/logs/2026-12-11-stutter-handoff.md).

No game files are in this repository and none are accepted into it; you need your own copy of the
game.

## Status (2026-12-11)

One machine: Ryzen 7 5800X3D, 31 GB, Radeon RX 7800 XT (RADV), GE-Proton 11-14 through
umu-launcher. In-world, `series-x` 3840×2160, the title's own upscaler, ray tracing on, frame
generation off, 60 fps cap not binding, alias sharing on — the four-hour run, 1,379 five-second
samples:

| | |
|---|---|
| Frame | **28.2 ms / 35.5 fps** (median); p90 35.2 ms |
| Frames over 60 ms | **none** — no sample and no interval; worst 435.5 ms |
| Draws | 5,375 a frame (median) |
| Layer split | preparing 5.0 ms · copies **0.1 ms / 0.3 MB** · GPU 0.4 ms · copy-back 0.0 ms |
| VRAM | 13.15 GB of 15.15 GB, flat for the run |

The owner's save sits at the top of that band (30–35 fps, about 32 ms). Two stutter classes are the
current work: a burst inside the submit path at a car entry (`texture_send`'s parts, 0.1–0.5 s each,
with one 4.4 s burst), and a load-period slowdown where the title waits on its own streaming. The
instruments that measure them are `LARP_STALL_S`, `LARP_CARD_TIMES` and `LARP_STALL_STACKS`; the
layer's test suites are 602 (`larp-gpu`) and 328 (`larp-hle`). Every run, with its conditions,
statistics and verdict, is in
[docs/knowledge-base/run-performance-tracker.md](docs/knowledge-base/run-performance-tracker.md).

## Requirements

- Your own Xbox Series copy of as game that you legally obtained
- Proton through umu-launcher, and RADV/Mesa on an RDNA 2 or newer card. Ray tracing needs a device
  at DXR tier 1.1 and mesh shaders at shader model 6.6; the layer refuses to start without them.
- `rustup` with the toolchain in `rust-toolchain.toml`, `cargo-xwin`, `clang-cl`, `lld-link` and
  `dxc`. `./linux/build.sh --install-toolchain` installs the pieces that are missing.

## Build and run

```bash
./linux/build.sh                 # cross-compile larp.exe: cargo-xwin, Rust 1.98.1, x86_64-pc-windows-msvc
./linux/setup.sh                 # Proton prefix, and the native d3dcompiler_47 ray tracing compiles through
./linux/run.sh /path/to/game     # umu-run + Proton; series-x by default
```

Or use the launcher, which keeps its settings in `~/.config/leotux/play.conf`:

```bash
./play.sh                                   # menu: game path, console, resolution, gpu, upscaler
                                            # and scale, frame generation, overlay, cap, preload,
                                            # budget, extra argv
./play.sh --set game=/path/to/game --run    # save the path, then start
./play.sh --set cap=30 --run                # one setting, saved, then start
./play.sh --warm --run                      # compile the recorded pipeline list and exit
./play.sh --print                           # the command it would run, saving nothing
./play.sh --show                            # the saved settings
./play.sh --self-test                       # check the composed command; starts nothing
```

`--set` saves unless `--print` is given, and a hand-edited `play.conf` holding a value the launcher
cannot use is refused by name (exit 2). `./play.sh --help` lists every value and the table each is
checked against.

## Controls

- **F7** — frame generation: cycles what the active generator offers, and the change is written to
  `settings.ini`, so it survives a restart.
- **F8** / **F9** — performance overlay.
- **F10** — the layer's settings menu.
- **F11** — first person. **F12** — vehicle camera auto-center.
- **Alt+Enter** — borderless fullscreen. `LARP_DISPLAY_MODE=borderless` starts that way.
- Diagnostics builds: **F4** capture, **F3** recorder.

Ray tracing has no switch and cannot have one: the title is handed the layer's own D3D12.X device,
which does not answer `D3D12_OPTIONS5`, and ray tracing is part of the series-x profile.

## Known issues

- **First-use pipelines.** A graphics pipeline is created from its cached blob at its first draw, so
  the first in-world interval is the run's worst frame (0.24–0.93 s warm here).
  `LARP_KEEP_WORLD_LOAD=1` keeps the pipelines the world's load creates resident and removes the
  outlier; the launcher does not set it yet.
- **End-of-intro streaming.** Textures arrive slowly and characters are briefly low-poly after the
  intro. The layer is idle there; the title's own streamer sits at its VRAM budget.
- **Frame generation** works, FSR included, but shows artifacts on quick camera moves, so it stays
  off by default.
- **Cold caches** translate and compile pipelines at their first use: expect minutes of stalls on
  the first launch after a build or a cache wipe.

## Where things are

- `apps/`, `crates/`, `shaders/`, `locales/` — the larp runtime.
- `linux/` — the Linux/Proton build and run harness; [docs/linux.md](docs/linux.md) is the long form.
- `play.sh` — the launcher; `scripts/larp_run.py` — the run record harness.
- `docs/` — [setup and quickstart](docs/setup-and-quickstart.md),
  [environment variables](docs/environment-variables.md),
  [troubleshooting](docs/troubleshooting-and-crashes.md), [controls](docs/controls-and-input.md) and
  the compatibility notes; `docs/knowledge-base/` — the queue, the run tracker and the decision
  record.
- `tests/` — the documentation, link and no-game-data checks.

## Rules the tree holds to

No game data, ever: no archives, executables, carved files, shaders, textures or logs quoting them —
`scripts/check_no_game_data.py` is the backstop. No keys, decryption or protection workarounds: if a
format turns out encrypted, it is written down and the work stops. Nothing online. And a title path
the layer cannot serve gets a mechanism that answers it, not a skip list.

## Licence

GPL-3.0-or-later. The runtime is larp's; its own README — the credits for VIctory and Marvisak, the
contributors and the licence — is [docs/larp-README.md](docs/larp-README.md), kept verbatim for
attribution.

For interoperability and research purposes only. Not affiliated with or endorsed by anyone.
