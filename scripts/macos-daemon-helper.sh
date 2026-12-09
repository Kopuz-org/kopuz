#!/usr/bin/env bash
# Usage: macos-daemon-helper.sh <App.app> <daemon binary name>, before the bundle is signed.
#
# Moves kopuzd out of Contents/MacOS into a background-only helper app of its own,
# Contents/Helpers/<app name>.app, with the app's name, icon and version and the
# identifier <app identifier>.daemon. kopuzd plays the audio and owns Now Playing, and
# macOS and apps reading Now Playing attribute both through the running application
# with the client's bundle identifier. Beside the window's binary that is the window
# process, which plays nothing. apps/common/client/src/launch.rs starts it from here.
set -euo pipefail

app="$1"
daemon="$2"
plist="$app/Contents/Info.plist"
read_key() { /usr/libexec/PlistBuddy -c "Print :$1" "$plist"; }

name="$(read_key CFBundleName)"
icon="$(read_key CFBundleIconFile)"
helper="$app/Contents/Helpers/${name}.app"

mkdir -p "$helper/Contents/MacOS" "$helper/Contents/Resources"
mv "$app/Contents/MacOS/$daemon" "$helper/Contents/MacOS/$daemon"
cp "$app/Contents/Resources/$icon" "$helper/Contents/Resources/$icon"

helper_plist="$helper/Contents/Info.plist"
/usr/libexec/PlistBuddy \
  -c "Add :CFBundleIdentifier string $(read_key CFBundleIdentifier).daemon" \
  -c "Add :CFBundleExecutable string $daemon" \
  -c "Add :CFBundleName string $name" \
  -c "Add :CFBundleDisplayName string $name" \
  -c "Add :CFBundleIconFile string $icon" \
  -c "Add :CFBundlePackageType string APPL" \
  -c "Add :CFBundleInfoDictionaryVersion string 6.0" \
  -c "Add :CFBundleShortVersionString string $(read_key CFBundleShortVersionString)" \
  -c "Add :CFBundleVersion string $(read_key CFBundleVersion)" \
  -c "Add :LSMinimumSystemVersion string $(read_key LSMinimumSystemVersion)" \
  -c "Add :LSBackgroundOnly bool true" \
  "$helper_plist" >/dev/null
plutil -lint -s "$helper_plist"

echo "$helper"
