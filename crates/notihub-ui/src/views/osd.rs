// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! On-screen display surface: volume / mic / brightness / keyboard backlight
//! / lock-key hints, text and progress OSDs with a timed fade-out.

use crate::app::{AppState, Message};
use crate::icons;
use crate::style;
use crate::widgets::common;
use iced::widget::{container, row, Column};
use crate::widgets::common::Space;
use iced::{Element, Length};

pub(crate) const OSD_SEGMENTS: usize = 16;

/// Prototype `.osd-icon`: the circular badge is 24px larger than the glyph.
pub(crate) fn volume_badge_diameter(icon_px: f32) -> f32 {
    icon_px + 24.0
}

/// Lock-key OSDs (Caps/Num/Fn Lock) show an On/Off indicator with the lock
/// icon instead of the segmented level bar.
pub(crate) fn is_lock_osd(kind: &str, icon: &str, lock_on: Option<bool>) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    let icon = icon.trim().to_ascii_lowercase();
    lock_on.is_some()
        || kind.starts_with("lock-")
        || icon.starts_with("lock-")
        || kind.starts_with("caps")
        || kind.starts_with("num")
        || kind.starts_with("fn")
}

/// Whether a lock-key OSD reports the key as on. Prefers the structured
/// `lock_on` flag and falls back to the localised text for older daemons.
pub(crate) fn lock_is_on(text: &str, lock_on: Option<bool>) -> bool {
    lock_on.unwrap_or_else(|| {
        let low = text.to_ascii_lowercase();
        low.contains(" on") || text.contains("开启") || text.contains("打开")
    })
}

/// Number of lit segments for a percentage, matching the prototype's
/// `Math.round(value / 100 * SEG_COUNT)`.
pub(crate) fn lit_segments(percent: i32) -> usize {
    let pct = percent.clamp(0, 100) as f32;
    ((pct / 100.0) * OSD_SEGMENTS as f32).round() as usize
}

pub fn view(state: &AppState) -> Element<'_, Message> {
    let Some(osd) = state.snapshot.osd.as_ref() else {
        return Space::new(Length::Fill, Length::Fill).into();
    };
    let style = &state.style;
    let t = &style.tokens;
    let alpha = state.osd_alpha().clamp(0.0, 1.0);
    let body_px = style.panel_body_px;
    let icon_px = t.size_icon.max(28) as f32;
    let pad = (t.spacing_padding.max(10) as f32) * 0.9;

    let raw_kind = osd.kind.trim().to_ascii_lowercase();
    let raw_icon = osd.icon.trim().to_ascii_lowercase();
    let is_lock = is_lock_osd(&osd.kind, &osd.icon, osd.lock_on);
    let is_volume = raw_kind == "volume";
    let lock_on = lock_is_on(&osd.text, osd.lock_on);
    let icon_name = if is_lock {
        "lock"
    } else if is_volume {
        icons::volume_osd_icon(&osd.icon)
    } else if !osd.icon.trim().is_empty() && icons::bytes(osd.icon.trim()).is_some() {
        osd.icon.trim()
    } else {
        icons::osd_icon_name(&osd.kind)
    };
    let icon_color = if is_lock {
        if lock_on { common::accent(style) } else { common::muted(style) }
    } else if t.has_osd_value_token { style::iced(t.osd_icon_color) } else { common::primary(style) };
    let text_color = if t.has_osd_value_token { style::iced(t.osd_value_color) } else { common::primary(style) };
    let accent_color = if is_lock {
        if lock_on { common::accent(style) } else { common::muted(style) }
    } else if t.has_osd_value_token { style::iced(t.osd_accent_color) } else { common::accent(style) };

    let percent = osd.percent.or_else(|| {
        if osd.max > 0 {
            Some(((osd.value as f64 / osd.max as f64) * 100.0).round().clamp(0.0, 100.0) as i32)
        } else {
            None
        }
    });
    let show_bar = !is_lock && (percent.is_some() || osd.max > 0);

    let mut text_col = Column::new().spacing(6).width(Length::Fill);
    let obs_label = if osd.text.trim().is_empty() {
        state.i18n.maybe(&osd.kind)
    } else {
        state.i18n.maybe(&osd.text)
    };
    let label = if is_lock {
        if raw_kind.contains("caps") || raw_icon.contains("caps") {
            "Caps Lock".to_string()
        } else if raw_kind.contains("num") || raw_icon.contains("num") {
            "Num Lock".to_string()
        } else if raw_kind.contains("fn") || raw_icon.contains("fn") {
            "Fn Lock".to_string()
        } else {
            let mut s = obs_label.clone();
            for suffix in [" On", " Off", " 开启", " 关闭"] {
                if let Some(stripped) = s.strip_suffix(suffix) {
                    s = stripped.to_string();
                    break;
                }
            }
            s
        }
    } else {
        obs_label
    };
    let mut text_row = row![common::t(label, body_px, text_color)].align_y(iced::Alignment::Center);
    if is_lock {
        let on_off = if lock_on {
            state.i18n.pick("On", "开启")
        } else {
            state.i18n.pick("Off", "关闭")
        };
        text_row = text_row.push(Space::new(Length::Fill, Length::Shrink));
        text_row = text_row.push(common::t(on_off, body_px, accent_color));
    } else if let Some(p) = percent {
        text_row = text_row.push(Space::new(Length::Fill, Length::Shrink));
        text_row = text_row.push(common::t(format!("{p}%"), (body_px * 0.9).max(11.0), common::muted(style)));
    }
    text_col = text_col.push(text_row.width(Length::Fill));
    if show_bar {
        let track = style::iced_alpha(t.control_fill, 0.6);
        let pct = percent.unwrap_or(0).clamp(0, 100);
        let on = lit_segments(pct);
        let seg_h = (6.0 * style.scale as f32).max(4.0);
        let mut segs = row![].spacing(3).width(Length::Fill);
        for i in 0..OSD_SEGMENTS {
            let color = if i < on { accent_color } else { track };
            segs = segs.push(
                container(Space::new(Length::Fill, Length::Fixed(seg_h)))
                    .width(Length::Fill)
                    .height(Length::Fixed(seg_h))
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(color)),
                        border: iced::Border { radius: common::radius(999.0), ..iced::Border::default() },
                        ..container::Style::default()
                    }),
            );
        }
        text_col = text_col.push(segs);
    }

    let icon: Element<'_, Message> = if is_volume {
        let volume_px = if t.size_osd_icon > 0 { t.size_osd_icon as f32 } else { 22.0 };
        let badge_px = volume_badge_diameter(volume_px);
        let badge_bg = iced::Color { a: icon_color.a * 0.13, ..icon_color };
        container(icons::bundled(icon_name, volume_px, icon_color))
            .width(Length::Fixed(badge_px))
            .height(Length::Fixed(badge_px))
            .center_x(Length::Fixed(badge_px))
            .center_y(Length::Fixed(badge_px))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(badge_bg)),
                border: iced::Border { radius: common::radius(999.0), ..iced::Border::default() },
                ..container::Style::default()
            })
            .into()
    } else {
        icons::bundled(icon_name, icon_px, icon_color)
    };

    let content = row![
        icon,
        Space::new(Length::Fixed(12.0), Length::Shrink),
        text_col,
    ]
    .align_y(iced::Alignment::Center)
    .width(Length::Fill);

    let osd_bg = style::iced_alpha(t.osd_background, alpha);
    let osd_edge = style::iced_alpha(t.edge_outer, alpha);
    let radius_px = t.radius_osd.max(0) as f32;
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(pad)
        .style(move |_| container::Style {
            text_color: Some(text_color),
            background: Some(iced::Background::Color(osd_bg)),
            border: iced::Border { color: osd_edge, width: t.edge_width.max(1) as f32, radius: common::radius(radius_px) },
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_osd_detection_and_state() {
        assert!(is_lock_osd("caps-lock", "lock", None));
        assert!(is_lock_osd("text", "lock-num", None));
        assert!(is_lock_osd("text", "", Some(false)));
        assert!(is_lock_osd("fn", "", None));
        assert!(!is_lock_osd("volume", "volume", None));

        assert!(lock_is_on("Caps Lock On", None));
        assert!(lock_is_on("Num Lock 开启", None));
        assert!(!lock_is_on("Caps Lock Off", None));
        assert!(!lock_is_on("Caps Lock 关闭", None));
        assert!(lock_is_on("whatever", Some(true)));
        assert!(!lock_is_on("Caps Lock On", Some(false)));
    }

    #[test]
    fn volume_badge_follows_prototype_geometry() {
        assert_eq!(volume_badge_diameter(22.0), 46.0);
        assert_eq!(volume_badge_diameter(30.0), 54.0);
    }

    #[test]
    fn segmented_bar_uses_sixteen_segments_and_prototype_rounding() {
        assert_eq!(OSD_SEGMENTS, 16);
        assert_eq!(lit_segments(0), 0);
        assert_eq!(lit_segments(1), 0);
        assert_eq!(lit_segments(3), 0);
        assert_eq!(lit_segments(4), 1);
        assert_eq!(lit_segments(50), 8);
        assert_eq!(lit_segments(51), 8);
        assert_eq!(lit_segments(53), 8);
        assert_eq!(lit_segments(54), 9);
        assert_eq!(lit_segments(99), 16);
        assert_eq!(lit_segments(100), 16);
        assert_eq!(lit_segments(-5), 0);
        assert_eq!(lit_segments(150), 16);
    }
}
