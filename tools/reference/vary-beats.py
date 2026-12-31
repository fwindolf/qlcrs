#!/usr/bin/env python3
"""Copies projects that count beats, with other tempos and speeds.

    vary-beats.py <folder with .qxw files> <new folder>

Real projects mostly use whole beats. The copies also cover steps that are shorter than a beat or
end between beats, and fades that last longer than their step.
"""
import re
import sys
from pathlib import Path

# BPM, duration, fade in, fade out. Speeds are in thousandths of a beat.
VARIANTS = [
    (97, 250, 0, 0),
    (133, 500, 500, 250),
    (61, 750, 125, 1000),
    (174, 1500, 0, 500),
    (120, 2000, 3000, 0),
    (200, 125, 0, 0),
]

source, target = map(Path, sys.argv[1:])
target.mkdir(parents=True, exist_ok=True)
for path in sorted(source.glob("*.qxw")):
    show = path.read_text(encoding="utf-8", errors="replace")
    if "<Tempo>Beats" not in show:
        continue
    for bpm, duration, fade_in, fade_out in VARIANTS:
        speed = f'<Tempo>Beats</Tempo><Speed FadeIn="{fade_in}" FadeOut="{fade_out}" Duration="{duration}"/>'

        def vary(function):
            text = function[0]
            if re.search('Type="(EFX|Collection)"', text):
                return text
            text = re.sub(r"<Tempo>\w+</Tempo>", "", text)
            return re.sub(r"<Speed [^>]*/>", speed, text, count=1)

        new = re.sub(r"<Function .*?</Function>", vary, show, flags=re.S)
        beat = f'<BeatGenerator BeatType="Internal" BPM="{bpm}"/>'
        new = re.sub(r"<BeatGenerator [^>]*>", beat, new)
        (target / f"{path.stem}-{bpm}.qxw").write_text(new, encoding="utf-8")
