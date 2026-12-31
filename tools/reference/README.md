# Comparison with QLC+

QLC+ decides what is correct. The reference program runs QLC+'s own engine without its UI, on a
clock that follows the ticks, so every run gives the same DMX. `qlcrs-compare` plays the same
functions in QLC+ and in QLCrs and compares every value of every tick. There is no tolerance.

    tools/reference/build.sh 5.4.0 target/qlcplus-5.4.0
    tools/reference/fetch-shows.sh target/shows
    cargo run --release -p qlcrs-compare -- target/qlcplus-5.4.0/reference target/qlcplus-5.4.0/resources target/shows

The packages for Ubuntu 24.04 are in `.github/workflows/ci.yml`. Your own `.qxw` files work too.

For QLC+ 4.14.3, add `--qlc4` before the paths. It leaves out effects that QLC+ 5 fixed
and matrices that QLC+ 5 draws differently, and palettes, which only the UI of QLC+ 5 has.

Scenes, collections, chasers, sequences, effects (EFX) and RGB matrices are compared so far.
Functions that QLCrs cannot play yet are left out, for example the ones that count in beats or that have their times in the buses of QLC+ 3.
Random order is left out as well, because the two programs draw different numbers. Matrix scripts
that use random numbers are compared: the build gives them a fixed seed.
