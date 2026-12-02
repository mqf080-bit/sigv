# SIGV v2 — Design Agent Brief & Engineering Handoff Contract

> **Target Audience**: Dedicated Design Agent (UI / Motion / Editorial Systems)  
> **Workspace Output Directory**: `design/v2-lab/` (**DO NOT** overwrite the locked v1.0 baseline in `design/mockups/` and **DO NOT** modify Rust code in `crates/` during design exploration.)  
> **Reference Moodboards to Inspect First**:
> - `ref/Screenshot_20261129_210944_bilibili.jpg`
> - `ref/Screenshot_20261129_210956_bilibili.jpg`
>
> **Existing v1.0 Specs & Reusable Runtime Assets**:
> - Locked v1.0 visual/motion spine: `design/LANGUAGE.md`, `design/SURFACES.md`, `design/SETTINGS_SPEC.md`
> - Live OKLCH Chroma & Motion JS engines (REUSE DIRECTLY, do not hardcode fake themes!):
>   - `design/mockups/static/assets/chroma-data.js`
>   - `design/mockups/desktop-sim/assets/chroma-live.js`
>   - `design/mockups/desktop-sim/assets/motion-engine.js`
>   - Local wallpapers in `Wallpapers/` (referenced through `chroma-data.js`)

---

## 1. Visual Language Evolution (v1.0 -> v2.0)

SIGV v1.0 established a razor-sharp **0px Leica-industrial architectural shell** (all sans-serif, `2px` Signal Blade, `■` registration squares, `1px` `--outline`, 6-color dynamic OKLCH chroma, Dark/Light × Frosted Blur/Matte Solid, `SIGV Expo` zero-overshoot motion).

SIGV v2 evolves this spine by synthesizing the visual DNA from `ref/` (**Kinetic Neo-Swiss Editorial × Digital Pixel-Aperture Architecture**) — airy, poetic, light-footed, and unmistakably distinct from generic dark neon or rounded-glass Linux desktops:

### Core v2 Aesthetic Ingredients (from `ref/`)
1. **Overlapping `1px` Wireframe Apertures & Micro Crosshairs**:
   - Crisp `0px` `1px` hairline frames slightly offset/layered around hero imagery or focal cards, accented by tiny `+` intersection crosshairs and subtle perimeter Morse registration ticks (`▪ ▪ ▪`, `── ─ ──`).
2. **Pixel-Cluster & Stepped Dither Edges (0px Mosaic Rupture)**:
   - Rather than trapping album art, hero previews, or unlock transitions in plain solid boxes, allow controlled edge fracturing into staggered `0px` square pixel clusters (varying sizes `3px–14px`) and subtle Bayer/halftone dither textures.
3. **Editorial Display Typography × Micro-Technical Labels**:
   - Keep operational UI, lists, and settings in crystal-clear `IBM Plex Sans` + `IBM Plex Mono` (`tabular-nums`).
   - Elevate monumental hero moments (Lock Screen clock, Dashboard display header, Poster widgets) with selectable editorial display typography (e.g., high-contrast **Editorial Serif**, **Geometric ExtraLight Sans**, **Architectural Condensed**, **Technical Mono**) paired against tiny tracked-out uppercase Mono registration marks.
4. **Gallery Breathing Room + Subtle Mineral Grain**:
   - Generous whitespace / negative space (especially in `sigv-settings` v2 and `sigv-dashboard`) over a whisper-subtle paper/sensor grain texture (both Light gallery-paper mode and Dark matte-slate film mode).

### The Golden Rule of Order vs. Disorder (**90% Order / 10% Poetic Rupture**)
- `ref/Screenshot_20261129_210944_bilibili.jpg` is a motion poster with organically scattered floating frames. **Do NOT copy poster chaos into interactive UI layouts.**
- **90% Strict Architectural Order**: All interactive surfaces, Dashboard modules, and Settings rows MUST snap to a deterministic **12-column Swiss grid** with clean baselines and predictable spatial memory.
- **10% Controlled Poetic Rupture**: Reserve the organic/asymmetric energy strictly for ornamental and transitional craft — pixel-cluster cutouts on artwork edges, subtle `1px` offset wireframe overlays, faint hairline vector links between grid-aligned modules, corner registration marks, and click/reveal transitions.

---

## 2. Hard Engineering Laws (Design-for-Rust `wgpu` Quad Pipeline)

SIGV renders natively in Rust via a minimal **0px Instanced Axis-Aligned Quad `wgpu` pipeline** (`crates/sigv-render/src/quad.wgsl`) + Wayland `ext-background-effect-v1` blur. Every v2 design decision MUST respect these non-negotiable constraints:

1. **Strict `border-radius: 0` Everywhere**: Zero rounded pills, zero circular ripples, zero rounded switches.
2. **Quad-Friendly Geometry**: Pixel clusters, wireframe offsets, `+` crosshairs, Morse ticks, `2px` Signal Blades, and stepped pixel wipes must all be decomposable into **axis-aligned `0px` rectangles, `1px` hairlines, or simple thin-stroke geometric SVGs**. Avoid heavy CSS `box-shadow` glows, radial blurs, complex clip polygons, or SVG filter chains.
3. **Strict Zero-Idle (`0.0% GPU · 0 wakeups/s` at rest)**: Zero ambient looping animations, zero pulsing glows, zero floating particles while idle. Every animation is strictly event-triggered and settles cleanly to rest.
4. **Zero-Overshoot Motion (`SIGV Expo` default)**:
   - Enter: `cubic-bezier(0.08, 0.57, 0.27, 1.00)` (`200ms`)
   - Exit: `cubic-bezier(0.53, 0.00, 0.99, 0.36)` (`155ms`)
   - All control points strictly `y1, y2 ∈ [0, 1]` (zero rubbery spring bounce).
5. **Dual Polarity × Dual Material × Dynamic OKLCH**:
   - Every new screen and click effect MUST be verified in all 4 modes: **Dark Blur**, **Dark Matte**, **Light Blur**, **Light Matte**, driven by `chroma-live.js` 6-color semantic tokens (`--v`, `--soft`, `--sec`, `--ter`, `--bg`, `--el`, `--hair`, `--outline`, `--tx`, `--tx2`, `--tx3`, `--onv`).

---

## 3. Scope of v2 Design Deliverables (6 Modules)

### Module 1 — Floating `sigv-bar` (Support BOTH Form A & Form B)
Re-architect the docked bar into a **Floating Bar** harmonizing with Niri's default window gaps. Both forms must be switchable live in the mockup (and support Bottom / Top edges, plus vertical Left fallback):
- **Form A · Unified Floating Rail**: Single detached `0px` architectural bar (`margin: 10px 14px`, height `36px–38px`), complete `1px` `--outline` perimeter, true pixel-exact centered Media Capsule (`1fr | auto | 1fr`), subtle perimeter/corner micro-registration marks.
- **Form B · Tri-Island Floating Bar**: Split into 3 independent `0px` floating islands exposing live wallpaper between them:
  1. Left Island: Start trigger + `W4` Leica Vernier workspace rail + focused window identity
  2. Center Island: Per-Track Album Chroma Media Capsule (exact screen midpoint)
  3. Right Island: IME/Tray + Control Cluster + Clock/Unread `■`
  - Optional faint hairline connector/ticks or pure floating precision.

### Module 2 — Two-Stage Lock Screen (`sigv-lock`, `ext-session-lock-v1`)
Design a calm, gallery-grade **two-stage lock experience** (MUST be interactively testable via keyboard `Space` / any key or click in the mockup!):
- **Stage 1 · Ambient / Rest View (Initial State)**:
  - **NO password input visible at rest!**
  - Monumental numeric clock centered in the **upper-middle third** of the wallpaper canvas.
  - **Selectable Clock Font Presets** (live switcher in mockup to help lock the best default + curated alternatives):
    - e.g. `Editorial Serif` (high-contrast display serif inspired by `ref/`), `Architectural ExtraLight` (`IBM Plex Sans 200`), `Industrial Condensed`, `Precision Mono` (`IBM Plex Mono`).
  - Optional **sparse, toggleable micro-widgets** on the Ambient canvas (e.g., quiet weather readout, minimal now-playing pixel-aperture thumbnail, subtle perimeter Morse ticks & battery/network corner marks). Keep default ambient state breathtakingly uncluttered.
- **Stage 2 · Active / Auth View (Triggered by any key e.g. `Space` or pointer click)**:
  - Smooth `SIGV Expo` slide/shift transition: the upper-center clock glides slightly upward/compact while the crisp `0px` **hairline password slot** + subtle user/auth prompt slides cleanly into focus.
  - Typed characters render as crisp solid `■` registration squares (never round bullets).
  - Include interactive states in mockup: **Typing**, **Wrong Password** (crisp horizontal mechanical shear + `--ter` border flash), **Unlocking** (stepped `0px` pixel-shutter dissolve into desktop), and **Auto-return to Stage 1** on `Esc` or inactivity timeout.

### Module 3 — Spatial Dashboard (`sigv-dashboard`)
A high-craft, visually stunning full-viewport (or wide floating canvas) desktop overview triggered by hotkey (`Mod+A` / `Mod+G` in mockup), strictly obeying the **90% Order / 10% Poetic Rupture** rule:
- **Layout Spine**: Clean, predictable **12-column asymmetric Swiss editorial grid** with generous outer margins and perimeter registration marks (`▪ ▪ ▪`, top/bottom Morse ticks).
- **Curated Modules** (ordered grid cells with controlled `ref/` wireframe accents & subtle `1px` connector lines linking related nodes — never randomly scattered!):
  1. **Editorial Hero Header**: Monumental date / day / clock / custom motto with refined Serif × Mono contrast.
  2. **Featured Media Stage**: Album artwork framed inside a **pixel-cluster fractured `0px` aperture** + overlapping `1px` offset wireframe + compact 32-band FFT + playback controls (colored by Per-Track Album Chroma).
  3. **System Telemetry Pulse**: Clean CPU / Memory / Battery / Thermal / Network instrument block.
  4. **Weather & Today's Agenda Preview**: Compact read-only solar/temperature profile + today's `.ics` agenda items (with quick-jump trigger to external calendar).
  5. **Quick Workspace & Utility Nodes**: Crisp framed square cards for active Niri workspaces / quick toggles / recent clipboard or notes snapshot — hovering a module subtly illuminates its hairline connector in `--v`.

### Module 4 — Desktop Widgets (`sigv-widget-*` Redesign)
Replace heavy opaque desktop boxes with a cohesive **Light Gallery-Poster / Wireframe Widget Family** that sits naturally over diverse wallpapers (and supports occlusion auto-sleep):
1. **Poster Clock & Solar Widget**: Editorial typography + hairline crosshair + minimal date/weather telemetry.
2. **Pixel-Aperture Album Frame Widget** (direct nod to `ref/` Image 2): Overlapping `1px` wireframe squares + pixel-fractured album art edge + floating micro title & `2px` progress rail.
3. **Minimal Agenda / Telemetry Wireframe Widget**: Ultra-clean hairline border, `■` status registration marks, restrained translucent or near-transparent fill with strong contrast guard.

### Module 5 — Clean `sigv-settings` v2 Overhaul
Address two concrete usability issues in the v1.0 settings mockup (`design/SETTINGS_SPEC.md`): it felt visually crowded, and the right sidebar should **not** be open by default.
- **Default 2-Pane Airy Layout**:
  - **Left Rail (`210px–220px`)**: Ultra-clean 4-group navigation (all 11 domains preserved) + compact `Ctrl+K` search slot + quiet right-aligned micro-telemetry; more vertical breathing room, less visual noise.
  - **Center Canvas**: Generously padded, **centered content column (`max-width: 760px`)** surrounded by gallery whitespace. Replace heavy nested filled Bento cards with **crisp `1px` hairline-separated rows** and clean typographic hierarchy; reserve filled visual tiles strictly for graphical pickers (Wallpapers, Chroma Swatches, Display Topology).
  - **Right Inspector (`LIVE STAGE` / `CONFIG DIFF`) — CLOSED BY DEFAULT**:
    - Collapsed completely on launch so the main window feels effortless and spacious.
    - Single crisp header toggle (`Inspect` / `Diff`) smoothly slides the `340px–360px` inspector drawer in on demand and collapses it cleanly away.

### Module 6 — Button Click Animation Lab (All 3 Concepts Side-by-Side)
Build a dedicated interactive **Click Motion Comparison Stage** allowing the user to click, hold, slow-mo (`1.0×` / `0.25×`), and test **all 3 architectural `0px` click concepts** across Dark/Light × Blur/Matte and across 4 button archetypes (Standard Bento Tile, Small `24px` Icon Button, Wide Bar Trigger, High-Saturation Vivid Primary Button):
1. **Concept 1 · `Viewfinder + Pixel Scatter`**: Hover reveals subtle `4px` L-shaped corner viewfinder brackets; press snaps brackets inward by `1px` and emits **4–6 crisp `2–4px` `0px` pixel squares** scattering horizontally/diagonally from the exact click coordinate and decaying over `180ms` (`SIGV Expo`).
2. **Concept 2 · `Stepped Pixel Wipe`**: Press launches a horizontal `0px` curtain whose leading edge is fractured into staggered `4px` pixel steps, sweeping outward from the cursor X coordinate with a razor `2px` accent Signal Blade trail.
3. **Concept 3 · `Offset Wireframe Snap`**: Hover/press reveals a `1px` offset ghost wireframe (`+3px, +3px`, echoing `ref/` Image 2); press mechanically snaps the solid button face into alignment with the wireframe + crisp micro-flash, releasing cleanly with zero bounce.
*(Also include an optional **Hybrid Slot** if the user wants to mix hover from one concept with click from another!)*

---

## 4. Recommended 3-Round Execution Cadence

Work inside **`design/v2-lab/`** (e.g., a clean modular `index.html` with top workspace tabs or cleanly linked subpages sharing `chroma-live.js` & `motion-engine.js`) and pause for user review after each round:

- **Round 1 — Language Calibration & Micro-Craft**:
  - Typography & v2 visual language specimen (showing the 90/10 order-vs-rupture balance)
  - Lock Screen font preset comparison
  - Full interactive **Button Click Animation Lab** (all 3 concepts + `0.25×` slow-mo)
- **Round 2 — Live Desktop Shell Surfaces**:
  - **Floating Bar** (Form A Rail vs Form B Tri-Island live toggle)
  - **Two-Stage Lock Screen** (live `Space`/click Stage 1 -> Stage 2 -> unlock flow)
  - **3 Redesigned Desktop Widgets** on the shared live OKLCH wallpaper stage
- **Round 3 — Macro Surfaces**:
  - **Spatial Dashboard** (12-column structured asymmetric grid + `ref/` craft)
  - **Clean Settings v2** (2-pane airy default + collapsible slide-out Right Inspector)

### Design Freeze Handoff (After User Approval)
Once the user approves `design/v2-lab/`, produce two concise, engineering-ready spec deltas for the Rust implementation agent:
1. **`design/LANGUAGE_V2.md`**: Exact locked v2 tokens (grain opacity, wireframe offsets, pixel-cluster rules, winning button click animation exact timing/geometry/quad counts, locked default & optional Lock Screen fonts).
2. **`design/SURFACES_V2.md`**: Exact dimensions, margins, anchors, state transitions, and responsive breakpoints for Floating Bar A/B, Two-Stage `sigv-lock`, `sigv-dashboard`, redesigned `sigv-widget-*`, and Clean `sigv-settings` v2.

---

## 5. Housekeeping Notes
- **All code/script/CSS comments MUST be written in English** (project rule).
- Never modify `design/mockups/*` (locked v1.0 baseline) or `crates/*`.
- Test every mockup at `1920×1080` and `1280×800` across both **Dark & Light** and **Blur & Matte** with at least 3 contrasting wallpapers from `chroma-data.js`.
