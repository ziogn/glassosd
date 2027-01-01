// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! org.notihub.Daemon control interface (object /Control, interface
//! org.notihub.Control), ported from the old controller.cpp.

use std::sync::Arc;

use crate::state::Shared;

pub const CONTROL_SERVICE: &str = "org.notihub.Daemon";
pub const CONTROL_PATH: &str = "/Control";
pub const CONTROL_IFACE: &str = "org.notihub.Control";

pub struct ControlIface {
    pub shared: Arc<Shared>,
}

#[zbus::interface(name = "org.notihub.Control")]
impl ControlIface {
    fn version(&self) -> String {
        notihub_core::VERSION.to_string()
    }

    fn dismiss_all(&self) -> i32 {
        self.shared.control_dismiss_all()
    }

    fn toggle_history(&self) {
        self.shared.control_toggle_history();
    }

    fn show_history(&self) {
        self.shared.control_show_history();
    }

    fn search(&self, text: String) {
        self.shared.control_search(&text);
    }

    fn hide_history(&self) {
        self.shared.control_hide_history();
    }

    fn toggle_do_not_disturb(&self) -> bool {
        self.shared.control_toggle_dnd()
    }

    fn set_do_not_disturb(&self, enabled: bool) {
        self.shared.set_dnd_enabled(enabled);
    }

    fn do_not_disturb(&self) -> bool {
        self.shared.state.lock().unwrap().model.do_not_disturb()
    }

    fn volume_changed(&self, percent: i32, max: i32) {
        self.shared.osd_volume_changed(percent, max);
    }

    fn microphone_volume_changed(&self, percent: i32) {
        self.shared.osd_microphone_changed(percent);
    }

    fn brightness_changed(&self, percent: i32) {
        self.shared.osd_progress_generic("brightness", "brightness", percent, 100);
    }

    fn keyboard_brightness_changed(&self, percent: i32) {
        self.shared
            .osd_progress_generic("keyboard-brightness", "keyboard-brightness", percent, 100);
    }

    fn show_text(&self, icon: String, text: String) {
        self.shared.osd_text(&icon, &text);
    }

    fn show_progress(&self, icon: String, value: i32, max: i32) {
        self.shared.osd_progress_generic("progress", &icon, value, max);
    }

    fn hide(&self) {
        self.shared.hide_osd();
    }

    fn reload(&self) {
        self.shared.control_reload();
    }
}
