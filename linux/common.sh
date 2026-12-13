# Shared helpers for larp Linux build, setup, and launch scripts.
# Sourced by linux/build.sh, linux/setup.sh, and linux/run.sh.

larp_repo_root() {
  local script_dir
  script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
  (cd "$script_dir/.." && pwd -P)
}

larp_abspath() {
  local p="$1"
  if command -v realpath >/dev/null 2>&1; then
    realpath -m "$p"
  elif command -v readlink >/dev/null 2>&1; then
    readlink -f "$p" 2>/dev/null || printf '%s\n' "$p"
  else
    printf '%s\n' "$p"
  fi
}

larp_is_inside_repo() {
  local candidate repo
  candidate="$(larp_abspath "$1")"
  repo="$(larp_abspath "$2")"
  [[ "$candidate" == "$repo" || "$candidate" == "$repo/"* ]]
}

larp_toolchain_channel() {
  local repo_root="$1"
  local file="$repo_root/rust-toolchain.toml"
  local channel=""
  if [[ -f "$file" ]]; then
    channel="$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1)"
  fi
  printf '%s\n' "${channel:-1.98.1}"
}

larp_to_wine_path() {
  local abs
  abs="$(larp_abspath "$1")"
  printf 'Z:%s\n' "${abs//\//\\}"
}

# What the device under a path is, asked on the host because the guest cannot
# ask it: under Wine the volume's seek-penalty ioctl fails with
# `ERROR_NOT_SUPPORTED`, and a file handle cannot be followed to a block
# device from inside the prefix. This is the same question read off
# `/sys/block/<dev>/queue/rotational` (0: the device does not pay for seeks)
# and answered as `ssd`, `hdd` or `unknown`, which `linux/run.sh` hands to the
# layer as `LARP_DSTORAGE_DEVICE` — the host's answer that
# `LARP_DSTORAGE_SEEK_PENALTY=auto` acts on.
#
# Never fails and never guesses: a path on tmpfs, an overlay or a network
# mount has no block device to ask, and `unknown` leaves the layer on the
# volume's own answer (then on its own default). The caller runs under `set
# -e`, so every step here returns 0.
larp_device_class() {
  local path="${1:-}" src="" disk="" rota=""
  [ -n "$path" ] || { printf 'unknown\n'; return 0; }
  if command -v findmnt >/dev/null 2>&1; then
    src="$(findmnt -no SOURCE -T "$path" 2>/dev/null || true)"
  fi
  # Only a block device behind the path can be asked; anything else is no
  # answer rather than a guess.
  case "$src" in
    /dev/*) ;;
    *) printf 'unknown\n'; return 0 ;;
  esac
  # A partition's bit is its disk's: sysfs keeps it under the disk's name.
  if command -v lsblk >/dev/null 2>&1; then
    disk="$(lsblk -no PKNAME "$src" 2>/dev/null | head -n 1 || true)"
  fi
  [ -n "$disk" ] || disk="$(basename "$src")"
  if [ -r "/sys/block/$disk/queue/rotational" ]; then
    read -r rota <"/sys/block/$disk/queue/rotational" || rota=""
  elif command -v lsblk >/dev/null 2>&1; then
    rota="$(lsblk -nodn -o ROTA "$src" 2>/dev/null | head -n 1 || true)"
  fi
  case "$rota" in
    0) printf 'ssd\n' ;;
    1) printf 'hdd\n' ;;
    *) printf 'unknown\n' ;;
  esac
  return 0
}

# The run's cgroup, resolved on the host because the guest cannot see it: inside
# a cgroup with `memory.max` set, the RAM a Windows API reports is the *host's*
# available memory and says nothing about the container's budget. Measured on a
# 4 GiB scope (2026-12-13): the process sat at `memory.current` 4.29 GB with 5.7
# GB of its own pages in swap and 773,239 charges throttled at the cap, while
# `GlobalMemoryStatusEx` answered 20 GB.
#
# `/proc/self/cgroup`'s unified line (`0::…`; this box also lists a v1
# `net_cls`) is the path below the cgroup2 mount, and the mount point is read
# from `/proc/self/mountinfo` rather than assumed. Prints the scope's directory,
# or nothing — never fails and never guesses, like `larp_device_class`: no
# unified line, no cgroup2 mount or an unreadable file is no answer, and the
# layer's gates then read exactly what they read today.
larp_memory_cgroup_dir() {
  local line path="" mnt="" mp="" rest=""
  [ -r /proc/self/cgroup ] || return 0
  while IFS= read -r line; do
    case "$line" in
      0::*) path="${line#0::}" ;;
    esac
  done < /proc/self/cgroup
  [ -n "$path" ] || return 0
  if [ -r /proc/self/mountinfo ]; then
    while read -r _ _ _ _ mp rest; do
      case " $rest " in
        *" - cgroup2 "*)
          mnt="$mp"
          break
          ;;
      esac
    done < /proc/self/mountinfo
  fi
  [ -n "$mnt" ] || mnt="/sys/fs/cgroup"
  if [ "$path" = "/" ]; then
    printf '%s\n' "${mnt%/}"
  else
    printf '%s\n' "${mnt%/}${path}"
  fi
  return 0
}

# The run's cgroup memory facts, one `NAME=value` a line, for `linux/run.sh` to
# hand to the layer as `LARP_MEMORY_LIMIT_MB`, `LARP_MEMORY_USED_MB` and
# `LARP_MEMORY_CGROUP_DIR`:
#
#   dir=<path>      the scope's directory (only when it could be read)
#   limit=<MiB>     `memory.max`, when it is a finite number
#   limit=max       `memory.max` is `max`: the scope caps nothing
#   used=<MiB>      `memory.current` at the launch
#
# A field that could not be read is left out, so an absent `limit` is "the
# launcher could not see a ceiling" and the layer keeps the host's figure. The
# used figure is here as well as the path because the layer re-reads
# `memory.current` through the path — a figure fixed at the launch would be the
# used of a process that had not started yet — and this one stands in when that
# read fails. Every step returns 0: a launch never fails over this.
larp_memory_cgroup_facts() {
  local dir="" max="" cur=""
  dir="$(larp_memory_cgroup_dir)"
  [ -n "$dir" ] || return 0
  printf 'dir=%s\n' "$dir"
  if [ -r "$dir/memory.max" ]; then
    read -r max <"$dir/memory.max" || max=""
  fi
  case "$max" in
    max) printf 'limit=max\n' ;;
    ''|*[!0-9]*) ;;
    *) printf 'limit=%s\n' "$((max >> 20))" ;;
  esac
  if [ -r "$dir/memory.current" ]; then
    read -r cur <"$dir/memory.current" || cur=""
  fi
  case "$cur" in
    ''|*[!0-9]*) ;;
    *) printf 'used=%s\n' "$((cur >> 20))" ;;
  esac
  return 0
}

larp_load_config() {
  local repo_root="$1"
  local cfg="${LARP_LINUX_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/larp/linux.env}"
  local -a saved_names=()
  local -A saved_vals=()
  local var

  # Preserve caller-provided environment overrides when sourcing linux.env defaults.
  while IFS= read -r var; do
    [[ -n "$var" ]] || continue
    if [[ -n "${!var+x}" ]]; then
      saved_names+=("$var")
      saved_vals["$var"]="${!var}"
    fi
  done < <(compgen -e LARP_ || true; printf '%s\n' WINEPREFIX PROTONPATH GAMEID VKD3D_CONFIG RADV_EXPERIMENTAL)

  if [[ -f "$cfg" && "$cfg" != "/dev/null" ]]; then
    local allexport_was=0
    [[ $- == *a* ]] && allexport_was=1
    set -a
    # shellcheck source=/dev/null
    source "$cfg"
    if [[ "$allexport_was" -eq 0 ]]; then
      set +a
    fi
  fi

  for var in "${saved_names[@]}"; do
    export "$var=${saved_vals[$var]}"
  done

  if [[ -n "${LARP_HOME:-}" ]]; then
    LARP_LINUX_DATA="${LARP_LINUX_DATA:-$LARP_HOME}"
    LARP_LINUX_CACHE="${LARP_LINUX_CACHE:-$LARP_HOME/cache}"
  else
    LARP_LINUX_DATA="${LARP_LINUX_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/larp}"
    LARP_LINUX_CACHE="${LARP_LINUX_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/larp}"
  fi

  if larp_is_inside_repo "$LARP_LINUX_DATA" "$repo_root"; then
    printf 'error: LARP_LINUX_DATA (%s) must be outside the larp repo (%s) because of .larp-root.\n' "$LARP_LINUX_DATA" "$repo_root" >&2
    return 1
  fi
  if larp_is_inside_repo "$LARP_LINUX_CACHE" "$repo_root"; then
    printf 'error: LARP_LINUX_CACHE (%s) must be outside the larp repo (%s) because of .larp-root.\n' "$LARP_LINUX_CACHE" "$repo_root" >&2
    return 1
  fi

  export WINEPREFIX="${WINEPREFIX:-$LARP_LINUX_DATA/pfx}"
  if larp_is_inside_repo "$WINEPREFIX" "$repo_root"; then
    printf 'error: WINEPREFIX (%s) must be outside the larp repo (%s) because of .larp-root.\n' "$WINEPREFIX" "$repo_root" >&2
    return 1
  fi

  export LARP_LINUX_DATA
  export LARP_LINUX_CACHE
  export LARP_LINUX_DLSS_DIR="${LARP_LINUX_DLSS_DIR:-$LARP_LINUX_DATA/dlss}"
  export LARP_LINUX_LOG="${LARP_LINUX_LOG:-$LARP_LINUX_DATA/play.log}"
}

# --- the run's log (N4) ------------------------------------------------------
# `linux/run.sh` writes the layer's output to LARP_LINUX_LOG and truncates it at
# every launch, so without a name a run's only evidence is gone at the next
# start. LARP_RUN_NAME names the run, and the log is `<name>.play.log` beside the
# unnamed `play.log`: the file that run writes from its first byte, so nothing is
# copied afterwards — a 61 MB log costs this nothing — and no later launch can
# truncate it. Rotating the previous log was the other candidate; it would have
# to move that 61 MB at the moment a run starts, and would have a way to fail.
#
# A name is a file name and nothing else: it is checked here rather than trusted,
# so the variable cannot write outside the log's own directory, and a refused
# name costs the run nothing (the unnamed log is written, with a warning).
#
# The check must not be the locale's: in a UTF-8 locale bash's [A-Za-z0-9] ranges
# are collation-based, so `café` and `a½` pass there and are refused under
# LC_ALL=C. An accepted one would go verbatim into LOG_WIN, inside a .cmd whose
# redirect Wine's cmd.exe decodes as ANSI — a differently named file written while
# the tail and the exit-code read watch the intended one. LC_ALL=C makes the ranges
# the bytes the docs say, in every locale the operator runs in.
larp_run_log_name() {  # name -> 0 when it may be a file name
  local LC_ALL=C name="$1"
  [ "${#name}" -le 120 ] || return 1
  [[ "$name" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]
}

larp_run_log_path() {  # default-log run-name -> the log this run writes, on stdout
  local default="$1" name="${2:-}"
  if [ -z "$name" ]; then
    printf '%s\n' "$default"
    return 0
  fi
  if ! larp_run_log_name "$name"; then
    printf 'warning: LARP_RUN_NAME=%q is not a run name (letters, digits, dot, dash and underscore, at most 120 characters, starting with a letter or digit); this run writes %s\n' \
      "$name" "$default" >&2
    printf '%s\n' "$default"
    return 0
  fi
  printf '%s\n' "$(dirname "$default")/$name.play.log"
}

# Truncate the log the run is about to write. A log that cannot be opened is not
# a reason to lose the run: the unnamed one is tried instead, and either way the
# caller is told which path this run writes. Both refused is the one case that
# still stops a launch — there is then nowhere to put the log at all.
#
# `2>/dev/null` comes before the redirect it silences: redirections apply left to
# right, so `> log 2>/dev/null` lets bash's own "Is a directory" message (in the
# operator's language) through before stderr is pointed away.
larp_truncate_log() {  # log fallback-log -> the log truncated, on stdout
  local log="$1" fallback="$2"
  if : 2>/dev/null > "$log"; then
    printf '%s\n' "$log"
    return 0
  fi
  if [ "$log" = "$fallback" ]; then
    printf 'error: cannot write the log %s\n' "$log" >&2
    return 1
  fi
  if : 2>/dev/null > "$fallback"; then
    printf 'warning: %s cannot be written; this run writes %s instead\n' "$log" "$fallback" >&2
    printf '%s\n' "$fallback"
    return 0
  fi
  printf 'error: cannot write the log %s, or %s\n' "$log" "$fallback" >&2
  return 1
}

larp_find_proton() {
  if [[ -n "${PROTONPATH:-}" ]]; then
    if [[ -f "$PROTONPATH/proton" ]]; then
      printf '%s\n' "$PROTONPATH"
      return 0
    fi
    return 1
  fi

  local steam_roots=(
    "$HOME/.local/share/Steam"
    "$HOME/.steam/root"
    "$HOME/.steam/steam"
    "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam"
  )
  # Also discover secondary Steam library folders from libraryfolders.vdf (#720).
  local -a library_roots=()
  local -A seen_roots=()
  local root vdf lib cand
  for root in "${steam_roots[@]}"; do
    [[ -d "$root" ]] || continue
    if [[ -z "${seen_roots[$root]:-}" ]]; then
      seen_roots["$root"]=1
      library_roots+=("$root")
    fi
    for vdf in "$root/steamapps/libraryfolders.vdf" "$root/config/libraryfolders.vdf"; do
      [[ -r "$vdf" ]] || continue
      while IFS= read -r lib; do
        [[ -n "$lib" && -d "$lib" ]] || continue
        if [[ -z "${seen_roots[$lib]:-}" ]]; then
          seen_roots["$lib"]=1
          library_roots+=("$lib")
        fi
      done < <(sed -n 's/^[[:space:]]*"path"[[:space:]]*"\([^"]*\)".*/\1/p' "$vdf" | sed 's/\\\\/\//g')
    done
  done

  for root in "${library_roots[@]}"; do
    cand="$root/steamapps/common/Proton - Experimental"
    if [[ -f "$cand/proton" ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
  done

  for root in "${library_roots[@]}"; do
    while IFS= read -r cand; do
      if [[ -f "$cand/proton" ]]; then
        printf '%s\n' "$cand"
        return 0
      fi
    done < <(compgen -G "$root/steamapps/common/Proton *" 2>/dev/null | sort -r)

    while IFS= read -r cand; do
      if [[ -f "$cand/proton" ]]; then
        printf '%s\n' "$cand"
        return 0
      fi
    done < <(compgen -G "$root/compatibilitytools.d/GE-Proton*" "$root/compatibilitytools.d/proton-cachyos*" 2>/dev/null | sort -r)
  done

  while IFS= read -r cand; do
    if [[ -f "$cand/proton" ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
  done < <(compgen -G "/usr/share/steam/compatibilitytools.d/proton-*" "/usr/share/steam/compatibilitytools.d/GE-Proton*" 2>/dev/null | sort -r)

  return 1
}

larp_detect_gpu() {
  local override="${LARP_LINUX_GPU:-auto}"
  override="${override,,}"
  case "$override" in
    nvidia|amd)
      printf '%s\n' "$override"
      return 0
      ;;
  esac

  local vendor_file vendor has_nvidia=0 has_amd=0
  for vendor_file in /sys/class/drm/card*/device/vendor; do
    [[ -r "$vendor_file" ]] || continue
    vendor="$(<"$vendor_file")"
    vendor="${vendor,,}"
    case "$vendor" in
      0x10de) has_nvidia=1 ;;
      0x1002) has_amd=1 ;;
    esac
  done

  if [[ "$has_nvidia" -eq 1 ]]; then
    printf 'nvidia\n'
  elif [[ "$has_amd" -eq 1 ]]; then
    printf 'amd\n'
  else
    printf 'unknown\n'
  fi
}

larp_wine_system32_dir() {
  printf '%s/pfx/drive_c/windows/system32\n' "$WINEPREFIX"
}

larp_has_native_d3dcompiler() {
  local dll size
  dll="$(larp_wine_system32_dir)/d3dcompiler_47.dll"
  [[ -f "$dll" ]] || return 1
  if command -v stat >/dev/null 2>&1; then
    size="$(stat -c '%s' "$dll" 2>/dev/null || echo 0)"
  else
    size="$(wc -c < "$dll" 2>/dev/null || echo 0)"
  fi
  [[ "$size" -ge 1000000 ]]
}
larp_has_old_d3dcompiler() {
  local dll
  dll="$(larp_wine_system32_dir)/d3dcompiler_47.dll"
  [[ -f "$dll" ]] && [[ "$(sha256sum "$dll" | cut -d ' ' -f 1)" == "e994847e01a6f1e4cbdc5a864616ac262f67ee4f14db194984661a8d927ab7f4" ]]
}


larp_find_nvidia_wine_dir() {
  local dirs=(
    "/run/opengl-driver/lib/nvidia/wine"
    "/usr/lib/nvidia/wine"
    "/usr/lib64/nvidia/wine"
    "/usr/lib/x86_64-linux-gnu/nvidia/wine"
    "/usr/lib/x86_64-linux-gnu/GL/default/lib/nvidia/wine"
  )
  local d
  for d in "${dirs[@]}"; do
    if [[ -d "$d" ]]; then
      printf '%s\n' "$d"
      return 0
    fi
  done
  return 1
}

larp_collect_pv_paths() {
  local -a raw_paths=()
  local item existing target parent

  if [[ -n "${PRESSURE_VESSEL_FILESYSTEMS_RW:-}" ]]; then
    IFS=':' read -r -a existing <<< "$PRESSURE_VESSEL_FILESYSTEMS_RW"
    raw_paths+=("${existing[@]}")
  fi

  for item in "$@"; do
    [[ -n "$item" ]] || continue
    if [[ -e "$item" ]]; then
      if [[ -L "$item" ]]; then
        target="$(realpath -e "$item" 2>/dev/null || true)"
        if [[ -n "$target" ]]; then
          parent="$target"
          [[ -f "$parent" ]] && parent="$(dirname "$parent")"
          raw_paths+=("$parent")
        fi
      fi
      parent="$(larp_abspath "$item")"
      [[ -f "$parent" ]] && parent="$(dirname "$parent")"
      raw_paths+=("$parent")
    else
      raw_paths+=("$(larp_abspath "$item")")
    fi
  done

  local -A seen=()
  local -a filtered=()
  local p
  for p in "${raw_paths[@]}"; do
    [[ -n "$p" && "$p" != *:* ]] || continue
    case "$p" in
      /|/home|/home/*|/tmp|/tmp/*|/usr|/usr/*|/var|/var/*|/etc|/etc/*|/run|/run/*|/dev|/dev/*|/proc|/proc/*|/sys|/sys/*|/nix|/nix/*)
        continue
        ;;
    esac
    if [[ -z "${seen[$p]:-}" ]]; then
      seen["$p"]=1
      filtered+=("$p")
    fi
  done

  local IFS=':'
  printf '%s\n' "${filtered[*]:-}"
}

larp_reexec_in_nix() {
  local repo_root="$1"
  local script_path="$2"
  shift 2
  if [[ "${LARP_NO_NIX_AUTO:-0}" == "1" || "${LARP_IN_NIX_SHELL:-0}" == "1" ]]; then
    return 1
  fi
  if ! command -v nix >/dev/null 2>&1; then
    return 1
  fi
  export LARP_IN_NIX_SHELL=1
  exec nix develop "path:$repo_root" -c "$script_path" "$@"
}
