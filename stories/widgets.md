# Virtual console: using it

What widgets do while the show runs, and the settings that change it.
In QLC+ 4: `ui/src/virtualconsole/vc*.cpp` and `vc*properties.ui`. In QLC+ 5: `qmlui/virtualconsole/`, `VC*Item.qml`.

## Button

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| button-toggle | 4 5 | presses a button | its function starts; the next press stops it |
| button-flash | 4 5 | holds a flash button | its scene shows as long as it is held |
| button-flash-options | 4 5 | sets a flash button to override or to force LTP | it wins over what else plays |
| button-blackout | 4 5 | presses a blackout button | blackout goes on and off |
| button-stop-all | 4 5 | presses a stop-all button, with or without a fade time | everything stops in that time |
| button-start-level | 4 | sets the level at which its function starts | it starts at that level |
| button-started-elsewhere | 4 5 | starts the function of a button in another way | the button shows it, in another way than when it was pressed |
| button-takes-over | 4 5 | presses a button whose function was started elsewhere | the button takes it over; the next press stops it |
| button-icon | 4 | chooses a picture as icon | it is shown instead of the name |
| button-attributes | 4 | right-clicks a button during the show and changes the level of its function | the function follows |
| button-no-function | 4 5 | presses a button without a function | nothing happens |
| button-label-from-function | 4 5 | attaches a function to a button that still has its first label | the name of the function becomes the label |
| button-label-choice | own | ticks whether the label comes from the function while attaching one | with the tick it does, also if the button had a label of its own; without it the label stays |

## Frame and solo frame

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| frame-header | 4 5 | shows or hides the header with its name | it is there or not |
| frame-collapse | 4 5 | collapses a frame and opens it again | only the header stays, also after saving |
| frame-disable | 4 5 | turns a frame off with its button, a key or a control | its widgets do not react until it is on again |
| frame-hide-enable-button | 4 5 | hides that button | it is not shown |
| frame-fixed | 4 | forbids adding widgets or resizing | neither works |
| frame-pages | 4 5 | gives a frame pages, and goes to the next and previous one by button, key or control | only the widgets of that page show and react |
| frame-pages-wrap | 4 5 | lets pages go round | the first follows the last |
| frame-page-names | 4 5 | names pages and goes straight to one by list, key or control | it opens |
| frame-clone-first-page | 4 5 | clones the first page to all others | each has the same widgets, also with the same controls |
| solo-one-at-a-time | 4 5 | starts a function in a solo frame | the others in it stop, also in frames inside |
| solo-started-by-chaser | 4 | presses a button in a solo frame whose function a chaser or collection started | what other buttons in it started stops, and this one runs on its own |
| solo-mix-sliders | 4 | lets sliders in a solo frame mix | one goes down as another goes up |
| solo-ignore-monitored | 5 | excludes functions started elsewhere | they do not stop the others |

## Slider and knob

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| slider-level | 4 5 | moves a slider that controls channels | all its channels have the value |
| slider-level-channels | 4 5 | chooses its channels one by one, all, none, inverted or by group | these follow |
| slider-level-range | 4 5 | limits the range, by value or from a range of a channel | the slider moves between these |
| slider-playback | 4 5 | moves a slider that controls a function | it starts above 0, has that level, and stops at 0 |
| slider-playback-flash | 4 5 | holds the flash button of a slider | the function shows at full as long as it is held |
| slider-submaster | 4 5 | moves a submaster | everything in its frame is dimmed, also what starts later |
| slider-attribute | 5 | lets a slider control another attribute of a function, such as the size of an effect | it follows |
| slider-grand-master | 5 | makes a slider the grand master | it is |
| slider-as-knob | 4 5 | shows a slider as a knob | it works the same |
| slider-inverted | 4 5 | turns the direction round | up is less |
| slider-display | 4 5 | shows values as DMX or percent | the number fits |
| slider-catch-up | 4 5 | lets a slider wait for the fader of the controller | it moves only once the fader has passed its value |
| slider-click-and-go | 4 5 | picks a colour, a gobo or an effect at the slider | the channels have it, and the slider fades it to black or white |
| slider-monitor | 4 5 | lets a slider show the level of its channels | it follows them |
| slider-override | 4 5 | moves such a slider, and resets it by button, key or control | it wins over the show until it is reset |
| slider-wheel | 4 5 | turns the wheel over a slider, also with Ctrl | the value changes in steps, or by one |

## Cue list

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| cue-chaser | 4 5 | chooses the chaser of a cue list | its steps are shown with number, name, times and note |
| cue-play-stop | 4 5 | plays and stops the list by button, key or control | it starts at the selected cue |
| cue-pause | 4 5 | pauses and goes on | the lights stay, then it goes on from there |
| cue-button-layout | 4 5 | chooses play/pause with stop, or play/stop with pause | the buttons do that |
| cue-next-previous | 4 5 | goes to the next or previous cue | it fades there, and wraps at the ends |
| cue-next-when-stopped | 4 5 | chooses what next and previous do while the list is stopped | first or last, next or previous, only select, or nothing |
| cue-jump | 4 5 | double-clicks a cue or presses Enter | it plays |
| cue-progress | 4 5 | watches the running cue | the time left and the phase are shown |
| cue-crossfade | 4 5 | fades between two cues with the side fader | one goes down as the other goes up; at the end the next pair is ready |
| cue-steps-fader | 4 5 | picks cues with the side fader | its position decides which one plays |
| cue-edit-note | 4 5 | changes a note in the list | the chaser has it |
| cue-columns | 4 5 | changes the width of columns or hides them | it stays that way |

## Speed dial

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| dial-functions | 4 5 | connects functions, with a factor each for fade in, fade out and duration | they take the time of the dial times the factor |
| dial-turn-type | 4 5 | turns the dial, uses plus and minus or types a time | the functions follow |
| dial-tap | 4 5 | taps by mouse, key or control | the time between taps is set, and chasers step on the tap |
| dial-factor | 4 5 | halves, doubles or resets the time | the functions follow |
| dial-presets | 4 5 | makes named times with a key or control each | a press sets the time |
| dial-apply | 4 5 | presses apply | the time is sent again |
| dial-endless | 4 5 | sets the time to endless | the functions stay where they are |
| dial-by-controller | 4 5 | sets the time with a fader between a shortest and longest time | it follows |
| dial-parts | 4 5 | chooses which parts are shown | only these are |
| dial-global-tempo | 5 | lets tap set the tempo of the program | everything in beats follows |

## XY pad

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| pad-fixtures | 4 5 | adds fixtures or heads, each with a range and a direction for pan and tilt | they move within it |
| pad-move | 4 5 | drags the handle, moves the side faders or uses the arrow keys, with Shift fine and with Ctrl by 10 | the heads follow |
| pad-by-controller | 4 5 | moves pan, tilt and their fine values with a controller | the heads follow |
| pad-window | 4 5 | limits the area | the handle stays in it, and a fader of the controller spans it |
| pad-position-preset | 4 5 | makes a button for a position | a press moves there |
| pad-effect-preset | 4 5 | makes a button for an effect | it runs, sized and moved by the area |
| pad-scene-preset | 4 5 | makes a button for a scene | the pad moves relative to it |
| pad-group-preset | 4 5 | makes a button for some of the fixtures | only they move |
| pad-inverted | 4 5 | turns the Y axis round | up is down |
| pad-floor | 5 | points heads at a place on the floor | they meet there |

## Animation

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| animation-level | 4 5 | moves the slider of the widget | the matrix starts and has that level |
| animation-colours | 4 5 | picks colours | the running matrix changes |
| animation-pattern | 4 5 | picks a pattern | the running matrix changes |
| animation-presets | 4 5 | makes buttons and knobs for colours, patterns and texts, each with a key or control | a press sets it |
| animation-at-once | 4 5 | chooses whether changes apply at once or with the next loop | they do |
| animation-parts | 4 5 | chooses which parts are shown | only these are |

## Audio trigger

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| trigger-on-off | 4 5 | turns it on by button, key or control | the bars follow the sound |
| trigger-bars | 4 5 | chooses the number of bars | that many are shown, with their frequencies |
| trigger-target | 4 5 | connects a bar to channels, a function or a widget | it controls that |
| trigger-thresholds | 4 5 | sets when a bar turns something on and off | it does at these levels |
| trigger-divisor | 4 5 | lets only every nth beat tap a dial or a cue list | it does |

## Clock and label

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| clock-time | 4 5 | shows the time of day | it is right |
| clock-stopwatch | 4 5 | runs a stopwatch or countdown; click pauses, right click resets, also by key or control | it does |
| clock-schedule | 4 5 | plans functions for a time of day | they start then |
| clock-schedule-days | 5 | sets days and an end | they run only then |
| label-text | 4 5 | writes a text on the console | it is shown |
