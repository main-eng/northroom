#!/bin/sh
# Check the live page and its pixels independently. A working web view can be
# missing from a window capture. Requires Python 3, FFmpeg and a desktop session.
# Usage: scripts/html-check.sh [path to a built app]  (under xvfb-run on Linux)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/nr-html.XXXXXXXX")
export NR_SCRATCH="$scratch" NR_WORKSPACE="$scratch/drive" NR_SNAPSHOT_DIR="$scratch/shots"
export NR_SUPPORT="$scratch/support" NR_METADATA="$scratch/metadata" NR_TRASH="$scratch/trash"
mkdir "$NR_WORKSPACE" "$NR_SNAPSHOT_DIR" "$NR_SUPPORT" "$NR_METADATA" "$NR_TRASH"
cat > "$NR_WORKSPACE/Preview.html" <<'HTML'
<!doctype html>
<meta charset="utf-8">
<style>body { background: #186454; color: white; font: 32px sans-serif; padding: 10% }</style>
<p id="status">Loading</p>
<script>document.getElementById("status").textContent = "Live preview ready"</script>
HTML
export NR_APP=${1:-}
export NR_DO='ev:wait,ev:shot:ready,at:click:Preview.html,ev:wait,ev:wait,ev:wait,ev:wait,htmlprobe,ev:shot:page,htmlprobe'
echo "HTML check files in $scratch"
"$here/native-run.sh" 12 "$scratch/app.log"
python3 - "$scratch" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

folder = Path(sys.argv[1])
log = (folder / "app.log").read_text()
pages = [json.loads(line.split("\t", 1)[1]) for line in log.splitlines() if line.startswith("html\t{")]
if not pages or pages[-1]["page"].get("text") != "Live preview ready" or pages[-1]["errors"]:
    raise SystemExit(f"The live page failed to load or run its script.\n{log}")

# Check a small central region well away from the sidebar, lettering and window
# chrome. The Mac encoder tags window captures as Display P3 (kit::display).
# FFmpeg returns the stored values without transforming them back to sRGB.
expected = (48, 99, 85) if sys.platform == "darwin" else (24, 100, 84)
sample = subprocess.check_output([
    "ffmpeg", "-loglevel", "error", "-i", str(folder / "shots/page.png"),
    "-vf", "crop=32:32,scale=1:1", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
])
if len(sample) != 3 or any(abs(a - b) > 4 for a, b in zip(sample, expected)):
    raise SystemExit(f"The green page is missing from the captured window. Centre RGB was {list(sample)}")
print("Live HTML and window capture passed.")
PY
