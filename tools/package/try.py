#!/usr/bin/env python3
"""Uses a package on Windows as its user would: try.py <package> <folder for pictures>

It starts every program, and then a show that has to light a fixture over Art-Net, in the window and in a browser.
"""

import ctypes
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from ctypes import wintypes
from pathlib import Path

from PIL import ImageGrab

HERE = Path(__file__).resolve().parent
# A computer without the tools of developers may not have them.
MISSING = [b"vcruntime140", b"msvcp140", b"vcruntime140d", b"ucrtbased"]
# Of show.qxw. The first is red of a fixture from the library, lit by a pattern from there.
LIGHT = {2: 255, 10: 200, 11: 100}
user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.SetProcessDPIAware()


def until(what, look, seconds=60):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if found := look():
            return found
        time.sleep(0.1)
    sys.exit(f"After {seconds} s there is {what}.")


def window_of(process):
    """The window that the user sees, without those that Windows makes for itself."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def look(window, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
        if owner.value == process.pid and user32.IsWindowVisible(window) and user32.GetWindowTextLengthW(window):
            found.append(window)
        return True

    user32.EnumWindows(look, 0)
    return found[0] if found else None


def picture_of(window):
    area = wintypes.RECT()
    user32.GetWindowRect(wintypes.HWND(window), ctypes.byref(area))
    picture = ImageGrab.grab((area.left, area.top, area.right, area.bottom), all_screens=True).convert("RGB")
    # An empty window has hardly any.
    return picture if len(picture.getcolors(1 << 24)) > 200 else None


def lit(receiver):
    try:
        packet = receiver.recv(1024)
    except TimeoutError:
        return False
    is_light = packet.startswith(b"Art-Net\0\x00\x50")
    return is_light and all(packet[17 + address] == value for address, value in LIGHT.items())


def page():
    try:
        return urllib.request.urlopen("http://127.0.0.1:9999/", timeout=5).read()
    except OSError:
        return None


def main():
    package, pictures = map(Path, sys.argv[1:])
    pictures.mkdir(parents=True, exist_ok=True)
    # As somebody would unpack it, and where nothing of the build is beside it.
    place = Path(tempfile.mkdtemp()).resolve() / "Bühne & Licht"
    shutil.copytree(package, place)
    show = shutil.copy(HERE / "show.qxw", place)

    for program in sorted(place.glob("*.exe")):
        content = program.read_bytes().lower()
        needs = [name.decode() for name in MISSING if name + b".dll" in content]
        assert not needs, f"{program.name} needs {needs}"
        if program.stem in ("qlcrs", "qlcrs-engine", "qlcrs-web"):
            continue
        # Without an engine, they end at once.
        ended = subprocess.run([program], stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
        # This one is only for the engine, which gives it arguments.
        assert ended.returncode == 0 or program.stem == "qlcrs-script", f"{program.name}: {ended}"
        print(f"{program.name} starts")

    receiver = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    receiver.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    receiver.bind(("127.0.0.1", 6454))
    receiver.settimeout(0.5)
    # Nothing is found because it happens to be installed here.
    system = os.environ["SystemRoot"]
    environment = {**os.environ, "PATH": rf"{system}\System32;{system}"}
    command = [place / "qlcrs.exe", "--log", "--operate", "--web", show]
    window = subprocess.Popen(command, cwd=system, env=environment)
    try:
        until("no light", lambda: lit(receiver))
        print("The show lights the stage over Art-Net")
        until("no web page", page)
        print("A browser gets its page")
        handle = until("no window", lambda: window_of(window))
        user32.SetForegroundWindow(wintypes.HWND(handle))
        picture = until("nothing in the window", lambda: picture_of(handle))
        time.sleep(2)
        (picture_of(handle) or picture).save(pictures / "window.png")
        print("The window shows something")
        assert window.poll() is None, "the window is gone"
    finally:
        log = Path.home() / "QLCrs.log"
        print(log.read_text(encoding="utf-8", errors="replace") if log.exists() else "There is no log")
        ImageGrab.grab(all_screens=True).save(pictures / "screen.png")
        # Also what it has started, but nothing that runs from another folder.
        ours = f"Get-Process | Where-Object {{ $_.Path -like '{place}\\*' }} | Stop-Process -Force"
        subprocess.run(["powershell", "-NoProfile", "-Command", ours], check=False)

main()
