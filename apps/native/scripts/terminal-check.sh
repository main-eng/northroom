#!/bin/sh
# Verify the first paste into a new shell, without a screenshot or pointer
# event that would force a frame and hide a missing terminal attachment.
# Usage: scripts/terminal-check.sh [path to a built app] (macOS or Linux)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/nr-terminal.XXXXXXXX")
echo "Terminal check files in $tmp"
export NR_SCRATCH="$tmp" NR_SUPPORT="$tmp/support" NR_METADATA="$tmp/metadata"
export NR_WORKSPACE="$tmp/drive" NR_TRASH="$tmp/trash"
export HOME="$tmp/home" SHELL=/bin/sh HISTFILE=/dev/null ZDOTDIR="$tmp/home"
mkdir "$HOME" "$NR_WORKSPACE" "$NR_SUPPORT" "$NR_METADATA" "$NR_TRASH"
unset NR_SNAPSHOT_DIR NR_KEEPERS NR_NO_TERMINAL
export NR_APP=${1:-}
export NR_TERM_PASTE='echo NORTHROOM_$((6*7)) > first.txt'
export NR_DO='ev:wait,new:terminal,ev:wait,ev:wait,ev:state,termfocus,termpaste,ev:key:return,ev:wait,ev:state,ev:text:exit,ev:key:return'
sh "$here/native-run.sh" 9 "$tmp/app.log"
if [ ! -f "$NR_WORKSPACE/first.txt" ] || [ "$(cat "$NR_WORKSPACE/first.txt")" != NORTHROOM_42 ]; then
  echo 'The new shell did not run the first pasted command.' >&2
  cat "$tmp/app.log" >&2
  exit 1
fi
echo 'First terminal paste passed.'
