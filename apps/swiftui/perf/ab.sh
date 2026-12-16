#!/usr/bin/env bash
# One scenario set, Kopuz only, printing instructions per frame: for quick A/B checks of a change.
set -euo pipefail
cd "$(dirname "$0")/.."
label="${1:?usage: perf/ab.sh <label> <scenarios>}"
KOPUZ_PERF_ONLY="${2:?}" KOPUZ_PERF_ROUNDS="${KOPUZ_PERF_ROUNDS:-2}" ./perf/run.sh "$label" kopuz | cut -d'|' -f2,4,9,14,17
