# SIGV Virtual Dev Harness & KDE Nested Niri Kit

Automated harness scripts use an ephemeral `/tmp/sigv-dev-XXXXXX` sandbox; the interactive
nested-Niri launcher uses a persistent `target/nested-niri-sandbox` so SIGV settings survive
a session restart. Both isolate the host with a private `dbus-run-session`, so your KDE
Plasma session, `~/.config/`, and `xdg-desktop-portal-kde` are never modified.

## Quick Commands

### 1. Run automated M0 virtual harness verification
```bash
./dev/sandbox.sh ./dev/verify_harness.py
```

### 2. Launch nested Niri 26.04 inside KDE Plasma (Wayland)
```bash
# Default: 100% isolated (private D-Bus + mock hardware, host untouched)
./dev/run-nested-niri.sh

# Hybrid live-hardware passthrough (keeps KDE & XDG_CONFIG_HOME isolated)
./dev/run-nested-niri.sh --live-sys                  # audio,media,tray,power
./dev/run-nested-niri.sh --live=audio,media,tray     # custom allowlist

# Persistent sandbox controls:
./dev/run-nested-niri.sh --reset-sandbox             # reseed fixtures, keep logs/runtime fresh
./dev/run-nested-niri.sh --sandbox-dir=target/alt    # second/parallel sandbox
```
- SIGV TOMLs live in `target/nested-niri-sandbox/config/sigv/` and survive restarts.
- `config/niri/config.kdl` is seeded from `dev/niri-dev.kdl` once, then preserved so
  display/input KDL written by `sigv-settings` survives restarts. Use `--reset-sandbox`
  after changing `dev/niri-dev.kdl` or the fixture TOMLs.
- Battery stays mocked at `76%` unless `battery` (read-only) or `power` is included in
  `--live=...` (for example `--live=audio,media,tray,battery`). `battery` never grants
  power-profile/sleep writes. A real session without a battery shows `N/A` instead of a
  fake percentage.
- Inside the nested winit window, **`Mod` is automatically mapped to `Alt`** (no clash with KDE `Super`).
- `Alt+1..9`: switch workspaces (test W4 5-slot Sliding Vernier Aperture)
- `Alt+D`: Launcher v2 · `Alt+I`: Settings v2 · `Alt+A`: Dashboard · `Alt+C`: Control · `Alt+N`: Inbox · `Alt+M`: Media
- `Alt+T`: open terminal inside nested Niri · `Alt+Shift+E`: exit nested Niri cleanly

### 3. Run inside the Arch + Niri KVM Test VM (`/mnt/sigv` virtiofs share)
Inside the VM terminal (first run installs `~/.config/niri/config.kdl` & links `~/.local/bin/sigv*`):
```bash
/mnt/sigv/dev/vm-run-sigv.sh --install-kdl
# Then start native Niri:
niri-session
# Later, after rebuilding on host (`cargo build --release ...`), hot-reload inside VM Niri:
/mnt/sigv/dev/vm-run-sigv.sh
```

### 4. Release bundle for real Niri testing

```bash
# Build release binaries, stage bin/helpers/contrib/docs, tar.gz + sha256
./dev/release.sh

# Output:
# target/release-bundle/sigv-<version>-<arch>/
# target/release-bundle/sigv-<version>-<arch>.tar.gz
# target/release-bundle/sha256sums.txt

# Install the bundle to ~/.local (or any prefix)
target/release-bundle/sigv-<version>-<arch>/install.sh --prefix=~/.local
```

### 5. Refresh the running shell inside real Niri

```bash
# From a terminal inside the real Niri session:
./dev/refresh-shell.sh --build --install

# Already built + installed:
./dev/refresh-shell.sh

# Systemd user unit instead of a Niri-spawned daemon:
./dev/refresh-shell.sh --service=sigv-daemon.service
```

`refresh-shell.sh` refuses `SIGV_ISOLATED=1`; use `./dev/reload-daemon.sh` for the nested sandbox.
It installs helpers to `$XDG_DATA_HOME/sigv/helpers` (or `~/.local/share/sigv/helpers`) so the
daemon can find them after packaging.

### 6. Bluetooth keyboard rescue (SIGV-independent)

`contrib/niri/sigv-bt-keyboard` connects already-paired/trusted keyboards and mice at Niri
startup, before/without `sigv-daemon`. It is installed by the release bundle and
`refresh-shell.sh --install`, and the default session KDL starts it. Test read-only:

```bash
./contrib/niri/sigv-bt-keyboard --dry-run
```

### 7. Hot-reload `sigv-daemon` (~1s, without closing nested Niri)
From another host terminal while nested Niri is open:
```bash
./dev/reload-daemon.sh
```

### 8. Inject mock D-Bus scenarios into the active nested Niri sandbox
```bash
source /tmp/sigv-dev-latest/env.sh
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit battery 8
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit media track 1
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit media pause
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit tray add clash-verge
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit notify critical "Low Battery" "8% left"
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py inspect
```
