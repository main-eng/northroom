#!/bin/sh
# Builds the GPUI app (northroom-gpui) with the core linked in, and beside it the bridge that
# runs the sessions' agents (northroom-bridge), on a Mac and Linux the sessions' keeper
# (northroom-keeper) and Northroom with no window (northroom-host), and on a Mac the scribe that
# writes down what is said (northroom-scribe), and prints the app binary's path.
# Run it through scripts/with-build-lock.sh.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
(cd "$here/gpui" && cargo build --release -j 4 -p shell)
# The bridge that runs a session's agent over the Agent Client Protocol (ADR-0021) is a program
# of its own, found beside the app's.
case "$(uname -s)" in
  Darwin|Linux) bridge=northroom-bridge ;;
  *) bridge=northroom-bridge.exe ;;
esac
(cd "$here/crates/northroom-bridge" && cargo build --release -j 4)
cp "$here/crates/northroom-bridge/target/release/$bridge" "$here/gpui/target/release/$bridge"
case "$(uname -s)" in
  Darwin|Linux)
    # The keeper that holds a session's shell while the app is away (ADR-0017) is a program of
    # its own too, found the same way. Windows has none.
    (cd "$here/crates/northroom-keeper" && cargo build --release -j 4)
    cp "$here/crates/northroom-keeper/target/release/northroom-keeper" "$here/gpui/target/release/northroom-keeper"
    # Northroom with no window (ADR-0019): the core linked without a shell, for a computer
    # nobody sits at, and what this computer copies to a machine it reaches through SSH. Built
    # into the app's own build folder, so what the two share is built once.
    (cd "$here/crates/northroom-host" && CARGO_TARGET_DIR="$here/gpui/target" cargo build --release -j 4)
    ;;
esac
# The scribe that writes down what a person says to a message box (ADR-0022) is a program of
# its own, found beside the app's: it holds the speech model's engine (transcribe.cpp, built
# from its source by CMake when the scribe is first built, which takes a few minutes and needs
# `cmake` and a C++ compiler), which is never linked into the app. Only a Mac has a microphone
# in this shell yet. The engine is built for the app's own macOS 14 and later.
case "$(uname -s)" in
  Darwin)
    (cd "$here/crates/northroom-scribe" && MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release -j 4 --features program)
    cp "$here/crates/northroom-scribe/target/release/northroom-scribe" "$here/gpui/target/release/northroom-scribe"
    ;;
esac
echo "$here/gpui/target/release/northroom-gpui"
