#!/bin/sh
# Run on the default 1280 × 800 desktop window, like html-check.sh. The three colours
# prove that the tab and both independent live pages really draw where their headers say.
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
body { background: red }
:root[data-nr-widget] body { background: color-mix(in srgb, green 100%, var(--nr-foreground)) }
</style>
<script>
document.addEventListener('click', () => { document.body.style.background = 'blue' })
</script>
HTML
echo "Widget check files in $scratch"
# Pin green and red from the second and third rows. The blue page must not move to
# another tab. Widen the stack by 80 points and exchange the two pages by their headers.
export NR_DO='at:click:blue.html,ev:rclick:80:91,ev:observe,ev:click:146:159,ev:rclick:80:121,ev:click:146:189,ev:wait,ev:wait,ev:shot:pinned,ev:down:960:210,ev:move:880:210,ev:up:880:210,ev:down:960:58,ev:move:970:650,ev:up:970:650,ev:wait,ev:shot:swapped,ev:observe'
# Change the green page to blue and hide the widgets while that page has the keys.
# Showing the stack again should preserve both the live state and the column width.
NR_DO="$NR_DO,ev:click:1100:630,ev:wait,ev:key:b:cmd+alt,ev:wait,menubar,ev:shot:hidden,ev:key:b:cmd+alt,ev:wait,ev:shot:shown"
"$here/native-run.sh" 38 "$scratch/app.log"
python3 - "$scratch" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

folder = Path(sys.argv[1])
log = (folder / "app.log").read_text()
states = [json.loads(line.split("\t", 1)[1]) for line in log.splitlines() if line.startswith("observe\t")]
if len(states) != 2 or "Pin as Widget" not in states[0]["menus"][0] or states[1]["tabs"] != ["blue.html"]:
    raise SystemExit(f"Pinning failed or disturbed the tab.\n{log}")

def colour(shot, x, y):
    rgb = subprocess.check_output([
        "ffmpeg", "-loglevel", "error", "-i", str(folder / f"shots/{shot}.png"),
        "-vf", f"scale=1280:800,crop=10:10:{x}:{y},scale=1:1", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
    ])
    # Look at the dominant colour only, so the check works on P3 and sRGB screens.
    channel = max(range(3), key=rgb.__getitem__)
    if rgb[channel] - sorted(rgb)[1] < 60:
        raise SystemExit(f"No live page at {x}, {y} in {shot}.png, got {list(rgb)}")
    return "RGB"[channel]

if "Show Widgets" not in log:
    raise SystemExit(f"The widget did not pass the hide shortcut to the View menu.\n{log}")
for name, expected in [("pinned", "BBGR"), ("swapped", "BRRG"), ("hidden", "BBBB"), ("shown", "BRRB")]:
    seen = "".join(colour(name, x, y) for x, y in [(550, 180), (920, 180), (1100, 180), (1100, 630)])
    if seen != expected:
        raise SystemExit(f"{name}.png showed {seen}, expected {expected}")
print("Pinning, resizing, reordering, hiding and restoring the live views passed.")
PY
