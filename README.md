# SIGV

> **Signal · Vector · Velocity** — A high-efficiency Wayland desktop shell for **Niri**, built in **Rust** with event-driven **Python** helpers.  
> *前卫 · 硬朗 · 干净利落 · 简约风格背后的堆料主义 — Built in Rust, codenamed SIGV, never segfaults.*

![SIGV desktop on Niri 26.04](docs/images/sigv-desktop.png)

*SIGV: clock, agenda, workspace bar, and the Niri overview backdrop.*

## Install

Download the latest release bundle from
[GitHub Releases](https://github.com/mqf080-bit/sigv/releases/latest):

```bash
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sigv-0.1.8-x86_64.tar.gz
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sha256sums.txt
sha256sum -c sha256sums.txt

tar -xzf sigv-0.1.8-x86_64.tar.gz
cd sigv-0.1.8-x86_64

./install.sh --with-session --yes   # fresh Arch/Niri session
# ./install.sh --with-session --with-nirimod --yes  # optional NiriMod 0.5.0
```

After the first install, update straight from GitHub Releases:

```bash
sigv update
sigv update --check
```

Uninstall from an extracted release bundle:

```bash
cd sigv-0.1.8-x86_64
./uninstall.sh
```

See [installer documentation](https://github.com/mqf080-bit/sigv/blob/main/contrib/install/README.md) for the VM bootstrap,
KDE-present handling, `--sync-binds`, NiriMod, and uninstall policy.
See [`CHANGELOG.md`](CHANGELOG.md) for the release notes.

## Documentation

- [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) — install, first login,
  configuration, updates, troubleshooting.
- [`docs/KEYBINDINGS.md`](docs/KEYBINDINGS.md) — complete default Niri/SIGV keymap.
- [`docs/INPUT_METHOD.md`](docs/INPUT_METHOD.md) — Fcitx5 + Rime + 雾凇拼音 setup.
- [`docs/S4.md`](docs/S4.md) — S4 packaging, installer, and live acceptance record.
- [installer documentation](https://github.com/mqf080-bit/sigv/blob/main/contrib/install/README.md) — installer, update,
  uninstall, VM bootstrap, and NiriMod.

## Current Release: `v0.1.8`

`v0.1.8` hardens the v0.1.7 self-update and launcher release with non-recursive 1-level
explicit-path browsing and Fish-style inline ghost completion (`→` / `Ctrl+Enter`), BFS
recursive indexing, noise-free boundary-aware fuzzy ranking, and cancellable off-UI-thread
matching over large (`> 10k`) file trees, alongside systemd-safe self-update restarts,
sudo-free `sigv update`, and `SIGV_ISOLATED=1` safety guards. File indexing remains
session-scoped and memory-only: nothing scans while the launcher is idle. It keeps the
security hardening and native D-Bus, BlueZ, suspend/lid, `sigv-idle`, battery ETA, and
notification work from v0.1.4–v0.1.7.
Earlier releases are recorded in [`CHANGELOG.md`](CHANGELOG.md). The `design-v1.0`
visual, motion, and surface baseline remains
locked:

- **Design Constitution (`design/`)**
  - [`design/LANGUAGE.md`](design/LANGUAGE.md) — Locked v1.0 visual grammar (`0px` absolute right angles, `2px` signal blade, `■` registration marks, `1px` polarity-matched `--outline`, OKLCH 6-color dynamic wallpaper chroma, `SIGV Expo` `200ms/155ms` zero-overshoot motion tokens, Zero-Idle iGPU laws)
  - [`design/SURFACES.md`](design/SURFACES.md) — 8 locked `wlr-layer-shell` surfaces (`sigv-bar`, `sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-tray`, `sigv-launcher`, `sigv-osd`, `sigv-notify`), `sigv-settings`, and future `sigv-widget-*` extension contract
  - [`design/SETTINGS_SPEC.md`](design/SETTINGS_SPEC.md) — Full desktop control center specification (11 domains, three-pane workbench, live `LIVE STAGE ↔ CONFIG DIFF` inspector)
  - [`design/MOCKUP_PLAN.md`](design/MOCKUP_PLAN.md) — Stage 1–3 completion record and engineering handoff

- **Interactive Mockups & Baselines (`design/mockups/`)**
  - **Stage 1 Static Baseline**: [`design/mockups/static-v1/`](design/mockups/static-v1/README.md) (archived snapshot + 15 previews) & [`design/mockups/static/`](design/mockups/static/index.html)
  - **Stage 2 Desktop Simulation & Motion Lab**: [`design/mockups/desktop-sim/`](design/mockups/desktop-sim/README.md) (interactive 8-surface sandbox, live client-side OKLCH wallpaper extractor, Win8 non-linear Motion Lab, `motion-tokens.json` & `chroma-tokens.json` export)
  - **Stage 3 Full Desktop Control Center**: [`design/mockups/settings/`](design/mockups/settings/README.md) (11-domain three-pane workbench + 11 previews)

> **Note on local wallpapers**: The interactive mockups reference local high-resolution wallpapers in `/Wallpapers/` (ignored by Git to keep repository history lightweight). Drop your own wallpapers into `Wallpapers/` or drag-and-drop any image directly onto the Stage 2 / Stage 3 mockups to run live OKLCH extraction.
