#!/bin/sh
# Run on the default 1280 × 800 desktop window, like html-check.sh.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/nr-widgets.XXXXXXXX")
export NR_SCRATCH="$scratch" NR_WORKSPACE="$scratch/drive" NR_SNAPSHOT_DIR="$scratch/shots"
export NR_SUPPORT="$scratch/support" NR_METADATA="$scratch/metadata" NR_TRASH="$scratch/trash"
mkdir "$NR_WORKSPACE" "$NR_SNAPSHOT_DIR" "$NR_SUPPORT" "$NR_METADATA" "$NR_TRASH"
export NR_APP=${1:-} NR_SNAPSHOT_AFTER=120
for colour in blue red; do
    printf '<!doctype html><style>body{background:%s}</style>' "$colour" > "$NR_WORKSPACE/$colour.html"
done
# Only a widget gets the compact layout selector and the skin colours.
cat > "$NR_WORKSPACE/green.html" <<'HTML'
<!doctype html>
<style>
body { margin: 0; background: red }
header { height: 24px; background: blue }
:root[data-nr-widget] body { background: color-mix(in srgb, green 100%, var(--nr-foreground)) }
</style>
<header>My own heading</header>
<script>
document.querySelector('header').addEventListener('click', () => { document.body.style.background = 'blue' })
</script>
HTML
echo "Widget check files in $scratch"
# Pin green and red from the second and third rows, with nothing open: pinning opens no tab. Widen the stack by 80 points and Option-drag to exchange the two pages.
export NR_DO='ev:wait,ev:wait,ev:rclick:80:91,ev:observe,ev:click:146:159,ev:rclick:80:121,ev:click:146:189,ev:wait,ev:wait,ev:move:1190:51,ev:shot:pinned,ev:down:960:210,ev:move:880:210,ev:up:880:210,ev:down:1080:150:alt,ev:move:970:650:alt,ev:up:970:650,ev:move:1190:431,ev:wait,ev:shot:swapped,ev:observe'
# Click the page’s own header to turn it blue. Hide the widgets while that page has the keys.
# Showing the stack again should preserve both the live state and the column width.
NR_DO="$NR_DO,ev:click:1190:431,ev:wait,ev:key:b:cmd+alt,ev:wait,menubar,ev:shot:hidden,ev:key:b:cmd+alt,ev:wait,ev:shot:shown"
# A plain drag starting inside the red page must leave it in place. The divider
# still resizes both pages. Open red from the widget menu: it has the whole tab, with no widget
# beside it. Close it and the widgets are back as they were. Then remove red's pin.
NR_DO="$NR_DO,ev:down:1020:168,ev:move:1020:540,ev:up:1020:540,ev:down:1020:421,ev:move:1020:360,ev:up:1020:360,ev:wait,ev:shot:divided"
NR_DO="$NR_DO,ev:rclick:935:124,ev:observe,ev:click:1000:140,ev:wait,ev:wait,ev:shot:opened,ev:observe,ev:key:w:cmd,ev:wait,ev:wait,ev:shot:back,ev:rclick:935:124,ev:click:1000:225,ev:wait,ev:shot:removed,ev:observe"
"$here/native-run.sh" 42 "$scratch/app.log"
python3 - "$scratch" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

folder = Path(sys.argv[1])
log = (folder / "app.log").read_text()
states = [json.loads(line.split("\t", 1)[1]) for line in log.splitlines() if line.startswith("observe\t")]
if len(states) != 5 or "Pin as Widget" not in states[0]["menus"][0] or states[1]["opened"]:
    raise SystemExit(f"Pinning failed or disturbed the tab.\n{log}")
commands = ["Open in New Tab", "-", "Move Down", "Move Widgets Left", "-", "Remove Widget"]
if states[2]["menus"] != [commands]:
    raise SystemExit(f"Missing widget commands.\n{log}")
if states[3]["opened"] != "red.html" or states[4]["opened"]:
    raise SystemExit(f"The widget's page did not open in a tab and close again.\n{log}")

def colour(shot, x, y, page=True):
    rgb = subprocess.check_output([
        "ffmpeg", "-loglevel", "error", "-i", str(folder / f"shots/{shot}.png"),
        "-vf", f"scale=1280:800,crop=10:10:{x}:{y},scale=1:1", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
    ])
    # Look at the dominant colour only, so the check works on P3 and sRGB screens.
    channel = max(range(3), key=rgb.__getitem__)
    if rgb[channel] - sorted(rgb)[1] < 60:
        if not page:
            return "-"
        raise SystemExit(f"No live page at {x}, {y} in {shot}.png, got {list(rgb)}")
    return "RGB"[channel]

# The first page draws its own blue heading. The second is red from the very top.
for name, expected in [("pinned", "BR"), ("swapped", "RB")]:
    seen = "".join(colour(name, 1190, y) for y in (47, 427))
    if seen != expected:
        raise SystemExit(f"Expected the pages' own top edges in {name}.png, saw {seen}")
if "Show Widgets" not in log:
    raise SystemExit(f"The widget did not pass the hide shortcut to the View menu.\n{log}")
if colour("shown", 1100, 390) != "R" or colour("divided", 1100, 390) != "B":
    raise SystemExit("The divider did not move with the pointer")
# "-" is the empty tab's own ground. An open file has every point: no widget is beside it.
for name, expected in [("pinned", "--GR"), ("swapped", "-RRG"), ("hidden", "----"), ("shown", "-RRB"), ("opened", "RRRR"), ("back", "-RRB"), ("removed", "-BBB")]:
    seen = "".join(colour(name, x, y, page=False) for x, y in [(550, 180), (920, 180), (1100, 180), (1100, 630)])
    if seen != expected:
        raise SystemExit(f"{name}.png showed {seen}, expected {expected}")
print("Page edges, authored headings, pinning, resizing, reordering, hiding, giving way to an open file and removal passed.")
PY
