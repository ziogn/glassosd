// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Mutable daemon state shared by the D-Bus objects and the UI handle.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use notihub_core::config::Config;
use notihub_core::history::HistoryModel;
use notihub_core::migration::LegacyNotice;
use notihub_core::model::{ModelSettings, NotificationModel};
use notihub_core::notification::{CloseReason, PORTAL_MASK};
use notihub_core::rules::{CommandPlan, Rules};
use notihub_core::snooze::SnoozeStore;
use notihub_core::sound::{PlayerCache, SoundGate};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use zbus::zvariant::OwnedValue;
use zbus::Connection;

use crate::settings::{DaemonConfig, DaemonSettings, DataPaths, ModuleSwitches};
use crate::ui::{LegacyHint, UiEvent, UiJob, UiOsd, UISnapshot};

/// One active org.freedesktop.Notifications.Inhibit request.
#[derive(Debug, Clone)]
pub struct Inhibition {
    pub cookie: u32,
    pub service: String,
    pub desktop_entry: String,
    pub reason: String,
}

/// One portal notification entry, mirroring C++ PortalServer::Entry.
#[derive(Debug, Clone, Default)]
pub struct PortalEntry {
    pub app_id: String,
    pub portal_id: String,
    pub default_action_name: String,
    pub default_action_target: Option<OwnedValue>,
    pub targets: HashMap<String, OwnedValue>,
    pub action_names: HashMap<String, String>,
    pub reply_action: String,
}

/// Portal bookkeeping shared between the D-Bus portal object and the model
/// event dispatcher.
#[derive(Debug)]
pub struct PortalState {
    pub entries: HashMap<u32, PortalEntry>,
    pub tokens: HashMap<u32, String>,
    pub next_id: u32,
}

impl Default for PortalState {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            tokens: HashMap::new(),
            next_id: PORTAL_MASK + 1,
        }
    }
}

impl PortalState {
    pub fn mint(&mut self, app_id: &str, portal_id: &str) -> (u32, bool) {
        for (id, entry) in &self.entries {
            if entry.app_id == app_id && entry.portal_id == portal_id {
                return (*id, true);
            }
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id <= PORTAL_MASK {
            self.next_id = PORTAL_MASK + 1;
        }
        self.entries.insert(
            id,
            PortalEntry { app_id: app_id.to_string(), portal_id: portal_id.to_string(), ..PortalEntry::default() },
        );
        (id, false)
    }

    pub fn forget(&mut self, id: u32) {
        self.entries.remove(&id);
        self.tokens.remove(&id);
    }
}

/// Persistent one-time legacy notices state (which hints the user dismissed).
#[derive(Debug, Default, Clone)]
pub struct LegacyState {
    pub path: PathBuf,
    pub dismissed: Vec<String>,
}

impl LegacyState {
    pub fn load(path: PathBuf) -> Self {
        let dismissed = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| {
                v.get("dismissed")
                    .and_then(|d| d.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            })
            .unwrap_or_default();
        Self { path, dismissed }
    }

    pub fn is_dismissed(&self, id: &str) -> bool {
        self.dismissed.iter().any(|d| d == id)
    }

    pub fn dismiss(&mut self, id: &str) -> Result<(), String> {
        if !self.is_dismissed(id) {
            self.dismissed.push(id.to_string());
        }
        self.save()
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let body = serde_json::json!({ "dismissed": self.dismissed });
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, format!("{body}\n")).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("rename {}: {e}", self.path.display()))
    }
}

/// All mutable notification/daemon state protected by one mutex.
pub struct State {
    pub config: Config,
    pub settings: DaemonSettings,
    /// Startup-only module switches (never changed by reload; see N5).
    pub modules: ModuleSwitches,
    pub rules: Rules,
    pub model: NotificationModel,
    pub history: HistoryModel,
    pub snooze: SnoozeStore,
    pub legacy_state: LegacyState,
    pub legacy_notices: Vec<LegacyNotice>,
    pub legacy_dismissed: Vec<String>,
    pub sound: SoundGate,
    pub config_revision: u64,
    pub next_id: u32,
    pub inhibitions: Vec<Inhibition>,
    pub next_inhibit: u32,
    pub portal: PortalState,
    pub jobs: BTreeMap<String, UiJob>,
    pub osd: Option<UiOsd>,
    /// Monotonic OSD sequence (0 is reserved for "never shown").
    pub osd_seq: u64,
    /// Deadline (unix ms) after which the OSD hides itself (1800ms, like C++).
    pub osd_deadline_ms: Option<i64>,
    pub busy_observed: bool,
    /// Last values of externally observed watchers, for change detection.
    pub lock_state: Option<bool>,
    pub busy_state: Option<bool>,
    /// Deadline (unix ms) for the pending volume-burst sound.
    pub volume_sound_deadline_ms: Option<i64>,
    pub shutting_down: bool,
    pub paths: DataPaths,
    /// Notification currently hovered by the pointer (pauses its timeout).
    pub hovered: Option<u32>,
    /// Rule commands produced while the state lock is held; spawned by the
    /// caller after releasing it (#5).
    pub pending_commands: Vec<CommandPlan>,
    /// Recently closed notification ids and reasons, used to reconcile job
    /// state after a broadcast lag without re-deriving it from the model (#14).
    pub recent_closed: VecDeque<(u32, CloseReason)>,
}

impl State {
    pub fn load(cfg: &DaemonConfig) -> Self {
        let user_config = cfg
            .user_config_path
            .clone()
            .unwrap_or_else(notihub_core::paths::user_config_file);
        let system_config = cfg
            .system_config_path
            .clone()
            .unwrap_or_else(notihub_core::paths::system_config_file);
        let paths = DataPaths::resolve(cfg);

        let config = Config::with_paths(user_config, system_config);
        let settings = DaemonSettings::from_config(&config);
        let modules = ModuleSwitches::from_config(&config);
        let mut model = NotificationModel::with_settings(model_settings(&settings));
        model.set_do_not_disturb(settings.do_not_disturb);
        let rules = Rules::with_focus(&config, &settings.focus);
        let history = HistoryModel::new(&paths.history, settings.history_length);
        let mut snooze = SnoozeStore::new(&paths.snooze);
        snooze.load();
        let legacy_state = LegacyState::load(paths.legacy_state.clone());
        let legacy_notices = cfg
            .legacy_notices
            .clone()
            .unwrap_or_else(notihub_core::migration::current_legacy_notices);
        let sound = SoundGate::new(settings.sounds.clone());
        Self {
            config,
            settings,
            modules,
            rules,
            model,
            history,
            snooze,
            legacy_state,
            legacy_dismissed: Vec::new(),
            legacy_notices,
            sound,
            config_revision: 1,
            next_id: 1,
            inhibitions: Vec::new(),
            next_inhibit: 1,
            portal: PortalState::default(),
            jobs: BTreeMap::new(),
            osd: None,
            osd_seq: 0,
            osd_deadline_ms: None,
            busy_observed: false,
            lock_state: None,
            busy_state: None,
            volume_sound_deadline_ms: None,
            shutting_down: false,
            paths,
            hovered: None,
            pending_commands: Vec::new(),
            recent_closed: VecDeque::new(),
        }
    }

    /// Allocate the next non-portal, non-snooze notification id.
    pub fn alloc_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            if self.next_id == 0 {
                self.next_id = 1;
            }
            if id != 0 && (id & (PORTAL_MASK | notihub_core::notification::SNOOZE_MASK)) == 0 {
                return id;
            }
        }
    }

    /// Re-read configuration files and apply them live to the model, rules,
    /// history and sound gate. Mirrors C++ reloadAllFromConfig().
    pub fn apply_config(&mut self, now_ms: i64) {
        let mut config = self.config.clone();
        config.reload();
        self.apply_loaded_config(config, now_ms);
    }

    /// Apply an already loaded configuration to the live state. No file IO.
    pub fn apply_loaded_config(&mut self, config: Config, now_ms: i64) {
        self.config = config;
        self.volume_sound_deadline_ms = None;
        self.settings = DaemonSettings::from_config(&self.config);
        let new_modules = ModuleSwitches::from_config(&self.config);
        if new_modules != self.modules {
            log::info!(
                "ignoring [Modules]/[Notifications] Enabled change until restart: services are fixed at startup (N5)"
            );
        }
        self.config_revision = self.config_revision.wrapping_add(1).max(1);
        let s = self.settings.clone();
        self.model.set_timeouts(s.timeout_low_ms, s.timeout_normal_ms, s.timeout_critical_ms);
        self.model.set_limit(s.limit, now_ms);
        self.model.set_indicate_hidden(s.indicate_hidden, now_ms);
        self.model.set_coalesce(s.coalesce_threshold, s.coalesce_window_ms);
        self.model.set_exit_ms(s.exit_ms);
        self.model.set_idle_threshold_ms(s.idle_threshold_ms);
        self.model.set_hover_pause(s.hover_pause, now_ms);
        self.model.set_lock_privacy_default(s.lock_privacy_default);
        self.model.set_do_not_disturb(s.do_not_disturb);
        self.model.set_busy_quiet(self.busy_observed && s.quiet_while_busy, now_ms);
        self.rules = Rules::with_focus(&self.config, &s.focus);
        self.history.set_capacity(s.history_length);
        self.history.set_newest_first(s.history_newest_first);
        self.history.set_auto_collapse_over(s.history_auto_collapse_over);
        let collapsed = notihub_core::rules::always_collapsed_apps(&self.config);
        self.history.reload_rules(collapsed);
        self.sound.set_settings(s.sounds.clone());
    }

    pub fn record_closed(&mut self, id: u32, reason: CloseReason) {
        self.recent_closed.push_back((id, reason));
        while self.recent_closed.len() > 512 {
            self.recent_closed.pop_front();
        }
    }

    pub fn close_reason(&self, id: u32) -> Option<CloseReason> {
        self.recent_closed
            .iter()
            .rev()
            .find(|(closed_id, _)| *closed_id == id)
            .map(|(_, reason)| *reason)
    }

    pub fn hints(&self) -> Vec<LegacyHint> {
        let lang = self.settings.lang();
        self.legacy_notices
            .iter()
            .filter_map(|n| {
                let id = legacy_hint_id(n);
                if self.legacy_state.is_dismissed(&id) {
                    return None;
                }
                Some(LegacyHint {
                    id,
                    kind: kind_str(n).to_string(),
                    path: n.path.display().to_string(),
                    message: n.message(lang),
                })
            })
            .collect()
    }

    pub fn osd_view(&self) -> Option<UiOsd> {
        self.osd.clone()
    }
}

pub fn legacy_hint_id(n: &LegacyNotice) -> String {
    format!("{}:{}", kind_str(n), n.path.display())
}

pub fn kind_str(n: &LegacyNotice) -> &'static str {
    match n.kind {
        notihub_core::migration::LegacyNoticeKind::SystemConfig => "system-config",
        notihub_core::migration::LegacyNoticeKind::PortalRouting => "portal-routing",
    }
}

pub fn model_settings(s: &DaemonSettings) -> ModelSettings {
    ModelSettings {
        limit: s.limit,
        indicate_hidden: s.indicate_hidden,
        timeout_low_ms: s.timeout_low_ms,
        timeout_normal_ms: s.timeout_normal_ms,
        timeout_critical_ms: s.timeout_critical_ms,
        hover_pause: s.hover_pause,
        exit_ms: s.exit_ms,
        idle_threshold_ms: s.idle_threshold_ms,
        coalesce_threshold: s.coalesce_threshold,
        coalesce_window_ms: s.coalesce_window_ms,
        lock_privacy_default: s.lock_privacy_default,
    }
}

/// Shared daemon object. Cloned into every D-Bus interface and wrapped by
/// DaemonHandle.
pub struct Shared {
    pub state: Mutex<State>,
    pub revision_tx: watch::Sender<u64>,
    pub events_tx: broadcast::Sender<UiEvent>,
    pub ready_tx: watch::Sender<bool>,
    pub rt: tokio::runtime::Handle,
    pub cfg: DaemonConfig,
    pub conn: OnceLock<Connection>,
    pub players: Mutex<PlayerCache>,
    /// True when the portal backend serves notifications directly through
    /// this daemon's own model instead of relaying to another notification
    /// server. Fixed at startup (N5): `serving && [Notifications] Portal`.
    pub portal_direct: bool,
    pub relay: Mutex<crate::portal_relay::RelayState>,
    pub relay_warned: AtomicBool,
    pub ready_flag: AtomicBool,
    pub started: Instant,
    pub shutdown_flag: AtomicBool,
    pub loop_tasks: Mutex<Vec<JoinHandle<()>>>,
    /// Serializes configuration file IO so revisions and writes stay ordered
    /// without holding the global state lock (#5).
    pub config_io: Mutex<()>,
}

impl Shared {
    pub fn bump(&self, st: &mut State) -> u64 {
        let _ = st;
        let rev = next_revision(&self.revision_tx);
        let _ = self.events_tx.send(UiEvent::SnapshotChanged { revision: rev });
        rev
    }

    pub fn send_event(&self, ev: UiEvent) {
        let _ = self.events_tx.send(ev);
    }

    pub fn mark_ready(&self) {
        if !self.ready_flag.swap(true, Ordering::SeqCst) {
            let _ = self.ready_tx.send(true);
        }
    }

    pub fn snapshot(&self) -> UISnapshot {
        let st = self.state.lock().unwrap();
        crate::handle::build_snapshot(&st, *self.revision_tx.borrow(), self.ready_flag.load(Ordering::SeqCst))
    }

    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::SeqCst);
    }

    /// Flush any debounced history snapshot synchronously on shutdown (#17).
    /// The file write runs outside the state lock.
    pub fn flush_history_on_shutdown(&self) -> io::Result<()> {
        let job = {
            let mut st = self.state.lock().unwrap();
            st.history.take_save_job()
        };
        let Some(job) = job else {
            return Ok(());
        };
        let result = job.write();
        let mut st = self.state.lock().unwrap();
        st.history.finish_save(job, result)
    }
}

fn next_revision(tx: &watch::Sender<u64>) -> u64 {
    let current = *tx.borrow();
    let next = current.wrapping_add(1).max(1);
    let _ = tx.send(next);
    next
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
