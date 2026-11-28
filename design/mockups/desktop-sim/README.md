# SIGV // Stage 2 — Desktop Simulation & Non-Linear Motion Lab

> **Pure Native HTML / CSS / JS · Zero Build Dependencies · Ready for Rust (`sctk + wgpu`) Token Handoff**

Interactive 16:9 / full-viewport Wayland shell simulation implementing all **8 locked v1.0 SIGV surfaces**, a **client-side Canvas OKLCH live wallpaper chroma engine**, and a **Windows 8–inspired non-linear motion laboratory**.

---

## Quick Start

Open [`index.html`](./index.html) directly in Chromium / Firefox (works cleanly over both `file://` and local HTTP), or drag-and-drop **any image file from disk** directly onto the desktop to trigger live client-side OKLCH 6-color extraction.

Press `` ` `` or `F1` to open/collapse the external **Motion & Sandbox Lab** drawer. When collapsed, the desktop simulation runs unobstructed.

---

## Keyboard Cheatsheet

| Key | Action |
|---|---|
| `` ` `` / `F1` | Toggle **Motion & Sandbox Lab** drawer |
| `Esc` | Close active surface / Launcher (or collapse Lab) |
| `1` – `9` / `0` / Wheel | Switch `W4` Leica Vernier workspace (`2px` blade glide + sliding 5-slot aperture for >5 Niri workspaces + mouse wheel / touchpad scroll over bar workspace area) |
| `/` or `Alt+Space` | Toggle **`sigv-launcher`** (`Tab` cycles Apps / Commands / Calculator / Files; `>` commands, `=` live math) |
| `C` | Toggle **`sigv-control`** (`C2` Bento + draggable/wheel `42px` meter faders + zero-poll telemetry) |
| `I` | Toggle **`sigv-inbox`** (live/scrubbable clock + day/night geometric weather + smooth Week↔Month calendar) |
| `A` | Toggle **`sigv-media`** (`M1` per-track album chroma + 32-band PipeWire FFT + `2px` seekbar) |
| `T` | Toggle **`sigv-tray`** (`T2` minimal horizontal SNI icon strip) |
| `-` / `=` | Volume −5% / +5% → triggers **`sigv-osd`** (>90% switches to `sig-tertiary` overdrive blade) |
| `M` | Toggle Mute → triggers **`sigv-osd`** `MUTED` alert prism |
| `[` / `]` | Display Brightness −5% / +5% → triggers **`sigv-osd`** (`sig-secondary`) |
| `P` | Cycle Performance Profile (`Balanced` / `Perf` / `PowerSave`) → triggers **`sigv-osd`** |
| `N` | Fire next test **`sigv-notify`** toast (max 3 stacked, hover pauses `2px` countdown) |
| `E` | Cycle **`sigv-bar`** edge (`Bottom 38px` → `Top 38px` → `Left 48px`, auto-mirroring all anchors & motion vectors) |
| `D` | Toggle **Dark** / **Light** polarity |
| `B` | Toggle **Frosted Blur** / **Matte Solid** material |
| `O` | Toggle **`1px`** `--outline` / **`0px`** frameless |
| `S` | Cycle global **Slow-Motion** inspector (`1.0×` → `0.5×` → `0.25×`) |
| `W` / `Shift+W` | Next / Previous wallpaper (29 real `Wallpapers/` + any live-dropped custom images) |
| `G` | Toggle 4px pixel-alignment grid overlay |
| `H` | Toggle Zen-clean ultra-low-opacity Lab trigger pill |

---

## Default Motion Curve Parameters (`SIGV Expo`)

Modeled after Windows 8 peak-era non-linear mechanics: **instantaneous ballistic launch, long caliper deceleration onto integer pixel lines, zero overshoot/bounce, and decisive short exits**.

| Parameter | Default (`SIGV Expo`) | Notes |
|---|---|---|
| **Enter Curve** | `cubic-bezier(0.08, 0.57, 0.27, 1.00)` | Fast decisive launch with tailored caliper deceleration; `y1, y2 ∈ [0, 1]` hard-locked (0% bounce) |
| **Exit Curve** | `cubic-bezier(0.53, 0.00, 0.99, 0.36)` | Smooth-start accelerating shutter exit |
| **Enter / Exit Duration** | `200ms` / `155ms` | Scales uniformly via `--motion-scale` (`1` / `2` / `4` for `1.0×` / `0.5×` / `0.25×`) |
| **Axial Shift** | `14px` | Direction mirrors automatically for `Bottom` (↑), `Top` (↓), and `Left` (→) |
| **Reveal Grammar** | `Slide + Clip Curtain` | Sharp 90° `clip-path: inset(...)` wipe + axial displacement + fast opacity (`Slide + Fade` and `Pure Clip` also testable) |
| **Micro-Stagger** | `14ms` step (hard-capped ≤ `60ms`) | Disabled during live typing inside `sigv-launcher` for 0ms search responsiveness |
| **Signal Blade Glide** | `160ms` (`SIGV Expo`) | Drives `W4` vernier `2px` blade & `sigv-launcher` Pivot underline |
| **OSD Prism** | `115ms` in / `85ms` out / `95ms` value track | Debounced rapid-fire updates without flicker; Leica focus-ring fill tracking |
| **Notify Stack** | `24px` right-edge blade + FLIP reflow | Max 3 visible, `5.0s` `2px` countdown paused on hover |

Four built-in motion personalities are available in the Lab for A/B testing:
1. **`SIGV Expo`** *(Default)* — `200ms / 155ms`, `14px` shift, `14ms` stagger
2. **`Tactical Snap`** — `130ms / 80ms`, `10px` shift, `8ms` stagger
3. **`Sculptural Glide`** — `260ms / 155ms`, `18px` shift, `18ms` stagger
4. **`Zero Motion`** — `0ms / 0ms`, instant accessibility / ultra-eco profile

---

## Stage 2 Architecture & Design Self-Audit

### Modular Files
- [`index.html`](./index.html) — Full-viewport / 16:9 sandbox host, 8 locked Shell surfaces, collapsible Motion & Sandbox Lab, drag-and-drop wallpaper overlay.
- [`assets/surfaces.css`](./assets/surfaces.css) — Stage 1 v1.0 locked geometry, typography (`IBM Plex Sans` / `Mono`, `tabular-nums`, ExtraLight 200 vs Medium 500), 3-edge `sigv-bar` mirroring, and lightweight draggable mock windows.
- [`assets/motion.css`](./assets/motion.css) — CSS custom-property non-linear motion grammar, 90° clip-path curtains, edge-adaptive vectors, capped stagger, and slow-mo scaling.
- [`assets/lab.css`](./assets/lab.css) — Zero-radius Motion & Sandbox Lab drawer and SVG Cubic-Bezier editor styling.
- [`assets/chroma-live.js`](./assets/chroma-live.js) — Faithful client-side JS port of Stage 1's `extract_chroma.py` (Canvas downsampling, 72-bin OKLCH salience clustering, warm-neutral de-mudding, worst-case blurred-backdrop WCAG tone-locking, `chroma-tokens.json` export).
- [`assets/motion-engine.js`](./assets/motion-engine.js) — Motion presets, interactive SVG Cubic-Bezier editor (strict `[0,1]` Y-clamp), honest Zero-Idle telemetry monitor, and `motion-tokens.json` export.
- [`assets/sim.js`](./assets/sim.js) — Interactive runtime for all 8 surfaces, 32-band logarithmic PipeWire FFT with gravity `2px` peak caps, zero-poll CPU/MEM telemetry, recursive-descent math parser (`=` calculator), live/scrubbable clock with geometric sun/moon switch, and FLIP notification stack.

### Stage 1 Polish Items Closed in Stage 2
1. **`sigv-inbox` Clock & Day/Night Geometry**: Wired to live/scrubbable clock (`07:12` sunrise / `17:48` sunset), automatically toggling between mathematically centered `0px` geometric Sun and geometric Crescent Moon icons plus accurate 24h Solar Rail marker placement.
2. **`sigv-control` 6-Color Swatch Frame**: Added crisp `1px solid var(--hair)` framing around footer swatches so dark/light neutral chips (`surface-base` / `surface-elevated`) stay cleanly separated against `--zone-deep`.
3. **`sigv-launcher` Blade & `sigv-bar` Start Parity**: Replaced the offset dot on `sigv-launcher` active rows with a flush-left full-height `2px` vertical signal blade (unified with `W4`/`C2`/`OSD`), and aligned `sigv-bar` Start active state to the `--tint` + `2px` signal short blade syntax (with a Lab switch to compare against solid vivid).

### Zero-Idle & Boundary Compliance
- **Zero `border-radius`** enforced globally (`border-radius: 0 !important`).
- **`sigv-settings` intentionally excluded** (clicking `Configure SIGV` emits a restrained Stage 2 placeholder toast).
- **Zero Niri tiling simulation**: provides 3 lightweight draggable mock windows (`Ghostty`, `Helix`, `Whitepaper Spec`) strictly to test backdrop blur and `1px` `--outline` legibility across dark/white window boundaries.
- **Zero-Idle honesty**: `sigv-control` telemetry halts immediately on close; `sigv-media` 32-band FFT halts and zeros immediately on pause or close; resting state reports `IDLE · 0.0% GPU · 0 WAKEUPS/S`.
