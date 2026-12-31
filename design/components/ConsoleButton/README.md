# ConsoleButton

A button of the virtual console that starts a function, flashes it, or does blackout or stop all. It takes a label, a size, an optional background and text colour, an optional icon or picture, and the state.

- The state is off, running, or started elsewhere (QLC+ calls this monitoring). The colours follow "Colours the user chose" in the main rules.
- The running border stays even when the colour is bright, so a yellow button that is off never looks like one that runs.
- The label is at the bottom left, two lines at most, then cut. The state icon is at the top right and never covers it.
- It reacts on press, not on release. Flash runs as long as it is held.
- The pad on the controller gets the same state: 25% when off, full when running, pulsing when started elsewhere, unless the project sets other feedback values.
- Imported buttons keep their size and place, even below `pad-min`.
- While editing, a click selects. While operating, a click plays.
