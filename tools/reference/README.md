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

Scenes, collections, chasers, sequences, effects (EFX), RGB matrices, shows and the scripts of QLC+ 4 are compared so far.
Functions that QLCrs cannot play yet are left out, for example the ones that have their times in
the buses of QLC+ 3. Every project gets a steady beat at its own tempo, because there are no input
devices and no music here. `vary-beats.py` makes copies of these projects with other tempos and
speeds, because real ones mostly count whole beats. `make-pads.py` makes projects for the virtual console with an XY
pad that has every kind of preset, because real pads hardly use them. `make-pictures.py` makes matrices with every kind
of picture and movement, and `make-palettes.py` palettes of every kind, because hardly any public project has one. `make-controllers.py` makes projects whose
controllers have input profiles with every kind of control, and puts these profiles into the resources of QLC+.
`make-scripts.py` makes projects with scripts, because no public one has any.

Functions run at different levels, which change halfway. QLC+ leaves the scene of a dimmed sequence
dimmed after the sequence has ended. A function that a chaser starts twice in a row, or that a cue
list plays again, loses the level of the chaser and shows at full. QLCrs does neither, so the
reference program corrects both.

Channels with two bytes, such as pan and pan fine, can be added to those of other functions. In 4.14.3, the sum ends at
65025 instead of 65535. QLCrs does the same as 5.4.0, and `build.sh` corrects 4.14.3.

The test of a chaser in random order starts at the step that is selected in the editor. QLC+ starts at another one. The
function also keeps its level, which QLC+ sets to full for the test.

Shows, which are `Timeline` in the code, play from the beginning, and with 5.4.0 also from the start of some items.
Sound is not compared. The reference program ignores the end of a sound, because
4.14.3 crashes there without the file. How loud each frequency of the sound input is was recorded once from the
`AudioCapture` of both versions, for the tests in `crates/audio/src/spectrum.rs`. `qlcrs-audio` plays sounds, and differs from QLC+ on purpose:

- A show follows the sound that plays in it, so that the lights stay with the music when the sound card has another
  idea of a second. It runs at half to double speed until both are at the same place. In QLC+, both go their own way.
- A sound whose file or device is missing takes as long as its function says, and clients see why it cannot be heard.
  In QLC+, a sound without its file never ends by itself.
- A sound goes on at its place when its device comes back or its adapter restarts. Until then, it plays on the
  device chosen for this computer, or on the default one.
- A chosen sound input that is missing stays silent, and clients see why. QLC+ 4 listens to another one. The device says
  with which rate and how many channels it records, so there is nothing to set.

The names of sound devices in projects come from Qt and are not the same on every system. A sound whose device has
another name here plays on the chosen or default one, and clients are told so.

What is heard is up to a tenth of a second behind its position, because the sound card has a buffer that long.

Videos are not compared either. `qlcrs-video` shows each one in a window of the player mpv, which has to be
installed. It differs from QLC+:

- Videos and pictures fade with the times of their function and chaser, like in QLC+ 5, but are dark
  when the video ends, and not some time later. In QLC+ 4, they never fade.
- A level below 100% covers the picture with black, so that bright and dark parts fade together. QLC+ 4 takes the same
  amount from every part.
- A window without a place of its own opens 50 pixels below the top of its screen, like in QLC+ 4.
- A video with a place of its own is only as large as that, also if it is for the full screen. QLC+ 5 makes the rest of
  the screen black.
- If a screen is missing, mpv decides which one it takes. QLC+ takes the first one.
- The rotation around the x and y axis can only be half a turn. For any other one, clients are told so.
- The layer is kept in the file, but the video that started last covers the others.
- A video whose file or player is missing takes as long as its function says, and clients see why it is not shown.
- Only files and addresses of streams are played. mpv can do more with an address, and a project can come from anybody.

These differences between shows are left out:

| QLC+ | QLCrs |
| --- | --- |
| The level of a show only dims its first track. | It dims all of them. |
| From the middle of an item, a chaser that loops starts with its first step. | It is where it would be. |
| 4.14.3 runs the steps of an item one tick early if the item does not start exactly on a tick. | Like in 5.4.0. |
| 4.14.3 adds up the durations in a collection to know how long it lasts in a show. | Like in 5.4.0, the longest one counts. |
| In 4.14.3, a function does not play again if its next item follows at once, and the first of two items that overlap ends it for both. | Like in 5.4.0. |
| A show inside a show stops after a tick if its next item follows at once. | It plays again. |
| An item that never ends is over at once if it starts later than 0. | It never ends. |
| A running show ignores that it should start from another position. | It goes there. |

Scripts are only compared with 4.14.3, because 5.4.0 runs them on a clock of their own. Those that start programs are left
out. QLCrs differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| Two scripts that start each other can keep a tick from ever ending, and the light stands still. | A script starts at most 10 times in a tick, and then goes on with the next one. |
| The check of a script only finds lines that it cannot take apart. | It also finds unknown commands, labels and arguments. |
| `random(2s,1s)` can wait for hours, because the smaller number has to come first. | The order does not matter. |
| A program that does not start is not mentioned. | Clients are told. |

Scripts of QLC+ 5 are in JavaScript, and follow the code of 5.4.0 (`scriptrunner.cpp`). Scripts of QLC+ 4 keep their
language and their timing, where 5.4.0 translates them. Different on purpose:

| QLC+ | QLCrs |
| --- | --- |
| What a script does happens a tick or more after it starts or has waited, depending on the computer. | It happens in the same tick, unless all scripts together take longer than 5 ms in it, as they can when they start. |
| A script that uses up all memory ends QLC+. | It is stopped at 256 MB, and clients are told. |
| Once the text of a script is over, the channels that it has set keep their values until the project is closed. | The script goes on until somebody stops it, and then lets go of them. |
| A script that never waits takes a processor for itself. A wait of less than a tick is no wait. | It goes on with the next tick after 1000 calls. A wait of less than a tick takes one. |
| `getFunctionAttribute` and `setFunctionAttribute` know all attributes of a function. | They only know the first one, the intensity. Others are 0 and do not change. |
| A mistake ends the script, and only the log says so. | Clients are told. |
| In a show, an item without a duration lasts as long as all waits of its script, which hangs if it never ends. | The same, but waits in a loop count once, and only times that are written as such. |

A palette that is spread over more than 16 fixtures, some of which stand in the same place, gives these another order in
QLC+: its sorting does not keep equal ones as they were, and is not the same on every system. In QLCrs, they stay in the
order of the scene.

Random order is left out as well, because the two programs draw different numbers. Matrix scripts
that use random numbers are compared: the build gives them a fixed seed.

In QLC+, all matrix scripts share what they keep outside of themselves, by mistake or not. In QLCrs, only those that run
in the same program do, and how many programs there are depends on the computer. No script of QLC+ needs that.

QLC+ sends zeros when it starts. QLCrs goes on where it was, see the [README](../../README.md). The
comparison does not cover this.

## Network packets

`packets/*.txt` hold what the network plugins of QLC+ do with universes and inputs: the steps, and below each one the
packets that it sends and the values that it reports. Both versions do the same. `packets` runs a file again, without
sending anything:

    target/qlcplus-5.4.0/packets target/qlcplus-5.4.0/build/plugins/artnet/src/libartnet.so < tools/reference/packets/artnet.txt

Tests of `qlcrs-artnet`, `qlcrs-sacn` and `qlcrs-osc` do the same steps and compare the packets and values. They leave
out the numbers of packets, the address of the network card, what the program calls itself, and frames that are
repeated.

QLCrs differs from QLC+ on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| The number of the first E1.31 packet is 1, so receivers can ignore the first 20 after a restart. | The first frame goes out twice, with numbers that get past that. |
| An E1.31 input ignores the multicast address of the project and always listens to the one of its universe. | It listens to the address of the project. |
| Without a multicast address, universes after 255 have none that works. | They get the one that the standard gives their number. |
| Answers to a search for Art-Net devices name the universe of QLC+, even if the patch sets another. | They name the one in the network. |
| If an Art-Net universe is an input and an output, the answer names the input only. | There is an answer for each. |
| An Art-Net input gets nothing if the last byte of its universe in the network is 128 or more. | It gets its values. |
| Answers to a search for Art-Net devices have 8 bits of the universe where the standard has 4. | They have 4. |
| Only the first of several inputs for the same Art-Net universe gets values. | All of them do. |
| An Art-Net node stays in the list for good. | After 10 seconds without an answer it says "No answer", and it goes when nothing searches in its network any more. |
| OSC sends no dark channels at the start. | It sends all channels in use, because the receiver may still have others from before. |
| An OSC control that was not used yet gets no light if its profile does not know its path. | It gets the light as soon as it is used. |
| Every OSC name in a profile is used as a path. | Only those that begin with `/` are, for the others the path that came in counts. |
| An OSC path that ends with `_` and a letter counts as the first part of a control. | It is a control of its own. |
| Texts and binary data in an OSC message shift the numbers after them. | They are skipped. |

## USB cables

`qlcrs-usbdmx` has no recordings to compare with. Its tests play the other end of a cable and expect the bytes that
are in the sources of QLC+ 4.14.3. QLCrs differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| The protocol and speed of a cable belong to the computer. | They are the settings `mode` and `frequency` of a patch, which QLC+ ignores. |
| A cable that is missing is replaced by the one at the same position. | It is reported, and used as soon as it is back. |
| A cable without a chip of its own receives when its mode is "Open RX". | It also does when it is only an input and has no mode. |
| "Open RX" guesses from the time between bytes where a frame begins. | On Linux, the system marks it, and on macOS, if its driver does so. Otherwise, the sender has to pause for 20 ms after each frame, or the input fails with that reason. |
| A Pro shows data with any start code as light. | Only the start code 0 is for lights. |
| Before the first frame, a cable gets zeros or nothing, depending on its kind. | It gets nothing. |
| A Vince cable is told to stop when it is closed. | It is not, because after a restart the light would go out. |
| DMX4ALL cables get only what is not dark at the start. | They get the rest, too, but last. |
| The MIDI output of a Pro Mk2 sends every change as control 4. | Each channel has its own control or note, like those of the inputs. |
| At the start, a MIDI output sends nothing for a dark channel, also that of a Pro Mk2. | It sends 0 for controls and notes, which can be on from before a restart. |
| The MIDI input of a Pro Mk2 takes every message of a clock for a beat. | It takes one in 24, like the MIDI adapter. |
| The MIDI input of a Pro Mk2 reads the value of a program change from a byte that the message does not have. | The value is always 255, like with the MIDI adapter. |
| The second port of a Pro Mk2 is for DMX or MIDI, whatever was opened last. | DMX comes first, and MIDI fails with that reason. |

## RDM

Questions to the fixtures behind an Enttec cable or an Art-Net node have no recordings. The tests play the fixtures
as ANSI E1.20 describes them, and the cable and the node with the bytes in the sources of QLC+ 4.14.3. QLCrs
differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| Every packet of a search has the message of Enttec for searches. | Only the one that all fixtures answer. Single fixtures are made silent with the message for questions. |
| A search leaves the fixtures that it has found as they are. | It makes them silent, as the standard asks for, so that they do not cover others. |
| A search over Art-Net ends with the first node that answers. | It collects the answers of all nodes for 3 seconds. |
| Questions over Art-Net go where the light goes. | They go to the node that has the fixture, if a search has found it. |
| A fixture that needs time, or has more to say than fits, shows "TIMEOUT" or "OVERFLOW". | It is asked again until the answer is complete. |

## HID devices

`qlcrs-hid` has no recordings either. Its tests play the devices with the bytes in the sources of QLC+ 4.14.3.
QLCrs differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| A device that is missing is replaced by the one at the same position. | It is reported, and used as soon as it is back. |
| Of several equal joysticks, the position decides. | The setting `port` of the patch decides. |
| A DMX interface gets zeros when QLC+ starts. | It gets nothing before the first frame. |
| The merger mode belongs to the computer. | It is the setting `merger` of a patch. |
| Of the axes of a joystick, macOS shows the last 8 bits. | It shows the first 8, like the other systems. |
| Two joysticks of one name and one USB adapter differ by position. | They differ by the number that Linux gave them, after the USB port. |
| On Windows, an axis that a joystick leaves out can hide the one after it. | The axes follow each other. |

## Loopback, OS2L and ENTTEC wings

Their tests expect what is in the sources and unit tests of QLC+ 4.14.3. QLCrs differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| Only one universe gets OS2L. | Every universe that is patched to it. |
| Half a message of one OS2L program mixes with those of others. | Each program has its own messages. |
| A wing that is missing is replaced by the one at the same position. | It is reported, and used as soon as it is back. |
| Wings are in the list of outputs, too, and do nothing there. | They are not, and a project that uses one is told so. |
| With the grand master turned round, its fader on the controller is sent to the opposite place. | The fader stays where it is. |
| After a page change, only the button that was used shows the number of the page. | Both buttons for pages show it. |
| A button that is down when a wing is first heard counts once it is pressed again. | It counts at once. |
| Only the last universe that opened a loop as input gets it. | All of them. |

## uDMX, Peperoni and Velleman

Their tests expect the bytes in the sources of QLC+ 4.14.3. QLC+ sends to a Velleman K8062 with a library of the maker,
so those bytes come from a [description of its protocol](https://k8062forlinux.sourceforge.net/usbproto.php). QLCrs
differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| The speed and the number of channels of a uDMX belong to the computer. | They are the settings `frequency` and `channels` of a patch, which QLC+ ignores. |
| A device that is missing is replaced by the one at the same position. | It is reported, and used as soon as it is back. |
| Of several equal devices, the position decides. | The setting `port` of the patch decides. |
| A uDMX gets zeros when QLC+ starts. | It gets nothing before the first frame. |
| A wrong number of channels of a uDMX means all 512. | The user is told, and nothing is sent. |
| On Windows, a Peperoni needs the driver of the maker. | It needs the driver WinUSB. |
| On macOS, every Peperoni gets requests, which only reach the first universe. | A USBDMX21 gets what it gets on other systems, but may have to be plugged in again first. |
| A USBDMX21 has two inputs, and the second one never gets anything. | It has one. |
| A Velleman works on Windows only, with its library. | It works everywhere, without it. |

## OLA, SPI, UART, GPIO and DMX4Linux

Their tests expect what the sources of QLC+ 4.14.3 and of OLA say. `qlcrs-ola` was also tried by hand with the server
of OLA 0.10.9, which got the right values. QLCrs differs on purpose here:

| QLC+ | QLCrs |
| --- | --- |
| It can run a server of OLA by itself. | `olad` has to run on the same computer. |
| A server of OLA that is not there when QLC+ starts is never used. | It is used as soon as it is there. |
| The speed of SPI and the chip of GPIO belong to the computer. | They are the settings `frequency` and `port` of a patch, which QLC+ ignores. |
| Of several GPIO chips, the first one is used. | The user has to choose one. |
| Universes on SPI can move while they get their first values. | Nothing is sent before each one has its values. |
| On SPI, a universe keeps its length when its last fixture is removed, until the project is opened again. | It gets shorter at once. |
| Of a universe on SPI, Simple Desk overwrites the next one with channels after the last fixture. | They are left out. |
| A GPIO output is left as it is until its channel first reaches 128. | It gets its level with the first frame. |
| A GPIO input that is low at the start is told. | It is not, because nobody has pressed anything. |
| A GPIO input that is high is told again and again. | Only a change is told. |
| UART, SPI, GPIO and DMX4Linux get zeros or nothing before the first frame. | They get nothing. |

## Saved projects

With `--saved`, before the paths and after `--qlc4` and `--console`, QLC+ plays what QLCrs saves instead of the
original file. The project is written without the help of the original, so nothing that QLCrs gets wrong is hidden by
what it copies.

With `--edited` instead, QLCrs first changes every function and widget, and QLC+ plays the original file with
these edits in it.

Behind the last element of a saved `show.qxw` stands `<?qlcrs …?>` with what QLC+ has no place for. Both versions of
QLC+ ignore it, and drop it when they save. So the same is in a `show.qxw.qlcrs` beside the show, which only counts
when the show has lost its own. Whoever copies a show that QLC+ saved last takes both files, otherwise the show is enough.
It keeps the fixture types as they were, so a show still means the same channels when the library changes. QLC+ always
takes the types of its library. To do the same in QLCrs, save the show in QLC+ and delete the file beside it.
It also keeps what QLC+ 4 forgets about the places of fixtures on the stage when it saves: the third coordinate, two
of the three rotations, the fixed zoom and the lock.
On a flat plan, the third coordinate is the height here if it is not 0, and choosing the view from above keeps it. QLC+ 5
puts every fixture at a height of 1 m then, because a plan of QLC+ 4 has no height.
QLC+ has one whole number of beats per minute for a show and one for the project. The file keeps the exact tempo, where
the beats start, and every change of tempo, and the texts above a timeline. It also keeps the colours that the steps of a
sequence have on a timeline, as long as the sequence has the same name and as many steps. What somebody changes in QLC+
counts more than the file, and opening the show says what was lost that way.
The curves of channels are in the file, too, and count more than those of the library, because another computer may
not have them. QLC+ only looks for curves in its own folders, where QLCrs never writes. So a curve that QLC+ does not
have is also saved as a `.qxmt` file beside the show, and saving says where to copy it.
The input profiles that the show uses are in the file as well, and as `.qxi` files beside the show if QLC+ does not
have them. QLC+ finds them there, so saving only says something if it would take another one with the same name.
Those of the library count more here, because a profile describes the controller and not the show.
The file only has the name of a matrix script. If the library has another one with this name, saving says so.
A step of a sequence can set a channel to zero that the scene of the sequence lights. QLC+ plays that, but leaves the zero
out when it saves the project itself. After that, the step has the value of the scene.

## Texts, pictures and sound in matrices

Matrices with pictures are compared. Those with texts are left out, because the edges of letters are smoothed a little
differently: a pixel at the edge has up to a tenth more or less brightness, and a long text can be a quarter of a pixel
further. What is lit is the same if both find the same font. The size in points is that of a screen with 96 dots per
inch, as on Windows. QLC+ for macOS takes 72, so the same text is smaller there.

| QLC+ | QLCrs |
| --- | --- |
| A matrix with more than 32 columns does not show the sound. | Columns next to each other share one of 32 bands. |
| A picture that cannot be read leaves the matrix dark. | The same, and clients are told why. |
| Groups of any size. | No matrix plays on a group with more than 998001 (999 x 999) cells, because its pictures would take too much time and memory. |
| Any text and any size of font. | Up to 1000 letters, and letters up to 256 pixels high. |
| It underlines texts and strikes them out if the font says so. | It does not, but keeps the font as it is. |
| SVG pictures are shown if the plugin of Qt is there. | They are not shown, and clients are told so. |

## Fixture groups

The arrows in the editor of a fixture group put fixtures into a row or column of the grid. QLCrs does the same, but

- it ends at the edge of the grid and says how many are left. QLC+ goes on outside, where nobody sees them and no
  matrix reaches them.
- it also replaces what is in the top left cell. QLC+ takes that cell for "no cell chosen" and uses the first free one.

## Fixtures

A fixture that is changed to a mode with fewer channels loses the values of the channels it no longer has, in scenes,
sequences, sliders and channel groups. QLC+ 4 keeps them in scenes and sends them to the addresses behind the fixture,
where they move another one.

A fixture with more than 512 channels is left out, because it fits in no universe. QLC+ loads it at address 1 of its
universe, although its own editor does not allow it.

A project of QLC+ with a type that QLC+ does not have gets the one that was loaded from its repository, if there is
one. QLC+ makes plain dimmers of such fixtures.

An RGB panel is wired as in QLC+ 4, but

- the fixtures of a panel that is wired along its columns are called "Column 1", not "Row 1", because that is what
  each of them is. Their size is that of a column, where QLC+ divides the height by the number of columns.
- a fixture never goes on in the next universe. QLC+ offers that as an experiment.

The list of fixtures that QLC+ 4 exports (`.qxfl`) is the same here. An import differs: the groups of the list get the
fixtures of the list, where QLC+ 4 keeps the numbers of the file, which can be other fixtures by then. A group whose number is
in use gets another one, where QLC+ 4 leaves it out.

Exchanging fixtures for others ("Remap fixtures") connects the same channels as QLC+ 4. What it would lose without a need is kept:

- the heads of effects and XY pads, if the new fixture has as many. QLC+ 4 makes all of them the first one.
- entries of effects on the dimmer or the colour. QLC+ 4 only keeps those with pan or tilt.
- each channel of generic dimmers, if the new ones are more or fewer. QLC+ 4 puts all of them on the first one.
- the palettes of scenes, and the part of the area that each head of an XY pad has.

If several old channels are connected with the same new one, a scene takes the value of the last of them, by the number of the old fixture. In QLC+ 4 that is
left to chance in scenes with more than 16 values.

## Virtual console

`build.sh 4.14.3` also builds `reference-console`, which has the virtual console of QLC+ 4:

    cargo run --release -p qlcrs-compare -- --qlc4 --console target/qlcplus-4.14.3/reference-console target/qlcplus-4.14.3/resources target/shows

It presses buttons, moves sliders, turns pages, switches frames off and on, and sends the inputs of
controllers. The DMX values and the lights that controllers get have to be the same. `--shrink`
prints the fewest steps that still make a difference, for single projects.

Frames, buttons, sliders, speed dials, cue lists, XY pads, matrix widgets and labels are compared. The reference program deletes other
widgets, because QLCrs does not have them yet or, for clocks and audio triggers, because QLC+ counts real seconds and
listens to a microphone there, and starts no function with the show. Buttons that
stop everything are not used. The lights of function sliders under a submaster are not compared,
because those sliders jump to the dimmed level only sometimes. The lights of a dial's tap button and
fader are not compared either, because QLC+ sends them from timers. Neither are the lights of a cue
list's fader in steps mode, and of its play button if it has light values of its own, because QLC+
leaves both out. The crossfader is not moved while a cue list pauses. Of an XY pad, only the lights of its pan and
tilt faders are compared: QLC+ keeps those of presets on after their effect has ended, never lights those of head
presets, and sends none for the other controls. Pads of QLC+ 5 files that start between two whole positions are left
out, because QLC+ 4 reads those as 0. The list of patterns of a matrix widget is not used, only its own buttons, knobs
and colours.

QLC+ moves the sliders of relative controls in threads of their own. The reference program moves them with the ticks.
While such a control is not in its middle, the light of its slider is not compared. Only sliders have relative controls
and encoders here, not dials.

QLCrs differs from QLC+ on purpose here, and the reference program corrects QLC+:

| QLC+ 4.14.3 | QLCrs |
| --- | --- |
| Turning a frame on also turns on what is on its hidden pages, so controllers reach it. | Hidden pages stay off. |
| Turning a frame on forgets its submasters until they are moved. | They count at once. |
| A flash button stays down if its frame is turned off while it is held, even after the mouse lets go. | The flash ends when the mouse lets go. |
| A blackout leaves out the curves of channels where the latest value wins, so inverted ones jump. | The curves count. |
| An input that comes in before passthrough is turned on doesn't count until it moves again, or counts with an old value. | The last value of the input counts at once, also after a restart. |
| The last input stays on when passthrough is turned off or another device becomes the input. | It goes off. |
| A chaser that a button starts begins at its first step even if it runs backwards, one tick early, without the level of the button. If it runs already, it starts again. | Every start is the same. |
| A slider that followed its function ignores the value that it had before. | It takes every value. |
| A slider that follows its channels holds them at its saved value when the show opens. | It follows. |
| Files can lack the page in the channel of a control, and then the widget ignores the controller. | The page is not needed. |
| A submaster keeps the hidden limits that it had as a level slider. | It goes from 0 to 255. |
| A slider moves with a function that it had before, though it does something else now. | It does not. |
| Applying a speed dial that nobody has turned yet sets all times to 0. | It sends the time that the dial shows. |
| A cue list forgets the cue that was chosen while it paused. | It goes on with that cue. |
| Pausing a cue list only holds the running cue and the one before. | It also holds older cues that still fade out. |
| A cue list that is stopped while it pauses leaves its lights on. | They fade out. |
| A pause sets the cues after it to the level that the first one had. | They get the level of now. |
| The position of the crossfader also dims the chaser when something else starts it. | It only counts for the cue list. |
| A cue list ignores the button that starts it again right after its last cue. | It starts. |
| After a new speed, a cue list forgets which cue is selected. | It does not. |
| A fader for pan or tilt without one for the fine value reaches 254 and changes the fine value. | It reaches 255 and leaves the fine value alone. |
| A fader for pan also moves tilt back to where its own fader is, and the other way round. | Tilt stays where the mouse left it. |
| Letting go of the button of an XY pad preset presses it again. | Only pressing counts. |
| An XY pad stays in a preset whose effect or scene was stopped elsewhere, and then does not move its heads. | The preset ends. |
| An XY pad stops its effect one tick late. | It stops at once. |
| After a scene preset is turned off, the area of an XY pad is shown, but its faders ignore it. | They keep to it. |
| A preset for the end of an XY pad gives the light of the fader one step more than the mouse there. | The light is the same. |
| A scene preset does not follow an XY pad that has moved its heads before. | It always does. |
| A clock skips a planned function if it misses its second, and stops planning when two have the same time. | It starts all of them, up to ten seconds late. |
| A control that latches presses and releases with its two light values. If the lower one is not 0, that is two presses. | It is always one press and one release. |
| An encoder that repeats its value gets stuck near it, and ignores where the mouse has moved its slider. QLC+ 5 corrects this. | Like in QLC+ 5. |
| Opening the page of a frame that is open already rounds where the sliders with relative controls are. | Nothing happens. |
| The page buttons of a frame that is off keep the light of the page before. | They show the page. |
| Audio triggers round what they hear to their height in pixels. | They have 256 steps. |
| Audio triggers count from 0 again above the loudest value. | They stay at 255. |
| Audio triggers go on in a frame that is off. | They stop, like in QLC+ 5. |
| All audio triggers share one volume of the input, which the last one sets. | Each has its own. |
| A submaster dims the input of audio triggers, and their channels once more. | It only dims the input. |
| After a preset for heads has stopped an effect or a scene, the next press on that one's preset does nothing. | It starts again. |
| A submaster, or turning a frame on, stops a matrix that something else has started if a matrix widget there is at 0. | It goes on. |
| A control for a button of a matrix widget presses it again when it is let go. | Only pressing counts, like in QLC+ 5. |

Clocks also do what QLC+ 5 adds: planned functions can have days, an end and repeats, a countdown can start functions,
and a control turns the plan on or off. These and other parts of QLC+ 5 are different there:

| QLC+ 5.4.0 | QLCrs |
| --- | --- |
| A planned function without an end also starts when the show is opened hours later, and only once until the plan is turned off and on. | It starts at its time, every day, like in QLC+ 4. |
| A planned function with an end starts on one day only, unless it repeats. | It starts every day that is chosen. |
| A key or pad that is let go on another page than it was pressed on leaves its flash on. | The flash ends. |
| In a solo frame, two buttons pressed within the same 20 ms stop each other, and it gets dark. | The last one wins. One control for both buttons still stops both. |
| A pad of several pages of the console can show any of them. | It shows the open page. A pad that only other pages use keeps its light, like in QLC+. |
| The bars of audio triggers from a version 4 file are read as the ones before them. | They are read as what they are. |
| A slider that was saved above 0 starts its function when the show is opened. | Opening a show starts nothing but the startup function, like in QLC+ 4. |
| A bar of audio triggers can move a slider beyond its limits. | The limits count, like in QLC+ 4. |
| A control that turns audio triggers on only does so while it is held. | Every press changes it. |
| Bars of audio triggers that were set up in version 4 react differently, because the bars show decibels. | Audio triggers of version 4 files measure like version 4. |
| A reset stops a stopwatch or countdown, and so does the end of a countdown. | They go on, like in QLC+ 4. |
| Saving keeps where an XY pad is and the time that a speed dial shows. | In files of version 5, they stay as in the file, because QLCrs would drop what it does not know of them. In files of version 4, they are kept. |

Matrix widgets do what QLC+ 4 does, also in files of version 5. In QLC+ 5.4.0, each widget has its own colours and
pattern, which count while its fader is above 0. In QLCrs, they change the matrix itself, whoever has started it.

Without the console, the shows take turns with what the first universe does with its input: nothing, and each kind of
passthrough that the version of QLC+ has.

The comparison treats the pages of the console of QLC+ 5 as frames, because QLC+ 4 has no pages to open.
Solo frames leave alone what something else has started, like in QLC+ 4. What they do in version 5 is not compared,
only tested against what its code says.

QLC+ 4 drops what it does not know of a clock or of audio triggers when it saves a show, such as the control for their
volume. When the sound input is lost, the bars of audio triggers stay where they are, like in QLC+.

These differences are left out of the comparison instead (`can_compare` in `crates/compare/src/console.rs`):

| QLC+ 4.14.3 | QLCrs |
| --- | --- |
| Flashing a scene that runs already does nothing, and then the scene starts anew. | The flash adds to the scene, which goes on. |
| Of several people who hold the same flash button, the first one who lets go ends the flash. | It goes on until the last one lets go, because nobody can see who else holds it. |
| Of several submasters in a frame and the frames in it, moving one forgets the others or dims twice. | All of them multiply. |
| Turning on or dimming a frame gives a function the level of a slider in it, even if the slider is at 0 and another widget started the function. | Only widgets that are in use count. |
| A slider changes the level of a chaser after the steps of the same tick, so a step that just ended keeps the old level while it fades out. | The level comes first. |
| Doubling or halving an endless speed dial gives other times. | It stays endless. |
| A speed dial that stops being endless sends the time that its number fields show before the new one. | It only sends the new one. |
| After a pause of 30 s, tapping starts over, but the taps from before still count for the average. | They do not. |
| A speed dial changes the functions of the show, so its times are saved with it. | They count until the show is closed or somebody edits the speed. |
| Skipping to another cue in the middle of a crossfade shows it at full. | It gets the level of the crossfader. |
| A crossfade between two cues with the same scene goes dark. | The scene stays on. |
| A crossfade between two steps of a sequence goes dark. | The next step comes at the end of the fader. |
| The cues of old files become a chaser whose steps last no time. | Each cue lasts until somebody goes on. |
| The crossfader and submasters do not dim cues that are collections. | They do. |
| What a matrix widget changes is saved with the show. | It counts until the show is closed or somebody edits the matrix. |
| A new pattern with fewer steps can leave a ping-pong matrix beyond its last step for good. | It turns around at the last step. |
| A matrix widget that does not apply changes immediately only fades its first two colours later, and the setting is lost when the file opens, whatever it says. | Its colours and patterns wait for the next round, and the setting stays. |
| The kinds of light of a speed dial's presets are lost when the show opens. | They stay. |
| An inverted slider that waits for its controller compares the positions the wrong way round, so it moves too early or never. | It compares them the right way round. |

Nothing is edited while the comparison plays. There, one more thing differs: a channel that somebody unticks in the
scene editor stays lit in QLC+ until the editor closes. In QLCrs, it goes dark at once.

## Simple Desk

    cargo run --release -p qlcrs-compare -- --qlc4 --desk target/qlcplus-4.14.3/reference-console target/qlcplus-4.14.3/resources target/shows

It holds and resets channels and plays cues while functions play. Hardly any public show has cues that fade, so with
`--edited` every show gets some first.

QLC+ 4 counts channels over all universes here, but reads some of them as addresses in one universe. After the first
universe, every channel is a dimmer that fades in from 0, and a reset does not bring back its default. `build.sh`
corrects this. These differences are left out of the comparison instead:

| QLC+ 4.14.3 | QLCrs |
| --- | --- |
| Flashing a playback that runs shows nothing, and then its light goes out. | The first cue shows as well, and the playback goes on. |
| Resetting a channel that Simple Desk does not hold can make it dark for good. | Nothing happens. |
| Choosing another cue in the list also holds the channels of the cue before. | It holds only those of the chosen cue. |

## Web page

`qlcrs-web` speaks the web socket commands of `webaccess/src/webaccess.cpp` in 4.14.3. This was read there and not
compared automatically. It differs from QLC+ on purpose:

- Pages of the internet are refused, also those that reach this computer under a name of their own. Otherwise any
  page that somebody opens at home could play the show. An own page works from a file or from a computer with a
  private address, but only operates: opening a project needs the page of QLCrs. A browser gives a page in a file the
  same origin as a frame that hides its own, so with `--web` and no users, a page of the internet can still
  operate the show that way. With `--web-auth` it has to know a password.
- A browser cannot open a project whose scripts start programs on the computer.
- Pictures are only sent if the show uses them and they are pictures. QLC+ sends any file whose path it is asked for.
- Values above 255 count as 255, where QLC+ starts again at 0.
- New passwords are stored as SHA-256 with a salt. Those of QLC+ are still read.
- Notes of cues can only be changed by a user who may do everything, because they are an edit of the show.
- A browser that answers no ping for 4 seconds is disconnected, so that a phone that leaves the network lets go of its
  flash. Programs with an own web socket have to answer pings, as the standard says.
- The grand master and the mode need a user with level 10. In QLC+ every user can change them.
- Controls of an animation widget are counted from 30 in their order. QLC+ has gaps after one was deleted.
- `QLC+IO` counts a device by the position that it has in QLC+, and the settings page by what tells it from others, so
  that one that is unplugged at this moment does not lead to another. A device that another universe uses is not taken
  from it. Passing on is the highest value, as everywhere in version 4.
  `QLC+IO|INPUT` keeps the profile, and `None` removes all outputs. Where equal devices make the position
  uncertain, nothing is connected.
- A fixture file that a browser loads only replaces another definition with its name after a question, or if it is sent
  to `/replaceFixture`. The page has no list of the loaded files.
- `CUE_PROGRESS`, `CUE_SHOWPANEL` and the `QLC+SYS` commands for the network of a Raspberry Pi do not exist.

## Monitor

The pictures are not compared. The colour of a fixture is made differently on purpose, in the plan from above and in three
dimensions:

| QLC+ | QLCrs |
| --- | --- |
| In version 4, a lamp that mixes its colour looks white while its colour wheel is at "Open". | It shows the mixed colour, as on the stage and in version 5. |
| In version 4, the colour of a wheel replaces what cyan, magenta and yellow leave, and only the first wheel counts. | The light goes through all of them, as in version 5. |
| In version 5, a wheel also filters what red, green and blue mix, so that "Red" looks black while only blue is up. | The colour of the wheel replaces the mix, as in version 4, because most of these lamps make it with the same lights. |
