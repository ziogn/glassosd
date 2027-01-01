//! Font configuration for notiHub (`~/.config/notihub/fonts.json`).
//!
//! Behaviour mirrors the Qt implementation in `src/fontconfig.cpp`: two
//! independent regions (panel/popup) hold a title and body font, typography
//! (size/weight/letter spacing) is never shared, while the family list can be
//! shared between title and body. The configuration is stored independently of
//! the theme and of `notihubrc`.
//!
//! Unknown JSON fields are preserved on write so that newer versions of the
//! file are not damaged by an older writer.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Map, Value};

use crate::paths;

pub const FONT_SIZE_MIN: i32 = 10;
pub const FONT_SIZE_MAX: i32 = 64;
pub const FONT_SPACING_MIN: f64 = -0.5;
pub const FONT_SPACING_MAX: f64 = 2.0;
/// The only font weights accepted by the configuration (CSS-like values).
pub const VALID_WEIGHTS: [i32; 6] = [200, 300, 400, 500, 700, 900];

pub const DEFAULT_TITLE_SIZE: i32 = 20;
pub const DEFAULT_TITLE_WEIGHT: i32 = 700;
pub const DEFAULT_TITLE_SPACING: f64 = 1.4;
pub const DEFAULT_BODY_SIZE: i32 = 14;
pub const DEFAULT_BODY_WEIGHT: i32 = 400;
pub const DEFAULT_BODY_SPACING: f64 = 1.0;

/// A font region: the panel (status bar / OSD) or notification popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontRegion {
    Panel,
    Popup,
}

impl FontRegion {
    pub const ALL: [FontRegion; 2] = [FontRegion::Panel, FontRegion::Popup];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "panel" => Some(FontRegion::Panel),
            "popup" => Some(FontRegion::Popup),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FontRegion::Panel => "panel",
            FontRegion::Popup => "popup",
        }
    }

}

impl FromStr for FontRegion {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        FontRegion::parse(s).ok_or_else(|| format!("Unknown font region: {s}"))
    }
}

/// A font role inside a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontRole {
    Title,
    Body,
}

impl FontRole {
    pub const ALL: [FontRole; 2] = [FontRole::Title, FontRole::Body];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "title" => Some(FontRole::Title),
            "body" => Some(FontRole::Body),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FontRole::Title => "title",
            FontRole::Body => "body",
        }
    }
}

impl FromStr for FontRole {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        FontRole::parse(s).ok_or_else(|| format!("Unknown font role: {s}"))
    }
}

/// Font settings for one region (panel or popup).
#[derive(Debug, Clone, PartialEq)]
pub struct FontRegionSettings {
    pub shared: bool,
    pub title_main: String,
    pub title_fallbacks: Vec<String>,
    pub body_main: String,
    pub body_fallbacks: Vec<String>,
    pub title_size: i32,
    pub title_weight: i32,
    pub title_spacing: f64,
    pub body_size: i32,
    pub body_weight: i32,
    pub body_spacing: f64,
}

impl Default for FontRegionSettings {
    fn default() -> Self {
        Self {
            shared: true,
            title_main: String::new(),
            title_fallbacks: Vec::new(),
            body_main: String::new(),
            body_fallbacks: Vec::new(),
            title_size: DEFAULT_TITLE_SIZE,
            title_weight: DEFAULT_TITLE_WEIGHT,
            title_spacing: DEFAULT_TITLE_SPACING,
            body_size: DEFAULT_BODY_SIZE,
            body_weight: DEFAULT_BODY_WEIGHT,
            body_spacing: DEFAULT_BODY_SPACING,
        }
    }
}

impl FontRegionSettings {
    pub fn main(&self, role: FontRole) -> &str {
        match role {
            FontRole::Title => &self.title_main,
            FontRole::Body => &self.body_main,
        }
    }

    pub fn fallbacks(&self, role: FontRole) -> &[String] {
        match role {
            FontRole::Title => &self.title_fallbacks,
            FontRole::Body => &self.body_fallbacks,
        }
    }

    fn main_mut(&mut self, role: FontRole) -> &mut String {
        match role {
            FontRole::Title => &mut self.title_main,
            FontRole::Body => &mut self.body_main,
        }
    }

    fn fallbacks_mut(&mut self, role: FontRole) -> &mut Vec<String> {
        match role {
            FontRole::Title => &mut self.title_fallbacks,
            FontRole::Body => &mut self.body_fallbacks,
        }
    }

    fn set_main(&mut self, role: FontRole, family: String) {
        *self.main_mut(role) = family;
    }

    pub fn font_size(&self, role: FontRole) -> i32 {
        match role {
            FontRole::Title => self.title_size,
            FontRole::Body => self.body_size,
        }
    }

    pub fn font_weight(&self, role: FontRole) -> i32 {
        match role {
            FontRole::Title => self.title_weight,
            FontRole::Body => self.body_weight,
        }
    }

    pub fn letter_spacing(&self, role: FontRole) -> f64 {
        match role {
            FontRole::Title => self.title_spacing,
            FontRole::Body => self.body_spacing,
        }
    }

    fn size_mut(&mut self, role: FontRole) -> &mut i32 {
        match role {
            FontRole::Title => &mut self.title_size,
            FontRole::Body => &mut self.body_size,
        }
    }

    fn weight_mut(&mut self, role: FontRole) -> &mut i32 {
        match role {
            FontRole::Title => &mut self.title_weight,
            FontRole::Body => &mut self.body_weight,
        }
    }

    fn spacing_mut(&mut self, role: FontRole) -> &mut f64 {
        match role {
            FontRole::Title => &mut self.title_spacing,
            FontRole::Body => &mut self.body_spacing,
        }
    }

    /// Mirror title family state into the body role (shared mode).
    fn mirror_title_to_body(&mut self) {
        self.body_main = self.title_main.clone();
        self.body_fallbacks = self.title_fallbacks.clone();
    }
}

/// A fully resolved font request, ready for the renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFont {
    /// Available families, main first, then fallbacks, then the system font.
    pub families: Vec<String>,
    pub pixel_size: i32,
    pub weight: i32,
    /// Letter spacing in pixels (`(spacing - 1.0) * 0.1 * pixel_size`).
    pub letter_spacing: f64,
}

/// Inputs describing the machine's fonts; injected so resolution is testable
/// without a font database.
#[derive(Debug, Clone, Default)]
pub struct FontEnvironment {
    pub installed: Vec<String>,
    pub system_font: String,
}

/// Parse the output of `fc-list : family` into a sorted, de-duplicated list of
/// installed family names. Fontconfig separates aliases/languages with commas
/// and emits a new line per font file.
pub fn parse_fc_list(output: &str) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for line in output.lines() {
        for family in line.split(',') {
            let family = family.trim();
            if family.is_empty() || !clean_family(family) {
                continue;
            }
            if !families.iter().any(|existing| existing == family) {
                families.push(family.to_string());
            }
        }
    }
    families.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    families
}

/// Query fontconfig for installed families. Returns an empty list when
/// `fc-list` is unavailable so the UI can still offer the system default.
pub fn installed_font_families() -> Vec<String> {
    let output = std::process::Command::new("fc-list")
        .args([":", "family"])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            parse_fc_list(&String::from_utf8_lossy(&output.stdout))
        }
        _ => Vec::new(),
    }
}

/// The system UI font family, queried from fontconfig. Empty when fontconfig
/// is unavailable (the renderer then falls back to its sans-serif default).
pub fn system_font_family() -> String {
    let output = std::process::Command::new("fc-match")
        .args(["--format=%{family}"])
        .output();
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .split(',')
            .map(str::trim)
            .find(|family| !family.is_empty() && clean_family(family))
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

fn compute_font_environment() -> FontEnvironment {
    let installed = installed_font_families();
    FontEnvironment { installed, system_font: system_font_family() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FontDirStamp {
    path: PathBuf,
    modified: Option<std::time::SystemTime>,
}

#[derive(Debug, Clone)]
struct CachedFontEnvironment {
    stamps: Vec<FontDirStamp>,
    environment: FontEnvironment,
}

static FONT_ENVIRONMENT_CACHE: OnceLock<Mutex<Option<CachedFontEnvironment>>> = OnceLock::new();

fn font_environment_cache() -> &'static Mutex<Option<CachedFontEnvironment>> {
    FONT_ENVIRONMENT_CACHE.get_or_init(|| Mutex::new(None))
}

fn font_search_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")];
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/share/fonts"));
        dirs.push(home.join(".fonts"));
        dirs.push(home.join(".cache/fontconfig"));
    }
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        let path = PathBuf::from(data_home);
        if path.is_absolute() {
            dirs.push(path.join("fonts"));
        }
    }
    if let Some(cache_home) = std::env::var_os("XDG_CACHE_HOME") {
        let path = PathBuf::from(cache_home);
        if path.is_absolute() {
            dirs.push(path.join("fontconfig"));
        }
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    unique
}

fn current_font_dir_stamps() -> Vec<FontDirStamp> {
    font_search_dirs()
        .into_iter()
        .map(|path| {
            let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
            FontDirStamp { path, modified }
        })
        .collect()
}

fn font_environment_with(
    cache: &Mutex<Option<CachedFontEnvironment>>,
    stamps: Vec<FontDirStamp>,
    compute: impl FnOnce() -> FontEnvironment,
) -> FontEnvironment {
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.as_ref() {
            if cached.stamps == stamps {
                return cached.environment.clone();
            }
        }
    }
    let environment = compute();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(CachedFontEnvironment { stamps, environment: environment.clone() });
    }
    environment
}

/// Snapshot the machine's font state for font resolution. The result is cached
/// and only refreshed when the font directories' modification times change.
pub fn font_environment() -> FontEnvironment {
    font_environment_with(font_environment_cache(), current_font_dir_stamps(), compute_font_environment)
}

/// Refresh the font environment cache on a background thread so the UI thread
/// does not have to run `fc-list`/`fc-match` synchronously.
pub fn prefetch_font_environment() {
    let _ = std::thread::Builder::new()
        .name("notihub-font-env".to_string())
        .spawn(|| {
            let _ = font_environment();
        });
}

/// Whether `family` is non-empty and installed.
pub fn family_available(family: &str, installed: &[String]) -> bool {
    !family.is_empty() && installed.iter().any(|f| f == family)
}

fn clean_family(family: &str) -> bool {
    !family.contains('\n') && !family.contains('\r')
}

fn is_size(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && (FONT_SIZE_MIN as f64..=FONT_SIZE_MAX as f64).contains(&value)
}

fn is_weight(value: f64) -> bool {
    value.is_finite()
        && value.fract() == 0.0
        && value >= 200.0
        && value <= 900.0
        && VALID_WEIGHTS.contains(&(value as i32))
}

fn is_spacing(value: f64) -> bool {
    value.is_finite() && (FONT_SPACING_MIN..=FONT_SPACING_MAX).contains(&value)
}

/// Parse one region object, resetting invalid fields to their defaults and
/// reporting whether anything had to be reset.
fn sanitize_region(raw: &Map<String, Value>) -> (FontRegionSettings, bool) {
    let mut out = FontRegionSettings::default();
    let mut problem = false;
    let fail = |problem: &mut bool| *problem = true;

    if let Some(value) = raw.get("shared") {
        if let Some(shared) = value.as_bool() {
            out.shared = shared;
        } else {
            fail(&mut problem);
        }
    }

    for role in ["title", "body"] {
        let main_key = format!("{role}Main");
        let fallbacks_key = format!("{role}Fallbacks");
        let parsed_role = if role == "title" { FontRole::Title } else { FontRole::Body };

        if let Some(value) = raw.get(&main_key) {
            match value.as_str() {
                Some(family) if clean_family(family) => out.set_main(parsed_role, family.to_string()),
                _ => fail(&mut problem),
            }
        }

        if let Some(value) = raw.get(&fallbacks_key) {
            let mut ok = true;
            let mut list: Vec<String> = Vec::new();
            match value.as_array() {
                Some(entries) => {
                    for entry in entries {
                        match entry.as_str() {
                            Some(family)
                                if !family.is_empty()
                                    && clean_family(family)
                                    && !list.iter().any(|existing| existing == family) =>
                            {
                                list.push(family.to_string());
                            }
                            _ => {
                                ok = false;
                                break;
                            }
                        }
                    }
                }
                None => ok = false,
            }
            if ok {
                *out.fallbacks_mut(parsed_role) = list;
            } else {
                fail(&mut problem);
            }
        }

        let size_key = format!("{role}Size");
        if let Some(value) = raw.get(&size_key) {
            match value.as_f64() {
                Some(number) if is_size(number) => *out.size_mut(parsed_role) = number as i32,
                _ => fail(&mut problem),
            }
        }

        let weight_key = format!("{role}Weight");
        if let Some(value) = raw.get(&weight_key) {
            match value.as_f64() {
                Some(number) if is_weight(number) => *out.weight_mut(parsed_role) = number as i32,
                _ => fail(&mut problem),
            }
        }

        let spacing_key = format!("{role}Spacing");
        if let Some(value) = raw.get(&spacing_key) {
            match value.as_f64() {
                Some(number) if is_spacing(number) => *out.spacing_mut(parsed_role) = number,
                _ => fail(&mut problem),
            }
        }
    }

    if out.shared {
        out.mirror_title_to_body();
    }
    (out, problem)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn validate_written_font_file(path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(_)) => Ok(()),
        Ok(_) => Err("root is not a JSON object".to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if let Ok(metadata) = fs::metadata(path) {
        if metadata.permissions().mode() & 0o222 == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "target file is read-only",
            ));
        }
    }
    fs::create_dir_all(parent)?;
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "fonts.json".to_string());
    let mut allocated: Option<(PathBuf, fs::File)> = None;
    for _ in 0..100 {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.tmp.{}.{n}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(file) => {
                allocated = Some((candidate, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    let Some((tmp_path, mut file)) = allocated else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate a temporary file",
        ));
    };
    let result = (|| -> std::io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    if let Some(perms) = existing_perms {
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    if let Err(error) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    Ok(())
}

/// Font configuration controller, backed by a JSON file.
#[derive(Debug, Clone)]
pub struct FontConfig {
    path: PathBuf,
    panel: FontRegionSettings,
    popup: FontRegionSettings,
    error: Option<String>,
    revision: u64,
    raw: Option<Map<String, Value>>,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self::new(paths::user_fonts_file())
    }
}

impl FontConfig {
    /// Load the configuration at `path` (missing or invalid files fall back to
    /// defaults and record an error message).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let mut config = Self {
            path: path.into(),
            panel: FontRegionSettings::default(),
            popup: FontRegionSettings::default(),
            error: None,
            revision: 0,
            raw: None,
        };
        config.load_from_disk();
        config.revision = 1;
        config
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn panel(&self) -> &FontRegionSettings {
        &self.panel
    }

    pub fn popup(&self) -> &FontRegionSettings {
        &self.popup
    }

    pub fn region(&self, region: &str) -> Option<&FontRegionSettings> {
        match FontRegion::parse(region) {
            Some(FontRegion::Panel) => Some(&self.panel),
            Some(FontRegion::Popup) => Some(&self.popup),
            None => None,
        }
    }

    pub fn region_settings(&self, region: FontRegion) -> &FontRegionSettings {
        match region {
            FontRegion::Panel => &self.panel,
            FontRegion::Popup => &self.popup,
        }
    }

    /// Empty when the most recent load/write succeeded.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn error_message(&self) -> &str {
        self.error.as_deref().unwrap_or("")
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Re-read the file from disk. Bumps the revision.
    pub fn reload(&mut self) {
        self.load_from_disk();
        self.revision += 1;
    }

    fn set_error(&mut self, message: String) {
        self.error = Some(message);
    }

    fn clear_error(&mut self) {
        self.error = None;
    }

    fn load_from_disk(&mut self) {
        let display = self.path.display().to_string();
        let fallback = FontRegionSettings::default();
        let bytes = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.panel = fallback.clone();
                self.popup = fallback;
                // A missing file is a valid starting point: the first write
                // creates it with defaults. Corrupt/unreadable files stay
                // unloaded until an explicit reset.
                self.raw = Some(Map::new());
                self.set_error(format!(
                    "Font configuration file not found: {display}. Using defaults."
                ));
                return;
            }
            Err(_) => {
                self.panel = fallback.clone();
                self.popup = fallback;
                self.raw = None;
                self.set_error(format!(
                    "Could not read font configuration file: {display}. Using defaults."
                ));
                return;
            }
        };
        let root = match serde_json::from_str::<Value>(&bytes) {
            Ok(Value::Object(root)) => root,
            _ => {
                self.panel = fallback.clone();
                self.popup = fallback;
                self.raw = None;
                self.set_error(format!(
                    "Font configuration file is not valid JSON: {display}. Using defaults."
                ));
                return;
            }
        };
        let mut problem = false;
        let mut regions: [FontRegionSettings; 2] = [fallback.clone(), fallback.clone()];
        for (index, name) in ["panel", "popup"].into_iter().enumerate() {
            match root.get(name) {
                None => regions[index] = fallback.clone(),
                Some(Value::Object(object)) => {
                    let (region, had_problem) = sanitize_region(object);
                    regions[index] = region;
                    problem |= had_problem;
                }
                Some(_) => {
                    problem = true;
                    regions[index] = fallback.clone();
                }
            }
        }
        self.raw = Some(root);
        self.panel = regions[0].clone();
        self.popup = regions[1].clone();
        if problem {
            self.set_error(format!(
                "Font configuration file is invalid: {display}. Some values were reset to defaults."
            ));
        } else {
            self.clear_error();
        }
    }

    /// Serialise the candidate settings, preserving unknown fields, then commit.
    fn write_candidate(&mut self, panel: FontRegionSettings, popup: FontRegionSettings) -> bool {
        let display = self.path.display().to_string();
        let Some(mut root) = self.raw.clone() else {
            self.set_error(format!(
                "Font configuration file is not valid JSON: {display}. Reset the configuration before saving."
            ));
            return false;
        };
        if !Self::write_target_writable(&self.path) {
            self.set_error(format!(
                "Could not write font configuration file: {display} (read-only)"
            ));
            return false;
        }
        root.insert("version".to_string(), json!(1));
        for (name, region) in [("panel", &panel), ("popup", &popup)] {
            let mut object = match root.get(name) {
                Some(Value::Object(existing)) => existing.clone(),
                _ => Map::new(),
            };
            object.insert("shared".to_string(), json!(region.shared));
            object.insert("titleMain".to_string(), json!(region.title_main));
            object.insert("titleFallbacks".to_string(), json!(region.title_fallbacks));
            object.insert("titleSize".to_string(), json!(region.title_size));
            object.insert("titleWeight".to_string(), json!(region.title_weight));
            object.insert("titleSpacing".to_string(), json!(region.title_spacing));
            object.insert("bodyMain".to_string(), json!(region.body_main));
            object.insert("bodyFallbacks".to_string(), json!(region.body_fallbacks));
            object.insert("bodySize".to_string(), json!(region.body_size));
            object.insert("bodyWeight".to_string(), json!(region.body_weight));
            object.insert("bodySpacing".to_string(), json!(region.body_spacing));
            root.insert(name.to_string(), Value::Object(object));
        }
        let mut text = match serde_json::to_string_pretty(&Value::Object(root.clone())) {
            Ok(text) => text,
            Err(_) => {
                let message = format!("Could not write font configuration file: {}", self.path.display());
                self.set_error(message);
                return false;
            }
        };
        text.push('\n');
        if let Err(error) = write_atomic(&self.path, &text) {
            let suffix = if error.kind() == std::io::ErrorKind::PermissionDenied {
                " (read-only)"
            } else {
                ""
            };
            let message = format!("Could not write font configuration file: {display}{suffix}");
            self.set_error(message);
            return false;
        }
        if let Err(reason) = validate_written_font_file(&self.path) {
            self.set_error(format!(
                "Font configuration file failed validation after write: {display} ({reason})"
            ));
            return false;
        }
        self.panel = panel;
        self.popup = popup;
        self.raw = Some(root);
        self.clear_error();
        self.revision += 1;
        true
    }

    fn write_target_writable(path: &Path) -> bool {
        if let Ok(metadata) = fs::metadata(path) {
            if metadata.permissions().mode() & 0o222 == 0 {
                return false;
            }
            if let Some(parent) = path.parent() {
                if let Ok(parent_meta) = fs::metadata(parent) {
                    if parent_meta.is_dir() && parent_meta.permissions().mode() & 0o222 == 0 {
                        return false;
                    }
                }
            }
            return true;
        }
        if let Some(parent) = path.parent() {
            if let Ok(parent_meta) = fs::metadata(parent) {
                return parent_meta.is_dir() && parent_meta.permissions().mode() & 0o222 != 0;
            }
        }
        true
    }

    /// Whether the configuration is loaded well enough to accept writes.
    /// Missing or valid files return true; corrupt or unreadable files return
    /// false until `reset()` is called explicitly.
    pub fn is_loaded(&self) -> bool {
        self.raw.is_some()
    }

    /// Whether write operations can currently be attempted.
    pub fn can_write(&self) -> bool {
        self.raw.is_some() && Self::write_target_writable(&self.path)
    }

    /// Explicitly discard a corrupt/unreadable file and write defaults.
    pub fn reset(&mut self) -> bool {
        let previous_raw = self.raw.clone();
        self.raw = Some(Map::new());
        if self.write_candidate(FontRegionSettings::default(), FontRegionSettings::default()) {
            true
        } else {
            self.raw = previous_raw;
            false
        }
    }

    /// Alias for `reset`.
    pub fn reset_to_defaults(&mut self) -> bool {
        self.reset()
    }

    fn validate_region(&mut self, region: &str) -> bool {
        if FontRegion::parse(region).is_none() {
            self.set_error(format!("Unknown font region: {region}"));
            return false;
        }
        true
    }

    fn validate_role(&mut self, role: &str) -> bool {
        if FontRole::parse(role).is_none() {
            self.set_error(format!("Unknown font role: {role}"));
            return false;
        }
        true
    }

    /// Enable or disable sharing of the family list between title and body.
    pub fn set_shared(&mut self, region: &str, shared: bool) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        target.shared = shared;
        if shared {
            target.mirror_title_to_body();
        }
        self.write_candidate(panel, popup)
    }

    /// Set the main family for `role`. In shared mode this edits the title role
    /// and mirrors it into the body role.
    pub fn set_main_font(&mut self, region: &str, role: &str, family: &str) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        if !clean_family(family) {
            self.set_error("A font name must not contain line breaks".to_string());
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        let effective = if target.shared { FontRole::Title } else { role_enum };
        target.set_main(effective, family.to_string());
        if target.shared {
            target.body_main = family.to_string();
        }
        self.write_candidate(panel, popup)
    }

    /// Append a fallback family for `role` (title in shared mode).
    pub fn add_fallback_font(&mut self, region: &str, role: &str, family: &str) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        if family.is_empty() {
            self.set_error("A fallback font must not be empty".to_string());
            return false;
        }
        if !clean_family(family) {
            self.set_error("A font name must not contain line breaks".to_string());
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        let effective = if target.shared { FontRole::Title } else { role_enum };
        if target.fallbacks(effective).iter().any(|f| f == family) {
            self.set_error(format!("{family} is already in the fallback font list"));
            return false;
        }
        target.fallbacks_mut(effective).push(family.to_string());
        if target.shared {
            target.body_fallbacks = target.title_fallbacks.clone();
        }
        self.write_candidate(panel, popup)
    }

    /// Remove the fallback at `index` for `role` (title in shared mode).
    pub fn remove_fallback_font(&mut self, region: &str, role: &str, index: i32) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        let effective = if target.shared { FontRole::Title } else { role_enum };
        let len = target.fallbacks(effective).len();
        if index < 0 || index as usize >= len {
            self.set_error("Fallback font index is out of range".to_string());
            return false;
        }
        target.fallbacks_mut(effective).remove(index as usize);
        if target.shared {
            target.body_fallbacks = target.title_fallbacks.clone();
        }
        self.write_candidate(panel, popup)
    }

    /// Move a fallback entry for `role` (title in shared mode). A no-op move
    /// (`from == to`) clears the error and succeeds without touching the file.
    pub fn move_fallback_font(&mut self, region: &str, role: &str, from: i32, to: i32) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        let effective = if target.shared { FontRole::Title } else { role_enum };
        let len = target.fallbacks(effective).len();
        if from < 0 || from as usize >= len || to < 0 || to as usize >= len {
            self.set_error("Fallback font index is out of range".to_string());
            return false;
        }
        if from == to {
            self.clear_error();
            return true;
        }
        let family = target.fallbacks_mut(effective).remove(from as usize);
        target.fallbacks_mut(effective).insert(to as usize, family);
        if target.shared {
            target.body_fallbacks = target.title_fallbacks.clone();
        }
        self.write_candidate(panel, popup)
    }

    /// Set the font size (10-64 px) for the literal `role`; typography is never
    /// shared.
    pub fn set_font_size(&mut self, region: &str, role: &str, size: i32) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&size) {
            self.set_error(format!(
                "Font size must be an integer between {FONT_SIZE_MIN} and {FONT_SIZE_MAX} px"
            ));
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        *target.size_mut(role_enum) = size;
        self.write_candidate(panel, popup)
    }

    /// Set the font weight (200/300/400/500/700/900) for the literal `role`.
    pub fn set_font_weight(&mut self, region: &str, role: &str, weight: i32) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        if !VALID_WEIGHTS.contains(&weight) {
            self.set_error("Weight must be one of 200, 300, 400, 500, 700 or 900".to_string());
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        *target.weight_mut(role_enum) = weight;
        self.write_candidate(panel, popup)
    }

    /// Set the letter spacing (-0.5..=2.0 em, 1.0 = normal) for the literal `role`.
    pub fn set_letter_spacing(&mut self, region: &str, role: &str, spacing: f64) -> bool {
        if !self.validate_region(region) {
            return false;
        }
        if !self.validate_role(role) {
            return false;
        }
        if !is_spacing(spacing) {
            self.set_error(format!(
                "Letter spacing must be between {FONT_SPACING_MIN} and {FONT_SPACING_MAX} em"
            ));
            return false;
        }
        let role_enum = FontRole::parse(role).expect("validated role");
        let mut panel = self.panel.clone();
        let mut popup = self.popup.clone();
        let target = if region == "panel" { &mut panel } else { &mut popup };
        *target.spacing_mut(role_enum) = spacing;
        self.write_candidate(panel, popup)
    }

    /// Resolve the family list for a region/role: available main first, then
    /// available fallbacks in order, then the system font (deduplicated).
    pub fn family_list(
        &self,
        region: &str,
        role: &str,
        installed: &[String],
        system: &str,
    ) -> Vec<String> {
        let settings = self.region(region).unwrap_or(&self.panel);
        let is_title = role == "title";
        let effective = if settings.shared || is_title { FontRole::Title } else { FontRole::Body };
        resolve_family_list(settings, effective, installed, system)
    }

    /// Resolve a font request. Unknown regions fall back to `panel`; unknown
    /// roles are treated as `body` (matching the Qt implementation).
    pub fn font(
        &self,
        region: &str,
        role: &str,
        pixel_delta: i32,
        installed: &[String],
        system: &str,
    ) -> ResolvedFont {
        let settings = self.region(region).unwrap_or(&self.panel);
        let is_title = role == "title";
        let effective = if settings.shared || is_title { FontRole::Title } else { FontRole::Body };
        let role_enum = if is_title { FontRole::Title } else { FontRole::Body };
        let size = settings.font_size(role_enum) + pixel_delta;
        let weight = settings.font_weight(role_enum);
        let spacing = settings.letter_spacing(role_enum);
        let pixel_size = size.max(1);
        ResolvedFont {
            families: resolve_family_list(settings, effective, installed, system),
            pixel_size,
            weight,
            letter_spacing: (spacing - 1.0) * 0.1 * pixel_size as f64,
        }
    }

    /// Whether a family is non-empty and present in `installed`.
    pub fn family_available(&self, family: &str, installed: &[String]) -> bool {
        family_available(family, installed)
    }
}

fn resolve_family_list(
    settings: &FontRegionSettings,
    role: FontRole,
    installed: &[String],
    system: &str,
) -> Vec<String> {
    let main = settings.main(role);
    let fallbacks = settings.fallbacks(role);
    let mut families: Vec<String> = Vec::new();
    if !main.is_empty() && installed.iter().any(|f| f == main) {
        families.push(main.to_string());
    }
    for fallback in fallbacks {
        if installed.iter().any(|f| f == fallback) && !families.iter().any(|f| f == fallback) {
            families.push(fallback.clone());
        }
    }
    if !system.is_empty() && !families.iter().any(|f| f == system) {
        families.push(system.to_string());
    }
    families
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, SystemTime};

    #[test]
    fn parses_fc_list_into_sorted_unique_families() {
        let parsed = parse_fc_list("Noto Sans CJK SC,思源黑体\nDejaVu Sans\nNoto Sans CJK SC,Noto Sans SC\n\n");
        assert_eq!(parsed, vec!["DejaVu Sans", "Noto Sans CJK SC", "Noto Sans SC", "思源黑体"]);
        assert!(parse_fc_list("").is_empty());
    }

    #[test]
    fn environment_reports_system_font_with_installed_list() {
        let env = FontEnvironment {
            installed: parse_fc_list("DejaVu Sans\n"),
            system_font: "DejaVu Sans".to_string(),
        };
        assert!(family_available("DejaVu Sans", &env.installed));
        assert_eq!(env.system_font, "DejaVu Sans");
    }

    #[test]
    fn defaults_match_contract() {
        let r = FontRegionSettings::default();
        assert!(r.shared);
        assert_eq!(r.title_size, 20);
        assert_eq!(r.title_weight, 700);
        assert_eq!(r.title_spacing, 1.4);
        assert_eq!(r.body_size, 14);
        assert_eq!(r.body_weight, 400);
        assert_eq!(r.body_spacing, 1.0);
    }

    fn synthetic_stamp(seconds: u64) -> Vec<FontDirStamp> {
        vec![FontDirStamp {
            path: PathBuf::from("/usr/share/fonts"),
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
        }]
    }

    #[test]
    fn font_environment_cache_reuses_result_until_directory_stamp_changes() {
        let cache: Mutex<Option<CachedFontEnvironment>> = Mutex::new(None);
        let calls = AtomicUsize::new(0);
        let mut compute = || {
            calls.fetch_add(1, Ordering::SeqCst);
            FontEnvironment { installed: vec!["Sans".to_string()], system_font: "Sans".to_string() }
        };
        let first = font_environment_with(&cache, synthetic_stamp(1), &mut compute);
        let second = font_environment_with(&cache, synthetic_stamp(1), &mut compute);
        assert_eq!(first.installed, second.installed);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "unchanged stamps must reuse the cache");

        let _ = font_environment_with(&cache, synthetic_stamp(2), &mut compute);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "changed stamps must refresh the cache");
    }

    #[test]
    fn font_write_refuses_readonly_and_corrupt_files_without_overwriting() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fonts.json");
        let valid = "{\"version\":1,\"panel\":{\"bodySize\":16}}\n";
        fs::write(&path, valid).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

        let mut readonly = FontConfig::new(&path);
        assert!(readonly.is_loaded());
        assert!(!readonly.can_write());
        assert!(!readonly.set_font_size("panel", "body", 22));
        assert!(readonly.error_message().contains("read-only"), "{}", readonly.error_message());
        assert_eq!(fs::read_to_string(&path).unwrap(), valid);
        assert_eq!(readonly.revision(), 1);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        let corrupt = "{\"panel\": ";
        fs::write(&path, corrupt).unwrap();
        let mut broken = FontConfig::new(&path);
        assert!(!broken.is_loaded());
        assert!(!broken.can_write());
        assert!(!broken.set_font_size("panel", "body", 22));
        assert!(broken.error_message().contains("not valid JSON"), "{}", broken.error_message());
        assert_eq!(fs::read_to_string(&path).unwrap(), corrupt);
        assert_eq!(broken.revision(), 1);

        // Explicit reset is the only path that rebuilds defaults over a corrupt file.
        assert!(broken.reset());
        assert!(broken.is_loaded());
        assert!(broken.can_write());
        assert!(broken.error().is_none());
        assert!(validate_written_font_file(&path).is_ok());
        let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written.get("version").and_then(Value::as_u64), Some(1));
        assert_eq!(
            written.pointer("/panel/bodySize").and_then(Value::as_u64),
            Some(DEFAULT_BODY_SIZE as u64)
        );
    }

    #[test]
    fn post_write_validation_rejects_non_object_json() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fonts.json");
        fs::write(&path, "[]").unwrap();
        assert!(validate_written_font_file(&path).is_err());
        fs::write(&path, "{\"version\":1}").unwrap();
        assert!(validate_written_font_file(&path).is_ok());
    }
}
