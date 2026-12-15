# SIGV Systems & Rendering Architecture

> **Target Platform:** Linux · Wayland · **Niri 26.04+**  
> **Language & Safety:** Rust (Edition 2024, workspace-wide `unsafe_code = "deny"`) + optional event-driven Python helpers (`uv`)

---

## 1. Architectural Overview & Core Invariants

SIGV is structured as a **shared headless Rust core**, a **single native Wayland shell daemon (`sigv-daemon`)**, an **on-demand native settings workbench (`sigv-settings`)**, a **zero-GPU CLI (`sigv`)**, and an optional **event-driven Python helper layer (`helpers/`)**.

### Core Engineering Invariants

1. **Zero-Idle GPU & CPU Discipline**: When no animations or live visualizers are active, `sigv-daemon` requests zero `wl_surface::frame` callbacks and submits zero swapchain frames. Background inputs run over blocking IPC/D-Bus connections and minute-aligned single-shot timers—verified at `0%` CPU / `0%` GFX on AMD Radeon 780M (`amdgpu_top`).
2. **100% Safe Rust**: `[workspace.lints.rust] unsafe_code = "deny"` is enforced across all 9 crates.
3. **Lazy GPU Surface Lifecycle**: At rest, only persistent surfaces (`sigv-bar` and enabled corner widgets) hold GPU swapchains; popovers (`sigv-control`, `sigv-inbox`, `sigv-media`, `sigv-tray`, `sigv-launcher`, `sigv-dashboard`, `sigv-osd`, `sigv-notify`) create and tear down surfaces on demand.
4. **Locked `0px` Right-Angle Geometry & Physical Edge-Snapping**: Every primitive is an axis-aligned rectangle rendered through one instanced `wgpu` quad pipeline (`quad.wgsl`) with physical endpoint rounding (`px0 = (x * s).round()`, `px1 = ((x + w) * s).round()`) to prevent fractional-scale seams.
5. **Process & Sandbox Isolation**: Subprocesses are invoked with literal `OsStr` argv arrays (no `sh -c` interpolation), and `SIGV_ISOLATED=1` fences host hardware mutations, portal `gsettings` writes, and host self-updates during nested development sessions.

---

## 2. Cargo Workspace Topology

```mermaid
flowchart TD
    subgraph CORE["Headless Core Crates"]
        CFG["sigv-config\nTOML · KDL scanner · inotify"]
        CHR["sigv-chroma\n72-bin OKLCH · WCAG lock"]
        MOT["sigv-motion\nSIGV Expo · Zero-Idle clock"]
        IPC["sigv-ipc\nNiri EventStream · CLI/Widget JSONL"]
        SYS["sigv-sys\nzbus D-Bus · BlueZ · SNI · /proc"]
    end

    subgraph RENDER["Minimal 0px Rendering Engine"]
        REN["sigv-render\nsctk · calloop · wgpu · taffy · cosmic-text · resvg"]
    end

    subgraph BINS["Binaries & Helpers"]
        DMN["sigv-daemon\nLayer-Shell Surfaces · Lock · Widgets · Bridge"]
        SET["sigv-settings\nNative xdg-shell 11-Domain Workbench"]
        CLI["sigv\nZero-GPU CLI · doctor · update · tools"]
        PY["helpers/\nPython + uv JSON-Lines Helpers"]
    end

    DMN --> REN
    DMN --> CFG
    DMN --> CHR
    DMN --> MOT
    DMN --> IPC
    DMN --> SYS

    SET --> REN
    SET --> CFG
    SET --> CHR
    SET --> MOT
    SET --> IPC
    SET --> SYS

    REN --> CHR
    REN --> MOT

    CLI --> CFG
    CLI --> CHR
    CLI --> MOT
    CLI --> IPC
    PY <-->|"widgets.sock JSON-Lines"| IPC
```

### Crate Responsibilities

| Crate | Modules & Responsibility | Key Dependencies |
| --- | --- | --- |
| `crates/sigv-config` | Modular `~/.config/sigv/*.toml` schema (`theme`, `bar`, `widgets`, `controls`, `power`, `motion`), atomic saves, leaf-level diffing, `inotify` hot-reload, Niri KDL include/layout scanner, distro icon catalog | `serde`, `toml`, `inotify` |
| `crates/sigv-chroma` | Pure-Rust 72-bin OKLCH wallpaper & album-art 6-color extractor, warm-neutral de-mudding, worst-case frosted contrast solver (WCAG AAA), 5 schemes (`vivid`, `adjacent`, `industrial`, `obsidian`, `chalk`) | `image`, `serde_json` |
| `crates/sigv-motion` | `SIGV Expo` (`200ms` enter / `155ms` exit) and 3 alternate presets, zero-overshoot cubic-Bezier solver (`y ∈ [0, 1]`), edge-mirrored axial slide/curtain transforms, Zero-Idle active counter | std + `serde` |
| `crates/sigv-ipc` | `CompositorBackend` trait, live `NiriBackend` (blocking `EventStream` listener + JSON RPC), `MockCompositorBackend`, CLI JSON-Lines (`cli.sock`), and Python helper JSON-Lines (`widgets.sock`) | `serde`, `serde_json`, Unix sockets |
| `crates/sigv-sys` | Native async D-Bus (`zbus` on `async-io` / `futures-lite`), UPower + battery ETA, logind lid/suspend/inhibitors, NetworkManager, scoped BlueZ `Agent1` pairing, MPRIS2, SNI + `DBusMenu`, `org.freedesktop.Notifications`, `wpctl`/`pactl` audio, `/proc` telemetry, `SIGV_ISOLATED` hardware policy | `zbus`, `futures-lite`, `async-channel` |
| `crates/sigv-render` | `wgpu` instanced quad pipeline (`quad.wgsl`), declarative `Element` → Taffy layout → `PaintList` / `HitList`, `cosmic-text` glyph atlas, `resvg` SVG icon cache, Wayland `wlr-layer-shell`, `ext-session-lock-v1`, `wlr-gamma-control`, `zwp_text_input_v3`, native `xdg-shell` window host (`xdg_window.rs`), headless PNG snapshot harness | `smithay-client-toolkit`, `calloop`, `wgpu`, `taffy`, `cosmic-text`, `resvg`, `wayland-protocols` |
| `crates/sigv-daemon` | Single resident daemon hosting all Wayland shell surfaces (`bar`, `control`, `inbox`, `media`, `tray`, `launcher`, `dashboard`, `osd`, `notify`, `lock`, `widgets`, wallpaper/backdrop), on-demand `files` search, `nightlight` scheduler, `ecosystem_bridge`, `eww_bridge`, helper `supervisor`, and single-instance `daemon.lock` | `sigv-render` + all core crates |
| `crates/sigv-settings` | Standalone on-demand 11-domain control center built directly on `sigv-render`'s `xdg-shell` host (reusing the exact same `V2Tokens` and `kit::*` grammar), communicating live previews over `settings.sock` | `sigv-render` + all core crates |
| `crates/sigv-cli` | Zero-GPU CLI (`<5ms` startup): surface toggles, OSD/theme/bar/widget commands, `sigv doctor` session diagnostics, `sigv update` self-updater, and `sigv tool` desktop utilities (clipboard, emoji, color picker, screenshot) | `clap`, `sigv-ipc`, `sigv-config`, `sigv-chroma`, `sigv-motion` |

---

## 3. Minimal `0px` Rendering Engine (`sigv-render`)

### 3.1 Instanced Quad Pipeline (`quad.wgsl`)

Because SIGV's visual grammar uses strictly `0px` right-angle primitives, `sigv-render` avoids heavy vector compute shaders in favor of a single `wgpu` instanced quad shader supporting four batched modes in 1–3 draw calls per pass:

1. **Solid / Alpha Quads**: tonal zones, `1px` polarity-matched hairlines, `2px` Signal Blades, segmented faders, telemetry bars, and spectrum bars.
2. **Hardware Scissor Clipping**: native GPU scissor rects for `90°` curtain reveals and internal scroll containers without per-frame swapchain resizing.
3. **Glyph Atlas Quads**: `cosmic-text` + `swash` on-demand rasterization with full CJK and emoji fallback.
4. **Texture / Icon Quads & Mineral Grain**: album art, notification thumbnails, `resvg`-rasterized geometric icons, and procedural surface grain (`mode = 3` in `quad.wgsl`).

### 3.2 Dirty-Driven Layout & Hit Testing

- Declarative builders (`row()`, `col()`, `text()`, `rgba_image()`, `blade_v()`, `blade_h()`, `spacer()`) run through Taffy **only when a surface is marked dirty**.
- High-density visualizers (CPU/memory telemetry strips, media spectrum, fader tick grids) render via `bg_canvas` callbacks on a single layout leaf, keeping layout recomputation at zero during animation frames.
- Physical edge-snapping computes exact integer endpoints in physical pixels before uploading vertex instances, eliminating 1px gaps at `1.25×` / `1.5×` / `1.65×` / `1.75×` fractional scales.
- A single pre-order pass emits both `PaintList` and `HitList` (`WidgetId` + clipped bounds), supporting pointer capture for continuous slider drags.

### 3.3 Wayland & Niri Protocol Integration

The daemon runs a single `calloop` event loop receiving wake signals from background IPC, D-Bus, and worker threads via `calloop::channel`:

| Protocol | Module | Role |
| --- | --- | --- |
| `zwlr_layer_shell_v1` | `wayland.rs` | Anchors `sigv-bar` (exclusive zone), `Top`/`Overlay` popovers, `Bottom` desktop widgets, and `Background` wallpaper/overview backdrop |
| `ext_background_effect_v1` | `wayland.rs` | Requests native Niri 26.04 blurred frosted glass behind mapped surfaces; cleared immediately in `Matte` mode |
| `wp_fractional_scale_v1` + `wp_viewporter` | `wayland.rs` | HiDPI fractional buffer allocation and logical destination sizing |
| `ext_session_lock_v1` | `session_lock.rs`, `lock.rs` | Two-stage screen lock authenticated via system PAM `unix_chkpwd` (`nonull`) |
| `zwlr_gamma_control_manager_v1` | `gamma.rs`, `nightlight.rs` | Smooth color-temperature gamma ramps for Night Light schedules |
| `zwp_text_input_v3` | `text_input.rs` | Native Wayland IME (Fcitx5 preedit underline, commit, cursor rectangle, grapheme-safe editing) |

---

## 4. System Bus, Isolation & Hardware Layer (`sigv-sys`)

### 4.1 Separated RPC vs. Signal-Drainer D-Bus Architecture

In `zbus 5`, attaching a `MessageStream` to a `Connection` adds a bounded 64-slot backpressure queue on its socket reader; sharing one connection between signal streams and RPCs can deadlock under high-frequency BLE/Wi-Fi signal bursts. `sigv-sys/src/bus.rs` avoids this structurally:

- **Dedicated RPC connections** (zero attached `MessageStream`s) execute all outgoing D-Bus calls (Wi-Fi/Bluetooth toggles, MPRIS control, suspend/lid queries) with bounded timeouts.
- **Dedicated signal-only connections** drain continuously on background threads into coalesced `PendingSignals`, filtering out high-frequency BlueZ `RSSI`/`ManufacturerData` and NetworkManager `AccessPoint` beacon chatter before waking the daemon.

### 4.2 Tracked Services & Guards

- **Power & Lid (`UPower` + `logind`)**: tracks battery percentage, charging state, `TimeToEmpty` / `TimeToFull` ETA, AC presence, lid state (with ACPI fallback), `PrepareForSleep` resume grace window (absorbing transient post-resume battery absences), `handle-lid-switch` / `sleep` inhibitors, and media-defer sleep checks.
- **Bluetooth (`bluez.rs`)**: native BlueZ `ObjectManager` inspection plus a **scoped, non-default `Agent1`** strictly bound to the target device chosen in `sigv-settings`.
- **Media (`MPRIS2`)**: multi-player tracking, album-art decoding (`art.rs`: `file://`, inline base64 data URIs, embedded FLAC/ID3v2 covers), and frozen-position stall detection.
- **Tray & Notifications**: `org.kde.StatusNotifierWatcher` + `com.canonical.dbusmenu` (`sni.rs`, `dbusmenu.rs`) and `org.freedesktop.Notifications` (`notifications.rs`).
- **Hardware Isolation (`isolation.rs`)**: when `SIGV_ISOLATED=1` is set, host hardware domains default to read-only/blocked unless explicitly allowlisted via `SIGV_HARDWARE_DOMAINS`.

---

## 5. Launcher & On-Demand Files Search (`launcher.rs`, `files.rs`)

- **Apps (`/`)**: parses `.desktop` files following the Freedesktop locale specification (`LC_ALL` → `LC_MESSAGES` → `LANG`), supports up to 4 pinned quick-launch slots, running-window badges (`WS XX · RUNNING`), and secondary `Ctrl+Enter` jump-to-window actions.
- **Commands (`>`)**: fuzzy-searchable actions covering SIGV self-update, `sigv doctor`, desktop tools, surface toggles, and Niri IPC window/workspace/monitor commands. Terminal commands respect `$TERMINAL` and detach via `systemd-run --user --scope` when `INVOCATION_ID` is set.
- **Calculator (`=`)**: safe recursive arithmetic evaluator with `HEX`/`BIN` readouts and `wl-copy` clipboard output.
- **Files (`~`)**:
  - **Non-recursive 1-level browsing**: explicit paths without `/...` (e.g. `/mnt/`, `/mnt/dat`, `~/.con`) list and filter immediate children using `DirEntry::file_type()` (`lstat`, never following child symlinks), with Fish-style inline ghost completion accepted via `→` or `Ctrl+Enter`.
  - **Recursive on-demand search**: plain queries search `$HOME`; `/path/...term` and `~/path/...term` scope to an explicit root. Walks run breadth-first (**BFS**) on a cancellable background thread (`MAX_FILE_INDEX_ENTRIES = 250_000`), stay within a single filesystem mount (`dev()` check), skip build/trash/Unity cache directories, and drop the `Arc<FileIndex>` immediately when closing the launcher or leaving Files mode.
  - **Zero-stutter matching**: boundary/camelCase-aware strict fuzzy scoring with reusable zero-allocation scratch buffers; indexes over `10,000` entries run on a cancellable background `FileQueryHandle` worker so UI keystrokes stay `< 0.1ms` without list flicker.

---

## 6. Ecosystem Theme Bridge & Helpers

- **`ecosystem_bridge.rs`**: whenever wallpaper, chroma scheme, or Dark/Light polarity changes, `sigv-daemon` atomically updates (via write-if-changed temp rename):
  - `~/.config/niri/sigv-theme.kdl` (live Niri focus-ring and border colors)
  - `~/.config/gtk-3.0/sigv-colors.css`, `~/.config/gtk-4.0/sigv-colors.css`, and GNOME/GTK portal `color-scheme` / `accent-color` (skipped under `SIGV_ISOLATED=1`)
  - `~/.config/qt6ct/colors/sigv.conf` & `qt6ct.conf`
  - `~/.config/wofi/sigv-style.css` & `sigv-config`
  - `~/.config/sigv/palette.env` (for `slurp` borders and user scripts)
  - `~/.config/sigv/starship.toml` (live OKLCH `[palettes.sigv]` Starship prompt using terminal-adaptive `bold`/`dimmed` text)
- **Python Helpers (`helpers/` + `supervisor.rs`)**: isolated `uv` virtualenv (`helpers/.venv`) communicating over `$SIGV_RUNTIME_DIR/widgets.sock` with newline-delimited JSON (`register`, `data`, `heartbeat`, `visibility`, `action`, `shutdown`). Helpers receive `visibility` occlusion updates so hidden widgets stay asleep, and the supervisor enforces exponential backoff with circuit-breaking.

---

## 7. Packaging, Self-Update & Testing

- **Single-Instance Locking**: `sigv-daemon` acquires an advisory `flock` on `$SIGV_RUNTIME_DIR/daemon.lock` (`O_CLOEXEC` file descriptor held for process lifetime). Restart scripts (`install.sh`, `dev/refresh-shell.sh`, `dev/reload-daemon.sh`) wait for `daemon.lock` release before spawning replacements and handle active `sigv-daemon.service` systemd user units.
- **Fail-Closed Integrity**: `install.sh`, `update.sh`, and `bootstrap-arch-vm.sh` require verified `sha256sums.txt` (or explicit `--sha256`), write `install-manifest.tsv` atomically before restarting, replace executing scripts via atomic rename, and keep `sigv update` completely `sudo`-free.
- **Verification**: GitHub Actions CI (`.github/workflows/ci.yml`) runs `bash -n` across all shell scripts, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and the full workspace test suite under an isolated `dbus-run-session` (including headless PNG render snapshots and end-to-end BlueZ/Notification D-Bus tests).
