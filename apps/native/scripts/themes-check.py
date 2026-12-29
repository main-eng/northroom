"""Check that the themes' tiles show the person's own window, on macOS.

Run after building the app. It needs a desktop session. Home with a file tree and four widgets is
drawn over a living picture and in a plain theme, by day and by night, then Settings is opened.
Under the pointer the tile of the theme in use fills with the window, which has to be the window
as it stood. Its pictures and logs stay under the printed scratch folder.

Usage: scripts/themes-check.py [app]    (a copy from snapshot-app.sh; without one it is copied)
"""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
STYLE = """<!doctype html><meta charset="utf-8"><style>
body { margin: 0; padding: 18px; background: var(--nr-background); color: var(--nr-foreground);
  font: 13px system-ui } h1 { font-size: 15px; margin: 0 0 12px }
p { margin: 0 0 9px; color: var(--nr-muted-foreground) } b { color: var(--nr-foreground) }
i { display: inline-block; width: 12px; height: 12px; border-radius: 4px; margin-right: 8px;
  border: 1.5px solid var(--nr-muted-foreground); vertical-align: -3px }
i.done { background: var(--nr-primary); border-color: var(--nr-primary) }
.bars { display: flex; align-items: end; gap: 6px; height: 120px }
.bars u { flex: 1; background: var(--nr-primary); border-radius: 4px 4px 0 0 }
.big { font-size: 44px; font-weight: 600; letter-spacing: -1px }
</style>"""
TASKS = ["Call the printer", "Send the March invoice", "Book the van", "Order more film"]
TASKS += ["Read the lease", "Reply to Sam"]
PAGES = {
    "Today": "<h1>Today</h1>"
    + "".join(f"<p><i class={'done' if at < 2 else ''}></i>{t}</p>" for at, t in enumerate(TASKS)),
    "Orders": "<h1>Orders this week</h1><div class=bars>"
    + "".join(f"<u style='height:{tall}%'></u>" for tall in (35, 52, 44, 71, 63, 88, 100))
    + "</div><p style='margin-top:12px'><b>214</b> shipped, 9 waiting</p>",
    "Clock": "<h1>Studio</h1><div class=big>10:42</div><p>Two shoots today</p>",
    "Notes": "<h1>Notes</h1>"
    + "<p>Try the wider lens for the shop window. The light is best before nine.</p>" * 3,
}
CELLS = {"Today": (0, 0, 16, 32), "Orders": (16, 0, 32, 17), "Clock": (16, 17, 14, 15)}
CELLS["Notes"] = (30, 17, 18, 15)
FOLDERS = ["Clients", "Contracts", "Films", "Invoices", "Shoots", "Website"]
FILES = ["Budget.csv", "Ideas.md", "Plan.md", "Price list.md", "To do.md"]
# Settings opens over Home from the menu at the sidebar's foot, which the tiles have to leave out.
# Then the pointer rests on the second tile, and the tiles scroll.
STEPS = ["ev:wait"] * 5 + ["ev:shot:home", "at:click:Menu", "ev:wait", "ev:shot:menu"]
STEPS += ["ev:key:down", "ev:key:return", "ev:shot:first"] + ["ev:wait"] * 2
STEPS += ["ev:shot:tiles", "ev:move:510:400", "ev:shot:over", "ev:scroll:510:400:700"]
STEPS += ["ev:shot:scrolled"]
# Where the tile of the theme in use is, less its edge, in the window's 1280 by 800 points, and the
# size it and the window are compared at: words are too small in a tile to be the same pixel for
# pixel.
TILES = {"scene": "407:318", "day": "407:318", "plain": "650:497"}
SEEN = "scale=56:35:flags=area"
# The mean difference allowed, of 255. The tile of another theme is some 25 off.
APART = 11.0


def pixels(shot, crop):
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf"]
    command += [f"scale=1280:800:flags=area,{crop},{SEEN}", "-frames:v", "1"]
    command += ["-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    return subprocess.check_output(command)


def apart(name, folder):
    """How far the tile of the theme in use is from the window as Home showed it."""
    window = pixels(folder / "shots/home.png", "crop=1236:755:22:20")
    tile = pixels(folder / "shots/over.png", f"crop=221:135:{TILES[name]}")
    return sum(abs(one - other) for one, other in zip(window, tile)) / len(window)


def run(name, appearance, app):
    folder = Path(tempfile.mkdtemp(prefix=f"nr-themes-{name}."))
    print(f"{name}: {folder}")
    for made in ("drive", "support", "metadata", "trash", "shots"):
        (folder / made).mkdir()
    drive = (folder / "drive").resolve()
    for each in FOLDERS:
        (drive / each).mkdir()
        (drive / each / "Read me.md").write_text(f"# {each}\n")
    for each in FILES:
        (drive / each).write_text("# Words\n")
    pages = []
    for title, body in PAGES.items():
        (drive / f"{title}.html").write_text(STYLE + body)
        x, y, width, height = CELLS[title]
        cells = {"x": x, "y": y, "width": width, "height": height}
        pages.append({"path": str(drive / f"{title}.html"), "cells": cells})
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
        NR_DO=",".join(STEPS),
    )
    if app:
        env["NR_APP"] = app
    subprocess.run(["sh", HERE / "native-run.sh", "13", folder / "app.log"], env=env, check=True)
    return folder


def main():
    app = sys.argv[1] if len(sys.argv) > 1 else None
    themes = {
        "scene": {"theme": "dark", "skin": "aurora-bay"},
        "day": {"theme": "light", "skin": "aurora-bay"},
        "plain": {"theme": "dark", "skin": "northroom"},
    }
    with ThreadPoolExecutor() as pool:
        folders = list(pool.map(lambda name: run(name, themes[name], app), themes))
    for name, folder in zip(themes, folders):
        off = apart(name, folder)
        if off > APART:
            raise SystemExit(f"{name}: the tile is not the window, {off:.1f} of 255 off")
        print(f"{name}: the tile is the window, {off:.1f} of 255 off", file=sys.stderr)


main()
