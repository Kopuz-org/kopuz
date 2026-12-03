#!/usr/bin/env bash
# Usage: sync-apps.sh. Moves apps/legacy to its repository's latest master and pins flake.lock to
# the same commit, all staged. Stages nothing when it is already there. The sync-apps workflow runs it, so
# master, the nightlies and the next release carry the legacy app as it is.
set -euo pipefail
cd "$(dirname -- "$0")/.."

moved=0
for app in apps/legacy; do
  git submodule update --init "$app"
  git -C "$app" fetch -q origin master
  if [[ "$(git -C "$app" rev-parse HEAD)" != "$(git -C "$app" rev-parse FETCH_HEAD)" ]]; then
    git -C "$app" checkout -q FETCH_HEAD
    git add "$app"
    moved=1
    echo "$app moved to $(git -C "$app" log -1 --format='%h %s')"
  fi
done

if ((moved)); then
  scripts/flake-apps.sh sync
  git add flake.lock
else
  echo "apps/legacy is already at its master"
fi
