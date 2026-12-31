# Comparison with QLC+

QLC+ decides what is correct. The reference program runs QLC+'s own engine without its UI, on a
clock that follows the ticks, so every run gives the same DMX. `qlcrs-compare` plays the same
functions in QLC+ and in QLCrs and compares every value of every tick. There is no tolerance.

    tools/reference/build.sh 5.4.0 target/qlcplus-5.4.0
    tools/reference/fetch-shows.sh target/shows
    cargo run --release -p qlcrs-compare -- target/qlcplus-5.4.0/reference target/qlcplus-5.4.0/resources target/shows

The packages for Ubuntu 24.04 are in `.github/workflows/ci.yml`. Your own `.qxw` files work too.

For QLC+ 4.14.3, add `--qlc4` before the paths. It leaves out effects that QLC+ 5 fixed,
matrices that QLC+ 5 draws differently, functions that count in beats, which QLC+ 4 reads as
milliseconds, and palettes, which only the UI of QLC+ 5 has.

Scenes, collections, chasers, sequences, effects (EFX) and RGB matrices are compared so far.
Functions that QLCrs cannot play yet are left out, for example the ones that have their times in
the buses of QLC+ 3. Every project gets a steady beat at its own tempo, because there are no input
devices and no music here. `vary-beats.py` makes copies of these projects with other tempos and
speeds, because real ones mostly count whole beats.

Functions run at different levels, which change halfway. QLC+ leaves the scene of a dimmed sequence
dimmed after the sequence has ended. QLCrs does not, so the reference program corrects that.

Random order is left out as well, because the two programs draw different numbers. Matrix scripts
that use random numbers are compared: the build gives them a fixed seed.
