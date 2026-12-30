#!/bin/sh
# Makes the files of a Windows release: the per-user setup, native-windows-signed.yml
# (electron-builder's channel format, carrying the signature) and a .minisig for manual checks.
# The signature is the maintainer's minisign one, as on Linux, checked against the app's key
# (core/src/update/update-key.pub). Writes only to <output folder> and uploads nothing.
#
#   scripts/release-windows.sh --unsigned <output folder>
#     In Git Bash on Windows: builds the app with the C runtime linked in and packages the setup.
#
#   NR_MINISIGN_KEY=<your minisign secret key file> \
#     scripts/release-windows.sh --from <setup> <output folder>
#     Anywhere minisign runs: signs a setup built so, such as by the "Native packages" workflow on
#     the release commit, and writes the feed files. minisign asks for the key's password.
#
# The setup has no Windows certificate, so Windows may warn a person who downloads it; the app's
# updates don't need one. Where the files go and what this can't check: DECISIONS.md, ADR-0010.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
refuse() { echo "release-windows.sh: $1; nothing was made" >&2; exit 2; }
usage="usage: release-windows.sh --unsigned | --from <setup>  <output folder>"
# shellcheck source=update-files.sh
. "$here/scripts/update-files.sh"

from=
case "${1:-}" in
  --unsigned) mode=unsigned; shift ;;
  --from) mode=release; from=${2:-}; [ -n "$from" ] || refuse "$usage"; shift 2 ;;
  *) refuse "$usage" ;;
esac
out=${1:-}
[ -n "$out" ] && [ $# -eq 1 ] || refuse "$usage"
if [ "$mode" = release ]; then
  why=$(why_unsigned)
  [ -z "$why" ] || refuse "$why"
  [ -f "$from" ] || refuse "no setup at $from"
else
  case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) ;; *) refuse "building needs Git Bash on Windows" ;; esac
fi

mkdir -p "$out"
out=$(cd "$out" && pwd)
[ -z "$(ls -A "$out")" ] || refuse "$out is not empty"
log="$out/release.log"
say() { echo "$*" | tee -a "$log"; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/core/Cargo.toml" | head -1)
[ -n "$version" ] || refuse "no version in core/Cargo.toml"
setup="Northroom-$version-x64.exe"
say "Northroom $version for Windows ($mode), $(date -u +%Y-%m-%dT%H:%M:%SZ)"

if [ "$mode" = unsigned ]; then
  # Link the C runtime statically; a clean Windows has no Visual C++ runtime.
  RUSTFLAGS="-C target-feature=+crt-static" "$here/scripts/with-build-lock.sh" sh "$here/scripts/build.sh" >>"$log" 2>&1 \
    || refuse "the build failed (see $log)"
  NR_RELEASE=1 sh "$here/scripts/package-windows.sh" "$out" >>"$log" 2>&1 || refuse "packaging failed (see $log)"
  [ -f "$out/$setup" ] || refuse "no $setup was made (see $log)"
  say "ok    $setup, to be signed with --from"
  exit 0
fi

[ "$(basename "$from")" = "$setup" ] || refuse "$from is not named $setup (core/Cargo.toml's version)"
cp "$from" "$out/$setup"
release_update "$out/$setup" "$version" native-windows-signed.yml || { say "FAIL  the setup was not signed"; exit 1; }
say "ok    $setup signed, and checked with the key built into the app"
say "Done. Upload $setup, $setup.minisig and native-windows-signed.yml to the newest release, beside the other platforms' files (DECISIONS.md, ADR-0010)."
