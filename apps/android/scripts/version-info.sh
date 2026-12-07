#!/usr/bin/env bash
set -euo pipefail

version=${1:?expected version}
package=moe.kopuz.kopuz
[[ "$version" == *-nightly.* ]] && package+=.nightly
jq -er --arg version "$version" --arg package "$package" '
    select(.applicationId == $package and (.elements | length) == 1)
    | .elements[0]
    | select(.versionName == $version and (.versionCode | type) == "number" and .versionCode > 0)
    | "versionName=\(.versionName)\nversionCode=\(.versionCode)"
' apps/android/app/build/outputs/apk/release/output-metadata.json
