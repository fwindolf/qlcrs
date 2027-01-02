#!/usr/bin/env bash
# Drives the real QLCrs window on a screen that nobody sees, for a review. Linux only.
#
#   app.sh start <project.qxw> [<width>x<height>]   default 1280x820
#   app.sh click <x> <y> | rightclick <x> <y> | hold <x> <y> <seconds>
#   app.sh drag <x1> <y1> <x2> <y2> | hover <x> <y>
#   app.sh key <key>...        names of xdotool, such as Tab, Escape, ctrl+z
#   app.sh type <text>
#   app.sh shot <file.png>
#   app.sh crop <in.png> <x> <y> <w> <h> <out.png>  four times as large, to judge details
#   app.sh contrast <in.png> <x> <y> <w> <h>        between the darkest and the lightest pixel
#   app.sh stop                ends the window, its engine and the screen
#
# QLCRS_REVIEW_LOOK=Modern starts in the modern look, and QLCRS_REVIEW_DARK=true or false with
# it chooses the theme. The tour of that look is not offered then.
# QLCRS_REVIEW_NAME is any word that keeps a second window apart.
# QLCRS_REVIEW_RESOURCES names a folder of QLC+ with fixtures; the default is resources/ of this repository.
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
state=${TMPDIR:-/tmp}/qlcrs-review-$(printf %s "$root" | cksum | cut -d' ' -f1)${QLCRS_REVIEW_NAME:+-$QLCRS_REVIEW_NAME}
usage() { sed -n '4,14s/^# \{0,1\}//p' "$0" >&2; exit 2; }
fail() { echo "$*" >&2; exit 1; }
needs() { for tool; do command -v "$tool" >/dev/null || fail "$tool is missing"; done; }
running() { [ -f "$state/pids" ] || fail "nothing runs, use: app.sh start <project.qxw>"; }
drive() { running; DISPLAY=$(cat "$state/display") xdotool "$@"; sleep 0.4; }

stop() {
    [ -d "$state" ] || return 0
    # The engine is a program of its own. Its socket has a name that only this script uses.
    pkill -f -- "--socket $(basename "$state")( |\$)" || true
    if [ -f "$state/pids" ]; then xargs -r kill < "$state/pids" 2>/dev/null || true; fi
    rm -rf "$state"
}

command=${1:-}; shift || usage
case $command in
start)
    [ $# -ge 1 ] || usage
    needs Xvfb xdotool import
    [ -f "$1" ] || fail "no project at $1"
    size=${2:-1280x820}
    [[ $size =~ ^[0-9]+x[0-9]+$ ]] || usage
    project=$(realpath "$1")
    stop
    (cd "$root" && cargo build --locked --workspace --quiet)
    mkdir -p "$state"
    Xvfb -displayfd 3 -screen 0 "${size}x24" -nolisten tcp 3> "$state/number" > "$state/xvfb.log" 2>&1 &
    echo $! > "$state/pids"
    for _ in $(seq 50); do [ -s "$state/number" ] && break; sleep 0.1; done
    [ -s "$state/number" ] || fail "no screen: $(cat "$state/xvfb.log")"
    DISPLAY=:$(tr -d '\n' < "$state/number")
    export DISPLAY
    echo "$DISPLAY" > "$state/display"
    # What a review saves is not for the library of the user.
    export XDG_STATE_HOME=$state
    if [ -n "${QLCRS_REVIEW_LOOK:-}" ]; then
        mkdir -p "$state/qlcrs"
        theme=''
        [ -z "${QLCRS_REVIEW_DARK:-}" ] || theme=", \"is_dark\": $QLCRS_REVIEW_DARK"
        echo "{\"skin\": \"$QLCRS_REVIEW_LOOK\", \"knows_tour\": true$theme}" > "$state/qlcrs/window.json"
    fi
    "$root/target/debug/qlcrs" --socket "$(basename "$state")" \
        --resources "${QLCRS_REVIEW_RESOURCES:-$root/resources}" "$project" > "$state/qlcrs.log" 2>&1 &
    echo $! >> "$state/pids"
    window=
    for _ in $(seq 100); do
        window=$(xdotool search --onlyvisible --name QLCrs 2>/dev/null | head -1) || true
        [ -n "$window" ] && break
        sleep 0.2
    done
    [ -n "$window" ] || fail "no window: $(cat "$state/qlcrs.log")"
    xdotool windowmove "$window" 0 0 windowsize "$window" "${size%x*}" "${size#*x}"
    xdotool windowfocus "$window" || true
    sleep 4
    echo "window of $size with $project; log: $state/qlcrs.log"
    ;;
click) [ $# -eq 2 ] || usage; drive mousemove "$1" "$2" click 1 ;;
rightclick) [ $# -eq 2 ] || usage; drive mousemove "$1" "$2" click 3 ;;
hold) [ $# -eq 3 ] || usage; drive mousemove "$1" "$2" mousedown 1 sleep "$3" mouseup 1 ;;
hover) [ $# -eq 2 ] || usage; drive mousemove "$1" "$2" sleep 1 ;;
drag)
    [ $# -eq 4 ] || usage
    drive mousemove "$1" "$2" mousedown 1 mousemove $((($1 + $3) / 2)) $((($2 + $4) / 2)) \
        sleep 0.1 mousemove "$3" "$4" sleep 0.1 mouseup 1
    ;;
key) [ $# -ge 1 ] || usage; drive key --delay 80 "$@" ;;
type) [ $# -eq 1 ] || usage; drive type --delay 40 -- "$1" ;;
shot) [ $# -eq 1 ] || usage; running; DISPLAY=$(cat "$state/display") import -window root "$1"; echo "$1" ;;
crop) [ $# -eq 6 ] || usage; needs convert; convert "$1" -crop "$4x$5+$2+$3" +repage -scale 400% "$6"; echo "$6" ;;
contrast)
    [ $# -eq 5 ] || usage
    needs convert
    convert "$1" -crop "$4x$5+$2+$3" +repage -depth 8 rgb:- | od -An -v -tu1 -w3 | awk '
        function linear(v) { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ^ 2.4 }
        {
            l = 0.2126 * linear($1) + 0.7152 * linear($2) + 0.0722 * linear($3)
            if (NR == 1 || l < low) { low = l; dark = $1 "," $2 "," $3 }
            if (NR == 1 || l > high) { high = l; light = $1 "," $2 "," $3 }
        }
        END { printf "%.1f:1 between rgb(%s) and rgb(%s)\n", (high + 0.05) / (low + 0.05), dark, light }'
    ;;
stop) stop ;;
*) usage ;;
esac
