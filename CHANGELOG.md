# Changelog

All notable changes to SIGV are documented here. This project follows
[Semantic Versioning](https://semver.org/).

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
