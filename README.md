# SIGV

> **Signal · Vector · Velocity** — A high-efficiency Wayland desktop shell for **Niri**, built in **Rust** with event-driven **Python** helpers.  
> *前卫 · 硬朗 · 干净利落 · 简约风格背后的堆料主义 — Built in Rust, codenamed SIGV, never segfaults.*

## Install

Release bundles install downloaded binaries without a Rust toolchain:

```bash
./install.sh --with-session --yes   # fresh Arch/Niri session
./update.sh --restart               # update payload
./uninstall.sh                      # conservative removal
```

See [`contrib/install/README.md`](contrib/install/README.md) for the VM bootstrap,
KDE-present handling, and uninstall policy.

## Current Milestone: `design-v1.0` (Design Phase Locked)

All three design stages are complete and locked as the **v1.0 visual, motion, and surface baseline**:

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
