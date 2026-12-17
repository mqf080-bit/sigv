# SIGV — Getting Started

SIGV is a Wayland desktop shell for **Niri 26.04** on **Arch Linux**. This guide covers
the first install, the default shortcuts, where configuration lives, and the first
things to check when something does not work.

The current formal release is **v0.1.10**.

## 1. Requirements

- Arch Linux, x86_64.
- Niri 26.04 (the installer pulls the Arch `niri` package).
- A Wayland-capable GPU; the release uses `wgpu` (Vulkan or GLES).
- SDDM is installed and enabled by `--with-session` only when no other display
  manager exists.

The release bundle contains prebuilt `sigv`, `sigv-daemon`, `sigv-settings`,
helpers, and session assets. **No Rust toolchain is required on the target.**

## 2. Install

Download the release bundle and run the installer as your desktop user, not root:

```bash
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sigv-0.1.10-x86_64.tar.gz
curl -fLO https://github.com/mqf080-bit/sigv/releases/latest/download/sha256sums.txt
sha256sum -c sha256sums.txt

tar -xzf sigv-0.1.10-x86_64.tar.gz
cd sigv-0.1.10-x86_64

./install.sh --with-session --yes
```

`--with-session` installs Niri, SDDM, Dolphin, Polkit, Breeze, fonts/icons, portals,
PipeWire, Fcitx5, clipboard/OSD tools, kitty, fish, and starship. It also writes the
default Niri configuration and the SIGV session files.

Optional NiriMod 0.5.0 (pinned upstream commit, user-local GTK4/uv install):

```bash
./install.sh --with-session --with-nirimod --yes
```

NiriMod is not in the official Arch repositories; this mode needs network access and
installs into `~/.local/share/nirimod`.

See [installer documentation](https://github.com/mqf080-bit/sigv/blob/main/contrib/install/README.md) for the VM bootstrap,
KDE-present handling, `--sync-binds`, and uninstall policy.

## 3. First login

Choose **Niri** in SDDM. SIGV starts automatically from the Niri config:

- `sigv-daemon` — bar, panels, notifications, OSD, lock, and IPC.
- `sigv-idle` — dim and auto-lock policy (hot-reloads automatically when `~/.config/sigv/power.toml` changes).
- Polkit authentication agent.
- Clipboard history watcher.
- `fcitx5` — input method framework. The v0.1.10 installer installs the Rime engine
  and starts Fcitx5; on v0.1.0 follow [INPUT_METHOD.md](INPUT_METHOD.md) manually.
  Once the `spawn-at-startup` line is in the Niri config, the input method survives
  reboots and does not depend on `.bashrc`/`.profile`.

The first login may show the **Important Hotkeys** overlay; SIGV disables it by default.
`Super+T` opens kitty, which starts **fish** with the starship prompt (using SIGV's live
OKLCH-tinted preset at `~/.config/sigv/starship.toml` whenever you have not created your
own `~/.config/starship.toml`). The login shell itself stays `/bin/bash`.

## 4. Essential shortcuts

`Mod` is **Super** in a normal Niri session. A more complete table is in
[KEYBINDINGS.md](KEYBINDINGS.md).

| Shortcut | Action |
|---|---|
| `Mod+T` | Terminal (kitty) |
| `Mod+E` | Dolphin |
| `Mod+Space` | SIGV launcher |
| `Mod+A` | Dashboard |
| `Mod+N` | Inbox |
| `Mod+C` | Control center |
| `Mod+B` | Toggle bar form |
| `Mod+I` | SIGV Settings |
| `Mod+Shift+L` | Lock screen |
| `Mod+O` | Overview |
| `Mod+V` | Clipboard history |
| `Mod+Period` | Emoji picker |
| `Mod+S` | Screenshot region |
| `Mod+Shift+S` | Screenshot screen |
| `Mod+Ctrl+S` | Screenshot edit |
| `Mod+Q` | Close window |
| `Mod+1` … `Mod+9` | Switch workspace |
| `Mod+Ctrl+1` … `Mod+Ctrl+9` | Move column to workspace |
| `Mod+Left/Right/Up/Down` | Focus column/window |
| `Mod+Ctrl+Left/Right/Up/Down` | Move column/window |
| `Mod+F` | Maximize column |
| `Mod+Shift+F` | Fullscreen window |
| `Mod+Alt+V` | Toggle floating |
| `Print` | Niri screenshot |
| `Mod+Shift+E` | Quit Niri (confirmation) |
| `Mod+Shift+P` | Power off monitors |

## 5. Configuration

SIGV keeps modular TOML files under `~/.config/sigv/`:

```text
theme.toml       wallpaper, polarity, material, typography, blur
bar.toml         bar form, edge, telemetry
controls.toml    control center, OSD, audio thresholds
motion.toml      animation personality and bezier curves
widgets.toml     clock, weather, agenda, widget style
power.toml       idle/lid/suspend policy and Keep Awake
lock.toml        lock screen stages and micro-widgets
```

The Niri configuration is `~/.config/niri/config.kdl`; SIGV owns the generated
`sigv-theme.kdl` include and the managed `sigv-input.kdl` include. Edit normal Niri
settings in `config.kdl`; use SIGV Settings for SIGV-owned settings.

Useful files:

```text
~/.cache/sigv-daemon.log          daemon log
~/.cache/sigv-idle.log            idle helper log
~/.local/state/sigv/install-manifest.tsv
~/.local/state/sigv/backups/      installer backups
```

## 6. Settings and shell control

```bash
sigv-settings            # control center / Settings
sigv toggle launcher     # same as Mod+Space
sigv toggle dashboard    # same as Mod+A
sigv toggle control      # same as Mod+C
sigv lock                # same as Mod+Shift+L
sigv doctor              # environment/session diagnostics
sigv update              # install the latest GitHub release and restart the daemon
sigv update --check      # compare the installed and latest versions
```

`sigv doctor` should report **READY** on a healthy session. It checks the config,
Wayland protocols, D-Bus services, helper binaries, the daemon socket, and the Niri
KDL include order.

### Launcher: Commands and Files

The launcher opens with `Mod+Space`. `Tab` cycles `Apps`, `Commands`, `Calculator`,
and `Files`; typing the visible prefix (`>`, `=`, `~`) switches modes directly.

- **Commands** searches both commands and keyword aliases with fuzzy matching. It covers
  SIGV update/check, `sigv doctor`, clipboard, emoji, color, screenshot tools, panel
  toggles, and common Niri window, workspace, and monitor actions. Actions that print
  output (updates, doctor) open it in a terminal that stays open.
- **Files** searches `$HOME` recursively by filename and relative path. An empty query
  does not scan; it shows the curated SIGV config files and top-level Home entries.
  Queries are matched after a short debounce, the scan runs in the background only while
  Files is open, and the in-memory index is dropped when the launcher closes or leaves
  Files mode.
  - `/path/to/dir/...term` or `~/path/to/dir/...term` searches recursively under that
    directory for `term`.
  - Typing an explicit absolute or `~/` path without `/...` (such as `/mnt/` or
    `/mnt/dat`) lists and filters the immediate children of that directory one level
    deep with inline ghost-text completion; press `→` (at the end of input) or
    `Ctrl+Enter` to accept the selected completion (drilling into directories or
    completing file paths), or `Enter` to open the selected file/folder directly.
  - `Ctrl+H` toggles dot-directories; a query starting with `.` enables them for that
    query. Hidden and build-cache directories (`.git`, `.cache`, `target`,
    `node_modules`, ...) stay skipped unless used as an explicit path root.
  - `./` and bare relative working-directory paths are intentionally not special.
  - A scan is capped at 250,000 indexed paths and 200 displayed matches.

## 7. Update

Update an installed SIGV to the latest GitHub release:

```bash
sigv update
sigv update --check
sigv update --no-restart
```

`sigv update` downloads the latest release, verifies its `sha256sums.txt`, updates the
payload and manifest, and restarts the daemon. It keeps `~/.config/sigv` and
`~/.config/niri/config.kdl`, does not install packages, and does not require sudo.
`sigv update --force` reinstalls even when the installed version already matches latest.

The underlying updater is also installed at
`~/.local/share/sigv/scripts/update.sh`:

```bash
~/.local/share/sigv/scripts/update.sh --latest --restart
~/.local/share/sigv/scripts/update.sh --check
```

From an extracted release bundle, the original offline flow still works:

```bash
./update.sh --restart
```

`update.sh` replaces the payload and manifest but keeps `~/.config/sigv` and
`~/.config/niri/config.kdl`; add `--latest` to make it resolve the newest GitHub
release instead of using the adjacent bundle. If an older release left a minimal Niri
keymap, repair only the keybindings:

```bash
./update.sh --sync-binds --restart
niri msg action load-config-file
```

`--sync-binds` backs up the config, replaces only the top-level `binds {}` block with
the SIGV/host-reference keymap, and keeps outputs, input, layout, and window rules.

## 8. Troubleshooting

### The bar or panels do not appear

```bash
sigv ping
sigv doctor
tail -100 ~/.cache/sigv-daemon.log
```

If `sigv ping` fails, start the daemon from a Niri terminal:

```bash
sigv-daemon >> ~/.cache/sigv-daemon.log 2>&1 &
```

### The Settings Bluetooth page hangs or shows "BLUEZ · DAEMON DOWN"

Arch ships `bluetooth.service` disabled. When the daemon is stopped and the unit was
never enabled, `org.bluez` cannot be D-Bus activated, and a single-shot `bluetoothctl`
command waits forever instead of returning an error. SIGV bounds those probes and the
page reports `BLUEZ · DAEMON DOWN`, but live adapter/device state needs the daemon:

```bash
sudo systemctl enable --now bluetooth
systemctl is-active bluetooth
```

Enabling the unit also installs the `dbus-org.bluez.service` alias, so later on-demand
D-Bus activation succeeds even after the daemon was stopped. `sigv doctor` lists
`system org.bluez` under "D-Bus services" when the backend is reachable.

### Niri rejects the config

```bash
niri validate -c ~/.config/niri/config.kdl
```

If an include is missing, re-run the installer or `sigv doctor --fix`.

### Input method does not work

See [INPUT_METHOD.md](INPUT_METHOD.md). The common causes are Fcitx5 not started in
the Niri session, Rime not deployed, or Rime having no schema enabled.

### GTK applications do not follow the SIGV accent

SIGV writes two different GTK interfaces:

- GTK3: `@define-color accent_bg_color` / `accent_color`
- GTK4/libadwaita: `--accent-bg-color` / `--accent-color` custom properties

The GTK4 user stylesheet is normally a symlink to the selected theme. If a tool
such as `nwg-look` replaces it, SIGV wraps the theme with an import instead of
copying it. Trigger a theme sync to restore the wrapper:

```bash
sigv theme polarity toggle
cat ~/.config/gtk-4.0/gtk.css
```

Expected content includes:

```css
@import url("file:///usr/share/themes/<theme>/gtk-4.0/gtk.css");
@import 'sigv-colors.css';
```

The exact SIGV accent is in `sigv-colors.css`; the GNOME portal/Flatpak accent is
still limited to the nine built-in GNOME accent enums.

### nwg-look changes icons/fonts but not the Niri cursor

`nwg-look` is a GTK settings editor:

- **Icons and fonts** apply to GTK applications, not to SIGV's custom wgpu surfaces,
  kitty, or Qt/Dolphin. Close and reopen the GTK app after applying.
- **Cursor theme** is written to GTK/GNOME settings, but Niri reads the
  `XCURSOR_THEME` and `XCURSOR_SIZE` environment variables instead.

Check what Niri is using:

```bash
echo "$XCURSOR_THEME / $XCURSOR_SIZE"
gsettings get org.gnome.desktop.interface cursor-theme
```

To change Niri's cursor, use the top-level `cursor` block in
`~/.config/niri/config.kdl`:

```kdl
cursor {
    xcursor-theme "breeze_cursors"
    xcursor-size 24
}
```

The theme name is the cursor directory name, not the GTK theme name. For example,
`breeze_cursors`, `Breeze_Light`, or `Adwaita`; `Breeze` is the icon theme and may
not contain the cursor you expect.

Validate and reload:

```bash
niri validate -c ~/.config/niri/config.kdl
niri msg action load-config-file
```

Niri applies the cursor block on config reload. If the compositor cursor still does
not change, log out and back in; already-running client applications may also keep
their old cursor until restarted. The `cursor` block also exports
`XCURSOR_THEME`/`XCURSOR_SIZE` to processes spawned by Niri, so it is preferable to
the `environment {}` block for cursor settings.

`nwg-look` cannot update Niri's cursor block; mirror its choice manually if you want
the compositor and GTK apps to match.

```bash
command -v grim slurp swappy wl-paste cliphist
```

Install the missing package with `pacman`, then retry. Screenshots are saved under
`~/Pictures/Screenshots/` by default.

### Lock screen or suspend behaves unexpectedly

Review `~/.config/sigv/power.toml` and the current AC/battery state:

```bash
upower -i /org/freedesktop/UPower/devices/battery_BAT0 | grep -E 'state|percentage'
powerprofilesctl get
```

Lid policy is `suspend`, `lock-screen-off`, or `ignore`; the lock-screen suspend timer
starts only after the lock screen appears and only while the lid is open.

## 9. Uninstall

```bash
./uninstall.sh
```

The default removes SIGV-owned files and generated includes but keeps user config,
clipboard history, Niri, SDDM, Dolphin, Breeze, fonts, and packages. See the installer
README for `--purge`, `--remove-deps`, and `--remove-session`.
