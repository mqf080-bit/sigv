# SIGV Virtual Dev Harness & KDE Nested Niri Kit

All scripts in `dev/` run inside an isolated `/tmp/sigv-dev-XXXXXX` sandbox with a private `dbus-run-session` so your host KDE Plasma session, `~/.config/`, and `xdg-desktop-portal-kde` are never modified.

## Quick Commands

### 1. Run automated M0 virtual harness verification
```bash
./dev/sandbox.sh ./dev/verify_harness.py
```

### 2. Launch nested Niri 26.04 inside KDE Plasma (Wayland)
```bash
./dev/run-nested-niri.sh
```
- Inside the nested winit window, **`Mod` is automatically mapped to `Alt`** (no clash with KDE `Super`).
- `Alt+1..9`: switch workspaces (test W4 5-slot Sliding Vernier Aperture)
- `Alt+T`: open terminal inside nested Niri
- `Alt+Shift+E`: exit nested Niri cleanly

### 3. Hot-reload `sigv-daemon` (~1s, without closing nested Niri)
From another host terminal while nested Niri is open:
```bash
./dev/reload-daemon.sh
```

### 4. Inject mock D-Bus scenarios into the active nested Niri sandbox
```bash
source /tmp/sigv-dev-latest/env.sh
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit battery 8
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit media track 1
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit media pause
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit tray add clash-verge
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py emit notify critical "Low Battery" "8% left"
./dev/mock-bus/.venv/bin/python ./dev/sigv-dev.py inspect
```
