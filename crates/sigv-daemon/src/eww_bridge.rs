//! Hybrid `SIGV <-> eww` token export and occlusion-sync bridge (Milestone S3, Option A).
//!
//! Responsibilities:
//! - Atomically writes `$XDG_CONFIG_HOME/eww/sigv-tokens.scss` whenever wallpaper chroma,
//!   polarity, or material changes so user-authored `eww` widgets stay 100% calibrated to
//!   SIGV's OKLCH tokens and `0px` architectural geometry.
//! - Strictly respects `SIGV_ISOLATED=1` by redirecting token export inside the sandbox
//!   config directory (`<sandbox>/config/eww`) rather than touching host `~/.config/eww`.
//! - Coalesces `eww --config <dir> update ...` and managed window hide/show transitions onto
//!   a Zero-Idle `Condvar` background worker that only talks to an already-running `eww` daemon.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use sigv_chroma::{PolarityTokens, Rgba8};
use sigv_config::{Material, Polarity, SigvConfig};
use sigv_render::tokens::V2Tokens;

#[derive(Debug, Clone, PartialEq, Eq)]
struct EwwSyncJob {
    eww_dir: PathBuf,
    polarity: String,
    material: String,
    vivid_hex: String,
    bg_css: String,
    text_hex: String,
    occluded: bool,
    dashboard_open: bool,
    locked: bool,
    sync_occlusion: bool,
    managed_windows: Vec<String>,
}

/// Zero-Idle coalescing bridge synchronizing SIGV tokens and occlusion state into `eww`.
#[derive(Debug, Default)]
pub struct EwwBridge {
    last_written_dir: Option<PathBuf>,
    last_written_scss: Option<String>,
    last_job: Option<EwwSyncJob>,
    worker: Option<Arc<(Mutex<Option<EwwSyncJob>>, Condvar)>>,
}

impl EwwBridge {
    /// Export `sigv-tokens.scss` atomically and push updated theme variables to an active `eww` daemon.
    pub fn sync_theme(
        &mut self,
        config: &SigvConfig,
        config_dir: &Path,
        tokens: &PolarityTokens,
        occluded: bool,
        dashboard_open: bool,
        locked: bool,
    ) {
        if !config.widgets.eww_bridge_enabled {
            return;
        }
        let eww_dir = resolve_eww_config_dir(config, config_dir);
        let scss = render_eww_tokens_scss(config, tokens);

        let needs_write = self.last_written_dir.as_ref() != Some(&eww_dir)
            || self.last_written_scss.as_deref() != Some(scss.as_str());
        if needs_write {
            match write_eww_tokens_atomic(&eww_dir, &scss) {
                Ok(_) => {
                    self.last_written_dir = Some(eww_dir.clone());
                    self.last_written_scss = Some(scss);
                }
                Err(err) => {
                    eprintln!(
                        "[sigv-eww] failed to write {}: {err}",
                        eww_dir.join("sigv-tokens.scss").display()
                    );
                }
            }
        }

        self.queue_eww_cli_sync(config, &eww_dir, tokens, occluded, dashboard_open, locked);
    }

    /// Synchronize occlusion auto-sleep, Dashboard, and Lock state into a running `eww` daemon.
    pub fn sync_occlusion(
        &mut self,
        config: &SigvConfig,
        config_dir: &Path,
        tokens: &PolarityTokens,
        occluded: bool,
        dashboard_open: bool,
        locked: bool,
    ) {
        if !config.widgets.eww_bridge_enabled || !config.widgets.eww_sync_occlusion {
            return;
        }
        let eww_dir = resolve_eww_config_dir(config, config_dir);
        self.queue_eww_cli_sync(config, &eww_dir, tokens, occluded, dashboard_open, locked);
    }

    fn queue_eww_cli_sync(
        &mut self,
        config: &SigvConfig,
        eww_dir: &Path,
        tokens: &PolarityTokens,
        occluded: bool,
        dashboard_open: bool,
        locked: bool,
    ) {
        // Never spawn `eww` CLI calls when no `eww.yuck` configuration exists yet.
        if !eww_dir.join("eww.yuck").is_file() {
            return;
        }
        let v2 = V2Tokens::from_polarity(
            tokens,
            config.theme.polarity,
            config.theme.material,
            config.theme.grain_opacity,
        );
        let job = EwwSyncJob {
            eww_dir: eww_dir.to_path_buf(),
            polarity: match config.theme.polarity {
                Polarity::Dark => "dark".into(),
                Polarity::Light => "light".into(),
            },
            material: match config.theme.material {
                Material::Blur => "blur".into(),
                Material::Matte => "matte".into(),
            },
            vivid_hex: rgba_hex(v2.sig_vivid),
            bg_css: rgba_css(v2.surface_base),
            text_hex: rgba_hex(v2.text_primary),
            occluded,
            dashboard_open,
            locked,
            sync_occlusion: config.widgets.eww_sync_occlusion,
            managed_windows: config.widgets.eww_managed_windows.clone(),
        };
        if self.last_job.as_ref() == Some(&job) {
            return;
        }
        self.last_job = Some(job.clone());

        let slot = self.ensure_worker();
        if let Ok(mut pending) = slot.0.lock() {
            *pending = Some(job);
            slot.1.notify_one();
        }
    }

    fn ensure_worker(&mut self) -> Arc<(Mutex<Option<EwwSyncJob>>, Condvar)> {
        if let Some(w) = &self.worker {
            return Arc::clone(w);
        }
        let slot = Arc::new((Mutex::new(None::<EwwSyncJob>), Condvar::new()));
        let slot_bg = Arc::clone(&slot);
        let _ = thread::Builder::new()
            .name("sigv-eww-bridge".into())
            .spawn(move || {
                let mut prev_hidden: Option<bool> = None;
                loop {
                    let job = {
                        let Ok(mut guard) = slot_bg.0.lock() else {
                            return;
                        };
                        while guard.is_none() {
                            match slot_bg.1.wait(guard) {
                                Ok(g) => guard = g,
                                Err(_) => return,
                            }
                        }
                        guard.take()
                    };
                    if let Some(job) = job {
                        prev_hidden = apply_eww_cli_job(&job, prev_hidden);
                    }
                }
            });
        self.worker = Some(Arc::clone(&slot));
        slot
    }
}

/// Resolve the target `eww` configuration directory while strictly honoring sandbox isolation.
pub fn resolve_eww_config_dir(config: &SigvConfig, config_dir: &Path) -> PathBuf {
    if let Some(custom) = &config.widgets.eww_config_dir {
        return custom.clone();
    }
    if std::env::var_os("SIGV_ISOLATED").is_some() {
        return config_dir
            .parent()
            .unwrap_or(config_dir)
            .join("eww");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("eww");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".config/eww");
    }
    config_dir.parent().unwrap_or(config_dir).join("eww")
}

/// Render SIGV's active OKLCH tokens and architectural geometry constants as SCSS variables.
pub fn render_eww_tokens_scss(config: &SigvConfig, tokens: &PolarityTokens) -> String {
    let v2 = V2Tokens::from_polarity(
        tokens,
        config.theme.polarity,
        config.theme.material,
        config.theme.grain_opacity,
    );
    let polarity = match config.theme.polarity {
        Polarity::Dark => "dark",
        Polarity::Light => "light",
    };
    let material = match config.theme.material {
        Material::Blur => "blur",
        Material::Matte => "matte",
    };

    format!(
        concat!(
            "// Auto-generated by sigv-daemon (SIGV <-> eww bridge). Do not edit manually.\n",
            "// Import this file in your eww.scss: `@import \"sigv-tokens.scss\";`\n\n",
            "$sigv-polarity: \"{polarity}\";\n",
            "$sigv-material: \"{material}\";\n",
            "$sigv-radius: 0px;\n",
            "$sigv-grain-opacity: {grain:.3};\n",
            "$sigv-display-font: \"{font}\";\n\n",
            "$sigv-bg: {bg};\n",
            "$sigv-bg-solid: {bg_solid};\n",
            "$sigv-bg-hi: {bg_hi};\n",
            "$sigv-bg-deep: {bg_deep};\n",
            "$sigv-elev-sub: {elev_sub};\n",
            "$sigv-tint: {tint};\n\n",
            "$sigv-border: {border};\n",
            "$sigv-hair-soft: {hair_soft};\n",
            "$sigv-outline: {outline};\n\n",
            "$sigv-text: {text};\n",
            "$sigv-text-secondary: {text_sec};\n",
            "$sigv-text-muted: {text_muted};\n",
            "$sigv-on-vivid: {on_vivid};\n\n",
            "$sigv-vivid: {vivid};\n",
            "$sigv-vivid-48: {vivid_48};\n",
            "$sigv-vivid-fill: {vivid_fill};\n",
            "$sigv-secondary: {secondary};\n",
            "$sigv-tertiary: {tertiary};\n"
        ),
        polarity = polarity,
        material = material,
        grain = config.theme.grain_opacity,
        font = config.theme.display_font,
        bg = rgba_css(v2.surface_base),
        bg_solid = rgba_hex(v2.surface_base_solid),
        bg_hi = rgba_css(v2.zone_hi),
        bg_deep = rgba_css(v2.zone_deep),
        elev_sub = rgba_css(v2.elev_sub),
        tint = rgba_css(v2.tint),
        border = rgba_css(v2.border_hairline),
        hair_soft = rgba_css(v2.hair_soft),
        outline = rgba_css(v2.outline),
        text = rgba_hex(v2.text_primary),
        text_sec = rgba_hex(v2.text_secondary),
        text_muted = rgba_hex(v2.text_muted),
        on_vivid = rgba_hex(v2.on_vivid),
        vivid = rgba_hex(v2.sig_vivid),
        vivid_48 = rgba_css(v2.v_48),
        vivid_fill = rgba_css(v2.v_fill),
        secondary = rgba_hex(v2.sig_secondary),
        tertiary = rgba_hex(v2.sig_tertiary),
    )
}

/// Atomically write `sigv-tokens.scss` into `eww_dir`, skipping disk I/O when unchanged.
pub fn write_eww_tokens_atomic(eww_dir: &Path, scss: &str) -> std::io::Result<bool> {
    fs::create_dir_all(eww_dir)?;
    let target = eww_dir.join("sigv-tokens.scss");
    if fs::read_to_string(&target).ok().as_deref() == Some(scss) {
        return Ok(false);
    }
    let tmp = eww_dir.join(".sigv-tokens.scss.tmp");
    fs::write(&tmp, scss)?;
    fs::rename(&tmp, &target)?;
    Ok(true)
}

fn apply_eww_cli_job(job: &EwwSyncJob, prev_hidden: Option<bool>) -> Option<bool> {
    // Only talk to an already-running `eww` daemon for `job.eww_dir`; never auto-start one.
    let alive = Command::new("eww")
        .arg("--config")
        .arg(&job.eww_dir)
        .arg("ping")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !alive {
        return prev_hidden;
    }

    let _ = Command::new("eww")
        .arg("--config")
        .arg(&job.eww_dir)
        .arg("update")
        .arg(format!("sigv_polarity={}", job.polarity))
        .arg(format!("sigv_material={}", job.material))
        .arg(format!("sigv_vivid={}", job.vivid_hex))
        .arg(format!("sigv_bg={}", job.bg_css))
        .arg(format!("sigv_text={}", job.text_hex))
        .arg(format!("sigv_occluded={}", job.occluded))
        .arg(format!("sigv_dashboard={}", job.dashboard_open))
        .arg(format!("sigv_locked={}", job.locked))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if !job.sync_occlusion || job.managed_windows.is_empty() {
        return prev_hidden;
    }

    let should_hide = job.locked || job.dashboard_open;
    if prev_hidden != Some(should_hide) {
        let subcmd = if should_hide { "close" } else { "open" };
        for win in &job.managed_windows {
            let trimmed = win.trim();
            if trimmed.is_empty() {
                continue;
            }
            let _ = Command::new("eww")
                .arg("--config")
                .arg(&job.eww_dir)
                .arg(subcmd)
                .arg(trimmed)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    Some(should_hide)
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
    fn renders_zero_radius_oklch_scss_and_writes_atomically() {
        let tmp = std::env::temp_dir().join(format!("sigv-eww-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let mut cfg = SigvConfig::default();
        let bundle = static_preset(ChromaScheme::Vivid);
        let dark_scss = render_eww_tokens_scss(&cfg, &bundle.dark);
        assert!(dark_scss.contains("$sigv-radius: 0px;"));
        assert!(dark_scss.contains("$sigv-polarity: \"dark\";"));
        assert!(dark_scss.contains("$sigv-vivid: #"));

        assert!(write_eww_tokens_atomic(&tmp, &dark_scss).unwrap());
        assert!(!write_eww_tokens_atomic(&tmp, &dark_scss).unwrap());

        cfg.theme.polarity = Polarity::Light;
        let light_scss = render_eww_tokens_scss(&cfg, &bundle.light);
        assert!(light_scss.contains("$sigv-polarity: \"light\";"));
        assert!(write_eww_tokens_atomic(&tmp, &light_scss).unwrap());

        let on_disk = fs::read_to_string(tmp.join("sigv-tokens.scss")).unwrap();
        assert_eq!(on_disk, light_scss);
        let _ = fs::remove_dir_all(&tmp);
    }
}
