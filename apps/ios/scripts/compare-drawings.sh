#!/bin/sh
# Draws each sample file on the computer and on the phone and lays the two side by side, so a
# change to how a kind of file draws on one is seen on the other before it ships (AGENTS.md, The
# phone). It fails when the phone shows no view for a file the computer draws.
#
# One run of a scratch copy of the app opens every file and keeps its window, then shows Connect
# Device…; one UI test (`DrawingTests`) pairs the simulator with it, opens the same files and
# keeps each screen. Both read a copy of the sample files, so nothing of yours is touched. With
# the app and the phone already built it takes about five seconds a file.
#
# Usage: apps/ios/scripts/compare-drawings.sh <Northroom> <simulator> <samples> [<folder>...]
#   <Northroom>  a build of the app (apps/native/scripts/snapshot-app.sh copies one aside), run
#                with a scratch drive and data, never as the installed app
#   <simulator>  the id of a booted simulator the phone app was built for testing on, into the
#                derived data NR_DERIVED_DATA names (xcodebuild build-for-testing
#                -derivedDataPath …)
#   <samples>    the sample files: `bun apps/native/scripts/sample-files.ts <folder>` makes them
#   <folder>…    only these folders of the samples (Documents, Spreadsheets, …); all when none
#
# Writes into NR_DRAWINGS (a new temporary folder when unset) `index.html`, the two pictures of
# each file, and `missing.txt`, the files the phone showed no view for or never reached.
set -eu
app=${1:?usage: compare-drawings.sh <Northroom> <simulator> <samples> [<folder>...]}
simulator=${2:?a simulator id}
samples=${3:?the sample files}
shift 3
derived=${NR_DERIVED_DATA:?the derived data the phone app was built for testing into}
# The second tab starts after Back, Forward and the drive tab. Press near its left
# edge so even a short title leaves the close button clear.
newest_tab=230:20
here=$(cd "$(dirname "$0")/.." && pwd)
out=${NR_DRAWINGS:-$(mktemp -d "${TMPDIR:-/tmp}/northroom-drawings.XXXXXX")}
mkdir -p "$out/mac" "$out/phone" "$out/support" "$out/metadata" "$out/trash"
rm -rf "$out/drive"
cp -R "$samples" "$out/drive"

# The files, a line each, as paths from the top of the drive.
list="$out/files.txt"
[ "$#" -gt 0 ] || set -- .
# A document package (a folder Finder shows as one file) is one file here too.
(cd "$out/drive" && find "$@" \( -type d \( -name '*.rtfd' -o -name '*.pages' -o -name '*.numbers' \
  -o -name '*.key' \) -prune -print \) -o \( -type f ! -name '.*' ! -name 'README.md' -print \) |
  sed 's|^\./||' | sort) > "$list"
count=$(wc -l < "$list" | tr -d ' ')
[ "$count" -gt 0 ] || { echo "compare-drawings.sh: no files in $samples" >&2; exit 2; }

# The computer: each file opened as another program opens one, its tab gone to (it stands next
# to the drive's own, whose name, "drive", is the same every run), a moment to draw, its window
# kept and its tab closed; then Connect Device…, kept with its code. Steps are half a second
# apart.
steps=""
number=0
while IFS= read -r file; do
  number=$((number + 1))
  steps="$steps,outside:$out/drive/$file,ev:click:$newest_tab,,,,ev:shot:mac-$number:window,close"
done < "$list"
steps="$steps,,phone,,,,ev:shot:pairing"
NR_SCRATCH="$out" NR_SUPPORT="$out/support" NR_METADATA="$out/metadata" NR_TRASH="$out/trash" \
  NR_WORKSPACE="$out/drive" NR_SNAPSHOT_DIR="$out/mac" NR_MICROPHONE_HEARS="$out/no-microphone" \
  NR_DO="$steps" "$app" > "$out/app.log" 2>&1 &
running=$!
trap 'kill "$running" 2>/dev/null || true' EXIT INT TERM
waited=0
while [ ! -f "$out/mac/pairing.png" ]; do
  sleep 1
  waited=$((waited + 1))
  [ "$waited" -lt $((count * 5 + 60)) ] || { echo "compare-drawings.sh: the app never showed its code" >&2; exit 1; }
done
sleep 1
link=$(swift "$here/scripts/pairing-link.swift" "$out/mac/pairing.png")

# The phone: the same files, by the names its list shows (a page without its `.md`).
names=$(sed -e 's|\.md$||' "$list" | paste -sd ';' -)
rm -rf "$out/phone.xcresult"
TEST_RUNNER_NR_PAIR_LINK="$link" TEST_RUNNER_NR_DRAW_FILES="$names" \
  xcodebuild test-without-building -project "$here/Northroom.xcodeproj" -scheme Northroom \
  -destination "id=$simulator" -derivedDataPath "$derived" -resultBundlePath "$out/phone.xcresult" \
  -only-testing:NorthroomUITests/DrawingTests > "$out/phone.log" 2>&1 || true
xcrun xcresulttool export attachments --path "$out/phone.xcresult" --output-path "$out/phone" > /dev/null
kill "$running" 2>/dev/null || true

# Each phone picture is named by its number in the list (`phone-<n>`), and a file the phone
# showed no view for by `missing-<n>`.
picture() {
  /usr/bin/python3 -I -c '
import json, sys
for test in json.load(open(sys.argv[1])):
    for kept in test.get("attachments", []):
        if kept.get("suggestedHumanReadableName", "").startswith(sys.argv[2] + "_"):
            print(kept["exportedFileName"])
' "$out/phone/manifest.json" "$1"
}
{
  echo '<!doctype html><meta charset="utf-8"><title>Drawn on the computer and on the phone</title>'
  echo '<style>body{font:14px -apple-system,sans-serif;margin:24px;background:#f6f6f4}'
  echo 'section{display:grid;grid-template-columns:2fr 1fr;gap:12px;margin:0 0 28px}'
  echo 'h2{grid-column:1/3;font-size:15px;margin:0}img{width:100%;border:1px solid #ddd;border-radius:8px}'
  echo '.missing{color:#b3261e}</style>'
  echo "<h1>Drawn on the computer and on the phone</h1>"
} > "$out/index.html"
: > "$out/missing.txt"
number=0
while IFS= read -r file; do
  number=$((number + 1))
  phone=$(picture "phone-$number")
  missing=$(picture "missing-$number")
  mark=""
  if [ -n "$missing" ]; then
    echo "$file" >> "$out/missing.txt"
    mark=' <span class="missing">no view on the phone</span>'
  elif [ -z "$phone" ]; then
    # The test never reached the file: it is not drawn, which is no pass.
    echo "$file (not reached)" >> "$out/missing.txt"
    mark=' <span class="missing">not reached on the phone</span>'
  fi
  {
    echo "<section><h2>$file$mark</h2>"
    echo "<img src=\"mac/mac-$number.png\" alt=\"$file on the computer\">"
    echo "<img src=\"phone/${phone:-$missing}\" alt=\"$file on the phone\"></section>"
  } >> "$out/index.html"
done < "$list"
echo "$out/index.html"
if [ -s "$out/missing.txt" ]; then
  echo "the phone shows no view for:" >&2
  cat "$out/missing.txt" >&2
  exit 1
fi
