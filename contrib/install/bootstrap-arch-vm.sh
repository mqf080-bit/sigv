#!/usr/bin/env bash
# Bootstrap a fresh Arch Linux VM from a TTY and install a downloaded SIGV release.
#
# No Rust toolchain is used. The release tarball is downloaded from GitHub (or a
# URL you pass), verified when a sha256sums.txt is available, extracted, and the
# bundled install.sh is run with --with-session. The installer enables SDDM only
# when no other display manager exists.
set -euo pipefail

REPO_SLUG="${SIGV_REPO_SLUG:-mqf080-bit/sigv}"
RELEASE_URL=""
EXPECTED_SHA256=""
ASSUME_YES=0
DRY_RUN=0
DO_SYNC=1
KEEP_TEMP=0
TMP_DIR="$(mktemp -d /tmp/sigv-vm-bootstrap.XXXXXX)"
TARBALL=""

usage() {
    cat <<'EOF'
Usage: bootstrap-arch-vm.sh [OPTIONS]

Run as the desktop user from an Arch VM TTY. Requires sudo.

Options:
  --release-url URL   SIGV release tarball (default: latest GitHub release).
  --sha256 HEX        Expected tarball SHA-256.
  --no-sync           Do not run `pacman -Syu` before installing.
  --yes               Non-interactive pacman.
  --dry-run           Download nothing and only print the plan.
  -h, --help          Show this message.
EOF
}

log()  { printf '[bootstrap] %s\n' "$*"; }
die()  { printf '[bootstrap] ERROR: %s\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
    case "$1" in
        --release-url) RELEASE_URL="${2:?--release-url needs a URL}"; shift ;;
        --release-url=*) RELEASE_URL="${1#--release-url=}" ;;
        --sha256) EXPECTED_SHA256="${2:?--sha256 needs a digest}"; shift ;;
        --sha256=*) EXPECTED_SHA256="${1#--sha256=}" ;;
        --no-sync) DO_SYNC=0 ;;
        --yes) ASSUME_YES=1 ;;
        --dry-run) DRY_RUN=1 ;;
        --keep-temp) KEEP_TEMP=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1" ;;
    esac
    shift
done

cleanup() {
    [[ "$KEEP_TEMP" -eq 1 ]] || rm -rf "$TMP_DIR"
}
trap cleanup EXIT

[[ "$EUID" -ne 0 ]] || die "run as the desktop user, not root"
command -v pacman >/dev/null 2>&1 || die "this script targets Arch Linux"

if ! command -v curl >/dev/null 2>&1 || ! command -v tar >/dev/null 2>&1; then
    log "installing curl/tar"
    sudo pacman -S --needed --noconfirm curl tar
fi

if command -v systemctl >/dev/null 2>&1 && systemctl is-active graphical.target >/dev/null 2>&1; then
    log "warning: a graphical target is active; this script is intended for a TTY install"
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
    log "would install curl/tar if missing, then download:"
    log "${RELEASE_URL:-latest GitHub release from $REPO_SLUG}"
    log "would extract and run: install.sh --with-session --yes"
    exit 0
fi

if [[ "$DO_SYNC" -eq 1 ]]; then
    log "syncing Arch package databases"
    sudo pacman -Syu --needed --noconfirm
fi

SUMS_URL=""
if [[ -z "$RELEASE_URL" ]]; then
    log "querying latest GitHub release for $REPO_SLUG"
    json="$(curl -fsSL --connect-timeout 20 --max-time 60 "https://api.github.com/repos/$REPO_SLUG/releases/latest")" \
        || die "cannot query GitHub releases"
    RELEASE_URL="$(printf '%s' "$json" \
        | grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]+"' \
        | grep -oE 'https://[^"]+' | grep -E 'x86_64\.tar\.gz$' | head -1 || true)"
    SUMS_URL="$(printf '%s' "$json" \
        | grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]+"' \
        | grep -oE 'https://[^"]+' | grep -E 'sha256sums\.txt$' | head -1 || true)"
    [[ -n "$RELEASE_URL" ]] || die "no x86_64 release asset found; pass --release-url"
fi

CLEAN_URL="${RELEASE_URL%%\?*}"
CLEAN_URL="${CLEAN_URL%%#*}"
if [[ -z "$SUMS_URL" && "$CLEAN_URL" == https://* ]]; then
    SUMS_URL="${CLEAN_URL%/*}/sha256sums.txt"
fi

TARBALL="$TMP_DIR/${CLEAN_URL##*/}"
log "downloading $RELEASE_URL"
curl -fL --retry 3 --connect-timeout 20 --max-time 600 -o "$TARBALL" "$RELEASE_URL"

if [[ -n "$EXPECTED_SHA256" ]]; then
    actual="$(sha256sum "$TARBALL" | awk '{print $1}')"
    [[ "$actual" == "$EXPECTED_SHA256" ]] || die "sha256 mismatch: expected $EXPECTED_SHA256, got $actual"
elif [[ -n "$SUMS_URL" ]]; then
    curl -fsSL --connect-timeout 20 --max-time 60 "$SUMS_URL" -o "$TMP_DIR/sha256sums.txt" \
        || die "failed to download release checksums ($SUMS_URL); pass --sha256 explicitly if mirroring"
    [[ -s "$TMP_DIR/sha256sums.txt" ]] || die "downloaded sha256sums.txt is empty"
    (cd "$TMP_DIR" && sha256sum -c sha256sums.txt --ignore-missing) \
        || die "release checksum verification failed"
else
    die "no --sha256 and no sha256sums.txt available; refusing unverified download"
fi

tar -xzf "$TARBALL" -C "$TMP_DIR"
bundle="$(find "$TMP_DIR" -maxdepth 1 -type d -name 'sigv-*' ! -path "$TMP_DIR" | head -1 || true)"
[[ -n "$bundle" && -x "$bundle/install.sh" ]] || die "release bundle missing install.sh"

args=(--with-session --bundle "$bundle")
[[ "$ASSUME_YES" -eq 1 ]] && args+=(--yes)
"$bundle/install.sh" "${args[@]}"

log "installation complete"
log "reboot and select Niri in SDDM, then run: ~/.local/bin/sigv doctor"
