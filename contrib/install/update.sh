#!/usr/bin/env bash
# Update an existing SIGV install from a release bundle or GitHub latest.
#
# Usually invoked as `sigv update`. Installed copies live at
#   ~/.local/share/sigv/scripts/update.sh
# Examples:
#   ./update.sh --restart               # install this bundle
#   ./update.sh --latest --restart      # download the latest GitHub release
#   ./update.sh --check                 # compare versions, install nothing
#
# This never touches packages or user configuration by default; it replaces the
# SIGV payload and refreshes the manifest. Pass --with-session when a release
# also needs the session/KDL migration.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
INSTALL="$SCRIPT_DIR/install.sh"
[[ -x "$INSTALL" ]] || { echo "[update] missing $INSTALL" >&2; exit 1; }

exec "$INSTALL" --update "$@"
