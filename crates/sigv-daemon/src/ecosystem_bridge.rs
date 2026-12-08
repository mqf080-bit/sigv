//! Ecosystem theme bridge syncing SIGV's live OKLCH palette and polarity into:
//! 1. `wofi` (`sigv-style.css` + `sigv-config`) for 0px architectural `cliphist` & Emoji pickers
//! 2. `qt6ct` (`colors/sigv.conf` + `qt6ct.conf` with `breeze` / `breeze-dark` icons) so Dolphin
//!    and Qt6 apps stay polarity-locked under Niri without ever touching KDE's `kdeglobals`
//! 3. `$SIGV_CONFIG_DIR/palette.env` for `slurp` screenshot borders and custom user scripts
//!
//! Strictly sandbox-safe: when `SIGV_ISOLATED=1`, all exports resolve inside the sandbox
//! `XDG_CONFIG_HOME` directory and never mutate host user configs.

use std::fs;
use std::path::{Path, PathBuf};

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
    }
}
