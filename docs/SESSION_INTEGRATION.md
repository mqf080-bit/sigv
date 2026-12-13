# Niri Session Integration: IPC, Qt/Dolphin Theme, Kitty CSD/Blur

Verified on the live host:

- Arch Linux, Niri `26.04`, SDDM, KDE Plasma still installed
- Niri session: `XDG_CURRENT_DESKTOP=niri`, `XDG_SESSION_ID=8`
- SIGV binaries: `~/.local/bin/{sigv,sigv-daemon,sigv-settings,sigv-bt-keyboard}`
- Test date: 2026-12-08

This note records the actual diagnosis and the reproducible fix. It is intended as input
for packaging and a future user-facing document.

---

## 1. IPC: three different things that look like one problem

There are three independent channels:

1. **Niri IPC** — `NIRI_SOCKET`, used by `niri msg`.
2. **SIGV IPC** — `$XDG_RUNTIME_DIR/sigv/{cli,widgets,settings}.sock`, used by
   `sigv ping/status/toggle/...`.
3. **Wayland screenshot/clipboard** — `grim`, `slurp`, `wl-copy`, `swappy`; not IPC.

### Verified live values

```text
NIRI_SOCKET=/run/user/1000/niri.wayland-1.679523.sock
WAYLAND_DISPLAY=wayland-1
XDG_RUNTIME_DIR=/run/user/1000
XDG_SESSION_ID=8
```

```text
/run/user/1000/niri.wayland-1.679523.sock
/run/user/1000/sigv/cli.sock
/run/user/1000/sigv/widgets.sock
/run/user/1000/sigv/settings.sock   # may appear only after sigv-settings opens
```

```bash
niri msg version
niri msg --json outputs
sigv ping                 # -> pong
sigv status               # -> ok + backend=niri + mapped surfaces
sigv tool screenshot screen
```

`sigv tool screenshot screen` writes a PNG under
`~/Pictures/Screenshots/sigv-%Y%m%d-%H%M%S.png` and copies it to the Wayland clipboard
with `wl-copy`. `grim -c ~/Pictures/sigv-shots/current.png` also worked directly because
the agent process had inherited `WAYLAND_DISPLAY` and `NIRI_SOCKET`.

### What "IPC is not set up" actually was

`NIRI_SOCKET` and the SIGV sockets were already present. The agent shell had inherited the
Niri environment, so `niri msg` and `grim` worked without extra setup.

The real intermittent problem was a **SIGV daemon restart race**:

- `sigv shutdown` can return before the old daemon has finished cleaning up.
- Starting the replacement immediately can leave the new daemon running with
  `cli.sock`/`widgets.sock` unlinked by the old shutdown path.
- `sigv status` then fails with `failed to connect to .../cli.sock: No such file or directory`
  even though `pgrep -a sigv-daemon` shows a live process.

Clean restart sequence:

```bash
sigv shutdown || true
while pgrep -x sigv-daemon >/dev/null; do sleep 0.2; done

rm -f "$XDG_RUNTIME_DIR/sigv/cli.sock" \
      "$XDG_RUNTIME_DIR/sigv/widgets.sock" \
      "$XDG_RUNTIME_DIR/sigv/settings.sock"

setsid -f env \
  QT_QPA_PLATFORMTHEME=kde \
  QT_STYLE_OVERRIDE=Breeze \
  "$HOME/.local/bin/sigv-daemon" \
  >>"$HOME/.cache/sigv-daemon.log" 2>&1

# wait for the socket files to be recreated
for i in $(seq 1 20); do
  [ -S "$XDG_RUNTIME_DIR/sigv/cli.sock" ] && break
  sleep 0.2
done
sigv status
```

Do **not** remove the socket files while the old daemon is still alive; that is what creates
the race. `settings.sock` is not a reliable health check: it may only exist while
`sigv-settings` is running. `cli.sock` + `widgets.sock` + `sigv status` are the useful checks.

### PATH and absolute binds

`systemctl --user show-environment` on this host did **not** include `~/.local/bin`.
Therefore a Niri bind like this is not reliable:

```kdl
Mod+D { spawn "sigv" "toggle" "launcher"; }
```

Use `spawn-sh` with an absolute path, or add `~/.local/bin` to the session PATH first:

```kdl
Mod+D { spawn-sh "$HOME/.local/bin/sigv toggle launcher"; }
Mod+I { spawn-sh "$HOME/.local/bin/sigv-settings"; }
```

The daemon startup line already prefixes the helper path:

```kdl
spawn-at-startup "sh" "-c" "PATH=$HOME/.local/bin:$PATH; ..."
```

---

## 2. Dolphin white / Qt platform theme

### Symptom

Dolphin launched under Niri with a white Breeze/Plasma-like UI. It was not an error dialog
and file operations worked; only the palette/titlebar were light.

### Root cause

Under Plasma, the session sets the Qt platform theme. Under Niri it is not set, so Qt/KDE
apps fall back to a light default. Dolphin specifically is a KDE app; it wants the KDE
platform integration and `kdeglobals` palette, not an arbitrary Qt style.

Correct values on this host:

```bash
QT_QPA_PLATFORMTHEME=kde
QT_STYLE_OVERRIDE=Breeze
```

`plasma-integration` is installed; `KDEPlasmaPlatformTheme6.so` exists; and
`~/.config/kdeglobals` has the Breeze Dark palette (`LookAndFeelPackage=org.kde.breezedark.desktop`,
dark `[Colors:Window]` values). Do **not** rewrite `kdeglobals` just to fix this.

### Why `qt6ct` was a red herring here

`~/.config/qt6ct/qt6ct.conf` had:

```ini
style=Darkly
```

`darkly` is not installed on this host. Changing it to `style=Breeze` made `qt6ct` itself
look dark, but Dolphin still rendered light. In this KDE-coexistence setup, `qt6ct` did not
take over Dolphin reliably. `kde` is the correct platform theme for KDE apps here.

Keep the `qt6ct` config as a fallback for non-KDE Qt apps, but do not use it as the primary
KDE theme mechanism.

### A second trap: stale process/D-Bus environment

Checking `/proc/<pid>/environ` was decisive. A Dolphin process launched through
KDE/D-Bus activation had **no** `QT_QPA_PLATFORMTHEME`, even though
`systemctl --user show-environment` showed it. A process launched with an explicit
`niri msg action spawn -- env QT_QPA_PLATFORMTHEME=... dolphin` had it.

`kded6` was started during session login before the Qt variables existed. Changing the
manager environment later does not retroactively update already-running D-Bus/KDE daemons.
Practical rules:

- Set Qt variables in **`~/.config/environment.d/`** for the next login.
- Set the same values in Niri's top-level **`environment {}`** for Niri-spawned apps.
- For the current session, update systemd and D-Bus activation:
  ```bash
  systemctl --user set-environment \
    QT_QPA_PLATFORMTHEME=kde \
    QT_STYLE_OVERRIDE=Breeze
  dbus-update-activation-environment --systemd \
    QT_QPA_PLATFORMTHEME QT_STYLE_OVERRIDE
  ```
- Restart the app, or launch it with an explicit environment. A fully reliable reset of
  stale KDE daemons may require logging out and back in.
- If SIGV's own launcher is used, the **daemon's environment** is what matters; restart
  `sigv-daemon` after changing Qt variables so its `Command::new("sh")` children inherit them.

### Persisted configuration

`~/.config/environment.d/60-sigv-qt.conf`:

```ini
QT_QPA_PLATFORMTHEME=kde
QT_STYLE_OVERRIDE=Breeze
```

Niri `~/.config/niri/config.kdl`:

```kdl
environment {
    QT_QPA_PLATFORMTHEME "kde"
    QT_STYLE_OVERRIDE "Breeze"
}
```

The Niri `environment {}` block only affects processes Niri spawns. It does not update
already-running processes, and it does not propagate into the systemd user manager. That is
why the `environment.d` file and the Niri block are both present.

### `XDG_MENU_PREFIX` / Open With is separate

Dolphin "Open With" working is a separate fix:

```kdl
environment {
    XDG_MENU_PREFIX "plasma-"
}
```

and a startup refresh:

```bash
XDG_MENU_PREFIX=plasma- kbuildsycoca6 >/dev/null 2>&1
```

This is MIME/desktop-database handling; it has nothing to do with the white palette.

---

## 3. Kitty CSD / frosted blur

Niri's official fix for client-side title bars is `prefer-no-csd`:

```kdl
prefer-no-csd
```

Niri documents that already-running apps keep their title bars until restarted; new
windows pick it up. That is why an old DSH kitty window can still show a titlebar after the
config change while a fresh `kitty` has none.

Kitty's `hide_window_decorations` is not the primary fix here. The kitty manual notes that
on Wayland both `yes` and `titlebar-only` force CSD mode and that reload behavior is
undefined. Use Niri's compositor-side `prefer-no-csd` instead.

Niri 26.04 native frosted blur:

```kdl
window-rule {
    match app-id="^kitty$"
    background-effect {
        blur true
    }
}
```

Kitty must be semitransparent for the blur to be visible:

```conf
background_opacity 0.72
background_blur 0
```

`background_blur` is the KWin-specific path; Niri applies the window-rule blur through
`ext-background-effect-v1`. No custom shader or `wlsunset`-style helper is involved.

Existing kitty windows may keep their old CSD titlebar, but the Niri `background-effect`
window rule applies dynamically, so the blur can appear before the titlebar is gone. That
matches the observed old DSH window: blurred background + old titlebar. A newly launched
kitty has both no titlebar and blur.

### Overview backdrop (blurred wallpaper)

Niri's overview has a **backdrop** behind the workspaces. It is also visible between
workspaces while switching. SIGV can fill it with a blurred copy of the current built-in
wallpaper without starting a second wallpaper daemon.

Two pieces must agree:

```kdl
// ~/.config/niri/config.kdl
layer-rule {
    match namespace="^sigv-backdrop$"
    place-within-backdrop true
}
```

```toml
# ~/.config/sigv/theme.toml
backdrop_blur = true
backdrop_blur_sigma = 18.0
```

The daemon rasterizes the sharp wallpaper once and a 1/4-resolution Gaussian-blurred copy
once, then maps both as background layers:

- `sigv-wallpaper` → normal sharp wallpaper
- `sigv-backdrop` → only visible in the overview / between workspaces after the layer rule

`backdrop_blur` defaults to `true`; it is inert unless the Niri config contains the
`place-within-backdrop` rule. The daemon checks the live `config.kdl` before mapping
`sigv-backdrop`, so a missing rule cannot accidentally cover the sharp wallpaper with a
second background surface. Existing configs need the layer rule added; the current SIGV
default KDL, VM KDL, and host config include it.

Tuning: lower `backdrop_blur_sigma` (for example `10.0`) for a sharper backdrop, higher
(for example `28.0`) for a softer one. The blur is computed at 1/4 resolution, so 4K
wallpapers stay fast. Toggle `backdrop_blur = false` and reload the daemon to remove the
extra surface.

---

## 4. Browser / GTK theme consistency (DMS leftovers)

### Symptom

- KDE was Breeze Dark with a blue-green accent; Dolphin was dark.
- Zen (Firefox-based, Flatpak) stayed white.
- Zen text selection was orange.

### Root cause

KDE and GTK are two different color pipelines:

- Dolphin is a KDE/Qt app: it reads `~/.config/kdeglobals` through `plasma-integration`.
- Zen/Firefox are Flatpak GTK apps: they get the GTK theme, color scheme, and accent through
  the XDG desktop portal / GTK settings, not from `kdeglobals`.

The active GTK values were:

```text
org.gnome.desktop.interface color-scheme = prefer-light
org.gnome.desktop.interface accent-color = orange
org.gnome.desktop.interface gtk-theme    = adw-gtk3-dark
```

That combination explains both symptoms: a light GTK color scheme gives a white browser,
and the orange GNOME accent gives orange text selection.

The DMS leftovers made this look random:

- `~/.config/gtk-3.0/gtk.css` and `~/.config/gtk-4.0/gtk.css` imported `colors.css`.
- `colors.css` was a **light Breeze** palette (`theme_bg_color #eff0f1`,
  `theme_selected_bg_color #77c6ef`).
- `dank-colors.css` was a **dark Matugen** palette with an orange accent
  (`accent_bg_color #f1be6d`).
- `gtk-application-prefer-dark-theme=false`.

DMS and KDE's GTK config can each rewrite these files. That was the "unstable" part. There
was no single owner of the GTK colors.

### Working fix

Set the GTK portal values to the same intent as KDE Breeze Dark:

```bash
gsettings set org.gnome.desktop.interface color-scheme 'prefer-dark'
gsettings set org.gnome.desktop.interface accent-color 'teal'
```

This host's KDE accent is `#3daee9` (blue-green/cyan). The manual fix used GNOME's
`teal` accent to prove the portal path. The SIGV bridge then replaced it with the nearest
GNOME enum for the current SIGV vivid token (`#5697ff`), which maps to `blue`; the exact
SIGV selection color is carried by the generated GTK CSS.

An already-running Flatpak browser may keep the old palette until it is restarted; the
host `gsettings` change alone is not guaranteed to repaint its existing chrome. After the
restart, Zen was dark and the selection came from the accent instead of orange.

`gsettings`/dconf persists across reboots. Verify with:

```bash
gsettings get org.gnome.desktop.interface color-scheme
gsettings get org.gnome.desktop.interface accent-color
dconf read /org/gnome/desktop/interface/color-scheme
dconf read /org/gnome/desktop/interface/accent-color
```

### What not to do

- Do **not** try to fix Dolphin by changing GTK colors; Dolphin is KDE/Qt.
- Do **not** try to fix Zen by editing `~/.config/kdeglobals`; Flatpak GTK apps do not read it.
- Do **not** rely on the DMS `colors.css`/`dank-colors.css` files. They are generated by
  different theme engines and do not agree with each other.
- Do **not** assume KDE's accent automatically updates the GNOME/GTK accent. Set both.

### SIGV-owned implementation (landed)

The pragmatic bridge is now in `crates/sigv-daemon/src/ecosystem_bridge.rs`:

- `sync_portal_color_scheme` is no longer a dead config field.
- `sync_gtk_theme()` writes `~/.config/gtk-3.0/sigv-colors.css` and
  `~/.config/gtk-4.0/sigv-colors.css` from the current V2 tokens.
- It appends `@import 'sigv-colors.css';` to `gtk.css` **after** the distro/DMS import,
  so SIGV wins for native GTK apps without replacing the theme's structural CSS.
- It sets:
  - `color-scheme` from polarity (`prefer-dark` / `prefer-light`)
  - `gtk-theme` (`adw-gtk3-dark` / `adw-gtk3`)
  - `accent-color` to the nearest GNOME enum for `V2Tokens.sig_vivid`
- `SIGV_ISOLATED=1` writes the sandbox CSS but never touches host `gsettings`.

KDE's GTK writer is disabled for this session:

```bash
busctl --user call org.kde.kded6 /kded org.kde.kded6 \
  setModuleAutoloading sb gtkconfig false
busctl --user call org.kde.kded6 /kded org.kde.kded6 \
  unloadModule s gtkconfig
```

Persisted in `~/.config/kded6rc`:

```ini
[Module-gtkconfig]
autoload=false
```

**Verified live:** after unloading `gtkconfig`, changing KDE Settings no longer changed
the GTK side; the browser stayed on SIGV dark/portal accent. This is the pragmatic
ownership boundary working as intended.

`qt6ct` remains generated for non-KDE Qt apps. Dolphin still follows KDE
`kdeglobals`; that is the accepted pragmatic boundary.

### If the browser still stays light

The portal values above should be enough. As a browser-level fallback, a profile
`user.js` can force the Firefox/Zen side:

```js
user_pref("ui.systemUsesDarkTheme", 1);
user_pref("browser.theme.content-theme", 0);
user_pref("browser.theme.toolbar-theme", 0);
user_pref("layout.css.prefers-color-scheme.content-override", 0);
```

Optional selection override (only if the portal accent still does not apply):

```js
user_pref("ui.textSelectBackground", "#3daee9");
user_pref("ui.textSelectForeground", "#000000");
```

The live fix on this host did **not** require `user.js`; the portal `gsettings` change plus
a browser restart was enough, so the profile was left untouched.

### Toolkit-manager inventory and `qt6ct` test

Existing tools on this host:

- `nwg-look` — GTK settings GUI; installed.
- `qt6ct` — Qt5/Qt6 palette/style manager; installed.
- `Kvantum` / `kvantummanager` — Qt SVG widget style; installed.
- `lxappearance` — not installed.
- `matugen`, `wallust`, `pywal` — not installed.
- `kde-gtk-config` — installed; this is the KDE Settings GTK bridge that keeps
  overwriting `gtk.css`/`colors.css` when KDE appearance is applied.

`qt6ct` is genuinely useful for **non-KDE Qt apps**, but it does **not** make Dolphin
independent of KDE. Verified live:

```bash
# generated SIGV palette exists:
~/.config/qt6ct/colors/sigv.conf
# Dolphin launched with:
QT_QPA_PLATFORMTHEME=qt6ct QT_STYLE_OVERRIDE=Breeze dolphin
# result: white Breeze, not SIGV dark
```

Dolphin and other KDE apps still use the KDE platform theme / `kdeglobals`, not the
`qt6ct` palette. The `ecosystem_bridge.rs` comment claiming qt6ct keeps Dolphin
polarity-locked is therefore only true for non-KDE Qt apps.

### Ownership recommendation

There is **no existing single manager** that consumes SIGV polarity + wallpaper chroma and
drives GTK, Flatpak browsers, Qt6CT, and Dolphin. The pieces exist, but SIGV must be the
owner.

Pragmatic split:

- **GTK / Flatpak browsers:** SIGV generates GTK colors and sets the GNOME/GTK portal
  (`color-scheme`, `accent-color`). `nwg-look` is only a manual editor; it does not know
  SIGV tokens.
- **Non-KDE Qt:** SIGV already generates the `qt6ct` palette; set
  `QT_QPA_PLATFORMTHEME=qt6ct` for those apps only.
- **Dolphin/KDE apps:** either keep KDE as the owner (Dolphin follows KDE Settings), or
  generate a KDE color scheme / isolated `kdeglobals` from SIGV. The latter is not an
  off-the-shelf manager and can fight KDE Settings; it needs an explicit ownership rule.
- **KDE Settings:** stop using its GTK appearance page (or disable the `kde-gtk-config`
  sync) if SIGV owns GTK. Otherwise every KDE appearance apply rewrites the GTK side and
  the browser flips back to light / old accent.

Strict "SIGV owns Dolphin too" requires one of:

1. a SIGV-generated KDE color scheme plus `kdeglobals`, with KDE Settings disabled/ignored;
2. an isolated KDE config (`XDG_CONFIG_HOME`/`KDEHOME` wrapper) for Dolphin, with the
   generated `kdeglobals` staged there.

Option 2 is the only way to make Dolphin truly independent of KDE Settings, but it is a
wrapper/packaging project, not a style-manager configuration.

### Host GTK state caveat

`~/.config/gtk-3.0/settings.ini` still has `gtk-application-prefer-dark-theme=false`, and
`gtk.css` still imports the light Breeze `colors.css`. That is now harmless: SIGV appends
`@import 'sigv-colors.css';` after it, so native GTK apps use SIGV colors (verified with
`nwg-look`). If the light base ever wins again, the stable cleanup is a single owner:

- set `gtk-application-prefer-dark-theme=true`
- use `gtk-theme-name=Breeze-Dark` (installed here)
- stop importing the generated light `colors.css` (empty/owned `gtk.css`)
- keep DMS or KDE GTK sync from rewriting the same files

Do not make that cleanup while the browser is already correct without re-testing it.

---

## 5. Idle auto-lock and Super-only shortcut remap

### Why the desktop never locked

`~/.config/sigv/power.toml` already had:

```toml
idle_dim_secs = 180
idle_lock_secs = 300
idle_suspend_secs = 180   # 0 disables; 3m after the lock screen appears
lock_on_sleep = true
inhibit_idle_lock = false
```

But `idle_dim_secs` / `idle_lock_secs` were only surfaced by `sigv-settings`. The SIGV
daemon did not consume them, and no idle client was running. The values were effectively
dead configuration.

### The working design

Use **Niri's `ext-idle-notify-v1` through `swayidle`**, kept in a small SIGV-owned helper
`contrib/niri/sigv-idle`:

- read `idle_dim_secs`, `idle_lock_secs`, and `lock_on_sleep` from `power.toml`
- dim to **30% of the current backlight** at `idle_dim_secs`, after
  `brightnessctl --save`; restore with `brightnessctl --restore` on resume. The old
  absolute `set 15%` was a no-op when the panel was already below 15%
- run `$HOME/.local/bin/sigv lock` at `idle_lock_secs`
- `sigv-daemon`, not swayidle, owns `idle_suspend_secs`: once the lock screen is active
  and the lid is open, it suspends after that many seconds. This makes the setting
  relative to lock entry rather than to the original idle timestamp
- suppress the lock-screen suspend timer while the lid is closed, Keep Awake is active,
  or the lid policy owns the action; `sigv-daemon` still owns AC `lock-screen-off`,
  battery `suspend`, media-deferred battery sleep, and `ignore` screen-off
- run `sigv lock` before sleep when `lock_on_sleep = true`
- skip dim/lock/suspend while `inhibit_idle_lock = true` (Keep Awake); the check is re-evaluated
  each time the timeout fires, so toggling Keep Awake later is honored on the next idle
  cycle
- require `swayidle`; `brightnessctl` is optional for the dim stage

Startup hook:

```kdl
spawn-at-startup "sh" "-c" "exec \"$HOME/.local/bin/sigv-idle\" >>$HOME/.cache/sigv-idle.log 2>&1"
```

The helper was verified with a short override (2s) firing a test command; the actual
300s policy is intentionally not waited out during development.

Caveat: `swayidle` honors compositor idle inhibitors. A browser video or similar client
holding `zwp_idle_inhibitor_v1` can postpone the timeout. That is expected Wayland
behavior, not a SIGV failure. `sigv-daemon` automatically hot-reloads `sigv-idle`
(`SIGUSR1` / `--reload`) whenever `power.toml` idle settings change.

### Shortcut remap requested from the live session

The user reported `Super+V` (Niri floating) vs clipboard, and suspected `Super+D`. The
Super-only mapping is now:

| Key | Action |
|---|---|
| `Super+E` | Dolphin file manager |
| `Super+Space` | SIGV Launcher |
| `Super+V` | SIGV clipboard history |
| `Super+Alt+V` | Niri toggle-window-floating (moved off `Super+V`) |
| `Super+.` | SIGV emoji selector |
| `Super+Shift+.` | Niri expel-window-from-column (moved off `Super+.`) |
| `Super+C` | SIGV Control |
| `Super+I` | SIGV Settings |
| `Super+Shift+L` | SIGV Lock |
| `Super+T` | kitty |
| Volume keys | SIGV OSD (`sigv osd vol-up/down/mute`) |
| Brightness keys | SIGV OSD (`sigv osd bri-up/down`), 1% floor |

`Super+D` is intentionally freed. Do not add a second `Super+V`, `Super+.`, or `Super+D`
bind; Niri rejects duplicate keybinds and the whole config fails to load.

---

## 6. Files changed in this fix

Host (not in git):

- `~/.config/niri/config.kdl`
  - `prefer-no-csd`
  - `layer-rule` blur for `^sigv-`
  - `window-rule` blur for `^kitty$`
  - `environment { QT_QPA_PLATFORMTHEME "kde"; QT_STYLE_OVERRIDE "Breeze" }`
  - SIGV binds with absolute `$HOME/.local/bin/...` paths
  - `spawn-at-startup ... sigv-idle` for dim/lock
  - `spawn-at-startup ... polkit-kde-authentication-agent-1` (GNOME agent fallback)
    so `pkexec`, Discover, and privileged KDE actions show an auth dialog
- `~/.config/environment.d/60-sigv-qt.conf`
- `~/.config/kitty/kitty.conf` (`background_opacity 0.72`, `background_blur 0`)
- `~/.config/environment.d/90-dms.conf` (`TERMINAL=kitty`)
- `~/.local/bin/sigv-daemon` (rebuilt with logout action)
- `~/.local/bin/sigv-idle` (idle policy helper)
- dconf/GNOME interface keys (not files):
  - `color-scheme = 'prefer-dark'`
  - `accent-color` = nearest SIGV vivid enum (currently `blue`)
- `~/.config/gtk-3.0/sigv-colors.css` + `~/.config/gtk-4.0/sigv-colors.css`
- `~/.config/gtk-3.0/gtk.css` + `~/.config/gtk-4.0/gtk.css` append the SIGV import
- `~/.config/kded6rc` disables `Module-gtkconfig.autoload`
- DMS leftovers (`dank-colors.css`, light `colors.css`) remain on disk but are overridden
  by the final SIGV import; see section 4.

Repo (uncommitted):

- `contrib/niri/sigv-session.kdl`
  - `QT_QPA_PLATFORMTHEME "kde"`
  - `prefer-no-csd`
  - `layer-rule` and kitty `window-rule` blur
  - absolute SIGV binary paths
  - `sigv-idle` startup
  - Super-only launcher/clipboard keys
- `contrib/niri/sigv-idle`
  - `swayidle` policy from `power.toml`
- `contrib/niri/install-session.sh`
  - installs `sigv-idle`
- `dev/release.sh`
  - bundles/installs `sigv-idle` and `docs/SESSION_INTEGRATION.md`
- `dev/niri-vm.kdl`
  - `sigv-idle` startup and remapped keys
- `crates/sigv-daemon/src/ecosystem_bridge.rs`
  - `sync_gtk_theme`, GTK CSS renderer, portal `gsettings` sync
- `crates/sigv-sys/src/lib.rs`
  - `SystemPowerAction::Logout`
- `crates/sigv-sys/src/bus.rs`
  - logind `TerminateSession` kept only as a non-Niri fallback; do not use it with SDDM
- `crates/sigv-daemon/src/control.rs`
  - logout header button and `CONFIRM LOG OUT?`
- `crates/sigv-daemon/src/main.rs`
  - `ControlPower(3)` arms logout confirmation
  - confirmed logout sends Niri `Quit` (`skip_confirmation: true`) so `sddm-helper`
    exits cleanly and SDDM restarts the greeter

Backups:

- `~/.config/niri/config.kdl.bak-sigv-binds-20261208-201943`
- `~/.config/niri/config.kdl.bak-sigv-qt-20261208-201031`
- `~/.local/bin/sigv-daemon.bak-sigv-20261208-202123`

---

## 7. Packaging checklist

### Qt / Dolphin

- [ ] Ship `environment.d/60-sigv-qt.conf` with `QT_QPA_PLATFORMTHEME=kde` and
      `QT_STYLE_OVERRIDE=Breeze` when `plasma-integration` is present.
- [ ] Add the same values to the Niri `environment {}` snippet.
- [ ] Do not edit `~/.config/kdeglobals`; do not require `qt6ct` on KDE hosts.
- [ ] If `plasma-integration` is absent, fall back to `qt6ct` only after verifying the
      configured `style` plugin exists and a dark palette is loaded.
- [ ] Tell the user that `environment.d` and Niri's environment apply at next login to
      already-running services; offer a re-login or an explicit restart path.

### GTK / browsers

- [ ] Treat KDE/Qt and GTK as separate colors: setting `kdeglobals` alone will not theme
      Flatpak Firefox/Zen.
- [ ] At session setup, set the GNOME/GTK portal keys:
      `color-scheme=prefer-dark` and the nearest accent to SIGV vivid (the live bridge
      currently maps `#5697ff` to `blue`; exact color is in GTK CSS).
- [ ] Tell the user a running Flatpak browser may need a restart after the portal change.
- [ ] Do not ship DMS `dank-colors.css`/light `colors.css` as part of SIGV. If a host has
      DMS leftovers, choose one theme owner; do not let DMS and KDE GTK sync rewrite the
      same `gtk.css`.
- [ ] Do not put browser selection colors in `user.js` by default; only use it as the
      fallback if the portal accent does not apply.
- [ ] Do not try to make Dolphin follow GTK; it follows KDE `kdeglobals`.
- [ ] Do not ship `qt6ct` as the Dolphin solution; it does not override KDE app colors.
- [ ] If SIGV owns GTK, disable/stop the `kde-gtk-config` sync (and DMS theme hooks).
      Otherwise a KDE Settings apply resets the GTK side to light/old accent.
- [ ] No external `matugen`/`wallust`/`pywal` is required; SIGV already has the OKLCH
      tokens. Generate GTK CSS/Qt6CT from those tokens instead of adding another owner.

### IPC

- [ ] Install SIGV binaries in a directory that is on PATH, or use absolute paths in KDL.
- [ ] Start `sigv-daemon` after the Qt/Niri environment is in place.
- [ ] Do not use `settings.sock` as a liveness probe; use `sigv status`.
- [ ] If a restart helper is shipped, wait for the old daemon to exit and remove stale
      socket files before starting the new one.
- [ ] Keep `NIRI_SOCKET` / `WAYLAND_DISPLAY` inherited from the Niri session; do not launch
      the shell from an old KDE terminal.

### Niri / CSD / blur

- [ ] `prefer-no-csd` is global; document that already-running apps need a restart.
- [ ] Ship `window-rule` blur for kitty and keep kitty opacity < 1.0.
- [ ] Do not ship a second `binds {}` block with duplicate keys; merge into the existing
      block or use a full fresh-install config.
- [ ] `contrib/niri/install-session.sh` currently leaves an existing `config.kdl` alone and
      only runs `sigv doctor --fix`. That means it does **not** add SIGV binds to an existing
      stock config. Packaging must merge binds explicitly or the shortcuts stay dead.

### Idle / auto-lock

- [ ] Ship `contrib/niri/sigv-idle`; install it next to `sigv-daemon`.
- [ ] Add `swayidle` as a runtime dependency (Niri `ext-idle-notify-v1` consumer).
- [ ] `brightnessctl` is optional; dimming is skipped or fails soft without it.
- [ ] Add the `spawn-at-startup ... sigv-idle` line to the Niri snippet and existing
      configs that opt into SIGV idle policy.
- [ ] Read `idle_dim_secs`, `idle_lock_secs`, `lock_on_sleep`, and `inhibit_idle_lock`
      from `power.toml`; document that changes require restarting `sigv-idle`.
- [ ] Do not fight `swayidle` with a second idle daemon; duplicate lock ladders cause
      double locks or competing screen-off events.
- [ ] Document that Wayland idle inhibitors (browser video, video players) can postpone
      both dim and lock; this is expected.

### Existing-config merge

For an existing stock Niri config, merge only SIGV-owned keys and avoid duplicates:

- bind `Mod+E` to Dolphin and put the SIGV launcher on `Mod+Space` instead of stock
  `Mod+D` fuzzel;
- replace `Mod+C` center-column with Control;
- replace `Mod+I` focus-workspace-up with Settings;
- replace `Mod+Shift+L` focus-monitor-right with Lock;
- take `Mod+V` for SIGV clipboard and move Niri floating to `Mod+Alt+V`;
- take `Mod+Period` for the SIGV emoji selector and move Niri
  `expel-window-from-column` to `Mod+Shift+Period`;
- choose non-conflicting keys for widget/media.

Do not append a second `binds {}` node blindly. Niri rejects duplicate keybinds and the
whole config fails to load.

---

## 8. Verification commands

```bash
# Niri IPC
niri msg version
niri msg --json outputs
niri msg --json focused-window
niri msg layers | grep -A1 sigv-backdrop   # overview backdrop is mapped
niri msg action open-overview               # visual check: blurred backdrop, sharp workspaces

# SIGV IPC
sigv ping
sigv status
sigv tool screenshot screen

# Process environment
tr '\0' '\n' < /proc/$(pgrep -x sigv-daemon | head -1)/environ \
  | grep -E 'NIRI_SOCKET|WAYLAND_DISPLAY|XDG_SESSION_ID|QT_QPA|PATH'

# Qt app environment
tr '\0' '\n' < /proc/$(pgrep -x dolphin | head -1)/environ \
  | grep -E 'QT_QPA|QT_STYLE|XDG_CURRENT'

# GTK / browser portal theme
gsettings get org.gnome.desktop.interface color-scheme  # prefer-dark
gsettings get org.gnome.desktop.interface accent-color   # blue (SIGV vivid mapping)
gsettings get org.gnome.desktop.interface gtk-theme      # adw-gtk3-dark
dconf read /org/gnome/desktop/interface/color-scheme
dconf read /org/gnome/desktop/interface/accent-color
tail -3 ~/.config/gtk-3.0/gtk.css
ls -l ~/.config/gtk-3.0/sigv-colors.css ~/.config/gtk-4.0/sigv-colors.css
busctl --user call org.kde.kded6 /kded org.kde.kded6 \
  isModuleAutoloaded s gtkconfig   # b false

# Niri config / idle policy
niri validate -c ~/.config/niri/config.kdl
sigv doctor
pgrep -a swayidle
systemd-inhibit --list --no-pager

# One-shot idle-fire check without waiting for the 300s policy:
#   (the command is a test override; production uses sigv lock)
SIGV_IDLE_LOCK_SECS=2 SIGV_IDLE_DIM_SECS=0 \
SIGV_IDLE_LOCK_CMD='sh -c "date +%s >> /tmp/sigv-idle-fired"' \
  ~/.local/bin/sigv-idle
```

The last `sigv doctor` run on this host: **34 OK, 0 warnings**, result **READY**.

The 2-second override fired, confirming Niri `ext-idle-notify-v1` reaches `swayidle` and
the SIGV helper runs its lock command. The real `sigv-idle` instance is started by Niri and
uses `idle_lock_secs = 600` (current host setting).

Tests run for the logout change:

```text
cargo test -p sigv-sys --lib        -> 16 passed
cargo test -p sigv-daemon           -> 52 passed
cargo clippy -p sigv-sys -p sigv-daemon --all-targets -> clean
```

---

## 9. Known pitfalls

1. **Do not test Niri keybinds with `wtype`/`ydotool` on this setup.** A synthetic
   Super+O did not toggle Niri overview even though the physical keybind was valid; use the
   real keyboard for shortcut acceptance.
2. **Do not kill the old DSH kitty** just to remove its titlebar. It may be carrying the
   `dsh web` server for the current chat. Open a fresh kitty with `Mod+T` instead, or migrate
   the server first.
3. **Do not start a second `sigv-daemon`** before the old one exits; the socket-race creates
   a live process with missing IPC files.
4. **Do not assume `qt6ct` fixes KDE apps.** It can look correct itself while Dolphin stays
   light; use `kde` when `plasma-integration` is present.
5. **Do not append SIGV binds to a stock config without checking duplicates.** Niri's config
   parser rejects duplicate keybinds and the entire config reload fails.
6. **Do not treat KDE's accent as the GTK accent.** Flatpak Firefox/Zen use the GTK portal;
   set `org.gnome.desktop.interface accent-color` and `color-scheme` separately.
7. **Do not mix DMS `dank-colors.css` with KDE-generated light `colors.css`.** Their
   `gtk.css` imports are a moving target. The working live fix used the portal
   `gsettings`, not those files.
8. **Restart a Flatpak browser after changing the portal theme.** Its existing chrome may
   keep the old light/orange palette even after `gsettings` changes.
9. **The KDE GTK KCM can still load `gtkconfig` on demand.** Autoload is disabled and the
   module is unloaded, but opening the KDE GTK appearance page can bring it back. SIGV's
   GTK ownership assumes that page is not used.
10. **GNOME accent is an enum, not a hex color.** SIGV's exact vivid color lives in
    `sigv-colors.css`; the portal gets the nearest enum (currently `blue` for `#5697ff`).
    GTK3 consumes `@define-color accent_bg_color`; GTK4/libadwaita consumes the
    `--accent-bg-color` / `--accent-color` custom properties. If `~/.config/gtk-4.0/gtk.css`
    is a symlink to the selected theme, SIGV replaces it with a wrapper that imports the
    theme and then `sigv-colors.css`; a later theme apply can recreate the symlink, so
    trigger a SIGV theme sync after changing themes with an external tool.

11. **`SlotPool` canvases are 64-byte aligned.** Do not copy an RGB image into the full
    canvas: at fractional scales the canvas can be a few bytes longer than the image
    (for example 1921x1080), and a full-slice `copy_from_slice` panics. Copy only
    `bytes.len()` and leave the alignment padding zeroed. `sigv-render` now does this and
    has a regression test for the 8_298_720 / 8_298_752 case.
12. **Do not log out of Niri with `loginctl terminate-session`.** It kills the whole
    `session-N.scope`, including `sddm-helper`. SDDM reports
    `Auth::ERROR_INTERNAL "Process crashed"` and does not restart the greeter, leaving a
    blank VT. SIGV logout now sends Niri's `Quit` action
    (`{"Quit":{"skip_confirmation":true}}`), so `niri-session` and `sddm-helper` exit
    successfully and SDDM restarts the greeter normally.
13. **Do not bind brightness keys directly to `brightnessctl`.** `brightnessctl set
    10%-` can reach 0% and black the panel. Use `sigv osd bri-up` / `bri-down`; the
    daemon clamps every brightness path to `1..=100` and shows the OSD.
14. **Do not let `sigv-settings` tests spawn the live `niri` binary.** The Displays scale
    test used to call `niri msg output eDP-1 scale 1.5`, changing the live monitor even
    though the KDL was written to a temp directory. `SettingsApp` now has an injectable
    `niri_bin`; `cfg!(test)` defaults it to `/bin/false`, and the scale test sets it
    explicitly. Run the settings suite and verify `niri msg outputs` stays at the expected
    scale.
15. **Niri allows only one `input {}` node per file.** Do not append a second managed
    `input { ... }` block to `config.kdl`; Niri rejects it with
    `duplicate node 'input', single node expected`. SIGV now writes the pointer/touchpad
    overrides to `~/.config/niri/sigv-input.kdl` and ensures
    `include optional=true "sigv-input.kdl"`. Included `input` nodes are merged by Niri.
    `input:apply_kdl` also removes the legacy in-file `// >>> sigv-input >>>` block.
    Niri's pointing-device subsections are non-merging, so `sigv-input.kdl` itself must
    repeat `scroll-factor 0.4`; otherwise its `touchpad {}` overrides the user's value.

16. **Suspend/resume can leave the first D-Bus snapshot stale.** `sigv-sys` now
    rehydrates all system domains on logind `PrepareForSleep`; if the battery pill or
    lid policy disappears after resume, restart `sigv-daemon` and inspect the daemon
    log rather than adding a battery-polling loop.

---

## 10. NiriMod installation (verified)

Upstream NiriMod `0.5.0` (commit `cacb543`) is installed user-local on the main Niri
session. The upstream installer needs a terminal type because it calls `clear` under
`set -e`; without `TERM` it exits 1 with an empty log:

```bash
TERM=xterm-256color bash install.sh --install --skip-deps
```

`--skip-deps` is safe here: `gtk4`, `libadwaita`, `python-gobject`, `python-cairo`, and
`uv` are already installed, so the installer does not invoke `pacman` or prompt for sudo.
It then:

- clones the upstream source to `~/.local/share/nirimod`;
- creates `.venv` with `uv venv --system-site-packages` and `uv sync --no-dev`;
- writes `~/.local/bin/nirimod`;
- installs `~/.local/share/applications/io.github.nirimod.desktop` and the `nirimod` icon.

`NiriMod` 0.5.0 is the CLI version string even though upstream `pyproject.toml` still says
`0.1.0`; trust the binary/commit, not the packaging version.

Install the SIGV wrapper after upstream:

```bash
./contrib/niri/install-nirimod.sh
./contrib/niri/install-nirimod.sh --dry-run        # inspect paths only
```

This adds:

- `~/.local/bin/sigv-nirimod`
- `~/.local/share/applications/io.github.nirimod.SIGV.desktop` (`NiriMod (SIGV)`)

Use **NiriMod (SIGV)**. Plain `NiriMod` / `~/.local/bin/nirimod` bypasses the staging
wrapper and can edit the generated `sigv-theme.kdl` directly.

The SIGV wrapper:

- symlinks `config.kdl` and other top-level KDL into a temporary staging directory;
- copies `sigv-theme.kdl` privately, so focus-ring/border colour edits are discarded;
- rejects concurrent wrapper instances with `flock`;
- on exit runs `sigv doctor --fix` to re-assert the SIGV include position and reloads Niri.

Verified behaviour:

- NiriMod GUI opens; Key Bindings reports **135 active bindings / 0 conflicts**.
- Opening the wrapper and closing it leaves the live `config.kdl` and `sigv-theme.kdl`
  byte-identical.
- NiriMod normalises KDL formatting (raw strings, empty blocks, `include "..." optional=true`);
  `niri validate` still passes and `sigv doctor` keeps the include at EOF.
- NiriMod's Input page does **not** expose `scroll-factor`; add it manually (or via Raw
  Config) inside the existing `input.touchpad` block:
  `scroll-factor 0.4` for the current slower feel.
- The launcher now rescans `.desktop` entries on every open, so NiriMod appears on the next
  launcher open without restarting `sigv-daemon`.
- First launch shows the upstream onboarding/Ko-fi dialogs; app settings live in
  `~/.config/nirimod/settings.json`.
- `desktop-file-validate` passes with only the upstream multi-main-category hint.
- `contrib/niri/PKGBUILD` is an optional `sigv-nirimod` package asset; it depends on the
  upstream `nirimod` package and does not vendor or rebuild it.

---

## 11. Captive Wi-Fi portals

`NetworkManager.Connectivity == 2` (`NM_CONNECTIVITY_PORTAL`) is mirrored into
`NetworkSnapshot.portal`. When the daemon sees a transition into portal state it:

1. opens `ConnectivityCheckUri` (normally `http://ping.archlinux.org/nm-check.txt`)
   through `xdg-open`, falling back to `gio open`;
2. posts a `SIGV · NETWORK / Wi-Fi Login Required` toast with the URI if opening fails.

The transition is edge-triggered, so repeated NetworkManager `PropertiesChanged`
signals do not open a tab storm. No extra polling loop is added (Zero-Idle).

## 12. S4 live acceptance (2026-12-09)

Accepted on the live main Niri session:

- low idle resource use and smooth interaction (user-observed);
- Night Light and battery/telemetry;
- scale `1.2` with `1600x900` logical size;
- trackpad `scroll-factor 0.4` frozen for S4;
- OSD volume/brightness and the `1%` backlight floor;
- Polkit authentication agent;
- launcher new-window/JUMP behavior;
- logout → SDDM and Niri startup without the hotkey prompt.

`niri validate` passes for the host, default, VM, and dev KDL; `sigv doctor` reports
**34 OK · 0 warning · 0 error · READY**. A formal `powertop`/`intel_gpu_top` capture was not
stored; Zero-Idle acceptance is based on the user's live observation.
