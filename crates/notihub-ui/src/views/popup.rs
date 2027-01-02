// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Notification popup stack surface: one card per merged app group. The
//! prototype defines four specialised card layouts (chat, progress, plain and
//! calendar) plus the DND / disabled / empty states and the clickable
//! "N more waiting · Clear all" affordance.

use crate::app::{reply_input_id, AppState, Message};
use crate::icons;
use crate::model::UiNotification;
use crate::style;
use crate::widgets::common::{self, PopupCard};
use iced::widget::{column, container, mouse_area, row, text_input};
use crate::widgets::common::Space;
use iced::{Element, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKind { Chat, Progress, Calendar, Plain }

fn card_kind(n: &UiNotification) -> CardKind {
    if n.inline_reply {
        return CardKind::Chat;
    }
    if n.progress_value >= 0 {
        return CardKind::Progress;
    }
    let cat = n.category.to_ascii_lowercase();
    if cat.contains("calendar") || cat.contains("schedule") {
        return CardKind::Calendar;
    }
    CardKind::Plain
}

/// Whether a popup row's text may be rendered. A Hide row that is fading out
/// while the screen is locked must not expose its summary/body (#6).
fn content_visible(n: &UiNotification, screen_locked: bool) -> bool {
    !(screen_locked && n.closing && n.lock_privacy.eq_ignore_ascii_case("hide"))
}

/// Summary and body to render for a popup row, blanked for hidden closing rows.
fn visible_text<'a>(n: &'a UiNotification, screen_locked: bool) -> (&'a str, &'a str) {
    if content_visible(n, screen_locked) {
        (n.summary.as_str(), n.body.as_str())
    } else {
        ("", "")
    }
}

/// Which empty-state copy applies when the popup stack has no visible cards.
fn empty_kind(do_not_disturb: bool, disabled: bool) -> &'static str {
    if do_not_disturb {
        "dnd"
    } else if disabled {
        "disabled"
    } else {
        "none"
    }
}

pub fn view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let disabled = style::cfg(&state.snapshot, "Notifications", "Enabled")
        .map(|v| !style::parse_bool(v, true))
        .unwrap_or(false);
    if state.snapshot.do_not_disturb || disabled {
        return empty_view(state);
    }
    let (cards, hidden) = state.popup_visible_cards();
    if cards.is_empty() {
        return empty_view(state);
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
        let btn = common::text_button(style, text, style.popup_body_px, Some(Message::DismissAll));
        stack = stack.push(
            container(btn)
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

fn empty_view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let shadow_pad = style.tokens.shadow_pad.max(0) as f32;
    let body_px = style.popup_body_px;
    let title_px = style.popup_title_px;
    let disabled = style::cfg(&state.snapshot, "Notifications", "Enabled")
        .map(|v| !style::parse_bool(v, true))
        .unwrap_or(false);
    let kind = empty_kind(state.snapshot.do_not_disturb, disabled);
    let (icon, title, body, action) = if kind == "dnd" {
        (
            "dnd",
            state.i18n.pick("Do Not Disturb is on", "勿扰模式已开启"),
            state.i18n.pick(
                "Notifications are muted; see them all in the notification centre.",
                "通知已静音，可在通知中心查看全部消息。",
            ),
            state.i18n.pick("View notification centre", "查看通知中心"),
        )
    } else if kind == "disabled" {
        (
            "settings",
            state.i18n.pick("Popup notifications are off", "弹窗通知已关闭"),
            state.i18n.pick(
                "Notifications still go to the notification centre, but do not pop up on the desktop.",
                "通知仍会保留在通知中心，不会在桌面弹出。",
            ),
            state.i18n.pick("Open notification centre", "打开通知中心"),
        )
    } else {
        (
            "settings",
            state.i18n.pick("No new notifications", "暂时没有新通知"),
            state.i18n.pick("New messages will appear here.", "新的消息会出现在这里。"),
            state.i18n.pick("Open notification centre", "打开通知中心"),
        )
    };
    let content = column![
        icons::bundled(icon, 28.0, common::accent(style)),
        common::t(title, title_px, common::primary(style)),
        common::t(body, body_px, common::secondary(style)),
        common::action_button(style, action, body_px, Some(Message::OpenCentre)),
    ]
    .spacing(8)
    .align_x(iced::Alignment::Center)
    .width(Length::Fill);
    let card = container(content)
        .width(Length::Fill)
        .padding(style.tokens.spacing_padding.max(0) as f32)
        .style(common::card_style(style, 1.0));
    let root = container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(shadow_pad)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(|_| container::Style::default());
    root.into()
}

fn header_view<'a>(state: &'a AppState, card: &PopupCard) -> Option<Element<'a, Message>> {
    let style = &state.style;
    if !style.header_visible() {
        return None;
    }
    let n = &card.primary;
    let t = &style.tokens;
    let body_px = style.popup_body_px;
    let icon_size = t.size_notify_icon.max(20) as f32;
    let btn_size = t.size_icon.max(18) as f32;
    let kind = card_kind(n);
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
                if kind == CardKind::Chat {
                    let unread = state.i18n.pick(
                        &format!("{} unread", card.count),
                        &format!("{} 条未读", card.count),
                    );
                    left = left.push(badge(&unread, style));
                } else if card.count > 1 {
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
    Some(
        row![left, Space::new(Length::Fill, Length::Shrink), right]
            .align_y(iced::Alignment::Center)
            .width(Length::Fill)
            .into(),
    )
}

fn actions_view<'a>(state: &'a AppState, n: &UiNotification) -> Option<Element<'a, Message>> {
    let style = &state.style;
    let body_px = style.popup_body_px;
    let has_actions = !n.actions.is_empty() || n.has_default_action;
    if !has_actions {
        return None;
    }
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
        let open = match card_kind(n) {
            CardKind::Chat => state.i18n.pick("Open chat", "打开聊天"),
            _ => state.i18n.pick("Open", "打开"),
        };
        actions = actions.push(common::text_button(style, open, body_px, Some(Message::DefaultAction(n.id))));
    }
    Some(actions.into())
}

fn reply_view<'a>(state: &'a AppState, card: &PopupCard, n: &UiNotification) -> Option<Element<'a, Message>> {
    if !n.inline_reply {
        return None;
    }
    let style = &state.style;
    let body_px = style.popup_body_px;
    let btn_size = style.tokens.size_icon.max(18) as f32;
    let active = state.local.reply_active.filter(|id| card.ids.contains(id));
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
        Some(
            row![
                input,
                common::action_button(style, submit_label, body_px, Some(Message::ReplySubmit(reply_id))),
                common::icon_button(style, "close", btn_size, Some(Message::ReplyCancel(reply_id))),
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center)
            .into(),
        )
    } else {
        Some(common::action_button(
            style,
            state.i18n.pick("Reply", "回复"),
            body_px,
            Some(Message::ReplyStart(n.id)),
        ))
    }
}

fn title_body<'a>(content: iced::widget::Column<'a, Message>, state: &'a AppState, n: &UiNotification, body_px: f32, title_px: f32) -> iced::widget::Column<'a, Message> {
    let style = &state.style;
    let mut content = content;
    let (summary, body_text) = visible_text(n, state.snapshot.screen_locked);
    if !summary.trim().is_empty() {
        content = content.push(common::label(
            summary.to_string(),
            title_px,
            common::primary(style),
            style.popup_title_font.clone(),
        ));
    }
    let body = common::truncate_lines(body_text, style.body_lines);
    if !body.trim().is_empty() {
        content = content.push(common::label(
            body,
            body_px,
            common::secondary(style),
            style.popup_body_font.clone(),
        ));
    }
    content
}

fn card_view<'a>(state: &'a AppState, card: PopupCard) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let pad = t.spacing_padding.max(0) as f32;
    let n = &card.primary;
    let kind = card_kind(n);
    let closing_alpha = if card.closing { 0.55 } else { 1.0 };
    let body_px = style.popup_body_px;
    let title_px = style.popup_title_px;
    let mut content = column![].spacing(6).width(Length::Fill);

    if let Some(header) = header_view(state, &card) {
        content = content.push(header);
    }

    match kind {
        CardKind::Chat => {
            // Stacked chat messages: avatar, sender, text.
            let mut messages = column![].spacing(4).width(Length::Fill);
            let shown = card.items.iter().rev().take(4);
            for item in shown {
                let name = if item.app_name.trim().is_empty() {
                    state.i18n.pick("Notification", "通知")
                } else {
                    state.i18n.maybe(&item.app_name)
                };
                let (summary, body_text) = visible_text(item, state.snapshot.screen_locked);
                let text_line = if !body_text.trim().is_empty() { body_text } else { summary };
                let mut text_col = column![
                    common::t(name, (body_px - 1.0).max(10.0), common::muted(style)),
                ]
                .spacing(1)
                .width(Length::Fill);
                if !text_line.trim().is_empty() {
                    text_col = text_col.push(common::label(
                        text_line.to_string(),
                        body_px,
                        common::primary(style),
                        style.popup_body_font.clone(),
                    ));
                }
                messages = messages.push(
                    container(
                        row![
                            icons::app_icon(&item.icon_source, &item.app_icon, 18.0, common::muted(style)),
                            text_col,
                        ]
                        .spacing(6)
                        .align_y(iced::Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([5, 6])
                    .style(common::surface_style(style)),
                );
            }
            content = content.push(container(messages).width(Length::Fill).style(common::surface_style(style)).padding(4));
            if let Some(reply) = reply_view(state, &card, n) {
                content = content.push(reply);
            }
            let mut footer = row![].spacing(6).align_y(iced::Alignment::Center);
            footer = footer.push(common::text_button(
                style,
                state.i18n.pick("Mark all read", "全部标为已读"),
                (body_px - 1.0).max(10.0),
                None,
            ));
            if let Some(actions) = actions_view(state, n) {
                footer = footer.push(actions);
            }
            content = content.push(footer);
        }
        CardKind::Progress => {
            content = title_body(content, state, n, body_px, title_px);
            let pct = n.progress_value.clamp(0, 100);
            content = content.push(
                row![
                    common::t(state.i18n.pick("In progress", "进行中"), (body_px - 1.0).max(10.0), common::secondary(style)),
                    Space::new(Length::Fill, Length::Shrink),
                    common::t(format!("{pct}%"), (body_px - 1.0).max(10.0), common::secondary(style)),
                ]
                .width(Length::Fill),
            );
            let track = style::iced_alpha(t.control_fill, 0.6);
            content = content.push(common::bar(pct, 100, 6.0 * style.scale as f32, common::accent(style), track));
            if let Some(actions) = actions_view(state, n) {
                content = content.push(actions);
            }
        }
        CardKind::Calendar => {
            let pill = state.i18n.pick("Calendar invite", "日历邀请");
            content = content.push(container(badge(&pill, style)).width(Length::Fill));
            content = title_body(content, state, n, body_px, title_px);
            if let Some(actions) = actions_view(state, n) {
                content = content.push(actions);
            }
        }
        CardKind::Plain => {
            content = title_body(content, state, n, body_px, title_px);
            if n.has_image && content_visible(n, state.snapshot.screen_locked) {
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
            if let Some(actions) = actions_view(state, n) {
                content = content.push(actions);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_kind_follows_reply_progress_and_calendar_category() {
        let mut n = UiNotification::default();
        assert_eq!(card_kind(&n), CardKind::Plain);

        n.category = "Calendar".into();
        assert_eq!(card_kind(&n), CardKind::Calendar);
        n.category = "x-schedule".into();
        assert_eq!(card_kind(&n), CardKind::Calendar);

        n.category = "transfer".into();
        n.progress_value = 0;
        assert_eq!(card_kind(&n), CardKind::Progress);
        n.progress_value = -1;
        assert_eq!(card_kind(&n), CardKind::Plain);

        n.progress_value = 42;
        n.inline_reply = true;
        assert_eq!(card_kind(&n), CardKind::Chat);
    }

    #[test]
    fn empty_kind_prioritises_dnd_then_disabled_then_default() {
        assert_eq!(empty_kind(true, true), "dnd");
        assert_eq!(empty_kind(true, false), "dnd");
        assert_eq!(empty_kind(false, true), "disabled");
        assert_eq!(empty_kind(false, false), "none");
    }

    #[test]
    fn locked_closing_hide_row_text_is_not_rendered() {
        let mut n = UiNotification::default();
        n.summary = "secret summary".into();
        n.body = "secret body".into();
        n.closing = true;
        n.lock_privacy = "hide".into();
        assert!(!content_visible(&n, true));
        assert_eq!(visible_text(&n, true), ("", ""));
        // While unlocked the fade-out keeps its text; locking an explicit
        // non-Hide row keeps the visible (privacy-filtered) content.
        assert!(content_visible(&n, false));
        assert_eq!(visible_text(&n, false), ("secret summary", "secret body"));
        n.lock_privacy = "hide_content".into();
        assert!(content_visible(&n, true));
        n.lock_privacy = "show".into();
        assert!(content_visible(&n, true));
        n.lock_privacy = "hide".into();
        n.closing = false;
        assert!(content_visible(&n, true));
    }
}
