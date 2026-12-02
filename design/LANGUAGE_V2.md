# SIGV Visual Language & Motion Delta Specification (v2.0 — Design Freeze)

> **Status**: **LOCKED v2.0 (Design Freeze)** — Verified interactively across Rounds 1–3 in [design/v2-lab/index.html](./v2-lab/index.html)  
> **Base Spine**: Delta over locked v1.0 [design/LANGUAGE.md](./LANGUAGE.md) (v1.0 foundation remains authoritative for unchanged OKLCH derivation, WCAG contrast targets, and core `IBM Plex` operational typography)  
> **Target Pipeline**: Rust `sctk` + `wgpu` **0px Instanced Axis-Aligned Quad Pipeline** (`crates/sigv-render/src/quad.wgsl`) + Wayland `ext-background-effect-v1` + `ext-session-lock-v1`  
> **Visual DNA**: **Kinetic Neo-Swiss Editorial × Digital Pixel-Aperture** (synthesizing SIGV v1.0's 0px Leica-industrial architecture with `ref/` editorial lightness)

---

## 1. The Golden Rule: 90% Order / 10% Poetic Rupture

SIGV v2 introduces poetic editorial craft without sacrificing operational speed or spatial memory:

- **90% Deterministic Swiss Order**:
  - Every interactive surface, Dashboard module, Settings row, and Launcher row snaps strictly to a deterministic **12-column Swiss grid** (`max-width: 1480px`, `16px` gutter, `32px` outer padding; `14px` gutter / `20px` padding at `≤1360px`) on integer physical pixels.
  - Zero organically scattered floating UI controls; all operational layouts preserve predictable baselines and scanlines of typography.
- **10% Controlled Poetic Rupture**:
  - Ornamental and transitional energy is strictly isolated to non-structural craft:
    1. Stepped `0px` pixel-cluster fractured edges & ordered Bayer edge masks on hero artwork / album covers;
    2. Subtle `1px` offset ghost wireframe overlays (`+3px` to `+5px`);
    3. `7px` `+` intersection crosshairs, `4px` corner micro-ticks, and perimeter Morse registration ticks;
    4. Faint `1px` orthogonal hairline connectors between grid-locked modules (illuminating in `--v` on hover);
    5. Mechanical click snap (`Concept 03`) and `0px` stepped pixel-shutter unlock transitions.

---

## 2. Hard Rust `wgpu` Engineering Laws (Non-Negotiable)

| # | Engineering Law | Hard Specification |
|---|---|---|
| **1** | **Strict `0px` Right Angles** | `border-radius: 0` globally with zero exceptions (panels, buttons, faders, password squares `■`, album art, scrollbars, badges). |
| **2** | **Quad-Only Geometry** | All surfaces, wireframes, `+` crosshairs, pixel clusters, Morse ticks, `2px` Signal Blades, and shutter bands decompose into axis-aligned rectangles or `1px`/`1.5px` straight vector strokes (`square`/`miter`). **Banned**: soft `box-shadow` glow/bloom, radial gradients, `skewX()`, SVG `<feTurbulence>` / filter chains, circular dots, `★` stars. |
| **3** | **Strict Zero-Idle** | **`0.0% GPU · 0 wakeups/s` at rest**. Zero ambient looping animations, pulsing glows, or background `requestAnimationFrame`/timer polls. Every animation is event-triggered and immediately halts frame scheduling upon settle. |
| **4** | **Zero-Overshoot Motion** | All Cubic-Bezier control points strictly satisfy `y1, y2 ∈ [0, 1]`. Default **`SIGV Expo`**: Enter `cubic-bezier(0.08, 0.57, 0.27, 1.00)` (`200ms`), Exit `cubic-bezier(0.53, 0.00, 0.99, 0.36)` (`155ms`). |
| **5** | **4-Mode Parity** | Every surface verified across **Dark Blur**, **Dark Matte**, **Light Blur**, and **Light Matte**, driven live by dynamic 6-color OKLCH tokens. |
| **6** | **Single-Pass Blur & Backdrop-Root Hygiene** | Only top-level Wayland `layer-shell` surfaces request compositor backdrop blur (`26px` radius, `saturate(132%–135%)`). Never nest secondary backdrop blurs inside children, and never leave persistent `clip-path` masks on open wrapper containers in web/compositor previews (which isolate the backdrop root and degrade frosted blur into raw alpha transparency). **Matte Solid** renders at 100% opaque `surface-base` (`backdrop-filter: none`, zero wallpaper bleed). |

---

## 3. Locked v2 Design Tokens & Shader Constants

### 3.1 Derived Translucent Accent & Ink Tokens (Added to v1.0 6-Color OKLCH Set)

Derived directly from the locked 6 core OKLCH tokens (`--v`, `--soft`, `--sec`, `--ter`, `--base`, `--elev`):

| Token | Formula | Usage |
|---|---|---|
| `--v-12` | `rgba(sig-vivid, 0.12)` | Subtle 12-column architectural grid guides |
| `--v-28` | `rgba(sig-vivid, 0.28)` | Secondary offset wireframes, optional Form B hairline bridge, shutter seam hairline |
| `--v-48` | `rgba(sig-vivid, 0.48)` | Primary ghost wireframe echo (`sigv-lock`, `sigv-launcher`), active badges, Bento active border |
| `--tx-08` | `rgba(text-primary, 0.08)` | Subtle low-contrast hairline dividers |
| `--tx-18` | `rgba(text-primary, 0.18)` | Crisp wireframe internal baseline dividers |

### 3.2 Mineral Film Grain Texture (Cached Static R8 Tile)

- **Texture Spec**: `128×128` monochrome R8 repeating tile generated **once** at renderer init via deterministic `xorshift32` PRNG (`seed = 0x51672026`). Sampled directly in `quad.wgsl` at screen-space UV (`frag_xy / 128.0`), zero per-frame CPU/GPU generation cost.
- **Locked Opacity & Blend**:
  - **Light Mode (Gallery Paper)**: **`0.032` (`3.2%`)** default · `multiply` blend.
  - **Dark Mode (Matte Slate Film)**: **`0.0272` (`3.2% × 0.85`)** default · `screen` blend.
  - **Optional User Presets**: `0.000` (`0%` Eco/Clean), **`0.032` (`3.2%`, Locked Default)**, `0.060` (`6%` Heavy Paper).

### 3.3 Wireframe Apertures, Crosshairs & Registration Geometry

| Motif | Exact Geometry | Color & Opacity | Quad Count |
|---|---|---|---|
| **Corner Micro-Ticks** | `4×4px` (`5×5px` on `sigv-launcher`), `1px` L-bracket at top-left & bottom-right outer corners | `--v` · `0.55–0.78` | `4 quads` (`2` per corner) |
| **Offset Ghost Wireframe** | `1px` perimeter frame offset by `(+3px, +3px)` on standard controls, `(+2px, +2px)` on `24px` icons, `(+4px, +4px)` on Lock Stage 2 slot, `(+5px, +5px)` on Launcher v2 | `--v` (`0.88–0.92` active, `0.48` passive); `--tx` on solid `--v` Vivid buttons | `4 quads` |
| **Intersection Crosshair (`+`)** | `7×7px` (`7×1px` horizontal + `1×7px` vertical, centered on pixel grid) | `--v` · `0.65` | `2 quads` |
| **Registration Triad (`▪ ▪ ■`)** | Three `5×5px` squares, `3px` horizontal gap | `--v` · stepped opacities `0.28 / 0.58 / 1.00` | `3 quads` |
| **Perimeter Morse Ticks** | `2px` height horizontal dashes (`4px` / `9px` / `14px`), `4px` gap | `--v` · `0.42` | `3–4 quads` |
| **Single Registration Square (`■`)** | `5×5px` standard, `4×4px` micro, `6×6px` Lock password glyph | `--v` (or `--tx` for password glyphs) | `1 quad` |

### 3.4 Pixel-Cluster & Ordered Bayer Edge Rules (Hero & Album Artwork)

Used strictly on featured editorial imagery (`W2` Album Frame Widget, Spatial Dashboard Featured Media Stage, and Language Specimen):

1. **Core Aperture**: Crisp `0px` square image crop (`110–182px` depending on surface) bordered by a `1px` main wireframe (`--alb-v` or `--v`) plus two offset secondary `1px` frames (upper-left `0.45–0.48` opacity, lower-right `0.65` opacity).
2. **Edge Fracturing (`0px` Mosaic Rupture)**:
   - Carve `4–7` deterministic square edge notches (`7–18px`) along corners so imagery breaks out of rigid box boundaries.
   - Extrude `12–20` deterministic axis-aligned square clusters (`4–22px`, snapped to integer pixels) extending past the upper-right and lower-left wireframe borders, mixing cropped source sub-rects, solid `--alb-v` squares (`0.45–0.88`), and `--alb-soft` squares (`0.42–0.72`).
3. **Ordered `4×4` Bayer Halftone Edge (Optional Toggle, Default ON)**:
   - `3×3px` pixel cell step across the outer right `25–30%` aperture rim using the standard `4×4` Bayer threshold matrix, tinted with `rgba(sig-vivid / alb-vivid, 0.22–0.24)`. Zero gaussian blur or soft alpha masks.

---

## 4. Locked Typography System (v2.0 Display Expansion)

Operational UI, settings rows, telemetry, and bars remain locked to v1.0 (`IBM Plex Sans` 200/400/500, `IBM Plex Sans Condensed`, `IBM Plex Mono` with mandatory `tabular-nums`, `Symbols Nerd Font`).

Monumental hero moments (**`sigv-lock` Clock**, **`sigv-dashboard` Hero Clock/Date**, **`sigv-widget` Poster Clock**, **`sigv-launcher` Calculator Result**) adopt the locked **6-Preset Display Clock Font Suite** (all 6 verified natively in EndeavourOS `fontconfig`):

| ID | Preset Name | Primary Font Family | Default Weight | Tracking | Status & Role |
|---|---|---|---|---|---|
| **`01`** | **`Editorial Serif`** | `'Noto Serif Display'` *(fallback: `'Source Serif 4 Display'`, `'IBM Plex Serif'`, `Georgia`, `serif`)* | **`300` (Light)** | **`-0.03em`** | **LOCKED DEFAULT** — High-contrast poetic editorial serif echoing `ref/` Image 1 |
| **`02`** | `Architectural Serif` | `'Source Serif 4 Display'` *(fallback: `'IBM Plex Serif'`, `serif`)* | `200` (ExtraLight) | `-0.025em` | Optional Preset — Optical Swiss print numerals |
| **`03`** | `Swiss ExtraLight` | `'IBM Plex Sans'` *(fallback: `'Inter Display'`, `sans-serif`)* | `200` (ExtraLight) | `-0.04em` | Optional Preset — Direct SIGV v1.0 Leica continuity |
| **`04`** | `Industrial Condensed` | `'IBM Plex Sans Condensed'` *(fallback: `'Fira Sans Compressed'`, `sans-serif`)* | `200` (ExtraLight) | `-0.015em` | Optional Preset — Tall monumental poster proportion |
| **`05`** | `Precision Mono` | `'IBM Plex Mono'` *(fallback: `'Iosevka'`, `monospace`)* | `200` (ExtraLight) | `-0.03em` | Optional Preset — Fixed-pitch aerospace chronometer |
| **`06`** | `Geometric Neo-Tech` | `'Oxanium'` *(fallback: `'Space Grotesk'`, `sans-serif`)* | `200` (ExtraLight) | `+0.02em` | Optional Preset — Squared `0px` digital aperture geometry |

- **Numeral Rule**: All 6 presets enforce `font-variant-numeric: tabular-nums` (`tnum`) to guarantee zero horizontal jitter across minute/second updates.

---

## 5. Locked System-Wide Button Click Animation: Concept 03 (`Offset Wireframe Snap`)

Selected from Round 1 interactive comparison (`1.0× / 0.5× / 0.25×` across all 4 archetypes) as the **unified SIGV v2 mechanical press standard**:

### Exact Mechanical Contract (for `crates/sigv-render` & `sigv-ui`)

| Phase | Geometry & Visual Behavior | Timing & Curve | Quad Delta |
|---|---|---|---|
| **Rest** | Solid `0px` button face seated at `(0, 0)`; ghost wireframe hidden (`opacity: 0`, offset `(0, 0)`). | Idle (`0.0% GPU`) | `0` extra |
| **Hover** | `1px` ghost wireframe deploys behind the button face to **`(+3px, +3px)`** (`(+2px, +2px)` on compact `≤24px` icon buttons), `opacity: 0 → 0.92`, accented with subtle `5×5px` opposite-corner outer registration ticks. | **`150–160ms`** · `SIGV Expo` Enter `(0.08, 0.57, 0.27, 1.00)` | `+4 quads` (wireframe edges) |
| **Press & Hold (`pointerdown`)** | Solid button face mechanically translates **`(+3px, +3px)`** (`+2px, +2px` on `≤24px`) to lock flush inside the ghost wireframe socket; border snaps to `--v`; interior crisp micro-flash quad fires and decays cleanly. Stays flush-seated while pointer is held down. | Face snap: **`80ms`** `SIGV Expo` Enter (zero overshoot); Micro-flash: **`140ms`** `SIGV Expo` Exit | `+1 quad` (micro-flash) → **5 Quads Total** |
| **Release (`pointerup`)** | Solid button face returns cleanly from `(+3px, +3px)` → `(0, 0)` with zero rubbery bounce; frame scheduler immediately sleeps on finish. | **`155ms`** · `SIGV Expo` Enter (zero overshoot) | Returns to `0` on unhover |

### High-Contrast Polarity & Archetype Adaptation Rules
- **Standard Bento Tile / Wide Bar Trigger / Ghost Action Button**:
  - Ghost wireframe stroke: `--v` (`1px`); Press micro-flash: `rgba(sig-vivid, 0.22)` Dark / `rgba(sig-vivid, 0.16)` Light.
- **Compact `24×24px` Icon Button**:
  - Offset tightly scaled to **`(+2px, +2px)`** to prevent adjacent cluster collision (`≥7px` gap between icon triggers).
- **High-Saturation Vivid Primary Button** (solid `--v` background with `--onv` ink):
  - Ghost wireframe stroke MUST invert to **`--tx`** (never invisible `--v` on `--v`); Press micro-flash uses **`rgba(on-vivid, 0.28)`**.
- **Zero Motion Accessibility / Eco Mode (`motion_preset = "zero"`)**:
  - All durations `0ms`; offset displacement disabled (`0px`); press feedback reduces to instant `1px` border polarity inversion.
