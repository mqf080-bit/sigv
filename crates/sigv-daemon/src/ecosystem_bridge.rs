//! Ecosystem theme bridge syncing SIGV's live OKLCH palette and polarity into:
//! 1. `wofi` (`sigv-style.css` + `sigv-config`) for 0px architectural `cliphist` & Emoji pickers
//! 2. `qt6ct` (`colors/sigv.conf` + `qt6ct.conf` with `breeze` / `breeze-dark` icons) for
//!    non-KDE Qt6 apps. KDE apps (Dolphin/Kate/Ark) still read `kdeglobals`; qt6ct does not
//!    override those apps.
//! 3. GTK3/GTK4 `sigv-colors.css` and the GNOME/GTK portal color scheme + accent, so
//!    Flatpak Firefox/Zen and native GTK apps follow SIGV polarity/chroma.
//! 4. `$SIGV_CONFIG_DIR/palette.env` for `slurp` screenshot borders and custom user scripts
//!
//! Strictly sandbox-safe: when `SIGV_ISOLATED=1`, all exports resolve inside the sandbox
//! `XDG_CONFIG_HOME` directory and never mutate host user configs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{Polarity, SigvConfig};
use sigv_render::tokens::V2Tokens;

/// Resolve the XDG config root while strictly honoring `SIGV_ISOLATED=1`.
pub fn resolve_xdg_config_root(config_dir: &Path) -> PathBuf {
    if std::env::var_os("SIGV_ISOLATED").is_some() {
        return config_dir.parent().unwrap_or(config_dir).to_path_buf();
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg);
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".config");
    }
    config_dir.parent().unwrap_or(config_dir).to_path_buf()
}

/// Synchronize `wofi`, `qt6ct`, and `palette.env` atomically whenever theme tokens change.
pub fn sync_ecosystem_themes(config: &SigvConfig, config_dir: &Path, tokens: &PolarityTokens) {
    let xdg_root = resolve_xdg_config_root(config_dir);
    let v2 = V2Tokens::from_polarity(
        tokens,
        config.theme.polarity,
        config.theme.material,
        config.theme.grain_opacity,
    );

    if config.theme.sync_wofi_theme {
        let wofi_dir = xdg_root.join("wofi");
        let css = render_wofi_css(&v2);
        let conf = render_wofi_config();
        let _ = write_if_changed(&wofi_dir.join("sigv-style.css"), &css);
        let _ = write_if_changed(&wofi_dir.join("sigv-config"), &conf);
    }

    if config.theme.sync_qt6ct_theme {
        let qt6ct_dir = xdg_root.join("qt6ct");
        let colors_path = qt6ct_dir.join("colors/sigv.conf");
        let palette_ini = render_qt6ct_color_scheme(&v2);
        let _ = write_if_changed(&colors_path, &palette_ini);

        let qt6ct_conf_path = qt6ct_dir.join("qt6ct.conf");
        let existing = fs::read_to_string(&qt6ct_conf_path).unwrap_or_default();
        let icon_theme = match config.theme.polarity {
            Polarity::Dark => "breeze-dark",
            Polarity::Light => "breeze",
        };
        let updated = upsert_qt6ct_conf(&existing, &colors_path, icon_theme);
        let _ = write_if_changed(&qt6ct_conf_path, &updated);
    }

    // GTK / portal is a separate pipeline from Qt/KDE. This is the SIGV-owned side:
    // generate GTK CSS and set the GNOME/GTK portal values used by Flatpak browsers.
    if config.theme.sync_portal_color_scheme {
        sync_gtk_theme(&xdg_root, &v2);
    }

    // Niri focus-ring / border theme snippet (included from the user's config.kdl).
    // Niri 26.04 merges included sections per-property, so this only overrides colors.
    let niri_theme = render_niri_theme(&v2);
    let _ = write_if_changed(&xdg_root.join("niri/sigv-theme.kdl"), &niri_theme);

    // KDE apps (Dolphin/Kate/Ark) read colors and icon themes from `kdeglobals`, not
    // qt6ct. Only write it when XDG_CONFIG_HOME is an isolated session sandbox; a real
    // Niri session shares `~/.config` with Plasma and must not be mutated. S4 decides
    // whether to isolate the whole session config home.
    if std::env::var_os("SIGV_ISOLATED").is_some()
        && let Some(kdeglobals) = render_sandbox_kdeglobals(&v2)
    {
        let _ = write_if_changed(&xdg_root.join("kdeglobals"), &kdeglobals);
    }

    let env_text = render_palette_env(config, &xdg_root, &v2);
    let _ = write_if_changed(&config_dir.join("palette.env"), &env_text);

    let starship_toml = render_starship_toml(&v2);
    let _ = write_if_changed(&config_dir.join("starship.toml"), &starship_toml);
}

/// Write SIGV GTK3/GTK4 color overrides and mirror polarity/accent into the GNOME/GTK
/// portal values consumed by Flatpak Firefox/Zen. `SIGV_ISOLATED` never touches host
/// `gsettings`; the sandbox only receives the CSS files.
fn sync_gtk_theme(xdg_root: &Path, v2: &V2Tokens) {
    for dir_name in ["gtk-3.0", "gtk-4.0"] {
        let dir = xdg_root.join(dir_name);
        let _ = fs::create_dir_all(&dir);
        let css = render_gtk_colors_css(v2, dir_name == "gtk-4.0");
        let _ = write_if_changed(&dir.join("sigv-colors.css"), &css);
        ensure_gtk_css_import(&dir.join("gtk.css"));
    }

    if std::env::var_os("SIGV_ISOLATED").is_none() {
        // Mirror polarity and accent into the GNOME/GTK portal off-thread so `gsettings`
        // subprocesses never block `state.lock()`, without overwriting the user's `gtk-theme`.
        let scheme = if v2.dark { "prefer-dark" } else { "prefer-light" };
        let accent = gnome_accent_for(v2.sig_vivid);
        spawn_gsettings_sync(scheme, accent);
    }
}

/// GTK4/libadwaita themes use CSS custom properties (`--accent-bg-color`) rather than
/// only GTK3's `@define-color`. nwg-look may also replace the user `gtk.css` with a
/// symlink to the selected theme, which would otherwise drop SIGV's import.
fn ensure_gtk_css_import(gtk_css: &Path) {
    let existing = fs::read_to_string(gtk_css).unwrap_or_default();
    if existing.contains("sigv-colors.css") {
        return;
    }
    let is_symlink = fs::symlink_metadata(gtk_css)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let content = if is_symlink {
        match fs::read_link(gtk_css) {
            Ok(target) => {
                let abs = if target.is_absolute() {
                    target
                } else {
                    gtk_css
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(target)
                };
                format!(
                    "@import url(\"file://{}\");\n@import 'sigv-colors.css';\n",
                    abs.display()
                )
            }
            Err(_) => "@import 'sigv-colors.css';\n".to_string(),
        }
    } else {
        let mut text = existing;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("@import 'sigv-colors.css';\n");
        text
    };
    let _ = write_if_changed(gtk_css, &content);
}

fn spawn_gsettings_sync(color_scheme: &'static str, accent_color: &'static str) {
    let _ = std::thread::Builder::new()
        .name("sigv-gsettings".into())
        .spawn(move || {
            for (key, value) in [("color-scheme", color_scheme), ("accent-color", accent_color)] {
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", key, value])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        });
}

/// GNOME 47+ only accepts a fixed accent enum; pick the nearest built-in to SIGV vivid.
fn gnome_accent_for(c: Rgba8) -> &'static str {
    const ACCENTS: [(&str, (u8, u8, u8)); 9] = [
        ("blue", (53, 132, 228)),
        ("teal", (33, 144, 164)),
        ("green", (58, 148, 74)),
        ("yellow", (200, 136, 0)),
        ("orange", (237, 91, 0)),
        ("red", (230, 45, 66)),
        ("pink", (213, 97, 153)),
        ("purple", (145, 65, 172)),
        ("slate", (111, 131, 150)),
    ];
    let mut best = ACCENTS[0].0;
    let mut best_d = u32::MAX;
    for (name, (r, g, b)) in ACCENTS {
        let dr = c.r as i32 - r as i32;
        let dg = c.g as i32 - g as i32;
        let db = c.b as i32 - b as i32;
        let d = (dr * dr + dg * dg + db * db) as u32;
        if d < best_d {
            best_d = d;
            best = name;
        }
    }
    best
}

/// GTK3/GTK4 color definitions derived from SIGV's V2 tokens. The generated file is
/// appended after the distro/theming `colors.css`, so SIGV wins without replacing the
/// theme's structural CSS.
fn render_gtk_colors_css(v2: &V2Tokens, gtk4: bool) -> String {
    let bg = rgba_hex(v2.surface_base_solid);
    let elev = rgba_hex(v2.surface_elevated_solid);
    let fg = rgba_hex(v2.text_primary);
    let fg_sec = rgba_hex(v2.text_secondary);
    let muted = rgba_hex(v2.text_muted);
    let vivid = rgba_hex(v2.sig_vivid);
    let on_vivid = rgba_hex(v2.on_vivid);
    let hair = rgba_hex(v2.border_hairline);
    let outline = rgba_hex(v2.outline);
    let gtk4_vars = if gtk4 {
        format!(
            "\n:root {{\n  --accent-blue: {vivid};\n  --accent-bg-color: {vivid};\n  --accent-fg-color: {on_vivid};\n  --accent-color: {vivid};\n}}\n"
        )
    } else {
        String::new()
    };

    format!(
        concat!(
            "/* Auto-generated by sigv-daemon. Do not edit. */\n",
            "@define-color theme_bg_color {bg};\n",
            "@define-color theme_fg_color {fg};\n",
            "@define-color theme_base_color {bg};\n",
            "@define-color theme_text_color {fg};\n",
            "@define-color theme_selected_bg_color {vivid};\n",
            "@define-color theme_selected_fg_color {on_vivid};\n",
            "@define-color theme_unfocused_bg_color {bg};\n",
            "@define-color theme_unfocused_fg_color {fg};\n",
            "@define-color theme_unfocused_text_color {fg};\n",
            "@define-color theme_unfocused_base_color {bg};\n",
            "@define-color theme_unfocused_selected_bg_color {vivid};\n",
            "@define-color theme_unfocused_selected_fg_color {on_vivid};\n",
            "@define-color insensitive_bg_color {elev};\n",
            "@define-color insensitive_fg_color {muted};\n",
            "@define-color insensitive_base_color {bg};\n",
            "@define-color borders {outline};\n",
            "@define-color unfocused_borders {hair};\n",
            "@define-color accent_color {vivid};\n",
            "@define-color accent_bg_color {vivid};\n",
            "@define-color accent_fg_color {on_vivid};\n",
            "@define-color window_bg_color {bg};\n",
            "@define-color window_fg_color {fg};\n",
            "@define-color view_bg_color {bg};\n",
            "@define-color view_fg_color {fg};\n",
            "@define-color headerbar_bg_color {elev};\n",
            "@define-color headerbar_fg_color {fg};\n",
            "@define-color headerbar_backdrop_color {bg};\n",
            "@define-color sidebar_bg_color {elev};\n",
            "@define-color sidebar_fg_color {fg};\n",
            "@define-color secondary_sidebar_bg_color {bg};\n",
            "@define-color secondary_sidebar_fg_color {fg};\n",
            "@define-color card_bg_color {elev};\n",
            "@define-color card_fg_color {fg};\n",
            "@define-color popover_bg_color {elev};\n",
            "@define-color popover_fg_color {fg};\n",
            "@define-color dialog_bg_color {elev};\n",
            "@define-color dialog_fg_color {fg};\n",
            "@define-color tooltip_bg_color {elev};\n",
            "@define-color tooltip_fg_color {fg};\n",
            "@define-color text_view_bg {bg};\n",
            "@define-color destructive_bg_color #da4453;\n",
            "@define-color destructive_fg_color #ffffff;\n",
            "@define-color error_bg_color #da4453;\n",
            "@define-color error_fg_color #ffffff;\n",
            "@define-color warning_bg_color #f67400;\n",
            "@define-color warning_fg_color #ffffff;\n",
            "@define-color success_bg_color #27ae60;\n",
            "@define-color success_fg_color #ffffff;\n",
            "@define-color link_color {vivid};\n",
            "@define-color link_visited_color {muted};\n",
            "@define-color theme_text_secondary {fg_sec};\n",
            "@define-color theme_text_muted {muted};\n",
            "{gtk4_vars}",
        ),
        bg = bg,
        elev = elev,
        fg = fg,
        fg_sec = fg_sec,
        muted = muted,
        vivid = vivid,
        on_vivid = on_vivid,
        hair = hair,
        outline = outline,
        gtk4_vars = gtk4_vars,
    )
}

/// Render an isolated-session `kdeglobals` from the matching Breeze palette, re-accented
/// with SIGV's vivid color. Returns `None` when the distro ships no Breeze scheme file.
fn render_sandbox_kdeglobals(v2: &V2Tokens) -> Option<String> {
    let source = if v2.dark {
        "/usr/share/color-schemes/BreezeDark.colors"
    } else {
        "/usr/share/color-schemes/BreezeLight.colors"
    };
    let mut text = fs::read_to_string(source).ok()?;
    let accent = format!("{},{},{}", v2.sig_vivid.r, v2.sig_vivid.g, v2.sig_vivid.b);
    // Breeze selection/focus blue and link blue -> SIGV vivid.
    text = text.replace("61,174,233", &accent);
    text = text.replace("29,153,243", &accent);
    if !text.contains("[Icons]") {
        let icon_theme = if v2.dark { "breeze-dark" } else { "breeze" };
        text.push_str(&format!("\n[Icons]\nTheme={icon_theme}\n"));
    }
    Some(text)
}

/// Render the Niri focus-ring/border color include. Keep only color properties so the
/// user's width/off settings are preserved when Niri merges the included section.
pub fn render_niri_theme(v2: &V2Tokens) -> String {
    let active = rgba_hex(v2.sig_vivid);
    let inactive = rgba_hex(v2.text_muted);
    format!(
        concat!(
            "// Auto-generated by sigv-daemon. Include after your layout block:\n",
            "// include optional=true \"sigv-theme.kdl\"\n",
            "layout {{\n",
            "    focus-ring {{\n",
            "        active-color \"{active}\"\n",
            "        inactive-color \"{inactive}\"\n",
            "    }}\n",
            "    border {{\n",
            "        active-color \"{active}\"\n",
            "        inactive-color \"{inactive}\"\n",
            "    }}\n",
            "}}\n",
        ),
        active = active,
        inactive = inactive,
    )
}

/// Render strict `0px` architectural `wofi` CSS matching SIGV's OKLCH tokens.
pub fn render_wofi_css(v2: &V2Tokens) -> String {
    let bg = rgba_css(v2.surface_base);
    let bg_hi = rgba_css(v2.zone_hi);
    let bg_deep = rgba_css(v2.zone_deep);
    let tint = rgba_css(v2.tint);
    let outline = rgba_css(v2.outline);
    let hair = rgba_css(v2.hair_soft);
    let text = rgba_hex(v2.text_primary);
    let text_sec = rgba_hex(v2.text_secondary);
    let text_muted = rgba_hex(v2.text_muted);
    let vivid = rgba_hex(v2.sig_vivid);
    let vivid_48 = rgba_css(v2.v_48);

    format!(
        concat!(
            "/* Auto-generated by sigv-daemon (SIGV 0px OKLCH wofi skin) */\n",
            "* {{\n",
            "  border-radius: 0px;\n",
            "  font-family: \"Inter\", \"JetBrains Mono\", sans-serif;\n",
            "  font-size: 13px;\n",
            "}}\n\n",
            "window {{\n",
            "  margin: 0px;\n",
            "  border: 1px solid {outline};\n",
            "  background-color: {bg};\n",
            "  color: {text};\n",
            "}}\n\n",
            "#outer-box {{\n",
            "  margin: 0px;\n",
            "  padding: 12px;\n",
            "  background-color: transparent;\n",
            "}}\n\n",
            "#input {{\n",
            "  margin: 0px 0px 10px 0px;\n",
            "  padding: 9px 12px;\n",
            "  border: 1px solid {vivid_48};\n",
            "  background-color: {bg_hi};\n",
            "  color: {text};\n",
            "  caret-color: {vivid};\n",
            "}}\n\n",
            "#input:focus {{\n",
            "  border: 1px solid {vivid};\n",
            "  box-shadow: none;\n",
            "}}\n\n",
            "#scroll {{\n",
            "  margin: 0px;\n",
            "  border-top: 1px solid {hair};\n",
            "  padding-top: 6px;\n",
            "}}\n\n",
            "#entry {{\n",
            "  padding: 8px 10px;\n",
            "  margin: 1px 0px;\n",
            "  border-left: 2px solid transparent;\n",
            "  color: {text_sec};\n",
            "  background-color: transparent;\n",
            "}}\n\n",
            "#entry:selected {{\n",
            "  background-color: {tint};\n",
            "  border-left: 2px solid {vivid};\n",
            "  color: {text};\n",
            "  outline: none;\n",
            "}}\n\n",
            "#text {{\n",
            "  margin-left: 8px;\n",
            "}}\n\n",
            "#text:selected {{\n",
            "  color: {text};\n",
            "}}\n\n",
            "#img {{\n",
            "  margin-right: 4px;\n",
            "}}\n\n",
            "scrollbar {{\n",
            "  background-color: {bg_deep};\n",
            "  min-width: 6px;\n",
            "}}\n\n",
            "scrollbar slider {{\n",
            "  background-color: {text_muted};\n",
            "  min-width: 6px;\n",
            "}}\n"
        ),
        outline = outline,
        bg = bg,
        bg_hi = bg_hi,
        bg_deep = bg_deep,
        tint = tint,
        hair = hair,
        text = text,
        text_sec = text_sec,
        text_muted = text_muted,
        vivid = vivid,
        vivid_48 = vivid_48,
    )
}

fn render_wofi_config() -> String {
    concat!(
        "# Auto-generated by sigv-daemon (SIGV wofi config)\n",
        "width=580\n",
        "height=420\n",
        "location=center\n",
        "insensitive=true\n",
        "allow_images=true\n",
        "image_size=24\n",
        "matching=contains\n",
        "no_actions=true\n",
        "hide_scroll=false\n",
    )
    .to_string()
}

/// Render a 21-role `qt6ct` `QPalette` color scheme calibrated to SIGV's OKLCH polarity tokens.
/// Keeps Dolphin and Qt6 applications locked cleanly to SIGV without mutating KDE `kdeglobals`.
pub fn render_qt6ct_color_scheme(v2: &V2Tokens) -> String {
    let base = v2.surface_base_solid;
    let elev = v2.surface_elevated_solid;
    let alt = if v2.dark {
        blend_rgb(base, elev, 0.55)
    } else {
        blend_rgb(base, Rgba8::rgb(228, 233, 241), 0.55)
    };
    let btn = elev;
    let light = if v2.dark {
        blend_rgb(elev, Rgba8::rgb(255, 255, 255), 0.14)
    } else {
        Rgba8::rgb(255, 255, 255)
    };
    let midlight = blend_rgb(elev, light, 0.50);
    let dark = if v2.dark {
        blend_rgb(base, Rgba8::rgb(0, 0, 0), 0.35)
    } else {
        blend_rgb(base, Rgba8::rgb(14, 18, 26), 0.18)
    };
    let mid = blend_rgb(elev, dark, 0.50);
    let shadow = if v2.dark {
        Rgba8::rgb(4, 6, 9)
    } else {
        blend_rgb(base, Rgba8::rgb(14, 18, 26), 0.32)
    };
    let text = v2.text_primary;
    let muted = v2.text_muted;
    let vivid = v2.sig_vivid;
    let on_vivid = v2.on_vivid;
    let sec = v2.sig_secondary;
    let inactive_hl = blend_rgb(elev, vivid, 0.28);

    // QPalette::ColorRole order (21 roles: WindowText..Accent)
    let fmt_roles = |roles: [Rgba8; 21]| -> String {
        roles
            .iter()
            .map(|c| format!("#ff{:02x}{:02x}{:02x}", c.r, c.g, c.b))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let active = [
        text,     // 0 WindowText
        btn,      // 1 Button
        light,    // 2 Light
        midlight, // 3 Midlight
        dark,     // 4 Dark
        mid,      // 5 Mid
        text,     // 6 Text
        text,     // 7 BrightText
        text,     // 8 ButtonText
        base,     // 9 Base
        base,     // 10 Window
        shadow,   // 11 Shadow
        vivid,    // 12 Highlight
        on_vivid, // 13 HighlightedText
        vivid,    // 14 Link
        sec,      // 15 LinkVisited
        alt,      // 16 AlternateBase
        base,     // 17 NoRole
        elev,     // 18 ToolTipBase
        text,     // 19 ToolTipText
        muted,    // 20 PlaceholderText
    ];
    let disabled = [
        muted,
        btn,
        light,
        midlight,
        dark,
        mid,
        muted,
        muted,
        muted,
        base,
        base,
        shadow,
        inactive_hl,
        muted,
        muted,
        muted,
        alt,
        base,
        elev,
        muted,
        muted,
    ];
    let inactive = [
        text,
        btn,
        light,
        midlight,
        dark,
        mid,
        text,
        text,
        text,
        base,
        base,
        shadow,
        inactive_hl,
        text,
        vivid,
        sec,
        alt,
        base,
        elev,
        text,
        muted,
    ];

    format!(
        "[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
        fmt_roles(active),
        fmt_roles(disabled),
        fmt_roles(inactive),
    )
}

/// Update `[Appearance]` keys inside `qt6ct.conf` while preserving all unrelated user sections.
pub fn upsert_qt6ct_conf(existing: &str, color_scheme_path: &Path, icon_theme: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut in_appearance = false;
    let mut seen_appearance = false;
    let mut set_custom = false;
    let mut set_scheme = false;
    let mut set_icon = false;

    let scheme_val = color_scheme_path.display().to_string();

    for raw in existing.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_appearance {
                if !set_custom {
                    lines.push("custom_palette=true".into());
                }
                if !set_scheme {
                    lines.push(format!("color_scheme_path={scheme_val}"));
                }
                if !set_icon {
                    lines.push(format!("icon_theme={icon_theme}"));
                }
            }
            in_appearance = trimmed.eq_ignore_ascii_case("[Appearance]");
            if in_appearance {
                seen_appearance = true;
            }
            lines.push(raw.to_string());
            continue;
        }

        if in_appearance && let Some((k, _)) = trimmed.split_once('=') {
            match k.trim() {
                "custom_palette" => {
                    lines.push("custom_palette=true".into());
                    set_custom = true;
                    continue;
                }
                "color_scheme_path" => {
                    lines.push(format!("color_scheme_path={scheme_val}"));
                    set_scheme = true;
                    continue;
                }
                "icon_theme" => {
                    lines.push(format!("icon_theme={icon_theme}"));
                    set_icon = true;
                    continue;
                }
                _ => {}
            }
        }
        lines.push(raw.to_string());
    }

    if in_appearance {
        if !set_custom {
            lines.push("custom_palette=true".into());
        }
        if !set_scheme {
            lines.push(format!("color_scheme_path={scheme_val}"));
        }
        if !set_icon {
            lines.push(format!("icon_theme={icon_theme}"));
        }
    } else if !seen_appearance {
        if !lines.is_empty() && !lines.last().is_some_and(String::is_empty) {
            lines.push(String::new());
        }
        lines.push("[Appearance]".into());
        lines.push("style=Fusion".into());
        lines.push("custom_palette=true".into());
        lines.push(format!("color_scheme_path={scheme_val}"));
        lines.push(format!("icon_theme={icon_theme}"));
        lines.push("standard_dialogs=xdgdesktopportal".into());
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn render_palette_env(config: &SigvConfig, xdg_root: &Path, v2: &V2Tokens) -> String {
    let pol = match config.theme.polarity {
        Polarity::Dark => "dark",
        Polarity::Light => "light",
    };
    let wofi_style = xdg_root.join("wofi/sigv-style.css");
    let wofi_conf = xdg_root.join("wofi/sigv-config");
    let slurp_bg = format!(
        "#{:02x}{:02x}{:02x}55",
        v2.surface_base_solid.r, v2.surface_base_solid.g, v2.surface_base_solid.b
    );
    let slurp_border = format!(
        "#{:02x}{:02x}{:02x}ff",
        v2.sig_vivid.r, v2.sig_vivid.g, v2.sig_vivid.b
    );
    format!(
        concat!(
            "# Auto-generated by sigv-daemon\n",
            "SIGV_POLARITY={pol}\n",
            "SIGV_VIVID_HEX={vivid}\n",
            "SIGV_BG_HEX={bg}\n",
            "SIGV_TEXT_HEX={text}\n",
            "SIGV_SLURP_BG={slurp_bg}\n",
            "SIGV_SLURP_BORDER={slurp_border}\n",
            "SIGV_WOFI_STYLE={wofi_style}\n",
            "SIGV_WOFI_CONFIG={wofi_conf}\n",
        ),
        pol = pol,
        vivid = rgba_hex(v2.sig_vivid),
        bg = rgba_hex(v2.surface_base_solid),
        text = rgba_hex(v2.text_primary),
        slurp_bg = slurp_bg,
        slurp_border = slurp_border,
        wofi_style = wofi_style.display(),
        wofi_conf = wofi_conf.display(),
    )
}

/// Generate a SIGV-themed Starship prompt (`~/.config/sigv/starship.toml`) using the live
/// OKLCH `sig_vivid` and `sig_secondary` accents while relying on terminal-native `bold` /
/// `dimmed` foreground styles so text stays readable over translucent terminals in any theme.
pub fn render_starship_toml(v2: &V2Tokens) -> String {
    let vivid = rgba_hex(v2.sig_vivid);
    let secondary = rgba_hex(v2.sig_secondary);
    let tertiary = rgba_hex(v2.sig_tertiary);
    format!(
        r#"# Generated by sigv-daemon (ecosystem_bridge) — tracks live SIGV OKLCH chroma tokens.
# Activate automatically via fish (when ~/.config/starship.toml is absent), or manually:
#   set -gx STARSHIP_CONFIG ~/.config/sigv/starship.toml

"$schema" = 'https://starship.rs/config-schema.json'

palette = "sigv"
add_newline = true
command_timeout = 500

format = """\
[■](sig_vivid) \
$username\
$hostname\
$directory\
$git_branch\
$git_state\
$git_status\
$rust\
$python\
$nodejs\
$golang\
$nix_shell\
$status\
$character"""

right_format = """$cmd_duration$jobs"""

[palettes.sigv]
sig_vivid = "{vivid}"
sig_secondary = "{secondary}"
sig_tertiary = "{tertiary}"

[character]
success_symbol = "[❯](bold)"
error_symbol = "[❯](bold red)"
vimcmd_symbol = "[❮](bold sig_tertiary)"

[status]
disabled = false
format = "[·](dimmed) [×$status]($style) "
style = "bold red"

[username]
show_always = false
format = "[$user]($style)[@](dimmed)"
style_user = "dimmed"
style_root = "bold red"

[hostname]
ssh_only = true
ssh_symbol = ""
format = "[$hostname]($style) [·](dimmed) "
style = "sig_tertiary"

[directory]
format = "[$path]($style)[$read_only]($read_only_style) "
style = "bold"
read_only = " RO"
read_only_style = "red"
truncation_length = 4
truncation_symbol = "…/"
fish_style_pwd_dir_length = 1

[git_branch]
symbol = ""
format = "[·](dimmed) [$branch]($style) "
style = "sig_secondary"

[git_state]
format = "[$state( $progress_current/$progress_total)]($style) "
style = "bold sig_tertiary"

[git_status]
format = "([$all_status$ahead_behind]($style) )"
style = "sig_vivid"
conflicted = "!"
ahead = "↑${{count}}"
behind = "↓${{count}}"
diverged = "↑${{ahead_count}}↓${{behind_count}}"
untracked = "?"
stashed = "$"
modified = "*"
staged = "+"
renamed = "»"
deleted = "×"

[rust]
symbol = "rs "
format = "[·](dimmed) [$symbol$version]($style) "
style = "dimmed"

[python]
symbol = "py "
format = "[·](dimmed) [$symbol$version( \\($virtualenv\\))]($style) "
style = "dimmed"

[nodejs]
symbol = "node "
format = "[·](dimmed) [$symbol$version]($style) "
style = "dimmed"

[golang]
symbol = "go "
format = "[·](dimmed) [$symbol$version]($style) "
style = "dimmed"

[nix_shell]
symbol = "nix"
format = "[·](dimmed) [$symbol( $name)]($style) "
style = "dimmed"

[cmd_duration]
min_time = 2000
format = "[· $duration]($style)"
style = "dimmed"

[jobs]
symbol = "▪"
format = " [$symbol$number]($style)"
style = "sig_tertiary"
"#
    )
}

fn write_if_changed(target: &Path, content: &str) -> std::io::Result<bool> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::read_to_string(target).ok().as_deref() == Some(content) {
        return Ok(false);
    }
    let tmp = target.with_extension("sigv.tmp");
    fs::write(&tmp, content)?;
    fs::rename(&tmp, target)?;
    Ok(true)
}

fn blend_rgb(a: Rgba8, b: Rgba8, t: f32) -> Rgba8 {
    let t = t.clamp(0.0, 1.0);
    let mix =
        |x: u8, y: u8| -> u8 { ((f32::from(x) * (1.0 - t) + f32::from(y) * t).round()) as u8 };
    Rgba8::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

fn rgba_hex(c: Rgba8) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn rgba_css(c: Rgba8) -> String {
    if c.a == 255 {
        rgba_hex(c)
    } else {
        format!("rgba({}, {}, {}, {:.3})", c.r, c.g, c.b, c.a as f32 / 255.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigv_chroma::{ChromaScheme, static_preset};

    #[test]
    fn generates_zero_radius_wofi_and_qt6ct_conf_preserving_user_sections() {
        let bundle = static_preset(ChromaScheme::Vivid);
        let cfg = SigvConfig::default();
        let v2 = V2Tokens::from_polarity(
            &bundle.dark,
            cfg.theme.polarity,
            cfg.theme.material,
            cfg.theme.grain_opacity,
        );
        let css = render_wofi_css(&v2);
        assert!(css.contains("border-radius: 0px;"));
        assert!(css.contains("#entry:selected"));

        let pal = render_qt6ct_color_scheme(&v2);
        assert!(pal.starts_with("[ColorScheme]\nactive_colors=#ff"));

        let existing = "[Fonts]\nfixed=\"JetBrains Mono,10\"\n\n[Appearance]\nstyle=kvantum\nicon_theme=Adwaita\n";
        let updated = upsert_qt6ct_conf(existing, Path::new("/tmp/sigv.conf"), "breeze-dark");
        assert!(updated.contains("[Fonts]\nfixed=\"JetBrains Mono,10\""));
        assert!(updated.contains("style=kvantum"));
        assert!(updated.contains("custom_palette=true"));
        assert!(updated.contains("color_scheme_path=/tmp/sigv.conf"));
        assert!(updated.contains("icon_theme=breeze-dark"));

        let niri = render_niri_theme(&v2);
        assert!(niri.contains("layout {"));
        assert!(niri.contains("focus-ring {"));
        assert!(niri.contains("active-color \"#"));
        assert!(niri.contains("inactive-color \"#"));
        assert!(niri.contains("border {"));

        if let Some(kdeglobals) = render_sandbox_kdeglobals(&v2) {
            assert!(kdeglobals.contains("[Colors:Window]"));
            assert!(kdeglobals.contains("[Icons]"));
            assert!(kdeglobals.contains("Theme=breeze-dark"));
            assert!(!kdeglobals.contains("61,174,233"));
        }

        let gtk3 = render_gtk_colors_css(&v2, false);
        assert!(gtk3.contains("@define-color theme_selected_bg_color"));
        assert!(gtk3.contains(&rgba_hex(v2.sig_vivid)));
        assert!(gtk3.contains("@define-color accent_bg_color"));
        assert!(!gtk3.contains("--accent-bg-color"));

        let gtk4 = render_gtk_colors_css(&v2, true);
        assert!(gtk4.contains(&format!(
            "--accent-bg-color: {};",
            rgba_hex(v2.sig_vivid)
        )));
        assert!(gtk4.contains(&format!("--accent-color: {};", rgba_hex(v2.sig_vivid))));
        assert_eq!(gnome_accent_for(Rgba8::rgb(86, 151, 255)), "blue");
        assert_eq!(gnome_accent_for(Rgba8::rgb(33, 144, 164)), "teal");

        let starship = render_starship_toml(&v2);
        assert!(starship.contains("palette = \"sigv\""));
        assert!(starship.contains("[palettes.sigv]"));
        assert!(starship.contains(&format!("sig_vivid = \"{}\"", rgba_hex(v2.sig_vivid))));
        assert!(starship.contains(&format!(
            "sig_secondary = \"{}\"",
            rgba_hex(v2.sig_secondary)
        )));
        assert!(starship.contains(&format!(
            "sig_tertiary = \"{}\"",
            rgba_hex(v2.sig_tertiary)
        )));
    }

    #[cfg(unix)]
    #[test]
    fn gtk4_theme_symlink_is_replaced_with_an_import_wrapper() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!(
            "sigv-gtk-css-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let theme = root.join("theme.css");
        fs::write(&theme, "@import url('libadwaita.css');\n").unwrap();
        let gtk_css = root.join("gtk.css");
        symlink(&theme, &gtk_css).unwrap();

        ensure_gtk_css_import(&gtk_css);

        let text = fs::read_to_string(&gtk_css).unwrap();
        assert!(text.contains("@import url(\"file://"));
        assert!(text.contains("@import 'sigv-colors.css';"));
        assert!(!fs::symlink_metadata(&gtk_css).unwrap().file_type().is_symlink());
        let _ = fs::remove_dir_all(&root);
    }
}
