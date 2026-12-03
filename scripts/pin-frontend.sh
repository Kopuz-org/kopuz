#!/usr/bin/env bash
# Usage: pin-frontend.sh [--no-lock] <frontend dir> [version]. Ties a frontend workspace (apps/kopuz, apps/legacy) to this
# kopuz checkout for a release or package build: its Kopuz-org/kopuz git dependencies become path dependencies
# on this tree, kopuz's version (or the one given) replaces its 0.0.0, and its lockfiles follow. Kopuz
# has one version and one daemon contract, and a frontend ships with the ones it is released beside.
# --no-lock leaves the lockfiles to the build that follows, for a sandbox with no registry to update them from.
set -euo pipefail

lock=true
if [[ "${1:-}" == --no-lock ]]; then
  lock=false
  shift
fi

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
dir=$(CDPATH='' cd -- "${1:?usage: pin-frontend.sh [--no-lock] <frontend dir> [version]}" && pwd)
version=${2:-$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)}
[[ -n "$version" ]] || { echo "pin-frontend.sh: no workspace version in $root/Cargo.toml" >&2; exit 1; }

# The way back from a manifest's directory to this tree, as cargo reads a path dependency: relative, so the pinned
# tree builds wherever it is copied (a Nix store path, Git Bash's /c/... on Windows). Empty outside this tree.
up() {
  local dir=$1 back=""
  while [[ "$dir" != "$root" ]]; do
    [[ "$dir" == / || "$dir" == . ]] && return 0
    back="../$back"
    dir=$(dirname -- "$dir")
  done
  echo "${back:-./}"
}

# sed without -i, whose spelling differs between GNU and macOS: the release jobs run this on both.
edit() {
  local file=$1
  shift
  sed "$@" "$file" >"$file.next"
  mv "$file.next" "$file"
}

workspaces=("$dir")
[[ -f "$dir/mobile/Cargo.toml" ]] && workspaces+=("$dir/mobile")

for workspace in "${workspaces[@]}"; do
  for manifest in "$workspace"/Cargo.toml "$workspace"/*/Cargo.toml; do
    [[ -f "$manifest" ]] || continue
    back=$(up "$(dirname -- "$manifest")")
    for crate in "$root"/shared/*/Cargo.toml "$root"/daemon/*/Cargo.toml "$root"/apps/common/*/Cargo.toml; do
      [[ -f "$crate" ]] || continue
      name=$(sed -n 's/^name = "\(kopuz-[^"]*\)"$/\1/p' "$crate" | head -n 1)
      [[ -n "$name" ]] || continue
      crate_dir=$(dirname -- "$crate")
      path=${back:+$back${crate_dir#"$root"/}}
      path=${path:-$crate_dir}
      # Whatever order the dependency's keys are in: its git source becomes the path, its branch goes.
      edit "$manifest" \
        -e "/package = \"$name\"/{" \
        -e "/github\.com\/Kopuz-org\/kopuz\"/{" \
        -e "s|git = \"https://github.com/Kopuz-org/kopuz\"|path = \"$path\"|" \
        -e 's/, *branch = "master"//' \
        -e 's/branch = "master", *//' \
        -e '}' \
        -e '}'
    done
  done
  if grep -q 'git = "https://github.com/Kopuz-org/kopuz"' "$workspace"/Cargo.toml "$workspace"/*/Cargo.toml 2>/dev/null; then
    echo "pin-frontend.sh: $workspace still names kopuz by git; a crate it uses is not in this checkout" >&2
    exit 1
  fi
done

# Only the frontend's own [workspace.package] version.
edit "$dir/Cargo.toml" -e '/^\[workspace.package\]/,/^\[/s/^version = ".*"$/version = "'"$version"'"/'

if [[ "$lock" == true ]]; then
  for workspace in "${workspaces[@]}"; do
    cargo update --workspace --manifest-path "$workspace/Cargo.toml"
  done
fi
echo "pin-frontend.sh: ${dir#"$root"/} builds against this kopuz at $version"
