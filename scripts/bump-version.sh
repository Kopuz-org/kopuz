#!/usr/bin/env bash
# Usage: bump-version.sh <version> [release notes]. Prepares a release commit: moves both apps (apps/kopuz,
# apps/legacy) to their repositories' latest master, pins flake.lock to the same commits, and bumps kopuz's
# version in Cargo.toml, Cargo.lock and the AUR package. Given release notes, it also adds the release to the
# metainfo the stores show. Everything is staged; commit it as "various: bump the version to <version>" and tag
# that commit for the release.
set -euo pipefail
cd "$(dirname -- "$0")/.."

new=${1:?usage: bump-version.sh <version> [release notes]}
notes=${2:-}
[[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "bump-version.sh: $new is not a version like 1.2.3" >&2; exit 1; }
old=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[[ "$new" != "$old" ]] || { echo "bump-version.sh: kopuz is already at $new" >&2; exit 1; }
if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "bump-version.sh: commit or stash your changes first" >&2
  exit 1
fi

# sed without -i, whose spelling differs between GNU and macOS.
edit() {
  local file=$1
  shift
  sed "$@" "$file" >"$file.next"
  mv "$file.next" "$file"
}

echo "== apps to their latest master"
for app in apps/kopuz apps/legacy; do
  git submodule update --init "$app"
  git -C "$app" fetch -q origin master
  git -C "$app" checkout -q FETCH_HEAD
  git add "$app"
done
git submodule update --init --recursive packaging/flatpak
scripts/flake-apps.sh sync

echo "== $old -> $new"
old_re=${old//./\\.}
edit Cargo.toml -e "s/^version = \"$old_re\"/version = \"$new\"/" \
  -e "/package = \"kopuz-/s/version = \"$old_re\"/version = \"$new\"/"
cargo update --workspace --offline --quiet
edit packaging/aur/kopuz/PKGBUILD -e "s/^pkgver=.*/pkgver=$new/"

metainfo=data/moe.kopuz.kopuz.metainfo.xml
if [[ -n "$notes" ]]; then
  entry="    <release version=\"$new\" date=\"$(date +%Y-%m-%d)\">\n      <description>\n        <p>$notes</p>\n      </description>\n    </release>"
  edit "$metainfo" -e "s|^  <releases>\$|  <releases>\n$entry|"
fi

git add Cargo.toml Cargo.lock packaging/aur/kopuz/PKGBUILD flake.lock "$metainfo"
echo
git diff --cached --stat
git diff --cached --submodule=log -- apps/kopuz apps/legacy | grep -E '^(Submodule|  >)' || true
if ! grep -q "<release version=\"$new\"" "$metainfo"; then
  echo
  echo "Add the $new release notes to $metainfo before committing."
fi
echo
echo "Then commit: git commit -m \"various: bump the version to $new\""
