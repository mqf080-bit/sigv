# Changelog

All notable changes to SIGV are documented here. This project follows
[Semantic Versioning](https://semver.org/).

## [0.1.12] - 2026-12-19

### Added

- **Portal ScreenCast diagnostics (`sigv doctor`)**: checks `org.freedesktop.portal.ScreenCast`
  `AvailableSourceTypes` when `org.freedesktop.portal.Desktop` is active and flags misrouted
  portal configurations with an actionable remediation hint.
- **Configurable OSD step (`--step`)**: `sigv osd vol-up`, `vol-down`, `bri-up`, and `bri-down`
  now accept an optional `--step <1..=50>` flag for custom keybind increments.

### Changed

- **5% default OSD volume & brightness step**: changed `sigv osd vol-up` / `vol-down` /
  `bri-up` / `bri-down` default increment from `10%` to `5%` for finer hardware-key control.

### Fixed

- **OBS / PipeWire ScreenCast under Niri (`niri-portals.conf`)**: routed `default=gnome;gtk`,
  `org.freedesktop.impl.portal.ScreenCast=gnome`, and `Screenshot=gnome` in both
  `contrib/niri/niri-portals.conf` and the non-KDE fallback in `contrib/install/install.sh` (while
  preserving Dolphin `FileChooser`/`OpenURI` on KDE hosts and GTK `Access`/`Notification`/`Settings`
  for SIGV theme sync), and automatically restarted `xdg-desktop-portal.service` after writing the
  portal config during session installs.

## [0.1.11] - 2026-12-18

### Added

- **Full multi-monitor Wayland shell support**: `sigv-daemon` and `sigv-render` now bind independent
  per-output `sigv-wallpaper`, blurred `sigv-backdrop`, and `sigv-bar` layer surfaces to every
  connected `wl_output` (with hotplug/unplug lifecycle and single-decode multi-resolution wallpaper
  rasterization). Clicking a trigger on a secondary monitor's bar opens its popover on that monitor;
  each bar scopes its W4 Vernier workspace strip and active window title to its own output (with
  vivid vs. dimmed blade contrast for focused vs. unfocused monitors) and routes workspace clicks/scrolls
  via Niri global workspace IDs.
- **Interactive 2D multi-monitor Blueprint Topology & Primary rules (`sigv-settings`)**:
  proportional real-coordinate drag-and-drop monitor arrangement with magnetic edge snapping, live
  alignment guides, automatic zero-gap/zero-overlap settle, quick `LEFT` / `ABOVE` / `RIGHT` / `BELOW`
  placement beneath the canvas, and an explicit `Primary Display` control (`focus-at-startup`, `(0,0)`
  anchor, and SIGV widgets / lock prompt host).
- **Custom Niri `modeline` preservation**: `sigv-settings` detects custom `modeline ...` directives
  in `~/.config/niri/config.kdl`, exposes them as selectable `·ML` mode chips, and writes them
  verbatim into the managed `sigv-outputs` block instead of overwriting them with non-EDID `mode`
  entries.

### Changed

- **HiDPI album cover rendering**: preserved native square album cover resolution up to `776px`
  without premature `388px` downscaling (Lanczos3 only when exceeding `776px`) and switched
  `sigv-render` image upscaling from `Triangle` to `CatmullRom`.
- **Matte Dashboard translucent veil**: `sigv-dashboard` now uses the calm translucent desktop veil
  in Matte mode (keeping the 5 Swiss-grid cards 100% opaque Matte with blur disabled) so the
  desktop remains visible behind the layout.

### Fixed

- **Session-lock primary prompt on lid-close suspend/resume**: `ext-session-lock-v1` now rebalances
  the primary clock & password surface back to the preferred primary output when `eDP-1` reconnects
  after opening the laptop lid, and clicking any secondary lock surface immediately promotes it to
  primary as a safety fallback.
- **Dashboard multi-output workspace scoping**: `sigv-dashboard` now filters its workspace cards to
  the focused output instead of mixing duplicate indices across monitors.

## [0.1.10] - 2026-12-17

### Changed

- **Battery lid policy on AC unplug while closed**: unplugging AC power while the laptop lid is
  already closed (e.g. `lid_action_ac = "lock-screen-off"` or `"ignore"`, `lid_action_battery =
  "suspend"`) now immediately evaluates `lid_action_battery` via UPower `OnBattery` state
  transitions—honoring `Wait for media to finish before sleep` (`defer_sleep_while_media`),
  `Keep Awake` (`inhibit_idle_lock`), and re-plug cancellation without spurious suspend on daemon
  startup.
- **Repository agent guide**: added `AGENTS.md` documenting workspace layout, non-negotiable
  invariants, architecture pitfalls, and verification commands.

### Fixed

- **Dashboard media CJK overflow**: replaced char-count truncation in `sigv-dashboard` with
  display-width-aware pixel truncation (`truncate_to_px`) and explicit `min_w(0.0)` / `max_w` /
  `clip()` flex constraints on the media stage (plus agenda rows and workspace cards), preventing
  long Chinese/CJK media titles from expanding past the card border and pushing `PREV` / `PAUSE` /
  `NEXT` transport controls off-screen.

## [0.1.9] - 2026-12-15

### Added

- **Live OKLCH Starship prompt integration**: `sigv-daemon` now generates a live theme-synced
  Starship config at `~/.config/sigv/starship.toml` using `[palettes.sigv]` and terminal-adaptive
  styles (`bold`/`dimmed`), alongside a static fallback at `contrib/starship/sigv.toml` and
  non-destructive `fish` auto-activation in `install.sh` (only active when `STARSHIP_CONFIG` is
  unset and `~/.config/starship.toml` does not exist).
- **GitHub Actions CI & GitHub Pages showcase**: automated shell syntax checks, `cargo clippy
  --workspace --all-targets --locked -- -D warnings`, and isolated `dbus-run-session` test runs
  on `ubuntu-latest`, plus an interactive SIGV-styled showcase site at
  `https://mqf080-bit.github.io/sigv/` with a 5-surface live gallery, `CONTRIBUTING.md`,
  `SECURITY.md`, and an updated English `docs/ARCHITECTURE.md`.

### Changed

- **Freedesktop locale-aware Launcher indexing**: removed hardcoded Chinese keywords from the
  Commands palette and replaced hardcoded `Name[zh_CN]` parsing with standard Freedesktop
  `LC_ALL` → `LC_MESSAGES` → `LANG` `.desktop` locale resolution.
- **Zero Cargo warnings workspace-wide**: wired `authors.workspace = true` and
  `repository.workspace = true` across all 9 crates.
- **Documentation hygiene**: archived completed historical milestone notes under `docs/archive/`
  and bundled active docs and gallery captures in release tarballs.

### Fixed

- **Installer & daemon restart hardening**:
  - `install.sh` now performs blocking `systemctl --user restart` outside `INVOCATION_ID` (and
    `--no-block` with immediate return inside `INVOCATION_ID`), checks `daemon.lock` even when
    `sigv ping` fails, adds a `SIGTERM` fallback, unlinks stale `cli.sock`, and passes
    `--runtime-dir`.
  - `bootstrap-arch-vm.sh` enforces fail-closed `sha256sums.txt` verification with `curl`
    timeouts and strict `"browser_download_url"` filtering.
  - `uninstall.sh` disables/stops `sigv-daemon.service` cleanly and passes `--runtime-dir`;
    `dev/reload-daemon.sh` waits on `daemon.lock` via `flock`.
- **Settings Displays scroll estimate**: accounted for single-mode displays (`!available_modes.is_empty()`)
  in `estimated_content_height()` and made the `night_light` scroll assertions resilient to
  fallback system font metrics on headless Linux/CI runners.

## [0.1.8] - 2026-12-14

### Added

- **Non-recursive 1-level directory browsing & Fish-style inline autocomplete in Launcher Files**:
  typing an explicit path without `/...` (such as `/mnt/`, `/mnt/dat`, or `~/.con`) lists and
  filters immediate children one level deep instead of showing `PATH NOT FOUND`. Prefix matches
  preview the remaining suffix in muted ghost text after the caret; pressing `→` (at the end of
  input) or `Ctrl+Enter` accepts the selected completion (drilling into directories with a
  trailing `/` or completing full file paths while correcting letter casing). `Tab` remains
  strictly mode-switching.
- **`Toggle Last Workspace` command** (`FocusWorkspacePrevious`) in the Commands palette,
  alongside `sigv --version` support in `sigv-cli`.

### Changed

- **Cleaner, non-blocking recursive Files search**:
  - Switched directory traversal from DFS to BFS so shallow paths across large multi-project
    volumes are always indexed before deep trees can reach the 250,000-entry cap, and added
    Unity generated cache subpaths (`Library/{ScriptAssemblies,PackageCache,Artifacts,Bee,ShaderCache}`)
    to the skip list.
  - Tightened fuzzy matching to require word/camelCase boundaries or tight boundary-anchored
    abbreviations (<= 2 skipped chars), eliminating scattered mid-word noise across large code
    and engine trees.
  - Offloaded matching over large (`> 10,000` entries) `Arc<FileIndex>` trees onto a
    cancellable, zero-allocation background worker so typing stays `< 0.1ms` on the Wayland UI
    thread without flickering, and made UI file-entry construction strictly symlink-safe
    (zero-syscall on ranked hits, `lstat` on direct/top-level entries).
  - Scoped dot-file queries (e.g. `~/project/.../.env`) auto-enable hidden scanning, and
    backspacing `.` reuses the already-built hidden superset index without re-scanning.

### Fixed

- **Self-update & installer hardening (`install.sh` / `update.sh` / `refresh-shell.sh`)**:
  - `write_manifest` now runs before `restart_if_requested`; restarts detect active
    `sigv-daemon.service` systemd user units, reload `sigv-idle`, guard missing
    `WAYLAND_DISPLAY` and `~/.cache`, and Launcher-spawned update terminals detach into a
    transient `systemd-run --user --scope` unit when running under `INVOCATION_ID`.
  - Deferred `sudo` check into `run_root()` so `sigv update` / `--check` / `--no-deps` truly
    work without `sudo`; `--dry-run` no longer downloads/extracts release tarballs; added
    `curl` connect/max timeouts, query-string stripping on release URLs, `sigv --version`
    fallback when manifest is absent, and `--check --force` conflict rejection.
  - `dev/refresh-shell.sh` now installs `share/sigv/scripts/{install,update}.sh`, waits on
    `daemon.lock` via `flock`, and polls `sigv ping` instead of breaking on stale `cli.sock`.
- **Files & Commands fixes**: fixed `.local/share/Trash` lowercase skip mismatch; treated
  `~/dir/.../` as `RootOnly`; kept bare `~` and `>`/`=` filenames intact on the explicit Files
  tab; fixed `Focus Previous Workspace` (`Mod+Page_Up`) to send `FocusWorkspaceUp`, corrected
  `Cycle Desktop Widget Style` keycap (`Mod+Shift+W`), surfaced Niri IPC errors via toast,
  forwarded `--runtime-dir`/`--config-dir`, respected `$TERMINAL`, and blocked host
  self-updates inside `SIGV_ISOLATED=1`.

## [0.1.7] - 2026-12-14

### Added

- **On-demand Files search in the launcher**: `Mod+Space` → Files now searches
  `$HOME` recursively by filename and relative path. `/path/...term` and
  `~/path/...term` recurse under an explicit directory, a complete existing path opens
  directly, `Ctrl+H` toggles dot-directories, and a leading `.` enables hidden search
  for that query. Scans are debounced, cancellable, memory-only, and scoped to an open
  Files session—there is no daemon-startup scan, periodic timer, filesystem watcher, or
  persistent index.
- **Expanded launcher Commands palette**: fuzzy matching with keyword aliases and
  built-in entries for SIGV update/check, `sigv doctor`, clipboard/emoji/color/screenshot
  tools, SIGV panel toggles, and Niri window, workspace, and monitor actions.
- **First-class self-update**: `sigv update` downloads the latest GitHub release,
  verifies `sha256sums.txt`, installs the payload, and restarts the daemon; `--check`,
  `--force`, and `--no-restart` are available. Release bundles install their
  `install.sh`/`update.sh` under `$PREFIX/share/sigv/scripts`, and `update.sh --latest`
  resolves the latest release even when a local bundle is present.

### Changed

- `install.sh --update` keeps the prefix recorded in the install manifest when
  `--prefix` was not passed explicitly.
- A GitHub-latest update exits without reinstalling when the installed release already
  matches (or is newer than) the latest version; pass `--force` to reinstall.

## [0.1.6] - 2026-12-14

### Fixed

- `install.sh` / `update.sh --restart` no longer races the old daemon's shutdown: it waits
  for `daemon.lock` to be released before starting the replacement, starts the daemon when
  it was stopped, and verifies `sigv ping` before reporting success. This fixes the
  `another sigv-daemon instance already holds ...` failure that could leave the session
  without a daemon after updating.

## [0.1.5] - 2026-12-14

Security hardening follow-up to v0.1.4.

### Security

- The BlueZ `Agent1` implementation now rejects agent requests for any device other than the
  one selected in the settings window, and no longer claims the system-wide default agent.
  Unrelated (including remotely initiated) pairing prompts can no longer appear under the
  target keyboard's name.
- The lock screen calls `unix_chkpwd` with `nonull`, so empty-password accounts cannot
  authenticate at the helper boundary.
- The Wi-Fi fallback `passwd-file` now requires a private `XDG_RUNTIME_DIR` and never falls
  back to `/tmp`.

### Verified

- Native `Agent1` pairing with a scoped (non-default) agent on BlueZ 5.88: HP 350/355 Series
  Keyboard ended `Paired: yes · Trusted: yes · Connected: yes`.

## [0.1.4] - 2026-12-13

Major reliability, Zero-Idle, native D-Bus, and daily-driver polish release (Waves 1–3 audit remediation + live AMD Radeon 780M verification).

### Added

- **Dashboard battery ETA (`Super+A`)**: `SYSTEM TELEMETRY` now reads `TimeToEmpty` and `TimeToFull` from UPower (`DisplayDevice`) and displays estimated time remaining (`4h 12m left`), charge ETA (`45m to full`), `Plugged in` (AC/charge cap), or `Estimating…` with low-battery warning accent (`<= 20%`).
- **Dynamic battery & bar status icons**: `sigv-bar` (horizontal and vertical) and `sigv-control` now draw pure-quad dynamic battery fill (`0..=100%`), charging accent, low-battery alert, muted volume icon, and accurate `AC` / `Wired LAN` dashboard labels.
- **Native `zbus` BlueZ management & `org.bluez.Agent1`**: replaced O(N) `bluetoothctl` subprocesses and `stdbuf` stdout scraping with single-RPC `ObjectManager.GetManagedObjects()`, native `Adapter1`/`Device1` D-Bus controls, BLE GAP `Appearance` / `Icon` device-kind classification (e.g. BLE mice labeled `MOUSE`), and an in-process `org.bluez.Agent1` D-Bus pairing agent.
- **Live `sigv-idle` hot-reload**: `sigv-idle` now runs as a Zero-Idle `flock` + `SIGUSR1` (`--reload` / `--restart`) supervisor automatically reloaded by `sigv-daemon` whenever `~/.config/sigv/power.toml` idle settings change.
- **Freedesktop Notifications spec signals**: `org.freedesktop.Notifications` now emits `ActionInvoked(id, action_key)` and `NotificationClosed(id, reason)` (`Expired`, `DismissedByUser`, `ClosedByCall`, `Undefined`) and renders up to two action buttons per notification card.
- **Bidirectional Control Center ↔ Settings live sync**: toggling Wi-Fi, Bluetooth, Power Profile, Night Light, or Keep Awake in either `sigv-control` or `sigv-settings` now updates the other immediately via `CliRequest::RefreshHardware`, `ConfigWatcher`, and `__sync_hw:<domain>`.
- **Live MPRIS2 lyrics in `lyrics_widget.py`**: queries real MPRIS2 playback (`playerctl`), local `.lrc` files, and cached `lrclib.net` synced lyrics while staying Zero-Idle when hidden or occluded.

### Fixed

- **D-Bus RPC self-deadlock under BLE/Wi-Fi signal bursts**: separated RPC-only `zbus` connections (zero `MessageStream` attached) from dedicated always-draining signal-only connections in `sigv-sys/src/bus.rs`, filtering high-frequency BlueZ RSSI/ManufacturerData and NetworkManager AccessPoint beacons so Control Center toggles never stall or time out.
- **Suspend/resume battery loss (`N/A`) & lid sleep policy**: properly distinguishes `PrepareForSleep(true)` vs resume `(false)` with bounded post-resume reconciles, preserves battery state across transient UPower errors, reads kernel `/proc/acpi/button/lid/*/state` with `login1`/`UPower` fallback, holds a `logind` `sleep` `delay` inhibitor FD until the first lock frame commits, and probes live audio/position so media-deferred sleep never hangs on paused/stalled tabs.
- **Idle dim jump at 1% brightness**: `sigv-idle` now tracks an active dim marker and never runs `brightnessctl --restore` when dim was skipped (e.g., at 1% brightness or under Keep Awake) or overridden manually.
- **MPRIS2 media sync & missing-position guard**: fixed browser MPRIS desync, added `MediaSnapshot.position_missing` and zero-position stall detection with a 4s client interpolation cap so `sigv-media` never walks forward on its own when a player omits or stalls `Position`.
- **Settings VRR persistence & security**: auto-saves `config.kdl` on VRR/mode/transform/position edits, preserves `on-demand` VRR across reloads, validates sysfs battery charge-threshold paths against traversal with bounded `pkexec tee`, eliminates plaintext Wi-Fi PSKs from `nmcli` argv (D-Bus `AddAndActivateConnection` + ephemeral `0600` `passwd-file` fallback), and fixes KDL comment/string/slashdash scanning.
- **Lock-screen, renderer, and Zero-Idle hardening**: fixed `SessionLockHandler::finished` Wayland `invalid_unlock`, gated dev password behind `#[cfg(debug_assertions)]`, zeroized passphrases, bounded `unix_chkpwd` timeouts, decoupled 1Hz telemetry from `sigv-bar` repaints, reused a persistent GPU instance buffer, moved full-screen lock wallpaper out of the glyph atlas, acquired `zwlr_gamma_control_v1` lazily, recreated `bar_layer` on monitor unplug, and replaced launcher `sh -c` with a Freedesktop `Exec=` tokenizer.
- **Installer, NiriMod, and Python helpers**: preserved existing manifest entries on `install.sh --update`, enforced checksum verification, selected `qt6ct` on non-KDE hosts, fixed `uninstall.sh` stop ordering and `--remove-deps`, upgraded `sigv-bt-keyboard` for BLE HID UUID `00001812` + concurrent retries, synced atomic-rename saves in `sigv-nirimod`, fixed `install-nirimod.sh --prefix`, and hardened `sigv_helper.py`, `weather_openmeteo.py`, and `agenda_local.py` (`VALARM` nesting, `zoneinfo` `TZID`, old `RRULE` fast-forward, bounded `file://`, off-reader network I/O).

### Verified

- Confirmed live Zero-Idle on AMD Radeon 780M (`amdgpu_top v0.11.5`, Niri 26.04): `sigv-daemon` at `CPU 0% | GFX 0% | COMP 0% | DMA 0% | VCNU 0%` (`27 MiB` VRAM), global `GFX 0%` (`685 mW`, `800 MHz` floor).

## [0.1.3] - 2026-12-11

Bluetooth follow-up to the v0.1.2 hotfix: readable discovery and keyboard pairing prompts.

### Added

- Bluetooth keyboard pairing now drives an interactive BlueZ agent instead of a one-shot
  `bluetoothctl pair`. The settings page shows a passkey panel for DisplayPasskey
  (type the code on the keyboard), ConfirmPasskey, PIN/passkey entry, and service
  authorization, with cancel, a 180 s timeout, and automatic trust/connect on success.
- Discovery rows carry a device type (keyboard, mouse, headset, TV, scale, ...) derived
  from the advertised name or Class of Device.

### Fixed

- Devices whose BlueZ name is just a MAC alias are hidden behind `SHOW UNNAMED (N)`
  instead of filling the list with address rows; connected and paired devices sort first.
- The device list is capped at `TOP 10` with an explicit `SHOW ALL (N)` toggle instead of
  silently truncating, and the section tag reports `N DEVICES · M NAMED`.
- `trust` is applied after the interactive pairing session exits, so a freshly paired
  keyboard is actually trusted for the `sigv-bt-keyboard` reconnect path.

## [0.1.2] - 2026-12-11

Hotfix release for the Settings Bluetooth freeze when BlueZ is unreachable.

### Fixed

- The Settings Bluetooth page no longer freezes when `org.bluez` cannot be reached.
  `bluetoothctl`/`pactl` probes now run with a hard deadline (4 s for BlueZ queries,
  15 s for generic CLI queries) and Bluetooth hydration/scan/actions run on worker
  threads instead of the Wayland UI thread.
- The Bluetooth page shows `BLUEZ · DAEMON DOWN` with the
  `sudo systemctl enable --now bluetooth` hint when `bluetoothctl` cannot reach the
  daemon, instead of silently pretending the adapter is powered off.
- `sigv-bt-keyboard` bounds every `bluetoothctl` call, so session startup cannot stall
  when the BlueZ daemon is stopped or its D-Bus activation alias is missing.

## [0.1.1] - 2026-12-10

Patch release for GTK4 accents, Fcitx5/Rime setup, and documentation.

### Fixed

- GTK4/libadwaita applications now receive SIGV's exact accent through
  `--accent-bg-color` / `--accent-color` custom properties, not only GTK3's
  `@define-color` names.
- If `~/.config/gtk-4.0/gtk.css` is a symlink to the selected theme, SIGV wraps it
  with a theme import plus `sigv-colors.css`, so the accent survives `nwg-look`
  changing the link.
- Clarified the `nwg-look` scope: icons/fonts affect restarted GTK applications;
  Niri reads `XCURSOR_THEME`/`XCURSOR_SIZE` for the compositor cursor.

### Added

- `fcitx5-im`, `fcitx5-rime`, `fcitx5-gtk`, and `fcitx5-qt` in the session installer.
- Fcitx5 `spawn-at-startup` for fresh Niri configs and existing configs updated with
  `--with-session`.
- [Getting Started](docs/GETTING_STARTED.md), [Keybindings](docs/KEYBINDINGS.md),
  and [Fcitx5 + Rime + 雾凇拼音](docs/INPUT_METHOD.md) guides, plus a SIGV desktop
  screenshot in the README.

### Changed

- `install.sh --with-session` now documents and installs the Rime input path, not
  only the Fcitx5 base.

## [0.1.0] - 2026-12-09

First formal Arch Linux + Niri release.

### Desktop session

- Niri 26.04 layer-shell desktop: bar, launcher, dashboard, control center,
  inbox, media, OSD, notifications, lock screen, and Settings.
- SIGV session defaults: full Niri keymap, Dolphin, Polkit agent, Breeze/icons,
  fonts, portals, PipeWire, Fcitx5, clipboard history, Bluetooth keyboard rescue,
  and XWayland fallback.
- `fish` + `starship` for new kitty terminals without changing the login shell.

### Power, lock, and network

- Idle dim/lock policy owned by `sigv-idle`; lock-screen suspend timer owned by
  `sigv-daemon`.
- Lid policy: `suspend`, `lock-screen-off`, and `ignore` (screen off only).
- Keep Awake inhibitor and media-deferred battery sleep.
- Suspend/resume D-Bus refresh for battery and lid state.
- Captive Wi-Fi portal detection opens the NetworkManager connectivity-check URI.

### Installer

- `install.sh`, `update.sh`, `uninstall.sh`, and `bootstrap-arch-vm.sh` for
  downloaded release binaries; no Rust toolchain required on the target.
- Conservative uninstall with manifest and per-file hash checks.
- `--sync-binds` replaces only the Niri `binds {}` block, preserving outputs,
  input, layout, and rules.
- Optional `--with-nirimod` installs NiriMod 0.5.0 user-local from a pinned
  upstream commit with the SIGV staging wrapper.

### Known limitations

- Release assets target x86_64 Arch Linux with Niri 26.04.
- NiriMod is optional and needs network access to fetch its pinned source and
  Python environment.
- The `VMtest` GitHub release remains a pre-release snapshot; `v0.1.1` is the
  supported formal release.
