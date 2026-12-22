#!/usr/bin/env bash
# play.sh — a slim launcher for the larp runtime.
#
# Composes the LARP_* environment and runs linux/run.sh, keeping settings in
# ${XDG_CONFIG_HOME:-~/.config}/leotux/play.conf. No arguments opens a menu.
#
#   ./play.sh                                   menu
#   ./play.sh --run                             start with the saved settings
#   ./play.sh --warm --run                      warm the pipeline cache only: compile
#                                               what earlier runs listed, write the
#                                               blobs, exit before any input (never
#                                               saved; the next start is a normal run)
#   ./play.sh --set fg=2x --set cap=30 --run    change settings (saved), then start
#   ./play.sh --set resolution=2560x1440 --print   show the command, save nothing
#   ./play.sh --show                            the saved settings (with --set: saves
#                                               first, so what it prints is kept)
#   ./play.sh --self-test                       check the composed command and the
#                                               validation, start nothing
#
# Values, and the one table each is checked against:
#   game <path>                 console series-x|series-s
#   resolution 3840x2160|5120x1440|2560x1440|1920x1080|3440x1440|title
#   gpu auto|amd|nvidia         upscaler auto|off|fsr|dlss|dittosr
#   scale native|ultra-quality|quality|balanced|performance
#   fg off|2x|3x|4x             generator fsr|dlss|mvfg|ditto
#   overlay 0|1                 cap 30|40|60
#   preload auto|1..32          budget off|ms (pipeline wait budget, every ask, 8)
#   workers auto|1..64          priority auto|normal|below  (dstorage pool)
#   mips auto|0..65536          the mip cache ceiling, MiB (LARP_KEPT_MIPS_MB)
#   coalesce 0|1                dedupe 0|1  (dstorage merge, texture dedupe)
#   extra: space-separated argv words
#
# The defaults are the reference configuration — run `tenlanes-1`, the best
# measured run (docs/knowledge-base/run-performance-tracker.md): four dstorage
# workers at below priority, coalescing on, and the mip cache at 3,072 MiB
# (the `s33-mips3072` arm: median 32.90 ms, buckets 31.9/34.9/40.2 against
# 33.7/38.0/44.7, dropped 0.00 a frame against 89.9 at 2,048; owner: no
# pop-in). Texture dedupe is off (it measured inert, and a mistake in it is a
# stale level rather than a slow frame); the best run had it on, so
# `--set dedupe=1` is that arm. `auto` on workers, priority and mips exports
# nothing, so `linux/run.sh` and its environment file
# (~/.config/larp/linux.env) decide — run.sh defaults the mip ceiling to
# 3,072 MiB too, the env file wins over that, and the card-derived 128-512 MiB
# applies only to a start that sets neither. Coalesce and dedupe take 0/1
# only; both were measured inert on this title.
#
# The three dense-scene switches from the 2026-12-17 batch-4 arms are on too:
# LARP_HOST_FLOAT=24 (bits 3+4: the plain legacy_mul product and the f16 NaN
# arm dropped — a documented fast-math lowering), LARP_FED_GPU_UPLOAD=1 (the
# fed heap written in place where the device supports it, staging otherwise)
# and LARP_SUBMIT_AHEAD=1 (title queue calls on their own thread); with them
# LARP_INPLACE_OBJECTS=1 (buffer objects and taken buffers written in place in
# mapped GPU_UPLOAD heaps — the 30 fps dense-spot arm, `dense-inplace-1`). The
# shader optimiser mask is on at LARP_SHADER_OPT=6271 (the `s33-opt6271` arm:
# median 32.75 ms, buckets 29.9/34.6/40.5; owner: felt good; the combined
# `s34-combined-1` repeat read 32.35 ms against 33.15) — the established
# passes (127) plus bits 2048 and 4096; the native-16 bit 1024 is NOT part of
# it (its device probe fails on this host). A value in the environment or
# ~/.config/larp/linux.env wins; LARP_HOST_FLOAT=0, LARP_FED_GPU_UPLOAD=0,
# LARP_SUBMIT_AHEAD=0, LARP_INPLACE_OBJECTS=0 and LARP_SHADER_OPT=127 turn
# each back off.
# LARP_COPY_WAIT_SMART stays off: 0 skips in the dense scene and its failure
# mode is a race.
#
# Ray tracing has no switch and cannot have one: the title gets the layer's own
# D3D12.X device, which answers D3D12_OPTIONS5 with E_NOTIMPL, and ray tracing
# is inherent to the series-x profile. rt=off is refused with that explanation.

set -uo pipefail

# A symlinked play.sh must still find linux/run.sh, so resolve the link first.
REPO="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd -P)"
CONF_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/leotux"
CONF="$CONF_DIR/play.conf"

# One table per setting: validate(), the menu prompt and --self-test all read
# these, so a word cannot be accepted in one place and unknown in another.
# 5120x1440 is the v1.1.8 settings table's second entry (ultrawide, native).
SIZES=( 3840x2160 5120x1440 2560x1440 1920x1080 3440x1440 )
CONSOLES=( series-x series-s )
GPUS=( auto amd nvidia )
UPSCALERS=( auto off fsr dlss dittosr )
SCALES=( native ultra-quality quality balanced performance )
FGS=( off 2x 3x 4x )
GENERATORS=( fsr dlss mvfg ditto )
CAPS=( 30 40 60 )
BUDGETS=( off 4 8 12 16 )
KEYS=( game console resolution gpu upscaler scale fg generator rt overlay cap preload budget workers priority mips coalesce dedupe extra )

declare -A CFG=(
  [game]=""
  [console]=series-x
  [resolution]=3840x2160
  [gpu]=auto
  [upscaler]=auto
  [scale]=quality
  [fg]=off
  [generator]=fsr
  [rt]=auto
  [overlay]=0
  [cap]=60
  [preload]=""
  [budget]=8
  # The reference run's arms (tenlanes-1, the best measured): see the header.
  # mips is the s33-mips3072 arm (32.90 ms, 0.00 dropped a frame), not
  # tenlanes-1's 2,048.
  [workers]=4
  [priority]=below
  [mips]=3072
  [coalesce]=1
  # Off by default: measured inert on this title, and its failure mode is a stale
  # level on the card rather than a slow frame. The best run had it on; the
  # setting is one --set away (`dedupe=1`).
  [dedupe]=0
  [extra]=""
)

die() { printf 'play: %s\n' "$*" >&2; exit 2; }
warn() { printf 'play: %s\n' "$*" >&2; }

in_list() {
  local needle="$1" x
  shift
  for x in "$@"; do [ "$x" = "$needle" ] && return 0; done
  return 1
}

# Keys in a damaged play.conf, with the message validate() would have died on.
# A repair run (--set/--game) loads the file leniently so it can name what is
# wrong or let --set replace it; any other run is fatal at load, as before.
declare -A BADKEY=()
LENIENT=0

bad() { # key value expected [source]
  local msg="${4:+$4: }$1=$2 is not a value this setting takes; expected: $3"
  if [ "$LENIENT" = 1 ]; then BADKEY[$1]="$msg"; return 1; fi
  die "$msg"
}

# Called once the arguments are handled: nothing below may use a value that
# failed, and a --set that repaired its key has already cleared it above.
check_bad() {
  [ "${#BADKEY[@]}" -eq 0 ] && return 0
  local k
  for k in "${KEYS[@]}"; do
    [ -n "${BADKEY[$k]:-}" ] && printf 'play: %s\n' "${BADKEY[$k]}" >&2
  done
  printf 'play: %s has values this launcher cannot use; repair each with --set <key>=<value>, all in one run (--help lists them)\n' "$CONF" >&2
  exit 2
}

load_conf() {
  [ -f "$CONF" ] || return 0
  local line k v
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    k="${line%%=*}"; v="${line#*=}"
    in_list "$k" "${KEYS[@]}" || continue   # an unknown key is dropped
    CFG[$k]="$v"
  done < "$CONF"
  if [ "$REPAIR" = 1 ]; then
    LENIENT=1
    for k in "${KEYS[@]}"; do validate "$k" "${CFG[$k]}" "$CONF" || :; done
    LENIENT=0
    normalize
  else
    validate_all "$CONF"
  fi
}

save_conf() {
  mkdir -p "$CONF_DIR" || die "cannot make $CONF_DIR"
  local k
  : > "$CONF"
  for k in "${KEYS[@]}"; do printf '%s=%s\n' "$k" "${CFG[$k]}" >> "$CONF"; done
}

validate() {
  local k="$1" v="$2" from="${3:-}" want
  case "$k" in
    game|extra) return 0 ;;
    console)    want="${CONSOLES[*]}";   in_list "$v" "${CONSOLES[@]}"   || bad "$k" "$v" "$want" "$from" ;;
    resolution) in_list "$v" title "${SIZES[@]}"                          || bad "$k" "$v" "title ${SIZES[*]}" "$from" ;;
    gpu)        want="${GPUS[*]}";       in_list "$v" "${GPUS[@]}"       || bad "$k" "$v" "$want" "$from" ;;
    upscaler)   want="${UPSCALERS[*]}";  in_list "$v" "${UPSCALERS[@]}"  || bad "$k" "$v" "$want" "$from" ;;
    scale)      want="${SCALES[*]}";     in_list "$v" "${SCALES[@]}"     || bad "$k" "$v" "$want" "$from" ;;
    fg)         want="${FGS[*]}";        in_list "$v" "${FGS[@]}"        || bad "$k" "$v" "$want" "$from" ;;
    generator)  want="${GENERATORS[*]}"; in_list "$v" "${GENERATORS[@]}" || bad "$k" "$v" "$want" "$from" ;;
    rt)         [ "$v" = auto ] || bad "$k" "$v" "auto (no switch exists: the title's layer device answers D3D12_OPTIONS5 with E_NOTIMPL; RT is inherent to series-x)" "$from" ;;
    overlay)    in_list "$v" 0 1                                         || bad "$k" "$v" "0 1" "$from" ;;
    cap)        want="${CAPS[*]}";       in_list "$v" "${CAPS[@]}"       || bad "$k" "$v" "$want" "$from" ;;
    preload)    [ -z "$v" ] || [ "$v" = auto ] \
                  || { [[ "$v" =~ ^[0-9]+$ ]] && (( v >= 1 && v <= 32 )); } \
                  || bad "$k" "$v" "auto or 1..32" "$from" ;;
    budget)     [ "$v" = off ] || { [[ "$v" =~ ^[0-9]+$ ]] && (( v >= 0 && v <= 200 )); } \
                  || bad "$k" "$v" "off or 0..200" "$from" ;;
    workers)    [ "$v" = auto ] || { [[ "$v" =~ ^[0-9]+$ ]] && (( v >= 1 && v <= 64 )); } \
                  || bad "$k" "$v" "auto or 1..64" "$from" ;;
    priority)   [ "$v" = auto ] || in_list "$v" normal below \
                  || bad "$k" "$v" "auto, normal or below (the layer reads any other word as normal, so the launcher refuses instead)" "$from" ;;
    mips)       [ "$v" = auto ] || { [[ "$v" =~ ^[0-9]+$ ]] && (( v >= 0 && v <= 65536 )); } \
                  || bad "$k" "$v" "auto or 0..65536 (MiB)" "$from" ;;
    coalesce|dedupe)
                in_list "$v" 0 1 || bad "$k" "$v" "0 or 1" "$from" ;;
    *)          die "unknown setting '$k' (${KEYS[*]})" ;;
  esac
}

# Empty preload means "larp's own count, by CPU and memory": LARP_PRELOAD_THREADS
# is then not exported at all, so the layer's RAM- and UMA-aware cap applies.
normalize() { [ "${CFG[preload]}" = auto ] && CFG[preload]=""; return 0; }

validate_all() {
  local k
  for k in "${KEYS[@]}"; do validate "$k" "${CFG[$k]}" "${1:-}"; done
  normalize
}

# The layer's LARP_UPSCALER_SCALE takes the option's own words as well as a
# number in 0.33..=1.0 (crates/larp-hle/src/settings.rs). The launcher still
# sends the number each word names (crates/larp-game/src/settings.rs), so a
# build older than the word form takes it too.
scale_value() {
  case "${CFG[scale]}" in
    native)        printf '1.0' ;;
    ultra-quality) printf '0.77' ;;
    quality)       printf '0.6667' ;;
    balanced)      printf '0.58' ;;
    performance)   printf '0.5' ;;
    *)             die "scale: '${CFG[scale]}' has no number" ;;
  esac
}

detect_vendor() {
  # The setting the launcher is about to pass as --gpu wins: an explicit vendor
  # must not be contradicted by what the launcher picks for frame generation.
  case "${CFG[gpu]:-auto}" in amd|nvidia) printf '%s' "${CFG[gpu]}"; return 0 ;; esac
  case "${LARP_LINUX_GPU:-}" in amd|nvidia) printf '%s' "$LARP_LINUX_GPU"; return 0 ;; esac
  local v
  for v in /sys/class/drm/card*/device/vendor; do
    [ -r "$v" ] || continue
    case "$(cat "$v" 2>/dev/null)" in
      0x10de) printf nvidia; return 0 ;;
      0x1002) printf amd; return 0 ;;
    esac
  done
  printf unknown
}

# The upscaler frame generation gets when the user named none.
pick_upscaler() {
  case "$(detect_vendor)" in nvidia) printf 'dlss' ;; *) printf 'fsr' ;; esac
}

set_one() {
  local kv="$1" k v
  k="${kv%%=*}"; v="${kv#*=}"
  [ "$k" = "$kv" ] && die "--set needs key=value"
  validate "$k" "$v"
  CFG[$k]="$v"
  unset 'BADKEY[$k]'        # a good --set repairs a value refused at load
  normalize
  # Frame generation needs an upscaler to hang its generated frames on.
  if [ "$k" = fg ] && [ "$v" != off ] \
     && { [ "${CFG[upscaler]}" = off ] || [ "${CFG[upscaler]}" = auto ]; }; then
    CFG[upscaler]="$(pick_upscaler)"
    FG_PICKED=1
    warn "frame generation needs an upscaler; upscaler set to ${CFG[upscaler]}"
  fi
  if [ "$k" = upscaler ]; then
    FG_PICKED=0
    if { [ "$v" = off ] || [ "$v" = auto ]; } && [ "${CFG[fg]}" != off ]; then
      CFG[fg]=off
      warn "upscaler $v turns frame generation off"
    fi
  fi
  # The vendor just named re-picks an upscaler the launcher chose itself, so
  # `--set fg=2x --set gpu=nvidia` and the reverse order end the same way.
  if [ "$k" = gpu ] && [ "${FG_PICKED:-0}" = 1 ] && [ "${CFG[fg]}" != off ]; then
    CFG[upscaler]="$(pick_upscaler)"
    warn "gpu=$v: upscaler for frame generation set to ${CFG[upscaler]}"
  fi
  return 0
}

fsr_ready() { [ -n "${LARP_FSR_PATH:-}" ]; }

dittosr_ready() {
  [ -n "${LARP_DITTOSR_PATH:-}" ] && return 0
  local d="${CFG[game]}"
  [ -n "$d" ] || return 1
  [ -d "$d" ] || d="$(dirname "$d")"
  [ -e "$d/dittosr/amd_fidelityfx_dx12.dll" ]
}

# A value the user's linux.env sets for one of the switches the launcher
# defaults. `linux/run.sh` sources that file through `larp_load_config`
# (linux/common.sh), where a value from the caller's environment still wins;
# read it the same way here, so `--print` composes what the run will use and a
# linux.env value beats the launcher's default. /dev/null (the tests' setting)
# and an absent file answer nothing.
linux_env_value() { # name
  local name="$1"
  local cfg="${LARP_LINUX_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/larp/linux.env}"
  [ -f "$cfg" ] && [ "$cfg" != "/dev/null" ] || return 0
  (
    set +u
    set -a
    # shellcheck source=/dev/null
    source "$cfg" >/dev/null 2>&1 || true
    printf '%s' "${!name-}"
  )
}

warnings() {
  case "${CFG[upscaler]}" in
    fsr)     fsr_ready || warn "warning: upscaler=fsr needs LARP_FSR_PATH (the folder holding amd_fidelityfx_loader_dx12.dll); FSR will stay off" ;;
    dittosr) dittosr_ready || warn "warning: upscaler=dittosr needs LARP_DITTOSR_PATH, or a dittosr/ folder beside the game; DittoSR will stay off" ;;
  esac
  if [ "${CFG[fg]}" != off ]; then
    case "${CFG[generator]}" in
      fsr)   fsr_ready    || warn "warning: fg=${CFG[fg]} generator=fsr needs LARP_FSR_PATH; frame generation will stay off" ;;
      ditto) dittosr_ready || warn "warning: fg=${CFG[fg]} generator=ditto needs LARP_DITTOSR_PATH; frame generation will stay off" ;;
    esac
    [ "${CFG[upscaler]}" = auto ] && warn "warning: frame generation with upscaler=auto needs run.sh to pick an upscaler; name one to be sure"
  fi
  [ "${CFG[console]}" = series-s ] && warn "note: series-x is tested at 3840x2160; series-s is a different memory profile"
  [ "${CFG[overlay]}" = 1 ] && warn "note: the overlay starts on (F8 toggles it)"
  return 0
}

# extra is plain argv words: split once, with globbing off, so a '*' is a star
# and not the working directory's contents.
split_extra() {
  EXTRA_ARGS=()
  [ -n "${CFG[extra]}" ] || return 0
  local had_noglob=0
  case $- in *f*) had_noglob=1 ;; esac
  set -f
  # shellcheck disable=SC2206 # word splitting is the point; globbing is off above
  EXTRA_ARGS=( ${CFG[extra]} )
  [ "$had_noglob" = 1 ] || set +f
  return 0
}

compose() {
  local dllover="${WINEDLLOVERRIDES:+${WINEDLLOVERRIDES};}dxgi=n,b;d3dcompiler_47=n,b"
  ENVV=(
    "LARP_FRAME_RATE=${CFG[cap]}"
    "LARP_FRAME_GENERATION=${CFG[fg]}"
    "LARP_FRAME_GENERATOR=${CFG[generator]}"
    "LARP_PERF_OVERLAY=${CFG[overlay]}"
    "WINEDLLOVERRIDES=$dllover"
  )
  [ -n "${CFG[preload]}" ] && ENVV+=( "LARP_PRELOAD_THREADS=${CFG[preload]}" )
  # One log a run (N4): the name the layer's log is written under. It comes from
  # the environment (launch-run.sh exports one per run) and is never a setting;
  # repeated here so `--print`, which a run directory captures, names the log.
  [ -n "${LARP_RUN_NAME:-}" ] && ENVV+=( "LARP_RUN_NAME=${LARP_RUN_NAME}" )
  # One-shot warm run: compile the pipelines earlier runs listed and leave
  # before input. Never written to play.conf, so the next start is a normal run.
  [ "${WARM:-0}" = 1 ] && ENVV+=( "LARP_PRELOAD=1" )
  # Bounds the wait for a pipeline on every ask: the draw is dropped (and
  # counted) instead of the frame freezing. off/0 exports nothing.
  case "${CFG[budget]}" in
    off|0) ;;
    *) ENVV+=( "LARP_PIPELINE_WAIT_MS=${CFG[budget]}" ) ;;
  esac
  # The dstorage pool and the mip cache (the reference run's arms, tenlanes-1).
  # `auto` exports nothing: run.sh's own count (two thirds of the cores, clamped
  # 4..16), the layer's priority (normal) and the card-derived cache stand.
  case "${CFG[workers]}"  in auto) ;; *) ENVV+=( "LARP_DSTORAGE_WORKERS=${CFG[workers]}" ) ;; esac
  case "${CFG[priority]}" in auto) ;; *) ENVV+=( "LARP_DSTORAGE_PRIORITY=${CFG[priority]}" ) ;; esac
  case "${CFG[mips]}"     in auto) ;; *) ENVV+=( "LARP_KEPT_MIPS_MB=${CFG[mips]}" ) ;; esac
  ENVV+=( "LARP_DSTORAGE_COALESCE=${CFG[coalesce]}" "LARP_TEX_DEDUPE=${CFG[dedupe]}" )
  # The dense-scene switches are the launcher's defaults now (T30-27; the
  # in-place objects switch joined them after `dense-inplace-1`), and the
  # shader optimiser mask joined them after `s33-opt6271` (127 + bits
  # 2048/4096; bit 1024, native-16, is opt-in and its probe fails on this
  # host).
  # The caller's environment wins, then linux.env, then the default;
  # linux/run.sh repeats the same defaults for a direct launch.
  local sw name val
  for sw in LARP_HOST_FLOAT=24 LARP_FED_GPU_UPLOAD=1 LARP_SUBMIT_AHEAD=1 LARP_INPLACE_OBJECTS=1 LARP_SHADER_OPT=6271; do
    name="${sw%%=*}"; val="${!name:-}"
    [ -n "$val" ] || val="$(linux_env_value "$name")"
    ENVV+=( "$name=${val:-${sw#*=}}" )
  done
  case "${CFG[upscaler]}" in
    # auto: export neither, so run.sh's own detection (and the title) decide.
    auto) ;;
    off)  ENVV+=( "LARP_UPSCALER=off" ) ;;
    *)    ENVV+=( "LARP_UPSCALER=${CFG[upscaler]}" "LARP_UPSCALER_SCALE=$(scale_value)" ) ;;
  esac
  # 3840x2160 is the title's own size: exporting it only earns run.sh's warning.
  case "${CFG[resolution]}" in
    title|3840x2160) ;;
    *) ENVV+=( "LARP_RESOLUTION=${CFG[resolution]}" ) ;;
  esac
  split_extra
  CMD=( "$REPO/linux/run.sh" "${CFG[game]}" )
  case "${CFG[gpu]}" in
    auto) ;;                                   # run.sh detects the vendor itself
    *)    ENVV+=( "LARP_LINUX_GPU=${CFG[gpu]}" ); CMD+=( --gpu "${CFG[gpu]}" ) ;;
  esac
  local pass=()
  [ "${CFG[console]}" = series-s ] && pass+=( --console series-s )
  [ ${#EXTRA_ARGS[@]} -gt 0 ] && pass+=( "${EXTRA_ARGS[@]}" )
  [ ${#pass[@]} -gt 0 ] && CMD+=( -- "${pass[@]}" )
  return 0
}

print_cmd() {
  compose
  printf '%s' 'env'
  local e c
  for e in "${ENVV[@]}"; do printf ' %q' "$e"; done
  for c in "${CMD[@]}"; do printf ' %q' "$c"; done
  printf '\n'
}

show() {
  printf 'repo        %s\n' "$REPO"
  printf 'config      %s\n' "$CONF"
  printf 'game        %s\n' "${CFG[game]:-(not set)}"
  printf 'console     %s\n' "${CFG[console]}"
  printf 'resolution  %s\n' "${CFG[resolution]}"
  case "${CFG[gpu]}" in
    auto) printf 'gpu         auto (run.sh detects)\n' ;;
    *)    printf 'gpu         %s (--gpu)\n' "${CFG[gpu]}" ;;
  esac
  case "${CFG[upscaler]}" in
    auto) printf 'upscaler    auto (run.sh picks; scale %s unused)\n' "${CFG[scale]}" ;;
    off)  printf 'upscaler    off\n' ;;
    *)    printf 'upscaler    %s, scale %s (%s)\n' "${CFG[upscaler]}" "${CFG[scale]}" "$(scale_value)" ;;
  esac
  printf 'frame gen   %s, generator %s\n' "${CFG[fg]}" "${CFG[generator]}"
  printf 'ray tracing %s (no switch: RT is inherent to series-x; the title gets the layer device, which answers D3D12_OPTIONS5 with E_NOTIMPL)\n' "${CFG[rt]}"
  printf 'overlay     %s at start (F8 toggles)\n' "${CFG[overlay]}"
  printf 'cap         %s fps\n' "${CFG[cap]}"
  if [ -n "${CFG[preload]}" ]; then
    printf 'preload     %s threads\n' "${CFG[preload]}"
  else
    printf "preload     auto (larp's, by CPU and memory)\n"
  fi
  if [ "${CFG[budget]}" = off ] || [ "${CFG[budget]}" = 0 ]; then
    printf 'budget      off (a pipeline not made holds the frame until it is made, every ask)\n'
  else
    printf 'budget      %s ms a frame for any pipeline not made, then that draw is dropped (LARP_PIPELINE_WAIT_MS)\n' "${CFG[budget]}"
  fi
  case "${CFG[workers]}" in
    auto) printf 'workers     auto (nothing exported: run.sh counts two thirds of the cores, clamped 4..16, unless its env file says otherwise)\n' ;;
    *)    printf 'workers     %s (LARP_DSTORAGE_WORKERS)\n' "${CFG[workers]}" ;;
  esac
  case "${CFG[priority]}" in
    auto) printf 'priority    auto (nothing exported: the layer default is normal)\n' ;;
    *)    printf 'priority    %s (LARP_DSTORAGE_PRIORITY, the pool'"'"'s workers)\n' "${CFG[priority]}" ;;
  esac
  case "${CFG[mips]}" in
    auto) printf 'kept mips   auto (nothing exported: run.sh and ~/.config/larp/linux.env decide; run.sh defaults 3072 MiB, the env file wins over that, and the card-derived 128-512 MiB applies only when neither sets it)\n' ;;
    *)    printf 'kept mips   %s MiB (LARP_KEPT_MIPS_MB)\n' "${CFG[mips]}" ;;
  esac
  printf 'coalesce    %s (LARP_DSTORAGE_COALESCE; measured inert on this title)\n' "${CFG[coalesce]}"
  printf 'tex dedupe  %s (LARP_TEX_DEDUPE; off by default: measured inert, and its failure mode is a stale level)\n' "${CFG[dedupe]}"
  if [ "${WARM:-0}" = 1 ]; then
    printf 'warm run    on for this run only (LARP_PRELOAD=1: compile the listed pipelines, then exit before input)\n'
  else
    printf 'warm run    off (--warm for one run only)\n'
  fi
  [ -n "${CFG[extra]}" ] && printf 'extra       %s\n' "${CFG[extra]}"
  return 0
}

ask() {
  local ans cur="${CFG[$2]}"
  [ "$2" = preload ] && [ -z "$cur" ] && cur=auto
  read -r -p "$1 [$cur]: " ans || return 0
  [ -n "$ans" ] && set_one "$2=$ans"
  return 0
}

snapshot() {
  local k s=""
  for k in "${KEYS[@]}"; do s+="$k=${CFG[$k]};"; done
  printf '%s' "$s"
}

SAVED=""
FG_PICKED=0        # 1 when the upscaler came from the launcher, not the user
WARM=0             # --warm: LARP_PRELOAD=1 for this process only; never saved
is_dirty() { [ "$(snapshot)" != "$SAVED" ]; }

menu() {
  local c a
  while :; do
    echo
    show
    echo
    cat <<'EOF'
  1 game folder        2 console           3 resolution
  4 gpu                5 upscaler          6 upscaler scale
  7 frame generation   8 frame generator   9 overlay at start
 10 frame cap         11 preload threads  12 extra larp args
 13 warm cache for this run (LARP_PRELOAD=1, exits before input; never saved)
 15 pipeline wait budget (off|4|8|12|16 ms)
 16 dstorage workers  17 pool priority    18 mip cache MiB
 19 coalesce          20 texture dedupe
  s save   r run   q quit   (ray tracing is automatic)
EOF
    read -r -p "> " c || exit 0
    case "$c" in
      1) ask "game folder or exe" game ;;
      2) ask "console (${CONSOLES[*]})" console ;;
      3) ask "resolution (${SIZES[*]}|title)" resolution ;;
      4) ask "gpu (${GPUS[*]})" gpu ;;
      5) ask "upscaler (${UPSCALERS[*]})" upscaler ;;
      6) ask "scale (${SCALES[*]})" scale ;;
      7) ask "frame generation (${FGS[*]})" fg ;;
      8) ask "generator (${GENERATORS[*]})" generator ;;
      9) ask "overlay at start (0|1)" overlay ;;
      10) ask "frame cap (${CAPS[*]})" cap ;;
      11) ask "preload threads (auto|1..32)" preload ;;
      12) ask "extra larp args (space-separated, after --)" extra ;;
      13) if [ "${WARM:-0}" = 1 ]; then WARM=0; else WARM=1; fi
          [ "$WARM" = 1 ] && echo "warm cache for this run (LARP_PRELOAD=1)" || echo "warm cache off" ;;
      15) ask "pipeline wait budget, every ask (${BUDGETS[*]})" budget ;;
      16) ask "dstorage workers (auto|1..64)" workers ;;
      17) ask "pool priority (auto|normal|below)" priority ;;
      18) ask "mip cache ceiling in MiB (auto|0..65536)" mips ;;
      19) ask "coalesce dstorage merges (0|1)" coalesce ;;
      20) ask "texture dedupe (0|1)" dedupe ;;
      s) save_conf; SAVED="$(snapshot)"; echo "saved to $CONF" ;;
      r) if is_dirty; then save_conf; SAVED="$(snapshot)"; echo "saved to $CONF"; fi
         [ -n "${CFG[game]}" ] || { echo "set the game folder first"; continue; }
         validate_all; warnings; compose
         [ "${WARM:-0}" = 1 ] && echo "warm run: LARP_PRELOAD=1 — compiling the listed pipelines, then exiting before input"
         exec env "${ENVV[@]}" "${CMD[@]}" ;;
      q) if is_dirty; then
           read -r -p "save changes? [y/N] " a || a=""
           case "$a" in
             y|Y|yes) save_conf; echo "saved to $CONF" ;;
             *)       echo "changes discarded" ;;
           esac
         fi
         exit 0 ;;
      *) echo "?" ;;
    esac
  done
}

# --self-test runs this script against a throw-away config and checks what it
# composes: the numeric scale for every word, the `--` before --console/extra,
# that a poisoned play.conf exits 2 naming the key, and that --print saves
# nothing. It starts nothing.
self_test() {
  local tmp fail=0 out rc words i j
  SELF="$(readlink -f "$0")"
  tmp="$(mktemp -d)" || exit 1
  mkdir -p "$tmp/leotux"

  run() { LARP_LINUX_CONFIG=/dev/null XDG_CONFIG_HOME="$tmp" PLAY_SELFTEST_NESTED=1 "$SELF" "$@"; }
  ok()   { printf 'ok   %s\n' "$1"; }
  no()   { printf 'FAIL %s: %s\n' "$1" "$2"; fail=1; }

  split() { words=(); read -r -a words <<<"$out"; }

  expect() { # name wanted-substring args...
    local name="$1" want="$2"
    shift 2
    out="$(run "$@" 2>/dev/null)"; rc=$?
    [ "$rc" -eq 0 ] || { no "$name" "exit $rc"; return; }
    case "$out" in *"$want"*) ok "$name" ;; *) no "$name" "missing '$want' in: $out" ;; esac
  }

  expect_absent() { # name unwanted-substring args...
    local name="$1" bad="$2"
    shift 2
    out="$(run "$@" 2>/dev/null)"; rc=$?
    [ "$rc" -eq 0 ] || { no "$name" "exit $rc"; return; }
    case "$out" in *"$bad"*) no "$name" "unexpected '$bad' in: $out" ;; *) ok "$name" ;; esac
  }

  expect_word() { # name exact-word args...  (one whole %q token, not a prefix)
    local name="$1" want="$2" w
    shift 2
    out="$(run "$@" 2>/dev/null)"; rc=$?
    [ "$rc" -eq 0 ] || { no "$name" "exit $rc"; return; }
    split
    for w in "${words[@]}"; do [ "$w" = "$want" ] && { ok "$name"; return; }; done
    no "$name" "no token '$want' in: $out"
  }

  expect_run_seq() { # name 'word1 word2 ...' args...
    local name="$1" seq="$2"
    shift 2
    out="$(run "$@" 2>/dev/null)"; rc=$?
    [ "$rc" -eq 0 ] || { no "$name" "exit $rc"; return; }
    split
    local -a want=(); read -r -a want <<<"$seq"
    for ((i = 0; i < ${#words[@]}; i++)); do
      for ((j = 0; j < ${#want[@]}; j++)); do
        [ "${words[i + j]:-}" = "${want[j]}" ] || break
      done
      [ "$j" -eq "${#want[@]}" ] && { ok "$name"; return; }
    done
    no "$name" "no sequence '$seq' in: $out"
  }

  expect_sub() { # output substring name
    case "$1" in *"$2"*) ok "$3" ;; *) no "$3" "missing '$2' in: $1" ;; esac
  }

  refuse() { # name key-that-must-be-named args...
    local name="$1" key="$2"
    shift 2
    out="$(run "$@" 2>&1 >/dev/null)"; rc=$?
    if [ "$rc" -ne 2 ]; then no "$name" "exit $rc, wanted 2"; return; fi
    case "$out" in *"$key"*) ok "$name" ;; *) no "$name" "exit 2 but stderr does not name '$key': $out" ;; esac
  }

  # A value from play.conf must be refused at load, with the file named: the
  # pre-use check alone would leave a --set from the same run able to mask it.
  refuse_conf() { # name key args...
    local name="$1" key="$2"
    shift 2
    out="$(run "$@" 2>&1 >/dev/null)"; rc=$?
    if [ "$rc" -ne 2 ]; then no "$name" "exit $rc, wanted 2"; return; fi
    case "$out" in
      *play.conf*"$key"*) ok "$name" ;;
      *) no "$name" "exit 2 but stderr does not name play.conf and '$key': $out" ;;
    esac
  }

  # Defaults: everything run.sh answered for itself before must be left alone.
  expect_word        rate_token "LARP_FRAME_RATE=60" --print
  expect_absent      no_gpu_var "LARP_LINUX_GPU" --print
  expect_absent      no_gpu_flag "--gpu" --print
  expect_absent      no_upscaler_var "LARP_UPSCALER" --print
  expect_absent      no_resolution_var "LARP_RESOLUTION" --print
  expect_absent      no_preload_var "LARP_PRELOAD_THREADS" --print
  expect             preload_auto_show "auto (larp's, by CPU and memory)" --show
  expect_word        overlay_off "LARP_PERF_OVERLAY=0" --print

  # F1: every scale word must reach larp as a number in 0.33..=1.0.
  expect_word scale_native      "LARP_UPSCALER_SCALE=1.0"    --set upscaler=fsr --set scale=native --print
  expect_word scale_ultra       "LARP_UPSCALER_SCALE=0.77"   --set upscaler=fsr --set scale=ultra-quality --print
  expect_word scale_quality     "LARP_UPSCALER_SCALE=0.6667" --set upscaler=fsr --set scale=quality --print
  expect_word scale_balanced    "LARP_UPSCALER_SCALE=0.58"   --set upscaler=fsr --set scale=balanced --print
  expect_word scale_performance "LARP_UPSCALER_SCALE=0.5"    --set upscaler=fsr --set scale=performance --print
  expect_word upscaler_fsr      "LARP_UPSCALER=fsr"          --set upscaler=fsr --print

  # F3: auto exports nothing; an explicit vendor picks the flag and the variable.
  expect_absent upscaler_auto_no_scale "LARP_UPSCALER_SCALE" --set upscaler=auto --print
  expect_word   gpu_nvidia_var "LARP_LINUX_GPU=nvidia" --set gpu=nvidia --print
  expect_run_seq gpu_nvidia_flag "--gpu nvidia" --set gpu=nvidia --print
  expect_run_seq gpu_amd_flag "--gpu amd" --set gpu=amd --print
  expect_word   upscaler_off "LARP_UPSCALER=off" --set upscaler=off --print

  # N2: frame generation follows the vendor the user named, in either order, so
  # an explicit gpu= cannot be paired with the other vendor's upscaler.
  expect_word    fg_gpu_first "LARP_UPSCALER=dlss" --set gpu=nvidia --set fg=2x --print
  expect_word    fg_gpu_after "LARP_UPSCALER=dlss" --set fg=2x --set gpu=nvidia --print
  expect_word    fg_gpu_amd "LARP_UPSCALER=fsr" --set gpu=amd --set fg=2x --print
  expect_run_seq fg_gpu_flag "--gpu nvidia" --set fg=2x --set gpu=nvidia --print

  # F6/F17: the five sizes, and nothing exported for the default one.
  expect_word resolution_1k "LARP_RESOLUTION=1920x1080" --set resolution=1920x1080 --print
  expect_word resolution_uw "LARP_RESOLUTION=3440x1440" --set resolution=3440x1440 --print
  expect_word resolution_5k "LARP_RESOLUTION=5120x1440" --set resolution=5120x1440 --print
  expect_absent resolution_default "LARP_RESOLUTION" --set resolution=3840x2160 --print
  expect_absent resolution_title "LARP_RESOLUTION" --set resolution=title --print

  # F7: the run.sh contract — `--` on its own, then the larp arguments.
  expect_run_seq separator "-- --console series-s" --set game=/x --set console=series-s --print
  expect_absent  no_console_default "--console" --set game=/x --print
  expect_run_seq separator_extra "-- --lang" --set game=/x --set 'extra=--lang foo' --print
  expect_absent  extra_no_dash "-- --console series-s" --set game=/x --print

  # F10: extra is argv words, with globbing off.
  mkdir -p "$tmp/glob" && : > "$tmp/glob/alpha.txt" && : > "$tmp/glob/beta.txt"
  out="$(cd "$tmp/glob" && XDG_CONFIG_HOME="$tmp" "$SELF" --set 'extra=--lang *' --print 2>/dev/null)"
  case "$out" in
    *alpha.txt*) no extra_no_glob "the '*' was expanded: $out" ;;
    *--lang*)    ok extra_no_glob ;;
    *)           no extra_no_glob "no '--lang' in: $out" ;;
  esac

  # F12: WINEDLLOVERRIDES is appended to, not replaced. %q escapes the ';' and
  # ',', so compare the value with those escapes removed.
  out="$(WINEDLLOVERRIDES=d3d12=n,b XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  out="${out//\\/}"
  expect_sub "$out" "WINEDLLOVERRIDES=d3d12=n,b;dxgi=n,b;d3dcompiler_47=n,b" winedll_extends
  out="$(XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  out="${out//\\/}"
  expect_sub "$out" "WINEDLLOVERRIDES=dxgi=n,b;d3dcompiler_47=n,b" winedll_default

  # F8: --help prints the header and no shell code.
  out="$(run --help 2>/dev/null)"
  case "$out" in
    *pipefail*|*'set -u'*) no help_no_code "shell code in --help: $out" ;;
    *'Ray tracing has no switch'*) ok help ;;
    *) no help_no_code "header missing: $out" ;;
  esac

  # D1: the launcher's three RT strings state N4's mechanism — the title gets the
  # layer's own D3D12.X device, which answers D3D12_OPTIONS5 with E_NOTIMPL, and
  # RT is inherent to series-x — not the retracted "host device" one, so a
  # rewording to another mechanism fails here.
  expect_absent rt_help_no_host "host device" --help
  expect        rt_help_mechanism "D3D12_OPTIONS5" --help
  expect        rt_help_series "series-x" --help
  expect_absent rt_show_no_host "host device" --show
  expect        rt_show_mechanism "D3D12_OPTIONS5" --show
  out="$(run --set rt=off --print 2>&1 >/dev/null)"; rc=$?
  if [ "$rc" -ne 2 ]; then
    no rt_refusal_mechanism "exit $rc, wanted 2"
  else
    case "$out" in
      *'host device'*) no rt_refusal_mechanism "still says 'host device': $out" ;;
      *D3D12_OPTIONS5*) ok rt_refusal_mechanism ;;
      *) no rt_refusal_mechanism "no mechanism in the refusal: $out" ;;
    esac
  fi

  # F4: a hand-edited play.conf is validated, and the refusal names the file and
  # the key.
  printf 'cap=75\n'                 > "$tmp/leotux/play.conf"
  refuse_conf conf_cap cap --print
  printf 'upscaler=bogus\n'         > "$tmp/leotux/play.conf"
  refuse_conf conf_upscaler upscaler --print
  printf 'preload=99\n'             > "$tmp/leotux/play.conf"
  refuse_conf conf_preload preload --print
  printf 'resolution=1920x1200\n'   > "$tmp/leotux/play.conf"
  refuse_conf conf_resolution resolution --print
  printf 'code=series-y\n'          > "$tmp/leotux/play.conf"
  printf 'cap=40\ngpu=amd\n'        >> "$tmp/leotux/play.conf"
  expect_word conf_valid_cap "LARP_FRAME_RATE=40" --print
  expect_word conf_valid_gpu "LARP_LINUX_GPU=amd" --print
  rm -f "$tmp/leotux/play.conf"

  # N1: a damaged play.conf must not brick the diagnostics or the repair path.
  printf 'cap=75\n' > "$tmp/leotux/play.conf"
  out="$(run --help 2>/dev/null)"; rc=$?
  if [ "$rc" -ne 0 ]; then
    no help_bad_conf "exit $rc"
  else
    case "$out" in
      *'Ray tracing has no switch'*) ok help_bad_conf ;;
      *) no help_bad_conf "header missing: $out" ;;
    esac
  fi
  if [ "${PLAY_SELFTEST_NESTED:-0}" = 1 ]; then
    # One level up already proved it; running the suite again would recurse.
    ok selftest_bad_conf
  else
    out="$(run --self-test 2>&1)"; rc=$?
    if [ "$rc" -ne 0 ]; then
      no selftest_bad_conf "exit $rc: $(printf '%s' "$out" | tail -2)"
    else
      case "$out" in
        *'self-test: ok'*) ok selftest_bad_conf ;;
        *) no selftest_bad_conf "nested self-test did not finish" ;;
      esac
    fi
  fi
  # --set on another key still refuses while the damaged one is unrepaired…
  out="$(run --set game=/x 2>&1 >/dev/null)"; rc=$?
  if [ "$rc" -ne 2 ]; then
    no repair_names_cap "exit $rc, wanted 2"
  else
    case "$out" in *cap*) ok repair_names_cap ;; *) no repair_names_cap "stderr: $out" ;; esac
  fi
  # …and a --set of the damaged key repairs the file.
  run --set cap=30 >/dev/null 2>&1
  if grep -qx 'cap=30' "$tmp/leotux/play.conf" 2>/dev/null \
     && ! grep -qx 'cap=75' "$tmp/leotux/play.conf"; then
    ok repair_set_writes
  else
    no repair_set_writes "conf not repaired: $(cat "$tmp/leotux/play.conf" 2>/dev/null)"
  fi
  rm -f "$tmp/leotux/play.conf"

  # Inverse cases: exit 2 specifically, not merely non-zero.
  refuse bad_cap cap --set cap=75 --print
  refuse bad_console console --set console=series-y --print
  refuse bad_resolution resolution --set resolution=1920x1200 --print
  refuse bad_gpu gpu --set gpu=intel --print
  refuse bad_upscaler upscaler --set upscaler=bogus --print
  refuse bad_scale scale --set scale=ultra --print
  refuse bad_generator generator --set generator=nv --print
  refuse bad_fg fg --set fg=5x --print
  refuse bad_rt rt --set rt=off --print
  refuse bad_overlay overlay --set overlay=2 --print
  refuse bad_preload preload --set preload=0 --print
  refuse bad_key nope --set nope=1 --print
  refuse run_without_game game --run

  # --print saves nothing; --set saves; --set --show saves too (N3); --show on
  # its own still writes nothing.
  rm -f "$tmp/leotux/play.conf"
  run --set cap=30 --print >/dev/null 2>&1
  [ -f "$tmp/leotux/play.conf" ] && no print_no_save "conf written by --print" || ok print_no_save
  run --set cap=30 --show >/dev/null 2>&1
  if grep -qx 'cap=30' "$tmp/leotux/play.conf" 2>/dev/null; then
    ok show_with_set_saves
  else
    no show_with_set_saves "cap=30 not saved by --set cap=30 --show"
  fi
  rm -f "$tmp/leotux/play.conf"
  run --show >/dev/null 2>&1
  [ -f "$tmp/leotux/play.conf" ] && no show_alone_saves "conf written by --show" || ok show_alone_saves
  run --set cap=40 >/dev/null 2>&1
  if grep -qx 'cap=40' "$tmp/leotux/play.conf" 2>/dev/null; then ok set_saves; else no set_saves "cap=40 not in $tmp/leotux/play.conf"; fi
  expect_word saved_reload "LARP_FRAME_RATE=40" --print
  run --set preload=8 --print >/dev/null 2>&1
  expect_word preload_set "LARP_PRELOAD_THREADS=8" --set preload=8 --print
  run --set preload=auto >/dev/null 2>&1
  expect_absent preload_auto_no_var "LARP_PRELOAD_THREADS" --print

  # The warm run is one-shot: the variable is composed for that process only,
  # never written to play.conf, and the next start has no LARP_PRELOAD.
  expect_word   warm_var "LARP_PRELOAD=1" --warm --print
  expect_absent warm_default "LARP_PRELOAD=1" --print
  run --warm --show >/dev/null 2>&1
  expect_absent warm_one_shot "LARP_PRELOAD=1" --print
  if grep -q '^warm=' "$tmp/leotux/play.conf" 2>/dev/null; then
    no warm_not_saved "a warm key was written to play.conf"
  else
    ok warm_not_saved
  fi

  # The pipeline wait budget: 8 ms by default, spent on every ask; off exports nothing.
  expect_word   budget_default "LARP_PIPELINE_WAIT_MS=8" --print
  expect_absent budget_off "LARP_PIPELINE_WAIT_MS" --set budget=off --print
  expect_word   budget_4 "LARP_PIPELINE_WAIT_MS=4" --set budget=4 --print
  refuse bad_budget budget --set budget=-1 --print

  # The reference configuration is the launcher's default: run `tenlanes-1` (the
  # best measured run) exported these five arms, and a run started from the
  # launcher must be the run the tracker's best row measured. Each is a setting
  # so an arm is one --set away, and `auto` hands the choice back to run.sh/the
  # layer. mips is the later `s33-mips3072` arm (32.90 ms, 0.00 dropped a
  # frame, owner: no pop-in) rather than tenlanes-1's 2,048.
  expect_word   workers_default  "LARP_DSTORAGE_WORKERS=4" --print
  expect_word   priority_default "LARP_DSTORAGE_PRIORITY=below" --print
  expect_word   mips_default     "LARP_KEPT_MIPS_MB=3072" --print
  expect_word   coalesce_default "LARP_DSTORAGE_COALESCE=1" --print
  expect_word   dedupe_default   "LARP_TEX_DEDUPE=0" --print
  expect_absent workers_auto     "LARP_DSTORAGE_WORKERS" --set workers=auto --print
  expect_absent priority_auto    "LARP_DSTORAGE_PRIORITY" --set priority=auto --print
  expect_absent mips_auto        "LARP_KEPT_MIPS_MB" --set mips=auto --print
  expect_word   workers_8        "LARP_DSTORAGE_WORKERS=8" --set workers=8 --print
  expect_word   priority_normal  "LARP_DSTORAGE_PRIORITY=normal" --set priority=normal --print
  expect_word   mips_off         "LARP_KEPT_MIPS_MB=0" --set mips=0 --print
  expect_word   coalesce_off     "LARP_DSTORAGE_COALESCE=0" --set coalesce=0 --print
  expect_word   dedupe_on        "LARP_TEX_DEDUPE=1" --set dedupe=1 --print
  expect        show_workers     "workers     4 (LARP_DSTORAGE_WORKERS" --show
  expect        show_mips        "kept mips   3072 MiB (LARP_KEPT_MIPS_MB" --show
  refuse bad_workers workers --set workers=0 --print
  refuse bad_priority priority --set priority=high --print
  refuse bad_mips mips --set mips=lots --print
  refuse bad_coalesce coalesce --set coalesce=2 --print
  refuse bad_dedupe dedupe --set dedupe=yes --print
  printf 'workers=99\n' > "$tmp/leotux/play.conf"
  refuse_conf conf_workers workers --print
  printf 'priority=highest\n' > "$tmp/leotux/play.conf"
  refuse_conf conf_priority priority --print
  rm -f "$tmp/leotux/play.conf"

  # T30-27: the three dense-scene switches are the launcher's defaults now
  # (2026-12-17 batch-4 arms), and a value from the environment or linux.env
  # still wins over the default. The shader optimiser mask joined them after
  # `s33-opt6271` (127 + bits 2048/4096; bit 1024 is opt-in and its probe
  # fails on this host).
  expect_word host_float_default   "LARP_HOST_FLOAT=24" --print
  expect_word fed_upload_default   "LARP_FED_GPU_UPLOAD=1" --print
  expect_word submit_ahead_default "LARP_SUBMIT_AHEAD=1" --print
  expect_word inplace_default      "LARP_INPLACE_OBJECTS=1" --print
  expect_word shader_opt_default   "LARP_SHADER_OPT=6271" --print
  out="$(LARP_HOST_FLOAT=0 LARP_FED_GPU_UPLOAD=0 LARP_SUBMIT_AHEAD=0 LARP_INPLACE_OBJECTS=0 LARP_SHADER_OPT=127 XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  expect_sub "$out" "LARP_HOST_FLOAT=0" host_float_env_wins
  expect_sub "$out" "LARP_FED_GPU_UPLOAD=0" fed_upload_env_wins
  expect_sub "$out" "LARP_SUBMIT_AHEAD=0" submit_ahead_env_wins
  expect_sub "$out" "LARP_INPLACE_OBJECTS=0" inplace_env_wins
  expect_sub "$out" "LARP_SHADER_OPT=127" shader_opt_env_wins
  mkdir -p "$tmp/larp"
  printf 'LARP_HOST_FLOAT=0\nLARP_FED_GPU_UPLOAD=0\nLARP_SUBMIT_AHEAD=0\nLARP_INPLACE_OBJECTS=0\nLARP_SHADER_OPT=127\n' > "$tmp/larp/linux.env"
  out="$(LARP_LINUX_CONFIG="$tmp/larp/linux.env" XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  expect_sub "$out" "LARP_HOST_FLOAT=0" host_float_env_file_wins
  expect_sub "$out" "LARP_FED_GPU_UPLOAD=0" fed_upload_env_file_wins
  expect_sub "$out" "LARP_SUBMIT_AHEAD=0" submit_ahead_env_file_wins
  expect_sub "$out" "LARP_INPLACE_OBJECTS=0" inplace_env_file_wins
  expect_sub "$out" "LARP_SHADER_OPT=127" shader_opt_env_file_wins
  out="$(LARP_HOST_FLOAT=8 LARP_SHADER_OPT=1151 LARP_LINUX_CONFIG="$tmp/larp/linux.env" XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  expect_sub "$out" "LARP_HOST_FLOAT=8" host_float_shell_beats_env_file
  expect_sub "$out" "LARP_SHADER_OPT=1151" shader_opt_shell_beats_env_file
  rm -f "$tmp/larp/linux.env"

  # N4: a named run hands the name on, so the log run.sh writes is `<name>.play.log`
  # and `--print`, captured in the run directory, says so. Unnamed composes nothing.
  out="$(XDG_CONFIG_HOME="$tmp" LARP_RUN_NAME=demo-1 "$SELF" --print 2>/dev/null)"
  case "$out" in
    *"LARP_RUN_NAME=demo-1"*) ok run_name_env ;;
    *) no run_name_env "no LARP_RUN_NAME in: $out" ;;
  esac
  out="$(env -u LARP_RUN_NAME XDG_CONFIG_HOME="$tmp" "$SELF" --print 2>/dev/null)"
  case "$out" in
    *LARP_RUN_NAME*) no run_name_unset "unexpected name in: $out" ;;
    *) ok run_name_unset ;;
  esac

  rm -rf "$tmp"
  if [ "$fail" -eq 0 ]; then echo "self-test: ok"; else echo "self-test: FAILED"; fi
  return "$fail"
}

usage() { sed -n '2,/^[^#]/{/^#/p}' "$0" | sed 's/^# \{0,1\}//'; }

# --help and --self-test answer before the config is read: they are the
# diagnostics, and one bad line in play.conf must not take them away.
for arg in "$@"; do
  case "$arg" in
    -h|--help)   usage; exit 0 ;;
    --self-test) self_test; exit $? ;;
  esac
done

# --set/--game is the repair path, so a damaged play.conf is loaded leniently
# for it and check_bad names whatever is still wrong.
REPAIR=0
for arg in "$@"; do
  case "$arg" in --set|--game) REPAIR=1 ;; esac
done

load_conf
SAVED="$(snapshot)"

[ $# -eq 0 ] && { menu; exit 0; }

RUN=0; PRINT=0; SETS=0; SHOW=0
while [ $# -gt 0 ]; do
  case "$1" in
    --show)      SHOW=1; shift ;;
    --print)     PRINT=1; shift ;;
    --run)       RUN=1; shift ;;
    --warm)      WARM=1; shift ;;
    --set)       [ $# -ge 2 ] || die "--set needs key=value"; set_one "$2"; SETS=1; shift 2 ;;
    --game)      [ $# -ge 2 ] || die "--game needs a path"; set_one "game=$2"; SETS=1; shift 2 ;;
    *)           die "unknown argument '$1' (--help)" ;;
  esac
done

check_bad

if [ "$SETS" = 1 ] && [ "$PRINT" = 0 ]; then save_conf; fi

if [ "$PRINT" = 1 ]; then print_cmd; exit 0; fi
if [ "$SHOW" = 1 ]; then show; exit 0; fi
if [ "$RUN" = 1 ]; then
  [ -n "${CFG[game]}" ] || die "no game folder; use --game PATH or --set game=PATH"
  warnings; compose
  [ "${WARM:-0}" = 1 ] && echo "warm run: LARP_PRELOAD=1 — compiling the pipelines earlier runs listed, then exiting before input"
  exec env "${ENVV[@]}" "${CMD[@]}"
fi
show
