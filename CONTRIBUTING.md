# Contributing to SIGV

Thank you for your interest in contributing to **SIGV**!

## Architecture Overview

SIGV is a Cargo workspace (`edition = "2024"`, `#![deny(unsafe_code)]` via `[workspace.lints.rust]`):

| Crate | Role |
| --- | --- |
| `sigv-daemon` | Main Wayland shell daemon (`sigv-bar`, `sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-tray`, `sigv-launcher`, `sigv-dashboard`, `sigv-osd`, `sigv-notify`, `sigv-lock`, desktop widgets, wallpaper & backdrop) |
| `sigv-render` | `wgpu` renderer, Taffy layout engine, `cosmic-text` typography, Wayland `wlr-layer-shell`, `ext-session-lock-v1`, `wlr-gamma-control`, `zwp_text_input_v3` IME |
| `sigv-sys` | Native async `zbus` D-Bus backends (UPower, logind, NetworkManager, BlueZ `Agent1`, MPRIS, SNI tray, `org.freedesktop.Notifications`) and `/proc` telemetry |
| `sigv-ipc` | Niri 26.04+ blocking `EventStream` IPC client and CLI/Helper JSON-Lines wire protocols |
| `sigv-chroma` | Single-decode OKLCH 6-color dynamic wallpaper & album-art palette extractor |
| `sigv-config` | Modular `~/.config/sigv/*.toml` schema, atomic save, `inotify` hot-reload, Niri KDL scanner |
| `sigv-motion` | `SIGV Expo` (`200ms/155ms`, zero-overshoot) motion curves and tokens |
| `sigv-settings` | Standalone 11-domain control center application |
| `sigv-cli` | Zero-GPU control client (`sigv toggle`, `sigv doctor`, `sigv update`, `sigv tool ...`) |

## Core Invariants

Please preserve these invariants in every change:

1. **Zero-Idle discipline**: no polling timers or background repaints at rest (`0` idle frames/wakeups). Event-driven blocking IPC, D-Bus signals, and single-shot timers only.
2. **Memory safety**: `unsafe_code = "deny"` is enforced across the workspace.
3. **No shell interpolation**: pass literal `OsStr` argv arrays to `std::process::Command` rather than building `sh -c` strings from user or filesystem input.
4. **Sandbox isolation**: honor `SIGV_ISOLATED=1` so nested development/test sessions never mutate host configs, portals, or hardware.
5. **Visual grammar**: maintain `0px` right-angle geometry, polarity-matched `1px` outlines, and WCAG-checked contrast across Dark and Light polarities.

## Local Development

```bash
# Lint (zero warnings allowed)
cargo clippy --workspace --all-targets --locked -- -D warnings

# Run the full test suite under an isolated D-Bus session
dbus-run-session -- cargo test --workspace --locked

# Validate shell scripts
bash -n contrib/install/*.sh contrib/niri/sigv-idle contrib/niri/sigv-bt-keyboard dev/*.sh

# Build release binaries
cargo build --release --locked -p sigv-daemon -p sigv-cli -p sigv-settings
```

To test changes inside a live Niri session:

```bash
./dev/refresh-shell.sh --build --install
```

## Pull Requests

- Keep commits focused and descriptive (`feat(...)`, `fix(...)`, `chore(...)`, `docs(...)`).
- Add regression unit tests for bug fixes and new behaviors.
- Verify `cargo clippy --workspace --all-targets -- -D warnings` and `dbus-run-session -- cargo test --workspace` pass before opening a PR.
