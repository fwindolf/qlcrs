#!/bin/bash
# Drives one window on a screen of its own, at twice 1280x800. Places are in pixels of 1280x800.
# screen.sh NAME old LANGUAGE | new LANGUAGE | click X Y | right X Y | dbl X Y | ctrl X Y | move X Y | key KEY... |
#   type TEXT | monitor | main | shot FILE | stop
set -e
name=$1; command=$2; shift 2
here=$(cd "$(dirname "$0")" && pwd); root=$here/../..; state=${TMPDIR:-/tmp}/qlcrs-tour/$name
[ -f "$state/display" ] && DISPLAY=$(cat "$state/display") && export DISPLAY
at() { xdotool mousemove $(($1 * 2)) $(($2 * 2)); shift 2; [ $# = 0 ] || xdotool "$@"; sleep 0.4; }
# The newest window with this name, in front and over the whole screen.
front() {
  local id
  for _ in $(seq 100); do id=$(xdotool search --onlyvisible --name "$1" 2>/dev/null | tail -1) || true; [ -n "$id" ] && break; sleep 0.2; done
  xdotool windowmove "$id" 0 0 windowsize "$id" 2560 1600 windowraise "$id" windowfocus "$id"; sleep 1
}
begin() {
  "$0" "$name" stop; mkdir -p "$state/qlcrs"; cp "$here/Demo.qxw" "$state"; : >"$state/clouds.mp4"
  python3 - "$state/Evening.wav" <<'P'
import math, struct, sys, wave
with wave.open(sys.argv[1], "wb") as sound:
    sound.setparams((1, 2, 8000, 0, "NONE", ""))
    level = lambda at: (0.25 if at < 4 else 0.8 if 12 < at < 40 else 0.5) * math.exp(-3 * (at % 1.0))
    samples = (int(32000 * level(i / 8000) * math.sin(i * 0.17)) for i in range(95 * 8000))
    sound.writeframes(b"".join(struct.pack("<h", sample) for sample in samples))
P
  Xvfb -displayfd 3 -screen 0 2560x1600x24 -nolisten tcp 3>"$state/number" >/dev/null 2>&1 & echo $! >"$state/pids"
  for _ in $(seq 50); do [ -s "$state/number" ] && break; sleep 0.1; done
  export DISPLAY=:$(tr -d '\n' <"$state/number"); echo "$DISPLAY" >"$state/display"
}
case $command in
old) begin; export HOME=$state
  openbox >/dev/null 2>&1 & echo $! >>"$state/pids"; sleep 0.5
  (cd "$state" && QT_SCALE_FACTOR=2 QT_QPA_PLATFORM=xcb exec qlcplus -l "$1" -o Demo.qxw) >"$state/log" 2>&1 & echo $! >>"$state/pids"
  front 'Q Light'; sleep 3 ;;
new) begin; export XDG_STATE_HOME=$state GPUI_X11_SCALE_FACTOR=2
  echo "{\"skin\":\"Modern\",\"language\":\"$1\",\"is_dark\":true,\"knows_tour\":true}" >"$state/qlcrs/window.json"
  "$root/target/debug/qlcrs" --socket "tour-$name" --resources "$QLC_RESOURCES" "$state/Demo.qxw" >"$state/log" 2>&1 & echo $! >>"$state/pids"
  front QLCrs; sleep 2 ;;
stop) if [ -f "$state/pids" ]; then pkill -f -- "--socket tour-$name( |\$)" || true; xargs kill <"$state/pids" 2>/dev/null || true; fi
  rm -rf "$state" ;;
click) at "$1" "$2" click 1 ;;
right) at "$1" "$2" click 3 ;;
dbl) at "$1" "$2" click --repeat 2 --delay 80 1 ;;
ctrl) at "$1" "$2" keydown ctrl click 1 keyup ctrl ;;
move) at "$1" "$2" ;;
key) xdotool key --delay 80 "$@"; sleep 0.4 ;;
type) xdotool type --delay 30 -- "$1"; sleep 0.6 ;;
monitor) front onitor ;;
main) xdotool windowclose "$(xdotool search --onlyvisible --name onitor | tail -1)"; sleep 0.5; front QLCrs ;;
shot) sleep 0.5; import -window root "$1" ;;
esac
