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

QLC+ sends zeros when it starts. QLCrs goes on where it was, see the [README](../../README.md). The
comparison does not cover this.

## Virtual console

`build.sh 4.14.3` also builds `reference-console`, which has the virtual console of QLC+ 4:

    cargo run --release -p qlcrs-compare -- --qlc4 --console target/qlcplus-4.14.3/reference-console target/qlcplus-4.14.3/resources target/shows

It presses buttons, moves sliders, turns pages, switches frames off and on, and sends the inputs of
controllers. The DMX values and the lights that controllers get have to be the same. `--shrink`
prints the fewest steps that still make a difference, for single projects.

Frames, buttons, sliders and labels are compared. The reference program deletes other widgets and
starts no function with the show, because QLCrs cannot do that yet. Buttons that stop everything
are not used. The lights of function sliders under a submaster are not compared,
because those sliders jump to the dimmed level only sometimes.

QLCrs differs from QLC+ on purpose here, and the reference program corrects QLC+:

| QLC+ 4.14.3 | QLCrs |
| --- | --- |
| Turning a frame on also turns on what is on its hidden pages, so controllers reach it. | Hidden pages stay off. |
| Turning a frame on forgets its submasters until they are moved. | They count at once. |
| A flash button stays down if its frame is turned off while it is held, even after the mouse lets go. | The flash ends when the mouse lets go. |
| A blackout leaves out the curves of channels where the latest value wins, so inverted ones jump. | The curves count. |
| A chaser that a button starts begins at its first step even if it runs backwards, one tick early, without the level of the button. If it runs already, it starts again. | Every start is the same. |
| A slider that followed its function ignores the value that it had before. | It takes every value. |
| A slider that follows its channels holds them at its saved value when the show opens. | It follows. |
| Files can lack the page in the channel of a control, and then the widget ignores the controller. | The page is not needed. |
| A submaster keeps the hidden limits that it had as a level slider. | It goes from 0 to 255. |
| A slider moves with a function that it had before, though it does something else now. | It does not. |

These differences are left out of the comparison instead (`can_compare` in `crates/compare/src/console.rs`):

| QLC+ 4.14.3 | QLCrs |
| --- | --- |
| Flashing a scene that runs already does nothing, and then the scene starts anew. | The flash adds to the scene, which goes on. |
| Of several submasters in a frame and the frames in it, moving one forgets the others or dims twice. | All of them multiply. |
| Turning on or dimming a frame gives a function the level of a slider in it, even if the slider is at 0 and another widget started the function. | Only widgets that are in use count. |
