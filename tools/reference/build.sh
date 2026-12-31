#!/bin/sh
# Builds QLC+'s engine and the reference program: build.sh <5.4.0|4.14.3> <output folder>
# Afterwards the folder holds `reference` and QLC+'s `resources`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$2" && out=$(cd "$2" && pwd)

case $1 in
    5.4.0) commit=b31d589 qt=6 ;;
    4.14.3) commit=QLC+_4.14.3 qt=5 ;;
    *) echo "unknown version $1" >&2; exit 1 ;;
esac

git -c advice.detachedHead=false clone -q --filter=blob:none https://github.com/mcallegari/qlcplus.git "$out/src"
git -C "$out/src" -c advice.detachedHead=false checkout -q "$commit"
if [ "$1" = 4.14.3 ]; then
    # QLC+ 5 multiplies before it divides, which changes the last bit of some effects. With the
    # same order here, everything else can be compared without a tolerance.
    macros=$out/src/plugins/interfaces/qlcmacros.h
    sed -i 's|((x - src_min) \* ((dest_max - dest_min) / (src_max - src_min)))|((x - src_min) * (dest_max - dest_min)) / (src_max - src_min)|' "$macros"
    grep -q '(dest_max - dest_min)) / (src_max - src_min)$' "$macros"
fi
qt_dir=/usr/lib/$(uname -m)-linux-gnu/cmake/Qt$qt
cmake -S "$out/src" -B "$out/build" -G Ninja -DCMAKE_BUILD_TYPE=Release "-DQT_DIR=$qt_dir" "-DQt${qt}_DIR=$qt_dir"
ninja -C "$out/build" qlcplusengine

engine=$out/src/engine
library=$out/build/engine/src
# shellcheck disable=SC2046
g++ -std=c++20 -fPIC -w "$here/main.cpp" -o "$out/reference" \
    "-I$engine/src" "-I$engine/audio/src" "-I$out/src/plugins/interfaces" \
    $(pkg-config --cflags --libs "Qt${qt}Core" "Qt${qt}Gui" "Qt${qt}Multimedia" "Qt${qt}Qml") \
    "-L$library" -lqlcplusengine "-Wl,-rpath,$library"
ln -sfn src/resources "$out/resources"
