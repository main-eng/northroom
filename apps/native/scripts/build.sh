#!/bin/sh
# Builds the GPUI app (northroom-gpui) with the core linked in, and beside it the sessions'
# keeper (northroom-keeper), the bridge that runs their agents (northroom-bridge) and Northroom
# with no window (northroom-host), and prints the app binary's path.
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
    # The bridge that runs a session's agent over the Agent Client Protocol (ADR-0021) is a
    # program of its own too, found the same way.
    (cd "$here/crates/northroom-bridge" && cargo build --release -j 4)
    cp "$here/crates/northroom-bridge/target/release/northroom-bridge" "$here/gpui/target/release/northroom-bridge"
    # Northroom with no window (ADR-0019): the core linked without a shell, for a computer
    # nobody sits at, and what this computer copies to a machine it reaches through SSH. Built
    # into the app's own build folder, so what the two share is built once.
    (cd "$here/crates/northroom-host" && CARGO_TARGET_DIR="$here/gpui/target" cargo build --release -j 4)
    ;;
esac
echo "$here/gpui/target/release/northroom-gpui"
