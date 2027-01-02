//! The notification settings exposed to the built-in configuration view.
//!
//! Twenty keys live in `[Notifications]` and four popup placement / panel
//! width keys live in `[Appearance]`. Only the key a control changed is
//! written, after normalising it against the same defaults and bounds the
//! configuration view uses. `DoNotDisturb` is deliberately not part of this
//! set: it is runtime state that the daemon itself persists.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::process::{Command, Stdio};

use crate::config::Config;
use crate::i18n::{self, Language};

/// Runtime value of a setting or of a request to change it. The distinct
/// numeric variants mirror the QVariant types the original view had to tell
/// apart (a string `"5"` is not an integer; a non-whole float is rejected).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    String(String),
    Null,
}

impl Value {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(v) => Some(v),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v as i64)
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}

impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::UInt(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(v.to_string())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(v)
    }
}

/// The type of a setting key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int,
    Enum(&'static [&'static str]),
}

/// A spec default, kept const-friendly so the table can be a static slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultValue {
    Bool(bool),
    Int(i64),
    Str(&'static str),
}

impl DefaultValue {
    pub fn to_value(self) -> Value {
        match self {
            DefaultValue::Bool(v) => Value::Bool(v),
            DefaultValue::Int(v) => Value::Int(v),
            DefaultValue::Str(v) => Value::String(v.to_string()),
        }
    }

    pub fn as_bool(self) -> bool {
        match self {
            DefaultValue::Bool(v) => v,
            _ => false,
        }
    }

    pub fn as_int(self) -> i64 {
        match self {
            DefaultValue::Int(v) => v,
            _ => 0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DefaultValue::Str(v) => v,
            _ => "",
        }
    }
}

/// Default and validation rules for one setting key.
#[derive(Debug, Clone, Copy)]
pub struct SettingSpec {
    pub key: &'static str,
    pub group: &'static str,
    pub kind: Kind,
    pub default: DefaultValue,
    pub minimum: i64,
    /// Inclusive upper bound; `None` means the 32-bit integer limit.
    pub maximum: Option<i64>,
}

impl SettingSpec {
    pub fn max(&self) -> i64 {
        self.maximum.unwrap_or(i32::MAX as i64)
    }

    pub fn choices(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Enum(choices) => choices,
            _ => &[],
        }
    }
}

const NOTIFICATIONS: &str = "Notifications";
const APPEARANCE: &str = "Appearance";

static SPECS: &[SettingSpec] = &[
    SettingSpec { key: "Language", group: NOTIFICATIONS, kind: Kind::Enum(&["system", "en", "zh_CN"]), default: DefaultValue::Str("system"), minimum: 0, maximum: None },
    SettingSpec { key: "Enabled", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "Limit", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(4), minimum: 0, maximum: None },
    SettingSpec { key: "HistoryLength", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(200), minimum: 1, maximum: None },
    SettingSpec { key: "Timeout", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(6000), minimum: 0, maximum: None },
    SettingSpec { key: "TimeoutLow", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(4000), minimum: 0, maximum: None },
    SettingSpec { key: "TimeoutCritical", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(0), minimum: 0, maximum: None },
    SettingSpec { key: "HoverPause", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "IndicateHidden", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "CoalesceThreshold", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(3), minimum: 0, maximum: None },
    SettingSpec { key: "CoalesceWindowMs", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(20000), minimum: 0, maximum: None },
    SettingSpec { key: "AutoCollapseOver", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(3), minimum: 0, maximum: None },
    SettingSpec { key: "IdleThresholdMs", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(120000), minimum: 0, maximum: None },
    SettingSpec { key: "NewestFirst", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(false), minimum: 0, maximum: None },
    SettingSpec { key: "SnoozeMinutes", group: NOTIFICATIONS, kind: Kind::Int, default: DefaultValue::Int(10), minimum: 0, maximum: None },
    SettingSpec { key: "QuietWhileBusy", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(false), minimum: 0, maximum: None },
    SettingSpec { key: "JobProgress", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "AppProgress", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "LockscreenPrivacy", group: NOTIFICATIONS, kind: Kind::Enum(&["show", "hide-content", "hide"]), default: DefaultValue::Str("show"), minimum: 0, maximum: None },
    SettingSpec { key: "Portal", group: NOTIFICATIONS, kind: Kind::Bool, default: DefaultValue::Bool(true), minimum: 0, maximum: None },
    SettingSpec { key: "NotifyPosition", group: APPEARANCE, kind: Kind::Enum(&["top-left", "top-centre", "top-right", "bottom-left", "bottom-centre", "bottom-right"]), default: DefaultValue::Str("top-right"), minimum: 0, maximum: None },
    SettingSpec { key: "NotifyMarginX", group: APPEARANCE, kind: Kind::Int, default: DefaultValue::Int(0), minimum: 0, maximum: Some(2000) },
    SettingSpec { key: "NotifyMarginY", group: APPEARANCE, kind: Kind::Int, default: DefaultValue::Int(0), minimum: 0, maximum: Some(2000) },
    SettingSpec { key: "NotifyWidth", group: APPEARANCE, kind: Kind::Int, default: DefaultValue::Int(380), minimum: 240, maximum: Some(900) },
];

/// Every key the configuration view manages (24).
pub fn specs() -> &'static [SettingSpec] {
    SPECS
}

pub fn spec_for(key: &str) -> Option<&'static SettingSpec> {
    SPECS.iter().find(|spec| spec.key == key)
}

/// Default value for a known setting key, `None` for an unknown one.
pub fn default_value_for(key: &str) -> Option<Value> {
    spec_for(key).map(|spec| spec.default.to_value())
}

/// Default as an integer, for numeric keys only.
pub fn default_int_for(key: &str) -> Option<i64> {
    spec_for(key).and_then(|spec| match spec.default {
        DefaultValue::Int(v) => Some(v),
        _ => None,
    })
}

/// Validate and normalise a candidate value using the shared rules. Errors
/// are the exact English messages the configuration view shows.
pub fn normalise_value(key: &str, value: Value) -> Result<Value, String> {
    let spec = spec_for(key).ok_or_else(|| format!("Unknown setting: {key}"))?;
    match spec.kind {
        Kind::Bool => match value {
            Value::Bool(v) => Ok(Value::Bool(v)),
            _ => Err(format!("{key} must be true or false")),
        },
        Kind::Int => {
            let number: i64 = match value {
                Value::Int(v) => {
                    if v > i32::MAX as i64 {
                        return Err(format!("{key} is too large"));
                    }
                    v
                }
                Value::UInt(v) => {
                    if v > i32::MAX as u64 {
                        return Err(format!("{key} is too large"));
                    }
                    v as i64
                }
                Value::Float(raw) => {
                    if !raw.is_finite() || raw.fract() != 0.0 || raw < i32::MIN as f64 || raw > i32::MAX as f64 {
                        return Err(format!("{key} must be a whole number"));
                    }
                    raw as i64
                }
                _ => return Err(format!("{key} must be a whole number")),
            };
            if number > i32::MAX as i64 {
                return Err(format!("{key} is too large"));
            }
            if number < spec.minimum {
                return Err(if spec.minimum > 0 {
                    format!("{key} must be at least {}", spec.minimum)
                } else {
                    format!("{key} must not be negative")
                });
            }
            let max = spec.max();
            if number > max {
                return Err(format!("{key} must be at most {max}"));
            }
            Ok(Value::Int(number))
        }
        Kind::Enum(choices) => {
            let text_ok = match &value {
                Value::String(v) => choices.contains(&v.as_str()),
                _ => false,
            };
            if !text_ok {
                return Err(format!("{key} must be one of {}", choices.join(", ")));
            }
            match value {
                Value::String(v) => Ok(Value::String(v)),
                _ => unreachable!(),
            }
        }
    }
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Bool(v) => if *v { "true".to_string() } else { "false".to_string() },
        Value::Int(v) => v.to_string(),
        Value::UInt(v) => v.to_string(),
        Value::String(v) => v.clone(),
        Value::Float(v) => v.to_string(),
        Value::Null => String::new(),
    }
}

/// Populated by `restart_daemon`; kept as constants so callers and tests can
/// verify the renamed service without launching systemd.
pub const RESTART_PROGRAM: &str = "systemctl";
pub const RESTART_ARGS: [&str; 3] = ["--user", "restart", "notihub.service"];

pub fn restart_command() -> (&'static str, [&'static str; 3]) {
    (RESTART_PROGRAM, RESTART_ARGS)
}

/// The notification a preview/Test button sends through the daemon.
pub const TEST_NOTIFICATION_APP_NAME: &str = "notihub";
pub const TEST_NOTIFICATION_ICON: &str = "dialog-information";
pub const TEST_NOTIFICATION_SUMMARY: &str = "Test notification";
pub const TEST_NOTIFICATION_BODY: &str = "This is a test notification from the notification settings.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestNotification {
    pub app_name: String,
    pub replaces_id: u32,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub timeout_ms: i32,
}

impl Default for TestNotification {
    fn default() -> Self {
        Self::new()
    }
}

impl TestNotification {
    pub fn new() -> Self {
        Self {
            app_name: TEST_NOTIFICATION_APP_NAME.to_string(),
            replaces_id: 0,
            app_icon: TEST_NOTIFICATION_ICON.to_string(),
            summary: TEST_NOTIFICATION_SUMMARY.to_string(),
            body: TEST_NOTIFICATION_BODY.to_string(),
            timeout_ms: -1,
        }
    }

    /// Preview notification with the title and body translated for the
    /// selected language (the app name stays the notiHub id).
    pub fn localized(language: Language) -> Self {
        Self {
            app_name: TEST_NOTIFICATION_APP_NAME.to_string(),
            replaces_id: 0,
            app_icon: TEST_NOTIFICATION_ICON.to_string(),
            summary: i18n::tr(language, TEST_NOTIFICATION_SUMMARY),
            body: i18n::tr(language, TEST_NOTIFICATION_BODY),
            timeout_ms: -1,
        }
    }

    /// Use already-translated title and body (the caller owns i18n).
    pub fn with_text(summary: impl Into<String>, body: impl Into<String>) -> Self {
        Self { summary: summary.into(), body: body.into(), ..Self::new() }
    }
}

/// Default preview notification; app name is `notihub`.
pub fn test_notification() -> TestNotification {
    TestNotification::new()
}

/// One configuration view over the merged notihubrc files.
#[derive(Debug, Clone)]
pub struct NotifyConfig {
    config: Config,
    values: BTreeMap<String, Value>,
    error: String,
    revision: u64,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl NotifyConfig {
    pub fn new() -> Self {
        Self::from_config(Config::new())
    }

    /// Explicit paths, for tests and for embedders.
    pub fn with_paths(user: impl Into<std::path::PathBuf>, system: impl Into<std::path::PathBuf>) -> Self {
        Self::from_config(Config::with_paths(user, system))
    }

    pub fn from_config(config: Config) -> Self {
        let mut view = Self { config, values: BTreeMap::new(), error: String::new(), revision: 0 };
        view.values = view.read_all();
        view
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn values(&self) -> &BTreeMap<String, Value> {
        &self.values
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn set_error(&mut self, message: String) {
        self.error = message;
    }

    fn read_one(&self, spec: &SettingSpec) -> Value {
        match spec.kind {
            Kind::Bool => {
                let default = spec.default.as_bool();
                let value = match self.config.get(spec.group, spec.key) {
                    Some(v) => crate::config::parse_bool(&v).unwrap_or(default),
                    None => default,
                };
                Value::Bool(value)
            }
            Kind::Int => {
                let default = spec.default.as_int();
                let raw = match self.config.get(spec.group, spec.key) {
                    Some(v) => crate::config::parse_int(&v).unwrap_or(default),
                    None => default,
                };
                let clamped = raw.max(spec.minimum).min(spec.max());
                Value::Int(clamped)
            }
            Kind::Enum(choices) => {
                let default = spec.default.as_str();
                let value = match self.config.get(spec.group, spec.key) {
                    Some(v) if choices.contains(&v.as_str()) => v,
                    _ => default.to_string(),
                };
                Value::String(value)
            }
        }
    }

    fn read_all(&self) -> BTreeMap<String, Value> {
        let mut values = BTreeMap::new();
        for spec in specs() {
            values.insert(spec.key.to_string(), self.read_one(spec));
        }
        values
    }

    /// Re-read from disk and clear any stale error.
    pub fn reload(&mut self) {
        self.config.reload();
        self.values = self.read_all();
        self.error.clear();
        self.revision += 1;
    }

    pub fn default_value(&self, key: &str) -> Option<Value> {
        default_value_for(key)
    }

    /// Validate and persist one key. Returns `false` without writing when
    /// the key is unknown, the value is rejected or the write fails.
    pub fn set_value(&mut self, key: &str, value: Value) -> bool {
        let spec = match spec_for(key) {
            Some(spec) => spec,
            None => {
                self.set_error(format!("Unknown setting: {key}"));
                return false;
            }
        };
        let normalised = match normalise_value(key, value) {
            Ok(v) => v,
            Err(reason) => {
                self.set_error(reason);
                return false;
            }
        };
        self.config.reload();
        if !self.config.is_writable() {
            self.set_error("Could not write ~/.config/notihubrc".to_string());
            return false;
        }
        let rendered = format_value(&normalised);
        if self.config.write_key(spec.group, spec.key, &rendered).is_err() {
            self.set_error("Could not write ~/.config/notihubrc".to_string());
            return false;
        }
        self.config.reload();
        if self.read_one(spec) != normalised {
            self.set_error(format!("Could not save {key} to ~/.config/notihubrc"));
            return false;
        }
        self.reload();
        true
    }

    /// Restart the notiHub user service through systemd.
    pub fn restart_daemon(&mut self) -> bool {
        self.restart_daemon_with(RESTART_PROGRAM)
    }

    /// Same, with an explicit executable (used by tests).
    pub fn restart_daemon_with(&mut self, program: impl AsRef<OsStr>) -> bool {
        let mut child = match Command::new(program)
            .args(RESTART_ARGS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => {
                self.set_error("Could not restart notihub".to_string());
                return false;
            }
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        self.error.clear();
                        return true;
                    }
                    self.set_error(format!("Could not restart notihub ({status})"));
                    return false;
                }
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        self.set_error("Could not restart notihub (timed out)".to_string());
                        return false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    self.set_error("Could not restart notihub".to_string());
                    return false;
                }
            }
        }
    }
}

impl NotifyConfig {
    /// Preview notification in the language currently selected in the view.
    pub fn test_notification(&self) -> TestNotification {
        let language = self
            .get("Language")
            .and_then(Value::as_str)
            .and_then(Language::parse)
            .unwrap_or(Language::System);
        TestNotification::localized(language)
    }

    /// Kept as a method for symmetry with the QML API; the Rust view has no
    /// restart hint to show.
    pub fn language_switch_live(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_messages_match_the_view() {
        assert_eq!(normalise_value("Limit", Value::Int(-1)).unwrap_err(), "Limit must not be negative");
        assert_eq!(normalise_value("Limit", Value::Float(1.5)).unwrap_err(), "Limit must be a whole number");
        assert_eq!(normalise_value("Limit", Value::String("5".into())).unwrap_err(), "Limit must be a whole number");
        assert_eq!(normalise_value("Limit", Value::Float(2147483648.0)).unwrap_err(), "Limit must be a whole number");
        assert_eq!(normalise_value("Limit", Value::UInt(2147483648)).unwrap_err(), "Limit is too large");
        assert_eq!(normalise_value("HistoryLength", Value::Int(0)).unwrap_err(), "HistoryLength must be at least 1");
        assert_eq!(normalise_value("NotifyMarginX", Value::Int(2001)).unwrap_err(), "NotifyMarginX must be at most 2000");
        assert_eq!(normalise_value("NotifyWidth", Value::Int(239)).unwrap_err(), "NotifyWidth must be at least 240");
        assert_eq!(normalise_value("NotifyWidth", Value::Int(901)).unwrap_err(), "NotifyWidth must be at most 900");
        assert_eq!(normalise_value("Enabled", Value::String("yes".into())).unwrap_err(), "Enabled must be true or false");
        assert_eq!(normalise_value("LockscreenPrivacy", Value::String("bogus".into())).unwrap_err(), "LockscreenPrivacy must be one of show, hide-content, hide");
        assert_eq!(normalise_value("Language", Value::String("fr".into())).unwrap_err(), "Language must be one of system, en, zh_CN");
        assert_eq!(normalise_value("DoesNotExist", Value::Bool(true)).unwrap_err(), "Unknown setting: DoesNotExist");
    }

    #[test]
    fn table_has_24_unique_keys_without_dnd() {
        assert_eq!(specs().len(), 24);
        assert!(spec_for("DoNotDisturb").is_none());
        assert_eq!(spec_for("NotifyWidth").unwrap().default.as_int(), 380);
    }

    #[test]
    fn restart_daemon_reports_process_exit_status() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let write_script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };

        let failing = write_script("restart-fail", "exit 1");
        let mut view = NotifyConfig::with_paths(dir.path().join("user.rc"), dir.path().join("system.rc"));
        assert!(!view.restart_daemon_with(&failing));
        assert!(view.error().contains("Could not restart notihub"), "error was {:?}", view.error());

        let succeeding = write_script("restart-ok", "exit 0");
        let mut view = NotifyConfig::with_paths(dir.path().join("user.rc"), dir.path().join("system.rc"));
        assert!(view.restart_daemon_with(&succeeding));
        assert_eq!(view.error(), "");
    }
}
