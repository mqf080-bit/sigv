# SIGV Documentation

## User Guides

- **[Getting Started](GETTING_STARTED.md)** — installation, first Niri login, launcher modes (`Apps` / `Commands` / `Calculator` / `Files`), self-updates, configuration paths, and troubleshooting.
- **[Keybindings](KEYBINDINGS.md)** — complete default `Mod` (`Super`) keymap shipped in `contrib/niri/sigv-session.kdl`.
- **[Installer, Update & Uninstall](../contrib/install/README.md)** — Arch VM bootstrap, KDE coexistence, `--sync-binds`, optional NiriMod 0.5.0, and conservative uninstall policy.
- **[Chinese Input Method (Fcitx5 + Rime)](INPUT_METHOD.md)** — setting up Fcitx5 + Rime + 雾凇拼音 under Niri 26.04 with native `zwp_text_input_v3`.
- **[Session Integration](SESSION_INTEGRATION.md)** — Niri KDL includes, portals, polkit, `sigv-idle`, Bluetooth keyboard rescue, and ecosystem theme bridging (GTK, Qt6, wofi, Starship).

## Architecture & Design

- **[Architecture](ARCHITECTURE.md)** — crate topology, event loop, Zero-Idle rendering invariants, and IPC contracts.
- **[Design Language](../design/LANGUAGE.md)** — `0px` right-angle grammar, `2px` Signal Blade, OKLCH 6-color wallpaper chroma, `SIGV Expo` motion tokens, and WCAG contrast budgets.
- **[Surface Specifications](../design/SURFACES.md)** — `wlr-layer-shell` geometry and interaction specs for all SIGV surfaces.
- **[Settings Workbench Spec](../design/SETTINGS_SPEC.md)** — 11-domain control center design and live config-diff workflow.

## Engineering Records & Roadmap

- **[S4 Packaging & Live Acceptance](S4.md)** — release bundle verification and real-hardware Niri acceptance notes.
- **[Review & Fix Plan](REVIEW_FIX_PLAN.md)** — post-release audit waves and hardware bugfixes.
- **[Future Roadmap](FUTURE.md)** — planned enhancements and post-v1 ideas.
- **[Contributing](../CONTRIBUTING.md)** · **[Security Policy](../SECURITY.md)** · **[Changelog](../CHANGELOG.md)**
