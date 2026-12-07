# SIGV ↔ `eww` Hybrid Widget Bridge

SIGV keeps its 3 native Zero-Idle corner-staggered desktop widgets (`Clock`, `Agenda`, `Album`), while also providing a first-class **`SIGV ↔ eww`** bridge so you can author custom Wayland desktop widgets in a few lines of `.yuck` / `.scss`.

## How It Works

1. **Automatic OKLCH Token Export (`sigv-tokens.scss`)**
   - Whenever your wallpaper, polarity (`dark`/`light`), material (`blur`/`matte`), or Chroma scheme changes, `sigv-daemon` atomically writes `$XDG_CONFIG_HOME/eww/sigv-tokens.scss` (or `~/.config/eww/sigv-tokens.scss`).
   - Import it at the top of your `eww.scss`:
     ```scss
     @import "sigv-tokens.scss";
     ```
2. **Zero-Idle Push State Variables (`eww update`)**
   - When an `eww` daemon is already running for that config directory, `sigv-daemon` pushes live state changes without polling:
     - `sigv_polarity` (`"dark"` | `"light"`)
     - `sigv_material` (`"blur"` | `"matte"`)
     - `sigv_vivid`, `sigv_bg`, `sigv_text`
     - `sigv_occluded` (`true` | `false`) — use this to dim custom widgets to `0.42` opacity when windows cover the desktop
     - `sigv_dashboard`, `sigv_locked` (`true` | `false`)
3. **Managed Window Auto-Hide on Dashboard / Lock**
   - Add any `eww` window name (e.g., `sigv-eww-status`) to `eww_managed_windows` in `~/.config/sigv/widgets.toml` (or in **`sigv-settings → Widgets`**) and SIGV will automatically close it while `sigv-dashboard` or `sigv-lock` is open and reopen it afterward.

## Quick Setup

Either click **`INSTALL STARTER`** inside **`sigv-settings → Widgets`**, or copy manually:

```bash
mkdir -p ~/.config/eww
cp contrib/eww/eww.yuck contrib/eww/eww.scss ~/.config/eww/
eww daemon && eww open sigv-eww-status
```
