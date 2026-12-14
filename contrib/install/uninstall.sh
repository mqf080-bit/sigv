#!/usr/bin/env bash
# SIGV uninstall.
#
# Default policy:
#   - remove SIGV-owned files and generated Niri includes;
#   - keep ~/.config/sigv, user Niri config, caches/history, SDDM, Niri, and packages.
#
# Optional:
#   --purge           also remove ~/.config/sigv and SIGV cache/log files
#   --remove-deps     remove only packages recorded as newly installed by SIGV,
#                     and only when no other package/session requires them
#   --remove-session  VM-only: remove an installer-created Niri/SDDM stack
set -euo pipefail

STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_DIR="$STATE_HOME/sigv"
MANIFEST="$STATE_DIR/install-manifest.tsv"
PREFIX=""
PURGE=0
REMOVE_DEPS=0
REMOVE_SESSION=0
DRY_RUN=0
ASSUME_YES=0
FORCE=0
STAMP="$(date +%Y%m%d-%H%M%S)"
BACKUP_DIR="$STATE_DIR/backups/uninstall-$STAMP"

log()  { printf '[uninstall] %s\n' "$*"; }
warn() { printf '[uninstall] WARNING: %s\n' "$*" >&2; }
die()  { printf '[uninstall] ERROR: %s\n' "$*" >&2; exit 1; }

usage() {
    cat <<'EOF'
Usage: uninstall.sh [OPTIONS]

Options:
  --prefix PATH     SIGV user prefix (normally read from the manifest).
  --purge           Remove SIGV config and SIGV cache/log files.
  --remove-deps     Remove packages recorded as newly installed by install.sh,
                    if nothing else requires them.
  --remove-session  VM-only: disable/remove an installer-created SDDM/Niri stack.
  --force           Allow --remove-session while Niri is running.
  --yes             Pass --noconfirm to pacman.
  --dry-run         Print actions without changing anything.
  -h, --help        Show this message.
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix) PREFIX="${2:?--prefix needs a path}"; shift ;;
        --prefix=*) PREFIX="${1#--prefix=}" ;;
        --purge) PURGE=1 ;;
        --remove-deps) REMOVE_DEPS=1 ;;
        --remove-session) REMOVE_SESSION=1 ;;
        --force) FORCE=1 ;;
        --yes) ASSUME_YES=1 ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1" ;;
    esac
    shift
done

[[ -f "$MANIFEST" ]] || die "manifest not found: $MANIFEST (was SIGV installed with this profile?)"
need_cmd() { command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"; }
need_cmd sha256sum
need_cmd awk

ROOT_CMD=()
if [[ "$REMOVE_DEPS" -eq 1 || "$REMOVE_SESSION" -eq 1 ]]; then
    if [[ "$EUID" -eq 0 ]]; then
        ROOT_CMD=()
    elif command -v sudo >/dev/null 2>&1; then
        ROOT_CMD=(sudo)
    else
        die "sudo is required for --remove-deps or --remove-session"
    fi
fi

if [[ -z "$PREFIX" ]]; then
    PREFIX="$(awk -F '\t' '$1 == "prefix" {print $2; exit}' "$MANIFEST")"
fi
PREFIX="${PREFIX:-$HOME/.local}"
[[ "$PREFIX" = /* ]] || die "prefix must be absolute: $PREFIX"

if [[ "$REMOVE_SESSION" -eq 1 ]] && pgrep -x niri >/dev/null 2>&1 && [[ "$FORCE" -eq 0 ]]; then
    die "Niri is running; log out before --remove-session (or pass --force in a disposable VM)"
fi

# Known shared packages are never removed by --remove-deps. --remove-session only
# touches the session stack itself, not Dolphin/Breeze/fonts/portals.
is_shared_pkg() {
    case "$1" in
        niri|sddm|xdg-desktop-portal*|xdg-utils|polkit*|dolphin*|breeze*|papirus-icon-theme|\
        noto-fonts*|ttf-*|otf-*|pipewire*|wireplumber|swayidle|brightnessctl|cliphist|\
        wl-clipboard|wofi|grim|slurp|swappy|hyprpicker|kitty|python|curl|tar|qt6-*|plasma-integration)
            return 0 ;;
        *) return 1 ;;
    esac
}

safe_path() {
    case "$1" in
        */../*|*/..|../*|..) return 1 ;;
        "$HOME"/*|"$PREFIX"/*) return 0 ;;
        *) return 1 ;;
    esac
}

remove_file_if_unchanged() {
    local path="$1" expected="$2"
    [[ -e "$path" ]] || return 0
    safe_path "$path" || { warn "skip outside-home path: $path"; return 0; }
    if [[ -f "$path" && -n "$expected" ]]; then
        local actual
        actual="$(sha256sum "$path" | awk '{print $1}')"
        if [[ "$actual" != "$expected" ]]; then
            warn "kept user-modified file: $path"
            return 0
        fi
    fi
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "would remove $path"
    else
        rm -f -- "$path"
        log "removed $path"
    fi
}

remove_dir_if_owned() {
    local path="$1"
    [[ -d "$path" ]] || return 0
    safe_path "$path" || { warn "skip outside-home dir: $path"; return 0; }
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "would remove directory $path"
    else
        rm -rf -- "$path"
        log "removed directory $path"
    fi
}

backup_config() {
    local src="$1"
    [[ -f "$src" ]] || return 0
    local dest="$BACKUP_DIR/${src#/}"
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "would back up $src -> $dest"
        return 0
    fi
    mkdir -p "$(dirname "$dest")"
    cp -a "$src" "$dest"
}

remove_niri_managed_lines() {
    local kdl="$CONFIG_HOME/niri/config.kdl"
    [[ -f "$kdl" ]] || return 0
    backup_config "$kdl"
    local tmp="$STATE_DIR/niri-uninstall.$STAMP"
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "would remove SIGV markers/includes from $kdl"
        return 0
    fi
    awk '
        /^[[:space:]]*\/\/ >>> sigv-(outputs|input) >>>/ { skip=1; next }
        /^[[:space:]]*\/\/ <<< sigv-(outputs|input) <<</ { skip=0; next }
        skip { next }
        /^[[:space:]]*include([[:space:]].*)?["'"'"']sigv-(theme|input)\.kdl["'"'"']/ { next }
        { print }
    ' "$kdl" > "$tmp"
    mv "$tmp" "$kdl"
    log "removed SIGV include/marker lines from $kdl"
}

stop_sigv_processes() {
    local sigv="$PREFIX/bin/sigv"
    local uid
    uid="$(id -u)"
    local runtime_dir
    if [[ -n "${SIGV_RUNTIME_DIR:-}" ]]; then
        runtime_dir="$SIGV_RUNTIME_DIR"
    elif [[ -n "${XDG_RUNTIME_DIR:-}" ]]; then
        runtime_dir="$XDG_RUNTIME_DIR/sigv"
    else
        runtime_dir="/tmp/sigv-runtime"
    fi
    local runtime_lock="$runtime_dir/daemon.lock"
    local sigv_cmd=("$sigv" --runtime-dir "$runtime_dir")

    if command -v systemctl >/dev/null 2>&1 \
        && (systemctl --user is-active --quiet sigv-daemon.service 2>/dev/null \
            || systemctl --user is-enabled --quiet sigv-daemon.service 2>/dev/null); then
        if [[ "$DRY_RUN" -eq 1 ]]; then
            log "would disable and stop systemd user unit sigv-daemon.service"
        else
            systemctl --user disable --now sigv-daemon.service >/dev/null 2>&1 || true
            log "stopped and disabled sigv-daemon.service"
        fi
    fi

    if [[ -x "$sigv" ]] && "${sigv_cmd[@]}" ping >/dev/null 2>&1; then
        if [[ "$DRY_RUN" -eq 1 ]]; then
            log "would shut down sigv-daemon"
        else
            "${sigv_cmd[@]}" shutdown >/dev/null 2>&1 || true
            local i
            for i in $(seq 1 25); do
                if command -v flock >/dev/null 2>&1 && [[ -f "$runtime_lock" ]]; then
                    flock -n "$runtime_lock" true 2>/dev/null && break
                elif ! pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
                    break
                fi
                sleep 0.1
            done
            if pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
                pkill -u "$uid" -TERM -x sigv-daemon 2>/dev/null || true
            fi
            log "shut down sigv-daemon"
        fi
    elif [[ "$DRY_RUN" -eq 0 ]] && pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
        pkill -u "$uid" -TERM -x sigv-daemon 2>/dev/null || true
        log "sent SIGTERM to sigv-daemon"
    fi
    if [[ "$DRY_RUN" -eq 0 ]]; then
        pkill -u "$uid" -f "$PREFIX/bin/sigv-idle" 2>/dev/null || true
        pkill -u "$uid" -f "swayidle.*sigv-idle" 2>/dev/null || true
    fi
}

remove_packages() {
    local mode="$1"
    [[ -f "$MANIFEST" ]] || return 0
    command -v pacman >/dev/null 2>&1 || { warn "pacman unavailable; skipping package removal"; return 0; }
    local args=(-Rns)
    [[ "$ASSUME_YES" -eq 1 ]] && args+=(--noconfirm)

    while IFS=$'\t' read -r kind name version; do
        [[ "$kind" == "package_installed" ]] || continue
        if ! pacman -Q "$name" >/dev/null 2>&1; then
            continue
        fi
        if [[ "$mode" == "session" ]]; then
            case "$name" in
                niri|sddm) ;;
                *) continue ;;
            esac
        else
            is_shared_pkg "$name" && { log "keeping shared package: $name"; continue; }
            local required_by
            required_by="$(LC_ALL=C pacman -Qi "$name" | awk -F': ' '/^Required By/{print $2; exit}')"
            if [[ -n "$required_by" && "$required_by" != "None" ]]; then
                log "keeping required package: $name (required by $required_by)"
                continue
            fi
        fi
        if [[ "$DRY_RUN" -eq 1 ]]; then
            log "would remove package $name"
        else
            log "removing package $name"
            "${ROOT_CMD[@]}" pacman "${args[@]}" "$name" || warn "package removal failed: $name"
        fi
    done < "$MANIFEST"
}

disable_installer_sddm() {
    [[ "$REMOVE_SESSION" -eq 1 ]] || return 0
    command -v systemctl >/dev/null 2>&1 || return 0
    local dm=""
    if [[ -L /etc/systemd/system/display-manager.service ]]; then
        dm="$(basename "$(readlink -f /etc/systemd/system/display-manager.service)" .service)"
    fi
    if [[ "$dm" == "sddm" ]]; then
        if [[ "$DRY_RUN" -eq 1 ]]; then
            log "would disable sddm"
        else
            "${ROOT_CMD[@]}" systemctl disable sddm || warn "could not disable sddm"
            log "disabled sddm"
        fi
    fi
    if [[ "$DRY_RUN" -eq 0 ]]; then
        local target
        target="$(systemctl get-default 2>/dev/null || true)"
        if [[ "$target" == "graphical.target" ]]; then
            "${ROOT_CMD[@]}" systemctl set-default multi-user.target || true
        fi
    fi
}

purge_user_data() {
    [[ "$PURGE" -eq 1 ]] || return 0
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "would remove $CONFIG_HOME/sigv, $HOME/.cache/sigv-daemon.log, $HOME/.cache/sigv-idle.log"
        return 0
    fi
    rm -rf -- "$CONFIG_HOME/sigv"
    rm -f -- "$HOME/.cache/sigv-daemon.log" "$HOME/.cache/sigv-idle.log"
    log "removed SIGV config and logs (clipboard history was preserved)"
}

# Stop running SIGV processes BEFORE deleting $PREFIX/bin/sigv so graceful shutdown works.
stop_sigv_processes

# Remove files/directories/generated paths recorded by install.sh.
while IFS=$'\t' read -r kind a b c d; do
    case "$kind" in
        file) remove_file_if_unchanged "$a" "$b" ;;
        dir) remove_dir_if_owned "$a" ;;
        generated) remove_file_if_unchanged "$a" "" ;;
        config_fresh) log "keeping Niri config: $a" ;;
        *) ;;
    esac
done < "$MANIFEST"

remove_niri_managed_lines
disable_installer_sddm
purge_user_data

if [[ "$REMOVE_DEPS" -eq 1 ]]; then
    remove_packages deps
fi
if [[ "$REMOVE_SESSION" -eq 1 ]]; then
    remove_packages session
fi

if [[ "$DRY_RUN" -eq 0 ]]; then
    mkdir -p "$STATE_DIR"
    mv "$MANIFEST" "$STATE_DIR/install-manifest.removed-$STAMP"
    log "manifest archived: $STATE_DIR/install-manifest.removed-$STAMP"
fi

log "done"
log "user configuration and the Niri/SDDM stack were kept unless explicitly removed"
