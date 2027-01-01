#!/bin/sh
# Runs a command with what the scribe's speech engine is built with (ADR-0022): transcribe.cpp,
# compiled from its source when `northroom-scribe` is built with its `program` feature. It needs
# CMake and a C++ compiler, and runs the model on the graphics chip: through Metal on a Mac, and
# elsewhere through Vulkan, whose shaders are compiled with the Vulkan SDK.
#
# The SDK is the one VULKAN_SDK names, or else the version below, downloaded once into
# target/vulkan-sdk and checked against its sum. Nothing is installed in the system. Only a build
# needs it: the scribe itself uses the library a graphics driver brings.
#
# Usage: scripts/with-speech-engine.sh cargo build --release -p northroom-scribe --features program
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
version=1.4.370.0
windows_sha256=05b984f7279c82b5e4cee9db326ade1f759230fa07a37f5f1f486f158f3a4102
linux_sha256=bb620dd5874ca198e07aebaff9a5824af6dc15074927dc93c43dc525bf42fdc4
kept="$here/target/vulkan-sdk"

# Downloads the SDK's file <name> for <system> into the folder being made, checked.
download() {
  curl -fsSL --retry 3 -o "$making/$2" "https://sdk.lunarg.com/sdk/download/$version/$1/$2"
  echo "$3  $making/$2" | sha256sum -c --quiet - || { echo "$2 is not the pinned one" >&2; exit 1; }
}

# Makes $kept/$version with <maker>, whole or not at all, unless its <file> is there. The folder
# alone says nothing: App CI's cache takes the files out of it and keeps the folders.
make_once() {
  [ ! -f "$kept/$version/$2" ] || return 0
  making="$kept/$version.part"
  rm -rf "$making"
  mkdir -p "$making"
  "$1"
  rm -rf "${kept:?}/$version"
  mv "$making" "$kept/$version"
}

# The parts a build needs, out of the installer's 1.5 GB. `copy_only` leaves the system alone.
from_windows() {
  download windows "vulkansdk-windows-X64-$version.exe" "$windows_sha256"
  "$making/vulkansdk-windows-X64-$version.exe" --root "$(cygpath -w "$making/all")" \
    --accept-licenses --default-answer --confirm-command install copy_only=1 >&2
  mkdir -p "$making/Bin" "$making/Lib/cmake"
  mv "$making/all/Bin/glslc.exe" "$making/Bin/"
  mv "$making/all/Include" "$making/"
  mv "$making/all/Lib/vulkan-1.lib" "$making/Lib/"
  mv "$making/all/Lib/cmake/SPIRV-Headers" "$making/Lib/cmake/"
  rm -rf "$making/all" "$making/vulkansdk-windows-X64-$version.exe"
}
from_linux() {
  download linux "vulkansdk-linux-x86_64-$version.tar.xz" "$linux_sha256"
  tar -xJf "$making/vulkansdk-linux-x86_64-$version.tar.xz" -C "$making" --strip-components=2 \
    --wildcards "$version/x86_64/bin/glslc" "$version/x86_64/include/*" \
    "$version/x86_64/lib/VulkanLoader/lib/*" "$version/x86_64/share/cmake/SPIRV-Headers/*"
  mv "$making"/lib/VulkanLoader/lib/* "$making/lib/"
  rm "$making/vulkansdk-linux-x86_64-$version.tar.xz"
}

# The engine is built for any computer that runs the app, not for the one it is built on: of the
# processor's newer instructions it may use only AVX2 and those before it.
engine="-DGGML_NATIVE=OFF"

case "$(uname -s)" in
  Darwin)
    # The app's own macOS 14 and later.
    export MACOSX_DEPLOYMENT_TARGET=14.0
    exec "$@"
    ;;
  MINGW*|MSYS*|CYGWIN*)
    if [ -z "${VULKAN_SDK:-}" ]; then
      make_once from_windows Bin/glslc.exe
      VULKAN_SDK=$(cygpath -m "$kept/$version")
    fi
    # Visual Studio brings CMake, and Ninja, which compiles a file on each of the processor's
    # cores, but puts neither on the PATH.
    if ! command -v cmake >/dev/null || ! command -v ninja >/dev/null; then
      # shellcheck source=windows/tools.sh
      . "$here/scripts/windows/tools.sh"
      tools=$(dirname "$(cmake_path)")
      PATH="$tools:$tools/../../Ninja:$PATH"
      export PATH
    fi
    export CMAKE_GENERATOR=Ninja
    # The C runtime Rust links, which CMake is told of in a way of its own.
    case "${RUSTFLAGS:-}" in
      *+crt-static*) runtime=MultiThreaded ;;
      *) runtime=MultiThreadedDLL ;;
    esac
    engine="$engine -DCMAKE_MSVC_RUNTIME_LIBRARY=$runtime"
    ;;
  *)
    if [ -z "${VULKAN_SDK:-}" ]; then
      make_once from_linux bin/glslc
      VULKAN_SDK="$kept/$version"
    fi
    ;;
esac
export VULKAN_SDK
export CMAKE_PREFIX_PATH="$VULKAN_SDK"
export TRANSCRIBE_CMAKE_ARGS="$engine"
exec "$@"
