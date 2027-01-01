// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! org.freedesktop.impl.portal.desktop.notihub notification backend
//! (org.freedesktop.impl.portal.Notification version 2).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use notihub_core::markup::escape_html;
use notihub_core::notification::{CloseReason, ImageData, LockPrivacy, Notification, Urgency};
use sha2::{Digest, Sha256};
use zbus::message::Header;
use zbus::zvariant::{OwnedValue, Value};

use crate::state::Shared;
use crate::state::{now_ms, PortalEntry};
use crate::wire;

pub const PORTAL_SERVICE: &str = "org.freedesktop.impl.portal.desktop.notihub";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
pub const PORTAL_IFACE: &str = "org.freedesktop.impl.portal.Notification";
pub const PORTAL_FRONTEND_SERVICE: &str = "org.freedesktop.portal.Desktop";
const REPLY_PURPOSE: &str = "im.reply-with-text";
const MAX_CACHED_SOUNDS: usize = 64;

pub struct PortalNotificationsIface {
    pub shared: Arc<Shared>,
}

fn prop<'a>(props: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a Value<'static>> {
    props.get(key).map(|v| v as &Value<'static>)
}

fn prop_string(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    prop(props, key)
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

/// Read the portal's `(sv)` pair form, accepting either a struct or a
/// two-element list whose first item is a string.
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

/// File-descriptor payloads pre-read off the state lock and off the tokio
/// worker (review #8).
#[derive(Default)]
struct PortalFdBytes {
    icon: Option<Vec<u8>>,
    sound: Option<Vec<u8>>,
}

/// Read the icon/sound file descriptors of a portal notification on the
/// blocking pool, before entering the global state lock.
async fn read_portal_fds(props: &HashMap<String, OwnedValue>) -> PortalFdBytes {
    let mut out = PortalFdBytes::default();
    if let Some(icon) = prop(props, "icon") {
        if wire::as_str(icon).is_none() {
            if let Some((kind, inner)) = read_pair(icon) {
                if kind == "file-descriptor" {
                    out.icon = Some(wire::read_fd_async(inner).await);
                }
            }
        }
    }
    if let Some(sound) = prop(props, "sound") {
        if wire::as_str(sound).is_none() {
            if let Some((kind, inner)) = read_pair(sound) {
                if kind == "file-descriptor" {
                    out.sound = Some(wire::read_fd_async(inner).await);
                }
            }
        }
    }
    out
}

fn decode_image(bytes: &[u8]) -> Option<ImageData> {
    if bytes.is_empty() || bytes.len() > wire::MAX_FD_BYTES {
        return None;
    }
    ImageData::from_encoded(bytes)
}

fn portal_sound_dir() -> PathBuf {
    notihub_core::paths::cache_dir().join("notihub").join("portal-sounds")
}

fn prune_sound_cache(dir: &std::path::Path) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = read
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(MAX_CACHED_SOUNDS) {
        let _ = fs::remove_file(path);
    }
}

fn cache_sound(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let dir = portal_sound_dir();
    if fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest.iter() {
        hex.push_str(&format!("{:02x}", b));
    }
    hex.truncate(32);
    let path = dir.join(hex);
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() == bytes.len() as u64 {
            return path.display().to_string();
        }
    }
    let tmp = dir.join(format!(".tmp-{}", std::process::id()));
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return String::new();
    }
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
        return String::new();
    }
    prune_sound_cache(&dir);
    path.display().to_string()
}

/// Display-hint flags shared by the direct portal backend and the relay
/// (review #18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PortalDisplayHints {
    pub transient: bool,
    pub tray: bool,
    pub persistent: bool,
    pub show_as_new: bool,
    pub hide_on_lockscreen: bool,
    pub hide_content_on_lockscreen: bool,
}

pub(crate) fn portal_display_hints(props: &HashMap<String, OwnedValue>) -> PortalDisplayHints {
    let hints = prop(props, "display-hint")
        .map(string_list)
        .unwrap_or_default();
    let has = |needle: &str| hints.iter().any(|h| h == needle);
    PortalDisplayHints {
        transient: has("transient"),
        tray: has("tray"),
        persistent: has("persistent"),
        show_as_new: has("show-as-new"),
        hide_on_lockscreen: has("hide-on-lockscreen"),
        hide_content_on_lockscreen: has("hide-content-on-lockscreen"),
    }
}

/// Resolve the portal `sound` property exactly like the direct backend:
/// `silent` maps to `none`, a sound file descriptor is cached and mapped to
/// its file path, anything else is left empty.
pub(crate) fn portal_sound_name(
    props: &HashMap<String, OwnedValue>,
    sound_fd: Option<&[u8]>,
) -> String {
    let Some(sound) = prop(props, "sound") else {
        return String::new();
    };
    if let Some(name) = wire::as_str(sound) {
        return if name == "silent" {
            "none".to_string()
        } else {
            String::new()
        };
    }
    if let Some((kind, _inner)) = read_pair(sound) {
        if kind == "file-descriptor" {
            if let Some(bytes) = sound_fd {
                return cache_sound(bytes);
            }
        }
    }
    String::new()
}

fn urgency_for(priority: &str) -> Urgency {
    match priority {
        "low" => Urgency::Low,
        "urgent" => Urgency::Critical,
        _ => Urgency::Normal,
    }
}

fn pairs_from_map_like(v: &Value<'_>) -> Option<Vec<(String, OwnedValue)>> {
    match wire::unwrap(v) {
        Value::Dict(d) => {
            let mut out = Vec::new();
            for (k, val) in d.iter() {
                let key = wire::as_str(k)?.to_string();
                let owned = OwnedValue::try_from(wire::unwrap(val)).ok()?;
                out.push((key, owned));
            }
            Some(out)
        }
        Value::Array(arr) => {
            // A dictionary may arrive as a list of (key, variant) structs.
            let mut out = Vec::new();
            for item in arr.inner() {
                let Value::Structure(st) = wire::unwrap(item) else {
                    return None;
                };
                let fields = st.fields();
                if fields.len() != 2 {
                    return None;
                }
                let key = wire::as_str(&fields[0])?.to_string();
                let owned = OwnedValue::try_from(wire::unwrap(&fields[1])).ok()?;
                out.push((key, owned));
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

impl PortalNotificationsIface {
    async fn admit(&self, conn: &zbus::Connection, hdr: &Header<'_>) -> zbus::fdo::Result<()> {
        let Some(sender) = hdr.sender() else {
            // Non-D-Bus callers (internal) are allowed, as in C++.
            return Ok(());
        };
        let reply = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &(PORTAL_FRONTEND_SERVICE,),
            )
            .await;
        let owner: Option<String> = match reply {
            Ok(msg) => msg.body().deserialize::<String>().ok(),
            Err(_) => None,
        };
        if owner.as_deref() == Some(sender.to_string().as_str()) {
            Ok(())
        } else {
            Err(zbus::fdo::Error::AccessDenied(
                "only xdg-desktop-portal may call the notification backend".to_string(),
            ))
        }
    }

    fn apply_notification(
        &self,
        app_id: String,
        portal_id: String,
        props: HashMap<String, OwnedValue>,
        fd_bytes: PortalFdBytes,
    ) {
        if portal_id.is_empty() {
            return;
        }
        let shared = self.shared.clone();
        // Desktop lookup is blocking file IO; do it before taking the lock (#5).
        let desktop = wire::lookup_desktop_entry(&app_id);
        shared.mutate(|s, st, out, sounds| {
            let hints = portal_display_hints(&props);
            let (mut id, replacing) = st.portal.mint(&app_id, &portal_id);
            let show_as_new = hints.show_as_new;
            if replacing && show_as_new {
                st.model.close_id(id, CloseReason::Closed, now_ms());
                st.portal.forget(id);
                let (new_id, _) = st.portal.mint(&app_id, &portal_id);
                id = new_id;
            }

            let mut n = Notification {
                id,
                desktop_entry: app_id.clone(),
                summary: wire::clean_summary(&prop_string(&props, "title")),
                ..Notification::default()
            };
            let markup = prop_string(&props, "markup-body");
            if !markup.is_empty() {
                n.body = wire::clean_body(&markup);
            } else {
                n.body = wire::clean_body(
                    &escape_html(&prop_string(&props, "body")).replace('\n', "<br>"),
                );
            }
            n.urgency = urgency_for(&prop_string(&props, "priority"));
            n.category = prop_string(&props, "category");

            let mut entry = PortalEntry {
                app_id: app_id.clone(),
                portal_id: portal_id.clone(),
                ..PortalEntry::default()
            };

            // Icon: a bare string, or the (sv) pair form.
            if let Some(icon) = prop(&props, "icon") {
                if let Some(name) = wire::as_str(icon) {
                    n.app_icon = name.to_string();
                } else if let Some((kind, inner)) = read_pair(icon) {
                    match kind.as_str() {
                        "themed" => {
                            let names = string_list(inner);
                            // No icon theme lookup outside Qt: use the first name.
                            if let Some(first) = names.first() {
                                n.app_icon = first.clone();
                            }
                        }
                        "bytes" => {
                            if let Some(bytes) = wire::as_byte_array(inner) {
                                if let Some(img) = decode_image(&bytes) {
                                    n.image = img;
                                }
                            }
                        }
                        "file-descriptor" => {
                            if let Some(img) = fd_bytes.icon.as_deref().and_then(decode_image) {
                                n.image = img;
                            }
                        }
                        _ => {}
                    }
                }
            }

            // Sound (same parser the relay reuses, review #18).
            n.sound = portal_sound_name(&props, fd_bytes.sound.as_deref());

            if hints.transient {
                n.transient_hint = true;
            }
            if hints.tray {
                n.skip_display = true;
            }
            if hints.persistent {
                n.timeout_ms = 0;
            }
            if hints.hide_on_lockscreen {
                n.lock_privacy = LockPrivacy::Hide;
            } else if hints.hide_content_on_lockscreen {
                n.lock_privacy = LockPrivacy::HideContent;
            }
            if let Some((name, icon)) = &desktop {
                if n.app_name.is_empty() {
                    n.app_name = name.clone();
                }
                if n.app_icon.is_empty() {
                    n.app_icon = icon.clone();
                }
            }

            // Default action.
            let default_action = prop_string(&props, "default-action");
            if !default_action.is_empty() {
                n.actions.push("default".to_string());
                n.actions.push(String::new());
                entry.default_action_name = default_action;
                entry.default_action_target = prop(&props, "default-action-target")
                    .and_then(|v| OwnedValue::try_from(wire::unwrap(v)).ok());
            }

            // Buttons (aa{sv}).
            let mut used_keys: HashSet<String> = HashSet::new();
            used_keys.insert("default".to_string());
            used_keys.insert("inline-reply".to_string());
            let buttons = prop(&props, "buttons")
                .map(buttons_list)
                .unwrap_or_default();
            for button in buttons {
                let action = map_string(&button, "action");
                if action.is_empty() {
                    continue;
                }
                let mut key = action.clone();
                let mut suffix = 1u32;
                while used_keys.contains(&key) {
                    suffix += 1;
                    key = format!("{}#{}", action, suffix);
                }
                used_keys.insert(key.clone());
                if let Some(target) = map_get(&button, "target") {
                    if let Ok(owned) = OwnedValue::try_from({
                        let v: &Value<'_> = target;
                        wire::unwrap(v)
                    }) {
                        entry.targets.insert(key.clone(), owned);
                    }
                }
                if key != action {
                    entry.action_names.insert(key.clone(), action.clone());
                }
                if map_string(&button, "purpose") == REPLY_PURPOSE {
                    entry.reply_action = key;
                    n.inline_reply = true;
                    n.reply_submit_text = map_string(&button, "label");
                    continue;
                }
                let label = map_string(&button, "label");
                if label.is_empty() {
                    continue;
                }
                n.actions.push(key);
                n.actions.push(label);
            }

            st.portal.entries.insert(id, entry);
            let _ = s.deliver_locked(st, out, sounds, &mut n);
        });
    }

    fn remove_by_portal(&self, app_id: &str, portal_id: &str) {
        let shared = self.shared.clone();
        shared.mutate(|_s, st, _out, _snd| {
            let found = st
                .portal
                .entries
                .iter()
                .find(|(_, e)| e.app_id == app_id && e.portal_id == portal_id)
                .map(|(id, _)| *id);
            if let Some(id) = found {
                st.model.close_id(id, CloseReason::Closed, now_ms());
                st.portal.forget(id);
            }
        });
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Notification")]
impl PortalNotificationsIface {
    async fn add_notification(
        &self,
        app_id: String,
        id: String,
        notification: HashMap<String, OwnedValue>,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        self.admit(conn, &hdr).await?;
        if !self.shared.portal_direct {
            self.shared
                .relay_add_notification(app_id, id, notification)
                .await;
            return Ok(());
        }
        let fd_bytes = read_portal_fds(&notification).await;
        self.apply_notification(app_id, id, notification, fd_bytes);
        Ok(())
    }

    async fn remove_notification(
        &self,
        app_id: String,
        id: String,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        self.admit(conn, &hdr).await?;
        if !self.shared.portal_direct {
            self.shared.relay_remove_notification(&app_id, &id).await;
            return Ok(());
        }
        self.remove_by_portal(&app_id, &id);
        Ok(())
    }

    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        if self.shared.portal_direct { 2 } else { 1 }
    }

    #[zbus(property(emits_changed_signal = "const"), name = "SupportedOptions")]
    fn supported_options(&self) -> HashMap<String, OwnedValue> {
        let mut out: HashMap<String, OwnedValue> = HashMap::new();
        if !self.shared.portal_direct {
            return out;
        }
        out.insert(
            "category".to_string(),
            OwnedValue::try_from(Value::from(vec!["im.received"])).unwrap(),
        );
        out.insert(
            "button-purpose".to_string(),
            OwnedValue::try_from(Value::from(vec![REPLY_PURPOSE])).unwrap(),
        );
        out
    }
}
