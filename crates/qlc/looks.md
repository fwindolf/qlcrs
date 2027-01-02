# What fixtures look like

A fixture definition (`.qxf`) of QLC+ says how large a fixture is and what its channels do, but not what it looks like. A
look says that for the 3D view. Without one, a fixture looks like others of its kind, in the size of the definition.

The file stands beside the `.qxf` with the same name and the ending `.look.json`. Own ones go into the folder
`library/Fixtures` of QLCrs (`fixtures` on Linux). QLC+ ignores them. A look goes along with the show that uses it.

A fixture that moves has a `base`, `arms` and a `head`:

```json
{
  "maker": "Maker", "model": "Wash 19", "source": "Sizes from the manual", "colour": "#131416",
  "base": [{ "box": [222, 78, 138], "at": [0, 39, 0], "corner": 12 }],
  "arms": [{ "yoke": [302, 171, 80], "cut": 126, "round": 46 }],
  "head": [
    { "turned": [[0, -78], [80, -58], [101, -12], [103, 82], [97, 70], [0, 70]] },
    { "fins": 44, "radius": [84, 104], "from": -50, "to": -14 }
  ],
  "lenses": { "rings": [1, 6, 12], "size": 35, "gap": 3.5, "at": [0, 0, 70] }
}
```

One that stands still has a `case`:

```json
{
  "maker": "Maker", "model": "Bar 14", "colour": "#1b1c1e", "bracket": true,
  "case": [{ "box": [400, 300, 90], "corner": 8, "ribs": 10 }],
  "lenses": { "rows": [3, 4, 4, 3], "size": 60, "gap": 12 }
}
```

- `maker` and `model` are those of the `.qxf`. The name of the file does not matter.
- Lengths are in millimetres. The fixture stands on a table with its light forwards: X goes to the right, Y up and Z to where
  the light goes. The feet of a `base` are at a height of 0. `arms`, `head` and `heads_at` are measured from where the head
  turns.
- `base` stands still, `arms` turn with pan, `head` with pan and tilt.
- `heads_at`: where several heads turn on the same arms, if each tilts by itself. They look the same.
- `bracket`: a case hangs in a bow. `feet`: it has a plate at each end.
- `source` says where the sizes come from. Check them with the maker, some in the files of QLC+ are wrong.

## Parts

Each part is exactly one of these. All can have `at` for their middle, and a `colour` of their own.

- `box`: width, height and depth, with round edges (`corner`) and `ribs` for cooling.
- `turned`: an outline that is turned around Z, as points of radius and Z.
- `yoke`: width, height and depth of the arms, with the opening for the head (`cut`) and the discs where it hangs (`round`),
  both as radius.
- `fins`: how many stand around Z, between the two sizes of `radius`, and `from` and `to` along Z.

`text` is allowed for what is printed on a part, but is not drawn yet.

## Lenses

One of `rings` (how many in each, from the middle), `rows` (how many in each, from the top) or `grid` (columns and rows), with
the `size` of one and the `gap` to the next. They count as the heads of the `.qxf` do. `face` is the head, counted from 1, that
lights the plate behind them.

QLCrs refuses a file with an unknown word or a size that no fixture has, and says what is wrong.
