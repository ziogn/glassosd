// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! iced application state: polling the backend, routing messages into
//! `Command`s, and keeping the three layer-shell surfaces (popup stack,
//! notification centre, OSD) alive and correctly sized.

use crate::backend::{AppEntryInfo, SharedBackend};
use crate::i18n::I18n;
use crate::model::*;
use crate::style::{self, StyleOverrides, UiStyle};
use crate::widgets::common::{self, PopupCard, SurfaceSpec};
use iced::keyboard::{key::Named, Event as KeyboardEvent, Key};
use iced::widget::Id;
use iced::widget::operation::focus as focus_operation;
use iced::{Element, Event, Subscription, Task, Theme};
use iced_layershell::reexport::{KeyboardInteractivity, Layer};
use iced_layershell::to_layer_message;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use notihub_core::font::{FontRegionSettings, FontRole};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

pub const POPUP_NAMESPACE: &str = "notihub-popup";
pub const CENTRE_NAMESPACE: &str = "notihub-centre";
pub const OSD_NAMESPACE: &str = "notihub-osd";
pub const SEARCH_ID: &str = "notihub-search";
pub const REPLY_ID_PREFIX: &str = "notihub-reply-";

const TICK_MS: u64 = 16;
/// File-mtime / style re-read cadence (in ticks). Style edits do not bump the
/// snapshot revision, so the UI must notice file changes on its own.
const STYLE_CHECK_EVERY: u64 = 6;
const OSD_FADE_IN_MS: u64 = 120;
const OSD_HOLD_MS: u64 = 1400;
const OSD_FADE_OUT_MS: u64 = 250;
pub const OSD_TOTAL_MS: u64 = OSD_FADE_IN_MS + OSD_HOLD_MS + OSD_FADE_OUT_MS;

pub fn reply_input_id(id: u32) -> Id {
    Id::from(format!("{REPLY_ID_PREFIX}{id}"))
}

pub fn search_input_id() -> Id {
    Id::from(SEARCH_ID)
}

fn focus_task<M: Send + 'static>(id: Id) -> Task<M> {
    focus_operation(id)
}

#[derive(Debug, Clone, Default)]
pub struct Windows {
    pub main: Option<iced::window::Id>,
}

/// Which P0 surface the single mapped layer-shell window currently shows.
///
/// iced_layershell 0.19.1 does not reliably destroy a surface on
/// `iced::window::close`, and keeping a mapped overlay surface underneath a
/// higher layer-shell surface makes kwin stop releasing its wl_buffer, which
/// deadlocks softbuffer's blocking `buffer_mut`.  All surfaces therefore share
/// the one daemon window: it is resized/re-anchored when the mode changes and
/// is never closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceMode {
    Popup,
    Centre,
    Osd,
}

/// All UI-only state that is not part of the daemon snapshot.
#[derive(Debug, Clone)]
pub struct LocalState {
    pub history_search: String,
    pub search_sent: String,
    pub last_centre_open: bool,
    pub centre_hover: bool,
    pub config_open: bool,
    pub config_category: usize,
    pub config_drafts: BTreeMap<(String, String), String>,
    pub config_dirty: BTreeSet<(String, String)>,
    pub config_error: Option<String>,
    pub config_notice: Option<String>,
    pub pending_save: bool,
    pub last_revision: u64,
    pub last_values: BTreeMap<String, BTreeMap<String, String>>,
    pub reply_active: Option<u32>,
    pub reply_drafts: BTreeMap<u32, String>,
    pub focus_reply: bool,
    pub apps: Option<Vec<AppEntryInfo>>,
    pub osd_seq: Option<u64>,
    pub osd_started: Option<Instant>,
    pub osd_cleared: Option<u64>,
    pub tick: u64,
    pub card_hover: BTreeSet<u32>,
}

impl Default for LocalState {
    fn default() -> Self {
        Self {
            history_search: String::new(),
            search_sent: String::new(),
            last_centre_open: false,
            centre_hover: false,
            config_open: false,
            config_category: 0,
            config_drafts: BTreeMap::new(),
            config_dirty: BTreeSet::new(),
            config_error: None,
            config_notice: None,
            pending_save: false,
            last_revision: u64::MAX,
            last_values: BTreeMap::new(),
            reply_active: None,
            reply_drafts: BTreeMap::new(),
            focus_reply: false,
            apps: None,
            osd_seq: None,
            osd_started: None,
            osd_cleared: None,
            tick: 0,
            card_hover: BTreeSet::new(),
        }
    }
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    IcedEvent(Event),
    WindowFound(Option<iced::window::Id>),
    // Popup stack
    Dismiss(u32),
    DismissAll,
    CardEnter(u32),
    CardExit(u32),
    PanelEnter,
    PanelExit,
    InvokeAction { id: u32, key: String },
    DefaultAction(u32),
    ReplyStart(u32),
    ReplyInput { id: u32, text: String },
    ReplySubmit(u32),
    ReplyCancel(u32),
    Snooze(u32),
    // Notification centre
    CenterEnter,
    CenterExit,
    SearchChanged(String),
    HistoryClear,
    HistoryRemove(usize),
    HistoryActivate(usize),
    HistoryGroup(String),
    HistoryClearGroup(String),
    HistoryToggleGroup(String),
    ShowAllHistory,
    CloseHistory,
    ToggleHistory,
    DismissLegacy(String),
    CancelSnooze(usize),
    DismissCentreHint,
    SetDnd(bool),
    Level { kind: LevelKind, value: i32 },
    ToggleMute(LevelKind),
    Media(MediaAction),
    ButtonPress(String),
    // Configuration
    ConfigOpen { app: Option<String> },
    ConfigClose,
    ConfigCategory(usize),
    ConfigDraft { section: String, key: String, value: String },
    ConfigSave { section: String, key: String, value: String },
    ConfigDelete { section: String, key: String },
    ConfigReload,
    ConfigTest,
    ConfigRestart,
    StyleSave { key: String, value: String },
    FontSave { region: String, role: String, field: String, value: String },
    AppEdit { app: String, field: String, value: String },
    Noop,
}

pub struct AppState {
    pub backend: SharedBackend,
    pub snapshot: UISnapshot,
    pub extras: ControlExtras,
    pub style: UiStyle,
    pub i18n: I18n,
    pub local: LocalState,
    pub windows: Windows,
    pub applied: HashMap<iced::window::Id, SurfaceSpec>,
    /// Last observed BTreeMap of configuration values (style rebuild trigger).
    style_values: BTreeMap<String, BTreeMap<String, String>>,
    style_file_stamp: Vec<(String, Option<(u64, u128)>)>,
    style_overrides: StyleOverrides,
    initial_spec: SurfaceSpec,
    /// True until the daemon-provided start window id has been discovered.
    initial_pending: bool,
}

impl AppState {
    pub fn new(backend: SharedBackend) -> Self {
        let snapshot = backend.snapshot();
        let extras = backend.extras();
        let overrides = backend.style_overrides();
        let style = UiStyle::from_snapshot(&snapshot, &overrides);
        let i18n = I18n::from_snapshot(&snapshot);
        let style_values = snapshot.config.values.clone();
        let file_stamp = style_file_stamp(&style);
        let initial_spec = SurfaceSpec {
            anchor: iced_layershell::reexport::Anchor::Top | iced_layershell::reexport::Anchor::Right,
            size: (1, 1),
            margin: (0, 0, 0, 0),
            keyboard: KeyboardInteractivity::None,
            output: style.popup_output.clone(),
        };
        let mut local = LocalState::default();
        local.history_search = snapshot.history.search.clone();
        local.search_sent = local.history_search.clone();
        local.last_centre_open = snapshot.history.open;
        local.last_revision = snapshot.config.revision;
        local.last_values = snapshot.config.values.clone();
        // Demo/acceptance helper: optionally open the configuration view (and a
        // category) on startup without needing a pointer interaction.
        if let Ok(start) = std::env::var("NOTIHUB_UI_START_VIEW") {
            let start = start.trim();
            if start == "config" || start.starts_with("config:") {
                local.config_open = true;
                if let Some(rest) = start.strip_prefix("config:") {
                    local.config_category = rest.trim().parse::<usize>().unwrap_or(0).min(6);
                }
                if local.config_category == 6 {
                    local.apps = Some(backend.apps());
                }
            }
        }
        Self {
            backend, snapshot, extras, style, i18n, local, windows: Windows::default(),
            applied: HashMap::new(), style_values, style_file_stamp: file_stamp,
            style_overrides: overrides, initial_spec, initial_pending: true,
        }
    }

    // -- queries used by the views -----------------------------------------

    pub fn centre_open(&self) -> bool {
        self.snapshot.history.open
    }

    pub fn active_mode(&self) -> SurfaceMode {
        if self.centre_open() {
            SurfaceMode::Centre
        } else if self.snapshot.osd.is_some() {
            SurfaceMode::Osd
        } else {
            SurfaceMode::Popup
        }
    }

    pub fn config_visible(&self) -> bool {
        self.local.config_open && self.snapshot.history.open
    }

    pub fn popup_limit(&self) -> usize {
        style::cfg_i32(&self.snapshot, "Notifications", "Limit", 4).max(0) as usize
    }

    /// Visible popup cards and the number of grouped cards that did not fit.
    pub fn popup_visible_cards(&self) -> (Vec<PopupCard>, usize) {
        common::popup_cards(&self.snapshot.notifications, self.popup_limit())
    }

    /// Extra hint above/below the cards: grouped overflow + waiting count.
    pub fn popup_more_count(&self, hidden_cards: usize) -> usize {
        hidden_cards + self.snapshot.hidden_count + self.snapshot.waiting_count
    }

    pub fn popup_more_text(&self, count: usize) -> Option<String> {
        if count == 0 { return None; }
        Some(self.i18n.tf("N more", &[&count.to_string()]))
    }

    // -- config value helpers ----------------------------------------------

    pub fn effective_value(&self, section_name: &str, key: &str) -> String {
        let section_clean = section_name.trim().trim_start_matches('[').trim_end_matches(']');
        if let Some(v) = style::cfg(&self.snapshot, section_clean, key) {
            return v.to_string();
        }
        if section_clean == "Notifications" || section_clean == "Appearance" {
            if let Some(v) = style::default_config_value(key) {
                return v;
            }
        }
        if section_clean.starts_with("Rule app-") {
            if let Some(v) = style::default_config_value(key) {
                return v;
            }
        }
        String::new()
    }

    pub fn draft_or(&self, section_name: &str, key: &str) -> String {
        self.local
            .config_drafts
            .get(&(section_name.to_string(), key.to_string()))
            .cloned()
            .unwrap_or_else(|| self.effective_value(section_name, key))
    }

    pub fn is_dirty(&self, section_name: &str, key: &str) -> bool {
        self.local.config_dirty.contains(&(section_name.to_string(), key.to_string()))
    }

    pub fn app_rule_bool(&self, app: &str, key: &str) -> bool {
        style::parse_bool(&self.effective_value(&format!("Rule app-{app}"), key), false)
    }

    pub fn app_rule_value(&self, app: &str, key: &str) -> String {
        let section_name = format!("Rule app-{app}");
        self.local
            .config_drafts
            .get(&(section_name.clone(), key.to_string()))
            .cloned()
            .unwrap_or_else(|| self.effective_value(&section_name, key))
    }

    pub fn controls(&self) -> (Vec<ControlButton>, usize) {
        let mut buttons = if self.extras.buttons.is_empty() {
            common::parse_config_buttons(&self.snapshot)
        } else {
            self.extras.buttons.clone()
        };
        if buttons.is_empty() {
            buttons = Vec::new();
        }
        let per_row = if self.extras.buttons_per_row > 0 {
            self.extras.buttons_per_row as usize
        } else {
            self.style.buttons_per_row
        };
        (buttons, per_row.clamp(1, 10))
    }

    pub fn centre_title(&self) -> String {
        if !self.extras.title.trim().is_empty() {
            return self.extras.title.clone();
        }
        if !self.snapshot.history.group_filter_label.trim().is_empty() {
            return self.snapshot.history.group_filter_label.clone();
        }
        self.i18n.t("Notifications")
    }

    /// OSD opacity 0..=1 for the current fade phase.
    pub fn osd_alpha(&self) -> f32 {
        if self.snapshot.osd.is_none() { return 0.0; }
        let Some(started) = self.local.osd_started else { return 0.0 };
        let elapsed = started.elapsed().as_millis() as u64;
        if elapsed < OSD_FADE_IN_MS {
            elapsed as f32 / OSD_FADE_IN_MS as f32
        } else if elapsed < OSD_FADE_IN_MS + OSD_HOLD_MS {
            1.0
        } else if elapsed < OSD_TOTAL_MS {
            let out = (elapsed - OSD_FADE_IN_MS - OSD_HOLD_MS) as f32 / OSD_FADE_OUT_MS as f32;
            (1.0 - out).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    // -- polling ------------------------------------------------------------

    fn refresh_style(&mut self) {
        self.style_overrides = self.backend.style_overrides();
        self.style = UiStyle::from_snapshot(&self.snapshot, &self.style_overrides);
        self.i18n = I18n::from_snapshot(&self.snapshot);
        self.style_file_stamp = style_file_stamp(&self.style);
        self.style_values = self.snapshot.config.values.clone();
        // Clear style/font drafts once the written value shows up in the style.
        let style_keys: Vec<(String, String)> = self
            .local
            .config_dirty
            .iter()
            .filter(|(s, _)| s == "__style__" || s == "__font__")
            .cloned()
            .collect();
        for (s, k) in style_keys {
            let current = self.draft_or(&s, &k);
            if s == "__style__" {
                if self.style.component_style(&k).map(|v| v.eq_ignore_ascii_case(current.trim())).unwrap_or(false) {
                    self.local.config_dirty.remove(&(s, k));
                }
            } else if font_setting_matches(&self.style, &k, &current) {
                self.local.config_dirty.remove(&(s, k));
            }
        }
    }

    fn sync_local(&mut self) {
        let open = self.snapshot.history.open;
        if open != self.local.last_centre_open {
            self.local.last_centre_open = open;
            if open {
                self.local.history_search = self.snapshot.history.search.clone();
                self.local.search_sent = self.local.history_search.clone();
                self.local.config_error = None;
                self.local.config_notice = None;
            } else {
                self.local.config_open = false;
                self.local.config_error = None;
                self.local.config_notice = None;
                self.local.config_drafts.clear();
                self.local.config_dirty.clear();
                self.local.pending_save = false;
                if self.local.centre_hover {
                    self.local.centre_hover = false;
                    self.backend.send(Command::SetPanelHovered(false));
                }
            }
        }
        // Adopt daemon-side search changes unless the user is mid-typing.
        if self.local.history_search == self.local.search_sent
            && self.snapshot.history.search != self.local.history_search
        {
            self.local.history_search = self.snapshot.history.search.clone();
            self.local.search_sent = self.local.history_search.clone();
        }
        let revision_changed = self.snapshot.config.revision != self.local.last_revision;
        let values_changed = self.snapshot.config.values != self.local.last_values;
        if revision_changed || values_changed {
            self.local.last_revision = self.snapshot.config.revision;
            self.local.last_values = self.snapshot.config.values.clone();
            if self.local.pending_save {
                self.local.pending_save = false;
                self.local.config_error = None;
                if self.local.config_open {
                    self.local.config_notice = Some(self.i18n.pick("Settings saved", "设置已保存"));
                }
            }
            // Only retire fields whose draft matches the newly applied
            // configuration. Unrelated revisions (for example a change saved
            // from another window or the CLI) must not discard local edits.
            // Style/font drafts are reconciled by `refresh_style`.
            let dirty_keys: Vec<(String, String)> = self.local.config_dirty.iter().cloned().collect();
            for (s, k) in dirty_keys {
                if s == "__style__" || s == "__font__" {
                    continue;
                }
                let draft = match self.local.config_drafts.get(&(s.clone(), k.clone())) {
                    Some(v) => v.clone(),
                    None => self.effective_value(&s, &k),
                };
                if self.effective_value(&s, &k).trim() == draft.trim() {
                    self.local.config_dirty.remove(&(s.clone(), k.clone()));
                    self.local.config_drafts.remove(&(s, k));
                }
            }
        }
        if let Some(err) = self.extras.config_error.clone() {
            if !err.trim().is_empty() {
                if self.local.config_error.as_deref() != Some(err.as_str()) {
                    self.local.config_error = Some(err);
                    self.local.config_notice = None;
                    self.local.pending_save = false;
                }
            }
        }
        // Drop inline reply state when the notification disappears.
        if let Some(active) = self.local.reply_active {
            let still_here = self.snapshot.notifications.iter().any(|n| n.id == active && !n.closing);
            if !still_here {
                self.local.reply_active = None;
                self.local.focus_reply = false;
            }
        }
        for hovered in self.local.card_hover.clone() {
            if !self.snapshot.notifications.iter().any(|n| n.id == hovered) {
                self.local.card_hover.remove(&hovered);
            }
        }
        // Application list is loaded lazily when the page is shown.
        if self.local.config_open && self.local.config_category == 6 && self.local.apps.is_none() {
            self.local.apps = Some(self.backend.apps());
        }
    }

    fn poll(&mut self) -> Task<Message> {
        self.local.tick = self.local.tick.wrapping_add(1);
        self.snapshot = self.backend.snapshot();
        self.extras = self.backend.extras();
        {
        }
        let values_changed = self.snapshot.config.values != self.style_values;
        let mut style_due = values_changed;
        if !style_due && self.local.tick % STYLE_CHECK_EVERY == 0 {
            let stamp = style_file_stamp(&self.style);
            if stamp != self.style_file_stamp {
                style_due = true;
            }
        }
        if style_due {
            self.refresh_style();
        }
        self.sync_local();

        // OSD timeout: fade out locally, then clear once.
        let osd_seq = self.snapshot.osd.as_ref().map(|o| o.seq);
        if osd_seq != self.local.osd_seq {
            self.local.osd_seq = osd_seq;
            self.local.osd_started = if osd_seq.is_some() { Some(Instant::now()) } else { None };
            self.local.osd_cleared = None;
        }
        if let (Some(seq), Some(started)) = (osd_seq, self.local.osd_started) {
            if started.elapsed().as_millis() as u64 >= OSD_TOTAL_MS && self.local.osd_cleared != Some(seq) {
                self.local.osd_cleared = Some(seq);
                self.backend.send(Command::ClearOsd);
            }
        }

        if self.windows.main.is_none() {
            if self.initial_pending {
                return iced::window::oldest().map(Message::WindowFound);
            }
            return Task::none();
        }
        self.apply_specs()
    }

    fn popup_keyboard(&self, cards: &[PopupCard]) -> KeyboardInteractivity {
        match self.local.reply_active {
            Some(id) if cards.iter().any(|c| c.ids.contains(&id)) => KeyboardInteractivity::Exclusive,
            _ => KeyboardInteractivity::None,
        }
    }

    fn current_spec(&self) -> (SurfaceMode, SurfaceSpec) {
        let mode = self.active_mode();
        let spec = match mode {
            SurfaceMode::Centre => common::centre_spec(&self.style, true),
            SurfaceMode::Osd => common::osd_spec(&self.style, self.snapshot.osd.as_ref()),
            SurfaceMode::Popup => {
                let (cards, hidden) = self.popup_visible_cards();
                let more_hint = self.popup_more_text(self.popup_more_count(hidden)).is_some();
                let height = common::estimate_popup_height(&self.style, &cards, more_hint);
                let keyboard = self.popup_keyboard(&cards);
                common::popup_spec(&self.style, height, keyboard, !cards.is_empty())
            }
        };
        (mode, spec)
    }

    /// Push changed geometry/keyboard settings to the single mapped surface.
    fn apply_specs(&mut self) -> Task<Message> {
        let mut tasks: Vec<Task<Message>> = Vec::new();
        let (_, spec) = self.current_spec();
        if let Some(id) = self.windows.main {
            push_spec_changes(&mut tasks, id, &spec, self.applied.get(&id));
            self.applied.insert(id, spec);
        }
        Task::batch(tasks)
    }

    // -- message handling ---------------------------------------------------

    fn handle_event(&mut self, event: Event) -> Task<Message> {
        if let Event::Keyboard(KeyboardEvent::KeyPressed { key: Key::Named(Named::Escape), .. }) = event {
            if self.local.reply_active.is_some() && !self.centre_open() && !self.config_visible() {
                let id = self.local.reply_active.unwrap_or(0);
                return self.on_reply_cancel(id);
            }
            if self.config_visible() {
                return self.on_config_close();
            }
            if self.centre_open() {
                if !self.local.history_search.trim().is_empty() {
                    self.local.history_search.clear();
                    self.local.search_sent.clear();
                    self.local.config_error = None;
                    self.backend.send(Command::HistorySearch(String::new()));
                } else if !self.snapshot.history.group_filter.trim().is_empty() {
                    self.backend.send(Command::ShowAllHistory);
                } else {
                    self.backend.send(Command::CloseHistory);
                }
            }
        }
        Task::none()
    }

    fn on_reply_cancel(&mut self, id: u32) -> Task<Message> {
        if self.local.reply_active == Some(id) {
            self.local.reply_active = None;
        }
        self.local.focus_reply = false;
        self.apply_specs()
    }

    fn on_reply_submit(&mut self, id: u32) -> Task<Message> {
        if self.local.reply_active != Some(id) {
            return Task::none();
        }
        let text = self.local.reply_drafts.remove(&id).unwrap_or_default();
        if !text.trim().is_empty() {
            self.backend.send(Command::Reply { id, text });
        }
        self.local.reply_active = None;
        self.local.focus_reply = false;
        self.apply_specs()
    }

    fn on_config_close(&mut self) -> Task<Message> {
        self.local.config_open = false;
        self.local.config_error = None;
        self.local.config_notice = None;
        self.local.config_drafts.clear();
        self.local.config_dirty.clear();
        self.local.pending_save = false;
        Task::none()
    }

    fn save_config(&mut self, section_name: &str, key: &str, value: &str) {
        if !self.snapshot.config.writable {
            self.local.config_error = Some(self.i18n.pick(
                "Configuration is read-only; changes cannot be saved.",
                "配置为只读，无法保存更改。",
            ));
            self.local.config_notice = None;
            self.local.pending_save = false;
            return;
        }
        match style::validate_config_value(section_name, key, value.trim()) {
            Ok(normalized) => {
                self.local.config_error = None;
                self.local.config_notice = None;
                self.local.config_dirty.insert((section_name.to_string(), key.to_string()));
                self.local.config_drafts.insert((section_name.to_string(), key.to_string()), normalized.clone());
                self.local.pending_save = true;
                self.backend.send(Command::EditConfig { section: section_name.to_string(), key: key.to_string(), value: normalized });
            }
            Err(message) => {
                self.local.config_error = Some(self.i18n.maybe(&message));
                self.local.config_notice = None;
            }
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                return self.poll();
            }
            Message::IcedEvent(event) => return self.handle_event(event),
            Message::WindowFound(Some(id)) => {
                if self.initial_pending && self.windows.main.is_none() {
                    self.initial_pending = false;
                    self.windows.main = Some(id);
                    self.applied.insert(id, self.initial_spec.clone());
                    return self.poll();
                }
            }
            Message::WindowFound(None) => {}
            Message::Dismiss(id) => {
                if self.local.reply_active == Some(id) {
                    self.local.reply_active = None;
                }
                self.backend.send(Command::Dismiss(id));
            }
            Message::DismissAll => {
                self.local.reply_active = None;
                self.backend.send(Command::DismissAll);
            }
            Message::CardEnter(id) => {
                if self.local.card_hover.insert(id) {
                    self.backend.send(Command::SetHovered { id, hovered: true });
                }
            }
            Message::CardExit(id) => {
                if self.local.card_hover.remove(&id) {
                    self.backend.send(Command::SetHovered { id, hovered: false });
                }
            }
            Message::PanelEnter => {
                self.local.centre_hover = true;
                self.backend.send(Command::SetPanelHovered(true));
            }
            Message::PanelExit => {
                self.local.centre_hover = false;
                self.backend.send(Command::SetPanelHovered(false));
            }
            Message::CenterEnter => {
                self.backend.send(Command::SetPanelHovered(true));
            }
            Message::CenterExit => {
                self.backend.send(Command::SetPanelHovered(false));
            }
            Message::InvokeAction { id, key } => {
                self.backend.send(Command::InvokeAction { id, key });
            }
            Message::DefaultAction(id) => {
                self.backend.send(Command::DefaultAction(id));
            }
            Message::ReplyStart(id) => {
                self.local.reply_active = Some(id);
                self.local.reply_drafts.entry(id).or_default();
                self.local.focus_reply = true;
                let mut tasks = vec![focus_task(reply_input_id(id))];
                tasks.push(self.apply_specs());
                return Task::batch(tasks);
            }
            Message::ReplyInput { id, text } => {
                self.local.reply_drafts.insert(id, text);
            }
            Message::ReplySubmit(id) => return self.on_reply_submit(id),
            Message::ReplyCancel(id) => return self.on_reply_cancel(id),
            Message::Snooze(id) => {
                self.backend.send(Command::Snooze(id));
            }
            Message::SearchChanged(text) => {
                self.local.history_search = text.clone();
                self.local.search_sent = text.clone();
                self.backend.send(Command::HistorySearch(text));
            }
            Message::HistoryClear => {
                self.local.history_search.clear();
                self.local.search_sent.clear();
                self.backend.send(Command::HistoryClear);
            }
            Message::HistoryRemove(index) => {
                self.backend.send(Command::HistoryRemove(index));
            }
            Message::HistoryActivate(index) => {
                self.backend.send(Command::HistoryActivate(index));
            }
            Message::HistoryGroup(key) => {
                self.backend.send(Command::HistoryGroup(key));
            }
            Message::HistoryClearGroup(key) => {
                self.backend.send(Command::HistoryClearGroup(key));
            }
            Message::HistoryToggleGroup(key) => {
                self.backend.send(Command::HistoryToggleGroup(key));
            }
            Message::ShowAllHistory => {
                self.backend.send(Command::ShowAllHistory);
            }
            Message::CloseHistory => {
                self.backend.send(Command::CloseHistory);
            }
            Message::ToggleHistory => {
                self.backend.send(Command::ToggleHistory);
            }
            Message::DismissLegacy(id) => {
                self.backend.send(Command::DismissLegacyHint(id));
            }
            Message::CancelSnooze(index) => {
                self.backend.send(Command::CancelSnooze(index));
            }
            Message::DismissCentreHint => {
                self.save_config("Appearance", "CentreHintDismissed", "true");
            }
            Message::SetDnd(value) => {
                self.backend.send(Command::SetDnd(value));
            }
            Message::Level { kind, value } => {
                let value = value.clamp(0, 100);
                let cmd = match kind {
                    LevelKind::Volume => Command::SetVolume(value),
                    LevelKind::Microphone => Command::SetMic(value),
                    LevelKind::Brightness => Command::SetBrightness(value),
                    LevelKind::Backlight => Command::SetBacklight(value),
                };
                self.backend.send(cmd);
            }
            Message::ToggleMute(kind) => {
                let level = match kind {
                    LevelKind::Volume => self.extras.volume.as_ref(),
                    LevelKind::Microphone => self.extras.microphone.as_ref(),
                    LevelKind::Brightness => self.extras.brightness.as_ref(),
                    LevelKind::Backlight => self.extras.backlight.as_ref(),
                };
                let muted = level.map(|l| !l.muted).unwrap_or(false);
                self.backend.send(Command::SetMuted { kind, muted });
            }
            Message::Media(action) => {
                self.backend.send(Command::Media(action));
            }
            Message::ButtonPress(id) => {
                self.backend.send(Command::ActivateButton(id));
            }
            Message::ConfigOpen { app } => {
                let app_settings = app.is_some();
                if let Some(app) = app {
                    self.backend.send(Command::HistoryGroup(app));
                }
                self.backend.send(Command::OpenHistory);
                self.local.config_open = true;
                self.local.config_category = if app_settings { 6 } else { 0 };
                self.local.config_error = None;
                self.local.config_notice = None;
                if self.local.config_category == 6 {
                    self.local.apps = Some(self.backend.apps());
                }
                return Task::done(Message::Tick);
            }
            Message::ConfigClose => return self.on_config_close(),
            Message::ConfigCategory(index) => {
                self.local.config_category = index.min(6);
                if self.local.config_category == 6 {
                    self.local.apps = Some(self.backend.apps());
                }
            }
            Message::ConfigDraft { section, key, value } => {
                self.local.config_drafts.insert((section.clone(), key.clone()), value);
                self.local.config_dirty.insert((section, key));
            }
            Message::ConfigSave { section, key, value } => {
                self.save_config(&section, &key, &value);
            }
            Message::ConfigDelete { section, key } => {
                self.local.config_error = None;
                self.local.config_notice = None;
                self.local.config_dirty.remove(&(section.clone(), key.clone()));
                self.local.config_drafts.remove(&(section.clone(), key.clone()));
                self.local.pending_save = true;
                self.backend.send(Command::DeleteConfigKey { section, key });
            }
            Message::ConfigReload => {
                self.local.config_error = None;
                self.local.config_notice = None;
                self.local.pending_save = false;
                self.local.config_dirty.clear();
                self.local.config_drafts.clear();
                self.backend.send(Command::ReloadConfig);
            }
            Message::ConfigTest => {
                self.backend.send(Command::TestNotification);
            }
            Message::ConfigRestart => {
                self.backend.send(Command::RestartDaemon);
                self.local.config_notice = Some(self.i18n.pick("Restart requested", "已请求重启"));
            }
            Message::StyleSave { key, value } => match style::validate_style_value(&key, &value) {
                Ok(normalized) => {
                    self.local.config_error = None;
                    self.local.config_notice = Some(self.i18n.pick("Settings saved", "设置已保存"));
                    self.local.config_dirty.insert(("__style__".into(), key.clone()));
                    self.local.config_drafts.insert(("__style__".into(), key.clone()), normalized.clone());
                    self.backend.send(Command::SetThemeStyle { key, value: normalized });
                }
                Err(message) => {
                    self.local.config_error = Some(self.i18n.maybe(&message));
                    self.local.config_notice = None;
                }
            },
            Message::FontSave { region, role, field, value } => match style::normalize_font_value(&field, &value) {
                Ok(normalized) => {
                    self.local.config_error = None;
                    self.local.config_notice = Some(self.i18n.pick("Settings saved", "设置已保存"));
                    let key = format!("{region}.{role}.{field}");
                    self.local.config_dirty.insert(("__font__".into(), key.clone()));
                    self.local.config_drafts.insert(("__font__".into(), key.clone()), normalized.clone());
                    self.backend.send(Command::SetFont { region, role, field, value: normalized });
                }
                Err(message) => {
                    self.local.config_error = Some(self.i18n.maybe(&message));
                    self.local.config_notice = None;
                }
            },
            Message::AppEdit { app, field, value } => {
                self.save_config(&format!("Rule app-{app}"), &field, &value);
            }
            Message::Noop => {}
            // Generated layer-shell / window messages that reach update are
            // internal runtime notices and need no handling here.
            _ => {}
        }
        Task::none()
    }
}

fn push_spec_changes(tasks: &mut Vec<Task<Message>>, id: iced::window::Id, spec: &SurfaceSpec, old: Option<&SurfaceSpec>) {
    let Some(old) = old else { return; };
    // Output changes cannot be applied to an existing surface; creating a new
    // surface is left to the daemon restart path (documented limitation).
    if old.anchor != spec.anchor || old.size != spec.size {
        tasks.push(Task::done(Message::AnchorSizeChange { id, anchor: spec.anchor, size: spec.size }));
    }
    if old.margin != spec.margin {
        tasks.push(Task::done(Message::MarginChange { id, margin: spec.margin }));
    }
    if old.keyboard != spec.keyboard {
        tasks.push(Task::done(Message::KeyboardInteractivityChange { id, keyboard_interactivity: spec.keyboard }));
    }
}

/// Whether a pending `__font__` draft matches the font currently applied by
/// the loaded style. The key shape is `<region>.<role>.<field>`.
fn font_setting_matches(style: &UiStyle, key: &str, draft: &str) -> bool {
    let mut parts = key.split('.');
    let (Some(region), Some(role), Some(field), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let settings: &FontRegionSettings = match region {
        "popup" => &style.font_popup,
        "panel" => &style.font_panel,
        _ => return false,
    };
    let role = match role {
        "title" => FontRole::Title,
        "body" => FontRole::Body,
        _ => return false,
    };
    let draft = draft.trim();
    match field {
        "main" => settings.main(role).trim() == draft,
        "size" => draft.parse::<i32>().ok() == Some(settings.font_size(role)),
        "weight" => draft.parse::<i32>().ok() == Some(settings.font_weight(role)),
        "shared" => draft.eq_ignore_ascii_case("true") == settings.shared,
        "spacing" => draft
            .parse::<f64>()
            .ok()
            .map(|v| (v - settings.letter_spacing(role)).abs() < 1e-9)
            .unwrap_or(false),
        _ => false,
    }
}

fn file_stamp(path: &std::path::Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let nanos = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), nanos))
}

fn style_file_stamp(style: &UiStyle) -> Vec<(String, Option<(u64, u128)>)> {
    let config_dir = notihub_core::paths::notihub_config_dir();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    files.push(notihub_core::paths::user_fonts_file());
    files.push(config_dir.join("theme.json"));
    let requested = style.theme_requested.trim();
    if !requested.is_empty() {
        files.push(config_dir.join(format!("{requested}.json")));
        files.push(config_dir.join(requested));
    }
    for dir in notihub_core::paths::theme_search_paths() {
        files.push(dir.join("theme.json"));
        if !requested.is_empty() {
            files.push(dir.join(format!("{requested}.json")));
            files.push(dir.join(requested));
        }
    }
    files.sort();
    files.dedup();
    files
        .into_iter()
        .map(|p| {
            let stamp = file_stamp(&p);
            (p.to_string_lossy().to_string(), stamp)
        })
        .collect()
}

fn subscription(_state: &AppState) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_millis(TICK_MS)).map(|_| Message::Tick),
        iced::event::listen().map(Message::IcedEvent),
    ])
}

fn update(state: &mut AppState, message: Message) -> Task<Message> {
    state.update(message)
}

fn view(state: &AppState, id: iced::window::Id) -> Element<'_, Message> {
    if state.windows.main == Some(id) {
        match state.active_mode() {
            SurfaceMode::Centre => return crate::views::centre::view(state),
            SurfaceMode::Osd => return crate::views::osd::view(state),
            SurfaceMode::Popup => return crate::views::popup::view(state),
        }
    }
    iced::widget::Space::new().width(iced::Length::Fill).height(iced::Length::Fill).into()
}

/// Build the layer-shell application and run it on the current thread. The
/// popup surface is created immediately as a 1x1 prewarmed layer-shell window;
/// the notification centre and OSD surfaces are created once and then only
/// resized/re-anchored, never rebuilt per notification.
pub fn run(backend: SharedBackend) -> iced_layershell::Result {
    let layer_settings = LayerShellSettings {
        anchor: iced_layershell::reexport::Anchor::Top | iced_layershell::reexport::Anchor::Right,
        layer: Layer::Overlay,
        exclusive_zone: 0,
        size: Some((1, 1)),
        margin: (0, 0, 0, 0),
        keyboard_interactivity: KeyboardInteractivity::None,
        start_mode: StartMode::Active,
        events_transparent: false,
    };
    iced_layershell::daemon(
        move || AppState::new(backend.clone()),
        || POPUP_NAMESPACE.to_string(),
        update,
        view,
    )
    .settings(Settings {
        id: Some("notihub".to_string()),
        layer_settings,
        ..Settings::default()
    })
    .subscription(subscription)
    .style(|_, _theme| iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: iced::Color::WHITE,
    })
    .theme(|_: &AppState, _: iced::window::Id| Theme::Dark)
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AppEntryInfo, Backend};
    use std::sync::{Arc, Mutex};

    struct TestBackendInner {
        snapshot: UISnapshot,
        extras: ControlExtras,
        overrides: StyleOverrides,
        commands: Vec<Command>,
        apps: Vec<AppEntryInfo>,
    }

    #[derive(Clone)]
    struct TestBackend {
        inner: Arc<Mutex<TestBackendInner>>,
    }

    impl TestBackend {
        fn new(snapshot: UISnapshot) -> Self {
            let mut overrides = StyleOverrides::default();
            overrides.font_panel = Some(FontRegionSettings::default());
            overrides.font_popup = Some(FontRegionSettings::default());
            Self {
                inner: Arc::new(Mutex::new(TestBackendInner {
                    snapshot,
                    extras: ControlExtras::default(),
                    overrides,
                    commands: Vec::new(),
                    apps: Vec::new(),
                })),
            }
        }

        fn edit_snapshot<R>(&self, f: impl FnOnce(&mut UISnapshot) -> R) -> R {
            let mut inner = self.inner.lock().unwrap();
            f(&mut inner.snapshot)
        }

        fn edit_overrides<R>(&self, f: impl FnOnce(&mut StyleOverrides) -> R) -> R {
            let mut inner = self.inner.lock().unwrap();
            f(&mut inner.overrides)
        }

        fn commands(&self) -> Vec<Command> {
            self.inner.lock().unwrap().commands.clone()
        }
    }

    impl Backend for TestBackend {
        fn snapshot(&self) -> UISnapshot {
            self.inner.lock().unwrap().snapshot.clone()
        }

        fn send(&self, cmd: Command) {
            self.inner.lock().unwrap().commands.push(cmd);
        }

        fn extras(&self) -> ControlExtras {
            self.inner.lock().unwrap().extras.clone()
        }

        fn style_overrides(&self) -> StyleOverrides {
            self.inner.lock().unwrap().overrides.clone()
        }

        fn apps(&self) -> Vec<AppEntryInfo> {
            self.inner.lock().unwrap().apps.clone()
        }
    }

    fn base_snapshot(writable: bool) -> UISnapshot {
        let mut snapshot = UISnapshot::default();
        snapshot.config.revision = 1;
        snapshot.config.writable = writable;
        snapshot.config.language = "en".into();
        let mut notifications = BTreeMap::new();
        notifications.insert("Timeout".to_string(), "6000".to_string());
        snapshot.config.values.insert("Notifications".to_string(), notifications);
        let mut appearance = BTreeMap::new();
        appearance.insert("Scale".to_string(), "1".to_string());
        appearance.insert("Theme".to_string(), "dark".to_string());
        snapshot.config.values.insert("Appearance".to_string(), appearance);
        snapshot
    }

    fn app_for(backend: &TestBackend) -> AppState {
        let shared: SharedBackend = Arc::new(backend.clone());
        AppState::new(shared)
    }

    #[test]
    fn config_revision_change_keeps_unsaved_draft() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::ConfigDraft {
            section: "Notifications".into(),
            key: "Timeout".into(),
            value: "9000".into(),
        });
        assert!(app.is_dirty("Notifications", "Timeout"));

        backend.edit_snapshot(|snapshot| {
            snapshot.config.revision = 2;
            snapshot
                .config
                .values
                .get_mut("Appearance")
                .unwrap()
                .insert("Theme".into(), "light".into());
        });
        let _ = app.update(Message::Tick);

        assert_eq!(app.local.last_revision, 2);
        assert!(app.is_dirty("Notifications", "Timeout"));
        assert_eq!(app.draft_or("Notifications", "Timeout"), "9000");
        assert_eq!(
            app.local
                .config_drafts
                .get(&("Notifications".into(), "Timeout".into()))
                .map(String::as_str),
            Some("9000")
        );
    }

    #[test]
    fn config_change_retires_only_matching_saved_drafts() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::ConfigDraft {
            section: "Notifications".into(),
            key: "Timeout".into(),
            value: "9000".into(),
        });
        let _ = app.update(Message::ConfigSave {
            section: "Appearance".into(),
            key: "Scale".into(),
            value: "1.2".into(),
        });
        assert!(app.is_dirty("Notifications", "Timeout"));
        assert!(app.is_dirty("Appearance", "Scale"));
        assert!(app.local.pending_save);

        backend.edit_snapshot(|snapshot| {
            snapshot.config.revision = 2;
            snapshot
                .config
                .values
                .get_mut("Appearance")
                .unwrap()
                .insert("Scale".into(), "1.2".into());
        });
        let _ = app.update(Message::Tick);

        assert!(!app.is_dirty("Appearance", "Scale"));
        assert!(!app.local.config_drafts.contains_key(&("Appearance".into(), "Scale".into())));
        assert!(app.is_dirty("Notifications", "Timeout"));
        assert_eq!(app.draft_or("Notifications", "Timeout"), "9000");
        assert!(!app.local.pending_save);
    }

    #[test]
    fn config_conflict_keeps_local_draft() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::ConfigDraft {
            section: "Notifications".into(),
            key: "Timeout".into(),
            value: "9000".into(),
        });

        backend.edit_snapshot(|snapshot| {
            snapshot.config.revision = 2;
            snapshot
                .config
                .values
                .get_mut("Notifications")
                .unwrap()
                .insert("Timeout".into(), "7000".into());
        });
        let _ = app.update(Message::Tick);

        assert_eq!(app.effective_value("Notifications", "Timeout"), "7000");
        assert!(app.is_dirty("Notifications", "Timeout"));
        assert_eq!(app.draft_or("Notifications", "Timeout"), "9000");
    }

    #[test]
    fn config_open_from_app_uses_apps_category() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::ConfigOpen { app: Some("org.kde.foo".into()) });

        assert!(app.local.config_open);
        assert_eq!(app.local.config_category, 6);
        assert_eq!(app.local.apps.as_ref().map(Vec::len), Some(0));
        assert_eq!(
            backend.commands(),
            vec![
                Command::HistoryGroup("org.kde.foo".into()),
                Command::OpenHistory,
            ]
        );
    }

    #[test]
    fn config_open_from_centre_ignores_history_filter() {
        let backend = TestBackend::new(base_snapshot(true));
        backend.edit_snapshot(|snapshot| {
            snapshot.history.group_filter = "app:chat".into();
            snapshot.history.open = true;
        });
        let mut app = app_for(&backend);
        let _ = app.update(Message::ConfigOpen { app: None });

        assert!(app.local.config_open);
        assert_eq!(app.local.config_category, 0);
        assert!(app.local.apps.is_none());
        assert_eq!(backend.commands(), vec![Command::OpenHistory]);
    }

    #[test]
    fn dismiss_centre_hint_respects_read_only_config() {
        let backend = TestBackend::new(base_snapshot(false));
        let mut app = app_for(&backend);
        let _ = app.update(Message::DismissCentreHint);

        assert!(backend.commands().is_empty());
        assert!(!app.local.pending_save);
        assert!(!app.is_dirty("Appearance", "CentreHintDismissed"));
        assert_eq!(
            app.local.config_error.as_deref(),
            Some("Configuration is read-only; changes cannot be saved.")
        );
    }

    #[test]
    fn dismiss_centre_hint_saves_through_config_path() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::DismissCentreHint);

        assert_eq!(
            backend.commands(),
            vec![Command::EditConfig {
                section: "Appearance".into(),
                key: "CentreHintDismissed".into(),
                value: "true".into(),
            }]
        );
        assert!(app.is_dirty("Appearance", "CentreHintDismissed"));
        assert_eq!(app.draft_or("Appearance", "CentreHintDismissed"), "true");
        assert!(app.local.pending_save);
        assert_eq!(app.local.config_error, None);
    }

    #[test]
    fn font_dirty_clears_only_when_effective_font_matches() {
        let backend = TestBackend::new(base_snapshot(true));
        let mut app = app_for(&backend);
        let _ = app.update(Message::FontSave {
            region: "popup".into(),
            role: "body".into(),
            field: "size".into(),
            value: "18".into(),
        });
        let key = ("__font__".to_string(), "popup.body.size".to_string());
        assert!(app.local.config_dirty.contains(&key));
        assert_eq!(app.local.config_drafts.get(&key).map(String::as_str), Some("18"));

        // The applied style still has the default size: keep the dirty marker.
        app.refresh_style();
        assert!(app.local.config_dirty.contains(&key));

        backend.edit_overrides(|overrides| {
            overrides.font_popup.as_mut().unwrap().body_size = 18;
        });
        app.refresh_style();
        assert!(!app.local.config_dirty.contains(&key));
        assert_eq!(app.local.config_drafts.get(&key).map(String::as_str), Some("18"));
    }

    #[test]
    fn font_setting_matches_checks_all_fields_and_rejects_bad_keys() {
        let mut style = UiStyle::default();
        style.font_popup = FontRegionSettings {
            shared: false,
            title_main: "Inter".into(),
            title_fallbacks: vec!["Sans".into()],
            body_main: "Noto Sans".into(),
            body_fallbacks: Vec::new(),
            title_size: 22,
            title_weight: 700,
            title_spacing: 1.25,
            body_size: 15,
            body_weight: 400,
            body_spacing: -0.25,
        };
        style.font_panel = FontRegionSettings::default();

        assert!(font_setting_matches(&style, "popup.title.main", " Inter "));
        assert!(font_setting_matches(&style, "popup.body.size", "15"));
        assert!(font_setting_matches(&style, "popup.title.weight", "700"));
        assert!(font_setting_matches(&style, "popup.body.shared", " false "));
        assert!(font_setting_matches(&style, "popup.title.spacing", "1.25"));
        assert!(font_setting_matches(&style, "popup.body.spacing", "-0.25"));
        assert!(font_setting_matches(&style, "panel.title.size", "20"));
        assert!(font_setting_matches(&style, "panel.body.shared", "true"));

        assert!(!font_setting_matches(&style, "popup.body.spacing", "-0.24"));
        assert!(!font_setting_matches(&style, "popup.body.size", "18"));
        assert!(!font_setting_matches(&style, "panel.title.main", "Inter"));
        assert!(!font_setting_matches(&style, "popup.unknown.main", "Inter"));
        assert!(!font_setting_matches(&style, "popup.body.bogus", "15"));
        assert!(!font_setting_matches(&style, "desktop.body.size", "15"));
        assert!(!font_setting_matches(&style, "popup.body", "15"));
        assert!(!font_setting_matches(&style, "popup.body.size.extra", "15"));
    }
}
