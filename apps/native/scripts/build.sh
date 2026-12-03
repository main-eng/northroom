#!/bin/sh
# Builds the GPUI app (northroom-gpui) with the core linked in, and the sessions' keeper beside
# it (northroom-keeper), and prints the app binary's path.
# Run it through scripts/with-build-lock.sh.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
(cd "$here/gpui" && cargo build --release -j 4 -p shell)
# The keeper that holds a session's shell while the app is away (ADR-0017) is a program of its
# own, found beside the app's. Windows has none.
case "$(uname -s)" in
  Darwin|Linux)
    (cd "$here/crates/northroom-keeper" && cargo build --release -j 4)
    cp "$here/crates/northroom-keeper/target/release/northroom-keeper" "$here/gpui/target/release/northroom-keeper"
    ;;
esac
echo "$here/gpui/target/release/northroom-gpui"
