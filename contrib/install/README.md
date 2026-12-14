# SIGV install / update / uninstall

These scripts target an Arch Linux user session. They install downloaded release
binaries; they never run `cargo` on the target machine.

## Fresh Arch VM (no WM, no SDDM)

Run from a TTY as the desktop user, not root:

```bash
chmod +x bootstrap-arch-vm.sh
./bootstrap-arch-vm.sh --yes
```

The bootstrap:

1. installs `curl`/`tar` if missing;
2. downloads the latest GitHub release tarball;
3. extracts it;
4. runs `install.sh --with-session --yes`.

`--with-session` installs Niri, SDDM, Dolphin, Polkit, Breeze, fonts/icons,
portals, PipeWire, `swayidle`, clipboard/OSD tools, a terminal, and
`fish` + `starship`. Kitty is configured to start fish, but the **login shell is
not changed**; `$SHELL` stays `/bin/bash`. It also installs Fcitx5 with the Rime
engine and starts Fcitx5 in the Niri session. Rime schema data (for example
雾凇拼音) is user-installed; see
[INPUT_METHOD.md](https://github.com/mqf080-bit/sigv/blob/main/docs/INPUT_METHOD.md). It enables SDDM only when no
other display manager exists, then sets `graphical.target`. Reboot and choose Niri
at SDDM.

For a pinned release:

```bash
./bootstrap-arch-vm.sh \
  --release-url https://github.com/mqf080-bit/sigv/releases/download/<tag>/sigv-<version>-x86_64.tar.gz \
  --sha256 <digest> --yes
```

## Install an extracted release

```bash
tar -xzf sigv-<version>-x86_64.tar.gz
cd sigv-<version>-x86_64
./install.sh --with-session --yes
```

On an x86_64 Arch VM the installer chooses the release bundle next to the script.
If an older `~/.config/niri/config.kdl` exists, the default policy preserves it and
only adds SIGV includes. Use `--fresh-session-config` in a disposable VM or when
you explicitly want the full SIGV session defaults.

It can also fetch the latest release:

```bash
./install.sh --with-session --yes
```

Useful options:

```text
--no-deps          no pacman; install only SIGV files
--bundle PATH      extracted directory or tarball
--release-url URL  explicit release tarball
--sha256 HEX       verify a pinned tarball
--prefix PATH      default ~/.local
--update           update payload and manifest; keep existing configuration
--latest           force the latest GitHub release even beside a local bundle
--check            compare the installed and latest versions; install nothing
--force            reinstall when the installed version already matches latest
--restart          restart sigv-daemon after installing (starts it if stopped)
--with-nirimod     install NiriMod 0.5.0 user-local (GTK4/uv, pinned upstream
                   commit) + SIGV staging wrapper/desktop entry
--fresh-session-config
                   back up and replace an existing ~/.config/niri/config.kdl
--sync-binds       replace only the existing `binds {}` block with the full
                   SIGV/host-reference keymap; keep outputs/input/layout/rules
--dry-run          print the plan without changing anything
```

### NiriMod (optional)

NiriMod is not in the official Arch repositories, so it is **not** installed by
default. The optional mode pins upstream commit
`cacb543eabeb09f5a43a48cc764001294e3903b6` (NiriMod 0.5.0):

```bash
./install.sh --with-session --with-nirimod --yes
```

It installs `gtk4`, `libadwaita`, `python-gobject`, `python-cairo`, `uv`, and
`git`, clones the pinned source to `~/.local/share/nirimod`, creates a
`uv` venv with system GTK bindings, and adds:

- `~/.local/bin/nirimod`
- `~/.local/bin/sigv-nirimod`
- `NiriMod (SIGV)` desktop entry

Use **NiriMod (SIGV)** so focus-ring/border colour edits never write the
daemon-generated `sigv-theme.kdl`. NiriMod itself is third-party user-local
software; uninstalling SIGV removes the SIGV wrapper/desktop entry but leaves
the upstream NiriMod source and launcher in place.

### Repair missing Niri shortcuts after an update

Older SIGV installs could leave a minimal `binds {}` block in place even after the
release gained the full Niri keymap. `update.sh` preserves configuration by default.
To replace only the keybindings and keep the VM's display/input/layout settings:

```bash
./update.sh --sync-binds --restart
```

This backs up `~/.config/niri/config.kdl`, replaces its `binds {}` block with
`contrib/niri/sigv-session.kdl`, validates the result with `niri validate`, and
restores the backup if validation fails. `--fresh-session-config` is still the
option for replacing the whole file.

## KDE already installed

The installer detects `plasma-desktop`/`plasma-workspace` and:

- installs missing packages with `pacman --needed`, never Plasma itself;
- reuses Dolphin, Polkit KDE agent, Breeze, fonts, icons, and portals;
- does not overwrite `kdeglobals`;
- leaves an existing display manager alone.

On a non-KDE machine it deliberately does **not** install
`plasma-integration`/`xdg-desktop-portal-kde` (they pull `plasma-workspace`).
The portal config falls back to `xdg-desktop-portal-gtk`; Dolphin uses the Breeze
style and the generated Breeze Dark `kdeglobals`.

## Update

The installed CLI updates from GitHub Releases and restarts the daemon by default:

```bash
sigv update
sigv update --check       # report installed vs latest, install nothing
sigv update --force       # reinstall the current latest
sigv update --no-restart  # install files, leave the daemon alone
```

`sigv update` downloads the latest asset, verifies `sha256sums.txt`, installs into
the prefix from the install manifest, and keeps `~/.config/sigv` and
`~/.config/niri/config.kdl`. It does not install packages or require sudo.

The installer also copies its scripts to a fixed location, so the same updater can
be invoked directly:

```bash
~/.local/share/sigv/scripts/update.sh --latest --restart
~/.local/share/sigv/scripts/update.sh --check
```

From an extracted release bundle, the offline flow is unchanged:

```bash
cd sigv-<new-version>-x86_64
./update.sh --restart
./update.sh --latest --restart
```

`update.sh` replaces the SIGV payload and manifest. It does not install packages
or rewrite session configuration unless you add `--with-session` or
`--with-nirimod`. Without `--latest` it prefers the bundle next to the script; with
`--latest` it resolves GitHub Releases. Both paths verify checksums, preserve the
installed prefix, and skip a same-version reinstall unless `--force` is passed. The
uninstall manifest always describes the currently installed payload.

## Uninstall

Default is conservative:

```bash
./uninstall.sh
```

It removes SIGV binaries, helpers, generated Niri include files, portal/env
files, systemd/desktop assets, and SIGV marker/include lines. It keeps:

- `~/.config/sigv/*.toml`;
- the user's Niri `config.kdl`;
- clipboard/history/cache;
- SDDM, Niri, Dolphin, Polkit, Breeze, fonts, icons, and every package.

Optional modes:

```bash
./uninstall.sh --purge        # also remove ~/.config/sigv and SIGV logs
./uninstall.sh --remove-deps  # only packages this installer added, if unrequired
./uninstall.sh --remove-session # VM only; explicit SDDM/Niri stack removal
```

`--remove-deps` never removes shared packages (Niri/SDDM, Dolphin, Breeze, fonts,
portals, Polkit, Qt, PipeWire, etc.). `--remove-session` requires no active Niri
session unless `--force` is passed, and is intended for disposable VMs.

Backups from an install are under:

```text
~/.local/state/sigv/backups/<timestamp>/
```

The manifest is:

```text
~/.local/state/sigv/install-manifest.tsv
```
