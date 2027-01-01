#!/usr/bin/env python3
"""Starts a package on Windows again and again, as for a show: starts.py <package> <pictures> [<older package>]

It changes a show, saves it, closes the window while the lights are on, comes back, and comes back after a crash. With
an older package, it first leaves that one playing. It clicks at the same fixed places as hand.py.
"""

import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import hand

HERE = Path(__file__).resolve().parent
# Red of a fixture from the library, which a pattern lights, and the second channel of "Dimmers", both in show.qxw.
RED, SECOND = (2, 255), (11, 100)
FIRST = 10
KEEP = ["enter"]
# The buttons stand from right to left.
END = [["shift", "tab"], ["enter"]]
failed = []


class Light:
    """What the stage gets over Art-Net."""

    def __init__(self):
        self.seen = []
        receiver = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        receiver.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        receiver.bind(("127.0.0.1", 6454))
        threading.Thread(target=self.listen, args=(receiver,), daemon=True).start()

    def listen(self, receiver):
        while True:
            packet = receiver.recv(1024)
            if packet.startswith(b"Art-Net\0\x00\x50"):
                self.seen.append((time.monotonic(), [packet[17 + at] for at in (RED[0], FIRST, SECOND[0])]))

    def since(self, start):
        return [values for at, values in self.seen if at >= start]

    def until(self, first, seconds=30):
        start = time.monotonic()
        while time.monotonic() < start + seconds:
            if self.since(start)[-1:] == [[RED[1], first, SECOND[1]]]:
                return True
            time.sleep(0.05)
        return False


def check(what, is_right, seen=""):
    print("ok    " if is_right else "FAILED", what, "" if is_right else seen, flush=True)
    hand.picture(pictures / f"{what.replace(' ', '-')}.png")
    if not is_right:
        failed.append(what)


def start(folder, *arguments):
    program = subprocess.Popen([folder / "qlcrs.exe", *arguments], cwd=folder)
    end = time.monotonic() + 60
    while not (window := hand.window_of(program)):
        assert time.monotonic() < end, "no window"
        time.sleep(0.2)
    time.sleep(3)
    hand.origin = hand.place(window)
    time.sleep(1)
    return program, window


def close(window, *answer):
    """The first answer has the focus. Each part of an answer is a list of keys that are pressed together."""
    hand.user32.PostMessageW(window, 0x0010, 0, 0)
    time.sleep(1.5)
    hand.picture(pictures / f"close-{len(list(pictures.glob('close-*')))}.png")
    for keys in answer:
        hand.press(*keys)


def has_ended(program, seconds=20):
    try:
        program.wait(seconds)
        return True
    except subprocess.TimeoutExpired:
        return False


def running(folder):
    """The names of all programs from there."""
    look = f"Get-Process | Where-Object {{ $_.Path -like '{folder}\\*' }} | ForEach-Object {{ $_.Name }}"
    command = ["powershell", "-NoProfile", "-Command", look]
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout.split()


def kill(folder):
    end = f"Get-Process | Where-Object {{ $_.Path -like '{folder}\\*' }} | Stop-Process -Force"
    subprocess.run(["powershell", "-NoProfile", "-Command", end], check=False)
    time.sleep(2)


def all_end(folder):
    end = time.monotonic() + 20
    while (left := running(folder)) and time.monotonic() < end:
        time.sleep(1)
    return left


def type_first(value):
    """Gives the first channel of the scene "Dimmers" a value."""
    hand.click(140, 662)
    # The types are closed at first, and "Scene" is the third.
    hand.click(15, 206, shake=0)
    hand.click(100, 234)
    hand.click(48, 482, shake=0)
    for digit in str(value):
        hand.press(digit)
    hand.press("enter")


def in_file(show):
    text = show.read_text(encoding="utf-8")
    found = re.search(r'Name="Dimmers"[^>]*>.*?<FixtureVal ID="1">([^<]*)<', text, re.DOTALL)
    return found and found[1]


def own_files(new, place, light):
    """A show finds the fixtures and curves that somebody made for QLC+, and leaves them alone."""
    own = Path.home() / "QLC+"
    assert not own.exists(), f"{own} is somebody else's"
    library = new / "resources"
    light_source = next((library / "Fixtures").rglob("Stairville-LED-PAR56.qxf")).read_text(encoding="utf-8")
    points = "".join(f'<Handler Original="{at}" Modified="{at // 2}"/>' for at in (0, 200, 255))
    files = {
        own / "Fixtures" / "Own-Light.qxf": light_source.replace("<Model>LED PAR56<", "<Model>Own Light<"),
        own / "ModifiersTemplates" / "Half.qxmt": '<!DOCTYPE ChannelModifier>\n<ChannelModifier xmlns='
        f'"http://www.qlcplus.org/ChannelModifier"><Name>Own half</Name>{points}</ChannelModifier>',
    }
    for file, text in files.items():
        file.parent.mkdir(parents=True)
        file.write_text(text, encoding="utf-8")
    before = {file: (file.read_bytes(), file.stat().st_mtime_ns) for file in files}
    show = place / "Eigene Dateien.qxw"
    text = (HERE / "show.qxw").read_text(encoding="utf-8").replace("<Model>LED PAR56<", "<Model>Own Light<")
    curve = '<Modifier Channel="0" Name="Own half"/></Fixture>\n  <FixtureGroup'
    text = re.sub(r"</Fixture>\s*<FixtureGroup", lambda _: curve, text)
    show.write_text(text, encoding="utf-8")
    program, window = start(new, "--operate", show)
    check("Own fixtures and curves are found", light.until(100), light.seen[-1:])
    close(window, *END)
    check("The show with own files ends", has_ended(program) and not all_end(new), running(new))
    after = {file: (file.read_bytes(), file.stat().st_mtime_ns) for file in own.rglob("*") if file.is_file()}
    check("Own files stay as they were", after == before, list(after))
    shutil.rmtree(own)


def main():
    new, older = packages[0], packages[1] if len(packages) > 1 else None
    place = Path(tempfile.mkdtemp()).resolve() / "Bühne & Licht"
    place.mkdir()
    show = Path(shutil.copy(HERE / "show.qxw", place / "Meine Show.qxw"))
    original = show.read_bytes()
    light = Light()

    if older:
        # What ran comes back with its project, so each part has one of its own.
        played = shutil.copy(HERE / "show.qxw", place / "Gestern.qxw")
        program, window = start(older, "--operate", played)
        check("The older version lights the stage", light.until(200))
        close(window, KEEP)
        check("The older version goes on without a window", has_ended(program) and light.until(200), running(older))
        begin = time.monotonic()
        program, window = start(new, played)
        time.sleep(3)
        levels = {tuple(values) for values in light.since(begin)}
        check("The light stays on while the new version starts", levels == {(RED[1], 200, SECOND[1])}, levels)
        close(window)
        has_ended(program, 5)
        kill(older)
        kill(new)
        program, window = start(new, played)
        check("The new version goes on where the older one was", light.until(200), light.seen[-1:])
        close(window, *END)
        check("The show from before ends", has_ended(program) and not all_end(new), running(new))

    own_files(new, place, light)

    program, window = start(new, show)
    type_first(42)
    hand.press("ctrl", "s")
    time.sleep(2)
    check("A change is saved", in_file(show) == "0,42,1,100", in_file(show))
    copy = place / "Meine Show before QLCrs.qxw"
    check("The file of QLC+ is kept", copy.exists() and copy.read_bytes() == original, list(place.iterdir()))
    close(window)
    check("Closing ends everything when nothing runs", has_ended(program) and not all_end(new), running(new))

    program, window = start(new, show)
    hand.click(925, 23)
    check("The saved show lights the stage", light.until(42), light.seen[-1:])
    closing = time.monotonic()
    close(window, KEEP)
    check("Only the window closes", has_ended(program) and "qlcrs-engine" in running(new), running(new))
    time.sleep(5)
    program, window = start(new)
    check("The window comes back to the running show", light.until(42), light.seen[-1:])
    levels = {tuple(values) for values in light.since(closing)}
    check("The light never changed meanwhile", levels == {(RED[1], 42, SECOND[1])}, levels)

    kill(new)
    crash = time.monotonic()
    program, window = start(new, show)
    check("The light is back after a crash", light.until(42), light.seen[-1:])
    levels = {tuple(values) for values in light.since(crash)}
    check("It was never dark after the crash", levels == {(RED[1], 42, SECOND[1])}, levels)
    close(window, *END)
    check("End the show ends everything", has_ended(program) and not all_end(new), running(new))

    show = Path(shutil.copy(show, place / "Kopie.qxw"))
    program, window = start(new, show)
    type_first(77)
    time.sleep(3)
    check("A change that is not saved is not in the file", in_file(show) == "0,42,1,100", in_file(show))
    kill(new)
    program, window = start(new, show)
    hand.press("ctrl", "s")
    time.sleep(2)
    check("A change that was not saved is back after a crash", in_file(show) == "0,77,1,100", in_file(show))
    close(window)
    check("Everything has ended", has_ended(program) and not all_end(new), running(new))


packages = [Path(folder).resolve() for folder in (sys.argv[1], *sys.argv[3:])]
pictures = Path(sys.argv[2])
pictures.mkdir(parents=True, exist_ok=True)
try:
    main()
finally:
    hand.picture(pictures / "end.png")
    for package in packages:
        kill(package)
sys.exit(len(failed))
