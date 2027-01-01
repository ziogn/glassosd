// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! UI-facing snapshot and event contract. Stage-2 GUI consumes these through
//! `DaemonHandle`; the types are plain serialisable data.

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
    /// Privacy-filtered summary (lock screen hide-content shows a placeholder).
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiHistoryRow {
    /// Index into the history rows for actions such as remove/activate.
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
    /// Merged configuration (section -> key -> value).
    pub values: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// User-file values only.
    pub user_values: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyHint {
    /// Stable id (`kind:path`); pass to `DaemonHandle::dismiss_legacy_hint`.
    pub id: String,
    /// `system-config` or `portal-routing`.
    pub kind: String,
    pub path: String,
    /// Localised message from core::migration::LegacyNotice.
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnoozed {
    /// Index in the snooze store; pass to `cancel_snooze`.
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

/// OSD request produced by org.notihub.Control OSD methods. Stage-2 UI draws
/// it and may call `DaemonHandle::clear_osd()` after the animation ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiOsd {
    pub seq: u64,
    /// volume | microphone | brightness | keyboard-brightness | text | progress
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UISnapshot {
    pub revision: u64,
    pub version: String,
    pub ready: bool,
    /// Displayed popup cards in render order (closing rows included while
    /// their exit animation deadline has not elapsed; `closing` is true).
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

/// Fine-grained change events for UIs that prefer events over diffing a
/// snapshot. A revision bump (`watch<u64>`) always accompanies these; events
/// may be dropped under lag, the snapshot never is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    SnapshotChanged { revision: u64 },
    NotificationClosed { id: u32, reason: u32 },
    ActionInvoked { id: u32, key: String },
    Replied { id: u32, text: String },
    ActivationToken { id: u32, token: String },
    SoundWanted { name: String },
    DoNotDisturbChanged { enabled: bool },
    InhibitedChanged { enabled: bool },
    HistoryChanged,
    LegacyHintsChanged,
    ConfigReloaded { revision: u64 },
    SnoozeChanged,
    JobsChanged,
    OsdChanged,
}
