#!/bin/sh
# Builds QLC+'s engine and the reference program: build.sh <5.4.0|4.14.3> <output folder>
# Afterwards the folder holds `reference` and QLC+'s `resources`, and with 4.14.3 also
# `reference-console`, which has the virtual console. `packets` records what the network plugins send.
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
    # The same goes for masks, which QLC+ 5 calculates with a single-precision maximum.
    universe=$out/src/engine/src/universe.cpp
    sed -i 's|(float(value) / pow(255.0, channelCount))|(float(value) / float(pow(256.0, channelCount) - 1))|' "$universe"
    grep -q 'float(pow(256.0, channelCount) - 1)' "$universe"
    # Two bytes that are added to others end at 255 * 255 in 4.14.3, a little below full.
    sed -i 's|fmin(float(currentValue + value), pow(255.0, channelCount))|fmin(float(currentValue + value), float(pow(256.0, channelCount) - 1))|' "$universe"
    grep -q 'fmin(float(currentValue + value), float(pow(256.0' "$universe"
    # Simple Desk counts channels over all universes, and these three expect the address in the universe.
    # After the first universe, everything would be a dimmer, fade in from 0 and reset nothing.
    fade=$out/src/engine/src/fadechannel.cpp fader=$out/src/engine/src/genericfader.cpp
    desk=$out/src/ui/src/simpledeskengine.cpp
    sed -i 's|m_channels\[0\] -= fixture->address()|m_channels[0] -= fixture->universeAddress()|' "$fade"
    sed -i 's|preGMValue(fc.address()))|preGMValue(fc.addressInUniverse()))|' "$fader"
    sed -i 's|setChannelDefaultValue(channel, |setChannelDefaultValue(channel \& 0x01FF, |' "$desk"
    grep -q 'fixture->universeAddress()' "$fade"
    grep -q 'preGMValue(fc.addressInUniverse())' "$fader"
    grep -q 'channel & 0x01FF, ' "$desk"
fi
# Scripts that use random numbers get the same ones in every run.
for script in $(grep -l 'Math\.random' "$out"/src/resources/rgbscripts/*.js); do
    {
        echo '(function () { var seed = 1, Math = Object.create(this.Math);'
        echo 'Math.random = function () { return (seed = seed * 16807 % 2147483647) / 2147483647; };'
        cat "$script"
        echo
        echo 'return testAlgo; })()'
    } > "$out/script.js"
    mv "$out/script.js" "$script"
done
qt_dir=/usr/lib/$(uname -m)-linux-gnu/cmake/Qt$qt
cmake -S "$out/src" -B "$out/build" -G Ninja -DCMAKE_BUILD_TYPE=Release "-DQT_DIR=$qt_dir" "-DQt${qt}_DIR=$qt_dir"
target=qlcplusengine
[ "$1" = 4.14.3 ] && target=qlcplusui
ninja -C "$out/build" "$target" artnet e131 osc

engine=$out/src/engine
library=$out/build/engine/src
# shellcheck disable=SC2046
g++ -std=c++20 -fPIC -w "$here/main.cpp" -o "$out/reference" \
    "-I$engine/src" "-I$engine/audio/src" "-I$out/src/plugins/interfaces" \
    $(pkg-config --cflags --libs "Qt${qt}Core" "Qt${qt}Gui" "Qt${qt}Multimedia" "Qt${qt}Qml") \
    "-L$library" -lqlcplusengine "-Wl,-rpath,$library"
if [ "$1" = 4.14.3 ]; then
    ui=$out/build/ui/src
    # shellcheck disable=SC2046
    g++ -std=c++20 -fPIC -w -DCONSOLE -rdynamic "$here/main.cpp" -o "$out/reference-console" \
        "-I$engine/src" "-I$engine/audio/src" "-I$out/src/plugins/interfaces" \
        "-I$out/src/ui/src" "-I$out/src/ui/src/virtualconsole" "-I$ui" "-I$ui/qlcplusui_autogen/include" \
        $(pkg-config --cflags --libs Qt5Core Qt5Gui Qt5Widgets Qt5Multimedia Qt5Script) \
        "-L$library" "-L$ui" -lqlcplusui -lqlcplusengine "-Wl,-rpath,$library" "-Wl,-rpath,$ui"
fi
plugins=$out/src/plugins/interfaces
moc=/usr/lib/qt5/bin/moc
[ "$qt" = 6 ] && moc=/usr/lib/qt6/libexec/moc
"$moc" "$plugins/qlcioplugin.h" -o "$out/moc_plugin.cpp"
# shellcheck disable=SC2046
g++ -std=c++20 -fPIC -w -rdynamic "$here/packets.cpp" "$plugins/qlcioplugin.cpp" "$out/moc_plugin.cpp" \
    -o "$out/packets" "-I$plugins" $(pkg-config --cflags --libs "Qt${qt}Core" "Qt${qt}Network")
ln -sfn src/resources "$out/resources"
