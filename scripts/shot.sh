#!/usr/bin/env bash
# Takes a screenshot of a program in a hidden compositor. Nothing shows on your desktop.
#
#   scripts/shot.sh out.png [options] -- program args…
#   scripts/shot.sh out.png --float -- target/debug/dinorex --dark
#
#   --size 1060x650   size of the screen, in points
#   --scale 2         pixels per point
#   --float           a floating window on a plain background, not a tiled one
#   --mouse STEPS     moves the mouse before the screenshot, with steps such as
#                     "move 100 20 down move 200 20 up wait 500". Also right,
#                     scroll 100, key ctrl+shift+s, hold ctrl, type word and shot file.png
#   --wait 2          seconds before the mouse moves and before the screenshot
#
# Needs sway and grim, wtype to make the window active, and foot for the
# background. Your system's colors are not visible in there: pass --light or
# --dark to dinorex.
set -euo pipefail

usage() { sed -n '2,19s/^# \{0,1\}//p' "$0"; exit 1; }

[ $# -ge 1 ] || usage
out="$(realpath -m "$1")"
shift
size=1060x650 scale=2 wait=2 float= mouse=
while [ $# -gt 0 ]; do
  case "$1" in
    --size) size="$2"; shift 2 ;;
    --scale) scale="$2"; shift 2 ;;
    --wait) wait="$2"; shift 2 ;;
    --mouse) mouse="$2"; shift 2 ;;
    --float) float=yes; shift ;;
    --) shift; break ;;
    *) usage ;;
  esac
done
[ $# -ge 1 ] || usage

if [ -n "$mouse" ]; then
  pointer="$(cd "$(dirname "$0")/.." && nice -n 19 mise exec -- cargo build --quiet \
    -p dinorex --example pointer --message-format=json |
    jq -r 'select(.executable != null) | .executable')"
fi

# A runtime folder of its own keeps the program away from your session: its
# compositor, its Rex server and a running dinorex.
runtime="$(mktemp -d "${XDG_RUNTIME_DIR:-/tmp}/dinorex-shot.XXXXXX")"
started=()
cleanup() {
  # The compositor stops last.
  for ((i = ${#started[@]} - 1; i >= 0; i--)); do
    kill "${started[i]}" 2> /dev/null || true
    wait "${started[i]}" 2> /dev/null || true
  done
  rm -rf "$runtime"
}
trap cleanup EXIT

# In pixels: the scale can have a fraction, such as 1.25.
pixels="$(awk -v size="$size" -v scale="$scale" \
  'BEGIN { split(size, side, "x"); printf "%dx%d", side[1] * scale, side[2] * scale }')"
cat > "$runtime/config" <<CONFIG
output HEADLESS-1 resolution $pixels scale $scale
default_border none
default_floating_border none
focus_follows_mouse no
${float:+for_window [app_id="^(?!backdrop$)"] floating enable}
CONFIG

# Arrays and not functions, so that $! is the program and not a shell around it.
hidden=(env -u DISPLAY -u WAYLAND_DISPLAY -u SWAYSOCK -u HYPRLAND_INSTANCE_SIGNATURE
  -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$runtime")
has_socket() { compgen -G "$runtime/sway-ipc.*.sock"; }
window_count() { "${in_sway[@]}" swaymsg -t get_tree | grep -c '"app_id": "' || true; }
has_windows() { [ "$(window_count)" -ge "$1" ]; }
wait_for() {
  for _ in $(seq 100); do
    if "$@" > /dev/null 2>&1; then return; fi
    sleep 0.1
  done
  echo "shot: gave up waiting for: $*" >&2
  cat "$runtime/sway.log" >&2
  exit 1
}

"${hidden[@]}" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
  sway --config "$runtime/config" > "$runtime/sway.log" 2>&1 &
started+=($!)
wait_for has_socket
in_sway=("${hidden[@]}" SWAYSOCK="$(compgen -G "$runtime/sway-ipc.*.sock")" WAYLAND_DISPLAY=wayland-1)
wait_for "${in_sway[@]}" swaymsg -t get_version

windows=1
if [ -n "$float" ] && command -v foot > /dev/null; then
  "${in_sway[@]}" foot --config=/dev/null --app-id=backdrop -o colors-dark.background=8d7ba9 \
    sh -c 'printf "\033[?25l"; exec sleep infinity' 2> "$runtime/foot.log" &
  started+=($!)
  wait_for has_windows 1
  windows=2
fi
if command -v wtype > /dev/null; then
  # The window is active only while there is a keyboard.
  "${in_sway[@]}" wtype -s 3600000 &
  started+=($!)
fi

"${in_sway[@]}" "$@" &
started+=($!)
wait_for has_windows "$windows"
sleep "$wait"
if [ -n "$mouse" ]; then
  read -ra steps <<< "$mouse"
  "${in_sway[@]}" "$pointer" "$size" "${steps[@]}" > "$runtime/mouse.log" &
  started+=($!)
  wait_for grep done "$runtime/mouse.log"
  sleep "$wait"
fi
"${in_sway[@]}" grim "$out"
echo "$out"
