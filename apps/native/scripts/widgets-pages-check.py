"""Check Home's pages, on macOS: swipes, pulls, arrow keys, dots, and a widget carried to another.

Run after building the app. It needs FFmpeg and a desktop session. Every step is a real press or
swipe in a scratch copy of the app. Its pictures and logs stay under the printed scratch folder.

Usage: scripts/widgets-pages-check.py [app]
"""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
COLOURS = {"red": "#e02020", "green": "#20c020", "blue": "#2020e0"}
PAGE = "<!doctype html><style>html{{background:{colour}}}</style>"
WHOLE = {"x": 0, "y": 0, "width": 48, "height": 32}
LEFT = {**WHOLE, "width": 24}
RIGHT = {**LEFT, "x": 24}
# In the 1280 x 800 window Home is 1040 wide from x 240: the middles of its halves, the middle
# of the sidebar, and the dots of two pages under the message box. Between the halves is Home itself,
# and so is what is left beside the message box.
HALVES = [(500, 300), (1020, 300)]
SIDEBAR = (120, 600)
LINE = 792
BETWEEN = "760:300"
BESIDE = "320:762"
BOX = "700:750"
SWIPES = [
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
PULLS = [
    "wait", "wait",
    # Home itself is pulled across, from between two widgets or beside the message box, far or with a
    # flick. Pulled down first, or only pressed, it turns no page, and a widget keeps its own drags.
    f"drag:{BETWEEN}:300:320", "wait", "shot:pulled",
    f"drag:{BESIDE}:900:500", "wait", "shot:unpulled",
    f"drag:{BETWEEN}:700:300", "wait", "shot:flicked", f"drag:{BESIDE}:380:762", "wait",
    f"drag:{BETWEEN}:740:600", "wait", "shot:pulled-down",
    f"click:{BETWEEN}", "wait", "shot:clicked",
    "drag:500:300:250:300", "wait", "shot:dragged",
    # The widget pressed last has the arrows, until Home itself is pressed. There is no page after
    # the last.
    "key:right", "wait", "shot:widget-key",
    f"click:{BETWEEN}", "key:right", "wait", "shot:key",
    "key:right", "wait", "shot:key-end", "key:left", "wait", "shot:key-back",
    # The message box has them for the words in it, and leaves them to Home when it has none.
    f"click:{BOX}", "key:right", "wait", "shot:box-empty", "key:left", "wait",
    "text:ab", "key:left", "key:right", "wait", "shot:box-typed",
    "key:delete", "key:delete", "key:right", "wait", "shot:box-emptied",
    # Home held down begins editing, where an empty page follows the last. Letting go of that hold
    # ends nothing, and Home is pulled there too: not far enough and at rest, it goes back.
    f"down:{BESIDE}", "wait", "wait", f"up:{BESIDE}", "wait", "shot:edited",
    "down:1200:762", "move:1180:762", "move:900:762", "wait", "up:900:762", "wait", "shot:edited-back",
    "drag:1200:762:700:762", "wait", "shot:edited-empty", "key:left", "wait", "shot:edited-key",
    "key:right", "wait",
    # A press on it that goes nowhere ends the editing, which takes the empty page away.
    f"click:{BESIDE}", "wait", "shot:ended",
]


# A drag over the words in the message box selects them, a press held there is not held on Home,
# where it would begin the editing and give the keys to the widgets, and the sidebar's edge is
# dragged from its right-hand part too: none of them is a pull.
BESIDES = [
    "wait", "wait", f"click:{BOX}", "text:hello there", "drag:760:750:560:750", "wait", "shot:selected",
    f"down:{BOX}", "wait", "wait", f"up:{BOX}", "wait", "key:right", "wait", "shot:held",
    "down:241:400", "move:230:400", "move:200:400", "wait", "shot:narrowed", "up:200:400",
    "wait", "shot:narrow",
]
NARROWED = (215, 300)


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=6:6:{x - 3}:{y - 3},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    red, green, blue = (value > 130 for value in subprocess.check_output(command)[:3])
    names = {(1, 0, 0): "red", (0, 1, 0): "green", (0, 0, 1): "blue"}
    return names.get((red, green, blue), "white" if red and green and blue else "-")


def run(name, steps, seconds):
    """Does `steps` in a scratch copy of the app of its own, and gives its folder."""
    folder = Path(tempfile.mkdtemp(prefix=f"nr-widgets-{name}."))
    print(f"Page check files of {name} in {folder}")
    for part in ("drive", "support", "metadata", "trash", "shots"):
        (folder / part).mkdir()
    drive = (folder / "drive").resolve()
    for page, shade in COLOURS.items():
        (drive / f"{page}.html").write_text(PAGE.format(colour=shade))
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
        NR_DO=",".join(f"ev:{step}" for step in steps),
    )
    if len(sys.argv) > 1:
        env["NR_APP"] = sys.argv[1]
    places = {"red": LEFT, "green": RIGHT, "blue": {**WHOLE, "page": 1}}
    pages = [{"path": str(drive / f"{n}.html"), "cells": cells} for n, cells in places.items()]
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    command = ["sh", HERE / "native-run.sh", str(seconds), folder / "app.log"]
    subprocess.run(command, env=env, check=True)
    return folder


def expect(folder, shots):
    """Fails where a picture shows other colours on Home's halves, or any over the sidebar."""
    for shot, expected in shots.items():
        seen = [colour(folder / f"shots/{shot}.png", at) for at in [*HALVES, SIDEBAR]]
        if seen != [*expected, "-"]:
            raise SystemExit(f"{shot}.png showed {seen}, expected {expected} and no page beside")


def main():
    first, second, both, empty = ["red", "green"], ["blue"] * 2, ["blue", "green"], ["-"] * 2
    with ThreadPoolExecutor() as runs:
        swiped = runs.submit(run, "swipes", SWIPES, 32)
        pulled = runs.submit(run, "pulls", PULLS, 56)
        beside = runs.submit(run, "besides", BESIDES, 24)
        swiped, pulled, beside = swiped.result(), pulled.result(), beside.result()
    expect(swiped, {
        "first": first, "second": second, "down": second, "back": first, "end": first,
        "wheeled": second, "rolled": second, "unwheeled": first, "dotted": second,
        "carried": both, "moved": both,
    })
    kept = json.loads((swiped / "metadata/view.json").read_text())["widgets"]["pages"]
    on = {Path(page["path"]).stem: page["cells"]["page"] for page in kept}
    if on != {"red": 0, "green": 1, "blue": 1}:
        raise SystemExit(f"The pages kept are {on}")
    expect(pulled, {
        "pulled": second, "unpulled": first, "flicked": second, "pulled-down": first,
        "clicked": first, "dragged": first, "widget-key": first, "key": second, "key-end": second,
        "key-back": first, "box-empty": second, "box-typed": first, "box-emptied": second,
        "edited": second, "edited-back": second, "edited-empty": empty, "edited-key": second,
        "ended": second,
    })
    expect(beside, {"selected": first, "held": first, "narrowed": first, "narrow": first})
    if colour(beside / "shots/narrowed.png", NARROWED) != "red":
        raise SystemExit("The sidebar did not follow the drag of its edge")
    print("Swipes, pulls, arrow keys, dots and carrying to a page passed. See the pictures too.")


if __name__ == "__main__":
    main()
