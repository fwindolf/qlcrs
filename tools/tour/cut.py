#!/usr/bin/env python3
"""Cuts the picture of each topic out of the screenshots, and draws a line around the place.

cut.py SHOTS OUT: SHOTS holds old-de, old-en, new-de and new-en, or some of them, each screen at twice 1280x800.
A topic has the screenshot, its part as left, top and width, and the lines as left, top, right and bottom.
"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw

WIDTH, HEIGHT = 960, 600
RING = (139, 124, 246)
ALL = (0, 0, 1280)

def menu(*rows):
    return ("menu", (0, 0, 800), [(14, rows[0] - 15, 330, rows[-1] + 15)])

def both(de, en):
    return {"de": de, "en": en}

TOOLS = (0, 0, 400)
RIGHT_TOOLS = (880, 0, 400)
OLD = {
    "one-bar": ("chaser", ALL, [(3, 13, 1277, 90), both((4, 769, 852, 799), (4, 769, 756, 799))]),
    "project-menu": ("chaser", (0, 0, 640), [(7, 16, 324, 47)]),
    "properties-beside": ("button", ALL, [both((303, 116, 977, 680), (380, 116, 900, 680))]),
    "colour-edges": ("console", (590, 200, 640), [(600, 318, 1200, 430)]),
    "console-fits": ("console", ALL, [(100, 120, 1232, 752)]),
    "faders-follow": ("console", (60, 380, 640), [(105, 475, 585, 742)]),
    "scene-tiles": ("scene-faders", ALL, [(4, 408, 1274, 768)]),
    "step-widths": ("chaser", ALL, [both((556, 158, 1236, 326), (696, 158, 1236, 326))]),
    "address-map": ("fixture", ALL, [(4, 124, 812, 768)]),
    "settings-page": ("settings", ALL, [both((405, 142, 875, 656), (446, 142, 834, 656))]),
    "green-bar": ("operate-console", ALL, [(1242, 15, 1276, 47)]),
    "find-files": ("chaser", TOOLS, [(7, 16, 139, 47)]),
    "find-monitor": ("chaser", TOOLS, [(149, 16, 180, 47)]),
    "find-address-tool": ("chaser", TOOLS, [(183, 16, 214, 47)]),
    "find-full-screen": ("chaser", TOOLS, [(223, 16, 255, 47)]),
    "find-live": ("chaser", RIGHT_TOOLS, [(1053, 16, 1154, 47)]),
    "find-manual": ("chaser", TOOLS, [(257, 16, 289, 47)]),
    "find-stop": ("chaser", RIGHT_TOOLS, [(1162, 16, 1195, 47)]),
    "find-blackout": ("chaser", RIGHT_TOOLS, [(1202, 15, 1235, 48)]),
    "find-new-function": ("chaser", (0, 0, 640), [(7, 58, 310, 89), (395, 58, 426, 89)]),
    "find-clone": ("chaser", (0, 0, 640), [(360, 58, 392, 89), (436, 58, 509, 89)]),
    "find-faders": ("scene-faders", ALL, [(4, 408, 1274, 768)]),
    "find-copy-values": ("scene", (0, 360, 640), [(7, 371, 73, 403), (157, 371, 259, 403)]),
    "find-new-widget": ("console", (0, 0, 640), [(50, 58, 537, 89)]),
    "find-widget-looks": ("console", (640, 0, 640), [(854, 58, 992, 89)]),
    "find-console-settings": ("console", (640, 0, 640), [(1036, 58, 1069, 89)]),
    "find-new-fixture": ("fixture", TOOLS, [(7, 58, 39, 89)]),
    "find-channels": ("fixture", (0, 0, 640), [(143, 58, 175, 89), (402, 58, 434, 89)]),
    "find-groups": ("fixture", TOOLS, [(184, 58, 251, 89)]),
    "find-profiles": ("devices", (640, 0, 640), [both((922, 53, 980, 82), (884, 53, 942, 82))]),
    "find-add-to-show": ("shows", (0, 0, 640), [(299, 58, 433, 89)]),
    "find-cues": ("desk", ALL, [(656, 356, 1274, 766)]),
}
BESIDE = (970, 50, 1275, 792)
NEW = {
    "one-bar": ("scene", ALL, [both((222, 7, 890, 46), (228, 7, 790, 46))]),
    "project-menu": ("menu", (0, 0, 800), [(7, 47, 338, 478)]),
    "properties-beside": ("widget", ALL, [BESIDE]),
    "colour-edges": ("console", (430, 90, 560), [(468, 200, 967, 302)]),
    "console-fits": ("console", ALL, [(738, 748, 964, 788)]),
    "faders-follow": ("console", (40, 260, 560), [(68, 325, 462, 548)]),
    "scene-tiles": ("scene", ALL, [(348, 134, 966, 494)]),
    "step-widths": ("chaser", ALL, [(350, 112, 966, 192)]),
    "address-map": ("fixture", ALL, [(394, 100, 952, 790)]),
    "settings-page": ("settings-console", ALL, [(6, 50, 294, 792)]),
    "green-bar": ("operate", ALL, [(2, 2, 1278, 49)]),
    "find-files": menu(70, 102, 133),
    "find-monitor": menu(175),
    "find-address-tool": menu(207),
    "find-full-screen": menu(239),
    "find-live": menu(279, 343),
    "find-manual": menu(448),
    "find-stop": ("scene", RIGHT_TOOLS, [(1066, 11, 1126, 42)]),
    "find-blackout": ("scene", RIGHT_TOOLS, [(1126, 11, 1154, 42)]),
    "find-look": ("settings-look", (0, 0, 800), [(10, 195, 282, 226)]),
    "find-new-function": ("new-function", (0, 400, 640), [(14, 342, 272, 744)]),
    "find-clone": ("scene", (0, 400, 640), [(206, 750, 332, 788)]),
    "find-faders": ("scene-faders", (460, 40, 640), [both((720, 54, 952, 90), (736, 54, 944, 90))]),
    "find-copy-values": ("scene-more", (340, 40, 640), [both((588, 88, 884, 278), (588, 88, 860, 278))]),
    "find-new-widget": ("new-widget", (0, 400, 640), [(10, 506, 418, 788)]),
    "find-widget-looks": ("widget", (720, 230, 560), [(974, 374, 1272, 470)]),
    "find-console-settings": ("settings-console", (0, 0, 800), [(10, 94, 282, 126)]),
    "find-new-fixture": ("fixtures", (0, 550, 400), [(14, 750, 96, 788)]),
    "find-channels": ("fixtures", (560, 0, 640), [(864, 68, 944, 102)]),
    "find-groups": ("fixture", (720, 200, 560), [(1026, 348, 1064, 384)]),
    "find-profiles": ("devices", (640, 0, 640), [both((836, 57, 896, 92), (834, 57, 896, 92))]),
    "find-add-to-show": ("add-to-show", (480, 0, 640), [both((788, 60, 952, 222), (834, 60, 962, 222))]),
    "find-cues": ("desk", ALL, [(806, 50, 1275, 792)]),
    "new-undo": ("scene", TOOLS, [(150, 11, 216, 42)]),
    "new-search": ("search", ALL, [(268, 76, 1008, 660)]),
    "new-many-widgets": ("widgets", ALL, [BESIDE]),
    "new-align": ("align", (640, 400, 640), [both((1074, 572, 1232, 772), (1006, 572, 1174, 772))]),
    "new-second-console": ("console", (0, 550, 400), [(112, 750, 150, 788)]),
    "new-central-colours": ("central", ALL, [(222, 80, 1060, 310)]),
    "new-selection-groups": ("groups", (330, 40, 640), [(864, 54, 962, 94)]),
    "new-show-texts": ("shows", ALL, [(4, 124, 966, 214)]),
    "new-stage": ("stage", ALL, []),
    "new-controllers": ("devices", ALL, [(426, 240, 962, 690)]),
    "new-remap-lines": ("remap", ALL, [(560, 130, 664, 620)]),
}

def cut(shot, box, rings, language):
    left, top, width = box
    height = width * HEIGHT / WIDTH
    at = lambda *values: tuple(round(value * 2) for value in values)
    picture = shot.crop(at(left, top, left + width, top + height)).resize((WIDTH, HEIGHT), Image.LANCZOS)
    draw, scale = ImageDraw.Draw(picture), WIDTH / width
    for ring in rings:
        x, y, right, bottom = ring[language] if isinstance(ring, dict) else ring
        corners = [(x - left) * scale, (y - top) * scale, (right - left) * scale, (bottom - top) * scale]
        draw.rounded_rectangle(corners, 10, outline=RING, width=5)
    return picture

def main(shots, out):
    opened = {}
    for age, topics in (("old", OLD), ("new", NEW)):
        for language in ("de", "en"):
            if not (shots / f"{age}-{language}").is_dir():
                continue
            for topic, (name, box, rings) in topics.items():
                path = shots / f"{age}-{language}" / f"{name}.png"
                if path not in opened:
                    opened[path] = Image.open(path).convert("RGB")
                target = out / language
                target.mkdir(parents=True, exist_ok=True)
                cut(opened[path], box, rings, language).save(target / f"{topic}-{age}.webp", quality=75, method=6)

main(Path(sys.argv[1]), Path(sys.argv[2]))
