# Where the two trees the Android build reads from are (POSIX sh, sourced after SPIKE_DIR is set).
#
#   GPUI_DIR   the GPUI app (apps/kopuz).
#   KOPUZ_DIR  the kopuz checkout it lives in: the daemon this app hosts, the Kotlin its media session runs
#              on, and the version it ships as.

GPUI_DIR=$(CDPATH='' cd -- "$SPIKE_DIR/.." && pwd)
KOPUZ_DIR=$(CDPATH='' cd -- "$GPUI_DIR/../.." && pwd)
[ -d "$KOPUZ_DIR/daemon/player" ] || {
    echo "kopuz-dir.sh: no kopuz checkout at $KOPUZ_DIR" >&2
    exit 1
}
export GPUI_DIR KOPUZ_DIR
