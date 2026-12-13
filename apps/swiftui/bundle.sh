#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
configuration="${1:-release}"
swift build --build-system native --scratch-path .build-native -c "$configuration"

app="build/Kopuz.app"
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
cp -R ../common/i18n/locales "$app/Contents/Resources/locales"
if [[ -n "${KOPUZD:-}" ]]; then
  cp "$KOPUZD" "$app/Contents/MacOS/kopuzd"
fi

cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>Kopuz</string>
  <key>CFBundleIdentifier</key>
  <string>moe.kopuz.swiftui</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>moe.kopuz.swiftui</string>
      <key>CFBundleURLSchemes</key>
      <array><string>kopuz</string></array>
    </dict>
  </array>
  <key>CFBundleIconFile</key>
  <string>Kopuz.icns</string>
  <key>CFBundleName</key>
  <string>Kopuz</string>
  <key>CFBundleDisplayName</key>
  <string>Kopuz</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.0.0</string>
  <key>CFBundleVersion</key>
  <string>0</string>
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

version="$(awk -F '"' '/^\[workspace.package\]/{in_package=1;next} in_package && /^version = / {print $2; exit}' ../../Cargo.toml)"
if [[ -n "$version" ]]; then
  plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
  plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
fi
if [[ -n "${KOPUZD:-}" ]]; then
  helper="$(../../scripts/macos-daemon-helper.sh "$app" kopuzd)"
  codesign --force --sign - "$helper" >/dev/null
fi
codesign --force --sign - "$app" >/dev/null
echo "$app"
