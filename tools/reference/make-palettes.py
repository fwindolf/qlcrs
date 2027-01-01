#!/usr/bin/env python3
"""Makes projects with every kind of palette, for lamps that stand all over a stage.

    make-palettes.py <new folder>

Hardly any public project has palettes that spread, zoom or aim at a place. Each scene here has one or two
palettes, for groups, single fixtures or both. Every run makes the same projects.
"""
import random
import sys
from pathlib import Path

PROJECTS, SCENES = 16, 30
LAMPS = [
    ("Generic", "Generic RGB", "RGB", 3),
    ("Stairville", "MH-X25", "12 Ch", 12),
    ("GLP", "Impression X4", "Normal", 20),
    ("GLP", "YPOC 700 CMY", "Mode 1", 24),
    ("Martin", "ERA 400 Performance", "EXT 32 channel", 32),
    ("Martin", "MAC Aura XIP", "Extended", 57),
]
LAYOUTS = [axis + order for axis in "XYZ" for order in ["Ascending", "Descending", "Centered"]]


def colour(pick):
    return f"#{pick.randrange(1 << 24):06x}"


def palette(pick, number):
    size = [pick.randint(-60, 400), pick.randint(-60, 400)]
    kind, value, to = pick.choice(
        [
            ("Dimmer", pick.randrange(256), pick.randrange(256)),
            ("Color", colour(pick), colour(pick)),
            ("Color", colour(pick) + f"{pick.randrange(1 << 24):06x}", colour(pick)),
            ("Pan", size[0], pick.randint(-200, 200)),
            ("Tilt", size[1], pick.randint(-200, 200)),
            ("PanTilt", f"{size[0]},{size[1]}", pick.randint(-200, 200)),
            ("Zoom", pick.choice([0, 7.5, 12.3, 22, 33.33, 90]), pick.randrange(50)),
            ("Position3D", ",".join(f"{pick.uniform(-2, 8):.2f}" for _ in range(3)), ""),
            ("Position3D", ",".join(f"{pick.uniform(-2, 8):.2f}" for _ in range(3)), ""),
        ]
    )
    fan = ""
    if pick.random() < 0.8:
        fan = (
            f' Fan="{pick.choice(["Linear", "Linear", "Sine", "Square", "Saw"])}" Layout="{pick.choice(LAYOUTS)}"'
            f' Amount="{pick.choice([100, 100, 30, 75, 150, 400])}" FanValue="{to}"'
        )
    return f'<Palette ID="{number}" Type="{kind}" Name="{kind} {number}" Value="{value}"{fan}/>'


def scene(pick, number, lamps):
    groups = "".join(f'<FixtureGroup ID="{group}"/>' for group in pick.choice([[], [0], [1], [0, 1]]))
    single = "".join(f'<FixtureVal ID="{lamp}"/>' for lamp in range(lamps) if not groups or pick.random() < 0.3)
    palettes = "".join(f'<Palette ID="{at}"/>' for at in pick.sample(range(SCENES), pick.choice([1, 1, 2])))
    return (
        f'<Function ID="{number}" Type="Scene" Name="Scene {number}"><Speed FadeIn="0" FadeOut="0" Duration="0"/>'
        f"{single}{palettes}{groups}</Function>"
    )


def group(pick, number, lamps):
    cells = pick.sample([(x, y) for x in range(5) for y in range(4)], lamps)
    heads = "".join(
        f'<Head X="{x}" Y="{y}" Fixture="{lamp}">0</Head>' for lamp, (x, y) in enumerate(cells) if pick.random() < 0.6
    )
    return f'<FixtureGroup ID="{number}"><Name>Group {number}</Name><Size X="5" Y="4"/>{heads}</FixtureGroup>'


def place(pick, lamp):
    # Some stand in line.
    at = [pick.choice([0, 500, 1000, 2500, pick.uniform(0, 6000)]) for _ in range(3)]
    turned = [pick.choice([0, 0, 90, 180, pick.randint(-180, 180)]) for _ in range(3)]
    flags = "".join(f' {name}="True"' for name in ["InvertedPan", "InvertedTilt"] if pick.random() < 0.2)
    places = "".join(f' {axis}Pos="{value:.2f}"' for axis, value in zip("XYZ", at))
    return f'<FxItem ID="{lamp}"{places}' + "".join(f' {a}Rot="{v}"' for a, v in zip("XYZ", turned)) + f"{flags}/>"


target = Path(sys.argv[1])
target.mkdir(parents=True, exist_ok=True)
for project in range(PROJECTS):
    pick = random.Random(project)
    lamps = pick.randint(1, 12)
    fixtures = ""
    address = 0
    for lamp in range(lamps):
        maker, model, mode, channels = pick.choice(LAMPS)
        fixtures += (
            f"<Fixture><Manufacturer>{maker}</Manufacturer><Model>{model}</Model><Mode>{mode}</Mode><ID>{lamp}</ID>"
            f"<Name>Lamp {lamp}</Name><Universe>{address // 448}</Universe><Address>{address % 448}</Address>"
            f"<Channels>{channels}</Channels></Fixture>"
        )
        # Seven lamps of any kind fit into a universe.
        address += 64
    lens = '<LightEmitter Res="moving_head.dae" XPos="0.01" YPos="0.32" ZPos="-0.05"/>' if project % 2 else ""
    monitor = (
        f'<Monitor DisplayMode="1" ShowLabels="0"><Grid Width="{pick.randint(3, 9)}" Height="4" Depth="{pick.randint(3, 9)}"'
        f' Units="{project % 3 // 2}" POV="2"/>{"".join(place(pick, lamp) for lamp in range(lamps) if pick.random() < 0.9)}{lens}</Monitor>'
    )
    universes = "".join(f'<Universe Name="Universe {number + 1}" ID="{number}"/>' for number in range(2))
    groups = "".join(group(pick, number, lamps) for number in range(2))
    palettes = "".join(palette(pick, number) for number in range(SCENES))
    scenes = "".join(scene(pick, number, lamps) for number in range(SCENES))
    show = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE Workspace>\n'
        '<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="FixtureManager"><Creator>'
        "<Name>Q Light Controller Plus</Name><Version>5.4.0</Version><Author/></Creator><Engine>"
        f"<InputOutputMap>{universes}</InputOutputMap>{fixtures}{groups}{palettes}{scenes}{monitor}</Engine></Workspace>\n"
    )
    (target / f"palettes-{project}.qxw").write_text(show, encoding="utf-8")
