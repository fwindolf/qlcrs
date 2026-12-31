# RGB matrices

Patterns over a grid of lamps. In QLC+ 4: `rgbmatrixeditor.cpp`, `resources/rgbscripts/`. In QLC+ 5: `RGBMatrixEditor.qml`.

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| matrix-group | 4 5 | chooses the fixture group | the pattern covers its grid |
| matrix-pattern | 4 5 | chooses a pattern: plain colour, text, image, audio spectrum or a script | the preview and the stage show it |
| matrix-colours | 4 5 | sets up to 5 colours | only as many are offered as the pattern uses |
| matrix-reset-colour | 4 5 | clears colours 2 to 5 | the pattern no longer fades to them |
| matrix-pattern-options | 4 5 | sets the options of a script, such as direction or size | the pattern changes at once |
| matrix-text | 4 5 | types a text and chooses font, horizontal, vertical or letters | it runs over the grid |
| matrix-image | 4 5 | chooses a picture and still, horizontal, vertical or animation | it is drawn on the grid; animated GIFs play |
| matrix-offset | 4 5 | shifts text or picture | it moves by that many cells |
| matrix-audio-spectrum | 4 5 | chooses the audio spectrum | the bars follow the sound |
| matrix-blend-mode | 4 5 | chooses default, mask, additive or subtractive | it mixes with matrices below it that way |
| matrix-control-mode | 4 5 | lets it control RGB, white, amber, UV, dimmer or shutter | only these channels change |
| matrix-dimmer-control | 4 | lets it raise the dimmers | dimmers are at 100% while it runs, or stay alone |
| matrix-run-order | 4 5 | chooses loop, single shot, ping-pong and the direction | it plays that way |
| matrix-speed | 4 5 | sets fade in, fade out and the time of a step | steps take that time and fade |
| matrix-in-beats | 5 | counts in beats | steps change on the beat |
| matrix-preview | 4 5 | watches the preview, as circles or squares | it runs at the real speed without the stage |
| matrix-to-sequence | 4 5 | saves the matrix as a sequence | the sequence has a step for each picture and looks the same |
| matrix-own-scripts | 4 5 | puts a script into the folder for own scripts | it is in the list of patterns |
| matrix-test | 4 5 | plays it from the editor | it is on stage |
