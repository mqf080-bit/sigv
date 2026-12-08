#!/usr/bin/env bash
# Internal entrypoint spawned by `niri -c dev/niri-dev.kdl -- dev/nested-entry.sh`.
# Captures Niri-injected WAYLAND_DISPLAY & NIRI_SOCKET into $SIGV_DEV_ROOT/env.sh
# and manages the initial sigv-daemon process.

set -euo pipefail

# Isolate nested Wayland apps from host KDE X11/D-Bus fcitx env hooks that do not exist on this
# private dbus-run-session (native Wayland zwp_text_input_v3 needs none of these).
unset GTK_IM_MODULE QT_IM_MODULE XMODIFIERS SDL_IM_MODULE GLFW_IM_MODULE

: "${SIGV_DEV_ROOT:?SIGV_DEV_ROOT must be set by run-nested-niri.sh}"
: "${SIGV_DAEMON_BIN:?SIGV_DAEMON_BIN must be set by run-nested-niri.sh}"

ENV_FILE="$SIGV_DEV_ROOT/env.sh"
cat > "$ENV_FILE" <<EOF
export SIGV_REPO_ROOT=$(printf '%q' "${SIGV_REPO_ROOT:-}")
export SIGV_DEV_ROOT=$(printf '%q' "$SIGV_DEV_ROOT")
export XDG_CONFIG_HOME=$(printf '%q' "${XDG_CONFIG_HOME:-}")
export SIGV_RUNTIME_DIR=$(printf '%q' "${SIGV_RUNTIME_DIR:-}")
export WAYLAND_DISPLAY=$(printf '%q' "${WAYLAND_DISPLAY:-}")
export NIRI_SOCKET=$(printf '%q' "${NIRI_SOCKET:-}")
export DBUS_SESSION_BUS_ADDRESS=$(printf '%q' "${DBUS_SESSION_BUS_ADDRESS:-}")
export SIGV_DAEMON_BIN=$(printf '%q' "$SIGV_DAEMON_BIN")
export SIGV_BIN=$(printf '%q' "${SIGV_BIN:-}")
export SIGV_SETTINGS_BIN=$(printf '%q' "${SIGV_SETTINGS_BIN:-}")
export SIGV_ISOLATED=1
export SIGV_LIVE_DOMAINS=$(printf '%q' "${SIGV_LIVE_DOMAINS:-}")
export SIGV_HOST_SESSION_BUS=$(printf '%q' "${SIGV_HOST_SESSION_BUS:-}")
EOF

ln -sfn "$SIGV_DEV_ROOT" /tmp/sigv-dev-latest

echo "[sigv-nested] WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-<unset>}"
echo "[sigv-nested] NIRI_SOCKET=${NIRI_SOCKET:-<unset>}"
echo "[sigv-nested] env captured -> $ENV_FILE (symlink /tmp/sigv-dev-latest/env.sh)"

MOCK_PID=""
CLIP_PIDS=()
if [[ "${SIGV_WITH_MOCK_BUS:-1}" == "1" && -x "${SIGV_REPO_ROOT}/dev/mock-bus/.venv/bin/python" ]]; then
    "${SIGV_REPO_ROOT}/dev/mock-bus/.venv/bin/python" "${SIGV_REPO_ROOT}/dev/mock-bus/mock_bus.py" \
        >"$SIGV_DEV_ROOT/logs/mock-bus.log" 2>&1 &
    MOCK_PID=$!
    echo "$MOCK_PID" > "$SIGV_DEV_ROOT/mock-bus.pid"
    echo "[sigv-nested] mock D-Bus cluster started (pid=$MOCK_PID)"
fi

"$SIGV_DAEMON_BIN" --runtime-dir "$SIGV_RUNTIME_DIR" --config-dir "$XDG_CONFIG_HOME/sigv" \
    >"$SIGV_DEV_ROOT/logs/daemon.log" 2>&1 &
DAEMON_PID=$!
echo "$DAEMON_PID" > "$SIGV_DEV_ROOT/daemon.pid"
echo "[sigv-nested] sigv-daemon started (pid=$DAEMON_PID); hot-reload via ./dev/reload-daemon.sh"

# Cliphist watchers feed SIGV's skinned clipboard history picker (`sigv tool clipboard`).
# Optional: keep the nested session bootable when cliphist/wl-paste are not installed.
if command -v cliphist >/dev/null 2>&1 && command -v wl-paste >/dev/null 2>&1; then
    wl-paste --type text --watch cliphist store >"$SIGV_DEV_ROOT/logs/cliphist.log" 2>&1 &
    CLIP_PIDS+=("$!")
    wl-paste --type image --watch cliphist store >>"$SIGV_DEV_ROOT/logs/cliphist.log" 2>&1 &
    CLIP_PIDS+=("$!")
    echo "[sigv-nested] cliphist watchers started (pids ${CLIP_PIDS[*]})"
else
    echo "[sigv-nested] cliphist missing: clipboard history disabled (install: sudo pacman -S cliphist)"
fi

cleanup() {
    if [[ -f "$SIGV_DEV_ROOT/daemon.pid" ]]; then
        kill "$(cat "$SIGV_DEV_ROOT/daemon.pid")" 2>/dev/null || true
    fi
    if [[ -n "$MOCK_PID" ]]; then
        kill "$MOCK_PID" 2>/dev/null || true
    fi
    for pid in "${CLIP_PIDS[@]:-}"; do
        kill "$pid" 2>/dev/null || true
    done
}
trap cleanup EXIT INT TERM

# Keep nested Niri session alive even while sigv-daemon is hot-reloaded from a host terminal.
while [[ -n "${NIRI_SOCKET:-}" && -S "${NIRI_SOCKET}" ]]; do
    sleep 1
done
