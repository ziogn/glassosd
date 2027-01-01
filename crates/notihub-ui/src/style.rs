// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Turns the daemon snapshot into resolved visual tokens: theme selection and
//! fallback, accent override, scaling, fonts, widths, margins, widget order and
//! output selection. Pure data; no iced runtime state.

use crate::model::UISnapshot;
use notihub_core::font::{self, FontConfig, FontEnvironment, FontRegionSettings, FontRole};
use notihub_core::paths;
use notihub_core::theme::{self, Rgba, StyleKind, Theme, ThemePaths, ThemeTokens, STYLE_SPECS};
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub const SCALE_MIN: f64 = 0.6;
pub const SCALE_MAX: f64 = 2.0;
pub const WIDTH_MIN: i32 = 240;
pub const WIDTH_MAX: i32 = 900;
pub const DEFAULT_WIDTH: i32 = 380;
pub const DEFAULT_POSITION: &str = "top-right";
pub const DEFAULT_CENTRE_POSITION: &str = "right";
pub const DEFAULT_WIDGETS: [&str; 8] = [
    "title", "mpris", "volume", "dnd", "search", "notifications", "brightness", "buttons-grid",
];
pub const DEFAULT_HEADER_PARTS: [&str; 6] = [
    "icon", "appname", "time", "snooze", "settings", "close",
];
pub const ACCENT_PRESETS: [&str; 7] = [
    "#3daee9", "#2ecc71", "#f1c40f", "#e67e22", "#e91e63", "#9b59b6", "#e74c3c",
];

/// One entry in the theme file list: display title (from the theme JSON's
/// `displayName`/`title`, falling back to the file stem), path and selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    pub name: String,
    pub title: String,
    pub path: String,
    pub selected: bool,
}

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

fn font_e_factor(role: &str) -> FontRole {
    if role == "title" { FontRole::Title } else { FontRole::Body }
}

/// Mirror of core's `resolve_family_list`: available main first, then
/// available fallbacks in order, then the system font (deduplicated). Shared
/// regions resolve body from the title family settings.
pub fn resolved_families(
    settings: &FontRegionSettings,
    role: &str,
    installed: &[String],
    system: &str,
) -> Vec<String> {
    let is_title = role == "title";
    let effective = if settings.shared || is_title { FontRole::Title } else { FontRole::Body };
    let mut families: Vec<String> = Vec::new();
    let main = settings.main(effective);
    if !main.is_empty() && installed.iter().any(|f| f == main) {
        families.push(main.to_string());
    }
    for fallback in settings.fallbacks(effective) {
        if installed.iter().any(|f| f == fallback) && !families.iter().any(|f| f == fallback) {
            families.push(fallback.clone());
        }
    }
    if !system.is_empty() && !families.iter().any(|f| f == system) {
        families.push(system.to_string());
    }
    families
}

/// The first resolved family becomes the iced face: the system font (or an
/// empty stack) uses iced's default sans-serif.
fn font_from_region(
    settings: &FontRegionSettings,
    role: &str,
    installed: &[String],
    system: &str,
) -> iced::Font {
    let families = resolved_families(settings, role, installed, system);
    let primary = families.first().map(String::as_str).unwrap_or("");
    let family = if primary.is_empty() || primary == system {
        iced::font::Family::SansSerif
    } else {
        iced::font::Family::Name(intern_family(primary))
    };
    iced::Font {
        family,
        weight: weight_from_i32(settings.font_weight(font_e_factor(role))),
        ..iced::Font::DEFAULT
    }
}

/// Core's pixel letter spacing formula: `(spacing - 1.0) * 0.1 * pixel_size`.
/// iced 0.14 has no letter-spacing API, so this is computed for display and
/// reported as a renderer limitation rather than applied.
pub fn letter_spacing_px(settings: &FontRegionSettings, role: &str, pixel_size: f64) -> f64 {
    let spacing = settings.letter_spacing(font_e_factor(role));
    (spacing - 1.0) * 0.1 * pixel_size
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

fn hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    theme::parse_color(hex).map(|c| (c.r, c.g, c.b))
}

fn rgb_hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    fn channel(v: u8) -> f64 {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

/// WCAG contrast ratio between two sRGB colours.
pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn mix_rgb(from: (u8, u8, u8), to: (u8, u8, u8), ratio: f64) -> (u8, u8, u8) {
    let mix = |a: u8, b: u8| -> u8 {
        (a as f64 + (b as f64 - a as f64) * ratio).round().clamp(0.0, 255.0) as u8
    };
    (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

/// Prototype `adjustAccent`: step the accent toward black (light panel) or
/// white (dark panel) in 12% mixes until WCAG contrast reaches 4.5, at most 18
/// steps. Returns the adjusted colour and whether it differs from the input.
pub fn adjust_accent_for_contrast(accent_hex: &str, background_hex: &str) -> (String, bool) {
    let Some(mut color) = hex_rgb(accent_hex) else {
        return (accent_hex.to_string(), false);
    };
    let bg = hex_rgb(background_hex).unwrap_or((0x0e, 0x0e, 0x10));
    let target = if relative_luminance(bg) > 0.4 { (0u8, 0u8, 0u8) } else { (255u8, 255u8, 255u8) };
    let original = color;
    let mut steps = 0;
    while contrast_ratio(color, bg) < 4.5 && steps < 18 {
        color = mix_rgb(color, target, 0.12);
        steps += 1;
    }
    let adjusted = color != original;
    (rgb_hex(color), adjusted)
}

fn theme_accent_name(theme_name: &str) -> String {
    match theme_name {
        "soft-neumorphic" => "靛蓝",
        "glass-light" => "暖橙",
        "luxury-dark" => "香槟金",
        "matte-night" => "暖琥珀",
        _ => "主题强调色",
    }
    .to_string()
}

fn theme_display_title(theme: &Theme) -> Option<String> {
    for key in ["displayName", "title"] {
        if let Some(title) = theme.values().get(key).and_then(Json::as_str) {
            let title = title.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

fn path_outside_search_dirs(path: &Path, paths: &ThemePaths) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else { return true };
    let Some(parent) = canonical.parent() else { return true };
    !paths.search_dirs.iter().any(|dir| {
        std::fs::canonicalize(dir).map(|d| d == parent).unwrap_or(false)
    })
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
    /// Injected font inventory and system font (tests / mock); defaults to the
    /// machine environment from `font_environment()`.
    pub installed_fonts: Option<Vec<String>>,
    pub system_font: Option<String>,
    /// Injected theme search paths (tests / mock).
    pub theme_paths: Option<ThemePaths>,
}

/// True when building a UiStyle would have to probe the machine's font
/// environment (fc-list / fc-match) unless overrides were supplied.
pub fn needs_font_environment(overrides: &StyleOverrides) -> bool {
    overrides.installed_fonts.is_none() && overrides.system_font.is_none()
}

/// Pin the font environment to empty placeholders so an initial style build
/// can run on the UI thread while the real environment is warmed in the
/// background. The caller refreshes the style once warming completes.
pub fn deferred_font_overrides(overrides: &StyleOverrides) -> StyleOverrides {
    let mut deferred = overrides.clone();
    if needs_font_environment(&deferred) {
        deferred.installed_fonts = Some(Vec::new());
        deferred.system_font = Some(String::new());
    }
    deferred
}

#[derive(Debug, Clone)]
pub struct UiStyle {
    pub tokens: ThemeTokens,
    pub dark: bool,
    pub scale: f64,
    pub theme_requested: String,
    pub theme_name: String,
    /// Human display title (theme `displayName`/`title`, or 内置默认主题).
    pub theme_title: String,
    pub theme_is_builtin: bool,
    pub theme_missing: bool,
    pub theme_invalid: bool,
    /// Loaded theme file path, when a file backed the theme.
    pub theme_path: Option<String>,
    /// The configured theme file loaded from outside the search paths.
    pub theme_outside: bool,
    pub theme_choices: Vec<ThemeChoice>,
    pub theme_values: BTreeMap<String, String>,
    pub available_themes: Vec<String>,
    pub accent_override: Option<String>,
    /// True when a parsed AccentColor override is active.
    pub accent_custom: bool,
    /// True when the override was darkened/lightened to meet 4.5 contrast.
    pub accent_adjusted: bool,
    /// Normalised override colour shown as the typed input before adjustment.
    pub accent_input: Option<String>,
    pub accent_effective_hex: String,
    pub accent_name: String,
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
    pub installed_fonts: Vec<String>,
    pub system_font: String,
    pub font_config_error: String,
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
        let theme_paths = overrides.theme_paths.clone().unwrap_or_default();
        let loaded_theme = Theme::load(&requested, &theme_paths);
        let loaded = loaded_theme.loaded();
        let theme_invalid = !loaded && !loaded_theme.errors().is_empty();
        let loaded_name = loaded_theme.name().to_string();
        let loaded_path = if loaded {
            loaded_theme.path().map(|p| p.display().to_string())
        } else {
            None
        };
        let theme_outside = loaded
            && !requested.is_empty()
            && loaded_theme.path().map(|p| path_outside_search_dirs(p, &theme_paths)).unwrap_or(false);
        let theme = if loaded {
            loaded_theme
        } else if let Some(builtin) = Theme::builtin(&requested) {
            builtin
        } else {
            Theme::builtin_default()
        };
        let theme_is_builtin = !loaded;
        let theme_missing = !loaded
            && !theme_invalid
            && !requested.is_empty()
            && requested != "theme.json"
            && Theme::builtin(&requested).is_none();
        let theme_name = if loaded {
            loaded_name
        } else if !requested.is_empty() {
            requested.clone()
        } else {
            theme.name().to_string()
        };
        let theme_title = if loaded {
            theme_display_title(&theme).unwrap_or_else(|| theme_name.clone())
        } else if !requested.is_empty() {
            theme_display_title(&theme).unwrap_or_else(|| requested.clone())
        } else {
            "内置默认主题".to_string()
        };
        let theme_choices: Vec<ThemeChoice> = theme::list_theme_entries(&theme_paths, &requested)
            .into_iter()
            .map(|e| ThemeChoice {
                name: e.name,
                title: e.title,
                path: e.path.display().to_string(),
                selected: e.selected,
            })
            .collect();
        let available_themes = theme_choices.iter().map(|c| c.name.clone()).collect();
        let mut tokens = ThemeTokens::from_theme_scaled(&theme, dark, scale);
        let accent_override = cfg(snapshot, "Appearance", "AccentColor")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        let accent_custom = accent_override.as_deref().and_then(hex_rgb);
        let mut accent_adjusted = false;
        let mut accent_input = None;
        let accent_name = if let Some(rgb) = accent_custom {
            let input_hex = rgb_hex(rgb);
            let background_hex = tokens.panel_background.to_hex_rgb();
            let (effective_hex, adjusted) = adjust_accent_for_contrast(&input_hex, &background_hex);
            let eff = hex_rgb(&effective_hex).unwrap_or(rgb);
            let accent = Rgba::new(eff.0, eff.1, eff.2, 1.0);
            tokens.accent = accent;
            if !tokens.has_accent_graphic {
                tokens.accent_graphic = accent;
            }
            tokens.link = accent;
            accent_adjusted = adjusted;
            accent_input = Some(input_hex);
            "自定义强调色".to_string()
        } else {
            theme_accent_name(&theme_name)
        };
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
        let env_base = if overrides.installed_fonts.is_some() || overrides.system_font.is_some() {
            FontEnvironment::default()
        } else {
            font::font_environment()
        };
        let installed_fonts = overrides.installed_fonts.clone().unwrap_or(env_base.installed);
        let system_font = overrides.system_font.clone().unwrap_or(env_base.system_font);
        let font_config_error = font_cfg.error_message().to_string();
        let font_panel = overrides.font_panel.clone().unwrap_or_else(|| font_cfg.panel().clone());
        let font_popup = overrides.font_popup.clone().unwrap_or_else(|| font_cfg.popup().clone());
        let popup_title_font = font_from_region(&font_popup, "title", &installed_fonts, &system_font);
        let popup_body_font = font_from_region(&font_popup, "body", &installed_fonts, &system_font);
        let panel_title_font = font_from_region(&font_panel, "title", &installed_fonts, &system_font);
        let panel_body_font = font_from_region(&font_panel, "body", &installed_fonts, &system_font);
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
        let accent_effective_hex = tokens.accent.to_hex_rgb();

        Self {
            tokens, dark, scale, theme_requested: requested, theme_name, theme_is_builtin,
            theme_title, theme_missing, theme_invalid, theme_path: loaded_path,
            theme_outside, theme_choices, theme_values, available_themes, accent_override,
            accent_custom: accent_custom.is_some(), accent_adjusted, accent_input,
            accent_effective_hex,
            accent_name,
            notify_width, notify_position, margin_x, margin_y, body_lines, centre_body_lines,
            widgets, buttons_per_row, centre_position, header_parts, font_panel, font_popup,
            popup_title_px, popup_body_px, panel_title_px, panel_body_px, popup_title_font,
            popup_body_font, panel_title_font, panel_body_font,
            installed_fonts, system_font, font_config_error,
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

    pub fn region_settings(&self, region: &str) -> &FontRegionSettings {
        if region == "popup" { &self.font_popup } else { &self.font_panel }
    }

    /// Resolved family stack for a region/role (main, fallbacks, system),
    /// mirroring core font resolution.
    pub fn font_stack(&self, region: &str, role: &str) -> Vec<String> {
        resolved_families(self.region_settings(region), role, &self.installed_fonts, &self.system_font)
    }

    /// Whether the configured main family for a region/role is installed.
    /// Shared regions read the title main family, as core does.
    pub fn font_main_installed(&self, region: &str, role: &str) -> bool {
        let settings = self.region_settings(region);
        let is_title = role == "title";
        let effective = if settings.shared || is_title { FontRole::Title } else { FontRole::Body };
        font::family_available(settings.main(effective), &self.installed_fonts)
    }

    pub fn font_available(&self, family: &str) -> bool {
        font::family_available(family, &self.installed_fonts)
    }

    /// Configured letter spacing in em units (`1.0` = normal tracking).
    pub fn letter_spacing_em(&self, region: &str, role: &str) -> f64 {
        self.region_settings(region).letter_spacing(font_e_factor(role))
    }

    /// Pixel tracking from core's formula; see `letter_spacing_px`.
    pub fn font_tracking_px(&self, region: &str, role: &str) -> f64 {
        let settings = self.region_settings(region);
        let px = font_px(settings, role) as f64;
        letter_spacing_px(settings, role, px)
    }

    /// Accent source pill text from the prototype.
    pub fn accent_pill(&self) -> &'static str {
        if !self.accent_custom {
            "来自主题"
        } else if self.accent_adjusted {
            "已自动加深"
        } else {
            "自定义"
        }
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
        "Widgets" => "title, mpris, volume, dnd, search, notifications, brightness, buttons-grid",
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
    fn deferred_font_overrides_avoid_environment_probe() {
        let overrides = StyleOverrides::default();
        assert!(needs_font_environment(&overrides));
        let deferred = deferred_font_overrides(&overrides);
        assert!(!needs_font_environment(&deferred));
        let snap = UISnapshot::default();
        let style = UiStyle::from_snapshot(&snap, &deferred);
        assert!(style.installed_fonts.is_empty());
        assert_eq!(style.system_font, "");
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
        assert!(style.accent_custom);
        assert!(style.accent_adjusted);
        assert_eq!(style.accent_pill(), "已自动加深");
        assert_eq!(style.accent_input.as_deref(), Some("#ff0000"));
        let a = style.tokens.accent;
        let bg = style.tokens.panel_background;
        assert!(contrast_ratio((a.r, a.g, a.b), (bg.r, bg.g, bg.b)) >= 4.5);
        assert_ne!(style.accent_effective_hex, "#ff0000");
    }

    #[test]
    fn accent_override_keeps_contrasting_colour() {
        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default().insert("AccentColor".into(), "#ffffff".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        assert!(style.accent_custom);
        assert!(!style.accent_adjusted);
        assert_eq!(style.accent_pill(), "自定义");
        assert_eq!(style.accent_effective_hex, "#ffffff");
    }

    #[test]
    fn accent_follows_theme_without_override() {
        let mut snap = UISnapshot::default();
        snap.config
            .values
            .entry("Appearance".into())
            .or_default()
            .insert("ThemeFile".into(), "glass-light.json".into());
        let style = UiStyle::from_snapshot(&snap, &StyleOverrides::default());
        assert!(!style.accent_custom);
        assert_eq!(style.accent_pill(), "来自主题");
        assert_eq!(style.accent_name, "暖橙");
    }

    #[test]
    fn font_stack_applies_fallbacks_and_system() {
        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default().insert("Widgets".into(), "title".into());
        let mut popup = FontRegionSettings {
            shared: false,
            body_main: "Missing Font".into(),
            body_fallbacks: vec!["Fallback B".into(), "Missing Two".into(), "Fallback B".into()],
            body_size: 20,
            body_spacing: 1.5,
            ..FontRegionSettings::default()
        };
        popup.title_main = "Main Installed".into();
        let overrides = StyleOverrides {
            font_popup: Some(popup),
            installed_fonts: Some(vec!["Main Installed".into(), "Fallback B".into()]),
            system_font: Some("System Sans".into()),
            theme_paths: Some(ThemePaths::with_dirs(std::env::temp_dir(), Vec::<std::path::PathBuf>::new())),
            ..StyleOverrides::default()
        };
        let style = UiStyle::from_snapshot(&snap, &overrides);
        assert!(!style.font_main_installed("popup", "body"));
        assert!(style.font_main_installed("popup", "title"));
        assert_eq!(
            style.font_stack("popup", "body"),
            vec!["Fallback B".to_string(), "System Sans".to_string()]
        );
        assert!((style.letter_spacing_em("popup", "body") - 1.5).abs() < 1e-9);
        assert!((style.font_tracking_px("popup", "body") - 1.0).abs() < 1e-9);
    }

    #[test]
    fn shared_font_uses_title_main_for_body() {
        let popup = FontRegionSettings {
            shared: true,
            title_main: "Shared Main".into(),
            body_main: "Ignored Body".into(),
            ..FontRegionSettings::default()
        };
        let env = vec!["Shared Main".to_string(), "Ignored Body".to_string()];
        assert_eq!(resolved_families(&popup, "body", &env, "Sys"), vec!["Shared Main".to_string(), "Sys".to_string()]);
        assert!(!resolved_families(&popup, "body", &env, "").is_empty());
    }

    #[test]
    fn accent_contrast_reaches_wcag_threshold() {
        let (hex, adjusted) = adjust_accent_for_contrast("#ff0000", "#3a3a3a");
        assert!(adjusted);
        let c = hex_rgb(&hex).unwrap();
        assert!(contrast_ratio(c, (0x3a, 0x3a, 0x3a)) >= 4.5);
        let (same, adjusted) = adjust_accent_for_contrast("#ffffff", "#0e0e10");
        assert!(!adjusted);
        assert_eq!(same, "#ffffff");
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

    #[test]
    fn theme_choices_titles_paths_and_warnings() {
        let base = std::env::temp_dir().join(format!("notihub-ui-style-test-{}", std::process::id()));
        let themes_dir = base.join("themes");
        let outside_dir = base.join("elsewhere");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&themes_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(themes_dir.join("alpha.json"), "{\"displayName\":\"Alpha 主题\"}").unwrap();
        std::fs::write(themes_dir.join("broken.json"), "{ not json").unwrap();
        let outside_file = outside_dir.join("outside.json");
        std::fs::write(&outside_file, "{\"displayName\":\"Outside 主题\"}").unwrap();
        let theme_paths = ThemePaths::with_dirs(&base, vec![themes_dir.clone()]);

        let mut snap = UISnapshot::default();
        snap.config.values.entry("Appearance".into()).or_default()
            .insert("ThemeFile".into(), outside_file.display().to_string());
        let overrides = StyleOverrides {
            theme_paths: Some(theme_paths.clone()),
            ..StyleOverrides::default()
        };
        let style = UiStyle::from_snapshot(&snap, &overrides);
        assert!(style.theme_outside);
        assert!(!style.theme_missing);
        assert_eq!(style.theme_title, "Outside 主题");
        assert_eq!(style.theme_path.as_deref(), Some(outside_file.display().to_string().as_str()));
        assert!(style.theme_choices.iter().any(|c| c.name == "alpha" && c.title == "Alpha 主题" && c.path.ends_with("alpha.json")));

        snap.config.values.entry("Appearance".into()).or_default()
            .insert("ThemeFile".into(), "alpha.json".into());
        let style = UiStyle::from_snapshot(&snap, &overrides);
        assert!(!style.theme_outside);
        assert_eq!(style.theme_title, "Alpha 主题");
        assert!(style.theme_choices.iter().any(|c| c.name == "alpha" && c.selected));

        snap.config.values.entry("Appearance".into()).or_default()
            .insert("ThemeFile".into(), "broken.json".into());
        let style = UiStyle::from_snapshot(&snap, &overrides);
        assert!(style.theme_invalid);
        assert!(!style.theme_missing);
        let _ = std::fs::remove_dir_all(&base);
    }
}
