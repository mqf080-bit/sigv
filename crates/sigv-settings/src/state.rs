//! Stateful controller for `sigv-settings` v2 (`SURFACES_V2.md §5`).
//!
//! Manages all 4 navigation groups & 11 configuration domains, `Ctrl+K` live domain search,
//! atomic modular TOML persistence (`inotify` hot-reload with `sigv-daemon`), live OKLCH chroma
//! previews, Niri output topology discovery, and the closed-by-default slide-out Right Inspector.

use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use sigv_chroma::{
    ChromaPolarity, ChromaScheme, ChromaTuning, ExtractionResult, PolarityTokens, Rgba8,
    extract_from_path, extract_from_rgba, static_preset,
};
use sigv_config::{
    BarEdge, BarForm, ConfigDiffEntry, Material, Polarity, SigvConfig, WidgetStyle, niri_kdl,
};
use sigv_motion::{CubicBezier, MotionPersonality, MotionSpec};
use sigv_render::atlas::DisplayFontPreset;
use sigv_render::layout::{Element, WidgetId};
use sigv_render::wallpaper::{decode_wallpaper_image, rasterize_dynamic_image_rgba8};
use sigv_render::wayland::{Keysym, ShellKeyEvent};
use sigv_render::xdg_window::XdgWindowApp;

use crate::ui::build_settings_window;

/// All 11 locked configuration domains across the 4 navigation groups (`SURFACES_V2.md §5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainId {
    Network,
    Bluetooth,
    Audio,
    Displays,
    Input,
    Power,
    Appearance,
    Surfaces,
    Widgets,
    Motion,
    System,
}

#[derive(Debug, Clone, Copy)]
pub struct DomainMeta {
    pub id: DomainId,
    pub key: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub subtitle: &'static str,
    pub tags: &'static str,
}

pub const NAV_GROUPS: [&str; 4] = [
    "CONNECTIVITY & AUDIO",
    "HARDWARE & NIRI",
    "SIGV SHELL",
    "SYSTEM",
];

pub const ALL_DOMAINS: [DomainMeta; 11] = [
    DomainMeta {
        id: DomainId::Network,
        key: "network",
        group: "CONNECTIVITY & AUDIO",
        name: "Network",
        file: "~/.config/sigv/controls.toml",
        subtitle: "Wi-Fi Radio, Ethernet, Tailscale & Proxy Routing",
        tags: "wifi ethernet vpn tailscale wireguard dns proxy network",
    },
    DomainMeta {
        id: DomainId::Bluetooth,
        key: "bluetooth",
        group: "CONNECTIVITY & AUDIO",
        name: "Bluetooth",
        file: "~/.config/sigv/controls.toml",
        subtitle: "Adapter Power, Discovery & PipeWire Audio Codecs",
        tags: "bluetooth ldac aac sbc audio headphones",
    },
    DomainMeta {
        id: DomainId::Audio,
        key: "audio",
        group: "CONNECTIVITY & AUDIO",
        name: "Audio",
        file: "~/.config/sigv/controls.toml",
        subtitle: "PipeWire Output Fader, Overdrive Threshold & FFT",
        tags: "pipewire volume mic speaker overdrive fft audio",
    },
    DomainMeta {
        id: DomainId::Displays,
        key: "displays",
        group: "HARDWARE & NIRI",
        name: "Displays",
        file: "~/.config/niri/config.kdl",
        subtitle: "Multi-Monitor Blueprint Topology, Fractional Scale & VRR",
        tags: "monitor display resolution refresh vrr scale kdl output",
    },
    DomainMeta {
        id: DomainId::Input,
        key: "input",
        group: "HARDWARE & NIRI",
        name: "Input & Keybinds",
        file: "~/.config/niri/config.kdl",
        subtitle: "Niri Pointer Profile, Touchpad & Fcitx5 IME Bindings",
        tags: "keyboard keybind fcitx5 ime touchpad accel pointer mouse",
    },
    DomainMeta {
        id: DomainId::Power,
        key: "power",
        group: "HARDWARE & NIRI",
        name: "Power & Thermal",
        file: "~/.config/sigv/power.toml",
        subtitle: "Power Profile, 80% Charge Conservation & Idle Lock",
        tags: "battery power conservation 80% thermal sleep suspend lock",
    },
    DomainMeta {
        id: DomainId::Appearance,
        key: "appearance",
        group: "SIGV SHELL",
        name: "Appearance",
        file: "~/.config/sigv/theme.toml",
        subtitle: "Wallpaper OKLCH Chroma, Polarity, Material & Mineral Grain",
        tags: "wallpaper oklch color theme dark light blur matte grain font serif",
    },
    DomainMeta {
        id: DomainId::Surfaces,
        key: "surfaces",
        group: "SIGV SHELL",
        name: "Surfaces",
        file: "~/.config/sigv/bar.toml · lock.toml",
        subtitle: "Floating Bar Form A/B, Two-Stage Lock, OSD & Notifications",
        tags: "bar floating rail island bridge lock screen osd notify inbox",
    },
    DomainMeta {
        id: DomainId::Widgets,
        key: "widgets",
        group: "SIGV SHELL",
        name: "Widgets",
        file: "~/.config/sigv/widgets.toml",
        subtitle: "Corner-Staggered Desktop Widgets & Occlusion Auto-Sleep",
        tags: "widget clock solar album agenda occlusion sleep wireframe python",
    },
    DomainMeta {
        id: DomainId::Motion,
        key: "motion",
        group: "SIGV SHELL",
        name: "Motion & Eco",
        file: "~/.config/sigv/motion.toml",
        subtitle: "Zero-Overshoot Cubic-Bezier Personality & Concept 03 Snap",
        tags: "motion bezier animation click wireframe snap expo zero idle",
    },
    DomainMeta {
        id: DomainId::System,
        key: "system",
        group: "SYSTEM",
        name: "System & Config",
        file: "~/.config/sigv/*.toml",
        subtitle: "Wayland Protocol Readiness, TOML Governance & Reset",
        tags: "niri wayland ext-background-effect ext-session-lock toml kdl reset",
    },
];

impl DomainId {
    pub fn parse(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        ALL_DOMAINS
            .iter()
            .find(|d| d.key == low || d.name.to_ascii_lowercase() == low)
            .map(|d| d.id)
    }

    pub fn meta(self) -> &'static DomainMeta {
        ALL_DOMAINS
            .iter()
            .find(|d| d.id == self)
            .unwrap_or(&ALL_DOMAINS[6])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorMode {
    LiveStage,
    ConfigDiff,
}

#[derive(Debug, Clone)]
pub struct WallpaperThumb {
    pub path: PathBuf,
    pub label: String,
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct DisplayOutputInfo {
    pub name: String,
    pub mode: String,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f32,
    pub vrr_mode: String,
    pub primary: bool,
}

/// Complete live state powering the native Wayland `sigv-settings` v2 window.
pub struct SettingsApp {
    pub config_dir: PathBuf,
    pub config: SigvConfig,
    pub extraction: Option<ExtractionResult>,
    cached_extract_key: Option<(PathBuf, ChromaTuning)>,
    cached_diffs: Vec<ConfigDiffEntry>,
    cached_mod_keys: BTreeSet<String>,
    pub tokens: PolarityTokens,
    pub domain: DomainId,

    // Closed-by-Default slide-out Right Contextual Inspector
    pub inspector_open: bool,
    pub inspector_mode: InspectorMode,
    inspector_anim_from: f32,
    inspector_anim_started: Instant,

    // Left Rail `Ctrl+K` live filter
    pub search_focused: bool,
    pub search_query: String,

    // Canvas vertical scroll offset
    pub canvas_scroll: f32,

    // Live hardware / session controls
    pub wifi_enabled: bool,
    pub tailscale_exit: bool,
    pub bt_discoverable: bool,
    pub bt_codec: String,
    pub master_vol_pct: u32,
    pub brightness_pct: u32,
    pub noise_suppress: bool,
    pub accel_profile: String,
    pub natural_scroll: bool,
    pub displays: Vec<DisplayOutputInfo>,
    pub selected_display: usize,
    pub niri_kdl_health: niri_kdl::NiriKdlHealth,
    pub wallpapers: Vec<WallpaperThumb>,
    pub status_banner: Option<String>,
    pub should_close: bool,
}

impl SettingsApp {
    pub fn load(config_dir: PathBuf, initial_domain: Option<DomainId>, initial_inspector: Option<InspectorMode>) -> Self {
        let now = Instant::now();
        let config = SigvConfig::load_from_dir(&config_dir).unwrap_or_default();
        let wallpapers = discover_wallpapers(&config);
        let (cached_extract_key, extraction, tokens) =
            resolve_chroma_cached(&config, &wallpapers, None, None);
        let cached_diffs = config.diff_from_defaults();
        let cached_mod_keys = cached_diffs
            .iter()
            .map(|d| format!("{}::{}", d.file, d.key))
            .collect();
        let displays = discover_displays();
        let niri_kdl_health = inspect_local_niri_kdl();

        let inspector_open = initial_inspector.is_some();
        let inspector_mode = initial_inspector.unwrap_or(InspectorMode::LiveStage);

        Self {
            config_dir,
            config,
            extraction,
            cached_extract_key,
            cached_diffs,
            cached_mod_keys,
            tokens,
            domain: initial_domain.unwrap_or(DomainId::Appearance),
            inspector_open,
            inspector_mode,
            inspector_anim_from: if inspector_open { 1.0 } else { 0.0 },
            inspector_anim_started: now,
            search_focused: false,
            search_query: String::new(),
            canvas_scroll: 0.0,
            wifi_enabled: true,
            tailscale_exit: false,
            bt_discoverable: false,
            bt_codec: "LDAC".into(),
            master_vol_pct: 68,
            brightness_pct: 72,
            noise_suppress: true,
            accel_profile: "flat".into(),
            natural_scroll: true,
            displays,
            selected_display: 0,
            niri_kdl_health,
            wallpapers,
            status_banner: None,
            should_close: false,
        }
    }

    pub fn motion_spec(&self) -> MotionSpec {
        let p = match self.config.motion.personality.trim().to_ascii_lowercase().as_str() {
            "tactical" | "tactical-snap" => MotionPersonality::TacticalSnap,
            "sculptural" | "sculptural-glide" => MotionPersonality::SculpturalGlide,
            "zero" | "zero-motion" => MotionPersonality::ZeroMotion,
            _ => MotionPersonality::SigvExpo,
        };
        let mut spec = MotionSpec::from_personality(p);
        let eb = self.config.motion.enter_bezier;
        let xb = self.config.motion.exit_bezier;
        spec.enter_curve = CubicBezier::clamped(eb[0], eb[1], eb[2], eb[3]);
        spec.exit_curve = CubicBezier::clamped(xb[0], xb[1], xb[2], xb[3]);
        spec.enter_ms = self.config.motion.enter_ms;
        spec.exit_ms = self.config.motion.exit_ms;
        spec.slow_scale = self.config.motion.slow_scale;
        spec
    }

    /// Eased `0.0` (collapsed) .. `1.0` (expanded) slide progress for the Right Contextual Inspector.
    pub fn inspector_progress(&self, now: Instant) -> f32 {
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let motion = self.motion_spec();
        let dur = motion.scaled_ms(if self.inspector_open {
            motion.enter_ms
        } else {
            motion.exit_ms
        });
        if dur <= 1.0 || (self.inspector_anim_from - target).abs() < 1e-4 {
            return target;
        }
        let elapsed = now
            .saturating_duration_since(self.inspector_anim_started)
            .as_secs_f32()
            * 1000.0;
        if elapsed >= dur {
            target
        } else {
            let u = (elapsed / dur).clamp(0.0, 1.0);
            let eased = if self.inspector_open {
                motion.enter_curve.sample(u)
            } else {
                motion.exit_curve.sample(u)
            };
            self.inspector_anim_from + (target - self.inspector_anim_from) * eased
        }
    }

    pub fn set_inspector(&mut self, open: bool, mode: InspectorMode, now: Instant) {
        self.inspector_mode = mode;
        if self.inspector_open != open {
            self.inspector_anim_from = self.inspector_progress(now);
            self.inspector_open = open;
            self.inspector_anim_started = now;
        }
    }

    pub fn toggle_inspector_mode(&mut self, mode: InspectorMode, now: Instant) {
        if self.inspector_open && self.inspector_mode == mode {
            self.set_inspector(false, mode, now);
        } else {
            self.set_inspector(true, mode, now);
        }
    }

    pub fn modified_diffs(&self) -> &[ConfigDiffEntry] {
        &self.cached_diffs
    }

    pub fn modified_keys(&self) -> &BTreeSet<String> {
        &self.cached_mod_keys
    }

    pub fn is_key_modified(&self, file: &str, key: &str) -> bool {
        self.cached_diffs
            .iter()
            .any(|d| d.file == file && d.key == key)
    }

    pub fn filtered_domains(&self) -> Vec<&'static DomainMeta> {
        let q = self.search_query.trim().to_ascii_lowercase();
        ALL_DOMAINS
            .iter()
            .filter(|d| {
                q.is_empty()
                    || d.name.to_ascii_lowercase().contains(&q)
                    || d.subtitle.to_ascii_lowercase().contains(&q)
                    || d.tags.contains(&q)
            })
            .collect()
    }

    /// Quiet right-aligned live micro-telemetry string for the Left Navigation Rail.
    pub fn nav_telemetry(&self, id: DomainId) -> String {
        match id {
            DomainId::Network => if self.wifi_enabled { "Wi-Fi" } else { "Off" }.into(),
            DomainId::Bluetooth => self.bt_codec.clone(),
            DomainId::Audio => format!("{}%", self.master_vol_pct),
            DomainId::Displays => {
                if let Some(d) = self.displays.get(self.selected_display) {
                    format!("{}× {:.2}x", self.displays.len(), d.scale)
                } else {
                    "1× 1.0x".into()
                }
            }
            DomainId::Input => self.accel_profile.clone(),
            DomainId::Power => {
                let p = self.config.power.profile.as_str();
                match p {
                    "power-saver" => "Saver".into(),
                    "performance" => "Perf".into(),
                    _ => "Bal".into(),
                }
            }
            DomainId::Appearance => format!(
                "{} · {}",
                if self.config.theme.polarity == Polarity::Dark {
                    "Dark"
                } else {
                    "Light"
                },
                if self.config.theme.material == Material::Blur {
                    "Blur"
                } else {
                    "Matte"
                }
            ),
            DomainId::Surfaces => match self.config.bar.form {
                BarForm::Rail => "Form A".into(),
                BarForm::TriIsland => "Form B".into(),
            },
            DomainId::Widgets => match self.config.widgets.style {
                WidgetStyle::Wireframe => "Wire".into(),
                WidgetStyle::Frosted => "Frost".into(),
                WidgetStyle::Matte => "Matte".into(),
            },
            DomainId::Motion => self.motion_spec().personality.display_name().split_whitespace().next().unwrap_or("Expo").into(),
            DomainId::System => format!("{} mod", self.modified_diffs().len()),
        }
    }

    fn persist_and_refresh(&mut self, msg: impl Into<String>) {
        let (key, ext, tok) = resolve_chroma_cached(
            &self.config,
            &self.wallpapers,
            self.cached_extract_key.as_ref(),
            self.extraction.as_ref(),
        );
        self.cached_extract_key = key;
        self.extraction = ext;
        self.tokens = tok;
        self.cached_diffs = self.config.diff_from_defaults();
        self.cached_mod_keys = self
            .cached_diffs
            .iter()
            .map(|d| format!("{}::{}", d.file, d.key))
            .collect();
        match self.config.save_to_dir(&self.config_dir) {
            Ok(()) => self.status_banner = Some(msg.into()),
            Err(err) => self.status_banner = Some(format!("Save error: {err}")),
        }
    }

    fn handle_custom_action(&mut self, action: &str, now: Instant) -> bool {
        if let Some(key) = action.strip_prefix("nav:") {
            if let Some(dom) = DomainId::parse(key) {
                self.domain = dom;
                self.canvas_scroll = 0.0;
                self.search_focused = false;
                return true;
            }
            return false;
        }
        if action == "search:focus" {
            self.search_focused = true;
            return true;
        }
        if action == "search:clear" {
            self.search_query.clear();
            self.search_focused = false;
            return true;
        }
        if action == "insp:stage" {
            self.toggle_inspector_mode(InspectorMode::LiveStage, now);
            return true;
        }
        if action == "insp:diff" {
            self.toggle_inspector_mode(InspectorMode::ConfigDiff, now);
            return true;
        }
        if action == "insp:tab_stage" {
            self.set_inspector(true, InspectorMode::LiveStage, now);
            return true;
        }
        if action == "insp:tab_diff" {
            self.set_inspector(true, InspectorMode::ConfigDiff, now);
            return true;
        }
        if action == "insp:close" {
            self.set_inspector(false, self.inspector_mode, now);
            return true;
        }

        // Appearance actions
        if let Some(idx_str) = action.strip_prefix("wall:")
            && let Ok(idx) = idx_str.parse::<usize>()
            && let Some(w) = self.wallpapers.get(idx)
        {
            let label = w.label.clone();
            self.config.theme.wallpaper = Some(w.path.clone());
            self.persist_and_refresh(format!("Wallpaper set to {label}"));
            return true;
        }
        if let Some(pol) = action.strip_prefix("theme:pol:") {
            self.config.theme.polarity = if pol == "light" {
                Polarity::Light
            } else {
                Polarity::Dark
            };
            self.persist_and_refresh("Updated theme.toml polarity");
            return true;
        }
        if let Some(mat) = action.strip_prefix("theme:mat:") {
            self.config.theme.material = if mat == "matte" {
                Material::Matte
            } else {
                Material::Blur
            };
            self.persist_and_refresh("Updated theme.toml material");
            return true;
        }
        if let Some(sc) = action.strip_prefix("theme:scheme:") {
            self.config.theme.scheme = sc.to_string();
            self.persist_and_refresh(format!("Chroma scheme set to {sc}"));
            return true;
        }
        if let Some(gr) = action.strip_prefix("theme:grain:") {
            self.config.theme.grain_opacity = match gr {
                "0" => 0.0,
                "6" => 0.060,
                _ => 0.032,
            };
            self.persist_and_refresh("Updated mineral grain level");
            return true;
        }
        if action == "theme:outline" {
            self.config.theme.outline_1px = !self.config.theme.outline_1px;
            self.persist_and_refresh("Toggled 1px polarity outline");
            return true;
        }
        if let Some(font) = action.strip_prefix("theme:font:") {
            let preset = DisplayFontPreset::parse_id(font);
            self.config.theme.display_font = preset.id().to_string();
            self.config.lock.font_preset = preset.id().to_string();
            self.persist_and_refresh(format!("Display font set to {}", preset.display_name()));
            return true;
        }

        // Surfaces actions (Floating Bar + Lock)
        if let Some(form) = action.strip_prefix("bar:form:") {
            self.config.bar.form = if form == "tri" {
                BarForm::TriIsland
            } else {
                BarForm::Rail
            };
            self.persist_and_refresh("Updated bar.toml floating form");
            return true;
        }
        if action == "bar:bridge" {
            self.config.bar.tri_bridge = !self.config.bar.tri_bridge;
            self.persist_and_refresh("Toggled Form B 1px hairline bridge");
            return true;
        }
        if let Some(edge) = action.strip_prefix("bar:edge:") {
            self.config.bar.edge = match edge {
                "top" => BarEdge::Top,
                "left" => BarEdge::Left,
                _ => BarEdge::Bottom,
            };
            self.persist_and_refresh("Updated bar.toml screen edge");
            return true;
        }
        if let Some(key) = action.strip_prefix("bar:tray:unpin:") {
            self.config
                .bar
                .pinned_tray_items
                .retain(|k| !k.eq_ignore_ascii_case(key));
            self.persist_and_refresh(format!("Unpinned tray app '{key}' into ^ drawer"));
            return true;
        }
        if action == "bar:tray:clear" {
            self.config.bar.pinned_tray_items.clear();
            self.persist_and_refresh("Folded all tray apps back into ^ drawer");
            return true;
        }
        if action == "lock:micro" {
            self.config.lock.stage1_micro_widgets = !self.config.lock.stage1_micro_widgets;
            self.persist_and_refresh("Toggled lock.toml Stage 1 micro-widgets");
            return true;
        }
        if let Some(sec_s) = action.strip_prefix("lock:timeout:")
            && let Ok(sec) = sec_s.parse::<u64>()
        {
            self.config.lock.inactivity_timeout_secs = sec;
            self.persist_and_refresh(format!("Lock Stage 2 timeout set to {sec}s"));
            return true;
        }
        if let Some(rest) = action.strip_prefix("ctrl:tile:")
            && let Some((key, span_s)) = rest.rsplit_once(':')
            && let Ok(span) = span_s.parse::<u8>()
        {
            let msg = {
                let list = &mut self.config.controls.tiles;
                let existing = list.iter().position(|raw| {
                    let id = raw.split(':').next().unwrap_or("").trim();
                    id.eq_ignore_ascii_case(key)
                });
                if span == 0 {
                    if let Some(pos) = existing
                        && list.len() > 1
                    {
                        list.remove(pos);
                    }
                } else {
                    let entry = format!("{key}:{}", span.clamp(1, 2));
                    if let Some(pos) = existing {
                        list[pos] = entry;
                    } else {
                        list.push(entry);
                    }
                }
                format!("Updated controls.toml 4-unit grid ({} tiles)", list.len())
            };
            self.persist_and_refresh(msg);
            return true;
        }
        if action == "ctrl:slider:mic" {
            let msg = {
                let sliders = &mut self.config.controls.sliders;
                if let Some(pos) = sliders.iter().position(|s| s.eq_ignore_ascii_case("mic")) {
                    sliders.remove(pos);
                    "Hid Input (Mic) fader in sigv-control".to_string()
                } else {
                    let insert_at = sliders
                        .iter()
                        .position(|s| s.eq_ignore_ascii_case("brightness"))
                        .unwrap_or(sliders.len());
                    sliders.insert(insert_at, "mic".into());
                    "Added Input (Mic) fader to sigv-control".to_string()
                }
            };
            self.persist_and_refresh(msg);
            return true;
        }

        // Desktop Widgets actions
        if let Some(st) = action.strip_prefix("widget:style:") {
            self.config.widgets.style = match st {
                "frosted" => WidgetStyle::Frosted,
                "matte" => WidgetStyle::Matte,
                _ => WidgetStyle::Wireframe,
            };
            self.persist_and_refresh("Updated widgets.toml surface style");
            return true;
        }
        if action == "widget:occlusion" {
            self.config.widgets.occluded_auto_sleep = !self.config.widgets.occluded_auto_sleep;
            self.persist_and_refresh("Toggled widget occlusion auto-sleep");
            return true;
        }
        if action == "widget:clock" {
            self.config.widgets.builtin_clock = !self.config.widgets.builtin_clock;
            self.persist_and_refresh("Toggled Poster Clock widget");
            return true;
        }
        if action == "widget:agenda" {
            self.config.widgets.builtin_agenda = !self.config.widgets.builtin_agenda;
            self.persist_and_refresh("Toggled Agenda & Telemetry widget");
            return true;
        }
        if action == "widget:media" {
            self.config.widgets.builtin_media = !self.config.widgets.builtin_media;
            self.persist_and_refresh("Toggled Pixel-Aperture Album widget");
            return true;
        }

        // Motion actions
        if let Some(preset) = action.strip_prefix("motion:preset:") {
            let p = match preset {
                "tactical" => MotionPersonality::TacticalSnap,
                "sculptural" => MotionPersonality::SculpturalGlide,
                "zero" => MotionPersonality::ZeroMotion,
                _ => MotionPersonality::SigvExpo,
            };
            let spec = MotionSpec::from_personality(p);
            self.config.motion.personality = preset.to_string();
            self.config.motion.enter_bezier = [
                spec.enter_curve.x1,
                spec.enter_curve.y1,
                spec.enter_curve.x2,
                spec.enter_curve.y2,
            ];
            self.config.motion.exit_bezier = [
                spec.exit_curve.x1,
                spec.exit_curve.y1,
                spec.exit_curve.x2,
                spec.exit_curve.y2,
            ];
            self.config.motion.enter_ms = spec.enter_ms;
            self.config.motion.exit_ms = spec.exit_ms;
            self.config.motion.shift_px = spec.shift_px;
            self.persist_and_refresh(format!("Motion personality set to {}", p.display_name()));
            return true;
        }

        // Displays actions
        if let Some(idx_s) = action.strip_prefix("disp:select:")
            && let Ok(idx) = idx_s.parse::<usize>()
            && idx < self.displays.len()
        {
            self.selected_display = idx;
            return true;
        }
        if let Some(sc_s) = action.strip_prefix("disp:scale:")
            && let Ok(sc) = sc_s.parse::<f32>()
            && let Some(d) = self.displays.get_mut(self.selected_display)
        {
            d.scale = sc;
            let name = d.name.clone();
            let _ = Command::new("niri")
                .args(["msg", "output", &name, "scale", &format!("{sc}")])
                .spawn();
            self.status_banner = Some(format!("Requested Niri output {name} scale {sc}x"));
            return true;
        }
        if let Some(vrr) = action.strip_prefix("disp:vrr:")
            && let Some(d) = self.displays.get_mut(self.selected_display)
        {
            d.vrr_mode = vrr.to_string();
            return true;
        }

        // Connectivity / Audio / Input / Power / System toggles
        match action {
            "net:wifi" => {
                self.wifi_enabled = !self.wifi_enabled;
                true
            }
            "net:tailscale" => {
                self.tailscale_exit = !self.tailscale_exit;
                true
            }
            "bt:discoverable" => {
                self.bt_discoverable = !self.bt_discoverable;
                true
            }
            "bt:codec:LDAC" | "bt:codec:AAC" | "bt:codec:SBC" => {
                self.bt_codec = action.trim_start_matches("bt:codec:").to_string();
                true
            }
            "audio:noise" => {
                self.noise_suppress = !self.noise_suppress;
                true
            }
            "audio:fft" => {
                self.config.controls.fft_enabled = !self.config.controls.fft_enabled;
                self.persist_and_refresh("Toggled 32-band media FFT");
                true
            }
            "audio:album_chroma" => {
                self.config.controls.per_track_album_chroma =
                    !self.config.controls.per_track_album_chroma;
                self.persist_and_refresh("Toggled Per-Track Album Chroma");
                true
            }
            "input:accel:flat" | "input:accel:adaptive" => {
                self.accel_profile = action.trim_start_matches("input:accel:").to_string();
                true
            }
            "input:natural" => {
                self.natural_scroll = !self.natural_scroll;
                true
            }
            "power:profile:power-saver"
            | "power:profile:balanced"
            | "power:profile:performance" => {
                self.config.power.profile = action.trim_start_matches("power:profile:").to_string();
                self.persist_and_refresh("Updated power.toml active profile");
                true
            }
            "power:limit80" => {
                self.config.power.charge_limit_enabled = !self.config.power.charge_limit_enabled;
                self.persist_and_refresh("Toggled 80% battery conservation");
                true
            }
            "power:idle:180" | "power:idle:300" | "power:idle:600" | "power:idle:0" => {
                if let Ok(sec) = action.trim_start_matches("power:idle:").parse::<u32>() {
                    self.config.power.idle_lock_secs = sec;
                    self.persist_and_refresh("Updated power.toml idle lock timeout");
                }
                true
            }
            "sys:reset" => {
                let keep_wall = self.config.theme.wallpaper.clone();
                self.config = SigvConfig::default();
                self.config.theme.wallpaper = keep_wall;
                self.persist_and_refresh("Restored SIGV v2.0 defaults");
                true
            }
            "sys:reload" => {
                if let Ok(reloaded) = SigvConfig::load_from_dir(&self.config_dir) {
                    self.config = reloaded;
                    let (key, ext, tok) = resolve_chroma_cached(
                        &self.config,
                        &self.wallpapers,
                        self.cached_extract_key.as_ref(),
                        self.extraction.as_ref(),
                    );
                    self.cached_extract_key = key;
                    self.extraction = ext;
                    self.tokens = tok;
                    self.cached_diffs = self.config.diff_from_defaults();
                    self.cached_mod_keys = self
                        .cached_diffs
                        .iter()
                        .map(|d| format!("{}::{}", d.file, d.key))
                        .collect();
                    self.status_banner = Some("Reloaded modular TOML files from disk".into());
                }
                true
            }
            _ => false,
        }
    }
}

impl XdgWindowApp for SettingsApp {
    fn build(&self, logical_w: f32, logical_h: f32, _scale: f32, now: Instant) -> Element {
        build_settings_window(self, logical_w, logical_h, now)
    }

    fn tick(&mut self, now: Instant) -> bool {
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let cur = self.inspector_progress(now);
        if (cur - target).abs() < 0.002 && (self.inspector_anim_from - target).abs() >= 0.002 {
            self.inspector_anim_from = target;
            return true;
        }
        false
    }

    fn is_animating(&self, now: Instant) -> bool {
        let target = if self.inspector_open { 1.0 } else { 0.0 };
        let motion = self.motion_spec();
        let dur = motion.scaled_ms(if self.inspector_open {
            motion.enter_ms
        } else {
            motion.exit_ms
        });
        if dur <= 1.0 || (self.inspector_anim_from - target).abs() < 1e-4 {
            return false;
        }
        now.saturating_duration_since(self.inspector_anim_started)
            .as_secs_f32()
            * 1000.0
            < dur
    }

    fn on_click(&mut self, widget: WidgetId, now: Instant) -> bool {
        if let WidgetId::Custom(action) = widget {
            return self.handle_custom_action(&action, now);
        }
        false
    }

    fn on_external_message(&mut self, msg: String, _now: Instant) -> bool {
        if let Some(domain) = DomainId::parse(&msg) {
            self.domain = domain;
            self.search_focused = false;
            self.status_banner = Some(format!("Opened {} via control center", domain.meta().name));
            return true;
        }
        false
    }

    fn on_drag(&mut self, widget: WidgetId, fraction_x: f32, _now: Instant) -> bool {
        let WidgetId::Custom(name) = widget else {
            return false;
        };
        let f = fraction_x.clamp(0.0, 1.0);
        match name.as_str() {
            "fader:blur_radius" => {
                let val = (f * 40.0).round() as u32;
                if self.config.theme.blur_radius_px != val {
                    self.config.theme.blur_radius_px = val;
                    self.persist_and_refresh(format!("Blur radius set to {val}px"));
                    return true;
                }
                false
            }
            "fader:master_vol" => {
                let val = (f * 100.0).round() as u32;
                if self.master_vol_pct != val {
                    self.master_vol_pct = val;
                    sigv_sys::audio::set_audio_volume_pct(val);
                    return true;
                }
                false
            }
            "fader:brightness" => {
                let val = (5.0 + f * 95.0).round() as u32;
                if self.brightness_pct != val {
                    self.brightness_pct = val;
                    sigv_sys::audio::set_backlight_pct(val);
                    return true;
                }
                false
            }
            "fader:overdrive" => {
                let val = (70.0 + f * 50.0).round() as u32;
                if self.config.controls.overdrive_threshold_pct != val {
                    self.config.controls.overdrive_threshold_pct = val;
                    self.persist_and_refresh(format!("Overdrive warning threshold set to {val}%"));
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn on_scroll(&mut self, _target: Option<WidgetId>, delta_y: f64, _now: Instant) -> bool {
        let step = if delta_y > 0.0 { 44.0 } else { -44.0 };
        let next = (self.canvas_scroll + step).clamp(0.0, 680.0);
        if (next - self.canvas_scroll).abs() > 0.5 {
            self.canvas_scroll = next;
            true
        } else {
            false
        }
    }

    fn on_key(&mut self, event: ShellKeyEvent, now: Instant) -> bool {
        if event.ctrl && matches!(event.keysym, Keysym::k | Keysym::K) {
            self.search_focused = true;
            return true;
        }
        if event.ctrl && matches!(event.keysym, Keysym::q | Keysym::Q) {
            self.should_close = true;
            return true;
        }
        if event.keysym == Keysym::Escape {
            if self.search_focused || !self.search_query.is_empty() {
                self.search_query.clear();
                self.search_focused = false;
                return true;
            }
            if self.inspector_open {
                self.set_inspector(false, self.inspector_mode, now);
                return true;
            }
            return false;
        }
        if self.search_focused {
            match event.keysym {
                Keysym::BackSpace => {
                    self.search_query.pop();
                    return true;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if let Some(first) = self.filtered_domains().first() {
                        self.domain = first.id;
                        self.canvas_scroll = 0.0;
                    }
                    self.search_focused = false;
                    return true;
                }
                _ => {
                    if !event.ctrl
                        && !event.alt
                        && let Some(txt) = event.utf8.as_deref()
                    {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() && self.search_query.len() < 32 {
                            self.search_query.push_str(&clean);
                            if let Some(first) = self.filtered_domains().first() {
                                self.domain = first.id;
                                self.canvas_scroll = 0.0;
                            }
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn interaction_colors(&self) -> (Rgba8, Rgba8, Rgba8, bool) {
        let dark = self.config.theme.polarity == Polarity::Dark;
        (
            self.tokens.sig_vivid,
            self.tokens.text_primary,
            self.tokens.on_vivid,
            dark,
        )
    }

    fn interaction_motion_scale(&self) -> f32 {
        let m = self.motion_spec();
        if m.enter_ms == 0 {
            0.0
        } else {
            m.slow_scale
        }
    }

    fn should_exit(&self) -> bool {
        self.should_close
    }
}

fn resolve_chroma_cached(
    cfg: &SigvConfig,
    wallpapers: &[WallpaperThumb],
    prev_key: Option<&(PathBuf, ChromaTuning)>,
    prev_ext: Option<&ExtractionResult>,
) -> (Option<(PathBuf, ChromaTuning)>, Option<ExtractionResult>, PolarityTokens) {
    let scheme = match cfg.theme.scheme.trim().to_ascii_lowercase().as_str() {
        "adjacent" => ChromaScheme::Adjacent,
        "industrial" => ChromaScheme::Industrial,
        "obsidian" => ChromaScheme::Obsidian,
        "chalk" => ChromaScheme::Chalk,
        _ => ChromaScheme::Vivid,
    };
    let pol = match cfg.theme.polarity {
        Polarity::Dark => ChromaPolarity::Dark,
        Polarity::Light => ChromaPolarity::Light,
    };
    let tuning = ChromaTuning {
        hue_shift_deg: cfg.theme.hue_shift_deg,
        chroma_ceiling: cfg.theme.chroma_ceiling,
    };

    if let Some(path) = &cfg.theme.wallpaper
        && path.exists()
    {
        let desired_key = (path.clone(), tuning);
        let ext_opt = if prev_key == Some(&desired_key) && prev_ext.is_some() {
            prev_ext.cloned()
        } else if let Some(thumb) = wallpapers.iter().find(|w| &w.path == path) {
            // Fast path: extract OKLCH directly from the already-decoded 160x96 RGBA thumbnail
            // (~1ms instead of re-decoding a full 4K wallpaper on the UI thread!).
            extract_from_rgba(thumb.width, thumb.height, &thumb.rgba, tuning).ok()
        } else {
            extract_from_path(path, tuning).ok()
        };

        if let Some(ext) = ext_opt {
            let tok = if matches!(scheme, ChromaScheme::Obsidian | ChromaScheme::Chalk) {
                static_preset(scheme).for_polarity(pol).clone()
            } else {
                ext.scheme(scheme).for_polarity(pol).clone()
            };
            return (Some(desired_key), Some(ext), tok);
        }
    }
    let fallback = if matches!(scheme, ChromaScheme::Chalk) {
        static_preset(ChromaScheme::Chalk)
    } else {
        static_preset(ChromaScheme::Obsidian)
    };
    (None, None, fallback.for_polarity(pol).clone())
}

fn load_or_build_thumb_rgba(path: &Path, w: u32, h: u32) -> Option<Vec<u8>> {
    let expected = (w as usize) * (h as usize) * 4;
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    mtime.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    let cache_dir = std::env::temp_dir().join("sigv-settings-thumbs");
    let cache_file = cache_dir.join(format!("{:016x}.rgba", hasher.finish()));

    if let Ok(bytes) = std::fs::read(&cache_file)
        && bytes.len() == expected
    {
        return Some(bytes);
    }

    let img = decode_wallpaper_image(path).ok()?;
    let rgba = rasterize_dynamic_image_rgba8(&img, w, h).ok()?;
    if rgba.len() == expected {
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::write(&cache_file, &rgba);
    }
    Some(rgba)
}

fn discover_wallpapers(cfg: &SigvConfig) -> Vec<WallpaperThumb> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(p) = &cfg.theme.wallpaper
        && p.exists()
    {
        paths.push(p.clone());
    }
    let mut dirs = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("Wallpapers"));
        if let Some(p1) = cwd.parent() {
            dirs.push(p1.join("Wallpapers"));
            if let Some(p2) = p1.parent() {
                dirs.push(p2.join("Wallpapers"));
            }
        }
    }
    if let Ok(repo) = std::env::var("SIGV_REPO_ROOT") {
        dirs.push(PathBuf::from(repo).join("Wallpapers"));
    }
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join("Pictures").join("Wallpapers"));
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
                })
                .collect();
            found.sort();
            for p in found {
                if !paths.contains(&p) {
                    paths.push(p);
                }
                if paths.len() >= 8 {
                    break;
                }
            }
        }
        if paths.len() >= 8 {
            break;
        }
    }

    let mut out = Vec::new();
    for (idx, path) in paths.into_iter().take(8).enumerate() {
        let Some(rgba) = load_or_build_thumb_rgba(&path, 160, 96) else {
            continue;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper");
        let short_label = if stem.len() > 14 {
            format!("W{:02} · {}", idx + 1, &stem[..10])
        } else {
            format!("W{:02} · {stem}", idx + 1)
        };
        out.push(WallpaperThumb {
            key: format!("set-wall:{idx}:{}", path.display()),
            path,
            label: short_label,
            width: 160,
            height: 96,
            rgba: Arc::new(rgba),
        });
    }
    out
}

fn discover_displays() -> Vec<DisplayOutputInfo> {
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output()
        && out.status.success()
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        && let Some(map) = val.as_object()
    {
        let mut list = Vec::new();
        for (idx, (name, info)) in map.iter().enumerate() {
            let logical = info.get("logical");
            let lw = logical
                .and_then(|l| l.get("width"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1920) as u32;
            let lh = logical
                .and_then(|l| l.get("height"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1080) as u32;
            let scale = logical
                .and_then(|l| l.get("scale"))
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            let vrr = if info
                .get("vrr_enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                "on-demand".into()
            } else {
                "off".into()
            };
            list.push(DisplayOutputInfo {
                name: name.clone(),
                mode: format!("{lw}×{lh}"),
                logical_w: lw,
                logical_h: lh,
                scale,
                vrr_mode: vrr,
                primary: idx == 0,
            });
        }
        if !list.is_empty() {
            return list;
        }
    }

    vec![
        DisplayOutputInfo {
            name: "eDP-1".into(),
            mode: "1920×1080 · 144Hz".into(),
            logical_w: 1920,
            logical_h: 1080,
            scale: 1.25,
            vrr_mode: "on-demand".into(),
            primary: false,
        },
        DisplayOutputInfo {
            name: "DP-1".into(),
            mode: "2560×1440 · 165Hz".into(),
            logical_w: 2560,
            logical_h: 1440,
            scale: 1.0,
            vrr_mode: "on-demand".into(),
            primary: true,
        },
    ]
}

fn inspect_local_niri_kdl() -> niri_kdl::NiriKdlHealth {
    let candidates: Vec<PathBuf> = [
        std::env::var("XDG_CONFIG_HOME")
            .ok()
            .map(|d| PathBuf::from(d).join("niri/config.kdl")),
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".config/niri/config.kdl")),
        Some(Path::new("dev/niri-dev.kdl").to_path_buf()),
    ]
    .into_iter()
    .flatten()
    .collect();

    for path in candidates {
        if let Ok(src) = std::fs::read_to_string(&path) {
            return niri_kdl::inspect_niri_kdl(&src);
        }
    }
    niri_kdl::NiriKdlHealth {
        has_sigv_layer_rule: true,
        has_blur_effect: true,
        has_prefer_no_csd: true,
        output_names: vec!["eDP-1".into(), "DP-1".into()],
    }
}
