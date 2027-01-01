// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Daemon configuration: options for starting the process and the subset of
//! `notihubrc` the daemon applies live.

use std::path::PathBuf;

use notihub_core::config::Config;
use notihub_core::i18n::Language;
use notihub_core::migration::LegacyNotice;
use notihub_core::notification::LockPrivacy;
use notihub_core::paths;
use notihub_core::sound::SoundSettings;

/// Startup-only module switches from `[Modules]` and `[Notifications]
/// Enabled`. Read once when the daemon starts (PRD REQ-49 N5/N7); changing
/// them later in notihubrc does not rebuild services until restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleSwitches {
    pub notifications: bool,
    pub notification_centre: bool,
    pub osd: bool,
    pub lock_keys: bool,
    pub notifications_enabled: bool,
}

impl Default for ModuleSwitches {
    fn default() -> Self {
        Self {
            notifications: true,
            notification_centre: true,
            osd: true,
            lock_keys: true,
            notifications_enabled: true,
        }
    }
}

impl ModuleSwitches {
    /// Read the effective switches. `NotificationCentre` folds to false when
    /// `Notifications` is off.
    pub fn from_config(cfg: &Config) -> Self {
        let notifications = cfg.get_bool("Modules", "Notifications", true);
        let notification_centre =
            notifications && cfg.get_bool("Modules", "NotificationCentre", true);
        let osd = cfg.get_bool("Modules", "Osd", true);
        let lock_keys = cfg.get_bool("Modules", "LockKeys", true);
        let notifications_enabled = cfg.get_bool("Notifications", "Enabled", true);
        Self {
            notifications,
            notification_centre,
            osd,
            lock_keys,
            notifications_enabled,
        }
    }

    /// Whether this process serves org.freedesktop.Notifications and handles
    /// notifications itself (otherwise the portal relays to whoever does).
    pub fn serving_notifications(&self) -> bool {
        self.notifications && self.notifications_enabled
    }
}

/// Process-level options. The defaults are what the `notihub` binary uses.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    /// Run legacy data migration before loading state (default true).
    pub migrate: bool,
    /// Write logs to `~/.cache/notihub/notihub.log` (default true).
    pub log_to_file: bool,
    /// Explicit log path override (tests).
    pub log_path: Option<PathBuf>,
    /// Explicit session bus address; default resolves `DBUS_SESSION_BUS_ADDRESS`.
    pub bus_address: Option<String>,
    /// Path overrides used by tests; `None` follows the XDG environment.
    pub user_config_path: Option<PathBuf>,
    pub system_config_path: Option<PathBuf>,
    pub history_path: Option<PathBuf>,
    pub snooze_path: Option<PathBuf>,
    pub legacy_state_path: Option<PathBuf>,
    /// Explicit legacy notices for tests; `None` detects from the environment.
    pub legacy_notices: Option<Vec<LegacyNotice>>,
    /// Watch ScreenSaver / PowerManagement / job progress on the session bus.
    pub enable_watchers: bool,
    /// Spawn notification sound players.
    pub enable_sound: bool,
    /// Poll the config file mtime (the old KConfigWatcher behaviour).
    pub watch_config_file: bool,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            migrate: true,
            log_to_file: true,
            log_path: None,
            bus_address: None,
            user_config_path: None,
            system_config_path: None,
            history_path: None,
            snooze_path: None,
            legacy_state_path: None,
            legacy_notices: None,
            enable_watchers: true,
            enable_sound: true,
            watch_config_file: true,
        }
    }
}

/// Settings parsed from `[Notifications]`, `[Sounds]` and the history keys
/// of `notihubrc`. Defaults match the C++ daemon (`src/main.cpp`).
#[derive(Debug, Clone)]
pub struct DaemonSettings {
    pub limit: usize,
    pub indicate_hidden: bool,
    pub idle_threshold_ms: i64,
    pub coalesce_threshold: usize,
    pub coalesce_window_ms: i64,
    pub do_not_disturb: bool,
    pub timeout_low_ms: i64,
    pub timeout_normal_ms: i64,
    pub timeout_critical_ms: i64,
    pub hover_pause: bool,
    pub exit_ms: i64,
    pub lock_privacy_default: LockPrivacy,
    pub snooze_minutes: i32,
    pub quiet_while_busy: bool,
    pub job_progress: bool,
    pub app_progress: bool,
    pub portal: bool,
    pub language: String,
    pub focus: String,
    pub history_length: usize,
    pub history_auto_collapse_over: i32,
    pub history_newest_first: bool,
    pub sounds: SoundSettings,
}

impl Default for DaemonSettings {
    fn default() -> Self {
        Self::from_config(&Config::new())
    }
}

fn lock_policy(raw: &str) -> LockPrivacy {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hide" => LockPrivacy::Hide,
        "hide-content" | "hidecontent" => LockPrivacy::HideContent,
        _ => LockPrivacy::Show,
    }
}

impl DaemonSettings {
    pub fn from_config(cfg: &Config) -> Self {
        let limit = cfg.get_int("Notifications", "Limit", 4).max(0) as usize;
        let coalesce_threshold = cfg
            .get_int("Notifications", "CoalesceThreshold", 3)
            .max(0) as usize;
        let history_length = cfg.get_int("Notifications", "HistoryLength", 200).max(1) as usize;
        let snooze_minutes = cfg.get_int("Notifications", "SnoozeMinutes", 10).clamp(0, i32::MAX as i64) as i32;
        let sound_enabled = cfg.get_bool("Sounds", "Enabled", true);
        let mut sounds = SoundSettings::default();
        sounds.notifications_enabled = sound_enabled;
        sounds.osd_enabled = cfg.get_bool("Sounds", "Osd", false);
        sounds.osd_sound = cfg.get("Sounds", "OsdSound").unwrap_or_default().trim().to_string();
        Self {
            limit,
            indicate_hidden: cfg.get_bool("Notifications", "IndicateHidden", true),
            idle_threshold_ms: cfg.get_int("Notifications", "IdleThresholdMs", 120_000),
            coalesce_threshold,
            coalesce_window_ms: cfg.get_int("Notifications", "CoalesceWindowMs", 20_000),
            do_not_disturb: cfg.get_bool("Notifications", "DoNotDisturb", false),
            timeout_low_ms: cfg.get_int("Notifications", "TimeoutLow", 4_000),
            timeout_normal_ms: cfg.get_int("Notifications", "Timeout", 6_000),
            timeout_critical_ms: cfg.get_int("Notifications", "TimeoutCritical", 0),
            hover_pause: cfg.get_bool("Notifications", "HoverPause", true),
            exit_ms: 0,
            lock_privacy_default: lock_policy(
                &cfg.get("Notifications", "LockscreenPrivacy").unwrap_or_default(),
            ),
            snooze_minutes,
            quiet_while_busy: cfg.get_bool("Notifications", "QuietWhileBusy", false),
            job_progress: cfg.get_bool("Notifications", "JobProgress", true),
            app_progress: cfg.get_bool("Notifications", "AppProgress", true),
            portal: cfg.get_bool("Notifications", "Portal", true),
            language: cfg
                .get("Notifications", "Language")
                .unwrap_or_else(|| "system".to_string()),
            focus: cfg.get("Notifications", "Focus").unwrap_or_default(),
            history_length,
            history_auto_collapse_over: cfg
                .get_int("Notifications", "AutoCollapseOver", 3)
                .clamp(0, i32::MAX as i64) as i32,
            // PRD-glassosd E8 and the core default: history opens at the
            // bottom (newest entry last) unless NewestFirst is enabled.
            history_newest_first: cfg.get_bool("Notifications", "NewestFirst", false),
            sounds,
        }
    }

    pub fn language(&self) -> Language {
        Language::from_config_value(Some(&self.language))
    }

    pub fn lang(&self) -> notihub_core::i18n::Lang {
        self.language().resolve()
    }
}

/// Default paths under the current XDG environment (or test overrides).
#[derive(Debug, Clone)]
pub struct DataPaths {
    pub history: PathBuf,
    pub snooze: PathBuf,
    pub legacy_state: PathBuf,
    pub log: PathBuf,
}

impl DataPaths {
    pub fn resolve(cfg: &DaemonConfig) -> Self {
        Self {
            history: cfg.history_path.clone().unwrap_or_else(paths::history_file),
            snooze: cfg.snooze_path.clone().unwrap_or_else(paths::snooze_file),
            legacy_state: cfg.legacy_state_path.clone().unwrap_or_else(|| {
                paths::notihub_config_dir().join("legacy-hints.json")
            }),
            log: cfg.log_path.clone().unwrap_or_else(paths::log_file),
        }
    }
}
