#!/usr/bin/env python3
"""Makes input profiles, and projects whose widgets have every kind of control in them.

    make-controllers.py <new folder> <resources folder of QLC+>

Hardly any real show uses encoders, relative controls or buttons that latch. Every run makes the same files.
"""
import random
import sys
from pathlib import Path

COUNT = 60
CONTROLS = 40
WINDOW = '<WindowState Visible="True" X="0" Y="0" Width="200" Height="200"/>'
SCENES = 4


def profile(pick, name, protocol):
    channels = ""
    for channel in range(CONTROLS):
        kinds = ["Button", "Button", "Button", "None"] if channel < CONTROLS // 2 else ["Slider", "Knob", "Encoder", "None"]
        kind = pick.choice(kinds)
        extra = ""
        if kind == "Button" and pick.random() < 0.3:
            extra += "<ExtraPress/>"
        if kind in ("Slider", "Knob") and channel < CONTROLS - 1 and pick.random() < 0.5:
            extra += f'<Movement Sensitivity="{pick.choice([3, 20, 50])}">Relative</Movement>'
        if kind == "Encoder" and pick.random() < 0.7:
            extra += f'<Movement Sensitivity="{pick.choice([1, 5, 40])}">Absolute</Movement>'
        if pick.random() < 0.6:
            values = f' LowerValue="{pick.randrange(1, 60)}"' if pick.random() < 0.7 else ""
            values += f' UpperValue="{pick.randrange(60, 256)}"' if pick.random() < 0.7 else ""
            values += f' MidiChannel="{pick.randrange(16)}"' if pick.random() < 0.7 else ""
            extra += f"<Feedback{values}/>"
        channels += f'<Channel Number="{channel}"><Name>Control {channel}</Name><Type>{kind}</Type>{extra}</Channel>'
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE InputProfile>\n'
        '<InputProfile xmlns="http://www.qlcplus.org/InputProfile"><Creator><Name>Q Light Controller Plus</Name>'
        f"<Version>4.14.3</Version><Author/></Creator><Manufacturer>Made</Manufacturer><Model>{name}</Model>"
        f'<Type>{protocol}</Type>{channels}<ColorTable><Color Value="5" Label="Red" RGB="#ff0000"/></ColorTable>'
        '<MidiChannelTable><Channel Value="6" Label="Bright"/></MidiChannelTable></InputProfile>\n'
    )


class Show:
    def __init__(self, pick):
        self.pick = pick
        # The first half of the controls are buttons.
        self.buttons = pick.sample(range(CONTROLS // 2), CONTROLS // 2)
        self.faders = pick.sample(range(CONTROLS // 2, CONTROLS), CONTROLS // 2)
        # QLC+ sends the lights of dials from timers, so a relative control for one cannot be compared.
        self.dial_fader = [self.faders.pop(self.faders.index(CONTROLS - 1))]
        self.widget = 0

    def source(self, free, has_kind=True):
        """A control that nothing else has, with lights of its own or without."""
        lights = ""
        for name, usual in (("Lower", 0), ("Upper", 255), ("Monitor", 255)):
            if self.pick.random() < 0.3:
                lights += f' {name}Value="{self.pick.choice([usual, 9, 200])}"'
        # QLC+ 4 saves the kind of light for all three or for none.
        if has_kind and self.pick.random() < 0.3:
            lights += "".join(f' {name}Params="{self.pick.randrange(16)}"' for name in ("Lower", "Upper", "Monitor"))
        return f'<Input Universe="0" Channel="{free.pop()}"{lights}/>'

    def next(self):
        self.widget += 1
        return self.widget

    def button(self, function):
        action = self.pick.choice(["Toggle", "Toggle", "Flash"])
        return (
            f'<Button Caption="" ID="{self.next()}" Icon="">{WINDOW}<Function ID="{function}"/>'
            f'<Action>{action}</Action>{self.source(self.buttons)}<Intensity Adjust="False">100</Intensity></Button>'
        )

    def slider(self, channel):
        low, high = self.pick.choice([(0, 255), (20, 180)])
        inverted = self.pick.random() < 0.5
        # QLC+ mixes up the directions of an inverted slider that has to be caught.
        catches = ' CatchValues="true"' if not inverted and self.pick.random() < 0.4 else ""
        return (
            f'<Slider Caption="" ID="{self.next()}" WidgetStyle="Slider" '
            f'InvertedAppearance="{str(inverted).lower()}"{catches}>{WINDOW}{self.source(self.faders)}'
            f'<SliderMode ValueDisplayStyle="Exact" ClickAndGoType="None" Monitor="false">Level</SliderMode>'
            f'<Level LowLimit="{low}" HighLimit="{high}" Value="{low}"><Channel Fixture="0">{channel}</Channel></Level>'
            "<Playback><Function>4294967295</Function></Playback></Slider>"
        )

    def frame(self, content):
        pages = "".join(f'<Shortcut Page="{page}" Name="">{self.source(self.buttons)}</Shortcut>' for page in range(2))
        return (
            f'<Frame Caption="Frame" ID="{self.next()}">{WINDOW}<AllowChildren>True</AllowChildren>'
            "<AllowResize>True</AllowResize><ShowHeader>True</ShowHeader><ShowEnableButton>True</ShowEnableButton>"
            f'<Multipage PagesNum="2" CurrentPage="0"/><Enable>{self.source(self.buttons)}</Enable>'
            f"<Next>{self.source(self.buttons)}</Next><Previous>{self.source(self.buttons)}</Previous>{pages}{content}</Frame>"
        )

    def dial(self):
        # QLC+ forgets the kinds of light of a preset, so it gets none.
        return (
            f'<SpeedDial Caption="Dial" ID="{self.next()}">{WINDOW}<AbsoluteValue Minimum="100" Maximum="4000">'
            f'{self.source(self.dial_fader)}</AbsoluteValue><Function FadeIn="0" FadeOut="0" Duration="6">5</Function>'
            f'<Time>1000</Time><Preset ID="16"><Name>Fast</Name><Value>200</Value>{self.source(self.buttons, has_kind=False)}</Preset></SpeedDial>'
        )


def scene(pick, number):
    values = ",".join(f"{channel},{pick.randrange(256)}" for channel in pick.sample(range(12), 4))
    return (
        f'<Function ID="{number}" Type="Scene" Name="Scene {number}"><Speed FadeIn="0" FadeOut="0" Duration="0"/>'
        f'<FixtureVal ID="0">{values}</FixtureVal></Function>'
    )


def chaser(number):
    steps = "".join(
        f'<Step Number="{at}" FadeIn="0" Hold="300" FadeOut="0">{at + 1}</Step>' for at in range(SCENES)
    )
    return (
        f'<Function ID="{number}" Type="Chaser" Name="Chaser"><Speed FadeIn="0" FadeOut="0" Duration="300"/>'
        "<Direction>Forward</Direction><RunOrder>Loop</RunOrder>"
        f'<SpeedModes FadeIn="Default" FadeOut="Default" Duration="Common"/>{steps}</Function>'
    )


target = Path(sys.argv[1])
target.mkdir(parents=True, exist_ok=True)
profiles = Path(sys.argv[2]) / "inputprofiles"
names = [("Notes", "MIDI"), ("More notes", "MIDI"), ("Paths", "OSC"), ("Sticks", "HID")]
for name, protocol in names:
    text = profile(random.Random(name), name, protocol)
    (profiles / f"Made-{name.replace(' ', '-')}.qxi").write_text(text, encoding="utf-8")
for number in range(COUNT):
    pick = random.Random(number)
    show = Show(pick)
    functions = "".join(scene(pick, 1 + at) for at in range(SCENES)) + chaser(5)
    inside = "".join(show.button(1 + pick.randrange(5)) for _ in range(3)) + show.slider(9)
    widgets = show.frame(inside) + show.dial()
    widgets += "".join(show.button(1 + pick.randrange(5)) for _ in range(6))
    widgets += "".join(show.slider(channel) for channel in (0, 2, 6, 7))
    text = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE Workspace>\n'
        '<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="VirtualConsole"><Creator>'
        "<Name>Q Light Controller Plus</Name><Version>4.14.3</Version><Author/></Creator><Engine><InputOutputMap>"
        f'<Universe Name="Universe 1" ID="0"><Input Plugin="MIDI" Line="0" Profile="Made {names[number % 4][0]}"/>'
        "</Universe></InputOutputMap><Fixture><Manufacturer>Stairville</Manufacturer><Model>MH-X25</Model>"
        "<Mode>12 Ch</Mode><ID>0</ID><Name>Head</Name><Universe>0</Universe><Address>0</Address>"
        f"<Channels>12</Channels></Fixture>{functions}</Engine>"
        f'<VirtualConsole><Frame Caption="" ID="{show.next()}">{WINDOW}{widgets}</Frame></VirtualConsole></Workspace>\n'
    )
    (target / f"controller-{number}.qxw").write_text(text, encoding="utf-8")
