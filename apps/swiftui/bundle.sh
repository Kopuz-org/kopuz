#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
configuration="${1:-release}"
flavor="${KOPUZ_FLAVOR:-stable}"
if [[ "$flavor" == "nightly" ]]; then
  product="Kopuz Nightly"
  bundle_id="moe.kopuz.swiftui.nightly"
  daemon_name="kopuzd-nightly"
else
  flavor="stable"
  product="Kopuz"
  bundle_id="moe.kopuz.swiftui"
  daemon_name="kopuzd"
fi
swift build --build-system native --scratch-path .build-native -c "$configuration"

app="build/${product}.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp ".build-native/$configuration/Kopuz" "$app/Contents/MacOS/Kopuz"
icons="build/Kopuz.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ "$scale" == 2 ]]; then suffix="@2x"; fi
    pixels=$((size * scale))
    sips -z "$pixels" "$pixels" ../kopuz/assets/logo.png \
      --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
  done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Kopuz.icns"
# Marks this bundle as the SwiftUI frontend so kopuzd selects the SwiftUI DMG when self-updating.
touch "$app/Contents/Resources/swiftui-frontend"
if [[ "${KOPUZ_DISABLE_SELF_UPDATE:-0}" == "1" ]]; then
  touch "$app/Contents/Resources/disable-self-update"
fi
cp -R ../common/i18n/locales "$app/Contents/Resources/locales"
if [[ -n "${KOPUZD:-}" ]]; then
  cp "$KOPUZD" "$app/Contents/MacOS/$daemon_name"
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
  <string>15.0</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST

version="${KOPUZ_VERSION:-$(awk -F '"' '/^\[workspace.package\]/{in_package=1;next} in_package && /^version = / {print $2; exit}' ../../Cargo.toml)}"
if [[ -n "$version" ]]; then
  plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
  plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
fi
sign=(codesign --force --sign "${KOPUZ_SIGN_IDENTITY:--}")
if [[ -n "${KOPUZ_SIGN_IDENTITY:-}" && "$KOPUZ_SIGN_IDENTITY" != "-" ]]; then
  sign+=(--options runtime --timestamp)
elif [[ -n "${KOPUZ_NOTARY_PROFILE:-}" ]]; then
  echo "Notarization requires a Developer ID signing identity" >&2
  exit 1
fi

# SwiftPM finds back-deployment libraries in Xcode. Users may have only macOS.
binary="$app/Contents/MacOS/Kopuz"
frameworks="$app/Contents/Frameworks"
xcrun swift-stdlib-tool --copy --platform macosx --scan-executable "$binary" --destination "$frameworks"
if [[ -d "$frameworks" ]]; then
  for library in "$frameworks"/*.dylib; do
    [[ -f "$library" ]] || continue
    "${sign[@]}" "$library"
  done
  paths=(-add_rpath @executable_path/../Frameworks)
  while IFS= read -r path; do
    paths+=(-delete_rpath "$path")
  done < <(otool -l "$binary" | awk '/cmd LC_RPATH/{getline; getline; sub(/^ +path /, ""); sub(/ \(offset .*/, ""); if (/\.xctoolchain\//) print}')
  codesign --remove-signature "$binary"
  xcrun install_name_tool "${paths[@]}" "$binary"
fi

if [[ -n "${KOPUZD:-}" ]]; then
  helper="$(../../scripts/macos-daemon-helper.sh "$app" "$daemon_name")"
  "${sign[@]}" "$helper" >/dev/null
fi
"${sign[@]}" "$app" >/dev/null
codesign --verify --deep --strict "$app"
if [[ -n "${KOPUZ_NOTARY_PROFILE:-}" ]]; then
  archive="build/Kopuz-notarization.zip"
  ditto -c -k --keepParent "$app" "$archive"
  xcrun notarytool submit "$archive" --keychain-profile "$KOPUZ_NOTARY_PROFILE" --wait
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
fi
echo "$app"
