# Comparison with QLC+

QLC+ decides what is correct. The reference program runs QLC+'s own engine without its UI, on a
clock that follows the ticks, so every run gives the same DMX. `qlcrs-compare` plays the same
scenes in QLC+ and in QLCrs and compares every value of every tick. There is no tolerance.

    tools/reference/build.sh 5.4.0 target/qlcplus-5.4.0
    tools/reference/fetch-shows.sh target/shows
    cargo run --release -p qlcrs-compare -- target/qlcplus-5.4.0/reference target/qlcplus-5.4.0/resources target/shows

The packages for Ubuntu 24.04 are in `.github/workflows/ci.yml`. Your own `.qxw` files work too.

Only scenes are compared so far. A scene that QLCrs cannot play yet is left out, for example one
that uses palettes or that has its fade times in the buses of QLC+ 3.
