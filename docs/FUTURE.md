# SIGV — Future Roadmap & Design Parking Lot

> **Baseline Snapshot**: v2.0 Surface Phases **0–4** are complete on `main` (`ba02177`, 54/54 Rust unit tests + 6/6 isolated sandbox harness passing, live-verified on nested Niri 26.04 with Fcitx5 Chinese IME and Zero-Idle `frames=0, wakeups=0`).
>
> Active System Integration milestones (**S0–S4**: real SNI tray, editable Control Center, real Settings backends, read-only cloud `.ics`, hybrid `SIGV ↔ eww` widget bridge, and native Niri packaging) are tracked in [`docs/INTEGRATION_PLAN.md`](INTEGRATION_PLAN.md).
>
> This document records completed v2 milestones and post-integration nice-to-haves (Dolphin skinning, clipboard/color-picker/emoji utilities).

---

## 1. Completed / Locked in v2.0 & System Integration

### 1.1 Desktop Widgets (`sigv-widget-*` + `eww` Hybrid Bridge)
- **Status**: Native corner-staggered built-in widgets (`sigv-widget-clock` with `SOLAR`/`NIGHT` rail, `sigv-widget-agenda`, `sigv-widget-media`) landed in Phase 3 (`97a7555`).
- **Locked Integration Strategy (Option A)**: Keep the 3 native widgets as optional toggles AND add a first-class **`SIGV ↔ eww` bridge** (dynamic `~/.config/eww/sigv-tokens.scss` + occlusion auto-sleep sync + `sigv-settings` toggle manager) in Milestone **S3**.

### 1.2 Calendar / Agenda (Read-Only Cloud `.ics`)
- **Decision**: Do **not** build a desktop calendar editor (user manages schedules on mobile cloud services).
- **Locked Integration Strategy**: Support optional **read-only cloud `.ics` subscription URLs** (iCloud / Google / Nextcloud) inside `helpers/agenda_local.py` with local caching & RRULE expansion, and keep a clean empty state when unconfigured (Milestone **S3**).

### 1.3 Lock Screen (`sigv-lock`) & Control Center (`sigv-settings v2`)
- **Status**:
  - Native Two-Stage `ext-session-lock-v1` lock screen (`sigv-lock`) landed in Phase 3 (`97a7555`).
  - Native Wayland `xdg-shell` `sigv-settings v2` (built directly on `sigv-render` for 100% visual/Concept-03/grain parity and zero extra UI toolkit dependencies) landed in Phase 4 (`ba02177`). Full hardware/system backend wiring is tracked in Milestones **S1–S2**.

---

## 2. Post-Integration Daily-Driver Utilities

| Module | Underlying Linux / Wayland Mechanism | Target Architecture | Notes |
|---|---|---|---|
| **Clipboard History** | `cliphist` (or lightweight `ext-data-control-v1` listener) storing text & image blobs | **Direct mode in `sigv-launcher`** (e.g. `Mod+V`) | Reuses `SIGV Expo` curtain, Fcitx5 search, and `RgbaImage` thumbnail rendering without spawning a new UI framework. |
| **Color Picker** | **Niri 26.04 native `PickColor` IPC** + `wl-copy` | **`sigv-cli` + 0px swatch toast (`sigv-notify` / prism)** | Zero extra compositor tools; displays picked swatch + one-click `HEX / RGB / OKLCH`. |
| **Emoji & Symbol Picker** | Local Unicode + Nerd Font + math/arrow catalog (with Chinese pinyin/keyword search) | **Native `sigv-render` `xdg-shell` or Launcher pivot** | Multi-category grid, smooth scrolling, and recents history. |

---

## 3. Secondary UI Framework Strategy (`sigv-settings` & Utility Windows)

- **Core Shell Surfaces (`sigv-bar`, 7 overlays, `sigv-lock`, clipboard/color-picker)**: Stay on custom `sigv-render` (`sctk + wgpu + taffy`) for strict Zero-Idle, `ext-background-effect-v1` exact blur clipping, and `ext-session-lock-v1` reliability.
- **Secondary Desktop Windows (`sigv-settings` 11-domain workbench per `design/SETTINGS_SPEC.md`, Emoji/symbol picker, auxiliary tools)**:
  - **Primary Candidate — `iced` (Recommended)**:
    - MIT license; shares `wgpu` + `cosmic-text` + pure Rust stack with the existing workspace (proven at scale by System76 COSMIC).
    - Direct crate reuse of `sigv-chroma` (6-color OKLCH tokens) and `sigv-motion` (`SIGV Expo` Bezier curves).
    - Build a thin internal `sigv-ui-iced` crate enforcing `border.radius = 0.0` globally and migrating SIGV's **4-layer 0px cursor-origin shutter button click animation** via custom widget/canvas.
  - **Alternative — `Slint`**:
    - Very fast declarative `.slint` form authoring with native `cubic-bezier(...)` animations.
    - Tradeoffs: GPLv3 licensing considerations, `xdg-toplevel` only (no native `wlr-layer-shell`), and heavier build footprint.

---

## 4. Application Skinning: Dolphin (Qt6 / KF6) SIGV Theme

Goal: Give Dolphin (and all Qt6/KDE apps) a cohesive 0px SIGV look that **automatically recolors whenever SIGV changes wallpaper, polarity, or Chroma scheme**.

- **Approach (No brittle custom C++ `QStyle`)**:
  1. **Custom 0px `Kvantum` Theme (`SIGV`)**: Author `SIGV.kvconfig` + minimal rectilinear `SIGV.svg` featuring `0px` corners everywhere, `2px` `sig-vivid` active selection blades, `1px` hairlines/scrollbars, and translucent glass bases.
  2. **Dynamic OKLCH Generator (`sigv-chroma` -> Qt6/KDE)**: On wallpaper/polarity/scheme updates, `sigv-daemon` (opt-in config toggle) regenerates `~/.config/Kvantum/SIGV/` palette values and `~/.local/share/color-schemes/SIGV.colors` (`kdeglobals`).
  3. **Niri Window Rule Integration**: Pair with `window-rule { match app-id="org.kde.dolphin" background-effect { blur true } }` and minimal `dolphinrc` toolbar chrome for seamless frosted glass parity with `sigv-bar`.

---

## 5. Final Release & Target Hardware Polish (M7)

- Target machine energy profiling with `intel_gpu_top` and `powertop` (verify RC6 deep sleep and low iGPU temperature at rest).
- Ship `systemd --user` service units, Niri `config.kdl` + `niri-portals.conf` (`xdg-desktop-portal`) setup guide, and Arch Linux `PKGBUILD`.

---

## Quick Resume Checklist (Post-Integration)

1. Active System Integration milestones (**S0–S4**): see [`docs/INTEGRATION_PLAN.md`](INTEGRATION_PLAN.md).
2. Post-integration focus blocks:
   - [x] `sigv-lock` (Two-Stage `ext-session-lock-v1` — Phase 3 `97a7555`)
   - [x] `sigv-settings v2` (Native `sigv-render` `xdg-shell` — Phase 4 `ba02177`)
   - [ ] Dolphin `Kvantum` 0px skin + `sigv-chroma` dynamic generator
   - [ ] Clipboard mode in `sigv-launcher` + Niri `PickColor` swatch card + Emoji/Symbol picker
3. Run `./dev/sandbox.sh ./dev/verify_harness.py` to verify the baseline is green before editing.
