// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Bundled line icons (the old QML icon set, now in `crates/notihub-ui/icons`) and helpers to turn
//! notification icon sources into iced handles.

use iced::widget::{image, svg};
use std::path::Path;

macro_rules! icon_set {
    ($($name:literal => $symbol:ident),* $(,)?) => {
        $(pub const $symbol: &[u8] = include_bytes!(concat!("../icons/", $name, ".svg"));)*
        /// Every bundled icon as (name, svg bytes), sorted by name.
        pub const ALL: &[(&str, &[u8])] = &[$(($name, $symbol)),*];
    };
}

icon_set! {
    "bluetooth" => BLUETOOTH,
    "brightness" => BRIGHTNESS,
    "close" => CLOSE,
    "dnd" => DND,
    "keyboard-brightness" => KEYBOARD_BRIGHTNESS,
    "lock" => LOCK,
    "lock-caps" => LOCK_CAPS,
    "lock-fn" => LOCK_FN,
    "lock-num" => LOCK_NUM,
    "media" => MEDIA,
    "media-next" => MEDIA_NEXT,
    "media-pause" => MEDIA_PAUSE,
    "media-play" => MEDIA_PLAY,
    "media-prev" => MEDIA_PREV,
    "mic-muted" => MIC_MUTED,
    "mic-on" => MIC_ON,
    "power" => POWER,
    "reboot" => REBOOT,
    "search" => SEARCH,
    "settings" => SETTINGS,
    "snooze" => SNOOZE,
    "volume" => VOLUME,
    "volume-high" => VOLUME_HIGH,
    "volume-low" => VOLUME_LOW,
    "volume-medium" => VOLUME_MEDIUM,
    "volume-muted" => VOLUME_MUTED,
    "volume-off" => VOLUME_OFF,
    "wifi" => WIFI,
}

pub fn bytes(name: &str) -> Option<&'static [u8]> {
    let key = name.trim().to_ascii_lowercase();
    ALL.iter().find(|(n, _)| *n == key).map(|(_, b)| *b)
}

/// Build a bundled icon widget. Unknown names fall back to `settings`.
pub fn bundled<'a, M: 'a>(name: &str, size: f32, color: iced::Color) -> iced::Element<'a, M> {
    let data = bytes(name).unwrap_or(if name == "settings" { SETTINGS } else { DND });
    svg(svg::Handle::from_memory(data))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

/// Resolve an app icon: an absolute existing path is loaded as SVG or raster,
/// a bundled icon name is used directly, anything else falls back to the
/// bundled generic icon.
pub fn app_icon<'a, M: 'a>(icon_source: &str, app_icon: &str, size: f32, color: iced::Color) -> iced::Element<'a, M> {
    if !icon_source.is_empty() && Path::new(icon_source).is_file() {
        let lower = icon_source.to_ascii_lowercase();
        if lower.ends_with(".svg") {
            return svg(svg::Handle::from_path(icon_source))
                .width(size)
                .height(size)
                .style(move |_, _| svg::Style { color: Some(color) })
                .into();
        }
        if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp") {
            return image(image::Handle::from_path(icon_source))
                .width(size)
                .height(size)
                .content_fit(iced::ContentFit::Contain)
                .into();
        }
    }
    let cleaned = app_icon.trim().trim_end_matches(".svg").rsplit('/').next().unwrap_or("");
    bundled(cleaned, size, color)
}

/// Volume OSD uses one fixed outline speaker, switching to the crossed-out
/// variant when muted, matching the theme prototype.
pub fn volume_osd_icon(icon: &str) -> &'static str {
    if icon.trim().eq_ignore_ascii_case("volume-muted") {
        "volume-off"
    } else {
        "volume"
    }
}

/// Name of the notification kind icon used by the OSD.
pub fn osd_icon_name(kind: &str) -> &'static str {
    match kind {
        "volume" => "volume-high",
        "mic" | "microphone" => "mic-on",
        "brightness" => "brightness",
        "keyboard-brightness" | "kbd-brightness" => "keyboard-brightness",
        "lockscreen" | "lock" => "lock",
        "caps" => "lock-caps",
        "num" => "lock-num",
        "fn" => "lock-fn",
        _ => "media",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_bundled_icons_are_present() {
        assert_eq!(ALL.len(), 28);
        for (name, data) in ALL {
            assert!(!data.is_empty(), "{name} missing");
            assert!(data.starts_with(b"<svg"), "{name} not svg");
            assert!(bytes(name).is_some());
        }
    }

    #[test]
    fn osd_icons_map() {
        assert_eq!(osd_icon_name("volume"), "volume-high");
        assert_eq!(osd_icon_name("unknown"), "media");
        for icon in ["volume", "volume-low", "volume-medium", "volume-high", ""] {
            assert_eq!(volume_osd_icon(icon), "volume", "icon={icon}");
        }
        assert_eq!(volume_osd_icon("volume-muted"), "volume-off");
        assert!(bytes("volume").is_some());
        assert!(bytes("volume-off").is_some());
    }
}
