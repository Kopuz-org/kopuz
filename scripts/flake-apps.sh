#!/usr/bin/env bash
# Usage: flake-apps.sh [check | sync]. The apps are submodules, and also flake inputs for a `github:` fetch, which
# leaves submodules out. `check` (the default) fails unless flake.lock pins each input to its submodule's commit;
# `sync` relocks the inputs to those commits. Run `sync` after moving a submodule.
set -euo pipefail
cd "$(dirname -- "$0")/.."

apps=("apps/kopuz kopuz-gpui" "apps/legacy kopuz-legacy")

# The index's commit, so a staged submodule move counts before it is committed.
submodule_rev() {
  git ls-files --stage -- "$1" | awk '$1 == "160000" { print $2 }'
}

locked_rev() {
  sed -n "/\"$1\": {/,/\"type\"/s/.*\"rev\": \"\\([0-9a-f]*\\)\".*/\\1/p" flake.lock | head -n 1
}

case "${1:-check}" in
  check)
    failed=0
    for app in "${apps[@]}"; do
      read -r path input <<<"$app"
      want=$(submodule_rev "$path")
      have=$(locked_rev "$input")
      if [[ -z "$want" || "$want" != "$have" ]]; then
        echo "flake.lock pins $input at ${have:-nothing}, but $path is at ${want:-nothing}; run scripts/flake-apps.sh sync" >&2
        failed=1
      fi
    done
    ((failed == 0)) && echo "flake.lock pins both apps at their submodule commits"
    exit "$failed"
    ;;
  sync)
    args=()
    for app in "${apps[@]}"; do
      read -r path input <<<"$app"
      args+=(--override-input "$input" "github:Kopuz-org/$input/$(submodule_rev "$path")")
    done
    nix flake lock "${args[@]}"
    "$0" check
    ;;
  *)
    echo "usage: flake-apps.sh [check | sync]" >&2
    exit 2
    ;;
esac
