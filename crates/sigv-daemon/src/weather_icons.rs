//! Monochrome weather condition marks shared by `sigv-inbox`, `sigv-dashboard`, and the
//! poster clock widget. All paths use the SIGV 1.5px square-stroke grammar and are tinted
//! by the caller, so day/night polarity changes never require new raster assets.

use sigv_chroma::Rgba8;
use sigv_render::layout::{Element, svg_icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

/// Classify the Open-Meteo/offline condition label into a stable icon family.
pub fn classify(cond: &str) -> WeatherKind {
    let c = cond.trim().to_ascii_lowercase();
    if c.contains("thunder") || c.contains("storm") || c.contains("lightning") {
        WeatherKind::Thunder
    } else if c.contains("snow") || c.contains("sleet") || c.contains("hail") {
        WeatherKind::Snow
    } else if c.contains("drizzle") {
        WeatherKind::Drizzle
    } else if c.contains("rain") || c.contains("shower") {
        WeatherKind::Rain
    } else if c.contains("fog") || c.contains("mist") || c.contains("haze") {
        WeatherKind::Fog
    } else if c.contains("overcast") || (c.contains("cloud") && !c.contains("partly")) {
        WeatherKind::Cloudy
    } else if c.contains("partly") || c.contains("mostly") || c.contains("cloud") {
        WeatherKind::PartlyCloudy
    } else {
        WeatherKind::Clear
    }
}

/// Resolve the condition to a day/night SVG key and embedded markup.
pub fn icon(cond: &str, is_day: bool) -> (&'static str, &'static str) {
    let night = !is_day || cond.to_ascii_lowercase().contains("night");
    match classify(cond) {
        WeatherKind::Clear => {
            if night {
                ("wx-moon", MOON_SVG)
            } else {
                ("wx-sun", SUN_SVG)
            }
        }
        WeatherKind::PartlyCloudy => {
            if night {
                ("wx-partly-night", PARTLY_NIGHT_SVG)
            } else {
                ("wx-partly", PARTLY_DAY_SVG)
            }
        }
        WeatherKind::Cloudy => ("wx-cloud", CLOUD_SVG),
        WeatherKind::Fog => ("wx-fog", FOG_SVG),
        WeatherKind::Drizzle => ("wx-drizzle", DRIZZLE_SVG),
        WeatherKind::Rain => ("wx-rain", RAIN_SVG),
        WeatherKind::Snow => ("wx-snow", SNOW_SVG),
        WeatherKind::Thunder => ("wx-storm", STORM_SVG),
    }
}

/// Build a tinted weather glyph leaf for a declarative tree.
pub fn element(cond: &str, is_day: bool, size: f32, color: Rgba8) -> Element {
    let (key, svg) = icon(cond, is_day);
    svg_icon(key, svg, size, color)
}

const SUN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="5" y="5" width="6" height="6"/>
  <line x1="8" y1="1.5" x2="8" y2="3"/>
  <line x1="8" y1="13" x2="8" y2="14.5"/>
  <line x1="1.5" y1="8" x2="3" y2="8"/>
  <line x1="13" y1="8" x2="14.5" y2="8"/>
  <line x1="3.4" y1="3.4" x2="4.4" y2="4.4"/>
  <line x1="11.6" y1="11.6" x2="12.6" y2="12.6"/>
  <line x1="12.6" y1="3.4" x2="11.6" y2="4.4"/>
  <line x1="4.4" y1="11.6" x2="3.4" y2="12.6"/>
</svg>"##;

const MOON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M11.8 10.6 A4.6 4.6 0 1 1 6.4 3.2 A3.6 3.6 0 0 0 11.8 10.6 Z"/>
</svg>"##;

const PARTLY_DAY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <rect x="1.5" y="1.5" width="4" height="4"/>
  <line x1="3.5" y1="0.4" x2="3.5" y2="1.1"/>
  <line x1="0.4" y1="3.5" x2="1.1" y2="3.5"/>
  <line x1="5.9" y1="3.5" x2="6.6" y2="3.5"/>
  <path d="M4.5 13 H12 A2.7 2.7 0 0 0 12 7.6 A4.2 4.2 0 0 0 4.6 8.4 A2.4 2.4 0 0 0 4.5 13 Z"/>
</svg>"##;

const PARTLY_NIGHT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M6.2 5.8 A3.1 3.1 0 1 1 2.8 1.7 A2.5 2.5 0 0 0 6.2 5.8 Z"/>
  <path d="M4.5 13 H12 A2.7 2.7 0 0 0 12 7.6 A4.2 4.2 0 0 0 4.6 8.4 A2.4 2.4 0 0 0 4.5 13 Z"/>
</svg>"##;

const CLOUD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 13 H12 A2.8 2.8 0 0 0 12 7.4 A4.2 4.2 0 0 0 4 7.8 A2.5 2.5 0 0 0 3.5 13 Z"/>
</svg>"##;

const FOG_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 10 H12 A2.6 2.6 0 0 0 12 4.8 A4 4 0 0 0 4 5.2 A2.3 2.3 0 0 0 3.5 10 Z"/>
  <line x1="3" y1="12.2" x2="12" y2="12.2"/>
  <line x1="5" y1="14.2" x2="14" y2="14.2"/>
</svg>"##;

const DRIZZLE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 10 H12 A2.6 2.6 0 0 0 12 4.8 A4 4 0 0 0 4 5.2 A2.3 2.3 0 0 0 3.5 10 Z"/>
  <line x1="5" y1="12.2" x2="5" y2="14.2"/>
  <line x1="8" y1="12.2" x2="8" y2="14.2"/>
  <line x1="11" y1="12.2" x2="11" y2="14.2"/>
</svg>"##;

const RAIN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 10 H12 A2.6 2.6 0 0 0 12 4.8 A4 4 0 0 0 4 5.2 A2.3 2.3 0 0 0 3.5 10 Z"/>
  <line x1="5" y1="12.2" x2="4" y2="14.8"/>
  <line x1="8" y1="12.2" x2="7" y2="14.8"/>
  <line x1="11" y1="12.2" x2="10" y2="14.8"/>
</svg>"##;

const SNOW_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 10 H12 A2.6 2.6 0 0 0 12 4.8 A4 4 0 0 0 4 5.2 A2.3 2.3 0 0 0 3.5 10 Z"/>
  <line x1="4" y1="13.4" x2="6" y2="13.4"/>
  <line x1="5" y1="12.4" x2="5" y2="14.4"/>
  <line x1="7.5" y1="13.4" x2="9.5" y2="13.4"/>
  <line x1="8.5" y1="12.4" x2="8.5" y2="14.4"/>
  <line x1="11" y1="13.4" x2="13" y2="13.4"/>
  <line x1="12" y1="12.4" x2="12" y2="14.4"/>
</svg>"##;

const STORM_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter">
  <path d="M3.5 10 H12 A2.6 2.6 0 0 0 12 4.8 A4 4 0 0 0 4 5.2 A2.3 2.3 0 0 0 3.5 10 Z"/>
  <path d="M8.5 11 L6.3 14 H9.1 L7.4 16"/>
</svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_map_to_expected_families() {
        assert_eq!(classify("Clear"), WeatherKind::Clear);
        assert_eq!(classify("Clear Night"), WeatherKind::Clear);
        assert_eq!(classify("Partly Cloudy"), WeatherKind::PartlyCloudy);
        assert_eq!(classify("Overcast"), WeatherKind::Cloudy);
        assert_eq!(classify("Fog"), WeatherKind::Fog);
        assert_eq!(classify("Drizzle"), WeatherKind::Drizzle);
        assert_eq!(classify("Rain"), WeatherKind::Rain);
        assert_eq!(classify("Snow"), WeatherKind::Snow);
        assert_eq!(classify("Thunderstorm"), WeatherKind::Thunder);
    }

    #[test]
    fn day_night_icons_are_distinct_and_monochrome() {
        let (day_key, day) = icon("Clear", true);
        let (night_key, night) = icon("Clear", false);
        assert_ne!(day_key, night_key);
        for svg in [day, night, CLOUD_SVG, FOG_SVG, DRIZZLE_SVG, RAIN_SVG, SNOW_SVG, STORM_SVG] {
            assert!(svg.contains("viewBox=\"0 0 16 16\""));
            assert!(svg.contains("#ffffff"));
        }
        let (partly_day, _) = icon("Partly Cloudy", true);
        let (partly_night, _) = icon("Partly Cloudy", false);
        assert_ne!(partly_day, partly_night);
        assert_eq!(icon("Clear Night", true).0, "wx-moon");
    }
}
