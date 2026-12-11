# Chinese input: Fcitx5 + Rime + 雾凇拼音

This guide targets an **Arch Linux VM running Niri 26.04**. It installs Fcitx5, the
Rime engine, and the **雾凇拼音 (rime-ice)** schema, then starts Fcitx5 in the Niri
session and verifies that Chinese input works.

The SIGV v0.1.2 installer installs `fcitx5-im`, `fcitx5-rime`, and the Niri
`spawn-at-startup` line. On **v0.1.0 or older** it installs only the Fcitx5 base
and does not start it automatically; follow the manual steps below.

## 1. Install the packages

```bash
sudo pacman -S --needed fcitx5-im fcitx5-rime
```

`fcitx5-im` is the Arch package group containing `fcitx5`, `fcitx5-gtk`, `fcitx5-qt`,
and `fcitx5-configtool`. `fcitx5-rime` pulls `librime`. Verify:

```bash
pacman -Q fcitx5 fcitx5-rime librime
```

If you also use XWayland/Electron/Steam applications, install the IM modules:

```bash
sudo pacman -S --needed fcitx5-gtk fcitx5-qt
```

## 2. Start Fcitx5 in the Niri session

Niri does not run the XDG autostart directory by itself. Add this line to
`~/.config/niri/config.kdl`:

```kdl
spawn-at-startup "sh" "-c" "command -v fcitx5 >/dev/null && exec fcitx5 -d"
```

Then reload Niri:

```bash
niri msg action load-config-file
```

For an existing SIGV v0.1.0 install, add the line manually. v0.1.1 and later include it
in the default `sigv-session.kdl` and appends it during `--with-session`.

Start it once without logging out:

```bash
fcitx5 -d --replace
```

Check that the process exists:

```bash
pgrep -a fcitx5
fcitx5-remote
```

`fcitx5-remote` prints `0` (off), `1` (inactive), or `2` (active). If the
command is missing, the `fcitx5` package is not installed.

## 3. Rime data: choose one method

### Option A — AUR `rime-ice-git` (recommended if you already have an AUR helper)

Use this only if `yay` or `paru` is already installed:

```bash
yay -S rime-ice-git
# or:
# paru -S rime-ice-git
```

The package installs the schema and dictionaries under `/usr/share/rime-data`; your
personal Rime directory remains `~/.local/share/fcitx5/rime`.

If you prefer to build it manually:

```bash
sudo pacman -S --needed base-devel git
git clone https://aur.archlinux.org/rime-ice-git.git
cd rime-ice-git
makepkg -si
```

### Option B — official `full.zip` (no AUR helper required)

This is the simplest path for a clean VM. It replaces the current Rime user data, so
back it up first:

```bash
rime_dir="$HOME/.local/share/fcitx5/rime"
mkdir -p "$(dirname "$rime_dir")"

if [ -e "$rime_dir" ]; then
    mv "$rime_dir" "$rime_dir.bak-$(date +%Y%m%d-%H%M%S)"
fi
mkdir -p "$rime_dir"

curl -fL -o /tmp/rime-ice-full.zip \
    https://github.com/iDvel/rime-ice/releases/latest/download/full.zip
bsdtar -xf /tmp/rime-ice-full.zip -C "$rime_dir"
```

`bsdtar` comes from `libarchive` and is present on a normal Arch install. If you only
have `unzip`, use `unzip -q /tmp/rime-ice-full.zip -d "$rime_dir"` instead.

The zip is flat: `default.yaml`, `rime_ice.schema.yaml`, dictionaries, `lua/`, and
`opencc/` land directly in `~/.local/share/fcitx5/rime`.

## 4. Enable the `rime_ice` schema

Create `~/.local/share/fcitx5/rime/default.custom.yaml`:

```yaml
patch:
  schema_list:
    - schema: rime_ice
  "menu/page_size": 7
```

If the file already exists, merge the `schema_list` and `menu/page_size` keys instead
of replacing unrelated settings. Keep YAML indentation spaces; do not use tabs.

For the AUR package you can alternatively use its packaged suggestion:

```yaml
patch:
  __include: rime_ice_suggestion:/
```

Do not add both forms at once.

## 5. Deploy and add Rime to Fcitx5

```bash
fcitx5 -d --replace
sleep 1
fcitx5-remote -r
fcitx5-remote -o
```

Open the configuration tool:

```bash
fcitx5-configtool
```

In **Input Method**:

1. Add **Rime** if it is not already in the list.
2. Move it to the top, or set it as the default.
3. Apply.

The default Fcitx5 toggle is usually `Ctrl+Space`; the SIGV host profile also uses
`Ctrl+.` for the trigger key. If `Ctrl+Space` does nothing, try `Ctrl+.` or check
**Global Options → Hotkey**.

To open the Rime schema/option menu, press `F4` or `` Ctrl+` `` while typing.

## 6. Verify

1. Open kitty (`Mod+T`) or Firefox.
2. Press `Ctrl+Space` until Fcitx5 is active.
3. Type `nihao`; you should see Chinese candidates such as 你好.
4. Type `rq` (full pinyin) to test the date phrase; if it works, Rime's Lua features
   are loaded.
5. Press `F4` to switch between `rime_ice` (雾凇拼音) and other enabled schemas.

Useful commands:

```bash
fcitx5-diagnose
fcitx5-remote -n          # current input method name
fcitx5-remote -q          # current group
fcitx5-remote -r          # reload Fcitx config/Rime
```

`fcitx5-remote -n` should eventually report `rime`.

## 7. Reboot persistence

The setup is persistent only if Fcitx5 is started by **Niri**, not by a shell rc file.
Niri reads `~/.config/niri/config.kdl` on every login and runs the startup line there.

Check the line:

```bash
grep -n 'fcitx5' ~/.config/niri/config.kdl
```

Expected:

```kdl
spawn-at-startup "sh" "-c" "command -v fcitx5 >/dev/null && exec fcitx5 -d"
```

Validate the config after editing:

```bash
niri validate -c ~/.config/niri/config.kdl
niri msg action load-config-file
```

Then reboot and verify:

```bash
systemctl reboot
```

After the next login:

```bash
pgrep -a fcitx5
fcitx5-remote          # 1 = inactive, 2 = active; 0 means not running
fcitx5-remote -n       # rime
```

`fcitx5-remote` may report `1` immediately after login until you focus a text field
and press `Ctrl+Space`; `pgrep` must show a process either way.

What persists across reboot:

```text
~/.config/niri/config.kdl                 Fcitx5 startup line
~/.config/fcitx5/profile                  input-method order and default
~/.local/share/fcitx5/rime/               Rime data and default.custom.yaml
~/.local/share/fcitx5/rime/*.userdb/      learned words and user dictionary
```

Do not delete `rime_ice.userdb/` unless you intend to reset learned words. Installing
a new `full.zip` over the existing directory keeps the userdb directories; replacing
the whole directory requires backing them up first.

If Fcitx5 does not start after reboot:

1. Confirm the `spawn-at-startup` line is not commented out or inside a disabled
   `/-` node.
2. Run `niri validate -c ~/.config/niri/config.kdl`.
3. Reload Niri with `niri msg action load-config-file`.
4. For an immediate workaround, run `fcitx5 -d --replace` and then fix the config.

The SIGV v0.1.2 installer adds this line to fresh `config.kdl` files and
appends it to existing configs during `--with-session`; if you use
`--fresh-session-config`, the shipped default already contains it. v0.1.0 did not.

## 8. Troubleshooting

### Fcitx5 is not running after login

Check that the `spawn-at-startup` line is in the **Niri** config, not only in
`~/.bashrc`, and reload Niri. Then:

```bash
fcitx5 -d --replace
pgrep -a fcitx5
```

### Rime has no `rime_ice` schema

Check the files:

```bash
ls ~/.local/share/fcitx5/rime/rime_ice.schema.yaml
ls /usr/share/rime-data/rime_ice.schema.yaml   # AUR package path
```

Check `default.custom.yaml` for correct indentation, then redeploy:

```bash
fcitx5-remote -r
```

### Typing works in kitty but not in Firefox/Electron/XWayland

Native Wayland applications normally use `text-input-v3` and do not need IM modules.
For XWayland applications, add the modules to the Niri `environment {}` block:

```kdl
environment {
    GTK_IM_MODULE "fcitx"
    QT_IM_MODULE "fcitx"
    XMODIFIERS "@im=fcitx"
}
```

Then log out and back in (or restart the affected application). Do not set
`GTK_IM_MODULE=xim` globally.

### Candidate window is missing or misplaced

Install the toolkit modules:

```bash
sudo pacman -S --needed fcitx5-gtk fcitx5-qt
```

Then restart the application. `fcitx5-diagnose` reports which module each toolkit is
using.

### First install has no candidates

Rime needs a deploy after the first schema change. Open `fcitx5-configtool`, find the
Rime addon, and use its **Deploy** action; or run `fcitx5-remote -r`. If the schema
still does not appear, verify that `default.custom.yaml` is valid YAML and that
`rime_ice.schema.yaml` is present.

### I want to reset my Rime data

Back up the current directory first:

```bash
mv ~/.local/share/fcitx5/rime \
   ~/.local/share/fcitx5/rime.bak-$(date +%Y%m%d-%H%M%S)
```

Then repeat Option B and the `default.custom.yaml` step.

## References

- [雾凇拼音 upstream README](https://github.com/iDvel/rime-ice) — official install,
  full.zip, schema list, troubleshooting.
- [ArchWiki: Fcitx5](https://wiki.archlinux.org/title/Fcitx5) — packages, Wayland
  text-input, IM modules, autostart, `fcitx5-diagnose`.
- [ArchWiki: Rime](https://wiki.archlinux.org/title/Rime) — Fcitx5 Rime directory,
  `default.custom.yaml`, deploy commands.
- [AUR: rime-ice-git](https://aur.archlinux.org/packages/rime-ice-git) — packaged
  schema/dictionary install path and post-install note.
