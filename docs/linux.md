# Running larp on Linux (Proton / Wine)

`larp.exe` compiles on Linux as a Windows `x86_64-pc-windows-msvc` binary via `cargo-xwin`, then runs through `umu-launcher` and Steam Proton (`vkd3d-proton`).

## Proprietary and Copyrighted Files

This repository contains **zero** game files, Windows system DLLs, MSVC/Windows SDK redistributables, or GPU vendor binaries. You must supply your own:

- **Game files**: your own Xbox Series title directory (for example, `game_scarlett_master.exe` and its archives).
- **Proton**: installed locally through Steam (`Proton - Experimental` recommended).
- **Windows cross-compilation SDK**: downloaded locally at build time by `cargo-xwin` into your user cache (never committed to the repo).
- **Native `d3dcompiler_47.dll`**: fetched locally into your Proton prefix at setup time via `winetricks` (`linux/setup.sh`). If winetricks installs the known 2013 version, setup upgrades its 64-bit DLL from Microsoft's Windows SDK because it cannot compile shader model 5.1.
- **Optional NVIDIA DLSS / AMD FSR DLLs**: `nvngx_dlssg.dll` / `nvngx_dlssd.dll` come from your installed NVIDIA driver's Wine directory, while `nvngx_dlss.dll` (or AMD FidelityFX DLLs) must be supplied from your own game or SDK copy.

Runtime caches, saves, logs, and the Proton prefix are always kept outside the repository because of `.larp-root` (`~/.local/share/larp` and `~/.cache/larp` by default, or `LARP_HOME` if configured).

---

## Requirements

### Any distribution (plain `cargo-xwin` + `dxc`)

There is **no Nix flake, `devenv.nix` or `direnv` setup in this tree** — the fork ships one, and
its links (`../devenv.nix`, `../flake.nix`, `../.envrc`, `../devenv.yaml`) do not resolve here.
Everything the build needs is system tools. You need `rustup` with the toolchain from
[rust-toolchain.toml](../rust-toolchain.toml) and the `x86_64-pc-windows-msvc` target:

```bash
rustup toolchain install 1.98.1 --profile minimal --target x86_64-pc-windows-msvc
```

The scripts under `linux/` still try `nix develop` when `nix` is installed and a tool is missing
(`LARP_NO_NIX_AUTO=1` disables it); without a flake in the tree that attempt fails and the script
reports the missing tool, which is the normal outcome here. Install the tools per distribution
below instead.

### Arch / Fedora / Debian & Ubuntu

Install the cross-compile and Proton runtime dependencies with your package manager:

- **Arch Linux**: `pacman -S clang lld llvm cargo-xwin directx-shader-compiler umu-launcher winetricks cabextract`
- **Fedora**: `dnf install clang lld llvm cargo-xwin directx-shader-compiler umu-launcher winetricks cabextract`
- **Debian / Ubuntu**: install `clang`, `lld`, `llvm`, `winetricks`, `cabextract`, `umu-launcher` (or Steam runtime), `cargo install cargo-xwin`, and `dxc` from the DirectXShaderCompiler releases.
- **All distros**: install the pinned Rust target via `rustup toolchain install 1.98.1 --profile minimal --target x86_64-pc-windows-msvc`.

Install **Proton - Experimental** through Steam (or set `PROTONPATH=/path/to/proton`). On X11/Wayland multi-GPU systems (e.g., Intel/AMD iGPU + discrete NVIDIA), ensure Vulkan ICDs are installed for your discrete GPU.

---

## Quickstart

1. **Cross-compile `larp.exe` and replacement DXIL shaders:**

   ```bash
   ./linux/build.sh --install-toolchain
   ```

   Pass `--diag` for diagnostics builds or `--tracy` for Tracy builds.

2. **Prepare runtime directories, Proton prefix, native `d3dcompiler_47.dll`, and NVIDIA DLSS links:**

   ```bash
   ./linux/setup.sh
   ```

   If using NVIDIA DLSS upscaling, pass `--dlss-dir /path/to/folder/with/nvngx_dlss.dll` (or copy `nvngx_dlss.dll` into `~/.local/share/larp/dlss/`). Run `./linux/setup.sh --check` at any time for a read-only status summary.

3. **Launch the title:**

   ```bash
   ./linux/run.sh /path/to/game/game_scarlett_master.exe
   ```

   Full output is written to `play.log` inside your data directory and streamed to the terminal (`--no-tail` disables streaming; `--dry-run` skips `--execute`).

   **One log a run.** That log is truncated at every launch, so name a run whose evidence
   matters: `LARP_RUN_NAME=<name> ./linux/run.sh …` (or the variable in the environment) and the
   launch writes `<name>.play.log` beside `play.log` instead — its own file from the first byte,
   so a later launch cannot truncate it and nothing has to be copied first, at any size. Without
   a name it is `play.log`, exactly as before. **The name is per launch:** the same name twice
   replaces that log, so give each run its own — which is why `linux.env` is a poor home for it
   (every launch would then reuse one name). A name is a plain file name (letters, digits, `.`,
   `-`, `_`, at most 120 characters, starting with a letter or digit); anything else is refused
   with a warning on stderr and that run writes `play.log`. `./linux/run.sh --print-env` prints
   the path under `LOG_WIN`.

   **The run's memory budget is asked on the host, and the log says which figure it found.** Inside a
   cgroup with `memory.max` set — a `systemd-run --user --scope -p MemoryMax=…` launch, a container —
   the RAM a Windows API reports is the *host's* available memory, so the layer's gates (the idle sweep
   for host copies, `LARP_HOST_RAM_FLOOR_MB`) otherwise decide on memory the run cannot spend. The
   launcher resolves `/proc/self/cgroup`'s unified line to the scope and exports the ceiling, the used
   figure and the scope's path (`LARP_MEMORY_LIMIT_MB`, `LARP_MEMORY_USED_MB`,
   `LARP_MEMORY_CGROUP_DIR`; `--print-env` shows all three), and the layer then gates on
   `min(host available, ceiling − used)`. One line at the run's start — and the once-a-minute `memory:`
   line — names which figure that is: `memory gates: host available 20480 MB, cgroup limit 4096 MB of
   3900 MB used (memory.current), the gates use 196 MB`, `… cgroup limit max (the scope caps nothing),
   the gates use 20480 MB` when nothing caps the scope, or `… cgroup limit unknown (no cgroup, or none
   the launcher could read) …`. An unreadable scope is no answer and never a failed launch: the gates
   then read exactly what they read before this existed.

---

## Persistent Configuration (`~/.config/larp/linux.env`)

Copy [linux/config.example.env](../linux/config.example.env) to `~/.config/larp/linux.env` to store your local game path, custom data directory (`LARP_HOME`), Proton path, or preferred `LARP_*` defaults without modifying tracked files:

```bash
mkdir -p ~/.config/larp
cp linux/config.example.env ~/.config/larp/linux.env
```

Once configured, you can start the game simply with:

```bash
./linux/run.sh
```

`linux/run.sh` automatically exposes non-standard directories (and any resolved symlink targets, such as external DLSS DLLs) to Proton's `steamrt4` container via `PRESSURE_VESSEL_FILESYSTEMS_RW`.

---

## GPU & Driver Notes

### NVIDIA

- Enables `PROTON_FORCE_NVAPI=1`, `VKD3D_FILTER_DEVICE_NAME=NVIDIA`, `DXVK_FILTER_DEVICE_NAME=NVIDIA`, and persistent NVIDIA GL/Vulkan shader caches outside the repo.
- Enables `LARP_UPSCALER=dlss` and `LARP_REFLEX=boost` when `nvngx_dlss.dll` is present, plus `LARP_FRAME_GENERATION=2x` (`LARP_FRAME_GENERATOR=dlss`) when `nvngx_dlssg.dll` is linked. The scale variable takes the menu's word as well as a number: this script sets `LARP_UPSCALER_SCALE=balanced` itself, and `0.58` is the same size (`0.77` for `ultra quality`), see `docs/environment-variables.md`.
- `VKD3D_CONFIG=pipeline_library_app_cache` keeps compiled pipelines in `larp`'s own disk cache instead of duplicating them in `vkd3d-proton.cache`.

### AMD

- Defaults `AMD_VULKAN_ICD=RADV`.
- If you supply `amd_fidelityfx_loader_dx12.dll` and point `LARP_FSR_PATH` at its folder (as a `Z:\...` Windows path), `linux/run.sh` enables FSR upscaling automatically.

---

## First-Run Shader Pre-Warming & Controls

- **Two-stage pipeline pre-warming**: on a cold first launch, `larp` pre-warms while holding title input on the landing screen (`Compiling pipelines` bar at the top) — in practice a **blob scan**, not a compile: the menu queued 88,527 records, loaded 2,687 (the compute set, kept) and skipped 86,027 after one `stat()` each, in 23.6 s (S2, 2026-12-06). Press **Cross (`X`) / `A` / `Enter`** after input unlocks to start loading; every graphics pipeline is then created from its blob at its first draw. Both caches go to disk for fast subsequent launches.
- **Overlays & windowing**:
  - `F8` (or `F9`): Toggle performance overlay.
  - `F7`: Frame generation on/off.
  - `F11`: First-person view. `F12`: vehicle camera auto-center.
  - `F10`: Toggle live `larp` settings menu (writes to `settings.ini`).
  - `Alt+Enter`: Toggle borderless fullscreen (`LARP_DISPLAY_MODE=borderless` can also be used safely at startup).
- **Controllers & KB+M**: DualSense/DualShock 4 controllers work natively over Bluetooth/USB HID; once a controller button is pressed, keyboard-to-pad fallback steps aside automatically.

---

## Sampling memory pressure during a run

A stop of two to four seconds that the log cannot explain is often below the layer: pages that are
not resident and one disk. `scripts/larp_mem_sample.py` records what the process's memory cost it —
once a second, from procfs, in its own CSV beside the run's other artefacts. Standard library only,
no build, and it never starts, stops or drives the game.

```sh
python3 scripts/larp_mem_sample.py --process larp.exe \
  --path /run/media/<you>/<the game-data store> \
  --output <run dir>/<run>.memory.csv
```

`--process` waits for a `larp.exe` that did **not** exist when the sampler started, so start it
*first* — a match already running is the previous session's, and is ignored on purpose. A capture
that starts after the title has begun misses the stops it was meant to catch. The launcher's shape:

```sh
setsid nohup python3 "$LEOTUX_REPO/scripts/larp_mem_sample.py" \
  --process larp.exe --path "$GAME_DATA_DIR" \
  --output "$R/$RUN.memory.csv" > "$R/$RUN.memory.sampler.log" 2>&1 &
exec ./play.sh --run
```

It ends by itself when the title exits; SIGTERM ends it early with the rows it has, and the sibling
`<run>.memory.summary.json` carries the peaks (swap, major faults a second, `pswpin`, PSI, the
busiest device) for the record.

**The columns that decide a stop.** `process_majflt_per_sec` against `process_minflt_per_sec` is the
pair a fault-in stop has to fit into: this host's title churns 50 k *minor* faults a second at rest,
so only the major column moves when pages are missing. `pswpin_bytes_per_sec` says whether they came
back from swap or from the page cache. `psi_some_avg10` / `psi_full_avg10` say whether the whole
process stalled or one task. `disk_<device>_ios_in_progress` and `disk_<device>_reading_percent` are
the other wall in the same second: a stop with nothing in flight and reading under ten percent is not
the device. `sample_ms` is the sampler's own cost per row (about 0.6 ms on a 131-thread process), so
"invisible" is measured rather than claimed.

**The cgroup columns are not optional, and they come first.** `cgroup_memory_max_bytes`,
`cgroup_memory_current_bytes`, `cgroup_memory_swap_current_bytes` and `cgroup_memory_events_max` are
read from the scope `/proc/<pid>/cgroup` names, every row, four small file reads (`0.12 ms` a row
measured). They are there because on 2026-12-13 three runs were read as the layer's memory cost when
the process was inside a **4 GiB `memory.max`**: `ninelanes-1` sat at the cap with 5.7 GB of its own
anon pages in swap, 8,600 major faults a second and root PSI at 21 %, while the box showed 20 GB
available — which is what a per-cgroup cap looks like from inside, and nothing else in the CSV could
say so. `memory.max` empty means *no cap* (the kernel prints `max`); the level beside it is what tells
unlimited from unread, and the summary carries `cgroup_path`, `cgroup_memory_max_bytes`,
`cgroup_limited` and `cgroup_memory_events_max_climbed`.

**Launch outside any capped scope.** A run started from a Hermes background terminal inherits
`hermes-worker-proc_<session>.scope` (`memory.max = 4294967296`), and every memory arm trialled inside
it measures the cap. Launch from a full session or an uncapped scope:

```sh
systemd-run --user --scope -p MemoryMax=infinity -- ./play.sh --run
```

Check the first row's `cgroup_memory_max_bytes` is empty (and `cgroup_limited` false) before reading
any memory number off a run.

**`--smaps`** reads `smaps_rollup` for the resident set's split — `smaps_rss_bytes`,
`smaps_pss_anon_bytes`, `smaps_pss_file_bytes`, `smaps_pss_shmem_bytes` (heap, mapped file, shared
memory) and `smaps_anon_huge_bytes`. It is off by default because it walks the target's page tables
under the mapping's lock, and a sampler that takes that lock while the title faults into the same
mappings is a candidate cause of the stall it is measuring. `--smaps` alone reads it every 10 s;
`--smaps-interval-sec N` sets the period (and still turns it on on its own, the switch's first shape).

**`--top-mappings M`** names the M largest mappings by `Rss` once a minute, into a sibling
`<run>.memory.mappings.log`, one JSON object a line (`start`, `end`, `size_bytes`, `rss_bytes`,
`name`) with the row's `mappings_age_sec` saying how stale the last read is. It reads the whole
`smaps` (a 3,900-mapping process costs about a millisecond), which is why it is off and why once a
minute. Use it to answer "which mapping is the 6 GB" when `--smaps`'s split says anon and you need the
one that grew.

---

## Troubleshooting

- **Host ray tracing disabled / shader compile errors**: run `./linux/setup.sh` to install the native Microsoft `d3dcompiler_47.dll`. Wine's builtin may fail on `RWByteAddressBuffer::Load4`; the old 2013 Microsoft DLL can instead fail with `X3506: unrecognized compiler target 'cs_5_1'` or `vs_5_1`. Setup recognizes that exact old version and upgrades it to Windows SDK 10.0.28000.2705, saving the original as `d3dcompiler_47.dll.old-2013`. Other native DLL versions are left untouched. Check `play.log` for `host ray tracing: on` after starting the game; DLL presence alone does not confirm shader compilation.
- **`int3` / `0x80000003` crash at startup with custom resolution**: the Series X build allocates a fixed 64 MiB 4K backbuffer arena, and a size it does not take is dropped (the title keeps its own output, the reason goes to `play.log`). The settings table's sizes are `3840x2160`, `5120x1440`, `3440x1440`, `2560x1440`, `1920x1080`, `1664x936` and `1280x720` (`crates/larp-game/src/settings.rs`); `play.sh` offers all but the last two, plus `title`, and refuses anything else. If a size still faults, start with `play.sh --set resolution=title` (or with `LARP_RESOLUTION` unset) and let the title choose: that path exports nothing, and `larp` scales the window automatically.
- **Blank/frozen window under X11 compositors (`picom`, etc.) or tiling WMs**: toggle fullscreen with your window manager or `Alt+Enter` so the compositor unredirects the swap chain window.
- **Debugging stalls or black frames**: launch with `LARP_STALL_S=5` (dumps all thread stacks on stalls) or `LARP_CAPTURE=/tmp/larp-capture` (saves presented PNGs), e.g. `LARP_STALL_S=5 ./linux/run.sh`. For a stop the log cannot explain, also run `scripts/larp_mem_sample.py` beside it ("Sampling memory pressure during a run" above): a 3 s stop that is pages coming back from swap and one that is queueing at the game-data disk look identical from inside the process.
