#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
root="$(cd ../.. && pwd)"

flavor="${KOPUZ_FLAVOR:-stable}"
version="${KOPUZ_VERSION:-$(awk -F '"' '/^\[workspace.package\]/{in_package=1;next} in_package && /^version = / {print $2; exit}' "$root/Cargo.toml")}"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
qt_bin="${KOPUZ_QT_BIN:-$target_dir/release/kopuz-qt}"
qmake_bin="${QMAKE:-$(command -v qmake6 || command -v qmake)}"
macdeployqt="${MACDEPLOYQT:-$(dirname "$qmake_bin")/macdeployqt}"

if [[ "$flavor" == "nightly" ]]; then
  product="Kopuz Nightly"
  bundle_id="moe.kopuz.kopuz.nightly.qt"
  daemon_name="kopuzd-nightly"
  icon_src="$root/packaging/kopuz-nightly/logo.png"
else
  flavor="stable"
  product="Kopuz"
  bundle_id="moe.kopuz.kopuz.qt"
  daemon_name="kopuzd"
  icon_src="$root/apps/kopuz/assets/logo.png"
fi

test -x "$qt_bin"
test -x "$macdeployqt"
test -f "$icon_src"

app="build/${product}.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$qt_bin" "$app/Contents/MacOS/Kopuz"

icons="build/Kopuz.iconset"
rm -rf "$icons"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ "$scale" == 2 ]]; then suffix="@2x"; fi
    pixels=$((size * scale))
    sips -z "$pixels" "$pixels" "$icon_src" \
      --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
  done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Kopuz.icns"

# Marks this bundle as the Qt frontend so kopuzd selects the Qt DMG when self-updating.
touch "$app/Contents/Resources/qt-frontend"
if [[ "${KOPUZ_DISABLE_SELF_UPDATE:-0}" == "1" ]]; then
  touch "$app/Contents/Resources/disable-self-update"
fi

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>Kopuz</string>
  <key>CFBundleIdentifier</key>
  <string>${bundle_id}</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>${bundle_id}</string>
      <key>CFBundleURLSchemes</key>
      <array><string>kopuz</string></array>
    </dict>
  </array>
  <key>CFBundleIconFile</key>
  <string>Kopuz.icns</string>
  <key>CFBundleName</key>
  <string>${product}</string>
  <key>CFBundleDisplayName</key>
  <string>${product}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.0.0</string>
  <key>CFBundleVersion</key>
  <string>0</string>
  <key>KopuzFlavor</key>
  <string>${flavor}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST

if [[ -n "$version" ]]; then
  plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
  plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
fi

"$macdeployqt" "$app" -qmldir="$PWD/qml" -always-overwrite

if [[ -n "${KOPUZD:-}" ]]; then
  cp "$KOPUZD" "$app/Contents/MacOS/$daemon_name"
  helper="$("$root/scripts/macos-daemon-helper.sh" "$app" "$daemon_name")"
fi

sign=(codesign --force --sign "${KOPUZ_SIGN_IDENTITY:--}")
if [[ -n "${KOPUZ_SIGN_IDENTITY:-}" && "$KOPUZ_SIGN_IDENTITY" != "-" ]]; then
  sign+=(--options runtime --timestamp)
elif [[ -n "${KOPUZ_NOTARY_PROFILE:-}" ]]; then
  echo "Notarization requires a Developer ID signing identity" >&2
  exit 1
fi

# Inside-out: deployed Qt dylibs and frameworks first, then the daemon helper, then the outer bundle.
if [[ -d "$app/Contents/PlugIns" ]]; then
  while IFS= read -r -d '' file; do
    "${sign[@]}" "$file" >/dev/null
  done < <(find "$app/Contents/PlugIns" -type f -name '*.dylib' -print0)
fi
if [[ -d "$app/Contents/Resources/qml" ]]; then
  while IFS= read -r -d '' file; do
    "${sign[@]}" "$file" >/dev/null
  done < <(find "$app/Contents/Resources/qml" -type f -name '*.dylib' -print0)
fi
if [[ -d "$app/Contents/Frameworks" ]]; then
  while IFS= read -r -d '' file; do
    "${sign[@]}" "$file" >/dev/null
  done < <(find "$app/Contents/Frameworks" -maxdepth 1 -type f -name '*.dylib' -print0)
  while IFS= read -r -d '' fw; do
    "${sign[@]}" "$fw" >/dev/null
  done < <(find "$app/Contents/Frameworks" -maxdepth 1 -type d -name '*.framework' -print0)
fi
if [[ -n "${helper:-}" ]]; then
  "${sign[@]}" "$helper" >/dev/null
fi
"${sign[@]}" "$app/Contents/MacOS/Kopuz" >/dev/null
"${sign[@]}" "$app" >/dev/null
codesign --verify --deep --strict "$app"

if [[ -n "${KOPUZ_NOTARY_PROFILE:-}" ]]; then
  archive="build/Kopuz-Qt-notarization.zip"
  ditto -c -k --keepParent "$app" "$archive"
  xcrun notarytool submit "$archive" --keychain-profile "$KOPUZ_NOTARY_PROFILE" --wait
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
fi
echo "$app"
