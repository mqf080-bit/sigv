#!/usr/bin/env bash
# Run any command inside an isolated SIGV sandbox:
# - Fresh /tmp/sigv-dev-XXXXXX/{config,runtime,logs}
# - Private session D-Bus via dbus-run-session (never touches host KDE / xdg-desktop-portal-kde)
# - Clean baseline SIGV TOML fixtures
#
# Usage:
#   ./dev/sandbox.sh ./dev/verify_harness.py
#   ./dev/sandbox.sh bash

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SANDBOX_ROOT="$(mktemp -d /tmp/sigv-dev-XXXXXX)"

cleanup() {
    if [[ "${SIGV_KEEP_SANDBOX:-0}" != "1" ]]; then
        rm -rf "$SANDBOX_ROOT"
    else
        echo "[sigv-sandbox] kept sandbox directory: $SANDBOX_ROOT" >&2
    fi
}
trap cleanup EXIT

mkdir -p "$SANDBOX_ROOT/config/sigv" "$SANDBOX_ROOT/runtime" "$SANDBOX_ROOT/logs"
cp "$REPO_ROOT/dev/fixtures/sigv/"*.toml "$SANDBOX_ROOT/config/sigv/"

export SIGV_REPO_ROOT="$REPO_ROOT"
export SIGV_DEV_ROOT="$SANDBOX_ROOT"
export XDG_CONFIG_HOME="$SANDBOX_ROOT/config"
export SIGV_RUNTIME_DIR="$SANDBOX_ROOT/runtime"
export SIGV_ISOLATED=1
export SIGV_DAEMON_BIN="${SIGV_DAEMON_BIN:-$REPO_ROOT/target/debug/sigv-daemon}"
export SIGV_BIN="${SIGV_BIN:-$REPO_ROOT/target/debug/sigv}"

if [[ $# -eq 0 ]]; then
    set -- bash
fi

exec dbus-run-session -- "$@"
