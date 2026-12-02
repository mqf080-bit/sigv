# SIGV — Future Roadmap & Design Parking Lot

> **Baseline Snapshot**: Milestones **M0–M5** are complete and pushed on `main` (`67ec83a`, 35/35 Rust unit tests + 6/6 isolated sandbox harness passing, live-verified on nested Niri 26.04 with Fcitx5 Chinese IME and Zero-Idle `frames=0, wakeups=0`).
>
> This document records deferred decisions, daily-driver additions, and theme ecosystem ideas so work can resume cleanly whenever ready.

---

## 1. Explicitly Parked (Wait for Design / Pragmatic Scope)

### 1.1 Desktop Widgets (`sigv-widget-*`)
- **Status**: Runtime infrastructure (`widgets.sock`, `HelperSupervisor` with exponential backoff & circuit breaker, workspace occlusion sleep, and `WidgetHostController`) is implemented and costs **0 processes / 0 GPU** when disabled.
- **Decision**: Pause visual iteration on standalone desktop widgets until dedicated Stage 1/2 HTML mockups are designed and locked under `design/`.

### 1.2 Calendar / Agenda (No Monolithic Calendar App)
- **Decision**: Do **not** build a full-featured calendar application (RRULE recurrence, timezones, drag-scheduling, CalDAV conflict resolution) from scratch.
- **Pragmatic Path**:
  - Sync cloud calendars via standard open-source tooling (`vdirsyncer` -> local `.ics` directory, or `khal`).
  - Keep `sigv-inbox` focused on fast, high-craft read-only preview (event dots + selected day `.cal-slot`) and one-click launch into a mature external editor (`Merkuro` / `GNOME Calendar` / `Thunderbird`).

---

## 2. Missing Daily-Driver Modules (Post-M5 Priorities)

| Module | Underlying Linux / Wayland Mechanism | Target Architecture | Notes |
|---|---|---|---|
| **Lock Screen & Idle/Sleep (`sigv-lock`)** | `ext-session-lock-v1` + `PAM` + `logind` (`PrepareForSleep`) + `ext-idle-notify-v1` (or `swayidle`) | **Self-rendered (`sigv-render`)** | Security-critical, <30ms cold start, 0% idle GPU; 0px large clock + password bar + media controls + blurred wallpaper. |
| **Clipboard History** | `cliphist` (or lightweight `ext-data-control-v1` listener) storing text & image blobs | **Direct mode in `sigv-launcher`** (e.g. `Mod+V`) | Reuses `SIGV Expo` curtain, Fcitx5 search, and `RgbaImage` thumbnail rendering without spawning a new UI framework. |
| **Color Picker** | **Niri 26.04 native `PickColor` IPC** + `wl-copy` | **`sigv-cli` + 0px swatch toast (`sigv-notify` / prism)** | Zero extra compositor tools; displays picked swatch + one-click `HEX / RGB / OKLCH`. |
| **Emoji & Symbol Picker** | Local Unicode + Nerd Font + math/arrow catalog (with Chinese pinyin/keyword search) | **Secondary UI framework (`iced` / `Slint`)** | Multi-category grid, smooth scrolling, and recents history. |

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

## Quick Resume Checklist (When Ready to Restart)

1. Pick the next standalone focus block:
   - [ ] `sigv-lock` (Lock screen + idle/sleep)
   - [ ] Dolphin `Kvantum` 0px skin + `sigv-chroma` dynamic generator
   - [ ] Clipboard mode in `sigv-launcher` + Niri `PickColor` swatch card
   - [ ] Lock `iced` vs `Slint` and start `sigv-ui-iced` + `sigv-settings` (M6) + Emoji/Symbol picker
2. Run `./dev/sandbox.sh ./dev/verify_harness.py` to verify the M0–M5 baseline is green before editing.
