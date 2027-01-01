#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
root="$(cd ../.. && pwd)"

flavor="${KOPUZ_FLAVOR:-stable}"
version="${KOPUZ_VERSION:-$(awk -F '"' '/^\[workspace.package\]/{in_package=1;next} in_package && /^version = / {print $2; exit}' "$root/Cargo.toml")}"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
qt_bin="${KOPUZ_QT_BIN:-$target_dir/release/kopuz-qt}"
kopuzd_bin="${KOPUZD_BIN:-$target_dir/release/kopuzd}"
kopuzctl_bin="${KOPUZCTL_BIN:-$target_dir/release/kopuzctl}"
out_dir="${OUT_DIR:-$root/dist}"
qmake_bin="${QMAKE:-$(command -v qmake6 || command -v qmake)}"

if [[ "$flavor" == "nightly" ]]; then
  suffix="-nightly"
  asset="Kopuz-Nightly"
  desktop_id="moe.kopuz.kopuz.nightly.qt"
  icon_src="$root/packaging/kopuz-nightly/logo.svg"
else
  flavor="stable"
  suffix=""
  asset="Kopuz"
  desktop_id="moe.kopuz.kopuz.qt"
  icon_src="$root/apps/kopuz/assets/logo.svg"
fi

test -x "$qt_bin"
test -x "$kopuzd_bin"
test -x "$kopuzctl_bin"
test -x "$qmake_bin"
test -f "$icon_src"

tools="${LINUXDEPLOY_CACHE_DIR:-$HOME/.cache/kopuz-linuxdeploy}"
mkdir -p "$tools" "$out_dir"
for tool in linuxdeploy-x86_64.AppImage linuxdeploy-plugin-qt-x86_64.AppImage; do
  if [[ ! -x "$tools/$tool" ]]; then
    repo="${tool%-x86_64.AppImage}"
    curl -fsSL --retry 3 -o "$tools/$tool" \
      "https://github.com/linuxdeploy/${repo}/releases/download/continuous/${tool}"
    chmod 755 "$tools/$tool"
  fi
done

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
appdir="$stage/AppDir"
mkdir -p \
  "$appdir/usr/bin" \
  "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/scalable/apps" \
  "$appdir/usr/share/kopuz"

install -m755 "$qt_bin" "$appdir/usr/bin/kopuz-qt${suffix}"
install -m755 "$kopuzd_bin" "$appdir/usr/bin/kopuzd${suffix}"
install -m755 "$kopuzctl_bin" "$appdir/usr/bin/kopuzctl${suffix}"
install -m644 "data/${desktop_id}.desktop" "$appdir/usr/share/applications/${desktop_id}.desktop"
install -m644 "$icon_src" "$stage/${desktop_id}.svg"
# Marks this AppImage as the Qt frontend so kopuzd selects the Qt AppImage when self-updating.
touch "$appdir/usr/share/kopuz/qt-frontend"

out_file="$out_dir/${asset}-Qt_${version}_x86_64.AppImage"
rm -f "$out_file"

export PATH="$tools:$PATH"
export APPIMAGE_EXTRACT_AND_RUN=1
export QMAKE="$qmake_bin"
export QML_SOURCES_PATHS="$PWD/qml"
export EXTRA_QT_PLUGINS="wayland-decoration-client;wayland-graphics-integration-client;wayland-shell-integration;tls;multimedia;iconengines;imageformats;platforms"
export OUTPUT="$out_file"

"$tools/linuxdeploy-x86_64.AppImage" \
  --appdir "$appdir" \
  --executable "$appdir/usr/bin/kopuz-qt${suffix}" \
  --executable "$appdir/usr/bin/kopuzd${suffix}" \
  --desktop-file "$appdir/usr/share/applications/${desktop_id}.desktop" \
  --icon-file "$stage/${desktop_id}.svg" \
  --plugin qt \
  --output appimage

test -s "$out_file"
(cd "$out_dir" && sha256sum "$(basename "$out_file")" > "$(basename "$out_file").sha256")
echo "$out_file"
