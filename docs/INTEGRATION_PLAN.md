# SIGV v2.0 — System Integration Plan (S0–S4)

> **Baseline**: v2.0 Visual & Surface Phases **0–4** are complete on `main` (`ba02177`: floating `sigv-bar` Form A/B, `sigv-launcher v2`, `sigv-dashboard`, square `sigv-media`, corner-staggered `sigv-widget-*` with `SOLAR`/`NIGHT` diurnal rail, Two-Stage `sigv-lock`, native `sigv-settings v2`, non-blocking Vulkan presentation; 121/121 unit tests + 8/8 sandbox harness passing).
>
> **Goal of System Integration**: Connect every SIGV surface and control to live Linux / Wayland / Niri 26.04 backends so SIGV runs as a complete, rock-solid daily-driver desktop shell — without ever risking the host KDE Plasma session during development.

---

## Locked Architectural Decisions

1. **System Tray (SNI + DBusMenu)**:
   - Replace the single coarse tray button on `sigv-bar` with **individual clickable SNI icons** (pinned/active icons directly on the bar + overflow `^ N` drawer) supporting left-click `Activate`, middle-click `SecondaryActivate`, and right-click `0px` SIGV `com.canonical.dbusmenu` popup menus.
   - `sigv-sys` hosts a built-in `org.kde.StatusNotifierWatcher` service on the session D-Bus **only when no watcher is already present** (so standalone Niri/VM sessions get full native tray hosting, while nested testing under host KDE never hijacks KDE's tray).
2. **Calendar & Agenda (Read-Only Cloud `.ics`)**:
   - The user manages schedules on mobile cloud services, not via a desktop calendar editor.
   - Do **not** build a calendar editor or require heavy desktop PIM suites. Instead, support optional **read-only cloud `.ics` subscription URLs** (iCloud / Google / Nextcloud / CalDAV read-only) configured in `sigv-settings`, parsed via `icalendar` + `recurring-ical-events` in `helpers/agenda_local.py`, cached locally, and rendered cleanly when configured (clean empty state when unconfigured).
3. **Desktop Widgets (Hybrid Option A: Native SIGV + `SIGV ↔ eww` Bridge)**:
   - Keep SIGV's 3 signature built-in corner-staggered widgets (`sigv-widget-clock`, `sigv-widget-agenda`, `sigv-widget-media`) as optional toggleable native surfaces.
   - Add a first-class **`SIGV ↔ eww` bridge** so users can author custom widgets in 20 lines of `.yuck`/`.scss` with instant hot-reload:
     - `sigv-daemon` atomically writes `~/.config/eww/sigv-tokens.scss` whenever wallpaper, polarity, or Chroma scheme changes (100% synced OKLCH tokens + `0px` radius).
     - `sigv-daemon` syncs workspace occlusion auto-sleep / Dashboard / Lock state to managed `eww` windows.
     - `sigv-settings -> Widgets` manages `eww` window toggles and ships a `0px` SIGV starter template.
4. **Isolation-First Testing**:
   - Establish granular hardware isolation (`SIGV_LIVE_DOMAINS`) and a dedicated Arch + Niri **KVM/QEMU test VM** (volumes under `/mnt/unity/VMs/`) before mutating real networking, Bluetooth, or power settings.

---

## Ordered Milestones (S0 → S4)

### S0 — Isolation Foundation & VM Testbed
- **Granular Live-Hardware Passthrough (`SIGV_LIVE_DOMAINS`)**:
  - Keep `./dev/run-nested-niri.sh` fully isolated by default (`SIGV_ISOLATED=1`, private `dbus-run-session`, `/tmp/sigv-dev-*` `XDG_CONFIG_HOME`).
  - Add `--live-sys` and domain-scoped flags (`--live=audio,media,tray,net,bt,power`) so nested Niri can selectively connect to real host PipeWire / MPRIS2 / etc. while keeping unapproved hardware domains (e.g. Wi-Fi, Bluetooth, power) strictly mocked and keeping `XDG_CONFIG_HOME` isolated from host KDE.
  - Add isolation assertions to `dev/verify_harness.py` proving blocked domains produce zero host side effects.
- **VM Deployment Workflow (`dev/vm-sync.sh`)**:
  - One-command sync of release binaries (`sigv-daemon`, `sigv`, `sigv-settings`), `helpers/`, and a ready-to-use Niri `config.kdl` into the KVM/QEMU test VM (via SSH or `virtiofs`).

### S1 — Real System Tray (SNI) + Editable Control Center + Real Media Control
- **Real SNI Tray (`sigv-sys` + `bar.rs` + `tray.rs`)**:
  - Built-in `org.kde.StatusNotifierWatcher` host (auto-yields if another watcher already owns the bus name).
  - Full SNI item hydration: `Id`, `Title`, `Status`, `IconName` (via `DesktopIconCache`), `IconPixmap` (ARGB32 → RGBA8 atlas upload), `ToolTip`, `Menu` (`com.canonical.dbusmenu`).
  - Per-icon clickable buttons directly on `sigv-bar` + overflow `^ N` strip + `0px` SIGV right-click context menu overlay.
- **Real Media Control (`sigv-sys` + `media.rs` + `bar.rs` + `dashboard.rs`)**:
  - MPRIS2 real seek (`SetPosition`), `Shuffle` and `LoopStatus` toggles, multi-player enumeration & switching, and live playback position sync.
- **Real & Editable Control Center (`sigv-sys` + `sigv-config` + `control.rs` + `sigv-settings`)**:
  - Backlight control via **`org.freedesktop.login1.Session.SetBrightness`** over System D-Bus (works without `brightnessctl` or `sudo`, with `brightnessctl` fallback).
  - Real NetworkManager active SSID / connection readout (removing the static `"SIGV-5G · 866M"` placeholder).
  - Real `powerprofilesctl` binding (`power-saver` / `balanced` / `performance`) and confirmation guard on Reboot/Poweroff actions.
  - Editable Control Center slots in `controls.toml` (`hero_tiles`, `quick_tiles`) with live add/remove/reorder UI in `sigv-settings`.

### S2 — Full `sigv-settings v2` Real System Backends
- **Network**: `nmcli` Wi-Fi scan, signal/security list, passphrase connect dialog, disconnect/forget, Ethernet status, VPN / Tailscale connection list & toggle.
- **Bluetooth**: `org.bluez` / `bluetoothctl` adapter discovery, paired & nearby device list, Pair / Trust / Connect / Disconnect / Remove, PipeWire A2DP codec switching (`pactl set-card-profile`).
- **Audio**: PipeWire default output sink & input source enumeration/selection (`wpctl` / `pactl`), mic volume & mute, overdrive threshold.
- **Motion Editor**: Interactive Cubic-Bezier control point editor (strict zero-overshoot `y1, y2 in [0.0, 1.0]`), duration & shift sliders, and one-click live motion preview.
- **Power & Thermal**: `powerprofilesctl`, battery 80% charge-limit threshold (`/sys/class/power_supply/BAT*/charge_control_end_threshold` when supported), idle timeout & `logind PrepareForSleep` auto-lock config.
- **Input & IME**: Niri `input {}` KDL synchronization + live `fcitx5-remote` IM state/switching + one-click `fcitx5-configtool`.
- **Default Apps**: Real `xdg-mime` query & assignment for Browser, File Manager, Terminal, Editor, Image, Video, and PDF handlers (auto-discovering installed `.desktop` entries).

### S3 — Read-Only Cloud Calendar & `SIGV ↔ eww` Hybrid Widgets (Option A)
- **Cloud `.ics` Agenda**: Extend `helpers/agenda_local.py` with optional read-only `.ics` URL subscription + `icalendar` / `recurring-ical-events` RRULE expansion + disk cache + `sigv-settings` configuration.
- **`SIGV ↔ eww` Bridge**:
  - Atomic `~/.config/eww/sigv-tokens.scss` generation on every wallpaper / polarity / scheme update.
  - Optional occlusion auto-sleep / Dashboard / Lock synchronization for managed `eww` windows.
  - `sigv-settings -> Widgets` controls for toggling native widgets and managed `eww` windows + starter `0px` `.yuck`/`.scss` template under `contrib/eww/`.

### S4 — Native Niri Session Packaging & Verification
> **Started 2026-12-08:** active checklist in `docs/S4.md`. First slice: `sigv doctor` +
> KDL include-order guard + systemd asset.
- `systemd --user` units (`sigv-daemon.service`, `sigv-idle-lock.service` or built-in `ext-idle-notify-v1` + `logind PrepareForSleep` hook).
- `sigv doctor` diagnostic CLI verifying Wayland protocols (`ext-background-effect-v1`, `ext-session-lock-v1`, `wp_fractional_scale_v1`), D-Bus services, fonts, and Niri KDL rules.
- Production `~/.config/niri/config.kdl` integration snippet, install script / Arch `PKGBUILD`, and real Niri session Zero-Idle profiling (`powertop` / `intel_gpu_top`).
- **KDL defaults (approved 2026-12-08):** no existing `config.kdl` → ship the full SIGV
  default; existing config → back it up, then idempotently ensure
  `include optional=true "sigv-theme.kdl"` comes after any user/GUI `layout {}` block.
  Later managed `output`/`input` blocks may follow; what matters is that no layout/theme
  section comes after SIGV's include. Never rewrite the user's other lines.
  `sigv-theme.kdl` remains SIGV-owned (colors only; preserve user width/`off`).
- **Preinstall NiriMod (decided 2026-12-08):**
  [`NiriMod`](https://github.com/srinivasr/nirimod) (MIT, GTK4/libadwaita, Python 3.12+)
  is the advanced Niri settings companion. Package it system-wide (wrapper + `.desktop`)
  instead of running its user-local `install.sh`; expose it through the installed desktop
  entry and an optional “Advanced Niri Settings” link. It preserves comments/includes and
  runs `niri validate` before committing a write. Do **not** preinstall `niri-settings`:
  it injects its own focus-ring/border colors and 8px window-rule defaults.
- **Include-order guard:** after any external KDL edit (including NiriMod’s raw editor),
  `sigv doctor` (and an optional session-start check) must verify the
  `sigv-theme.kdl` include is still last and warn/move it back with a backup. Keep
  `sigv-theme.kdl` SIGV-owned even though NiriMod can technically edit it.

---

## Test VM Setup Reference (`/mnt/unity/VMs/`)

Recommended stack (already installed on host: `qemu-system-x86_64`, `libvirt` / `virsh` / `virt-install` / `virt-manager`, `edk2-ovmf`, `swtpm`, `/dev/kvm`):

- **Storage Pool**: `/mnt/unity/VMs/` (`qcow2` disk image `/mnt/unity/VMs/sigv-niri.qcow2`, 40 GB thin-provisioned).
- **VM Hardware Profile**:
  - **Firmware**: UEFI (`OVMF` / `/usr/share/ovmf/x64/OVMF_CODE.4m.fd`)
  - **CPU / RAM**: `host-passthrough`, 4–6 vCPUs, 6–8 GB RAM
  - **GPU (Critical for Niri + `wgpu` Vulkan/GL)**: `virtio` video with **3D acceleration (`accel3d=yes`)** + SPICE OpenGL (`--graphics spice,gl.enable=yes,listen=none`) so Niri and `sigv-daemon` run hardware-accelerated inside the VM (fallback: `lavapipe` / `llvmpipe` works too if 3D GL is toggled off).
  - **Audio**: `ich9` + SPICE/PipeWire audio backend for real PipeWire/MPRIS testing.
  - **Shared Repo Folder**: `virtiofs` sharing `/mnt/d_drive/Programing_learning/Rust/sigv` as tag `sigv-repo` (mount inside guest at `/mnt/sigv` for zero-copy binary testing).
  - **Snapshots**: Take a clean `virsh snapshot-create-as sigv-niri clean-base` right after installing Arch + Niri so broken network/PAM/systemd experiments roll back in 2 seconds.
