# Changelog

All notable changes to SIGV are documented here. This project follows
[Semantic Versioning](https://semver.org/).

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
- The `VMtest` GitHub release remains a pre-release snapshot; `v0.1.0` is the
  supported formal release.
