#!/usr/bin/env python3
"""Puts everything for Windows into one folder that needs no installation: package.py <built programs> <QLC+> <folder>

<QLC+> is a copy of its source code, which has the fixtures. The list of licences needs `cargo about`.
"""

import json
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
# For developers.
LEFT_OUT = {"qlcrs-compare"}
# The folders of QLC+ that QLCrs reads, with their names on Windows.
RESOURCES = {
    "fixtures": ("Fixtures", "*.qxf"),
    "gobos": ("Gobos", "*.*"),
    "inputprofiles": ("InputProfiles", "*.qxi"),
    "miditemplates": ("MidiTemplates", "*.qxm"),
    "modifierstemplates": ("ModifiersTemplates", "*.qxmt"),
    "rgbscripts": ("RGBScripts", "*.js"),
}
# What builds QLC+ lies between its pictures.
NO_PICTURE = {"CMakeLists.txt", "gobos.pro"}


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout


def programs():
    packages = json.loads(run("cargo", "metadata", "--format-version=1", "--no-deps", "--locked"))["packages"]
    targets = [target for package in packages if package["name"] not in LEFT_OUT for target in package["targets"]]
    return sorted(
        target["name"] for target in targets if "bin" in target["kind"] and target["name"].startswith("qlcrs")
    )


def main():
    built, qlc, folder = map(Path, sys.argv[1:])
    # The cache of CI can bring back an old one.
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    for name in programs():
        shutil.copy(built / f"{name}.exe", folder)

    for source, (name, pattern) in RESOURCES.items():
        source = qlc / "resources" / source
        files = [file for file in source.rglob(pattern) if file.is_file() and file.name not in NO_PICTURE]
        assert files, f"{source} is empty"
        for file in files:
            copy = folder / "resources" / name / file.relative_to(source)
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(file, copy)

    licences = folder / "licences"
    licences.mkdir()
    rust = Path(run("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    for file, name in [
        (ROOT / "LICENSE", "QLCrs.txt"),
        (qlc / "COPYING", "QLC+.txt"),
        (ROOT / "design/fonts/OFL.txt", "Atkinson Hyperlegible Next.txt"),
        (ROOT / "design/LICENSE-LUCIDE", "Lucide.txt"),
        (rust / "COPYRIGHT-library.html", "Rust.html"),
    ]:
        shutil.copy(file, licences / name)
    about = ["cargo", "about", "generate", "--locked", "--workspace", "-c", str(HERE / "about.toml")]
    run(*about, "-o", str(licences.resolve() / "Libraries.txt"), str(HERE / "libraries.hbs"))

    version = run("git", "log", "-1", "--format=%h, %cs").strip()
    for name in ("LIESMICH.txt", "README.txt"):
        text = (HERE / name).read_text(encoding="utf-8").replace("@VERSION@", version)
        # The editor of older versions of Windows needs both.
        (folder / name).write_text(text, encoding="utf-8-sig", newline="\r\n")
    shutil.copy(HERE / "QLCrs with log.cmd", folder)


main()
