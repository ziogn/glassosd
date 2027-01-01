// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Turns the daemon snapshot into resolved visual tokens: theme selection and
//! fallback, accent override, scaling, fonts, widths, margins, widget order and
//! output selection. Pure data; no iced runtime state.

use crate::model::UISnapshot;
use notihub_core::font::{FontConfig, FontRegionSettings, FontRole};
use notihub_core::paths;
use notihub_core::theme::{self, Rgba, StyleKind, Theme, ThemePaths, ThemeTokens, STYLE_SPECS};
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, OnceLock};

pub const SCALE_MIN: f64 = 0.6;
pub const SCALE_MAX: f64 = 2.0;
pub const WIDTH_MIN: i32 = 240;
pub const WIDTH_MAX: i32 = 900;
pub const DEFAULT_WIDTH: i32 = 380;
pub const DEFAULT_POSITION: &str = "top-right";
pub const DEFAULT_CENTRE_POSITION: &str = "right";
pub const DEFAULT_WIDGETS: [&str; 8] = [
    "title", "mpris", "volume", "dnd", "search", "notifications", "backlight", "buttons-grid",
];
pub const DEFAULT_HEADER_PARTS: [&str; 6] = [
    "icon", "appname", "time", "snooze", "settings", "close",
];
pub const ACCENT_PRESETS: [&str; 7] = [
    "#3daee9", "#2ecc71", "#f1c40f", "#e67e22", "#e91e63", "#9b59b6", "#e74c3c",
];

/// Section lookup tolerant of bracket spelling (Appearance / [Appearance]).
pub fn section<'a>(snapshot: &'a UISnapshot, name: &str) -> Option<&'a BTreeMap<String, String>> {
    let values = &snapshot.config.values;
    values.get(name).or_else(|| {
        let bracketed = format!("[{name}]");
        values.get(&bracketed)
    })
}

pub fn cfg<'a>(snapshot: &'a UISnapshot, section_name: &str, key: &str) -> Option<&'a str> {
    section(snapshot, section_name).and_then(|g| g.get(key)).map(String::as_str)
}

pub fn cfg_str(snapshot: &UISnapshot, section: &str, key: &str, default: &str) -> String {
    match cfg(snapshot, section, key) {
        Some(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => default.to_string(),
    }
}

pub fn parse_bool(value: &str, default: bool) -> bool {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}

pub fn cfg_bool(snapshot: &UISnapshot, section: &str, key: &str, default: bool) -> bool {
    cfg(snapshot, section, key).map(|v| parse_bool(v, default)).unwrap_or(default)
}

pub fn cfg_i32(snapshot: &UISnapshot, section: &str, key: &str, default: i32) -> i32 {
    cfg(snapshot, section, key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.round() as i32)
        .unwrap_or(default)
}

pub fn cfg_f64(snapshot: &UISnapshot, section: &str, key: &str, default: f64) -> f64 {
    cfg(snapshot, section, key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

/// Clamp scale to the documented 0.6-2.0 range.
pub fn clamp_scale(scale: f64) -> f64 {
    if !scale.is_finite() { 1.0 } else { scale.clamp(SCALE_MIN, SCALE_MAX) }
}

pub fn clamp_width(width: i32) -> i32 {
    width.clamp(WIDTH_MIN, WIDTH_MAX)
}

/// Parse a comma/whitespace separated widget list. The notifications widget is
/// mandatory: when the configured list drops it we fall back to the canonical
/// order so the centre can never render empty.
pub fn parse_widgets(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return DEFAULT_WIDGETS.iter().map(|s| s.to_string()).collect() };
    let list: Vec<String> = raw
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() || !list.iter().any(|w| w == "notifications") {
        return DEFAULT_WIDGETS.iter().map(|s| s.to_string()).collect();
    }
    list
}

/// Header parts for popup cards. A missing key yields the canonical full
/// header; an explicitly empty value hides the whole header row.
pub fn parse_header_parts(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return DEFAULT_HEADER_PARTS.iter().map(|s| s.to_string()).collect() };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let list: Vec<String> = trimmed
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    list
}

/// Resolve the output setting (current/primary/name) for a surface.
pub fn output_name(surface: &str, snapshot: &UISnapshot) -> Option<String> {
    let specific = match surface {
        "popup" | "notify" | "popups" => "NotifyOutput",
        "osd" => "OsdOutput",
        "centre" | "center" => "CentreOutput",
        _ => "Output",
    };
    let value = cfg(snapshot, "Appearance", specific)
        .filter(|v| !v.trim().is_empty())
        .or_else(|| cfg(snapshot, "Appearance", "Output"))
        .unwrap_or("")
        .trim();
    match value.to_ascii_lowercase().as_str() {
        "" | "current" | "primary" | "active" | "default" => None,
        _ => Some(value.to_string()),
    }
}

/// Scan the theme search paths for custom JSON theme files.
pub fn list_custom_themes() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut dirs = vec![paths::notihub_config_dir()];
    dirs.extend(paths::theme_search_paths());
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") { continue; }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if !names.iter().any(|n| n == stem) {
                    names.push(stem.to_string());
                }
            }
        }
    }
    names.sort();
    names
}

fn intern_family(name: &str) -> &'static str {
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let set = INTERNED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(name) {
        return existing;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    guard.insert(leaked);
    leaked
}

pub fn weight_from_i32(weight: i32) -> iced::font::Weight {
    use iced::font::Weight;
    match weight {
        w if w <= 100 => Weight::Thin,
        200 => Weight::ExtraLight,
        300 => Weight::Light,
        500 => Weight::Medium,
        600 => Weight::Semibold,
        700 => Weight::Bold,
        800 => Weight::ExtraBold,
        w if w >= 900 => Weight::Black,
        _ => Weight::Normal,
    }
}

pub fn weight_to_i32(weight: iced::font::Weight) -> i32 {
    use iced::font::Weight;
    match weight {
        Weight::Thin => 100,
        Weight::ExtraLight => 200,
        Weight::Light => 300,
        Weight::Normal => 400,
        Weight::Medium => 500,
        Weight::Semibold => 600,
        Weight::Bold => 700,
        Weight::ExtraBold => 800,
        Weight::Black => 900,
    }
}

fn font_from_region(settings: &FontRegionSettings, role: &str) -> iced::Font {
    let is_title = role == "title";
    let effective = if is_title { FontRole::Title } else { FontRole::Body };
    let main = settings.main(effective);
    let weight = settings.font_weight(effective);
    iced::Font {
        family: if main.is_empty() {
            iced::font::Family::SansSerif
        } else {
            iced::font::Family::Name(intern_family(&main))
        },
        weight: weight_from_i32(weight),
        ..iced::Font::DEFAULT
    }
}

fn font_px(settings: &FontRegionSettings, role: &str) -> f32 {
    let role_enum = if role == "title" {
        notihub_core::font::FontRole::Title
    } else {
        notihub_core::font::FontRole::Body
    };
    settings.font_size(role_enum).max(1) as f32
}

/// Turn a core colour into an iced colour.
pub fn iced(rgba: Rgba) -> iced::Color {
    iced::Color::from_rgba8(rgba.r, rgba.g, rgba.b, rgba.a.clamp(0.0, 1.0) as f32)
}

pub fn iced_alpha(rgba: Rgba, factor: f32) -> iced::Color {
    let c = iced(rgba);
    iced::Color { a: (c.a * factor.clamp(0.0, 1.0)).clamp(0.0, 1.0), ..c }
}

/// Look up one of the six component style fields in a theme's raw value map.
pub fn style_value(map: &serde_json::Map<String, Json>, key: &str) -> Option<String> {
    if let Some(v) = map.get(key) {
        return json_style_string(v);
    }
    let mut current: Option<&Json> = None;
    for part in key.split('.') {
        let next = match current {
            None => map.get(part),
            Some(Json::Object(obj)) => obj.get(part),
            _ => None,
        };
        match next {
            Some(v) => current = Some(v),
            None => return None,
        }
    }
    current.and_then(json_style_string)
}

fn json_style_string(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        Json::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Optional overrides supplied by a backend (mock / demo); the real daemon
/// leaves them empty and the UI reads the files written by core.
#[derive(Debug, Clone, Default)]
pub struct StyleOverrides {
    pub font_panel: Option<FontRegionSettings>,
    pub font_popup: Option<FontRegionSettings>,
    pub style_values: Option<BTreeMap<String, String>>,
    pub theme_values: Option<serde_json::Map<String, Json>>,
}

#[derive(Debug, Clone)]
pub struct UiStyle {
    pub tokens: ThemeTokens,
    pub dark: bool,
    pub scale: f64,
    pub theme_requested: String,
    pub theme_name: String,
    pub theme_is_builtin: bool,
    pub theme_missing: bool,
    pub theme_values: BTreeMap<String, String>,
    pub available_themes: Vec<String>,
    pub accent_override: Option<String>,
    pub notify_width: f32,
    pub notify_position: String,
    pub margin_x: i32,
    pub margin_y: i32,
    pub body_lines: usize,
    pub centre_body_lines: usize,
    pub widgets: Vec<String>,
    pub buttons_per_row: usize,
    pub centre_position: String,
    pub header_parts: Vec<String>,
    pub font_panel: FontRegionSettings,
    pub font_popup: FontRegionSettings,
    pub popup_title_px: f32,
    pub popup_body_px: f32,
    pub panel_title_px: f32,
    pub panel_body_px: f32,
    pub popup_title_font: iced::Font,
    pub popup_body_font: iced::Font,
    pub panel_title_font: iced::Font,
    pub panel_body_font: iced::Font,
    pub popup_output: Option<String>,
    pub osd_output: Option<String>,
    pub centre_output: Option<String>,
    pub solidity: f64,
}

impl Default for UiStyle {
    fn default() -> Self {
        let snapshot = UISnapshot::default();
        Self::from_snapshot(&snapshot, &StyleOverrides::default())
    }
}

impl UiStyle {
    pub fn from_snapshot(snapshot: &UISnapshot, overrides: &StyleOverrides) -> Self {
        let dark = !cfg(snapshot, "Appearance", "Theme")
            .map(|v| v.trim().eq_ignore_ascii_case("light"))
            .unwrap_or(false);
        let scale = clamp_scale(cfg_f64(snapshot, "Appearance", "Scale", 1.0));
        let requested = cfg(snapshot, "Appearance", "ThemeFile").unwrap_or("").trim().to_string();
        let theme_paths = ThemePaths::default();
        let loaded_theme = Theme::load(&requested, &theme_paths);
        let loaded = loaded_theme.loaded();
        let loaded_name = loaded_theme.name().to_string();
        let mut theme_missing = false;
        let theme = if loaded {
            loaded_theme
        } else if let Some(builtin) = Theme::builtin(&requested) {
            builtin
        } else {
            if !requested.is_empty() && requested != "theme.json" {
                theme_missing = true;
            }
            Theme::builtin_default()
        };
        let theme_is_builtin = !loaded;
        let theme_name = if loaded {
            loaded_name
        } else if !requested.is_empty() {
            requested.clone()
        } else {
            theme.name().to_string()
        };
        let mut tokens = ThemeTokens::from_theme_scaled(&theme, dark, scale);
        let accent_override = cfg(snapshot, "Appearance", "AccentColor")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        if let Some(accent) = accent_override.as_deref().and_then(theme::parse_color) {
            tokens.accent = accent;
            if !tokens.has_accent_graphic {
                tokens.accent_graphic = accent;
            }
            tokens.link = accent;
        }
        let solidity = cfg_f64(snapshot, "Appearance", "Solidity", 1.0).clamp(0.0, 1.0);
        tokens.card_background = tokens.card_background_glass(false, solidity);
        tokens.panel_background = tokens.panel_background_glass(false, solidity);
        tokens.osd_background = tokens.osd_background_glass(false, solidity);

        let width_base = clamp_width(cfg_i32(snapshot, "Appearance", "NotifyWidth", DEFAULT_WIDTH));
        let notify_width = (width_base as f64 * scale).round().max(120.0) as f32;
        let notify_position = cfg(snapshot, "Appearance", "NotifyPosition")
            .unwrap_or(DEFAULT_POSITION)
            .trim()
            .to_ascii_lowercase();
        let notify_position = if notify_position.starts_with("top-") || notify_position.starts_with("bottom-") {
            if notify_position.ends_with("right") || notify_position.ends_with("left") || notify_position.contains("centre") || notify_position.contains("center") {
                notify_position
            } else {
                DEFAULT_POSITION.to_string()
            }
        } else {
            DEFAULT_POSITION.to_string()
        };
        let margin_x = cfg_i32(snapshot, "Appearance", "NotifyMarginX", 0).clamp(0, 2000);
        let margin_y = cfg_i32(snapshot, "Appearance", "NotifyMarginY", 0).clamp(0, 2000);
        let body_lines = cfg_i32(snapshot, "Appearance", "BodyLines", 4).clamp(1, 20) as usize;
        let centre_body_lines = cfg_i32(snapshot, "Appearance", "CentreBodyLines", 3).clamp(1, 20) as usize;
        let widgets = parse_widgets(cfg(snapshot, "Appearance", "Widgets"));
        let buttons_per_row = cfg_i32(snapshot, "Appearance", "ButtonsPerRow", 5).clamp(1, 10) as usize;
        let centre_position = match cfg(snapshot, "Appearance", "CentrePosition").unwrap_or(DEFAULT_CENTRE_POSITION).trim().to_ascii_lowercase().as_str() {
            "left" => "left".to_string(),
            _ => "right".to_string(),
        };
        let header_parts = parse_header_parts(cfg(snapshot, "Appearance", "NotifyHeader"));

        let font_cfg = FontConfig::new(paths::user_fonts_file());
        let font_panel = overrides.font_panel.clone().unwrap_or_else(|| font_cfg.panel().clone());
        let font_popup = overrides.font_popup.clone().unwrap_or_else(|| font_cfg.popup().clone());
        let popup_title_font = font_from_region(&font_popup, "title");
        let popup_body_font = font_from_region(&font_popup, "body");
        let panel_title_font = font_from_region(&font_panel, "title");
        let panel_body_font = font_from_region(&font_panel, "body");
        let popup_title_px = font_px(&font_popup, "title");
        let popup_body_px = font_px(&font_popup, "body");
        let panel_title_px = font_px(&font_panel, "title");
        let panel_body_px = font_px(&font_panel, "body");

        let mut theme_values: BTreeMap<String, String> = BTreeMap::new();
        let raw_values = overrides.theme_values.as_ref().unwrap_or_else(|| theme.values());
        for spec in STYLE_SPECS.iter() {
            if let Some(v) = style_value(raw_values, spec.key) {
                theme_values.insert(spec.key.to_string(), v);
            }
        }
        if let Some(map) = &overrides.style_values {
            for (k, v) in map {
                theme_values.insert(k.clone(), v.clone());
            }
        }

        Self {
            tokens, dark, scale, theme_requested: requested, theme_name, theme_is_builtin,
            theme_missing, theme_values, available_themes: list_custom_themes(), accent_override,
            notify_width, notify_position, margin_x, margin_y, body_lines, centre_body_lines,
            widgets, buttons_per_row, centre_position, header_parts, font_panel, font_popup,
            popup_title_px, popup_body_px, panel_title_px, panel_body_px, popup_title_font,
            popup_body_font, panel_title_font, panel_body_font,
            popup_output: output_name("popup", snapshot),
            osd_output: output_name("osd", snapshot),
            centre_output: output_name("centre", snapshot),
            solidity,
        }
    }

    pub fn header_has(&self, part: &str) -> bool {
        self.header_parts.iter().any(|p| p == part)
    }

    pub fn header_visible(&self) -> bool {
        !self.header_parts.is_empty()
    }

    /// Current value of a component style field, if the loaded theme or the
    /// backend override defines it.
    pub fn component_style(&self, key: &str) -> Option<&str> {
        self.theme_values.get(key).map(String::as_str)
    }

    pub fn style_label(&self, i18n: &crate::i18n::I18n, key: &str) -> String {
        let en = match key {
            "card.background" => "Notification card background",
            "panel.background" => "Panel background",
            "osd.background" => "OSD background",
            "accent" => "Theme accent",
            "text.primary" => "Primary text",
            "radius.card" => "Card corner radius",
            other => other,
        };
        i18n.maybe(en)
    }

    pub fn style_kind(key: &str) -> Option<StyleKind> {
        STYLE_SPECS.iter().find(|s| s.key == key).map(|s| s.kind)
    }
}

/// Validate a component style draft before sending it. Mirrors the core
/// rules so the error bar can appear without a round trip.
pub fn validate_style_value(key: &str, value: &str) -> Result<String, String> {
    let spec = STYLE_SPECS
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| format!("Unknown theme style: {key}"))?;
    let trimmed = value.trim();
    match spec.kind {
        StyleKind::Color => {
            if theme::parse_color(trimmed).is_some() {
                Ok(trimmed.to_string())
            } else {
                Err(format!("{key} must be a colour such as #rrggbb or rgba(r, g, b, a)"))
            }
        }
        StyleKind::Number { min, max } => {
            let number: f64 = trimmed
                .parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .ok_or_else(|| format!("{key} must be a number"))?;
            if number < min || number > max {
                Err(format!("{key} must be between {min} and {max}"))
            } else {
                Ok(trimmed.to_string())
            }
        }
    }
}

/// Evaluate a font edit draft for the validation shared with the mock.
pub fn normalize_font_value(field: &str, value: &str) -> Result<String, String> {
    match field {
        "main" => {
            let family = value.trim();
            if family.chars().count() > 128 {
                Err("Font family name is too long".to_string())
            } else {
                Ok(family.to_string())
            }
        }
        "size" => {
            let size: i32 = value
                .trim()
                .parse()
                .map_err(|_| "Font size must be a whole number".to_string())?;
            if !(notihub_core::font::FONT_SIZE_MIN..=notihub_core::font::FONT_SIZE_MAX).contains(&size) {
                Err(format!(
                    "Font size must be between {} and {}",
                    notihub_core::font::FONT_SIZE_MIN,
                    notihub_core::font::FONT_SIZE_MAX
                ))
            } else {
                Ok(size.to_string())
            }
        }
        "weight" => {
            let w: i32 = value.trim().parse().map_err(|_| "Font weight must be a number".to_string())?;
            if !notihub_core::font::VALID_WEIGHTS.contains(&w) {
                Err(format!(
                    "Font weight must be one of {}",
                    notihub_core::font::VALID_WEIGHTS.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ")
                ))
            } else {
                Ok(w.to_string())
            }
        }
        "shared" => Ok(if parse_bool(value, false) { "true".into() } else { "false".into() }),
        "spacing" => {
            let spacing: f64 = value
                .trim()
                .parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .ok_or_else(|| "Letter spacing must be a number".to_string())?;
            if !(-0.5..=2.0).contains(&spacing) {
                Err("Letter spacing must be between -0.5 and 2.0".to_string())
            } else {
                Ok(trim_f64(spacing))
            }
        }
        other => Err(format!("Unknown font field: {other}")),
    }
}

/// Parse the backend's opaque style-value map (mock/test helper).
pub fn style_overrides_from(values: &BTreeMap<String, String>) -> StyleOverrides {
    StyleOverrides { style_values: Some(values.clone()), ..StyleOverrides::default() }
}

// ---------------------------------------------------------------------------
// Configuration-value normalisation shared by the config view and the mock
// ---------------------------------------------------------------------------

fn value_to_string(value: &notihub_core::notifyconfig::Value) -> String {
    use notihub_core::notifyconfig::Value;
    match value {
        Value::Bool(v) => if *v { "true" } else { "false" }.to_string(),
        Value::Int(v) => v.to_string(),
        Value::UInt(v) => v.to_string(),
        Value::Float(v) => {
            let s = v.to_string();
            s
        }
        Value::String(v) => v.clone(),
        Value::Null => String::new(),
    }
}

/// The default value of a configuration key, used when the snapshot does not
/// carry it yet. Returns `None` for keys without a built-in default.
pub fn default_config_value(key: &str) -> Option<String> {
    if let Some(default) = notihub_core::notifyconfig::default_value_for(key) {
        return Some(value_to_string(&default));
    }
    let value = match key {
        "ThemeFile" | "AccentColor" | "NotifyOutput" | "OsdOutput" | "CentreOutput" | "Output" => "",
        "Theme" => "dark",
        "Scale" => "1",
        "NotifyWidth" => "380",
        "NotifyPosition" => "top-right",
        "NotifyMarginX" | "NotifyMarginY" => "0",
        "BodyLines" => "4",
        "CentreBodyLines" => "3",
        "CentrePosition" => "right",
        "ButtonsPerRow" => "5",
        "Solidity" => "1",
        "LevelStyle" | "IconStyle" | "OsdIcon" => "",
        "NotifyHeader" => "icon, appname, time, snooze, settings, close",
        "Widgets" => "title, mpris, volume, dnd, search, notifications, backlight, buttons-grid",
        "skip_display" | "history_ignore" | "always_collapsed" => "false",
        "timeout" | "snooze" => "0",
        _ => return None,
    };
    Some(value.to_string())
}

fn parse_numeric_bounded(name: &str, value: &str, min: f64, max: f64) -> Result<String, String> {
    let parsed: f64 = value
        .trim()
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| format!("{name} must be a number"))?;
    if parsed < min || parsed > max {
        return Err(format!("{name} must be between {min} and {max}"));
    }
    Ok(trim_f64(parsed))
}

fn trim_f64(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v}");
        s
    }
}

/// Validate and normalise one value before it is sent through `EditConfig`.
/// Mirrors the daemon/core rules so failures can be shown without a round trip.
/// `DoNotDisturb` is runtime state and is always rejected (PRD 7.4 baseline).
pub fn validate_config_value(section_name: &str, key: &str, value: &str) -> Result<String, String> {
    if key.eq_ignore_ascii_case("DoNotDisturb") {
        return Err("Do not disturb is runtime state and cannot be edited here".to_string());
    }
    let trimmed = value.trim();
    if let Some(spec) = notihub_core::notifyconfig::specs().iter().find(|s| s.key == key) {
        use notihub_core::notifyconfig::{Kind, Value};
        let parsed = match spec.kind {
            Kind::Bool => match trimmed.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "yes" => Value::Bool(true),
                "false" | "0" | "off" | "no" => Value::Bool(false),
                _ => return Err(format!("{key} must be true or false")),
            },
            Kind::Int => {
                let n: i64 = trimmed.parse().map_err(|_| format!("{key} must be a whole number"))?;
                Value::Int(n)
            }
            Kind::Enum(choices) => {
                if !choices.iter().any(|c| *c == trimmed) {
                    return Err(format!("{key} must be one of {}", choices.join(", ")));
                }
                Value::String(trimmed.to_string())
            }
        };
        return notihub_core::notifyconfig::normalise_value(key, parsed).map(|v| value_to_string(&v));
    }
    let lower_section = section_name.trim().trim_start_matches('[').trim_end_matches(']');
    if lower_section.starts_with("Rule app-") {
        return match key {
            "skip_display" | "history_ignore" | "always_collapsed" => match trimmed.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "yes" => Ok("true".into()),
                "false" | "0" | "off" | "no" => Ok("false".into()),
                _ => Err(format!("{key} must be true or false")),
            },
            "timeout" => {
                let n: i64 = trimmed.parse().map_err(|_| "timeout must be a whole number of milliseconds".to_string())?;
                if n < 0 {
                    Err("timeout cannot be negative".into())
                } else {
                    Ok(n.to_string())
                }
            }
            "snooze" => {
                let n: i64 = trimmed.parse().map_err(|_| "snooze must be a whole number of minutes".to_string())?;
                if !(0..=1440).contains(&n) {
                    Err("snooze must be between 0 and 1440 minutes".into())
                } else {
                    Ok(n.to_string())
                }
            }
            _ => Ok(trimmed.to_string()),
        };
    }
    match key {
        "Scale" => parse_numeric_bounded("Scale", trimmed, SCALE_MIN, SCALE_MAX),
        "Solidity" => parse_numeric_bounded("Solidity", trimmed, 0.0, 1.0),
        "NotifyWidth" => parse_numeric_bounded("NotifyWidth", trimmed, WIDTH_MIN as f64, WIDTH_MAX as f64),
        "NotifyMarginX" | "NotifyMarginY" => parse_numeric_bounded(key, trimmed, 0.0, 2000.0),
        "BodyLines" | "CentreBodyLines" => parse_numeric_bounded(key, trimmed, 1.0, 20.0),
        "ButtonsPerRow" => parse_numeric_bounded("ButtonsPerRow", trimmed, 1.0, 10.0),
        "Theme" => match trimmed.to_ascii_lowercase().as_str() {
            "dark" | "light" => Ok(trimmed.to_ascii_lowercase()),
            _ => Err("Theme must be dark or light".into()),
        },
        "ColourScheme" => match trimmed.to_ascii_lowercase().as_str() {
            "dark" | "light" => Ok(trimmed.to_ascii_lowercase()),
            _ => Err("Colour scheme must be dark or light".into()),
        },
        "NotifyPosition" => match trimmed.to_ascii_lowercase().as_str() {
            "top-left" | "top-centre" | "top-center" | "top-right" | "bottom-left" | "bottom-centre" | "bottom-center" | "bottom-right" => Ok(trimmed.to_ascii_lowercase()),
            _ => Err("NotifyPosition must be one of top-left, top-centre, top-right, bottom-left, bottom-centre, bottom-right".into()),
        },
        "CentrePosition" => match trimmed.to_ascii_lowercase().as_str() {
            "right" | "left" => Ok(trimmed.to_ascii_lowercase()),
            _ => Err("CentrePosition must be right or left".into()),
        },
        "AccentColor" => {
            if trimmed.is_empty() || theme::parse_color(trimmed).is_some() {
                Ok(trimmed.to_string())
            } else {
                Err("Accent colour must be #rgb, #rrggbb or rgba(...)".into())
            }
        }
        _ => Ok(trimmed.to_string()),
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn rejects_do_not_disturb() {
        assert!(validate_config_value("Notifications", "DoNotDisturb", "true").is_err());
    }

    #[test]
    fn validates_known_notification_keys() {
        assert_eq!(validate_config_value("Notifications", "Limit", "5").unwrap(), "5");
        assert_eq!(validate_config_value("Notifications", "Limit", "0").unwrap(), "0");
        assert!(validate_config_value("Notifications", "Limit", "-1").is_err());
        assert_eq!(validate_config_value("Notifications", "Enabled", "on").unwrap(), "true");
        assert!(validate_config_value("Notifications", "Enabled", "maybe").is_err());
        assert_eq!(validate_config_value("Notifications", "Language", "zh_CN").unwrap(), "zh_CN");
        assert!(validate_config_value("Notifications", "Language", "fr").is_err());
    }

    #[test]
    fn validates_appearance_extras() {
        assert_eq!(validate_config_value("Appearance", "Scale", "1.5").unwrap(), "1.5");
        assert_eq!(validate_config_value("Appearance", "Scale", "2").unwrap(), "2");
        assert!(validate_config_value("Appearance", "Scale", "2.01").is_err());
        assert!(validate_config_value("Appearance", "Scale", "0.59").is_err());
        assert!(validate_config_value("Appearance", "NotifyWidth", "239").is_err());
        assert!(validate_config_value("Appearance", "NotifyWidth", "901").is_err());
        assert_eq!(validate_config_value("Appearance", "AccentColor", "#ff0000").unwrap(), "#ff0000");
        assert_eq!(validate_config_value("Appearance", "AccentColor", "red").unwrap(), "red");
        assert!(validate_config_value("Appearance", "AccentColor", "not-a-colour").is_err());
        assert_eq!(validate_config_value("Appearance", "ThemeFile", "nord").unwrap(), "nord");
    }

    #[test]
    fn validates_rule_keys() {
        assert_eq!(validate_config_value("Rule app-mail", "skip_display", "true").unwrap(), "true");
        assert_eq!(validate_config_value("Rule app-mail", "timeout", "5000").unwrap(), "5000");
        assert!(validate_config_value("Rule app-mail", "timeout", "-1").is_err());
        assert_eq!(validate_config_value("Rule app-mail", "snooze", "15").unwrap(), "15");
    }

    #[test]
    fn defaults_cover_appearance_and_rules() {
        assert_eq!(default_config_value("NotifyWidth").as_deref(), Some("380"));
        assert_eq!(default_config_value("Theme").as_deref(), Some("dark"));
        assert_eq!(default_config_value("Limit").as_deref(), Some("4"));
        assert_eq!(default_config_value("nonexistent-key"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_list_keeps_notifications() {
        let parsed = parse_widgets(Some("title, volume, dnd"));
        assert!(parsed.iter().any(|w| w == "notifications"));
        assert!(parsed.iter().any(|w| w == "title"));
        let parsed = parse_widgets(Some("title,notifications,buttons-grid"));
        assert_eq!(parsed, vec!["title", "notifications", "buttons-grid"]);
        assert_eq!(parse_widgets(None).len(), DEFAULT_WIDGETS.len());
    }

    #[test]
    fn header_parts_empty_hides_row() {
        assert!(parse_header_parts(Some("")).is_empty());
        assert!(parse_header_parts(Some("none")).is_empty());
        assert_eq!(parse_header_parts(None).len(), DEFAULT_HEADER_PARTS.len());
        assert_eq!(parse_header_parts(Some("icon,close")), vec!["icon", "close"]);
    }

    #[test]
    fn scale_and_width_are_clamped() {
        assert_eq!(clamp_scale(0.1), 0.6);
        assert_eq!(clamp_scale(5.0), 2.0);
        assert_eq!(clamp_scale(f64::NAN), 1.0);
        assert_eq!(clamp_width(10), 240);
        assert_eq!(clamp_width(5000), 900);
    }

    #[test]
    fn style_validation_matches_core_rules() {
        assert!(validate_style_value("card.background", "#112233").is_ok());
        assert!(validate_style_value("card.background", "not-a-color").is_err());
        assert!(validate_style_value("radius.card", "12").is_ok());
        assert!(validate_style_value("radius.card", "9999").is_err());
        assert!(validate_style_value("radius.card", "abc").is_err());
        assert!(validate_style_value("bogus", "1").is_err());
    }

    #[test]
    fn font_validation() {
        assert!(normalize_font_value("main", "Noto Sans").is_ok());
        assert!(normalize_font_value("size", "14").is_ok());
        assert!(normalize_font_value("size", "3").is_err());
        assert!(normalize_font_value("weight", "450").is_err());
        assert!(normalize_font_value("weight", "700").is_ok());
    }

    #[test]
    fn appearance_values_build_style() {
        let mut snap = UISnapshot::default();
        let app = snap.config.values.entry("Appearance".into()).or_default();
        app.insert("Theme".into(), "light".into());
        app.insert("Scale".into(), "1.5".into());
        app.insert("NotifyWidth".into(), "500".into());
        app.insert("NotifyPosition".into(), "bottom-left".into());
        app.insert("NotifyMarginX".into(), "12".into());
        app.insert("NotifyMarginY".into(), "-5".into());
        app.insert("NotifyHeader".into(), "icon,close".into());
        app.insert("Widgets".into(), "title,notifications".into());
        app.insert("CentrePosition".into(), "left".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        assert!(!style.dark);
        assert_eq!(style.scale, 1.5);
        assert_eq!(style.notify_width, 750.0);
        assert_eq!(style.notify_position, "bottom-left");
        assert_eq!(style.margin_x, 12);
        assert_eq!(style.margin_y, 0);
        assert!(style.header_has("icon") && style.header_has("close"));
        assert!(!style.header_has("settings") && !style.header_has("snooze"));
        assert_eq!(style.widgets, vec!["title", "notifications"]);
        assert_eq!(style.centre_position, "left");
    }

    #[test]
    fn missing_theme_falls_back_to_default() {
        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default().insert("ThemeFile".into(), "definitely-missing-theme".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        assert!(style.theme_missing);
        assert!(style.theme_is_builtin);
    }

    #[test]
    fn builtin_theme_name_resolves() {
        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default().insert("ThemeFile".into(), "nord".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        assert!(!style.theme_missing);
        assert_eq!(style.theme_name, "nord");
    }

    #[test]
    fn accent_override_replaces_accent() {
        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default().insert("AccentColor".into(), "#ff0000".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        let c = iced(style.tokens.accent);
        assert!(c.r > 0.9 && c.g < 0.1 && c.b < 0.1);
    }

    #[test]
    fn output_names_follow_surface_keys() {
        let mut snap = UISnapshot::default();
        {
            let app = snap.config.values.entry("Appearance".into()).or_default();
            app.insert("Output".into(), "DP-1".into());
            app.insert("OsdOutput".into(), "HDMI-A-1".into());
        }
        assert_eq!(output_name("popup", &snap).as_deref(), Some("DP-1"));
        assert_eq!(output_name("osd", &snap).as_deref(), Some("HDMI-A-1"));
        assert_eq!(output_name("centre", &snap).as_deref(), Some("DP-1"));
        snap.config
            .values
            .entry("Appearance".into())
            .or_default()
            .insert("OsdOutput".into(), "current".into());
        assert_eq!(output_name("osd", &snap), None);
    }
}
