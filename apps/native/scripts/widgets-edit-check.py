"""Check moving Home's widgets by hand, on macOS: hold, drag, size and end.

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
# In the 1280 x 800 window, four medium widgets are two by two, 356 by 170 each: their middles.
PLACES = [(574, 290), (946, 290), (574, 476), (946, 476)]
STEPS = [
    "wait", "wait", "shot:rest",
    # Held still, red is picked up. Dragged to the last place, the others make way at once.
    "down:574:290", "wait", "wait", "shot:held", "move:700:380", "move:946:476", "wait",
    "shot:dragged", "up:946:476", "wait", "shot:dropped",
    # Green's corner, dragged down, makes it large.
    "down:748:371", "move:748:450", "move:748:560", "wait", "shot:sizing", "up:748:560",
    "wait", "shot:sized", "observe",
    "key:escape", "wait", "shot:done",
    # At rest again, the page has its presses.
    "click:574:380", "wait", "shot:pressed",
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
    moved = ["green", "blue", "yellow", "red"]
    shows("dragged", moved)
    shows("dropped", moved)
    # Green heard none of the presses that moved and sized it, and hears the one after.
    shows("done", ["green"], [(574, 380)])
    shows("pressed", ["white"], [(574, 380)])
    # Large, green is two rows tall, with blue and yellow beside it and red in the next row.
    kept = json.loads((folder / "metadata/view.json").read_text())["widgets"]["pages"]
    kept = [(Path(page["path"]).stem, page["size"]) for page in kept]
    if kept != [("green", "large"), ("blue", "medium"), ("yellow", "medium"), ("red", "medium")]:
        raise SystemExit(f"The order and sizes kept are {kept}")
    print("Holding, making way, dropping and sizing passed. See the pictures for the rest.")


if __name__ == "__main__":
    main()
