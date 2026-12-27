#!/bin/sh
# Makes Northroom.app from a release build of the GPUI app (ADR-0001), with no build machine
# paths in it:
#
#   Northroom.app/Contents/
#     Info.plist
#     MacOS/Northroom               northroom-gpui, with the core linked in
#     MacOS/northroom-keeper        holds a session's shell while the app is away (ADR-0017)
#     MacOS/northroom-bridge        runs a session's agent over the Agent Client Protocol
#                                   (ADR-0021)
#     MacOS/northroom-scribe        writes down what is said to a message box (ADR-0022)
#     MacOS/northroom-host          Northroom with no window, for a machine reached through SSH
#                                   (ADR-0019)
#     PlugIns/NorthroomDock.docktileplugin
#                                   shows the icon the person chose while the app is closed
#                                   (ADR-0027), compiled here from gpui/shell/dock
#     Frameworks/NorthroomTranslate.dylib
#                                   opens the system's translation popover, which only Swift
#                                   can, compiled here from gpui/shell/translate; a build signed
#                                   by a team only (below)
#     Resources/Northroom.icns      the app icon
#     Resources/SceneHost/          the page host's pinned GSAP, three.js and fonts
#                                   (gpui/webhost/resources), found relative to Contents/MacOS
#     Resources/Acknowledgments.txt  the licence of every package and work the app is built
#                                   from (acknowledgements/mac.txt, written by
#                                   tools/acknowledgements), which Help ▸ Acknowledgments opens
#
# Fonts, icons and the page host's scripts are compiled into the binary. It links only system
# libraries (media uses AVFoundation and VideoToolbox, ADR-0004) and opens the translation
# library when it is first needed, so the bundle runs from anywhere.
#
# Builds nothing: run scripts/build.sh first. Every build is signed with the hardened runtime
# and gpui/shell/Northroom.entitlements, so dev builds run the way a release does.
#
#   NR_RELEASE=1        use the release identifier com.northroom.app so installed copies' updater
#                       accepts it (ADR-0001). Otherwise com.northroom.app.dev, which stays apart
#                       from an installed Northroom in Launch Services, the Dock and privacy
#                       settings.
#   NR_SIGN_IDENTITY    codesign identity, default "-" (ad hoc, runs on this Mac only).
#                       scripts/release-mac.sh passes a Developer ID.
#   NR_VERSION          bundle version, default the one in core/Cargo.toml.
# Usage: scripts/bundle.sh <output folder>   (writes <output folder>/Northroom.app)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?usage: bundle.sh <output folder>}
build="$here/target/release"
resources="$here/gpui/webhost/resources"
[ -f "$build/northroom-gpui" ] || { echo "no $build/northroom-gpui: run scripts/build.sh first" >&2; exit 2; }
[ -f "$build/northroom-keeper" ] || { echo "no $build/northroom-keeper: run scripts/build.sh first" >&2; exit 2; }
[ -f "$build/northroom-bridge" ] || { echo "no $build/northroom-bridge: run scripts/build.sh first" >&2; exit 2; }
[ -f "$build/northroom-host" ] || { echo "no $build/northroom-host: run scripts/build.sh first" >&2; exit 2; }
[ -f "$build/northroom-scribe" ] || { echo "no $build/northroom-scribe: run scripts/build.sh first" >&2; exit 2; }
app="$out/Northroom.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

# A binary's linked libraries (one per line) and its rpaths.
loads() { otool -L "$1" | tail -n +2 | sed -E 's/^[[:space:]]+//; s/ \(compatibility version.*$//'; }
rpaths() { otool -l "$1" | awk '/LC_RPATH/ {getline; getline; print $2}'; }

cp "$build/northroom-gpui" "$app/Contents/MacOS/Northroom"
cp "$build/northroom-keeper" "$app/Contents/MacOS/northroom-keeper"
cp "$build/northroom-bridge" "$app/Contents/MacOS/northroom-bridge"
cp "$build/northroom-host" "$app/Contents/MacOS/northroom-host"
cp "$build/northroom-scribe" "$app/Contents/MacOS/northroom-scribe"
chmod u+w "$app/Contents/MacOS/Northroom" "$app/Contents/MacOS/northroom-keeper" "$app/Contents/MacOS/northroom-bridge" "$app/Contents/MacOS/northroom-host" "$app/Contents/MacOS/northroom-scribe"

# Page host files, and the licences of everything in the bundle.
cp -R "$resources" "$app/Contents/Resources/SceneHost"
cp "$here/acknowledgements/mac.txt" "$app/Contents/Resources/Acknowledgments.txt"

# The update check sets NR_VERSION to build two versions.
version=${NR_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/core/Cargo.toml" | head -1)}
[ -n "$version" ] || { echo "no version in core/Cargo.toml" >&2; exit 2; }
if [ "${NR_RELEASE:-}" = 1 ]; then identifier=com.northroom.app; else identifier=com.northroom.app.dev; fi
identity=${NR_SIGN_IDENTITY:--}
# Drawn by scripts/generate-brand-assets.mjs in main-eng/northroom-web.
cp "$here/gpui/shell/Northroom.icns" "$app/Contents/Resources/Northroom.icns"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>Northroom</string>
  <key>CFBundleIconFile</key><string>Northroom</string>
  <key>NSDockTilePlugIn</key><string>NorthroomDock.docktileplugin</string>
  <key>CFBundleIdentifier</key><string>$identifier</string>
  <key>CFBundleName</key><string>Northroom</string>
  <key>CFBundleDisplayName</key><string>Northroom</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>NSHumanReadableCopyright</key><string>© Northroom</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <!-- The app is made for macOS 14 and later; the update feed's channel file says so too. -->
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <!-- A skin (ADR-0027): a folder Finder shows as one file, which a double click puts on and
         AirDrop or Mail sends whole. -->
    <dict>
      <key>CFBundleTypeName</key><string>Northroom skin</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>LSTypeIsPackage</key><true/>
      <key>LSItemContentTypes</key>
      <array><string>$identifier.skin</string></array>
    </dict>
    <!-- A theme sent to someone: the same as one plain file, which any chat or browser carries. -->
    <dict>
      <key>CFBundleTypeName</key><string>Northroom theme</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>LSItemContentTypes</key>
      <array><string>$identifier.theme</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Folder or file</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array><string>public.folder</string><string>public.item</string></array>
    </dict>
  </array>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>$identifier.skin</string>
      <key>UTTypeDescription</key><string>Northroom skin</string>
      <key>UTTypeConformsTo</key>
      <array><string>com.apple.package</string><string>public.directory</string></array>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>nrskin</string></array></dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key><string>$identifier.theme</string>
      <key>UTTypeDescription</key><string>Northroom theme</string>
      <key>UTTypeConformsTo</key>
      <array><string>public.data</string></array>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>nrtheme</string></array></dict>
    </dict>
  </array>
  <!-- The drive is any folder the person picks, and its terminals run their commands there:
       what the system says when either reaches a protected folder. -->
  <key>NSDesktopFolderUsageDescription</key><string>Northroom shows and organises the files in the folder you chose, and runs your terminals there.</string>
  <key>NSDocumentsFolderUsageDescription</key><string>Northroom shows and organises the files in the folder you chose, and runs your terminals there.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>Northroom shows and organises the files in the folder you chose, and runs your terminals there.</string>
  <key>NSRemovableVolumesUsageDescription</key><string>Northroom shows and organises the files in the folder you chose, and runs your terminals there.</string>
  <key>NSNetworkVolumesUsageDescription</key><string>Northroom shows and organises the files in the folder you chose, and runs your terminals there.</string>
  <!-- Dictation (ADR-0022): what the system says the first time a message box's microphone
       is pressed. A program in one of the app's terminals that records, and a site in a web
       tab the person lets have the microphone (ADR-0028), are asked for in these words too. -->
  <key>NSMicrophoneUsageDescription</key><string>Northroom writes down what you say when you press the microphone in a message box, and that stays on this Mac. A website in a web tab hears you only when you allow that site.</string>
  <!-- A site in a web tab the person lets have the camera, as a video call asks (ADR-0028):
       WebKit asks for each site first, and the system then asks once for the app. -->
  <key>NSCameraUsageDescription</key><string>A website in a web tab sees your camera only when you allow that site.</string>
  <!-- A program in one of the app's terminals that controls another app, such as an agent's
       computer use: what the system says when it asks, once for each app (the apple-events
       entitlement in gpui/shell/Northroom.entitlements). -->
  <key>NSAppleEventsUsageDescription</key><string>A program running in Northroom, such as an agent using computer use, wants to control this app.</string>
</dict>
</plist>
PLIST

# Signing the app seals Info.plist and Contents/Resources. Notarisation needs a secure
# timestamp, which an ad-hoc signature can't carry. Library validation stays on because only
# system libraries load, and one signed by the same team as the app.
if [ "$identity" = - ]; then timestamp=--timestamp=none; else timestamp=--timestamp; fi
sign() { said=$(codesign --force --options runtime "$timestamp" --sign "$identity" "$@" 2>&1) || { echo "$said" >&2; return 1; }; }
# The Dock loads this into a process of the system's. It is Objective-C, as the Dock asks for a
# class by name.
dock="$app/Contents/PlugIns/NorthroomDock.docktileplugin"
mkdir -p "$dock/Contents/MacOS"
xcrun clang -fobjc-arc -Os -Wall -Werror -bundle -framework AppKit -mmacosx-version-min=14.0 \
  -o "$dock/Contents/MacOS/NorthroomDock" "$here/gpui/shell/dock/NorthroomDock.m"
cat >"$dock/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>NorthroomDock</string>
  <key>CFBundleIdentifier</key><string>$identifier.dock</string>
  <key>CFBundleName</key><string>NorthroomDock</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSPrincipalClass</key><string>NorthroomDockTile</string>
</dict>
</plist>
PLIST
sign "$dock"
# Compiled for every build, so one that no longer compiles is found before a release, and carried
# only by a build a team signs: library validation takes a library of the app's own team, and an
# ad-hoc signature has none. The app doesn't offer Translate without it.
translate="$app/Contents/Frameworks/NorthroomTranslate.dylib"
mkdir -p "$app/Contents/Frameworks"
xcrun swiftc -O -parse-as-library -emit-library -module-name NorthroomTranslate \
  -target "$(uname -m)-apple-macosx14.0" -warnings-as-errors \
  -Xlinker -install_name -Xlinker @rpath/NorthroomTranslate.dylib \
  -o "$translate" "$here/gpui/shell/translate/NorthroomTranslate.swift"
# Read before an ad-hoc build leaves it out, so what it loads is checked below in every build.
translate_loads=$(loads "$translate"; rpaths "$translate")
if [ "$identity" = - ]; then rm -r "$app/Contents/Frameworks"; else sign "$translate"; fi
# The keeper is signed first, as code inside the app; it needs no entitlement of its own.
sign --identifier "$identifier.keeper" "$app/Contents/MacOS/northroom-keeper"
# So is the bridge, which starts a session's agent as its own child.
sign --identifier "$identifier.bridge" "$app/Contents/MacOS/northroom-bridge"
# So is the host, which also runs on its own on a machine this app copies it to.
sign --identifier "$identifier.host" "$app/Contents/MacOS/northroom-host"
# So is the scribe. It is given sound by the app and records nothing itself, so it needs no
# entitlement; it loads only the system's libraries, its runtime being linked into it.
sign --identifier "$identifier.scribe" "$app/Contents/MacOS/northroom-scribe"
sign --entitlements "$here/gpui/shell/Northroom.entitlements" "$app"
codesign --deep --strict --verify "$app"

# Fail on any non-system library or build machine path. The translation library lists its own name
# first, which is no path.
left=$({
  echo "$translate_loads"
  for binary in "$app/Contents/MacOS/"* "$dock/Contents/MacOS/"*; do
    loads "$binary"
    rpaths "$binary"
  done
} | grep -v -e '^/System/' -e '^/usr/lib/' -e '^@rpath/NorthroomTranslate\.dylib$' || true)
if [ -n "$left" ]; then
  echo "the bundle loads libraries or names paths that are not the system's:" >&2
  echo "$left" >&2
  exit 1
fi
echo "$app ($(du -sh "$app" | cut -f1))"
