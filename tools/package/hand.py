#!/usr/bin/env python3
"""Uses the real window with real mouse and keys: hand.py <program> <folder for pictures> [arguments of the program]

The tests of the window send their own events, which are never quite those of a system. This one is for Shift and Ctrl,
with a hand that moves a little while it clicks. It clicks at fixed places of a window of 1000x680, so a new layout
needs new ones: look at the pictures. It runs on Linux too, with xdotool on a display of that size, and needs
`--resources <folder>` there if QLC+ is not installed.
"""

import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

WIDTH, HEIGHT = 1000, 680
IS_WINDOWS = sys.platform == "win32"
KEYS = {"shift": (0x10, 0), "ctrl": (0x11, 0), "down": (0x28, 1), "delete": (0x2E, 1), "enter": (0x0D, 0),
        "tab": (0x09, 0)}
NAMES = {"down": "Down", "delete": "Delete", "enter": "Return"}
origin = (0, 0)

if IS_WINDOWS:
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.SetProcessDPIAware()

    def key(name, is_down):
        code, extended = KEYS.get(name) or (ord(name.upper()), 0)
        user32.keybd_event(code, user32.MapVirtualKeyW(code, 0), extended | (0 if is_down else 2), 0)

    def move(x, y):
        left, top = origin
        wide, high = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
        at = [int((v * 65536 + size // 2) / size) + 1 for v, size in ((left + x, wide), (top + y, high))]
        user32.mouse_event(0x8001, at[0], at[1], 0, 0)

    def button(is_down):
        user32.mouse_event(2 if is_down else 4, 0, 0, 0, 0)

    def window_of(process):
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def look(window, _):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
            if owner.value == process.pid and user32.IsWindowVisible(window) and user32.GetWindowTextLengthW(window):
                found.append(window)
            return True

        user32.EnumWindows(look, 0)
        return wintypes.HWND(found[0]) if found else None

    def place(window):
        outer, inner, corner = wintypes.RECT(), wintypes.RECT(), wintypes.POINT()
        user32.ShowWindow(window, 9)
        for _ in range(2):
            user32.GetWindowRect(window, ctypes.byref(outer))
            user32.GetClientRect(window, ctypes.byref(inner))
            wide = WIDTH + (outer.right - outer.left) - inner.right
            high = HEIGHT + (outer.bottom - outer.top) - inner.bottom
            user32.MoveWindow(window, 0, 0, wide, high, True)
            time.sleep(0.5)
        user32.SetForegroundWindow(window)
        user32.GetClientRect(window, ctypes.byref(inner))
        user32.ClientToScreen(window, ctypes.byref(corner))
        print("client", inner.right, inner.bottom, "at", corner.x, corner.y, "dpi", user32.GetDpiForWindow(window))
        return corner.x, corner.y

    def picture(path):
        from PIL import ImageGrab

        ImageGrab.grab().save(path)
else:

    def tool(*words):
        subprocess.run(["xdotool", *map(str, words)], check=True)

    def key(name, is_down):
        tool("keydown" if is_down else "keyup", NAMES.get(name, name))

    def move(x, y):
        tool("mousemove", x, y)

    def button(is_down):
        tool("mousedown" if is_down else "mouseup", 1)

    def picture(path):
        subprocess.run(["import", "-window", "root", str(path)], check=True)


def press(*names):
    for name in names:
        key(name, True)
        time.sleep(0.03)
    for name in reversed(names):
        key(name, False)
    time.sleep(0.3)


def pull(x, y, by, held=None):
    """A press that ends somewhere else. A few pixels are a hand that is not quite still."""
    move(x, y)
    time.sleep(0.2)
    if held:
        key(held, True)
        time.sleep(0.05)
    button(True)
    time.sleep(0.05)
    for part in (0.5, 1):
        move(x + round(by[0] * part), y + round(by[1] * part))
        time.sleep(0.05)
    button(False)
    time.sleep(0.05)
    if held:
        key(held, False)
    time.sleep(0.5)


def click(x, y, held=None, shake=4):
    pull(x, y, (shake, shake), held)


def main():
    global origin
    program, pictures = map(Path, sys.argv[1:3])
    pictures.mkdir(parents=True, exist_ok=True)
    show = Path(tempfile.mkdtemp()) / "hand.qxw"
    shutil.copy(Path(__file__).with_name("hand.qxw"), show)
    quiet = subprocess.DEVNULL
    # What it starts stays for a while, and would keep the output open.
    running = subprocess.Popen([program, *sys.argv[3:], show], stdout=quiet, stderr=quiet)
    failed = []

    def saved():
        press("ctrl", "s")
        time.sleep(1.5)
        text = show.read_text(encoding="utf-8")
        scenes = re.findall(r'<Function [^>]*Name="(S\d)"[^>]*>(.*?)</Function>', text, re.DOTALL)
        values = {name: dict(re.findall(r'<FixtureVal ID="(\d)">([^<]*)<', body)) for name, body in scenes}
        return values

    def check(what, is_right, seen):
        print("ok    " if is_right else "FAILED", what, "" if is_right else seen, flush=True)
        picture(pictures / f"{what.replace(' ', '-').replace('+', '-')}.png")
        if not is_right:
            failed.append(what)

    def level(values, scene, fixture, channel):
        numbers = list(map(int, values[scene][str(fixture)].split(",")))
        return dict(zip(numbers[::2], numbers[1::2])).get(channel)

    try:
        if IS_WINDOWS:
            end = time.monotonic() + 60
            while not (window := window_of(running)) and time.monotonic() < end:
                time.sleep(0.2)
            time.sleep(3)
            origin = place(window)
        else:
            time.sleep(6)
        time.sleep(1)
        picture(pictures / "start.png")
        click(140, 662)
        # The types are closed at first.
        click(15, 150, shake=0)
        click(100, 178)
        pull(48, 531, (0, -20), "ctrl")
        pull(152, 531, (0, 14), "shift")
        values = saved()
        both = [level(values, "S0", fixture, 0) for fixture in (0, 1, 2)]
        check("Ctrl and pull", both[0] == both[1] > 110 and both[2] == 100, both)
        fine = [level(values, "S0", fixture, 2) for fixture in (0, 1, 2)]
        check("Shift and pull", 80 < fine[0] < 100 and fine[1:] == [100, 100], fine)

        click(100, 482, shake=0)
        for digit in "42":
            press(digit)
        press("ctrl", "enter")
        values = saved()
        typed = [level(values, "S0", fixture, 1) for fixture in (0, 1, 2)]
        check("Ctrl and Enter", typed == [42, 42, 100], typed)

        click(100, 524, "ctrl", shake=5)
        press("ctrl", "down")
        values = saved()
        stepped = [level(values, "S0", fixture, 1) for fixture in (0, 1, 2)]
        check("Ctrl and arrow", stepped == [41, 41, 100], stepped)

        click(100, 178)
        click(100, 234, "shift")
        click(100, 206, "ctrl")
        picture(pictures / "Shift-and-Ctrl-click.png")
        press("delete")
        time.sleep(0.5)
        press("enter")
        time.sleep(0.5)
        left = sorted(saved())
        check("Shift and Ctrl click deleted", left == ["S1", "S3", "S4", "S5", "S6", "S7"], left)

        click(100, 178)
        press("shift", "down")
        press("shift", "down")
        press("delete")
        time.sleep(0.5)
        press("enter")
        time.sleep(0.5)
        left = sorted(saved())
        check("Shift and arrows", left == ["S5", "S6", "S7"], left)
        press("ctrl", "a")
        picture(pictures / "Ctrl-and-A.png")
    finally:
        picture(pictures / "end.png")
        running.terminate()
    sys.exit(len(failed))


if __name__ == "__main__":
    main()
