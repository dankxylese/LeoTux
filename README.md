# LeoTux

Running the Xbox Series build of a game on Linux and AMD through **larp**, the Xbox → D3D12
compatibility layer, on Proton and vkd3d-proton. The tree is larp `645cc19` (GPL-3.0, a fork of
VIctory by Marvisak) with our delta: the keys and window caption, the `half_sum` translator fix, the
`0aa793…` replacement shader, this repository's launcher, run harness and docs, and ~35 upstream
cherry-picks on top of the base — the 2026-12-10/11 batch, the 2026-12-13 scouts' picks, and the
2026-12-17 optimiser and shadow picks (CFG simplification, legacy-multiply folding, the f16
narrowing, the host-float fast paths, the ray-query TMin clamp, two shadow replacements). The policy is
cherry-picks, never a base move; the imports are listed in
[docs/knowledge-base/TODO.md](docs/knowledge-base/TODO.md) and each batch's record is in
[docs/knowledge-base/logs/](docs/knowledge-base/logs/).

No game files are in this repository and none are accepted into it; you need your own copy of the
game.

## Status (2026-12-17)

One machine: Ryzen 7 5800X3D, 31 GB, Radeon RX 7800 XT (RADV), Proton Experimental through
umu-launcher. In-world, `series-x` 3840×2160, the upscaler off, ray tracing auto, frame generation
off, 60 fps cap, alias sharing on — and the run started **outside any memory cgroup cap** (see
**A memory-capped container makes this layer stutter**, below: it is the one way to make this layer
look broken).
The 2026-12-12/13 lane batch is merged on the base: the allocator supply, the opens split by kind, the
per-voice audio deadline, the pipeline wait budget, the dstorage handle and coalescing work, the
texture-copy accounting, the run log's naming, the memory-pressure sampler and the cgroup-aware RAM
gates. The 2026-12-17 batches are merged too: the manifest guard over the code-read switches, the
barrier-merge line and the heap line's release switch and gauge, the pass counts and the
pass-to-shader map, the depth state on the pass line, the shader optimiser's CFG simplification and
legacy-multiply folding, the f32→f16 nearest-even narrowing (the dense scene's lever), the host-float
fast paths, submit-ahead, the fed-heap upload, the ray-query TMin clamp and the local-shadow
replacement.

The best reference-route run on this fork is still `tenlanes-1`, master `a03ab279`, 364 in-world
samples, dstorage at four workers at `below` priority — the branch `best-run` now points at the
current master instead (the dense-scene work below); `tenlanes-1`'s own record is its commit.
**That run's arms are the
launcher's defaults** (`play.sh`: `workers=4`, `priority=below`, `coalesce=1`,
`dedupe=0` — texture dedupe was on in the run but measured inert, and a mistake in it is a stale level
on the card rather than a slow frame, so it is off unless asked for (`--set dedupe=1` is the run's arm);
each is a `--set` away, and `auto` on workers, priority and mips exports nothing so
`run.sh` and its environment file choose), with the mip cache ceiling now at
**3,072 MiB** instead of `tenlanes-1`'s 2,048 (the s33 arm: 32.90 ms median, 0.00 mips dropped a
frame against 89.9 at 2,048; owner: no pop-in), and the 2026-12-17 dense-scene batch's three switches are
on by default as well — `LARP_HOST_FLOAT=24` (bits 3+4: the plain `legacy_mul` product and the f16 NaN
arm dropped, a documented fast-math divergence from the console), `LARP_FED_GPU_UPLOAD=1` (the fed heap
written in place, staging when the device reports `GPUUploadHeapSupported=false`) and
`LARP_SUBMIT_AHEAD=1` (title queue calls on their own thread); `play.sh` and `linux/run.sh` both default
them, and `LARP_HOST_FLOAT=0`, `LARP_FED_GPU_UPLOAD=0` and `LARP_SUBMIT_AHEAD=0` in the environment or
`linux.env` turn each back off (`LARP_COPY_WAIT_SMART` stays off: 0 skips in the dense scene, and its
failure mode is a race). The shader optimiser mask is a launcher default too — `LARP_SHADER_OPT=6271`,
the established passes (`127`) plus bits `2048`/`4096` (the s33 arm: 32.75 ms median; the combined
`s34-combined-1` repeat: 32.35 ms against 33.15; owner: felt good; bit `1024`, native-16, is not in it
and its device probe fails on this host; `LARP_SHADER_OPT=127` turns the two extra bits off) — and
`LARP_INPLACE_OBJECTS=1`
(buffer objects and taken buffers written in place, the 30 fps dense-spot arm) — so a run started from the launcher
carries this row's configuration apart from texture dedupe — the uncapped scope and the instruments
stay the run harness's:

| | |
|---|---|
| Frame, median | **31.1 ms / 32.2 fps** at 4,777 draws a frame; the unweighted mean is 29.5 ms and the frame-weighted mean 27.4 ms |
| Frame, tail | p90 **37.8 ms** · p99 **42.2 ms** · max **44.6 ms** (lower-neighbour ranks over 364 samples; the max is one sample) |
| Frames over 60 ms | **0 of 364 samples**; worst single frame 547.3 ms, once, at world entry |
| Dense scenes (2026-12-17) | `dense-profile-1` 42.15 ms / 23.2 fps at 8–9.5k draws with the heavy shadow-caster pass 12.9 ms across four keys → after the f32→f16 narrowing, the optimiser picks and the launcher's new defaults (`LARP_HOST_FLOAT=24`, `LARP_FED_GPU_UPLOAD=1`, `LARP_SUBMIT_AHEAD=1`) `dense-default-1` reads **35.35 ms / 28.35 fps** (heavy pair 12.91 → **4.88 ms**; the probe arm showed the whole drop was the pixel stage, and that with it gone the card starves behind the between-lists gaps). 30 fps is the active plan — ~2 ms short at the heaviest buckets ([docs/knowledge-base/TODO.md](docs/knowledge-base/TODO.md)) |
| Layer cost | preparing 4.6 ms a frame (median), 11.9 ms at worst; of `small_send`'s copies, 74 % is the driver's per-copy calls |
| Memory | no swap, PSI ~1 % (peak 1.4 %), no cgroup cap; sampler beside every run |
| Allocator supply | `may still be on the card` **0.0 in all 1,956 windows** — no open hands the card a pool it may still be reading |
| Stalls | one, at world entry (3.0 s, reported at 1 s and at 3 s); no pipeline stall and no reset stall in the run |

The 1–2 s command-pool freeze the 2026-12-10/12 records chased is closed: the supply is sized to the
lists in flight and a 2.5-hour run never took that path. What remains is first-use work — a pipeline
at a new effect, a texture at a new area — and it is bounded rather than frozen (below). Instruments:
`LARP_CARD_TIMES`, `LARP_PASS_NAME` (what the heaviest draws are, with their depth and rasteriser state), `LARP_PASS_COUNTS` (the real counts read back from the indirect draws' arguments), `LARP_HEAP_LINE`, `LARP_STALL_S`, `LARP_STORE_STATS`,
`LARP_AUDIO_DEADLINE`, `LARP_PIPELINE_WAIT_MS`, and `scripts/larp_mem_sample.py` beside a run. Every
run, with its conditions, statistics and verdict, is in
[docs/knowledge-base/run-performance-tracker.md](docs/knowledge-base/run-performance-tracker.md).

## Requirements

- Your own Xbox Series copy of the game, legally obtained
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
                                            # budget, workers, pool priority, mip cache, coalesce,
                                            # texture dedupe, extra argv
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

- **First-use pipelines.** A graphics pipeline is compiled at its first draw, and the driver's create
  is the wall (690 ms in one measured case, 45 ms in another). The launcher budgets **every** ask
  with `LARP_PIPELINE_WAIT_MS=8`: a draw whose pipeline is not ready is dropped and counted instead of
  waited for, so a compile costs a second or two of a missing effect rather than a frozen frame.
  `LARP_PIPELINE_WAIT_MS=0` restores the old unbounded wait for an A/B, and the frame line says so:
  `N with its pipeline still being made … (the longest pipeline wait N ms)`.
  `LARP_KEEP_WORLD_LOAD=1` is the other half — it keeps the pipelines the world's own load creates, so
  the first in-world seconds do not compile them again at their draws.
- **Audio crackle below ~30 fps.** A voice's ring (92 ms on this title) runs dry a few times a second
  when its mixer is descheduled — median 3 a second in the best run — and the late takes find the ring
  **full**, which is the mixer's absence rather than a starved decoder. That mixer is the title's own thread at Windows priority 15, and the
  layer's share of a take is 0.1 ms; the crackle thins as frames rise and is audible mostly while a
  heavy area loads. `LARP_AUDIO_DEADLINE=1` prints the ring, the gap and which voice missed.
- **End-of-intro streaming.** Textures arrive slowly and characters are briefly low-poly after the
  intro. The layer is idle there; the title's own streamer sits at its VRAM budget.
- **A memory-capped container makes this layer stutter.** The title wants ~8 GB resident; inside a
  4 GiB cgroup it lives in swap and every load page-faults, which reads exactly like a layer fault and
  is not one. The layer's RAM gates now read the cgroup limit (`LARP_MEMORY_LIMIT_MB`, exported by
  `linux/run.sh`) and print `memory gates:` at the first frame, so a capped run says so in its log.
- **Frame generation** works, FSR included, but shows artifacts on quick camera moves, so it stays
  off by default.
- **Cold caches** translate and compile pipelines at their first use: expect up to 3-4 minutes of waiting on the first launch after a build or a cache wipe. Our layer offers real time progress so you see all of the pipelines compile.

## How the work is measured

Every change that claims a frame is a measurement with a protocol, not a feeling. A run starts from a
written conditions file — the candidate commit and binary hash, the exact switches, what will be read
and what would falsify it — and `launch-run.sh` captures the log, the composed command, the settings
and the environment beside it while `scripts/larp_mem_sample.py` records swap, major faults, PSI and
the cgroup limit once a second; `scripts/larp_run.py parse` then reads the layer's own frame line into
the two populations the tracker reports (the printed samples, and the intervals between presents) and
`record` appends a schema-checked row to `docs/knowledge-base/performance.jsonl`, which the
hand-written tracker page mirrors. The instruments that make a run readable ship in the release build
behind switches, so the log itself is the evidence: `LARP_CARD_TIMES` (per-second stage rows, the host
calls and the longest, the mip store, the heap feed), `LARP_PASS_NAME` (the heaviest draws by their
program pair, with the counts they draw, their topology, and every target's format, blend, depth and
sample count — what a pass *is*), `LARP_PASS_COUNTS` (the indirect draws' real counts read back from
their argument records, per program pair), `LARP_STALL_S` (the stage a stall sits in and
which thread held which lock), `LARP_STORE_STATS` (the read path's queue, its six phases and the CPU
per window) and `LARP_AUDIO_DEADLINE` (per voice and ring, with the taker named). A burst second, a
second the title is asleep on its own timers, and the sustained window are read apart, because one
median over all three says nothing; an arm whose line never appeared is recorded as *void*, never as
negative. Code is held to the same standard: `cargo check --tests` on both feature arms and the two
Wine test suites (`larp-gpu`, `larp-hle`) gate every merge, a fix lands with its failing test committed
on its own first, `./play.sh --self-test`, `scripts/tests/test_larp_run.py` and the documentation, link
and no-game-data checks run on every commit, and every production change gets a fresh-context verifier
that reads the diff and the evidence before it reaches master.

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
