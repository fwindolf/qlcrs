# Virtual console: building it

Placing, connecting and styling widgets. What each kind of widget does is in [widgets.md](widgets.md).
In QLC+ 4: `virtualconsole/virtualconsole.cpp`, `vcwidget.cpp`, `vcproperties.ui`, `addvcbuttonmatrix.ui`.
In QLC+ 5: `qmlui/qml/virtualconsole/`, `VCRightPanel.qml`, `VCWidgetProperties.qml`.

## Adding

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| console-add-widget | 4 5 | adds a button, slider, knob, speed dial, XY pad, cue list, animation, frame, solo frame, label, audio trigger or clock | it is in the selected frame, where that was clicked last, and no larger than the room there |
| console-add-by-key | 4 | adds a widget with Ctrl+Shift and a letter | the same happens as with the button |
| console-add-button-matrix | 4 5 | picks functions, columns, rows and size | a normal or solo frame has one button for each function, named after it |
| console-add-slider-matrix | 4 5 | picks number, width and height | a frame has that many sliders |
| console-drag-function | 5 | drags functions onto the console | a widget that fits is made for each, or the one below takes it |

## Selecting and placing

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| console-select-several | 4 5 | selects widgets with Shift and a click, or with a frame drawn by the mouse | commands apply to all of them |
| console-move | 4 5 | drags a widget | it is there, on the grid if snapping is on |
| console-resize | 4 5 | drags the corner of a widget | it has that size, up to the edge of its frame, unless the frame forbids it; the corner can be reached outside of a smaller frame, too |
| console-copy-paste | 4 5 | copies widgets and pastes them into a frame | the copies are where the frame was clicked, with all settings |
| console-cut-paste | 4 5 | cuts widgets and pastes them into another frame | they are there, and only there |
| console-delete | 4 5 | deletes widgets, after a question | a frame takes everything in it along |
| console-stacking | 4 5 | brings a widget to the front or sends it back | it covers the others, or is covered |
| console-align | 5 | aligns or spreads the selected widgets | edges or gaps are equal |
| console-size | 4 5 | sets the size of the console | widgets can be placed up to there |
| console-pages | 5 | adds, names, moves and deletes pages of the console | each has widgets of its own |
| console-page-open | 5 | opens another page with the mouse, a key or a pad | that page is shown, and keys and pads count only there |
| console-page-pin | 5 | protects a page with a PIN | it opens only with the PIN |

## A second console

QLC+ has only one. The second lets a user rebuild the console while the show runs.

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| second-console-add | own | adds a second console, empty or as a copy, also during the show | it is shown and can be edited, and the first one stays in use |
| second-console-edit | own | changes the console that is not in use, also during the show | the light stays, and keys and pads work with the other one |
| second-console-change-over | own | uses the other console, in operate mode after a question, or goes back with undo | keys and pads work with it, functions go on, widgets that both have keep their state, and the others get theirs back |
| second-console-delete | own | deletes the console that is not in use | only the other one is there, and undo brings it back |
| second-console-copy | own | copies widgets from one console into the other | they are in both |
| second-console-keys | own | presses a key of the show while the other console is edited | it does what the console in use has for it, also if the tools have the same key |
| second-console-detect | own | presses a pad of the show for Auto Detect on the console that is not in use | it is connected there and does nothing in the show |
| second-console-stage | own | tries the range of an XY pad on the console that is not in use | the heads move, but not while a show runs |
| second-console-save | own | saves the show and opens it again | both are back, and QLC+ has the one in use |

## Looks

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| console-rename | 4 5 | names one or several widgets | all have the name |
| console-background | 4 5 | chooses a background colour | it is shown, also for several widgets at once |
| console-picture | 4 5 | chooses a background picture | it is shown and found again after moving the project |
| console-text-colour | 4 5 | chooses the text colour | it is shown |
| console-font | 4 5 | chooses the font | it is shown, and widgets in a frame take it over |
| console-zoom | 5 | makes the console smaller or larger on the screen | all widgets are seen and hit there, and the show stays as it is |
| console-border | 4 | chooses a sunken, raised or no border | it is shown |
| console-reset-looks | 4 5 | goes back to the default colour, picture or font | the widget looks like its frame |
| console-default-sizes | 4 | sets the size of new widgets by kind | new ones have it |
| console-button-status-style | 4 | chooses border or LED for running buttons | running ones are shown that way |

## Settings and connections

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| console-properties | 4 5 | opens the settings with a double-click or Ctrl+E | what is set there is used |
| console-cancel-properties | 4 | cancels the settings | nothing has changed |
| console-context-menu | 4 | opens the menu of a widget with the right button | it has add, edit, colours, font, border and order |
| input-detect | 4 5 | turns on detection and moves a control on the controller | that control is connected |
| input-choose | 4 5 | picks universe and channel from a list, by the names of the profile or by number | it is connected, also while no device is there |
| input-remove | 4 5 | removes a connection | the control does nothing here any more |
| input-key | 4 5 | connects a key or a combination | it does the same as a click |
| input-several | 5 | connects several controls to one widget | each of them works |
| input-pages | 4 5 | uses the same control on different pages of a frame | only the page that is shown reacts |
| feedback-custom | 4 5 | sets the values the controller gets for off, on and "started elsewhere" | it gets them in these states |
| feedback-of-key | own | sets the feedback of a key that shows less than the others of its controller, in the modern look | only what it can show is offered |
| feedback-defaults | own | sets the kind of light for off, on and "started elsewhere" once for the whole project | every button without a light of its own sends them in its own colour, also after a change, and in QLC+ 4 after saving |
| feedback-defaults-next-show | own | uses the first pad in another show | it has the kinds of light that the user set last for all pads, if its controller has them |
| feedback-colour-table | 4 5 | picks these values by colour from the table of the profile | the value of the colour is sent |
| feedback-midi-channel | 4 | picks a MIDI channel for each state, such as steady or blinking | the message goes out on it |
| feedback-on-open | 4 5 | opens a project with a controller connected | its lights show the state of the console |
