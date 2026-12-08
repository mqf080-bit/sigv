//! Night Light schedule evaluation.
//!
//! The renderer owns the actual `zwlr_gamma_control_v1` ramps and the ease-in-out clock;
//! this module decides which Kelvin target is current. Solar mode uses the shared Widgets
//! weather coordinates and the NOAA solar equations (the same family wlsunset uses), so
//! sunrise/sunset stay local and never depend on a weather helper being online.

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use sigv_config::{NightLightConfig, NightLightSchedule, WidgetsConfig, parse_clock};

pub const DAY_KELVIN: u16 = 6500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    pub target: u16,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FadeRequest {
    pub temperature: u16,
    pub fade_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SolarWindow {
    Times {
        sunrise: DateTime<Local>,
        sunset: DateTime<Local>,
    },
    PolarDay,
    PolarNight,
    Unavailable,
}

impl SolarWindow {
    pub fn is_night(&self, now: DateTime<Local>) -> Option<bool> {
        match self {
            Self::Times { sunrise, sunset } => Some(now < *sunrise || now >= *sunset),
            Self::PolarDay => Some(false),
            Self::PolarNight => Some(true),
            Self::Unavailable => None,
        }
    }
}

/// Decide the current Night Light target. `schedule = "off"` means "always warm while enabled".
pub fn evaluate(
    cfg: &NightLightConfig,
    widgets: &WidgetsConfig,
    now: DateTime<Local>,
) -> Evaluation {
    let active = if !cfg.enabled {
        false
    } else {
        match cfg.schedule {
            NightLightSchedule::Off => true,
            NightLightSchedule::Time => time_window_active(cfg, now),
            NightLightSchedule::Solar => solar_window(
                widgets.weather_lat,
                widgets.weather_lon,
                now,
            )
            .is_night(now)
            .unwrap_or_else(|| time_window_active(cfg, now)),
        }
    };
    Evaluation {
        target: if active {
            cfg.temperature_kelvin()
        } else {
            DAY_KELVIN
        },
        active,
    }
}

pub fn time_window_active(cfg: &NightLightConfig, now: DateTime<Local>) -> bool {
    let minutes = now.hour() * 60 + now.minute();
    let start = parse_clock(&cfg.start).unwrap_or(21 * 60);
    let end = parse_clock(&cfg.end).unwrap_or(7 * 60);
    if start == end {
        true
    } else if start < end {
        minutes >= start && minutes < end
    } else {
        minutes >= start || minutes < end
    }
}

/// NOAA sunrise/sunset for the local solar day containing `now`.
pub fn solar_window(lat: f64, lon: f64, now: DateTime<Local>) -> SolarWindow {
    if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return SolarWindow::Unavailable;
    }

    // Align the day to local solar midnight exactly like wlsunset's longitude offset.
    let lon_rad = lon.to_radians();
    let offset = -lon_rad * 43_200.0 / std::f64::consts::PI;
    let now_ts = now.timestamp();
    let day_start = now_ts - (now_ts - offset as i64).rem_euclid(86_400);

    let Some(day_utc) = chrono::Utc.timestamp_opt(day_start, 0).single() else {
        return SolarWindow::Unavailable;
    };
    let date = day_utc.date_naive();
    let days_in_year = if date.leap_year() { 366.0 } else { 365.0 };
    let orbit = 2.0 * std::f64::consts::PI / days_in_year * f64::from(date.ordinal0());

    let decl = 0.006918
        - 0.399912 * orbit.cos()
        + 0.070257 * orbit.sin()
        - 0.006758 * (2.0 * orbit).cos()
        + 0.000907 * (2.0 * orbit).sin()
        - 0.002697 * (3.0 * orbit).cos()
        + 0.00148 * (3.0 * orbit).sin();
    let eqtime = 4.0
        * (0.000075 + 0.001868 * orbit.cos() - 0.032077 * orbit.sin()
            - 0.014615 * (2.0 * orbit).cos()
            - 0.040849 * (2.0 * orbit).sin());

    let lat_rad = lat.to_radians();
    let zenith = 90.833_f64.to_radians();
    let cos_ha =
        zenith.cos() / (lat_rad.cos() * decl.cos()) - lat_rad.tan() * decl.tan();
    if !cos_ha.is_finite() || !(-1.0..=1.0).contains(&cos_ha) {
        // Same-sign latitude/declination means the sun never sets; opposite means it never rises.
        return if lat_rad.signum() == decl.signum() {
            SolarWindow::PolarDay
        } else {
            SolarWindow::PolarNight
        };
    }
    let ha = cos_ha.acos();
    let to_secs = |angle: f64| {
        (4.0 * std::f64::consts::PI - 4.0 * angle - eqtime) * 60.0 * 180.0
            / std::f64::consts::PI
    };
    let sunrise_ts = day_start + to_secs(ha).round() as i64;
    let sunset_ts = day_start + to_secs(-ha).round() as i64;
    let sunrise = Local.timestamp_opt(sunrise_ts, 0).single();
    let sunset = Local.timestamp_opt(sunset_ts, 0).single();
    match (sunrise, sunset) {
        (Some(sunrise), Some(sunset)) => SolarWindow::Times { sunrise, sunset },
        _ => SolarWindow::Unavailable,
    }
}

/// Tracks target transitions so the daemon only wakes the renderer when something changes.
#[derive(Debug, Default)]
pub struct NightLightController {
    last_target: Option<u16>,
    last_active: Option<bool>,
    last_cfg: Option<NightLightConfig>,
}

impl NightLightController {
    /// Returns a fade request when the target changed. `manual` is set by the control tile
    /// so it uses the short 1.6s ease instead of the 15/30/60-minute schedule fade.
    pub fn sync(
        &mut self,
        cfg: &NightLightConfig,
        widgets: &WidgetsConfig,
        now: DateTime<Local>,
        manual: bool,
    ) -> Option<FadeRequest> {
        let ev = evaluate(cfg, widgets, now);
        let schedule_fade = cfg.transition_ms().min(u64::from(u32::MAX)) as u32;
        // A settings edit (enabled/temperature/window/schedule) is a user action and should
        // ease quickly; only an unchanged config whose active window flips (sunset/sunrise or
        // a timed boundary) uses the long schedule fade.
        let user_changed = self.last_cfg.as_ref().is_some_and(|prev| prev != cfg);
        let fade_ms = match self.last_target {
            // First sync after daemon/render startup: snap to the persisted state.
            None => 0,
            Some(_) if manual || user_changed => cfg.manual_fade_ms,
            Some(_) if self.last_active != Some(ev.active) => schedule_fade,
            Some(_) => cfg.manual_fade_ms,
        };
        let changed = self.last_target != Some(ev.target);
        self.last_target = Some(ev.target);
        self.last_active = Some(ev.active);
        self.last_cfg = Some(cfg.clone());
        changed.then_some(FadeRequest {
            temperature: ev.target,
            fade_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 6, 21, h, m, 0)
            .single()
            .expect("local time")
    }

    fn cfg() -> NightLightConfig {
        NightLightConfig {
            enabled: true,
            schedule: NightLightSchedule::Time,
            start: "21:00".into(),
            end: "07:00".into(),
            temperature: 3500,
            transition_minutes: 30,
            manual_fade_ms: 1600,
        }
    }

    #[test]
    fn time_window_wraps_midnight() {
        let c = cfg();
        assert!(!time_window_active(&c, at(12, 0)));
        assert!(time_window_active(&c, at(21, 0)));
        assert!(time_window_active(&c, at(23, 59)));
        assert!(time_window_active(&c, at(0, 30)));
        assert!(!time_window_active(&c, at(7, 0)));
    }

    #[test]
    fn solar_barcelona_summer_is_night_after_sunset() {
        let window = solar_window(41.3874, 2.1686, at(12, 0));
        let SolarWindow::Times { sunrise, sunset } = &window else {
            panic!("expected normal solar window, got {window:?}");
        };
        assert!(sunrise < sunset, "sunrise={sunrise} sunset={sunset}");
        assert_eq!(window.is_night(at(23, 0)), Some(true));
        assert_eq!(window.is_night(at(12, 0)), Some(false));
    }

    #[test]
    fn disabled_or_daytime_targets_neutral() {
        let widgets = WidgetsConfig::default();
        let mut c = cfg();
        c.enabled = false;
        assert_eq!(evaluate(&c, &widgets, at(23, 0)).target, DAY_KELVIN);
        c.enabled = true;
        c.schedule = NightLightSchedule::Off;
        assert_eq!(evaluate(&c, &widgets, at(12, 0)).target, 3500);
    }

    #[test]
    fn controller_uses_schedule_fade_on_boundary_and_manual_fade_for_edits() {
        let widgets = WidgetsConfig::default();
        let mut c = cfg();
        let mut ctl = NightLightController::default();
        assert_eq!(
            ctl.sync(&c, &widgets, at(20, 59), false),
            Some(FadeRequest { temperature: DAY_KELVIN, fade_ms: 0 })
        );
        assert_eq!(
            ctl.sync(&c, &widgets, at(21, 0), false),
            Some(FadeRequest { temperature: 3500, fade_ms: 1_800_000 })
        );
        c.temperature = 3000;
        assert_eq!(
            ctl.sync(&c, &widgets, at(21, 1), false),
            Some(FadeRequest { temperature: 3000, fade_ms: 1600 })
        );
        c.enabled = false;
        assert_eq!(
            ctl.sync(&c, &widgets, at(21, 2), true),
            Some(FadeRequest { temperature: DAY_KELVIN, fade_ms: 1600 })
        );
    }
}
