// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Bridge between the daemon handle and the iced interface, plus the
//! optional desktop integrations (OSD monitor, lock-key watcher, tray item
//! and global shortcuts).
//!
//! The binary owns the [`Daemon`](crate::Daemon), calls [`Adapter::start`]
//! and hands the adapter to `notihub_ui::run`. All blocking work (D-Bus
//! commands, file writes, status polling) happens on the adapter worker
//! thread so the 16 ms UI loop never blocks.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notihub_core::font::FontConfig;
use notihub_core::i18n::{Lang, Language};
use notihub_core::paths;
use notihub_core::theme::{ThemeConfig, ThemePaths};
use notihub_extras::lock::LockWatcher;
use notihub_extras::osd::{OsdCallback, OsdEvent, OsdMonitor};
use notihub_extras::shortcuts::{ShortcutCallback, ShortcutEvent, ShortcutService};
use notihub_extras::tray::{TrayAction, TrayCallback, TrayConfig, TrayHandle, TrayService};
use notihub_system::{LevelKind as SysLevelKind, MediaAction as SysMediaAction, SystemMonitor};
use notihub_ui::model::{
    Command, ControlButton, ControlExtras, LevelKind, LevelState, MediaAction, MprisState,
    UiConfigState, UiHistory, UiHistoryRow, UiJob, UiNotification, UiOsd, UiSnoozed, UISnapshot,
    LegacyHint,
};
use notihub_ui::backend::AppEntryInfo;
use notihub_ui::Backend;

use crate::handle::DaemonHandle;
use crate::ui as dui;
use crate::settings::ModuleSwitches;
use crate::settings::DaemonConfig;

type SharedExtras = Arc<Mutex<ControlExtras>>;

struct SnapshotCache {
    rx: tokio::sync::watch::Receiver<u64>,
    snapshot: UISnapshot,
}

impl SnapshotCache {
    fn new(handle: &DaemonHandle) -> Self {
        let mut rx = handle.subscribe();
        let _ = rx.borrow_and_update();
        Self { rx, snapshot: convert_snapshot(handle.snapshot()) }
    }

    fn refresh(&mut self, handle: &DaemonHandle) -> UISnapshot {
        let changed = self.rx.has_changed().unwrap_or(false);
        if std::env::var_os("NOTIHUB_UI_DIAG").is_some() {
            eprintln!("adapter-diag refresh changed={} cur_rev={} handle_notifs={}", changed, self.snapshot.revision, handle.snapshot().notifications.len());
        }
        if self.rx.has_changed().unwrap_or(false) {
            let _ = self.rx.borrow_and_update();
            self.snapshot = convert_snapshot(handle.snapshot());
            log::info!("adapter: snapshot refresh rev={} notifications={} limit={:?} sections={:?}", self.snapshot.revision, self.snapshot.notifications.len(), self.snapshot.config.values.get("Notifications").and_then(|g| g.get("Limit")), self.snapshot.config.values.keys().collect::<Vec<_>>());
        }
        self.snapshot.clone()
    }
}

fn convert_snapshot(snap: dui::UISnapshot) -> UISnapshot {
    match serde_json::to_value(&snap).ok().and_then(|v| serde_json::from_value(v).ok()) {
        Some(ui) => ui,
        None => UISnapshot::default(),
    }
}

/// Services that must stay alive for as long as the interface runs.
#[derive(Default)]
pub struct Services {
    osd: Option<OsdMonitor>,
    lock: Option<LockWatcher>,
    tray: Option<TrayService>,
    shortcuts: Option<ShortcutService>,
}

impl Drop for Services {
    fn drop(&mut self) {
        if let Some(osd) = self.osd.take() {
            osd.stop();
        }
        if let Some(mut lock) = self.lock.take() {
            lock.stop();
        }
        if let Some(shortcuts) = self.shortcuts.take() {
            shortcuts.stop();
        }
        // TrayService stops its watcher thread when dropped.
        self.tray.take();
    }
}

/// Interface backend backed by a live daemon handle.
pub struct Adapter {
    handle: DaemonHandle,
    cache: Arc<Mutex<SnapshotCache>>,
    monitor: SystemMonitor,
    extras: SharedExtras,
    tx: Sender<Command>,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Adapter {
    /// Build the adapter, start the enabled desktop integrations and the
    /// worker thread. The returned [`Services`] value must be kept alive.
    pub fn start(handle: DaemonHandle) -> std::io::Result<(Arc<Adapter>, Services)> {
        let cache = Arc::new(Mutex::new(SnapshotCache::new(&handle)));
        let initial = cache.lock().unwrap().snapshot.clone();
        let modules = modules_from_values(&initial.config.values);
        let monitor = SystemMonitor::start();
        let extras = Arc::new(Mutex::new(initial_extras(&monitor)));
        let (tx, rx) = mpsc::channel::<Command>();
        let mut services = Services::default();

        let lang_provider = {
            let handle = handle.clone();
            Arc::new(move || language_of_snapshot(&handle.snapshot().config.language))
        };

        if modules.osd {
            let cb = {
                let handle = handle.clone();
                Arc::new(move |event: OsdEvent| apply_osd(&handle, event)) as OsdCallback
            };
            match OsdMonitor::start_with_lang(cb, lang_provider.clone()) {
                Ok(monitor) => services.osd = Some(monitor),
                Err(err) => log::warn!("osd: monitor unavailable: {err}"),
            }
        }

        if modules.lock_keys {
            let cb = {
                let handle = handle.clone();
                Arc::new(move |event: OsdEvent| apply_osd(&handle, event))
            };
            services.lock = Some(LockWatcher::start_with_lang(
                cb,
                lang_provider.clone(),
                notihub_extras::lock::LockPaths::default(),
                notihub_extras::lock::POLL_INTERVAL,
            ));
        }

        let mut tray_handle: Option<TrayHandle> = None;
        if modules.notification_centre {
            let cfg = tray_config_from_snapshot(&initial);
            let cb = {
                let handle = handle.clone();
                Arc::new(move |action: TrayAction| match action {
                    TrayAction::ToggleDnd(value) => {
                        handle.set_dnd(value);
                    }
                    TrayAction::OpenCentre => handle.open_history(),
                    TrayAction::ClearAll => handle.history_clear(),
                    TrayAction::Activate => handle.toggle_history(),
                }) as TrayCallback
            };
            match TrayService::start_with(cfg, cb) {
                Ok(service) => {
                    tray_handle = Some(service.handle());
                    services.tray = Some(service);
                }
                Err(err) => log::warn!("tray: unavailable: {err}"),
            }
        }

        {
            let handle = handle.clone();
            let cb = Arc::new(move |event: ShortcutEvent| match event {
                ShortcutEvent::ToggleDnd => {
                    handle.toggle_dnd();
                }
                ShortcutEvent::ToggleHistory => handle.toggle_history(),
            }) as ShortcutCallback;
            match ShortcutService::start(cb) {
                Ok(Some(service)) => services.shortcuts = Some(service),
                Ok(None) => log::info!(
                    "shortcuts: KGlobalAccel not available; bind notihubctl commands in the compositor"
                ),
                Err(err) => log::warn!("shortcuts: unavailable: {err}"),
            }
        }

        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            handle: handle.clone(),
            monitor: monitor.clone(),
            cache: cache.clone(),
            extras: extras.clone(),
            tray: tray_handle,
            buttons: Vec::new(),
            button_state: ButtonRuntime::default(),
            config_error: None,
            last_hovered: None,
            prev_power: String::new(),
            dirty: true,
            last_revision: u64::MAX,
            next_poll_at: Some(Instant::now()),
            last_snapshot: initial,
        };
        let worker_stop = stop.clone();
        let join = thread::Builder::new()
            .name("notihub-adapter".into())
            .spawn(move || worker.run(rx, worker_stop))?;

        let adapter = Arc::new(Adapter {
            handle,
            cache,
            monitor,
            extras,
            tx,
            stop,
            worker: Mutex::new(Some(join)),
        });
        Ok((adapter, services))
    }

    /// Latest snapshot, refreshing the cached copy when the daemon bumps its
    /// revision counter.
    fn latest(&self) -> UISnapshot {
        let mut cache = self.cache.lock().unwrap();
        cache.refresh(&self.handle)
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.worker.lock().unwrap().take() {
            let _ = join.join();
        }
    }
}

impl Backend for Adapter {
    fn snapshot(&self) -> UISnapshot {
        self.latest()
    }

    fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    fn shutdown_requested(&self) -> bool {
        self.handle.is_shutdown_requested()
    }

    fn extras(&self) -> ControlExtras {
        self.extras.lock().unwrap().clone()
    }

    /// #19: inject the real desktop application catalog instead of relying on
    /// the UI trait's default implementation.
    fn apps(&self) -> Vec<AppEntryInfo> {
        let mut catalog = notihub_core::apps::AppCatalog::new();
        catalog.reload_desktop_standard();
        catalog
            .applications()
            .iter()
            .map(|entry| app_entry_info(entry, "app"))
            .collect()
    }

    /// #19: inject the running user systemd services so the application
    /// management page can list and jump to them.
    fn services(&self) -> Vec<AppEntryInfo> {
        let mut catalog = notihub_core::apps::AppCatalog::new();
        catalog.reload_desktop_standard();
        // #19/#36: query the user manager with the same bounded system call
        // used for other external probes so a wedged systemctl cannot block
        // the caller indefinitely.
        let output = run_system_call("services", || {
            std::process::Command::new("systemctl")
                .args(["--user", "list-units", "--type=service", "--state=running", "--no-legend", "--plain"])
                .output()
        });
        if let Some(Ok(output)) = output {
            if output.status.success() {
                catalog.set_systemd_output(&String::from_utf8_lossy(&output.stdout));
            }
        }
        catalog
            .services()
            .iter()
            .map(|entry| app_entry_info(entry, "service"))
            .collect()
    }
}

fn app_entry_info(entry: &notihub_core::apps::AppEntry, kind: &str) -> AppEntryInfo {
    AppEntryInfo {
        kind: kind.to_string(),
        name: entry.name.clone(),
        id: entry.id.clone(),
        detail: entry.detail.clone(),
        icon: entry.icon.clone(),
        icon_source: entry.icon_source.clone().unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Callbacks from desktop integrations
// ---------------------------------------------------------------------------

fn apply_osd(handle: &DaemonHandle, event: OsdEvent) {
    match event {
        OsdEvent::Progress { icon, value, max, text, sound } => {
            handle.show_osd("progress", &icon, &text, value, max, sound.as_deref());
        }
        OsdEvent::Text { icon, text, dim, accent, sound } => {
            if icon.starts_with("lock-") {
                handle.show_lock_osd(&icon, &icon, &text, accent && !dim, sound.as_deref());
            } else {
                handle.show_osd("text", &icon, &text, 0, 0, sound.as_deref());
            }
        }
        OsdEvent::Hide => handle.clear_osd(),
    }
}

fn language_of_snapshot(raw: &str) -> Lang {
    Language::from_config_value(Some(raw)).resolve()
}

fn language_of(snap: &UISnapshot) -> Lang {
    language_of_snapshot(&snap.config.language)
}

fn bool_from(values: &BTreeMap<String, BTreeMap<String, String>>, group: &str, key: &str, default: bool) -> bool {
    match values.get(group).and_then(|g| g.get(key)) {
        Some(v) => match v.trim().to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => true,
            "false" | "off" | "no" | "0" => false,
            _ => default,
        },
        None => default,
    }
}

fn modules_from_values(values: &BTreeMap<String, BTreeMap<String, String>>) -> ModuleSwitches {
    ModuleSwitches {
        notifications: bool_from(values, "Modules", "Notifications", true),
        notification_centre: bool_from(values, "Modules", "NotificationCentre", true),
        osd: bool_from(values, "Modules", "Osd", true),
        lock_keys: bool_from(values, "Modules", "LockKeys", true),
        notifications_enabled: bool_from(values, "Notifications", "Enabled", true),
    }
}

fn tray_config_from_snapshot(snap: &UISnapshot) -> TrayConfig {
    TrayConfig {
        dnd: snap.do_not_disturb,
        unread: snap.history.unread as u32,
        total: snap.history.total as u32,
        badge_enabled: bool_from(&snap.config.values, "Appearance", "TrayBadge", true),
        lang: language_of(snap),
    }
}

fn system_level_to_ui(level: Option<notihub_system::LevelState>) -> Option<LevelState> {
    level.map(|l| LevelState { value: l.value, muted: l.muted })
}

fn initial_extras(monitor: &SystemMonitor) -> ControlExtras {
    let sys = monitor.snapshot();
    ControlExtras {
        title: String::new(),
        mpris: sys.mpris.map(|m| MprisState {
            player: m.player,
            title: m.title,
            artist: m.artist,
            album: m.album,
            playback: m.playback,
            art_url: m.art_url,
            can_play: m.can_play,
            can_pause: m.can_pause,
            can_next: m.can_next,
            can_prev: m.can_prev,
        }),
        volume: system_level_to_ui(sys.volume),
        microphone: system_level_to_ui(sys.microphone),
        brightness: system_level_to_ui(sys.brightness),
        backlight: system_level_to_ui(sys.backlight),
        buttons: Vec::new(),
        buttons_per_row: 0,
        config_error: None,
    }
}

// ---------------------------------------------------------------------------
// Quick buttons (`[Button <name>]`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ButtonDef {
    id: String,
    name: String,
    icon: String,
    label: String,
    tooltip: String,
    command: String,
    action: String,
    order: i32,
    span: u8,
    toggle: bool,
}

fn parse_buttons(values: &BTreeMap<String, BTreeMap<String, String>>) -> Vec<ButtonDef> {
    let mut out = Vec::new();
    for (group, entries) in values {
        let group = group.trim();
        let Some(name) = group.strip_prefix("Button ") else { continue };
        let name = name.trim();
        let get = |key: &str| entries.get(key).map(|v| v.trim().to_string()).unwrap_or_default();
        let icon = get("Icon");
        let label = get("Label");
        let command = get("Command");
        let action = get("Action");
        if (icon.is_empty() && label.is_empty()) || (command.is_empty() && action.is_empty()) {
            log::warn!("buttons: [{group}] is missing Icon/Label or Command/Action; skipped");
            continue;
        }
        let tooltip = {
            let raw = get("Tooltip");
            if raw.is_empty() { name.to_string() } else { raw }
        };
        let order = entries
            .get("Order")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(100);
        let span = entries
            .get("Span")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(1)
            .clamp(1, 10) as u8;
        let toggle = matches!(
            action.as_str(),
            "toggle-dnd" | "toggle-wifi" | "toggle-bluetooth" | "toggle-power-saver"
        );
        let id = if action.is_empty() { name.to_string() } else { format!("{name}:{action}") };
        out.push(ButtonDef {
            id,
            name: name.to_string(),
            icon,
            label,
            tooltip,
            command,
            action,
            order,
            span,
            toggle,
        });
    }
    out.sort_by_key(|b| b.order);
    out
}

fn buttons_per_row(values: &BTreeMap<String, BTreeMap<String, String>>) -> u8 {
    values
        .get("Appearance")
        .and_then(|g| g.get("ButtonsPerRow"))
        .and_then(|v| v.trim().parse::<i32>().ok())
        .unwrap_or(5)
        .clamp(1, 10) as u8
}

#[derive(Debug, Clone, Default)]
struct ButtonRuntime {
    wifi_on: bool,
    bluetooth_on: bool,
    power_profile: String,
}

// ---------------------------------------------------------------------------
// Worker thread
// ---------------------------------------------------------------------------

struct Worker {
    handle: DaemonHandle,
    monitor: SystemMonitor,
    cache: Arc<Mutex<SnapshotCache>>,
    extras: SharedExtras,
    tray: Option<TrayHandle>,
    buttons: Vec<ButtonDef>,
    button_state: ButtonRuntime,
    config_error: Option<String>,
    last_hovered: Option<u32>,
    prev_power: String,
    dirty: bool,
    last_revision: u64,
    next_poll_at: Option<Instant>,
    last_snapshot: UISnapshot,
}

impl Worker {
    fn refresh_snapshot(&self) -> UISnapshot {
        let mut cache = self.cache.lock().unwrap();
        cache.refresh(&self.handle)
    }

    fn set_error(&mut self, message: Option<String>) {
        if let Some(msg) = &message {
            log::warn!("config: {msg}");
        }
        self.config_error = message;
        self.dirty = true;
    }

    fn run(mut self, rx: Receiver<Command>, stop: Arc<AtomicBool>) {
        let mut disconnected = false;
        while !stop.load(Ordering::Relaxed) {
            // Drain queued commands without blocking.
            loop {
                match rx.try_recv() {
                    Ok(cmd) => {
                        self.exec(cmd);
                        self.dirty = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if disconnected {
                break;
            }
            if !self.dirty {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(cmd) => {
                        self.exec(cmd);
                        self.dirty = true;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let snap = self.refresh_snapshot();
            let revision_changed = snap.revision != self.last_revision;
            self.last_snapshot = snap.clone();
            if revision_changed {
                self.last_revision = snap.revision;
                self.buttons = parse_buttons(&snap.config.values);
                self.sync_tray(&snap);
                self.dirty = true;
            }
            let poll_due = self.next_poll_at.map(|t| Instant::now() >= t).unwrap_or(true);
            if poll_due {
                let changed = self.poll_statuses();
                if changed {
                    self.dirty = true;
                }
                self.next_poll_at = Some(Instant::now() + Duration::from_secs(2));
            }
            if revision_changed || self.dirty {
                self.update_extras(&snap);
                self.dirty = false;
            }
        }
    }

    fn sync_tray(&self, snap: &UISnapshot) {
        let Some(tray) = &self.tray else { return };
        tray.set_dnd(snap.do_not_disturb);
        tray.set_unread(snap.history.unread as u32);
        tray.set_total(snap.history.total as u32);
        tray.set_badge_enabled(bool_from(&snap.config.values, "Appearance", "TrayBadge", true));
        tray.set_language(language_of(snap));
    }

    fn update_extras(&self, snap: &UISnapshot) {
        let sys = self.monitor.snapshot();
        let mut control: Vec<ControlButton> = self
            .buttons
            .iter()
            .map(|def| {
                let active = match def.action.as_str() {
                    "toggle-dnd" => snap.do_not_disturb,
                    "toggle-wifi" => self.button_state.wifi_on,
                    "toggle-bluetooth" => self.button_state.bluetooth_on,
                    "toggle-power-saver" => self.button_state.power_profile == "power-saver",
                    _ => false,
                };
                ControlButton {
                    id: def.id.clone(),
                    icon: def.icon.clone(),
                    label: def.label.clone(),
                    tooltip: def.tooltip.clone(),
                    toggle: def.toggle,
                    active,
                    span: def.span,
                    enabled: true,
                }
            })
            .collect();
        if control.is_empty() {
            // Leave empty: the UI falls back to parsing [Button <name>] itself.
        }
        let mut ex = self.extras.lock().unwrap();
        ex.mpris = sys.mpris.map(|m| MprisState {
            player: m.player,
            title: m.title,
            artist: m.artist,
            album: m.album,
            playback: m.playback,
            art_url: m.art_url,
            can_play: m.can_play,
            can_pause: m.can_pause,
            can_next: m.can_next,
            can_prev: m.can_prev,
        });
        ex.volume = system_level_to_ui(sys.volume);
        ex.microphone = system_level_to_ui(sys.microphone);
        ex.brightness = system_level_to_ui(sys.brightness);
        ex.backlight = system_level_to_ui(sys.backlight);
        ex.buttons = std::mem::take(&mut control);
        ex.buttons_per_row = buttons_per_row(&snap.config.values);
        ex.config_error = self.config_error.clone();
    }

    fn needs_wifi(&self) -> bool { self.buttons.iter().any(|b| b.action == "toggle-wifi") }
    fn needs_bluetooth(&self) -> bool { self.buttons.iter().any(|b| b.action == "toggle-bluetooth") }
    fn needs_power(&self) -> bool { self.buttons.iter().any(|b| b.action == "toggle-power-saver") }

    fn poll_statuses(&mut self) -> bool {
        let mut changed = false;
        if self.needs_wifi() {
            if let Some(out) = run_timeout("nmcli", &["radio", "wifi"]) {
                let on = out.trim() == "enabled";
                if on != self.button_state.wifi_on {
                    self.button_state.wifi_on = on;
                    changed = true;
                }
            }
        }
        if self.needs_bluetooth() {
            if let Some(out) = run_timeout("rfkill", &["list", "bluetooth"]) {
                let out = out.trim();
                let on = !out.is_empty() && !out.contains("Soft blocked: yes");
                if on != self.button_state.bluetooth_on {
                    self.button_state.bluetooth_on = on;
                    changed = true;
                }
            }
        }
        if self.needs_power() {
            if let Some(profile) = query_power_profile() {
                if profile != self.button_state.power_profile {
                    self.button_state.power_profile = profile;
                    changed = true;
                }
            }
        }
        changed
    }

    fn schedule_poll(&mut self, delay: Duration) {
        let at = Instant::now() + delay;
        self.next_poll_at = Some(match self.next_poll_at {
            Some(existing) if existing < at => existing,
            _ => at,
        });
    }

    fn exec(&mut self, cmd: Command) {
        match cmd {
            Command::Dismiss(id) => { self.handle.dismiss(id); }
            Command::DismissAll => { self.handle.dismiss_all(); }
            Command::InvokeAction { id, key } => { self.handle.invoke_action(id, &key); }
            Command::DefaultAction(id) => { self.handle.default_action(id); }
            Command::Reply { id, text } => { self.handle.send_reply(id, &text); }
            Command::SetDnd(value) => { self.handle.set_dnd(value); }
            Command::SetHovered { id, hovered } => {
                if hovered {
                    self.last_hovered = Some(id);
                    self.handle.set_hovered(Some(id));
                } else if self.last_hovered == Some(id) {
                    self.last_hovered = None;
                    self.handle.set_hovered(None);
                }
            }
            Command::SetPanelHovered(_) => {}
            Command::ToggleHistory => self.handle.toggle_history(),
            Command::OpenHistory => self.handle.open_history(),
            Command::CloseHistory => self.handle.hide_history(),
            Command::SetHistoryOpen(open) => self.handle.set_history_panel(open),
            Command::HistorySearch(text) => self.handle.history_search(&text),
            Command::HistoryClear => self.handle.history_clear(),
            Command::HistoryRemove(row) => { self.handle.history_remove(row); }
            Command::HistoryActivate(row) => { self.handle.history_activate(row); }
            Command::HistoryGroup(key) => self.handle.history_show_group(&key, false),
            Command::HistoryClearGroup(key) => self.handle.history_clear_group(&key),
            Command::HistoryToggleGroup(key) => self.handle.history_toggle_group(&key),
            Command::ShowAllHistory => {
                self.handle.history_clear_filter();
                self.handle.history_set_group_filter(None);
            }
            Command::Snooze(id) => { self.handle.snooze(id, None); }
            Command::SnoozeWithMinutes { id, minutes } => {
                let minutes = minutes.clamp(1, i32::MAX as i64) as i32;
                self.handle.snooze(id, Some(minutes));
            }
            Command::CancelSnooze(index) => { self.handle.cancel_snooze(index); }
            Command::ReloadConfig => {
                self.handle.config_reload();
                self.set_error(None);
            }
            Command::EditConfig { section, key, value } => {
                match self.handle.set_config_value(&section, &key, &value) {
                    Ok(()) => self.set_error(None),
                    Err(err) => self.set_error(Some(err)),
                }
            }
            Command::DeleteConfigKey { section, key } => {
                match self.handle.delete_config_key(&section, &key) {
                    Ok(()) => self.set_error(None),
                    Err(err) => self.set_error(Some(err)),
                }
            }
            Command::DismissLegacyHint(id) => { self.handle.dismiss_legacy_hint(&id); }
            Command::ClearOsd => self.handle.clear_osd(),
            Command::SetVolume(value) => {
                let monitor = self.monitor.clone();
                let value = value.clamp(0, 100);
                run_system_call("volume", move || {
                    monitor.set_level(SysLevelKind::Volume, value);
                });
            }
            Command::SetMic(value) => {
                let monitor = self.monitor.clone();
                let value = value.clamp(0, 100);
                run_system_call("microphone", move || {
                    monitor.set_level(SysLevelKind::Microphone, value);
                });
            }
            Command::SetBrightness(value) => {
                let monitor = self.monitor.clone();
                let value = value.clamp(0, 100);
                run_system_call("brightness", move || {
                    monitor.set_level(SysLevelKind::Brightness, value);
                });
            }
            Command::SetBacklight(value) => {
                let monitor = self.monitor.clone();
                let value = value.clamp(0, 100);
                run_system_call("backlight", move || {
                    monitor.set_level(SysLevelKind::Backlight, value);
                });
            }
            Command::SetMuted { kind, muted } => {
                let kind = match kind {
                    LevelKind::Volume => Some(SysLevelKind::Volume),
                    LevelKind::Microphone => Some(SysLevelKind::Microphone),
                    LevelKind::Brightness | LevelKind::Backlight => None,
                };
                if let Some(kind) = kind {
                    let monitor = self.monitor.clone();
                    run_system_call("mute", move || {
                        monitor.set_muted(kind, muted);
                    });
                }
            }
            Command::Media(action) => {
                let action = match action {
                    MediaAction::PlayPause => SysMediaAction::PlayPause,
                    MediaAction::Next => SysMediaAction::Next,
                    MediaAction::Previous => SysMediaAction::Previous,
                    MediaAction::Stop => SysMediaAction::Stop,
                };
                let monitor = self.monitor.clone();
                run_system_call("media", move || {
                    monitor.media(action);
                });
            }
            Command::ActivateButton(id) => self.activate_button(&id),
            Command::ControlCall { method, args } => {
                log::debug!("ui: ignoring ControlCall {method} {args:?}");
            }
            Command::TestNotification => { self.handle.test_notification(); }
            Command::RestartDaemon => {
                if !self.handle.config_restart() {
                    self.set_error(Some("Failed to restart notiHub".into()));
                }
            }
            Command::SetThemeStyle { key, value } => {
                let mut theme = ThemeConfig::with_user_config(
                    paths::user_config_file(),
                    ThemePaths::default(),
                );
                if theme.set_style_value(&key, &value) {
                    self.set_error(None);
                } else {
                    self.set_error(Some(theme.error().to_string()));
                }
            }
            Command::SetFont { region, role, field, value } => {
                let mut fonts = FontConfig::new(paths::user_fonts_file());
                // #8: a corrupt/unreadable or read-only fonts.json must not
                // be overwritten and its load error must not be cleared.
                if !fonts.is_loaded() || !fonts.can_write() {
                    self.font_error(&fonts);
                    return;
                }
                let ok = match field.as_str() {
                    "shared" => {
                        let shared = matches!(
                            value.trim().to_ascii_lowercase().as_str(),
                            "true" | "on" | "yes" | "1"
                        );
                        fonts.set_shared(&region, shared)
                    }
                    "main" => fonts.set_main_font(&region, &role, &value),
                    "size" => match value.trim().parse::<i32>() {
                        Ok(size) => fonts.set_font_size(&region, &role, size),
                        Err(_) => {
                            self.set_error(Some(format!("Invalid font size: {value}")));
                            return;
                        }
                    },
                    "weight" => match value.trim().parse::<i32>() {
                        Ok(weight) => fonts.set_font_weight(&region, &role, weight),
                        Err(_) => {
                            self.set_error(Some(format!("Invalid font weight: {value}")));
                            return;
                        }
                    },
                    "spacing" => match value.trim().parse::<f64>() {
                        Ok(spacing) => fonts.set_letter_spacing(&region, &role, spacing),
                        Err(_) => {
                            self.set_error(Some(format!("Invalid letter spacing: {value}")));
                            return;
                        }
                    },
                    other => {
                        self.set_error(Some(format!("Unknown font field: {other}")));
                        return;
                    }
                };
                if ok {
                    self.set_error(None);
                } else {
                    let msg = fonts.error_message().trim().to_string();
                    self.set_error(Some(if msg.is_empty() { "Font update failed".into() } else { msg }));
                }
            }
            Command::SetAppSetting { app, field, value } => {
                match self.handle.set_app_setting(&app, &field, &value) {
                    Ok(()) => self.set_error(None),
                    Err(err) => self.set_error(Some(err)),
                }
            }
            Command::AddFontFallback { region, role, family } => {
                let mut fonts = FontConfig::new(paths::user_fonts_file());
                if !fonts.is_loaded() || !fonts.can_write() {
                    self.font_error(&fonts);
                    return;
                }
                if fonts.add_fallback_font(&region, &role, &family) {
                    self.set_error(None);
                } else {
                    self.font_error(&fonts);
                }
            }
            Command::RemoveFontFallback { region, role, index } => {
                let mut fonts = FontConfig::new(paths::user_fonts_file());
                if !fonts.is_loaded() || !fonts.can_write() {
                    self.font_error(&fonts);
                    return;
                }
                if fonts.remove_fallback_font(&region, &role, index) {
                    self.set_error(None);
                } else {
                    self.font_error(&fonts);
                }
            }
            Command::MoveFontFallback { region, role, from, to } => {
                let mut fonts = FontConfig::new(paths::user_fonts_file());
                if !fonts.is_loaded() || !fonts.can_write() {
                    self.font_error(&fonts);
                    return;
                }
                if fonts.move_fallback_font(&region, &role, from, to) {
                    self.set_error(None);
                } else {
                    self.font_error(&fonts);
                }
            }
        }
    }

    fn font_error(&mut self, fonts: &FontConfig) {
        let msg = fonts.error_message().trim().to_string();
        self.set_error(Some(if msg.is_empty() { "Font update failed".into() } else { msg }));
    }

    fn activate_button(&mut self, id: &str) {
        let Some(def) = self.buttons.iter().find(|b| b.id == id).cloned() else {
            log::debug!("buttons: unknown button id {id}");
            return;
        };
        if !def.action.is_empty() {
            self.run_action(&def.action);
        } else if !def.command.is_empty() {
            run_sh(&def.command);
        }
    }

    fn run_action(&mut self, action: &str) {
        match action {
            "toggle-dnd" => {
                self.handle.toggle_dnd();
            }
            "toggle-wifi" => {
                run_sh(if self.button_state.wifi_on {
                    "nmcli radio wifi off"
                } else {
                    "nmcli radio wifi on"
                });
                self.schedule_poll(Duration::from_millis(500));
            }
            "toggle-bluetooth" => {
                run_sh(if self.button_state.bluetooth_on {
                    "rfkill block bluetooth"
                } else {
                    "rfkill unblock bluetooth && bluetoothctl power on >/dev/null 2>&1 || true"
                });
                self.schedule_poll(Duration::from_millis(500));
            }
            "toggle-power-saver" => {
                let now = self.button_state.power_profile.clone();
                let target = if now == "power-saver" {
                    if self.prev_power.is_empty() { "balanced".to_string() } else { self.prev_power.clone() }
                } else {
                    self.prev_power = now;
                    "power-saver".to_string()
                };
                set_power_profile(&target);
                self.schedule_poll(Duration::from_millis(500));
            }
            "clear-all" => self.handle.history_clear(),
            "lock" => run_sh(
                "loginctl lock-session 2>/dev/null || hyprlock 2>/dev/null || swaylock 2>/dev/null || qdbus6 org.kde.screensaver /ScreenSaver Lock",
            ),
            "reboot" => run_sh("systemctl reboot"),
            "poweroff" => run_sh("systemctl poweroff"),
            "logout" => run_sh("loginctl terminate-session \"$XDG_SESSION_ID\""),
            other => log::warn!("buttons: unknown action {other}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

fn run_timeout(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("timeout")
        .arg("1")
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Upper bound for a single blocking system probe/command issued by the
/// adapter worker. The underlying wpctl/brightnessctl/playerctl calls can
/// hang on a wedged compositor or D-Bus service; never let that stall the
/// command queue indefinitely (#36).
const SYSTEM_CALL_TIMEOUT: Duration = Duration::from_secs(1);

fn run_system_call<T: Send + 'static>(
    label: &'static str,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    let spawned = thread::Builder::new()
        .name(format!("notihub-sys-{label}"))
        .spawn(move || {
            let _ = tx.send(f());
        });
    if let Err(err) = spawned {
        log::warn!("system call {label}: could not spawn worker: {err}");
        return None;
    }
    match rx.recv_timeout(SYSTEM_CALL_TIMEOUT) {
        Ok(value) => Some(value),
        Err(RecvTimeoutError::Timeout) => {
            log::warn!("system call {label}: timed out after {:?}", SYSTEM_CALL_TIMEOUT);
            None
        }
        Err(RecvTimeoutError::Disconnected) => {
            log::warn!("system call {label}: worker exited without result");
            None
        }
    }
}

fn run_sh(command: &str) {
    if let Err(err) = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        log::warn!("buttons: could not run command: {err}");
    }
}

const POWER_SERVICES: [(&str, &str); 2] = [
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
];

fn query_power_profile() -> Option<String> {
    for (service, path) in POWER_SERVICES {
        let Some(out) = run_timeout(
            "busctl",
            &[
                "get-property",
                service,
                path,
                service,
                "ActiveProfile",
            ],
        ) else {
            continue;
        };
        let value = out.trim().trim_matches('"').to_string();
        let value = value.rsplit(' ').next().unwrap_or("").trim_matches('"').to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

fn set_power_profile(profile: &str) {
    for (service, path) in POWER_SERVICES {
        let out = std::process::Command::new("timeout")
            .args([
                "1",
                "busctl",
                "set-property",
                service,
                path,
                service,
                "ActiveProfile",
                "s",
                profile,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if matches!(out, Ok(s) if s.success()) {
            return;
        }
    }
    log::warn!("buttons: could not set power profile {profile}");
}

// ---------------------------------------------------------------------------
// Binary entry point
// ---------------------------------------------------------------------------

/// Full `notihub` process: daemon + optional iced interface + integrations.
/// Returns the process exit code.
pub fn run_notihub(ui_allowed: bool) -> i32 {
    crate::daemon::install_signal_handlers();
    let mut daemon = match crate::Daemon::start(DaemonConfig::default()) {
        Ok(daemon) => daemon,
        Err(err) => {
            eprintln!("notihub: {err}");
            return 1;
        }
    };
    let handle = daemon.handle();
    let shutdown_handle = handle.clone();
    let (adapter, _services) = match Adapter::start(handle) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("notihub: adapter: {err}");
            daemon.shutdown();
            return 1;
        }
    };
    let has_display = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("WAYLAND_SOCKET").is_some();
    if ui_allowed && has_display {
        // SIGTERM/SIGINT only set an atomic in the handler. This watcher turns
        // it into daemon shutdown; the UI event loop polls the same flag and
        // exits, so the main thread reaches daemon.shutdown() and flushes
        // debounced history before the process terminates (#17 follow-up).
        let watcher_handle = shutdown_handle.clone();
        let _ = thread::Builder::new()
            .name("notihub-shutdown".into())
            .spawn(move || {
                while !crate::daemon::stop_requested() && !watcher_handle.is_shutdown_requested() {
                    thread::sleep(Duration::from_millis(25));
                }
                watcher_handle.shutdown();
            });
        let result = notihub_ui::run(adapter.clone());
        if let Err(err) = result {
            log::error!("ui: {err}");
            eprintln!("notihub: ui: {err}");
        }
    } else {
        if ui_allowed {
            log::info!("notihub: no Wayland display; running headless");
        }
        while !crate::daemon::stop_requested() && !shutdown_handle.is_shutdown_requested() {
            thread::sleep(Duration::from_millis(25));
        }
    }
    drop(adapter);
    daemon.shutdown();
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::tests::test_shared;
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvGuard {
        saved: Vec<(&'static str, Option<OsString>)>,
    }

    impl EnvGuard {
        fn set(pairs: &[(&'static str, OsString)]) -> Self {
            let mut saved = Vec::new();
            for (key, value) in pairs {
                saved.push((*key, std::env::var_os(key)));
                std::env::set_var(key, value);
            }
            Self { saved }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (key, old) in self.saved.drain(..) {
                match old {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    fn make_worker(tag: &str) -> Worker {
        let shared = test_shared(tag);
        let handle = DaemonHandle::new(shared);
        let cache = Arc::new(Mutex::new(SnapshotCache::new(&handle)));
        let initial = cache.lock().unwrap().snapshot.clone();
        let monitor = SystemMonitor::start();
        let extras = Arc::new(Mutex::new(initial_extras(&monitor)));
        Worker {
            handle,
            monitor,
            cache,
            extras,
            tray: None,
            buttons: Vec::new(),
            button_state: ButtonRuntime::default(),
            config_error: None,
            last_hovered: None,
            prev_power: String::new(),
            dirty: false,
            last_revision: 0,
            next_poll_at: None,
            last_snapshot: initial,
        }
    }

    fn make_adapter(tag: &str) -> Adapter {
        let shared = test_shared(tag);
        let handle = DaemonHandle::new(shared);
        let cache = Arc::new(Mutex::new(SnapshotCache::new(&handle)));
        let monitor = SystemMonitor::start();
        let extras = Arc::new(Mutex::new(initial_extras(&monitor)));
        let (tx, _rx) = mpsc::channel();
        Adapter {
            handle,
            cache,
            monitor,
            extras,
            tx,
            stop: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
        }
    }

    /// #8: a corrupt fonts.json must be rejected without overwriting the file
    /// or clearing the load error.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn corrupt_fonts_file_is_not_overwritten_and_error_is_kept() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "notihub-adapter-fonts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config_home = dir.join("config");
        let fonts_dir = config_home.join("notihub");
        fs::create_dir_all(&fonts_dir).unwrap();
        let corrupt = b"{ this is not valid json";
        fs::write(fonts_dir.join("fonts.json"), corrupt).unwrap();
        let _env = EnvGuard::set(&[
            ("XDG_CONFIG_HOME", config_home.into_os_string()),
            ("HOME", dir.join("home").into_os_string()),
        ]);

        let mut worker = make_worker("issue8-corrupt-fonts");
        assert!(paths::user_fonts_file().starts_with(&fonts_dir));
        worker.exec(Command::SetFont {
            region: "global".into(),
            role: "main".into(),
            field: "size".into(),
            value: "12".into(),
        });
        assert!(worker.config_error.is_some(), "font error must be surfaced");
        assert_eq!(fs::read(fonts_dir.join("fonts.json")).unwrap(), corrupt);

        // Repeating the edit keeps reporting the error instead of silently
        // rebuilding an empty configuration.
        worker.exec(Command::SetFont {
            region: "global".into(),
            role: "main".into(),
            field: "size".into(),
            value: "14".into(),
        });
        assert!(worker.config_error.is_some());
        assert_eq!(fs::read(fonts_dir.join("fonts.json")).unwrap(), corrupt);
    }

    /// #19: the adapter injects running user systemd services as service
    /// entries, so the UI service page can locate them.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn services_backend_injects_systemd_units() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "notihub-adapter-services-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = bin.join("systemctl");
        fs::write(
            &script,
            "#!/bin/sh\nprintf '%s\\n' 'demo.service loaded active running Demo Service' 'notihub.service loaded active running notiHub'\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let old_path = std::env::var_os("PATH").unwrap_or_default();
        let mut path = OsString::from(&bin);
        path.push(":");
        path.push(old_path);
        let data = dir.join("data");
        fs::create_dir_all(&data).unwrap();
        let _env = EnvGuard::set(&[
            ("PATH", path),
            ("XDG_DATA_HOME", data.clone().into_os_string()),
            ("XDG_DATA_DIRS", data.into_os_string()),
            ("XDG_CONFIG_HOME", dir.join("config").into_os_string()),
            ("HOME", dir.join("home").into_os_string()),
        ]);

        let adapter = make_adapter("issue19-services");
        let services = adapter.services();
        let demo = services
            .iter()
            .find(|s| s.id == "demo")
            .expect("fake systemd unit must be injected");
        assert_eq!(demo.kind, "service");
        assert_eq!(demo.name, "Demo Service");
        assert!(services.iter().all(|s| s.id != "notihub"), "own daemon unit excluded");
    }

    /// #36: an external system call that hangs is abandoned at the timeout so
    /// it cannot stall the adapter worker.
    #[test]
    fn hanging_system_call_returns_none_at_timeout() {
        let started = Instant::now();
        let result = run_system_call("test-hang", || {
            thread::sleep(Duration::from_millis(1500));
            7u32
        });
        let elapsed = started.elapsed();
        assert_eq!(result, None);
        assert!(
            elapsed >= Duration::from_millis(900) && elapsed < Duration::from_millis(1500),
            "unexpected timeout duration: {elapsed:?}"
        );
    }
}
