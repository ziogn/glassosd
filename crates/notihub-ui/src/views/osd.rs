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

    let icon_name = if !osd.icon.trim().is_empty() && icons::bytes(osd.icon.trim()).is_some() {
        osd.icon.trim()
    } else {
        icons::osd_icon_name(&osd.kind)
    };
    let icon_color = if t.has_osd_value_token { style::iced(t.osd_icon_color) } else { common::primary(style) };
    let text_color = if t.has_osd_value_token { style::iced(t.osd_value_color) } else { common::primary(style) };
    let accent_color = if t.has_osd_value_token { style::iced(t.osd_accent_color) } else { common::accent(style) };

    let percent = osd.percent.or_else(|| {
        if osd.max > 0 {
            Some(((osd.value as f64 / osd.max as f64) * 100.0).round().clamp(0.0, 100.0) as i32)
        } else {
            None
        }
    });
    let show_bar = percent.is_some() || osd.max > 0;

    let mut text_col = Column::new().spacing(6).width(Length::Fill);
    let label = if osd.text.trim().is_empty() {
        state.i18n.maybe(&osd.kind)
    } else {
        state.i18n.maybe(&osd.text)
    };
    let mut text_row = row![common::t(label, body_px, text_color)].align_y(iced::Alignment::Center);
    if let Some(p) = percent {
        text_row = text_row.push(Space::new(Length::Fill, Length::Shrink));
        text_row = text_row.push(common::t(format!("{p}%"), (body_px * 0.9).max(11.0), common::muted(style)));
    }
    text_col = text_col.push(text_row.width(Length::Fill));
    if show_bar {
        let track = style::iced_alpha(t.control_fill, 0.6);
        text_col = text_col.push(common::bar(percent.unwrap_or(0), 100, 6.0, accent_color, track));
    }

    let content = row![
        icons::bundled(icon_name, icon_px, icon_color),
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
