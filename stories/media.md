# Audio, video and scripts

In QLC+ 4: `audioeditor.ui`, `videoeditor.ui`, `scripteditor.cpp`, `engine/src/scriptv4.cpp`.
In QLC+ 5: `AudioEditor.qml`, `VideoEditor.qml`, `ScriptEditor.qml`.

## Audio

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| audio-add-files | 4 5 | adds one or several audio files | each is a function named after its file; files that cannot be played are refused |
| audio-change-file | 4 5 | chooses another file | duration, channels, sample rate and bitrate are shown |
| audio-fades | 4 5 | sets fade in and fade out | the volume rises and falls |
| audio-volume | 4 5 | sets the volume | it plays at that level |
| audio-loop | 4 5 | chooses once or loop | it ends or starts again |
| audio-device | 4 5 | chooses the output for a function | it plays there; the default is used if it is gone |
| audio-in-chaser | 4 5 | uses audio in a chaser or collection | it starts with its step |

## Video

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| video-add-files | 4 5 | adds video files | each is a function; duration, resolution and codecs are shown |
| video-address | 4 5 | types the address of a stream | it plays |
| video-screen | 4 5 | chooses screen and window or full screen | it plays there |
| video-loop | 4 5 | chooses once or loop | it ends or starts again |
| video-geometry | 5 | sets position, size, rotation and layer | it plays that way, also over others |
| video-picture | 5 | uses a picture instead of a video | it is shown until stopped |

## Scripts

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| script-write | 4 5 | writes a script with commands of QLC+ | they run line by line |
| script-insert-command | 4 5 | inserts a command from a list and picks function, fixture, time or file | the line is right and has a comment with the name |
| script-check | 4 5 | checks the script | wrong lines are named by number |
| script-functions | 4 5 | starts and stops functions and waits for them | they run in that order |
| script-fixture | 4 5 | sets a channel of a fixture | it has the value while the script runs |
| script-wait-random | 4 5 | waits for a time or a random time | it takes between the two times |
| script-blackout | 4 5 | turns blackout on or off | the output follows |
| script-system-command | 4 5 | starts another program | it starts with its arguments |
| script-stop-on-exit | 4 5 | sets `stoponexit:false` | functions go on when the script ends |
| script-test | 4 5 | plays it from the editor | it runs |
| script-javascript | 5 | opens, edits, checks and plays a script of QLC+ 5, which is in JavaScript | its calls of `Engine` do what the commands do, and a mistake is named |
