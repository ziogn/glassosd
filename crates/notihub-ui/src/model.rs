// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Plain data mirroring the daemon UI contract (`crates/notihub-daemon/src/ui.rs`)
//! plus the command vocabulary the interface emits. The UI crate deliberately
//! does not depend on the daemon crate.

use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiAction {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiNotification {
    pub id: u32,
    pub app_name: String,
    pub desktop_entry: String,
    pub app_icon: String,
    pub icon_source: String,
    pub summary: String,
    pub body: String,
    pub raw_summary: String,
    pub raw_body: String,
    pub urgency: i32,
    pub category: String,
    pub stack_tag: String,
    pub group_key: String,
    pub group_count: u32,
    pub progress_value: i32,
    pub timeout_ms: i64,
    pub transient: bool,
    pub closing: bool,
    pub inline_reply: bool,
    pub reply_placeholder: String,
    pub reply_submit_text: String,
    pub actions: Vec<UiAction>,
    pub has_default_action: bool,
    pub has_image: bool,
    pub received_ms: i64,
    pub displayed_at_ms: Option<i64>,
    pub when: String,
    pub lock_privacy: String,
}

impl Default for UiNotification {
    fn default() -> Self {
        Self {
            id: 0, app_name: String::new(), desktop_entry: String::new(), app_icon: String::new(),
            icon_source: String::new(), summary: String::new(), body: String::new(),
            raw_summary: String::new(), raw_body: String::new(), urgency: 0, category: String::new(),
            stack_tag: String::new(), group_key: String::new(), group_count: 0, progress_value: -1,
            timeout_ms: 0, transient: false, closing: false, inline_reply: false,
            reply_placeholder: String::new(), reply_submit_text: String::new(), actions: Vec::new(),
            has_default_action: false, has_image: false, received_ms: 0, displayed_at_ms: None,
            when: String::new(), lock_privacy: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiHistoryRow {
    pub index: usize,
    pub header: bool,
    pub group_key: String,
    pub app_name: String,
    pub icon_source: String,
    pub summary: String,
    pub body: String,
    pub count: i32,
    pub collapsed: bool,
    pub id: Option<u32>,
    pub urgency: i32,
    pub repeat_count: i32,
    pub when: String,
    pub has_image: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiHistory {
    pub open: bool,
    pub unread: usize,
    pub total: usize,
    pub search: String,
    pub applied_search: String,
    pub match_count: usize,
    pub group_filter: String,
    pub group_filter_label: String,
    pub app_settings_visible: bool,
    pub newest_first: bool,
    pub row_count: usize,
    pub rows: Vec<UiHistoryRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiConfigState {
    pub revision: u64,
    pub user_path: String,
    pub system_path: String,
    pub writable: bool,
    pub language: String,
    pub values: BTreeMap<String, BTreeMap<String, String>>,
    pub user_values: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyHint {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnoozed {
    pub index: usize,
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub wake_at: String,
    pub wake_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiJob {
    pub path: String,
    pub app_id: String,
    pub summary: String,
    pub body: String,
    pub percent: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiOsd {
    pub seq: u64,
    pub kind: String,
    pub icon: String,
    pub text: String,
    pub value: i32,
    pub max: i32,
    pub percent: Option<i32>,
    /// Lock-key OSD state: `Some(true)` = On, `Some(false)` = Off.
    #[serde(default)]
    pub lock_on: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UISnapshot {
    pub revision: u64,
    pub version: String,
    pub ready: bool,
    pub notifications: Vec<UiNotification>,
    pub waiting_count: usize,
    pub hidden_count: usize,
    pub do_not_disturb: bool,
    pub inhibited: bool,
    pub screen_locked: bool,
    pub busy_quiet: bool,
    pub quiet: bool,
    pub user_idle: bool,
    pub hover_pause: bool,
    pub history: UiHistory,
    pub config: UiConfigState,
    pub legacy_hints: Vec<LegacyHint>,
    pub snoozed_count: usize,
    pub snoozed: Vec<UiSnoozed>,
    pub jobs: Vec<UiJob>,
    pub osd: Option<UiOsd>,
}

// ---------------------------------------------------------------------------
// Control-centre extension data (not part of the daemon snapshot).
// The daemon may leave `Backend::extras` at its default; widgets then render
// disabled placeholders or fall back to [Button <name>] config groups.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MprisState {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// playing | paused | stopped
    pub playback: String,
    pub art_url: String,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LevelState {
    pub value: i32,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelKind {
    Volume,
    Microphone,
    Brightness,
    Backlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ControlButton {
    pub id: String,
    pub icon: String,
    pub label: String,
    pub tooltip: String,
    pub toggle: bool,
    pub active: bool,
    pub span: u8,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlExtras {
    pub title: String,
    pub mpris: Option<MprisState>,
    pub volume: Option<LevelState>,
    pub microphone: Option<LevelState>,
    pub brightness: Option<LevelState>,
    pub backlight: Option<LevelState>,
    pub buttons: Vec<ControlButton>,
    /// 0 means the default of five per row.
    pub buttons_per_row: u8,
    /// Optional configuration error surfaced by the backend (save failures).
    pub config_error: Option<String>,
}

impl Default for ControlExtras {
    fn default() -> Self {
        Self {
            title: String::new(), mpris: None, volume: None, microphone: None, brightness: None,
            backlight: None, buttons: Vec::new(), buttons_per_row: 0, config_error: None,
        }
    }
}

/// Every user action the interface can emit. Implementations map these to
/// daemon operations; unknown/future variants should be ignored gracefully.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Dismiss(u32),
    DismissAll,
    InvokeAction { id: u32, key: String },
    DefaultAction(u32),
    Reply { id: u32, text: String },
    SetDnd(bool),
    SetHovered { id: u32, hovered: bool },
    SetPanelHovered(bool),
    ToggleHistory,
    OpenHistory,
    CloseHistory,
    SetHistoryOpen(bool),
    HistorySearch(String),
    HistoryClear,
    HistoryRemove(usize),
    HistoryActivate(usize),
    HistoryGroup(String),
    HistoryClearGroup(String),
    HistoryToggleGroup(String),
    ShowAllHistory,
    Snooze(u32),
    SnoozeWithMinutes { id: u32, minutes: i64 },
    CancelSnooze(usize),
    ReloadConfig,
    EditConfig { section: String, key: String, value: String },
    DeleteConfigKey { section: String, key: String },
    DismissLegacyHint(String),
    ClearOsd,
    SetVolume(i32),
    SetMic(i32),
    SetBrightness(i32),
    SetBacklight(i32),
    SetMuted { kind: LevelKind, muted: bool },
    Media(MediaAction),
    ActivateButton(String),
    ControlCall { method: String, args: Vec<String> },
    TestNotification,
    RestartDaemon,
    /// Edit one of the six component style fields of the selected custom theme
    /// file (`notihub_core::theme::ThemeConfig::set_style_value`).
    SetThemeStyle { key: String, value: String },
    /// Edit the font configuration (`notihub_core::font::FontConfig`).
    /// `field` is one of `shared`, `main`, `size`, `weight`, `spacing`;
    /// `role` is `title` or `body` (ignored for `shared`).
    SetFont { region: String, role: String, field: String, value: String },
    /// Append a fallback family to the region/role font list.
    AddFontFallback { region: String, role: String, family: String },
    /// Remove the fallback at `index` from the region/role font list.
    RemoveFontFallback { region: String, role: String, index: i32 },
    /// Move the fallback at `from` to `to` in the region/role font list.
    MoveFontFallback { region: String, role: String, from: i32, to: i32 },
    /// Edit one per-application setting through `notihub_core::apps::AppSettings`.
    SetAppSetting { app: String, field: String, value: String },
}
