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
NIRIMOD_REPO="${SIGV_NIRIMOD_REPO:-https://github.com/srinivasr/nirimod}"
# NiriMod 0.5.0 (2026-12-08). Keep the installer pinned; upstream main can move.
NIRIMOD_COMMIT="${SIGV_NIRIMOD_COMMIT:-cacb543eabeb09f5a43a48cc764001294e3903b6}"
PREFIX_EXPLICIT=0
[[ -n "${PREFIX:-}" ]] && PREFIX_EXPLICIT=1
PREFIX="${PREFIX:-$HOME/.local}"
WITH_SESSION=0
WITH_NIRIMOD=0
NO_DEPS=0
ASSUME_YES=0
DRY_RUN=0
IS_UPDATE=0
RESTART=0
FRESH_SESSION=0
SYNC_BINDS=0
BUNDLE_DIR=""
RELEASE_URL=""
EXPECTED_SHA256=""
LATEST=0
CHECK_ONLY=0
FORCE=0
LATEST_VERSION=""
LATEST_TARBALL_URL=""
LATEST_SUMS_URL=""
UP_TO_DATE=0

usage() {
    cat <<'EOF'
Usage: install.sh [OPTIONS]

Options:
  --with-session       Install Niri/SDDM + Dolphin/Polkit/Breeze/fonts/portals and
                       write the default user session configuration (fish + starship).
  --with-nirimod       Also install NiriMod 0.5.0 user-local (GTK4/uv, pinned upstream
                       commit) plus the SIGV staging wrapper and desktop entry.
  --no-deps            Do not invoke pacman; install only SIGV files.
  --bundle PATH        Extracted release directory or .tar.gz.
  --release-url URL    Release tarball to download (default: latest GitHub release).
  --sha256 HEX         Expected tarball SHA-256.
  --prefix PATH        User prefix (default: ~/.local).
  --update             Update SIGV files; keep existing configuration.
  --latest             Always resolve the latest GitHub release, even when a local
                       bundle is present next to this script.
  --check              Compare the installed version with the latest GitHub release
                       and exit without installing anything (implies --latest).
  --force              Install even when the installed version already matches or is
                       newer than the latest release.
  --fresh-session-config
                       Back up and replace an existing Niri config with the SIGV default.
  --sync-binds         Replace only the existing Niri `binds {}` block with the full
                       SIGV/host-reference keymap; keep outputs, input, layout, and rules.
  --restart            Restart sigv-daemon after install/update (starts it if stopped).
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
        --with-nirimod) WITH_NIRIMOD=1 ;;
        --no-deps) NO_DEPS=1 ;;
        --bundle) BUNDLE_DIR="${2:?--bundle needs a path}"; shift ;;
        --bundle=*) BUNDLE_DIR="${1#--bundle=}" ;;
        --release-url) RELEASE_URL="${2:?--release-url needs a URL}"; shift ;;
        --release-url=*) RELEASE_URL="${1#--release-url=}" ;;
        --sha256) EXPECTED_SHA256="${2:?--sha256 needs a digest}"; shift ;;
        --sha256=*) EXPECTED_SHA256="${1#--sha256=}" ;;
        --prefix) PREFIX="${2:?--prefix needs a path}"; PREFIX_EXPLICIT=1; shift ;;
        --prefix=*) PREFIX="${1#--prefix=}"; PREFIX_EXPLICIT=1 ;;
        --update) IS_UPDATE=1 ;;
        --latest) LATEST=1 ;;
        --check) CHECK_ONLY=1; LATEST=1 ;;
        --force) FORCE=1 ;;
        --fresh-session-config) FRESH_SESSION=1 ;;
        --sync-binds) SYNC_BINDS=1 ;;
        --restart) RESTART=1 ;;
        --yes) ASSUME_YES=1 ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1" ;;
    esac
    shift
done

[[ "$EUID" -ne 0 ]] || die "run as the target desktop user, not root (root-owned config files break the session)"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
STATE_DIR="$STATE_HOME/sigv"
BACKUP_ROOT="$STATE_DIR/backups"
MANIFEST="$STATE_DIR/install-manifest.tsv"
STAMP="$(date +%Y%m%d-%H%M%S)"
BACKUP_DIR="$BACKUP_ROOT/$STAMP"
if [[ "$IS_UPDATE" -eq 1 && "$PREFIX_EXPLICIT" -eq 0 && -f "$MANIFEST" ]]; then
    # Preserve a custom --prefix from the original install during in-place updates.
    manifest_prefix="$(awk -F '\t' '$1 == "prefix" {print $2; exit}' "$MANIFEST" 2>/dev/null || true)"
    [[ -z "$manifest_prefix" ]] || PREFIX="$manifest_prefix"
fi
PREFIX="${PREFIX/#\~/$HOME}"
[[ "$PREFIX" = /* ]] || die "--prefix must be absolute after expansion: $PREFIX"
TMP_DIR="$(mktemp -d /tmp/sigv-install.XXXXXX)"
MANIFEST_RECORDS="$TMP_DIR/manifest.records"
PACMAN_BEFORE="$TMP_DIR/pacman.before"
TARBALL=""

cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT

ROOT_CMD=()
if [[ "$EUID" -ne 0 ]] && command -v sudo >/dev/null 2>&1; then
    ROOT_CMD=(sudo)
fi

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

run_root() {
    if [[ "$EUID" -ne 0 && ${#ROOT_CMD[@]} -eq 0 ]]; then
        die "sudo is required for --with-session / package installation"
    fi
    if [[ ${#ROOT_CMD[@]} -gt 0 ]]; then
        printf '[install] root: %q ' "${ROOT_CMD[@]}"
    else
        printf '[install] root: '
    fi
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

ensure_fcitx_startup() {
    local file="$1"
    if grep -Eq '^[[:space:]]*spawn-at-startup.*fcitx5' "$file"; then
        return 0
    fi
    printf '\n// SIGV: start Fcitx5 in Niri (Niri does not run XDG autostart).\nspawn-at-startup "sh" "-c" "command -v fcitx5 >/dev/null && exec fcitx5 -d"\n' >> "$file"
    log "added Fcitx5 startup to existing Niri config: $file"
}

installed_version() {
    if [[ -f "$MANIFEST" ]]; then
        awk -F '\t' '$1 == "version" {print $2; exit}' "$MANIFEST" 2>/dev/null || true
    fi
}

binary_version_fallback() {
    local sigv_bin="$PREFIX/bin/sigv"
    if [[ -x "$sigv_bin" ]]; then
        "$sigv_bin" --version 2>/dev/null | awk '{print $2; exit}' || true
    fi
}

version_from_asset_url() {
    local clean="${1%%\?*}"
    clean="${clean%%#*}"
    local name="${clean##*/}"
    printf '%s' "$name" | sed -n 's/^sigv-\(.*\)-x86_64\.tar\.gz$/\1/p'
}

version_compare() {
    # Print -1, 0, or 1 when $1 is older than, equal to, or newer than $2.
    local a="${1#v}" b="${2#v}" first
    if [[ "$a" == "$b" ]]; then
        printf '0'
        return 0
    fi
    first="$(printf '%s\n%s\n' "$a" "$b" | sort -V | sed -n '1p')"
    if [[ "$first" == "$a" ]]; then
        printf '%s' '-1'
    else
        printf '%s' '1'
    fi
}

resolve_latest_release() {
    need_cmd curl
    local api json url sums_url tag
    api="https://api.github.com/repos/$REPO_SLUG/releases/latest"
    log "resolving latest GitHub release for $REPO_SLUG"
    json="$(curl -fsSL --connect-timeout 20 --max-time 60 "$api")" || die "cannot query GitHub releases"
    url="$(printf '%s' "$json" | grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]+"' \
        | grep -oE 'https://[^"]+' | grep -E 'x86_64\.tar\.gz$' | head -1 || true)"
    sums_url="$(printf '%s' "$json" | grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]+"' \
        | grep -oE 'https://[^"]+' | grep -E 'sha256sums\.txt$' | head -1 || true)"
    [[ -n "$url" ]] || die "no x86_64 release tarball found; pass --release-url"
    if [[ -z "$sums_url" && "$url" == https://* ]]; then
        local clean_url="${url%%\?*}"
        clean_url="${clean_url%%#*}"
        sums_url="${clean_url%/*}/sha256sums.txt"
    fi
    tag="$(printf '%s' "$json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)"
    LATEST_VERSION="$(version_from_asset_url "$url")"
    if [[ -z "$LATEST_VERSION" ]]; then
        LATEST_VERSION="${tag#v}"
    fi
    LATEST_TARBALL_URL="$url"
    LATEST_SUMS_URL="$sums_url"
}

check_latest_release() {
    resolve_latest_release
    local installed latest cmp from_binary=0
    installed="$(installed_version)"
    if [[ -z "$installed" || "$installed" == "unknown" ]]; then
        installed="$(binary_version_fallback)"
        [[ -n "$installed" ]] && from_binary=1
    fi
    latest="$LATEST_VERSION"
    if [[ "$from_binary" -eq 1 ]]; then
        log "installed: $installed (from $PREFIX/bin/sigv; no install manifest)"
    else
        log "installed: ${installed:-not installed}"
    fi
    log "latest:    ${latest:-unknown}"
    if [[ -z "$installed" || "$installed" == "unknown" ]]; then
        warn "no installed SIGV version found in $MANIFEST"
        return 0
    fi
    if [[ -z "$latest" ]]; then
        warn "could not determine the latest release version from $LATEST_TARBALL_URL"
        return 0
    fi
    cmp="$(version_compare "$installed" "$latest")"
    if [[ "$cmp" == "0" ]]; then
        log "SIGV $installed is up to date"
    elif [[ "$cmp" == "1" ]]; then
        log "installed SIGV $installed is newer than latest release $latest"
    else
        log "update available: $installed -> $latest"
    fi
}

download_release() {
    need_cmd curl
    need_cmd tar
    need_cmd sha256sum
    local url="$RELEASE_URL"
    local sums_url=""
    if [[ -z "$url" ]]; then
        resolve_latest_release
        url="$LATEST_TARBALL_URL"
        sums_url="$LATEST_SUMS_URL"
        if [[ "$IS_UPDATE" -eq 1 && "$FORCE" -eq 0 ]]; then
            local installed cmp
            installed="$(installed_version)"
            if [[ -n "$installed" && "$installed" != "unknown" && -n "$LATEST_VERSION" ]]; then
                cmp="$(version_compare "$installed" "$LATEST_VERSION")"
                if [[ "$cmp" == "0" ]]; then
                    log "SIGV $installed is already the latest release ($LATEST_VERSION); nothing to do"
                    UP_TO_DATE=1
                    return 0
                elif [[ "$cmp" == "1" ]]; then
                    log "installed SIGV $installed is newer than latest release $LATEST_VERSION; skipping (use --force to install anyway)"
                    UP_TO_DATE=1
                    return 0
                fi
            fi
        fi
    else
        LATEST_VERSION="$(version_from_asset_url "$url")"
        LATEST_TARBALL_URL="$url"
    fi
    local clean_url="${url%%\?*}"
    clean_url="${clean_url%%#*}"
    if [[ -z "$sums_url" && "$clean_url" == https://* ]]; then
        sums_url="${clean_url%/*}/sha256sums.txt"
    fi
    if [[ "$DRY_RUN" -eq 1 ]]; then
        LATEST_TARBALL_URL="$url"
        LATEST_SUMS_URL="$sums_url"
        return 0
    fi
    TARBALL="$TMP_DIR/${clean_url##*/}"
    log "downloading $url"
    curl -fL --retry 3 --connect-timeout 20 --max-time 600 -o "$TARBALL" "$url"

    if [[ -n "$EXPECTED_SHA256" ]]; then
        local actual
        actual="$(sha256sum "$TARBALL" | awk '{print $1}')"
        [[ "$actual" == "$EXPECTED_SHA256" ]] || die "sha256 mismatch: expected $EXPECTED_SHA256, got $actual"
    elif [[ -n "$sums_url" ]]; then
        curl -fsSL --connect-timeout 20 --max-time 60 "$sums_url" -o "$TMP_DIR/sha256sums.txt" \
            || die "failed to download release checksums ($sums_url); pass --sha256 explicitly if mirroring"
        [[ -s "$TMP_DIR/sha256sums.txt" ]] || die "downloaded sha256sums.txt is empty"
        (cd "$TMP_DIR" && sha256sum -c sha256sums.txt --ignore-missing) \
            || die "release checksum verification failed"
    else
        die "no --sha256 and no sha256sums.txt available; refusing unverified download"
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
            if [[ "$DRY_RUN" -eq 1 ]]; then
                return 0
            fi
            if [[ -n "$EXPECTED_SHA256" ]]; then
                local actual
                actual="$(sha256sum "$TARBALL" | awk '{print $1}')"
                [[ "$actual" == "$EXPECTED_SHA256" ]] \
                    || die "sha256 mismatch for $TARBALL: expected $EXPECTED_SHA256, got $actual"
            fi
            tar -xzf "$TARBALL" -C "$TMP_DIR"
            BUNDLE_DIR="$(find "$TMP_DIR" -maxdepth 1 -type d -name 'sigv-*' ! -path "$TMP_DIR" | head -1 || true)"
            [[ -n "$BUNDLE_DIR" ]] || die "bundle tarball did not contain a sigv-* directory"
        else
            die "--bundle must be a directory or .tar.gz"
        fi
        [[ -x "$BUNDLE_DIR/bin/sigv-daemon" ]] || die "bundle missing bin/sigv-daemon"
        return
    fi

    if [[ "$LATEST" -eq 1 ]]; then
        download_release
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
    playerctl
    fcitx5
    fcitx5-chinese-addons
    fcitx5-configtool
    fcitx5-gtk
    fcitx5-qt
    fcitx5-rime
    kitty
    fish
    starship
    firefox
    python
    curl
    tar
)

# Optional NiriMod runtime. NiriMod is not in the official repos; the installer
# clones the pinned upstream commit and creates a user-local uv environment.
NIRIMOD_PACKAGES=(
    niri
    gtk4
    libadwaita
    python-gobject
    python-cairo
    uv
    git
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
    [[ "$NO_DEPS" -eq 0 ]] || return 0
    local packages=()
    if [[ "$WITH_SESSION" -eq 1 ]]; then
        packages+=("${PACKAGES[@]}")
        # plasma-integration and xdg-desktop-portal-kde pull plasma-workspace on a
        # non-KDE host. Reuse them only when KDE is already present; otherwise install
        # qt6ct so QT_QPA_PLATFORMTHEME=qt6ct applies Breeze styling and dark icons.
        if detect_kde; then
            packages+=(xdg-desktop-portal-kde plasma-integration)
        else
            packages+=(qt6ct)
        fi
    fi
    if [[ "$WITH_NIRIMOD" -eq 1 ]]; then
        packages+=("${NIRIMOD_PACKAGES[@]}")
    fi
    [[ "${#packages[@]}" -gt 0 ]] || return 0
    # niri appears in both lists when --with-session and --with-nirimod are combined.
    mapfile -t packages < <(printf '%s\n' "${packages[@]}" | awk '!seen[$0]++')
    need_cmd pacman
    pacman -Qq | sort > "$PACMAN_BEFORE"

    log "installing dependencies with pacman --needed"
    local args=(-S --needed)
    [[ "$ASSUME_YES" -eq 1 ]] && args+=(--noconfirm)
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

    if [[ -f "$src/install.sh" && -f "$src/update.sh" ]]; then
        mkdir -p "$data_dir/scripts"
        local script
        for script in install.sh update.sh; do
            # Atomic rename: an installed install.sh may currently be executing
            # (sigv update -> update.sh -> install.sh). Replacing it in place could
            # truncate the script the running shell is still reading.
            install -m755 "$src/$script" "$data_dir/scripts/.$script.new.$$"
            mv -f -- "$data_dir/scripts/.$script.new.$$" "$data_dir/scripts/$script"
            record_file "$data_dir/scripts/$script"
        done
        record_dir "$data_dir/scripts"
    else
        warn "release bundle missing install.sh/update.sh; installed sigv update will not be available"
    fi
}

install_nirimod() {
    [[ "$WITH_NIRIMOD" -eq 1 ]] || return 0
    need_cmd git
    need_cmd uv

    local data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
    local src="$data_home/nirimod"
    local bin_dir="$PREFIX/bin"
    log "installing NiriMod 0.5.0 from pinned upstream commit (user-local)"
    log "source: $src"

    if [[ -e "$src" && ! -d "$src/.git" ]]; then
        die "refusing to replace non-git NiriMod path: $src"
    fi
    if [[ ! -d "$src/.git" ]]; then
        mkdir -p "$src"
        git -C "$src" init -q
        git -C "$src" remote add origin "$NIRIMOD_REPO"
    else
        git -C "$src" remote set-url origin "$NIRIMOD_REPO"
    fi
    if ! git -C "$src" cat-file -e "$NIRIMOD_COMMIT^{commit}" 2>/dev/null; then
        log "fetching NiriMod commit $NIRIMOD_COMMIT"
        git -C "$src" fetch --depth 1 origin "$NIRIMOD_COMMIT" \
            || die "cannot fetch NiriMod commit $NIRIMOD_COMMIT (network required)"
    fi
    git -C "$src" reset --hard --quiet "$NIRIMOD_COMMIT"

    log "creating NiriMod uv environment (system GTK/PyGObject)"
    rm -rf "$src/.venv"
    (cd "$src" && uv venv --system-site-packages --python python3 && uv sync --no-dev) \
        || die "NiriMod uv environment failed; check gtk4/libadwaita/python-gobject"
    (cd "$src" && uv run python3 -c 'import gi' >/dev/null 2>&1) \
        || die "NiriMod cannot import PyGObject (install python-gobject and retry)"

    mkdir -p "$bin_dir"
    local src_q
    src_q="$(printf '%q' "$src")"
    cat > "$bin_dir/nirimod" <<EOF
#!/usr/bin/env bash
set -euo pipefail
INSTALL_DIR=$src_q
export PYTHONPATH="\$INSTALL_DIR"
cd "\$INSTALL_DIR"
exec uv run python3 -m nirimod "\$@"
EOF
    chmod 755 "$bin_dir/nirimod"
    record_file "$bin_dir/nirimod"
    record_dir "$src"

    PATH="$bin_dir:$PATH" PREFIX="$PREFIX" \
        "$BUNDLE_DIR/share/sigv/contrib/niri/install-nirimod.sh" \
        || die "NiriMod SIGV wrapper installation failed"
    record_file "$bin_dir/sigv-nirimod"
    record_file "$PREFIX/share/applications/io.github.nirimod.SIGV.desktop"
    log "NiriMod installed: NiriMod (SIGV) in the launcher"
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
    else
        # No KDE backend: route ScreenCast/Screenshot through xdg-desktop-portal-gnome
        # (Niri's org.gnome.Mutter.ScreenCast) and keep FileChooser/OpenURI/Settings on GTK.
        write_generated "$path" <<'EOF'
[preferred]
default=gnome;gtk
org.freedesktop.impl.portal.ScreenCast=gnome
org.freedesktop.impl.portal.Screenshot=gnome
org.freedesktop.impl.portal.FileChooser=gtk
org.freedesktop.impl.portal.OpenURI=gtk
org.freedesktop.impl.portal.Access=gtk
org.freedesktop.impl.portal.Notification=gtk
org.freedesktop.impl.portal.Settings=gtk
org.freedesktop.impl.portal.Secret=gnome-keyring;kwallet
EOF
    fi
    if [[ "${SIGV_ISOLATED:-}" != "1" ]] \
        && command -v systemctl >/dev/null 2>&1 \
        && systemctl --user is-active --quiet xdg-desktop-portal.service 2>/dev/null; then
        systemctl --user restart xdg-desktop-portal.service 2>/dev/null || true
    fi
}

write_qt_env() {
    local path="$CONFIG_HOME/environment.d/60-sigv-qt.conf"
    if detect_kde; then
        write_generated "$path" <<'EOF'
# Qt app theming under Niri (KDE plasma-integration present).
QT_QPA_PLATFORMTHEME=kde
QT_STYLE_OVERRIDE=Breeze
EOF
    else
        write_generated "$path" <<'EOF'
# Qt app theming under Niri (non-KDE host: qt6ct applies Breeze + dark icons).
QT_QPA_PLATFORMTHEME=qt6ct
QT_STYLE_OVERRIDE=Breeze
EOF
        local qt6ct_conf="$CONFIG_HOME/qt6ct/qt6ct.conf"
        if [[ -e "$qt6ct_conf" ]]; then
            log "keeping existing $qt6ct_conf"
        else
            write_generated "$qt6ct_conf" <<'EOF'
[Appearance]
icon_theme=breeze-dark
standard_dialogs=xdgdesktopportal
style=Breeze
EOF
        fi
    fi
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

write_fish_config() {
    local dir="$CONFIG_HOME/fish"
    local path="$dir/config.fish"
    if [[ -f "$path" ]]; then
        log "existing fish config kept: $path"
        return 0
    fi
    mkdir -p "$dir"
    cat > "$path" <<'EOF'
# SIGV: fish + starship for kitty; the login shell is intentionally unchanged.
if status is-interactive
    set fish_greeting
    set -l sigv_starship "$HOME/.config/sigv/starship.toml"
    if set -q XDG_CONFIG_HOME; and test -n "$XDG_CONFIG_HOME"
        set sigv_starship "$XDG_CONFIG_HOME/sigv/starship.toml"
    end
    set -l user_starship "$HOME/.config/starship.toml"
    if set -q XDG_CONFIG_HOME; and test -n "$XDG_CONFIG_HOME"
        set user_starship "$XDG_CONFIG_HOME/starship.toml"
    end
    # Use SIGV's live OKLCH-synced Starship preset unless the user has their own starship.toml.
    if not set -q STARSHIP_CONFIG; and not test -f "$user_starship"; and test -f "$sigv_starship"
        set -gx STARSHIP_CONFIG "$sigv_starship"
    end
    if command -q starship
        starship init fish | source
    end
end
EOF
    record_file "$path"
    log "wrote fish config: $path (starship enabled)"
}

write_starship_config() {
    local path="$CONFIG_HOME/sigv/starship.toml"
    local src="$BUNDLE_DIR/share/sigv/contrib/starship/sigv.toml"
    if [[ -f "$path" ]]; then
        log "existing SIGV starship preset kept: $path"
        return 0
    fi
    [[ -f "$src" ]] || return 0
    mkdir -p "$(dirname "$path")"
    install -m644 "$src" "$path"
    record_generated "$path"
    log "seeded SIGV starship preset: $path (synced live by sigv-daemon)"
}

ensure_kitty_shell() {
    local dir="$CONFIG_HOME/kitty"
    local path="$dir/kitty.conf"
    if [[ ! -f "$path" ]]; then
        mkdir -p "$dir"
        cat > "$path" <<'EOF'
# SIGV default kitty profile (fish for interactive terminals).
font_family JetBrains Mono Nerd Font
font_size 11.0
shell fish
background_opacity 0.72
background_blur 0
EOF
        record_file "$path"
        log "wrote kitty config: $path (shell fish)"
        return 0
    fi
    if grep -Eq '^[[:space:]]*shell([[:space:]]|$)' "$path"; then
        log "existing kitty shell kept: $path"
        return 0
    fi
    local before backup
    before="$(sha256sum "$path" | awk '{print $1}')"
    backup_file "$path"
    backup="$BACKUP_DIR/${path#/}"
    printf '\n# SIGV: kitty uses fish; the login shell is unchanged.\nshell fish\n' >> "$path"
    record_modified_path "$path" "$backup" "$before"
    log "added 'shell fish' to existing kitty config: $path"
}

extract_binds_block() {
    local src="$1" dst="$2"
    awk '
        function brace_delta(s,   t, o, c) {
            t = s
            gsub(/"[^"]*"/, "", t)
            o = gsub(/\{/, "{", t)
            c = gsub(/\}/, "}", t)
            return o - c
        }
        BEGIN { inside = 0; depth = 0 }
        {
            line = $0
            code = line
            sub(/\/\/.*/, "", code)
            if (!inside) {
                if (code ~ /^[[:space:]]*binds[[:space:]]*\{/) {
                    inside = 1
                    print line
                    depth += brace_delta(code)
                    if (depth <= 0) exit
                }
                next
            }
            print line
            depth += brace_delta(code)
            if (depth <= 0) exit
        }
    ' "$src" > "$dst"
    [[ -s "$dst" ]] || die "could not find a binds {} block in $src"
}

replace_binds_block() {
    local kdl="$1" block="$2"
    local tmp="$TMP_DIR/niri-binds.$$.kdl"
    awk -v blockfile="$block" '
        function brace_delta(s,   t, o, c) {
            t = s
            gsub(/"[^"]*"/, "", t)
            o = gsub(/\{/, "{", t)
            c = gsub(/\}/, "}", t)
            return o - c
        }
        function emit(   line) {
            while ((getline line < blockfile) > 0) print line
            close(blockfile)
            inserted = 1
        }
        BEGIN { inside = 0; depth = 0; inserted = 0 }
        {
            line = $0
            code = line
            sub(/\/\/.*/, "", code)
            if (!inside && code ~ /^[[:space:]]*binds[[:space:]]*\{/) {
                if (inserted) {
                    inside = 1
                    depth = brace_delta(code)
                    if (depth <= 0) inside = 0
                    next
                }
                emit()
                inside = 1
                depth = brace_delta(code)
                if (depth <= 0) inside = 0
                next
            }
            if (inside) {
                depth += brace_delta(code)
                if (depth <= 0) inside = 0
                next
            }
            print line
        }
        END { if (!inserted) emit() }
    ' "$kdl" > "$tmp"
    cat "$tmp" > "$kdl"
    rm -f "$tmp"
}

sync_existing_niri_binds() {
    local kdl="$CONFIG_HOME/niri/config.kdl"
    local default_kdl="$BUNDLE_DIR/share/sigv/contrib/niri/sigv-session.kdl"
    if [[ ! -f "$kdl" ]]; then
        log "no existing Niri config at $kdl; --sync-binds skipped"
        return 0
    fi
    [[ -f "$default_kdl" ]] || die "release bundle missing default sigv-session.kdl"

    local before backup
    before="$(sha256sum "$kdl" | awk '{print $1}')"
    backup_file "$kdl"
    backup="$BACKUP_DIR/${kdl#/}"

    extract_binds_block "$default_kdl" "$TMP_DIR/sigv-binds.kdl"
    replace_binds_block "$kdl" "$TMP_DIR/sigv-binds.kdl"

    if command -v niri >/dev/null 2>&1 && ! niri validate -c "$kdl" >/dev/null 2>&1; then
        cp -a "$backup" "$kdl"
        die "synchronized Niri binds failed validation; restored $kdl"
    fi
    record_modified_path "$kdl" "$backup" "$before"
    log "synchronized Niri binds from SIGV host reference (outputs/input/layout kept)"
}

write_session_config() {
    local niri_dir="$CONFIG_HOME/niri"
    local kdl="$niri_dir/config.kdl"
    local config_before="" config_backup="" fresh=0
    local default_kdl="$BUNDLE_DIR/share/sigv/contrib/niri/sigv-session.kdl"
    mkdir -p "$niri_dir"

    if [[ "$FRESH_SESSION" -eq 1 && -f "$kdl" ]]; then
        config_before="$(sha256sum "$kdl" | awk '{print $1}')"
        backup_file "$kdl"
        config_backup="$BACKUP_DIR/${kdl#/}"
        log "backing up and replacing existing Niri config: $kdl"
        rm -f "$kdl"
    fi

    if [[ ! -f "$kdl" ]]; then
        [[ -f "$default_kdl" ]] || die "release bundle missing default sigv-session.kdl"
        log "creating fresh Niri config: $kdl"
        cp "$default_kdl" "$kdl"
        if ! detect_kde; then
            sed -i 's/QT_QPA_PLATFORMTHEME "kde"/QT_QPA_PLATFORMTHEME "qt6ct"/' "$kdl"
        fi
        fresh=1
        printf 'config_fresh\t%s\n' "$kdl" >> "$MANIFEST_RECORDS"
    else
        log "existing Niri config kept: $kdl"
        config_before="$(sha256sum "$kdl" | awk '{print $1}')"
        backup_file "$kdl"
        config_backup="$BACKUP_DIR/${kdl#/}"
        if [[ "$SYNC_BINDS" -eq 1 ]]; then
            [[ -f "$default_kdl" ]] || die "release bundle missing default sigv-session.kdl"
            extract_binds_block "$default_kdl" "$TMP_DIR/sigv-binds.kdl"
            replace_binds_block "$kdl" "$TMP_DIR/sigv-binds.kdl"
            log "synchronized Niri binds from SIGV host reference (outputs/input/layout kept)"
        elif ! grep -q 'prefer-no-csd' "$kdl" || ! grep -q 'namespace="\^sigv-' "$kdl"; then
            warn "existing config lacks SIGV session defaults; rerun with --sync-binds or --fresh-session-config"
        fi
    fi
    ensure_niri_include "$kdl" "sigv-theme.kdl"
    ensure_niri_include "$kdl" "sigv-input.kdl"
    ensure_fcitx_startup "$kdl"
    if [[ -n "$config_backup" ]]; then
        record_modified_path "$kdl" "$config_backup" "$config_before"
    fi

    write_input_kdl
    write_portal_conf
    write_qt_env
    write_kdeglobals
    write_fish_config
    write_starship_config
    ensure_kitty_shell
    record_generated "$niri_dir/sigv-theme.kdl"

    if command -v niri >/dev/null 2>&1; then
        if niri validate -c "$kdl" >/dev/null 2>&1; then
            log "niri validate: ok"
        elif [[ "$SYNC_BINDS" -eq 1 && -n "$config_backup" && -f "$config_backup" ]]; then
            cp -a "$config_backup" "$kdl"
            die "synchronized Niri binds failed validation; restored $kdl"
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

    # Restart running sigv-idle supervisor so updated idle policy script takes effect.
    if [[ -x "$PREFIX/bin/sigv-idle" ]]; then
        "$PREFIX/bin/sigv-idle" --restart >/dev/null 2>&1 || true
    fi

    # When sigv-daemon is managed by systemd user service, restart through systemd so
    # we do not spawn an unmanaged duplicate or get killed mid-update before relaunch.
    if command -v systemctl >/dev/null 2>&1 \
        && systemctl --user is-active --quiet sigv-daemon.service 2>/dev/null; then
        log "restarting systemd user unit sigv-daemon.service"
        if [[ -n "${INVOCATION_ID:-}" ]]; then
            # Running inside a systemd unit (e.g. if systemd-run scope detach was unavailable):
            # queue the restart without blocking so systemd can tear down the old unit cleanly.
            systemctl --user restart --no-block sigv-daemon.service || true
            log "queued restart for sigv-daemon.service"
            return 0
        fi
        systemctl --user restart sigv-daemon.service || true
    else
        local uid
        uid="$(id -u)"
        local had_running=0
        if "${sigv_cmd[@]}" ping >/dev/null 2>&1; then
            had_running=1
            log "restarting sigv-daemon"
            "${sigv_cmd[@]}" shutdown || true
        elif [[ -f "$runtime_lock" ]] && command -v flock >/dev/null 2>&1 \
            && ! flock -n "$runtime_lock" true 2>/dev/null; then
            had_running=1
            log "existing sigv-daemon holds $runtime_lock without answering ping; stopping it"
        elif pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
            had_running=1
            log "stopping existing sigv-daemon"
        fi

        if [[ "$had_running" -eq 1 ]]; then
            # Wait for graceful shutdown to release daemon.lock before sending SIGTERM.
            local waited=0
            while (( waited < 25 )); do
                if command -v flock >/dev/null 2>&1; then
                    if [[ ! -f "$runtime_lock" ]] || flock -n "$runtime_lock" true 2>/dev/null; then
                        break
                    fi
                elif ! pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
                    break
                fi
                sleep 0.1
                waited=$((waited + 1))
            done
            if pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
                pkill -u "$uid" -TERM -x sigv-daemon 2>/dev/null || true
                waited=0
                while (( waited < 25 )); do
                    if command -v flock >/dev/null 2>&1; then
                        if [[ ! -f "$runtime_lock" ]] || flock -n "$runtime_lock" true 2>/dev/null; then
                            break
                        fi
                    elif ! pgrep -u "$uid" -x sigv-daemon >/dev/null 2>&1; then
                        break
                    fi
                    sleep 0.1
                    waited=$((waited + 1))
                done
            fi
            if command -v flock >/dev/null 2>&1 && [[ -f "$runtime_lock" ]] \
                && ! flock -n "$runtime_lock" true 2>/dev/null; then
                warn "old sigv-daemon still holds $runtime_lock; not starting a second instance"
                return 0
            fi
        elif [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
            log "WAYLAND_DISPLAY is unset; skipping sigv-daemon start"
            return 0
        else
            log "starting sigv-daemon"
        fi

        if [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
            log "WAYLAND_DISPLAY is unset; skipping sigv-daemon start"
            return 0
        fi
        rm -f -- "$runtime_dir/cli.sock"
        mkdir -p "$HOME/.cache" "$runtime_dir"
        setsid -f sh -c 'exec "$1/bin/sigv-daemon" --runtime-dir "$2" >>"$HOME/.cache/sigv-daemon.log" 2>&1' \
            _ "$PREFIX" "$runtime_dir" >/dev/null 2>&1 || true
    fi

    local started=0
    for _ in $(seq 1 50); do
        if "${sigv_cmd[@]}" ping >/dev/null 2>&1; then
            started=1
            break
        fi
        sleep 0.1
    done
    if [[ "$started" -eq 1 ]]; then
        log "sigv-daemon is running"
    else
        warn "sigv-daemon did not come up; see ~/.cache/sigv-daemon.log"
    fi
}

write_manifest() {
    mkdir -p "$STATE_DIR" "$BACKUP_DIR"
    local version commit merged_tmp
    version="$(sed -n 's/^sigv_version=//p' "$BUNDLE_DIR/BUILD-INFO" 2>/dev/null | head -1)"
    version="${version:-unknown}"
    commit="$(sed -n 's/^git_commit=//p' "$BUNDLE_DIR/BUILD-INFO" 2>/dev/null | head -1)"
    merged_tmp="$TMP_DIR/manifest-merged.tsv"

    if [[ "$IS_UPDATE" -eq 1 && -f "$MANIFEST" ]]; then
        # Preserve prior session packages, configs, generated files, NiriMod records, and any
        # files not rewritten during `--update`; newer records for the same (kind, target) win.
        awk -F '\t' '
            FNR == NR {
                if ($0 ~ /^#/ || $1 == "version" || $1 == "commit" || $1 == "prefix" || $1 == "installed_at" || $1 == "backup_dir") next
                key = $1 "\t" $2
                if (!(key in seen)) order[++n] = key
                seen[key] = $0
                next
            }
            {
                if ($0 ~ /^#/ || NF < 2) next
                key = $1 "\t" $2
                if (!(key in seen)) order[++n] = key
                seen[key] = $0
            }
            END {
                for (i = 1; i <= n; i++) print seen[order[i]]
            }
        ' "$MANIFEST" "$MANIFEST_RECORDS" > "$merged_tmp"
    else
        cp "$MANIFEST_RECORDS" "$merged_tmp"
    fi

    {
        printf '# sigv install manifest v1\n'
        printf 'version\t%s\n' "$version"
        printf 'commit\t%s\n' "${commit:-unknown}"
        printf 'prefix\t%s\n' "$PREFIX"
        printf 'installed_at\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
        printf 'backup_dir\t%s\n' "$BACKUP_DIR"
        cat "$merged_tmp"
    } > "$MANIFEST.tmp.$$"
    chmod 600 "$MANIFEST.tmp.$$"
    mv -f "$MANIFEST.tmp.$$" "$MANIFEST"
}

main() {
    if [[ "$CHECK_ONLY" -eq 1 && ( -n "$BUNDLE_DIR" || -n "$RELEASE_URL" ) ]]; then
        die "--check compares with the latest GitHub release and cannot be combined with --bundle/--release-url"
    fi
    if [[ "$CHECK_ONLY" -eq 1 && "$FORCE" -eq 1 ]]; then
        die "--force cannot be combined with --check"
    fi
    if [[ "$LATEST" -eq 1 && -n "$BUNDLE_DIR" ]]; then
        die "--latest cannot be combined with --bundle"
    fi
    if [[ "$LATEST" -eq 1 && -n "$RELEASE_URL" ]]; then
        die "--latest cannot be combined with --release-url"
    fi
    if [[ "$CHECK_ONLY" -eq 1 ]]; then
        check_latest_release
        return 0
    fi

    if [[ "$IS_UPDATE" -eq 0 && -f "$MANIFEST" ]]; then
        log "existing install manifest found; use --update to replace binaries without treating this as a fresh install"
    fi

    resolve_bundle
    if [[ "$UP_TO_DATE" -eq 1 ]]; then
        return 0
    fi

    if [[ "$DRY_RUN" -eq 1 ]]; then
        log "bundle: ${BUNDLE_DIR:-${LATEST_TARBALL_URL:-${TARBALL:-unresolved}}}"
        [[ -n "$LATEST_VERSION" ]] && log "version: $LATEST_VERSION"
        log "prefix: $PREFIX"
        [[ "$WITH_SESSION" -eq 1 ]] && log "session packages: ${PACKAGES[*]}"
        [[ "$WITH_NIRIMOD" -eq 1 ]] && log "NiriMod: pinned $NIRIMOD_COMMIT + user-local uv environment"
        [[ "$SYNC_BINDS" -eq 1 ]] && log "Niri binds: replace only the binds block from the SIGV reference"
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
    elif [[ "$SYNC_BINDS" -eq 1 ]]; then
        sync_existing_niri_binds
    fi
    install_nirimod
    write_manifest
    restart_if_requested

    log "done"
    if [[ "$WITH_SESSION" -eq 1 ]]; then
        log "reboot, choose Niri in SDDM, then run: $PREFIX/bin/sigv doctor"
    else
        log "run: $PREFIX/bin/sigv doctor"
    fi
}

main "$@"
