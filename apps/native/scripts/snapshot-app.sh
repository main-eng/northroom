#!/bin/sh
# Copies the current build of gpui/target/release/northroom-gpui into <folder> as Northroom,
# so a check keeps running the same binary while other builds replace it. The core is linked
# in and the page host's files are read from the source tree, so nothing else is copied. The
# build lock is held during the copy so it never catches a half-written binary.
#
# Usage: scripts/snapshot-app.sh <folder>      prints the copied program's path
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
into=${1:?usage: snapshot-app.sh <folder>}
built="$here/gpui/target/release"
mkdir -p "$into"
into=$(cd "$into" && pwd -P)
case "$into" in
  /private/tmp/?*|/private/var/folders/?*) ;;
  *) echo "snapshot-app.sh: $into is not under the system's temporary folders" >&2; exit 2 ;;
esac
rm -rf "$into/app.writing"
mkdir -p "$into/app.writing"
"$here/scripts/with-build-lock.sh" sh -c '
  set -eu
  [ -f "$1/northroom-gpui" ] || { echo "snapshot-app.sh: no $1/northroom-gpui (run scripts/build.sh first)" >&2; exit 2; }
  cp "$1/northroom-gpui" "$2/Northroom"
  # The keeper goes with it, for a check that names a folder for keepers (NR_KEEPERS).
  [ ! -f "$1/northroom-keeper" ] || cp "$1/northroom-keeper" "$2/northroom-keeper"
  # The bridge too, for a check that starts an agent through it.
  [ ! -f "$1/northroom-bridge" ] || cp "$1/northroom-bridge" "$2/northroom-bridge"
  # The scribe, for a check that dictates (NR_MICROPHONE_HEARS).
  [ ! -f "$1/northroom-scribe" ] || cp "$1/northroom-scribe" "$2/northroom-scribe"
  # And Northroom with no window, for a check that reaches a machine through SSH (NR_SSH).
  [ ! -f "$1/northroom-host" ] || cp "$1/northroom-host" "$2/northroom-host"
' snapshot "$built" "$into/app.writing"
rm -rf "$into/app"
mv "$into/app.writing" "$into/app"
echo "$into/app/Northroom"
