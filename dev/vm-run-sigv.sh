#!/usr/bin/env bash
# Zero-copy VM runner for the Arch + Niri 26.04 test VM (with virtiofs mount at /mnt/sigv).
#
# Usage (inside the guest VM):
#   /mnt/sigv/dev/vm-run-sigv.sh [--debug] [--install-kdl] [--restart]
#
# What it does:
#   1. Symlinks sigv-daemon, sigv, and sigv-settings from /mnt/sigv/target/{release,debug}
#      into ~/.local/bin/ so Niri keybinds always invoke the latest host-built binaries.
#   2. Seeds ~/.config/sigv/*.toml (and a default wallpaper if available) on first run.
#   3. With --install-kdl, backs up ~/.config/niri/config.kdl and installs dev/niri-vm.kdl.
#   4. When run inside a live Wayland/Niri session, restarts sigv-daemon cleanly with
#      SIGV_ISOLATED=0 (full live hardware integration inside the safe VM).

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="release"
INSTALL_KDL=0
DO_RESTART=1

for arg in "$@"; do
    case "$arg" in
        --debug) PROFILE="debug" ;;
        --release) PROFILE="release" ;;
        --install-kdl) INSTALL_KDL=1 ;;
        --no-restart) DO_RESTART=0 ;;
        -h|--help)
            echo "Usage: $0 [--debug|--release] [--install-kdl] [--no-restart]"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

BIN_DIR="$REPO_ROOT/target/$PROFILE"
if [[ ! -x "$BIN_DIR/sigv-daemon" ]]; then
    ALT="debug"
    [[ "$PROFILE" == "debug" ]] && ALT="release"
    if [[ -x "$REPO_ROOT/target/$ALT/sigv-daemon" ]]; then
        echo "[sigv-vm] $PROFILE binary not found; falling back to $ALT"
        BIN_DIR="$REPO_ROOT/target/$ALT"
    else
        echo "[sigv-vm] ERROR: no built binaries under $REPO_ROOT/target/{release,debug}." >&2
        echo "[sigv-vm] Build on host first: cargo build --release -p sigv-daemon -p sigv-cli -p sigv-settings" >&2
        exit 1
    fi
fi

mkdir -p "$HOME/.local/bin" "$HOME/.config/sigv" "$HOME/.config/niri" "$HOME/Pictures/Screenshots"
ln -sfn "$BIN_DIR/sigv-daemon" "$HOME/.local/bin/sigv-daemon"
ln -sfn "$BIN_DIR/sigv" "$HOME/.local/bin/sigv"
ln -sfn "$BIN_DIR/sigv-settings" "$HOME/.local/bin/sigv-settings"
ln -sfn "$REPO_ROOT/contrib/niri/sigv-bt-keyboard" "$HOME/.local/bin/sigv-bt-keyboard"
ln -sfn "$REPO_ROOT/contrib/niri/sigv-idle" "$HOME/.local/bin/sigv-idle"
echo "[sigv-vm] linked binaries from $BIN_DIR -> ~/.local/bin/"

# Seed initial TOML config on first run (never overwrite user edits afterwards)
if [[ ! -f "$HOME/.config/sigv/theme.toml" ]]; then
    cp "$REPO_ROOT/dev/fixtures/sigv/"*.toml "$HOME/.config/sigv/"
    DEFAULT_WALL="$REPO_ROOT/Wallpapers/wallhaven-w55m8x.jpg"
    if [[ -f "$DEFAULT_WALL" ]]; then
        printf 'wallpaper = "%s"\n' "$DEFAULT_WALL" >> "$HOME/.config/sigv/theme.toml"
    fi
    echo "[sigv-vm] seeded initial ~/.config/sigv/*.toml"
fi

if [[ "$INSTALL_KDL" == "1" ]]; then
    TARGET_KDL="$HOME/.config/niri/config.kdl"
    if [[ -f "$TARGET_KDL" ]]; then
        cp "$TARGET_KDL" "$TARGET_KDL.bak.$(date +%Y%m%d-%H%M%S)"
    fi
    cp "$REPO_ROOT/dev/niri-vm.kdl" "$TARGET_KDL"
    echo "[sigv-vm] installed ~/.config/niri/config.kdl"
fi

if [[ "$DO_RESTART" == "1" ]]; then
    if [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
        pkill -x sigv-daemon 2>/dev/null || true
        sleep 0.2
        LOG_FILE="/tmp/sigv-vm-daemon.log"
        SIGV_REPO_ROOT="$REPO_ROOT" SIGV_ISOLATED=0 \
            nohup "$HOME/.local/bin/sigv-daemon" >"$LOG_FILE" 2>&1 &
        echo "[sigv-vm] sigv-daemon started in LIVE mode (pid=$!, log=$LOG_FILE)"
    else
        echo "[sigv-vm] WAYLAND_DISPLAY is unset (TTY mode). Run 'niri-session' to start Niri + SIGV."
    fi
fi
