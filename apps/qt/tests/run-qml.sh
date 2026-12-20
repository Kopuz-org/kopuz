#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
for file in qml/*.qml; do
    if grep -q '^pragma Singleton' "$file" && ! grep -q '^import Kopuz' "$file"; then
        echo "$file: pragma Singleton files must import Kopuz"
        exit 1
    fi
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/Kopuz"
cp qml/*.qml tests/Daemon.qml tests/Hyprland.qml "$work/Kopuz/"
{
    echo 'module Kopuz'
    for file in "$work"/Kopuz/*.qml; do
        if grep -q '^pragma Singleton' "$file"; then printf 'singleton '; fi
        name=$(basename "$file" .qml)
        echo "$name 1.0 $name.qml"
    done
} > "$work/Kopuz/qmldir"
if [[ -z "${QSG_RHI_BACKEND:-}" ]]; then
    export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
fi
qmltestrunner -import "$work" -input tests
