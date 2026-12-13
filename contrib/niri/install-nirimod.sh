#!/usr/bin/env bash
# Install the SIGV-owned NiriMod launcher (wrapper + desktop entry).
#
# This does not install NiriMod itself. Install the upstream `nirimod` package
# (AUR: nirimod-git) first; this script adds the staging wrapper that keeps
# ~/.config/niri/sigv-theme.kdl out of NiriMod's write path.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
DRY_RUN=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix=*) PREFIX="${1#--prefix=}" ;;
        --prefix)
            PREFIX="${2:?--prefix requires a path}"
            shift
            ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help)
            echo "Usage: $0 [--prefix PATH] [--dry-run]"
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

PREFIX="${PREFIX/#\~/$HOME}"
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"

if ! command -v nirimod >/dev/null 2>&1; then
    echo "warning: nirimod is not on PATH; install the nirimod package before launching" >&2
fi

echo "[install] wrapper -> $BIN_DIR/sigv-nirimod"
echo "[install] desktop -> $APP_DIR/io.github.nirimod.SIGV.desktop"
if [[ "$DRY_RUN" == "1" ]]; then
    echo "[install] dry-run: no files changed"
    exit 0
fi

install -d "$BIN_DIR" "$APP_DIR"
install -m755 "$REPO_ROOT/contrib/niri/sigv-nirimod" "$BIN_DIR/sigv-nirimod"
awk -v exec_path="$BIN_DIR/sigv-nirimod" '
    /^Exec=/ { print "Exec=" exec_path; next }
    { print }
' "$REPO_ROOT/contrib/niri/sigv-nirimod.desktop" \
    > "$APP_DIR/io.github.nirimod.SIGV.desktop"
chmod 644 "$APP_DIR/io.github.nirimod.SIGV.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

echo "[install] next: launch 'NiriMod (SIGV)' or run '$BIN_DIR/sigv-nirimod --help'"
