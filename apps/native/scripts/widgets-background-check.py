"""Check what widgets stand on, on macOS: the theme's ground, glass, solid, none and one's own.

Run after building the app. It needs FFmpeg and a desktop session. The same page, which paints
itself red, is pinned with each background, in a plain theme and then over a living picture. Its
pictures and logs stay under the printed scratch folder.

Usage: scripts/widgets-background-check.py [app]
"""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
PAGE = """<!doctype html><style>
html, body { height: 100% } body { margin: 0; background: #e02020; font: 600 22px system-ui }
p { margin: 0; padding: 20px; color: var(--nr-foreground) }
</style><p>NAME</p>"""
SHADE = """<svg xmlns="http://www.w3.org/2000/svg">
<rect width="100%" height="100%" fill="#20c020"/></svg>"""
BACKGROUNDS = {
    "theme": None,
    "glass": "glass",
    "solid": "solid",
    "none": "none",
    "own": "linear-gradient(#2020e0, #2020e0)",
    "picture": "url('shade.svg')",
}
# Home is 1040 wide from x 240 in the 1280 x 800 window. Three across, two down: low in each,
# clear of its words. Then Home's own ground, in the spaces between two.
SPOTS = {
    name: (240 + 173 + 347 * (at % 3), 300 + 370 * (at // 3)) for at, name in enumerate(BACKGROUNDS)
}
HOME = [(588, 120), (932, 340), (588, 640)]
# Then the first one's menu is opened, its Background pointed at and None chosen.
STEPS = ["wait"] * 4 + ["shot:shown", "rclick:420:200", "wait", "move:480:269", "wait", "wait"]
STEPS += ["shot:menu", "observe", "click:604:352", "wait", "wait", "shot:chosen"]
# While they are edited, one with no background shows its size.
STEPS += ["rclick:420:200", "wait", "click:480:243", "wait", "wait", "shot:edited"]


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=6:6:{x - 3}:{y - 3},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    return tuple(subprocess.check_output(command)[:3])


def named(shade):
    red, green, blue = (value > 130 for value in shade)
    return {(1, 0, 0): "red", (0, 1, 0): "green", (0, 0, 1): "blue"}.get((red, green, blue), "-")


def run(theme, appearance, app):
    folder = Path(tempfile.mkdtemp(prefix=f"nr-widgets-ground-{theme}."))
    print(f"Background check files in {folder}")
    for name in ("drive", "support", "metadata", "trash", "shots"):
        (folder / name).mkdir()
    drive = (folder / "drive").resolve()
    (drive / "shade.svg").write_text(SHADE)
    pages = []
    for at, (name, background) in enumerate(BACKGROUNDS.items()):
        (drive / f"{name}.html").write_text(PAGE.replace("NAME", name))
        cells = {"x": 16 * (at % 3), "y": 16 * (at // 3), "width": 16, "height": 16}
        page = {"path": str(drive / f"{name}.html"), "cells": cells}
        pages.append(page if background is None else {**page, "background": background})
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    (folder / "metadata/settings.json").write_text(json.dumps({"appearance": appearance}))
    env = {k: v for k, v in os.environ.items() if not k.startswith("NR_")}
    env.update(
        NR_SCRATCH=str(folder),
        NR_WORKSPACE=str(drive),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="120",
        NR_MOTION_AT="1000",
        NR_DO=",".join(f"ev:{step}" for step in STEPS),
    )
    if app:
        env["NR_APP"] = app
    subprocess.run(["sh", HERE / "native-run.sh", "18", folder / "app.log"], env=env, check=True)
    return folder


def main():
    app = sys.argv[1] if len(sys.argv) > 1 else None
    themes = {
        "plain": {"theme": "dark", "skin": "northroom"},
        "scene": {"theme": "dark", "skin": "aurora-bay"},
    }
    with ThreadPoolExecutor() as pool:
        ran = pool.map(lambda theme: run(theme, themes[theme], app), themes)
    for theme, folder in zip(themes, ran):
        shot = folder / "shots/shown.png"
        shades = {name: colour(shot, at) for name, at in SPOTS.items()}
        print(theme, shades)
        # A plain theme's Home is one colour and a picture's is not: the skin was put on.
        home = [colour(shot, at) for at in HOME]
        spread = max(abs(a - b) for one in home for a, b in zip(one, home[0]))
        if (spread > 12) != (theme == "scene"):
            raise SystemExit(f"{theme}: Home itself is {home}")
        seen = {name: named(shade) for name, shade in shades.items()}
        # Only the theme's leaves the page its own red.
        expected = {"theme": "red", "glass": "-", "solid": "-", "none": "-"}
        if seen != {**expected, "own": "blue", "picture": "green"}:
            raise SystemExit(f"{theme}: the widgets stand on {seen}")
        chosen = named(colour(folder / "shots/chosen.png", SPOTS["theme"]))
        kept = json.loads((folder / "metadata/view.json").read_text())["widgets"]["pages"][0]
        if chosen != "-" or kept.get("background") != "none":
            raise SystemExit(f"{theme}: None was chosen, but it is {chosen} and kept as {kept}")
    print("Every background is as it was asked, and one chosen from the menu is kept.")


if __name__ == "__main__":
    main()
