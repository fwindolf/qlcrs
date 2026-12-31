#!/usr/bin/env python3
"""Makes projects with pictures in RGB matrices, and the pictures.

    make-pictures.py <new folder>

Hardly any public project has a picture. Here, each kind of file moves in each way, in each run order and
direction. Every run makes the same projects.
"""
import random
import struct
import sys
import zlib
from pathlib import Path

WIDTH, HEIGHT = 6, 4


def png(width, height, colour):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + b"".join(bytes(colour(x, y)) for x in range(width)) for y in range(height))
    head = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def gif(width, height, count, repeats):
    colours = [0x000000, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0xFFFFFF]
    file = b"GIF89a" + struct.pack("<HHBBB", width, height, 0xF2, 0, 0)
    file += b"".join(colour.to_bytes(3, "big") for colour in colours)
    if repeats:
        file += b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00"
    for frame in range(count):
        # Every code has 4 bits, because the table is cleared before it grows.
        codes = []
        for at in range(width * height):
            if at % 4 == 0:
                codes.append(8)
            codes.append((at % width + at // width + 3 * frame) % 8)
        codes.append(9)
        codes += [0] * (len(codes) % 2)
        data = bytes(low | high << 4 for low, high in zip(codes[::2], codes[1::2]))
        blocks = [data[at : at + 255] for at in range(0, len(data), 255)]
        file += b"\x21\xf9\x04\x00\x05\x00\x00\x00" + b"\x2c" + struct.pack("<HHHHB", 0, 0, width, height, 0)
        file += b"\x03" + b"".join(bytes([len(block)]) + block for block in blocks) + b"\0"
    return file + b"\x3b"


def ramp(x, y):
    # A few pixels are see-through.
    return (x * 13 % 256, y * 60 % 256, (x + y) * 29 % 256, 0 if (x + 2 * y) % 7 == 3 else 255)


FILES = {
    "small.png": png(5, 3, ramp),
    "wide.png": png(20, 4, ramp),
    "ever.gif": gif(6, 4, 3, True),
    "once.gif": gif(12, 8, 4, False),
}


def matrix(pick, number, file, motion, order, direction):
    duration = pick.choice([60, 200, 500])
    fade = pick.choice([0, 0, 100])
    return (
        f'<Function ID="{number}" Type="RGBMatrix" Name="{order} {direction}">'
        f'<Speed FadeIn="{fade}" FadeOut="{fade}" Duration="{duration}"/><Direction>{direction}</Direction>'
        f'<RunOrder>{order}</RunOrder><Algorithm Type="Image"><Filename>{file}</Filename><Animation>{motion}</Animation>'
        f'<Offset X="{pick.randint(-3, 3)}" Y="{pick.randint(-3, 3)}"/></Algorithm><Color Index="0">4294901760</Color>'
        "<ControlMode>RGB</ControlMode><FixtureGroup>0</FixtureGroup></Function>"
    )


target = Path(sys.argv[1])
target.mkdir(parents=True, exist_ok=True)
for name, content in FILES.items():
    (target / name).write_bytes(content)
fixtures = heads = ""
for number in range(WIDTH * HEIGHT):
    fixtures += (
        "<Fixture><Manufacturer>Generic</Manufacturer><Model>Generic RGB</Model><Mode>RGB</Mode>"
        f"<ID>{number}</ID><Name>Lamp {number}</Name><Universe>0</Universe><Address>{number * 3}</Address>"
        "<Channels>3</Channels></Fixture>"
    )
    heads += f'<Head X="{number % WIDTH}" Y="{number // WIDTH}" Fixture="{number}">0</Head>'
group = f'<FixtureGroup ID="0"><Name>Wall</Name><Size X="{WIDTH}" Y="{HEIGHT}"/>{heads}</FixtureGroup>'
for file in FILES:
    for motion in ["Static", "Horizontal", "Vertical", "Animation"]:
        pick = random.Random(file + motion)
        ways = [(order, way) for order in ["Loop", "PingPong", "SingleShot"] for way in ["Forward", "Backward"]]
        functions = "".join(matrix(pick, 1 + at, file, motion, *way) for at, way in enumerate(ways))
        show = (
            '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE Workspace>\n'
            '<Workspace xmlns="http://www.qlcplus.org/Workspace" CurrentWindow="FixtureManager"><Creator>'
            "<Name>Q Light Controller Plus</Name><Version>4.14.3</Version><Author/></Creator><Engine><InputOutputMap>"
            f'<Universe Name="Universe 1" ID="0"/></InputOutputMap>{fixtures}{group}{functions}</Engine></Workspace>\n'
        )
        (target / f"{file.replace('.', '-')}-{motion.lower()}.qxw").write_text(show, encoding="utf-8")
