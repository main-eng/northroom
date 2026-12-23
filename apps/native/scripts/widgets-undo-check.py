"""Check undo and redo of Home's widgets, on macOS: ⌘Z after one is taken off.

Run after building the app and the bridge's stand-in-agent example. It needs FFmpeg and a desktop
session. Every step is a real press or key in a scratch copy of the app. Its pictures and logs
stay under the printed scratch folder.

Usage: scripts/widgets-undo-check.py [app]
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
COLOURS = {"red": "#e02020", "green": "#20c020"}
PAGE = "<!doctype html><style>html{{background:{colour}}}</style>"
LEFT = {"x": 0, "y": 0, "width": 24, "height": 32, "page": 0}
RIGHT = {**LEFT, "x": 24}
# In the 1280 x 800 window: the middles of Home's halves, the − of the right one, the house, and
# the tree's row of the note (rows are 30 apart from y 61).
HALVES = [(500, 300), (1020, 300)]
MINUS = "click:768:54"
HOUSE = "click:151:21"
NOTE = "click:100:61"
UNDO, REDO = "key:z:cmd", "key:z:cmd+shift"
EDIT = ["down:500:300", "wait", "wait", "up:500:300"]
# The last row of a widget's menu takes it off.
BY_MENU = ["rclick:1020:300", "wait", "key:up", "key:return", "wait"]
# Each run has an app of its own: its steps, and whether the right widget shows in each picture.
RUNS = {
    # Taken off while they are edited, and undone with the keys still there and once it has ended.
    "edited": (
        [UNDO, "wait", "shot:nothing", *EDIT, MINUS, "wait", "shot:off", UNDO, "wait", "shot:back"]
        + [REDO, "wait", "shot:again", UNDO, "wait", MINUS, "wait", "key:escape", "wait"]
        + ["shot:ended", UNDO, "wait", "shot:after"],
        {"nothing": True, "off": False, "back": True, "again": False, "ended": False}
        | {"after": True},
    ),
    # The tree's last change was to a file: ⌘Z on Home leaves that alone.
    "files": (
        [NOTE, "wait", "key:d:cmd", "wait", HOUSE, "wait", *BY_MENU, "shot:off", UNDO, "wait"]
        + ["shot:back"],
        {"off": False, "back": True},
    ),
    # The message box takes its own typing back first.
    "typed": (
        [*BY_MENU, "click:700:746", "text:hi", "wait", "shot:off", UNDO, "wait", "shot:typing"]
        + [UNDO, "wait", "shot:back"],
        {"off": False, "typing": False, "back": True},
    ),
}


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=6:6:{x - 3}:{y - 3},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    red, green, blue = (value > 130 for value in subprocess.check_output(command)[:3])
    return {(1, 0, 0): "red", (0, 1, 0): "green"}.get((red, green, blue), "-")


def start(folder, app, steps):
    """Starts the app in `folder` on `steps`, with red and green filling Home."""
    # Home has its message box once there is an agent to start.
    spec = importlib.util.spec_from_file_location("providers", HERE / "provider-check.py")
    providers = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(providers)
    providers.prepare(folder, "claude", "claude-acp")
    drive = (folder / "drive").resolve()
    (drive / "A note.md").write_text("# A note\n")
    pages = []
    for (name, shade), cells in zip(COLOURS.items(), (LEFT, RIGHT)):
        (drive / f"{name}.html").write_text(PAGE.format(colour=shade))
        pages.append({"path": str(drive / f"{name}.html"), "cells": cells})
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    env = {k: v for k, v in os.environ.items() if not k.startswith("NR_")}
    env.update(
        HOME=str(folder / "home"),
        SHELL=str(folder / "home/bin/bash"),
        NR_APP=app,
        NR_SCRATCH=str(folder),
        NR_WORKSPACE=str(drive),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="120",
        NR_MOTION_AT="1000",
        NR_DO=",".join(f"ev:{step}" for step in ["wait", "wait", *steps]),
    )
    run = ["sh", HERE / "native-run.sh", "25", folder / "app.log"]
    return subprocess.Popen(run, env=env)


def main():
    root = Path(tempfile.mkdtemp(prefix="nr-widgets-undo."))
    print(f"Undo check files in {root}")
    if len(sys.argv) > 1:
        app = sys.argv[1]
    else:
        copy = ["sh", HERE / "snapshot-app.sh", root / "app-snapshot"]
        app = subprocess.check_output(copy, text=True).strip()
    started = [start(root / name, app, steps) for name, (steps, _) in RUNS.items()]
    if any([run.wait() for run in started]):
        raise SystemExit("A run did not start")
    for name, (_, expected) in RUNS.items():
        for shot, shown in expected.items():
            seen = [colour(root / name / f"shots/{shot}.png", at) for at in HALVES]
            if seen != ["red", "green" if shown else "-"]:
                raise SystemExit(f"{name}/{shot}.png showed {seen}, expected green: {shown}")
        kept = json.loads((root / name / "metadata/view.json").read_text())["widgets"]["pages"]
        if [page["cells"] for page in kept] != [LEFT, RIGHT]:
            raise SystemExit(f"{name}: the places kept are {kept}")
    if not (root / "files/drive/A note 2.md").is_file():
        raise SystemExit("⌘Z on Home took back what was done to a file")
    print("⌘Z puts back a widget taken off by its − or its menu, and leaves files and typing be.")


if __name__ == "__main__":
    main()
