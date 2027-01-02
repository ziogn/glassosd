// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Portal notification relay, ported from C++ `src/portalrelay.cpp`.
//!
//! When notiHub does not serve org.freedesktop.Notifications itself (or
//! `[Notifications] Portal=false`), the portal backend still answers the
//! frontend and forwards each notification to whoever owns
//! org.freedesktop.Notifications. Signals from that daemon are mapped back
//! to portal action responses and the application's own actions.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use futures_util::StreamExt;
use notihub_core::markup::escape_html;
use notihub_core::notification::{ImageData, Urgency};
use zbus::zvariant::{OwnedValue, StructureBuilder, Value};
use zbus::{MatchRule, MessageStream};

use crate::handle::OutSignal;
use crate::state::Shared;
use crate::wire;
use crate::dbus_portal::{portal_display_hints, portal_sound_name};

const FDO_SERVICE: &str = "org.freedesktop.Notifications";
const FDO_PATH: &str = "/org/freedesktop/Notifications";
const FDO_IFACE: &str = "org.freedesktop.Notifications";

/// Separator neither app id nor portal id can contain (C++ keyFor).
pub fn key_for(app_id: &str, portal_id: &str) -> String {
    format!("{app_id}\u{1f}{portal_id}")
}

#[derive(Debug, Clone, Default)]
pub struct RelayEntry {
    pub app_id: String,
    pub portal_id: String,
    pub default_action_name: String,
    pub default_action_target: Option<OwnedValue>,
    pub targets: HashMap<String, OwnedValue>,
    pub action_names: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct RelayCall {
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub hints: HashMap<String, OwnedValue>,
    pub timeout: i32,
    pub targets: HashMap<String, OwnedValue>,
    pub action_names: HashMap<String, String>,
    pub default_action_name: String,
    pub default_action_target: Option<OwnedValue>,
}

#[derive(Debug, Default)]
pub struct RelayState {
    pub entries: HashMap<u32, RelayEntry>,
    pub ids: HashMap<String, u32>,
    pub in_flight: HashMap<String, u64>,
    pub withdrawn: HashMap<String, u64>,
    pub tokens: HashMap<u32, String>,
    pub next_seq: u64,
    /// Recently closed notification ids whose Notify reply has not arrived
    /// yet (review #42). Bounded; oldest entries fall off.
    pub closed: VecDeque<u32>,
}

const MAX_CLOSED_TOMBSTONES: usize = 256;

impl RelayState {
    pub fn record_closed(&mut self, id: u32) {
        if self.closed.contains(&id) {
            return;
        }
        if self.closed.len() >= MAX_CLOSED_TOMBSTONES {
            self.closed.pop_front();
        }
        self.closed.push_back(id);
    }

    /// Consume a tombstone for `id`, returning true when that notification
    /// was already closed before its Notify reply arrived.
    pub fn take_closed(&mut self, id: u32) -> bool {
        if let Some(pos) = self.closed.iter().position(|x| *x == id) {
            self.closed.remove(pos);
            true
        } else {
            false
        }
    }

    /// Handle an org.freedesktop.Notifications NotificationClosed signal:
    /// forget known entries, otherwise remember a tombstone for a reply that
    /// is still in flight.
    pub fn on_closed(&mut self, id: u32) {
        if self.entries.contains_key(&id) || self.ids.values().any(|v| *v == id) {
            self.forget(id);
        } else {
            self.record_closed(id);
        }
    }

    pub fn forget(&mut self, id: u32) {
        if let Some(entry) = self.entries.remove(&id) {
            let key = key_for(&entry.app_id, &entry.portal_id);
            if self.ids.get(&key) == Some(&id) {
                self.ids.remove(&key);
            }
        }
        self.tokens.remove(&id);
    }

    pub fn on_token(&mut self, id: u32, token: String) {
        if self.entries.contains_key(&id) {
            self.tokens.insert(id, token);
        }
    }

    /// Resolve an ActionInvoked key to the sender's action name, its target
    /// and the consumed activation token. Returns None when the entry is not
    /// ours or the action cannot be dispatched (in which case the token is
    /// kept, as in C++).
    pub fn on_action(
        &mut self,
        id: u32,
        key: &str,
    ) -> Option<(RelayEntry, String, Option<OwnedValue>, Option<String>)> {
        let entry = self.entries.get(&id)?.clone();
        let (name, target) = if key == "default" {
            if entry.default_action_name.is_empty() {
                return None;
            }
            (
                entry.default_action_name.clone(),
                entry.default_action_target.clone(),
            )
        } else {
            let name = entry
                .action_names
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_string());
            if name.is_empty() {
                return None;
            }
            (name, entry.targets.get(key).cloned())
        };
        let token = self.tokens.remove(&id);
        Some((entry, name, target, token))
    }
}

fn rprop<'a>(props: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a Value<'static>> {
    props.get(key).map(|v| v as &Value<'static>)
}

fn prop_string(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    rprop(props, key)
        .and_then(wire::as_str)
        .unwrap_or_default()
        .to_string()
}

fn string_list(v: &Value<'_>) -> Vec<String> {
    match wire::unwrap(v) {
        Value::Str(s) => vec![s.as_str().to_string()],
        Value::Array(arr) => arr
            .inner()
            .iter()
            .filter_map(|item| wire::as_str(item).map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn read_pair<'a>(v: &'a Value<'a>) -> Option<(String, &'a Value<'a>)> {
    match wire::unwrap(v) {
        Value::Structure(st) => {
            let fields = st.fields();
            if fields.len() != 2 {
                return None;
            }
            let kind = wire::as_str(&fields[0])?.to_string();
            Some((kind, wire::unwrap(&fields[1])))
        }
        Value::Array(arr) => {
            let items = arr.inner();
            if items.len() != 2 {
                return None;
            }
            let kind = wire::as_str(&items[0])?.to_string();
            Some((kind, wire::unwrap(&items[1])))
        }
        _ => None,
    }
}

fn decode_image(bytes: &[u8]) -> Option<ImageData> {
    if bytes.is_empty() || bytes.len() > wire::MAX_FD_BYTES {
        return None;
    }
    ImageData::from_encoded(bytes)
}

fn pairs_from_map_like(v: &Value<'_>) -> Option<Vec<(String, OwnedValue)>> {
    match wire::unwrap(v) {
        Value::Dict(dict) => {
            let mut out = Vec::new();
            for (k, val) in dict.iter() {
                let key = wire::as_str(k)?.to_string();
                out.push((key, OwnedValue::try_from(wire::unwrap(val)).ok()?));
            }
            Some(out)
        }
        Value::Array(arr) => {
            let mut out = Vec::new();
            for item in arr.inner() {
                let (k, v) = match wire::unwrap(item) {
                    Value::Dict(dict) => {
                        if let Some((k, v)) = dict.iter().next() {
                            (wire::as_str(k)?.to_string(), v)
                        } else {
                            return None;
                        }
                    }
                    Value::Structure(st) => {
                        let f = st.fields();
                        if f.len() != 2 {
                            return None;
                        }
                        (wire::as_str(&f[0])?.to_string(), &f[1])
                    }
                    _ => return None,
                };
                out.push((k, OwnedValue::try_from(wire::unwrap(v)).ok()?));
            }
            Some(out)
        }
        _ => None,
    }
}

fn buttons_list(v: &Value<'_>) -> Vec<Vec<(String, OwnedValue)>> {
    let mut out = Vec::new();
    match wire::unwrap(v) {
        Value::Array(arr) => {
            for item in arr.inner() {
                if let Some(pairs) = pairs_from_map_like(item) {
                    out.push(pairs);
                }
            }
        }
        Value::Dict(_) => {
            if let Some(pairs) = pairs_from_map_like(v) {
                out.push(pairs);
            }
        }
        _ => {}
    }
    out
}

fn map_get<'a>(map: &'a [(String, OwnedValue)], key: &str) -> Option<&'a OwnedValue> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn map_string(map: &[(String, OwnedValue)], key: &str) -> String {
    map_get(map, key)
        .and_then(|v| {
            let val: &Value<'_> = v;
            wire::as_str(val)
        })
        .unwrap_or_default()
        .to_string()
}

fn image_hint(img: &ImageData) -> Option<OwnedValue> {
    let st = StructureBuilder::new()
        .add_field(img.width)
        .add_field(img.height)
        .add_field(img.rowstride)
        .add_field(img.has_alpha)
        .add_field(img.bits_per_sample)
        .add_field(img.channels)
        .add_field(img.data.clone())
        .build()
        .ok()?;
    OwnedValue::try_from(Value::Structure(st)).ok()
}

fn urgency_for(priority: &str) -> u8 {
    match priority {
        "low" => Urgency::Low.as_i32() as u8,
        "urgent" => Urgency::Critical.as_i32() as u8,
        _ => Urgency::Normal.as_i32() as u8,
    }
}

/// Translate portal notification properties to a freedesktop Notify call.
/// Pure function, mirroring C++ PortalRelay::translate().
pub fn translate(app_id: &str, props: &HashMap<String, OwnedValue>) -> RelayCall {
    translate_with_icon_fd(app_id, props, None, None)
}

fn translate_with_icon_fd(
    app_id: &str,
    props: &HashMap<String, OwnedValue>,
    icon_fd: Option<&[u8]>,
    sound_fd: Option<&[u8]>,
) -> RelayCall {
    let mut hints: HashMap<String, OwnedValue> = HashMap::new();
    let mut actions: Vec<String> = Vec::new();

    if !app_id.is_empty() {
        hints.insert(
            "desktop-entry".to_string(),
            OwnedValue::from(zbus::zvariant::Str::from(app_id)),
        );
    }

    let summary = wire::clean_summary(&prop_string(props, "title"));
    let markup = prop_string(props, "markup-body");
    let body = if !markup.is_empty() {
        wire::clean_body(&markup)
    } else {
        wire::clean_body(&escape_html(&prop_string(props, "body")))
    };

    let mut app_icon = String::new();
    if let Some(icon) = rprop(props, "icon") {
        if let Some(name) = wire::as_str(icon) {
            app_icon = name.to_string();
        } else if let Some((kind, inner)) = read_pair(icon) {
            if kind == "themed" {
                if let Some(first) = string_list(inner).first() {
                    app_icon = first.clone();
                }
            } else {
                let bytes = if kind == "bytes" {
                    wire::as_byte_array(inner).unwrap_or_default()
                } else if kind == "file-descriptor" {
                    icon_fd.unwrap_or(&[]).to_vec()
                } else {
                    Vec::new()
                };
                if let Some(img) = decode_image(&bytes) {
                    if let Some(hint) = image_hint(&img) {
                        hints.insert("image-data".to_string(), hint);
                    }
                }
            }
        }
    }

    hints.insert(
        "urgency".to_string(),
        OwnedValue::from(urgency_for(&prop_string(props, "priority"))),
    );

    let category = prop_string(props, "category");
    if !category.is_empty() {
        hints.insert(
            "category".to_string(),
            OwnedValue::from(zbus::zvariant::Str::from(category.as_str())),
        );
    }
    let display_hints = portal_display_hints(props);
    if display_hints.transient {
        hints.insert("transient".to_string(), OwnedValue::from(true));
    }
    // Reuse the direct backend's sound and persistent/tray parsing (#18).
    let sound = portal_sound_name(props, sound_fd);
    if sound == "none" {
        hints.insert("suppress-sound".to_string(), OwnedValue::from(true));
    } else if !sound.is_empty() {
        hints.insert(
            "sound-file".to_string(),
            OwnedValue::from(zbus::zvariant::Str::from(sound.as_str())),
        );
    }
    if display_hints.tray {
        hints.insert("tray".to_string(), OwnedValue::from(true));
    }
    let timeout = if display_hints.persistent || display_hints.tray {
        0
    } else {
        -1
    };

    let default_action_name = prop_string(props, "default-action");
    let mut default_action_target: Option<OwnedValue> = None;
    if !default_action_name.is_empty() {
        actions.push("default".to_string());
        actions.push(String::new());
        default_action_target = rprop(props, "default-action-target")
            .and_then(|v| OwnedValue::try_from(wire::unwrap(v)).ok());
    }

    let mut targets: HashMap<String, OwnedValue> = HashMap::new();
    let mut action_names: HashMap<String, String> = HashMap::new();
    let mut used_keys: HashSet<String> = HashSet::new();
    used_keys.insert("default".to_string());
    used_keys.insert("inline-reply".to_string());
    let buttons = rprop(props, "buttons")
        .map(buttons_list)
        .unwrap_or_default();
    for button in buttons {
        let action = map_string(&button, "action");
        let label = map_string(&button, "label");
        if action.is_empty() || label.is_empty() {
            continue;
        }
        let mut key = action.clone();
        let mut suffix = 1u32;
        while used_keys.contains(&key) {
            suffix += 1;
            key = format!("{action}#{suffix}");
        }
        used_keys.insert(key.clone());
        actions.push(key.clone());
        actions.push(label);
        if let Some(target) = map_get(&button, "target") {
            if let Ok(owned) = OwnedValue::try_from({
                let v: &Value<'_> = target;
                wire::unwrap(v)
            }) {
                targets.insert(key.clone(), owned);
            }
        }
        if key != action {
            action_names.insert(key, action);
        }
    }

    RelayCall {
        app_name: app_id.to_string(),
        app_icon,
        summary,
        body,
        actions,
        hints,
        timeout,
        targets,
        action_names,
        default_action_name,
        default_action_target,
    }
}

impl Shared {
    fn relay_warn_once(&self, err: &str) {
        if !self.relay_warned.swap(true, Ordering::SeqCst) {
            log::warn!(
                "could not relay a portal notification to org.freedesktop.Notifications: {err}"
            );
        }
    }

    pub(crate) async fn relay_add_notification(
        self: &Arc<Self>,
        app_id: String,
        portal_id: String,
        props: HashMap<String, OwnedValue>,
    ) {
        if portal_id.is_empty() {
            return;
        }
        // Read an icon file descriptor off the tokio worker and before any
        // lock is taken (review #8).
        let icon_fd = match rprop(&props, "icon") {
            Some(icon) if wire::as_str(icon).is_none() => match read_pair(icon) {
                Some((kind, inner)) if kind == "file-descriptor" => {
                    Some(wire::read_fd_async(inner).await)
                }
                _ => None,
            },
            _ => None,
        };
        let sound_fd = match rprop(&props, "sound") {
            Some(sound) if wire::as_str(sound).is_none() => match read_pair(sound) {
                Some((kind, inner)) if kind == "file-descriptor" => {
                    Some(wire::read_fd_async(inner).await)
                }
                _ => None,
            },
            _ => None,
        };
        let call = translate_with_icon_fd(
            &app_id,
            &props,
            icon_fd.as_deref(),
            sound_fd.as_deref(),
        );
        let key = key_for(&app_id, &portal_id);
        let (replaces, seq) = {
            let mut r = self.relay.lock().unwrap();
            let replaces = r.ids.get(&key).copied().unwrap_or(0);
            r.next_seq = r.next_seq.wrapping_add(1).max(1);
            let seq = r.next_seq;
            r.in_flight.insert(key.clone(), seq);
            r.withdrawn.remove(&key);
            (replaces, seq)
        };
        let Some(conn) = self.conn.get().cloned() else {
            self.relay_warn_once("no session bus connection");
            return;
        };
        let body = (
            call.app_name.as_str(),
            replaces,
            call.app_icon.as_str(),
            call.summary.as_str(),
            call.body.as_str(),
            call.actions.clone(),
            call.hints.clone(),
            call.timeout,
        );
        let reply = conn
            .call_method(
                Some(FDO_SERVICE),
                FDO_PATH,
                Some(FDO_IFACE),
                "Notify",
                &body,
            )
            .await;
        let msg = match reply {
            Ok(msg) => msg,
            Err(e) => {
                let mut r = self.relay.lock().unwrap();
                if r.in_flight.get(&key).copied() == Some(seq) {
                    r.in_flight.remove(&key);
                }
                drop(r);
                self.relay_warn_once(&e.to_string());
                return;
            }
        };
        let id: u32 = match msg.body().deserialize::<u32>() {
            Ok(id) => id,
            Err(e) => {
                let mut r = self.relay.lock().unwrap();
                if r.in_flight.get(&key).copied() == Some(seq) {
                    r.in_flight.remove(&key);
                }
                drop(r);
                self.relay_warn_once(&format!("invalid Notify reply: {e}"));
                return;
            }
        };
        let close_id: Option<u32> = {
            let mut r = self.relay.lock().unwrap();
            if r.in_flight.get(&key).copied() != Some(seq) {
                // A newer Notify for this notification superseded this one.
                if !r.entries.contains_key(&id) {
                    Some(id)
                } else {
                    None
                }
            } else {
                r.in_flight.remove(&key);
                if r.withdrawn.get(&key).copied() == Some(seq) {
                    r.withdrawn.remove(&key);
                    Some(id)
                } else if r.take_closed(id) {
                    // NotificationClosed arrived before our Notify reply: the
                    // notification was already closed, never resurrect it as
                    // a ghost entry (review #42).
                    Some(id)
                } else {
                    if replaces != 0 && replaces != id {
                        r.forget(replaces);
                    }
                    r.entries.insert(
                        id,
                        RelayEntry {
                            app_id: app_id.clone(),
                            portal_id: portal_id.clone(),
                            default_action_name: call.default_action_name.clone(),
                            default_action_target: call.default_action_target.clone(),
                            targets: call.targets.clone(),
                            action_names: call.action_names.clone(),
                        },
                    );
                    r.ids.insert(key.clone(), id);
                    None
                }
            }
        };
        if let Some(close) = close_id {
            let _ = conn
                .call_method(
                    Some(FDO_SERVICE),
                    FDO_PATH,
                    Some(FDO_IFACE),
                    "CloseNotification",
                    &(close,),
                )
                .await;
        }
    }

    pub(crate) async fn relay_remove_notification(&self, app_id: &str, portal_id: &str) {
        let key = key_for(app_id, portal_id);
        let (close_id, withdraw_seq) = {
            let mut r = self.relay.lock().unwrap();
            let id = r.ids.remove(&key);
            let in_flight = r.in_flight.get(&key).copied();
            if let Some(id) = id {
                r.forget(id);
            }
            if let Some(seq) = in_flight {
                r.withdrawn.insert(key.clone(), seq);
            }
            (id, in_flight.map(|_| ()))
        };
        let _ = withdraw_seq;
        if let Some(id) = close_id {
            if let Some(conn) = self.conn.get().cloned() {
                let _ = conn
                    .call_method(
                        Some(FDO_SERVICE),
                        FDO_PATH,
                        Some(FDO_IFACE),
                        "CloseNotification",
                        &(id,),
                    )
                    .await;
            }
        }
    }
}

/// Subscribe to the current notification daemon's ActionInvoked /
/// ActivationToken / NotificationClosed signals and map them back to portal
/// actions. Only started in relay mode.
const SUBSCRIBE_ATTEMPTS: u32 = 3;
const SUBSCRIBE_RETRY_MIN_MS: u64 = 100;
const SUBSCRIBE_RETRY_MAX_MS: u64 = 5_000;

fn relay_signal_rule() -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            // The sender cannot be pinned in the match rule: the well-known
            // name may be (re)acquired by another unique owner at any time, so
            // each message is checked against GetNameOwner below (review #6).
            .interface(FDO_IFACE)
            .and_then(|b| Ok(b.build()))?)
}

async fn next_backoff(current_ms: u64) -> u64 {
    tokio::time::sleep(std::time::Duration::from_millis(current_ms)).await;
    (current_ms * 2).min(SUBSCRIBE_RETRY_MAX_MS)
}

async fn handle_relay_message(s: &Arc<Shared>, conn: &zbus::Connection, msg: zbus::Message) {
            let header = msg.header();
            let Some(sender) = header.sender().map(|s| s.to_string()) else {
                return;
            };
            // Only trust signals whose sender is the *current* owner of
            // org.freedesktop.Notifications. Querying per signal (signals are
            // rare) also catches an owner change before any signal from the
            // new owner arrives, so a stale owner cannot forge one (#6).
            match fdo_owner(conn).await {
                Some(current) if current == sender => {}
                _ => return,
            }
            let member = header.member().map(|m| m.to_string()).unwrap_or_default();
            let path = header.path().map(|p| p.to_string()).unwrap_or_default();
            if path != FDO_PATH {
                return;
            }
            let body = msg.body();
            match member.as_str() {
                "ActionInvoked" => {
                    let Ok((id, key)) = body.deserialize::<(u32, String)>() else {
                        return;
                    };
                    let hit = {
                        let mut r = s.relay.lock().unwrap();
                        r.on_action(id, &key)
                    };
                    if let Some((entry, name, target, token)) = hit {
                        s.dispatch_signals(vec![OutSignal::PortalAction {
                            app_id: entry.app_id,
                            portal_id: entry.portal_id,
                            name,
                            target,
                            response: String::new(),
                            token,
                        }]);
                    }
                }
                "ActivationToken" => {
                    let Ok((id, token)) = body.deserialize::<(u32, String)>() else {
                        return;
                    };
                    let mut r = s.relay.lock().unwrap();
                    r.on_token(id, token);
                }
                "NotificationClosed" => {
                    let Ok((id, _reason)) = body.deserialize::<(u32, u32)>() else {
                        return;
                    };
                    let mut r = s.relay.lock().unwrap();
                    r.on_closed(id);
                }
                _ => {}
            }
}

/// Establish the signal subscription and start the relay signal task.
/// Returns true once the initial AddMatch succeeded, so setup can avoid
/// announcing the portal service before the relay can observe closes/actions
/// (review #16). On failure the caller skips portal name acquisition.
pub(crate) async fn spawn(shared: &Arc<Shared>) -> bool {
    let Some(conn) = shared.conn.get().cloned() else {
        log::warn!("portal relay: no session bus connection; disabling portal relay");
        return false;
    };
    let rule = match relay_signal_rule() {
        Ok(r) => r,
        Err(e) => {
            log::warn!("portal relay: cannot build match rule: {e}");
            return false;
        }
    };
    let mut delay = SUBSCRIBE_RETRY_MIN_MS;
    let mut stream = None;
    for attempt in 1..=SUBSCRIBE_ATTEMPTS {
        match MessageStream::for_match_rule(rule.clone(), &conn, Some(64)).await {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => {
                log::warn!(
                    "portal relay: cannot subscribe to notification daemon signals (attempt {attempt}/{SUBSCRIBE_ATTEMPTS}): {e}"
                );
                if attempt < SUBSCRIBE_ATTEMPTS {
                    delay = next_backoff(delay).await;
                }
            }
        }
    }
    let Some(mut stream) = stream else {
        log::warn!("portal relay: signal subscription unavailable; not registering portal backend");
        return false;
    };
    let s = shared.clone();
    let handle = shared.rt.spawn(async move {
        loop {
            while let Some(msg) = stream.next().await {
                if s.shutdown_flag.load(Ordering::SeqCst) {
                    return;
                }
                match msg {
                    Ok(msg) => handle_relay_message(&s, &conn, msg).await,
                    Err(e) => {
                        log::warn!("portal relay: signal stream error: {e}");
                        break;
                    }
                }
            }
            if s.shutdown_flag.load(Ordering::SeqCst) {
                return;
            }
            log::warn!("portal relay: signal stream ended; re-subscribing");
            let mut delay = SUBSCRIBE_RETRY_MIN_MS;
            loop {
                if s.shutdown_flag.load(Ordering::SeqCst) {
                    return;
                }
                match MessageStream::for_match_rule(rule.clone(), &conn, Some(64)).await {
                    Ok(s2) => {
                        stream = s2;
                        break;
                    }
                    Err(e) => {
                        log::warn!("portal relay: re-subscribe failed: {e}");
                        delay = next_backoff(delay).await;
                    }
                }
            }
        }
    });
    shared.loop_tasks.lock().unwrap().push(handle);
    true
}

/// Current unique owner of org.freedesktop.Notifications, if any.
async fn fdo_owner(conn: &zbus::Connection) -> Option<String> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(FDO_SERVICE,),
        )
        .await
        .ok()?;
    let owner: String = reply.body().deserialize().ok()?;
    if owner.is_empty() {
        None
    } else {
        Some(owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // #18: relay reuses direct sound/persistent parsing: `silent` becomes
    // `none` -> suppress-sound, and `persistent` sets timeout 0.
    #[test]
    fn relay_translate_reuses_direct_sound_and_persistent_hints() {
        let mut props = HashMap::new();
        props.insert("title".to_string(), OwnedValue::from(zbus::zvariant::Str::from("T")));
        props.insert("sound".to_string(), OwnedValue::from(zbus::zvariant::Str::from("silent")));
        props.insert(
            "display-hint".to_string(),
            OwnedValue::try_from(Value::from(vec!["persistent"])).unwrap(),
        );
        let call = translate("org.example.App", &props);
        let hints = &call.hints;
        assert!(matches!(
            wire::unwrap(hints.get("suppress-sound").expect("suppress-sound hint")),
            Value::Bool(true)
        ));
        assert_eq!(call.timeout, 0, "persistent portal notification must never expire");

        let mut plain = HashMap::new();
        plain.insert("title".to_string(), OwnedValue::from(zbus::zvariant::Str::from("T")));
        let call = translate("org.example.App", &plain);
        assert_eq!(call.timeout, -1);
        assert!(!call.hints.contains_key("suppress-sound"));
        assert!(!call.hints.contains_key("sound-file"));
    }

    // #42: a NotificationClosed for an id whose Notify reply is still in
    // flight leaves a tombstone that is consumed once when the reply arrives.
    #[test]
    fn closed_before_reply_records_single_use_tombstone() {
        let mut state = RelayState::default();
        state.on_closed(77);
        assert!(state.take_closed(77), "in-flight close must be remembered");
        assert!(!state.take_closed(77), "tombstone must be consumed once");
        assert!(!state.take_closed(78));

        // A close for a known entry forgets it and leaves no tombstone.
        state.entries.insert(
            5,
            RelayEntry {
                app_id: "org.example.App".into(),
                portal_id: "p5".into(),
                ..RelayEntry::default()
            },
        );
        state.on_closed(5);
        assert!(!state.entries.contains_key(&5));
        assert!(!state.take_closed(5));
    }
}
