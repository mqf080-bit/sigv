# SIGV v2.0 Engineering Relay & Implementation Handoff

> **Updated**: 2026-12-02 (v2.0 Phases 0–4 Complete -> Entering System Integration S0–S4)  
> **Git Baseline**:
> - `design-v2.0` tag (`72a22e0`) — Frozen v2.0 design specs & interactive lab (`design/LANGUAGE_V2.md`, `design/SURFACES_V2.md`, `design/v2-lab/index.html`)
> - **Completed v2.0 Surface Phases (0–4)**: `29c9df1` (Framework) → `9cdaef2` (Phase 1 Floating Bar & Popovers) → `10353ad` (Phase 2 Launcher v2 & Dashboard) → `97a7555` (Phase 3 Desktop Widgets & Two-Stage Lock) → `ba02177` (Phase 4 `sigv-settings v2`, non-blocking Vulkan present, `SOLAR`/`NIGHT` diurnal rail) — **54/54 unit tests + 6/6 sandbox harness passing**.
> - **Next Active Roadmap**: See [docs/INTEGRATION_PLAN.md](INTEGRATION_PLAN.md) for System Integration Milestones **S0–S4** (Isolation & VM testbed, real SNI tray, editable Control Center, real Media/Settings backends, read-only cloud `.ics`, hybrid `SIGV ↔ eww` bridge, and native Niri packaging).
> **Rule Reminder**: **100% English comments/docstrings in ALL code files** (`.rs`, `.wgsl`, `.py`, `.sh`, `.kdl`); keep `unsafe_code = "deny"` workspace-wide; never edit `design/mockups/*` or `design/v2-lab/*`; never commit `/Wallpapers/` or `/ref/`.

---

## 1. Authoritative Design References (Read Before Touching Any Surface)

| Document | Scope |
|---|---|
| `design/LANGUAGE_V2.md` | 90/10 Golden Rule, 6 `wgpu` engineering laws, `--v-12/28/48` & `--tx-08/18` derived tokens, `128x128` R8 mineral grain (`3.2%` Light / `2.72%` Dark), 6 Display Clock fonts (default `01 · Editorial Serif`), Pixel-Aperture & 4x4 Bayer edge rules, locked **`Concept 03 · Offset Wireframe Snap`** physics |
| `design/SURFACES_V2.md` | Floating `sigv-bar` (Form A default + Form B Tri-Island), Two-Stage `sigv-lock`, Corner-Staggered `sigv-widget-*`, 12-Col `sigv-dashboard`, Clean `sigv-settings v2`, `sigv-launcher v2`, and the 4-rule **Section 7 v1→v2 Alignment Contract** |
| `design/v2-lab/index.html` | Interactive visual ground truth (`R1 | R2 | R3`, 10 tabs, 4-mode Dark/Light × Blur/Matte) |
| `docs/FUTURE.md` | Post-v2 roadmap (Slint/iced secondary applets: clipboard, emoji, color picker, calendar/ICS, Dolphin QStyle theme) |

---

## 2. Implemented `sigv-render` v2.0 Design Framework (Ready to Consume)

Every v2 surface MUST build on these shared primitives rather than duplicating token math or ornament drawing:

| Module | Public API | Purpose |
|---|---|---|
| `crates/sigv-render/src/quad.wgsl` + `gpu.rs` | `PaintCmd::GrainQuad { rect, color }` (`mode = 3`), `GpuContext::new_headless()`, `GpuContext::render_commands_offscreen(...)` | Static `128x128` R8 repeating mineral grain tile (`xorshift32`, `seed = 0x51672026`, bit-exact with `v2-shell.js`) + headless offscreen `wgpu` RGBA8 readback |
| `crates/sigv-render/src/atlas.rs` | `DisplayFontPreset` (`01..06`, default `EditorialSerif`), `FontRole::Display*` | Native `fontconfig` 6-preset hero clock fonts (`Noto Serif Display` W300, `Source Serif 4 Display` W200, `IBM Plex Sans` W200, `IBM Plex Sans Condensed` W200, `IBM Plex Mono` W200, `Oxanium` W200) |
| `crates/sigv-render/src/tokens.rs` | `V2Metrics`, `V2Tokens::from_polarity(...)`, `V2Tokens::from_default_grain(...)`, `V2Metrics::popover_clearance(edge)`, `V2Metrics::wireframe_widget_backing(mean_y)` | Single Source of Truth for all v2 metrics (`38px` bar, `58px`/`68px` popover clearance, `4px`/`5px` ticks, `+2/+3/+4/+5px` wire offsets), 100% opaque Matte Solid (`Law 6`), `v_12/28/48`, `tx_08/18`, and `grain_color` |
| `crates/sigv-render/src/kit.rs` | `surface_frame(v2, tick_px)`, `push_mineral_grain`, `push_corner_ticks`, `push_opposite_corner_ticks`, `push_offset_wireframe`, `push_outline_1px`, `push_dot_grid_16`, `crosshair_7px`, `reg_triad`, `morse_ticks`, `section_kicker`, `hairline_row`, `switch_0px`, `seg_rail`, `recessed_fader_42`, `pixel_aperture_artwork` | Complete reusable 0px architectural UI kit verified visually in Dark & Light via offscreen PNG export |
| `crates/sigv-render/src/layout.rs` + `wayland.rs` | `Concept3Snap`, `SceneInteraction`, `Concept3Tracker`, `ShellApp::interaction_colors`, `ShellApp::interaction_motion_scale` | System-wide locked **`Concept 03 · Offset Wireframe Snap`** (`155ms` hover deploy, `80ms` press flush-snap, `140ms` micro-flash, `155ms` zero-overshoot release, Vivid `--tx`/`--onv` auto-inversion, viewport-safe clamping, `ZeroMotion` instant fallback, strict Zero-Idle stop on settle) |
| `crates/sigv-render/src/snapshot.rs` | `OffscreenRenderer::new()`, `render_element_rgba(...)`, `render_element_to_png(...)` | Headless PNG self-check workflow — run `cargo test -p sigv-render --offline` to regenerate `/tmp/sigv-v2-specimen-{dark,light}.png` and visually inspect via `read_file` |

---

## 3. Non-Negotiable v1.0 Functionality & Polish Preservation Contract

When evolving any surface to v2, **NEVER regress** these hard-won M2–M5 engineering invariants:

1. **Zero-Idle Law**: At rest, `frames_submitted == 0` and `wakeups == 0`. Every animation (`W4` glide, `Concept 03`, `sigv-notify` decay, `sigv-lock` countdown/shutter) MUST halt `wl_surface::frame` scheduling immediately on settle.
2. **Niri 26.04 Matte Mode Blur Rule (`wayland.rs`)**: When `blur_enabled == false` (Matte Solid) or curtain clip is empty, ALWAYS call `effect.set_blur_region(Some(empty_wl_region))` — NEVER `None` (which falls back to full-surface blur under `layer-rule { blur true }`).
3. **Strict Drop Order (`wayland.rs`)**: Drop all `wgpu::Surface` / `GpuSurface` objects strictly BEFORE their Wayland `LayerSurface` and `Connection`.
4. **No Persistent `clip-path` / Swapchain Churn on Open Overlays**:
   - `sigv-notify`: keep constant surface height (`MAX_VISIBLE`) + dynamic `blur_rects` & `input_rects` (click-through padding), zero swapchain resizes during notification bursts.
   - `sigv-inbox`: preserve fixed-height anti-flicker backing + `200ms` week/month curtain + `2px` pixel scrollbar + click Signal Blade & staggered cascade dismiss + live `inbox.weather` / `inbox.agenda` helper streams + `+` quick-add.
   - `sigv-bar`: preserve `W4` 140ms wheel debounce + `160ms` blade glide + dynamic workspace append slot re-anchoring + exact screen-midpoint Media Capsule centering + `Per-Track Album Chroma`.
   - `sigv-launcher`: preserve `zwp_text_input_v3` Fcitx5 IME (`PreeditString` underline, `set_cursor_rectangle` caret tracking), `ShapeCache`, `.desktop` search, `>` Niri IPC, recursive `=` calculator.
   - `sigv-control` / `sigv-media`: preserve Zero-Poll `/proc` 1Hz sampling (only when open), live `zbus 5` signals (`Type::Signal` filter + diff), `wpctl`/`brightnessctl`, Per-Track Album Chroma, and pause-to-flat-floor FFT.
   - `sigv-widget-*`: preserve `HelperSupervisor` (zero-poll `Child::wait`, exponential backoff, circuit breaker `Critical` notify, 64KiB line cap, auto visibility/occlusion sleep).

---

## 4. Ordered v2.0 Implementation Phases (Pick Up Here After `/compact`)

### Phase 1 — Schema + Floating `sigv-bar` (Form A/B) + v1→v2 Popover Parity (Fastest Full-Desktop Upgrade)
1. **`crates/sigv-config/src/lib.rs`**:
   - Add v2 config fields with `#[serde(default)]` (100% backwards-compatible with existing TOML):
     - `BarConfig`: `form: BarForm` (`Rail` default / `TriIsland`), `tri_bridge: bool` (`false` default)
     - `ThemeConfig`: `grain_opacity: f32` (`0.032` default; `0.0` Eco / `0.032` Standard / `0.060` Heavy), `display_font: String` (`"01"` default)
     - `LockConfig` (in `controls.toml` or new `lock.toml`): `font_preset`, `stage1_micro_widgets: bool` (`false` default), `inactivity_timeout_secs: u64` (`12`)
     - `WidgetsConfig`: `style: WidgetStyle` (`Wireframe` default / `Frosted` / `Matte`)
   - Add CLI commands in `sigv-cli` / `sigv-ipc`: `sigv bar form <rail|tri-island>`, `sigv bar bridge <on|off>`, `sigv toggle dashboard`, `sigv lock`.
2. **Floating `sigv-bar` (`crates/sigv-render/src/wayland.rs` + `crates/sigv-daemon/src/bar.rs`)**:
   - Extend `BarGeometry` with `margin: (i32, i32, i32, i32)`, `exclusive_zone: i32` (`height + margin_v = 48px` horizontal, `width + margin_h = 58px` vertical — or exact Niri gap tuning), `blur_rects: Vec<(i32,i32,i32,i32)>`, `input_rects: Vec<(i32,i32,i32,i32)>`.
   - **Form A (Default)**: `margin: (10, 14, 10, 14)`, `height: 38px` (`14, 10` / `48px` Left), full-perimeter `1px --outline`, `3.2%/2.72%` mineral grain, `4x4px` diagonal corner micro-ticks, exact `1fr | auto | 1fr` midpoint Media Capsule.
   - **Form B (Tri-Island)**: 3 independent `0px` islands exposing live wallpaper gaps (`min-gap: 14px`) with exact per-island `blur_rects` & `input_rects` (click-through gaps!), unmapping Center Island completely when media is idle; optional `1px --v-28` bridge hairline when `tri_bridge = true`.
3. **Section 7 v1→v2 Alignment across all 6 Existing Popovers**:
   - Update `control.rs`, `inbox.rs`, `media.rs`, `osd.rs`, `notify.rs`, `tray.rs` to:
     - Use `V2Tokens::from_polarity(...)` + `V2Metrics::popover_clearance(edge)` (`58px` Bottom/Top, `68px` Left, `14px` lateral margin, `18px` notify).
     - Wrap root frames with `kit::surface_frame(&v2, V2Metrics::CORNER_TICK_PX)` (gives `1px --outline`, `3.2%/2.72%` mineral grain, `4x4px` corner micro-ticks, and 100% opaque Matte Solid automatically!).
     - Ensure `Concept 03` click feedback shines on interactive Bento tiles, media buttons, calendar cells, and notify triggers (already wired globally in `sigv-render`!).
4. **Verification**: Add offscreen PNG snapshots for Floating Bar (Form A & Form B) + aligned popovers, run `clippy` + `cargo test` + 6/6 sandbox harness + live nested Niri check.

### Phase 2 — `sigv-launcher v2` + `sigv-dashboard` (`Mod+A` / `Mod+G`)
1. **`sigv-launcher v2` (`crates/sigv-daemon/src/launcher.rs`)**:
   - Evolve to `660px` wide (surface width `666px` to give `+5px` right/bottom room for passive ghost wireframe echo with exact `blur_rects` covering only the `660px` body!), `top: 10.5%`, `5x5px` diagonal corner brackets, top-right `7px +` crosshair.
   - Empty `Apps (/)` state: 4-col hairline Pinned Quick Launch (`Concept 03`) + capped 3 active Niri rows (zero half-row clipping).
   - `Calculator (=)`: `kit::push_dot_grid_16` backdrop + monumental `56px` `DisplayFontPreset::EditorialSerif` result in `--v` + `HEX`/`BIN` + `↵ COPY`.
   - Mother-child sync: highlight Floating Bar Start glyph (`--tint` + `24x2px` Signal Blade) while Launcher is mapped.
2. **Spatial Dashboard (`SurfaceId::Dashboard`, `crates/sigv-daemon/src/dashboard.rs`)**:
   - Add `SurfaceId::Dashboard` (`sigv-dashboard`, `OverlayLayer::Overlay`, full viewport, `keyboard_exclusive: true`, `Esc` / `Mod+A` / `Mod+G` toggle).
   - Strict 12-col Swiss grid (`5+7` top row: Editorial Hero Clock/Date + Featured Media Stage with `kit::pixel_aperture_artwork` & 32-band Zero-Idle FFT; `4+4+4` bottom row: CPU/MEM Telemetry Pulse, Weather & Agenda, Quick Workspaces & Utility Nodes).
   - 1px orthogonal gutter connectors lighting in `--v` on module hover (`150ms SIGV Expo`), `▪ ▪ ■` & Morse perimeter marks, `4x4px` corner ticks.

### Phase 3 — Redesigned Corner-Staggered `sigv-widget-*` + Two-Stage `sigv-lock` (`ext-session-lock-v1`)
1. **Desktop Widgets (`crates/sigv-daemon/src/widgets.rs` + `helpers/`)**:
   - Upgrade `sigv-widget-*` to `Layer::Background` corner-staggered placement inside safe playfield (`18 22 66 22` Bottom / `66` Top / `76` Left):
     - Top-Left: **Poster Clock & Solar** (`326px`, `Editorial Serif`, daylight rail)
     - Top-Right: **Minimal Agenda & Telemetry** (`304px`, 3 `.ics` rows + `CPU/MEM/BAT` footer)
     - Bottom-Right: **Pixel-Aperture Album Frame** (`304px`, `kit::pixel_aperture_artwork`, Per-Track Album Chroma, `24x24px` `Concept 03` transport)
   - Support 3 styles (`wireframe` default with `V2Metrics::wireframe_widget_backing(mean_y)`, `frosted`, `matte`); zero resting debug badges; `>=18%` Niri bounding-box occlusion auto-sleep (`opacity: 0.42` + `OCCLUDED · SLEEP` only when covered).
2. **Two-Stage Lock Screen (`crates/sigv-render/src/session_lock.rs` + `crates/sigv-daemon/src/lock.rs`)**:
   - Bind `ext_session_lock_manager_v1` (via `wayland-protocols` `ext::session_lock::v1`) with strict per-output lock surface coverage and PAM verification (`pam` crate or `unix_chkpwd` / helper worker — never block Wayland thread!).
   - **Stage 1**: Zero input box, upper-middle `01 · Editorial Serif` clock (all 6 presets supported), adaptive `meanY > 0.30` ink & top linear veil, `▪ ▪ ■` + Morse marks, optional `lock_stage1_micro` corner micro-widgets.
   - **Stage 2**: Any key/click glides clock (`200ms SIGV Expo`), reveals bare `326px × 40px` floating hairline slot with `+4px` `--v-48` wireframe echo, `6x6px ■` squares, static `2x15px --v` caret, `40x40px →` submit, `12s` bottom countdown hairline.
   - **Auth FX**: Wrong password = `220ms` crisp horizontal mechanical shear + `--ter` border/tint; Success = 12-band `0px` stepped pixel-shutter dissolve (`320ms`, `18ms` stagger) -> unlock cleanly to `0.0% GPU`.

### Phase 4 — Clean `sigv-settings v2` Overhaul (`crates/sigv-settings/`)
- Decide whether to keep `sigv-settings` on pure `sigv-render` `xdg-shell` (reusing `kit::*` & `Concept 03` directly for 100% visual identity!) or `Slint`/`iced` (note `docs/FUTURE.md` discussion).
- Implement `SURFACES_V2.md §5`: `1280×800` airy 2-pane default (`216px` 4-group 11-domain rail w/ `Ctrl+K` + centered `760px` `kit::hairline_row` canvas + `switch_0px`/`seg_rail`/`recessed_fader_42`) + **Closed-by-Default** `348px` slide-out Right Contextual Inspector (`LIVE STAGE` / `CONFIG DIFF`).

---

## 5. Standard Verification Command Suite

Run after every phase before committing:

```bash
# 1. Strict lint + full workspace unit tests (includes offscreen v2 PNG snapshot test)
cargo clippy --workspace --all-targets --offline -- -D warnings && \
cargo test --workspace --offline

# 2. Debug & Release binaries
cargo build -p sigv-daemon -p sigv-cli --offline && \
cargo build --release -p sigv-daemon -p sigv-cli -p sigv-settings --offline

# 3. 6/6 Isolated D-Bus + Helper Supervisor + Zero-Idle integration harness
./dev/sandbox.sh ./dev/verify_harness.py

# 4. Visual self-check of offscreen PNG exports (inspect via read_file)
ls -lh /tmp/sigv-v2-specimen-*.png
```

For live nested Niri 26.04 testing inside KDE Plasma:
```bash
./dev/run-nested-niri.sh
# In second terminal:
./dev/reload-daemon.sh
```
