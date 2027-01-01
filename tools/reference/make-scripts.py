#!/usr/bin/env python3
"""Makes projects with scripts in the language of QLC+ 4.

    make-scripts.py <new folder>

No public project has one. These use every command except `systemcommand`, also with mistakes, and start scenes,
chasers, collections and each other. Random numbers are left out, because every program draws its own. Every run
makes the same projects.
"""
import random
import sys
from pathlib import Path
from urllib.parse import quote

COUNT = 60
SCRIPTS = range(10, 16)


def fixture(number):
    return (
        f"<Fixture><Manufacturer>Stairville</Manufacturer><Model>MH-X25</Model><Mode>12 Ch</Mode><ID>{number}</ID>"
        f"<Name>Head {number}</Name><Universe>{number // 2}</Universe><Address>{number % 2 * 20}</Address>"
        "<Channels>12</Channels></Fixture>"
    )


def scene(pick, number):
    values = ""
    for head in pick.sample(range(4), pick.randint(1, 3)):
        channels = sorted(pick.sample([0, 1, 2, 3, 5, 7], pick.randint(1, 5)))
        values += f'<FixtureVal ID="{head}">{",".join(f"{c},{pick.randrange(256)}" for c in channels)}</FixtureVal>'
    fade = pick.choice([0, 0, 100, 300])
    return (
        f'<Function ID="{number}" Type="Scene" Name="Scene {number}">'
        f'<Speed FadeIn="{fade}" FadeOut="{fade}" Duration="0"/>{values}</Function>'
    )


def chaser(pick, number, functions):
    steps = "".join(
        f'<Step Number="{at}" FadeIn="0" Hold="0" FadeOut="0">{pick.choice(functions)}</Step>' for at in range(3)
    )
    return (
        f'<Function ID="{number}" Type="Chaser" Name="Chaser {number}"><Speed FadeIn="0" FadeOut="0" '
        f'Duration="{pick.choice([60, 200, 500])}"/><Direction>Forward</Direction>'
        f'<RunOrder>{pick.choice(["Loop", "SingleShot"])}</RunOrder>'
        f'<SpeedModes FadeIn="Default" FadeOut="Default" Duration="Common"/>{steps}</Function>'
    )


def collection(pick, number, functions):
    members = pick.sample(functions, 2)
    steps = "".join(f'<Step Number="{at}">{member}</Step>' for at, member in enumerate(members))
    return f'<Function ID="{number}" Type="Collection" Name="Collection {number}">{steps}</Function>'


def line(pick, functions):
    function = pick.choice(functions)
    head, channel = pick.randrange(4), pick.choice([0, 1, 2, 3, 5, 7])
    time = pick.choice(["0", "10", "20", "50", "100", "1s", "0.2", "1s20ms", "300ms"])
    return pick.choice(
        [f"startfunction:{function}"] * 4
        + [f"stopfunction:{function}"] * 2
        + [f"wait:{time}"] * 4
        + [f"setfixture:{head} ch:{channel} val:{pick.randrange(256)}"] * 4
        + [f"setfixture:{head} val:{pick.randrange(300)} ch:{channel} // a comment"]
        + [f"setfixture:{head} ch:{channel} val:{pick.randrange(256)} time:1s"]
        + [f"setfixture:{pick.choice([head, 9])} ch:{pick.choice([40, channel])} val:200"]
        + [f"waitfunctionstop:{function}", f"waitfunctionstart:{function}"]
        + [f"blackout:{pick.choice(['on', 'off', 'off', 'maybe'])}"]
        + [f"stoponexit:{pick.choice(['true', 'false', '0', 'yes'])}"]
        + ["waitkey:\"x\"", "label:middle", "jump:middle", "jump:nowhere", "// startfunction:1", "", "dance:1"]
        + [f"startfunction:{function} arg:1", f"startfunction:{function} ", "startfunction:99", "startfunction"]
    )


def script(pick, number, functions):
    lines = ["label:start"] + [line(pick, functions) for _ in range(pick.randint(2, 14))]
    if pick.random() < 0.3:
        lines.append("jump:start")
    commands = "".join(f"<Command>{quote(text, safe='')}</Command>" for text in lines)
    return (
        f'<Function ID="{number}" Type="Script" Name="Script {number}"><Speed FadeIn="0" FadeOut="0" Duration="0"/>'
        f"<Direction>Forward</Direction><RunOrder>Loop</RunOrder>{commands}</Function>"
    )


target = Path(sys.argv[1])
target.mkdir(parents=True, exist_ok=True)
for number in range(COUNT):
    pick = random.Random(number)
    functions = "".join(scene(pick, id) for id in range(1, 5))
    functions += chaser(pick, 5, range(1, 5)) + collection(pick, 6, range(1, 6))
    # Each starts only those before it. Otherwise, QLC+ can hang.
    functions += "".join(script(pick, id, [*range(1, 7), *range(SCRIPTS[0], id)]) for id in SCRIPTS)
    functions += chaser(pick, 20, SCRIPTS) + collection(pick, 21, SCRIPTS)
    show = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE Workspace>\n'
        '<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="FunctionManager"><Creator>'
        "<Name>Q Light Controller Plus</Name><Version>4.14.3</Version><Author/></Creator><Engine><InputOutputMap>"
        '<Universe Name="Universe 1" ID="0"/><Universe Name="Universe 2" ID="1"/></InputOutputMap>'
        f'{"".join(map(fixture, range(4)))}{functions}</Engine></Workspace>\n'
    )
    (target / f"script-{number}.qxw").write_text(show, encoding="utf-8")
