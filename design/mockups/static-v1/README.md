# SIGV Stage 1 Static Visual Baseline — V1

> **Snapshot**: `design/mockups/static-v1/`  
> **Scope**: Pure static visual architecture (0px `border-radius`, zero transitions/animations, 100% axis-aligned `wgpu` Quad-friendly geometry, 29 real wallpapers with One UI / OKLCH dynamic 6-color chroma).

---

## Locked V1 Design Spine

| Surface | V1 Visual Spec |
| :--- | :--- |
| **Global Edge** | **Default `1px` Polarity-Matched Soft Outline (`--outline`)** — low-delta edge staying close to Dark (`rgba(255,255,255,0.092)`) / Light (`rgba(14,18,26,0.105)`) surface luminance; toggles cleanly to pure `0px` across all surfaces including `SIGV Studio`. |
| **`sigv-bar`** | Bottom-edge 0px flush (`Top` / `Left 48px` mirrored), **`W4` Leica Vernier Ruler** (`2px` vivid signal blade + calibrated ticks), official monochrome distro emblems via `Symbols Nerd Font` (`/etc/os-release` mapping) + custom `SIGV Vector`, Fcitx5 IME + Wayland SNI tray, centered active media pill **synced to the playing track's extracted album chroma**. |
| **`sigv-control`** | **`C2` Architectural Bento-0px** (dynamic height): `6px` unified gutter, `Atlas 5G` 2×1 hero with live 4-bar signal meter + `Bluetooth` 1×1, 4-pack recessed Bento toggles, **42px Recessed Meter Faders** (`2px` signal blade + micro ticks), two-tone `1px` quad graticule performance zone (**CPU 24-bar oscilloscope + Memory left-to-right 24-cell allocation matrix**, zero polling when closed). Modular & editable via `SIGV Studio`. |
| **`sigv-inbox`** | Dynamic height clamped to viewport with internal scroll: two-tone atmospheric upper stage (`00:15` + optically centered 0px geometric sun + 12h temperature curve + `07:12 ↑ ■ ↓ 17:48` solar daylight rail), **expandable calendar bridge** (`Week Strip ↔ Full Month Grid` with event pixels & future agenda/plugin slot), scrollable clean notification feed (zero old-Android split buttons). |
| **`sigv-media`** | **`M1` Centered Poster** directly above bar center media pill: **Per-Track Independent Album Chroma** (synced with bar media pill) + **Live 32-Band PipeWire FFT Audio Visualizer** cleanly separated from the dedicated **2px Linear MPRIS2 Seekbar** (semantically honest — never a fake whole-track loudness preview). |
| **`sigv-tray`** | **`T2` Minimal 46px Horizontal Icon Strip** floating directly above tray trigger (zero heavy grid/title clutter). |
| **`sigv-osd`** | **48px Recessed Meter Prism** — exact tactile & geometric twin of `C2`'s meter faders (`3` axis-aligned Quads, vivid/secondary/tertiary overdrive/muted + instant profile toggle). |
| **`sigv-launcher`** | **`640px` Full-Width Architectural Command Deck**: top-left editorial Pivot mode bar (`Apps / Commands / Calculator / Files`), dedicated full-width `28px` search row, spacious **`58px` two-line app rows** with `34×34px` `0px` icon tiles, empty-state 4-pack Bento quick pins, Niri IPC keycaps (`>`), and 1px graticule calculator (`=`). |
| **`sigv-settings`** | **`SIGV Studio` (`1180×760px` app window)**: zero cliché sidebar — giant Zune/Swiss top editorial Pivot rail + **`444px` Live 1:1 Real Wallpaper Surface Preview Stage** + right `6px` Bento control canvas (live modular `Controls` editor + TOML sync, live wallpaper & One UI palette studio, full-width live `Bar & Tray` stage). |

---

## Interactive HTML Pages (Local Zero-Build)

- [index.html](index.html) — Stage 1 Overview & Verification Index
- [04-desktop-stills.html](04-desktop-stills.html) — `1920×1080` Desktop Stills (8 Scenes `A–H`, 29 Wallpapers, 5 Palettes, Dark/Light, Blur/Matte)
- [07-settings-window.html](07-settings-window.html) — `SIGV Studio` Settings Window + 6-State OSD + 4-Mode Launcher
- [06-neo-metro-lab.html](06-neo-metro-lab.html) — `C2` Bento, Expandable Calendar, Nerd Font Distro Icons & `M1` Per-Track Chroma Lab
- [03-surfaces-anatomy.html](03-surfaces-anatomy.html) — 1:1 Component Anatomy Across All Surfaces
- [02-bar-studies.html](02-bar-studies.html) — `sigv-bar` Density, Edge Mapping & Extreme Wallpaper Stress Tests
- [01-chroma-and-tokens.html](01-chroma-and-tokens.html) — OKLCH 6-Color Extraction, Dark/Light × Blur/Matte Matrix & Typography

---

## V1 Visual Preview Gallery (`1920×1080`)

### 01 · Clean Desktop (`sigv-bar` · `W4` Leica Vernier + Media Pill)
![Clean Desktop W4 Dark](previews/01-desktop-clean-bar-W4-dark.png)

### 02 · `sigv-control` (`C2` Architectural Bento · Dark & Light Snow Glare)
![Controls C2 Dark](previews/02-controls-C2-dark.png)
![Controls C2 Light](previews/03-controls-C2-light.png)

### 03 · `sigv-inbox` (Centered Sun Weather + Solar Rail + Expanded Month Calendar)
![Inbox Expanded Dark](previews/04-inbox-calendar-expanded-dark.png)
![Inbox Expanded Light](previews/05-inbox-calendar-expanded-light.png)

### 04 · `sigv-media` (`M1` Per-Track Album Chroma + 44-Bar Waveform)
![Media M1 Crimson on Alpine Dark](previews/06-media-M1-crimson-on-alpine-dark.png)
![Media M1 Botanical Light](previews/07-media-M1-botanical-light.png)

### 05 · `sigv-tray` (`T2` Minimal Horizontal Icon Strip)
![Tray T2 Dark](previews/08-tray-T2-dark.png)

### 06 · `sigv-launcher` (`640px` Top-Pivot · Spacious Two-Line App Tiles)
![Launcher Dark](previews/09-launcher-spacious-dark.png)
![Launcher Light](previews/10-launcher-spacious-light.png)

### 07 · `sigv-osd` (48px Recessed Meter Prism) & `sigv-notify` Stack
![OSD and Notify Light](previews/11-osd-and-notify-light.png)

### 08 · `sigv-settings` (`SIGV Studio` — Top Pivot + Live 1:1 Surface Stage)
![SIGV Studio Appearance Dark](previews/12-settings-studio-appearance-dark.png)
![SIGV Studio Controls Editable Modular Dark](previews/13-settings-studio-controls-dark.png)
![SIGV Studio Bar and Tray Dark](previews/14-settings-studio-bar-dark.png)
![SIGV Studio Appearance Light](previews/15-settings-studio-appearance-light.png)
