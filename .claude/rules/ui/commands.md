---
paths:
  - "crates/ui/**/*.rs"
---
# Commands, selection and dragging

- What the user can do is one command, whether it comes from a button, a menu, a key, quick find or a drop. Name,
  icon, shortcut and when it is available are decided in one place, or they drift apart.
- A command for several items is sent to the engine as one change, so that one undo takes it back.
- Playing and editing are different commands on different gestures. Selecting, searching, dragging or opening
  something never changes what is on stage. There are three exceptions, as in QLC+. The scene editor shows its scene on
  stage in design mode, and in operate mode only after somebody turns "Blind" off. For a scene that runs there, it shows
  only the channels that are being dragged, because the scene lights the stage itself, perhaps dimmed or covered. Simple Desk shows the selected cue
  while "Edit cue stack" is on. The properties of an XY pad send its heads to the position preset that is selected
  and to the limits of a range that is being set, with their light only if "Light on" is ticked, unless "Move the heads
  on stage while trying out" is off. Ctrl and a click in the preview of an effect is a command for the stage, not a
  selection: it points the heads there in design mode only, with their light only if "Light on" is ticked, until
  Escape, "End", a test or leaving the tab. "Find the place…" in the 3D view is a command for the stage, too: it lights
  one head alone and points it, in design mode only, until "Hang it here", "Cancel" or another view.
- A selection holds the ids of the show, not rows. It survives sorting, filtering and changes by other clients, and
  drops what no longer exists.
- Dragging is a second way to do something that a menu or key does too, and both send the same command. The place
  asks before the drop if it takes what is dragged, and shows the result.
- Asking for confirmation is for what undo cannot bring back.
- A shortcut works only where its effect is visible, and never while text is typed. Blackout and stop all work
  everywhere.
- Texts are whole sentences or names in sentence case, in the words of QLC+ where users know them. A sentence is never
  put together from pieces, because other languages order them differently.
