# Scenes, collections and palettes

In QLC+ 4: `sceneeditor.cpp`, `consolechannel.cpp`, `clickandgowidget.cpp`, `positiontool.cpp`, `collectioneditor.cpp`.
In QLC+ 5: `SceneEditor.qml`, `BottomPanel.qml`, `LeftPanel.qml`, `ColorTool*.qml`, `PaletteManager.qml`.

## What a scene controls

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| scene-add-fixtures | 4 5 | adds fixtures, a group or a whole universe to a scene | they are in the editor, in the order chosen |
| scene-remove-fixtures | 4 5 | removes fixtures from a scene, after a question | the scene leaves them alone |
| scene-tick-channel | 4 5 | ticks a channel | the scene sets it, also when the value is 0 |
| scene-untick-channel | 4 5 | clears the tick of a channel | the scene never touches it, whatever else plays |
| scene-channel-for-same-type | own | holds Ctrl and ticks or unticks a channel | it changes for all fixtures of the same type and mode in the scene, and only for them |
| scene-value-for-same-type | own | holds Ctrl and pulls a fader, types a value with Ctrl+Enter, changes it there with Ctrl and the arrow keys, or uses the keys of the fader | the value changes for all fixtures of the same type and mode in the scene, and only for them |
| scene-value-for-all-fixtures | own | does the same with Ctrl+Shift, or Ctrl+Shift+Enter for a typed value | the value changes for all fixtures in the scene that have such a channel, also of other types |
| scene-selection-groups | own | keeps the selected fixtures as a group with a name, and clicks on the name later, also in another scene | the fixtures of the group that are in the scene are selected |
| scene-hide-unused-channels | own | ticks "Hide unused channels" | only the channels that the scene sets have a fader, still fixture by fixture |
| scene-tick-all | 4 5 | ticks or clears all channels of the selected fixtures | all of them change |
| scene-channel-groups | 4 | ticks a channel group in the scene | its fixtures are added and its channels ticked |
| scene-channel-group-fader | 4 | moves the fader of a channel group | all its channels have that value |
| scene-keeps-empty-fixtures | 4 5 | leaves a fixture without a ticked channel in the scene | it is still there after saving |

## Values

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| scene-fader | 4 5 | moves the fader of a channel | the scene has the value |
| scene-type-value | 4 5 | types a value or changes it with the arrow keys, and goes on with Tab and Shift+Tab | the scene has the value, the next channel has the focus |
| scene-one-tab-per-fixture | 4 | goes through the fixtures with tabs, Alt+Left and Alt+Right | each shows all its channels as faders |
| scene-all-channels-view | 4 | switches to a view of all fixtures side by side | all channels are there, and the values stay |
| scene-pick-capability | 4 5 | picks a colour, gobo or other range of a channel by picture or name | the channel has a value in that range |
| scene-colour-tool | 4 5 | picks a colour for fixtures that mix colours | their red, green and blue, or cyan, magenta and yellow, give it, live |
| scene-position-tool | 4 5 | sets pan and tilt on a pad or by angle | all heads of the fixture point there |
| scene-copy-paste | 4 5 | copies the values of a fixture and pastes them to another | values and ticks are the same |
| scene-copy-selected-channels | 4 5 | selects some channels with Ctrl and copies them | only these are pasted |
| scene-copy-to-all | 4 5 | copies the values of a fixture to all others | the same channels have the same values |
| scene-several-fixtures | 5 | changes a channel of several selected fixtures | all of them follow |
| scene-highlight | 5 | highlights the selected fixtures | they shine white at full, and nothing is saved |
| scene-fan-values | 5 | sets a range of values over several fixtures by fanning | they go from the first to the last value in the chosen layout |
| scene-faders-by-controller | 5 | sets channels with the faders of a controller | the console does not get these inputs |

## Playing and speed

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| scene-name | 4 5 | names the scene in the editor | the list has the name |
| scene-fade-times | 4 5 | sets fade in and fade out, by typing, dial or tapping | the scene fades in that time |
| scene-live | 4 5 | edits with the output on | every change is on stage at once |
| scene-blind | 4 | turns on blind | changes are saved but not on stage |
| scene-light-heads | own | turns on light while setting positions | the heads that the scene points somewhere shine, each in another colour, and nothing of it is saved |
| scene-to-chaser | 4 | adds the scene as a copy to a chosen chaser | the chaser has a new step with the copy |

## Palettes

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| palette-create | 5 | saves an intensity, colour, position, shutter or zoom as a palette | it is in the list with its kind |
| palette-in-scene | 5 | adds a palette to a scene, for fixtures or groups | the fixtures have its values |
| palette-change-everywhere | 5 | changes a palette | all scenes that use it change |
| palette-fan | 5 | spreads a palette over the fixtures by type, layout and amount | each fixture has its share |
| palette-3d-position | 5 | points fixtures at a place on the stage | pan and tilt follow from where each one hangs |
| palette-search-rename-delete | 5 | finds, renames and deletes palettes | scenes that used a deleted one lose its values |

## Central colours

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| central-colour-follow | own | lets fixtures of a scene, or of a step of a sequence, follow a central colour | they have its values, also in QLC+, and another colour for one of them ends it for that one |
| central-colour-change | own | changes a central colour in the list of them | everything that follows it has the new colour, also what runs |
| central-colour-scene | own | makes a scene that changes a central colour, and starts and stops it | what runs takes the other colour for as long as the scene runs, and nothing of it is saved |
| central-colour-console | own | puts a central colour on the console | a solo frame has a button in each colour, for the scenes that change it or for the usual colours, and everything that follows takes the colour of the button |
| central-colour-wheel | own | lets a fixture with a colour wheel follow a central colour, and picks another colour of the wheel | the wheel turns to the most similar colour, or to the picked one |
| central-colour-matrix | own | lets a colour of an RGB matrix follow a central colour | the matrix has its value, also in QLC+, and changes with it while it runs |

## Collections

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| collection-add | 4 5 | adds functions to a collection | all start together |
| collection-remove | 4 5 | removes functions from a collection | they no longer start with it |
| collection-order | 4 5 | moves functions up and down in it | they start in that order, so that a relative effect after a scene works |
| collection-not-itself | 4 5 | tries to add a collection to itself, directly or through others | it cannot be chosen |
| collection-test | 4 5 | plays the collection from its editor | all its functions run |
| collection-stop | 4 5 | stops a collection | everything it started stops |
