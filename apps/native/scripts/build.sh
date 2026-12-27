#!/bin/sh
# Builds the GPUI app (northroom-gpui) with the core linked in, and beside it the bridge that
# runs the sessions' agents (northroom-bridge), the sessions' keeper (northroom-keeper) and
# Northroom with no window (northroom-host), and on a Mac the scribe that writes down what is said
# (northroom-scribe), and prints the app binary's path. Each program is found beside the app's.
# Run it through scripts/with-build-lock.sh.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here"
# The bridge runs a session's agent over the Agent Client Protocol (ADR-0021), the keeper holds a
# session's shell while the app is away (ADR-0017), and the host (ADR-0019) is the core linked
# without a shell, for a computer nobody sits at, for one that stays reachable while the app is
# closed, and what this computer copies to a machine it reaches through SSH. In one command, so the
# core and what it is built from are compiled once for all of them.
cargo build --release --locked -j 4 -p shell -p northroom-bridge -p northroom-keeper -p northroom-host
# The scribe that writes down what a person says to a message box (ADR-0022) holds the speech
# model's engine (transcribe.cpp, built from its source by CMake when the scribe is first built,
# which takes a few minutes and needs `cmake` and a C++ compiler). A command of its own: built
# with the app, its `program` feature would link the engine into the app too. Only a Mac has a
# microphone in this shell yet. The engine is built for the app's own macOS 14 and later.
case "$(uname -s)" in
  Darwin) MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --locked -j 4 -p northroom-scribe --features program ;;
esac
echo "$here/target/release/northroom-gpui"
