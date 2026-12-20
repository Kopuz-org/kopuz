#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
# A fill can be much lighter than its accessible text counterpart.
awk '
    FNR == 1 { depth = 0; text = 0 }
    /(^|[ :])(AppText|Text|Label|TextField|TextInput) *\{/ { text = depth + 1 }
    text && /(^|[ ;{])color:.*Theme\.primary([^[:alnum:]_]|$)/ {
        print FILENAME ":" FNR ": use Theme.primaryText on text"
        failed = 1
    }
    { depth += gsub(/\{/, "{") - gsub(/\}/, "}"); if (depth < text) text = 0 }
    END { exit failed }
' qml/*.qml
# Every QML singleton must import Kopuz so cxx-qt's qml/ subdirectory never resolves another singleton via ".".
for file in qml/*.qml; do
    if grep -q '^pragma Singleton' "$file" && ! grep -q '^import Kopuz' "$file"; then
        echo "$file: pragma Singleton files must import Kopuz"
        exit 1
    fi
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/Kopuz"
cp -R assets "$work/"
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

# Qt Quick Test's mouseWheel cannot send pixel deltas or the momentum phase.
mkdir -p target/wheel-test
(
    cd target/wheel-test
    "${QMAKE:-qmake6}" ../../tests/wheel.pro
    make -s
)
target/wheel-test/wheel-events -import "$work" -input tests/WheelEvents.qml
target/wheel-test/wheel-events -import "$work" -input tests/TrayActions.qml
