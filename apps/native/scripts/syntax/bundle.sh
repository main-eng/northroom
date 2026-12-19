#!/bin/sh
# Writes core/assets/generated/syntax.js, the shiki highlighter from the repo's node_modules as
# one script for the shell's JavaScript engine (served by core/src/highlight.rs). Rerun when
# shiki, its grammars or entry.ts change. Bundles from a temp folder that links shiki, so it
# downloads nothing. Run `bun install` at the repository root first. The packages, grammars and
# theme it bundles are acknowledged in tools/acknowledgements/src/shipped.rs (`WORKS`), with
# their licenses in core/assets/licenses/syntax: a package it starts to bundle goes there too.
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
shiki=$(cd "$here/../../node_modules/shiki" && pwd -P)
out="$here/core/assets/generated/syntax.js"
work=$(mktemp -d "${TMPDIR:-/tmp}/northroom-syntax.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/node_modules" "$(dirname "$out")"
ln -s "$shiki" "$work/node_modules/shiki"
cp "$here/scripts/syntax/entry.ts" "$here/scripts/syntax/atob.ts" "$work/"
# The grammar engine's WebAssembly, as base64: shiki's own `shiki/wasm` is gzipped and unpacked
# with browser objects (Blob, Response, DecompressionStream) a bare JavaScript engine lacks.
printf 'export default "%s";\n' "$(base64 < "$shiki/dist/onig.wasm" | tr -d '\n')" > "$work/onig.ts"
(cd "$work" && bun build ./entry.ts --target=browser --format=iife --minify --outfile "$out" >/dev/null)
echo "$out $(wc -c < "$out") bytes"
