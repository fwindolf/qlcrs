# Simple desk, monitor and dump

In QLC+ 4: `simpledesk.cpp`, `simpledeskengine.cpp`, `monitor/`, `dmxdumpfactory.cpp`.
In QLC+ 5: `SimpleDesk.qml`, `DMXView.qml`, `2DView.qml`, `3DView/`, `PopupDMXDump.qml`.

## Simple desk

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| desk-channel | 4 5 | moves the fader of a channel, types a value or changes it with the arrow keys | the channel has the value, whatever plays, and is marked |
| desk-reset-channel | 4 5 | resets one channel | it goes back to what the show sends |
| desk-reset-universe | 4 5 | resets the universe | all channels do |
| desk-universe-page | 4 5 | goes to another universe or page of channels | their values are shown |
| desk-by-fixture | 4 | shows channels by fixture | each fixture has its channels with names |
| desk-shows-output | 4 5 | plays a function | the faders show its values |
| desk-channel-groups | 4 | moves the fader of a channel group | all its channels follow |
| desk-keypad | 5 | types commands such as `1 THRU 10 AT 50` | the channels have the values |

## Cue stacks

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| stack-record-cue | 4 | records the values as a cue of the selected playback | the stack has it |
| stack-edit-cue | 4 | changes values, name and times of cues, also of several | they are kept |
| stack-order | 4 | drags cues to another place or deletes them | they play in the new order |
| stack-play | 4 | plays with next, previous and stop | cues fade in their times |
| stack-playback-fader | 4 | moves the fader of a playback | its stack starts, has that level and stops at 0 |
| stack-flash | 4 | holds flash of a playback | the first cue shows |
| stack-clone | 4 | clones a stack to another playback | both have the cues |

## Monitor

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| monitor-channels | 4 5 | watches the channels of all fixtures | values are what goes out |
| monitor-numbering | 4 5 | shows addresses in the universe or in the fixture | the numbers fit |
| monitor-units | 4 | shows values as DMX or percent | they fit |
| monitor-universe | 4 5 | shows one universe or all | only its fixtures are there |
| monitor-font | 4 | chooses the font | it is used now and after a restart |
| stage-view | 4 5 | sees the fixtures on a plan of the stage | colour, dimmer, shutter, pan and tilt are what goes out |
| stage-view-fixtures | 4 5 | adds fixtures to the plan or takes them off | only these are on it |
| stage-view-place | 4 5 | drags and turns fixtures on the plan, or types the place | it is kept in the project |
| stage-view-size | 4 5 | sets width and height in metres or feet | the grid fits |
| stage-view-gel | 4 5 | gives a dimmer the colour of its gel | it shines in it |
| stage-view-background | 4 5 | puts a picture behind the plan | it is shown |
| stage-view-background-function | 4 | puts another picture for single functions | it changes when they start |
| stage-view-labels | 4 5 | shows or hides the names | they are there or not |
| stage-view-direction | 5 | looks from above, the front or a side | the plan fits |
| stage-view-3d | 5 | looks at the stage in 3D, and places fixtures with their height | beams are where the heads point |

## Dump

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| dump-to-new-scene | 4 5 | saves what is on stage as a scene | playing it gives the same picture |
| dump-to-existing-scene | 4 5 | overwrites a scene | it has the new values |
| dump-some-channels | 4 5 | chooses channels, or only those that are not 0 | the scene has only these |
| dump-to-widget | 4 | adds the scene to chasers, buttons or sliders at once | they use it |
