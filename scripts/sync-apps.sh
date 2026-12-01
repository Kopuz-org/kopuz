#!/usr/bin/env bash
# Usage: sync-apps.sh. Moves apps/kopuz and apps/legacy to their repositories' latest master and pins flake.lock to
# the same commits, all staged. Stages nothing when both are already there. The sync-apps workflow runs it, so
# master, the nightlies and the next release carry the apps as they are.
set -euo pipefail
cd "$(dirname -- "$0")/.."

moved=0
for app in apps/kopuz apps/legacy; do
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
  echo "Both apps are already at their master"
fi
