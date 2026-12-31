# Chasers and sequences

In QLC+ 4: `chasereditor.cpp`, `speeddialwidget.cpp`. In QLC+ 5: `ChaserEditor.qml`, `SequenceEditor.qml`, `ChaserWidget.qml`.

## Steps

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| chaser-add-steps | 4 5 | adds functions as steps after the selected one | they are there in the order chosen |
| chaser-remove-steps | 4 5 | removes steps | the functions stay in the project |
| chaser-move-steps | 4 5 | moves steps up or down | they play in that order |
| chaser-cut-copy-paste | 4 5 | cuts, copies and pastes steps | they are at the selected place, or at the end |
| chaser-duplicate-steps | 5 | duplicates the selected steps | the copies follow them |
| chaser-shuffle | 4 5 | shuffles the selected steps | the order is new and stays that way |
| chaser-step-note | 4 5 | writes a note for a step | cue lists show it |
| chaser-print | 5 | prints the steps | the page has names, times and notes |

## Times

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| chaser-common-times | 4 5 | uses one fade in, hold and fade out for all steps | every step takes that time |
| chaser-times-per-step | 4 5 | gives each step its own times | each step takes its own |
| chaser-times-of-functions | 4 5 | uses the fade times of the functions | each step fades like its function |
| chaser-type-times | 4 5 | types a time as `1m12s.80` or in seconds | both are understood |
| chaser-hold-duration | 4 5 | changes hold, fade in or the whole duration of a step | duration is always fade in plus hold |
| chaser-several-steps-times | 4 5 | sets a time for several selected steps | all have it |
| chaser-endless-step | 4 5 | makes a step endless | it stays until someone goes on |
| chaser-speed-dial | 4 5 | sets a time with the dial or by tapping | the steps have it |
| chaser-fit-duration | 5 | sets the duration of the whole chaser | the steps are stretched to fit |
| chaser-in-beats | 5 | counts in beats instead of time | the steps change on the beat |

## Playing

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| chaser-run-order | 4 5 | chooses loop, single shot, ping-pong or random | it plays that way |
| chaser-direction | 4 5 | chooses forward or backward | it plays that way |
| chaser-test-from-step | 4 5 | plays it from the selected step in the editor | it starts there and marks the current one |
| chaser-test-step-through | 4 5 | goes to the next or previous step while testing | the stage follows |

## Sequences

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| sequence-create | 4 5 | makes a sequence with fixtures of its own | it has a scene of its own that the list hides |
| sequence-step-values | 4 5 | selects a step and changes values | only that step changes, and it is on stage while testing |
| sequence-new-step-copies | 4 5 | adds a step | it starts with the values of the step before |
| sequence-channels | 4 5 | ticks another channel in the sequence | all steps can set it |
| sequence-play | 4 5 | plays a sequence with fades | values go from step to step in the times set |
