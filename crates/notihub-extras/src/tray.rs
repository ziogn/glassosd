// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! StatusNotifierItem tray integration.
//!
//! Implements the minimal `org.kde.StatusNotifierItem` interface at
//! `/StatusNotifierItem` and the `com.canonical.dbusmenu` subset at
//! `/MenuBar` used by KDE Plasma, then registers the service with
//! `org.kde.StatusNotifierWatcher`. Icons are theme names only
//! (`IconName`); no pixmaps are transported. The three legacy states are
//! preserved: DND -`notifications-disabled`, badge + unread > 0 -`
//! notification-active`, otherwise `notifications`.
//!
//! Menu item ids are stable: root 0, Do Not Disturb 1, Open notification
//! centre 2, separator 3, Clear all 4. Menu clicks are delivered to the
//! caller as [`TrayAction`] values; the caller updates the handle afterwards.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use notihub_core::i18n::{lookup, lookupf, Lang};
use serde::Serialize;
use zbus::blocking::Connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Type, Value};

/// Object path of the StatusNotifierItem interface.
pub const ITEM_PATH: &str = "/StatusNotifierItem";
/// Object path of the dbusmenu interface.
pub const MENU_PATH: &str = "/MenuBar";
/// StatusNotifierItem interface name.
pub const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
/// dbusmenu interface name.
pub const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
/// StatusNotifierWatcher well-known name.
pub const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
/// StatusNotifierWatcher object path.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// StatusNotifierWatcher interface.
pub const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";
/// Default delay between registration attempts while the watcher is absent.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(5);

/// Stable dbusmenu item ids.
pub const MENU_ID_ROOT: i32 = 0;
pub const MENU_ID_DND: i32 = 1;
pub const MENU_ID_OPEN: i32 = 2;
pub const MENU_ID_SEPARATOR: i32 = 3;
pub const MENU_ID_CLEAR: i32 = 4;

/// Menu and activation actions delivered to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Do Not Disturb menu item clicked; the payload is the requested state
    /// (the inverse of the current state known to the tray).
    ToggleDnd(bool),
    /// "Open notification centre" clicked.
    OpenCentre,
    /// "Clear all" clicked.
    ClearAll,
    /// Left click on the tray icon (`Activate`). The caller decides whether
    /// this toggles notification history or opens the centre.
    Activate,
}

/// Callback invoked for tray actions. It is never called while the internal
/// state lock is held.
pub type TrayCallback = Arc<dyn Fn(TrayAction) + Send + Sync>;

/// Initial tray state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayConfig {
    pub dnd: bool,
    pub unread: u32,
    pub total: u32,
    pub badge_enabled: bool,
    pub lang: Lang,
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self {
            dnd: false,
            unread: 0,
            total: 0,
            badge_enabled: true,
            lang: Lang::En,
        }
    }
}

/// Pure tray presentation state; usable and testable without D-Bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub dnd: bool,
    pub unread: u32,
    pub total: u32,
    pub badge_enabled: bool,
    pub lang: Lang,
    pub notify_icon: Option<String>,
    pub tooltip_title: Option<String>,
    pub tooltip_description: Option<String>,
    pub revision: u32,
}

impl Default for TrayState {
    fn default() -> Self {
        Self::from_config(TrayConfig::default())
    }
}

impl TrayState {
    pub fn from_config(config: TrayConfig) -> Self {
        Self {
            dnd: config.dnd,
            unread: config.unread,
            total: config.total,
            badge_enabled: config.badge_enabled,
            lang: config.lang,
            notify_icon: None,
            tooltip_title: None,
            tooltip_description: None,
            revision: 0,
        }
    }

    /// Unread count as shown: DND hides the badge count.
    pub fn effective_unread(&self) -> u32 {
        if self.dnd {
            0
        } else {
            self.unread
        }
    }

    /// Icon theme name, honoring an explicit notification icon override.
    pub fn icon_name(&self) -> String {
        if let Some(icon) = &self.notify_icon {
            return icon.clone();
        }
        if self.dnd {
            "notifications-disabled".to_string()
        } else if self.badge_enabled && self.unread > 0 {
            "notification-active".to_string()
        } else {
            "notifications".to_string()
        }
    }

    /// Tooltip title and description (legacy semantics).
    pub fn tooltip(&self) -> (String, String) {
        let title = self
            .tooltip_title
            .clone()
            .unwrap_or_else(|| lookup(self.lang, "Notifications"));
        let description = if let Some(text) = &self.tooltip_description {
            text.clone()
        } else if self.dnd {
            lookup(self.lang, "Do Not Disturb is on")
        } else {
            let count = self.effective_unread();
            if count > 0 {
                plural(self.lang, "%1 new notification", "%1 new notifications", count)
            } else if self.total > 0 {
                plural(self.lang, "%1 notification", "%1 notifications", self.total)
            } else {
                lookup(self.lang, "No notifications")
            }
        };
        (title, description)
    }
}

fn plural(lang: Lang, singular: &str, plural: &str, count: u32) -> String {
    let key = match lang {
        Lang::En if count != 1 => plural,
        _ => singular,
    };
    lookupf(lang, key, &[&count.to_string()])
}

/// Tray state snapshot for callers and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub dnd: bool,
    pub unread: u32,
    pub total: u32,
    pub badge_enabled: bool,
    pub icon_name: String,
    pub tooltip_title: String,
    pub tooltip_description: String,
}

/// Errors from starting the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayError {
    Bus(String),
    Name(String),
    Serve(String),
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrayError::Bus(m) => write!(f, "tray: session bus error: {m}"),
            TrayError::Name(m) => write!(f, "tray: cannot own service name: {m}"),
            TrayError::Serve(m) => write!(f, "tray: cannot export D-Bus objects: {m}"),
        }
    }
}

impl std::error::Error for TrayError {}

/// A dbusmenu layout node. Serializes as `(ia{sv}av)`.
#[derive(Debug, Clone, Default, PartialEq, Type, Serialize)]
pub struct Layout {
    pub id: i32,
    pub properties: HashMap<String, OwnedValue>,
    pub children: Vec<Value<'static>>,
}

impl From<Layout> for Value<'static> {
    fn from(layout: Layout) -> Self {
        let structure = StructureBuilder::new()
            .add_field(layout.id)
            .add_field(layout.properties)
            .add_field(layout.children)
            .build()
            .expect("dbusmenu layout structure is valid");
        Value::Structure(structure)
    }
}

fn owned_string(value: impl Into<String>) -> OwnedValue {
    OwnedValue::try_from(Value::from(value.into())).expect("string is a D-Bus value")
}

fn menu_label(lang: Lang, key: &str) -> OwnedValue {
    owned_string(lookup(lang, key))
}

fn filter_properties(
    mut props: HashMap<String, OwnedValue>,
    property_names: &[String],
) -> HashMap<String, OwnedValue> {
    if !property_names.is_empty() {
        props.retain(|key, _| property_names.iter().any(|name| name == key));
    }
    props
}

fn root_properties() -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("children-display".to_string(), owned_string("submenu"));
    props
}

fn dnd_properties(state: &TrayState) -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("label".to_string(), menu_label(state.lang, "Do Not Disturb"));
    props.insert("enabled".to_string(), OwnedValue::from(true));
    props.insert("visible".to_string(), OwnedValue::from(true));
    props.insert("toggle-type".to_string(), owned_string("checkmark"));
    props.insert(
        "toggle-state".to_string(),
        OwnedValue::from(if state.dnd { 1i32 } else { 0i32 }),
    );
    props
}

fn open_properties(state: &TrayState) -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert(
        "label".to_string(),
        menu_label(state.lang, "Open notification centre"),
    );
    props.insert("enabled".to_string(), OwnedValue::from(true));
    props.insert("visible".to_string(), OwnedValue::from(true));
    props
}

fn separator_properties() -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("type".to_string(), owned_string("separator"));
    props.insert("visible".to_string(), OwnedValue::from(true));
    props
}

fn clear_properties(state: &TrayState) -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("label".to_string(), menu_label(state.lang, "Clear all"));
    props.insert("enabled".to_string(), OwnedValue::from(true));
    props.insert("visible".to_string(), OwnedValue::from(true));
    props
}

fn item_properties(state: &TrayState, id: i32) -> Option<HashMap<String, OwnedValue>> {
    match id {
        MENU_ID_ROOT => Some(root_properties()),
        MENU_ID_DND => Some(dnd_properties(state)),
        MENU_ID_OPEN => Some(open_properties(state)),
        MENU_ID_SEPARATOR => Some(separator_properties()),
        MENU_ID_CLEAR => Some(clear_properties(state)),
        _ => None,
    }
}

fn all_menu_ids() -> Vec<i32> {
    vec![
        MENU_ID_ROOT,
        MENU_ID_DND,
        MENU_ID_OPEN,
        MENU_ID_SEPARATOR,
        MENU_ID_CLEAR,
    ]
}

fn menu_layout(
    state: &TrayState,
    id: i32,
    recursion_depth: i32,
    property_names: &[String],
) -> Option<Layout> {
    let properties = item_properties(state, id)?;
    let properties = filter_properties(properties, property_names);
    let mut children = Vec::new();
    if id == MENU_ID_ROOT && recursion_depth != 0 {
        for child_id in [MENU_ID_DND, MENU_ID_OPEN, MENU_ID_SEPARATOR, MENU_ID_CLEAR] {
            let child = menu_layout(state, child_id, recursion_depth - 1, property_names)
                .expect("menu child exists");
            children.push(Value::from(child));
        }
    }
    Some(Layout {
        id,
        properties,
        children,
    })
}

/// Shared state between the SNI and menu interfaces and [`TrayHandle`].
struct TrayInner {
    // Set right after the connection is built. Interfaces are registered via
    // Builder::serve_at so the object-server dispatch task is spawned on
    // zbus's blocking runtime instead of requiring a caller-owned runtime.
    conn: OnceLock<Connection>,
    state: Mutex<TrayState>,
    callback: TrayCallback,
    service_name: String,
}

impl TrayInner {
    fn snapshot(&self) -> TrayState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Emit a D-Bus signal without panicking when called from a Tokio
    /// runtime context (e.g. a D-Bus interface callback). Outside a
    /// runtime the signal is sent synchronously; inside one it is spawned
    /// on the current runtime so state remains consistent and ordering
    /// between the state change and the signal is preserved.
    fn emit_signal<B>(&self, interface: &'static str, signal_name: &'static str, body: B)
    where
        B: Serialize + zbus::zvariant::DynamicType + Send + Sync + 'static,
    {
        let Some(conn) = self.conn.get().cloned() else {
            return;
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            // We are on a Tokio worker thread (for example a zbus D-Bus
            // dispatch task): a nested blocking call would panic, so use the
            // async connection directly and let the runtime drive it.
            let async_conn = conn.inner().clone();
            handle.spawn(async move {
                if let Err(err) = async_conn
                    .emit_signal(None::<&str>, ITEM_PATH, interface, signal_name, &body)
                    .await
                {
                    log::debug!("tray: {signal_name} signal failed: {err}");
                }
            });
        } else if let Err(err) =
            conn.emit_signal(None::<&str>, ITEM_PATH, interface, signal_name, &body)
        {
            log::debug!("tray: {signal_name} signal failed: {err}");
        }
    }

    fn emit_icon(&self) {
        self.emit_signal(SNI_INTERFACE, "NewIcon", ());
    }

    fn emit_tooltip(&self) {
        self.emit_signal(SNI_INTERFACE, "NewToolTip", ());
    }

    fn emit_menu_layout(&self, revision: u32) {
        self.emit_signal(MENU_INTERFACE, "LayoutUpdated", (revision, MENU_ID_ROOT));
    }
}

struct StatusNotifierItem {
    inner: Arc<TrayInner>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    // ---- properties -----------------------------------------------------
    #[zbus(property)]
    fn category(&self) -> String {
        "SystemServices".to_string()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "Active".to_string()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "notihub".to_string()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "Notifications".to_string()
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        self.inner.snapshot().icon_name()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
        let state = self.inner.snapshot();
        let (title, description) = state.tooltip();
        (state.icon_name(), Vec::new(), title, description)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).expect("static menu path is valid")
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        String::new()
    }

    // ---- methods --------------------------------------------------------
    fn activate(&self, _x: i32, _y: i32) {
        (self.inner.callback)(TrayAction::Activate);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn provide_xdg_activation_token(&self, token: String) {
        log::debug!("tray: ignored XDG activation token of {} chars", token.len());
    }

    // ---- signals --------------------------------------------------------
    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_overlay_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: String) -> zbus::Result<()>;
}

struct TrayMenu {
    inner: Arc<TrayInner>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl TrayMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".to_string()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".to_string()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let state = self.inner.snapshot();
        let layout = menu_layout(&state, parent_id, recursion_depth, &property_names)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("invalid menu id {parent_id}")))?;
        Ok((state.revision, layout))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let state = self.inner.snapshot();
        let requested = if ids.is_empty() { all_menu_ids() } else { ids };
        requested
            .into_iter()
            .filter_map(|id| {
                let props = item_properties(&state, id)?;
                Some((id, filter_properties(props, &property_names)))
            })
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let state = self.inner.snapshot();
        let props = item_properties(&state, id)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("invalid menu id {id}")))?;
        props
            .get(&name)
            .cloned()
            .ok_or_else(|| zbus::fdo::Error::UnknownProperty(name))
    }

    fn event(
        &self,
        id: i32,
        event_id: String,
        _data: OwnedValue,
        _timestamp: u32,
    ) -> zbus::fdo::Result<()> {
        if item_properties(&self.inner.snapshot(), id).is_none() {
            return Err(zbus::fdo::Error::InvalidArgs(format!("invalid menu id {id}")));
        }
        if event_id != "clicked" {
            return Ok(());
        }
        let action = match id {
            MENU_ID_DND => {
                let dnd = self.inner.snapshot().dnd;
                TrayAction::ToggleDnd(!dnd)
            }
            MENU_ID_OPEN => TrayAction::OpenCentre,
            MENU_ID_CLEAR => TrayAction::ClearAll,
            _ => return Ok(()),
        };
        (self.inner.callback)(action);
        Ok(())
    }

    fn event_group(
        &self,
        events: Vec<(i32, String, OwnedValue, u32)>,
    ) -> zbus::fdo::Result<Vec<i32>> {
        let mut errors = Vec::new();
        for (id, event_id, data, timestamp) in events {
            if let Err(zbus::fdo::Error::InvalidArgs(_)) = self.event(id, event_id, data, timestamp) {
                errors.push(id);
            }
        }
        Ok(errors)
    }

    fn about_to_show(&self, id: i32) -> zbus::fdo::Result<bool> {
        if item_properties(&self.inner.snapshot(), id).is_none() {
            return Err(zbus::fdo::Error::InvalidArgs(format!("invalid menu id {id}")));
        }
        Ok(false)
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        let state = self.inner.snapshot();
        let errors = ids
            .into_iter()
            .filter(|id| item_properties(&state, *id).is_none())
            .collect();
        (Vec::new(), errors)
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated_props: Vec<(i32, HashMap<String, OwnedValue>)>,
        removed_props: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;
}

/// Cheap clonable handle used by the daemon to update tray state.
#[derive(Clone)]
pub struct TrayHandle {
    inner: Arc<TrayInner>,
}

impl TrayHandle {
    /// Service name owned on the session bus, e.g.
    /// `org.kde.StatusNotifierItem-1234-1`.
    pub fn service_name(&self) -> &str {
        &self.inner.service_name
    }

    fn update_icon_and_tooltip(&self) {
        self.inner.emit_icon();
        self.inner.emit_tooltip();
    }

    pub fn set_dnd(&self, dnd: bool) {
        let revision = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.dnd == dnd {
                return;
            }
            state.dnd = dnd;
            state.revision = state.revision.wrapping_add(1);
            state.revision
        };
        self.update_icon_and_tooltip();
        self.inner.emit_menu_layout(revision);
    }

    pub fn set_unread(&self, unread: u32) {
        let changed = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = state.unread != unread;
            state.unread = unread;
            changed
        };
        if changed {
            self.update_icon_and_tooltip();
        }
    }

    pub fn set_total(&self, total: u32) {
        let changed = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = state.total != total;
            state.total = total;
            changed
        };
        if changed {
            self.update_icon_and_tooltip();
        }
    }

    pub fn set_badge_enabled(&self, enabled: bool) {
        let changed = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = state.badge_enabled != enabled;
            state.badge_enabled = enabled;
            changed
        };
        if changed {
            self.update_icon_and_tooltip();
        }
    }

    pub fn set_language(&self, lang: Lang) {
        let revision = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.lang == lang {
                return;
            }
            state.lang = lang;
            state.revision = state.revision.wrapping_add(1);
            state.revision
        };
        self.update_icon_and_tooltip();
        self.inner.emit_menu_layout(revision);
    }

    /// Override the icon theme name, or pass `None` to return to the
    /// computed DND/badge state icon.
    pub fn set_notify_icon(&self, icon: Option<String>) {
        let changed = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = state.notify_icon != icon;
            state.notify_icon = icon;
            changed
        };
        if changed {
            self.update_icon_and_tooltip();
        }
    }

    /// Override the tooltip title and/or description; `None` restores the
    /// computed localized text.
    pub fn set_tooltip(&self, title: Option<String>, description: Option<String>) {
        let changed = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let changed =
                state.tooltip_title != title || state.tooltip_description != description;
            state.tooltip_title = title;
            state.tooltip_description = description;
            changed
        };
        if changed {
            self.inner.emit_tooltip();
        }
    }

    pub fn snapshot(&self) -> TraySnapshot {
        let state = self.inner.snapshot();
        let (tooltip_title, tooltip_description) = state.tooltip();
        TraySnapshot {
            dnd: state.dnd,
            unread: state.unread,
            total: state.total,
            badge_enabled: state.badge_enabled,
            icon_name: state.icon_name(),
            tooltip_title,
            tooltip_description,
        }
    }
}

static INSTANCE: AtomicU32 = AtomicU32::new(1);

fn next_service_name() -> String {
    let instance = INSTANCE.fetch_add(1, Ordering::Relaxed);
    format!("org.kde.StatusNotifierItem-{}-{}", std::process::id(), instance)
}

fn build_connection(address: Option<&str>, inner: &Arc<TrayInner>) -> Result<Connection, TrayError> {
    let mut builder = match address {
        Some(address) => zbus::blocking::connection::Builder::address(address)
            .map_err(|e| TrayError::Bus(e.to_string()))?,
        None => zbus::blocking::connection::Builder::session()
            .map_err(|e| TrayError::Bus(e.to_string()))?,
    };
    builder = builder.method_timeout(Duration::from_secs(2));
    builder = builder
        .serve_at(
            ITEM_PATH,
            StatusNotifierItem {
                inner: inner.clone(),
            },
        )
        .map_err(|e| TrayError::Serve(e.to_string()))?;
    builder = builder
        .serve_at(
            MENU_PATH,
            TrayMenu {
                inner: inner.clone(),
            },
        )
        .map_err(|e| TrayError::Serve(e.to_string()))?;
    builder.build().map_err(|e| TrayError::Bus(e.to_string()))
}

fn register_with_watcher(connection: &Connection, service_name: &str) -> zbus::Result<()> {
    connection
        .call_method(
            Some(WATCHER_SERVICE),
            WATCHER_PATH,
            Some(WATCHER_INTERFACE),
            "RegisterStatusNotifierItem",
            &(service_name,),
        )
        .map(|_| ())
}

fn sleep_interruptible(interval: Duration, stop: &AtomicBool) -> bool {
    let step = Duration::from_millis(50);
    let mut remaining = interval;
    while !remaining.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let slice = remaining.min(step);
        std::thread::sleep(slice);
        remaining -= slice;
    }
    !stop.load(Ordering::Relaxed)
}

/// Running tray service. Keep it alive while the tray should be shown;
/// dropping it stops the watcher retry thread. Cloned [`TrayHandle`] values
/// can still update the exported state until the service is dropped.
pub struct TrayService {
    handle: TrayHandle,
    connection: Connection,
    stop: Arc<AtomicBool>,
    watcher_thread: Option<JoinHandle<()>>,
}

impl TrayService {
    /// Start the tray on the session bus with default state.
    pub fn start(callback: TrayCallback) -> Result<Self, TrayError> {
        Self::start_with(TrayConfig::default(), callback)
    }

    /// Start the tray on the session bus with initial state.
    pub fn start_with(config: TrayConfig, callback: TrayCallback) -> Result<Self, TrayError> {
        Self::start_at(None, config, callback, RETRY_INTERVAL)
    }

    /// Start the tray on an explicit bus address (for tests or private
    /// buses). `None` uses the session bus. The watcher is contacted once
    /// synchronously; if it is not present, a background thread retries every
    /// `retry_interval` without failing startup.
    pub fn start_at(
        address: Option<&str>,
        config: TrayConfig,
        callback: TrayCallback,
        retry_interval: Duration,
    ) -> Result<Self, TrayError> {
        let service_name = next_service_name();
        let inner = Arc::new(TrayInner {
            conn: OnceLock::new(),
            state: Mutex::new(TrayState::from_config(config)),
            callback,
            service_name: service_name.clone(),
        });
        let connection = build_connection(address, &inner)?;
        if inner.conn.set(connection.clone()).is_err() {
            return Err(TrayError::Serve("connection already initialized".to_string()));
        }
        connection
            .request_name(service_name.as_str())
            .map_err(|e| TrayError::Name(e.to_string()))?;

        let stop = Arc::new(AtomicBool::new(false));
        let watcher_thread = match register_with_watcher(&connection, &service_name) {
            Ok(()) => {
                log::debug!("tray: registered {service_name} with StatusNotifierWatcher");
                None
            }
            Err(err) => {
                log::info!(
                    "tray: StatusNotifierWatcher unavailable ({err}); will retry registration every {:?}",
                    retry_interval
                );
                let thread_stop = stop.clone();
                let thread_conn = connection.clone();
                let thread_name = service_name.clone();
                match std::thread::Builder::new()
                    .name("notihub-tray-watcher".into())
                    .spawn(move || {
                        loop {
                            if thread_stop.load(Ordering::Relaxed) {
                                break;
                            }
                            if register_with_watcher(&thread_conn, &thread_name).is_ok() {
                                log::debug!(
                                    "tray: registered {thread_name} with StatusNotifierWatcher"
                                );
                                break;
                            }
                            if !sleep_interruptible(retry_interval, &thread_stop) {
                                break;
                            }
                        }
                    }) {
                    Ok(thread) => Some(thread),
                    Err(e) => {
                        log::warn!("tray: cannot start watcher retry thread: {e}");
                        None
                    }
                }
            }
        };

        Ok(Self {
            handle: TrayHandle { inner },
            connection,
            stop,
            watcher_thread,
        })
    }

    pub fn handle(&self) -> TrayHandle {
        self.handle.clone()
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.watcher_thread.take() {
            let _ = thread.join();
        }
        // Closing the bus connection removes the exported objects and releases
        // the well-known name. The object server holds an Arc back to the tray
        // state, so dropping the last handle alone would not necessarily close
        // the connection promptly.
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let async_conn = self.connection.inner().clone();
            handle.spawn(async move {
                let _ = async_conn.close().await;
            });
        } else {
            let _ = self.connection.clone().close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_selection_follows_legacy_rules() {
        let mut state = TrayState::default();
        assert_eq!(state.icon_name(), "notifications");
        state.unread = 2;
        assert_eq!(state.icon_name(), "notification-active");
        state.badge_enabled = false;
        assert_eq!(state.icon_name(), "notifications");
        state.badge_enabled = true;
        state.dnd = true;
        assert_eq!(state.icon_name(), "notifications-disabled");
        state.notify_icon = Some("custom-icon".into());
        assert_eq!(state.icon_name(), "custom-icon");
    }

    #[test]
    fn tooltip_follows_legacy_semantics_in_english() {
        let mut state = TrayState::default();
        assert_eq!(
            state.tooltip(),
            ("Notifications".to_string(), "No notifications".to_string())
        );
        state.total = 4;
        assert_eq!(state.tooltip().1, "4 notifications");
        state.total = 1;
        assert_eq!(state.tooltip().1, "1 notification");
        state.unread = 1;
        assert_eq!(state.tooltip().1, "1 new notification");
        state.unread = 3;
        assert_eq!(state.tooltip().1, "3 new notifications");
        state.dnd = true;
        assert_eq!(state.effective_unread(), 0);
        assert_eq!(state.tooltip().1, "Do Not Disturb is on");
    }

    #[test]
    fn tooltip_and_menu_labels_use_chinese_catalog() {
        let state = TrayState::from_config(TrayConfig {
            unread: 3,
            total: 5,
            lang: Lang::ZhCn,
            ..Default::default()
        });
        let (title, description) = state.tooltip();
        assert_eq!(title, lookup(Lang::ZhCn, "Notifications"));
        assert_eq!(description, "3 条新通知");

        let props = item_properties(&state, MENU_ID_DND).unwrap();
        let label = String::try_from(props.get("label").unwrap().try_clone().unwrap()).unwrap();
        assert_eq!(label, lookup(Lang::ZhCn, "Do Not Disturb"));
        let checked = i32::try_from(props.get("toggle-state").unwrap().try_clone().unwrap()).unwrap();
        assert_eq!(checked, 0);
    }

    #[test]
    fn badge_disabled_only_changes_icon_not_tooltip() {
        let state = TrayState::from_config(TrayConfig {
            unread: 2,
            badge_enabled: false,
            ..Default::default()
        });
        assert_eq!(state.icon_name(), "notifications");
        assert_eq!(state.tooltip().1, "2 new notifications");
    }

    #[test]
    fn menu_layout_has_stable_ids_and_toggle_state() {
        let mut state = TrayState::default();
        state.dnd = true;
        let layout = menu_layout(&state, MENU_ID_ROOT, -1, &[]).unwrap();
        assert_eq!(layout.id, MENU_ID_ROOT);
        assert_eq!(layout.children.len(), 4);
        fn layout_fields(value: &Value<'static>) -> (i32, HashMap<String, OwnedValue>, Vec<Value<'static>>) {
            let cloned = value.try_clone().unwrap();
            let Value::Structure(structure) = cloned else {
                panic!("child is not a structure");
            };
            let mut fields = structure.into_fields();
            let id: i32 = fields.remove(0).downcast().unwrap();
            let properties: HashMap<String, OwnedValue> = fields
                .remove(0)
                .downcast()
                .unwrap_or_else(|_| panic!("expected property map"));
            let children: Vec<Value<'static>> = fields
                .remove(0)
                .downcast()
                .unwrap_or_else(|_| panic!("expected children"));
            (id, properties, children)
        }
        let ids: Vec<i32> = layout
            .children
            .iter()
            .map(|child| layout_fields(child).0)
            .collect();
        assert_eq!(
            ids,
            vec![MENU_ID_DND, MENU_ID_OPEN, MENU_ID_SEPARATOR, MENU_ID_CLEAR]
        );
        let (_, dnd_props, _) = layout_fields(&layout.children[0]);
        let checked = i32::try_from(dnd_props.get("toggle-state").unwrap().try_clone().unwrap()).unwrap();
        assert_eq!(checked, 1);

        // depth 0 returns no children; property filter keeps only requested keys
        let shallow = menu_layout(&state, MENU_ID_ROOT, 0, &["children-display".to_string()]).unwrap();
        assert!(shallow.children.is_empty());
        assert_eq!(shallow.properties.len(), 1);
        assert!(menu_layout(&state, 99, 0, &[]).is_none());
    }

    #[test]
    fn invalid_bus_address_returns_error() {
        let callback: TrayCallback = Arc::new(|_| {});
        let result = TrayService::start_at(
            Some("unix:path=/nonexistent/notihub-test-bus"),
            TrayConfig::default(),
            callback,
            Duration::from_millis(50),
        );
        assert!(matches!(result, Err(TrayError::Bus(_))));
    }
}
