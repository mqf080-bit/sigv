#!/usr/bin/env bash
# Launch an isolated nested Niri 26.04 window inside KDE Plasma (Wayland)
# with private D-Bus session, mock services, and SIGV dev config.
#
# Usage:
#   ./dev/run-nested-niri.sh [--release] [--no-build] [--no-mock-bus] [--live-sys | --live=DOMAINS]
#                              [--reset-sandbox] [--sandbox-dir=DIR]
#
# Live-domain passthrough examples (keeps XDG_CONFIG_HOME & KDE isolated):
#   --live-sys                 Safe host passthrough: audio,media,tray,power
#   --live=audio,media,tray    Custom comma-separated allowlist (audio,backlight,media,tray,net,bt,power,all)
#
# The sandbox config persists at target/nested-niri-sandbox across restarts, so SIGV
# settings survive a nested-session restart. `--reset-sandbox` reseeds fixtures;
# `--sandbox-dir=DIR` runs a second/isolated sandbox elsewhere.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DO_BUILD=1
BUILD_PROFILE="debug"
export SIGV_WITH_MOCK_BUS=1
LIVE_DOMAINS=""
RESET_SANDBOX=0
SANDBOX_ROOT="${SIGV_NESTED_SANDBOX_DIR:-$REPO_ROOT/target/nested-niri-sandbox}"

for arg in "$@"; do
    case "$arg" in
        --release) BUILD_PROFILE="release" ;;
        --no-build) DO_BUILD=0 ;;
        --no-mock-bus) export SIGV_WITH_MOCK_BUS=0 ;;
        --live-sys) LIVE_DOMAINS="audio,media,tray,power" ;;
        --live=*) LIVE_DOMAINS="${arg#--live=}" ;;
        --reset-sandbox) RESET_SANDBOX=1 ;;
        --sandbox-dir=*) SANDBOX_ROOT="${arg#--sandbox-dir=}" ;;
        -h|--help)
            echo "Usage: $0 [--release] [--no-build] [--no-mock-bus] [--live-sys | --live=DOMAINS] [--reset-sandbox] [--sandbox-dir=DIR]"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

if [[ "$DO_BUILD" == "1" ]]; then
    echo "[sigv-dev] building sigv-daemon, sigv-cli & sigv-settings ($BUILD_PROFILE)..."
    if [[ "$BUILD_PROFILE" == "release" ]]; then
        (cd "$REPO_ROOT" && cargo build --release -p sigv-daemon -p sigv-cli -p sigv-settings)
    else
        (cd "$REPO_ROOT" && cargo build -p sigv-daemon -p sigv-cli -p sigv-settings)
    fi
fi

mkdir -p "$SANDBOX_ROOT"
SANDBOX_ROOT="$(realpath "$SANDBOX_ROOT")"
if [[ -z "$SANDBOX_ROOT" || "$SANDBOX_ROOT" == "/" ]]; then
    echo "[sigv-dev] refusing unsafe sandbox directory: '$SANDBOX_ROOT'" >&2
    exit 1
fi

# Guard against pointing --sandbox-dir at a non-empty unrelated directory.
SANDBOX_MARKER="$SANDBOX_ROOT/.sigv-nested-sandbox"
if [[ ! -f "$SANDBOX_MARKER" ]]; then
    if [[ -n "$(ls -A "$SANDBOX_ROOT" 2>/dev/null || true)" ]]; then
        echo "[sigv-dev] refusing non-empty directory without $SANDBOX_MARKER: $SANDBOX_ROOT" >&2
        exit 1
    fi
    touch "$SANDBOX_MARKER"
fi

# One persistent sandbox per directory; a second live session would share sockets/config.
SESSION_PID_FILE="$SANDBOX_ROOT/session.pid"
if [[ -f "$SESSION_PID_FILE" ]]; then
    OLD_PID="$(cat "$SESSION_PID_FILE" 2>/dev/null || true)"
    if [[ "$OLD_PID" =~ ^[0-9]+$ && -d "/proc/$OLD_PID" ]]; then
        OLD_CMD="$(tr '\0' ' ' < "/proc/$OLD_PID/cmdline" 2>/dev/null || true)"
        if [[ "$OLD_CMD" == *"run-nested-niri"* ]]; then
            echo "[sigv-dev] another nested session is already running (pid $OLD_PID) in $SANDBOX_ROOT" >&2
            exit 1
        fi
    fi
fi
printf '%s\n' "$$" > "$SESSION_PID_FILE"
cleanup() {
    if [[ "$(cat "$SESSION_PID_FILE" 2>/dev/null || true)" == "$$" ]]; then
        rm -f "$SESSION_PID_FILE"
    fi
    if [[ "$(readlink /tmp/sigv-dev-latest 2>/dev/null || true)" == "$SANDBOX_ROOT" ]]; then
        rm -f /tmp/sigv-dev-latest
    fi
    echo "[sigv-dev] sandbox kept: $SANDBOX_ROOT (reset: --reset-sandbox)"
}
trap cleanup EXIT

if [[ "$RESET_SANDBOX" == "1" ]]; then
    echo "[sigv-dev] resetting sandbox config/runtime/logs in $SANDBOX_ROOT"
    rm -rf "$SANDBOX_ROOT/config" "$SANDBOX_ROOT/runtime" "$SANDBOX_ROOT/logs" "$SANDBOX_ROOT/env.sh"
    rm -f "$SANDBOX_ROOT/daemon.pid" "$SANDBOX_ROOT/mock-bus.pid"
fi

mkdir -p "$SANDBOX_ROOT/config/sigv" "$SANDBOX_ROOT/logs"
rm -rf "$SANDBOX_ROOT/runtime"
mkdir -p "$SANDBOX_ROOT/runtime"

# Seed the fixture TOMLs once, then keep user edits across nested-session restarts.
SEED_MARKER="$SANDBOX_ROOT/config/sigv/.sigv-sandbox-seeded"
if [[ ! -f "$SEED_MARKER" ]]; then
    if ! compgen -G "$SANDBOX_ROOT/config/sigv/*.toml" >/dev/null; then
        cp "$REPO_ROOT/dev/fixtures/sigv/"*.toml "$SANDBOX_ROOT/config/sigv/"
        # Seed a real local wallpaper into the nested sandbox when available.
        DEFAULT_WALL="$REPO_ROOT/Wallpapers/wallhaven-w55m8x.jpg"
        if [[ -f "$DEFAULT_WALL" ]]; then
            printf 'wallpaper = "%s"\n' "$DEFAULT_WALL" >> "$SANDBOX_ROOT/config/sigv/theme.toml"
        fi
    fi
    touch "$SEED_MARKER"
fi

# Mirror the production Niri session: a real config.kdl next to the daemon-generated
# `sigv-theme.kdl` include (focus-ring/border follow SIGV polarity, live-reloaded).
# Seed once, then preserve it so output/input KDL written by sigv-settings survives
# restarts. Use --reset-sandbox to re-seed from dev/niri-dev.kdl.
NIRI_CONFIG="$SANDBOX_ROOT/config/niri/config.kdl"
mkdir -p "$SANDBOX_ROOT/config/niri"
if [[ ! -f "$NIRI_CONFIG" ]]; then
    cp "$REPO_ROOT/dev/niri-dev.kdl" "$NIRI_CONFIG"
fi
if ! grep -qE '^[[:space:]]*include[[:space:]]+optional=true[[:space:]]+"sigv-theme\.kdl"' "$NIRI_CONFIG"; then
    cat >> "$NIRI_CONFIG" <<'NIRI_THEME_EOF'

// SIGV daemon-generated focus-ring/border colors (merged per-property on reload).
include optional=true "sigv-theme.kdl"
NIRI_THEME_EOF
fi

export SIGV_REPO_ROOT="$REPO_ROOT"
export SIGV_DEV_ROOT="$SANDBOX_ROOT"
export XDG_CONFIG_HOME="$SANDBOX_ROOT/config"
export SIGV_RUNTIME_DIR="$SANDBOX_ROOT/runtime"
export SIGV_ISOLATED=1
export SIGV_LIVE_DOMAINS="$LIVE_DOMAINS"
if [[ -n "$LIVE_DOMAINS" && -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
    export SIGV_HOST_SESSION_BUS="$DBUS_SESSION_BUS_ADDRESS"
else
    unset SIGV_HOST_SESSION_BUS
fi
export SIGV_DAEMON_BIN="$REPO_ROOT/target/$BUILD_PROFILE/sigv-daemon"
export SIGV_BIN="$REPO_ROOT/target/$BUILD_PROFILE/sigv"
export SIGV_SETTINGS_BIN="$REPO_ROOT/target/$BUILD_PROFILE/sigv-settings"

echo "[sigv-dev] launching nested niri 26.04 (Mod = Alt, Alt+Shift+E to exit)..."
echo "[sigv-dev] sandbox: $SANDBOX_ROOT (persistent; host KDE & xdg-desktop-portal-kde untouched)"
if [[ -n "$LIVE_DOMAINS" ]]; then
    echo "[sigv-dev] hardware policy: HYBRID live=[$LIVE_DOMAINS] (unlisted domains remain mocked)"
else
    echo "[sigv-dev] hardware policy: FULL ISOLATION (all hardware mocked)"
fi
case ",$LIVE_DOMAINS," in
    *",battery,"*|*",power,"*|*",all,"*) ;;
    *) echo "[sigv-dev] battery mocked (BAT 76%); add 'battery' (read-only) to --live=... for the real battery" ;;
esac

# Isolate nested apps from host KDE X11/D-Bus fcitx env hooks that are absent on this private bus.
unset GTK_IM_MODULE QT_IM_MODULE XMODIFIERS SDL_IM_MODULE GLFW_IM_MODULE

# Match the production Niri session so Dolphin/Qt6 apps use SIGV's isolated qt6ct
# palette and the Plasma application menu (open-with) inside the sandbox.
export XDG_MENU_PREFIX=plasma-
export QT_QPA_PLATFORMTHEME=qt6ct
export QT_QPA_PLATFORM="wayland;xcb"

# IMPORTANT: Never pass `--session` to nested niri!
dbus-run-session -- niri -c "$NIRI_CONFIG" -- "$REPO_ROOT/dev/nested-entry.sh"
