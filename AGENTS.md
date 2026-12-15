# AGENTS.md

Instructions for coding agents working in the **SIGV** repository.
For deeper system design details, see `docs/ARCHITECTURE.md` and `CONTRIBUTING.md`.

## Repository Map

SIGV is a Rust 2024 Cargo workspace (`unsafe_code = "deny"`) implementing a native `wgpu` Wayland desktop shell for **Niri 26.04+**:

- `crates/sigv-daemon` — Main shell daemon: event loop (`calloop`), all Wayland layer-shell / session-lock surfaces (`bar`, `control`, `inbox`, `media`, `tray`, `launcher`, `dashboard`, `osd`, `notify`, `lock`, desktop widgets, wallpaper), ecosystem bridge (Kitty, Starship, GTK/Niri/Wofi sync), and power/idle orchestration.
- `crates/sigv-render` — `wgpu` renderer, `taffy` layout, `cosmic-text` typography, Wayland protocol bindings (`wlr-layer-shell`, `ext-session-lock-v1`, `wlr-gamma-control`, `zwp_text_input_v3`).
- `crates/sigv-sys` — Async `zbus` D-Bus backends (UPower, logind, NetworkManager, BlueZ `Agent1`, MPRIS, SNI tray, `org.freedesktop.Notifications`), audio, brightness, and `/proc` telemetry.
- `crates/sigv-ipc` — Niri blocking `EventStream` client and CLI/Settings/Helper JSON-Lines IPC protocols.
- `crates/sigv-chroma` — Single-decode OKLCH 6-color palette extraction from wallpapers and album art.
- `crates/sigv-config` — Modular `~/.config/sigv/*.toml` schema, atomic writes, `inotify` hot-reload, and Niri KDL scanner/writer.
- `crates/sigv-motion` — `SIGV Expo` (`200ms/155ms`, zero-overshoot) motion curves and animation primitives.
- `crates/sigv-settings` — Standalone 11-domain control center GUI.
- `crates/sigv-cli` — Zero-GPU CLI client (`sigv toggle`, `sigv doctor`, `sigv update`, `sigv tool ...`).
- `contrib/` — Installer/updater/uninstaller (`install/`), Niri config & `sigv-idle` (`niri/`), Starship preset (`starship/`), systemd units (`systemd/`).
- `helpers/` — Out-of-process Python desktop widget helpers (weather, agenda, lyrics).
- `dev/` — Local build/reload (`refresh-shell.sh`, `reload-daemon.sh`), release packaging (`release.sh`), and nested Niri / mock-bus test harnesses.
- `site/` — Static GitHub Pages showcase (`index.html`, `style.css`, `app.js`).

## Non-Negotiable Invariants

1. **Zero-Idle discipline**: No polling loops, unconditional frame callbacks, or background repaints at rest (`0` idle frames/wakeups). Drive updates from blocking IPC, D-Bus signals, `inotify`, or single-shot timers that disarm when idle.
2. **Safe Rust only**: `[workspace.lints.rust] unsafe_code = "deny"` applies to every crate. Never introduce `unsafe` blocks or relax workspace lints.
3. **No shell interpolation**: Pass literal `OsStr` argv arrays to `std::process::Command`. Never build `sh -c` strings from user input, desktop entries, or filesystem paths.
4. **Sandbox isolation**: Respect `SIGV_ISOLATED=1` and `sigv_sys::HardwarePolicy` so nested dev sessions and tests never mutate host configs, portals, or hardware state.
5. **Visual & UX grammar**: Keep strict `0px` right-angle geometry, polarity-matched `1px` outlines, WCAG-checked contrast across Dark/Light polarities, and Freedesktop locale resolution (never hardcode locale-specific UI/search strings).
6. **Clean builds**: Zero Cargo manifest, rustc, and Clippy warnings (`-D warnings`).

## Architecture Pitfalls to Avoid

- **Never block the UI / `calloop` thread**: Offload D-Bus mutations (Wi-Fi/Bluetooth/power/MPRIS), filesystem walks, and fuzzy indexing to worker threads or async tasks; push authoritative state updates back via channels rather than leaving optimistic UI out of sync.
- **Keep `sigv-daemon` and `sigv-settings` in sync**: Config mutations must use atomic writes in `sigv-config` and go through the settings/daemon IPC or reload path so both surfaces reflect the same state.
- **Process & lock lifecycle**: Changes to `install.sh`, `update.sh`, `reload-daemon.sh`, or `sigv-idle` must preserve `daemon.lock` single-instance semantics, clean systemd/non-systemd restarts, and `swayidle` reload handling.
- **Privacy in repo assets**: Never commit unredacted personal Wi-Fi SSIDs, hostnames, Bluetooth adapter names, or locations in screenshots, fixtures, or docs.

## Verification

Run before finishing any code change (mirrors `.github/workflows/ci.yml`):

```bash
# 1. Lint (0 warnings)
cargo clippy --workspace --all-targets --locked -- -D warnings

# 2. Full workspace test suite under an isolated D-Bus session
dbus-run-session -- cargo test --workspace --locked

# 3. Shell scripts (when touching contrib/ or dev/)
bash -n \
  contrib/install/install.sh \
  contrib/install/update.sh \
  contrib/install/uninstall.sh \
  contrib/install/bootstrap-arch-vm.sh \
  contrib/niri/sigv-idle \
  contrib/niri/sigv-bt-keyboard \
  dev/refresh-shell.sh \
  dev/reload-daemon.sh \
  dev/release.sh

# 4. Static site JS (when touching site/)
node --check site/app.js
```

For live verification inside a running Niri session:

```bash
./dev/refresh-shell.sh --build --install
```

## Git & Release Hygiene

- Use concise conventional commit messages (`feat(...)`, `fix(...)`, `docs(...)`, `chore(...)`).
- Add regression unit tests for bug fixes and behavioral changes.
- Do not push, tag, or publish GitHub releases unless explicitly requested.
