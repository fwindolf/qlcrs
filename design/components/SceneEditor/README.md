# SceneEditor

Sets what fixtures do in a scene, and which of their channels the scene controls at all. It opens below the function
tree, as in QLC+ 4.

- "All fixtures" shows a strip for each fixture, with a column for each channel: checkbox, icon or colour, value, fader,
  number and name. "General" lists the fixtures of the scene, to add and remove them.
- A ticked channel is controlled, also when its value is 0. A channel without a tick is at 45% opacity: the scene leaves
  it to whatever else plays. Moving its fader or typing a value ticks it. Only looking at it does not.
- Ctrl or Cmd and a click on a checkbox changes the channel on all fixtures of the same type and mode, and on no others. So does pulling the fader, its keys, Enter after typing, and a range.
- "Channels" ticks a kind of channel, such as dimmer, colour or position, for the selected fixtures, or for all if none
  is selected. It says "(some)" where only a part is ticked.
- With several fixtures selected, a change of one changes the same channel of all of them.
- A fader follows the hand and never jumps to it. The scene gets the value when it is let go, as one step for undo.
- A click on a value types it. Tab goes to the next channel, also into the next fixture.
- Clearing a checkbox keeps the last value until the editor is closed, so ticking it again brings it back.
- If the show has channel groups, "General" lists them, too. Ticking one adds its fixtures and ticks its channels, and
  the tab "Channels Groups" has a fader for it that sets them all to the same value.
  The fader shows the value its channels have, and "Mixed" if they differ. QLC+ shows where the fader was last.
- The fader of a controller moves its group in design mode, and the stage follows. Whatever it moves until it rests is
  one step for undo. The pointer wins over the controller.
- A channel with several ranges has its icon in a button, which lists them two beside each other: a swatch, gobo or
  number, the name and the values. The one of the moment is selected. The list stays open, so that one after the other
  can be tried on stage. Further to the right in a range is a higher value, and it shows under the pointer.
- The colour tool sets red, green and blue, or cyan, magenta and yellow, of the selected fixtures, or of all. The stage
  shows every colour that is tried, and the scene gets the one that is taken, as one step for undo.
- "Speed dial" shows the fade in and fade out of the scene above the tabs.
- Copy, paste and copy to all take ticks and values.
- "Light on" opens dimmer and shutter of every fixture whose pan or tilt the scene sets, as long as the scene is on
  stage. "A colour for each" gives them different colours, and a dot beside the name shows which. What the scene sets
  itself stays, and a head that this keeps dark has no dot. Positions from palettes do not count yet. Both choices hold
  for all scenes. The light goes off with "Stop all" in operate mode and with a change between design and operate mode.

The preview shows an earlier arrangement with one row for each fixture. Take its colours and states only.
