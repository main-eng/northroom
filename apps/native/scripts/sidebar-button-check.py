"""Check the title bar's sidebar button in the real window, on macOS or Linux.

A press puts the sidebar away and another in the same place brings it back, as its key does. While
it is away the button has a dot when a session no tab in front shows needs the person, here a program
in a shell that asks for a password. In Settings a press does nothing.

Usage: sidebar-button-check.py [app]    (a copy from snapshot-app.sh; without one the build is
copied). It needs FFmpeg.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
# Points of the 1280 x 800 window.
PRESS = "ev:click:99:21,ev:wait"
HOUSE = "ev:click:177:21,ev:wait"
# Where the dot is, at the corner of the button's glyph.
DOT = (98, 20, 14, 14)
ASK = "sh -c 'stty -echo; read secret'"
STEPS = [
    ("at first", "ev:wait,ev:wait,ev:shot:first", True, False),
    ("pressed", f"{PRESS},ev:shot:away", False, False),
    ("pressed again", f"{PRESS},ev:shot:back", True, False),
    ("by its key", "ev:key:s:cmd+alt,ev:wait", False, None),
    ("in Settings", f"settings,ev:wait,{PRESS},ev:shot:settings,ev:key:w:cmd,ev:wait", False, False),
    (
        "asked in the tab in front",
        "new:terminal,ev:wait,ev:wait,termfocus,termpaste,ev:key:return,ev:wait,ev:wait,ev:wait,ev:shot:front",
        False,
        False,
    ),
    ("asked out of sight", f"{HOUSE},ev:wait,ev:shot:asked", False, True),
    ("shown again", f"{PRESS},ev:wait,ev:shot:shown", True, False),
]


def has_colour(shot):
    """Whether the dot's place holds a colour: the rest of the bar is grey."""
    x, y, width, height = DOT
    crop = f"scale=1280:800,crop={width}:{height}:{x}:{y}"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]
    pixels = subprocess.run(command, check=True, capture_output=True).stdout
    return any(max(pixels[at : at + 3]) - min(pixels[at : at + 3]) > 60 for at in range(0, len(pixels), 3))


def main():
    folder = Path(tempfile.mkdtemp(prefix="nr-sidebar."))
    places = {"SUPPORT": "support", "METADATA": "metadata", "TRASH": "trash", "WORKSPACE": "drive"}
    for name in [*places.values(), "shots", "home"]:
        (folder / name).mkdir()
    (folder / "drive/Plan.md").write_text("# Plan\n")
    env = {name: value for name, value in os.environ.items() if not name.startswith("NR_")}
    env.update({f"NR_{name}": str(folder / place) for name, place in places.items()})
    env.update(
        HOME=str(folder / "home"),
        SHELL="/bin/sh",
        HISTFILE="/dev/null",
        NR_SCRATCH=str(folder),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="120",
        NR_TERM_PASTE=ASK,
        NR_DO=",".join(f"{steps},ev:observe" for _, steps, _, _ in STEPS),
    )
    if len(sys.argv) > 1:
        env["NR_APP"] = sys.argv[1]
    log = folder / "app.log"
    print(f"Sidebar button check files in {folder}", flush=True)
    subprocess.run(["sh", HERE / "native-run.sh", "25", log], env=env, check=True)
    lines = [line.split("\t", 1)[1] for line in log.read_text().splitlines() if line.startswith("observe\t")]
    if len(lines) != len(STEPS):
        raise SystemExit(f"{len(lines)} of {len(STEPS)} steps ran; see {log}")
    for (name, steps, sidebar, dot), line in zip(STEPS, lines):
        if json.loads(line)["sidebar"] != sidebar:
            raise SystemExit(f"{name}: the sidebar is {'away' if sidebar else 'shown'}")
        if dot is None:
            continue
        shot = folder / f"shots/{steps.split('ev:shot:')[1].split(',')[0]}.png"
        if has_colour(shot) != dot:
            raise SystemExit(f"{name}: {'no dot' if dot else 'a dot'} on the button; see {shot}")
    print("The button hides and shows the sidebar, and has a dot for a session out of sight that asks.")


main()
