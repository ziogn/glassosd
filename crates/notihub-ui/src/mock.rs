// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! In-memory [`Backend`] used by tests, the demo example and screenshots.
//! It understands every [`Command`] and keeps the snapshot consistent, but it
//! is not the real daemon: persistence only lives as long as the instance.

use crate::backend::{AppEntryInfo, Backend};
use crate::model::*;
use crate::style::{self, StyleOverrides};
use notihub_core::font::{FontRegionSettings, FontRole};
use notihub_core::notifyconfig::{self, Value as CfgValue};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCENARIOS: &[&'static str] = &[
    "normal", "empty", "full", "history", "history200", "config", "theme", "apps", "osd",
    "longtext", "zh_CN",
];

#[derive(Debug, Clone)]
struct Entry {
    id: u32,
    app_name: String,
    icon_source: String,
    summary: String,
    body: String,
    urgency: i32,
    when: String,
    repeat_count: i32,
    has_image: bool,
    received_ms: i64,
    unread: bool,
}

struct Inner {
    snapshot: UISnapshot,
    extras: ControlExtras,
    style_overrides: StyleOverrides,
    apps: Vec<AppEntryInfo>,
    services: Vec<AppEntryInfo>,
    entries: Vec<Entry>,
    expanded: BTreeSet<String>,
    next_id: u32,
    commands: Vec<Command>,
}

/// Offline backend with scripted scenarios.
pub struct MockBackend {
    inner: Mutex<Inner>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new("normal")
    }
}

impl MockBackend {
    pub fn new(scenario: &str) -> Self {
        Self { inner: Mutex::new(Inner::new(scenario)) }
    }

    /// Every command the interface has sent so far (useful in tests).
    pub fn commands(&self) -> Vec<Command> {
        self.inner.lock().map(|i| i.commands.clone()).unwrap_or_default()
    }

    /// Add a live notification from the test thread.
    pub fn push_notification(&self, app_name: &str, summary: &str, body: &str) -> u32 {
        if let Ok(mut inner) = self.inner.lock() {
            inner.add_notification(app_name, summary, body)
        } else {
            0
        }
    }

    /// Add a history entry directly (tests).
    pub fn push_history(&self, app_name: &str, summary: &str, body: &str, unread: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            let id = inner.next_id;
            inner.next_id += 1;
            let now = now_ms();
            inner.entries.push(Entry {
                id,
                app_name: app_name.to_string(),
                icon_source: String::new(),
                summary: summary.to_string(),
                body: body.to_string(),
                urgency: 1,
                when: "now".into(),
                repeat_count: 1,
                has_image: false,
                received_ms: now,
                unread,
            });
            inner.rebuild_history();
        }
    }
}

impl Backend for MockBackend {
    fn snapshot(&self) -> UISnapshot {
        self.inner.lock().map(|i| i.snapshot.clone()).unwrap_or_default()
    }
    fn send(&self, cmd: Command) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.handle(cmd);
        }
    }
    fn extras(&self) -> ControlExtras {
        self.inner.lock().map(|i| i.extras.clone()).unwrap_or_default()
    }
    fn style_overrides(&self) -> StyleOverrides {
        self.inner.lock().map(|i| i.style_overrides.clone()).unwrap_or_default()
    }
    fn apps(&self) -> Vec<AppEntryInfo> {
        self.inner.lock().map(|i| i.apps.clone()).unwrap_or_default()
    }
    fn services(&self) -> Vec<AppEntryInfo> {
        self.inner.lock().map(|i| i.services.clone()).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Construction helpers
// ---------------------------------------------------------------------------

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn value_to_string(v: &CfgValue) -> String {
    match v {
        CfgValue::Bool(b) => if *b { "true".into() } else { "false".into() },
        CfgValue::Int(i) => i.to_string(),
        CfgValue::UInt(u) => u.to_string(),
        CfgValue::Float(f) => {
            let s = format!("{f}");
            s
        }
        CfgValue::String(s) => s.clone(),
        CfgValue::Null => String::new(),
    }
}

fn default_values() -> BTreeMap<String, BTreeMap<String, String>> {
    let mut values: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for spec in notifyconfig::specs() {
        let value = notifyconfig::default_value_for(spec.key)
            .map(|v| value_to_string(&v))
            .unwrap_or_default();
        values.entry(spec.group.to_string()).or_default().insert(spec.key.to_string(), value);
    }
    let app = values.entry("Appearance".to_string()).or_default();
    let extras = [
        ("ThemeFile", ""),
        ("Theme", "dark"),
        ("AccentColor", ""),
        ("Scale", "1"),
        ("NotifyHeader", "icon,appname,time,snooze,settings,close"),
        ("Widgets", "title,mpris,volume,dnd,search,notifications,backlight,buttons-grid"),
        ("ButtonsPerRow", "5"),
        ("BodyLines", "4"),
        ("CentreBodyLines", "3"),
        ("CentrePosition", "right"),
        ("CentreHintDismissed", "false"),
        ("Solidity", "0.88"),
        ("NotifyOutput", ""),
        ("CentreOutput", ""),
        ("OsdOutput", ""),
    ];
    for (k, v) in extras {
        app.entry(k.to_string()).or_insert_with(|| v.to_string());
    }
    values
}

fn merge_values(
    user: &BTreeMap<String, BTreeMap<String, String>>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut values = default_values();
    for (section, map) in user {
        let target = values.entry(section.clone()).or_default();
        for (k, v) in map {
            target.insert(k.clone(), v.clone());
        }
    }
    values
}

fn config_state(
    user: BTreeMap<String, BTreeMap<String, String>>,
    writable: bool,
) -> UiConfigState {
    let values = merge_values(&user);
    let language = values
        .get("Notifications")
        .and_then(|s| s.get("Language"))
        .cloned()
        .unwrap_or_else(|| "system".to_string());
    UiConfigState {
        revision: 1,
        user_path: "~/.config/notihubrc".into(),
        system_path: "/etc/notihubrc".into(),
        writable,
        language,
        values,
        user_values: user,
    }
}

fn demo_apps() -> Vec<AppEntryInfo> {
    let mk = |name: &str, id: &str, detail: &str, icon: &str| AppEntryInfo {
        kind: "app".into(),
        name: name.into(),
        id: id.into(),
        detail: detail.into(),
        icon: icon.into(),
        icon_source: String::new(),
    };
    vec![
        mk("Firefox", "firefox.desktop", "Web Browser", "firefox"),
        mk("Telegram Desktop", "org.telegram.desktop.desktop", "Messaging", "telegram"),
        mk("Discord", "discord.desktop", "Voice and text chat", "discord"),
        mk("Thunderbird", "thunderbird.desktop", "Mail and News", "thunderbird"),
        mk("Signal", "signal.desktop", "Private messenger", "signal"),
        mk("Spotify", "spotify.desktop", "Music player", "spotify"),
    ]
}

fn demo_services() -> Vec<AppEntryInfo> {
    let mk = |name: &str, id: &str, detail: &str, icon: &str| AppEntryInfo {
        kind: "service".into(),
        name: name.into(),
        id: id.into(),
        detail: detail.into(),
        icon: icon.into(),
        icon_source: String::new(),
    };
    vec![
        mk("NetworkManager", "NetworkManager.service", "Network management", "network-wireless"),
        mk("pipewire", "pipewire.service", "PipeWire multimedia service", "audio-x-generic"),
        mk("xdg-desktop-portal", "xdg-desktop-portal.service", "Portal service", "preferences-desktop"),
    ]
}

fn notif(
    id: u32,
    app: &str,
    summary: &str,
    body: &str,
    received_ms: i64,
) -> UiNotification {
    let slug: String = app
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    UiNotification {
        id,
        app_name: app.to_string(),
        desktop_entry: format!("{slug}.desktop"),
        app_icon: slug.clone(),
        icon_source: String::new(),
        summary: summary.to_string(),
        body: body.to_string(),
        raw_summary: summary.to_string(),
        raw_body: body.to_string(),
        urgency: 1,
        category: "im".into(),
        stack_tag: String::new(),
        group_key: slug,
        group_count: 1,
        progress_value: -1,
        timeout_ms: 6000,
        transient: false,
        closing: false,
        inline_reply: false,
        reply_placeholder: String::new(),
        reply_submit_text: String::new(),
        actions: Vec::new(),
        has_default_action: true,
        has_image: false,
        received_ms,
        displayed_at_ms: Some(received_ms),
        when: "now".into(),
        lock_privacy: "show".into(),
    }
}

fn demo_extras() -> ControlExtras {
    let btn = |id: &str, icon: &str, label: &str, tooltip: &str, toggle: bool, active: bool, enabled: bool| {
        ControlButton {
            id: id.into(),
            icon: icon.into(),
            label: label.into(),
            tooltip: tooltip.into(),
            toggle,
            active,
            span: 1,
            enabled,
        }
    };
    ControlExtras {
        title: String::new(),
        mpris: Some(MprisState {
            player: "Spotify".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            playback: "playing".into(),
            art_url: String::new(),
            can_play: true,
            can_pause: true,
            can_next: true,
            can_prev: true,
        }),
        volume: Some(LevelState { value: 62, muted: false }),
        microphone: Some(LevelState { value: 40, muted: true }),
        brightness: Some(LevelState { value: 80, muted: false }),
        backlight: Some(LevelState { value: 55, muted: false }),
        buttons: vec![
            btn("wifi", "wifi", "Wi-Fi", "Toggle Wi-Fi", true, true, true),
            btn("bluetooth", "bluetooth", "Bluetooth", "Toggle Bluetooth", true, false, true),
            btn("dnd", "dnd", "Do not disturb", "Toggle do not disturb", true, false, true),
            btn("lock", "lock", "Lock", "Lock the screen", false, false, false),
            btn("settings", "settings", "Settings", "Open settings", false, false, true),
            btn("power", "power", "Power", "Power menu", false, false, true),
        ],
        buttons_per_row: 0,
        config_error: None,
    }
}

impl Inner {
    fn new(scenario: &str) -> Self {
        let mut snapshot = UISnapshot {
            revision: 1,
            version: "1.0.0".into(),
            ready: true,
            hover_pause: true,
            ..UISnapshot::default()
        };
        snapshot.config = config_state(BTreeMap::new(), true);
        let mut inner = Inner {
            snapshot,
            extras: ControlExtras::default(),
            style_overrides: StyleOverrides::default(),
            apps: demo_apps(),
            services: demo_services(),
            entries: Vec::new(),
            expanded: BTreeSet::new(),
            next_id: 100,
            commands: Vec::new(),
        };
        let scenario = if SCENARIOS.contains(&scenario) { scenario } else { "normal" };
        inner.apply_scenario(scenario);
        inner.rebuild_history();
        inner
    }

    fn set_user(&mut self, section: &str, key: &str, value: &str) {
        self.snapshot
            .config
            .user_values
            .entry(section.to_string())
            .or_default()
            .insert(key.to_string(), value.to_string());
        self.recompute_config();
    }

    fn recompute_config(&mut self) {
        let values = merge_values(&self.snapshot.config.user_values);
        let language = values
            .get("Notifications")
            .and_then(|s| s.get("Language"))
            .cloned()
            .unwrap_or_else(|| "system".into());
        self.snapshot.config.values = values;
        self.snapshot.config.language = language;
    }

    fn zh(&self) -> bool {
        self.snapshot.config.language == "zh_CN"
    }

    fn apply_scenario(&mut self, scenario: &str) {
        match scenario {
            "empty" => {
                self.snapshot.history.open = true;
            }
            "normal" => {
                self.fill_normal();
                self.extras = demo_extras();
            }
            "zh_CN" => {
                self.set_user("Notifications", "Language", "zh_CN");
                self.fill_normal();
                self.extras = demo_extras();
            }
            "full" => {
                self.fill_full();
                self.extras = demo_extras();
            }
            "history" => {
                self.snapshot.history.open = true;
                self.fill_history(false);
                self.extras = demo_extras();
            }
            "history200" => {
                self.snapshot.history.open = true;
                self.fill_history(true);
                self.extras = demo_extras();
            }
            "config" => {
                self.snapshot.history.open = true;
                self.fill_normal();
                self.fill_history_short();
                self.snapshot.legacy_hints = vec![
                    LegacyHint {
                        id: "legacy-config".into(),
                        kind: "system-config".into(),
                        path: "~/.config/notihubrc".into(),
                        message: "A legacy system configuration was found; its settings are shown read-only.".into(),
                    },
                    LegacyHint {
                        id: "legacy-portal".into(),
                        kind: "portal".into(),
                        path: "/usr/share/xdg-desktop-portal/portals/notihub.portal".into(),
                        message: "A legacy desktop portal entry is installed. Remove it to let notiHub manage portal notifications.".into(),
                    },
                ];
                self.snapshot.jobs = vec![UiJob {
                    path: "file:///home/user/Downloads/archive.tar.zst".into(),
                    app_id: "org.gnome.Nautilus".into(),
                    summary: "Extracting archive".into(),
                    body: "2.1 GB of 3.4 GB".into(),
                    percent: 62,
                }];
                self.snapshot.snoozed = vec![UiSnoozed {
                    index: 0,
                    id: 900,
                    app_name: "Firefox".into(),
                    summary: "Reminder: review pull request".into(),
                    wake_at: "10:30".into(),
                    wake_at_ms: now_ms() + 10 * 60_000,
                }];
                self.snapshot.snoozed_count = 1;
                self.extras = demo_extras();
            }
            "theme" => {
                self.set_user("Appearance", "ThemeFile", "nord");
                self.set_user("Appearance", "AccentColor", "#e91e63");
                self.set_user("Appearance", "NotifyWidth", "420");
                self.fill_normal();
                self.fill_history_short();
                self.extras = demo_extras();
            }
            "apps" => {
                self.snapshot.history.open = true;
                self.set_user("Rule app-Firefox", "skip_display", "true");
                self.fill_history_short();
                self.extras = demo_extras();
            }
            "osd" => {
                self.snapshot.osd = Some(UiOsd {
                    seq: 1,
                    kind: "volume".into(),
                    icon: String::new(),
                    text: String::new(),
                    value: 62,
                    max: 100,
                    percent: Some(62),
                    lock_on: None,
                });
                self.fill_history_short();
                self.extras = demo_extras();
            }
            "longtext" => {
                self.fill_longtext();
                self.extras = demo_extras();
            }
            _ => {
                self.fill_normal();
                self.extras = demo_extras();
            }
        }
        self.snapshot.snoozed_count = self.snapshot.snoozed.len();
        self.snapshot.hidden_count = 0;
        self.snapshot.waiting_count = 0;
    }

    fn fill_normal(&mut self) {
        let base = now_ms();
        let mut a = notif(1, "Firefox", "Download complete", "ubuntu-24.04.1-desktop-amd64.iso has finished downloading.", base - 30_000);
        a.app_icon = "firefox".into();
        a.has_default_action = true;
        a.actions = vec![
            UiAction { key: "default".into(), label: "Open folder".into() },
            UiAction { key: "0".into(), label: "Clear list".into() },
        ];
        let mut b = notif(2, "Firefox", "New message from Alice", "Could you review the pull request before tomorrow morning? Thanks!", base - 20_000);
        b.app_icon = "firefox".into();
        a.stack_tag = a.group_key.clone();
        b.stack_tag = a.stack_tag.clone();
        b.group_key = a.group_key.clone();
        b.inline_reply = true;
        b.reply_placeholder = "Reply to Alice…".into();
        b.reply_submit_text = "Send".into();
        let c = notif(3, "Telegram", "Bob", "Are we still on for lunch at 12:30?", base - 5_000);
        self.snapshot.notifications = vec![a, b, c];
        self.fill_history_short();
    }

    fn fill_full(&mut self) {
        let apps = ["Firefox", "Telegram", "Discord", "Thunderbird", "Signal", "Spotify", "Slack", "Matrix", "Nautilus", "Thunderbird"];
        let base = now_ms();
        for (i, widget) in apps.iter().enumerate() {
            for j in 0..3 {
                let mut n = notif(
                    (i * 3 + j + 1) as u32,
                    widget,
                    &format!("Message {} from {}", j + 1, widget),
                    &format!("This is notification body {} for {}. Same-application notifications are merged into one card.", j + 1, widget),
                    base - ((i * 3 + j) as i64) * 1_000,
                );
                n.stack_tag = format!("stack-{i}");
                n.group_key = format!("stack-{i}");
                self.snapshot.notifications.push(n);
            }
        }
        self.snapshot.notifications.sort_by_key(|n| n.received_ms);
        self.snapshot.notifications.reverse();
        for (i, n) in self.snapshot.notifications.iter_mut().enumerate() {
            n.id = (i + 1) as u32;
            n.group_count = 3;
        }
        for i in 0..30 {
            let app = apps[i % apps.len()];
            self.entries.push(Entry {
                id: 1000 + i as u32,
                app_name: app.to_string(),
                icon_source: String::new(),
                summary: format!("Message {} from {}", i % 3 + 1, app),
                body: format!("History entry {} from {}.", i + 1, app),
                urgency: if i % 7 == 0 { 2 } else { 1 },
                when: format!("{}m ago", i + 1),
                repeat_count: 1,
                has_image: false,
                received_ms: base - (i as i64) * 60_000,
                unread: i < 8,
            });
        }
        self.snapshot.jobs = vec![
            UiJob {
                path: "file:///home/user/Downloads/archive.tar.zst".into(),
                app_id: "org.gnome.Nautilus".into(),
                summary: "Extracting archive".into(),
                body: "2.1 GB of 3.4 GB".into(),
                percent: 62,
            },
            UiJob {
                path: "file:///home/user/Videos/render.mp4".into(),
                app_id: "kdenlive".into(),
                summary: "Rendering project".into(),
                body: "frame 420 of 1200".into(),
                percent: 35,
            },
        ];
        self.snapshot.snoozed = vec![
            UiSnoozed { index: 0, id: 2001, app_name: "Firefox".into(), summary: "Review pull request".into(), wake_at: "10:30".into(), wake_at_ms: base + 600_000 },
            UiSnoozed { index: 1, id: 2002, app_name: "Telegram".into(), summary: "Bob: lunch at 12:30?".into(), wake_at: "12:00".into(), wake_at_ms: base + 1_800_000 },
        ];
        self.snapshot.snoozed_count = 2;
        self.snapshot.legacy_hints = vec![LegacyHint {
            id: "legacy-config".into(),
            kind: "system-config".into(),
            path: "~/.config/notihubrc".into(),
            message: "A legacy system configuration was found; its settings are shown read-only.".into(),
        }];
    }

    fn fill_history(&mut self, full200: bool) {
        let base = now_ms();
        let groups: [(&str, usize, &str); 6] = [
            ("Firefox", if full200 { 50 } else { 14 }, "New message from Alice"),
            ("Telegram", if full200 { 40 } else { 8 }, "Bob"),
            ("Discord", if full200 { 35 } else { 6 }, "general"),
            ("Thunderbird", if full200 { 30 } else { 5 }, "Inbox"),
            ("Signal", if full200 { 25 } else { 4 }, "Group chat"),
            ("Spotify", if full200 { 20 } else { 3 }, "Now playing"),
        ];
        let mut index = 0;
        let mut id = 3000;
        let bodies = [
            "Short body.",
            "This is a longer notification body that wraps over several lines in the notification centre so that the body line limit and ellipsis behaviour can be checked visually.",
            "Line one\nLine two\nLine three\nLine four\nLine five",
            "A very long unbroken token: https://example.org/notifications/very/long/path/with/many/segments?query=value&another=value",
        ];
        for (app, count, summary) in groups {
            for i in 0..count {
                self.entries.push(Entry {
                    id,
                    app_name: app.to_string(),
                    icon_source: String::new(),
                    summary: format!("{summary} #{}", i + 1),
                    body: bodies[(index + i) % bodies.len()].to_string(),
                    urgency: if i % 9 == 0 { 2 } else { 1 },
                    when: if index == 0 { "now".into() } else { format!("{}m ago", index + i) },
                    repeat_count: if i % 5 == 0 { 3 } else { 1 },
                    has_image: i % 11 == 0,
                    received_ms: base - ((index + i) as i64) * 30_000,
                    unread: (index + i) % 7 == 0,
                });
                id += 1;
                index += 1;
            }
        }
        self.snapshot.jobs = if full200 {
            Vec::new()
        } else {
            vec![
                UiJob {
                    path: "file:///home/user/Downloads/archive.tar.zst".into(),
                    app_id: "org.gnome.Nautilus".into(),
                    summary: "Extracting archive".into(),
                    body: "2.1 GB of 3.4 GB".into(),
                    percent: 62,
                },
                UiJob {
                    path: "file:///home/user/Videos/render.mp4".into(),
                    app_id: "kdenlive".into(),
                    summary: "Rendering project".into(),
                    body: "frame 420 of 1200".into(),
                    percent: 35,
                },
            ]
        };
        self.snapshot.snoozed = if full200 {
            Vec::new()
        } else {
            vec![
                UiSnoozed { index: 0, id: 4001, app_name: "Firefox".into(), summary: "Review pull request".into(), wake_at: "10:30".into(), wake_at_ms: base + 600_000 },
                UiSnoozed { index: 1, id: 4002, app_name: "Telegram".into(), summary: "Bob: lunch at 12:30?".into(), wake_at: "12:00".into(), wake_at_ms: base + 1_800_000 },
            ]
        };
        self.snapshot.snoozed_count = self.snapshot.snoozed.len();
        if !full200 {
            self.snapshot.legacy_hints = vec![LegacyHint {
                id: "legacy-config".into(),
                kind: "system-config".into(),
                path: "~/.config/notihubrc".into(),
                message: "A legacy system configuration was found; its settings are shown read-only.".into(),
            }];
        }
    }

    fn fill_history_short(&mut self) {
        if !self.entries.is_empty() {
            return;
        }
        let base = now_ms();
        let items: [(&str, &str, &str, &str, bool); 5] = [
            ("Firefox", "Download complete", "ubuntu-24.04.1-desktop-amd64.iso has finished downloading.", "2m ago", true),
            ("Firefox", "New message from Alice", "Could you review the pull request before tomorrow morning? Thanks!", "5m ago", true),
            ("Telegram", "Bob", "Are we still on for lunch at 12:30?", "1m ago", false),
            ("Discord", "general", "alice: the build is green again", "12m ago", false),
            ("Thunderbird", "Inbox", "Weekly report from the team", "1h ago", false),
        ];
        for (i, (app, summary, body, when, unread)) in items.into_iter().enumerate() {
            self.entries.push(Entry {
                id: 500 + i as u32,
                app_name: app.to_string(),
                icon_source: String::new(),
                summary: summary.to_string(),
                body: body.to_string(),
                urgency: if i == 0 { 2 } else { 1 },
                when: when.to_string(),
                repeat_count: if i == 2 { 3 } else { 1 },
                has_image: i == 0,
                received_ms: base - (i as i64) * 60_000,
                unread,
            });
        }
    }

    fn fill_longtext(&mut self) {
        let base = now_ms();
        let mut a = notif(
            21,
            "Firefox",
            "A notification summary that is deliberately long enough to wrap across multiple lines in the popup header",
            "This body has several sentences so the popup card can be checked for line clamping.\nSecond line of the body.\nThird line of the body.\nFourth line of the body.\nFifth line of the body.\nSixth line of the body should be hidden by the body line limit.",
            base - 10_000,
        );
        a.inline_reply = true;
        a.reply_placeholder = "Reply to Alice…".into();
        a.reply_submit_text = "Send".into();
        a.actions = vec![
            UiAction { key: "0".into(), label: "Mark as read".into() },
            UiAction { key: "1".into(), label: "Snooze for 10 minutes".into() },
        ];
        a.has_default_action = true;
        a.has_image = true;
        a.progress_value = 64;
        a.stack_tag = "long".into();
        a.group_key = "long".into();
        let mut b = notif(22, "Slack", "Standup reminder", "Standup starts in 5 minutes in #engineering.", base - 5_000);
        b.inline_reply = true;
        b.reply_placeholder = "Reply…".into();
        b.reply_submit_text = "Send".into();
        let c = notif(23, "Matrix", "Long unbroken token", "https://example.org/notifications/very/long/path/with/many/segments?query=value&another=value", base - 1_000);
        self.snapshot.notifications = vec![c, b, a];
        let long = "This is a long history body that wraps over several lines so the centre body line limit can be verified. It keeps going to make sure the entry stays readable and the rows align correctly.";
        for i in 0..4 {
            self.entries.push(Entry {
                id: 600 + i,
                app_name: if i % 2 == 0 { "Firefox" } else { "Slack" }.into(),
                icon_source: String::new(),
                summary: format!("Long summary number {} with a lot of extra words to wrap", i + 1),
                body: long.to_string(),
                urgency: 1,
                when: format!("{}m ago", i + 1),
                repeat_count: 1,
                has_image: i == 0,
                received_ms: base - (i as i64) * 60_000,
                unread: i == 0,
            });
        }
    }

    fn add_notification(&mut self, app_name: &str, summary: &str, body: &str) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let now = now_ms();
        let mut n = notif(id, app_name, summary, body, now);
        n.group_key = app_name.to_ascii_lowercase();
        self.snapshot.notifications.push(n);
        self.snapshot.notifications.sort_by_key(|n| n.received_ms);
        id
    }

    fn rebuild_history(&mut self) {
        let search = self.snapshot.history.search.trim().to_lowercase();
        let group_filter = self.snapshot.history.group_filter.clone();
        let newest_first = self
            .snapshot
            .config
            .values
            .get("Notifications")
            .and_then(|s| s.get("NewestFirst"))
            .map(|v| style::parse_bool(v, false))
            .unwrap_or(false);
        let auto_collapse = self
            .snapshot
            .config
            .values
            .get("Notifications")
            .and_then(|s| s.get("AutoCollapseOver"))
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(3)
            .max(0);
        let total = self.entries.len();
        let unread = self.entries.iter().filter(|e| e.unread).count();
        let mut ordered = self.entries.clone();
        ordered.sort_by_key(|e| (e.received_ms, e.id));
        if newest_first {
            ordered.reverse();
        }
        let matches = |e: &Entry| -> bool {
            if !group_filter.is_empty() && e.app_name != group_filter {
                return false;
            }
            if search.is_empty() {
                return true;
            }
            e.summary.to_lowercase().contains(&search)
                || e.body.to_lowercase().contains(&search)
                || e.app_name.to_lowercase().contains(&search)
        };
        let filtered: Vec<Entry> = ordered.into_iter().filter(|e| matches(e)).collect();
        let match_count = filtered.len();
        let mut rows: Vec<UiHistoryRow> = Vec::new();
        if group_filter.is_empty() {
            let mut order: Vec<String> = Vec::new();
            let mut by_app: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
            for e in filtered {
                if !by_app.contains_key(&e.app_name) {
                    order.push(e.app_name.clone());
                }
                by_app.entry(e.app_name.clone()).or_default().push(e);
            }
            for app in order {
                let Some(list) = by_app.remove(&app) else { continue };
                let count = list.len() as i32;
                let collapsed = count > auto_collapse && !self.expanded.contains(&app);
                let header_index = rows.len();
                rows.push(UiHistoryRow {
                    index: header_index,
                    header: true,
                    group_key: app.clone(),
                    app_name: app.clone(),
                    icon_source: list.first().map(|e| e.icon_source.clone()).unwrap_or_default(),
                    summary: app.clone(),
                    body: String::new(),
                    count,
                    collapsed,
                    id: None,
                    urgency: 0,
                    repeat_count: 0,
                    when: String::new(),
                    has_image: false,
                });
                if !collapsed {
                    for e in list {
                        let row_index = rows.len();
                        rows.push(entry_row(e, row_index));
                    }
                }
            }
        } else {
            // Drill-down: entries of a single application, no group header.
            for e in filtered {
                let row_index = rows.len();
                rows.push(entry_row(e, row_index));
            }
        }
        let search_text = self.snapshot.history.search.clone();
        let history = &mut self.snapshot.history;
        history.total = total;
        history.unread = unread;
        history.match_count = match_count;
        history.row_count = rows.len();
        history.rows = rows;
        history.group_filter_label = group_filter;
        history.search = search_text;
        history.applied_search = history.search.clone();
        history.newest_first = newest_first;
        history.app_settings_visible = !history.group_filter.is_empty();
    }

    fn handle(&mut self, cmd: Command) {
        self.commands.push(cmd.clone());
        match cmd {
            Command::Dismiss(id) => {
                self.snapshot.notifications.retain(|n| n.id != id);
            }
            Command::DismissAll => {
                self.snapshot.notifications.clear();
            }
            Command::InvokeAction { id, .. } | Command::DefaultAction(id) | Command::Reply { id, .. } => {
                self.snapshot.notifications.retain(|n| n.id != id);
            }
            Command::SetDnd(value) => {
                self.snapshot.do_not_disturb = value;
            }
            Command::SetHovered { hovered, .. } => {
                self.snapshot.hover_pause = hovered;
            }
            Command::SetPanelHovered(hovered) => {
                self.snapshot.hover_pause = hovered;
            }
            Command::ToggleHistory => {
                let open = !self.snapshot.history.open;
                self.set_history_open(open);
            }
            Command::OpenHistory => self.set_history_open(true),
            Command::CloseHistory => {
                self.snapshot.history.open = false;
                self.snapshot.history.group_filter.clear();
                self.snapshot.history.group_filter_label.clear();
                self.rebuild_history();
            }
            Command::SetHistoryOpen(open) => self.set_history_open(open),
            Command::HistorySearch(text) => {
                self.snapshot.history.search = text;
                self.rebuild_history();
            }
            Command::HistoryClear => {
                self.entries.clear();
                self.expanded.clear();
                self.snapshot.history.search.clear();
                self.snapshot.history.group_filter.clear();
                self.snapshot.history.group_filter_label.clear();
                self.rebuild_history();
            }
            Command::HistoryRemove(row) => {
                if let Some(r) = self.snapshot.history.rows.get(row).cloned() {
                    if r.header {
                        self.entries.retain(|e| e.app_name != r.group_key);
                    } else if let Some(id) = r.id {
                        self.entries.retain(|e| e.id != id);
                    }
                    self.rebuild_history();
                }
            }
            Command::HistoryActivate(row) => {
                if let Some(r) = self.snapshot.history.rows.get(row).cloned() {
                    if !r.header {
                        if let Some(id) = r.id {
                            self.entries.retain(|e| e.id != id);
                        }
                    }
                }
                self.snapshot.history.open = false;
                self.snapshot.history.group_filter.clear();
                self.snapshot.history.group_filter_label.clear();
                self.rebuild_history();
            }
            Command::HistoryGroup(key) => {
                self.snapshot.history.group_filter = key;
                self.rebuild_history();
            }
            Command::HistoryClearGroup(key) => {
                self.entries.retain(|e| e.app_name != key);
                if self.snapshot.history.group_filter == key {
                    self.snapshot.history.group_filter.clear();
                }
                self.rebuild_history();
            }
            Command::HistoryToggleGroup(key) => {
                if self.expanded.contains(&key) {
                    self.expanded.remove(&key);
                } else {
                    self.expanded.insert(key);
                }
                self.rebuild_history();
            }
            Command::ShowAllHistory => {
                self.snapshot.history.group_filter.clear();
                self.snapshot.history.group_filter_label.clear();
                self.rebuild_history();
            }
            Command::Snooze(id) => {
                let minutes = self
                    .snapshot
                    .config
                    .values
                    .get("Notifications")
                    .and_then(|s| s.get("SnoozeMinutes"))
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(10);
                self.snooze(id, minutes);
            }
            Command::SnoozeWithMinutes { id, minutes } => self.snooze(id, minutes),
            Command::CancelSnooze(index) => {
                if index < self.snapshot.snoozed.len() {
                    self.snapshot.snoozed.remove(index);
                    for (i, s) in self.snapshot.snoozed.iter_mut().enumerate() {
                        s.index = i;
                    }
                    self.snapshot.snoozed_count = self.snapshot.snoozed.len();
                }
            }
            Command::ReloadConfig => {
                self.recompute_config();
                self.snapshot.config.revision = self.snapshot.config.revision.wrapping_add(1);
                self.extras.config_error = None;
                self.rebuild_history();
            }
            Command::EditConfig { section, key, value } => {
                if !self.snapshot.config.writable {
                    self.extras.config_error = Some("Configuration is read-only; changes cannot be saved.".into());
                    return;
                }
                match style::validate_config_value(&section, &key, &value) {
                    Ok(normalized) => {
                        self.snapshot
                            .config
                            .user_values
                            .entry(section)
                            .or_default()
                            .insert(key, normalized);
                        self.recompute_config();
                        self.snapshot.config.revision = self.snapshot.config.revision.wrapping_add(1);
                        self.extras.config_error = None;
                        self.rebuild_history();
                    }
                    Err(message) => {
                        self.extras.config_error = Some(message);
                    }
                }
            }
            Command::DeleteConfigKey { section, key } => {
                if !self.snapshot.config.writable {
                    self.extras.config_error = Some("Configuration is read-only; changes cannot be saved.".into());
                    return;
                }
                if let Some(map) = self.snapshot.config.user_values.get_mut(&section) {
                    map.remove(&key);
                    if map.is_empty() {
                        self.snapshot.config.user_values.remove(&section);
                    }
                }
                self.recompute_config();
                self.snapshot.config.revision = self.snapshot.config.revision.wrapping_add(1);
                self.extras.config_error = None;
                self.rebuild_history();
            }
            Command::DismissLegacyHint(id) => {
                self.snapshot.legacy_hints.retain(|h| h.id != id);
            }
            Command::ClearOsd => {
                self.snapshot.osd = None;
            }
            Command::SetVolume(value) => self.set_level(LevelKind::Volume, value),
            Command::SetMic(value) => self.set_level(LevelKind::Microphone, value),
            Command::SetBrightness(value) => self.set_level(LevelKind::Brightness, value),
            Command::SetBacklight(value) => self.set_level(LevelKind::Backlight, value),
            Command::SetMuted { kind, muted } => {
                match kind {
                    LevelKind::Volume => {
                        let l = self.extras.volume.get_or_insert(LevelState::default());
                        l.muted = muted;
                    }
                    LevelKind::Microphone => {
                        let l = self.extras.microphone.get_or_insert(LevelState::default());
                        l.muted = muted;
                    }
                    LevelKind::Brightness => {
                        let l = self.extras.brightness.get_or_insert(LevelState::default());
                        l.muted = muted;
                    }
                    LevelKind::Backlight => {
                        let l = self.extras.backlight.get_or_insert(LevelState::default());
                        l.muted = muted;
                    }
                };
            }
            Command::Media(action) => {
                if let Some(mpris) = self.extras.mpris.as_mut() {
                    match action {
                        MediaAction::PlayPause => {
                            if mpris.playback == "playing" {
                                mpris.playback = "paused".into();
                            } else {
                                mpris.playback = "playing".into();
                            }
                        }
                        MediaAction::Next => {
                            mpris.title = "Outro".into();
                            mpris.playback = "playing".into();
                        }
                        MediaAction::Previous => {
                            mpris.title = "Intro".into();
                            mpris.playback = "playing".into();
                        }
                        MediaAction::Stop => {
                            mpris.playback = "stopped".into();
                        }
                    }
                }
            }
            Command::ActivateButton(id) => {
                if let Some(btn) = self.extras.buttons.iter_mut().find(|b| b.id == id) {
                    if btn.toggle && btn.enabled {
                        btn.active = !btn.active;
                    }
                }
            }
            Command::ControlCall { .. } => {}
            Command::TestNotification => {
                let (summary, body) = if self.zh() {
                    ("测试通知", "通知功能工作正常。")
                } else {
                    ("Test notification", "Notifications are working.")
                };
                self.add_notification("notiHub", summary, body);
            }
            Command::RestartDaemon => {}
            Command::SetThemeStyle { key, value } => {
                if !self.snapshot.config.writable {
                    self.extras.config_error = Some("Configuration is read-only; changes cannot be saved.".into());
                    return;
                }
                match style::validate_style_value(&key, &value) {
                    Ok(normalized) => {
                        self.style_overrides
                            .style_values
                            .get_or_insert_with(BTreeMap::new)
                            .insert(key, normalized);
                        self.extras.config_error = None;
                    }
                    Err(message) => self.extras.config_error = Some(message),
                }
            }
            Command::SetFont { region, role, field, value } => {
                if !self.snapshot.config.writable {
                    self.extras.config_error = Some("Configuration is read-only; changes cannot be saved.".into());
                    return;
                }
                match style::normalize_font_value(&field, &value) {
                    Ok(normalized) => {
                        let slot = if region == "panel" {
                            &mut self.style_overrides.font_panel
                        } else {
                            &mut self.style_overrides.font_popup
                        };
                        let settings = slot.get_or_insert_with(FontRegionSettings::default);
                        apply_font_setting(settings, &role, &field, &normalized);
                        self.extras.config_error = None;
                    }
                    Err(message) => self.extras.config_error = Some(message),
                }
            }
            Command::AddFontFallback { region, role, family } => {
                let family = family.trim().to_string();
                if family.is_empty() {
                    self.extras.config_error = Some("A fallback font must not be empty".into());
                    return;
                }
                let settings = font_region_mut(&mut self.style_overrides, &region);
                let role = effective_font_role(settings, &role);
                if settings.fallbacks(role).iter().any(|f| *f == family) {
                    self.extras.config_error = Some(format!("{family} is already in the fallback font list"));
                    return;
                }
                match role {
                    FontRole::Title => settings.title_fallbacks.push(family),
                    FontRole::Body => settings.body_fallbacks.push(family),
                }
                mirror_shared(settings);
                self.extras.config_error = None;
            }
            Command::RemoveFontFallback { region, role, index } => {
                let settings = font_region_mut(&mut self.style_overrides, &region);
                let role = effective_font_role(settings, &role);
                let list = match role {
                    FontRole::Title => &mut settings.title_fallbacks,
                    FontRole::Body => &mut settings.body_fallbacks,
                };
                if index < 0 || index as usize >= list.len() {
                    self.extras.config_error = Some("Fallback font index is out of range".into());
                    return;
                }
                list.remove(index as usize);
                mirror_shared(settings);
                self.extras.config_error = None;
            }
            Command::MoveFontFallback { region, role, from, to } => {
                let settings = font_region_mut(&mut self.style_overrides, &region);
                let role = effective_font_role(settings, &role);
                let list = match role {
                    FontRole::Title => &mut settings.title_fallbacks,
                    FontRole::Body => &mut settings.body_fallbacks,
                };
                let len = list.len();
                if from < 0 || to < 0 || from as usize >= len || to as usize >= len {
                    self.extras.config_error = Some("Fallback font index is out of range".into());
                    return;
                }
                let family = list.remove(from as usize);
                list.insert(to as usize, family);
                mirror_shared(settings);
                self.extras.config_error = None;
            }
            Command::SetAppSetting { app, field, value } => {
                if !self.snapshot.config.writable {
                    self.extras.config_error = Some("Configuration is read-only; changes cannot be saved.".into());
                    return;
                }
                let section = format!("Rule app-{app}");
                match field.as_str() {
                    "Enabled" => {
                        self.snapshot.config.user_values.entry(section).or_default()
                            .insert("skip_display".into(), if value == "true" { "false" } else { "true" }.into());
                    }
                    "Ignored" => {
                        let map = self.snapshot.config.user_values.entry(section).or_default();
                        map.insert("history_ignore".into(), value.clone());
                        if value == "true" {
                            map.insert("skip_display".into(), "true".into());
                        }
                    }
                    "AlwaysCollapsed" => {
                        self.snapshot.config.user_values.entry(section).or_default()
                            .insert("always_collapsed".into(), value.clone());
                    }
                    "Timeout" => {
                        self.snapshot.config.user_values.entry(section).or_default()
                            .insert("timeout".into(), value.clone());
                    }
                    "TimeoutLow" => {
                        let group = format!("Rule app-{app} low");
                        self.snapshot.config.user_values.entry(group).or_default()
                            .insert("timeout".into(), value.clone());
                    }
                    "TimeoutCritical" => {
                        let group = format!("Rule app-{app} critical");
                        self.snapshot.config.user_values.entry(group).or_default()
                            .insert("timeout".into(), value.clone());
                    }
                    "SnoozeMinutes" => {
                        self.snapshot.config.user_values.entry(section).or_default()
                            .insert("snooze".into(), value.clone());
                    }
                    _ => {
                        self.extras.config_error = Some(format!("Unknown per-app setting: {field}"));
                        return;
                    }
                }
                self.recompute_config();
                self.snapshot.config.revision = self.snapshot.config.revision.wrapping_add(1);
                self.extras.config_error = None;
                self.rebuild_history();
            }
        }
    }

    fn set_history_open(&mut self, open: bool) {
        self.snapshot.history.open = open;
        if !open {
            self.snapshot.history.group_filter.clear();
            self.snapshot.history.group_filter_label.clear();
        }
        self.rebuild_history();
    }

    fn snooze(&mut self, id: u32, minutes: i64) {
        let Some(pos) = self.snapshot.notifications.iter().position(|n| n.id == id) else { return; };
        let n = self.snapshot.notifications.remove(pos);
        let index = self.snapshot.snoozed.len();
        let wake = now_ms() + minutes.max(1) * 60_000;
        let secs = (wake / 1000) % 86_400;
        let wake_at = format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60);
        self.snapshot.snoozed.push(UiSnoozed {
            index,
            id: n.id,
            app_name: n.app_name,
            summary: n.summary,
            wake_at,
            wake_at_ms: wake,
        });
        self.snapshot.snoozed_count = self.snapshot.snoozed.len();
    }

    fn set_level(&mut self, kind: LevelKind, value: i32) {
        let value = value.clamp(0, 100);
        let slot = match kind {
            LevelKind::Volume => &mut self.extras.volume,
            LevelKind::Microphone => &mut self.extras.microphone,
            LevelKind::Brightness => &mut self.extras.brightness,
            LevelKind::Backlight => &mut self.extras.backlight,
        };
        let level = slot.get_or_insert(LevelState::default());
        level.value = value;
        let (osd_kind, icon) = match kind {
            LevelKind::Volume => ("volume", "volume-high"),
            LevelKind::Microphone => ("mic", "mic-on"),
            LevelKind::Brightness => ("brightness", "brightness"),
            LevelKind::Backlight => ("keyboard-brightness", "keyboard-brightness"),
        };
        let seq = self.snapshot.osd.as_ref().map(|o| o.seq).unwrap_or(0) + 1;
        self.snapshot.osd = Some(UiOsd {
            seq,
            kind: osd_kind.into(),
            icon: icon.into(),
            text: String::new(),
            value,
            max: 100,
            percent: Some(value),
            lock_on: None,
        });
    }
}

fn entry_row(e: Entry, index: usize) -> UiHistoryRow {
    UiHistoryRow {
        index,
        header: false,
        group_key: e.app_name.clone(),
        app_name: e.app_name,
        icon_source: e.icon_source,
        summary: e.summary,
        body: e.body,
        count: 1,
        collapsed: false,
        id: Some(e.id),
        urgency: e.urgency,
        repeat_count: e.repeat_count,
        when: e.when,
        has_image: e.has_image,
    }
}

fn apply_font_setting(settings: &mut FontRegionSettings, role: &str, field: &str, value: &str) {
    match field {
        "shared" => {
            settings.shared = style::parse_bool(value, true);
            mirror_shared(settings);
        }
        "main" => {
            if role == "title" || settings.shared {
                settings.title_main = value.to_string();
            } else {
                settings.body_main = value.to_string();
            }
            mirror_shared(settings);
        }
        "size" => {
            if let Ok(v) = value.parse::<i32>() {
                if role == "body" {
                    settings.body_size = v;
                } else {
                    settings.title_size = v;
                }
            }
        }
        "weight" => {
            if let Ok(v) = value.parse::<i32>() {
                if role == "body" {
                    settings.body_weight = v;
                } else {
                    settings.title_weight = v;
                }
            }
        }
        "spacing" => {
            if let Ok(v) = value.parse::<f64>() {
                if role == "body" {
                    settings.body_spacing = v;
                } else {
                    settings.title_spacing = v;
                }
            }
        }
        _ => {}
    }
}

fn font_region_mut<'a>(overrides: &'a mut StyleOverrides, region: &str) -> &'a mut FontRegionSettings {
    let slot = if region == "panel" {
        &mut overrides.font_panel
    } else {
        &mut overrides.font_popup
    };
    slot.get_or_insert_with(FontRegionSettings::default)
}

fn effective_font_role(settings: &FontRegionSettings, role: &str) -> FontRole {
    if settings.shared || role == "title" { FontRole::Title } else { FontRole::Body }
}

fn mirror_shared(settings: &mut FontRegionSettings) {
    if settings.shared {
        settings.body_main = settings.title_main.clone();
        settings.body_fallbacks = settings.title_fallbacks.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_builds() {
        for scenario in SCENARIOS {
            let backend = MockBackend::new(scenario);
            let snap = backend.snapshot();
            assert!(snap.ready, "scenario {scenario} should be ready");
            assert!(!snap.config.values.is_empty());
        }
    }

    #[test]
    fn normal_merges_same_app_notifications() {
        let backend = MockBackend::new("normal");
        let snap = backend.snapshot();
        assert_eq!(snap.notifications.len(), 3);
        let (cards, _) = crate::widgets::common::popup_cards(&snap.notifications, 4);
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().any(|c| c.count == 2));
    }

    #[test]
    fn full_scenario_overflows_the_popup_limit() {
        let backend = MockBackend::new("full");
        let snap = backend.snapshot();
        assert_eq!(snap.notifications.len(), 30);
        let (cards, hidden) = crate::widgets::common::popup_cards(&snap.notifications, 4);
        assert_eq!(cards.len(), 4);
        assert_eq!(hidden, 6);
    }

    #[test]
    fn history_scenario_groups_collapse_and_drill_down() {
        let backend = MockBackend::new("history");
        let snap = backend.snapshot();
        assert!(snap.history.open);
        assert!(snap.history.total >= 40);
        assert!(snap.history.rows.iter().any(|r| r.header && r.collapsed && r.count > 3));
        assert_eq!(snap.history.rows[0].index, 0);
        assert!(snap.history.rows.iter().enumerate().all(|(i, r)| r.index == i));
        backend.send(Command::HistoryGroup("Firefox".into()));
        let snap = backend.snapshot();
        assert_eq!(snap.history.group_filter, "Firefox");
        assert!(snap.history.rows.iter().all(|r| !r.header && r.app_name == "Firefox"));
        backend.send(Command::ShowAllHistory);
        let snap = backend.snapshot();
        assert!(snap.history.group_filter.is_empty());
        assert!(snap.history.rows.iter().any(|r| r.header));
    }

    #[test]
    fn history_200_capacity() {
        let backend = MockBackend::new("history200");
        let snap = backend.snapshot();
        assert_eq!(snap.history.total, 200);
        assert!(snap.history.row_count <= 200);
    }

    #[test]
    fn history_toggle_group_expands() {
        let backend = MockBackend::new("history");
        let snap = backend.snapshot();
        let collapsed_before = snap.history.rows.iter().filter(|r| r.header && r.collapsed).count();
        backend.send(Command::HistoryToggleGroup("Firefox".into()));
        let snap = backend.snapshot();
        let collapsed_after = snap.history.rows.iter().filter(|r| r.header && r.collapsed).count();
        assert!(collapsed_after < collapsed_before);
        assert!(snap.history.rows.iter().any(|r| !r.header && r.app_name == "Firefox"));
    }

    #[test]
    fn history_search_and_clear() {
        let backend = MockBackend::new("history");
        backend.send(Command::HistorySearch("alice".into()));
        let snap = backend.snapshot();
        assert!(snap.history.match_count > 0);
        assert!(snap.history.match_count < snap.history.total);
        assert!(snap.history.rows.iter().all(|r| r.header || r.summary.to_lowercase().contains("alice") || r.body.to_lowercase().contains("alice") || r.app_name.to_lowercase().contains("alice")));
        backend.send(Command::HistoryClear);
        let snap = backend.snapshot();
        assert_eq!(snap.history.total, 0);
        assert!(snap.history.rows.is_empty());
    }

    #[test]
    fn history_remove_and_activate() {
        let backend = MockBackend::new("history");
        let snap = backend.snapshot();
        let row = snap.history.rows.iter().find(|r| !r.header).cloned().unwrap();
        let total = snap.history.total;
        backend.send(Command::HistoryRemove(row.index));
        assert_eq!(backend.snapshot().history.total, total - 1);
        let snap = backend.snapshot();
        let row = snap.history.rows.iter().find(|r| !r.header).cloned().unwrap();
        backend.send(Command::HistoryActivate(row.index));
        let snap = backend.snapshot();
        assert!(!snap.history.open);
        assert_eq!(snap.history.total, total - 2);
    }

    #[test]
    fn history_clear_group_removes_app() {
        let backend = MockBackend::new("history");
        backend.send(Command::HistoryClearGroup("Spotify".into()));
        let snap = backend.snapshot();
        assert!(!snap.history.rows.iter().any(|r| r.app_name == "Spotify"));
    }

    #[test]
    fn dismiss_actions_and_reply() {
        let backend = MockBackend::new("normal");
        backend.send(Command::Dismiss(1));
        let snap = backend.snapshot();
        assert_eq!(snap.notifications.len(), 2);
        backend.send(Command::InvokeAction { id: 2, key: "0".into() });
        assert_eq!(backend.snapshot().notifications.len(), 1);
        backend.send(Command::Reply { id: 3, text: "yes".into() });
        assert!(backend.snapshot().notifications.is_empty());
        assert!(backend.commands().contains(&Command::Reply { id: 3, text: "yes".into() }));
    }

    #[test]
    fn snooze_and_cancel() {
        let backend = MockBackend::new("normal");
        backend.send(Command::SnoozeWithMinutes { id: 1, minutes: 5 });
        let snap = backend.snapshot();
        assert_eq!(snap.snoozed.len(), 1);
        assert_eq!(snap.snoozed_count, 1);
        assert!(snap.notifications.iter().all(|n| n.id != 1));
        backend.send(Command::CancelSnooze(0));
        let snap = backend.snapshot();
        assert!(snap.snoozed.is_empty());
        assert_eq!(snap.snoozed_count, 0);
    }

    #[test]
    fn dnd_and_osd() {
        let backend = MockBackend::new("normal");
        backend.send(Command::SetDnd(true));
        assert!(backend.snapshot().do_not_disturb);
        backend.send(Command::SetVolume(75));
        let snap = backend.snapshot();
        let osd = snap.osd.expect("osd after volume change");
        assert_eq!(osd.kind, "volume");
        assert_eq!(osd.value, 75);
        assert_eq!(osd.percent, Some(75));
        assert_eq!(backend.extras().volume.unwrap().value, 75);
        backend.send(Command::ClearOsd);
        assert!(backend.snapshot().osd.is_none());
    }

    #[test]
    fn config_edit_validate_delete_and_do_not_disturb_rejected() {
        let backend = MockBackend::new("normal");
        backend.send(Command::EditConfig { section: "Notifications".into(), key: "Timeout".into(), value: "5000".into() });
        let snap = backend.snapshot();
        assert_eq!(snap.config.values["Notifications"]["Timeout"], "5000");
        assert_eq!(snap.config.user_values["Notifications"]["Timeout"], "5000");
        assert!(backend.extras().config_error.is_none());
        let rev = snap.config.revision;
        backend.send(Command::EditConfig { section: "Notifications".into(), key: "Timeout".into(), value: "not-a-number".into() });
        let snap = backend.snapshot();
        assert_eq!(snap.config.revision, rev);
        assert_eq!(snap.config.values["Notifications"]["Timeout"], "5000");
        assert!(backend.extras().config_error.is_some());
        backend.send(Command::DeleteConfigKey { section: "Notifications".into(), key: "Timeout".into() });
        let snap = backend.snapshot();
        assert_eq!(snap.config.values["Notifications"]["Timeout"], "6000");
        assert!(!snap.config.user_values.get("Notifications").map(|m| m.contains_key("Timeout")).unwrap_or(false));
        // DoNotDisturb must never be writable through the configuration view.
        backend.send(Command::EditConfig { section: "Notifications".into(), key: "DoNotDisturb".into(), value: "true".into() });
        let snap = backend.snapshot();
        assert!(!snap.config.user_values.get("Notifications").map(|m| m.contains_key("DoNotDisturb")).unwrap_or(false));
        assert!(!snap.config.values.get("Notifications").map(|m| m.contains_key("DoNotDisturb")).unwrap_or(false));
    }

    #[test]
    fn config_scale_bounds_and_language_switch() {
        let backend = MockBackend::new("normal");
        backend.send(Command::EditConfig { section: "Appearance".into(), key: "Scale".into(), value: "3.0".into() });
        assert!(backend.extras().config_error.is_some());
        backend.send(Command::EditConfig { section: "Appearance".into(), key: "Scale".into(), value: "0.5".into() });
        assert!(backend.extras().config_error.is_some());
        backend.send(Command::EditConfig { section: "Appearance".into(), key: "Scale".into(), value: "1.25".into() });
        assert!(backend.extras().config_error.is_none());
        assert_eq!(backend.snapshot().config.values["Appearance"]["Scale"], "1.25");
        backend.send(Command::EditConfig { section: "Notifications".into(), key: "Language".into(), value: "zh_CN".into() });
        assert_eq!(backend.snapshot().config.language, "zh_CN");
        let style = crate::style::UiStyle::from_snapshot(&backend.snapshot(), &backend.style_overrides());
        assert!((style.scale - 1.25).abs() < 1e-9);
        let i18n = crate::i18n::I18n::from_snapshot(&backend.snapshot());
        assert_eq!(i18n.lang, notihub_core::i18n::Lang::ZhCn);
    }

    #[test]
    fn theme_style_and_font_commands() {
        let backend = MockBackend::new("theme");
        let snap = backend.snapshot();
        let style = crate::style::UiStyle::from_snapshot(&snap, &backend.style_overrides());
        assert_eq!(style.theme_name, "nord");
        backend.send(Command::SetThemeStyle { key: "accent".into(), value: "#00ff00".into() });
        let snap = backend.snapshot();
        let style = crate::style::UiStyle::from_snapshot(&snap, &backend.style_overrides());
        assert_eq!(style.theme_values.get("accent").map(String::as_str), Some("#00ff00"));
        backend.send(Command::SetThemeStyle { key: "accent".into(), value: "not-a-colour".into() });
        assert!(backend.extras().config_error.is_some());
        backend.send(Command::SetFont { region: "popup".into(), role: "title".into(), field: "size".into(), value: "28".into() });
        let snap = backend.snapshot();
        let style = crate::style::UiStyle::from_snapshot(&snap, &backend.style_overrides());
        assert_eq!(style.font_popup.title_size, 28);
        backend.send(Command::SetFont { region: "panel".into(), role: "body".into(), field: "size".into(), value: "999".into() });
        assert!(backend.extras().config_error.is_some());
    }

    #[test]
    fn legacy_hint_dismiss_and_test_notification() {
        let backend = MockBackend::new("config");
        let snap = backend.snapshot();
        assert!(!snap.legacy_hints.is_empty());
        let id = snap.legacy_hints[0].id.clone();
        backend.send(Command::DismissLegacyHint(id));
        assert!(backend.snapshot().legacy_hints.len() < snap.legacy_hints.len());
        let before = backend.snapshot().notifications.len();
        backend.send(Command::TestNotification);
        assert_eq!(backend.snapshot().notifications.len(), before + 1);
    }

    #[test]
    fn levels_media_and_buttons() {
        let backend = MockBackend::new("normal");
        backend.send(Command::SetMic(55));
        assert_eq!(backend.extras().microphone.unwrap().value, 55);
        backend.send(Command::SetMuted { kind: LevelKind::Volume, muted: true });
        assert!(backend.extras().volume.unwrap().muted);
        let old = backend.extras().mpris.unwrap().playback;
        backend.send(Command::Media(MediaAction::PlayPause));
        assert_ne!(backend.extras().mpris.unwrap().playback, old);
        backend.send(Command::ActivateButton("wifi".into()));
        let wifi = backend.extras().buttons.into_iter().find(|b| b.id == "wifi").unwrap();
        assert!(!wifi.active);
    }

    #[test]
    fn zh_cn_scenario_sets_language() {
        let backend = MockBackend::new("zh_CN");
        assert_eq!(backend.snapshot().config.language, "zh_CN");
    }

    #[test]
    fn read_only_config_reports_error_and_keeps_values() {
        let backend = MockBackend::new("normal");
        if let Ok(mut inner) = backend.inner.lock() {
            inner.snapshot.config.writable = false;
        }
        backend.send(Command::EditConfig { section: "Appearance".into(), key: "Scale".into(), value: "1.2".into() });
        let snap = backend.snapshot();
        assert!(snap.config.user_values.get("Appearance").and_then(|m| m.get("Scale")).is_none());
    }
}
