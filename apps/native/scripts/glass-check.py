"""Check that a theme's painting shows through the window's glass, on any system.

Starts the app twice on Home in a theme with a painting, with one widget pinned: once with the
theme's own glass, and once with clear glass whose panes touch. The painting has to show through
the title bar and through the widget, whose page is clear where it paints nothing: blurred in the
first, and with its lines in the second. Then the model's menu is opened from the start box: the
slider in it has to have its white handle, which the graphics card draws as it does the light and
the shapes round it. Each window is left as a picture in <folder>, and the first with its menu.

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
# What an agent said in a conversation before this one, so the start box names its model.
MODEL = ("model", ["A model with a long name", "Another"])
EFFORT = ("thought_level", ["Low", "Medium", "High", "Xhigh"])
# The model's name, in points of the window: it is under this with a microphone beside it or none.
NAME = "1050:762"
# Where the slider is, and the least of it that is white: the handle is a fiftieth of it.
SLIDER, HANDLE = (0.60, 0.80, 0.90, 0.92), 0.012
# How many seconds each window has before its picture is asked for, and how many it has in all. With
# no GPU the theme's painting and the widget's page can come many seconds after the window does, and
# each step takes long. It is ended once it has said its menus, the last thing asked of it.
SECONDS = int(os.environ.get("NR_START_SECONDS", "15")) - 10
AT_MOST, LAST = 150, ("menubar", "^Northroom: ")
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


def white(path):
    """How much of the slider's place is white."""
    left, top, right, foot = SLIDER
    picture = list(rows(path))
    found = every = 0
    for row, step in picture[int(top * len(picture)) : int(foot * len(picture))]:
        wide = len(row) // step
        for at in range(int(left * wide) * step, int(right * wide) * step, step):
            found += min(row[at : at + 3]) > 250
            every += 1
    return found / every


def known():
    options = [
        {
            "id": kind,
            "name": kind,
            "category": kind,
            "type": "select",
            "currentValue": values[0],
            "options": [{"value": value, "name": value} for value in values],
        }
        for kind, values in (MODEL, EFFORT)
    ]
    options[1]["currentValue"] = "High"
    return {"opens": {"configOptions": options}, "picked": {}, "commands": []}


def start(program, folder, changes):
    for made in ("drive", "support", "metadata", "trash", "shots"):
        (folder / made).mkdir(parents=True)
    drive = (folder / "drive").resolve()
    (drive / "Notes.md").write_text("# Notes\n", encoding="utf-8")
    (drive / "Today.html").write_text(WIDGET, encoding="utf-8")
    # As the app keeps a widget's path, which on Windows is the long form `canonicalize` gives.
    pinned = ("\\\\?\\" if os.name == "nt" else "") + str(drive / "Today.html")
    pages = [{"path": pinned, "cells": CELLS}]
    (folder / "support/agents/next").mkdir(parents=True)
    (folder / "support/agents/next/claude-acp.json").write_text(json.dumps(known()))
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
        NR_DO=",".join(
            ["ev:wait"] * 2 * SECONDS
            + ["ev:shot:home", f"ev:click:{NAME}", "ev:wait", "ev:wait", "ev:shot:menu", LAST[0]]
        ),
        NR_UNTIL=LAST[1],
        # When a step is not done in time, which one took how long.
        NR_STEPS_TIMED="1",
    )
    script, log = (HERE / "native-run.sh").as_posix(), (folder / "app.log").as_posix()
    subprocess.run(["sh", script, str(AT_MOST), log], env=env, check=True)
    shots = [folder / f"shots/{shot}.png" for shot in ("home", "menu")]
    missing = [shot.stem for shot in shots if not shot.exists()]
    if missing:
        said = (folder / "app.log").read_text(encoding="utf-8", errors="replace")
        none = " and ".join(missing)
        raise SystemExit(f"glass-check: {folder.name}: no picture of the {none}; the app said:\n{said}")
    return shots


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
    opened = out / "menu.png"
    opened.write_bytes(started["frosted"].result()[1].read_bytes())
    handle = white(opened)
    print(f"menu: {handle:.3f} of the slider's place is its handle")
    if handle < HANDLE:
        wrong.append("the slider in the model's menu has no handle")
    for name, shots in started.items():
        kept = out / f"{name}.png"
        kept.write_bytes(shots.result()[0].read_bytes())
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
