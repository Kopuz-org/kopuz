#!/usr/bin/env bash
set -euo pipefail

# Render WinGet manifests for a release into an output directory.
# Usage: scripts/update-winget.sh <version> <x64-sha256> <arm64-sha256> [out-dir]

if [[ $# -lt 3 ]]; then
  echo "usage: $0 <version> <x64-sha256> <arm64-sha256> [out-dir]" >&2
  exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="${1#v}"
sha_x64="$(printf '%s' "$2" | tr '[:lower:]' '[:upper:]')"
sha_arm64="$(printf '%s' "$3" | tr '[:lower:]' '[:upper:]')"
out_dir="${4:-${repo_root}/dist/winget/manifests/k/Kopuz-org/Kopuz/${version}}"

if [[ ! "$version" =~ ^[0-9A-Za-z._-]+$ ]]; then
  echo "invalid version: $version" >&2
  exit 2
fi
if [[ ! "$sha_x64" =~ ^[0-9A-F]{64}$ ]] || [[ ! "$sha_arm64" =~ ^[0-9A-F]{64}$ ]]; then
  echo "invalid sha256 hex digest" >&2
  exit 2
fi

mkdir -p "$out_dir"
for src in "${repo_root}"/packaging/winget/Kopuz-org.Kopuz*.yaml; do
  base="$(basename "$src")"
  sed \
    -e "s|@VERSION@|${version}|g" \
    -e "s|@SHA256_X64@|${sha_x64}|g" \
    -e "s|@SHA256_ARM64@|${sha_arm64}|g" \
    "$src" > "${out_dir}/${base}"
done

echo "Rendered WinGet manifests in ${out_dir}"
