// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! org.notihub.Daemon control interface (object /Control, interface
//! org.notihub.Control), ported from the old controller.cpp.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::state::Shared;

pub const CONTROL_SERVICE: &str = "org.notihub.Daemon";
pub const CONTROL_PATH: &str = "/Control";
pub const CONTROL_IFACE: &str = "org.notihub.Control";

/// Upper bounds for caller-supplied OSD/search strings (review #44).
pub const MAX_ICON_CHARS: usize = 256;
pub const MAX_TEXT_CHARS: usize = 1024;
pub const MAX_SEARCH_CHARS: usize = 256;
/// Reload is expensive (config file IO + full state rebuild), so control
/// callers are throttled to one reload per interval.
pub const RELOAD_MIN_INTERVAL: Duration = Duration::from_millis(500);

fn clip(value: String, max: usize) -> String {
    if value.chars().count() <= max {
        value
    } else {
        value.chars().take(max).collect()
    }
}

// Caller policy (review #44): every method requires a unique-name sender so
// bus-mediated calls from a peer identity can be rejected and header-less or
// spoofed calls cannot pass. There is intentionally no caller allowlist: the
// control object lives on the user's session bus and relies on the bus's own
// same-user access control. Any process in the same user session can invoke
// these methods (the legacy interface has the same trust model); callers
// outside the session cannot reach it. Long caller strings are clipped and
// Reload is rate-limited so a same-session caller cannot exhaust memory or
// force unbounded config reloads.
fn check_sender(sender: Option<&str>) -> Result<(), zbus::fdo::Error> {
    match sender {
        Some(sender) if !sender.is_empty() => Ok(()),
        _ => Err(zbus::fdo::Error::AccessDenied(
            "org.notihub.Control requires a unique-name sender".into(),
        )),
    }
}

fn require_sender(hdr: &zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
    check_sender(hdr.sender().map(|sender| sender.as_str()))
}

fn reload_allowed(last: &mut Option<Instant>, now: Instant) -> bool {
    if let Some(at) = *last {
        if now.duration_since(at) < RELOAD_MIN_INTERVAL {
            return false;
        }
    }
    *last = Some(now);
    true
}

pub struct ControlIface {
    pub shared: Arc<Shared>,
    last_reload: Mutex<Option<Instant>>,
}

impl ControlIface {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            last_reload: Mutex::new(None),
        }
    }
}

#[zbus::interface(name = "org.notihub.Control")]
impl ControlIface {
    fn version(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<String, zbus::fdo::Error> {
        require_sender(&hdr)?;
        Ok(notihub_core::VERSION.to_string())
    }

    fn dismiss_all(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<i32, zbus::fdo::Error> {
        require_sender(&hdr)?;
        Ok(self.shared.control_dismiss_all())
    }

    fn toggle_history(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.control_toggle_history();
        Ok(())
    }

    fn show_history(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.control_show_history();
        Ok(())
    }

    fn search(&self, text: String, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        let text = clip(text, MAX_SEARCH_CHARS);
        self.shared.control_search(&text);
        Ok(())
    }

    fn hide_history(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.control_hide_history();
        Ok(())
    }

    fn toggle_do_not_disturb(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<bool, zbus::fdo::Error> {
        require_sender(&hdr)?;
        Ok(self.shared.control_toggle_dnd())
    }

    fn set_do_not_disturb(&self, enabled: bool, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.set_dnd_enabled(enabled);
        Ok(())
    }

    fn do_not_disturb(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<bool, zbus::fdo::Error> {
        require_sender(&hdr)?;
        Ok(self.shared.state.lock().unwrap().model.do_not_disturb())
    }

    fn volume_changed(&self, percent: i32, max: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.osd_volume_changed(percent, max);
        Ok(())
    }

    fn microphone_volume_changed(&self, percent: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.osd_microphone_changed(percent);
        Ok(())
    }

    fn brightness_changed(&self, percent: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.osd_progress_generic("brightness", "brightness", percent, 100);
        Ok(())
    }

    fn keyboard_brightness_changed(&self, percent: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared
            .osd_progress_generic("keyboard-brightness", "keyboard-brightness", percent, 100);
        Ok(())
    }

    fn show_text(&self, icon: String, text: String, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        let icon = clip(icon, MAX_ICON_CHARS);
        let text = clip(text, MAX_TEXT_CHARS);
        self.shared.osd_text(&icon, &text);
        Ok(())
    }

    fn show_progress(&self, icon: String, value: i32, max: i32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        let icon = clip(icon, MAX_ICON_CHARS);
        self.shared.osd_progress_generic("progress", &icon, value, max);
        Ok(())
    }

    fn hide(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        self.shared.hide_osd();
        Ok(())
    }

    fn reload(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> Result<(), zbus::fdo::Error> {
        require_sender(&hdr)?;
        let now = Instant::now();
        let mut last = self.last_reload.lock().unwrap();
        if !reload_allowed(&mut last, now) {
            log::warn!("Control.Reload rate limited");
            return Ok(());
        }
        drop(last);
        self.shared.control_reload();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_rejects_missing_or_empty_sender() {
        assert!(matches!(check_sender(None), Err(zbus::fdo::Error::AccessDenied(_))));
        assert!(matches!(check_sender(Some("")), Err(zbus::fdo::Error::AccessDenied(_))));
        assert!(check_sender(Some(":1.42")).is_ok());
    }

    #[test]
    fn control_clips_long_caller_strings_by_character() {
        let long_text = "é".repeat(MAX_TEXT_CHARS + 50);
        let clipped = clip(long_text, MAX_TEXT_CHARS);
        assert_eq!(clipped.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(clip("short".into(), MAX_TEXT_CHARS), "short");
        let long_icon = "i".repeat(MAX_ICON_CHARS + 10);
        assert_eq!(clip(long_icon, MAX_ICON_CHARS).chars().count(), MAX_ICON_CHARS);
        let long_search = "s".repeat(MAX_SEARCH_CHARS + 10);
        assert_eq!(clip(long_search, MAX_SEARCH_CHARS).chars().count(), MAX_SEARCH_CHARS);
    }

    #[test]
    fn control_reload_is_rate_limited() {
        let start = Instant::now();
        let mut last = None;
        assert!(reload_allowed(&mut last, start));
        assert!(!reload_allowed(&mut last, start + Duration::from_millis(100)));
        assert!(!reload_allowed(&mut last, start + RELOAD_MIN_INTERVAL - Duration::from_millis(1)));
        assert!(reload_allowed(&mut last, start + RELOAD_MIN_INTERVAL));
        assert!(!reload_allowed(&mut last, start + RELOAD_MIN_INTERVAL + Duration::from_millis(1)));
    }
}
