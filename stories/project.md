# Project and window

What the user does with the program as a whole.
In QLC+ 4: `ui/src/app.cpp`, `main/main.cpp`. In QLC+ 5: `qmlui/app.cpp`, `ActionsMenu.qml`, `MainView.qml`.

## Files

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| new-project | 4 5 | starts a new project | fixtures, functions and console are empty; nothing runs |
| open-project | 4 5 | opens a `.qxw` project | its fixtures, functions, console and universes are there |
| open-recent | 4 5 | opens a project from the list of recent ones | the list has the last projects, newest first |
| open-by-drop | 5 | drops a project or fixture file onto the window | the project opens, or the fixture type is added |
| open-reports-problems | 4 5 | opens a project with parts that cannot be read | the rest opens, and a message lists what is missing |
| save-project | 4 5 | saves the project | the file opens again with the same content |
| save-project-as | 4 5 | saves the project with a new name | the new file has the changes, the old one is as before; what QLC+ would lose of it is listed |
| saved-file-opens-in-qlc4 | 4 | opens a project saved here in QLC+ 4.14.3 | QLC+ reads it without errors and sends the same DMX values |
| go-back-to-qlc4 | 4 | edits a show from QLC+ 4.14.3 here, saves it and goes on in QLC+ 4.14.3 | nothing is lost, the edits are there, and it plays the same |
| saved-file-opens-in-qlc5 | 5 | opens a project saved here in QLC+ 5.4.0 | QLC+ reads it without errors and sends the same DMX values |
| unknown-content-survives | 4 5 | saves a project with content QLCrs does not use | that content is still in the file |
| ask-before-losing-changes | 4 5 | opens, starts a new project or quits with unsaved changes | the program asks whether to save, and cancelling keeps everything |
| autosave | 5 | works on without saving | 30 seconds after a change a copy is next to the project, `.autosave.qxw`, until it is saved or closed |
| unsaved-mark | 4 5 | changes something | the window shows that there are unsaved changes, until they are saved |
| import-from-project | 5 | picks fixtures and functions of another project to import | they are added with new IDs and still refer to each other |
| undo-redo | 5 | undoes and redoes edits | each edit goes away and comes back as a whole |

## Design and operate

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| operate-mode | 4 | switches to operate mode with the button or Ctrl+F12 | the console plays, and widgets cannot be moved or edited |
| design-mode-asks | 4 | switches back to design mode while functions run | the program asks, and stops the functions only after a yes |
| startup-function-runs | 4 5 | switches to operate mode with a startup function | that function starts |
| live-edit-function | 4 | edits a function in operate mode | the show keeps running, and the change is on stage at once |
| live-edit-scene-blind | 4 | edits a scene in operate mode that does not run | it opens blind, so nothing changes on stage |
| live-edit-console | 4 | turns on editing of the console in operate mode | widgets can be moved and changed, and functions keep running |
| no-exit-in-operate | 4 | closes the window in operate mode | the program refuses, because the show would go dark |

## Emergency controls

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| stop-all | 4 5 | stops all functions with the button or Ctrl+Shift+Esc | nothing runs any more |
| stop-all-fading | 4 | stops all functions over 1, 5, 10 or 30 seconds | intensity goes down in that time, then nothing runs |
| blackout | 4 5 | turns blackout on and off | intensity channels are 0 while it is on and come back after |
| grand-master | 4 5 | moves the grand master | intensity channels follow in proportion |
| grand-master-limit | 4 5 | sets the grand master to limit instead of reduce | values above it are cut, values below it stay |
| grand-master-all-channels | 4 5 | lets the grand master act on all channels | other channels follow as well |
| grand-master-by-controller | 4 5 | moves the grand master with a fader of a controller | it follows |
| grand-master-hidden | 4 | hides the grand master on the console | it is not shown, and its value stays |
| grand-master-inverted | 4 | turns the direction of the grand master round | up is less |

## Window

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| switch-areas | 4 5 | switches between fixtures, functions, shows, console, simple desk and inputs/outputs | each area opens with one click |
| detach-area | 4 5 | opens an area in a window of its own | both can be used side by side, and closing it brings the area back |
| full-screen | 4 5 | turns on full screen with Ctrl+F11 | the window fills the screen, and the same key ends it |
| language | 4 5 | chooses the language | all texts change |
| scale-interface | 5 | makes the interface larger or smaller | everything keeps its proportions |
| colours-of-interface | 4 5 | changes the colours of the interface | they are used now and after a restart |
| tooltips | 4 5 | holds the pointer over a control | its name and shortcut appear |
| open-help | 4 5 | opens the manual with Shift+F1 | it opens at the page of the current area |
| about | 4 5 | looks up the version | the version and the licences are shown |

## Command line

| ID | Version | The user | What shows that it works |
| --- | --- | --- | --- |
| start-with-project | 4 5 | starts the program with a project, `--open` | the project is open |
| start-operating | 4 | starts in operate mode, `--operate` | the startup function runs without a click |
| start-kiosk | 4 5 | starts in kiosk mode, `--kiosk` | only the console is there and cannot be edited |
| kiosk-close-button | 4 | places a button to close the program in kiosk mode, `--closebutton` | it is at that place and closes the program |
| start-full-screen | 4 5 | starts in full screen, `--fullscreen` | the window fills the screen |
| start-with-language | 4 5 | starts in another language, `--locale` | the texts are in that language |
| start-without-window | 4 5 | starts without a window, `--nogui` | the show plays and the web page works |
| start-web | 4 5 | starts with the web page on, `--web`, on a chosen port, `--web-port` | a browser reaches it at that port |
| write-log | 4 5 | writes messages to a file, `--debug` and `--log` | the file has them |
