// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Configuration views embedded in the notification centre: seven categories
//! (Basic display, Panel configuration, Popups & timeouts, Grouping & idle,
//! Privacy & integration, Theme, Application management). Every save goes
//! through `Command::EditConfig` / `DeleteConfigKey` / `SetThemeStyle` /
//! `SetFont`; `DoNotDisturb` is never written from here.

use crate::app::{AppState, Message};
use crate::icons;
use crate::style::{self, UiStyle};
use crate::widgets::common;
use iced::widget::{button, container, mouse_area, pick_list, row, scrollable, text_input, toggler, Column, Row};
use crate::widgets::common::Space;
use iced::{Alignment, Element, Length};

const LANGUAGE: [&'static str; 3] = ["system", "en", "zh_CN"];
const POSITIONS: [&'static str; 6] = ["top-left", "top-centre", "top-right", "bottom-left", "bottom-centre", "bottom-right"];
const CENTRE_POSITIONS: [&'static str; 2] = ["right", "left"];
const LOCKSCREEN: [&'static str; 3] = ["show", "hide-content", "hide"];
const THEME_MODES: [&'static str; 2] = ["dark", "light"];
const WEIGHTS: [&'static str; 6] = ["200", "300", "400", "500", "700", "900"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Bool,
    Int,
    Text,
    Enum(&'static [&'static str]),
    ThemeSelect,
    Accent,
    Scale,
    Decimal,
}

struct FieldSpec {
    section: &'static str,
    key: &'static str,
    title_en: &'static str,
    title_zh: &'static str,
    detail_en: &'static str,
    detail_zh: &'static str,
    control: Control,
    restart: bool,
}

const fn f(
    section: &'static str,
    key: &'static str,
    title_en: &'static str,
    title_zh: &'static str,
    detail_en: &'static str,
    detail_zh: &'static str,
    control: Control,
    restart: bool,
) -> FieldSpec {
    FieldSpec { section, key, title_en, title_zh, detail_en, detail_zh, control, restart }
}

static BASIC: &[FieldSpec] = &[
    f("Notifications", "Language", "Language", "语言", "Language used by notiHub and the notification centre. Follow system uses the desktop locale; English and Simplified Chinese can be chosen explicitly.", "notiHub 与通知中心使用的语言。跟随系统使用桌面区域设置；也可明确选择英文或简体中文。", Control::Enum(&LANGUAGE), false),
    f("Notifications", "Enabled", "Enable notification popups", "启用通知弹窗", "Whether to show notification popups. When disabled, notifications still go to the notification centre.", "是否显示通知弹窗。禁用后通知仍会进入通知中心。", Control::Bool, false),
    f("Notifications", "Limit", "Maximum popups on screen", "屏幕上最多显示的弹窗数", "How many popup cards are shown at once. Notifications from the same application are grouped into one card.", "同时显示的弹窗卡片数量；同一应用的通知会合并为一张卡片。", Control::Int, false),
    f("Notifications", "HistoryLength", "History entries to keep", "保留的历史记录条数", "Maximum number of entries kept in the notification history.", "通知历史中最多保留的条目数量。", Control::Int, false),
    f("Notifications", "NewestFirst", "Newest history entries first", "最新的历史记录排在最前", "Show the newest notifications at the top of the history list.", "在历史列表顶部显示最新的通知。", Control::Bool, false),
    f("Notifications", "IndicateHidden", "Show the \"N more\" hint", "显示“还有 N 条”提示", "Show a hint when more notifications are waiting than fit on screen.", "当等待显示的通知超出屏幕容量时显示提示。", Control::Bool, false),
];

static PANEL: &[FieldSpec] = &[
    f("Appearance", "NotifyWidth", "Panel width", "面板宽度", "Width of notification popups and the notification centre in pixels (240–900, default 380).", "通知弹窗与通知中心的宽度（像素，240–900，默认 380）。", Control::Int, false),
    f("Appearance", "NotifyPosition", "Popup position", "弹窗位置", "Where notification popups appear on the output.", "通知弹窗在输出上的显示位置。", Control::Enum(&POSITIONS), false),
    f("Appearance", "NotifyMarginX", "Horizontal margin", "水平边距", "Horizontal distance from the screen edge in pixels.", "距屏幕边缘的水平距离（像素）。", Control::Int, false),
    f("Appearance", "NotifyMarginY", "Vertical margin", "垂直边距", "Vertical distance from the screen edge in pixels.", "距屏幕边缘的垂直距离（像素）。", Control::Int, false),
    f("Appearance", "CentrePosition", "Notification centre side", "通知中心所在侧", "Edge of the output the notification centre attaches to.", "通知中心停靠在输出的哪一侧。", Control::Enum(&CENTRE_POSITIONS), false),
    f("Appearance", "NotifyHeader", "Popup header parts", "弹窗标题栏组件", "Comma separated header parts: icon, appname, time, snooze, settings, close. Leave empty to hide the header row.", "以逗号分隔的标题栏组件：icon、appname、time、snooze、settings、close。留空则隐藏标题栏。", Control::Text, false),
    f("Appearance", "Widgets", "Control centre widgets", "控制中心小组件", "Comma separated widget order: title, mpris, volume, dnd, search, notifications, backlight, buttons-grid.", "以逗号分隔的小组件顺序：title、mpris、volume、dnd、search、notifications、backlight、buttons-grid。", Control::Text, false),
    f("Appearance", "ButtonsPerRow", "Buttons per row", "每行按钮数", "Number of quick-action buttons per row (1–10).", "每行快捷操作按钮的数量（1–10）。", Control::Int, false),
];

static POPUPS: &[FieldSpec] = &[
    f("Notifications", "Timeout", "Normal popup duration", "普通弹窗持续时间", "How long a normal-priority popup stays on screen, in milliseconds.", "普通优先级弹窗的显示时长（毫秒）。", Control::Int, false),
    f("Notifications", "TimeoutLow", "Low priority duration", "低优先级持续时间", "How long a low-priority popup stays on screen, in milliseconds.", "低优先级弹窗的显示时长（毫秒）。", Control::Int, false),
    f("Notifications", "TimeoutCritical", "Critical popup duration", "紧急弹窗持续时间", "How long a critical popup stays on screen, in milliseconds. 0 keeps it until dismissed.", "紧急弹窗的显示时长（毫秒）；0 表示直到手动关闭。", Control::Int, false),
    f("Notifications", "HoverPause", "Pause dismissal on hover", "悬停时暂停关闭", "Pause popup timeouts while the pointer hovers over a card or the panel.", "指针悬停在卡片或面板上时暂停弹窗计时。", Control::Bool, false),
    f("Notifications", "SnoozeMinutes", "Snooze duration", "稍后提醒时长", "Default number of minutes for snoozing a notification.", "稍后提醒通知的默认分钟数。", Control::Int, false),
    f("Appearance", "BodyLines", "Popup body lines", "弹窗正文行数", "Maximum number of body lines shown in a popup card (1–20).", "弹窗卡片正文最多显示的行数（1–20）。", Control::Int, false),
    f("Appearance", "CentreBodyLines", "Notification centre body lines", "通知中心正文行数", "Maximum number of body lines shown in a notification centre entry (1–20).", "通知中心条目正文最多显示的行数（1–20）。", Control::Int, false),
];

static GROUPING: &[FieldSpec] = &[
    f("Notifications", "CoalesceThreshold", "Notifications needed to merge", "合并所需通知数", "Number of notifications from one application that are merged into a group.", "同一应用需要多少条通知才合并为一组。", Control::Int, false),
    f("Notifications", "CoalesceWindowMs", "Merge window", "合并时间窗口", "Time window in milliseconds during which notifications are merged.", "在此时间窗口（毫秒）内的通知会被合并。", Control::Int, false),
    f("Notifications", "AutoCollapseOver", "Group size that auto-collapses", "自动折叠的组大小", "Group size above which a history group starts collapsed.", "历史分组超过此数量时默认折叠。", Control::Int, false),
    f("Notifications", "IdleThresholdMs", "Idle time before away", "离开判定空闲时间", "Idle time in milliseconds before the user is considered away.", "判定用户离开所需的空闲时长（毫秒）。", Control::Int, false),
    f("Notifications", "QuietWhileBusy", "Hold notifications while busy", "忙碌时暂缓通知", "Hold popups while the user is busy or absent and show them later.", "用户忙碌或离开时暂缓弹窗，稍后显示。", Control::Bool, false),
];

static PRIVACY: &[FieldSpec] = &[
    f("Notifications", "JobProgress", "Show file operation progress cards", "显示文件操作进度卡片", "Show progress cards for ongoing file operations.", "显示正在进行的文件操作进度卡片。", Control::Bool, true),
    f("Notifications", "AppProgress", "Show application taskbar progress cards", "显示应用任务栏进度卡片", "Show progress cards for application taskbar progress.", "显示应用任务栏进度卡片。", Control::Bool, true),
    f("Notifications", "LockscreenPrivacy", "Notifications on the lock screen", "锁屏时的通知", "How much of a notification is shown while the screen is locked.", "屏幕锁定期间显示通知的详细程度。", Control::Enum(&LOCKSCREEN), false),
    f("Notifications", "Portal", "Handle portal notifications in notiHub", "由 notiHub 处理 Portal 通知", "Use notiHub for desktop portal notifications.", "由 notiHub 接管桌面 Portal 通知。", Control::Bool, true),
    f("Appearance", "NotifyOutput", "Popup output", "弹窗输出", "Output for notification popups: current, primary, or an output name.", "通知弹窗使用的输出：current、primary 或输出名称。", Control::Text, false),
    f("Appearance", "CentreOutput", "Notification centre output", "通知中心输出", "Output for the notification centre: current, primary, or an output name.", "通知中心使用的输出：current、primary 或输出名称。", Control::Text, false),
    f("Appearance", "OsdOutput", "OSD output", "OSD 输出", "Output for the on-screen display: current, primary, or an output name.", "屏幕显示使用的输出：current、primary 或输出名称。", Control::Text, false),
];

static THEME_FIELDS: &[FieldSpec] = &[
    f("Appearance", "ThemeFile", "Theme", "主题", "Theme file to use. The built-in default is used when no file is selected.", "要使用的主题文件；未选择文件时使用内置默认主题。", Control::ThemeSelect, false),
    f("Appearance", "Theme", "Colour scheme", "配色方案", "Dark or light variant of the selected theme.", "所选主题的深色或浅色方案。", Control::Enum(&THEME_MODES), false),
    f("Appearance", "AccentColor", "Accent colour", "强调色", "Accent colour as #rgb, #rrggbb or rgba(). Leave empty for the theme default.", "强调色，格式为 #rgb、#rrggbb 或 rgba()。留空则使用主题默认值。", Control::Accent, false),
    f("Appearance", "Scale", "Interface scale", "界面缩放", "Global interface scale, from 0.6 to 2.0.", "全局界面缩放比例（0.6–2.0）。", Control::Scale, false),
    f("Appearance", "Solidity", "Panel opacity", "面板不透明度", "Background opacity of cards and panels, from 0.0 to 1.0.", "卡片与面板背景的不透明度（0.0–1.0）。", Control::Decimal, false),
];

fn fields_for(category: usize) -> &'static [FieldSpec] {
    match category {
        0 => BASIC,
        1 => PANEL,
        2 => POPUPS,
        3 => GROUPING,
        4 => PRIVACY,
        5 => THEME_FIELDS,
        _ => &[],
    }
}

const CATEGORIES: [(&'static str, &'static str, &'static str, &'static str); 7] = [
    ("Basic display", "基本显示", "Basic", "基本"),
    ("Panel configuration", "面板配置", "Panel", "面板"),
    ("Popups & timeouts", "弹窗与超时", "Popups", "弹窗"),
    ("Grouping & idle", "分组与离开", "Grouping", "分组"),
    ("Privacy & integration", "隐私与集成", "Privacy", "隐私"),
    ("Theme", "主题", "Theme", "主题"),
    ("Application management", "应用管理", "Apps", "应用"),
];

pub fn view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let mut root = Column::new().spacing(8).width(Length::Fill).height(Length::Fill);
    root = root.push(header(state));
    if !state.snapshot.config.writable {
        root = root.push(banner(
            style,
            state.i18n.pick("Configuration is read-only; changes cannot be saved.", "配置为只读，无法保存更改。"),
            common::WARNING,
        ));
    }
    if let Some(err) = state.local.config_error.as_ref() {
        root = root.push(banner(style, err.clone(), common::DANGER));
    } else if let Some(notice) = state.local.config_notice.as_ref() {
        root = root.push(banner(style, notice.clone(), common::SUCCESS));
    }
    let category = state.local.config_category.min(6);
    let sidebar = category_bar(state, category);
    let mut detail = Column::new().spacing(8).width(Length::Fill);
    detail = detail.push(common::label(
        state.i18n.pick(CATEGORIES[category].0, CATEGORIES[category].1),
        (style.panel_body_px + 2.0).max(style.panel_title_px * 0.8),
        common::primary(style),
        style.panel_title_font.clone(),
    ));
    if category == 6 {
        detail = detail.push(apps_view(state));
    } else {
        for spec in fields_for(category) {
            detail = detail.push(field_row(state, spec));
        }
        if category == 5 {
            detail = detail.push(component_styles(state));
            detail = detail.push(font_settings(state));
        }
    }
    let detail_scroll = scrollable(detail).width(Length::Fill).height(Length::Fill);
    let main = row![sidebar, detail_scroll]
        .spacing(8)
        .height(Length::Fill)
        .width(Length::Fill);
    root = root.push(container(main).height(Length::Fill).width(Length::Fill));
    let _ = body_px;
    root.into()
}

fn header(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let btn = style.tokens.size_icon.max(20) as f32;
    let title = state.i18n.pick("Notification settings", "通知设置");
    let subtitle = state.i18n.pick(
        "Changes are saved directly to ~/.config/notihubrc",
        "更改会直接保存到 ~/.config/notihubrc",
    );
    let mut titles = Column::new().spacing(1).width(Length::Fill);
    titles = titles.push(common::label(title, style.panel_title_px, common::primary(style), style.panel_title_font.clone()));
    titles = titles.push(common::t(subtitle, (body_px - 2.0).max(9.0), common::muted(style)));
    row![
        common::text_button(style, state.i18n.pick("Back", "返回"), body_px, Some(Message::ConfigClose)),
        icons::bundled("settings", btn, common::secondary(style)),
        titles,
        common::text_button(style, state.i18n.pick("Test", "测试"), body_px, Some(Message::ConfigTest)),
        common::text_button(style, state.i18n.pick("Restart", "重启"), body_px, Some(Message::ConfigRestart)),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn banner<'a>(style: &'a UiStyle, text: String, color: iced::Color) -> Element<'a, Message> {
    let t = &style.tokens;
    let size = (style.panel_body_px - 1.0).max(10.0);
    container(common::t(text, size, style::iced(t.text_primary)))
        .width(Length::Fill)
        .padding([6, 8])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_fill, 0.9))),
            border: iced::Border { color, width: 1.0, radius: common::radius(t.radius_button.max(4) as f32) },
            ..container::Style::default()
        })
        .into()
}

fn category_bar(state: &AppState, current: usize) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let size = (style.panel_body_px - 1.0).max(10.0);
    let width = (96.0 * style.scale as f32).clamp(74.0, 150.0);
    let mut col = Column::new().spacing(4).width(Length::Fixed(width));
    for (index, cat) in CATEGORIES.iter().enumerate() {
        let label = state.i18n.pick(cat.2, cat.3);
        let active = index == current;
        let fg = if active { style::iced(t.accent) } else { common::secondary(style) };
        let idle_bg = if active { style::iced_alpha(t.accent, 0.18) } else { iced::Color::TRANSPARENT };
        let hover = style::iced(t.control_fill_hover);
        let pressed = style::iced(t.control_fill_active);
        let edge = if active { style::iced(t.accent) } else { iced::Color::TRANSPARENT };
        let radius_px = t.radius_button.max(4) as f32;
        let b = button(common::t(label, size, fg))
            .on_press(Message::ConfigCategory(index))
            .width(Length::Fill)
            .padding([6, 6])
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => hover,
                    button::Status::Pressed => pressed,
                    _ => idle_bg,
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    text_color: fg,
                    border: iced::Border { color: edge, width: 1.0, radius: common::radius(radius_px) },
                    ..button::Style::default()
                }
            });
        col = col.push(b);
    }
    col.into()
}

fn choice_label(state: &AppState, section: &str, key: &str, value: &str) -> String {
    match key {
        "Language" => format!("{value} · {}", crate::i18n::language_label(value)),
        "Theme" => {
            let label = match value {
                "light" => state.i18n.pick("Light", "浅色"),
                _ => state.i18n.pick("Dark", "深色"),
            };
            format!("{value} · {label}")
        }
        _ => crate::i18n::enum_label(&state.i18n, section, key, value),
    }
}

fn field_row<'a>(state: &'a AppState, spec: &'a FieldSpec) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let section = spec.section;
    let key = spec.key;
    let current = state.effective_value(section, key);
    let dirty = state.is_dirty(section, key);
    let mut head = Row::new().spacing(6).align_y(Alignment::Center).width(Length::Fill);
    head = head.push(common::label(
        state.i18n.pick(spec.title_en, spec.title_zh),
        body_px,
        common::primary(style),
        style.panel_body_font.clone(),
    ));
    if spec.restart {
        head = head.push(badge_chip(state, state.i18n.pick("Restart required", "需要重启"), common::WARNING));
    }
    if dirty {
        head = head.push(badge_chip(state, "•", style::iced(t.accent)));
    }
    head = head.push(Space::new(Length::Fill, Length::Shrink));
    let control = field_control(state, spec, &current);
    let mut col = Column::new().spacing(4).width(Length::Fill);
    col = col.push(head);
    col = col.push(control);
    col = col.push(common::t(format!("[{section}] {key}"), small, common::muted(style)));
    let detail = state.i18n.pick(spec.detail_en, spec.detail_zh);
    if !detail.is_empty() {
        col = col.push(common::t(detail, small, common::secondary(style)));
    }
    container(col)
        .width(Length::Fill)
        .padding(8)
        .style(common::surface_style(style))
        .into()
}

fn badge_chip<'a>(state: &'a AppState, text: impl Into<String>, color: iced::Color) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let size = (style.panel_body_px - 2.0).max(9.0);
    container(common::t(text, size, color))
        .padding([1, 5])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_fill, 0.9))),
            border: iced::Border { color, width: 1.0, radius: common::radius(999.0) },
            ..container::Style::default()
        })
        .into()
}

fn field_control<'a>(state: &'a AppState, spec: &'a FieldSpec, current: &str) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let section = spec.section;
    let key = spec.key;
    let section_s = section.to_string();
    let key_s = key.to_string();
    match spec.control {
        Control::Bool => {
            let on = style::parse_bool(current, false);
            let s = section_s.clone();
            let k = key_s.clone();
            let ctl = toggler(on).on_toggle(move |v| Message::ConfigSave {
                section: s.clone(),
                key: k.clone(),
                value: if v { "true" } else { "false" }.into(),
            })
            .style(common::toggler_style(style, on));
            row![Space::new(Length::Fill, Length::Shrink), ctl]
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into()
        }
        Control::Int | Control::Text | Control::Scale | Control::Decimal => {
            let draft = state.draft_or(section, key);
            let placeholder = match spec.control {
                Control::Scale => "0.6–2.0",
                Control::Decimal => "0.0–1.0",
                _ => "",
            };
            let width = if spec.control == Control::Int { Length::Fixed(96.0) } else { Length::Fill };
            let s_in = section_s.clone();
            let k_in = key_s.clone();
            let input = text_input(placeholder, &draft)
                .on_input(move |v| Message::ConfigDraft { section: s_in.clone(), key: k_in.clone(), value: v })
                .on_submit(Message::ConfigSave { section: section_s.clone(), key: key_s.clone(), value: draft.clone() })
                .padding([5, 8])
                .size(body_px)
                .font(style.panel_body_font.clone())
                .style(common::text_input_style(style))
                .width(width);
            let mut line = Row::new().spacing(4).align_y(Alignment::Center).width(Length::Fill);
            line = line.push(input);
            line = line.push(common::text_button(
                style,
                state.i18n.pick("Save", "保存"),
                body_px,
                Some(Message::ConfigSave { section: section_s.clone(), key: key_s.clone(), value: draft.clone() }),
            ));
            if let Some(default) = style::default_config_value(key) {
                if default != current {
                    line = line.push(common::text_button(
                        style,
                        state.i18n.pick("Reset", "重置"),
                        body_px,
                        Some(Message::ConfigDelete { section: section_s.clone(), key: key_s.clone() }),
                    ));
                }
            }
            line.into()
        }
        Control::Enum(choices) => {
            let labels: Vec<String> = choices
                .iter()
                .map(|v| choice_label(state, section, key, v))
                .collect();
            let selected = labels
                .iter()
                .find(|l| l.as_str() == choice_label(state, section, key, current).as_str())
                .cloned()
                .or_else(|| labels.first().cloned());
            let pairs: Vec<(String, String)> = choices
                .iter()
                .zip(labels.iter())
                .map(|(v, l)| (v.to_string(), l.clone()))
                .collect();
            let s = section_s.clone();
            let k = key_s.clone();
            pick_list(labels, selected, move |chosen: String| {
                let value = pairs
                    .iter()
                    .find(|(_, label)| *label == chosen)
                    .map(|(v, _)| v.clone())
                    .unwrap_or(chosen);
                Message::ConfigSave { section: s.clone(), key: k.clone(), value }
            })
            .padding([5, 8])
            .text_size(body_px)
            .width(Length::Fill)
            .style(common::pick_list_style(style))
            .menu_style(common::pick_menu_style(style))
            .into()
        }
        Control::ThemeSelect => theme_select(state),
        Control::Accent => accent_control(state, &current),
    }
}

fn theme_select(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let default_label = state.i18n.pick("(Default built-in theme)", "（内置默认主题）");
    let mut labels: Vec<String> = vec![default_label.clone()];
    for name in notihub_core::theme::BUILTIN_THEME_NAMES {
        labels.push(name.to_string());
    }
    for name in &style.available_themes {
        if !labels.iter().any(|l| l == name) {
            labels.push(name.clone());
        }
    }
    let requested = style.theme_requested.trim().to_string();
    if !requested.is_empty() && !labels.iter().any(|l| *l == requested) {
        labels.push(requested.clone());
    }
    let selected = if requested.is_empty() { default_label.clone() } else { requested.clone() };
    let mut col = Column::new().spacing(4).width(Length::Fill);
    let default_for_cb = default_label.clone();
    let picker = pick_list(labels, Some(selected), move |chosen: String| {
        if chosen == default_for_cb {
            Message::ConfigDelete { section: "Appearance".into(), key: "ThemeFile".into() }
        } else {
            Message::ConfigSave { section: "Appearance".into(), key: "ThemeFile".into(), value: chosen }
        }
    })
    .padding([5, 8])
    .text_size(body_px)
    .width(Length::Fill)
    .style(common::pick_list_style(style))
    .menu_style(common::pick_menu_style(style));
    col = col.push(picker);
    if style.theme_missing {
        col = col.push(banner(
            style,
            state.i18n.pick(
                "Theme file not found or invalid; the built-in default theme is in use.",
                "未找到主题文件或文件损坏，已回退到内置默认主题。",
            ),
            common::WARNING,
        ));
    }
    col.into()
}

fn accent_control<'a>(state: &'a AppState, current: &str) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let mut col = Column::new().spacing(6).width(Length::Fill);
    let mut swatches = Row::new().spacing(4).align_y(Alignment::Center);
    for preset in style::ACCENT_PRESETS {
        let Some(color) = notihub_core::theme::parse_color(preset) else { continue };
        let selected = current.trim().eq_ignore_ascii_case(preset);
        let edge = if selected { common::primary(style) } else { style::iced(t.control_edge) };
        let swatch = container(Space::new(Length::Fixed(18.0), Length::Fixed(18.0)))
            .padding(2)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(style::iced(color))),
                border: iced::Border { color: edge, width: if selected { 2.0 } else { 1.0 }, radius: common::radius(999.0) },
                ..container::Style::default()
            });
        swatches = swatches.push(
            mouse_area(swatch)
                .on_press(Message::ConfigSave {
                    section: "Appearance".into(),
                    key: "AccentColor".into(),
                    value: preset.to_string(),
                }),
        );
    }
    col = col.push(swatches);
    let draft = state.draft_or("Appearance", "AccentColor");
    let input = text_input("#rrggbb or rgba()", &draft)
        .on_input(|v| Message::ConfigDraft { section: "Appearance".into(), key: "AccentColor".into(), value: v })
        .on_submit(Message::ConfigSave { section: "Appearance".into(), key: "AccentColor".into(), value: draft.clone() })
        .padding([5, 8])
        .size(body_px)
        .font(style.panel_body_font.clone())
        .style(common::text_input_style(style))
        .width(Length::Fill);
    let mut line = Row::new().spacing(4).align_y(Alignment::Center).width(Length::Fill);
    line = line.push(input);
    line = line.push(common::text_button(
        style,
        state.i18n.pick("Save", "保存"),
        body_px,
        Some(Message::ConfigSave { section: "Appearance".into(), key: "AccentColor".into(), value: draft.clone() }),
    ));
    line = line.push(common::text_button(
        style,
        state.i18n.pick("Reset", "重置"),
        body_px,
        Some(Message::ConfigDelete { section: "Appearance".into(), key: "AccentColor".into() }),
    ));
    col = col.push(line);
    col.into()
}

// ---------------------------------------------------------------------------
// Component styles and fonts (custom themes only)
// ---------------------------------------------------------------------------

fn component_styles(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let mut col = Column::new().spacing(6).width(Length::Fill);
    col = col.push(common::label(
        state.i18n.pick("Component styles", "组件样式"),
        (body_px + 1.0).max(style.panel_title_px * 0.8),
        common::primary(style),
        style.panel_title_font.clone(),
    ));
    if style.theme_is_builtin {
        col = col.push(common::t(
            state.i18n.pick(
                notihub_core::theme::STYLE_BUILTIN_MESSAGE,
                "内置主题没有主题文件。请选择自定义主题文件后再编辑组件样式。",
            ),
            small,
            common::muted(style),
        ));
        return col.into();
    }
    if !state.snapshot.config.writable {
        col = col.push(common::t(
            state.i18n.pick(notihub_core::theme::STYLE_NO_FILE_MESSAGE, "未选择可写的主题文件。"),
            small,
            common::muted(style),
        ));
        return col.into();
    }
    for spec in notihub_core::theme::STYLE_SPECS {
        let key = spec.key;
        let current = style.component_style(key).unwrap_or("").to_string();
        let draft = state.draft_or("__style__", key);
        let is_color = matches!(spec.kind, notihub_core::theme::StyleKind::Color);
        let placeholder = if is_color { "#rrggbb or rgba()" } else { "0–512" };
        col = col.push(common::t(style.style_label(&state.i18n, key), body_px, common::primary(style)));
        let key_in = key.to_string();
        let input = text_input(placeholder, &draft)
            .on_input(move |v| Message::ConfigDraft { section: "__style__".into(), key: key_in.clone(), value: v })
            .on_submit(Message::StyleSave { key: key.to_string(), value: draft.clone() })
            .padding([5, 8])
            .size(body_px)
            .font(style.panel_body_font.clone())
            .style(common::text_input_style(style))
            .width(Length::Fill);
        let line = row![
            input,
            common::text_button(
                style,
                state.i18n.pick("Save", "保存"),
                body_px,
                Some(Message::StyleSave { key: key.to_string(), value: draft.clone() }),
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        col = col.push(line);
        if is_color {
            col = col.push(common::t(
                state.i18n.pick("#rrggbb or rgba()", "#rrggbb 或 rgba()"),
                small,
                common::muted(style),
            ));
        }
        if current.is_empty() {
            // no stored value yet; input still allows setting one
        }
    }
    col.into()
}

fn font_settings(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let mut col = Column::new().spacing(8).width(Length::Fill);
    col = col.push(common::label(
        state.i18n.pick("Fonts", "字体"),
        (body_px + 1.0).max(style.panel_title_px * 0.8),
        common::primary(style),
        style.panel_title_font.clone(),
    ));
    for region in ["popup", "panel"] {
        let settings = if region == "popup" { &style.font_popup } else { &style.font_panel };
        let region_label = if region == "popup" {
            state.i18n.pick("Popup fonts", "弹窗字体")
        } else {
            state.i18n.pick("Panel fonts", "面板字体")
        };
        let mut block = Column::new().spacing(4).width(Length::Fill);
        block = block.push(common::t(region_label, body_px, common::primary(style)));
        // Shared font family toggle.
        let shared = settings.shared;
        let region_owned = region.to_string();
        let r_for_toggle = region_owned.clone();
        let share_row = row![
            common::t(state.i18n.pick("Use title font for body", "正文沿用标题字体"), small, common::secondary(style)),
            Space::new(Length::Fill, Length::Shrink),
            toggler(shared).on_toggle(move |v| Message::FontSave {
                region: r_for_toggle.clone(),
                role: "title".into(),
                field: "shared".into(),
                value: if v { "true" } else { "false" }.into(),
            })
            .style(common::toggler_style(style, shared)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        block = block.push(share_row);
        for (role_index, role) in ["title", "body"].iter().enumerate() {
            let is_title = role_index == 0;
            let role_label = if is_title {
                state.i18n.pick("Title", "标题")
            } else {
                state.i18n.pick("Body", "正文")
            };
            let main_current = if is_title { settings.title_main.clone() } else { settings.body_main.clone() };
            let size_current = if is_title { settings.title_size } else { settings.body_size };
            let weight_current = if is_title { settings.title_weight } else { settings.body_weight };
            let spacing_current = if is_title { settings.title_spacing } else { settings.body_spacing };
            block = block.push(common::t(role_label, small, common::muted(style)));
            // Main family (hidden for body when sharing the title font).
            if is_title || !shared {
                let key = format!("{region}.{role}.main");
                let draft = state.local.config_drafts.get(&("__font__".to_string(), key.clone())).cloned().unwrap_or(main_current);
                let r = region_owned.clone();
                let role_s = role.to_string();
                let draft_key = format!("{region}.{role}.main");
                let input_key = draft_key.clone();
                let input = text_input("System default", &draft)
                    .on_input(move |v| Message::ConfigDraft { section: "__font__".into(), key: input_key.clone(), value: v })
                    .on_submit(Message::FontSave { region: r.clone(), role: role_s.clone(), field: "main".into(), value: draft.clone() })
                    .padding([4, 6])
                    .size(small + 1.0)
                    .font(style.panel_body_font.clone())
                    .style(common::text_input_style(style))
                    .width(Length::Fill);
                let line = row![
                    common::t(state.i18n.pick("Family", "字体族"), small, common::muted(style)),
                    input,
                    common::text_button(style, state.i18n.pick("Save", "保存"), small + 1.0, Some(Message::FontSave { region: r, role: role_s, field: "main".into(), value: draft })),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill);
                block = block.push(line);
            }
            // Size.
            {
                let key = format!("{region}.{role}.size");
                let draft = state.local.config_drafts.get(&("__font__".to_string(), key.clone())).cloned().unwrap_or_else(|| size_current.to_string());
                let r = region_owned.clone();
                let role_s = role.to_string();
                let draft_key = format!("{region}.{role}.size");
                let input_key = draft_key.clone();
                let input = text_input("", &draft)
                    .on_input(move |v| Message::ConfigDraft { section: "__font__".into(), key: input_key.clone(), value: v })
                    .on_submit(Message::FontSave { region: r.clone(), role: role_s.clone(), field: "size".into(), value: draft.clone() })
                    .padding([4, 6])
                    .size(small + 1.0)
                    .font(style.panel_body_font.clone())
                    .style(common::text_input_style(style))
                    .width(Length::Fixed(64.0));
                let line = row![
                    common::t(state.i18n.pick("Size", "字号"), small, common::muted(style)),
                    input,
                    common::text_button(style, state.i18n.pick("Save", "保存"), small + 1.0, Some(Message::FontSave { region: r, role: role_s, field: "size".into(), value: draft })),
                    Space::new(Length::Fill, Length::Shrink),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill);
                block = block.push(line);
            }
            // Weight.
            {
                let labels: Vec<String> = WEIGHTS.iter().map(|w| w.to_string()).collect();
                let selected = if labels.iter().any(|l| l == &weight_current.to_string()) { Some(weight_current.to_string()) } else { Some("400".to_string()) };
                let r = region_owned.clone();
                let role_s = role.to_string();
                let picker = pick_list(labels, selected, move |chosen: String| Message::FontSave {
                    region: r.clone(),
                    role: role_s.clone(),
                    field: "weight".into(),
                    value: chosen,
                })
                .padding([4, 6])
                .text_size(small + 1.0)
                .width(Length::Fixed(96.0))
                .style(common::pick_list_style(style))
                .menu_style(common::pick_menu_style(style));
                let line = row![
                    common::t(state.i18n.pick("Weight", "字重"), small, common::muted(style)),
                    picker,
                    Space::new(Length::Fill, Length::Shrink),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill);
                block = block.push(line);
            }
            // Letter spacing.
            {
                let key = format!("{region}.{role}.spacing");
                let draft = state.local.config_drafts.get(&("__font__".to_string(), key.clone())).cloned().unwrap_or_else(|| {
                    let s = spacing_current.to_string();
                    s
                });
                let r = region_owned.clone();
                let role_s = role.to_string();
                let draft_key = format!("{region}.{role}.spacing");
                let input_key = draft_key.clone();
                let input = text_input("-0.5 to 2.0", &draft)
                    .on_input(move |v| Message::ConfigDraft { section: "__font__".into(), key: input_key.clone(), value: v })
                    .on_submit(Message::FontSave { region: r.clone(), role: role_s.clone(), field: "spacing".into(), value: draft.clone() })
                    .padding([4, 6])
                    .size(small + 1.0)
                    .font(style.panel_body_font.clone())
                    .style(common::text_input_style(style))
                    .width(Length::Fixed(72.0));
                let line = row![
                    common::t(state.i18n.pick("Spacing", "字距"), small, common::muted(style)),
                    input,
                    common::text_button(style, state.i18n.pick("Save", "保存"), small + 1.0, Some(Message::FontSave { region: r, role: role_s, field: "spacing".into(), value: draft })),
                    Space::new(Length::Fill, Length::Shrink),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .width(Length::Fill);
                block = block.push(line);
            }
        }
        col = col.push(
            container(block)
                .width(Length::Fill)
                .padding(8)
                .style(common::surface_style(style)),
        );
    }
    col.into()
}

// ---------------------------------------------------------------------------
// Application management
// ---------------------------------------------------------------------------

fn apps_view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let mut col = Column::new().spacing(8).width(Length::Fill);
    col = col.push(common::t(
        state.i18n.pick(
            "Per-application rules are stored as [Rule app-<name>] groups. Changes apply to new notifications.",
            "按应用规则保存在 [Rule app-<名称>] 分组中，更改对新通知生效。",
        ),
        small,
        common::secondary(style),
    ));
    let apps = state.local.apps.as_deref().unwrap_or(&[]);
    if apps.is_empty() {
        col = col.push(common::t(state.i18n.pick("No applications found.", "未找到应用。"), body_px, common::muted(style)));
        return col.into();
    }
    let icon_px = style.tokens.size_icon.max(22) as f32;
    for app in apps {
        let name = if app.name.trim().is_empty() { app.id.clone() } else { app.name.clone() };
        let section = format!("Rule app-{name}");
        let mut card = Column::new().spacing(5).width(Length::Fill);
        let mut head = Row::new().spacing(6).align_y(Alignment::Center).width(Length::Fill);
        head = head.push(icons::app_icon(&app.icon_source, &app.icon, icon_px, common::secondary(style)));
        let mut titles = Column::new().spacing(0).width(Length::Fill);
        titles = titles.push(common::label(name.clone(), body_px, common::primary(style), style.panel_body_font.clone()));
        let detail = if app.detail.trim().is_empty() { app.id.clone() } else { format!("{} · {}", app.id, app.detail) };
        titles = titles.push(common::t(detail, (body_px - 2.0).max(9.0), common::muted(style)));
        head = head.push(titles);
        card = card.push(head);
        for (key, en, zh) in [
            ("skip_display", "Mute popups", "静音弹窗（不显示弹窗）"),
            ("history_ignore", "Ignore in history", "不记入历史"),
            ("always_collapsed", "Always collapsed", "始终折叠"),
        ] {
            let on = style::parse_bool(&state.effective_value(&section, key), false);
            let app_name = name.clone();
            let key_s = key.to_string();
            let tgl = toggler(on).on_toggle(move |v| Message::AppEdit {
                app: app_name.clone(),
                field: key_s.clone(),
                value: if v { "true" } else { "false" }.into(),
            })
            .style(common::toggler_style(style, on));
            let line = row![
                common::t(state.i18n.pick(en, zh), small + 1.0, common::secondary(style)),
                Space::new(Length::Fill, Length::Shrink),
                tgl,
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill);
            card = card.push(line);
        }
        // Numeric rule fields: timeout (ms) and snooze (minutes).
        for (key, en, zh) in [
            ("timeout", "Timeout (ms, 0 = never)", "超时（毫秒，0 = 永不过期）"),
            ("snooze", "Snooze (minutes)", "稍后提醒（分钟）"),
        ] {
            let draft = state.draft_or(&section, key);
            let s_in = section.clone();
            let k_in = key.to_string();
            let input = text_input("0", &draft)
                .on_input(move |v| Message::ConfigDraft { section: s_in.clone(), key: k_in.clone(), value: v })
                .on_submit(Message::ConfigSave { section: section.clone(), key: key.to_string(), value: draft.clone() })
                .padding([4, 6])
                .size(small + 1.0)
                .font(style.panel_body_font.clone())
                .style(common::text_input_style(style))
                .width(Length::Fixed(84.0));
            let line = row![
                common::t(state.i18n.pick(en, zh), small + 1.0, common::secondary(style)),
                Space::new(Length::Fill, Length::Shrink),
                input,
                common::text_button(style, state.i18n.pick("Save", "保存"), small + 1.0, Some(Message::ConfigSave { section: section.clone(), key: key.to_string(), value: draft })),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .width(Length::Fill);
            card = card.push(line);
        }
        card = card.push(common::t(format!("[{section}]"), small, common::muted(style)));
        col = col.push(
            container(card)
                .width(Length::Fill)
                .padding(8)
                .style(common::surface_style(style)),
        );
    }
    col.into()
}
