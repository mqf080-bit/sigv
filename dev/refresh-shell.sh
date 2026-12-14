#!/usr/bin/env bash
# Refresh the running SIGV shell inside a real Niri session.
#
# Usage:
#   ./dev/refresh-shell.sh [--build] [--install] [--prefix=PATH] [--service=NAME]
#
# --build    cargo build --release (daemon + CLI + settings) first
# --install  install the freshly built binaries/helpers into PREFIX (default ~/.local)
# --service  systemd user unit to restart when active (default sigv-daemon.service)
#
# It refuses to run in the nested sandbox (use ./dev/reload-daemon.sh there).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DO_BUILD=0
DO_INSTALL=0
FORCE=0
NO_RESTART=0
PREFIX="${PREFIX:-$HOME/.local}"
SERVICE="sigv-daemon.service"
PROFILE="release"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --build) DO_BUILD=1; shift ;;
        --install) DO_INSTALL=1; shift ;;
        --prefix=*) PREFIX="${1#--prefix=}"; shift ;;
        --prefix) PREFIX="${2:?--prefix requires a path}"; shift 2 ;;
        --service=*) SERVICE="${1#--service=}"; shift ;;
        --service) SERVICE="${2:?--service requires a name}"; shift 2 ;;
        --force) FORCE=1; shift ;;
        --no-restart) NO_RESTART=1; shift ;;
        -h|--help)
            echo "Usage: $0 [--build] [--install] [--prefix=PATH] [--service=NAME] [--force] [--no-restart]"
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            exit 2
            ;;
    esac
done
PREFIX="${PREFIX/#\~/$HOME}"

if [[ "$NO_RESTART" != "1" ]]; then
    if [[ "${SIGV_ISOLATED:-}" == "1" && "$FORCE" != "1" ]]; then
        echo "[refresh] refusing inside SIGV_ISOLATED=1; use ./dev/reload-daemon.sh for nested sandbox" >&2
        exit 1
    fi
    if [[ -z "${NIRI_SOCKET:-}" && "$FORCE" != "1" ]]; then
        echo "[refresh] NIRI_SOCKET is unset; run this from inside the real Niri session (or pass --force)" >&2
        exit 1
    fi
    if [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
        echo "[refresh] WAYLAND_DISPLAY is unset; cannot start SIGV surfaces" >&2
        exit 1
    fi
fi

if [[ "$DO_BUILD" == "1" ]]; then
    echo "[refresh] building release binaries..."
    (cd "$REPO_ROOT" && cargo build --release --locked -p sigv-daemon -p sigv-cli -p sigv-settings)
fi

BIN_SRC="$REPO_ROOT/target/$PROFILE"
if [[ "$DO_INSTALL" == "1" ]]; then
    for bin in sigv-daemon sigv sigv-settings; do
        [[ -x "$BIN_SRC/$bin" ]] || { echo "[refresh] missing $BIN_SRC/$bin; run --build" >&2; exit 1; }
    done
    install -d "$PREFIX/bin" "${XDG_DATA_HOME:-$PREFIX/share}/sigv"
    install -m755 "$BIN_SRC/sigv-daemon" "$BIN_SRC/sigv" "$BIN_SRC/sigv-settings" "$PREFIX/bin/"
    install -m755 "$REPO_ROOT/contrib/niri/sigv-bt-keyboard" "$PREFIX/bin/sigv-bt-keyboard"
    install -m755 "$REPO_ROOT/contrib/niri/sigv-idle" "$PREFIX/bin/sigv-idle"
    DATA_DIR="${XDG_DATA_HOME:-$PREFIX/share}/sigv"
    rm -rf "$DATA_DIR/helpers"
    tar -C "$REPO_ROOT/helpers" --exclude=.venv --exclude=__pycache__ --exclude='*.pyc' -cf - . \
        | tar -C "$DATA_DIR" -xf - --one-top-level=helpers
    SCRIPTS_DIR="$PREFIX/share/sigv/scripts"
    mkdir -p "$SCRIPTS_DIR"
    for script in install.sh update.sh; do
        install -m755 "$REPO_ROOT/contrib/install/$script" "$SCRIPTS_DIR/.$script.new.$$"
        mv -f -- "$SCRIPTS_DIR/.$script.new.$$" "$SCRIPTS_DIR/$script"
    done
    echo "[refresh] installed binaries -> $PREFIX/bin, helpers -> $DATA_DIR/helpers, scripts -> $SCRIPTS_DIR"
fi
if [[ "$NO_RESTART" == "1" ]]; then
    echo "[refresh] --no-restart: install/build complete; shell left running"
    exit 0
fi

if [[ -x "$PREFIX/bin/sigv-daemon" ]]; then
    DAEMON_BIN="$PREFIX/bin/sigv-daemon"
    SIGV_BIN="$PREFIX/bin/sigv"
else
    DAEMON_BIN="$(command -v sigv-daemon || true)"
    SIGV_BIN="$(command -v sigv || true)"
fi
if [[ -z "$DAEMON_BIN" || ! -x "$DAEMON_BIN" ]]; then
    DAEMON_BIN="$BIN_SRC/sigv-daemon"
fi
if [[ -z "$SIGV_BIN" || ! -x "$SIGV_BIN" ]]; then
    SIGV_BIN="$BIN_SRC/sigv"
fi
[[ -x "$DAEMON_BIN" ]] || { echo "[refresh] sigv-daemon not found" >&2; exit 1; }
[[ -x "$SIGV_BIN" ]] || { echo "[refresh] sigv not found" >&2; exit 1; }

if [[ -n "${SIGV_RUNTIME_DIR:-}" ]]; then
    RUNTIME_DIR="$SIGV_RUNTIME_DIR"
elif [[ -n "${XDG_RUNTIME_DIR:-}" ]]; then
    RUNTIME_DIR="$XDG_RUNTIME_DIR/sigv"
else
    RUNTIME_DIR="/tmp/sigv-runtime"
fi
mkdir -p "$RUNTIME_DIR"
if command -v systemctl >/dev/null 2>&1 && systemctl --user is-active --quiet "$SERVICE"; then
    echo "[refresh] restarting systemd user unit $SERVICE"
    systemctl --user restart "$SERVICE"
else
    echo "[refresh] stopping current daemon (if any)"
    LOCK_FILE="$RUNTIME_DIR/daemon.lock"
    if [[ -S "$RUNTIME_DIR/cli.sock" ]]; then
        "$SIGV_BIN" --runtime-dir "$RUNTIME_DIR" shutdown >/dev/null 2>&1 || true
    fi
    # Wait for graceful shutdown to release daemon.lock before sending SIGTERM.
    waited=0
    while (( waited < 25 )); do
        if command -v flock >/dev/null 2>&1; then
            if flock -n "$LOCK_FILE" true 2>/dev/null; then
                break
            fi
        elif ! pgrep -x sigv-daemon >/dev/null 2>&1; then
            break
        fi
        sleep 0.1
        waited=$((waited + 1))
    done
    if pgrep -x sigv-daemon >/dev/null 2>&1; then
        pkill -TERM -x sigv-daemon 2>/dev/null || true
        waited=0
        while (( waited < 25 )); do
            if command -v flock >/dev/null 2>&1; then
                if flock -n "$LOCK_FILE" true 2>/dev/null; then
                    break
                fi
            elif ! pgrep -x sigv-daemon >/dev/null 2>&1; then
                break
            fi
            sleep 0.1
            waited=$((waited + 1))
        done
    fi
    if command -v flock >/dev/null 2>&1 && ! flock -n "$LOCK_FILE" true 2>/dev/null; then
        echo "[refresh] old sigv-daemon still holds $LOCK_FILE; aborting start" >&2
        exit 1
    fi
    rm -f -- "$RUNTIME_DIR/cli.sock"
    LOG="$RUNTIME_DIR/daemon.log"
    echo "[refresh] starting $DAEMON_BIN (log: $LOG)"
    nohup "$DAEMON_BIN" >"$LOG" 2>&1 &
    echo $! > "$RUNTIME_DIR/daemon.pid"
fi

alive=0
for _ in $(seq 1 50); do
    if "$SIGV_BIN" --runtime-dir "$RUNTIME_DIR" ping >/dev/null 2>&1; then
        alive=1
        break
    fi
    sleep 0.1
done
if [[ "$alive" -eq 1 ]]; then
    echo "[refresh] daemon is alive"
else
    echo "[refresh] daemon is not answering ping; tail $RUNTIME_DIR/daemon.log:" >&2
    tail -n 30 "$RUNTIME_DIR/daemon.log" >&2 || true
    exit 1
fi
if [[ "$DO_INSTALL" == "1" && -x "$PREFIX/bin/sigv-idle" ]]; then
    "$PREFIX/bin/sigv-idle" --restart >/dev/null 2>&1 || true
fi
echo "[refresh] done · sigv doctor · sigv status"
