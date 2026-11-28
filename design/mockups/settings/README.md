# SIGV // Stage 3 — `sigv-settings` Full Desktop Control Center (v1.0)

> **Entrypoint**: Open [`index.html`](./index.html) directly via `file://` or any local HTTP server — zero build tools, zero external runtime dependencies.
> **Governing Specs**: [`design/SETTINGS_SPEC.md`](../../SETTINGS_SPEC.md) · [`design/LANGUAGE.md`](../../LANGUAGE.md) (v1.0 Locked) · [`design/SURFACES.md`](../../SURFACES.md) (v1.0 Locked)
> **Inherited Engines (Untouched Originals)**: [`../static/assets/chroma-data.js`](../static/assets/chroma-data.js) · [`../desktop-sim/assets/chroma-live.js`](../desktop-sim/assets/chroma-live.js) · [`../desktop-sim/assets/motion-engine.js`](../desktop-sim/assets/motion-engine.js)

---

## 1. Architectural Three-Pane Workbench

Replaces the v0.9 poster-like `SIGV Studio` with a precision Linux / Niri workstation control workbench:

- **Pane 1 — Left Architectural Index Rail (`236px` fixed, `--zone-deep`)**:
  - Monochrome `SIGV` mark + `SETTINGS` Mono badge;
  - Global **`Ctrl+K` / `/`** search slot jumping directly to any leaf setting across all 11 domains with a `2px sig-vivid` flash ring;
  - 4 architectural groups covering all **11 primary domains**, flush-left full-height `2px` `sig-vivid` signal blade selection, modification dot, and **Live Rail Telemetry** (`Atlas 5G`, `2 active`, `68%`, `2× · 165Hz`, `US · 拼`, `82% · Bal`, `W01 · Dark`, `8 · Bot`, `3 live`, `Expo`, `Niri 26.04`);
  - Footer config health indicator (`NIRI 26.04 · 6 TOML OK` / `N MODIFIED · HOT-RELOAD`).
- **Pane 2 — Center Editorial Canvas (`flex: 1`, `min-width: 500px`)**:
  - Sticky `28px ExtraLight (200)` editorial header with `Modified (N)` counter, `Reset Page`, `STAGE / CONFIG / HIDE` inspector switcher, and animated `2px` secondary Pivot sub-rails (`SIGV Expo 160ms`); Niri-native zero window chrome buttons (windowed ↔ full-viewport & Dark/Light remain accessible via `Alt+F` / `Alt+D` keyboard shortcuts);
  - **100% Native SIGV 0px Control Dictionary** (zero `<input type="range">` circles, zero OS `<select>` dropdowns): `42px / 34px` Recessed Meter Faders (`.mfader` with pointer drag, wheel step, and mute click), `0px` Square Switches (`.sw0`), Equal-Width Segmented Rails (`.seg0`), Custom `0px` Popover Selectors (`.sel0`), `6px` Bento grids, and `1px --hair-soft` Hairline lists;
  - **Per-Setting Change Tracking**: every modified control illuminates a `2px` `sig-secondary` left stripe and single-item `↺` reset button.
- **Pane 3 — Contextual Right Inspector (`360px` collapsible, `LIVE STAGE` ↔ `CONFIG DIFF`)**:
  - **`LIVE STAGE`** adapts automatically per domain: 1:1 live surface previews (`Appearance`, `Surfaces`, `Widgets`, `Motion & Eco`), Niri output signal diagnostics & KDL node (`Displays`), IP/DNS/VPN link telemetry (`Network`), BlueZ codec/RSSI (`Bluetooth`), PipeWire graph + page-scoped capture meter (`Audio`), and auto-collapses on wide tables (`Input & Keybinds`, `Power & Thermal`, `System & Config`) unless pinned;
  - **`CONFIG DIFF`** renders structured `~/.config/sigv/*.toml` or `~/.config/niri/config.kdl` line-by-line on every domain, highlighting modified lines with a flush-left `2px` `sig-vivid` blade and `HOT-RELOAD APPLIED` indicator.
- **Live Desktop Backdrop Sync**: Hosted over a real wallpaper backdrop with a live outer `sigv-bar` (`Bottom 38px` / `Top 38px` / `Left 48px`) that immediately reflects wallpaper, OKLCH scheme, polarity, blur radius, bar edge, distro mark, volume/mute/overdrive, Night Light, and brightness adjustments.

---

## 2. Keyboard Cheatsheet

| Shortcut | Action |
|---|---|
| `Ctrl+K` or `/` | Open Global Settings Search Palette (`↑↓` select, `Enter` jump & highlight, `Esc` close) |
| `Alt+F` | Toggle Windowed (`1280×800` desktop context) ↔ Full-Viewport inspection mode |
| `Alt+D` | Quick-toggle Obsidian Dark ↔ Mineral Light polarity |
| `Alt+I` | Toggle Right Contextual Inspector (`STAGE` / `HIDE`) |
| Drag any image onto window | Trigger client-side Canvas OKLCH 6-color live extraction & apply immediately |
| Drag / Scroll on any `.mfader` | Smoothly scrub 42px / 34px recessed meter faders (0ms instant drag, wheel step) |
| Click keycap in `Input & Keybinds` | Enter live keybind capture mode (`Esc` cancels; duplicate combos trigger conflict guard) |

---

## 3. All 11 Primary Domains Reference

| Group | Domain | Sub-Tabs | Key Capabilities | Config Target |
|---|---|---|---|---|
| **01 · Connectivity & Audio** | **`Network`** | `Wi-Fi` · `Ethernet` · `VPN` · `Proxy` | Hero link card, 0px signal bars, password reveal, Tailscale exit nodes, WireGuard tunnels, Clash proxy rules | `~/.config/sigv/network.toml` |
| | **`Bluetooth`** | — | BlueZ adapter & bounded scan, paired battery bars, **LDAC / AAC / SBC codec switcher**, nearby device pairing | `~/.config/sigv/bluetooth.toml` |
| | **`Audio`** | — | PipeWire sink/source selectors, 42px Master & Mic faders (>90% Overdrive guard), **page-scoped Zero-Poll mic meter**, **Per-App mixer streams + sink routing**, Quantum & Sample Rate | `~/.config/sigv/audio.toml` |
| **02 · Hardware & Niri** | **`Displays`** | — | **Interactive 0px `16×16px` multi-monitor topology canvas** (click & drag snap-align `eDP-1` / `DP-1` / `HDMI-A-1` + live `sigv-bar` mount strip), resolution/Hz/scale/rotation/**VRR**, Night Light, brightness, bar policy | `~/.config/niri/config.kdl` |
| | **`Input & Keybinds`** | `Keybinds` · `Keyboard & IME` · `Pointer & Touchpad` | **Niri & SIGV unified keybind table**, live keycap recorder, **automatic conflict detection + auto-resolve**, XKB/Caps remap, Fcitx5 IME bar sync, Flat/Adaptive accel & 3-finger gestures | `~/.config/niri/config.kdl` |
| | **`Power & Thermal`** | — | `82% ExtraLight` battery Hero card, PowerSave/Balanced/Performance profiles, **80% Conservation Mode threshold**, idle staircase, iGPU Zero-Idle watchdog | `~/.config/sigv/power.toml` |
| **03 · SIGV Shell** | **`Appearance`** | — | Drag/upload live OKLCH wallpaper extractor, 29 real wallpapers (`All / Baseline / Dark / Bright`), 5 One UI scheme cards, **6-color semantic ruler + OKLCH Hue Shift & Chroma Cap + named presets**, Dark/Light, Blur/Matte + 42px blur radius, `1px/0px` outline | `~/.config/sigv/theme.toml` |
| | **`Surfaces`** | `Bar & Tray` · `Control C2` · `Inbox` · `Media & OSD` · `Launcher & Notify` | Complete tuning for all 8 locked v1.0 surfaces, visual **Control C2 Bento reorder/toggle**, **32-band PipeWire FFT** toggle & live stage preview, OSD Overdrive threshold, Launcher pins & DND allowlist | `~/.config/sigv/surfaces.toml` |
| | **`Widgets`** | — | Panel slot extensions (`Control` / `Inbox` / `Bar`) + 5 standalone `sigv-widget-*` cards (`Rust Native` vs `Python Socket`, `background` vs `overlay`, `0px/1px` frameless, **Occlusion Zero-Idle Guard**) | `~/.config/sigv/widgets.toml` |
| | **`Motion & Eco`** | — | 4 motion presets (`SIGV Expo` default `200ms/155ms`), **Zero-Overshoot SVG Cubic-Bezier editor**, timing/shift/stagger faders, reveal grammar, `1.0×/0.5×/0.25×` live stage replay, iGPU Zero-Idle quad budget table | `~/.config/sigv/motion.toml` |
| **04 · System** | **`System & Config`** | — | System telemetry cards, **Niri 26.04 `ext-background-effect-v1` audit**, live `layer-rule` KDL snippet copy, 6-file TOML/KDL hot-reload status table, JSON token exports & factory reset | `~/.config/niri/config.kdl` |

---

## 4. Architecture & Modular Files

- [`index.html`](./index.html) — Three-pane workbench host, live desktop backdrop + outer `sigv-bar`, `Ctrl+K` modal, wallpaper drop overlay
- [`assets/workbench.css`](./assets/workbench.css) — Global `0px` law, locked Stage 1/2 typography & tonal zoning, outer `sigv-bar` (Bottom/Top/Left), native SIGV control dictionary, `SIGV Expo` transitions
- [`assets/pages.css`](./assets/pages.css) — Multi-monitor orthogonal topology canvas, PipeWire streams, keybind conflict table, 29-wallpaper gallery, 6-color ruler, Bezier workbench, right `LIVE STAGE` & `CONFIG DIFF` styles
- [`assets/state.js`](./assets/state.js) — Canonical `DEFAULTS`, reactive `state`, leaf-level modification tracker, 53-entry bilingual `SEARCH_INDEX`, keybind conflict detector, live TOML/KDL generator & line diff engine
- [`assets/pages.js`](./assets/pages.js) — All 11 domain renderers & native SIGV control builders
- [`assets/stage.js`](./assets/stage.js) — Per-page `LIVE STAGE` 1:1 previews, `CONFIG DIFF` renderer, outer `sigv-bar` sync, page-scoped Zero-Poll Audio meter & Media FFT controller
- [`assets/app.js`](./assets/app.js) — Runtime controller, real OKLCH Hue/Chroma solver, pointer-drag & wheel fader/monitor/bezier handlers, `Ctrl+K` palette & wallpaper drag-drop

---

## 5. Rendered 1920×1080 Preview Gallery (`previews/`)

| Preview | Coverage |
|---|---|
| ![Appearance Dark Blur](./previews/01-appearance-dark-blur.png) | **01 · Appearance (`W01 EMBER HORIZON` · Dark × Blur)** — 29 wallpapers, 5 One UI schemes, 6-color OKLCH ruler, 1:1 Live Stage + WCAG AAA (`14.62:1`) |
| ![Appearance Snow Light Blur](./previews/02-appearance-snow-light-blur.png) | **02 · Appearance (`W04 SNOW GLARE` · Light × Blur)** — Brightest snow stress test (`14.46:1` AAA text contrast, crisp `1px` `--outline` separation) |
| ![Appearance Snow Dark Matte](./previews/03-appearance-snow-dark-matte.png) | **03 · Appearance (`W04 SNOW GLARE` · Dark × Matte)** — Zero-blur high-opacity Matte Solid mode on bright snow backdrop (`13.11:1`) |
| ![Displays Topology](./previews/04-displays-topology.png) | **04 · Displays Multi-Monitor Topology** — Draggable `eDP-1` / `DP-1` / `HDMI-A-1` `16×16px` orthogonal grid, `sigv-bar` mount indicator & live Niri `output` KDL |
| ![Audio PipeWire](./previews/05-audio-pipewire.png) | **05 · Audio PipeWire Console** — `42px` Master fader in `>90%` Overdrive state synced to outer `sigv-bar`, page-scoped mic meter, Per-App mixer & sink routing |
| ![Surfaces Control C2](./previews/06-surfaces-control-c2.png) | **06 · Surfaces (`Control C2`)** — Secondary Pivot sub-rail, Bento module reorder/toggles, Zero-Poll discipline & 1:1 live `sigv-control` preview |
| ![Widgets Hub](./previews/07-widgets-hub.png) | **07 · Widgets Extension Hub** — Panel slot extensions + standalone `sigv-widget-*` (`Rust Native` & `Python Socket`, Occlusion Zero-Idle Guard) |
| ![Motion & Eco Studio](./previews/08-motion-eco-studio.png) | **08 · Motion & Eco Studio** — `SIGV Expo` presets, Zero-Overshoot SVG Bezier curve editor, `0.25×` slow-motion live stage replay & iGPU budget |
| ![Network Config Diff](./previews/09-network-config-diff.png) | **09 · Network + `CONFIG DIFF` Mode** — `2px sig-secondary` modified rows, `Modified (3)` header badge, and real-time `network.toml` `2px sig-vivid` diff blades |
| ![Global Ctrl+K Search](./previews/10-global-search-ctrlk.png) | **10 · Global `Ctrl+K` Settings Palette** — Instant bilingual leaf search across all 11 domains with direct jump & target highlight |
| ![Input Keybinds Wide](./previews/11-input-keybinds-wide.png) | **11 · Input & Keybinds (Wide Auto-Collapsed Mode)** — Right inspector auto-collapsed for wide Niri & SIGV keybind table + live conflict warning banner |

---

## 6. Verification & Design Self-Audit

Verified with headless `/usr/bin/chromium` (1920×1080) over both `file://` and local HTTP:
- **0 console / runtime JS errors** across `file://` boot and full 11-domain interactive walk.
- **0 non-zero `border-radius` elements**, **0 native `<input type="range">`**, **0 native `<select>`**.
- **WCAG Worst-Case Blur Contrast**: `W01 Dark Blur` `14.62:1`, `W04 Snow Glare Light Blur` `14.46:1`, `W04 Snow Glare Dark Matte` `13.11:1`, live uploaded synthetic image `13.84:1` (`21ms` extraction).
- **Interactive Integrity**: Multi-monitor drag-to-KDL sync, Audio `>90%` Overdrive + Bar sync + Page-Scoped Zero-Poll mic meter, Surfaces Bar Edge mirroring (`Bottom`/`Top`/`Left`), Motion SVG Bezier + `0.25×` slow scale, Keybinds conflict detection + auto-resolve, `Modified (N)` + single-item `↺` reset + `CONFIG DIFF` line highlighting, and `Ctrl+K` jump-to-target all passed (`0` failures).
- **Zero Contamination**: `design/mockups/static/`, `design/mockups/static-v1/`, and `design/mockups/desktop-sim/` verified completely unmodified.
