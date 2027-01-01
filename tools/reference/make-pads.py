#!/usr/bin/env python3
"""Makes projects with an XY pad for three moving heads.

    make-pads.py <new folder>

Hardly any real pad has presets for scenes and heads, or controls for its area. These have them all, and
buttons that start and stop the same functions. Every run makes the same projects.
"""
import random
import sys
from pathlib import Path

COUNT = 60
WINDOW = '<WindowState Visible="True" X="0" Y="0" Width="200" Height="200"/>'


def source(channel):
    return f'<Input Universe="0" Channel="{channel}"/>'


def fixture(number):
    return (
        f"<Fixture><Manufacturer>Stairville</Manufacturer><Model>MH-X25</Model><Mode>12 Ch</Mode><ID>{number}</ID>"
        f"<Name>Head {number}</Name><Universe>0</Universe><Address>{number * 20}</Address><Channels>12</Channels></Fixture>"
    )


def scene(pick, number):
    values = ""
    for head in range(3):
        if pick.random() < 0.7:
            channels = pick.sample([0, 1, 2, 3, 7], pick.randint(1, 5))
            values += f'<FixtureVal ID="{head}">{",".join(f"{c},{pick.randrange(256)}" for c in sorted(channels))}</FixtureVal>'
    fade = pick.choice([0, 0, 300])
    return (
        f'<Function ID="{number}" Type="Scene" Name="Scene {number}">'
        f'<Speed FadeIn="{fade}" FadeOut="{fade}" Duration="0"/>{values}</Function>'
    )


def effect(pick, number):
    heads = "".join(
        f"<Fixture><ID>{head}</ID><Head>0</Head><Mode>0</Mode><Direction>Forward</Direction>"
        f"<StartOffset>{pick.choice([0, 90])}</StartOffset></Fixture>"
        for head in pick.sample(range(3), pick.randint(1, 3))
    )
    axes = "".join(
        f'<Axis Name="{axis}"><Offset>{pick.randint(60, 190)}</Offset><Frequency>{pick.randint(1, 4)}</Frequency>'
        f"<Phase>{pick.choice([0, 90])}</Phase></Axis>"
        for axis in "XY"
    )
    return (
        f'<Function ID="{number}" Type="EFX" Name="Effect {number}">{heads}'
        "<PropagationMode>Parallel</PropagationMode>"
        f'<Speed FadeIn="0" FadeOut="0" Duration="{pick.choice([400, 1000, 3000])}"/>'
        "<Direction>Forward</Direction><RunOrder>Loop</RunOrder>"
        f"<Algorithm>{pick.choice(['Circle', 'Eight', 'Line', 'Square', 'Lissajous'])}</Algorithm>"
        f"<Width>{pick.randint(10, 127)}</Width><Height>{pick.randint(10, 127)}</Height><Rotation>{pick.choice([0, 45])}</Rotation>"
        f"<StartOffset>0</StartOffset><IsRelative>0</IsRelative>{axes}</Function>"
    )


def pad(pick):
    heads = ""
    for head in range(3):
        axes = "".join(
            f'<Axis ID="{axis}" LowLimit="{pick.choice([0, 0, 0.25])}" HighLimit="{pick.choice([1, 1, 0.6])}" '
            f'Reverse="{pick.choice(["False", "False", "True"])}"/>'
            for axis in "XY"
        )
        heads += f'<Fixture ID="{head}" Head="0">{axes}</Fixture>'
    some = "".join(f'<Fixture ID="{head}" Head="0"/>' for head in pick.sample(range(3), pick.randint(1, 2)))
    kinds = [
        f"<Type>Position</Type><X>{pick.randrange(257)}</X><Y>{pick.randrange(257)}</Y>",
        "<Type>EFX</Type><FuncID>3</FuncID>",
        "<Type>EFX</Type><FuncID>4</FuncID>",
        "<Type>Scene</Type><FuncID>1</FuncID>",
        "<Type>Scene</Type><FuncID>2</FuncID>",
        f"<Type>FixtureGroup</Type>{some}",
        '<Type>FixtureGroup</Type><Fixture ID="0" Head="0"/>',
    ]
    presets = "".join(
        f'<Preset ID="{16 + at}"><Name>Preset {at}</Name>{kind}{source(20 + at)}</Preset>' for at, kind in enumerate(kinds)
    )
    x, y = (sorted(pick.sample(range(257), 2)) if pick.random() < 0.6 else (0, 256) for _ in range(2))
    return (
        f'<XYPad Caption="Pad" ID="1" InvertedAppearance="{pick.choice([0, 0, 1])}">{WINDOW}{heads}'
        f'<Window hMin="{x[0]}" hMax="{x[1]}" vMin="{y[0]}" vMax="{y[1]}"/>'
        f'<Pan Position="{pick.randrange(257)}">{source(10)}</Pan><Tilt Position="{pick.randrange(257)}">{source(11)}</Tilt>'
        f"<PanFine>{source(12)}</PanFine><TiltFine>{source(13)}</TiltFine>"
        f"<Width>{source(14)}</Width><Height>{source(15)}</Height>{presets}</XYPad>"
    )


def button(number, function):
    return (
        f'<Button Caption="" ID="{number}" Icon="">{WINDOW}<Function ID="{function}"/><Action>Toggle</Action>'
        f'<Intensity Adjust="False">100</Intensity></Button>'
    )


target = Path(sys.argv[1])
target.mkdir(parents=True, exist_ok=True)
for number in range(COUNT):
    pick = random.Random(number)
    functions = scene(pick, 1) + scene(pick, 2) + effect(pick, 3) + effect(pick, 4)
    buttons = "".join(button(1 + function, function) for function in range(1, 5))
    show = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE Workspace>\n'
        '<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="VirtualConsole"><Creator>'
        "<Name>Q Light Controller Plus</Name><Version>4.14.3</Version><Author/></Creator><Engine><InputOutputMap>"
        f'<Universe Name="Universe 1" ID="0"/></InputOutputMap>{"".join(map(fixture, range(3)))}{functions}</Engine>'
        f'<VirtualConsole><Frame Caption="" ID="0">{WINDOW}{pad(pick)}{buttons}</Frame></VirtualConsole></Workspace>\n'
    )
    (target / f"pad-{number}.qxw").write_text(show, encoding="utf-8")
