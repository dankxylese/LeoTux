#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SCRIPT_PATH="$SCRIPT_DIR/$(basename "${BASH_SOURCE[0]}")"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(larp_repo_root)"
larp_load_config "$REPO_ROOT"

# One log a run (N4). LARP_RUN_NAME names this run's log, and it is named here —
# before anything is written — so the file is the run's own from its first byte
# and no later launch can truncate it. No name: play.log, exactly as before.
# `common.sh` holds the rule, the refusal of anything that is not a file name,
# and the fallback that keeps a log that cannot be opened from costing the run.
LARP_LINUX_LOG="$(larp_run_log_path "$LARP_LINUX_LOG" "${LARP_RUN_NAME:-}")"
export LARP_LINUX_LOG

DRY_RUN=0
RUN_SETUP=0
NO_TAIL=0
PRINT_ENV=0
PROFILE="release"
GAME_ARG=""
PASS_ARGS=()

usage() {
  cat <<'EOF'
Usage: linux/run.sh [options] [game_exe_or_dir] [-- extra larp args...]

Launch an Xbox Series title via larp.exe inside Proton (umu-run).

Options:
  --dry-run                Prepare without passing --execute to larp.exe
  --setup                  Run linux/setup.sh before launching
  --profile <name>         Binary profile: release (default), diag, or tracy
  --gpu <auto|nvidia|amd>  Override GPU vendor detection
  --no-tail                Do not stream play.log to stdout while running
  --print-env              Print resolved environment and command, then exit
  -h, --help               Show this help message
EOF
}

ORIG_ARGS=("$@")
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --setup)
      RUN_SETUP=1
      shift
      ;;
    --profile)
      if [[ $# -lt 2 ]]; then
        printf 'error: --profile requires an argument.\n' >&2
        exit 1
      fi
      PROFILE="$2"
      shift 2
      ;;
    --gpu)
      if [[ $# -lt 2 ]]; then
        printf 'error: --gpu requires auto, nvidia, or amd.\n' >&2
        exit 1
      fi
      export LARP_LINUX_GPU="$2"
      shift 2
      ;;
    --no-tail)
      NO_TAIL=1
      shift
      ;;
    --print-env)
      PRINT_ENV=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      PASS_ARGS+=("$@")
      break
      ;;
    -*)
      PASS_ARGS+=("$1")
      shift
      ;;
    *)
      if [[ -z "$GAME_ARG" ]]; then
        GAME_ARG="$1"
      else
        PASS_ARGS+=("$1")
      fi
      shift
      ;;
  esac
done

case "$PROFILE" in
  release|diag|tracy) ;;
  *)
    printf 'error: invalid profile "%s" (expected release, diag, or tracy).\n' "$PROFILE" >&2
    exit 1
    ;;
esac

if [[ "$RUN_SETUP" -eq 1 && "$PRINT_ENV" -eq 0 ]]; then
  "$SCRIPT_DIR/setup.sh"
fi

if [[ "$PRINT_ENV" -eq 0 ]] && ! command -v umu-run >/dev/null 2>&1; then
  larp_reexec_in_nix "$REPO_ROOT" "$SCRIPT_PATH" "${ORIG_ARGS[@]}" || true
  printf 'error: umu-run is required to launch larp under Proton.\n' >&2
  printf 'Install umu-launcher or run: nix develop "path:%s"\n' "$REPO_ROOT" >&2
  exit 1
fi

GAME_INPUT="${GAME_ARG:-${LARP_GAME_EXE:-}}"
if [[ -z "$GAME_INPUT" ]]; then
  printf 'error: no game executable specified.\n' >&2
  printf 'Pass /path/to/game_scarlett_master.exe or set LARP_GAME_EXE in ~/.config/larp/linux.env.\n' >&2
  exit 1
fi

if [[ -d "$GAME_INPUT" ]]; then
  if [[ -f "$GAME_INPUT/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game_scarlett_master.exe"
  elif [[ -f "$GAME_INPUT/game/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game/game_scarlett_master.exe"
  else
    printf 'error: could not find game_scarlett_master.exe inside directory "%s".\n' "$GAME_INPUT" >&2
    exit 1
  fi
else
  GAME_EXE="$GAME_INPUT"
fi

if [[ ! -f "$GAME_EXE" ]]; then
  printf 'error: game executable not found: %s\n' "$GAME_EXE" >&2
  exit 1
fi
GAME_EXE="$(larp_abspath "$GAME_EXE")"
GAME_DIR="$(dirname "$GAME_EXE")"

LARP_EXE="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/larp.exe"
if [[ ! -f "$LARP_EXE" && -f "$REPO_ROOT/bin/larp.exe" ]]; then
  # Release package layout: prebuilt binary beside the linux/ folder.
  LARP_EXE="$REPO_ROOT/bin/larp.exe"
fi
if [[ ! -f "$LARP_EXE" ]]; then
  printf 'error: larp.exe not found at %s\n' "$LARP_EXE" >&2
  printf 'Build it first with: %s/build.sh%s, or use a release package (bin/larp.exe).\n' "$SCRIPT_DIR" "$([[ "$PROFILE" == "release" ]] || printf ' --%s' "$PROFILE")" >&2
  exit 1
fi

PROTON_DIR="$(larp_find_proton || true)"
if [[ -z "$PROTON_DIR" ]]; then
  printf 'error: no Steam Proton installation found. Set PROTONPATH=/path/to/proton.\n' >&2
  exit 1
fi

if [[ ! -f "$WINEPREFIX/pfx/system.reg" ]]; then
  printf 'warning: Proton prefix %s is not initialized yet; run %s/setup.sh first for best results.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
elif larp_has_old_d3dcompiler; then
  printf 'warning: d3dcompiler_47.dll is an outdated 2013 version; run %s/setup.sh to update it for host ray tracing.\n' "$SCRIPT_DIR" >&2
elif ! larp_has_native_d3dcompiler; then
  printf 'warning: native d3dcompiler_47.dll is not installed in %s/pfx; host ray tracing will stay disabled until %s/setup.sh runs.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
fi

if [[ -n "${LARP_RESOLUTION:-}" ]]; then
  # The arena is sized for 4K, but a size the title does not take is dropped
  # rather than fatal: say so, and leave the reason to play.log.
  printf 'warning: LARP_RESOLUTION=%s is set; the Series X 64 MiB backbuffer arena is sized for 4K, and a size the title does not take is dropped (the reason is in play.log).\n' "$LARP_RESOLUTION" >&2
fi

GPU_VENDOR="$(larp_detect_gpu)"
CPUS="$(nproc 2>/dev/null || echo 8)"
PRELOAD_DEFAULT="$(( (CPUS * 3) / 4 ))"
[[ "$PRELOAD_DEFAULT" -lt 4 ]] && PRELOAD_DEFAULT=4
[[ "$PRELOAD_DEFAULT" -gt 18 ]] && PRELOAD_DEFAULT=18

DSTORAGE_DEFAULT="$(( (CPUS * 2) / 3 ))"
[[ "$DSTORAGE_DEFAULT" -lt 4 ]] && DSTORAGE_DEFAULT=4
[[ "$DSTORAGE_DEFAULT" -gt 16 ]] && DSTORAGE_DEFAULT=16

export GAMEID="${GAMEID:-umu-default}"
export PROTONPATH="$PROTON_DIR"
# When LARP_PIPELINE_BLOBS=0 (#732 RADV/RDNA2 workaround), avoid forcing
# vkd3d-proton's pipeline_library_app_cache unless the user set VKD3D_CONFIG.
_blobs_lower="${LARP_PIPELINE_BLOBS:-1}"
_blobs_lower="${_blobs_lower,,}"
if [[ "$_blobs_lower" != "0" && "$_blobs_lower" != "off" ]]; then
  export VKD3D_CONFIG="${VKD3D_CONFIG:-pipeline_library_app_cache}"
fi

export LARP_CACHE_DIR="${LARP_CACHE_DIR:-$(larp_to_wine_path "$LARP_LINUX_CACHE")}"
export LARP_DATA_DIR="${LARP_DATA_DIR:-$(larp_to_wine_path "$LARP_LINUX_DATA/data")}"

SHADER_REPLACE_DIR="$REPO_ROOT/target/shader-replace"
if [[ ! -d "$SHADER_REPLACE_DIR" && -d "$REPO_ROOT/bin/shader-replace" ]]; then
  # Release package layout.
  SHADER_REPLACE_DIR="$REPO_ROOT/bin/shader-replace"
fi
if [[ -d "$SHADER_REPLACE_DIR" && -z "${LARP_SHADER_REPLACE:-}" ]]; then
  export LARP_SHADER_REPLACE
  LARP_SHADER_REPLACE="$(larp_to_wine_path "$SHADER_REPLACE_DIR")"
fi

export LARP_FRAME_RATE="${LARP_FRAME_RATE:-60}"
# Leave LARP_PRELOAD_THREADS unset unless the user chose one so larp's
# RAM- and UMA-aware worker cap protects 16 GB systems and handhelds (#456, #755).
export LARP_DSTORAGE_WORKERS="${LARP_DSTORAGE_WORKERS:-$DSTORAGE_DEFAULT}"
export LARP_DSTORAGE_STAGING_MB="${LARP_DSTORAGE_STAGING_MB:-128}"
export LARP_DSTORAGE_CACHE_GB="${LARP_DSTORAGE_CACHE_GB:-64}"
# The three dense-scene switches measured on 2026-12-17 are on by default
# (T30-27): the host float fast bits 3+4 (a documented fast-math lowering),
# the fed heap written in place where the device supports it (staging
# otherwise) and title queue calls on their own thread. A value from the
# environment or linux.env wins; 0 turns each off. LARP_COPY_WAIT_SMART stays
# off: 0 skips in the dense scene and its failure mode is a race.
export LARP_HOST_FLOAT="${LARP_HOST_FLOAT:-24}"
export LARP_FED_GPU_UPLOAD="${LARP_FED_GPU_UPLOAD:-1}"
export LARP_SUBMIT_AHEAD="${LARP_SUBMIT_AHEAD:-1}"
export LARP_INPLACE_OBJECTS="${LARP_INPLACE_OBJECTS:-1}"
# The shader optimiser mask is a launcher default too: 127 + bits 2048/4096
# (the s33-opt6271 arm; the combined `s34-combined-1` repeat read 32.35 ms
# against 33.15). Bit 1024, native-16, is opt-in and its device probe fails on
# this host; the environment or linux.env wins, as for the switches above.
export LARP_SHADER_OPT="${LARP_SHADER_OPT:-6271}"
# The mip cache ceiling default is 3072 MiB (the s33-mips3072 arm: 0.00 mips
# dropped a frame against 89.9 at 2048); the environment or linux.env wins.
export LARP_KEPT_MIPS_MB="${LARP_KEPT_MIPS_MB:-3072}"
# The dump's device, asked here because the guest cannot: Wine refuses the
# volume's seek-penalty ioctl, so `LARP_DSTORAGE_SEEK_PENALTY=auto` has no
# answer inside the prefix. This is the same fact read off
# `/sys/block/<dev>/queue/rotational` before the guest starts (`ssd`, `hdd`,
# or `unknown` when the path has no block device behind it) — the answer the
# pool's start line then names as the reason for its read-handle arm.
export LARP_DSTORAGE_DEVICE="${LARP_DSTORAGE_DEVICE:-$(larp_device_class "$GAME_DIR")}"

# The run's own memory budget, asked here for the same reason: inside a cgroup
# with `memory.max` set, the RAM the layer asks Windows for is the *host's*, and
# every gate on it (the idle sweep for host copies, `LARP_HOST_RAM_FLOOR_MB`)
# then decides on a figure the run cannot spend. Measured on a 4 GiB scope: 20 GB
# read while the process sat pinned at the cap. `common.sh` holds the resolution
# (`/proc/self/cgroup`'s unified line, then the scope's files); here it becomes
# three facts for the layer — the ceiling, the used figure at the launch, and
# the scope itself, as a path the guest can open, so `memory.current` is re-read
# as the run grows. A value set by hand wins, as for `LARP_DSTORAGE_DEVICE`, and
# `LARP_MEMORY_LIMIT_MB=0` says to ignore any ceiling. Nothing here can fail a
# launch: an unreadable scope exports nothing and the gates read as they did.
MEMORY_DIR=""
MEMORY_LIMIT=""
MEMORY_USED=""
while IFS='=' read -r memory_key memory_value; do
  case "$memory_key" in
    dir) MEMORY_DIR="$memory_value" ;;
    limit) MEMORY_LIMIT="$memory_value" ;;
    used) MEMORY_USED="$memory_value" ;;
  esac
done < <(larp_memory_cgroup_facts)
MEMORY_LIMIT="${LARP_MEMORY_LIMIT_MB:-$MEMORY_LIMIT}"
MEMORY_USED="${LARP_MEMORY_USED_MB:-$MEMORY_USED}"
if [[ -n "$MEMORY_LIMIT" ]]; then
  export LARP_MEMORY_LIMIT_MB="$MEMORY_LIMIT"
fi
if [[ -n "$MEMORY_USED" ]]; then
  export LARP_MEMORY_USED_MB="$MEMORY_USED"
fi
if [[ -n "$MEMORY_DIR" ]]; then
  export LARP_MEMORY_CGROUP_DIR="${LARP_MEMORY_CGROUP_DIR:-$(larp_to_wine_path "$MEMORY_DIR")}"
fi

dlss_symlinks=()
case "$GPU_VENDOR" in
  nvidia)
    export PROTON_FORCE_NVAPI="${PROTON_FORCE_NVAPI:-1}"
    export VKD3D_FILTER_DEVICE_NAME="${VKD3D_FILTER_DEVICE_NAME:-NVIDIA}"
    export DXVK_FILTER_DEVICE_NAME="${DXVK_FILTER_DEVICE_NAME:-NVIDIA}"
    export __GL_SHADER_DISK_CACHE="${__GL_SHADER_DISK_CACHE:-1}"
    export __GL_SHADER_DISK_CACHE_SKIP_CLEANUP="${__GL_SHADER_DISK_CACHE_SKIP_CLEANUP:-1}"
    export __GL_SHADER_DISK_CACHE_PATH="${__GL_SHADER_DISK_CACHE_PATH:-$LARP_LINUX_CACHE/gl-shader-cache}"

    if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlss.dll" ]]; then
      export LARP_DLSS_PATH="${LARP_DLSS_PATH:-$(larp_to_wine_path "$LARP_LINUX_DLSS_DIR")}"
      export LARP_UPSCALER="${LARP_UPSCALER:-dlss}"
      export LARP_UPSCALER_SCALE="${LARP_UPSCALER_SCALE:-balanced}"
      export LARP_REFLEX="${LARP_REFLEX:-boost}"
      dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlss.dll")
      if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlssg.dll" ]]; then
        export LARP_FRAME_GENERATION="${LARP_FRAME_GENERATION:-2x}"
        export LARP_FRAME_GENERATOR="${LARP_FRAME_GENERATOR:-dlss}"
        dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlssg.dll")
      fi
      if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlssd.dll" ]]; then
        dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlssd.dll")
      fi
    fi
    ;;
  amd)
    export AMD_VULKAN_ICD="${AMD_VULKAN_ICD:-RADV}"
    if [[ "${LARP_RADV_TRANSFER_QUEUE:-0}" == "1" ]]; then
      case ",${RADV_EXPERIMENTAL:-}," in
        *,transfer_queue,*) ;;
        ,,) export RADV_EXPERIMENTAL="transfer_queue" ;;
        *) export RADV_EXPERIMENTAL="${RADV_EXPERIMENTAL},transfer_queue" ;;
      esac
    fi
    if [[ -n "${LARP_FSR_PATH:-}" ]]; then
      export LARP_UPSCALER="${LARP_UPSCALER:-fsr}"
      export LARP_UPSCALER_SCALE="${LARP_UPSCALER_SCALE:-balanced}"
    fi
    ;;
esac

PV_RW="$(larp_collect_pv_paths \
  "$REPO_ROOT" \
  "$GAME_DIR" \
  "$LARP_LINUX_DATA" \
  "$LARP_LINUX_CACHE" \
  "$WINEPREFIX" \
  "$LARP_LINUX_DLSS_DIR" \
  "${dlss_symlinks[@]}")"
if [[ -n "$PV_RW" ]]; then
  export PRESSURE_VESSEL_FILESYSTEMS_RW="$PV_RW"
fi

LARP_EXE_WIN="$(larp_to_wine_path "$LARP_EXE")"
GAME_EXE_WIN="$(larp_to_wine_path "$GAME_EXE")"
LOG_WIN="$(larp_to_wine_path "$LARP_LINUX_LOG")"

RUN_ARGS=("run" "$GAME_EXE_WIN")
if [[ "$DRY_RUN" -eq 0 ]]; then
  RUN_ARGS+=("--execute")
fi
RUN_ARGS+=("${PASS_ARGS[@]}")

if [[ "$PRINT_ENV" -eq 1 ]]; then
  # The name is shown only when it is in force: a refused one is warned about once on
  # stderr (larp_run_log_path), and printing it beside a LOG_WIN that names play.log
  # would read as if this run used it. `printf -v` with %q for the refused name, because
  # the value came from the environment and may hold a newline: one name, one line.
  RUN_NAME_SHOWN=""
  if [[ -n "${LARP_RUN_NAME:-}" ]]; then
    if larp_run_log_name "$LARP_RUN_NAME"; then
      printf -v RUN_NAME_SHOWN '%s' "$LARP_RUN_NAME"
    else
      printf -v RUN_NAME_SHOWN '%q (refused: not a file name; this run writes %s)' \
        "$LARP_RUN_NAME" "${LARP_LINUX_LOG##*/}"
    fi
  fi
  cat <<EOF
GPU vendor:                   $GPU_VENDOR
PROTONPATH:                   $PROTONPATH
WINEPREFIX:                   $WINEPREFIX
LARP_LINUX_DATA:              $LARP_LINUX_DATA
LARP_LINUX_CACHE:             $LARP_LINUX_CACHE
PRESSURE_VESSEL_FILESYSTEMS_RW=${PRESSURE_VESSEL_FILESYSTEMS_RW:-}
LARP_CACHE_DIR:               $LARP_CACHE_DIR
LARP_DATA_DIR:                $LARP_DATA_DIR
LARP_SHADER_REPLACE:          ${LARP_SHADER_REPLACE:-}
LARP_DLSS_PATH:               ${LARP_DLSS_PATH:-}
LARP_UPSCALER:                ${LARP_UPSCALER:-}
LARP_UPSCALER_SCALE:          ${LARP_UPSCALER_SCALE:-}
LARP_FRAME_GENERATION:        ${LARP_FRAME_GENERATION:-}
LARP_FRAME_GENERATOR:         ${LARP_FRAME_GENERATOR:-}
LARP_REFLEX:                  ${LARP_REFLEX:-}
LARP_DISPLAY_MODE:            ${LARP_DISPLAY_MODE:-}
LARP_PRELOAD_THREADS:         ${LARP_PRELOAD_THREADS:-}
LARP_DSTORAGE_WORKERS:        $LARP_DSTORAGE_WORKERS
LARP_DSTORAGE_DEVICE:         $LARP_DSTORAGE_DEVICE
LARP_HOST_FLOAT:              $LARP_HOST_FLOAT
LARP_FED_GPU_UPLOAD:          $LARP_FED_GPU_UPLOAD
LARP_SUBMIT_AHEAD:            $LARP_SUBMIT_AHEAD
LARP_INPLACE_OBJECTS:         $LARP_INPLACE_OBJECTS
LARP_SHADER_OPT:              $LARP_SHADER_OPT
LARP_KEPT_MIPS_MB:            $LARP_KEPT_MIPS_MB
LARP_MEMORY_LIMIT_MB:         ${LARP_MEMORY_LIMIT_MB:-}
LARP_MEMORY_USED_MB:          ${LARP_MEMORY_USED_MB:-}
LARP_MEMORY_CGROUP_DIR:       ${LARP_MEMORY_CGROUP_DIR:-}
LARP_EXE_WIN:                 $LARP_EXE_WIN
GAME_EXE_WIN:                 $GAME_EXE_WIN
LARP_RUN_NAME:                $RUN_NAME_SHOWN
LOG_WIN:                      $LOG_WIN
EOF
  exit 0
fi

mkdir -p "$(dirname "$LARP_LINUX_LOG")" "$LARP_LINUX_DATA/data" "$LARP_LINUX_CACHE/gl-shader-cache"
# The log this run writes, truncated here and nowhere else. A log that cannot be
# opened never costs the run (N4): the unnamed play.log is taken instead and the
# warning says so. LOG_WIN is recomputed because the tail below and the batch
# file both follow the path this settles on.
LARP_LINUX_LOG="$(larp_truncate_log "$LARP_LINUX_LOG" "$LARP_LINUX_DATA/play.log")"
export LARP_LINUX_LOG
LOG_WIN="$(larp_to_wine_path "$LARP_LINUX_LOG")"

BATCH_ARGS=()
for arg in "${RUN_ARGS[@]}"; do
  # Quote any argument that contains spaces for cmd.exe.
  if [[ "$arg" == *[[:space:]]* ]]; then
    BATCH_ARGS+=("\"$arg\"")
  else
    BATCH_ARGS+=("$arg")
  fi
done

BATCH_FILE="$(mktemp -p "$LARP_LINUX_CACHE" larp-launch.XXXXXX.cmd)"
BATCH_WIN="$(larp_to_wine_path "$BATCH_FILE")"

cat > "$BATCH_FILE" <<EOF
@echo off
"$LARP_EXE_WIN" ${BATCH_ARGS[*]} > "$LOG_WIN" 2>&1
set LARP_RC=%ERRORLEVEL%
echo [larp exited with code %LARP_RC%] >> "$LOG_WIN"
exit /b %LARP_RC%
EOF

TAIL_PID=""
cleanup() {
  if [[ -n "$TAIL_PID" ]]; then
    kill "$TAIL_PID" 2>/dev/null || true
    wait "$TAIL_PID" 2>/dev/null || true
  fi
  rm -f "$BATCH_FILE"
}
trap cleanup EXIT

if [[ "$NO_TAIL" -eq 0 ]]; then
  tail -n +1 -f "$LARP_LINUX_LOG" &
  TAIL_PID=$!
fi

set +e
umu-run cmd /c "$BATCH_WIN"
UMU_RC=$?
set -e

sleep 0.2
LARP_RC="$(sed -n 's/^\[larp exited with code \([0-9-]*\)\].*/\1/p' "$LARP_LINUX_LOG" | tail -n 1 | tr -d '\r')"

if [[ "$UMU_RC" -ne 0 ]]; then
  exit "$UMU_RC"
fi
if [[ -n "$LARP_RC" && "$LARP_RC" -ne 0 ]]; then
  exit "$LARP_RC"
fi
