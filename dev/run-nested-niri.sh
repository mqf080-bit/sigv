#!/usr/bin/env bash
# Launch an isolated nested Niri 26.04 window inside KDE Plasma (Wayland)
# with private D-Bus session, mock services, and SIGV dev config.
#
# Usage:
#   ./dev/run-nested-niri.sh [--release] [--no-build] [--no-mock-bus] [--live-sys | --live=DOMAINS]
#
# Live-domain passthrough examples (keeps XDG_CONFIG_HOME & KDE isolated):
#   --live-sys                 Safe host passthrough: audio,media,tray,power
#   --live=audio,media,tray    Custom comma-separated allowlist (audio,backlight,media,tray,net,bt,power,all)

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DO_BUILD=1
BUILD_PROFILE="debug"
export SIGV_WITH_MOCK_BUS=1
LIVE_DOMAINS=""

for arg in "$@"; do
    case "$arg" in
        --release) BUILD_PROFILE="release" ;;
        --no-build) DO_BUILD=0 ;;
        --no-mock-bus) export SIGV_WITH_MOCK_BUS=0 ;;
        --live-sys) LIVE_DOMAINS="audio,media,tray,power" ;;
        --live=*) LIVE_DOMAINS="${arg#--live=}" ;;
        -h|--help)
            echo "Usage: $0 [--release] [--no-build] [--no-mock-bus] [--live-sys | --live=DOMAINS]"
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

SANDBOX_ROOT="$(mktemp -d /tmp/sigv-dev-XXXXXX)"
cleanup() {
    if [[ "$(readlink /tmp/sigv-dev-latest 2>/dev/null || true)" == "$SANDBOX_ROOT" ]]; then
        rm -f /tmp/sigv-dev-latest
    fi
    if [[ "${SIGV_KEEP_SANDBOX:-0}" != "1" ]]; then
        rm -rf "$SANDBOX_ROOT"
    else
        echo "[sigv-dev] kept sandbox directory: $SANDBOX_ROOT"
    fi
}
trap cleanup EXIT

mkdir -p "$SANDBOX_ROOT/config/sigv" "$SANDBOX_ROOT/runtime" "$SANDBOX_ROOT/logs"
cp "$REPO_ROOT/dev/fixtures/sigv/"*.toml "$SANDBOX_ROOT/config/sigv/"

# Seed a real local wallpaper into the nested sandbox when available so native blur is immediately visible.
DEFAULT_WALL="$REPO_ROOT/Wallpapers/wallhaven-w55m8x.jpg"
if [[ -f "$DEFAULT_WALL" ]]; then
    printf 'wallpaper = "%s"\n' "$DEFAULT_WALL" >> "$SANDBOX_ROOT/config/sigv/theme.toml"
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
echo "[sigv-dev] sandbox: $SANDBOX_ROOT (host KDE & xdg-desktop-portal-kde untouched)"
if [[ -n "$LIVE_DOMAINS" ]]; then
    echo "[sigv-dev] hardware policy: HYBRID live=[$LIVE_DOMAINS] (unlisted domains remain mocked)"
else
    echo "[sigv-dev] hardware policy: FULL ISOLATION (all hardware mocked)"
fi

# Isolate nested apps from host KDE X11/D-Bus fcitx env hooks that are absent on this private bus.
unset GTK_IM_MODULE QT_IM_MODULE XMODIFIERS SDL_IM_MODULE GLFW_IM_MODULE

# IMPORTANT: Never pass `--session` to nested niri!
exec dbus-run-session -- niri -c "$REPO_ROOT/dev/niri-dev.kdl" -- "$REPO_ROOT/dev/nested-entry.sh"
