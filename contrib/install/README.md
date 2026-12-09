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
portals, PipeWire, `swayidle`, clipboard/OSD tools, and a terminal. It enables
SDDM only when no other display manager exists, then sets `graphical.target`.
Reboot and choose Niri at SDDM.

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
--dry-run          print the plan without changing anything
```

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

```bash
cd sigv-<new-version>-x86_64
./update.sh --restart
```

`update.sh` replaces the SIGV payload and manifest. It does not install packages
or rewrite session configuration unless you add `--with-session`. The uninstall
manifest always describes the currently installed payload.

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
