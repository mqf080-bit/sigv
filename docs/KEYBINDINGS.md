# SIGV / Niri keybindings

`Mod` is **Super** in a normal Niri session. These are the shortcuts shipped in
`contrib/niri/sigv-session.kdl`; the full source of truth is
`~/.config/niri/config.kdl`.

## Shell surfaces

| Shortcut | Action |
|---|---|
| `Mod+Space` | SIGV launcher |
| `Mod+A` | Dashboard |
| `Mod+N` | Inbox |
| `Mod+C` | Control center |
| `Mod+B` | Toggle bar form |
| `Mod+Shift+W` | Toggle widget style |
| `Mod+Shift+M` | Media player |
| `Mod+I` | SIGV Settings |
| `Mod+Shift+L` | Lock screen |
| `Mod+O` | Overview |
| `Mod+Shift+Slash` | Niri hotkey overlay |

## Applications and tools

| Shortcut | Action |
|---|---|
| `Mod+T` | kitty terminal (fish + starship) |
| `Mod+E` | Dolphin |
| `Mod+V` | Clipboard history |
| `Mod+Period` | Emoji picker |
| `Mod+Shift+C` | Color picker |
| `Mod+S` | Screenshot region |
| `Mod+Shift+S` | Screenshot full screen |
| `Mod+Ctrl+S` | Screenshot edit (Swappy) |
| `Print` | Niri screenshot |
| `Ctrl+Print` | Niri screenshot screen |
| `Alt+Print` | Niri screenshot window |

## Hardware keys

| Key | Action |
|---|---|
| `XF86AudioRaiseVolume` | SIGV OSD volume up |
| `XF86AudioLowerVolume` | SIGV OSD volume down |
| `XF86AudioMute` | SIGV OSD mute |
| `XF86AudioMicMute` | Toggle microphone mute |
| `XF86AudioPlay` / `Stop` / `Prev` / `Next` | MPRIS playback |
| `XF86MonBrightnessUp` / `Down` | SIGV OSD brightness (1% floor) |

## Focus and movement

| Shortcut | Action |
|---|---|
| `Mod+Left` / `Mod+H` | Focus column left |
| `Mod+Right` / `Mod+L` | Focus column right |
| `Mod+Down` / `Mod+J` | Focus window down |
| `Mod+Up` / `Mod+K` | Focus window up |
| `Mod+Ctrl+Left` / `Mod+Ctrl+H` | Move column left |
| `Mod+Ctrl+Right` / `Mod+Ctrl+L` | Move column right |
| `Mod+Ctrl+Down` / `Mod+Ctrl+J` | Move window down |
| `Mod+Ctrl+Up` / `Mod+Ctrl+K` | Move window up |
| `Mod+Home` / `Mod+End` | First / last column |
| `Mod+Ctrl+Home` / `Mod+Ctrl+End` | Move column first / last |
| `Mod+Shift+Left/Right/Up/Down` | Focus monitor in that direction |
| `Mod+Shift+Ctrl+Left/Right/Up/Down` | Move column to monitor |
| `Mod+Page_Down` / `Mod+Page_Up` | Focus workspace down / up |
| `Mod+U` / `Mod+Shift+U` | Focus workspace down / move workspace down |
| `Mod+Shift+Page_Down` / `Mod+Shift+Page_Up` | Move workspace down / up |

## Workspaces

| Shortcut | Action |
|---|---|
| `Mod+1` … `Mod+9` | Focus workspace 1–9 |
| `Mod+Ctrl+1` … `Mod+Ctrl+9` | Move column to workspace 1–9 |
| `Mod+WheelScrollDown` / `Up` | Focus workspace down / up |
| `Mod+Ctrl+WheelScrollDown` / `Up` | Move column to workspace down / up |

## Columns and windows

| Shortcut | Action |
|---|---|
| `Mod+Q` | Close window |
| `Mod+R` | Cycle preset column width |
| `Mod+Shift+R` | Cycle preset width backwards |
| `Mod+Ctrl+Shift+R` | Cycle preset window height |
| `Mod+Ctrl+R` | Reset window height |
| `Mod+F` | Maximize column |
| `Mod+Shift+F` | Fullscreen window |
| `Mod+M` | Maximize window to edges |
| `Mod+Ctrl+F` | Expand column to available width |
| `Mod+Ctrl+C` | Center visible columns |
| `Mod+Minus` / `Mod+Equal` | Column width -10% / +10% |
| `Mod+Shift+Minus` / `Mod+Shift+Equal` | Window height -10% / +10% |
| `Mod+Alt+V` | Toggle floating |
| `Mod+Shift+V` | Switch focus floating/tiling |
| `Mod+W` | Toggle tabbed column |
| `Mod+BracketLeft` / `Mod+BracketRight` | Consume/expel window left/right |
| `Mod+Comma` | Consume window into column |
| `Mod+Shift+Period` | Expel window from column |

## Session

| Shortcut | Action |
|---|---|
| `Mod+Escape` | Toggle keyboard shortcuts inhibitor |
| `Mod+Shift+E` | Quit Niri (confirmation) |
| `Ctrl+Alt+Delete` | Quit Niri (confirmation) |
| `Mod+Shift+P` | Power off monitors |
| `Super+Alt+L` | Lock screen (alternate) |
| `Super+Alt+S` | Toggle Orca screen reader |

## Customizing

The SIGV defaults live in `contrib/niri/sigv-session.kdl`. For an existing config:

```bash
./update.sh --sync-binds --restart
niri msg action load-config-file
```

This replaces only the top-level `binds {}` block and keeps outputs, input, layout,
and window rules. For individual edits, use **NiriMod (SIGV)** if installed, or edit
`~/.config/niri/config.kdl` and reload with `niri msg action load-config-file`.
