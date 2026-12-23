"""Check moving Home's widgets by hand, on macOS: hold, drag, size, space and end.

Run after building the app. It needs FFmpeg and a desktop session. Every step is a real press in
a scratch copy of the app. Its pictures and logs stay under the printed scratch folder.

Usage: scripts/widgets-edit-check.py [app]
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
COLOURS = {"red": "#e02020", "green": "#20c020", "blue": "#2020e0", "yellow": "#e0e020"}
# A press the page hears turns it white. One that picked the widget up must not.
PAGE = """<!doctype html><style>html,body{{margin:0;height:100%;background:{colour}}}</style>
<script>addEventListener('click', () => {{ document.body.style.background = 'white' }})</script>"""
# In the 1280 x 800 window, four pins kept before widgets had places are two by two and fill
# Home, 496 by 317 each: their middles.
PLACES = [(504, 216), (1016, 216), (504, 549), (1016, 549)]
STEPS = [
    "wait", "wait", "shot:rest",
    # Held still, red is picked up. Dragged over the last one, they change places at once.
    "down:504:216", "wait", "wait", "shot:held", "move:700:380", "move:1016:549", "wait",
    "shot:dragged", "up:1016:549", "wait", "shot:dropped",
    # Yellow's corner, dragged down five rows, takes them from blue under it.
    "down:748:371", "move:748:420", "move:748:475", "wait", "shot:sizing", "up:748:475",
    "wait", "shot:sized",
    # Two presses on the bar's + give 8 points more between them, and its tick ends it.
    "click:1030:746", "click:1030:746", "wait", "shot:spaced", "click:1086:746", "wait",
    "shot:done",
    # At rest again, the page has its presses.
    "click:504:300", "wait", "shot:pressed",
]


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=6:6:{x - 3}:{y - 3},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    red, green, blue = (value > 130 for value in subprocess.check_output(command)[:3])
    names = {(1, 0, 0): "red", (0, 1, 0): "green", (0, 0, 1): "blue", (1, 1, 0): "yellow"}
    return names.get((red, green, blue), "white" if red and green and blue else "-")


def main():
    folder = Path(tempfile.mkdtemp(prefix="nr-widgets-edit."))
    print(f"Widget check files in {folder}")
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
        NR_DO=",".join(f"ev:{step}" for step in STEPS),
    )
    if len(sys.argv) > 1:
        env["NR_APP"] = sys.argv[1]
    pages = [{"path": str(drive / f"{name}.html"), "size": "medium"} for name in COLOURS]
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    run = ["sh", HERE / "native-run.sh", "34", folder / "app.log"]
    subprocess.run(run, env=env, check=True)

    def shows(shot, expected, places=PLACES):
        seen = [colour(folder / f"shots/{shot}.png", place) for place in places]
        if seen != expected:
            raise SystemExit(f"{shot}.png showed {seen}, expected {expected}")

    shows("rest", ["red", "green", "blue", "yellow"])
    shows("held", ["red", "green", "blue", "yellow"])
    moved = ["yellow", "green", "blue", "red"]
    shows("dragged", moved)
    shows("dropped", moved)
    # Yellow heard none of the presses that moved and sized it, and hears the one after.
    shows("done", ["yellow", "blue"], [(504, 440), (504, 600)])
    shows("pressed", ["white"], [(504, 440)])
    # Just inside green's left edge, which the wider space then has.
    shows("sized", ["green"], [(771, 200)])
    shows("spaced", ["-"], [(768, 200)])
    widgets = json.loads((folder / "metadata/view.json").read_text())["widgets"]
    kept = {Path(page["path"]).stem: tuple(page["cells"].values()) for page in widgets["pages"]}
    places = {"red": (24, 16, 24, 16), "green": (24, 0, 24, 16)}
    places |= {"blue": (0, 21, 24, 11), "yellow": (0, 0, 24, 21)}
    if kept != places or widgets["space"] != 24:
        raise SystemExit(f"The places and space kept are {kept}, {widgets['space']}")
    print("Holding, making way, dropping, sizing and spacing passed. See the pictures for the rest.")


if __name__ == "__main__":
    main()
