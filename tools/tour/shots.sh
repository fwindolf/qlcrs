#!/bin/bash
# Takes all screenshots that the pictures of the tour are cut from, in one language.
# shots.sh old|new de|en OUT. Look at every one of them: a place that has moved gives a picture of something else.
set -e
age=$1 language=$2 out=$3/$1-$2; mkdir -p "$out"; here=$(cd "$(dirname "$0")" && pwd)
q() { "$here/screen.sh" "$age-$language" "$@"; }
trap 'q stop' EXIT
# The middle of each area's tab, and the places that depend on the length of a word.
case $age-$language in
  old-de) AREAS=(53 168 272 395 576 763); PROFILES=950; language=de_DE ;;
  old-en) AREAS=(50 160 270 390 520 640); PROFILES=910; language=en_GB ;;
  new-de) AREAS=(247 330 407 505 650 800); PLACES=(735 1163 872 265 362 936) ;;
  new-en) AREAS=(249 328 404 493 604 716); PLACES=(768 1170 880 240 310 936) ;;
esac
if [ "$age" = old ]; then
t() { q shot "$out/$1.png"; }
area() { q click "${AREAS[$1]}" 782; }
q old "$language"
t functions
q click 60 146; q key asterisk; q click 130 184; sleep .5; t chaser
area 0; t fixtures; q click 130 292; t fixture
area 2; t shows
area 3; t console; q dbl 950 392; sleep .7; t button; q key Escape; q click 1038 75; sleep .7; t settings; q key Escape
area 4; t desk
area 5; q click ${PROFILES} 68; t devices
q click 1254 34; sleep .7; t operate; area 3; t operate-console
q old "$language"
q click 60 220; q key asterisk; q click 137 410; sleep .5; t scene; q click 275 426; t scene-faders
else
t() { q move 640 798; q shot "$out/$1.png"; }
area() { q click "${AREAS[$1]}" 25; }
open() { q click 1040 25; q type "$1"; q key Return; sleep 1; }
q new "$language"
area 1; t functions; q click 45 25; t menu; q key Escape
q click 55 764; t new-function; q key Escape
q click 1040 25; q type blue; sleep .6; t search; q key Escape; q key Escape
area 0; t fixtures; q click 110 265; t fixture
area 2; q move 640 798; t shows; q click 853 72; t add-to-show; q key Escape
area 3; t console; q click 55 765; t new-widget; q key Escape
q click 835 258; t widget; q click 756 258; q ctrl 836 258; q ctrl 912 258; t widgets
q right 836 258; q click 860 592; sleep .4; t align; q key Escape; q key Escape
area 4; t desk
area 5; q click 979 501; q click ${PLACES[1]} 70; q click 1040 155; sleep .7; t devices
q click 45 25; q click 75 418; sleep .5; t settings-console; q click 60 211; t settings-look; q key Escape; area 1
open Intro; t scene; q click 606 104; sleep .3; t scene-more; q key Escape; q click ${PLACES[2]} 72; sleep .4; t scene-faders; q click ${PLACES[0]} 72; sleep .3
q click 490 385; q ctrl 400 385; sleep .3; q click ${PLACES[5]} 72; sleep .5; q type Front; q key Return; sleep .5; t groups; q key Escape; q key Escape
open Morning; t chaser
area 3; q click 1215 25; sleep .7; t operate; q click 1215 25; sleep .5
area 1; q click 55 764; q click 75 723; sleep .6; q click 320 282; sleep .6; q click 458 236; q click 811 488; sleep .6; t central; q key Escape; q key Escape
q click 1040 25; q type Intro; sleep .6; q key ctrl+Return; q key Escape; q key Escape
q click 45 25; q click 75 177; sleep 2
q monitor
q click ${PLACES[3]} 20; sleep 2; q click ${PLACES[4]} 20; sleep .6; q click 530 179; q click 822 537; sleep 3; q move 1240 700
# The lamps have a strobe, so the brightest picture of some is the one with the beams.
best=0
for _ in $(seq 12); do
  q shot "$out/try.png"
  light=$(convert "$out/try.png" -resize 1x1 -colorspace gray -format '%[fx:round(65535*mean)]' info:)
  if [ "$light" -gt "$best" ]; then best=$light; mv "$out/try.png" "$out/stage.png"; fi
done
rm -f "$out/try.png"
q main
area 0; q click 920 82; sleep .6; q click 86 700; q click 1173 262; sleep .4; t remap
fi
