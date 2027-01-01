//! Per-application settings (stored as rule groups) and the application
//! catalog shown on the application management page.
//!
//! App settings are not a second mechanism: every toggle writes a key into
//! `[Rule app-<name>]` (and, for timeouts by urgency, `[Rule app-<name> low]`
//! / `[Rule app-<name> critical]`), which the rules engine then applies like
//! any hand-written rule. The catalog logic is pure: directory lists, icon
//! search roots and systemctl output are all passed in by the caller.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{parse_bool, Config, ConfigEditor, ConfigError};
use crate::notifyconfig::{default_int_for, normalise_value, Value};

const WRITE_ERROR: &str = "Could not write ~/.config/notihubrc";
const IGNORE_LOCK_ERROR: &str = "Turn off Ignore before enabling popups for this app";
const PREVIOUS_ENABLED_KEY: &str = "previous_enabled";

/// Rule group for an application's general settings.
pub fn group_for(app_name: &str) -> String {
    format!("Rule app-{app_name}")
}

/// Rule group for an application's urgency-specific timeout. Only urgency 0
/// (`low`) and 2 (`critical`) have groups; anything else maps to `critical`
/// as in the original implementation.
pub fn urgency_group_for(app_name: &str, urgency: u8) -> String {
    let suffix = if urgency == 0 { " low" } else { " critical" };
    format!("{}{}", group_for(app_name), suffix)
}

fn write_flag(editor: &mut ConfigEditor, group: &str, key: &str, on: bool) {
    if on {
        editor.set(group, key, "true");
    } else {
        editor.delete(group, key);
    }
}

fn prune_if_empty(editor: &mut ConfigEditor, group: &str) {
    let keys = editor.keys(group);
    if keys.len() == 1 && keys[0] == "appname" {
        editor.delete_group(group);
    }
}

/// Write an Ignore transition, remembering the Enabled state so that turning
/// Ignore off restores popups to exactly what they were before.
fn write_ignored(editor: &mut ConfigEditor, app_name: &str, on: bool) {
    let group = group_for(app_name);
    editor.set(&group, "appname", app_name);
    if on {
        let already_ignored = editor.get_bool_merged(&group, "history_ignore", false);
        if !already_ignored {
            let enabled = !editor.get_bool_merged(&group, "skip_display", false);
            editor.set(&group, PREVIOUS_ENABLED_KEY, if enabled { "true" } else { "false" });
        }
        write_flag(editor, &group, "history_ignore", true);
        write_flag(editor, &group, "skip_display", true);
    } else {
        let previous_enabled = editor
            .get(&group, PREVIOUS_ENABLED_KEY)
            .and_then(|v| parse_bool(&v));
        write_flag(editor, &group, "history_ignore", false);
        editor.delete(&group, PREVIOUS_ENABLED_KEY);
        match previous_enabled {
            Some(true) => {
                // Popups were enabled before Ignore was turned on.
                write_flag(editor, &group, "skip_display", false);
            }
            Some(false) => {
                // They were muted before Ignore; keep them muted.
                write_flag(editor, &group, "skip_display", true);
            }
            None => {
                // Hand-written/legacy history_ignore rule: no saved state, so
                // drop the coupled keys like the old settings page did.
                write_flag(editor, &group, "skip_display", false);
            }
        }
    }
    prune_if_empty(editor, &group);
}

/// Per-app settings backed by the user's `notihubrc` (rules in
/// `[Rule app-<name>]` groups).
#[derive(Debug, Clone)]
pub struct AppSettings {
    config: Config,
    revision: u64,
    error: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::new()
    }
}

impl AppSettings {
    /// Default locations: `~/.config/notihubrc` over `/etc/xdg/notihubrc`.
    pub fn new() -> Self {
        Self::with_config(Config::new())
    }

    /// Explicit paths, for tests and embedders.
    pub fn with_paths(user: impl Into<PathBuf>, system: impl Into<PathBuf>) -> Self {
        Self::with_config(Config::with_paths(user, system))
    }

    pub fn with_config(config: Config) -> Self {
        Self { config, revision: 0, error: String::new() }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    fn set_error(&mut self, message: impl Into<String>) {
        self.error = message.into();
    }

    fn finish_write(&mut self) {
        self.revision += 1;
        self.error.clear();
    }

    fn finish_commit(&mut self, result: Result<(), ConfigError>) -> bool {
        match result {
            Ok(()) => {
                self.finish_write();
                true
            }
            Err(_) => {
                self.set_error(WRITE_ERROR);
                false
            }
        }
    }

    /// Mute: no popup, still recorded.
    pub fn muted(&self, app_name: &str) -> bool {
        self.config.get_bool(&group_for(app_name), "skip_display", false)
    }

    pub fn set_muted(&mut self, app_name: &str, on: bool) -> bool {
        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.set_error(WRITE_ERROR);
                return false;
            }
        };
        let group = group_for(app_name);
        editor.set(&group, "appname", app_name);
        let ignored = editor.get_bool_merged(&group, "history_ignore", false);
        // Ignore owns skip_display while it is on; unmuting must not leave an
        // ignored app popping up.
        write_flag(&mut editor, &group, "skip_display", on || ignored);
        prune_if_empty(&mut editor, &group);
        let result = editor.commit();
        self.finish_commit(result)
    }

    /// Ignore: dropped entirely, neither shown nor recorded.
    pub fn ignored(&self, app_name: &str) -> bool {
        self.config.get_bool(&group_for(app_name), "history_ignore", false)
    }

    pub fn set_ignored(&mut self, app_name: &str, on: bool) -> bool {
        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.set_error(WRITE_ERROR);
                return false;
            }
        };
        write_ignored(&mut editor, app_name, on);
        let result = editor.commit();
        self.finish_commit(result)
    }

    /// Never expire: the popup stays until dismissed (`timeout=0`).
    pub fn never_expires(&self, app_name: &str) -> bool {
        self.config.get_int(&group_for(app_name), "timeout", -2) == 0
    }

    pub fn set_never_expires(&mut self, app_name: &str, on: bool) -> bool {
        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.set_error(WRITE_ERROR);
                return false;
            }
        };
        let group = group_for(app_name);
        editor.set(&group, "appname", app_name);
        if on {
            editor.set(&group, "timeout", "0");
        } else {
            editor.delete(&group, "timeout");
        }
        prune_if_empty(&mut editor, &group);
        let result = editor.commit();
        self.finish_commit(result)
    }

    /// Always collapse this app's group in the centre.
    pub fn always_collapsed(&self, app_name: &str) -> bool {
        self.config.get_bool(&group_for(app_name), "always_collapsed", false)
    }

    pub fn set_always_collapsed(&mut self, app_name: &str, on: bool) -> bool {
        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.set_error(WRITE_ERROR);
                return false;
            }
        };
        let group = group_for(app_name);
        editor.set(&group, "appname", app_name);
        write_flag(&mut editor, &group, "always_collapsed", on);
        prune_if_empty(&mut editor, &group);
        let result = editor.commit();
        self.finish_commit(result)
    }

    /// Value shown on the application management page; `None` for a key with
    /// no per-app representation.
    pub fn value(&self, app_name: &str, key: &str) -> Option<Value> {
        let group = group_for(app_name);
        match key {
            "Enabled" => Some(Value::Bool(!self.config.get_bool(&group, "skip_display", false))),
            "Ignored" => Some(Value::Bool(self.config.get_bool(&group, "history_ignore", false))),
            "AlwaysCollapsed" => Some(Value::Bool(self.config.get_bool(&group, "always_collapsed", false))),
            "Timeout" => {
                let default = default_int_for("Timeout").unwrap_or(6000);
                Some(Value::Int(self.config.get_int(&group, "timeout", default)))
            }
            "TimeoutLow" | "TimeoutCritical" => {
                let urgency: u8 = if key == "TimeoutLow" { 0 } else { 2 };
                let urgency_group = urgency_group_for(app_name, urgency);
                if self.config.has_key(&urgency_group, "timeout") {
                    return Some(Value::Int(self.config.get_int(&urgency_group, "timeout", 0)));
                }
                if self.config.has_key(&group, "timeout") {
                    return Some(Value::Int(self.config.get_int(&group, "timeout", 0)));
                }
                Some(Value::Int(default_int_for(key).unwrap_or(if urgency == 0 { 4000 } else { 0 })))
            }
            "SnoozeMinutes" => {
                let snooze = self.config.get_int(&group, "snooze", -1);
                if snooze < 0 {
                    Some(Value::Int(default_int_for("SnoozeMinutes").unwrap_or(10)))
                } else {
                    Some(Value::Int(snooze))
                }
            }
            _ => None,
        }
    }

    /// Validate and persist one per-app setting. On failure the file is left
    /// unchanged, `error()` explains why, and `false` is returned.
    pub fn set_app_value(&mut self, app_name: &str, key: &str, new_value: Value) -> bool {
        let is_bool = matches!(key, "Enabled" | "Ignored" | "AlwaysCollapsed");
        let is_number = matches!(key, "Timeout" | "TimeoutLow" | "TimeoutCritical" | "SnoozeMinutes");
        if !is_bool && !is_number {
            self.set_error(format!("Unknown per-app setting: {key}"));
            return false;
        }

        let normalised = if is_bool {
            match new_value {
                Value::Bool(v) => Value::Bool(v),
                _ => {
                    self.set_error(format!("{key} must be true or false"));
                    return false;
                }
            }
        } else {
            match normalise_value(key, new_value) {
                Ok(v) => v,
                Err(reason) => {
                    self.set_error(reason);
                    return false;
                }
            }
        };

        self.config.reload();
        let group = group_for(app_name);
        let bool_value = normalised.as_bool().unwrap_or(false);
        if key == "Enabled" && bool_value && self.config.get_bool(&group, "history_ignore", false) {
            self.set_error(IGNORE_LOCK_ERROR);
            return false;
        }
        if !self.config.is_writable() {
            self.set_error(WRITE_ERROR);
            return false;
        }

        let mut editor = match self.config.edit() {
            Ok(editor) => editor,
            Err(_) => {
                self.set_error(WRITE_ERROR);
                return false;
            }
        };
        match key {
            "Enabled" => {
                editor.set(&group, "appname", app_name);
                write_flag(&mut editor, &group, "skip_display", !bool_value);
                prune_if_empty(&mut editor, &group);
            }
            "Ignored" => {
                write_ignored(&mut editor, app_name, bool_value);
            }
            "AlwaysCollapsed" => {
                editor.set(&group, "appname", app_name);
                write_flag(&mut editor, &group, "always_collapsed", bool_value);
                prune_if_empty(&mut editor, &group);
            }
            "Timeout" => {
                editor.set(&group, "appname", app_name);
                editor.set(&group, "timeout", &format_value(&normalised));
            }
            "TimeoutLow" | "TimeoutCritical" => {
                let urgency: u8 = if key == "TimeoutLow" { 0 } else { 2 };
                let urgency_group = urgency_group_for(app_name, urgency);
                editor.set(&urgency_group, "appname", app_name);
                editor.set(&urgency_group, "match_urgency", &urgency.to_string());
                editor.set(&urgency_group, "timeout", &format_value(&normalised));
            }
            "SnoozeMinutes" => {
                editor.set(&group, "appname", app_name);
                editor.set(&group, "snooze", &format_value(&normalised));
            }
            _ => unreachable!(),
        }
        let result = editor.commit();
        if result.is_err() {
            self.set_error(WRITE_ERROR);
            return false;
        }

        // Read back through the public view so a failed flush cannot look
        // like a successful save.
        if self.value(app_name, key).as_ref() != Some(&normalised) {
            self.set_error(format!("Could not save {key} to ~/.config/notihubrc"));
            return false;
        }
        self.finish_write();
        true
    }
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Int(v) => v.to_string(),
        Value::UInt(v) => v.to_string(),
        Value::Bool(v) => if *v { "true".to_string() } else { "false".to_string() },
        Value::String(v) => v.clone(),
        Value::Float(v) => v.to_string(),
        Value::Null => String::new(),
    }
}

// ---------------------------------------------------------------------------
// Application catalog
// ---------------------------------------------------------------------------

/// One row of the application or service list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub name: String,
    pub id: String,
    pub detail: String,
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_source: Option<String>,
}

impl AppEntry {
    fn new(name: String, id: String, detail: String, icon: String) -> Self {
        Self { name, id, detail, icon, icon_source: None }
    }
}

/// Result of scanning the desktop-entry directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogLists {
    pub applications: Vec<AppEntry>,
    pub services: Vec<AppEntry>,
}

/// Parsed `.desktop` entry plus which list it belongs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDesktopEntry {
    pub entry: AppEntry,
    pub is_service: bool,
}

fn sort_by_name(list: &mut [AppEntry]) {
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
}

/// Reconstruct a QSettings-comma-split `Name` value.
fn desktop_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(',') {
        let parts: Vec<&str> = trimmed.split(',').map(|p| p.trim()).collect();
        parts.join(", ").trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn desktop_ini_value(content: &str, section: &str, key: &str) -> Option<String> {
    let mut current = String::new();
    let mut found = None;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if current != section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                found = Some(v.trim().to_string());
            }
        }
    }
    found
}

/// Parse the contents of a `.desktop` file. Mirrors the QSettings-based scan:
/// only `Type=Application`, not `Hidden=true`, and with a non-empty `Name`.
pub fn parse_desktop_entry(id: &str, content: &str) -> Option<ParsedDesktopEntry> {
    let section = "Desktop Entry";
    let entry_type = desktop_ini_value(content, section, "Type").unwrap_or_default();
    if entry_type != "Application" {
        return None;
    }
    let hidden = desktop_ini_value(content, section, "Hidden")
        .and_then(|v| parse_bool(&v))
        .unwrap_or(false);
    if hidden {
        return None;
    }
    let raw_name = desktop_ini_value(content, section, "Name").unwrap_or_default();
    let name = desktop_name(&raw_name);
    if name.is_empty() {
        return None;
    }
    let is_service = desktop_ini_value(content, section, "NoDisplay")
        .and_then(|v| parse_bool(&v))
        .unwrap_or(false);
    let icon = desktop_ini_value(content, section, "Icon").unwrap_or_default();
    let entry = AppEntry::new(name, id.to_string(), id.to_string(), icon);
    Some(ParsedDesktopEntry { entry, is_service })
}

/// Scan desktop-entry directories. Directories are ordered most-specific
/// first; an id seen in an earlier directory wins even if that entry is
/// invalid, matching the original first-match-wins behaviour. Returns `Err`
/// only when an existing directory cannot be read at all.
pub fn scan_desktop_dirs_checked(dirs: &[PathBuf]) -> io::Result<CatalogLists> {
    let mut result = CatalogLists::default();
    let mut seen: HashSet<String> = HashSet::new();

    for dir_path in dirs {
        if !dir_path.exists() || !dir_path.is_dir() {
            continue;
        }
        let read = fs::read_dir(dir_path).map_err(|e| {
            io::Error::new(e.kind(), format!("could not read {}: {e}", dir_path.display()))
        })?;
        let mut files: Vec<String> = Vec::new();
        for item in read {
            let item = item.map_err(|e| io::Error::new(e.kind(), format!("could not read {}: {e}", dir_path.display())))?;
            let path = item.path();
            if !path.is_file() {
                continue;
            }
            let file_name = item.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            if file_name.ends_with(".desktop") {
                files.push(file_name.to_string());
            }
        }
        files.sort();
        for file in files {
            let Some(id) = file.strip_suffix(".desktop") else {
                continue;
            };
            if !seen.insert(id.to_string()) {
                continue;
            }
            let path = dir_path.join(&file);
            let content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(_) => continue,
            };
            if let Some(parsed) = parse_desktop_entry(id, &content) {
                if parsed.is_service {
                    result.services.push(parsed.entry);
                } else {
                    result.applications.push(parsed.entry);
                }
            }
        }
    }
    sort_by_name(&mut result.applications);
    sort_by_name(&mut result.services);
    Ok(result)
}

/// Infallible scan: unreadable directories are treated as empty.
pub fn scan_desktop_dirs(dirs: &[PathBuf]) -> CatalogLists {
    scan_desktop_dirs_checked(dirs).unwrap_or_default()
}

/// Parse `systemctl --user list-units --type=service --state=running
/// --no-legend --plain` output into service rows.
pub fn parse_systemctl_units(output: &str) -> Vec<AppEntry> {
    let mut services = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let unit = fields[0];
        if !unit.ends_with(".service") {
            continue;
        }
        // app-*.service units are transient application scopes and
        // notihub.service is the notification daemon itself; neither is a
        // per-app target.
        if unit == "notihub.service" || unit.starts_with("app-") {
            continue;
        }
        let Some(unit_id) = unit.strip_suffix(".service") else {
            continue;
        };
        let mut description = if fields.len() > 4 { fields[4..].join(" ") } else { String::new() };
        if description.is_empty() {
            description = unit_id.to_string();
        }
        services.push(AppEntry::new(description, unit_id.to_string(), unit.to_string(), String::new()));
    }
    sort_by_name(&mut services);
    services
}

/// XDG application directories, most-specific first, deduplicated.
pub fn desktop_dirs() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(home) = data_home {
        bases.push(home);
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    for part in data_dirs.split(':') {
        if !part.is_empty() {
            bases.push(PathBuf::from(part));
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for base in bases {
        let dir = base.join("applications");
        if !dirs.iter().any(|existing| existing == &dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Icon search roots: user and system XDG icon dirs plus pixmaps.
pub fn icon_dirs() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(home) = data_home {
        bases.push(home);
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    for part in data_dirs.split(':') {
        if !part.is_empty() {
            bases.push(PathBuf::from(part));
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if !dirs.iter().any(|existing| existing == &path) {
            dirs.push(path);
        }
    };
    if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        push(PathBuf::from(home).join(".icons"));
    }
    for base in &bases {
        push(base.join("icons"));
        push(base.join("pixmaps"));
    }
    for system in ["/usr/share/icons", "/usr/local/share/icons", "/usr/share/pixmaps", "/usr/local/share/pixmaps"] {
        push(PathBuf::from(system));
    }
    dirs
}

const ICON_EXTENSIONS: [&str; 4] = ["png", "svg", "svgz", "xpm"];
const ICON_THEME_SIZES: [&str; 11] = [
    "16x16", "22x22", "24x24", "32x32", "48x48", "64x64", "128x128",
    "256x256", "512x512", "scalable", "symbolic",
];
const ICON_CONTEXTS: [&str; 4] = ["apps", "status", "actions", "notifications"];

fn icon_file_in(dir: &Path, name: &str) -> bool {
    for ext in ICON_EXTENSIONS {
        if dir.join(format!("{name}.{ext}")).is_file() {
            return true;
        }
    }
    false
}

fn find_icon_recursive(dir: &Path, name: &str, depth: usize, budget: &mut usize) -> bool {
    if *budget == 0 || depth > 6 {
        return false;
    }
    let Ok(read) = fs::read_dir(dir) else {
        return false;
    };
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for item in read {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Ok(item) = item else {
            continue;
        };
        let path = item.path();
        if path.is_dir() {
            subdirs.push(path);
        } else if item.file_name().to_str().is_some() {
            if let Some(file) = item.file_name().to_str() {
                for ext in ICON_EXTENSIONS {
                    if file == format!("{name}.{ext}") {
                        return true;
                    }
                }
            }
        }
    }
    for sub in subdirs {
        if find_icon_recursive(&sub, name, depth + 1, budget) {
            return true;
        }
    }
    false
}

fn theme_icon_exists(name: &str, icon_dirs: &[PathBuf]) -> bool {
    for root in icon_dirs {
        if !root.is_dir() {
            continue;
        }
        if icon_file_in(root, name) {
            return true;
        }
        // Common hicolor layout: root/hicolor/<size>/apps/name.png.
        for size in ICON_THEME_SIZES {
            for context in ICON_CONTEXTS {
                for prefix in [root.join("hicolor"), root.to_path_buf()] {
                    let dir = prefix.join(size).join(context);
                    if icon_file_in(&dir, name) {
                        return true;
                    }
                }
            }
        }
        let mut budget = 20000usize;
        if find_icon_recursive(root, name, 0, &mut budget) {
            return true;
        }
    }
    false
}

/// Resolve a desktop entry's `Icon=` value to an `image://icon/` URL, using
/// the supplied icon roots instead of the system theme database. Returns an
/// empty string when nothing resolves; symbolic names fall back to their
/// non-symbolic base for the existence check, while the URL keeps the original
/// name.
pub fn resolve_icon_source_with(icon: &str, icon_dirs: &[PathBuf]) -> String {
    let trimmed = icon.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let path = Path::new(trimmed);
    let resolved = if path.is_absolute() {
        path.is_file()
    } else {
        if theme_icon_exists(trimmed, icon_dirs) {
            true
        } else if let Some(base) = trimmed.strip_suffix("-symbolic") {
            theme_icon_exists(base, icon_dirs)
        } else {
            false
        }
    };
    if resolved {
        format!("image://icon/{trimmed}")
    } else {
        String::new()
    }
}

/// Resolve an icon using the user's and system's standard icon directories.
pub fn resolve_icon_source(icon: &str) -> String {
    resolve_icon_source_with(icon, &icon_dirs())
}

/// Synchronous, pure application catalog state. Filesystem scanning and the
/// systemd query are driven by the caller through the methods below.
#[derive(Debug, Clone, Default)]
pub struct AppCatalog {
    applications: Vec<AppEntry>,
    services: Vec<AppEntry>,
    desktop_services: Vec<AppEntry>,
    systemd_units: Vec<AppEntry>,
    icon_dirs: Option<Vec<PathBuf>>,
    error: Option<String>,
}

impl AppCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Use explicit icon search roots (tests and embedders).
    pub fn with_icon_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.icon_dirs = Some(dirs);
        self
    }

    pub fn set_icon_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.icon_dirs = Some(dirs);
    }

    pub fn applications(&self) -> &[AppEntry] {
        &self.applications
    }

    pub fn services(&self) -> &[AppEntry] {
        &self.services
    }

    /// Message of the most recent failed refresh, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Apply a scan result: on success replace the lists, resolve application
    /// icons and rebuild services; on failure keep the previous lists and
    /// record the error (the page shows an error bar).
    pub fn apply_scan_result(&mut self, result: Result<CatalogLists, String>) -> bool {
        match result {
            Ok(lists) => {
                self.apply_desktop_lists(lists);
                true
            }
            Err(message) => {
                self.error = Some(message);
                false
            }
        }
    }

    /// Scan `dirs`, keeping the previous catalog and setting `error()` if the
    /// scan cannot read one of the existing directories.
    pub fn reload_desktop(&mut self, dirs: &[PathBuf]) -> bool {
        match scan_desktop_dirs_checked(dirs) {
            Ok(lists) => {
                self.apply_desktop_lists(lists);
                true
            }
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        }
    }

    /// Always use the standard XDG application directories.
    pub fn reload_desktop_standard(&mut self) -> bool {
        self.reload_desktop(&desktop_dirs())
    }

    /// Apply already-scanned lists and resolve application icon sources.
    pub fn apply_desktop_lists(&mut self, lists: CatalogLists) {
        let icon_roots = self.icon_dirs.clone().unwrap_or_else(icon_dirs);
        self.applications = lists.applications;
        for app in &mut self.applications {
            app.icon_source = Some(resolve_icon_source_with(&app.icon, &icon_roots));
        }
        self.desktop_services = lists.services;
        self.rebuild_services();
        self.error = None;
    }

    /// Mirror reload(): drop stale systemd rows before the new systemd query
    /// completes. Desktop lists stay as the last successful scan left them.
    pub fn begin_reload(&mut self) {
        self.systemd_units.clear();
        self.rebuild_services();
    }

    /// Replace the systemd unit rows from `systemctl` output.
    pub fn set_systemd_output(&mut self, output: &str) {
        self.systemd_units = parse_systemctl_units(output);
        self.rebuild_services();
    }

    pub fn clear_systemd_units(&mut self) {
        self.systemd_units.clear();
        self.rebuild_services();
    }

    /// Merge desktop services with systemd units (desktop entry wins on id
    /// conflict) and sort by display name case-insensitively.
    pub fn rebuild_services(&mut self) {
        let mut services = self.desktop_services.clone();
        let mut seen: HashSet<String> = HashSet::new();
        for existing in &self.desktop_services {
            seen.insert(existing.id.clone());
        }
        for unit in &self.systemd_units {
            if seen.insert(unit.id.clone()) {
                services.push(unit.clone());
            }
        }
        sort_by_name(&mut services);
        self.services = services;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_parser_honours_type_hidden_and_name() {
        let good = "[Desktop Entry]\nType=Application\nName=Alpha\nIcon=org.example.Alpha\n";
        let parsed = parse_desktop_entry("alpha", good).unwrap();
        assert_eq!(parsed.entry.name, "Alpha");
        assert_eq!(parsed.entry.id, "alpha");
        assert_eq!(parsed.entry.detail, "alpha");
        assert_eq!(parsed.entry.icon, "org.example.Alpha");
        assert!(!parsed.is_service);
        assert!(parse_desktop_entry("link", "[Desktop Entry]\nType=Link\nName=x\n").is_none());
        assert!(parse_desktop_entry("h", "[Desktop Entry]\nType=Application\nHidden=true\nName=x\n").is_none());
        assert!(parse_desktop_entry("n", "[Desktop Entry]\nType=Application\nIcon=x\n").is_none());
        let comma = parse_desktop_entry("c", "[Desktop Entry]\nType=Application\nName=Alpha, Beta\n").unwrap();
        assert_eq!(comma.entry.name, "Alpha, Beta");
        let service = parse_desktop_entry("d", "[Desktop Entry]\nType=Application\nName=Daemon\nNoDisplay=true\n").unwrap();
        assert!(service.is_service);
    }

    #[test]
    fn systemctl_parser_filters_and_falls_back_to_id() {
        let output = "pipewire.service loaded active running PipeWire Multimedia Service\n\
app-org.kde.kate@123.service loaded active running Kate\n\
notihub.service loaded active running notiHub\n\
user@1000.service loaded active running User Manager\n\
nameless.service loaded active running\n\
socket.socket loaded active running Socket\n";
        let units = parse_systemctl_units(output);
        let names: Vec<&str> = units.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, vec!["nameless", "PipeWire Multimedia Service", "User Manager"]);
        assert_eq!(units[0].id, "nameless");
        assert_eq!(units[0].detail, "nameless.service");
        assert_eq!(units[0].icon, "");
    }

    #[test]
    fn icon_resolution_checks_absolute_files_and_theme_names() {
        let temp = std::env::temp_dir().join(format!("notihub-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(temp.join("48x48/apps")).unwrap();
        let file = temp.join("myicon.png");
        fs::write(&file, b"not a real png").unwrap();
        fs::write(temp.join("48x48/apps/themeicon.png"), b"x").unwrap();
        let dirs = vec![temp.clone()];
        assert_eq!(resolve_icon_source_with(&file.to_string_lossy(), &dirs), format!("image://icon/{}", file.display()));
        assert_eq!(resolve_icon_source_with("themeicon", &dirs), "image://icon/themeicon");
        assert_eq!(resolve_icon_source_with("themeicon-symbolic", &dirs), "image://icon/themeicon-symbolic");
        assert_eq!(resolve_icon_source_with("missing", &dirs), "");
        assert_eq!(resolve_icon_source_with("", &dirs), "");
        assert_eq!(resolve_icon_source_with("org.example.Named", &dirs), "");
        fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn app_settings_defaults_and_error_texts() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("notihubrc");
        let system = temp.path().join("system-notihubrc");
        let mut settings = AppSettings::with_paths(&user, &system);
        assert_eq!(settings.error(), "");
        assert_eq!(settings.value("Firefox", "Enabled"), Some(Value::Bool(true)));
        assert_eq!(settings.value("Firefox", "Ignored"), Some(Value::Bool(false)));
        assert_eq!(settings.value("Firefox", "AlwaysCollapsed"), Some(Value::Bool(false)));
        assert_eq!(settings.value("Firefox", "Timeout"), Some(Value::Int(6000)));
        assert_eq!(settings.value("Firefox", "TimeoutLow"), Some(Value::Int(4000)));
        assert_eq!(settings.value("Firefox", "TimeoutCritical"), Some(Value::Int(0)));
        assert_eq!(settings.value("Firefox", "SnoozeMinutes"), Some(Value::Int(10)));
        assert!(settings.value("Firefox", "Bogus").is_none());
        assert!(!settings.set_app_value("Firefox", "Bogus", Value::Int(1)));
        assert_eq!(settings.error(), "Unknown per-app setting: Bogus");
        assert!(!settings.set_app_value("Firefox", "Enabled", Value::String("yes".into())));
        assert_eq!(settings.error(), "Enabled must be true or false");
        assert!(!settings.set_app_value("Firefox", "Timeout", Value::Int(-1)));
        assert_eq!(settings.error(), "Timeout must not be negative");
        assert!(!settings.set_app_value("Firefox", "Timeout", Value::String("1500".into())));
        assert_eq!(settings.error(), "Timeout must be a whole number");
    }
}
