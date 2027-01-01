// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Notification popup stack surface: one card per merged app group with
//! header, body, image placeholder, progress, actions, inline reply and close.

use crate::app::{reply_input_id, AppState, Message};
use crate::icons;
use crate::style;
use crate::widgets::common::{self, PopupCard};
use iced::widget::{column, container, mouse_area, row, text_input};
use crate::widgets::common::Space;
use iced::{Element, Length};

pub fn view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let (cards, hidden) = state.popup_visible_cards();
    if cards.is_empty() {
        return Space::new(Length::Fill, Length::Fill).into();
    }
    let more = state.popup_more_count(hidden);
    let more_text = state.popup_more_text(more);
    let t = &style.tokens;
    let shadow_pad = t.shadow_pad.max(0) as f32;
    let gap = t.spacing_card_gap.max(0) as f32;
    let mut stack = column![].spacing(gap).width(Length::Fill);
    for card in cards {
        stack = stack.push(card_view(state, card));
    }
    if let Some(text) = more_text {
        stack = stack.push(
            container(common::t(text, style.popup_body_px, common::muted(style)))
                .width(Length::Fill)
                .center_x(Length::Fill)
                .padding([2, 4]),
        );
    }
    let root = container(stack)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(shadow_pad)
        .style(|_| container::Style::default());
    mouse_area(root)
        .on_enter(Message::PanelEnter)
        .on_exit(Message::PanelExit)
        .into()
}

fn card_view<'a>(state: &'a AppState, card: PopupCard) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let pad = t.spacing_padding.max(0) as f32;
    let n = &card.primary;
    let closing_alpha = if card.closing { 0.55 } else { 1.0 };
    let body_px = style.popup_body_px;
    let title_px = style.popup_title_px;
    let icon_size = t.size_notify_icon.max(20) as f32;
    let btn_size = t.size_icon.max(18) as f32;
    let mut content = column![].spacing(6).width(Length::Fill);

    // Header row: icon, app name, count badge, time, then action icons.
    if style.header_visible() {
        let mut left = row![].spacing(8).align_y(iced::Alignment::Center);
        let mut right = row![].spacing(4).align_y(iced::Alignment::Center);
        for part in &style.header_parts {
            match part.as_str() {
                "icon" => {
                    left = left.push(icons::app_icon(&n.icon_source, &n.app_icon, icon_size, common::secondary(style)));
                }
                "appname" => {
                    let name = if n.app_name.trim().is_empty() {
                        state.i18n.pick("Notification", "通知")
                    } else {
                        state.i18n.maybe(&n.app_name)
                    };
                    left = left.push(common::t(name, body_px, common::secondary(style)));
                    if card.count > 1 {
                        left = left.push(badge(&format!("×{}", card.count), style));
                    }
                }
                "time" => {
                    if !n.when.trim().is_empty() {
                        left = left.push(common::t(n.when.clone(), (body_px - 1.0).max(10.0), common::muted(style)));
                    }
                }
                "snooze" => {
                    right = right.push(common::icon_button(style, "snooze", btn_size, Some(Message::Snooze(n.id))));
                }
                "settings" => {
                    let app = if n.app_name.trim().is_empty() { None } else { Some(n.app_name.clone()) };
                    right = right.push(common::icon_button(style, "settings", btn_size, Some(Message::ConfigOpen { app })));
                }
                "close" => {
                    right = right.push(common::icon_button(style, "close", btn_size, Some(Message::Dismiss(n.id))));
                }
                _ => {}
            }
        }
        content = content.push(
            row![left, Space::new(Length::Fill, Length::Shrink), right]
                .align_y(iced::Alignment::Center)
                .width(Length::Fill),
        );
    }

    // Title / summary.
    if !n.summary.trim().is_empty() {
        content = content.push(common::label(
            n.summary.clone(),
            title_px,
            common::primary(style),
            style.popup_title_font.clone(),
        ));
    }
    // Body (truncated to the configured number of lines).
    let body = common::truncate_lines(&n.body, style.body_lines);
    if !body.trim().is_empty() {
        content = content.push(common::label(
            body,
            body_px,
            common::secondary(style),
            style.popup_body_font.clone(),
        ));
    }
    // Image placeholder.
    if n.has_image {
        let placeholder = container(
            row![
                icons::bundled("media", 28.0, common::muted(style)),
                Space::new(Length::Fixed(8.0), Length::Shrink),
                common::t(state.i18n.pick("Image", "图片"), body_px, common::muted(style)),
            ]
            .align_y(iced::Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(64.0))
        .center_x(Length::Fill)
        .center_y(Length::Fixed(64.0))
        .style(common::surface_style(style));
        content = content.push(placeholder);
    }
    // Progress bar.
    if n.progress_value >= 0 {
        let track = style::iced_alpha(t.control_fill, 0.6);
        content = content.push(common::bar(n.progress_value, 100, 6.0 * style.scale as f32, common::accent(style), track));
    }
    // Actions.
    let has_actions = !n.actions.is_empty() || n.has_default_action;
    if has_actions {
        let mut actions = row![].spacing(6).align_y(iced::Alignment::Center);
        for action in &n.actions {
            actions = actions.push(common::action_button(
                style,
                state.i18n.maybe(&action.label),
                body_px,
                Some(Message::InvokeAction { id: n.id, key: action.key.clone() }),
            ));
        }
        if n.has_default_action {
            actions = actions.push(common::text_button(
                style,
                state.i18n.pick("Open", "打开"),
                body_px,
                Some(Message::DefaultAction(n.id)),
            ));
        }
        content = content.push(actions);
    }
    // Inline reply.
    if n.inline_reply {
        let active = state
            .local
            .reply_active
            .filter(|id| card.ids.contains(id));
        if let Some(reply_id) = active {
            let placeholder = if n.reply_placeholder.trim().is_empty() {
                state.i18n.pick("Reply…", "回复…")
            } else {
                n.reply_placeholder.clone()
            };
            let submit_label = if n.reply_submit_text.trim().is_empty() {
                state.i18n.pick("Send", "发送")
            } else {
                n.reply_submit_text.clone()
            };
            let draft = state.local.reply_drafts.get(&reply_id).cloned().unwrap_or_default();
            let input = text_input(&placeholder, &draft)
                .id(reply_input_id(reply_id))
                .on_input(move |text| Message::ReplyInput { id: reply_id, text })
                .on_submit(Message::ReplySubmit(reply_id))
                .padding([6, 8])
                .size(body_px)
                .font(style.popup_body_font.clone())
                .style(common::text_input_style(style))
                .width(Length::Fill);
            content = content.push(
                row![
                    input,
                    common::action_button(style, submit_label, body_px, Some(Message::ReplySubmit(reply_id))),
                    common::icon_button(style, "close", btn_size, Some(Message::ReplyCancel(reply_id))),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            );
        } else {
            content = content.push(common::action_button(
                style,
                state.i18n.pick("Reply", "回复"),
                body_px,
                Some(Message::ReplyStart(n.id)),
            ));
        }
    }

    let card_el = container(content)
        .width(Length::Fill)
        .padding(pad)
        .style(common::card_style(style, closing_alpha));
    let card_el: Element<'_, Message> = card_el.into();
    mouse_area(card_el)
        .on_enter(Message::CardEnter(n.id))
        .on_exit(Message::CardExit(n.id))
        .into()
}

fn badge<'a>(text: &str, style: &'a crate::style::UiStyle) -> Element<'a, Message> {
    let t = &style.tokens;
    container(common::t(text.to_string(), (style.popup_body_px - 1.0).max(10.0), style::iced(t.accent)))
        .padding([1, 6])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_fill, 0.9))),
            border: iced::Border {
                color: style::iced_alpha(t.control_edge, 0.8),
                width: 1.0,
                radius: common::radius(999.0),
            },
            ..container::Style::default()
        })
        .into()
}
