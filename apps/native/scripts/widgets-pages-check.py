"""Check Home's pages, on macOS: swipes, dots, and a widget carried to another page.

Run after building the app. It needs FFmpeg and a desktop session. Every step is a real press or
swipe in a scratch copy of the app. Its pictures and logs stay under the printed scratch folder.

Usage: scripts/widgets-pages-check.py [app]
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
COLOURS = {"red": "#e02020", "green": "#20c020", "blue": "#2020e0"}
PAGE = "<!doctype html><style>html{{background:{colour}}}</style>"
WHOLE = {"x": 0, "y": 0, "width": 48, "height": 32}
LEFT = {**WHOLE, "width": 24}
RIGHT = {**LEFT, "x": 24}
# In the 1280 x 800 window Home is 1040 wide from x 240: the middles of its halves, the middle
# of the sidebar, and the dots of two pages and of three on the line under the message box.
HALVES = [(500, 300), (1020, 300)]
SIDEBAR = (120, 600)
LINE = 781
STEPS = [
    "wait", "wait", "shot:first",
    # Across, one swipe and its momentum turn one page. Up or down turns none.
    "swipe:760:300:0:600", "wait", "shot:second",
    "swipe:760:300:600:0", "wait", "shot:down",
    "swipe:760:300:0:-600", "wait", "shot:back",
    # Past the first page there is none.
    "swipe:760:300:0:-600", "wait", "shot:end",
    # So does what says no beginning and end, as every swipe on Linux.
    "wheel:760:300:0:40", "wait", "wait", "shot:wheeled",
    "wheel:760:300:40:0", "wait", "wait", "shot:rolled",
    "wheel:760:300:0:-40", "wait", "wait", "shot:unwheeled",
    f"click:768:{LINE}", "wait", "shot:dotted",
    f"click:752:{LINE}", "wait",
    # Green is picked up and held at Home's right side until the next page comes.
    "down:1020:300", "wait", "wait", "move:1100:300", "move:1272:300", "wait",
    "move:1020:300", "wait", "shot:carried", "up:1020:300", "wait", "key:escape", "wait",
    "shot:moved",
]


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=6:6:{x - 3}:{y - 3},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    red, green, blue = (value > 130 for value in subprocess.check_output(command)[:3])
    names = {(1, 0, 0): "red", (0, 1, 0): "green", (0, 0, 1): "blue"}
    return names.get((red, green, blue), "white" if red and green and blue else "-")


def main():
    folder = Path(tempfile.mkdtemp(prefix="nr-widgets-pages."))
    print(f"Page check files in {folder}")
    for name in ("drive", "support", "metadata", "trash", "shots"):
        (folder / name).mkdir()
    drive = (folder / "drive").resolve()
    for name, shade in COLOURS.items():
        (drive / f"{name}.html").write_text(PAGE.format(colour=shade))
    env = {k: v for k, v in os.environ.items() if not k.startswith("NR_")}
    env.update(
        NR_SCRATCH=str(folder),
        NR_WORKSPACE=str(drive),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="120",
        # A window behind others draws too seldom to see a slide to its end: pages go at once.
        NR_MOTION_AT="1000",
        NR_DO=",".join(f"ev:{step}" for step in STEPS),
    )
    if len(sys.argv) > 1:
        env["NR_APP"] = sys.argv[1]
    places = {"red": LEFT, "green": RIGHT, "blue": {**WHOLE, "page": 1}}
    pages = [{"path": str(drive / f"{n}.html"), "cells": cells} for n, cells in places.items()]
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    run = ["sh", HERE / "native-run.sh", "30", folder / "app.log"]
    subprocess.run(run, env=env, check=True)

    def shows(shot, *expected):
        seen = [colour(folder / f"shots/{shot}.png", at) for at in [*HALVES, SIDEBAR]]
        if seen != [*expected, "-"]:
            raise SystemExit(f"{shot}.png showed {seen}, expected {expected} and no page beside")

    shows("first", "red", "green")
    shows("second", "blue", "blue")
    shows("down", "blue", "blue")
    shows("back", "red", "green")
    shows("end", "red", "green")
    shows("wheeled", "blue", "blue")
    shows("rolled", "blue", "blue")
    shows("unwheeled", "red", "green")
    shows("dotted", "blue", "blue")
    shows("carried", "blue", "green")
    shows("moved", "blue", "green")
    kept = json.loads((folder / "metadata/view.json").read_text())["widgets"]["pages"]
    on = {Path(page["path"]).stem: page["cells"]["page"] for page in kept}
    if on != {"red": 0, "green": 1, "blue": 1}:
        raise SystemExit(f"The pages kept are {on}")
    print("Swiping, dots and carrying to a page passed. See the pictures for the rest.")


if __name__ == "__main__":
    main()
