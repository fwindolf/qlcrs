# Shows

Functions on a timeline. In QLC+ 4: `showmanager/`, `showeditor.ui`. In QLC+ 5: `qmlui/qml/showmanager/`.

## Building

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| show-create | 4 5 | makes a show with a name | it is empty and open |
| show-choose | 4 5 | chooses another show | its tracks are shown |
| show-rename | 4 5 | renames a show | the list has the name |
| show-add-track | 4 5 | adds a track | it is below the others |
| show-rename-track | 4 5 | renames a track | the name is kept |
| show-move-track | 4 5 | moves a track up or down | the order is kept |
| show-delete-track | 4 5 | deletes a track, after a question | its items leave the show, the functions stay in the project |
| show-add-function | 4 5 | adds a function at the cursor of the chosen track | it is an item there; the same function can be used several times |
| show-add-new-sequence | 4 | makes a new sequence, audio or video on the track | it is at the cursor and its editor is open |
| show-no-overlap | 4 5 | puts an item where another one is | it is refused, and nothing changes |
| show-move-item | 4 5 | drags an item along its track | it starts there |
| show-move-item-track | 5 | drags an item to another track | it is there at the same time |
| show-resize-item | 5 | drags the edge of an item | it lasts that long |
| show-item-times | 4 5 | types start time and duration | the item has them |
| show-stretch-or-loop | 4 5 | makes an effect or matrix longer | it is stretched or repeated, as chosen |
| show-align-to-cursor | 4 5 | aligns an item to the cursor | it starts there |
| show-copy-paste-item | 4 5 | copies items and pastes them at the cursor | they are there; what does not fit is refused |
| show-delete-item | 4 5 | deletes items, after a question | the functions stay in the project |
| show-lock-item | 4 5 | locks an item | it cannot be dragged until unlocked |
| show-item-colour | 4 5 | gives an item a colour | it is kept in the project |
| show-snap | 4 5 | turns on snapping | items jump to the lines of the grid |
| show-snap-items | own | turns on snapping to items and drags one near another, on any track, or near the cursor | its start or its end is exactly there |
| show-low-tracks | own | turns on low tracks | more than twice as many fit, with their names and both buttons, also after a restart |
| show-text-track | own | writes texts above the tracks, such as the parts of a song, and changes, moves and deletes them | they stay with the project, and play nothing |
| show-text-range | own | gives a text an exact time through the clock, a colour, and a duration, and drags its end | it covers that part of the show in its colour |
| show-text-tracks | own | adds a second track for texts, and drags a text to another one | each has its own texts, and a deleted one takes only its own away |
| show-text-moves-with-music | own | says which music the texts are about, and moves that | the texts move with it, and are lines on the music |
| show-import-labels | own | takes over the labels of an Audacity project, or those that it exported as a text | they are texts at the right places of the music, and a file without labels is refused |
| show-step-colour | own | gives steps of a sequence their own colours on the timeline | the steps have them there and in the list, and the lights stay as they are |
| show-grid-division | 4 5 | shows time, or bars in 4/4, 3/4 or 2/2 at a tempo | the lines are at the right times |
| show-zoom | 4 5 | zooms with a control or Ctrl and the wheel | the timeline grows or shrinks around the pointer |
| show-waveform | 4 5 | shows the waveform of an audio item, left, right or both | it fits the sound |
| show-sound-picture | own | sees how loud a sound is in decibels, its low, middle and high tones or its spectrogram instead of the waveform | the choice is for all sounds, also after a restart |
| show-sound-changes | own | marks where a sound is suddenly louder or quieter, only the strong changes or all of them | the lines are at the right times, and items snap to them |
| show-steps-on-item | 4 5 | sees steps, fades and notes on items | they are at the right times, and a step without a note shows what it plays |
| show-edit-item | 4 5 | selects an item and edits its function | the editor opens beside the timeline, for a sequence with its values below both, and the item changes with it |
| show-insert-cut-time | 5 | inserts or removes time at the cursor | everything after it moves |

## Playing

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| show-play | 4 5 | plays from the cursor, with Space | functions start and end at their times |
| show-pause | 4 5 | pauses | the lights stay as they are, and it goes on from there |
| show-stop-rewind | 4 5 | stops once, and once more | the cursor stays, then goes to the start |
| show-move-cursor | 4 5 | clicks on the timeline | it plays from there |
| show-mute-track | 4 5 | mutes a track | its items do not play |
| show-solo-track | 4 5 | plays one track alone | the others do not play |
| show-from-console | 4 5 | starts a show with a button of the console | it plays from the start |
