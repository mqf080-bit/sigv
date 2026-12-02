# SIGV Shell Surfaces & Architecture Delta Specification (v2.0 — Design Freeze)

> **Status**: **LOCKED v2.0 (Design Freeze)** — Verified interactively across Rounds 1–3 in [design/v2-lab/index.html](./v2-lab/index.html)  
> **Base Spine**: Delta over locked v1.0 [design/SURFACES.md](./SURFACES.md) and [design/SETTINGS_SPEC.md](./SETTINGS_SPEC.md)  
> **Scope Boundary**: Niri owns window tiling and horizontal scrolling columns. SIGV owns Wayland `wlr-layer-shell`, `ext-session-lock-v1`, desktop widgets, and the `sigv-settings` control center.

---

## 0. v1.0 → v2.0 Surface Evolution Matrix

| Surface | Wayland Protocol | v2.0 Status | Change Summary |
|---|---|---|---|
| **`sigv-bar`** | `wlr-layer-shell` | **EVOLVED v2.0** | Detached Floating Bar: **Form A Unified Rail (Default)** + **Form B Tri-Island (First-Class Toggle)**; Bottom / Top / Left 48px |
| **`sigv-lock`** | `ext-session-lock-v1` | **NEW v2.0** | Two-Stage Lock: Stage 1 Ambient (`01 · Editorial Serif` default, 6 presets) → Stage 2 Simplified Hairline Slot → `0px` Stepped Pixel-Shutter Unlock |
| **`sigv-widget-*`** | `wlr-layer-shell` (`background`) | **NEW v2.0** | 3 Corner-Staggered Wireframe/Gallery Widgets + Bounding-Box Occlusion Auto-Sleep (`0.0% GPU`) |
| **`sigv-dashboard`** | `wlr-layer-shell` (`overlay`) | **NEW v2.0** | `Mod+A` / `Mod+G` 12-Col Asymmetric Swiss Overview (90% Order / 10% Rupture) |
| **`sigv-settings`** | `xdg-shell` (App Window) | **EVOLVED v2.0** | Airy 2-Pane Default (`216px` rail + centered `760px` hairline-row canvas) + **Closed-by-Default** `348px` Slide-Out Right Inspector |
| **`sigv-launcher`** | `wlr-layer-shell` (`overlay`) | **EVOLVED v2.0** | `660px` Command Deck w/ `+5px` ghost wireframe, true Frosted Blur & Matte Solid, Concept 03 pins, Editorial Serif Calc |
| **`sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-osd`, `sigv-notify`, `sigv-tray`** | `wlr-layer-shell` | **ALIGNED v1.0→v2.0** | **Structure 100% unchanged**; aligned via 4 lightweight v2 visual rules (Section 7 below) |

---

## 1. Floating `sigv-bar` (Form A Default + Form B Tri-Island)

### 1.1 Form A — Unified Floating Rail (**LOCKED DEFAULT**)
- **Anchor & Margins**:
  - `Bottom` (default) / `Top`: `margin: 10px 14px`, `height: 38px`, full-perimeter `1px solid var(--outline)`, `4×4px` diagonal corner micro-ticks (`--v`).
  - `Left` (vertical fallback): `margin: 14px 10px`, `width: 48px`, `grid-template-rows: auto 1fr auto`.
- **Exact Centering Grid**: `grid-template-columns: 1fr auto 1fr` guarantees pixel-exact screen midpoint centering for the Media Capsule regardless of Start/Window title width.
- **Why Default**: Highest visual stability and seamless visual anchoring beneath `sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-osd`, and `sigv-launcher`.

### 1.2 Form B — Tri-Island Floating Bar (**First-Class Switchable Option**)
- **Geometry**: Same outer floating margins (`10px 14px` horizontal / `14px 10px` vertical) and `1fr auto 1fr` grid, split into **3 independent `0px` floating islands** (`min-gap: 14px`) exposing live desktop wallpaper between them:
  1. **Left Island**: Monochrome Distro Start Glyph (`Symbols Nerd Font`) + `W4` Leica 5-Slot Sliding Vernier (`134px` horiz / `126px` vert) + Focused Window Identity (`max-width: 240px`, `170px` at `≤1360px`).
  2. **Center Island**: Per-Track Album Chroma Media Capsule (`min-width: 224px`, `max-width: 310px`). **When Media is Idle, the Center Island unmaps completely** (zero empty pill!).
  3. **Right Island**: Fcitx5 IME (`拼`/`EN`) + Tray (`^ N`) + Hardware Cluster (`Wi-Fi`, `Vol%`, `Bat%`) + Clock (`HH:MM` + short date) + `4×4px` Unread `■`.
- **Connector Option (`bar.toml`: `tri_bridge`)**:
  - **`false` (LOCKED DEFAULT — `Pure` Floating)**: Pure detached islands with zero connecting lines.
  - **`true` (Optional — `1px Hairline Bridge`)**: Faint `1px` `--v-28` horizontal/vertical hairline spanning behind the island gaps.

### 1.3 Interactive & Zero-Idle Behavior
- Active trigger highlight: `--tint` wash + `24×2px` `--v` Signal Blade flush on the inner edge (`bottom` for Bottom bar, `top` for Top bar, `left` `2×20px` for Left bar).
- `W4` Vernier glide: `160ms SIGV Expo`; supports click and pointer wheel scroll.
- Media pause immediately flattens the 3 micro EQ bars to `2px` static baseline (`0.0% GPU`).

---

## 2. Two-Stage Lock Screen (`sigv-lock`, `ext-session-lock-v1`)

### 2.1 Stage 1 — Ambient / Rest State (Initial State)
- **Strict Cleanliness**: **Zero password input, zero user dialog, zero cursor focus box at rest.**
- **Hero Clock Placement**: Centered in the **upper-middle third** (`margin-top: ~9.5%`, `clamp(92px, 10.8vw, 152px)`, `line-height: 0.90`), paired above with tracked uppercase Mono date (`11.5px`, `letter-spacing: 0.22em`).
- **Typography**: Locked default **`01 · Editorial Serif`** (`Noto Serif Display`, Weight `300`, `-0.03em`); all 6 locked font presets selectable in `sigv-settings`.
- **Optical Wallpaper Contrast Guard**:
  - Evaluates wallpaper mean luminance `meanY`: `meanY > 0.30` (e.g., `W04 Snow Glare`) activates dark ink `#12161e` + subtle top linear veil `rgba(246,248,252,0.62→0.18)`; `meanY ≤ 0.30` activates light ink `#f6f8fc` + subtle dark top linear veil `rgba(6,8,12,0.34→0.30)`. Zero blurred drop-shadows.
- **Perimeter & Optional Micro-Widgets**:
  - Minimal perimeter marks (`▪ ▪ ■` top-left, top/bottom Morse ticks, quiet bottom wake cue `PRESS SPACE / ANY KEY OR CLICK TO AUTHENTICATE`).
  - Optional toggleable sparse ambient micro-widgets (`lock_stage1_micro = false` default): upper-right weather/battery corner mark + lower-left `36×36px` pixel-aperture now-playing micro badge.

### 2.2 Stage 2 — Active / Auth View (Simplified Hairline Slot)
- **Trigger**: Any printable key, `Space`, `Enter`, or pointer click anywhere on the Stage 1 canvas.
- **Transition (`200ms SIGV Expo`, zero overshoot)**:
  - Monumental clock smoothly glides upward and compacts (`transform: translateY(-42px) scale(0.72)`).
  - Stage 1 wake hint fades out (`155ms` exit).
  - **Simplified Floating Hairline Auth Slot** (`width: 326px`, zero bulky outer card frame!) slides up `14px` into center focus:
    - Quiet single-line identity above slot: `▪ <username>` left, plain `<XKB>` layout (`EN`) right (no boxed pill).
    - Single `40px`-tall `1px solid var(--outline)` Frosted Blur (`26px`) / Matte Solid (`var(--base)`) bar backed by a subtle `+4px, +4px` `1px` `--v-48` offset wireframe echo.
    - Typed passphrase glyphs render strictly as solid **`6×6px` `■` squares** (`6px` gap) followed by a static **`2×15px` `--v` Signal Blade caret** (never blinking at rest; zero round bullets).
    - Right-integrated `40×40px` `→` submit icon button (`1px` left hairline divider; fills `--v`/`--onv` on hover).
    - Quiet bottom `2px` `--v` inactivity countdown hairline (`12s`, resets on any keystroke/click).

### 2.3 Auth State Machine
1. **Return to Stage 1**: `Esc` or `12s` inactivity timeout clears buffer, glides clock back to rest (`155ms` exit), and enters `0.0% GPU · 0 wakeups/s`.
2. **Wrong Password**: `220ms` crisp horizontal mechanical shear (`0 → -8px → +7px → -4px → 0px`, linear/zero bounce) + `--ter` border, offset wireframe, caret, and `16%` tint flash + single centered `AUTHENTICATION FAILED` mono line below slot; clears squares.
3. **Unlock (`0px` Stepped Pixel-Shutter Dissolve)**:
   - `12` full-width horizontal axis-aligned `0px` bands (`surface-base`) part alternately left/right (`translateX(±102%)`) over `320ms` (`SIGV Expo` enter, `18ms` deterministic stepped stagger `[0,2,1,3,1,0,2,3,1,2,0,3]`), each leading edge armed with a `2px` `--v` Signal Blade and stepped `10px` translucent pixel tooth (`0.32` opacity).
   - Unmaps `ext-session-lock-v1` immediately upon final band completion, revealing the live desktop at `0.0% GPU`.

---

## 3. Standalone Desktop Widgets (`sigv-widget-*`)

### 3.1 Corner-Staggered Layout (Distinct from Dashboard Grid)
Mounted on `wlr-layer-shell` `background` layer inside the safe playfield (`18px 22px 66px 22px` with Bottom bar; `66px` top with Top bar; `76px` left with Left bar) so the **central scenic wallpaper remains completely unobstructed**:

| Widget | Corner Anchor | Width (1920 / ≤1360) | Anatomy |
|---|---|---|---|
| **Poster Clock & Solar** | **Top-Left** (`+6px, +6px`) | `326px` / `292px` | `LOCAL TIME // SOLAR`, `01 · Editorial Serif` clock (`62–84px`), date + `24px` ExtraLight temp, `1px` Solar Daylight Rail with `6×6px` `--v` sun square + `+` corner crosshairs |
| **Minimal Agenda & Telemetry** | **Top-Right** (`+6px, +6px`) | `304px` / `274px` | `▪ TODAY // AGENDA`, 3 hairline `.ics` rows (next event marked with `2px` `--v` left blade), compact 3-col `CPU / MEM / BAT` `2px` bar footer |
| **Pixel-Aperture Album Frame** | **Bottom-Right** (`+6px, +6px`) | `304px` / `274px` | `NOW PLAYING`, overlapping `1px` `--alb-v` wireframes + fractured `0px` album artwork + Per-Track Album Chroma + `24×24px` Prev/Play/Next (`Concept 03` `+2px` snap) + `2px` progress rail w/ vertical blade |

### 3.2 Resting Chrome, Contrast Backing & Occlusion Auto-Sleep
- **Zero Debug Clutter**: No `W1/W2/W3` index prefixes and no resting `LIVE / 0.0% IDLE` badges on the desktop.
- **3 Surface Styles (`widgets.toml`: `style`)**:
  - **`wireframe` (LOCKED DEFAULT)**: `1px` border (`22%` ink) + light translucent contrast backing (**`rgba(8,11,16,0.46)`** dark wallpaper / **`rgba(246,248,252,0.72)`** bright snow glare) guaranteeing effortless legibility without heavy opaque boxes.
  - **`frosted`**: `26px` compositor blur + `--base-a` + `1px solid --outline`.
  - **`matte`**: `100%` opaque `var(--base)` + `1px solid --outline`.
- **Occlusion Auto-Sleep**: When Niri IPC / compositor occlusion reports `≥18%` coverage by an active window, the covered widget transitions (`180ms`) to `opacity: 0.42`, suspends all timers/redraws (`0.0% GPU`), and optionally flags `OCCLUDED · SLEEP` only while covered.

---

## 4. Spatial Dashboard (`sigv-dashboard`, `Mod+A` / `Mod+G`)

- **Trigger & Reveal**: Hotkey `Mod+A` / `Mod+G`; slides `14px` upward + fades cleanly (`200ms SIGV Expo` enter / `155ms` exit) over a calm wallpaper veil (`0.52` dark / `0.62` light, or opaque Gallery Paper).
- **12-Column Deterministic Asymmetric Swiss Grid** (`padding: 20px 28px 22px`, `gap: 16px`; compact `16px 20px` at `≤1360px`):
  - **Row 1 (`5 + 7` columns)**:
    1. **Editorial Hero Header (`col-5`)**: Week/year Mono kicker, monumental `Editorial Serif` clock (`64–88px`), serif date (`26px` `--v`), customizable motto line + `+` crosshair.
    2. **Featured Media Stage (`col-7`)**: Independent **Per-Track Album Chroma** scope; `162×162px` Pixel-Aperture fractured album canvas + overlapping `1px` wireframes + `24px ExtraLight` track title + **32-band `0px` logarithmic FFT** (`2px` solid peak caps, immediately flattened to `2px` static floor on pause/unmap) + `2px` progress rail + `Concept 03` transport buttons.
  - **Row 2 (`4 + 4 + 4` columns)**:
    3. **System Telemetry Pulse (`col-4`)**: `16×16px` `1px` orthogonal `--dot-grid` CPU 24-bar sparkline + 24-cell 3-state Memory matrix (`used / cache / free`) + `BATTERY / NETWORK / THERMAL` footer.
    4. **Weather & Today's Agenda (`col-4`)**: `32px ExtraLight` temp + 8-step hourly column profile + 3 hairline `.ics` agenda items + `Concept 03` `Open Calendar →` trigger.
    5. **Quick Workspaces & Utility Nodes (`col-4`)**: 2×2 Niri workspace jump cards (`Concept 03`) + 4×1 quick toggles (`Wi-Fi / Night / DND / Bal`) + 2-line clipboard/scratch snapshot.
- **10% Poetic Rupture**: Perimeter `▪ ▪ ■` & Morse ticks, `4×4px` corner micro-ticks on every cell, and faint `1px` orthogonal gutter connectors between related modules that illuminate in `--v` (`150ms SIGV Expo`) when hovering any linked module.

---

## 5. Clean `sigv-settings` v2 Overhaul (`xdg-shell`)

Resolves v1.0 visual density while preserving all **4 navigation groups and 11 domains** from [SETTINGS_SPEC.md](./SETTINGS_SPEC.md):

- **Window Baseline**: `1280×800` (gracefully responsive down to `1120×720`), `1px solid --outline`, `0px` corners.
- **Default 2-Pane Airy Architecture**:
  1. **Left Navigation Rail (`216px` desktop / `196px` at `≤1360px`, `--zone-deep`, right `1px solid --hair-soft`)**:
     - Compact header + `Ctrl+K` live domain/keyword filter input.
     - All 4 groups / 11 domains (`Network`, `Bluetooth`, `Audio` · `Displays`, `Input & Keybinds`, `Power & Thermal` · `Appearance`, `Surfaces`, `Widgets`, `Motion & Eco` · `System & Config`), `34px` row height, flush-left full-height `2px` `--v` Signal Blade on active item, quiet right-aligned live micro-telemetry.
     - Footer health status (`NIRI 26.04 · 5 TOML OK`).
  2. **Center Airy Canvas (`flex: 1`)**:
     - Generously padded **centered single column (`max-width: 760px`)** surrounded by gallery negative space.
     - Sticky header (`28px ExtraLight` title + mono path subtitle + `Modified (N)` pill + `Inspect` & `Diff` toggles).
     - **Crisp `1px` hairline-separated rows** replace heavy nested Bento cards; modified rows display a subtle left `2px` `--sec` indicator bar.
     - Native `0px` atoms: `.sw0` (`38×20px` square toggle), `.seg0` segmented rail, three-zone `.fader0` recessed meter fader (zero blade/text collision).
     - Filled visual tiles reserved **strictly for graphical pickers**: Wallpaper grid & 6-color OKLCH strip (`Appearance`), `16×16px` orthogonal Multi-Monitor Blueprint Topology (`Displays`), and SVG Cubic-Bezier curve editor (`Motion & Eco`).
  3. **Right Contextual Inspector (`348px` / `316px` at `≤1360px`) — CLOSED BY DEFAULT**:
     - Launches collapsed (`width: 0`, zero border) so the settings window opens uncluttered and spacious.
     - Clicking `Inspect` or `Diff` slides the drawer open (`200ms SIGV Expo`), switching cleanly between contextual **`LIVE STAGE`** and real-time **`CONFIG DIFF`** (`~/.config/sigv/*.toml` & `~/.config/niri/config.kdl` with left `2px` `--v` diff highlights); clicking `→|` collapses it cleanly (`155ms` exit).

---

## 6. Evolved `sigv-launcher` v2 (`wlr-layer-shell`, `overlay`)

- **Geometry & Material**: `660px` wide (`max-width: calc(100% - 32px)`), centered at `top: 10.5%` (`7.5%` at `≤1360px`), backed by `+5px, +5px` `1px` `--v-48` ghost wireframe echo, `5×5px` diagonal corner brackets, and top-right `+` crosshair.
- **True Frosted Blur & Matte Solid**: Open wrapper MUST NOT carry a persistent `clip-path` so single-pass `26px` compositor blur samples the wallpaper cleanly; Matte Solid renders `100%` opaque `var(--base)`.
- **4 Interactive Modes** (`Tab` cycles with `160ms` `2px` Signal Blade pivot underline; typing prefix auto-switches):
  1. **`Apps (/)`**: Empty state shows 4-col hairline Pinned Quick Launch (`Concept 03` snap) + capped 3 active Niri rows (clean bottom hairline, zero half-row clipping); live typing filters with **`0ms` stagger**, flush-left full-height `2px` `--v` Signal Blade on active row, `WS XX · RUNNING` badge, `↵ Focus` / `Ctrl+↵ Column`.
  2. **`Commands (>)`**: Niri IPC & SIGV Shell actions with keybind caps (`Mod+A`, `Mod+L`, `Mod+B`, etc.).
  3. **`Calculator (=)`**: Pure safe arithmetic parser over `16×16px` `1px` `--dot-grid`, rendering monumental `56px` **`01 · Editorial Serif`** result in `--v` + `HEX` / `BIN` + `↵ COPY`.
  4. **`Files (~)`**: Direct config/project path jump list.
- **Mother-Child Bar Sync**: Opening `sigv-launcher` highlights the Floating Bar's Start glyph (`--tint` + `24×2px` Signal Blade).

---

## 7. v1.0 → v2.0 Existing Popover Visual Alignment Contract

The 6 locked v1.0 transient surfaces (**`sigv-control`**, **`sigv-inbox`**, **`sigv-media`**, **`sigv-osd`**, **`sigv-notify`**, **`sigv-tray`**) **retain 100% of their locked v1.0 internal layouts and state machines** (zero structural rewrite). To unify them visually with v2 surfaces, apply strictly these **4 lightweight alignment deltas**:

| # | Alignment Rule | Exact Implementation Delta | Applies To |
|---|---|---|---|
| **1** | **Floating Bar Clearance** | Shift bottom/top anchor offset from docked `38+14 = 52px` to **`10 + 38 + 10 = 58px`** (`10px` bar outer margin + `38px` bar + `10px` popover gap); vertical Left bar shifts to `10 + 48 + 10 = 68px`. Lateral screen margin locked to **`14px`** (matching Form A/B & Niri default gaps; `sigv-notify` `18px` top-right). | `sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-osd`, `sigv-tray`, `sigv-notify` |
| **2** | **`4px` Corner Micro-Ticks** | Add diagonal top-left and bottom-right outer `4×4px` `1px` `--v` (`opacity: 0.72`) registration brackets (`4 quads` total per surface). | All 6 existing popovers |
| **3** | **`3.2%` Mineral Grain** | Enable the shared `128×128` R8 static grain sample in `quad.wgsl` (`0.032` Light / `0.0272` Dark) across all surface base quads (zero extra draw calls). | All 6 existing popovers |
| **4** | **`Concept 03` Click Feedback** | Apply locked **`Offset Wireframe Snap`** (`+3px` standard / `+2px` on `≤24px` buttons; `5 quads`, `80ms` snap / `155ms` release) to interactive Bento tiles (`sigv-control`), media controls (`sigv-media`), calendar day/action buttons (`sigv-inbox`), and notification inline triggers (`sigv-notify`). | Interactive triggers across all 6 popovers |

---

## 8. Responsive Breakpoints Summary

| Viewport Tier | Bar | Widgets | Dashboard | Settings v2 | Launcher v2 |
|---|---|---|---|---|---|
| **`≥ 1361px` (e.g. `1920×1080`)** | `38px` rail/tri, `240px` win title | `326px` clock, `304px` agenda & album | `20px 28px` pad, `5+7` / `4+4+4` grid | `216px` rail + `760px` canvas + `348px` opt. inspector | `660px` wide, `top: 10.5%` |
| **`1081–1360px` (e.g. `1280×800`)** | `38px`, `170px` win title | `292px` clock, `274px` agenda & album (`100px` rig) | `16px 20px` pad, `12px` gap, `142px` album col | `196px` rail + `760px` canvas + `316px` opt. inspector | `660px` wide, `top: 7.5%` |
| **`≤ 1080px` (narrow/split)** | Truncated win title; Left `48px` fallback supported | Corner widths clamp cleanly to viewport | 12-col modules stack cleanly (`col-12`) | Collapsible inspector overlays/reclaims space | `width: calc(100% - 32px)` |
