#!/usr/bin/env bash
# Build and package SIGV release binaries for real Niri-session testing.
#
# Usage:
#   ./dev/release.sh [--no-build] [--version=X.Y.Z] [--out=DIR]
#
# Output:
#   target/release-bundle/sigv-<version>-<arch>/
#   target/release-bundle/sigv-<version>-<arch>.tar.gz
#   target/release-bundle/sha256sums.txt
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DO_BUILD=1
OUT_ROOT="$REPO_ROOT/target/release-bundle"
VERSION="${SIGV_VERSION:-}"
ARCH="$(uname -m)"

for arg in "$@"; do
    case "$arg" in
        --no-build) DO_BUILD=0 ;;
        --version=*) VERSION="${arg#--version=}" ;;
        --out=*) OUT_ROOT="${arg#--out=}" ;;
        -h|--help)
            echo "Usage: $0 [--no-build] [--version=X.Y.Z] [--out=DIR]"
            exit 0
            ;;
        *)
            echo "unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

if [[ -z "$VERSION" ]]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -1)"
fi
[[ -n "$VERSION" ]] || { echo "cannot determine version" >&2; exit 1; }

BUNDLE_NAME="sigv-${VERSION}-${ARCH}"
OUT_ROOT="$(realpath -m "$OUT_ROOT")"
case "$OUT_ROOT" in
    "$REPO_ROOT"/target/*) ;;
    *) echo "refusing output outside $REPO_ROOT/target: $OUT_ROOT" >&2; exit 1 ;;
esac
OUT="$OUT_ROOT/$BUNDLE_NAME"

if [[ "$DO_BUILD" == "1" ]]; then
    echo "[release] building sigv-daemon / sigv / sigv-settings (release)..."
    (cd "$REPO_ROOT" && cargo build --release --locked -p sigv-daemon -p sigv-cli -p sigv-settings)
fi
for bin in sigv-daemon sigv sigv-settings; do
    [[ -x "$REPO_ROOT/target/release/$bin" ]] || {
        echo "missing release binary: target/release/$bin (build first or drop --no-build)" >&2
        exit 1
    }
done

[[ "$OUT" == "$OUT_ROOT/"* ]] || { echo "unsafe bundle path: $OUT" >&2; exit 1; }
rm -rf "$OUT"
mkdir -p "$OUT/bin" "$OUT/share/sigv/helpers" "$OUT/share/sigv/contrib" "$OUT/share/sigv/docs"
install -m755 "$REPO_ROOT/target/release/sigv-daemon" "$OUT/bin/"
install -m755 "$REPO_ROOT/target/release/sigv" "$OUT/bin/"
install -m755 "$REPO_ROOT/target/release/sigv-settings" "$OUT/bin/"
install -m755 "$REPO_ROOT/contrib/niri/sigv-bt-keyboard" "$OUT/bin/"
install -m755 "$REPO_ROOT/contrib/niri/sigv-idle" "$OUT/bin/"

# Helpers: keep scripts + pyproject, exclude local venv/cache.
tar -C "$REPO_ROOT/helpers" \
    --exclude=.venv --exclude=__pycache__ --exclude='*.pyc' \
    -cf - . | tar -C "$OUT/share/sigv/helpers" -xf -

cp -a "$REPO_ROOT/contrib/." "$OUT/share/sigv/contrib/"
cp -a "$REPO_ROOT/docs/README.md" "$REPO_ROOT/docs/ARCHITECTURE.md" \
    "$REPO_ROOT/docs/SESSION_INTEGRATION.md" "$REPO_ROOT/docs/GETTING_STARTED.md" \
    "$REPO_ROOT/docs/KEYBINDINGS.md" "$REPO_ROOT/docs/INPUT_METHOD.md" \
    "$OUT/share/sigv/docs/"
mkdir -p "$OUT/docs/images"
cp -a "$REPO_ROOT/docs/GETTING_STARTED.md" "$REPO_ROOT/docs/KEYBINDINGS.md" \
    "$REPO_ROOT/docs/INPUT_METHOD.md" "$OUT/docs/"
cp -a "$REPO_ROOT/docs/images/sigv-desktop.png" "$OUT/docs/images/"
cp -a "$REPO_ROOT/README.md" "$OUT/README.md"
cp -a "$REPO_ROOT/CHANGELOG.md" "$OUT/CHANGELOG.md"
cp -a "$REPO_ROOT/LICENSE" "$OUT/LICENSE"
cp -a "$REPO_ROOT/contrib/install/README.md" "$OUT/INSTALL.md"

cat > "$OUT/BUILD-INFO" <<INFO
sigv_version=$VERSION
git_commit=$(git -C "$REPO_ROOT" rev-parse --short HEAD)
git_describe=$(git -C "$REPO_ROOT" describe --tags --always --dirty 2>/dev/null || true)
arch=$ARCH
profile=release
built_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)
INFO

install -m755 "$REPO_ROOT/contrib/install/install.sh" "$OUT/install.sh"
install -m755 "$REPO_ROOT/contrib/install/uninstall.sh" "$OUT/uninstall.sh"
install -m755 "$REPO_ROOT/contrib/install/update.sh" "$OUT/update.sh"
install -m755 "$REPO_ROOT/contrib/install/bootstrap-arch-vm.sh" "$OUT/bootstrap-arch-vm.sh"

# Reproducible-ish archive; checksum covers the archive, not the extracted tree.
tar -C "$OUT_ROOT" -czf "$OUT.tar.gz" "$BUNDLE_NAME"
( cd "$OUT_ROOT" && sha256sum "$BUNDLE_NAME.tar.gz" > sha256sums.txt.tmp && mv sha256sums.txt.tmp sha256sums.txt )

echo
echo "[release] bundle:  $OUT"
echo "[release] archive: $OUT.tar.gz"
echo "[release] sha256:  $(cut -d' ' -f1 "$OUT_ROOT/sha256sums.txt")"
echo "[release] install: tar -xzf $OUT.tar.gz -C $OUT_ROOT && $OUT/install.sh --with-session --yes"
