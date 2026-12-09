#!/usr/bin/env bash
# SIGV install / update entry point.
#
# Designed for a fresh Arch Linux user session. It installs a downloaded release
# bundle, never compiles Rust, and records every file/package/session change in a
# manifest for uninstall.sh.
#
# Typical fresh VM (run as the desktop user, not root):
#   ./install.sh --with-session --yes
#
# Run from an extracted release bundle, or point at a GitHub tarball:
#   ./install.sh --release-url https://github.com/.../sigv-x.y.z-x86_64.tar.gz --with-session --yes
#
# If no bundle is supplied, the latest GitHub release is downloaded and verified.
set -euo pipefail

REPO_SLUG="${SIGV_REPO_SLUG:-mqf080-bit/sigv}"
PREFIX="${PREFIX:-$HOME/.local}"
WITH_SESSION=0
NO_DEPS=0
ASSUME_YES=0
DRY_RUN=0
IS_UPDATE=0
RESTART=0
BUNDLE_DIR=""
RELEASE_URL=""
EXPECTED_SHA256=""

usage() {
    cat <<'EOF'
Usage: install.sh [OPTIONS]

Options:
  --with-session       Install Niri/SDDM + Dolphin/Polkit/Breeze/fonts/portals and
                       write the default user session configuration.
  --no-deps            Do not invoke pacman; install only SIGV files.
  --bundle PATH        Extracted release directory or .tar.gz.
  --release-url URL    Release tarball to download (default: latest GitHub release).
  --sha256 HEX         Expected tarball SHA-256.
  --prefix PATH        User prefix (default: ~/.local).
  --update             Update SIGV files; keep existing configuration.
  --restart            Restart sigv-daemon after an update when it is running.
  --yes                Pass --noconfirm to pacman.
  --dry-run            Print the plan without changing anything.
  -h, --help           Show this message.
EOF
}

log()  { printf '[install] %s\n' "$*"; }
warn() { printf '[install] WARNING: %s\n' "$*" >&2; }
die()  { printf '[install] ERROR: %s\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
    case "$1" in
        --with-session) WITH_SESSION=1 ;;
        --no-deps) NO_DEPS=1 ;;
        --bundle) BUNDLE_DIR="${2:?--bundle needs a path}"; shift ;;
        --bundle=*) BUNDLE_DIR="${1#--bundle=}" ;;
        --release-url) RELEASE_URL="${2:?--release-url needs a URL}"; shift ;;
        --release-url=*) RELEASE_URL="${1#--release-url=}" ;;
        --sha256) EXPECTED_SHA256="${2:?--sha256 needs a digest}"; shift ;;
        --sha256=*) EXPECTED_SHA256="${1#--sha256=}" ;;
        --prefix) PREFIX="${2:?--prefix needs a path}"; shift ;;
        --prefix=*) PREFIX="${1#--prefix=}" ;;
        --update) IS_UPDATE=1 ;;
        --restart) RESTART=1 ;;
        --yes) ASSUME_YES=1 ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1" ;;
    esac
    shift
done

PREFIX="${PREFIX/#\~/$HOME}"
[[ "$PREFIX" = /* ]] || die "--prefix must be absolute after expansion: $PREFIX"
[[ "$EUID" -ne 0 ]] || die "run as the target desktop user, not root (root-owned config files break the session)"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
STATE_DIR="$STATE_HOME/sigv"
BACKUP_ROOT="$STATE_DIR/backups"
MANIFEST="$STATE_DIR/install-manifest.tsv"
STAMP="$(date +%Y%m%d-%H%M%S)"
BACKUP_DIR="$BACKUP_ROOT/$STAMP"
TMP_DIR="$(mktemp -d /tmp/sigv-install.XXXXXX)"
MANIFEST_RECORDS="$TMP_DIR/manifest.records"
PACMAN_BEFORE="$TMP_DIR/pacman.before"
TARBALL=""

cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT

ROOT_CMD=()
if [[ "$EUID" -eq 0 ]]; then
    ROOT_CMD=()
elif command -v sudo >/dev/null 2>&1; then
    ROOT_CMD=(sudo)
else
    die "sudo is required for --with-session / package installation"
fi

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

run_root() {
    printf '[install] root: %q ' "${ROOT_CMD[@]}" 2>/dev/null || true
    printf '%q ' "$@"
    printf '\n'
    "${ROOT_CMD[@]}" "$@"
}

record_dir() {
    printf 'dir\t%s\n' "$1" >> "$MANIFEST_RECORDS"
}

record_file() {
    local path="$1"
    [[ -f "$path" ]] || return 0
    local hash
    hash="$(sha256sum "$path" | awk '{print $1}')"
    printf 'file\t%s\t%s\n' "$path" "$hash" >> "$MANIFEST_RECORDS"
}

record_generated() {
    printf 'generated\t%s\n' "$1" >> "$MANIFEST_RECORDS"
}

record_modified() {
    printf 'modified\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >> "$MANIFEST_RECORDS"
}

backup_file() {
    local path="$1"
    [[ -e "$path" ]] || return 0
    [[ -f "$path" ]] || die "refusing to overwrite non-file: $path"
    local rel="${path#/}"
    local dest="$BACKUP_DIR/$rel"
    mkdir -p "$(dirname "$dest")"
    cp -a "$path" "$dest"
}

record_modified_path() {
    local path="$1" backup="$2" before="$3"
    local after=""
    [[ -f "$path" ]] && after="$(sha256sum "$path" | awk '{print $1}')"
    record_modified "$path" "$backup" "$before" "$after"
}

write_generated() {
    local path="$1"
    local before="" backup=""
    if [[ -f "$path" ]]; then
        before="$(sha256sum "$path" | awk '{print $1}')"
        backup_file "$path" || true
        backup="$BACKUP_DIR/${path#/}"
    fi
    mkdir -p "$(dirname "$path")"
    cat > "$path"
    record_file "$path"
    if [[ -n "$backup" ]]; then
        record_modified_path "$path" "$backup" "$before"
    fi
}

ensure_line() {
    local file="$1" line="$2"
    if ! grep -qxF "$line" "$file"; then
        printf '\n%s\n' "$line" >> "$file"
    fi
}

ensure_niri_include() {
    local file="$1" name="$2"
    if ! grep -Eq "^[[:space:]]*include([[:space:]].*)?[\"']${name}[\"']" "$file"; then
        printf '\ninclude optional=true "%s"\n' "$name" >> "$file"
    fi
}

download_release() {
    need_cmd curl
    need_cmd tar
    need_cmd sha256sum
    local url="$RELEASE_URL"
    local sums_url=""
    if [[ -z "$url" ]]; then
        log "resolving latest GitHub release for $REPO_SLUG"
        local api json
        api="https://api.github.com/repos/$REPO_SLUG/releases/latest"
        json="$(curl -fsSL "$api")" || die "cannot query GitHub releases"
        url="$(printf '%s' "$json" | grep -oE 'https://[^" ]+x86_64\.tar\.gz' | head -1 || true)"
        sums_url="$(printf '%s' "$json" | grep -oE 'https://[^" ]+sha256sums\.txt' | head -1 || true)"
        [[ -n "$url" ]] || die "no x86_64 release tarball found; pass --release-url"
    fi
    if [[ -z "$sums_url" && "$url" == https://* ]]; then
        sums_url="${url%/*}/sha256sums.txt"
    fi
    TARBALL="$TMP_DIR/${url##*/}"
    log "downloading $url"
    curl -fL --retry 3 --connect-timeout 20 -o "$TARBALL" "$url"

    if [[ -n "$EXPECTED_SHA256" ]]; then
        local actual
        actual="$(sha256sum "$TARBALL" | awk '{print $1}')"
        [[ "$actual" == "$EXPECTED_SHA256" ]] || die "sha256 mismatch: expected $EXPECTED_SHA256, got $actual"
    elif [[ -n "$sums_url" ]]; then
        curl -fsSL "$sums_url" -o "$TMP_DIR/sha256sums.txt" || true
        if [[ -s "$TMP_DIR/sha256sums.txt" ]]; then
            (cd "$TMP_DIR" && sha256sum -c sha256sums.txt --ignore-missing) \
                || die "release checksum verification failed"
        fi
    else
        warn "no --sha256 and no sha256sums.txt; tarball was not authenticity-checked"
    fi

    tar -xzf "$TARBALL" -C "$TMP_DIR"
    local root
    root="$(find "$TMP_DIR" -maxdepth 1 -type d -name 'sigv-*' ! -path "$TMP_DIR" | head -1 || true)"
    [[ -n "$root" ]] || die "release tarball did not contain a sigv-* directory"
    BUNDLE_DIR="$root"
}

resolve_bundle() {
    if [[ -n "$BUNDLE_DIR" ]]; then
        if [[ -d "$BUNDLE_DIR" ]]; then
            BUNDLE_DIR="$(cd "$BUNDLE_DIR" && pwd)"
        elif [[ -f "$BUNDLE_DIR" && "$BUNDLE_DIR" == *.tar.gz ]]; then
            TARBALL="$BUNDLE_DIR"
            tar -xzf "$TARBALL" -C "$TMP_DIR"
            BUNDLE_DIR="$(find "$TMP_DIR" -maxdepth 1 -type d -name 'sigv-*' ! -path "$TMP_DIR" | head -1 || true)"
            [[ -n "$BUNDLE_DIR" ]] || die "bundle tarball did not contain a sigv-* directory"
        else
            die "--bundle must be a directory or .tar.gz"
        fi
        [[ -x "$BUNDLE_DIR/bin/sigv-daemon" ]] || die "bundle missing bin/sigv-daemon"
        return
    fi

    local script_dir
    script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    for candidate in "$script_dir" "$script_dir/.." "$PWD"; do
        if [[ -x "$candidate/bin/sigv-daemon" ]]; then
            BUNDLE_DIR="$(cd "$candidate" && pwd)"
            return
        fi
    done

    download_release
}

PACKAGES=(
    niri
    sddm
    xwayland-satellite
    xdg-desktop-portal
    xdg-desktop-portal-gtk
    xdg-desktop-portal-gnome
    xdg-utils
    xdg-user-dirs
    desktop-file-utils
    shared-mime-info
    hicolor-icon-theme
    polkit
    polkit-kde-agent
    dolphin
    breeze
    breeze-icons
    breeze-gtk
    breeze-cursors
    papirus-icon-theme
    noto-fonts
    noto-fonts-cjk
    noto-fonts-emoji
    ttf-nerd-fonts-symbols
    ttf-nerd-fonts-symbols-common
    ttf-ibm-plex
    ttf-jetbrains-mono
    qt6-wayland
    qt6-svg
    qt6-declarative
    pipewire
    pipewire-pulse
    wireplumber
    swayidle
    brightnessctl
    cliphist
    wl-clipboard
    wofi
    grim
    slurp
    swappy
    hyprpicker
    rofimoji
    fcitx5
    fcitx5-chinese-addons
    fcitx5-configtool
    kitty
    python
    curl
    tar
)

detect_kde() {
    if command -v pacman >/dev/null 2>&1 \
        && pacman -Qq plasma-desktop plasma-workspace >/dev/null 2>&1; then
        return 0
    fi
    [[ -e /usr/share/xsessions/plasma.desktop || -e /usr/share/wayland-sessions/plasma.desktop ]]
}

detect_dm() {
    if [[ -L /etc/systemd/system/display-manager.service ]]; then
        basename "$(readlink -f /etc/systemd/system/display-manager.service)" .service
        return
    fi
    if [[ -e /etc/systemd/system/display-manager.service ]]; then
        printf 'custom\n'
        return
    fi
    printf 'none\n'
}

package_install() {
    [[ "$WITH_SESSION" -eq 1 && "$NO_DEPS" -eq 0 ]] || return 0
    need_cmd pacman
    pacman -Qq | sort > "$PACMAN_BEFORE"

    log "installing session dependencies with pacman --needed"
    local args=(-S --needed)
    [[ "$ASSUME_YES" -eq 1 ]] && args+=(--noconfirm)
    local packages=("${PACKAGES[@]}")
    # plasma-integration and xdg-desktop-portal-kde pull plasma-workspace on a
    # non-KDE host. Reuse them only when KDE is already present.
    if detect_kde; then
        packages+=(xdg-desktop-portal-kde plasma-integration)
    fi
    run_root pacman "${args[@]}" "${packages[@]}"

    local after="$TMP_DIR/pacman.after"
    pacman -Qq | sort > "$after"
    while IFS= read -r pkg; do
        [[ -n "$pkg" ]] || continue
        local version
        version="$(pacman -Q "$pkg" | awk '{print $2}')"
        printf 'package_installed\t%s\t%s\n' "$pkg" "$version" >> "$MANIFEST_RECORDS"
    done < <(comm -13 "$PACMAN_BEFORE" "$after")
}

install_payload() {
    local bin_dir="$PREFIX/bin"
    local data_dir="$PREFIX/share/sigv"
    local src="$BUNDLE_DIR"

    for bin in sigv sigv-daemon sigv-settings sigv-idle sigv-bt-keyboard; do
        [[ -x "$src/bin/$bin" ]] || die "release bundle missing bin/$bin"
    done

    log "installing SIGV payload into $PREFIX"
    mkdir -p "$bin_dir" "$data_dir"
    install -m755 "$src/bin/sigv" "$src/bin/sigv-daemon" "$src/bin/sigv-settings" \
        "$src/bin/sigv-idle" "$src/bin/sigv-bt-keyboard" "$bin_dir/"
    for bin in sigv sigv-daemon sigv-settings sigv-idle sigv-bt-keyboard; do
        record_file "$bin_dir/$bin"
    done

    rm -rf "$data_dir/helpers" "$data_dir/contrib" "$data_dir/docs"
    cp -a "$src/share/sigv/helpers" "$src/share/sigv/contrib" "$src/share/sigv/docs" "$data_dir/"
    record_dir "$data_dir/helpers"
    record_dir "$data_dir/contrib"
    record_dir "$data_dir/docs"
}

write_input_kdl() {
    local path="$CONFIG_HOME/niri/sigv-input.kdl"
    write_generated "$path" <<'EOF'
input {
    mouse {
        accel-profile "flat"
        accel-speed 0.00
    }
    touchpad {
        tap
        natural-scroll
        scroll-factor 0.4
        accel-profile "flat"
        accel-speed 0.00
    }
}
EOF
}

write_portal_conf() {
    local src="$BUNDLE_DIR/share/sigv/contrib/niri/niri-portals.conf"
    local path="$CONFIG_HOME/xdg-desktop-portal/niri-portals.conf"
    if detect_kde && [[ -f "$src" ]]; then
        write_generated "$path" < "$src"
        return 0
    fi
    # No KDE backend: keep FileChooser/OpenURI/Settings on xdg-desktop-portal-gtk.
    write_generated "$path" <<'EOF'
[preferred]
default=gtk
org.freedesktop.impl.portal.FileChooser=gtk
org.freedesktop.impl.portal.OpenURI=gtk
org.freedesktop.impl.portal.Settings=gtk
EOF
}

write_qt_env() {
    local path="$CONFIG_HOME/environment.d/60-sigv-qt.conf"
    write_generated "$path" <<'EOF'
# Qt app theming under Niri (no Plasma session).
QT_QPA_PLATFORMTHEME=kde
QT_STYLE_OVERRIDE=Breeze
EOF
}

write_kdeglobals() {
    local path="$CONFIG_HOME/kdeglobals"
    [[ -e "$path" ]] && { log "keeping existing $path"; return 0; }
    detect_kde && return 0
    write_generated "$path" <<'EOF'
[General]
ColorScheme=BreezeDark
[Icons]
Theme=breeze-dark
[KDE]
widgetStyle=Breeze
EOF
}

write_session_config() {
    local niri_dir="$CONFIG_HOME/niri"
    local kdl="$niri_dir/config.kdl"
    local config_before="" config_backup="" fresh=0
    local default_kdl="$BUNDLE_DIR/share/sigv/contrib/niri/sigv-session.kdl"
    mkdir -p "$niri_dir"

    if [[ ! -f "$kdl" ]]; then
        [[ -f "$default_kdl" ]] || die "release bundle missing default sigv-session.kdl"
        log "creating fresh Niri config: $kdl"
        cp "$default_kdl" "$kdl"
        fresh=1
        printf 'config_fresh\t%s\n' "$kdl" >> "$MANIFEST_RECORDS"
    else
        log "existing Niri config kept: $kdl"
        config_before="$(sha256sum "$kdl" | awk '{print $1}')"
        backup_file "$kdl"
        config_backup="$BACKUP_DIR/${kdl#/}"
    fi
    ensure_niri_include "$kdl" "sigv-theme.kdl"
    ensure_niri_include "$kdl" "sigv-input.kdl"
    if [[ -n "$config_backup" ]]; then
        record_modified_path "$kdl" "$config_backup" "$config_before"
    fi

    write_input_kdl
    write_portal_conf
    write_qt_env
    write_kdeglobals
    record_generated "$niri_dir/sigv-theme.kdl"

    if command -v niri >/dev/null 2>&1; then
        if niri validate -c "$kdl" >/dev/null 2>&1; then
            log "niri validate: ok"
        elif [[ "$fresh" -eq 1 ]]; then
            die "fresh Niri config failed validation: $kdl"
        else
            warn "niri validate failed for existing config: $kdl"
        fi
    fi
}

setup_display_manager() {
    [[ "$WITH_SESSION" -eq 1 ]] || return 0
    local dm
    dm="$(detect_dm)"
    if [[ "$dm" != "none" ]]; then
        log "existing display manager detected: $dm (not changing it)"
        return 0
    fi
    if ! command -v systemctl >/dev/null 2>&1; then
        warn "systemctl unavailable; enable sddm manually"
        return 0
    fi
    if ! command -v sddm >/dev/null 2>&1; then
        warn "sddm is not installed; cannot configure a display manager"
        return 0
    fi
    log "no display manager found; enabling sddm"
    run_root systemctl enable sddm
    local default_target
    default_target="$(systemctl get-default 2>/dev/null || true)"
    if [[ "$default_target" == "multi-user.target" ]]; then
        run_root systemctl set-default graphical.target
    fi
}

restart_if_requested() {
    [[ "$RESTART" -eq 1 ]] || return 0
    local sigv="$PREFIX/bin/sigv"
    [[ -x "$sigv" ]] || return 0
    if "$sigv" ping >/dev/null 2>&1; then
        log "restarting sigv-daemon"
        "$sigv" shutdown || true
        sleep 0.4
        setsid -f sh -c 'exec "$1/bin/sigv-daemon" >>"$HOME/.cache/sigv-daemon.log" 2>&1' _ "$PREFIX" >/dev/null 2>&1 || true
    fi
}

write_manifest() {
    mkdir -p "$STATE_DIR" "$BACKUP_DIR"
    local version commit
    version="$(sed -n 's/^sigv_version=//p' "$BUNDLE_DIR/BUILD-INFO" 2>/dev/null | head -1)"
    version="${version:-unknown}"
    commit="$(sed -n 's/^git_commit=//p' "$BUNDLE_DIR/BUILD-INFO" 2>/dev/null | head -1)"
    {
        printf '# sigv install manifest v1\n'
        printf 'version\t%s\n' "$version"
        printf 'commit\t%s\n' "${commit:-unknown}"
        printf 'prefix\t%s\n' "$PREFIX"
        printf 'installed_at\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
        printf 'backup_dir\t%s\n' "$BACKUP_DIR"
        cat "$MANIFEST_RECORDS"
    } > "$MANIFEST"
    chmod 600 "$MANIFEST"
}

main() {
    if [[ "$IS_UPDATE" -eq 0 && -f "$MANIFEST" ]]; then
        log "existing install manifest found; use --update to replace binaries without treating this as a fresh install"
    fi

    resolve_bundle

    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "bundle: $BUNDLE_DIR"
        log "prefix: $PREFIX"
        [[ "$WITH_SESSION" -eq 1 ]] && log "session packages: ${PACKAGES[*]}"
        log "dry-run: no files or packages changed"
        return 0
    fi

    [[ -f "$BUNDLE_DIR/BUILD-INFO" ]] || warn "BUILD-INFO missing from bundle"
    [[ "$PREFIX/bin" != *" "* ]] || warn "prefix contains spaces; KDL/session scripts may need quoting"

    package_install
    install_payload
    if [[ "$WITH_SESSION" -eq 1 ]]; then
        write_session_config
        setup_display_manager
    fi
    restart_if_requested
    write_manifest

    log "done"
    if [[ "$WITH_SESSION" -eq 1 ]]; then
        log "reboot, choose Niri in SDDM, then run: $PREFIX/bin/sigv doctor"
    else
        log "run: $PREFIX/bin/sigv doctor"
    fi
}

main "$@"
