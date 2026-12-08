#!/usr/bin/env bash
# Install the SIGV-owned Niri session defaults without touching unrelated user lines.
#
# Fresh install: copy contrib/niri/sigv-session.kdl as ~/.config/niri/config.kdl.
# Existing config: leave it in place; `sigv doctor --fix` backs it up and moves/adds the
# SIGV theme include after the last top-level layout {} block.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
NIRI_DIR="$CONFIG_HOME/niri"
SIGV_DIR="$CONFIG_HOME/sigv"
DRY_RUN=0

for arg in "$@"; do
    case "$arg" in
        --dry-run) DRY_RUN=1 ;;
        -h|--help)
            echo "Usage: $0 [--dry-run]"
            exit 0
            ;;
        *)
            echo "unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

if [[ -z "${XDG_RUNTIME_DIR:-}" ]]; then
    echo "warning: XDG_RUNTIME_DIR is unset; run this from inside the Niri session for validation" >&2
fi

SIGV_BIN="${SIGV_BIN:-}"
if [[ -z "$SIGV_BIN" ]]; then
    SIGV_BIN="$(command -v sigv 2>/dev/null || true)"
fi
if [[ -z "$SIGV_BIN" && -x "$REPO_ROOT/target/release/sigv" ]]; then
    SIGV_BIN="$REPO_ROOT/target/release/sigv"
fi

mkdir -p "$NIRI_DIR" "$SIGV_DIR"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
if [[ "$DRY_RUN" == "0" ]]; then
    install -d "$BIN_DIR"
    install -m755 "$REPO_ROOT/contrib/niri/sigv-bt-keyboard" "$BIN_DIR/sigv-bt-keyboard"
    install -m755 "$REPO_ROOT/contrib/niri/sigv-idle" "$BIN_DIR/sigv-idle"
fi

if [[ ! -f "$NIRI_DIR/config.kdl" ]]; then
    echo "fresh Niri config -> $NIRI_DIR/config.kdl"
    if [[ "$DRY_RUN" == "0" ]]; then
        cp "$REPO_ROOT/contrib/niri/sigv-session.kdl" "$NIRI_DIR/config.kdl"
    fi
else
    echo "existing Niri config kept: $NIRI_DIR/config.kdl"
fi

if [[ -n "$SIGV_BIN" ]]; then
    args=(doctor --config-dir "$SIGV_DIR")
    if [[ -f "$NIRI_DIR/config.kdl" ]]; then
        args=(doctor --fix --config-dir "$SIGV_DIR")
    fi
    echo "running: $SIGV_BIN ${args[*]}"
    if [[ "$DRY_RUN" == "0" ]]; then
        "$SIGV_BIN" "${args[@]}"
    fi
else
    echo "sigv binary not found; run 'sigv doctor --fix --config-dir $SIGV_DIR' after installation" >&2
fi

echo
echo "Next: start the session, then run 'sigv doctor' and verify night light / lock / scaling."
