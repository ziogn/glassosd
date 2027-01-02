// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Public daemon handle and UI snapshot contract, plus the shared mutation
//! pipeline used by the D-Bus interfaces, timers and watchers.

use std::collections::{BTreeMap, HashMap};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use notihub_core::history::{format_iso_datetime, HistoryEntry, HistoryImage};
use notihub_core::apps::AppSettings;
use notihub_core::i18n;
use notihub_core::model::ModelEvent;
use notihub_core::notifyconfig::{self, Kind as SettingKind, Value as SettingValue};
use notihub_core::notification::{
    CloseReason, ImageData, LockPrivacy, Notification, Urgency, PORTAL_MASK, SNOOZE_MASK,
};
use notihub_core::rules::{CommandPlan, RuleNotification};
use notihub_core::snooze::SnoozedNotification;
use notihub_core::sound::{OsdAction, VolumeOutcome};
use tokio::sync::{broadcast, watch};
use zbus::zvariant::{OwnedValue, Str as ZStr};

use crate::state::{now_ms, PortalEntry, Shared, State};
use crate::ui::{
    LegacyHint, UiAction, UiConfigState, UiEvent, UiHistory, UiHistoryRow, UiJob, UiNotification,
    UiOsd, UiSnoozed, UISnapshot,
};

const NOTIF_PATH: &str = "/org/freedesktop/Notifications";
const NOTIF_IFACE: &str = "org.freedesktop.Notifications";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.impl.portal.Notification";
const OSD_DWELL_MS: i64 = 1800;

/// A signal (or portal activation) produced while draining model events.
#[derive(Debug, Clone)]
pub enum OutSignal {
    NotificationClosed { id: u32, reason: u32 },
    ActionInvoked { id: u32, key: String },
    NotificationReplied { id: u32, text: String },
    ActivationToken { id: u32, token: String },
    Inhibited { enabled: bool },
    PortalAction {
        app_id: String,
        portal_id: String,
        name: String,
        target: Option<OwnedValue>,
        response: String,
        token: Option<String>,
    },
}

fn local_now() -> chrono::DateTime<chrono::FixedOffset> {
    chrono::Local::now().fixed_offset()
}

fn account_from_signal() -> bool {
    true
}

fn setting_text(v: &SettingValue) -> String {
    match v {
        SettingValue::Bool(b) => {
            if *b {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        SettingValue::Int(i) => i.to_string(),
        SettingValue::UInt(u) => u.to_string(),
        SettingValue::Float(f) => f.to_string(),
        SettingValue::String(s) => s.clone(),
        SettingValue::Null => String::new(),
    }
}

fn parse_setting_value(key: &str, raw: &str) -> Result<SettingValue, String> {
    let Some(spec) = notifyconfig::spec_for(key) else {
        // Keys outside the notifications schema (theme, fonts, rules, ...)
        // are owned by other layers; pass through the raw text.
        return Ok(SettingValue::String(raw.to_string()));
    };
    let value = match spec.kind {
        SettingKind::Bool => {
            let lowered = raw.trim().to_ascii_lowercase();
            let b = match lowered.as_str() {
                "true" | "1" | "yes" | "on" => true,
                "false" | "0" | "no" | "off" | "" => false,
                _ => return Err(format!("Invalid boolean for {key}: {raw}")),
            };
            SettingValue::Bool(b)
        }
        SettingKind::Int => {
            let n: i64 = raw
                .trim()
                .parse()
                .map_err(|_| format!("Invalid integer for {key}: {raw}"))?;
            SettingValue::Int(n)
        }
        SettingKind::Enum(_) => SettingValue::String(raw.to_string()),
    };
    notifyconfig::normalise_value(key, value)
}

fn build_config_state(st: &State) -> UiConfigState {
    let cfg = &st.config;
    let mut values: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for group in cfg.groups() {
        let mut map = BTreeMap::new();
        for key in cfg.keys(&group) {
            if let Some(v) = cfg.get(&group, &key) {
                map.insert(key, v);
            }
        }
        if !map.is_empty() {
            values.insert(group, map);
        }
    }
    for spec in notifyconfig::specs() {
        let group = values.entry(spec.group.to_string()).or_default();
        if !group.contains_key(spec.key) {
            if let Some(v) = notifyconfig::default_value_for(spec.key) {
                group.insert(spec.key.to_string(), setting_text(&v));
            }
        }
    }
    values
        .entry("Notifications".to_string())
        .or_default()
        .entry("DoNotDisturb".to_string())
        .or_insert_with(|| st.model.do_not_disturb().to_string());
    // Effective startup-only module switches: the UI adapter reads these to
    // decide whether to show the notification UI / tray / OSD / lock-key
    // watcher, even when the keys are absent from notihubrc.
    {
        let modules = st.modules;
        let group = values.entry("Modules".to_string()).or_default();
        group.insert("Notifications".to_string(), modules.notifications.to_string());
        group.insert(
            "NotificationCentre".to_string(),
            modules.notification_centre.to_string(),
        );
        group.insert("Osd".to_string(), modules.osd.to_string());
        group.insert("LockKeys".to_string(), modules.lock_keys.to_string());
        values
            .entry("Notifications".to_string())
            .or_default()
            .insert("Enabled".to_string(), modules.notifications_enabled.to_string());
    }

    let mut user_values: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for group in cfg.groups() {
        for key in cfg.keys(&group) {
            if let Some(v) = cfg.get_user(&group, &key) {
                user_values.entry(group.clone()).or_default().insert(key, v);
            }
        }
    }
    UiConfigState {
        revision: st.config_revision,
        user_path: cfg.user_path().map(notihub_core::config::display_path).unwrap_or_default(),
        system_path: cfg
            .system_path()
            .map(notihub_core::config::display_path)
            .unwrap_or_default(),
        writable: cfg.is_writable(),
        language: st.settings.language.clone(),
        values,
        user_values,
    }
}

fn build_history(st: &State) -> UiHistory {
    let h = &st.history;
    let rows: Vec<UiHistoryRow> = h
        .rows()
        .iter()
        .enumerate()
        .map(|(index, row)| UiHistoryRow {
            index,
            header: row.header,
            group_key: row.group_key.clone(),
            app_name: row.display_app_name().to_string(),
            icon_source: row.icon_source().unwrap_or_default(),
            summary: row.summary().unwrap_or_default().to_string(),
            body: row.body().unwrap_or_default().to_string(),
            count: row.count,
            collapsed: row.collapsed,
            id: row.id(),
            urgency: row.urgency().unwrap_or(1),
            repeat_count: row.repeat_count().unwrap_or(1),
            when: row.when().unwrap_or_default(),
            has_image: row
                .entry
                .as_ref()
                .and_then(|e| e.image.as_ref())
                .is_some_and(|i| i.is_valid()),
        })
        .collect();
    UiHistory {
        open: h.panel_open(),
        unread: h.unread(),
        total: h.total(),
        search: h.search().to_string(),
        applied_search: h.applied_search().to_string(),
        match_count: h.match_count(),
        group_filter: h.group_filter().to_string(),
        group_filter_label: h.group_filter_label().to_string(),
        app_settings_visible: h.app_settings_visible(),
        newest_first: h.newest_first(),
        row_count: rows.len(),
        rows,
    }
}

/// Build the complete UI snapshot from locked state.
pub fn build_snapshot(st: &State, revision: u64, ready: bool) -> UISnapshot {
    let now = now_ms();
    let locked = st.model.screen_locked();
    let notifications: Vec<UiNotification> = st
        .model
        .displayed()
        .iter()
        .filter_map(|n| {
            // #6: a Hide row that is fading out while the screen is locked
            // must disappear from the snapshot immediately instead of
            // exposing its content during the closing animation.
            let privacy = st.model.effective_lock_privacy(n);
            if n.closing && locked && privacy == LockPrivacy::Hide {
                return None;
            }
            let redact_raw = n.closing && locked && privacy == LockPrivacy::HideContent;
            let raw_summary = if redact_raw {
                st.model.visible_summary(n)
            } else {
                n.summary.clone()
            };
            let raw_body = if redact_raw {
                st.model.visible_body(n)
            } else {
                n.body.clone()
            };
            Some(UiNotification {
            id: n.id,
            app_name: n.app_name.clone(),
            desktop_entry: n.desktop_entry.clone(),
            app_icon: n.app_icon.clone(),
            icon_source: st.model.icon_source(n),
            summary: st.model.visible_summary(n),
            body: st.model.visible_body(n),
            raw_summary,
            raw_body,
            urgency: n.urgency.as_i32(),
            category: n.category.clone(),
            stack_tag: n.stack_tag.clone(),
            group_key: n.group_key().to_string(),
            group_count: n.group_count,
            progress_value: n.progress_value,
            timeout_ms: i64::from(n.timeout_ms),
            transient: n.transient_hint,
            closing: n.closing,
            inline_reply: n.inline_reply,
            reply_placeholder: st.model.reply_placeholder(n),
            reply_submit_text: st.model.reply_submit_text(n),
            actions: st
                .model
                .action_buttons(n)
                .into_iter()
                .map(|(key, label)| UiAction { key, label })
                .collect(),
            has_default_action: st.model.has_default_action(n),
            has_image: n.image.is_valid(),
            received_ms: n.received,
            displayed_at_ms: n.displayed_at,
            when: st.model.when_label(n, now),
            lock_privacy: n.lock_privacy.as_str().to_string(),
            })
        })
        .collect();
    let snoozed: Vec<UiSnoozed> = st
        .snooze
        .items()
        .iter()
        .enumerate()
        .map(|(index, item)| UiSnoozed {
            index,
            id: item.notification.id,
            app_name: item.notification.app_name.clone(),
            summary: item.notification.summary.clone(),
            wake_at: format_iso_datetime(&item.wake_at),
            wake_at_ms: item.wake_at.timestamp_millis(),
        })
        .collect();
    UISnapshot {
        revision,
        version: notihub_core::VERSION.to_string(),
        ready,
        notifications,
        waiting_count: st.model.waiting().len(),
        hidden_count: st.model.hidden_count(),
        do_not_disturb: st.model.do_not_disturb(),
        inhibited: st.model.inhibited(),
        screen_locked: st.model.screen_locked(),
        busy_quiet: st.model.busy_quiet(),
        quiet: st.model.quiet(),
        user_idle: st.model.user_idle(),
        hover_pause: st.settings.hover_pause,
        history: build_history(st),
        config: build_config_state(st),
        legacy_hints: st.hints(),
        snoozed_count: snoozed.len(),
        snoozed,
        jobs: st.jobs.values().cloned().collect(),
        osd: st.osd_view(),
    }
}

fn history_image_from(img: &ImageData) -> Option<HistoryImage> {
    if !img.is_valid() {
        return None;
    }
    Some(HistoryImage {
        width: img.width,
        height: img.height,
        rowstride: img.rowstride,
        has_alpha: img.has_alpha,
        bits_per_sample: img.bits_per_sample,
        channels: img.channels,
        data: img.data.clone(),
    })
}

fn image_from_history(img: &HistoryImage) -> ImageData {
    ImageData {
        width: img.width,
        height: img.height,
        rowstride: img.rowstride,
        has_alpha: img.has_alpha,
        bits_per_sample: img.bits_per_sample,
        channels: img.channels,
        data: img.data.clone(),
    }
}

/// Convert a live notification to the persisted snooze representation.
pub fn snoozed_from_notification(n: &Notification) -> SnoozedNotification {
    SnoozedNotification {
        id: n.id,
        app_name: n.app_name.clone(),
        desktop_entry: n.desktop_entry.clone(),
        app_icon: n.app_icon.clone(),
        summary: n.summary.clone(),
        body: n.body.clone(),
        category: n.category.clone(),
        stack_tag: n.stack_tag.clone(),
        urgency: n.urgency.as_i32(),
        timeout_ms: n.timeout_ms.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        actions: n.actions.clone(),
        image: history_image_from(&n.image),
    }
}

/// Convert a snoozed notification back into a fresh notification (id 0 -> minted).
pub fn notification_from_snoozed(s: &SnoozedNotification) -> Notification {
    let mut n = Notification::new(s.app_name.clone(), s.summary.clone());
    n.id = 0;
    n.desktop_entry = s.desktop_entry.clone();
    n.app_icon = s.app_icon.clone();
    n.body = s.body.clone();
    n.category = s.category.clone();
    n.stack_tag = s.stack_tag.clone();
    n.urgency = Urgency::from_i32(s.urgency);
    n.timeout_ms = i64::from(s.timeout_ms);
    n.actions = s.actions.clone();
    n.image = s.image.as_ref().map(image_from_history).unwrap_or_default();
    n
}

/// Build a history entry from a notification that just arrived.
pub fn history_entry_from_notification(n: &Notification) -> HistoryEntry {
    let mut e = HistoryEntry {
        id: n.id,
        app_name: n.app_name.clone(),
        desktop_entry: n.desktop_entry.clone(),
        app_icon: n.app_icon.clone(),
        summary: n.summary.clone(),
        body: n.body.clone(),
        urgency: n.urgency.as_i32(),
        received: None,
        repeat_count: 1,
        image: history_image_from(&n.image),
        history_ignore: n.history_ignore,
    };
    e.set_received_utc(chrono::Utc::now());
    e
}

fn rule_notification_from(n: &Notification) -> RuleNotification {
    RuleNotification {
        id: n.id,
        app_name: n.app_name.clone(),
        summary: n.summary.clone(),
        body: n.body.clone(),
        category: n.category.clone(),
        desktop_entry: n.desktop_entry.clone(),
        urgency: n.urgency.as_i32().clamp(0, 2) as u8,
        stack_tag: n.stack_tag.clone(),
        timeout_ms: i64::from(n.timeout_ms),
        skip_display: n.skip_display,
        history_ignore: n.history_ignore,
        always_collapsed: false,
        repeat_window_sec: i64::from(n.repeat_window_sec),
        sound: n.sound.clone(),
        run: n.run.clone(),
        snooze_minutes: i64::from(n.snooze_minutes),
    }
}

fn apply_rule_result(n: &mut Notification, r: &RuleNotification) {
    n.app_name = r.app_name.clone();
    n.summary = r.summary.clone();
    n.body = r.body.clone();
    n.category = r.category.clone();
    n.desktop_entry = r.desktop_entry.clone();
    n.urgency = Urgency::from_i32(i32::from(r.urgency));
    n.stack_tag = r.stack_tag.clone();
    n.timeout_ms = r.timeout_ms;
    n.skip_display = r.skip_display;
    n.history_ignore = r.history_ignore;
    n.repeat_window_sec = r.repeat_window_sec.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    n.sound = r.sound.clone();
    n.run = r.run.clone();
    n.snooze_minutes = r.snooze_minutes.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
}

fn spawn_plan(plan: CommandPlan) {
    // Environment follows PRD REQ-03 / 7.3 item 19 exactly: only
    // GLASSOSD_APP becomes NOTIHUB_APP; SUMMARY, BODY, CATEGORY, URGENCY, ID
    // and DESKTOP_ENTRY keep their original names (core::rules owns the list).
    let program = plan.program.clone();
    match plan.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => log::warn!("rule command failed to start ({}): {e}", program),
    }
}

/// Resolve the desktop entry name/icon before taking the state lock (#5).
pub(crate) fn resolve_desktop_entry(n: &mut Notification) {
    if !n.app_name.is_empty() && !n.app_icon.is_empty() {
        return;
    }
    if let Some((name, icon)) = crate::wire::lookup_desktop_entry(&n.desktop_entry) {
        if n.app_name.is_empty() {
            n.app_name = name;
        }
        if n.app_icon.is_empty() {
            n.app_icon = icon;
        }
    }
}

fn spawn_detached(mut cmd: Command, what: &str) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => log::warn!("could not start {what}: {e}"),
    }
}

fn ensure_history_panel(st: &mut State, now: i64) {
    if !st.history.panel_open() {
        st.history.set_panel_open(true);
        st.model.hide_for_centre(now);
    }
}

fn refresh_inhibited_locked(st: &mut State, _out: &mut Vec<OutSignal>) {
    let on = !st.inhibitions.is_empty();
    if st.model.inhibited() != on {
        st.model.set_inhibited(on, now_ms());
    }
}

fn portal_invoke_locked(
    st: &mut State,
    id: u32,
    action: &str,
    response: &str,
    out: &mut Vec<OutSignal>,
) {
    let Some(entry) = st.portal.entries.get(&id).cloned() else {
        return;
    };
    let (name, target) = if action == "default" {
        (
            entry.default_action_name.clone(),
            entry.default_action_target.clone(),
        )
    } else {
        (
            entry
                .action_names
                .get(action)
                .cloned()
                .unwrap_or_else(|| action.to_string()),
            entry.targets.get(action).cloned(),
        )
    };
    if name.is_empty() {
        return;
    }
    let token = st.portal.tokens.remove(&id);
    out.push(OutSignal::PortalAction {
        app_id: entry.app_id,
        portal_id: entry.portal_id,
        name,
        target,
        response: response.to_string(),
        token,
    });
}

impl Shared {
    /// Run a state mutation, drain model events into signals/UI events and
    /// sounds, bump the revision and emit everything after releasing the lock.
    pub(crate) fn mutate<F>(&self, f: F)
    where
        F: FnOnce(&Self, &mut State, &mut Vec<OutSignal>, &mut Vec<String>),
    {
        let mut signals = Vec::new();
        let mut sounds = Vec::new();
        let mut commands = Vec::new();
        {
            let mut st = self.state.lock().unwrap();
            f(self, &mut st, &mut signals, &mut sounds);
            self.drain_events_locked(&mut st, &mut signals, &mut sounds);
            commands = std::mem::take(&mut st.pending_commands);
            let _ = self.bump(&mut st);
        }
        self.play_sounds(sounds);
        self.dispatch_signals(signals);
        for plan in commands {
            spawn_plan(plan);
        }
    }

    /// Commit a configuration snapshot that was edited or reloaded outside
    /// the state lock. The revision check rejects stale snapshots so a
    /// concurrent reload/write is never overwritten (#5).
    pub(crate) fn commit_reloaded_config(
        &self,
        config: notihub_core::config::Config,
        expected_revision: u64,
    ) -> bool {
        let mut signals = Vec::new();
        let mut sounds = Vec::new();
        let mut commands = Vec::new();
        let mut revision = 0;
        {
            let mut st = self.state.lock().unwrap();
            if st.config_revision != expected_revision {
                return false;
            }
            st.apply_loaded_config(config, now_ms());
            self.drain_events_locked(&mut st, &mut signals, &mut sounds);
            commands = std::mem::take(&mut st.pending_commands);
            revision = st.config_revision;
            let _ = self.bump(&mut st);
            self.send_event(UiEvent::ConfigReloaded { revision });
        }
        self.play_sounds(sounds);
        self.dispatch_signals(signals);
        for plan in commands {
            spawn_plan(plan);
        }
        true
    }

    /// Reload the config file outside the state lock and commit it if no
    /// other configuration change raced with the read (#5).
    pub(crate) fn reload_config_off_lock(&self) -> bool {
        let _serial = self.config_io.lock().unwrap();
        for _ in 0..4 {
            let (mut config, revision) = {
                let st = self.state.lock().unwrap();
                (st.config.clone(), st.config_revision)
            };
            config.reload();
            if self.commit_reloaded_config(config, revision) {
                return true;
            }
        }
        log::warn!("notihub: configuration changed concurrently while reloading; retry later");
        false
    }

    /// Edit the user configuration outside the state lock, then apply the
    /// result under a fresh lock only if the revision is unchanged (#5).
    pub(crate) fn edit_config_off_lock<F>(&self, edit: F) -> Result<(), String>
    where
        F: Fn(&mut notihub_core::config::Config) -> Result<(), String>,
    {
        let _serial = self.config_io.lock().unwrap();
        for _ in 0..4 {
            let (mut config, revision) = {
                let st = self.state.lock().unwrap();
                (st.config.clone(), st.config_revision)
            };
            edit(&mut config)?;
            if self.commit_reloaded_config(config, revision) {
                return Ok(());
            }
        }
        Err("configuration changed concurrently; try again".to_string())
    }

    pub(crate) fn drain_events_locked(
        &self,
        st: &mut State,
        out: &mut Vec<OutSignal>,
        sounds: &mut Vec<String>,
    ) {
        let now = now_ms();
        let events = st.model.take_events();
        // Snooze requests whose persistence failed are restored after the
        // event loop; the model's companion Closed event is suppressed so the
        // card stays open and the sender/UI sees no false success. Restoring
        // revives the still-closing row in place (or re-queues it) without
        // creating a duplicate card or emitting another Closed/SoundWanted.
        let mut failed_snoozes: Vec<Notification> = Vec::new();
        for ev in events {
            match ev {
                ModelEvent::Closed { id, reason } => {
                    if failed_snoozes.iter().any(|n| n.id == id) {
                        continue;
                    }
                    st.record_closed(id, reason);
                    if notihub_core::notification::is_portal_id(id) {
                        st.portal.forget(id);
                    } else {
                        out.push(OutSignal::NotificationClosed {
                            id,
                            reason: reason.as_u32(),
                        });
                    }
                    self.send_event(UiEvent::NotificationClosed {
                        id,
                        reason: reason.as_u32(),
                    });
                }
                ModelEvent::ActionInvoked { id, key } => {
                    if notihub_core::notification::is_portal_id(id) {
                        portal_invoke_locked(st, id, &key, "", out);
                    } else {
                        out.push(OutSignal::ActionInvoked {
                            id,
                            key: key.clone(),
                        });
                        self.send_event(UiEvent::ActionInvoked { id, key });
                    }
                }
                ModelEvent::Replied { id, text } => {
                    if notihub_core::notification::is_portal_id(id) {
                        if let Some(entry) = st.portal.entries.get(&id) {
                            let reply_action = entry.reply_action.clone();
                            if !reply_action.is_empty() {
                                portal_invoke_locked(st, id, &reply_action, &text, out);
                            }
                        }
                    } else {
                        out.push(OutSignal::NotificationReplied {
                            id,
                            text: text.clone(),
                        });
                        self.send_event(UiEvent::Replied { id, text });
                    }
                }
                ModelEvent::ActivationToken { id, token } => {
                    if notihub_core::notification::is_portal_id(id) {
                        st.portal.tokens.insert(id, token.clone());
                    } else {
                        out.push(OutSignal::ActivationToken {
                            id,
                            token: token.clone(),
                        });
                    }
                    self.send_event(UiEvent::ActivationToken { id, token });
                }
                ModelEvent::SnoozeRequested { notification } => {
                    let minutes = if notification.snooze_minutes > 0 {
                        notification.snooze_minutes
                    } else {
                        st.settings.snooze_minutes
                    };
                    let sn = snoozed_from_notification(&notification);
                    match st.snooze.try_snooze_at(sn, minutes, local_now()) {
                        Ok(_) => self.send_event(UiEvent::SnoozeChanged),
                        Err(e) => {
                            log::warn!("notihub: could not persist snooze: {e}");
                            failed_snoozes.push(notification);
                        }
                    }
                }
                ModelEvent::SoundWanted { name } => {
                    if let Some(play) = st.sound.request_notification(&name, now) {
                        sounds.push(play);
                    }
                    self.send_event(UiEvent::SoundWanted { name });
                }
                ModelEvent::HiddenCountChanged { .. }
                | ModelEvent::LiveCountChanged { .. }
                | ModelEvent::DataChanged { .. }
                | ModelEvent::StackChanged { .. } => {}
                ModelEvent::DoNotDisturbChanged { enabled } => {
                    self.send_event(UiEvent::DoNotDisturbChanged { enabled });
                }
                ModelEvent::InhibitedChanged { enabled } => {
                    out.push(OutSignal::Inhibited { enabled });
                    self.send_event(UiEvent::InhibitedChanged { enabled });
                }
            }
        }
        for notification in failed_snoozes {
            st.model.restore_snoozed(notification, now);
        }
    }

    pub(crate) fn play_sounds(&self, sounds: Vec<String>) {
        for name in sounds {
            if name.is_empty() || name == "none" {
                continue;
            }
            if !self.cfg.enable_sound {
                continue;
            }
            let Some(file) = notihub_core::sound::resolve_sound_file(&name) else {
                log::debug!("no sound file named {name:?}");
                continue;
            };
            let tool = { self.players.lock().unwrap().resolve() };
            let Some(tool) = tool else {
                log::debug!("no sound player tool installed");
                continue;
            };
            let file_str = file.to_string_lossy().into_owned();
            let args = notihub_core::sound::player_args(&tool, &name, &file_str);
            std::thread::spawn(move || {
                match Command::new(&tool)
                    .args(&args)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                {
                    Ok(_) => {}
                    Err(e) => log::debug!("sound player {tool} failed: {e}"),
                }
            });
        }
    }

    pub(crate) fn dispatch_signals(&self, signals: Vec<OutSignal>) {
        if signals.is_empty() {
            return;
        }
        let Some(conn) = self.conn.get().cloned() else {
            return;
        };
        self.rt.spawn(async move {
            for sig in signals {
                if let Err(e) = emit_signal(&conn, sig).await {
                    log::warn!("failed to emit D-Bus signal: {e}");
                }
            }
        });
    }

    /// Build the notification, apply rules, persist snooze/history and insert
    /// into the model. Caller must allocate n.id beforehand (0 lets this
    /// function allocate a fresh id).
    pub(crate) fn deliver_locked(
        &self,
        st: &mut State,
        out: &mut Vec<OutSignal>,
        _sounds: &mut Vec<String>,
        n: &mut Notification,
    ) -> u32 {
        let now = now_ms();
        if n.id == 0 {
            n.id = st.alloc_id();
        }
        let mut rn = rule_notification_from(n);
        st.rules.apply(&mut rn);
        apply_rule_result(n, &rn);
        if !n.run.is_empty() {
            if let Some(plan) = CommandPlan::from_run(&n.run, &rn) {
                // Spawn after the state lock is released (#5).
                st.pending_commands.push(plan);
            }
        }
        if n.snooze_minutes > 0 {
            let minutes = n.snooze_minutes;
            let sn = snoozed_from_notification(n);
            if let Err(e) = st.snooze.try_snooze_at(sn, minutes, local_now()) {
                // Keep the existing card open and report the failure; the
                // notification was not actually snoozed.
                log::warn!("notihub: could not persist snooze for {}: {e}", n.id);
                return n.id;
            }
            // A snoozed notification replaces any live card with the same id:
            // close the old one so model/UI/protocol stay consistent (#9).
            if st.model.is_live(n.id) {
                st.model.close_id(n.id, CloseReason::Closed, now);
            }
            n.received = now;
            if !n.transient_hint {
                st.history.record(history_entry_from_notification(n));
            }
            self.send_event(UiEvent::SnoozeChanged);
            return n.id;
        }
        if n.summary.is_empty() && n.body.is_empty() {
            let existed = st.model.notification(n.id).is_some();
            if existed && st.model.is_live(n.id) {
                st.model.close_id(n.id, CloseReason::Closed, now);
            }
            if notihub_core::notification::is_portal_id(n.id) {
                st.portal.forget(n.id);
            } else if !existed {
                out.push(OutSignal::NotificationClosed {
                    id: n.id,
                    reason: CloseReason::Expired.as_u32(),
                });
            }
            return n.id;
        }
        n.received = now;
        if !n.transient_hint {
            st.history.record(history_entry_from_notification(n));
        }
        st.model.insert(n.clone(), now)
    }

    /// Deliver a notification originating from the Notify method, portal or
    /// test hook. n.id must already be chosen/replaced by the caller.
    pub(crate) fn deliver(self: &Arc<Self>, mut n: Notification) -> u32 {
        self.deliver_checked(n).0
    }

    /// Deliver a notification and report, under the same state lock, whether
    /// it ended up live in the model (#14).
    pub(crate) fn deliver_checked(self: &Arc<Self>, mut n: Notification) -> (u32, bool) {
        resolve_desktop_entry(&mut n);
        let mut id = 0;
        let mut live = false;
        self.mutate(|s, st, out, sounds| {
            id = s.deliver_locked(st, out, sounds, &mut n);
            live = id != 0 && st.model.is_live(id);
        });
        (id, live)
    }

    /// Advance every clock: notification timeouts/closing animations, history
    /// save/search debounce, snooze wake-ups, OSD dwell and volume sound burst.
    pub(crate) fn tick(&self) {
        let mut signals = Vec::new();
        let mut sounds = Vec::new();
        let mut changed = false;
        let mut save_job = None;
        let mut commands = Vec::new();
        {
            let mut st = self.state.lock().unwrap();
            let now = now_ms();
            let before: Vec<(u32, bool)> = st
                .model
                .displayed()
                .iter()
                .map(|n| (n.id, n.closing))
                .collect();
            let before_waiting = st.model.waiting().len();
            st.model.tick(now);
            let hist = st.history.tick_without_save(crate::daemon::TICK_MS);
            if hist.search_applied {
                changed = true;
                self.send_event(UiEvent::HistoryChanged);
            }
            // Serialize the pending history snapshot under the lock, write it
            // outside and commit the result after re-locking (#5/#17).
            save_job = st.history.take_pending_save();
            let now_local = local_now();
            if let Some(delay) = st.snooze.next_delay_ms(now_local) {
                if delay == 0 {
                    let due = st.snooze.wake_due(now_local);
                    if !due.is_empty() {
                        for sn in due {
                            let mut n = notification_from_snoozed(&sn);
                            self.deliver_locked(&mut st, &mut signals, &mut sounds, &mut n);
                        }
                        self.send_event(UiEvent::SnoozeChanged);
                        changed = true;
                    }
                }
            }
            if let Some(deadline) = st.osd_deadline_ms {
                if now >= deadline {
                    st.osd = None;
                    st.osd_deadline_ms = None;
                    self.send_event(UiEvent::OsdChanged);
                    changed = true;
                }
            }
            if let Some(deadline) = st.volume_sound_deadline_ms {
                if now >= deadline {
                    match st.sound.volume_timer_fired(now) {
                        VolumeOutcome::NotDue => {
                            st.volume_sound_deadline_ms = None;
                        }
                        VolumeOutcome::Wait { delay_ms } => {
                            st.volume_sound_deadline_ms = Some(now + delay_ms);
                        }
                        VolumeOutcome::Play { name } => {
                            st.sound.mark_osd_played(now);
                            sounds.push(name);
                            st.volume_sound_deadline_ms = None;
                        }
                    }
                }
            }
            let after: Vec<(u32, bool)> = st
                .model
                .displayed()
                .iter()
                .map(|n| (n.id, n.closing))
                .collect();
            if before != after
                || before_waiting != st.model.waiting().len()
                || !signals.is_empty()
                || !sounds.is_empty()
            {
                changed = true;
            }
            self.drain_events_locked(&mut st, &mut signals, &mut sounds);
            commands = std::mem::take(&mut st.pending_commands);
            if changed {
                let _ = self.bump(&mut st);
            }
        }
        if let Some(job) = save_job {
            let result = job.write();
            let mut st = self.state.lock().unwrap();
            let _ = st.history.finish_save(job, result);
            let _ = self.bump(&mut st);
            drop(st);
            self.send_event(UiEvent::HistoryChanged);
        }
        self.play_sounds(sounds);
        self.dispatch_signals(signals);
        for plan in commands {
            spawn_plan(plan);
        }
    }

    pub(crate) fn set_screen_locked_observed(&self, locked: bool) {
        self.mutate(|_s, st, _out, _snd| {
            if st.lock_state != Some(locked) {
                st.lock_state = Some(locked);
                st.model.set_screen_locked(locked, now_ms());
            }
        });
    }

    pub(crate) fn set_busy_observed(&self, busy: bool) {
        self.mutate(|_s, st, _out, _snd| {
            if st.busy_state != Some(busy) {
                st.busy_state = Some(busy);
                st.busy_observed = busy;
                let on = busy && st.settings.quiet_while_busy;
                st.model.set_busy_quiet(on, now_ms());
            }
        });
    }

    pub(crate) fn inhibit(&self, service: String, desktop_entry: String, reason: String) -> u32 {
        let mut cookie = 0;
        self.mutate(|_s, st, out, _snd| {
            let c = st.next_inhibit;
            st.next_inhibit = st.next_inhibit.wrapping_add(1).max(1);
            cookie = c;
            log::info!(
                "notifications inhibited by {} (cookie {c}, service {})",
                if desktop_entry.is_empty() { "unknown" } else { &desktop_entry },
                if service.is_empty() { "non-dbus" } else { &service }
            );
            st.inhibitions.push(crate::state::Inhibition {
                cookie: c,
                service,
                desktop_entry,
                reason,
            });
            refresh_inhibited_locked(st, out);
        });
        cookie
    }

    pub(crate) fn uninhibit(&self, cookie: u32, caller: Option<&str>) {
        self.mutate(|_s, st, out, _snd| {
            let Some(pos) = st.inhibitions.iter().position(|i| i.cookie == cookie) else {
                return;
            };
            if let Some(c) = caller {
                if !c.is_empty() && c != st.inhibitions[pos].service {
                    return;
                }
            }
            st.inhibitions.remove(pos);
            refresh_inhibited_locked(st, out);
        });
    }

    pub(crate) fn service_left_bus(&self, name: &str) {
        self.mutate(|_s, st, out, _snd| {
            let before = st.inhibitions.len();
            st.inhibitions.retain(|i| i.service != name);
            if before != st.inhibitions.len() {
                refresh_inhibited_locked(st, out);
            }
        });
    }

    /// Called when the NameOwnerChanged watcher cannot subscribe or its
    /// stream is lost (#13). We no longer know whether inhibited clients are
    /// still on the bus, so reset every inhibition and warn instead of
    /// keeping stale inhibits forever.
    pub(crate) fn watcher_lost(&self, reason: &str) {
        self.mutate(|_s, st, out, _snd| {
            let count = st.inhibitions.len();
            if count == 0 {
                log::warn!("NameOwnerChanged watcher lost ({reason}); no inhibitions to reset");
                return;
            }
            log::warn!(
                "NameOwnerChanged watcher lost ({reason}); resetting {count} stale notification inhibition(s)"
            );
            st.inhibitions.clear();
            refresh_inhibited_locked(st, out);
        });
    }

    /// Persistent DND toggle: updates the model and writes DoNotDisturb to
    /// the user config (best effort), showing the OSD like the C++ daemon.
    pub(crate) fn set_dnd_enabled(&self, enabled: bool) {
        self.mutate(|s, st, _out, sounds| {
            s.apply_dnd_locked(st, sounds, enabled);
        });
        self.persist_dnd_off_lock(enabled);
    }

    fn apply_dnd_locked(&self, st: &mut State, sounds: &mut Vec<String>, enabled: bool) {
        st.model.set_do_not_disturb(enabled);
        st.settings.do_not_disturb = enabled;
        let lang = st.settings.language();
        let text = if enabled {
            i18n::tr(lang, "Do Not Disturb On")
        } else {
            i18n::tr(lang, "Do Not Disturb Off")
        };
        let _ = self.show_osd_locked(st, sounds, "dnd", "dnd", &text, 0, 0, None);
    }

    /// Persist the DND flag outside the state lock and install the updated
    /// in-memory config only if no reload/write raced with it (#5).
    fn persist_dnd_off_lock(&self, enabled: bool) {
        let _serial = self.config_io.lock().unwrap();
        let value = if enabled { "true" } else { "false" };
        for _ in 0..4 {
            let (mut config, revision) = {
                let st = self.state.lock().unwrap();
                (st.config.clone(), st.config_revision)
            };
            if let Err(e) = config.write_key("Notifications", "DoNotDisturb", value) {
                log::warn!("could not persist DoNotDisturb: {e}");
                return;
            }
            let mut st = self.state.lock().unwrap();
            if st.config_revision == revision {
                st.config = config;
                return;
            }
        }
        log::warn!("could not persist DoNotDisturb: configuration changed concurrently");
    }

    fn show_osd_locked(
        &self,
        st: &mut State,
        sounds: &mut Vec<String>,
        kind: &str,
        icon: &str,
        text: &str,
        value: i32,
        max: i32,
        sound: Option<&str>,
    ) -> u64 {
        let now = now_ms();
        let max = if max > 0 { max } else { 100 };
        let value = value.clamp(0, max);
        let percent = if max > 0 {
            Some(((i64::from(value) * 100) / i64::from(max)) as i32)
        } else {
            None
        };
        st.osd_seq = st.osd_seq.saturating_add(1).max(1);
        let seq = st.osd_seq;
        st.osd = Some(UiOsd {
            seq,
            kind: kind.to_string(),
            icon: icon.to_string(),
            text: text.to_string(),
            value,
            max,
            percent,
            lock_on: None,
        });
        st.osd_deadline_ms = Some(now + OSD_DWELL_MS);
        self.send_event(UiEvent::OsdChanged);
        if let Some(name) = sound {
            match st.sound.on_osd_event(name, now) {
                OsdAction::Ignore => {}
                OsdAction::Play { name } => {
                    st.sound.mark_osd_played(now);
                    sounds.push(name);
                }
                OsdAction::ScheduleVolume { delay_ms } => {
                    st.volume_sound_deadline_ms = Some(now + delay_ms);
                }
            }
        }
        seq
    }

    fn hide_osd_locked(&self, st: &mut State) {
        if st.osd.is_some() || st.osd_deadline_ms.is_some() {
            st.osd = None;
            st.osd_deadline_ms = None;
            self.send_event(UiEvent::OsdChanged);
        }
    }

    pub(crate) fn osd_volume_changed(&self, percent: i32, max: i32) {
        self.mutate(|s, st, _out, sounds| {
            if percent <= 0 {
                let text = i18n::tr(st.settings.language(), "Audio Muted");
                s.show_osd_locked(st, sounds, "volume", "volume-muted", &text, 0, 100, None);
            } else {
                let icon = if percent <= 25 {
                    "volume-low"
                } else if percent <= 75 {
                    "volume-medium"
                } else {
                    "volume-high"
                };
                s.show_osd_locked(
                    st,
                    sounds,
                    "volume",
                    icon,
                    "",
                    percent,
                    if max > 0 { max } else { 100 },
                    Some("audio-volume-change"),
                );
            }
        });
    }

    pub(crate) fn osd_microphone_changed(&self, percent: i32) {
        self.mutate(|s, st, _out, sounds| {
            if percent <= 0 {
                let text = i18n::tr(st.settings.language(), "Microphone Muted");
                s.show_osd_locked(st, sounds, "microphone", "mic-muted", &text, 0, 100, None);
            } else {
                s.show_osd_locked(st, sounds, "microphone", "mic-on", "", percent, 100, None);
            }
        });
    }

    pub(crate) fn osd_progress_generic(&self, kind: &str, icon: &str, value: i32, max: i32) {
        let sound = if icon.contains("volume") || icon.contains("audio") {
            Some("audio-volume-change")
        } else {
            None
        };
        self.mutate(|s, st, _out, sounds| {
            s.show_osd_locked(st, sounds, kind, icon, "", value, max, sound);
        });
    }

    pub(crate) fn osd_text(&self, icon: &str, text: &str) {
        self.mutate(|s, st, _out, sounds| {
            s.show_osd_locked(st, sounds, "text", icon, text, 0, 0, None);
        });
    }

    pub(crate) fn control_dismiss_all(&self) -> i32 {
        let mut n = 0;
        self.mutate(|_s, st, _out, _snd| {
            n = st.model.dismiss_all(now_ms()) as i32;
        });
        n
    }

    pub(crate) fn control_toggle_history(&self) {
        self.mutate(|_s, st, _out, _snd| {
            let open = !st.history.panel_open();
            if open {
                ensure_history_panel(st, now_ms());
            } else {
                st.history.set_panel_open(false);
            }
        });
    }

    pub(crate) fn control_show_history(&self) {
        self.mutate(|_s, st, _out, _snd| {
            ensure_history_panel(st, now_ms());
        });
    }

    pub(crate) fn control_hide_history(&self) {
        self.mutate(|_s, st, _out, _snd| {
            st.history.set_panel_open(false);
        });
    }

    pub(crate) fn control_search(&self, text: &str) {
        self.mutate(|_s, st, _out, _snd| {
            st.history.set_search(text);
            st.history.set_search_immediate(text);
            ensure_history_panel(st, now_ms());
        });
    }

    pub(crate) fn control_toggle_dnd(&self) -> bool {
        let mut next = false;
        self.mutate(|s, st, _out, sounds| {
            next = !st.model.do_not_disturb();
            s.apply_dnd_locked(st, sounds, next);
        });
        self.persist_dnd_off_lock(next);
        next
    }

    pub(crate) fn hide_osd(&self) {
        self.mutate(|s, st, _out, _snd| s.hide_osd_locked(st));
    }

    pub(crate) fn control_reload(&self) {
        self.reload_config_off_lock();
    }
}

async fn emit_signal(conn: &zbus::Connection, sig: OutSignal) -> zbus::Result<()> {
    match sig {
        OutSignal::NotificationClosed { id, reason } => {
            conn.emit_signal(
                None::<&str>,
                NOTIF_PATH,
                NOTIF_IFACE,
                "NotificationClosed",
                &(id, reason),
            )
            .await
        }
        OutSignal::ActionInvoked { id, key } => {
            conn.emit_signal(
                None::<&str>,
                NOTIF_PATH,
                NOTIF_IFACE,
                "ActionInvoked",
                &(id, key),
            )
            .await
        }
        OutSignal::NotificationReplied { id, text } => {
            conn.emit_signal(
                None::<&str>,
                NOTIF_PATH,
                NOTIF_IFACE,
                "NotificationReplied",
                &(id, text),
            )
            .await
        }
        OutSignal::ActivationToken { id, token } => {
            conn.emit_signal(
                None::<&str>,
                NOTIF_PATH,
                NOTIF_IFACE,
                "ActivationToken",
                &(id, token),
            )
            .await
        }
        OutSignal::Inhibited { enabled } => {
            let mut changed: HashMap<String, OwnedValue> = HashMap::new();
            changed.insert("Inhibited".to_string(), OwnedValue::from(enabled));
            conn.emit_signal(
                None::<&str>,
                NOTIF_PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(NOTIF_IFACE, changed, Vec::<String>::new()),
            )
            .await
        }
        OutSignal::PortalAction {
            app_id,
            portal_id,
            name,
            target,
            response,
            token,
        } => {
            let mut platform: HashMap<String, OwnedValue> = HashMap::new();
            if let Some(t) = token {
                if !t.is_empty() {
                    platform.insert("activation-token".to_string(), OwnedValue::from(ZStr::from(t.as_str())));
                }
            }
            let platform_value = OwnedValue::from(platform);
            const APP_PREFIX: &str = "app.";
            if let Some(action) = name.strip_prefix(APP_PREFIX) {
                let path = format!(
                    "/{}",
                    app_id.replace('.', "/").replace('-', "_")
                );
                let mut params: Vec<OwnedValue> = Vec::new();
                if let Some(t) = target {
                    params.push(t);
                }
                if !response.is_empty() {
                    params.push(OwnedValue::from(ZStr::from(response.as_str())));
                }
                let body = (action.to_string(), params, platform_value);
                let msg = zbus::Message::method_call(app_id.as_str(), path.as_str())?
                    .interface("org.freedesktop.Application")?
                    .member("ActivateAction")?
                    .build(&body)?;
                conn.send(&msg).await.map(|_| ())
            } else {
                let mut params: Vec<OwnedValue> = Vec::new();
                if let Some(t) = target {
                    params.push(t);
                }
                params.push(platform_value);
                if !response.is_empty() {
                    params.push(OwnedValue::from(ZStr::from(response.as_str())));
                }
                conn.emit_signal(
                    None::<&str>,
                    PORTAL_PATH,
                    PORTAL_IFACE,
                    "ActionInvoked",
                    &(app_id, portal_id, name, params),
                )
                .await
            }
        }
    }
}

/// Clonable, thread-safe handle to the running daemon. All methods are
/// synchronous and safe to call from any thread (including the GUI thread);
/// async change notification uses tokio watch/broadcast receivers.
#[derive(Clone)]
pub struct DaemonHandle {
    shared: Arc<Shared>,
}

impl DaemonHandle {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }

    /// Current immutable snapshot of everything the UI renders.
    pub fn snapshot(&self) -> UISnapshot {
        self.shared.snapshot()
    }

    /// Revision watch: the value changes after every snapshot change.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.shared.revision_tx.subscribe()
    }

    /// Fine-grained events (may be dropped under lag; the revision + snapshot
    /// are authoritative).
    pub fn events(&self) -> broadcast::Receiver<UiEvent> {
        self.shared.events_tx.subscribe()
    }

    pub fn is_ready(&self) -> bool {
        self.shared.ready_flag.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Wait until the daemon has acquired its D-Bus names and is ready.
    pub async fn wait_ready(&self) {
        let mut rx = self.shared.ready_tx.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = rx.wait_for(|v| *v).await;
    }

    /// Convenience: wait for the next revision change.
    pub async fn changed(&self) {
        let mut rx = self.subscribe();
        let _ = rx.changed().await;
    }

    pub fn version(&self) -> &'static str {
        notihub_core::VERSION
    }

    /// Request daemon shutdown; the runtime loop exits shortly afterwards.
    pub fn shutdown(&self) {
        self.shared.shutdown();
    }

    /// True after shutdown has been requested, including from a SIGTERM/SIGINT
    /// watcher. The UI polls this to leave its event loop and let the owning
    /// process join the runtime thread (which flushes debounced history).
    pub fn is_shutdown_requested(&self) -> bool {
        self.shared.shutdown_flag.load(Ordering::SeqCst)
    }

    // ---- Notification card actions ------------------------------------

    /// Close (dismiss) a card, emitting NotificationClosed reason Dismissed.
    pub fn dismiss(&self, id: u32) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            hit = st.model.dismiss(id, now_ms());
        });
        hit
    }

    /// Close a card as "closed by user" (reason Closed=3).
    pub fn close(&self, id: u32) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            hit = st.model.close_id(id, CloseReason::Closed, now_ms());
        });
        hit
    }

    pub fn dismiss_all(&self) -> usize {
        let mut n = 0;
        self.shared.mutate(|_s, st, _o, _snd| {
            n = st.model.dismiss_all(now_ms());
        });
        n
    }

    pub fn invoke_action(&self, id: u32, key: &str) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            let before = st.model.is_live(id);
            st.model.invoke_action(id, key, now_ms());
            hit = before;
        });
        hit
    }

    /// Invoke the notification's default action, if it has one.
    pub fn default_action(&self, id: u32) -> bool {
        self.invoke_action(id, "default")
    }

    pub fn activate(&self, id: u32, key: &str, token: Option<&str>) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            let before = st.model.is_live(id);
            st.model.activate(id, key, token, now_ms());
            hit = before;
        });
        hit
    }

    pub fn reply(&self, id: u32, text: &str) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            let before = st.model.is_live(id);
            st.model.send_reply(id, text, now_ms());
            hit = before;
        });
        hit
    }

    pub fn send_reply(&self, id: u32, text: &str) -> bool {
        self.reply(id, text)
    }

    /// Snooze a live notification for minutes (None/<=0 uses configured
    /// SnoozeMinutes). Returns the wake time in unix ms, if the card existed.
    pub fn snooze(&self, id: u32, minutes: Option<i32>) -> Option<i64> {
        match self.try_snooze(id, minutes) {
            Ok(wake) => wake,
            Err(e) => {
                log::warn!("notihub: could not snooze notification {id}: {e}");
                None
            }
        }
    }

    /// Fallible variant of [`DaemonHandle::snooze`]: `Ok(None)` means the
    /// notification did not exist, `Err` means persisting the snooze failed
    /// and the notification was left untouched.
    pub fn try_snooze(&self, id: u32, minutes: Option<i32>) -> Result<Option<i64>, String> {
        let mut wake = None;
        let mut failure: Option<String> = None;
        self.shared.mutate(|_s, st, _o, _snd| {
            let Some(n) = st.model.notification(id).cloned() else {
                return;
            };
            let minutes = minutes
                .filter(|m| *m > 0)
                .unwrap_or_else(|| st.settings.snooze_minutes.max(1));
            let sn = snoozed_from_notification(&n);
            let when = match st.snooze.try_snooze_at(sn, minutes, local_now()) {
                Ok(when) => when,
                Err(e) => {
                    failure = Some(e.to_string());
                    return;
                }
            };
            wake = Some(when.timestamp_millis());
            st.model.dismiss(id, now_ms());
        });
        match failure {
            Some(e) => Err(e),
            None => Ok(wake),
        }
    }

    pub fn cancel_snooze(&self, index: usize) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            hit = st.snooze.remove(index).is_some();
        });
        hit
    }

    /// Hover a live notification (pauses its timeout when HoverPause is on).
    pub fn set_hovered(&self, id: Option<u32>) {
        let now = now_ms();
        self.shared.mutate(|_s, st, _o, _snd| {
            let old = st.hovered;
            if old == id {
                return;
            }
            if let Some(old) = old {
                st.model.set_hovered(old, false, now);
            }
            // Ignore ids that are no longer live (already closed/removed) so
            // a concurrent close cannot leave a stale hover behind (#30).
            let new = id.filter(|id| st.model.is_live(*id));
            if let Some(new) = new {
                st.model.set_hovered(new, true, now);
            }
            st.hovered = new;
        });
    }

    pub fn set_user_idle(&self, idle: bool) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.model.set_user_idle(idle, now_ms());
        });
    }

    // ---- DND / history -------------------------------------------------

    pub fn set_dnd(&self, on: bool) -> bool {
        self.shared.set_dnd_enabled(on);
        on
    }

    pub fn toggle_dnd(&self) -> bool {
        self.shared.control_toggle_dnd()
    }

    pub fn do_not_disturb(&self) -> bool {
        self.shared.state.lock().unwrap().model.do_not_disturb()
    }

    pub fn open_history(&self) {
        self.shared.control_show_history();
    }

    pub fn hide_history(&self) {
        self.shared.control_hide_history();
    }

    pub fn toggle_history(&self) {
        self.shared.control_toggle_history();
    }

    pub fn set_history_panel(&self, open: bool) {
        if open {
            self.open_history();
        } else {
            self.hide_history();
        }
    }

    pub fn set_panel_open(&self, open: bool) {
        self.set_history_panel(open);
    }

    pub fn history_search(&self, text: &str) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.set_search(text);
            st.history.set_search_immediate(text);
        });
    }

    pub fn history_clear_filter(&self) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.clear_filter();
        });
    }

    pub fn history_set_group_filter(&self, key: Option<&str>) {
        self.shared.mutate(|_s, st, _o, _snd| {
            match key {
                Some(k) if !k.is_empty() => st.history.set_group_filter(k),
                _ => st.history.clear_filter(),
            }
        });
    }

    pub fn history_show_group(&self, key: &str, with_settings: bool) {
        self.shared.mutate(|_s, st, _o, _snd| {
            ensure_history_panel(st, now_ms());
            st.history.show_group(key, with_settings);
        });
    }

    pub fn history_toggle_group(&self, key: &str) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.toggle_group(key);
        });
    }

    pub fn history_clear_group(&self, key: &str) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.clear_group(key);
        });
    }

    pub fn history_remove(&self, row: usize) -> bool {
        let mut hit = false;
        self.shared.mutate(|_s, st, _o, _snd| {
            hit = st.history.remove_at(row);
        });
        hit
    }

    pub fn history_clear(&self) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.clear_all();
        });
    }

    /// Mark the history read (opening the centre clears the unread counter).
    pub fn history_mark_read(&self) {
        self.shared.mutate(|_s, st, _o, _snd| {
            st.history.mark_read();
        });
    }

    /// Activate a history row: default action for a live notification,
    /// otherwise launch its desktop entry with gio launch.
    pub fn history_activate(&self, row: usize) -> bool {
        let mut activated = false;
        let mut launch_entry: Option<String> = None;
        self.shared.mutate(|_s, st, _o, _snd| {
            let Some(act) = st.history.activate_entry(row) else {
                return;
            };
            activated = true;
            if act.id != 0 && st.model.is_live(act.id) {
                st.model.invoke_action(act.id, "default", now_ms());
                return;
            }
            let Some(entry) = st
                .history
                .row(row)
                .and_then(|r| r.entry.as_ref())
                .map(|e| e.desktop_entry.clone())
                .filter(|e| !e.is_empty())
            else {
                log::info!("history item has no desktop entry to activate");
                return;
            };
            launch_entry = Some(entry);
        });
        // Desktop file lookup and gio fork happen outside the state lock (#5).
        if let Some(entry) = launch_entry {
            match find_desktop_file(&entry) {
                Some(path) => {
                    let mut cmd = Command::new("gio");
                    cmd.arg("launch").arg(&path);
                    spawn_detached(cmd, "gio launch");
                }
                None => log::info!("desktop entry {} not found", entry),
            }
        }
        activated
    }

    // ---- Icon/image provider accessors for the GUI ---------------------

    pub fn notification_image(&self, id: u32) -> Option<ImageData> {
        self.shared
            .state
            .lock()
            .unwrap()
            .model
            .image_for(id)
            .cloned()
    }

    pub fn history_image(&self, row: usize) -> Option<ImageData> {
        let st = self.shared.state.lock().unwrap();
        let entry = st.history.row(row)?.entry.as_ref()?;
        entry.image.as_ref().map(image_from_history)
    }

    // ---- Config --------------------------------------------------------

    /// Write one setting (validated through core::notifyconfig) and reload.
    pub fn set_config_value(&self, group: &str, key: &str, value: &str) -> Result<(), String> {
        if group.trim().is_empty() || key.trim().is_empty() {
            return Err("section and key must not be empty".to_string());
        }
        if group.contains('\n') || group.contains('\r') || key.contains('\n') || key.contains('\r') {
            return Err("section and key must not contain newlines".to_string());
        }
        let parsed = parse_setting_value(key, value)?;
        let text = setting_text(&parsed);
        self.shared.edit_config_off_lock(|config| {
            config.write_key(group, key, &text).map_err(|e| {
                log::warn!("config write failed for {group}/{key}: {e}");
                format!("{e}")
            })
        })
    }

    pub fn config_reload(&self) {
        self.shared.control_reload();
    }

    /// Delete a user configuration key, then reload the daemon settings.
    pub fn delete_config_key(&self, section: &str, key: &str) -> Result<(), String> {
        self.shared.edit_config_off_lock(|config| {
            config.delete_key(section, key).map_err(|e| format!("{e}"))
        })
    }

    /// Deliver the settings-page test notification.
    pub fn test_notification(&self) -> u32 {
        let (app_name, app_icon, summary, body, timeout_ms) = {
            let st = self.shared.state.lock().unwrap();
            let t = notifyconfig::TestNotification::localized(st.settings.language());
            (t.app_name, t.app_icon, t.summary, t.body, t.timeout_ms)
        };
        let mut n = Notification::new(app_name, summary);
        n.app_icon = app_icon;
        n.body = body;
        n.timeout_ms = i64::from(timeout_ms);
        self.shared.deliver(n)
    }

    /// Ask systemd to restart notihub.service (best effort, detached).
    pub fn config_restart(&self) -> bool {
        let mut cmd = Command::new(notifyconfig::RESTART_PROGRAM);
        cmd.args(notifyconfig::RESTART_ARGS);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                true
            }
            Err(e) => {
                log::warn!("could not invoke systemctl for restart: {e}");
                false
            }
        }
    }

    // ---- Legacy one-time hints ----------------------------------------

    pub fn dismiss_legacy_hint(&self, id: &str) -> bool {
        let mut ok = false;
        self.shared.mutate(|s, st, _o, _snd| {
            match st.legacy_state.dismiss(id) {
                Ok(()) => {
                    ok = true;
                    s.send_event(UiEvent::LegacyHintsChanged);
                }
                Err(e) => log::warn!("could not save legacy hint state: {e}"),
            }
        });
        ok
    }

    pub fn legacy_hints(&self) -> Vec<LegacyHint> {
        self.shared.state.lock().unwrap().hints()
    }

    // ---- OSD (stage-2 UI draws OsdState; external listeners feed this) --

    /// Feed an OSD event from an external source (KDE osdService adapter or
    /// lock-key listener). Writes State.osd, bumps and broadcasts
    /// UiEvent::OsdChanged; the 1800ms dwell timer hides it automatically.
    /// sound is an optional sound name (e.g. audio-volume-change, bell).
    /// Returns the new OSD sequence number.
    pub fn show_osd(
        &self,
        kind: &str,
        icon: &str,
        text: &str,
        value: i32,
        max: i32,
        sound: Option<&str>,
    ) -> u64 {
        let mut seq = 0;
        self.shared.mutate(|s, st, _o, sounds| {
            seq = s.show_osd_locked(st, sounds, kind, icon, text, value, max, sound);
        });
        seq
    }

    /// Hide the OSD immediately.
    pub fn clear_osd(&self) {
        self.shared.mutate(|s, st, _o, _snd| s.hide_osd_locked(st));
    }

    /// Show a lock-key OSD with its On/Off state (`kind` = lock-caps/lock-num/lock-fn).
    pub fn show_lock_osd(&self, kind: &str, icon: &str, text: &str, on: bool, sound: Option<&str>) -> u64 {
        let mut seq = 0;
        self.shared.mutate(|s, st, _o, sounds| {
            seq = s.show_osd_locked(st, sounds, kind, icon, text, 0, 0, sound);
            if let Some(osd) = st.osd.as_mut() {
                osd.lock_on = Some(on);
            }
        });
        seq
    }

    /// Write one per-application setting through the core app-settings API
    /// (coupled skip_display/history_ignore rules, urgency groups, validation).
    pub fn set_app_setting(&self, app: &str, field: &str, value: &str) -> Result<(), String> {
        let parsed = parse_setting_value(field, value)?;
        let parsed_for_edit = parsed.clone();
        self.shared.edit_config_off_lock(|config| {
            let mut settings = AppSettings::with_config(config.clone());
            if settings.set_app_value(app, field, parsed_for_edit.clone()) {
                *config = settings.config().clone();
                Ok(())
            } else {
                let message = settings.error();
                Err(if message.trim().is_empty() {
                    format!("Could not save {field} for {app}")
                } else {
                    message.to_string()
                })
            }
        })
    }

    pub fn hide_osd(&self) {
        self.clear_osd();
    }

    /// The current OSD, if visible.
    pub fn osd(&self) -> Option<UiOsd> {
        self.shared.state.lock().unwrap().osd_view()
    }

    /// System volume OSD shortcut (same as control VolumeChanged).
    pub fn volume_changed(&self, percent: i32, max: i32) {
        self.shared.osd_volume_changed(percent, max);
    }

    pub fn microphone_volume_changed(&self, percent: i32) {
        self.shared.osd_microphone_changed(percent);
    }

    pub fn brightness_changed(&self, percent: i32) {
        self.shared
            .osd_progress_generic("brightness", "brightness", percent, 100);
    }

    pub fn keyboard_brightness_changed(&self, percent: i32) {
        self.shared.osd_progress_generic(
            "keyboard-brightness",
            "keyboard-brightness",
            percent,
            100,
        );
    }

    pub fn show_text_osd(&self, icon: &str, text: &str) {
        self.shared.osd_text(icon, text);
    }

    pub fn show_progress_osd(&self, icon: &str, value: i32, max: i32) {
        self.shared
            .osd_progress_generic("progress", icon, value, max);
    }

    // ---- External progress sources (KJobViewer / Unity LauncherEntry) --

    /// Update or insert a progress job (called by job watchers and tests).
    pub fn update_job(&self, job: UiJob) {
        self.shared.mutate(|s, st, _o, _snd| {
            if st.jobs.get(&job.path) == Some(&job) {
                return;
            }
            st.jobs.insert(job.path.clone(), job);
            s.send_event(UiEvent::JobsChanged);
        });
    }

    /// Remove a progress job by its object path; no-op when absent.
    pub fn remove_job(&self, path: &str) {
        self.shared.mutate(|s, st, _o, _snd| {
            if st.jobs.remove(path).is_some() {
                s.send_event(UiEvent::JobsChanged);
            }
        });
    }

    pub fn jobs(&self) -> Vec<UiJob> {
        self.shared.state.lock().unwrap().jobs.values().cloned().collect()
    }
}

fn find_desktop_file(entry: &str) -> Option<std::path::PathBuf> {
    let base = entry.strip_suffix(".desktop").unwrap_or(entry);
    let id_file = format!("{base}.desktop");
    for dir in notihub_core::apps::desktop_dirs() {
        let direct = dir.join(&id_file);
        if direct.is_file() {
            return Some(direct);
        }
    }
    for dir in notihub_core::apps::desktop_dirs() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let suffix = format!("{base}.desktop");
        let mut found = None;
        for ent in read.flatten() {
            if let Some(name) = ent.file_name().to_str() {
                if name.ends_with(&suffix) {
                    found = Some(ent.path());
                    break;
                }
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

// Silence unused import warnings for types kept for the public contract.
const _: Option<LockPrivacy> = None;
const _: Option<PortalEntry> = None;
const _: fn() -> bool = account_from_signal;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::Instant;

    use notihub_core::sound::PlayerCache;

    use crate::portal_relay::RelayState;
    use crate::settings::DaemonConfig;
    use crate::state::PortalEntry;

    /// Minimal in-process Shared for unit tests that need the model and
    /// mutations without a session bus. The temp paths are unique per tag so
    /// parallel tests never share state.
    pub(crate) fn test_shared(tag: &str) -> Arc<Shared> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "notihub-unit-{}-{}-{}",
            std::process::id(),
            seq,
            tag
        ));
        let _ = std::fs::create_dir_all(&dir);
        let cfg = DaemonConfig {
            migrate: false,
            log_to_file: false,
            log_path: Some(dir.join("notihub.log")),
            bus_address: None,
            user_config_path: Some(dir.join("notihubrc")),
            system_config_path: Some(dir.join("system-notihubrc")),
            history_path: Some(dir.join("history.json")),
            snooze_path: Some(dir.join("snoozed.json")),
            legacy_state_path: Some(dir.join("legacy-hints.json")),
            legacy_notices: Some(Vec::new()),
            enable_watchers: false,
            enable_sound: false,
            watch_config_file: false,
        };
        let state = State::load(&cfg);
        let (revision_tx, _) = watch::channel(0u64);
        let (events_tx, _) = broadcast::channel(256);
        let (ready_tx, _) = watch::channel(false);
        Arc::new(Shared {
            state: Mutex::new(state),
            revision_tx,
            events_tx,
            ready_tx,
            rt: tokio::runtime::Handle::current(),
            cfg,
            conn: std::sync::OnceLock::new(),
            players: Mutex::new(PlayerCache::new()),
            portal_direct: true,
            relay: Mutex::new(RelayState::default()),
            relay_warned: AtomicBool::new(false),
            ready_flag: AtomicBool::new(false),
            started: Instant::now(),
            shutdown_flag: AtomicBool::new(false),
            loop_tasks: Mutex::new(Vec::new()),
            config_io: Mutex::new(()),
        })
    }

    // #9: replacing a live notification through the snooze or empty-text early
    // returns must still close the previous card so model/UI stay consistent.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn replace_with_snooze_closes_previous_notification() {
        let shared = test_shared("issue9-snooze");
        let first = shared.deliver(Notification::new("org.example.App", "old card"));
        assert!(shared.state.lock().unwrap().model.is_live(first));

        let mut snoozed = Notification::new("org.example.App", "snoozed card");
        snoozed.id = first;
        snoozed.snooze_minutes = 5;
        assert_eq!(shared.deliver(snoozed), first);

        let st = shared.state.lock().unwrap();
        assert!(
            !st.model.is_live(first),
            "snoozed replacement must close the old live notification"
        );
        assert!(
            st.model.notification(first).is_none(),
            "old card must not stay displayed after a snoozed replacement"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn replace_with_empty_text_closes_previous_and_forgets_portal() {
        let shared = test_shared("issue9-empty");
        let first = shared.deliver(Notification::new("org.example.App", "old card"));
        assert!(shared.state.lock().unwrap().model.is_live(first));

        let mut empty = Notification::new("org.example.App", "");
        empty.id = first;
        assert_eq!(shared.deliver(empty), first);
        let st = shared.state.lock().unwrap();
        assert!(!st.model.is_live(first));
        assert!(st.model.notification(first).is_none());
        drop(st);

        // Portal replacement with empty title+body must also forget the
        // portal entry and close the old card.
        let (portal_id, replacing) = {
            let mut st = shared.state.lock().unwrap();
            let (id, replacing) = st.portal.mint("org.example.Portal", "p1");
            st.portal.entries.insert(
                id,
                PortalEntry {
                    app_id: "org.example.Portal".into(),
                    portal_id: "p1".into(),
                    ..PortalEntry::default()
                },
            );
            (id, replacing)
        };
        assert!(!replacing);
        let mut portal_card = Notification::new("org.example.Portal", "portal old");
        portal_card.id = portal_id;
        assert_eq!(shared.deliver(portal_card), portal_id);
        assert!(shared
            .state
            .lock()
            .unwrap()
            .portal
            .entries
            .contains_key(&portal_id));

        let mut portal_empty = Notification::new("org.example.Portal", "");
        portal_empty.id = portal_id;
        assert_eq!(shared.deliver(portal_empty), portal_id);
        let st = shared.state.lock().unwrap();
        assert!(!st.model.is_live(portal_id));
        assert!(st.model.notification(portal_id).is_none());
        assert!(
            !st.portal.entries.contains_key(&portal_id),
            "empty portal replacement must forget the portal entry"
        );
    }

    // #30: hover updates must be one locked read-modify-write and only keep
    // live ids; stale/non-live ids must not pause expiry or linger.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn set_hovered_pauses_live_card_and_drops_non_live_ids() {
        let shared = test_shared("issue30");
        let handle = DaemonHandle::new(shared.clone());
        let mut n = Notification::new("org.example.App", "hover me");
        n.timeout_ms = 500;
        let id = shared.deliver(n);

        handle.set_hovered(Some(id));
        assert_eq!(shared.state.lock().unwrap().hovered, Some(id));
        {
            let mut st = shared.state.lock().unwrap();
            st.model.tick(now_ms() + 60_000);
            assert!(
                st.model.is_live(id),
                "hovered card must not expire while hovered"
            );
        }

        // A non-live id clears the old hover and is not stored.
        handle.set_hovered(Some(999_999));
        {
            let mut st = shared.state.lock().unwrap();
            assert_eq!(st.hovered, None);
            st.model.tick(now_ms() + 120_000);
            assert!(
                !st.model.is_live(id),
                "old card must expire once hover moves away"
            );
        }

        // Hovering a closed id is ignored and does not leave stale state.
        let closed = shared.deliver(Notification::new("org.example.App", "gone"));
        handle.dismiss(closed);
        handle.set_hovered(Some(closed));
        assert_eq!(shared.state.lock().unwrap().hovered, None);

        // Switching between two live cards releases the first one.
        let mut a = Notification::new("org.example.App", "a");
        a.timeout_ms = 500;
        let a = shared.deliver(a);
        let mut b = Notification::new("org.example.App", "b");
        b.timeout_ms = 500;
        let b = shared.deliver(b);
        handle.set_hovered(Some(a));
        handle.set_hovered(Some(b));
        {
            let mut st = shared.state.lock().unwrap();
            assert_eq!(st.hovered, Some(b));
            st.model.tick(now_ms() + 120_000);
            let live: Vec<u32> = st.model.displayed().iter().map(|n| n.id).collect();
            assert!(!live.contains(&a), "previous hovered card must be released");
            assert!(live.contains(&b), "current hovered card stays paused");
        }
        handle.set_hovered(None);
        assert_eq!(shared.state.lock().unwrap().hovered, None);
    }

    // #11: if the snooze file cannot be written, the notification must stay
    // live and the failure must be surfaced instead of silently dismissing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn snooze_failure_keeps_notification_open() {
        let shared = test_shared("issue11-snooze-fail");
        let handle = DaemonHandle::new(shared.clone());
        let n = Notification::new("org.example.Mail", "do not lose me");
        let id = shared.deliver(n);
        assert!(shared.state.lock().unwrap().model.is_live(id));
        let bad = shared
            .cfg
            .snooze_path
            .as_ref()
            .unwrap()
            .with_extension("blocked-dir");
        std::fs::create_dir_all(&bad).unwrap();
        shared.state.lock().unwrap().snooze = notihub_core::snooze::SnoozeStore::new(bad);

        let err = handle.try_snooze(id, Some(5)).unwrap_err();
        assert!(!err.is_empty());
        assert!(
            shared.state.lock().unwrap().model.is_live(id),
            "failed snooze must not close the notification"
        );
        assert_eq!(handle.snooze(id, Some(5)), None);
        assert!(shared.state.lock().unwrap().model.is_live(id));
    }

    // #11: the model-initiated snooze path (SnoozeRequested -> persistence
    // failure) must roll back atomically: the closing row is revived in
    // place, with no waiting duplicate and no duplicate Closed signal/event.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn snooze_requested_failure_restores_row_without_duplicates() {
        let shared = test_shared("issue11-drain-fail");
        let mut n = Notification::new("org.example.Mail", "revive me");
        n.timeout_ms = 0;
        let id = shared.deliver(n);
        let bad = shared
            .cfg
            .snooze_path
            .as_ref()
            .unwrap()
            .with_extension("blocked-dir");
        std::fs::create_dir_all(&bad).unwrap();
        let mut signals: Vec<OutSignal> = Vec::new();
        let mut sounds: Vec<String> = Vec::new();
        {
            let mut st = shared.state.lock().unwrap();
            st.snooze = notihub_core::snooze::SnoozeStore::new(bad);
            st.model.set_exit_ms(250);
            assert!(st.model.snooze(id, now_ms()), "row must be live to snooze");
            shared.drain_events_locked(&mut st, &mut signals, &mut sounds);

            assert_eq!(st.model.displayed().len(), 1, "no duplicate card may exist");
            assert!(st.model.waiting().is_empty(), "no waiting duplicate may exist");
            let row = &st.model.displayed()[0];
            assert_eq!(row.id, id);
            assert!(!row.closing, "failed snooze must revive the card in place");
            assert!(st.model.is_live(id));
            assert!(st.close_reason(id).is_none(), "no Closed may be recorded");
            let tail = st.model.take_events();
            assert!(
                !tail.iter().any(|e| matches!(
                    e,
                    ModelEvent::Closed { .. } | ModelEvent::SoundWanted { .. }
                )),
                "rollback must not queue a duplicate Closed/SoundWanted: {tail:?}"
            );
        }
        assert!(
            !signals.iter().any(|s| matches!(s, OutSignal::NotificationClosed { id: i, .. } if *i == id)),
            "sender must not see a duplicate NotificationClosed: {signals:?}"
        );
        assert!(sounds.is_empty(), "rollback must not replay a sound");
    }

    // #6: while the screen is locked and a card is fading out, Hide rows must
    // be absent from the snapshot and HideContent raw fields must be redacted.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn locked_closing_cards_follow_privacy_in_snapshot() {
        let shared = test_shared("issue6-lock-closing");
        let handle = DaemonHandle::new(shared.clone());
        let mut hide = Notification::new("org.example.App", "hide-secret-summary");
        hide.lock_privacy = LockPrivacy::Hide;
        let hide_id = shared.deliver(hide);
        let mut content = Notification::new("org.example.App", "content-secret-summary");
        content.body = "content-secret-body".into();
        content.lock_privacy = LockPrivacy::HideContent;
        let content_id = shared.deliver(content);
        shared.state.lock().unwrap().model.set_exit_ms(250);
        shared.set_screen_locked_observed(true);
        handle.dismiss(hide_id);
        handle.dismiss(content_id);
        let st = shared.state.lock().unwrap();
        assert!(st.model.screen_locked());
        let snap = build_snapshot(&st, 0, true);
        assert!(
            snap.notifications.iter().all(|n| n.id != hide_id),
            "closing Hide card must disappear from snapshot while locked"
        );
        let shown = snap
            .notifications
            .iter()
            .find(|n| n.id == content_id)
            .expect("closing HideContent row should still be present for fade-out");
        assert!(!shown.raw_summary.contains("content-secret-summary"));
        assert!(!shown.raw_body.contains("content-secret-body"));
        assert!(shown.raw_body.is_empty());
    }

    // #15: concurrent control_toggle_dnd calls must be one locked atomic
    // read-modify-write, so the final parity matches the number of toggles.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn control_toggle_dnd_is_atomic_under_concurrency() {
        let shared = test_shared("issue15-toggle-dnd");
        let start = shared.state.lock().unwrap().model.do_not_disturb();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let shared = shared.clone();
                scope.spawn(move || {
                    for _ in 0..25 {
                        shared.control_toggle_dnd();
                    }
                });
            }
        });
        let end = shared.state.lock().unwrap().model.do_not_disturb();
        assert_eq!(end, start, "200 toggles must return to the initial DND state");
    }

    // #5: a config snapshot edited off-lock must not overwrite a newer revision.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stale_config_commit_is_rejected() {
        let shared = test_shared("issue5-config-revision");
        let (cfg, revision) = {
            let st = shared.state.lock().unwrap();
            (st.config.clone(), st.config_revision)
        };
        let stale = revision.wrapping_sub(1);
        assert!(!shared.commit_reloaded_config(cfg.clone(), stale));
        assert_eq!(
            shared.state.lock().unwrap().config_revision,
            revision,
            "stale commit must not change config revision"
        );
        assert!(shared.commit_reloaded_config(cfg.clone(), revision));
        assert_eq!(
            shared.state.lock().unwrap().config_revision,
            revision.wrapping_add(1)
        );
    }

    // #47: marking history read must only clear the unread counter; it must
    // not open the panel or drop rows.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn history_mark_read_keeps_panel_closed_and_rows() {
        let shared = test_shared("issue47-mark-read");
        let handle = DaemonHandle::new(shared.clone());
        let id = shared.deliver(Notification::new("org.example.App", "history row"));
        assert!(shared.state.lock().unwrap().model.is_live(id));
        let (total_before, unread_before, open_before) = {
            let st = shared.state.lock().unwrap();
            (st.history.total(), st.history.unread(), st.history.panel_open())
        };
        assert!(!open_before);
        assert!(unread_before > 0, "delivery while panel closed should be unread");
        handle.history_mark_read();
        let st = shared.state.lock().unwrap();
        assert_eq!(st.history.unread(), 0);
        assert_eq!(st.history.total(), total_before);
        assert!(!st.history.panel_open(), "mark_read must not open the panel");
    }

    // #17: shutdown flushes a debounced history save to disk.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_flushes_pending_history_save() {
        let shared = test_shared("issue17-shutdown-flush");
        let _ = shared.deliver(Notification::new("org.example.App", "persist-on-shutdown"));
        shared.flush_history_on_shutdown().expect("shutdown flush");
        let path = shared.cfg.history_path.as_ref().unwrap();
        let body = std::fs::read_to_string(path).expect("history file must exist after flush");
        assert!(body.contains("persist-on-shutdown"));
    }

    // #25: applying reloaded settings clears the pending volume-sound deadline.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn apply_loaded_config_clears_volume_sound_deadline() {
        let shared = test_shared("issue25-volume-deadline");
        let cfg = notihub_core::config::Config::with_paths(
            shared.cfg.user_config_path.clone().unwrap(),
            shared.cfg.system_config_path.clone().unwrap(),
        );
        let mut st = shared.state.lock().unwrap();
        st.volume_sound_deadline_ms = Some(123_456);
        st.apply_loaded_config(cfg, now_ms());
        assert_eq!(st.volume_sound_deadline_ms, None);
    }
}
