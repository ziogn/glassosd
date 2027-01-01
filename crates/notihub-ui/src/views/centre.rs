// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Notification centre / control centre surface. Renders the configured
//! widgets in order (title, MPRIS, volume, DND, search, notifications,
//! backlight, buttons grid), the legacy-hint banner, snoozed list, jobs and
//! the grouped history list. When the configuration view is open the panel
//! body is replaced by `config::view`.

use crate::app::{search_input_id, AppState, Message};
use crate::icons;
use crate::model::*;
use crate::style;
use crate::widgets::common;
use iced::widget::{button, column, container, mouse_area, row, scrollable, slider, text_input, toggler, Column, Row};
use crate::widgets::common::Space;
use iced::{Alignment, Element, Length};

pub fn view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let pad = t.spacing_padding.max(0) as f32;
    let body: Element<'_, Message> = if state.config_visible() {
        crate::views::config::view(state)
    } else {
        panel_body(state)
    };
    let mut stack = Column::new().spacing(8).width(Length::Fill).height(Length::Fill);
    // Legacy read-only hint banners stay at the very top, also above the config view.
    for hint in &state.snapshot.legacy_hints {
        stack = stack.push(legacy_hint_banner(state, hint));
    }
    stack = stack.push(container(body).width(Length::Fill).height(Length::Fill));
    let panel = container(stack)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(pad)
        .style(common::panel_style(style, 1.0));
    mouse_area(panel)
        .on_enter(Message::CenterEnter)
        .on_exit(Message::CenterExit)
        .into()
}

fn panel_body(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let mut content = Column::new().spacing(10).width(Length::Fill).height(Length::Fill);
    for widget in &style.widgets {
        let el: Option<Element<'_, Message>> = match widget.as_str() {
            "title" => Some(title_widget(state)),
            "mpris" => Some(mpris_widget(state)),
            "volume" => Some(level_widget(state, LevelKind::Volume, state.extras.volume.as_ref())),
            "dnd" => Some(dnd_widget(state)),
            "search" => Some(search_widget(state)),
            "notifications" => Some(notifications_widget(state)),
            "backlight" => Some(level_widget(state, LevelKind::Backlight, state.extras.backlight.as_ref())),
            "microphone" | "mic" => Some(level_widget(state, LevelKind::Microphone, state.extras.microphone.as_ref())),
            "brightness" => Some(level_widget(state, LevelKind::Brightness, state.extras.brightness.as_ref())),
            "buttons-grid" => {
                let (buttons, per_row) = state.controls();
                if buttons.is_empty() { None } else { Some(buttons_grid_widget(state, buttons, per_row)) }
            }
            _ => None,
        };
        if let Some(el) = el {
            content = content.push(el);
        }
    }
    content.into()
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

fn title_widget(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let title_px = style.panel_title_px;
    let btn = t.size_icon.max(20) as f32;
    let mut bar = Row::new().spacing(4).align_y(Alignment::Center).width(Length::Fill);
    bar = bar.push(common::label(state.centre_title(), title_px, common::primary(style), style.panel_title_font.clone()));
    if state.snapshot.history.unread > 0 {
        bar = bar.push(unread_badge(state));
    }
    bar = bar.push(Space::new(Length::Fill, Length::Shrink));
    if !state.snapshot.history.group_filter.trim().is_empty() {
        bar = bar.push(common::text_button(
            style,
            state.i18n.pick("Show all", "显示全部"),
            body_px,
            Some(Message::ShowAllHistory),
        ));
    }
    bar = bar.push(common::text_button(
        style,
        state.i18n.pick("Configure", "配置"),
        body_px,
        Some(Message::ConfigOpen { app: None }),
    ));
    let can_clear = state.snapshot.history.total > 0 || !state.snapshot.notifications.is_empty();
    bar = bar.push(common::text_button(
        style,
        state.i18n.pick("Clear all", "全部清除"),
        body_px,
        if can_clear { Some(Message::HistoryClear) } else { None },
    ));
    bar = bar.push(common::icon_button(style, "close", btn, Some(Message::CloseHistory)));
    let eyebrow = common::t(
        state.i18n.pick("NOTIFICATION CENTER", "通知中心"),
        (body_px - 2.0).max(9.0),
        common::muted(style),
    );
    Column::new().spacing(2).width(Length::Fill).push(eyebrow).push(bar).into()
}

fn unread_badge(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let size = (style.panel_body_px - 2.0).max(10.0);
    container(common::t(state.snapshot.history.unread.to_string(), size, style::iced(t.accent_on)))
        .padding([1, 6])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced(t.accent))),
            border: iced::Border { radius: common::radius(999.0), ..iced::Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn section_card<'a>(style: &'a crate::style::UiStyle, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let pad = (style.tokens.spacing_padding.max(8) as f32) * 0.75;
    container(content)
        .width(Length::Fill)
        .padding(pad)
        .style(common::surface_style(style))
        .into()
}

fn mpris_widget(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let title_px = (style.panel_body_px + 1.0).max(style.panel_body_px);
    let Some(m) = state.extras.mpris.as_ref() else {
        let row = row![
            icons::bundled("media", t.size_icon.max(22) as f32, common::muted(style)),
            common::t(state.i18n.pick("No media playing", "当前没有媒体播放"), body_px, common::muted(style)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        return section_card(style, row);
    };
    let playing = m.playback.eq_ignore_ascii_case("playing");
    let art = container(icons::bundled("media", 22.0, common::muted(style)))
        .width(Length::Fixed(44.0))
        .height(Length::Fixed(44.0))
        .center_x(Length::Fixed(44.0))
        .center_y(Length::Fixed(44.0))
        .style(common::surface_style(style));
    let mut info = Column::new().spacing(2).width(Length::Fill);
    let title = if m.title.trim().is_empty() { state.i18n.pick("Unknown title", "未知标题") } else { m.title.clone() };
    info = info.push(common::label(title, title_px, common::primary(style), style.panel_title_font.clone()));
    let mut sub = String::new();
    if !m.artist.trim().is_empty() { sub.push_str(&m.artist); }
    if !m.album.trim().is_empty() {
        if !sub.is_empty() { sub.push_str(" — "); }
        sub.push_str(&m.album);
    }
    if !sub.is_empty() {
        info = info.push(common::t(sub, body_px, common::secondary(style)));
    }
    if !m.player.trim().is_empty() {
        info = info.push(common::t(m.player.clone(), (body_px - 1.0).max(10.0), common::muted(style)));
    }
    let btn = t.size_icon.max(20) as f32;
    let prev = if m.can_prev { Some(Message::Media(MediaAction::Previous)) } else { None };
    let next = if m.can_next { Some(Message::Media(MediaAction::Next)) } else { None };
    let can_play = if playing { m.can_pause || m.can_play } else { m.can_play || m.can_pause };
    let play_btn = if can_play {
        Some(Message::Media(MediaAction::PlayPause))
    } else {
        None
    };
    let controls = row![
        common::icon_button(style, "media-prev", btn, prev),
        common::icon_button(style, if playing { "media-pause" } else { "media-play" }, btn, play_btn),
        common::icon_button(style, "media-next", btn, next),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let inner = row![art, Space::new(Length::Fixed(8.0), Length::Shrink), info, controls]
        .align_y(Alignment::Center)
        .width(Length::Fill);
    section_card(style, inner)
}

fn level_icon(kind: LevelKind, level: &LevelState) -> &'static str {
    match kind {
        LevelKind::Volume => {
            if level.muted {
                "volume-muted"
            } else if level.value <= 0 {
                "volume-muted"
            } else if level.value < 34 {
                "volume-low"
            } else if level.value < 67 {
                "volume-medium"
            } else {
                "volume-high"
            }
        }
        LevelKind::Microphone => if level.muted { "mic-muted" } else { "mic-on" },
        LevelKind::Brightness => "brightness",
        LevelKind::Backlight => "keyboard-brightness",
    }
}

fn level_label(state: &AppState, kind: LevelKind) -> String {
    match kind {
        LevelKind::Volume => state.i18n.pick("Volume", "音量"),
        LevelKind::Microphone => state.i18n.pick("Microphone", "麦克风"),
        LevelKind::Brightness => state.i18n.pick("Brightness", "亮度"),
        LevelKind::Backlight => state.i18n.pick("Keyboard backlight", "键盘背光"),
    }
}

fn level_widget<'a>(state: &'a AppState, kind: LevelKind, level: Option<&'a LevelState>) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let icon_px = t.size_icon.max(20) as f32;
    let Some(level) = level else {
        let inner = column![
            row![
                icons::bundled(icons::osd_icon_name(match kind {
                    LevelKind::Volume => "volume",
                    LevelKind::Microphone => "mic",
                    LevelKind::Brightness => "brightness",
                    LevelKind::Backlight => "keyboard-brightness",
                }), icon_px, common::muted(style)),
                common::t(level_label(state, kind), body_px, common::muted(style)),
                Space::new(Length::Fill, Length::Shrink),
                common::t(state.i18n.pick("Unavailable", "不可用"), (body_px - 1.0).max(10.0), common::muted(style)),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
            common::bar(0, 100, 6.0, common::muted(style), style::iced_alpha(t.control_fill, 0.6)),
        ]
        .spacing(6)
        .width(Length::Fill);
        return section_card(style, inner);
    };
    let value = level.value.clamp(0, 100);
    let icon_color = if level.muted { common::muted(style) } else { common::primary(style) };
    let mute_label = if level.muted { "Unmute" } else { "Mute" };
    let mute_zh = if level.muted { "取消静音" } else { "静音" };
    let can_mute = matches!(kind, LevelKind::Volume | LevelKind::Microphone);
    let top = row![
        icons::bundled(level_icon(kind, level), icon_px, icon_color),
        common::t(level_label(state, kind), body_px, common::primary(style)),
        Space::new(Length::Fill, Length::Shrink),
        common::text_button(style, "−", body_px, Some(Message::Level { kind, value: (value - 5).max(0) })),
        common::t(if level.muted { state.i18n.pick("Muted", "已静音") } else { format!("{value}%") }, body_px, common::secondary(style)),
        common::text_button(style, "+", body_px, Some(Message::Level { kind, value: (value + 5).min(100) })),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let mut col = Column::new().spacing(6).width(Length::Fill);
    col = col.push(top);
    let track = style::iced_alpha(t.control_fill, 0.6);
    let bar_color = if level.muted { common::muted(style) } else { common::accent(style) };
    let handle_bg = if level.muted { common::muted(style) } else { common::accent(style) };
    let rail_fill = bar_color;
    let rail_track = track;
    let handle_color = handle_bg;
    let value_f = value as f64;
    let level_slider = slider(0.0..=100.0, value_f, move |v: f64| Message::Level { kind, value: v.round() as i32 })
        .step(1.0)
        .width(Length::Fill)
        .style(move |_, _| slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    iced::Background::Color(rail_fill),
                    iced::Background::Color(rail_track),
                ),
                width: 6.0,
                border: iced::Border::default(),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 7.0 },
                background: iced::Background::Color(handle_color),
                border_width: 0.0,
                border_color: iced::Color::TRANSPARENT,
            },
        });
    col = col.push(level_slider);
    if can_mute {
        let inner = row![
            col,
            common::icon_button(
                style,
                if level.muted { "volume-muted" } else { "volume-high" },
                icon_px,
                Some(Message::ToggleMute(kind)),
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        let _ = (mute_label, mute_zh);
        return section_card(style, inner);
    }
    section_card(style, col)
}

fn dnd_widget(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let active = state.snapshot.do_not_disturb;
    let icon_color = if active { common::accent(style) } else { common::primary(style) };
    let label = state.i18n.pick("Do not disturb", "勿扰模式");
    let inner = row![
        icons::bundled("dnd", t.size_icon.max(20) as f32, icon_color),
        common::t(label, body_px, common::primary(style)),
        Space::new(Length::Fill, Length::Shrink),
        toggler(active).on_toggle(move |v: bool| Message::SetDnd(v)).style(common::toggler_style(style, active)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    section_card(style, inner)
}

fn search_widget(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let draft = state.local.history_search.clone();
    let placeholder = state.i18n.pick("Search notifications", "搜索通知");
    let input = text_input(&placeholder, &draft)
        .id(search_input_id())
        .on_input(Message::SearchChanged)
        .on_submit(Message::Noop)
        .padding([6, 8])
        .size(body_px)
        .font(style.panel_body_font.clone())
        .style(common::text_input_style(style))
        .width(Length::Fill);
    let mut inner = Row::new().spacing(6).align_y(Alignment::Center).width(Length::Fill);
    inner = inner.push(icons::bundled("search", t.size_icon.max(18) as f32, common::muted(style)));
    inner = inner.push(input);
    if !draft.is_empty() {
        inner = inner.push(common::icon_button(style, "close", t.size_icon.max(18) as f32, Some(Message::SearchChanged(String::new()))));
    }
    section_card(style, inner)
}

fn buttons_grid_widget<'a>(state: &'a AppState, buttons: Vec<ControlButton>, per_row: usize) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = (style.panel_body_px - 1.0).max(10.0);
    let mut grid = Column::new().spacing(6).width(Length::Fill);
    let per_row = per_row.max(1);
    let mut iter = buttons.into_iter().peekable();
    while iter.peek().is_some() {
        let chunk: Vec<ControlButton> = iter.by_ref().take(per_row).collect();
        let mut line = Row::new().spacing(6).width(Length::Fill);
        let mut used: usize = 0;
        for b in chunk {
            let span = (b.span.max(1) as usize).min(per_row);
            used += span;
            line = line.push(control_button(state, b, body_px, span as u16));
        }
        if used < per_row {
            line = line.push(Space::new(Length::FillPortion((per_row - used) as u16), Length::Shrink));
        }
        grid = grid.push(line);
    }
    grid.into()
}

fn control_button<'a>(state: &'a AppState, b: ControlButton, body_px: f32, span: u16) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let active = b.toggle && b.active;
    let enabled = b.enabled;
    let fg = if !enabled { common::muted(style) } else if active { style::iced(t.accent) } else { common::primary(style) };
    let icon_size = t.size_icon.max(20) as f32;
    let mut content = Column::new().spacing(2).align_x(Alignment::Center);
    if !b.icon.trim().is_empty() && icons::bytes(b.icon.trim()).is_some() {
        content = content.push(icons::bundled(b.icon.trim(), icon_size, fg));
    }
    let text = if !b.label.trim().is_empty() {
        b.label.clone()
    } else if !b.tooltip.trim().is_empty() {
        b.tooltip.clone()
    } else {
        b.id.clone()
    };
    content = content.push(common::t(state.i18n.maybe(&text), body_px, fg));
    let btn_bg = if active { style::iced_alpha(t.control_fill_active, 0.95) } else { style::iced(t.control_fill) };
    let hover = if active { style::iced_alpha(t.control_fill_active, 1.0) } else { style::iced(t.control_fill_hover) };
    let pressed = style::iced(t.control_fill_active);
    let edge = if active { style::iced(t.accent) } else { style::iced(t.control_edge) };
    let radius_px = t.radius_button.max(4) as f32;
    let id = b.id.clone();
    button(content)
        .on_press_maybe(if enabled { Some(Message::ButtonPress(id)) } else { None })
        .width(Length::FillPortion(span.max(1)))
        .height(Length::Fixed((44.0 * style.scale as f32).clamp(36.0, 70.0)))
        .padding([4, 6])
        .style(move |_, status| {
            let bg = match status {
                button::Status::Active => btn_bg,
                button::Status::Hovered => hover,
                button::Status::Pressed => pressed,
                button::Status::Disabled => style::iced_alpha(t.control_fill, 0.5),
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: fg,
                border: iced::Border { color: edge, width: 1.0, radius: common::radius(radius_px) },
                ..button::Style::default()
            }
        })
        .into()
}

// ---------------------------------------------------------------------------
// Notifications widget: hint, snoozed, jobs, history rows
// ---------------------------------------------------------------------------

fn notifications_widget(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let mut list = Column::new().spacing(6).width(Length::Fill);
    // One-time centre hint.
    let hint_dismissed = style::cfg_bool(&state.snapshot, "Appearance", "CentreHintDismissed", false);
    if !hint_dismissed {
        list = list.push(centre_hint_banner(state));
    }
    // Snoozed notifications.
    if !state.snapshot.snoozed.is_empty() {
        list = list.push(section_heading(state, &state.i18n.pick("Snoozed", "稍后提醒"), state.snapshot.snoozed.len()));
        for snoozed in &state.snapshot.snoozed {
            list = list.push(snoozed_row(state, snoozed));
        }
    }
    // Background jobs.
    if !state.snapshot.jobs.is_empty() {
        list = list.push(section_heading(state, &state.i18n.pick("Tasks", "任务"), state.snapshot.jobs.len()));
        for job in &state.snapshot.jobs {
            list = list.push(job_row(state, job));
        }
    }
    // History.
    let history = &state.snapshot.history;
    if history.rows.is_empty() {
        let msg = if !state.local.history_search.trim().is_empty() || !history.search.trim().is_empty() {
            state.i18n.pick("No matching notifications", "没有匹配的通知")
        } else if !history.group_filter.trim().is_empty() {
            state.i18n.pick("Nothing from this app", "来自此应用的通知为空")
        } else {
            state.i18n.t("No notifications")
        };
        list = list.push(
            container(column![
                icons::bundled("dnd", 32.0, common::muted(style)),
                Space::new(Length::Shrink, Length::Fixed(6.0)),
                common::t(msg, style.panel_body_px, common::muted(style)),
            ]
            .align_x(Alignment::Center)
            .width(Length::Fill))
            .width(Length::Fill)
            .padding([24, 12])
            .center_x(Length::Fill)
            .style(common::surface_style(style)),
        );
    } else {
        for history_row in &history.rows {
            if history_row.header {
                list = list.push(group_header(state, history_row));
            } else {
                list = list.push(entry_row(state, history_row));
            }
        }
    }
    let scroller = scrollable(list)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    scroller
}

fn section_heading<'a>(state: &'a AppState, title: impl Into<String>, count: usize) -> Element<'a, Message> {
    let style = &state.style;
    let size = (style.panel_body_px - 1.0).max(10.0);
    let title = title.into();
    row![
        common::t(title, size, common::muted(style)),
        common::t(format!("({count})"), size, common::muted(style)),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn legacy_hint_banner<'a>(state: &'a AppState, hint: &'a LegacyHint) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = (style.panel_body_px - 1.0).max(10.0);
    let message = if hint.message.trim().is_empty() { hint.kind.clone() } else { state.i18n.maybe(&hint.message) };
    let mut col = Column::new().spacing(2).width(Length::Fill);
    col = col.push(common::t(message, body_px, common::primary(style)));
    if !hint.path.trim().is_empty() {
        col = col.push(common::t(hint.path.clone(), (body_px - 1.0).max(9.0), common::muted(style)));
    }
    let inner = row![
        common::t("!", body_px, common::WARNING),
        col,
        common::icon_button(style, "close", t.size_icon.max(16) as f32, Some(Message::DismissLegacy(hint.id.clone()))),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    container(inner)
        .width(Length::Fill)
        .padding(8)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_fill, 0.8))),
            border: iced::Border { color: common::WARNING, width: 1.0, radius: common::radius(t.radius_button.max(4) as f32) },
            ..container::Style::default()
        })
        .into()
}

fn centre_hint_banner(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = (style.panel_body_px - 1.0).max(10.0);
    let text = state.i18n.pick(
        "Notifications stay here after popups close. Click one to activate it, or press Esc to close.",
        "弹窗关闭后通知仍保留在这里。点击通知可激活，按 Esc 关闭。",
    );
    let inner = row![
        common::t(text, body_px, common::primary(style)),
        common::icon_button(style, "close", t.size_icon.max(16) as f32, Some(Message::DismissCentreHint)),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    container(inner)
        .width(Length::Fill)
        .padding(8)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_fill, 0.8))),
            border: iced::Border { color: style::iced(t.accent), width: 1.0, radius: common::radius(t.radius_button.max(4) as f32) },
            ..container::Style::default()
        })
        .into()
}

fn snoozed_row<'a>(state: &'a AppState, snoozed: &'a UiSnoozed) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let summary = if snoozed.summary.trim().is_empty() {
        snoozed.app_name.clone()
    } else {
        snoozed.summary.clone()
    };
    let mut info = Column::new().spacing(2).width(Length::Fill);
    info = info.push(common::t(state.i18n.maybe(&summary), body_px, common::primary(style)));
    let sub = format!("{} · {}", state.i18n.maybe(&snoozed.app_name), snoozed.wake_at);
    info = info.push(common::t(sub, (body_px - 1.0).max(10.0), common::muted(style)));
    let inner = row![
        icons::bundled("snooze", t.size_icon.max(18) as f32, common::accent(style)),
        info,
        common::text_button(style, state.i18n.pick("Cancel", "取消"), body_px, Some(Message::CancelSnooze(snoozed.index))),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    section_card(style, inner)
}

fn job_row<'a>(state: &'a AppState, job: &'a UiJob) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let mut title = String::new();
    if !job.app_id.trim().is_empty() { title.push_str(&job.app_id); title.push_str(" · "); }
    title.push_str(job.summary.trim());
    let mut col = Column::new().spacing(4).width(Length::Fill);
    let mut top = row![common::t(state.i18n.maybe(&title), body_px, common::primary(style))].align_y(Alignment::Center);
    top = top.push(Space::new(Length::Fill, Length::Shrink));
    top = top.push(common::t(format!("{}%", job.percent.clamp(0, 100)), (body_px - 1.0).max(10.0), common::muted(style)));
    col = col.push(top.width(Length::Fill));
    let track = style::iced_alpha(t.control_fill, 0.6);
    col = col.push(common::bar(job.percent, 100, 6.0, common::accent(style), track));
    if !job.body.trim().is_empty() {
        col = col.push(common::t(state.i18n.maybe(&job.body), (body_px - 1.0).max(10.0), common::secondary(style)));
    }
    section_card(style, col)
}

fn group_header<'a>(state: &'a AppState, h: &'a UiHistoryRow) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let btn = t.size_icon.max(18) as f32;
    let chevron = if h.collapsed { "▸" } else { "▾" };
    let mut line = Row::new().spacing(4).align_y(Alignment::Center).width(Length::Fill);
    line = line.push(common::text_button(style, chevron, body_px, Some(Message::HistoryToggleGroup(h.group_key.clone()))));
    line = line.push(icons::app_icon(&h.icon_source, "", btn, common::secondary(style)));
    line = line.push(common::text_button(
        style,
        state.i18n.maybe(&h.app_name),
        body_px,
        Some(Message::HistoryGroup(h.group_key.clone())),
    ));
    if h.count > 0 {
        line = line.push(common::t(format!("({})", h.count), (body_px - 1.0).max(10.0), common::muted(style)));
    }
    line = line.push(Space::new(Length::Fill, Length::Shrink));
    let app_name = if h.app_name.trim().is_empty() { h.group_key.clone() } else { h.app_name.clone() };
    line = line.push(common::icon_button(style, "settings", btn, Some(Message::ConfigOpen { app: Some(app_name) })));
    line = line.push(common::icon_button(style, "close", btn, Some(Message::HistoryClearGroup(h.group_key.clone()))));
    container(line).width(Length::Fill).padding([2, 0]).into()
}

fn entry_row<'a>(state: &'a AppState, h: &'a UiHistoryRow) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let icon_px = t.size_icon.max(20) as f32;
    let mut content = Column::new().spacing(2).width(Length::Fill);
    let summary = if h.summary.trim().is_empty() { h.body.clone() } else { h.summary.clone() };
    let mut top = Row::new().spacing(4).align_y(Alignment::Center).width(Length::Fill);
    top = top.push(common::label(state.i18n.maybe(&summary), body_px, common::primary(style), style.panel_body_font.clone()));
    if h.urgency >= 2 {
        top = top.push(common::t("!", (body_px - 1.0).max(10.0), style::iced(t.urgency_critical)));
    }
    if h.repeat_count > 1 {
        top = top.push(common::t(format!("×{}", h.repeat_count), (body_px - 1.0).max(10.0), common::muted(style)));
    }
    top = top.push(Space::new(Length::Fill, Length::Shrink));
    if !h.when.trim().is_empty() {
        top = top.push(common::t(h.when.clone(), (body_px - 1.0).max(10.0), common::muted(style)));
    }
    top = top.push(common::icon_button(style, "close", 18.0, Some(Message::HistoryRemove(h.index))));
    content = content.push(top);
    if !h.summary.trim().is_empty() && !h.body.trim().is_empty() {
        let body = common::truncate_lines(&h.body, style.centre_body_lines);
        if !body.trim().is_empty() {
            content = content.push(common::t(state.i18n.maybe(&body), (body_px - 1.0).max(10.0), common::secondary(style)));
        }
    }
    let icon = icons::app_icon(&h.icon_source, "", icon_px, common::secondary(style));
    let inner = row![icon, content]
        .spacing(6)
        .align_y(Alignment::Start)
        .width(Length::Fill);
    let card = container(inner)
        .width(Length::Fill)
        .padding([6, 8])
        .style(common::surface_style(style));
    let index = h.index;
    mouse_area(card)
        .on_press(Message::HistoryActivate(index))
        .into()
}
