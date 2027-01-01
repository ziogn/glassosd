// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! KDE KGlobalAccel global shortcuts.
//!
//! The daemon registers two actions with `org.kde.kglobalaccel`
//! (`/kglobalaccel`, interface `org.kde.KGlobalAccel`):
//!
//! | objectName       | text                            | default       |
//! |------------------|---------------------------------|---------------|
//! | `toggle_dnd`     | `Toggle Do Not Disturb`         | `Meta+Shift+N` |
//! | `toggle_history` | `Toggle notification history`   | `Meta+N`       |
//!
//! Action ids are the four KGlobalAccel fields
//! `[componentUnique, actionUnique, componentFriendly, actionFriendly]`.
//! Shortcuts are transferred as Qt `toCombined()` integers: modifier bits are
//! `Shift 0x02000000`, `Control 0x04000000`, `Alt 0x08000000`,
//! `Meta 0x10000000` and `Key_N 0x4E`, so `Meta+Shift+N` is
//! `0x1200004E` and `Meta+N` is `0x1000004E`.
//!
//! Registration mirrors `KGlobalAccel::setShortcut` in KF6: `doRegister`
//! with the action id, then `setShortcut(actionId, [combined], SetPresent)`
//! for the active shortcut and `setShortcut(..., IsDefault)` for the default.
//! Some builds expose `setShortcutKeys`; it is used as a fallback when
//! `setShortcut` reports `UnknownMethod`.
//!
//! When the kglobalaccel service is not present the start function logs an
//! info message and returns `Ok(None)`; no thread is left behind.

use std::fmt;
use std::sync::Arc;
use std::thread::JoinHandle;

use tokio::sync::oneshot;

/// D-Bus service, path and interface of KGlobalAccel.
pub const KGE_SERVICE: &str = "org.kde.kglobalaccel";
pub const KGE_PATH: &str = "/kglobalaccel";
pub const KGE_INTERFACE: &str = "org.kde.KGlobalAccel";

/// Component identifiers.
pub const COMPONENT_NAME: &str = "notihub";
pub const COMPONENT_DISPLAY_NAME: &str = "notiHub";

/// Action unique names.
pub const ACTION_TOGGLE_DND: &str = "toggle_dnd";
pub const ACTION_TOGGLE_HISTORY: &str = "toggle_history";

/// Friendly action names.
pub const ACTION_TEXT_TOGGLE_DND: &str = "Toggle Do Not Disturb";
pub const ACTION_TEXT_TOGGLE_HISTORY: &str = "Toggle notification history";

/// Qt modifier / key constants used by `QKeySequence::toCombined()`.
pub const QT_SHIFT: i32 = 0x0200_0000;
pub const QT_CONTROL: i32 = 0x0400_0000;
pub const QT_ALT: i32 = 0x0800_0000;
pub const QT_META: i32 = 0x1000_0000;
pub const QT_KEY_N: i32 = 0x4E;

/// Default combined shortcut for `Toggle Do Not Disturb` (Meta+Shift+N).
pub const DEFAULT_TOGGLE_DND_KEY: i32 = QT_META | QT_SHIFT | QT_KEY_N;
/// Default combined shortcut for `Toggle notification history` (Meta+N).
pub const DEFAULT_TOGGLE_HISTORY_KEY: i32 = QT_META | QT_KEY_N;

/// KGlobalAccel `SetShortcutFlag` values.
pub const SHORTCUT_FLAG_SET_PRESENT: u32 = 2;
pub const SHORTCUT_FLAG_NO_AUTOLOADING: u32 = 4;
pub const SHORTCUT_FLAG_IS_DEFAULT: u32 = 8;

/// Shortcut event delivered to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutEvent {
    ToggleDnd,
    ToggleHistory,
}

/// Callback invoked when a registered shortcut is pressed.
pub type ShortcutCallback = Arc<dyn Fn(ShortcutEvent) + Send + Sync>;

/// Errors from starting the global shortcut listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    Bus(String),
    Registration(String),
    Worker(String),
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShortcutError::Bus(m) => write!(f, "shortcuts: D-Bus error: {m}"),
            ShortcutError::Registration(m) => write!(f, "shortcuts: registration failed: {m}"),
            ShortcutError::Worker(m) => write!(f, "shortcuts: worker failed: {m}"),
        }
    }
}

impl std::error::Error for ShortcutError {}

/// Build a KGlobalAccel action id (four QString fields).
pub fn make_action_id(
    component_unique: &str,
    action_unique: &str,
    component_friendly: &str,
    action_friendly: &str,
) -> Vec<String> {
    vec![
        component_unique.to_string(),
        action_unique.to_string(),
        component_friendly.to_string(),
        action_friendly.to_string(),
    ]
}

/// Action id for `toggle_dnd`.
pub fn toggle_dnd_action_id() -> Vec<String> {
    make_action_id(
        COMPONENT_NAME,
        ACTION_TOGGLE_DND,
        COMPONENT_DISPLAY_NAME,
        ACTION_TEXT_TOGGLE_DND,
    )
}

/// Action id for `toggle_history`.
pub fn toggle_history_action_id() -> Vec<String> {
    make_action_id(
        COMPONENT_NAME,
        ACTION_TOGGLE_HISTORY,
        COMPONENT_DISPLAY_NAME,
        ACTION_TEXT_TOGGLE_HISTORY,
    )
}

/// Convert Qt modifiers and a Qt key code to the combined integer used by
/// KGlobalAccel.
pub fn combined_shortcut(modifiers: i32, key: i32) -> i32 {
    modifiers | key
}

fn action_matches(action: &str, name: &str) -> bool {
    action == name
        || action
            .strip_suffix(name)
            .map(|prefix| {
                prefix.ends_with('/') || prefix.ends_with(':') || prefix.ends_with('_')
            })
            .unwrap_or(false)
}

/// Map an action name (possibly prefixed by the component, e.g.
/// `notihub/toggle_dnd`) to a [`ShortcutEvent`].
pub fn shortcut_event_from_action(action: &str) -> Option<ShortcutEvent> {
    let action = action.trim();
    if action_matches(action, ACTION_TOGGLE_DND) {
        Some(ShortcutEvent::ToggleDnd)
    } else if action_matches(action, ACTION_TOGGLE_HISTORY) {
        Some(ShortcutEvent::ToggleHistory)
    } else {
        None
    }
}

/// Map component and action names from `globalShortcutPressed` to an event.
/// Only events for the `notihub` component are accepted.
pub fn shortcut_event_from_names(component: &str, action: &str) -> Option<ShortcutEvent> {
    if component != COMPONENT_NAME {
        return None;
    }
    shortcut_event_from_action(action)
}

fn parse_signal_args(msg: &zbus::Message) -> Option<(String, String)> {
    // KGlobalAccel's documented signal: (componentName: s, actionId: s,
    // timestamp: x). Some versions / mocks emit an action-id list instead.
    if let Ok((component, action, _timestamp)) =
        msg.body().deserialize::<(String, String, i64)>()
    {
        return Some((component, action));
    }
    if let Ok((component, action_ids, _timestamp)) =
        msg.body().deserialize::<(String, Vec<String>, i64)>()
    {
        let action = if action_ids.len() >= 2 && action_ids.first().map(|v| v == &component).unwrap_or(false)
        {
            action_ids[1].clone()
        } else {
            action_ids
                .iter()
                .find(|value| shortcut_event_from_action(value).is_some())
                .or_else(|| action_ids.first())
                .cloned()
                .unwrap_or_default()
        };
        return Some((component, action));
    }
    None
}

/// Convert a raw `globalShortcutPressed` D-Bus signal into a
/// [`ShortcutEvent`]. Other interfaces, members and components return `None`.
pub fn shortcut_event_from_message(msg: &zbus::Message) -> Option<ShortcutEvent> {
    if msg.message_type() != zbus::message::Type::Signal {
        return None;
    }
    let header = msg.header();
    if header.interface()?.as_str() != KGE_INTERFACE {
        return None;
    }
    if header.member()?.as_str() != "globalShortcutPressed" {
        return None;
    }
    let (component, action) = parse_signal_args(msg)?;
    shortcut_event_from_names(&component, &action)
}

/// Convert a signal from the current owner of `org.kde.kglobalaccel` into a
/// [`ShortcutEvent`]. Signals from any other sender or path are ignored even
/// when they spoof the interface, member and payload.
pub fn shortcut_event_from_verified_message(
    msg: &zbus::Message,
    owner: &str,
) -> Option<ShortcutEvent> {
    let header = msg.header();
    if header.sender().map(|sender| sender.as_str()) != Some(owner) {
        return None;
    }
    if header.path().map(|path| path.as_str()) != Some(KGE_PATH) {
        return None;
    }
    shortcut_event_from_message(msg)
}

/// Running shortcut listener. Dropping it stops the worker thread.
pub struct ShortcutService {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    action_ids: Vec<Vec<String>>,
}

impl ShortcutService {
    /// Start listening on the session bus. Returns `Ok(None)` when
    /// `org.kde.kglobalaccel` is not running on the bus.
    pub fn start(callback: ShortcutCallback) -> Result<Option<Self>, ShortcutError> {
        Self::start_at(None, callback)
    }

    /// Start listening on an explicit D-Bus address (`None` = session bus).
    pub fn start_at(
        address: Option<&str>,
        callback: ShortcutCallback,
    ) -> Result<Option<Self>, ShortcutError> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<bool, ShortcutError>>();
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let address = address.map(str::to_string);
        let thread = std::thread::Builder::new()
            .name("notihub-shortcuts".into())
            .spawn(move || {
                run_worker(address, callback, ready_tx, stop_rx);
            })
            .map_err(|e| ShortcutError::Worker(e.to_string()))?;

        match ready_rx.recv() {
            Ok(Ok(true)) => Ok(Some(Self {
                stop: Some(stop_tx),
                thread: Some(thread),
                action_ids: vec![toggle_dnd_action_id(), toggle_history_action_id()],
            })),
            Ok(Ok(false)) => {
                let _ = thread.join();
                Ok(None)
            }
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err(ShortcutError::Worker(
                    "shortcut worker exited before reporting".into(),
                ))
            }
        }
    }

    /// Action ids registered with KGlobalAccel.
    pub fn action_ids(&self) -> &[Vec<String>] {
        &self.action_ids
    }

    /// Stop the listener and wait for the worker thread to exit.
    pub fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ShortcutService {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn call_name_has_owner(connection: &zbus::Connection) -> zbus::Result<bool> {
    let reply = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(KGE_SERVICE,),
        )
        .await?;
    let (owned,) = reply.body().deserialize::<(bool,)>()?;
    Ok(owned)
}

async fn call_name_owner(connection: &zbus::Connection) -> zbus::Result<String> {
    let reply = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(KGE_SERVICE,),
        )
        .await?;
    let (owner,) = reply.body().deserialize::<(String,)>()?;
    Ok(owner)
}

fn match_rule() -> String {
    format!(
        "type='signal',sender='{KGE_SERVICE}',interface='{KGE_INTERFACE}',member='globalShortcutPressed'"
    )
}

async fn call_set_shortcut(
    connection: &zbus::Connection,
    method: &str,
    action_id: &[String],
    keys: &[i32],
    flags: u32,
) -> zbus::Result<Vec<i32>> {
    let reply = connection
        .call_method(
            Some(KGE_SERVICE),
            KGE_PATH,
            Some(KGE_INTERFACE),
            method,
            &(action_id.to_vec(), keys.to_vec(), flags),
        )
        .await?;
    let (keys,) = reply.body().deserialize::<(Vec<i32>,)>()?;
    Ok(keys)
}

async fn register_action(
    connection: &zbus::Connection,
    action_id: &[String],
    keys: &[i32],
) -> Result<Vec<i32>, ShortcutError> {
    // doRegister registers the component/action with the daemon. Older
    // services without it are tolerated: setShortcut still carries the id.
    match connection
        .call_method(
            Some(KGE_SERVICE),
            KGE_PATH,
            Some(KGE_INTERFACE),
            "doRegister",
            &(action_id.to_vec(),),
        )
        .await
    {
        Ok(_) => {}
        Err(zbus::Error::MethodError(name, _, _)) if name.as_str().ends_with("UnknownMethod") => {
            log::debug!("shortcuts: KGlobalAccel has no doRegister; continuing");
        }
        Err(err) => {
            return Err(ShortcutError::Registration(format!(
                "doRegister({}) failed: {err}",
                action_id.first().map(String::as_str).unwrap_or("?")
            )));
        }
    }

    // Active shortcut: SetPresent marks it active; no NoAutoloading flag so a
    // user-configured shortcut stored by kglobalaccel wins.
    let active = match call_set_shortcut(
        connection,
        "setShortcut",
        action_id,
        keys,
        SHORTCUT_FLAG_SET_PRESENT,
    )
    .await
    {
        Ok(keys) => keys,
        Err(zbus::Error::MethodError(name, _, _)) if name.as_str().ends_with("UnknownMethod") => {
            call_set_shortcut(
                connection,
                "setShortcutKeys",
                action_id,
                keys,
                SHORTCUT_FLAG_SET_PRESENT,
            )
            .await
            .map_err(|err| {
                ShortcutError::Registration(format!(
                    "setShortcutKeys({}) failed: {err}",
                    action_id.get(1).map(String::as_str).unwrap_or("?")
                ))
            })?
        }
        Err(err) => {
            return Err(ShortcutError::Registration(format!(
                "setShortcut({}) failed: {err}",
                action_id.get(1).map(String::as_str).unwrap_or("?")
            )));
        }
    };
    if active.is_empty() {
        log::warn!(
            "shortcuts: {} got no active shortcut (conflict?); default may still apply",
            action_id.get(1).map(String::as_str).unwrap_or("?")
        );
    }

    // Default shortcut: IsDefault lets "reset to defaults" restore it.
    match call_set_shortcut(
        connection,
        "setShortcut",
        action_id,
        keys,
        SHORTCUT_FLAG_IS_DEFAULT,
    )
    .await
    {
        Ok(_) => {}
        Err(zbus::Error::MethodError(name, _, _)) if name.as_str().ends_with("UnknownMethod") => {
            if let Err(err) = call_set_shortcut(
                connection,
                "setShortcutKeys",
                action_id,
                keys,
                SHORTCUT_FLAG_IS_DEFAULT,
            )
            .await
            {
                log::warn!("shortcuts: cannot set default shortcut: {err}");
            }
        }
        Err(err) => log::warn!("shortcuts: cannot set default shortcut: {err}"),
    }

    Ok(active)
}

fn run_worker(
    address: Option<String>,
    callback: ShortcutCallback,
    ready_tx: std::sync::mpsc::Sender<Result<bool, ShortcutError>>,
    mut stop_rx: oneshot::Receiver<()>,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        let _ = ready_tx.send(Err(ShortcutError::Worker(
            "cannot start tokio runtime".into(),
        )));
        return;
    };

    runtime.block_on(async move {
        let setup = async {
            let connection = match address.as_deref() {
                Some(address) => {
                    let builder = zbus::connection::Builder::address(address)
                        .map_err(|err| ShortcutError::Bus(err.to_string()))?;
                    builder
                        .build()
                        .await
                        .map_err(|err| ShortcutError::Bus(err.to_string()))?
                }
                None => {
                    let builder = zbus::connection::Builder::session()
                        .map_err(|err| ShortcutError::Bus(err.to_string()))?;
                    builder
                        .build()
                        .await
                        .map_err(|err| ShortcutError::Bus(err.to_string()))?
                }
            };
            let owned = call_name_has_owner(&connection)
                .await
                .map_err(|err| ShortcutError::Bus(err.to_string()))?;
            if !owned {
                log::info!(
                    "shortcuts: {KGE_SERVICE} is not running; global shortcuts are disabled"
                );
                return Ok(None);
            }

            let owner = call_name_owner(&connection)
                .await
                .map_err(|err| ShortcutError::Bus(err.to_string()))?;

            let actions = [
                (toggle_dnd_action_id(), DEFAULT_TOGGLE_DND_KEY),
                (toggle_history_action_id(), DEFAULT_TOGGLE_HISTORY_KEY),
            ];
            for (action_id, key) in &actions {
                let actual = register_action(&connection, action_id, &[*key]).await?;
                log::debug!(
                    "shortcuts: registered {}/{} (default 0x{:08x}, active {:?})",
                    action_id[0],
                    action_id[1],
                    key,
                    actual
                );
            }

            let rule = match_rule();
            connection
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "AddMatch",
                    &(rule.as_str(),),
                )
                .await
                .map_err(|err| ShortcutError::Registration(format!("AddMatch failed: {err}")))?;
            Ok::<Option<(zbus::Connection, String)>, ShortcutError>(Some((connection, owner)))
        }
        .await;

        let (connection, owner) = match setup {
            Ok(Some((connection, owner))) => {
                let _ = ready_tx.send(Ok(true));
                (connection, owner)
            }
            Ok(None) => {
                let _ = ready_tx.send(Ok(false));
                return;
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

        use futures_util::StreamExt;
        let mut stream = zbus::MessageStream::from(&connection);
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                message = stream.next() => {
                    match message {
                        Some(Ok(msg)) => {
                            if let Some(event) = shortcut_event_from_verified_message(&msg, &owner) {
                                callback(event);
                            }
                        }
                        Some(Err(err)) => {
                            log::warn!("notihub-shortcuts: D-Bus message error: {err}");
                        }
                        None => break,
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_ids_have_four_fields_and_stable_names() {
        let dnd = toggle_dnd_action_id();
        assert_eq!(
            dnd,
            vec![
                "notihub".to_string(),
                "toggle_dnd".to_string(),
                "notiHub".to_string(),
                "Toggle Do Not Disturb".to_string()
            ]
        );
        let history = toggle_history_action_id();
        assert_eq!(
            history,
            vec![
                "notihub".to_string(),
                "toggle_history".to_string(),
                "notiHub".to_string(),
                "Toggle notification history".to_string()
            ]
        );
        assert_eq!(make_action_id("a", "b", "c", "d").len(), 4);
    }

    #[test]
    fn default_shortcut_integers_match_qt_combined() {
        assert_eq!(DEFAULT_TOGGLE_DND_KEY, 0x1200_004E);
        assert_eq!(DEFAULT_TOGGLE_DND_KEY, 301_989_966);
        assert_eq!(DEFAULT_TOGGLE_HISTORY_KEY, 0x1000_004E);
        assert_eq!(DEFAULT_TOGGLE_HISTORY_KEY, 268_435_534);
        assert_eq!(
            combined_shortcut(QT_META | QT_SHIFT, QT_KEY_N),
            DEFAULT_TOGGLE_DND_KEY
        );
    }

    #[test]
    fn action_names_accept_plain_and_prefixed_forms() {
        assert_eq!(
            shortcut_event_from_action("toggle_dnd"),
            Some(ShortcutEvent::ToggleDnd)
        );
        assert_eq!(
            shortcut_event_from_action("notihub/toggle_dnd"),
            Some(ShortcutEvent::ToggleDnd)
        );
        assert_eq!(
            shortcut_event_from_action("notihub_toggle_history"),
            Some(ShortcutEvent::ToggleHistory)
        );
        assert_eq!(
            shortcut_event_from_message(&signal_message("notihub", "toggle_history", 0i64)),
            Some(ShortcutEvent::ToggleHistory)
        );
        assert_eq!(
            shortcut_event_from_message(&signal_message("other", "toggle_history", 0i64)),
            None
        );
        assert_eq!(shortcut_event_from_action("something_else"), None);
    }

    fn signal_message(component: &str, action: &str, timestamp: i64) -> zbus::Message {
        zbus::Message::signal(KGE_PATH, KGE_INTERFACE, "globalShortcutPressed")
            .unwrap()
            .build(&(component, action, timestamp))
            .unwrap()
    }

    #[test]
    fn action_id_list_signal_is_parsed_robustly() {
        let message = zbus::Message::signal(KGE_PATH, KGE_INTERFACE, "globalShortcutPressed")
            .unwrap()
            .build(&(
                "notihub",
                vec!["notihub".to_string(), "toggle_dnd".to_string()],
                0i64,
            ))
            .unwrap();
        assert_eq!(
            shortcut_event_from_message(&message),
            Some(ShortcutEvent::ToggleDnd)
        );
    }

    #[test]
    fn unrelated_signals_are_ignored() {
        let message = zbus::Message::signal(KGE_PATH, KGE_INTERFACE, "otherSignal")
            .unwrap()
            .build(&("notihub", "toggle_dnd", 0i64))
            .unwrap();
        assert_eq!(shortcut_event_from_message(&message), None);
        let message = zbus::Message::signal("/kglobalaccel", "org.example.Other", "globalShortcutPressed")
            .unwrap()
            .build(&("notihub", "toggle_dnd", 0i64))
            .unwrap();
        assert_eq!(shortcut_event_from_message(&message), None);
    }

    #[test]
    fn invalid_bus_address_returns_bus_error() {
        let callback: ShortcutCallback = Arc::new(|_| {});
        let result =
            ShortcutService::start_at(Some("unix:path=/nonexistent/notihub-test-bus"), callback);
        assert!(matches!(result, Err(ShortcutError::Bus(_))));
    }

    #[test]
    fn malformed_signal_does_not_panic() {
        let message = zbus::Message::signal(KGE_PATH, KGE_INTERFACE, "globalShortcutPressed")
            .unwrap()
            .build(&(42u32,))
            .unwrap();
        assert_eq!(shortcut_event_from_message(&message), None);
    }

    #[test]
    fn match_rule_filters_by_kglobalaccel_well_known_name() {
        let rule = match_rule();
        assert!(rule.contains("type='signal'"), "{rule}");
        assert!(rule.contains("sender='org.kde.kglobalaccel'"), "{rule}");
        assert!(rule.contains("interface='org.kde.KGlobalAccel'"), "{rule}");
        assert!(rule.contains("member='globalShortcutPressed'"), "{rule}");
    }

    fn signal_message_with_sender(
        sender: &str,
        path: &str,
        component: &str,
        action: &str,
        timestamp: i64,
    ) -> zbus::Message {
        zbus::Message::signal(path, KGE_INTERFACE, "globalShortcutPressed")
            .unwrap()
            .sender(sender)
            .unwrap()
            .build(&(component, action, timestamp))
            .unwrap()
    }

    #[test]
    fn verified_signal_requires_current_owner_and_path() {
        let owner = ":1.42";
        let valid = signal_message_with_sender(owner, KGE_PATH, "notihub", "toggle_dnd", 1i64);
        assert_eq!(
            shortcut_event_from_verified_message(&valid, owner),
            Some(ShortcutEvent::ToggleDnd)
        );

        let wrong_owner = signal_message_with_sender(":1.43", KGE_PATH, "notihub", "toggle_history", 1i64);
        assert_eq!(shortcut_event_from_verified_message(&wrong_owner, owner), None);

        let wrong_path = signal_message_with_sender(owner, "/spoofed", "notihub", "toggle_history", 1i64);
        assert_eq!(shortcut_event_from_verified_message(&wrong_path, owner), None);

        // Messages without a sender header are still accepted by the payload
        // parser (unit-test helper), but never by the verified entry point.
        let no_sender = signal_message("notihub", "toggle_history", 1i64);
        assert_eq!(
            shortcut_event_from_message(&no_sender),
            Some(ShortcutEvent::ToggleHistory)
        );
        assert_eq!(shortcut_event_from_verified_message(&no_sender, owner), None);
    }
}
