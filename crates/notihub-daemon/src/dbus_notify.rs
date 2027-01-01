// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! org.freedesktop.Notifications service (plus the KDE Inhibit extension).

use std::collections::HashMap;
use std::sync::Arc;

use notihub_core::notification::{is_portal_id, CloseReason, Notification, Urgency};
use zbus::message::Header;
use zbus::zvariant::{OwnedValue, Value};

use crate::state::Shared;
use crate::state::{now_ms, State};
use crate::wire;

pub const NOTIF_SERVICE: &str = "org.freedesktop.Notifications";
pub const NOTIF_PATH: &str = "/org/freedesktop/Notifications";
pub const NOTIF_IFACE: &str = "org.freedesktop.Notifications";
/// Notification protocol version advertised by GetServerInformation.
pub const NOTIF_SPEC_VERSION: &str = "1.2";

pub struct NotificationsIface {
    pub shared: Arc<Shared>,
}

impl NotificationsIface {
    fn sender_string(hdr: &Header<'_>) -> String {
        hdr.sender().map(|s| s.to_string()).unwrap_or_default()
    }
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl NotificationsIface {
    /// Send a notification. Mirrors C++ NotificationServer::handleNotify.
    #[zbus(name = "Notify")]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let mut n = Notification {
            app_name,
            app_icon: wire::local_icon(&app_icon),
            summary: wire::clean_summary(&summary),
            body: wire::clean_body(&body),
            actions,
            timeout_ms: i64::from(expire_timeout),
            ..Notification::default()
        };
        for (key, owned) in &hints {
            let val: &Value<'_> = owned;
            match key.as_str() {
                "urgency" => {
                    // Match the exact 0/1/2 values; any other (including
                    // U64 values that would truncate into range) falls back
                    // to Normal (#43).
                    let raw: Option<u64> = match wire::unwrap(val) {
                        Value::U8(v) => Some(u64::from(*v)),
                        Value::U16(v) => Some(u64::from(*v)),
                        Value::U32(v) => Some(u64::from(*v)),
                        Value::U64(v) => Some(*v),
                        Value::I16(v) => u64::try_from(*v).ok(),
                        Value::I32(v) => u64::try_from(*v).ok(),
                        Value::I64(v) => u64::try_from(*v).ok(),
                        _ => None,
                    };
                    if let Some(raw) = raw {
                        n.urgency = match raw {
                            0 => Urgency::Low,
                            1 => Urgency::Normal,
                            2 => Urgency::Critical,
                            _ => Urgency::Normal,
                        };
                    }
                }
                "x-kde-reply-placeholder-text" => {
                    if let Some(s) = wire::as_str(val) {
                        n.reply_placeholder = s.to_string();
                    }
                }
                "x-kde-reply-submit-button-text" => {
                    if let Some(s) = wire::as_str(val) {
                        n.reply_submit_text = s.to_string();
                    }
                }
                "value" => {
                    if let Some(i) = wire::as_i64(val) {
                        n.progress_value = i.clamp(0, 100) as i32;
                    }
                }
                "transient" => {
                    if let Some(b) = wire::as_bool(val) {
                        n.transient_hint = b;
                    }
                }
                "category" => {
                    if let Some(s) = wire::as_str(val) {
                        n.category = s.to_string();
                    }
                }
                "desktop-entry" => {
                    if let Some(s) = wire::as_str(val) {
                        n.desktop_entry = s.to_string();
                    }
                }
                "x-dunst-stack-tag" | "x-canonical-private-synchronous" => {
                    if let Some(s) = wire::as_str(val) {
                        n.stack_tag = s.to_string();
                    }
                }
                "image-data" | "image_data" | "icon_data" => {
                    if let Some(img) = wire::wire_image(val) {
                        n.image = img;
                    }
                }
                "image-path" | "image_path" => {
                    if let Some(s) = wire::as_str(val) {
                        if !s.is_empty() {
                            n.app_icon = wire::local_icon(s);
                        }
                    }
                }
                _ => {}
            }
        }
        n.inline_reply = n.actions.iter().any(|a| a == "inline-reply");
        n.actions = wire::cap_actions(&n.actions);

        // Desktop lookup does file IO; keep it outside the state lock (#5).
        crate::handle::resolve_desktop_entry(&mut n);

        let shared = self.shared.clone();
        let replaces = replaces_id;
        let mut id = 0u32;
        shared.mutate(|s, st, out, sounds| {
            let chosen = if is_portal_id(replaces) || (replaces != 0 && !st.model.is_live(replaces)) {
                0
            } else {
                replaces
            };
            n.id = if chosen == 0 { st.alloc_id() } else { chosen };
            id = s.deliver_locked(st, out, sounds, &mut n);
        });
        id
    }

    #[zbus(name = "CloseNotification")]
    fn close_notification(&self, id: u32) {
        self.shared.mutate(|_s, st, _out, _snd| {
            st.model.close_id(id, CloseReason::Closed, now_ms());
        });
    }

    #[zbus(name = "GetCapabilities")]
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".to_string(),
            "body-markup".to_string(),
            "actions".to_string(),
            "icon-static".to_string(),
            "persistence".to_string(),
            "x-kde-display-appname".to_string(),
            "x-dunst-stack-tag".to_string(),
            "x-canonical-private-synchronous".to_string(),
            "inline-reply".to_string(),
        ]
    }

    #[zbus(name = "GetServerInformation")]
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "notiHub".to_string(),
            "notihub".to_string(),
            notihub_core::VERSION.to_string(),
            NOTIF_SPEC_VERSION.to_string(),
        )
    }

    /// KDE extension: pause popups while a fullscreen application asks.
    #[zbus(name = "Inhibit")]
    fn inhibit(
        &self,
        desktop_entry: String,
        reason: String,
        _hints: HashMap<String, OwnedValue>,
        #[zbus(header)] hdr: Header<'_>,
    ) -> u32 {
        let service = Self::sender_string(&hdr);
        self.shared.inhibit(service, desktop_entry, reason)
    }

    #[zbus(name = "UnInhibit")]
    fn un_inhibit(&self, cookie: u32, #[zbus(header)] hdr: Header<'_>) {
        let caller = Self::sender_string(&hdr);
        self.shared.uninhibit(cookie, if caller.is_empty() { None } else { Some(caller.as_str()) });
    }

    #[zbus(property, name = "Inhibited")]
    fn inhibited(&self) -> bool {
        self.shared.state.lock().unwrap().model.inhibited()
    }
}

/// Entry point used by the runtime for name-conflict errors.
pub fn is_portal(id: u32) -> bool {
    is_portal_id(id)
}

pub(crate) fn active_state(st: &State) -> bool {
    st.model.inhibited()
}
