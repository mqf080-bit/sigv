# SIGV

> **Signal · Vector · Velocity** — A Zero-Idle Wayland desktop shell for **Niri 26.04**, built in **100% safe Rust** (`#![deny(unsafe_code)]`) with native `wgpu` rendering and event-driven D-Bus integration.

[![CI](https://github.com/mqf080-bit/sigv/actions/workflows/ci.yml/badge.svg)](https://github.com/mqf080-bit/sigv/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mqf080-bit/sigv?style=flat-square&color=e06c75)](https://github.com/mqf080-bit/sigv/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![Website](https://img.shields.io/badge/site-github.io%2Fsigv-111111?style=flat-square)](https://mqf080-bit.github.io/sigv/)

![SIGV Spatial Dashboard on Niri 26.04](docs/images/sigv-dashboard.jpg)

*SIGV Spatial Dashboard (`Mod+A`) on Niri 26.04: 12-column live telemetry, per-track album-art OKLCH spectrum, solar daylight rail, workspace switcher, and floating bottom bar.*

| Launcher (`Mod+Space`) & Corner Widgets | Control Center (`Mod+C`) |
| :---: | :---: |
| ![SIGV Launcher and desktop widgets](docs/images/sigv-launcher.jpg) | ![SIGV Control Center](docs/images/sigv-control.jpg) |
| **Inbox (`Mod+N`) — Weather, Calendar & Notifications** | **Live OKLCH Starship Prompt & Frosted Terminal** |
| ![SIGV Inbox](docs/images/sigv-inbox.jpg) | ![SIGV live OKLCH Starship prompt](docs/images/sigv-starship.jpg) |

---

## Why SIGV?

Most Wayland desktop shells assemble Electron, GTK/WebKit, or QtQuick layers with background polling scripts. SIGV is engineered as a **single native Rust daemon** (`sigv-daemon`) plus a standalone settings workbench (`sigv-settings`) and zero-GPU CLI (`sigv`):

- **Zero-Idle iGPU & CPU Discipline** — Strictly event-driven over Niri's blocking `EventStream`, native `zbus` D-Bus signals, `inotify` config watchers, and minute-aligned single-shot timers. At rest, `sigv-daemon` sits at `0%` GPU / `0%` CPU wakeups.
- **100% Safe Rust Core** — `[workspace.lints.rust] unsafe_code = "deny"` across all 9 crates (`wgpu`, `smithay-client-toolkit`, `taffy`, `cosmic-text`, `zbus`). No Electron, no QtQuick runtime, no `sh -c` command interpolation.
- **Native Wayland & Linux Protocol Stack** — `wlr-layer-shell`, `ext-background-effect-v1` (Niri 26.04 frosted blur), `ext-session-lock-v1` (`sigv-lock` with PAM `unix_chkpwd`), `wlr-gamma-control` (Night Light), `zwp_text_input_v3` (native Fcitx5 CJK IME), plus direct D-Bus backends for UPower, logind (lid/suspend/inhibitors), NetworkManager, scoped BlueZ `Agent1` pairing, MPRIS, StatusNotifierItem (`DBusMenu`), and `org.freedesktop.Notifications`.
- **Swiss Architectural Visual Grammar** — Locked `0px` absolute right angles, `2px` Signal Blade indicators, `■` registration marks, single-decode **OKLCH 6-color dynamic chroma** extracted from wallpapers & album art, instant Dark/Light polarity switching, and live ecosystem theming (Niri focus rings, GTK3/4 + portal, `qt6ct`, `wofi`, and a live OKLCH **Starship** prompt).
- **Fast On-Demand Launcher (`Mod+Space`)** — Four modes (`Apps /`, `Commands >`, `Calculator =`, `Files ~`) with Freedesktop locale-aware `.desktop` indexing, non-recursive 1-level directory browsing + Fish-style inline ghost autocomplete (`→` / `Ctrl+Enter`), BFS recursive search with strict boundary-aware fuzzy ranking, and cancellable off-UI-thread matching over 250k+ paths with zero background indexing when idle.

---

## Install (Arch Linux + Niri 26.04)

Prebuilt release bundles ship binaries, helpers, session snippets, and fail-closed SHA-256 verification. **No Rust toolchain is needed on the target machine.**

```bash
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sigv-0.1.9-x86_64.tar.gz
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sha256sums.txt
sha256sum -c sha256sums.txt

tar -xzf sigv-0.1.9-x86_64.tar.gz
cd sigv-0.1.9-x86_64

./install.sh --with-session --yes   # fresh Arch / Niri session
# ./install.sh --with-session --with-nirimod --yes  # optional NiriMod 0.5.0
```

### Update & Uninstall

After the first install, update straight from GitHub Releases (no `sudo` required; preserves `~/.config/sigv` and `~/.config/niri/config.kdl`):

```bash
sigv update --check
sigv update
```

Uninstall cleanly from an extracted release bundle (keeps your config and shared system packages by default):

```bash
cd sigv-0.1.9-x86_64
./uninstall.sh
```

See [contrib/install/README.md](contrib/install/README.md) for the Arch VM bootstrap script, existing KDE Plasma coexistence, `--sync-binds`, NiriMod, and uninstall flags.

---

## Build from Source (Other Distros & Developers)

SIGV builds on any modern Linux distribution running **Niri 26.04+** with Rust stable (Edition 2024, `>= 1.85`):

**Build dependencies:** `pkg-config`, Wayland client libraries (`libwayland`), `libxkbcommon`, `fontconfig`, and a Vulkan or GLES GPU driver.  
**Optional runtime tools:** `swayidle`, `brightnessctl`, `cliphist`, `wl-clipboard`, `wofi`, `grim`, `slurp`, `swappy`, `fish`, `starship`.

```bash
git clone https://github.com/mqf080-bit/sigv.git
cd sigv

# Build release binaries
cargo build --release --locked -p sigv-daemon -p sigv-cli -p sigv-settings

# Verify lints & full test suite
cargo clippy --workspace --all-targets --locked -- -D warnings
dbus-run-session -- cargo test --workspace --locked

# Install into ~/.local and refresh a running Niri session
./dev/refresh-shell.sh --install
```

---

## Default Shortcuts (`Mod` = `Super`)

| Shortcut | Action |
| --- | --- |
| `Mod+Space` | Launcher (`Apps /`, `Commands >`, `Calculator =`, `Files ~`) |
| `Mod+A` | Spatial Dashboard (12-col telemetry, battery ETA, workspaces, media) |
| `Mod+C` | Control Center (audio, brightness, Wi-Fi, Bluetooth, Night Light, power) |
| `Mod+N` | Inbox (notifications, calendar, agenda, weather) |
| `Mod+Shift+M` | Media Player (MPRIS, album-art OKLCH chroma, seek, transport) |
| `Mod+I` | SIGV Settings Workbench (11 domains, live config diff) |
| `Mod+Shift+L` | Two-stage Lock Screen (`ext-session-lock-v1`) |
| `Mod+B` / `Mod+Shift+W` | Toggle Bar Form (Rail ↔ Tri-Island) / Cycle Widget Style |
| `Mod+V` / `Mod+.` / `Mod+Shift+C` | Clipboard History / Emoji Picker / Screen Color Picker |
| `Mod+S` / `Mod+Shift+S` / `Mod+Ctrl+S` | Screenshot Region / Screen / Capture & Edit |

Full keymap: [`docs/KEYBINDINGS.md`](docs/KEYBINDINGS.md).

---

## Documentation

Browse the complete documentation index at **[`docs/README.md`](docs/README.md)**:

- **User Guides**: [`GETTING_STARTED.md`](docs/GETTING_STARTED.md) · [`KEYBINDINGS.md`](docs/KEYBINDINGS.md) · [`INPUT_METHOD.md`](docs/INPUT_METHOD.md) · [`contrib/install/README.md`](contrib/install/README.md)
- **Design & Architecture**: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · [`design/LANGUAGE.md`](design/LANGUAGE.md) · [`design/SURFACES.md`](design/SURFACES.md) · [`design/SETTINGS_SPEC.md`](design/SETTINGS_SPEC.md)
- **Project**: [`CHANGELOG.md`](CHANGELOG.md) · [`CONTRIBUTING.md`](CONTRIBUTING.md) · [`SECURITY.md`](SECURITY.md)

---

## Current Release: `v0.1.9`

`v0.1.9` adds live OKLCH **Starship** prompt theming (`~/.config/sigv/starship.toml`), switches Launcher `.desktop` indexing to standard Freedesktop locale resolution (`LC_ALL`/`LC_MESSAGES`/`LANG`), closes remaining `daemon.lock` / systemd restart and fail-closed VM bootstrap gaps, brings workspace Cargo/Clippy warnings to zero, and ships GitHub Actions CI + the live showcase site at [`mqf080-bit.github.io/sigv`](https://mqf080-bit.github.io/sigv/). See [`CHANGELOG.md`](CHANGELOG.md) for full release history.

## License

MIT — see [`LICENSE`](LICENSE).
