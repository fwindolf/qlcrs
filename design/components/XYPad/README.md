# XYPad

Moves the heads of several fixtures together. It takes the fixtures, their range and the position.

- The background is `well`. The position is a ring in `ink`, and where the heads really are is a small point in `live`.
- The tracks at the top and at the left set the live range, which is dashed on the pad. Those at the bottom and at
  the right move one axis. They go first when there is no room, and the pad itself never goes.
- The line below says where the heads are sent, in degrees if all of them turn alike. A second one says their range if
  it is only a part.
- A click moves the position there. Shift makes fine moves. The arrow keys move by one step, with Ctrl by ten and with
  Shift by the smallest.
- In the properties, the range is a rectangle in `edit-soft` with corners to pull, above the list of fixtures. It is about
  what is selected in the list. While it is pulled, the heads go to the limit.
