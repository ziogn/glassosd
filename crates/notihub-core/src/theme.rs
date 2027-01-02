//! Theme model, loading, colour parsing and the Theme configuration view.
//!
//! Behaviour mirrors the Qt implementation in src/theme.cpp and
//! src/themeconfig.cpp:
//!
//! * A theme is a JSON object in one of the searched directories
//!   (~/.config/notihub/themes/NAME.json, ~/.local/share/notihub/themes/,
//!   ... then /usr/share/notihub/themes/). An absolute path in
//!   [Appearance] ThemeFile is loaded directly. Candidates that cannot be
//!   read are skipped silently; candidates with invalid JSON (or a non-object
//!   root) are reported with a byte offset and the next candidate is tried.
//!   When no candidate loads, the built-in defaults (Style.qml token defaults)
//!   apply and loaded() is false.
//! * Token lookup prefers a flat root key over a nested dotted path and
//!   resolves @key references up to a depth of 8.
//! * Colours accept #rgb, #rrggbb, #rrggbbaa, rgb(r, g, b) and
//!   rgba(r, g, b, a).
//! * The Theme configuration view (ThemeConfig) persists
//!   [Appearance] ThemeFile, Theme and AccentColor in notihubrc and
//!   edits the six documented style keys of the selected custom theme file,
//!   preserving every other key and the nested structure.
//!
//! All user-visible and installation paths use the notiHub name (notihub).

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::config::{display_path, Config};
use crate::paths;

/// Maximum @key reference depth, matching Theme::kMaxRefDepth.
pub const MAX_REF_DEPTH: usize = 8;
/// Accent colour used when [Appearance] AccentColor is not set.
pub const DEFAULT_ACCENT: &str = "#3daee9";
/// Default accent identical to DEFAULT_ACCENT, in parsed form.
pub const DEFAULT_ACCENT_RGBA: Rgba = Rgba::new(0x3d, 0xae, 0xe9, 1.0);

/// The themes shipped with notiHub (embedded from the repository themes/ dir).
pub const BUILTIN_THEME_NAMES: [&str; 10] = [
    "frosted",
    "glass-dark",
    "glass-light",
    "liquid-glass",
    "luxury-dark",
    "material-dark",
    "matte-night",
    "nord",
    "rose",
    "soft-neumorphic",
];

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn builtin_theme_json_named(name: &str) -> Option<&'static str> {
    match name {
        "frosted" => Some(include_str!("../../../themes/frosted.json")),
        "glass-dark" => Some(include_str!("../../../themes/glass-dark.json")),
        "glass-light" => Some(include_str!("../../../themes/glass-light.json")),
        "liquid-glass" => Some(include_str!("../../../themes/liquid-glass.json")),
        "luxury-dark" => Some(include_str!("../../../themes/luxury-dark.json")),
        "material-dark" => Some(include_str!("../../../themes/material-dark.json")),
        "matte-night" => Some(include_str!("../../../themes/matte-night.json")),
        "nord" => Some(include_str!("../../../themes/nord.json")),
        "rose" => Some(include_str!("../../../themes/rose.json")),
        "soft-neumorphic" => Some(include_str!("../../../themes/soft-neumorphic.json")),
        _ => None,
    }
}

/// JSON text of a theme shipped with notiHub, embedded at compile time.
pub fn builtin_theme_json(name: &str) -> Option<&'static str> {
    builtin_theme_json_named(name)
}

// ---------------------------------------------------------------------------
// Colour
// ---------------------------------------------------------------------------

/// An sRGB colour with 8-bit channels and a floating point alpha (0..=1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba::new(0, 0, 0, 0.0);
    pub const WHITE: Rgba = Rgba::new(255, 255, 255, 1.0);
    pub const BLACK: Rgba = Rgba::new(0, 0, 0, 1.0);

    pub const fn new(r: u8, g: u8, b: u8, a: f64) -> Self {
        Self { r, g, b, a }
    }

    /// Build from 0..=1 RGB(A) components (QML Qt.rgba style).
    pub fn from_unit(r: f64, g: f64, b: f64, a: f64) -> Self {
        let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self { r: to_u8(r), g: to_u8(g), b: to_u8(b), a: a.clamp(0.0, 1.0) }
    }

    pub fn with_alpha(self, a: f64) -> Self {
        Self { a: a.clamp(0.0, 1.0), ..self }
    }

    pub fn opaque(self) -> Self {
        Self { a: 1.0, ..self }
    }

    pub fn rgba8(self) -> [u8; 4] {
        [self.r, self.g, self.b, (self.a.clamp(0.0, 1.0) * 255.0).round() as u8]
    }

    /// Parse a colour specification: #rgb, #rrggbb, #rrggbbaa, rgb()/rgba(),
    /// or a small set of SVG/CSS colour names (transparent, white, ...).
    pub fn parse(spec: &str) -> Option<Self> {
        parse_color(spec)
    }

    /// Lowercase #rrggbb.
    pub fn to_hex_rgb(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Lowercase #rrggbbaa (alpha rounded to 8 bits).
    pub fn to_hex_rgba(self) -> String {
        let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, a)
    }

    /// rgba(r, g, b, a) in the same style as Style.colorCss.
    pub fn to_css(self) -> String {
        format!("rgba({}, {}, {}, {})", self.r, self.g, self.b, self.a)
    }

    /// QColor::darker(factor): divide the HSV value (maximum channel) by the
    /// factor, keeping saturation/hue and alpha.
    pub fn darker(self, factor: f64) -> Self {
        if factor <= 0.0 || factor == 1.0 {
            return self;
        }
        let scale = 1.0 / factor;
        let ch = |v: u8| (v as f64 * scale).clamp(0.0, 255.0).round() as u8;
        Self { r: ch(self.r), g: ch(self.g), b: ch(self.b), a: self.a }
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.a >= 1.0 {
            f.write_str(&self.to_hex_rgb())
        } else {
            f.write_str(&self.to_css())
        }
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_hex_color(hex: &str) -> Option<Rgba> {
    let bytes = hex.as_bytes();
    if !bytes.iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |hi: u8, lo: u8| -> Option<u8> { Some(hex_nibble(hi)? * 16 + hex_nibble(lo)?) };
    match bytes.len() {
        3 => {
            let r = hex_nibble(bytes[0])? * 17;
            let g = hex_nibble(bytes[1])? * 17;
            let b = hex_nibble(bytes[2])? * 17;
            Some(Rgba::new(r, g, b, 1.0))
        }
        6 => Some(Rgba::new(byte(bytes[0], bytes[1])?, byte(bytes[2], bytes[3])?, byte(bytes[4], bytes[5])?, 1.0)),
        8 => {
            let a = byte(bytes[6], bytes[7])? as f64 / 255.0;
            Some(Rgba::new(byte(bytes[0], bytes[1])?, byte(bytes[2], bytes[3])?, byte(bytes[4], bytes[5])?, a))
        }
        _ => None,
    }
}

fn named_color(name: &str) -> Option<Rgba> {
    let c = match name {
        "transparent" => Rgba::new(0, 0, 0, 0.0),
        "black" => Rgba::new(0, 0, 0, 1.0),
        "white" => Rgba::new(255, 255, 255, 1.0),
        "red" => Rgba::new(255, 0, 0, 1.0),
        "lime" => Rgba::new(0, 255, 0, 1.0),
        "green" => Rgba::new(0, 128, 0, 1.0),
        "blue" => Rgba::new(0, 0, 255, 1.0),
        "yellow" => Rgba::new(255, 255, 0, 1.0),
        "cyan" | "aqua" => Rgba::new(0, 255, 255, 1.0),
        "magenta" | "fuchsia" => Rgba::new(255, 0, 255, 1.0),
        "gray" | "grey" => Rgba::new(128, 128, 128, 1.0),
        "silver" => Rgba::new(192, 192, 192, 1.0),
        "maroon" => Rgba::new(128, 0, 0, 1.0),
        "olive" => Rgba::new(128, 128, 0, 1.0),
        "navy" => Rgba::new(0, 0, 128, 1.0),
        "teal" => Rgba::new(0, 128, 128, 1.0),
        "purple" => Rgba::new(128, 0, 128, 1.0),
        "orange" => Rgba::new(255, 165, 0, 1.0),
        _ => return None,
    };
    Some(c)
}

fn rgba_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)^rgba?\(\s*([0-9.]+)\s*,\s*([0-9.]+)\s*,\s*([0-9.]+)\s*(?:,\s*([0-9.]+)\s*)?\)$",
        )
        .expect("valid rgba regex")
    })
}

fn style_rgba_regex() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)^rgba?\(\s*[0-9]+(?:\.[0-9]+)?\s*,\s*[0-9]+(?:\.[0-9]+)?\s*,\s*[0-9]+(?:\.[0-9]+)?\s*(?:,\s*[0-9]+(?:\.[0-9]+)?\s*)?\)$",
        )
        .expect("valid style rgba regex")
    })
}

/// Parse a colour the way theme.cpp parseColor does: trim, then hex (with
/// #rgb/#rrggbb/#rrggbbaa), rgb()/rgba() with clamped channels, or a named
/// colour. Unlike the style editor, named colours are accepted here because
/// QColor(spec) accepted them.
pub fn parse_color(spec: &str) -> Option<Rgba> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(caps) = rgba_regex().captures(s) {
        let component = |m: &str| -> Option<u8> {
            let v: f64 = m.parse().ok()?;
            if !v.is_finite() {
                return None;
            }
            Some(v.clamp(0.0, 255.0) as u8)
        };
        let r = component(&caps[1])?;
        let g = component(&caps[2])?;
        let b = component(&caps[3])?;
        let a = match caps.get(4) {
            Some(m) => {
                let mut v: f64 = m.as_str().parse().ok()?;
                if !v.is_finite() {
                    return None;
                }
                if v > 1.0 {
                    v /= 255.0;
                }
                v
            }
            None => 1.0,
        };
        return Some(Rgba::new(r, g, b, a.clamp(0.0, 1.0)));
    }
    named_color(&s.to_ascii_lowercase())
}

/// Whether value is acceptable for a colour style field (accent etc.):
/// @ref (no whitespace) or #rgb / #rrggbb / rgb(...) / rgba(...).
pub fn is_valid_style_color(value: &str) -> bool {
    let t = value.trim();
    if let Some(rest) = t.strip_prefix('@') {
        return !rest.is_empty() && !t.chars().any(char::is_whitespace);
    }
    if let Some(hex) = t.strip_prefix('#') {
        return matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    style_rgba_regex().is_match(t)
}

// ---------------------------------------------------------------------------
// JSON error location
// ---------------------------------------------------------------------------

/// Translate a serde_json error line/column into a byte offset in text.
/// serde_json columns are 1-based byte offsets on the line.
pub fn json_error_offset(text: &str, err: &serde_json::Error) -> (usize, usize, usize) {
    let line = err.line().max(1);
    let column = err.column().max(1);
    let mut line_start = 0usize;
    if line > 1 {
        let mut seen = 1usize;
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                seen += 1;
                if seen == line {
                    line_start = i + 1;
                    break;
                }
            }
        }
        if seen < line {
            line_start = text.len();
        }
    }
    let offset = line_start.saturating_add(column - 1).min(text.len());
    (offset, line, column)
}

// ---------------------------------------------------------------------------
// Theme paths
// ---------------------------------------------------------------------------

/// Injectable theme locations: the config directory (for the legacy
/// config_dir/theme.json fallback) and the ordered theme search directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePaths {
    pub config_dir: PathBuf,
    pub search_dirs: Vec<PathBuf>,
}

impl Default for ThemePaths {
    fn default() -> Self {
        Self { config_dir: paths::notihub_config_dir(), search_dirs: paths::theme_search_paths() }
    }
}

impl ThemePaths {
    pub fn new(config_dir: impl Into<PathBuf>, search_dirs: Vec<PathBuf>) -> Self {
        Self { config_dir: config_dir.into(), search_dirs }
    }

    pub fn with_dirs<I, P>(config_dir: impl Into<PathBuf>, search_dirs: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        Self {
            config_dir: config_dir.into(),
            search_dirs: search_dirs.into_iter().map(Into::into).collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// Theme loading
// ---------------------------------------------------------------------------

/// Why a theme candidate failed to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeLoadErrorKind {
    InvalidJson,
    NotObject,
}

/// A reported theme load failure (invalid JSON or non-object root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeLoadError {
    pub path: PathBuf,
    pub kind: ThemeLoadErrorKind,
    /// Byte offset of the JSON error (0 for NotObject).
    pub offset: usize,
    /// 1-based line (0 for NotObject).
    pub line: usize,
    /// 1-based byte column (0 for NotObject).
    pub column: usize,
    pub message: String,
}

impl fmt::Display for ThemeLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ThemeLoadError {}

fn complete_base_name(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(idx) if idx > 0 => file_name[..idx].to_string(),
        _ => file_name.to_string(),
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|cwd| cwd.join(path)).unwrap_or_else(|_| path.to_path_buf())
    }
}

fn nested_lookup<'a>(root: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    let mut parts = key.split('.');
    let first = parts.next()?;
    let mut current = root.get(first)?;
    for part in parts {
        match current {
            Value::Object(map) => current = map.get(part)?,
            _ => return None,
        }
    }
    Some(current)
}

/// A loaded theme: the JSON object plus lookup helpers.
#[derive(Debug, Clone)]
pub struct Theme {
    values: Map<String, Value>,
    name: String,
    path: Option<PathBuf>,
    loaded: bool,
    errors: Vec<ThemeLoadError>,
    revision: u64,
    requested: String,
    paths: ThemePaths,
    rc_user: Option<PathBuf>,
    rc_system: Option<PathBuf>,
}

impl Default for Theme {
    fn default() -> Self {
        Self::builtin_default()
    }
}

impl Theme {
    fn base(
        requested: String,
        paths: ThemePaths,
        rc_user: Option<PathBuf>,
        rc_system: Option<PathBuf>,
    ) -> Self {
        Self {
            values: Map::new(),
            name: String::new(),
            path: None,
            loaded: false,
            errors: Vec::new(),
            revision: 1,
            requested,
            paths,
            rc_user,
            rc_system,
        }
    }

    /// Load a theme requested by name, or by absolute path when requested is
    /// absolute. An empty request looks for config_dir/theme.json.
    pub fn load(requested: &str, paths: &ThemePaths) -> Self {
        let mut theme = Self::base(requested.to_string(), paths.clone(), None, None);
        theme.read_values();
        theme
    }

    /// Load the theme named by [Appearance] ThemeFile in config. The
    /// configuration's user/system paths are remembered so reload() re-reads
    /// the rc file as well.
    pub fn from_config(config: &Config, paths: &ThemePaths) -> Self {
        let requested = config.get("Appearance", "ThemeFile").unwrap_or_default();
        let rc_user = config.user_path().map(Path::to_path_buf);
        let rc_system = config.system_path().map(Path::to_path_buf);
        let mut theme = Self::base(requested, paths.clone(), rc_user, rc_system);
        theme.read_values();
        theme
    }

    /// Load from an explicit rc file pair and theme paths (for tests/tools).
    pub fn load_from_rc(
        paths: &ThemePaths,
        rc_user: impl Into<PathBuf>,
        rc_system: Option<PathBuf>,
    ) -> Self {
        let user = rc_user.into();
        let config = match rc_system {
            Some(system) => Config::with_paths(user, system),
            None => Config::with_user_path(user),
        };
        Self::from_config(&config, paths)
    }

    /// Load using the default notiHub paths and the real rc files.
    pub fn load_default() -> Self {
        let config = Config::new();
        Self::from_config(&config, &ThemePaths::default())
    }

    /// A theme with no values: all tokens fall back to their built-in defaults.
    pub fn builtin_default() -> Self {
        Self::base(String::new(), ThemePaths::default(), None, None)
    }

    /// Parse one of the embedded themes shipped with notiHub.
    pub fn builtin(name: &str) -> Option<Self> {
        let json = builtin_theme_json(name)?;
        let value: Value = serde_json::from_str(json).ok()?;
        let values = value.as_object()?.clone();
        Some(Self {
            values,
            name: name.to_string(),
            path: None,
            loaded: true,
            errors: Vec::new(),
            revision: 1,
            requested: name.to_string(),
            paths: ThemePaths::default(),
            rc_user: None,
            rc_system: None,
        })
    }

    /// Parse theme JSON text directly. name is used as the theme name and
    /// as the reported path on error.
    pub fn from_json_str(name: &str, json: &str) -> Result<Self, ThemeLoadError> {
        match serde_json::from_str::<Value>(json) {
            Ok(Value::Object(values)) => Ok(Self {
                values,
                name: complete_base_name(name),
                path: None,
                loaded: true,
                errors: Vec::new(),
                revision: 1,
                requested: name.to_string(),
                paths: ThemePaths::default(),
                rc_user: None,
                rc_system: None,
            }),
            Ok(_) => Err(ThemeLoadError {
                path: PathBuf::from(name),
                kind: ThemeLoadErrorKind::NotObject,
                offset: 0,
                line: 0,
                column: 0,
                message: format!("{name} must contain a JSON object"),
            }),
            Err(err) => {
                let (offset, line, column) = json_error_offset(json, &err);
                Err(ThemeLoadError {
                    path: PathBuf::from(name),
                    kind: ThemeLoadErrorKind::InvalidJson,
                    offset,
                    line,
                    column,
                    message: format!("{name} is not valid JSON at offset {offset}: {err}"),
                })
            }
        }
    }

    /// Re-read the request from notihubrc when this Theme was loaded from a
    /// Config, then reload the theme file(s) from disk.
    pub fn reload(&mut self) {
        if let Some(user) = self.rc_user.clone() {
            let config = match self.rc_system.clone() {
                Some(system) => Config::with_paths(user, system),
                None => Config::with_user_path(user),
            };
            self.requested = config.get("Appearance", "ThemeFile").unwrap_or_default();
        }
        self.read_values();
        self.revision += 1;
    }

    fn candidate_files(&self) -> Vec<PathBuf> {
        let requested = &self.requested;
        if requested.is_empty() {
            return vec![self.paths.config_dir.join("theme.json")];
        }
        if Path::new(requested).is_absolute() {
            return vec![PathBuf::from(requested)];
        }
        let mut out = Vec::new();
        for dir in &self.paths.search_dirs {
            out.push(dir.join(format!("{requested}.json")));
            out.push(dir.join(requested));
        }
        out
    }

    fn read_values(&mut self) {
        self.values = Map::new();
        self.name = String::new();
        self.path = None;
        self.loaded = false;
        self.errors.clear();
        for candidate in self.candidate_files() {
            let text = match fs::read_to_string(&candidate) {
                Ok(text) => text,
                Err(_) => continue,
            };
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(values)) => {
                    let file_name = candidate
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.values = values;
                    self.name = complete_base_name(&file_name);
                    self.path = Some(absolute_path(&candidate));
                    self.loaded = true;
                    break;
                }
                Ok(_) => {
                    let message = format!("{} must contain a JSON object", candidate.display());
                    log::warn!("notihub: {message}");
                    self.errors.push(ThemeLoadError {
                        path: candidate,
                        kind: ThemeLoadErrorKind::NotObject,
                        offset: 0,
                        line: 0,
                        column: 0,
                        message,
                    });
                }
                Err(err) => {
                    let (offset, line, column) = json_error_offset(&text, &err);
                    let message = format!(
                        "{} is not valid JSON at offset {offset}: {err}",
                        candidate.display()
                    );
                    log::warn!("notihub: {message}");
                    self.errors.push(ThemeLoadError {
                        path: candidate,
                        kind: ThemeLoadErrorKind::InvalidJson,
                        offset,
                        line,
                        column,
                        message,
                    });
                }
            }
        }
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    /// Theme name: the complete base name of the loaded file (nord.json -> nord).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Absolute path of the loaded theme file, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether a theme file was loaded successfully. False means the built-in
    /// defaults apply.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Errors collected during the most recent load (invalid candidates that
    /// were skipped). Empty when a candidate loaded first or all were missing.
    pub fn errors(&self) -> &[ThemeLoadError] {
        &self.errors
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn requested(&self) -> &str {
        &self.requested
    }

    pub fn paths(&self) -> &ThemePaths {
        &self.paths
    }

    /// Look up a token. Flat root keys win over nested dotted paths; @key
    /// strings are followed up to MAX_REF_DEPTH hops. Missing/unresolvable
    /// keys return None.
    pub fn lookup(&self, key: &str) -> Option<&Value> {
        self.lookup_inner(key, 0)
    }

    fn lookup_inner(&self, key: &str, depth: usize) -> Option<&Value> {
        if depth > MAX_REF_DEPTH || self.values.is_empty() {
            return None;
        }
        let value = match self.values.get(key) {
            Some(v) => v,
            None => nested_lookup(&self.values, key)?,
        };
        if let Some(s) = value.as_str() {
            if s.len() > 1 && s.starts_with('@') {
                return self.lookup_inner(&s[1..], depth + 1);
            }
        }
        Some(value)
    }

    /// Colour token, with a fallback for missing/invalid values.
    pub fn color(&self, key: &str, fallback: Rgba) -> Rgba {
        match self.lookup(key).and_then(Value::as_str) {
            Some(spec) => match parse_color(spec) {
                Some(c) => c,
                None => {
                    log::warn!("notihub: invalid colour for theme key {key}: {spec}");
                    fallback
                }
            },
            None => fallback,
        }
    }

    /// Numeric token (serde_json numbers only), with a fallback.
    pub fn num(&self, key: &str, fallback: f64) -> f64 {
        self.lookup(key).and_then(Value::as_f64).unwrap_or(fallback)
    }

    /// String token, with a fallback for missing/non-string values.
    pub fn str(&self, key: &str, fallback: &str) -> String {
        self.lookup(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| fallback.to_string())
    }

    /// Boolean token, with a fallback for missing/non-boolean values.
    pub fn flag(&self, key: &str, fallback: bool) -> bool {
        self.lookup(key).and_then(Value::as_bool).unwrap_or(fallback)
    }

    /// List token with @key members resolved. Object members keep only
    /// string/number/bool members; null/array/object members are dropped.
    /// Primitive entries are returned as-is. Non-array values yield [].
    pub fn list(&self, key: &str) -> Vec<Value> {
        let Some(Value::Array(items)) = self.lookup(key) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            match item {
                Value::Object(map) => {
                    let mut resolved = Map::new();
                    for (member_key, member_value) in map {
                        let value: Value = match member_value.as_str() {
                            Some(s) if s.len() > 1 && s.starts_with('@') => {
                                match self.lookup_inner(&s[1..], 1) {
                                    Some(found) => found.clone(),
                                    None => continue,
                                }
                            }
                            _ => member_value.clone(),
                        };
                        match value {
                            Value::String(_) | Value::Number(_) | Value::Bool(_) => {
                                resolved.insert(member_key.clone(), value);
                            }
                            _ => {}
                        }
                    }
                    out.push(Value::Object(resolved));
                }
                Value::String(_) | Value::Number(_) | Value::Bool(_) => out.push(item.clone()),
                _ => {}
            }
        }
        out
    }

    /// Resolve an optional colour token (missing/invalid -> None).
    pub fn color_opt(&self, key: &str) -> Option<Rgba> {
        self.lookup(key).and_then(Value::as_str).and_then(parse_color)
    }
}

// ---------------------------------------------------------------------------
// Theme tokens (Style.qml compatible)
// ---------------------------------------------------------------------------

/// One entry of shadow.layers or shadow.pressed.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowLayer {
    pub x: f64,
    pub y: f64,
    pub blur: f64,
    pub spread: f64,
    pub color: Rgba,
    pub inset: bool,
}

/// One entry of background.spots.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundSpot {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub color: Rgba,
}

/// All resolved theme tokens documented in man/notihubrc(5) and used by
/// qml/Style.qml. Defaults match the Style.qml fallbacks for dark schemes
/// (and their light counterparts when dark is false). Pixel defaults are
/// multiplied by scale (theme values are used as given, like QML).
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeTokens {
    pub dark: bool,
    pub scale: f64,

    // Colours
    pub accent: Rgba,
    pub accent_on: Rgba,
    pub accent_graphic: Rgba,
    pub has_accent_graphic: bool,
    pub link: Rgba,
    pub divider: Rgba,
    pub focus_color: Rgba,
    pub text_primary: Rgba,
    pub text_muted: Rgba,
    pub text_secondary: Rgba,
    pub card_background: Rgba,
    pub panel_background: Rgba,
    pub osd_background: Rgba,
    pub entry_background: Rgba,
    pub entry_background_hover: Rgba,
    pub entry_edge: Rgba,
    pub surface_solid: Rgba,
    pub glass_enabled: bool,
    pub glass_fallback: Option<Rgba>,
    pub has_glass_fallback: bool,
    pub glass_edge: Rgba,
    pub glass_sheen: Rgba,
    pub card_sheen: Rgba,
    pub edge_outer: Rgba,
    pub edge_inner: Rgba,
    pub edge_width: i32,
    pub card_stack_edge: Rgba,
    pub card_stack_seam: Rgba,
    pub input_background: Rgba,
    pub input_edge: Rgba,
    pub has_input_tokens: bool,
    pub osd_icon_color: Rgba,
    pub osd_value_color: Rgba,
    pub osd_accent_color: Rgba,
    pub has_osd_value_token: bool,
    pub toggle_off: Rgba,
    pub toggle_thumb: Rgba,
    pub toggle_knob: Rgba,
    pub slider_track: Rgba,
    pub slider_thumb: Rgba,
    pub slider_thumb_edge: Rgba,
    pub control_fill: Rgba,
    pub control_fill_hover: Rgba,
    pub control_fill_active: Rgba,
    pub control_edge: Rgba,
    pub chip_idle: Rgba,
    pub urgency_critical: Rgba,
    pub shadow_color: Rgba,

    // Shapes and spacing
    pub radius_card: i32,
    pub radius_panel: i32,
    pub radius_osd: i32,
    pub radius_settings: i32,
    pub radius_button: i32,
    pub radius_pill: bool,
    pub radius_chip_ratio: f64,
    pub focus_width: i32,
    pub spacing_padding: i32,
    pub spacing_pill_padding_h: i32,
    pub spacing_gap: i32,
    pub spacing_card_gap: i32,
    pub spacing_screen_margin: i32,
    pub spacing_osd_top_margin: i32,
    pub size_icon: i32,
    pub size_notify_icon: i32,
    pub size_bar_height: i32,
    pub size_osd_min_width: i32,
    pub size_osd_min_width_text: i32,
    pub size_control_height: i32,
    pub size_hit_target: i32,
    pub size_osd_min_height: i32,
    pub size_osd_value: i32,
    pub size_osd_icon: i32,
    pub level_segments: i32,
    pub level_segment_height: i32,
    pub level_segment_gap: i32,
    pub stack_depth: i32,
    pub stack_offset: i32,
    pub stack_inset: i32,
    pub stack_radius: i32,
    pub stack_falloff: f64,
    pub chip_halo_width: i32,
    pub icon_dimmed_opacity: f64,

    // Blur / motion / shadow / backdrop
    pub blur_saturation: f64,
    pub blur_contrast: f64,
    pub blur_intensity: f64,
    pub motion_in: i32,
    pub motion_out: i32,
    pub motion_rise: i32,
    pub motion_swipe_travel: i32,
    pub motion_swipe_commit: f64,
    pub motion_swipe_spring: i32,
    pub shadow_opacity: f64,
    pub shadow_blur: i32,
    pub shadow_spread: f64,
    pub shadow_offset_y: i32,
    pub shadow_pad: i32,
    pub shadow_cards: bool,
    pub shadow_layers: Vec<ShadowLayer>,
    pub pressed_shadow_layers: Vec<ShadowLayer>,
    pub background_enabled: bool,
    pub background_color: Rgba,
    pub background_spots: Vec<BackgroundSpot>,
}

fn parse_shadow_layers(theme: &Theme, key: &str) -> Vec<ShadowLayer> {
    let mut out = Vec::new();
    for item in theme.list(key) {
        let Value::Object(map) = item else { continue };
        let num = |k: &str, fallback: f64| map.get(k).and_then(Value::as_f64).unwrap_or(fallback);
        let color = map.get("color").and_then(Value::as_str).and_then(parse_color);
        out.push(ShadowLayer {
            x: num("x", 0.0),
            y: num("y", 0.0),
            blur: num("blur", 0.0),
            spread: num("spread", 0.0),
            color: color.unwrap_or(Rgba::TRANSPARENT),
            inset: map.get("inset").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    out
}

fn parse_background_spots(theme: &Theme) -> Vec<BackgroundSpot> {
    let mut out = Vec::new();
    for item in theme.list("background.spots") {
        let Value::Object(map) = item else { continue };
        let Some(color) = map.get("color").and_then(Value::as_str).and_then(parse_color) else {
            continue;
        };
        let num = |k: &str, fallback: f64| map.get(k).and_then(Value::as_f64).unwrap_or(fallback);
        out.push(BackgroundSpot {
            x: num("x", 0.5),
            y: num("y", 0.5),
            radius: num("radius", 0.45),
            color,
        });
    }
    out
}

impl ThemeTokens {
    /// Resolve all tokens for the given colour scheme at scale 1.0.
    pub fn from_theme(theme: &Theme, dark: bool) -> Self {
        Self::from_theme_scaled(theme, dark, 1.0)
    }

    /// Resolve all tokens, scaling pixel defaults by scale (Appearance.scale).
    pub fn from_theme_scaled(theme: &Theme, dark: bool, scale: f64) -> Self {
        let px = |logical: f64| -> f64 { (logical * scale).round() };
        let int_px = |key: &str, logical: f64| -> i32 {
            theme.num(key, px(logical)).round() as i32
        };
        let int_plain = |key: &str, default: f64| -> i32 { theme.num(key, default).round() as i32 };
        let real = |key: &str, default: f64| -> f64 { theme.num(key, default) };
        let color = |key: &str, fallback: Rgba| -> Rgba { theme.color(key, fallback) };
        let has_str = |key: &str| -> bool { !theme.str(key, "").is_empty() };

        let accent = color("accent", DEFAULT_ACCENT_RGBA);
        let accent_on = if has_str("accent.on") {
            color("accent.on", Rgba::WHITE)
        } else {
            Rgba::WHITE
        };
        let has_accent_graphic = has_str("accent.graphic");
        let accent_graphic = color("accent.graphic", accent);
        let link = color("link", accent);
        let text_primary = color("text.primary", if dark { Rgba::new(0xf4, 0xf6, 0xf8, 1.0) } else { Rgba::new(0x16, 0x18, 0x1c, 1.0) });
        let text_muted = color(
            "text.muted",
            if dark { Rgba::new(0xf4, 0xf6, 0xf8, 0.88) } else { Rgba::new(0x16, 0x18, 0x1c, 0.78) },
        );
        let text_secondary = color(
            "text.secondary",
            if dark { Rgba::new(0xf4, 0xf6, 0xf8, 0.60) } else { Rgba::new(0x16, 0x18, 0x1c, 0.68) },
        );

        let card_raw = if has_str("glass.card") {
            color("glass.card", Rgba::new(255, 255, 255, 0.62))
        } else {
            color(
                "card.background",
                if dark { Rgba::new(0x16, 0x19, 0x1d, 0.975) } else { Rgba::new(0xfc, 0xfc, 0xfd, 0.985) },
            )
        };
        let panel_raw = if has_str("glass.panel") {
            color("glass.panel", Rgba::new(255, 255, 255, 0.62))
        } else {
            color(
                "panel.background",
                if dark { Rgba::new(0x14, 0x17, 0x1b, 0.93) } else { Rgba::new(0xf4, 0xf5, 0xf8, 0.92) },
            )
        };
        let osd_raw = if has_str("glass.osd") {
            color("glass.osd", Rgba::new(255, 255, 255, 0.62))
        } else {
            color(
                "osd.background",
                if dark { Rgba::new(0x16, 0x19, 0x1d, 0.84) } else { Rgba::new(0xf7, 0xf8, 0xfa, 0.80) },
            )
        };

        let glass_enabled = theme.flag("glass.enabled", true);
        let has_glass_fallback = has_str("glass.fallback");
        let glass_fallback = if has_glass_fallback {
            Some(color("glass.fallback", Rgba::new(0xf7, 0xf9, 0xfc, 1.0)))
        } else {
            None
        };

        let entry_background = color(
            "entry.background",
            if dark { Rgba::new(0x28, 0x2e, 0x36, 1.0) } else { Rgba::new(0xff, 0xff, 0xff, 1.0) },
        );
        let entry_background_hover = color(
            "entry.backgroundHover",
            if dark { Rgba::new(0x33, 0x3a, 0x43, 1.0) } else { Rgba::new(0xed, 0xef, 0xf3, 1.0) },
        );
        let entry_edge = color(
            "entry.edge",
            if dark { Rgba::new(255, 255, 255, 0.07) } else { Rgba::new(0, 0, 0, 0.09) },
        );
        let surface_solid = color(
            "surface.solid",
            if dark { Rgba::new(0x17, 0x1a, 0x1f, 1.0) } else { Rgba::new(0xfd, 0xfd, 0xfe, 1.0) },
        );
        let glass_edge = color(
            "glass.edge",
            if dark { Rgba::new(255, 255, 255, 0.22) } else { Rgba::new(255, 255, 255, 0.55) },
        );
        let glass_sheen = color(
            "glass.sheen",
            if dark { Rgba::new(255, 255, 255, 0.07) } else { Rgba::new(255, 255, 255, 0.55) },
        );
        let card_sheen = color(
            "card.sheen",
            if dark { Rgba::new(255, 255, 255, 0.028) } else { Rgba::new(255, 255, 255, 0.5) },
        );
        let edge_outer = color(
            "edge.outer",
            if dark { Rgba::new(255, 255, 255, 0.09) } else { Rgba::new(0, 0, 0, 0.10) },
        );
        let edge_inner = color("edge.inner", Rgba::new(255, 255, 255, 0.05));
        let card_stack_edge = color("card.stackEdge", card_raw.darker(1.12));
        let card_stack_seam = color(
            "card.stackSeam",
            if dark { Rgba::new(0, 0, 0, 0.55) } else { Rgba::new(0, 0, 0, 0.18) },
        );

        let control_fill = color(
            "control.fill",
            if dark { Rgba::new(255, 255, 255, 0.13) } else { Rgba::new(0, 0, 0, 0.06) },
        );
        let control_fill_hover = color(
            "control.fillHover",
            if dark { Rgba::new(255, 255, 255, 0.22) } else { Rgba::new(0, 0, 0, 0.12) },
        );
        let control_fill_active = color(
            "control.fillActive",
            if dark { Rgba::new(255, 255, 255, 0.30) } else { Rgba::new(0, 0, 0, 0.18) },
        );
        let control_edge = color(
            "control.edge",
            if dark { Rgba::new(255, 255, 255, 0.14) } else { Rgba::new(0, 0, 0, 0.10) },
        );
        let chip_idle = color(
            "chip.idle",
            if dark { Rgba::new(255, 255, 255, 0.07) } else { Rgba::new(0, 0, 0, 0.06) },
        );
        let slider_track = color(
            "slider.track",
            if dark { Rgba::new(255, 255, 255, 0.15) } else { Rgba::new(0, 0, 0, 0.13) },
        );
        let has_input_tokens = has_str("input.background");
        let input_background = color("input.background", entry_background);
        let input_edge = color("input.edge", entry_edge);
        let has_osd_value_token = has_str("osd.valueColor");

        let radius_card = int_px("radius.card", 16.0);
        let radius_panel = int_plain("radius.panel", (radius_card + 4) as f64);
        let radius_osd = int_plain("radius.osd", 16.0);
        let radius_settings = int_plain("radius.settings", -1.0);
        let radius_button = int_plain("radius.button", -1.0);
        let focus_width = int_plain("focus.width", 2.0);
        let edge_width = int_plain("edge.width", 1.0);

        let spacing_padding = int_px("spacing.padding", 12.0);
        let spacing_pill_padding_h = int_px("spacing.pillPaddingH", 20.0);
        let spacing_gap = int_px("spacing.gap", 13.0);
        let spacing_card_gap = int_plain("spacing.cardGap", 8.0);
        let spacing_screen_margin = int_plain("spacing.screenMargin", 10.0);
        let spacing_osd_top_margin = int_px("spacing.osdTopMargin", 118.0);

        let size_icon = int_px("size.icon", 21.0);
        let size_notify_icon = int_px("size.notifyIcon", 30.0);
        let size_bar_height = int_px("size.barHeight", 6.0);
        let size_osd_min_width = int_px("size.osdMinWidth", 268.0);
        let size_osd_min_width_text = int_px("size.osdMinWidthText", 150.0);
        let size_control_height = int_px("size.controlHeight", 40.0);
        let size_hit_target = int_plain("size.hitTarget", 0.0);
        let size_osd_min_height = int_plain("size.osdMinHeight", 0.0);
        let size_osd_value = int_plain("size.osdValue", 0.0);
        let size_osd_icon = int_px("size.osdIcon", 22.0);

        let level_segments = int_plain("level.segments", 16.0);
        let level_segment_height = int_px("level.segmentHeight", 14.0);
        let level_segment_gap = int_plain("level.segmentGap", 3.0);

        let stack_depth = int_plain("stack.depth", 2.0).max(0);
        let stack_offset = int_plain("stack.offset", 9.0);
        let stack_inset = int_plain("stack.inset", 8.0);
        let stack_radius = int_plain("stack.radius", radius_card as f64);
        let stack_falloff = real("stack.falloff", 0.78).clamp(0.2, 1.0);

        let shadow_pad = int_plain("shadow.pad", 42.0);
        let motion_in = int_plain("motion.in", 225.0);
        let motion_out = int_plain("motion.out", 195.0);
        let motion_rise = int_plain("motion.rise", 14.0);
        let motion_swipe_travel = int_plain("motion.swipeTravel", shadow_pad as f64);
        let motion_swipe_commit = real("motion.swipeCommit", 0.28);
        let motion_swipe_spring = int_plain("motion.swipeSpring", 200.0);

        let shadow_layers = parse_shadow_layers(theme, "shadow.layers");
        let pressed_shadow_layers = parse_shadow_layers(theme, "shadow.pressed");
        let background_spots = parse_background_spots(theme);

        Self {
            dark,
            scale,
            accent,
            accent_on,
            accent_graphic,
            has_accent_graphic,
            link,
            divider: color("divider", control_edge),
            focus_color: accent,
            text_primary,
            text_muted,
            text_secondary,
            card_background: card_raw,
            panel_background: panel_raw,
            osd_background: osd_raw,
            entry_background,
            entry_background_hover,
            entry_edge,
            surface_solid,
            glass_enabled,
            glass_fallback,
            has_glass_fallback,
            glass_edge,
            glass_sheen,
            card_sheen,
            edge_outer,
            edge_inner,
            edge_width,
            card_stack_edge,
            card_stack_seam,
            input_background,
            input_edge,
            has_input_tokens,
            osd_icon_color: color("osd.iconColor", Rgba::WHITE),
            osd_value_color: color("osd.valueColor", text_primary),
            osd_accent_color: color("osd.accentColor", accent),
            has_osd_value_token,
            toggle_off: color("toggle.off", control_fill),
            toggle_thumb: color("toggle.thumb", Rgba::WHITE),
            toggle_knob: color("toggle.knob", Rgba::WHITE),
            slider_track,
            slider_thumb: color("slider.thumb", Rgba::WHITE),
            slider_thumb_edge: color("slider.thumbEdge", Rgba::TRANSPARENT),
            control_fill,
            control_fill_hover,
            control_fill_active,
            control_edge,
            chip_idle,
            urgency_critical: color("urgency.critical", Rgba::new(0xda, 0x44, 0x53, 1.0)),
            shadow_color: color("shadow.color", Rgba::BLACK),
            radius_card,
            radius_panel,
            radius_osd,
            radius_settings,
            radius_button,
            radius_pill: theme.flag("radius.pill", true),
            radius_chip_ratio: real("radius.chipRatio", 0.32),
            focus_width,
            spacing_padding,
            spacing_pill_padding_h,
            spacing_gap,
            spacing_card_gap,
            spacing_screen_margin,
            spacing_osd_top_margin,
            size_icon,
            size_notify_icon,
            size_bar_height,
            size_osd_min_width,
            size_osd_min_width_text,
            size_control_height,
            size_hit_target,
            size_osd_min_height,
            size_osd_value,
            size_osd_icon,
            level_segments,
            level_segment_height,
            level_segment_gap,
            stack_depth,
            stack_offset,
            stack_inset,
            stack_radius,
            stack_falloff,
            chip_halo_width: int_plain("chip.haloWidth", 5.0),
            icon_dimmed_opacity: real("icon.dimmedOpacity", 0.32),
            blur_saturation: real("blur.saturation", 1.80),
            blur_contrast: real("blur.contrast", 0.32),
            blur_intensity: real("blur.intensity", if dark { 0.92 } else { 1.12 }),
            motion_in,
            motion_out,
            motion_rise,
            motion_swipe_travel,
            motion_swipe_commit,
            motion_swipe_spring,
            shadow_opacity: real("shadow.opacity", if dark { 0.48 } else { 0.22 }),
            shadow_blur: int_plain("shadow.blur", 40.0),
            shadow_spread: real("shadow.spread", 1.0),
            shadow_offset_y: int_plain("shadow.offsetY", 8.0),
            shadow_pad,
            shadow_cards: theme.flag("shadow.cards", false),
            shadow_layers,
            pressed_shadow_layers,
            background_enabled: theme.flag("background.enabled", false),
            background_color: color("background.color", Rgba::new(0xea, 0xf0, 0xf6, 1.0)),
            background_spots,
        }
    }

    pub fn glass_fallback_color(&self) -> Rgba {
        self.glass_fallback.unwrap_or(Rgba::new(0xf7, 0xf9, 0xfc, 1.0))
    }

    /// Apply Style.glass(c): opaque when glass is disabled, the glass fallback
    /// when blur is unavailable / Solidity is at the solid end, otherwise
    /// push alpha toward 1 by max(blur-floor, solidity).
    pub fn apply_glass(&self, c: Rgba, blur_available: bool, solidity: f64) -> Rgba {
        if !self.glass_enabled {
            return Rgba::new(c.r, c.g, c.b, 1.0);
        }
        if self.has_glass_fallback && (!blur_available || solidity >= 1.0) {
            let fb = self.glass_fallback_color();
            return Rgba::new(fb.r, fb.g, fb.b, 1.0);
        }
        let floor: f64 = if blur_available { 0.0 } else { 0.90 };
        let s = floor.max(solidity);
        Rgba::new(c.r, c.g, c.b, (c.a + (1.0 - c.a) * s).clamp(0.0, 1.0))
    }

    pub fn card_background_glass(&self, blur_available: bool, solidity: f64) -> Rgba {
        self.apply_glass(self.card_background, blur_available, solidity)
    }

    pub fn panel_background_glass(&self, blur_available: bool, solidity: f64) -> Rgba {
        self.apply_glass(self.panel_background, blur_available, solidity)
    }

    pub fn osd_background_glass(&self, blur_available: bool, solidity: f64) -> Rgba {
        self.apply_glass(self.osd_background, blur_available, solidity)
    }

    pub fn chip_accent(&self) -> Rgba {
        Rgba::new(self.accent.r, self.accent.g, self.accent.b, 0.95)
    }

    pub fn chip_halo(&self) -> Rgba {
        Rgba::new(self.accent.r, self.accent.g, self.accent.b, 0.26)
    }
}

// ---------------------------------------------------------------------------
// Style specs and theme file style editing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StyleKind {
    Color,
    Number { min: f64, max: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleSpec {
    pub key: &'static str,
    pub kind: StyleKind,
}

/// The six component style fields exposed by the Theme configuration view.
/// Font settings deliberately live in fonts.json instead.
pub const STYLE_SPECS: [StyleSpec; 6] = [
    StyleSpec { key: "card.background", kind: StyleKind::Color },
    StyleSpec { key: "panel.background", kind: StyleKind::Color },
    StyleSpec { key: "osd.background", kind: StyleKind::Color },
    StyleSpec { key: "accent", kind: StyleKind::Color },
    StyleSpec { key: "text.primary", kind: StyleKind::Color },
    StyleSpec { key: "radius.card", kind: StyleKind::Number { min: 0.0, max: 512.0 } },
];

pub const STYLE_BUILTIN_MESSAGE: &str =
    "The built-in theme has no theme file. Select a custom theme file to edit component styles.";
pub const STYLE_NO_FILE_MESSAGE: &str = "No writable theme file is selected";

pub fn style_spec(key: &str) -> Option<&'static StyleSpec> {
    STYLE_SPECS.iter().find(|spec| spec.key == key)
}

fn find_style_value<'a>(root: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    if let Some(v) = root.get(key) {
        return Some(v);
    }
    nested_lookup(root, key)
}

fn nested_value_mut<'a>(root: &'a mut Map<String, Value>, parts: &[&str]) -> Option<&'a mut Value> {
    let (first, rest) = parts.split_first()?;
    let value = root.get_mut(*first)?;
    if rest.is_empty() {
        return Some(value);
    }
    match value {
        Value::Object(map) => nested_value_mut(map, rest),
        _ => None,
    }
}

fn set_style_value_in_object(root: &mut Map<String, Value>, key: &str, value: Value) {
    if root.contains_key(key) {
        root.insert(key.to_string(), value);
        return;
    }
    if key.contains('.') {
        let parts: Vec<&str> = key.split('.').collect();
        if let Some(slot) = nested_value_mut(root, &parts) {
            *slot = value;
            return;
        }
    }
    root.insert(key.to_string(), value);
}

fn format_json_number(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    if let Some(f) = n.as_f64() {
        if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 {
            return format!("{f:.0}");
        }
        return format!("{f}");
    }
    n.to_string()
}

fn format_bound(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

fn json_number(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::Null)
    }
}

fn is_readable(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o444 == 0 {
            return false;
        }
    }
    true
}

fn is_readable_regular(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && is_readable(&meta),
        Err(_) => false,
    }
}

fn is_writable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        _ => return false,
    }
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt as _;
        let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // access(2) checks the effective user's permissions (mode bits, ACLs,
        // read-only mounts); Permissions::readonly() only inspects the mode
        // bits and would call a root-owned 0644 file writable.
        if unsafe { libc::access(c_path.as_ptr(), libc::W_OK) } != 0 {
            return false;
        }
        // Atomic saves create a temporary file next to the target, so the
        // containing directory must be writable and searchable too.
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let Ok(c_parent) = CString::new(parent.as_os_str().as_bytes()) else {
            return false;
        };
        unsafe { libc::access(c_parent.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        !fs::metadata(path)
            .map(|meta| meta.permissions().readonly())
            .unwrap_or(true)
    }
}

fn write_theme_file_atomic(path: &Path, content: &str) -> io::Result<()> {
    if fs::metadata(path).is_ok() && !is_writable_file(path) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "read-only"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&parent)?;
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("theme.json");
    let mut tmp_path = PathBuf::new();
    let mut file = None;
    for _ in 0..100 {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.tmp.{}.{n}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(f) => {
                tmp_path = candidate;
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let Some(mut file) = file else {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "could not allocate a temporary file"));
    };
    let result = (|| -> io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Some(perms) = existing_perms {
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Theme scan and selection
// ---------------------------------------------------------------------------

/// One entry of the theme list shown in the Theme configuration view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEntry {
    pub name: String,
    pub title: String,
    pub path: PathBuf,
    pub selected: bool,
}

fn theme_title_from_file(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let object = value.as_object()?;
    for key in ["displayName", "title"] {
        if let Some(s) = object.get(key).and_then(Value::as_str) {
            let title = s.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

/// Public wrapper around the theme directory scan, used by the UI's theme list.
pub fn list_theme_entries(paths: &ThemePaths, current: &str) -> Vec<ThemeEntry> {
    scan_theme_entries(paths, current)
}

fn scan_theme_entries(paths: &ThemePaths, current: &str) -> Vec<ThemeEntry> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let current_canonical = if !current.is_empty() && Path::new(current).is_absolute() {
        fs::canonicalize(current).ok()
    } else {
        None
    };
    for dir in &paths.search_dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json")
            })
            .collect();
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        for file in files {
            let file_name = file
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = complete_base_name(&file_name);
            if name.is_empty() || !seen.insert(name.clone()) {
                continue;
            }
            let abs = absolute_path(&file);
            let mut selected = current == name || current == format!("{name}.json");
            if !selected {
                if let Some(want) = &current_canonical {
                    if let Ok(got) = fs::canonicalize(&abs) {
                        selected = &got == want;
                    }
                }
            }
            let title = theme_title_from_file(&abs).unwrap_or_else(|| name.clone());
            out.push(ThemeEntry { name, title, path: abs, selected });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Theme configuration view
// ---------------------------------------------------------------------------

/// Counters standing in for the Qt ThemeConfig signals: each successful
/// mutation increments the matching counter(s).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThemeChangeCounts {
    pub current_theme: u64,
    pub themes: u64,
    pub color_scheme: u64,
    pub accent: u64,
    pub style: u64,
}

/// The Theme page of the built-in configuration view: selects ThemeFile,
/// Theme and AccentColor in notihubrc and edits the selected custom theme's
/// style fields.
#[derive(Debug, Clone)]
pub struct ThemeConfig {
    config: Config,
    paths: ThemePaths,
    current_theme: String,
    color_scheme: String,
    accent_color: String,
    accent_overridden: bool,
    themes: Vec<ThemeEntry>,
    error: String,
    style_editable: bool,
    style_path: String,
    style_message: String,
    style_values: BTreeMap<String, String>,
    changes: ThemeChangeCounts,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeConfig {
    /// Default paths: ~/.config/notihubrc over /etc/xdg/notihubrc and the
    /// standard notiHub theme search path.
    pub fn new() -> Self {
        Self::with_paths(Config::new(), ThemePaths::default())
    }

    /// Injectable construction: config supplies the rc files, paths the
    /// theme search directories.
    pub fn with_paths(config: Config, paths: ThemePaths) -> Self {
        let mut this = Self {
            config,
            paths,
            current_theme: String::new(),
            color_scheme: "dark".to_string(),
            accent_color: DEFAULT_ACCENT.to_string(),
            accent_overridden: false,
            themes: Vec::new(),
            error: String::new(),
            style_editable: false,
            style_path: String::new(),
            style_message: String::new(),
            style_values: BTreeMap::new(),
            changes: ThemeChangeCounts::default(),
        };
        this.refresh_all();
        this
    }

    /// Convenience constructor with only a user rc file path.
    pub fn with_user_config(rc_path: impl Into<PathBuf>, paths: ThemePaths) -> Self {
        Self::with_paths(Config::with_user_path(rc_path), paths)
    }

    fn refresh_all(&mut self) {
        self.read_state();
        self.scan_themes();
        self.refresh_style_state();
    }

    /// Re-read notihubrc and rescan themes and the style state.
    pub fn reload(&mut self) {
        self.config.reload();
        self.refresh_all();
        self.error.clear();
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn current_theme(&self) -> &str {
        &self.current_theme
    }

    /// "dark" or "light".
    pub fn color_scheme(&self) -> &str {
        &self.color_scheme
    }

    pub fn accent_overridden(&self) -> bool {
        self.accent_overridden
    }

    /// Effective accent as lowercase #rrggbb (DEFAULT_ACCENT when not overridden).
    pub fn accent_color(&self) -> &str {
        &self.accent_color
    }

    pub fn themes(&self) -> &[ThemeEntry] {
        &self.themes
    }

    pub fn style_editable(&self) -> bool {
        self.style_editable
    }

    pub fn style_path(&self) -> &str {
        &self.style_path
    }

    pub fn style_message(&self) -> &str {
        &self.style_message
    }

    pub fn style_values(&self) -> &BTreeMap<String, String> {
        &self.style_values
    }

    pub fn style_value(&self, key: &str) -> Option<&str> {
        self.style_values.get(key).map(String::as_str)
    }

    pub fn changes(&self) -> ThemeChangeCounts {
        self.changes
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn paths(&self) -> &ThemePaths {
        &self.paths
    }

    fn read_state(&mut self) {
        self.current_theme = self.config.get("Appearance", "ThemeFile").unwrap_or_default();
        let theme = self.config.get("Appearance", "Theme").unwrap_or_default();
        self.color_scheme = if theme.trim().eq_ignore_ascii_case("light") {
            "light".to_string()
        } else {
            "dark".to_string()
        };
        let accent = self.config.get("Appearance", "AccentColor").unwrap_or_default();
        match parse_accent_override(accent.trim()) {
            Some(rgba) => {
                self.accent_overridden = true;
                self.accent_color = rgba.to_hex_rgb();
            }
            None => {
                self.accent_overridden = false;
                self.accent_color = DEFAULT_ACCENT.to_string();
            }
        }
    }

    fn scan_themes(&mut self) {
        self.themes = scan_theme_entries(&self.paths, &self.current_theme);
    }

    fn style_candidates(&self, current: &str) -> Vec<PathBuf> {
        let current = current.trim();
        if current.is_empty() {
            return Vec::new();
        }
        if Path::new(current).is_absolute() {
            let path = PathBuf::from(current);
            return if self.is_theme_dir_child(&path) { vec![path] } else { Vec::new() };
        }
        // Relative ThemeFile values must be a single theme name; anything
        // with separators or dot segments could escape the theme directories.
        if current == "."
            || current == ".."
            || current.contains('/')
            || current.contains('\\')
            || Path::new(current).file_name().and_then(|f| f.to_str()) != Some(current)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for dir in &self.paths.search_dirs {
            for candidate in [dir.join(format!("{current}.json")), dir.join(current)] {
                if self.is_theme_dir_child(&candidate) {
                    out.push(candidate);
                }
            }
        }
        out
    }

    /// True when `path` is an existing file whose canonical location is a
    /// direct child of one of the configured theme directories. Symlinks that
    /// resolve outside the theme directories are rejected.
    fn is_theme_dir_child(&self, path: &Path) -> bool {
        let Ok(canonical) = fs::canonicalize(path) else {
            return false;
        };
        if !canonical.is_file() {
            return false;
        }
        let Some(parent) = canonical.parent() else {
            return false;
        };
        self.paths
            .search_dirs
            .iter()
            .filter_map(|dir| fs::canonicalize(dir).ok())
            .any(|dir| dir == parent)
    }

    fn refresh_style_state(&mut self) {
        self.style_editable = false;
        self.style_path.clear();
        self.style_values.clear();
        self.style_message.clear();
        let current = self.current_theme.trim().to_string();
        if current.is_empty() {
            self.style_message = STYLE_BUILTIN_MESSAGE.to_string();
            return;
        }
        let mut problem: Option<String> = None;
        let mut root: Option<Map<String, Value>> = None;
        let mut found: Option<PathBuf> = None;
        for candidate in self.style_candidates(&current) {
            let Ok(meta) = fs::metadata(&candidate) else { continue };
            if !meta.is_file() {
                continue;
            }
            if !is_readable(&meta) {
                if problem.is_none() {
                    problem = Some(format!("Theme file is not readable: {}", candidate.display()));
                }
                continue;
            }
            match fs::read_to_string(&candidate) {
                Ok(text) => match serde_json::from_str::<Value>(&text) {
                    Ok(Value::Object(map)) => {
                        root = Some(map);
                        found = Some(candidate);
                        break;
                    }
                    Ok(_) => {
                        problem = Some(format!(
                            "Theme file is not valid JSON: {}",
                            candidate.display()
                        ));
                    }
                    Err(_) => {
                        problem = Some(format!(
                            "Theme file is not valid JSON: {}",
                            candidate.display()
                        ));
                    }
                },
                Err(_) => {
                    problem = Some(format!("Could not read theme file: {}", candidate.display()));
                }
            }
        }
        let (Some(root), Some(found)) = (root, found) else {
            self.style_message = problem.unwrap_or_else(|| format!("Theme file not found: {current}"));
            return;
        };
        let abs = absolute_path(&found);
        self.style_path = abs.display().to_string();
        for spec in &STYLE_SPECS {
            if let Some(value) = find_style_value(&root, spec.key) {
                match value {
                    Value::String(s) => {
                        self.style_values.insert(spec.key.to_string(), s.clone());
                    }
                    Value::Number(n) => {
                        self.style_values.insert(spec.key.to_string(), format_json_number(n));
                    }
                    _ => {}
                }
            }
        }
        if !is_writable_file(&abs) {
            self.style_message = format!("Theme file is read-only: {}", abs.display());
            return;
        }
        self.style_editable = true;
    }

    fn rc_display(&self) -> String {
        self.config
            .user_path()
            .map(display_path)
            .unwrap_or_else(|| "~/.config/notihubrc".to_string())
    }

    fn write_appearance(&mut self, key: &str, value: Option<&str>) -> bool {
        let rc = self.rc_display();
        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.error = format!("Could not write {rc}");
                return false;
            }
        };
        match value {
            Some(v) => editor.set("Appearance", key, v),
            None => editor.delete("Appearance", key),
        }
        if editor.commit().is_err() {
            self.error = format!("Could not write {rc}");
            return false;
        }
        self.config.reload();
        let stored = self.config.get_user("Appearance", key);
        let verified = match value {
            Some(v) => stored.as_deref() == Some(v),
            None => stored.is_none(),
        };
        if !verified {
            self.error = format!("Could not save {key} to {rc}");
            return false;
        }
        self.error.clear();
        true
    }

    fn refresh_after_rc_change(&mut self) {
        self.refresh_all();
        self.error.clear();
    }

    /// Select a custom theme by name (without .json) or clear the selection
    /// (built-in defaults) with an empty string.
    pub fn set_theme(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            if !self.write_appearance("ThemeFile", None) {
                return false;
            }
            self.refresh_after_rc_change();
            self.changes.current_theme += 1;
            self.changes.themes += 1;
            return true;
        }
        if name.contains('/')
            || name.contains('\\')
            || name == "."
            || name == ".."
            || Path::new(name).file_name().and_then(|f| f.to_str()) != Some(name)
        {
            self.error = format!("Unknown theme: {name}");
            return false;
        }
        let found = self.paths.search_dirs.iter().any(|dir| {
            let candidate = dir.join(format!("{name}.json"));
            is_readable_regular(&candidate)
        });
        if !found {
            self.error = format!("Unknown theme: {name}");
            return false;
        }
        if !self.write_appearance("ThemeFile", Some(name)) {
            return false;
        }
        self.refresh_after_rc_change();
        self.changes.current_theme += 1;
        self.changes.themes += 1;
        true
    }

    /// Persist the colour scheme (dark/light, case-insensitive input,
    /// stored lowercase).
    pub fn set_color_scheme(&mut self, scheme: &str) -> bool {
        let lowered = scheme.trim().to_ascii_lowercase();
        if lowered != "dark" && lowered != "light" {
            self.error = "Theme must be dark or light".to_string();
            return false;
        }
        if !self.write_appearance("Theme", Some(&lowered)) {
            return false;
        }
        self.refresh_after_rc_change();
        self.changes.color_scheme += 1;
        true
    }

    /// Persist an accent override (#rgb/#rrggbb). An empty string removes the
    /// override.
    pub fn set_accent_color(&mut self, color: &str) -> bool {
        let trimmed = color.trim();
        if trimmed.is_empty() {
            if !self.write_appearance("AccentColor", None) {
                return false;
            }
            self.refresh_after_rc_change();
            self.changes.accent += 1;
            return true;
        }
        let Some(rgba) = parse_accent_override(trimmed) else {
            self.error = format!(
                "AccentColor must be a hex colour such as {DEFAULT_ACCENT}"
            );
            return false;
        };
        let normalized = rgba.to_hex_rgb();
        if !self.write_appearance("AccentColor", Some(&normalized)) {
            return false;
        }
        self.refresh_after_rc_change();
        self.changes.accent += 1;
        true
    }

    /// Edit one of the six style fields of the selected theme file.
    pub fn set_style_value(&mut self, key: &str, value: &str) -> bool {
        let Some(spec) = style_spec(key) else {
            self.error = format!("Unknown theme style: {key}");
            return false;
        };
        if !self.style_editable {
            self.error = if self.style_message.is_empty() {
                STYLE_NO_FILE_MESSAGE.to_string()
            } else {
                self.style_message.clone()
            };
            return false;
        }
        let trimmed = value.trim();
        let json_value = match spec.kind {
            StyleKind::Color => {
                if !is_valid_style_color(trimmed) {
                    self.error =
                        format!("{key} must be a colour such as #rrggbb or rgba(r, g, b, a)");
                    return false;
                }
                Value::String(trimmed.to_string())
            }
            StyleKind::Number { min, max } => {
                let parsed = trimmed.parse::<f64>().ok().filter(|v| v.is_finite());
                let Some(number) = parsed else {
                    self.error = format!("{key} must be a number");
                    return false;
                };
                if number < min || number > max {
                    self.error = format!(
                        "{key} must be between {} and {}",
                        format_bound(min),
                        format_bound(max)
                    );
                    return false;
                }
                json_number(number)
            }
        };
        let path = PathBuf::from(&self.style_path);
        if !self.is_theme_dir_child(&path) {
            self.error = format!(
                "Theme file is outside the configured theme directories: {}",
                path.display()
            );
            return false;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                self.error = format!("Could not read theme file: {}", path.display());
                return false;
            }
        };
        let mut root: Map<String, Value> = match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            _ => {
                self.error = format!("Theme file is not valid JSON: {}", path.display());
                return false;
            }
        };
        if !is_writable_file(&path) {
            self.error = format!("Theme file is read-only: {}", path.display());
            return false;
        }
        set_style_value_in_object(&mut root, key, json_value.clone());
        let mut serialized = match serde_json::to_string_pretty(&Value::Object(root)) {
            Ok(s) => s,
            Err(_) => {
                self.error = format!("Could not save {key} to {}", path.display());
                return false;
            }
        };
        serialized.push('\n');
        if !self.is_theme_dir_child(&path) {
            self.error = format!(
                "Theme file is outside the configured theme directories: {}",
                path.display()
            );
            return false;
        }
        if let Err(err) = write_theme_file_atomic(&path, &serialized) {
            self.error = if err.kind() == io::ErrorKind::PermissionDenied {
                format!("Theme file is read-only: {}", path.display())
            } else {
                format!("Could not save {key} to {}", path.display())
            };
            return false;
        }
        let saved: Option<Map<String, Value>> = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(map) => Some(map),
                _ => None,
            });
        let verified = match (&saved, &json_value) {
            (Some(map), Value::String(expected)) => {
                find_style_value(map, key).and_then(Value::as_str) == Some(expected.as_str())
            }
            (Some(map), Value::Number(expected)) => {
                match (find_style_value(map, key).and_then(Value::as_f64), expected.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                    _ => false,
                }
            }
            _ => false,
        };
        if !verified {
            self.error = format!("Could not save {key} to {}", path.display());
            return false;
        }
        self.refresh_style_state();
        self.error.clear();
        self.changes.style += 1;
        true
    }
}

fn parse_accent_override(value: &str) -> Option<Rgba> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 6) {
        return None;
    }
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    parse_hex_color(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colour_forms() {
        assert_eq!(parse_color("#abc"), Some(Rgba::new(0xaa, 0xbb, 0xcc, 1.0)));
        assert_eq!(parse_color("#aabbcc"), Some(Rgba::new(0xaa, 0xbb, 0xcc, 1.0)));
        let c = parse_color("#11223380").unwrap();
        assert_eq!((c.r, c.g, c.b), (0x11, 0x22, 0x33));
        assert!((c.a - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(parse_color("rgba(1, 2, 3, 0.5)"), Some(Rgba::new(1, 2, 3, 0.5)));
        assert_eq!(parse_color("rgb(1,2,3)"), Some(Rgba::new(1, 2, 3, 1.0)));
        assert_eq!(parse_color("rgba(1, 2, 3, 128)"), Some(Rgba::new(1, 2, 3, 128.0 / 255.0)));
        assert_eq!(parse_color("rgba(999, 5, 3, 2)"), Some(Rgba::new(255, 5, 3, 2.0 / 255.0)));
        assert_eq!(parse_color("rgba(999, -5, 3, 2)"), None);
        assert_eq!(parse_color("transparent"), Some(Rgba::TRANSPARENT));
        assert_eq!(parse_color("not-a-colour"), None);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color(""), None);
        assert_eq!(Rgba::new(0xaa, 0xbb, 0xcc, 1.0).to_hex_rgb(), "#aabbcc");
        assert_eq!(Rgba::new(0xaa, 0xbb, 0xcc, 1.0).to_hex_rgba(), "#aabbccff");
    }

    #[test]
    fn style_colour_validation_matches_theme_config() {
        for ok in ["#abc", "#aabbcc", "#ABC", "rgba(1, 2, 3, 0.5)", "rgb(1,2,3)", "@accent", "@glass.edge"] {
            assert!(is_valid_style_color(ok), "{ok} should be valid");
        }
        for bad in ["red", "#12", "#1234567", "#aabbccdd", "rgba(1, 2, 3, 4", "@", "@a b", "transparent"] {
            assert!(!is_valid_style_color(bad), "{bad} should be invalid");
        }
    }

    #[test]
    fn json_error_offset_is_byte_based() {
        let text = "{\n  \"é\": }\n}";
        let err = serde_json::from_str::<Value>(text).unwrap_err();
        let (offset, line, column) = json_error_offset(text, &err);
        assert_eq!(line, 2);
        assert_eq!(text.as_bytes()[offset], b'}');
        assert_eq!(offset, 2 + column - 1);
    }

    #[test]
    fn lookup_prefers_flat_key_and_resolves_refs() {
        let theme = Theme::from_json_str(
            "t",
            r##"{"accent":"#123456","card":{"background":"#010203"},"card.background":"#112233","alias":"@accent","alias2":"@alias","loop":"@loop","list":[{"color":"@accent"}, {"x":1,"nested":{"a":1}}]}"##,
        )
        .unwrap();
        assert_eq!(theme.lookup("card.background").and_then(Value::as_str), Some("#112233"));
        assert_eq!(theme.color("card.background", Rgba::BLACK), Rgba::new(0x11, 0x22, 0x33, 1.0));
        assert_eq!(theme.color("alias2", Rgba::BLACK), Rgba::new(0x12, 0x34, 0x56, 1.0));
        assert_eq!(theme.lookup("loop"), None);
        let list = theme.list("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].get("color").and_then(Value::as_str), Some("#123456"));
        assert!(list[1].get("nested").is_none());
        assert_eq!(list[1].get("x").and_then(Value::as_f64), Some(1.0));
    }

    #[test]
    fn tokens_have_style_qml_defaults() {
        let theme = Theme::builtin_default();
        let t = ThemeTokens::from_theme(&theme, true);
        assert_eq!(t.accent, DEFAULT_ACCENT_RGBA);
        assert_eq!(t.accent_on, Rgba::WHITE);
        assert_eq!(t.text_primary, Rgba::new(0xf4, 0xf6, 0xf8, 1.0));
        assert_eq!(t.card_background, Rgba::new(0x16, 0x19, 0x1d, 0.975));
        assert_eq!(t.panel_background, Rgba::new(0x14, 0x17, 0x1b, 0.93));
        assert_eq!(t.osd_background, Rgba::new(0x16, 0x19, 0x1d, 0.84));
        assert_eq!(t.radius_card, 16);
        assert_eq!(t.radius_panel, 20);
        assert_eq!(t.spacing_padding, 12);
        assert_eq!(t.spacing_pill_padding_h, 20);
        assert_eq!(t.spacing_gap, 13);
        assert_eq!(t.spacing_osd_top_margin, 118);
        assert_eq!(t.size_icon, 21);
        assert_eq!(t.size_notify_icon, 30);
        assert_eq!(t.size_bar_height, 6);
        assert_eq!(t.size_osd_min_width, 268);
        assert_eq!(t.size_osd_min_width_text, 150);
        assert_eq!(t.size_control_height, 40);
        assert_eq!(t.shadow_pad, 42);
        assert_eq!(t.shadow_blur, 40);
        assert_eq!(t.shadow_offset_y, 8);
        assert!((t.shadow_opacity - 0.48).abs() < 1e-12);
        assert!((t.blur_saturation - 1.8).abs() < 1e-12);
        assert!((t.blur_intensity - 0.92).abs() < 1e-12);
        assert_eq!(t.motion_in, 225);
        assert_eq!(t.motion_out, 195);
        assert_eq!(t.motion_rise, 14);
        assert_eq!(t.motion_swipe_travel, 42);
        assert_eq!(t.chip_halo_width, 5);
        assert!((t.icon_dimmed_opacity - 0.32).abs() < 1e-12);
        assert_eq!(t.card_stack_edge, Rgba::new(0x16, 0x19, 0x1d, 0.975).darker(1.12));
        let light = ThemeTokens::from_theme(&theme, false);
        assert_eq!(light.text_primary, Rgba::new(0x16, 0x18, 0x1c, 1.0));
        assert!((light.blur_intensity - 1.12).abs() < 1e-12);
        assert!((light.shadow_opacity - 0.22).abs() < 1e-12);
        let scaled = ThemeTokens::from_theme_scaled(&theme, true, 1.5);
        assert_eq!(scaled.radius_card, 24);
        assert_eq!(scaled.spacing_padding, 18);
        assert_eq!(scaled.level_segments, 16);
    }

    #[test]
    fn embedded_themes_all_parse() {
        assert_eq!(BUILTIN_THEME_NAMES.len(), 10);
        for name in BUILTIN_THEME_NAMES {
            let json = builtin_theme_json(name).expect("embedded theme");
            let value: Value = serde_json::from_str(json).expect("valid theme json");
            assert!(value.is_object(), "{name} must be an object");
            let theme = Theme::builtin(name).expect("builtin theme");
            assert!(theme.loaded());
            assert_eq!(theme.name(), name);
            let _tokens = ThemeTokens::from_theme(&theme, true);
            let _tokens = ThemeTokens::from_theme(&theme, false);
        }
    }

    #[test]
    fn prototype_themes_use_prototype_osd_icon_colors() {
        for (name, r, g, b) in [
            ("soft-neumorphic", 0x22, 0xa0, 0x6b),
            ("glass-light", 0x2b, 0x6c, 0xb0),
            ("luxury-dark", 0xe8, 0xe2, 0xd6),
            ("matte-night", 0xf0, 0xa3, 0x5e),
        ] {
            let theme = Theme::builtin(name).unwrap();
            let tokens = ThemeTokens::from_theme(&theme, true);
            assert_eq!(tokens.osd_icon_color, Rgba::new(r, g, b, 1.0), "{name}");
        }
    }

    #[test]
    fn shadow_layers_and_spots_parse() {
        let theme = Theme::builtin("soft-neumorphic").unwrap();
        let tokens = ThemeTokens::from_theme(&theme, true);
        assert_eq!(tokens.shadow_layers.len(), 2);
        assert_eq!(tokens.shadow_layers[0].color, Rgba::new(0xc8, 0xce, 0xd6, 1.0));
        assert_eq!(tokens.pressed_shadow_layers.len(), 2);
        assert!(tokens.pressed_shadow_layers[0].inset);
        assert_eq!(tokens.shadow_layers[0].x, 6.0);
        let light = Theme::builtin("glass-light").unwrap();
        let lt = ThemeTokens::from_theme(&light, false);
        assert_eq!(lt.background_spots.len(), 2);
        assert_eq!(lt.background_spots[0].color, Rgba::new(0xff, 0xd9, 0xc7, 1.0));
        assert!((lt.background_spots[0].x - 0.2).abs() < 1e-12);
        assert_eq!(lt.shadow_layers.len(), 1);
        assert_eq!(lt.shadow_layers[0].blur, 30.0);
    }
}
