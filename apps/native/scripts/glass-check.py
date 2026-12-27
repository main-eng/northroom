"""Check that a theme's painting shows through the window's glass, on any system.

Starts the app twice on Home in a theme with a painting, with one widget pinned: once with the
theme's own glass, and once with clear glass whose panes touch. The painting has to show through
the title bar and through the widget, whose page is clear where it paints nothing: blurred in the
first, and with its lines in the second. Each window is left as a picture in <folder>.

Usage: scripts/glass-check.py <program> <folder>   (a new folder under a system temp folder)
"""

import json
import os
import struct
import subprocess
import sys
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
THEME = "glasshouse"
WIDGET = """<!doctype html><meta charset="utf-8"><style>body { margin: 0; padding: 18px;
color: var(--nr-foreground); font: 13px system-ui } h1 { font-size: 15px; margin: 0 }</style>
<h1>Today</h1><p>Two shoots</p>"""
# The widget has the right half of Home.
CELLS = {"x": 24, "y": 0, "width": 24, "height": 32}
LOOKS = {"frosted": {}, "clear": {"glass": {"blur": 0, "spacing": 0}}}
# How long each window is up, and how much of that is left once its picture is asked for. With no GPU
# the theme's painting and the widget's page can come many seconds after the window does.
SECONDS = int(os.environ.get("NR_START_SECONDS", "15"))
LEFT = 10
# Where nothing is written, in shares of the window: left, top, right and foot.
PLACES = {"title bar": (0.45, 0.008, 0.97, 0.042), "widget": (0.62, 0.40, 0.97, 0.90)}
# How much neighbouring pixels differ on average, of 255: 0.3 blurred and 1.6 to 1.9 clear, on a Mac.
LINES = 1.0
# How much a place's parts, side by side, differ at least: blurred glass is no flat colour.
PARTS, FLAT = 8, 4.0


def rows(path):
    """The pixels of a PNG with eight bits a channel, row by row, and how many bytes one takes."""
    data = path.read_bytes()
    at, packed, head = 8, b"", None
    while at < len(data):
        long, kind = struct.unpack(">I4s", data[at : at + 8])
        body = data[at + 8 : at + 8 + long]
        head = struct.unpack(">IIBB", body[:10]) if kind == b"IHDR" else head
        packed += body if kind == b"IDAT" else b""
        at += long + 12
    width, height, depth, colour = head
    if depth != 8 or colour not in (2, 6):
        raise SystemExit(f"{path}: not a picture this reads")
    step = 3 if colour == 2 else 4
    plain, wide = zlib.decompress(packed), width * step
    before = bytearray(wide)
    for y in range(height):
        start = y * (wide + 1)
        row = bytearray(plain[start + 1 : start + 1 + wide])
        unfilter(plain[start], row, before, step)
        yield row, step
        before = row


def unfilter(kind, row, before, step):
    if kind == 2:
        row[:] = bytes((a + b) & 255 for a, b in zip(row, before))
    elif kind in (1, 3, 4):
        for at in range(len(row)):
            left = row[at - step] if at >= step else 0
            up, corner = before[at], before[at - step] if at >= step else 0
            row[at] = (row[at] + predicted(kind, left, up, corner)) & 255


def predicted(kind, left, up, corner):
    if kind == 1:
        return left
    if kind == 3:
        return (left + up) // 2
    near = left + up - corner
    away = [abs(near - left), abs(near - up), abs(near - corner)]
    return (left, up, corner)[away.index(min(away))]


def seen(path):
    """For each place: how much neighbours in it differ, and how much its parts do."""
    picture = list(rows(path))
    found = {}
    for name, (left, top, right, foot) in PLACES.items():
        lines, tones = [], [0.0] * PARTS
        for row, step in picture[int(top * len(picture)) : int(foot * len(picture))]:
            wide = len(row) // step
            # Green, which most of a colour's light is.
            green = row[int(left * wide) * step + 1 : int(right * wide) * step + 1 : step]
            lines.append(sum(abs(a - b) for a, b in zip(green, green[1:])) / (len(green) - 1))
            part = len(green) // PARTS
            for at in range(PARTS):
                tones[at] += sum(green[at * part : (at + 1) * part]) / part
        found[name] = (sum(lines) / len(lines), (max(tones) - min(tones)) / len(lines))
    return found


def start(program, folder, changes):
    for made in ("drive", "support", "metadata", "trash", "shots"):
        (folder / made).mkdir(parents=True)
    drive = (folder / "drive").resolve()
    (drive / "Notes.md").write_text("# Notes\n", encoding="utf-8")
    (drive / "Today.html").write_text(WIDGET, encoding="utf-8")
    # As the app keeps a widget's path, which on Windows is the long form `canonicalize` gives.
    pinned = ("\\\\?\\" if os.name == "nt" else "") + str(drive / "Today.html")
    pages = [{"path": pinned, "cells": CELLS}]
    look = {"theme": "dark", "skin": THEME, "playGif": False, "changes": {THEME: changes}}
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    (folder / "metadata/settings.json").write_text(json.dumps({"appearance": look}))
    env = {name: value for name, value in os.environ.items() if not name.startswith("NR_")}
    # The shell's scripts want forward slashes on Windows too.
    env.update(
        NR_APP=program.as_posix(),
        NR_SCRATCH=folder.as_posix(),
        NR_WORKSPACE=drive.as_posix(),
        NR_SUPPORT=(folder / "support").as_posix(),
        NR_METADATA=(folder / "metadata").as_posix(),
        NR_TRASH=(folder / "trash").as_posix(),
        NR_SNAPSHOT_DIR=(folder / "shots").as_posix(),
        NR_SNAPSHOT_AFTER="120",
        # A wait is half a second.
        NR_DO=",".join(["ev:wait"] * 2 * (SECONDS - LEFT) + ["ev:shot:home"]),
    )
    script, log = (HERE / "native-run.sh").as_posix(), (folder / "app.log").as_posix()
    subprocess.run(["sh", script, str(SECONDS), log], env=env, check=True)
    shot = folder / "shots/home.png"
    if not shot.exists():
        said = (folder / "app.log").read_text(encoding="utf-8", errors="replace")
        raise SystemExit(f"glass-check: no picture of the window; the app said:\n{said}")
    return shot


def main():
    program, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    out.mkdir()
    out = out.resolve()
    wrong = []
    with ThreadPoolExecutor() as pool:
        started = {
            name: pool.submit(start, program, out / name, changes)
            for name, changes in LOOKS.items()
        }
    for name, shot in started.items():
        kept = out / f"{name}.png"
        kept.write_bytes(shot.result().read_bytes())
        for place, (lines, tones) in seen(kept).items():
            print(f"{name}: the {place} has lines of {lines:.2f} and tones over {tones:.1f}")
            if tones < FLAT:
                wrong.append(f"{name}: nothing of the painting shows through the {place}")
            elif (lines > LINES) != (name == "clear"):
                wrong.append(f"{name}: the painting is not as {name} as its glass, in the {place}")
    if wrong:
        for name in LOOKS:
            said = (out / name / "app.log").read_text(encoding="utf-8", errors="replace")
            print(f"{name}: the app said:\n{said}")
        raise SystemExit("glass-check: " + "; ".join(wrong))
    print("glass-check: the painting shows through the glass, blurred and clear")


main()
