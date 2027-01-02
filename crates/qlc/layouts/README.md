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

Names, types, colours of lights, brightness and blinking are not repeated, they come from the `.qxi`.

## What a control can show

The `.qxi` has one list of colours and kinds of light for the whole device. If the controls of an entry can do less,
`lights` has all that they can do, and the window offers nothing else:

- No `lights`: everything that the `.qxi` says.
- `"lights": []`: no light, and for a fader also no motor.
- `"lights": [{ "value": 3, "name": "On", "colour": "#ff2a2a" }]`: only these. `value` counts as in the `ColorTable` of
  the `.qxi`, which is twice the velocity of a MIDI note or one more. The first one counts for all values that
  are not in the list, and 0 is off. A whole palette is possible, too, for a device whose `.qxi` has no `ColorTable`.

A light of its own with another note than the key, as on some larger controllers, cannot be written here, because QLC+
only sends to the channel of the control.

## How it looks

All of this is optional. Colours are written like `"#ff8800"`.

- `case`: `colour`, `sides` for strips along the left and right edge, and `corner`, how round it is in millimetres.
- `parts`: what does nothing in the `.qxi`, such as a display or a key for another page. Each has `at`, its middle, and
  `size`. It looks like a display unless it has a `colour`. `"round": true` is possible.
- `text`: what is printed on the case. Each has `text`, `at` and `height`, the height of its capital letters. `at` is
  half way up, at the left end of the text. With `"align": "middle"` or `"right"` it is there instead. `"weight":
  "bold"` is possible. Names are written as plain text, logos are not drawn.
- In an entry of `controls`:
  - `colour`: without light. Of a fader it is that of its handle.
  - `line`: the mark on the handle of a fader or on a knob.
  - `rim`: a frame around each control.
  - `on` and `below`: lists of labels, row by row. An empty text leaves one out.

## Checks

QLCrs refuses a file with an unknown word, a control outside the controller, one that covers another, or a channel
with two places. Only a button inside a wheel that can be pressed may cover that: it comes after its `knob`. It also
refuses more labels than controls, and text or parts outside the case. Before a new one is kept, every channel of the profile must have a place, no other channel may be
there, and only what moves can be a `fader` or a `knob`. All mistakes are listed at once, each with its channel or the
number of its entry.

## Where these come from

The places were measured in pictures from the manufacturers' documents, so they can be wrong by a few millimetres. The
size of the APC mini mk2 is the one in its user guide. Names of makers only say which device is meant.
