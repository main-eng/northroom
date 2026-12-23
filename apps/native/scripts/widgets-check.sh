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
# Home is 1040 points wide from x 240, and its grid's middle is at y 383. Pin green and red from
# the second and third rows, with nothing open: pinning opens no tab, and they stand side by side.
# Option-drag green over red to exchange them.
export NR_DO='ev:wait,ev:wait,ev:rclick:80:91,ev:observe,ev:click:146:159,ev:rclick:80:121,ev:click:146:189,ev:wait,ev:wait,ev:shot:pinned,ev:down:560:400:alt,ev:move:940:400:alt,ev:shot:held,ev:up:940:400,ev:wait,ev:wait,ev:wait,ev:shot:swapped,ev:observe'
# Click the page's own header to turn it blue. Hide the widgets while that page has the keys.
# Showing them again should preserve the live state. Moving them by hand after a hold is
# widgets-edit-check.py's.
NR_DO="$NR_DO,ev:click:940:310,ev:wait,ev:key:b:cmd+alt,ev:wait,menubar,ev:shot:hidden,ev:key:b:cmd+alt,ev:wait,ev:shot:shown"
# Make red large: the other goes under it. Open it from its menu: it has the whole tab, with no
# widget over it. Close it and the widgets are back as they were. Then remove red's pin.
NR_DO="$NR_DO,ev:rclick:450:340,ev:observe,ev:shot:menu,ev:click:515:436,ev:wait,ev:wait,ev:wait,ev:shot:large,ev:rclick:620:200,ev:click:685:216,ev:wait,ev:wait,ev:shot:opened,ev:observe,ev:key:w:cmd,ev:wait,ev:wait,ev:shot:back,ev:rclick:620:200,ev:click:685:356,ev:wait,ev:shot:removed,ev:observe"
"$here/native-run.sh" 45 "$scratch/app.log"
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
commands = ["Open in New Tab", "-", "Small", "Medium", "Large", "-", "Move Later", "-", "Remove Widget", "Edit Widgets"]
if states[2]["menus"] != [commands]:
    raise SystemExit(f"Missing widget commands.\n{log}")
if states[3]["opened"] != "red.html" or states[4]["opened"]:
    raise SystemExit(f"The widget's page did not open in a tab and close again.\n{log}")

def corner(shot):
    """What shows at the very corner of the first tile, 2 points in, which a round page leaves clear."""
    return colour(shot, 396, 298, page=False, size=2)


def colour(shot, x, y, page=True, size=10):
    rgb = subprocess.check_output([
        "ffmpeg", "-loglevel", "error", "-i", str(folder / f"shots/{shot}.png"),
        "-vf", f"scale=1280:800,crop={size}:{size}:{x}:{y},scale=1:1", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
    ])
    # Look at the dominant colour only, so the check works on P3 and sRGB screens.
    channel = max(range(3), key=rgb.__getitem__)
    if rgb[channel] - sorted(rgb)[1] < 60:
        if not page:
            return "-"
        raise SystemExit(f"No live page at {x}, {y} in {shot}.png, got {list(rgb)}")
    return "RGB"[channel]

if "Show Widgets" not in log:
    raise SystemExit(f"The widget did not pass the hide shortcut to the View menu.\n{log}")
# "-" is Home's own ground. The points are the left and right widget, their headings' line, the
# large widget's top and the one under it; then the corner a round page leaves clear.
points = [(560, 420), (960, 420), (560, 308), (960, 308), (760, 160), (760, 600)]
for name, expected in [
    ("pinned", "GRBR---"), ("swapped", "RGRB---"), ("hidden", "-------"), ("shown", "RBRB---"),
    ("large", "--" + "--" + "RB-"), ("opened", "RRRRRRR"), ("back", "----RB-"), ("removed", "-------"),
]:
    seen = "".join(colour(name, x, y, page=False) for x, y in points[:6]) + corner(name)
    if seen != expected:
        raise SystemExit(f"{name}.png showed {seen}, expected {expected}")
if colour("removed", 760, 380, page=False) != "B":
    raise SystemExit("The widget left is not in Home's middle")
print("Pinning, authored headings, round corners, reordering, hiding, sizes, giving way to an open file and removal passed.")
PY
