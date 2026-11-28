#!/usr/bin/env bash
# Hot-rebuild and swap sigv-daemon inside a running nested Niri window (~1s turnaround).
# Usage: ./dev/reload-daemon.sh [--release] [env_file]

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_PROFILE="debug"
ENV_FILE="/tmp/sigv-dev-latest/env.sh"

for arg in "$@"; do
    case "$arg" in
        --release) BUILD_PROFILE="release" ;;
        *) ENV_FILE="$arg" ;;
    esac
done

if [[ ! -f "$ENV_FILE" ]]; then
    echo "[sigv-reload] error: $ENV_FILE not found. Start nested Niri first with ./dev/run-nested-niri.sh" >&2
    exit 1
fi

echo "[sigv-reload] rebuilding sigv-daemon & sigv-cli ($BUILD_PROFILE)..."
if [[ "$BUILD_PROFILE" == "release" ]]; then
    (cd "$REPO_ROOT" && cargo build --release -p sigv-daemon -p sigv-cli)
else
    (cd "$REPO_ROOT" && cargo build -p sigv-daemon -p sigv-cli)
fi

# shellcheck disable=SC1090
source "$ENV_FILE"
SIGV_DAEMON_BIN="$REPO_ROOT/target/$BUILD_PROFILE/sigv-daemon"
SIGV_BIN="$REPO_ROOT/target/$BUILD_PROFILE/sigv"

if [[ -x "${SIGV_BIN:-}" && -S "${SIGV_RUNTIME_DIR}/cli.sock" ]]; then
    "$SIGV_BIN" --runtime-dir "$SIGV_RUNTIME_DIR" shutdown >/dev/null 2>&1 || true
    sleep 0.15
fi

if [[ -f "$SIGV_DEV_ROOT/daemon.pid" ]]; then
    OLD_PID="$(cat "$SIGV_DEV_ROOT/daemon.pid")"
    if kill -0 "$OLD_PID" 2>/dev/null; then
        kill "$OLD_PID" 2>/dev/null || true
        sleep 0.1
    fi
fi

"$SIGV_DAEMON_BIN" --runtime-dir "$SIGV_RUNTIME_DIR" --config-dir "$XDG_CONFIG_HOME/sigv" \
    >"$SIGV_DEV_ROOT/logs/daemon.log" 2>&1 &
NEW_PID=$!
echo "$NEW_PID" > "$SIGV_DEV_ROOT/daemon.pid"

echo "[sigv-reload] swapped sigv-daemon -> pid=$NEW_PID (WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-<unset>})"
echo "[sigv-reload] logs: tail -f $SIGV_DEV_ROOT/logs/daemon.log"
