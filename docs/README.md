# SIGV Documentation

## User Guides

- **[Getting Started](GETTING_STARTED.md)** — installation, first Niri login, launcher modes (`Apps` / `Commands` / `Calculator` / `Files`), live Starship preset, self-updates, configuration paths, and troubleshooting.
- **[Keybindings](KEYBINDINGS.md)** — complete default `Mod` (`Super`) keymap shipped in `contrib/niri/sigv-session.kdl`.
- **[Installer, Update & Uninstall](../contrib/install/README.md)** — Arch VM bootstrap, KDE coexistence, `--sync-binds`, optional NiriMod 0.5.0, and conservative uninstall policy.
- **[Chinese Input Method (Fcitx5 + Rime)](INPUT_METHOD.md)** — setting up Fcitx5 + Rime + 雾凇拼音 under Niri 26.04 with native `zwp_text_input_v3`.
- **[Session Integration](SESSION_INTEGRATION.md)** — Niri KDL includes, portals, polkit, `sigv-idle`, Bluetooth keyboard rescue, and ecosystem theme bridging.

## Architecture & Design

- **[Architecture](ARCHITECTURE.md)** — 9-crate workspace topology, Zero-Idle rendering engine, `zbus` D-Bus isolation, on-demand Files search, ecosystem bridge, and packaging security model.
- **[Design Language](../design/LANGUAGE.md)** — `0px` right-angle grammar, `2px` Signal Blade, OKLCH 6-color wallpaper chroma, `SIGV Expo` motion tokens, and WCAG contrast budgets.
- **[Surface Specifications](../design/SURFACES.md)** — `wlr-layer-shell` geometry and interaction specs for all SIGV surfaces.
- **[Settings Workbench Spec](../design/SETTINGS_SPEC.md)** — 11-domain control center design and live config-diff workflow.

## Project & Archive

- **[Contributing](../CONTRIBUTING.md)** · **[Security Policy](../SECURITY.md)** · **[Changelog](../CHANGELOG.md)**
- **[Archived Engineering Plans & Logs](archive/README.md)** — completed v1/v2 milestone plans, S3.5/S4 acceptance records, and post-release audit trackers.
