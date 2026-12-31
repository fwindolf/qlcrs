# SceneEditor

Sets what fixtures do in a scene, and which of their channels the scene controls at all.

- One row for each fixture, one column for each type of channel: dimmer, colour, position, strobe, gobo and what else the fixtures have. A cell has a checkbox and the value.
- A ticked cell is controlled and shows its value, also when that is 0. A cell with an empty checkbox has no value: the scene leaves that channel to whatever else plays. Without a checkbox, the fixture has no such channel.
- The checkbox in the row of a group sets the type for the whole group. A dash means some of them.
- With several rows selected, a checkbox or value of one changes all of them that have the type.
- The panel on the right edits the selection, with one section and checkbox for each type. Changing the value of a type that is not controlled ticks it.
- "All channels" ticks and sets single channels, for example red without white. Its count says how many are controlled. A type with only some of its channels shows a dash.
- Clearing a checkbox keeps the last value until the editor is closed, so ticking it again brings it back.
- "Live" shows the scene on stage while editing. It is off when the editor opens during a show.
- "Colours in this show" collects what other scenes use.
