# User stories

Everything a user can do with QLC+, and so everything QLCrs has to do. The list comes from the windows, menus, keys,
manual and change logs of QLC+ 4.14.3 and 5.4.0. The interface may look different, the result may not.

| File | About |
| --- | --- |
| [project.md](project.md) | files, design and operate, emergency controls, window, command line |
| [fixtures.md](fixtures.md) | fixtures, channel options, groups, remapping |
| [definitions.md](definitions.md) | fixture types and their editor |
| [functions.md](functions.md) | list, folders, picker, wizard |
| [scenes.md](scenes.md) | scenes, palettes, collections |
| [chasers.md](chasers.md) | chasers and sequences |
| [effects.md](effects.md) | effects (EFX) |
| [matrices.md](matrices.md) | RGB matrices |
| [media.md](media.md) | audio, video, scripts |
| [shows.md](shows.md) | shows on a timeline |
| [console.md](console.md) | building the virtual console, controllers and feedback |
| [widgets.md](widgets.md) | using the virtual console |
| [devices.md](devices.md) | universes, devices, profiles, tempo |
| [desk.md](desk.md) | simple desk, monitor, dump |
| [web.md](web.md) | web page and remote control |

One row is one story. **ID** is how tests, designs and commits refer to it, and never changes. **Version** says which
QLC+ has it: `4` is 4.14.3, `5` is 5.4.0. Where both have it and differ, version 4 counts. `own` is a wish of a user
that QLC+ does not have, which the source of both versions has to show. What it does still has to end up in a `.qxw` that QLC+ 4 plays the same.

## Different steps

Users of QLC+ get a better QLC+, not a program they have to learn, and they can always go back to QLC+ with their
show. So a story takes the same steps as in QLC+ 4, unless this table gives a reason.

| Story | In QLC+ 4 | Here | Reason |
| --- | --- | --- | --- |
| `grand-master` | a click beside the handle moves it | only the handle moves it | a slip must not change the light |
| `grand-master-hidden` | it is never there | it is there while it is below 100% | nobody could end that during a show |
| `no-exit-in-operate` | the program refuses to close | it asks: keep playing without the window, end the show, or cancel | the show goes on without the window, so nobody has to leave operate mode for that |
| `slider-level`, `slider-playback`, `slider-submaster` | a click beside the handle moves it there | the slider follows the hand from where it is | a slip must not change the light |
| `delete-functions`, `delete-folder`, `scene-remove-fixtures`, `effect-remove-heads`, `delete-fixtures`, `delete-fixture-group`, `remove-from-fixture-group`, `console-delete`, `universe-delete`, `show-delete-item`, `show-delete-track` | a question comes first | it is done at once | undo brings everything back |
| `fill-row-or-column` | heads that do not fit get cells outside the grid | they are not added, and a notice says so | a matrix never reaches them there |
| `channel-options-for-type` | "same type" changes the channel with the same number, also on a fixture in another mode | it changes the same channel, wherever the mode has it | the number can belong to another channel there |
| `edit-modifier` | a saved curve goes into the folder of QLC+ | it goes into the folder of QLCrs, and as a `.qxmt` file beside every show that uses it | QLCrs never writes into the folders of QLC+, and the show still opens there once the file is copied |
| `monitor-channels` | the values stay during a blackout | they are 0, and the monitor says "Blackout is on" | it shows what goes out |
| `stage-view-3d` | QLC+ 4 has none | only the modern look offers it | the classic look stays as QLC+ 4 |
| `central-colour-follow`, `central-colour-change`, `central-colour-scene`, `central-colour-console`, `central-colour-wheel`, `central-colour-matrix` | every scene has its own colours; QLC+ plays those that were saved last, and a scene that only changes a central colour does nothing there | both looks offer them | a colour for many scenes is changed in one place |
| `profile-edit`, `profile-delete` | a profile is saved over the one in the folder of QLC+, also one that came with it | it goes into the folder of QLCrs, and as a `.qxi` file beside every show that uses it; deleting it brings back the one of QLC+ | the same as for curves |
| `remap-fixtures`, `remap-channel` | the window closes without a word, and a file of the same name is replaced | it asks before it closes, and wants another name | the connections are a lot of work, and nobody can undo a replaced file |
| `remap-automatically` | each old fixture that stays is cloned by itself | one button clones all that are not connected yet | many clicks, and a forgotten fixture loses its values |
| `remap-fixtures`, `remap-channel` | two clicks select the rows, a third one connects them | the same, and with a tick a line can be dragged from one row to the other | a rig with many lamps takes too many clicks |
| `remap-fixtures` | the buttons explain in a message why they can do nothing | they are off | as everywhere else |
| `colours-of-interface` | a style sheet in the folder of QLC+ | a button for light and dark, and a menu with two looks; the first one is that of QLC+ | nobody has to write a file, and every mark stays readable |
| `audio-input` | sample rate and channels can be chosen | the input is used as the computer has set it | all channels are mixed anyway, and QLC+ takes the setting of the computer, too, if the chosen one does not work |
| `scene-position-tool`, `scene-colour-tool` | they set the fixture of the open tab | they set all selected fixtures | several heads are set in one step |
| `scene-one-tab-per-fixture` | a scene opens with a tab for each fixture | all fixtures are side by side until somebody turns the tabs on | what a scene does can be seen at once |
| `scene-copy-selected-channels` | channels of several fixtures can be selected | only those of one, and not any more once another fixture is selected or its tab opens | copying takes nothing that nobody sees, and it is clear whose values they are |
| `scene-to-chaser` | the chaser is chosen in a list that stays in the toolbar | a click on the button asks for the chaser | the toolbar has no room for the list |
| `show-add-track` | the list of functions to add has an entry for a new track | a button above the tracks adds it | it is where the tracks are, without a list to open |
| `show-no-overlap` | two items cannot touch | one can start where the other ends | the lights go on without a gap |
| `save-project` | the file is replaced | the same, but the version that QLC+ saved stays beside it as "… before QLCrs.qxw" | the way back to QLC+ is always there |
| `save-project-as` | the file has all that QLC+ knows | behind it stands what only QLCrs knows, such as exact tempos and the texts above a timeline, and a notice lists what QLC+ forgets when it saves the file | a copy of the file has everything |
| `show-waveform` | each sound has its own choice, and none after a restart | one choice is for all sounds, and it stays | nobody has to choose again for every song |
| `show-snap` | an item goes to the line before it | it goes to the nearest line | it lands where the mouse let it go |
| `show-copy-paste-item` | a sequence cannot be pasted on the track of another scene | it goes to the track of its scene, or to a new one | nobody has to know which track belongs to which scene |
| `show-move-item`, `show-delete-item`, `show-delete-track` | shows can also be changed in operate mode | only in design mode; tracks can be muted in both | a slip must not take light off the stage |
| `show-delete-track` | Delete takes the track if no item is selected | only if the track itself was clicked | pressing Delete twice must not take the whole track |
| `profile-detect` | a message explains the wizard, and OK waits until it is off | a line below the list says what to do, and OK ends it | one click less |
| `stage-view-fixtures` | new fixtures all land in the corner | they stand beside each other | one would hide the others |
| `stage-view-place` | a fixture can be dragged off the plan, and in feet the fields are wrong | it stops at the edge, and the fields fit the plan | nobody would find it again |
| `stage-view-place` | fixtures on the plan can be dragged and changed during a show | in Operate they can only be selected | nobody moves one by accident |
| `chaser-test-from-step` | the step on stage is also selected | it is marked, and the selected one stays | edits must not land on another step because the test goes on |
| `matrix-to-sequence` | ping pong writes the first picture a second time at the end, and a single shot loops | every picture once, and a single shot ends | the sequence plays what the matrix played |
| `scene-pick-capability` | channels other than colours, gobos and effects list every single value, and a colour that is mixed has a bar to click on | all have the same list with a picture or number, and only if they have several ranges | the fader beside it sets any value |
| `scene-colour-tool` | the tab of one fixture, or of a group of channels, gets the colour | the selected fixtures get it, or all | the strips are beside each other, and a selection is how everything else there works |
| `console-move` | a drag moves the widget under the mouse, also when several are selected | all that are selected move together | what is selected belongs together, as for every other command |
| `console-resize` | a widget can be dragged larger than its frame, which cuts it off | it stops at the edge of the frame; one that is larger already stays so until it is made smaller | what is cut off cannot be seen or used |
| `console-align` | version 5 has buttons for the left, right, upper and lower edge of one of the widgets, and for equal gaps | the right-click menu has them, and the centres too; all go to the outermost edge of the selection, within one frame | other programs do it so, and nothing leaves its frame |
| `effect-mode-per-head`, `effect-reverse-head` | the menu and the tick change their own row, also when several are selected | all that are selected change together | what is selected belongs together, as for every other command |
| `effect-pattern`, `effect-size-place`, `effect-lissajous` | another shape or size keeps the duration, so the heads go faster or slower | the duration changes with the way, unless "Same speed for every shape" is off | the heads keep their speed, and QLC+ plays the saved duration the same |
| `effect-size-place` | only the fields change the shape | the mouse moves, sizes and turns it in the preview, too | the shape is seen where it is changed |
| `effect-preview` | the preview only shows | Ctrl and a click points all heads there until somebody ends it, in design mode only | a place on the grid can be looked at on stage |
| `effect-lissajous` | its fields are grey for other shapes | they are only there for Lissajous | the others stay in sight without scrolling |
| `script-insert-command` | a random number goes to the start of the line, and a program without arguments gets an empty one | the number goes to the cursor, and there is no argument | there, the number is part of no command |
| `console-copy-paste`, `console-cut-paste` | pasting while the copied frame is still selected does nothing | the copies go into the frame around it | otherwise, a copied frame needs a click elsewhere first |
| `device-same-model` | a device that another universe uses is not in the list | it is there without a tick to set, and says which universe has it | it must be clear where a controller is |
| `universe-delete` | also works in operate mode | only works in design mode | the lights of the universe would go out in the middle of a show |
| `input-detect` | "Auto Detect" goes on after the first control, also in several fields at once | it takes one control and ends, and only one field waits | the next control that is touched must not replace the one just connected |
| `live-edit-console` | controllers do nothing while the console is edited during a show | they still work, also the one that "Auto Detect" waits for | the show goes on |
| `console-size` | the console ends at its size, and widgets beyond it cannot be reached | it reaches as far as its widgets | nothing in a show is out of reach |
| `dump-to-widget` | every button and slider is listed, and all ticked ones get the name of the scene | only those that start a function are listed | a blackout button must not be labelled as a scene |
| `dial-turn-type` | hours, minutes, seconds and milliseconds have a field each, and plus, minus and the dial change the one used last, by 1 | one field for the whole time, such as `1m12s800ms`; plus, minus and the dial change the smallest unit that is shown, milliseconds by 100 and 10 | it fits into small dials, the fade times of functions are typed the same way, and 1 ms is too little to see |
| `pad-fixtures` | the range is set in a window of its own, with numbers only, and the fixtures do not move | it is set above the list, for all fixtures or the selected ones, with a picture or with numbers, and the fixtures go to each limit, with their light on if wanted | nobody can tell from a number where the light ends |
| `pad-fixtures` | heads with only pan or only tilt can be added, and a question comes before a fixture is removed | such heads are not offered, and it is done at once | a pad does not move them, and "Cancel" brings everything back |
| `pad-move` | a click beside the handle of a side fader moves it there | the handle follows the hand from where it is | a slip must not move the light |
| `pad-move` | a head outside of its range is shown at the edge | it is there, too, but hollow | it is not where the pad says |
| `pad-scene-preset`, `pad-effect-preset` | the pad shows the fixtures of the scene or effect while it runs | it always shows its own | a point that is another fixture all of a sudden misleads |
| `cue-progress` | while a cue fades in, the bar counts down the whole cue, and only its colour says that it fades | it says "Fade In" and counts down the fade, then "Hold" and the rest | the time belongs to the word beside it |
| `cue-edit-note` | the double click that opens the note also starts the cue | it only opens the note | writing a note must not change the light |
| `cue-crossfade`, `cue-steps-fader` | a click beside the handle moves the fader there | the handle follows the hand from where it is | a slip must not move the light |
| `wizard-functions` | "Primary colours" and "16 Colours" make scenes for fixed colours, dark ones too | one entry "Colours" has a tick for each colour, without dark ones but with amber | nobody has to delete what they never use |
| `wizard-functions` | everything found is made | each function can be unticked first | the same |
| `wizard-functions` | the scene for blue is pure blue | it has a third of green, too | pure blue looks nearly dark beside the other colours |
| `wizard-functions` | names end with the type of the fixtures, and no folder is made | they begin with it, and each type has a folder | what belongs together stands together in the list |
| `wizard-functions` | also works in operate mode | only works in design mode | the console must not change in the middle of a show |
| `wizard-widgets` | small buttons repeat the whole name, such as "Animation Random Row" | wider ones without what the frame already says | the end of the name, which tells them apart, would be cut off |
| `wizard-widgets` | the widgets land on what is already on the console, and pages are named F0 and H0 | they land below it, and pages have the names of the fixtures | nothing is covered, and a page says what it moves |
| `animation-at-once` | without the tick, colours still change at once, and the tick is back after loading | colours and patterns wait for the next round, also after loading | the setting does what it says |
| `animation-presets` | "Image" is in the list, without a place for its file | it is not in the list | such a button could show nothing |
| `pick-no-function` | for the function that starts with the show, the list has "<No function>" | the button that chose it also switches it off; a widget has "Detach", as in QLC+ | it is where the function was chosen, without a list to open |
| `stack-edit-cue` | "Edit cue stack" opens fields for the name and dials for the times | both are typed in the list at any time, a time for all selected cues; "Edit cue stack" puts the selected cue on the faders, as before | the steps of a chaser work the same way |
| `input-key` | the window with the key closes with "OK" | it closes with the key | nothing is left to choose |
| `new-fixture-type`, `open-fixture-type` | the fixture definition editor is a program of its own, and QLC+ reads new types when it starts | it opens from "Add fixture", and a saved type is selected there at once | a lamp without a type turns up while fixtures are added |
| `open-fixture-type` | a saved type goes into the folder of QLC+ | it goes into the folder of QLCrs, and as a `.qxf` file beside every show that uses it | QLCrs never writes into the folders of QLC+, and the show still opens there once the file is copied |
| `add-type-channel`, `edit-capabilities`, `edit-mode`, `edit-heads` | channels, modes and heads open windows of their own, one over the other | the fields are beside the list | the next one is one click away |
| `clone-mode` | it asks for a name first | the copy is there, and its name is ready to be typed | no window to close |
| `add-type-channel`, `edit-mode` | removing a channel or a mode asks first | it is done at once | the editor has undo for every step |
| `open-fixture-type` | there is one definition for all shows | it asks which one to edit if the show has another one than the library | the newer one must not get lost |
| `capabilities-overlap` | the editor says so, and still saves | it does not save | QLC+ leaves out the second one when it reads the file |
| `slider-click-and-go` | the colour and the level close their menu after one click | they stay open until a click beside them | the next shade is one click away |
| `clock-schedule` | the window only asks for the time; until when, the days and repeating came with version 5 | all of them are there, and "Start the functions" switches the schedule off | a show of either version can be edited |
| `clock-stopwatch` | hours, minutes and seconds of a countdown have a field each | one field, which also takes "1:30" | less to click |
| `trigger-target` | the window for choosing a widget lists them in a table | a list with search | a large console has hundreds |
| `trigger-on-off` | a control can only turn them on or off | another one can move the input volume, as in version 5 | a show of either version can be edited |
| `audio-change-file`, `video-address` | the function is renamed after the new file | only if it still has the name of the old one | a name that the user typed is not lost |
| `matrix-dimmer-control` | a box that only shows for old shows which have it on, and goes away with the tick | the control mode is "Dimmer" | the box does nothing else |
| `language` | the program speaks the language of the computer, without a choice | the last entry of the help menu is a list, as in the settings of version 5 | the language of the computer may be another one than that of the user |
| `start-with-language` | `--locale` wants the name of a file, so `de_AT` gives English | the country may be another one or missing | an Austrian reads German |

## Tests

`cargo test -p qlcrs-stories` runs the stories against QLCrs and ends with a table of how many work, by area. A story

- **works** when a test does it through the real window, with clicks and keys, or when it is about QLC+ 4.14.3 reading our
  files and CI lets QLC+ itself show it (`qlcrs-compare --saved` and `--edited`),
- works **partly** when that test names something the story promises and QLCrs does not do,
- is **engine only** when just the engine can do it, so a client could, but nobody at the window,
- is **missing** when no test shows it. A few of these work and are tested elsewhere, such as USB adapters and
  joysticks.

Only a test that fails makes the run fail. All that does not work yet is listed as ignored, and
`cargo test -p qlcrs-stories -- --ignored --list` prints it. A name or a part of it runs single stories.

To add a test, write a function with the ID of the story as its name, `_` for `-`, and put it into the list of its
file in `crates/stories/tests/stories/`.
