# Layouts of controllers

An input profile (`.qxi`) of QLC+ says which buttons, faders and knobs a controller has, but not where they are. A layout
says where, so that QLCrs can draw the controller. Without one, everything works as in QLC+, only without a picture.

The file stands beside the `.qxi` with the same name and the ending `.layout.json`. Own ones go into the folder
`library/InputProfiles` of QLCrs (`inputprofiles` on Linux). QLC+ ignores them.

```json
{
  "profile": "Maker Pads",
  "size": [200, 100],
  "controls": [
    { "first": 24, "grid": [8, 4], "next": [1, -8], "at": [20, 15], "every": [23, 20], "shape": "rectangle", "size": [18, 15] },
    { "first": 64, "at": [190, 50], "shape": "fader", "size": [10, 60] }
  ]
}
```

- `profile` is manufacturer and model of the `.qxi`, with a space between them.
- Lengths are in millimetres, always width before height, seen from above. Places count from the top left corner of the
  controller.
- Each entry of `controls` is one control, or a grid of equal ones at equal distances:
  - `first`: the `Number` of the channel in the `.qxi`, for the control at the top left of the grid.
  - `grid`: how many columns and rows. One of each if it is not there.
  - `next`: how much the number changes one column to the right and one row below. `[1, 0]` if it is not there. A
    controller that counts from the bottom needs a negative second number.
  - `at`: the middle of the first control.
  - `every`: from the middle of one control to the next, to the right and below.
  - `shape`: `rectangle`, `round`, `fader` or `knob`. A fader moves along its longer side.
  - `size`: of each control.

Names, types and colours are not repeated, they come from the `.qxi`.

## Checks

QLCrs refuses a file with an unknown word, a control outside the controller, one that covers another, or a channel
with two places. Before a new one is kept, every channel of the profile must have a place, no other channel may be
there, and only what moves can be a `fader` or a `knob`. All mistakes are listed at once, each with its channel or the
number of its entry.

## Where these come from

The places were measured in pictures from the manufacturers' documents, so they can be wrong by a few millimetres. The
size of the APC mini mk2 is the one in its user guide. Names of makers only say which device is meant.
