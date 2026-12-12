#!/bin/sh
# Print a physical path only for an existing directory below a system temp folder.
# The package runners set TMPDIR to the runner's temporary folder.
set -eu
folder=${1:?usage: scratch-path.sh <folder>}
scratch=$(CDPATH='' cd "$folder" && pwd -P)
temporary=$(CDPATH='' cd "${TMPDIR:-/tmp}" && pwd -P)
case "$scratch" in
  /private/tmp/?*|/private/var/folders/?*|/tmp/?*|"$temporary"/?*) printf '%s\n' "$scratch" ;;
  *) echo "$scratch is not under the system's temporary folders" >&2; exit 2 ;;
esac
