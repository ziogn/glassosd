// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Configuration views embedded in the notification centre: eight categories
//! (Basic display, Panel configuration, Popups & timeouts, Grouping & idle,
//! Privacy & integration, Theme, Font, Application management). Every save goes
//! through `Command::EditConfig` / `DeleteConfigKey` / `SetThemeStyle` /
//! `SetFont` / `SetAppSetting`; `DoNotDisturb` is never written from here.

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

fn fields_for(category: usize) -> &'static [FieldSpec] {
    match category {
        0 => BASIC,
        1 => PANEL,
        2 => POPUPS,
        3 => GROUPING,
        4 => PRIVACY,
        _ => &[],
    }
}

const CATEGORIES: [(&'static str, &'static str); 8] = [
    ("Basic display", "基础显示"),
    ("Panel configuration", "面板配置"),
    ("Popups & timeouts", "弹窗与超时"),
    ("Grouping & idle", "分组与空闲"),
    ("Privacy & integration", "隐私与集成"),
    ("Theme", "主题配置"),
    ("Font", "字体配置"),
    ("Application management", "应用管理"),
];

const INTROS: [(&'static str, &'static str); 5] = [
    ("Control whether notifications pop up, how much history is kept and basic display preferences; all changes are saved immediately.", "控制通知是否弹出、保留多少历史以及基础显示偏好；所有修改即时保存。"),
    ("The notification centre, configuration view, popups and OSD share the same width and position settings.", "通知中心、配置视图、弹窗与 OSD 共享同一套宽度和位置设置。"),
    ("Manage notification auto-dismiss, hover pause and snooze intervals together.", "统一管理通知的自动关闭、悬停暂停与稍后提醒间隔。"),
    ("Control notification merging, auto-collapse and behaviour while idle or busy.", "控制通知合并、自动折叠以及空闲与忙碌时的行为。"),
    ("Control progress notifications, lock screen content and portal integration; some settings take effect after restart.", "控制进度通知、锁屏内容与门户集成；部分设置需要重启后生效。"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppKind {
    Bool,
    Number,
}

struct AppFieldSpec {
    key: &'static str,
    title_en: &'static str,
    title_zh: &'static str,
    desc_en: &'static str,
    desc_zh: &'static str,
    kind: AppKind,
}

const APP_FIELDS: [AppFieldSpec; 7] = [
    AppFieldSpec { key: "Enabled", title_en: "Enabled", title_zh: "启用通知", desc_en: "When off, writes skip_display: notifications no longer pop up but stay in the notification centre history.", desc_zh: "关闭后写入 skip_display：不再弹出，但通知仍保留在通知中心历史中。", kind: AppKind::Bool },
    AppFieldSpec { key: "Ignored", title_en: "Ignored", title_zh: "忽略此应用", desc_en: "Writes history_ignore and skip_display: no popups and no notification centre history.", desc_zh: "写入 history_ignore 与 skip_display：不弹窗，也不进入通知中心历史。", kind: AppKind::Bool },
    AppFieldSpec { key: "AlwaysCollapsed", title_en: "Always collapsed", title_zh: "始终折叠", desc_en: "Groups from this app always open collapsed, even below the auto-collapse threshold.", desc_zh: "此应用的组始终以折叠状态打开，即使未达到自动折叠阈值。", kind: AppKind::Bool },
    AppFieldSpec { key: "Timeout", title_en: "Timeout", title_zh: "弹窗超时", desc_en: "Overrides global Timeout (ms); 0 keeps popups open until dismissed.", desc_zh: "覆盖全局 Timeout（毫秒）；0 表示不自动关闭。", kind: AppKind::Number },
    AppFieldSpec { key: "TimeoutLow", title_en: "Timeout low", title_zh: "低优先级超时", desc_en: "Overrides the global low-priority timeout (ms).", desc_zh: "覆盖全局低优先级超时（毫秒）。", kind: AppKind::Number },
    AppFieldSpec { key: "TimeoutCritical", title_en: "Timeout critical", title_zh: "紧急通知超时", desc_en: "Overrides the global critical timeout (ms); 0 keeps popups open until dismissed.", desc_zh: "覆盖全局紧急通知超时（毫秒）；0 表示不自动关闭。", kind: AppKind::Number },
    AppFieldSpec { key: "SnoozeMinutes", title_en: "Snooze minutes", title_zh: "稍后提醒间隔", desc_en: "Overrides the global snooze interval (minutes).", desc_zh: "覆盖全局稍后提醒间隔（分钟）。", kind: AppKind::Number },
];

pub fn view(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let mut root = Column::new().spacing(8).width(Length::Fill).height(Length::Fill);
    root = root.push(header(state));
    if !state.snapshot.config.writable {
        root = root.push(banner(
            style,
            state.i18n.pick("Configuration is read-only; changes cannot be saved.", "配置为只读，无法保存更改。"),
            common::WARNING,
        ));
    }
    if !style.font_config_error.is_empty() && !state.local.font_alert_dismissed {
        root = root.push(font_alert(state));
    }
    if let Some(err) = state.local.config_error.as_ref() {
        root = root.push(banner(style, err.clone(), common::DANGER));
    } else if let Some(notice) = state.local.config_notice.as_ref() {
        root = root.push(banner(style, notice.clone(), common::SUCCESS));
    }
    let category = state.local.config_category.min(7);
    let sidebar = category_bar(state, category);
    let mut detail = Column::new().spacing(8).width(Length::Fill);
    detail = detail.push(section_heading(state, category));
    if category <= 4 {
        for spec in fields_for(category) {
            detail = detail.push(field_row(state, spec));
        }
    } else if category == 5 {
        detail = detail.push(theme_pane(state));
    } else if category == 6 {
        detail = detail.push(font_pane(state));
    } else {
        detail = detail.push(apps_pane(state));
    }
    let detail_scroll = scrollable(detail).width(Length::Fill).height(Length::Fill);
    let main = row![sidebar, detail_scroll]
        .spacing(8)
        .height(Length::Fill)
        .width(Length::Fill);
    root = root.push(container(main).height(Length::Fill).width(Length::Fill));
    root.into()
}

fn theme_pill<'a>(state: &'a AppState) -> Element<'a, Message> {
    let title = if state.style.theme_requested.trim().is_empty() {
        state.i18n.pick("Built-in default", "内置默认主题")
    } else if !state.style.theme_title.trim().is_empty() {
        state.style.theme_title.clone()
    } else {
        state.style.theme_requested.clone()
    };
    badge_chip(state, title, common::accent(&state.style))
}

fn header(state: &AppState) -> Element<'_, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let title = state.i18n.pick("Notification settings", "通知设置");
    let subtitle = state.i18n.pick(
        "Changes are saved directly to ~/.config/notihubrc",
        "更改会直接保存到 ~/.config/notihubrc",
    );
    let mut titles = Column::new().spacing(1).width(Length::Fill);
    titles = titles.push(common::label("CONFIGURATION", (small - 1.0).max(8.0), common::accent(style), style.panel_body_font.clone()));
    let mut heading = Row::new().spacing(6).align_y(Alignment::Center);
    heading = heading.push(common::label(title, style.panel_title_px, common::primary(style), style.panel_title_font.clone()));
    heading = heading.push(theme_pill(state));
    titles = titles.push(heading);
    titles = titles.push(common::t(subtitle, small, common::muted(style)));
    let chips = Row::new().spacing(2).align_y(Alignment::Center);
    let chips = chips
        .push(common::text_button(style, state.i18n.pick("Test", "测试"), body_px, Some(Message::ConfigTest)))
        .push(common::text_button(style, state.i18n.pick("Restart", "重启"), body_px, Some(Message::ConfigRestart)))
        .push(common::text_button(style, state.i18n.pick("Back", "返回"), body_px, Some(Message::ConfigClose)));
    row![titles, chips].spacing(4).align_y(Alignment::Center).width(Length::Fill).into()
}

fn font_alert<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let small = (style.panel_body_px - 1.0).max(10.0);
    let title = state.i18n.pick("Font configuration failed to load", "字体配置读取失败");
    let body = state.i18n.pick(
        "Fell back to the default main font, fallback fonts, size and weight; the interface remains usable.",
        "已回退到默认主字体、默认备用字体与默认字号字重，界面可继续使用。",
    );
    let mut copy = Column::new().spacing(1).width(Length::Fill);
    copy = copy.push(common::label(title, small, common::WARNING, style.panel_body_font.clone()));
    copy = copy.push(common::t(body, (small - 1.0).max(8.0), common::secondary(style)));
    container(row![common::t("!", small, common::WARNING), copy, common::icon_button(style, "close", small + 6.0, Some(Message::FontAlertDismiss))]
        .spacing(6).align_y(Alignment::Center).width(Length::Fill))
        .width(Length::Fill).padding([6, 8])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(style.tokens.control_fill, 0.9))),
            border: iced::Border { color: common::WARNING, width: 1.0, radius: common::radius(style.tokens.radius_button.max(4) as f32) },
            ..container::Style::default()
        })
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

fn section_heading<'a>(state: &'a AppState, category: usize) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let main = state.i18n.pick(CATEGORIES[category].0, CATEGORIES[category].1);
    let other = state.i18n.pick(CATEGORIES[category].1, CATEGORIES[category].0);
    let mut col = Column::new().spacing(2).width(Length::Fill);
    col = col.push(row![
        common::label(main, (body_px + 3.0).max(style.panel_title_px * 0.8), common::primary(style), style.panel_title_font.clone()),
        badge_chip(state, other, common::muted(style)),
    ].spacing(6).align_y(Alignment::Center));
    if category <= 4 {
        col = col.push(common::t(state.i18n.pick(INTROS[category].0, INTROS[category].1), small, common::secondary(style)));
    }
    col.into()
}

fn category_bar(state: &AppState, current: usize) -> Element<'_, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let size = (style.panel_body_px - 1.0).max(10.0);
    let small = (size - 2.0).max(8.0);
    let width = (108.0 * style.scale as f32).clamp(88.0, 160.0);
    let mut col = Column::new().spacing(4).width(Length::Fixed(width));
    for (index, cat) in CATEGORIES.iter().enumerate() {
        let label = state.i18n.pick(cat.0, cat.1);
        let tag = state.i18n.pick(cat.1, cat.0);
        let active = index == current;
        let fg = if active { style::iced(t.accent) } else { common::secondary(style) };
        let idle_bg = if active { style::iced_alpha(t.accent, 0.18) } else { iced::Color::TRANSPARENT };
        let hover = style::iced(t.control_fill_hover);
        let pressed = style::iced(t.control_fill_active);
        let edge = if active { style::iced(t.accent) } else { iced::Color::TRANSPARENT };
        let radius_px = t.radius_button.max(4) as f32;
        let mut text_col = Column::new().spacing(1);
        text_col = text_col.push(common::label(label, size, fg, style.panel_body_font.clone()));
        text_col = text_col.push(common::t(tag, small, common::muted(style)));
        let b = button(text_col)
            .on_press(Message::ConfigCategory(index))
            .width(Length::Fill)
            .padding([6, 8])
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
        "Language" => {
            let canonical = canonical_language_value(value);
            format!("{canonical} · {}", crate::i18n::language_label(&canonical))
        }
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

fn canonical_language_value(value: &str) -> String {
    notihub_core::i18n::Language::parse(value)
        .map(|lang| lang.as_str().to_string())
        .unwrap_or_else(|| value.to_string())
}

fn matching_choice_index(key: &str, choices: &[&str], current: &str) -> Option<usize> {
    if key == "Language" {
        let current = canonical_language_value(current);
        choices
            .iter()
            .position(|choice| canonical_language_value(choice) == current)
    } else {
        choices.iter().position(|choice| *choice == current)
    }
}

fn field_row<'a>(state: &'a AppState, spec: &'a FieldSpec) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let section = spec.section;
    let key = spec.key;
    let current = state.effective_value(section, key);
    let dirty = state.is_dirty(section, key);
    let disabled = state.config_field_disabled(section, key);
    let mut copy = Column::new().spacing(3).width(Length::Fill);
    let mut head = Row::new().spacing(6).align_y(Alignment::Center);
    head = head.push(common::label(
        state.i18n.pick(spec.title_en, spec.title_zh),
        body_px,
        if disabled { common::muted(style) } else { common::primary(style) },
        style.panel_body_font.clone(),
    ));
    let other = state.i18n.pick(spec.title_zh, spec.title_en);
    head = head.push(common::t(other, small, common::muted(style)));
    if spec.restart {
        head = head.push(badge_chip(state, state.i18n.pick("Restart required", "需要重启"), common::WARNING));
    }
    if dirty {
        head = head.push(badge_chip(state, "•", style::iced(style.tokens.accent)));
    }
    copy = copy.push(head);
    let detail = state.i18n.pick(spec.detail_en, spec.detail_zh);
    if !detail.is_empty() {
        copy = copy.push(common::t(detail, small, common::secondary(style)));
    }
    if disabled {
        copy = copy.push(common::t(
            state.i18n.pick("Enable Job progress first: this option depends on it.", "请先开启「任务进度通知」：此选项依赖它。"),
            small,
            common::muted(style),
        ));
    }
    if let Some(err) = state.config_inline_error(section, key) {
        copy = copy.push(common::label(err.to_string(), small, common::DANGER, style.panel_body_font.clone()));
    }
    let control = field_control(state, spec, &current, disabled);
    container(row![copy, control].spacing(8).align_y(Alignment::Center).width(Length::Fill))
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

fn field_control<'a>(state: &'a AppState, spec: &'a FieldSpec, current: &str, disabled: bool) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let section = spec.section;
    let key = spec.key;
    let section_s = section.to_string();
    let key_s = key.to_string();
    match spec.control {
        Control::Bool => {
            let on = !disabled && style::parse_bool(current, false);
            let s = section_s.clone();
            let k = key_s.clone();
            let handler = if disabled {
                None
            } else {
                Some(move |v: bool| Message::ConfigSave {
                    section: s.clone(),
                    key: k.clone(),
                    value: if v { "true" } else { "false" }.into(),
                })
            };
            let ctl = toggler(on)
                .on_toggle_maybe(handler)
                .style(common::toggler_style(style, on));
            row![Space::new(Length::Fill, Length::Shrink), ctl]
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into()
        }
        Control::Int | Control::Text => {
            let draft = state.draft_or(section, key);
            let width = if spec.control == Control::Int { Length::Fixed(96.0) } else { Length::Fixed(220.0) };
            let s_in = section_s.clone();
            let k_in = key_s.clone();
            let input = text_input("", &draft)
                .on_input(move |v| Message::ConfigDraft { section: s_in.clone(), key: k_in.clone(), value: v })
                .on_submit(Message::ConfigSave { section: section_s.clone(), key: key_s.clone(), value: draft.clone() })
                .padding([5, 8])
                .size(body_px)
                .font(style.panel_body_font.clone())
                .style(common::text_input_style(style))
                .width(width);
            let mut line = Row::new().spacing(4).align_y(Alignment::Center);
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
            let labels: Vec<String> = choices.iter().map(|v| choice_label(state, section, key, v)).collect();
            let selected = matching_choice_index(key, choices, &current)
                .and_then(|index| labels.get(index).cloned())
                .or_else(|| labels.first().cloned());
            let pairs: Vec<(String, String)> = choices.iter().zip(labels.iter()).map(|(v, l)| (v.to_string(), l.clone())).collect();
            let s = section_s.clone();
            let k = key_s.clone();
            pick_list(labels, selected, move |chosen: String| {
                let value = pairs.iter().find(|(_, label)| *label == chosen).map(|(v, _)| v.clone()).unwrap_or(chosen);
                Message::ConfigSave { section: s.clone(), key: k.clone(), value }
            })
            .padding([5, 8])
            .text_size(body_px)
            .width(Length::Fixed(220.0))
            .style(common::pick_list_style(style))
            .menu_style(common::pick_menu_style(style))
            .into()
        }
    }
}

fn seg_button<'a>(state: &'a AppState, label: String, active: bool, msg: Message) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let fg = if active { style::iced(t.accent) } else { common::secondary(style) };
    let idle_bg = if active { style::iced_alpha(t.accent, 0.18) } else { iced::Color::TRANSPARENT };
    let hover = style::iced(t.control_fill_hover);
    let pressed = style::iced(t.control_fill_active);
    let edge = if active { style::iced(t.accent) } else { style::iced(t.control_edge) };
    let radius_px = t.radius_button.max(4) as f32;
    button(common::t(label, state.style.panel_body_px, fg))
        .on_press(msg)
        .padding([5, 10])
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
        })
        .into()
}

fn surface_button_style(style: &UiStyle) -> impl Fn(&iced::Theme, button::Status) -> button::Style + '_ {
    let t = &style.tokens;
    let s = button::Style {
        background: Some(iced::Background::Color(style::iced(t.entry_background))),
        text_color: style::iced(t.text_primary),
        border: iced::Border { color: style::iced(t.entry_edge), width: 1.0, radius: common::radius(t.radius_card as f32) },
        ..button::Style::default()
    };
    move |_, _| s.clone()
}

fn divider<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    container(Space::new(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(style::iced_alpha(t.control_edge, 0.7))),
            ..container::Style::default()
        })
        .into()
}

fn parse_hex(hex: &str) -> iced::Color {
    let raw = hex.trim().trim_start_matches('#').replace(',', "");
    let raw = raw.split_whitespace().next().unwrap_or("");
    match raw.len() {
        3 => {
            let r = u8::from_str_radix(&raw[0..1], 16).unwrap_or(0);
            let g = u8::from_str_radix(&raw[1..2], 16).unwrap_or(0);
            let b = u8::from_str_radix(&raw[2..3], 16).unwrap_or(0);
             iced::Color::from_rgb8(r * 17, g * 17, b * 17)
        }
        6 => {
            let r = u8::from_str_radix(&raw[0..2], 16).unwrap_or(0);
            let g = u8::from_str_radix(&raw[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&raw[4..6], 16).unwrap_or(0);
            iced::Color::from_rgb8(r, g, b)
        }
        8 => {
            let r = u8::from_str_radix(&raw[0..2], 16).unwrap_or(0);
            let g = u8::from_str_radix(&raw[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&raw[4..6], 16).unwrap_or(0);
            iced::Color::from_rgb8(r, g, b)
        }
        _ => iced::Color::from_rgb8(128, 128, 128),
    }
}

fn swatch<'a>(color: iced::Color, size: f32, selected: bool, on: Option<Message>) -> Element<'a, Message> {
    let edge = if selected { iced::Color::WHITE } else { iced::Color::TRANSPARENT };
    let dot = container(Space::new(Length::Fixed(size), Length::Fixed(size)))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(color)),
            border: iced::Border { color: edge, width: 2.0, radius: common::radius(size) },
            ..container::Style::default()
        });
    match on {
        Some(msg) => mouse_area(dot).on_press(msg).into(),
        None => dot.into(),
    }
}

fn theme_pane<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let t = &style.tokens;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let heading_px = (body_px + 1.0).max(style.panel_title_px * 0.75);
    let mut col = Column::new().spacing(10).width(Length::Fill);

    // Colour scheme
    col = col.push(common::label(state.i18n.pick("Colour scheme", "配色方案"), heading_px, common::primary(style), style.panel_title_font.clone()));
    col = col.push(common::t(
        state.i18n.pick(
            "Dark or light determines the default colours; colours explicitly set in a theme file take precedence.",
            "深色或浅色决定程序的默认配色；主题文件中显式设置的颜色优先。",
        ),
        small,
        common::secondary(style),
    ));
    let current_mode = state.effective_value("Appearance", "Theme");
    let dark = current_mode != "light";
    let manual = state.snapshot.config.values.get("Appearance").and_then(|m| m.get("Theme")).map(|v| v == "dark" || v == "light").unwrap_or(false);
    col = col.push(row![
        seg_button(state, state.i18n.pick("Light", "亮色"), !dark, Message::ConfigSave { section: "Appearance".into(), key: "Theme".into(), value: "light".into() }),
        seg_button(state, state.i18n.pick("Dark", "暗色"), dark, Message::ConfigSave { section: "Appearance".into(), key: "Theme".into(), value: "dark".into() }),
    ].spacing(4));
    let mode_label = if dark { state.i18n.pick("dark", "暗色") } else { state.i18n.pick("light", "亮色") };
    let note = if manual {
        state.i18n.pick(
            &format!("Manually selected {mode_label}; all four built-in themes declare both light and dark colours. Fixed theme colours take precedence; the scheme only affects controls without fixed colours."),
            &format!("已手动选择{mode_label}；四套内置主题都完整声明了亮/暗色，主题文件中的固定色优先，配色方案只影响未固定颜色的控件。"),
        )
    } else {
        state.i18n.pick(
            &format!("Following the theme: fixed to {mode_label}. You can switch the preference, but fixed theme colours always take precedence."),
            &format!("当前跟随主题固定为{mode_label}；点击可切换配色偏好，但主题文件中的固定色始终优先。"),
        )
    };
    col = col.push(common::t(note, small, common::muted(style)));
    col = col.push(divider(state));

    // Theme file
    col = col.push(row![
        common::label(state.i18n.pick("Theme file", "主题文件"), heading_px, common::primary(style), style.panel_title_font.clone()),
        Space::new(Length::Fill, Length::Shrink),
        common::text_button(style, state.i18n.pick("Reload", "重新加载"), body_px, Some(Message::ConfigReload)),
    ].spacing(4).align_y(Alignment::Center));
    col = col.push(common::t(
        state.i18n.pick(
            "Searches the user and system theme directories; relative names resolve inside them.",
            "在用户与系统主题目录中查找；相对名称会在这些目录内解析。",
        ),
        small,
        common::secondary(style),
    ));
    if style.theme_outside {
        let path = style.theme_path.clone().unwrap_or_else(|| state.style.theme_requested.clone());
        col = col.push(banner(style, state.i18n.pick(
            &format!("The configured theme file is outside the search path: {path}"),
            &format!("配置的主题文件不在搜索路径：{path}"),
        ), common::WARNING));
    }
    if style.theme_missing {
        col = col.push(banner(style, state.i18n.pick("Theme file not found", "未找到主题文件"), common::WARNING));
    }
    if style.theme_invalid {
        col = col.push(banner(style, state.i18n.pick("Theme file is damaged or invalid", "主题文件损坏或格式无效"), common::DANGER));
    }
    let builtin_selected = style.theme_requested.trim().is_empty();
    let builtin_row = row![
        common::t(if builtin_selected { "●" } else { "○" }, body_px, common::accent(style)),
        {
            let mut b = Column::new().spacing(1);
            b = b.push(common::label(state.i18n.pick("Built-in default", "内置默认主题"), body_px, common::primary(style), style.panel_body_font.clone()));
            b = b.push(common::t(state.i18n.pick("Built-in default theme · prototype hints only, never writes a theme file", "内置默认主题 · 原型仅提示，不写主题文件"), small, common::muted(style)));
            let b_el: Element<'a, Message> = b.into();
            b_el
        },
    ].spacing(6).align_y(Alignment::Center).width(Length::Fill);
    col = col.push(button(builtin_row).on_press(Message::ConfigDelete { section: "Appearance".into(), key: "ThemeFile".into() }).width(Length::Fill).padding(8).style(surface_button_style(style)));
    for choice in &style.theme_choices {
        let selected = choice.selected;
        let title = if choice.title.trim().is_empty() { choice.name.clone() } else { choice.title.clone() };
        let mut copy = Column::new().spacing(1);
        copy = copy.push(common::label(title, body_px, common::primary(style), style.panel_body_font.clone()));
        copy = copy.push(common::t(choice.path.clone(), small, common::muted(style)));
        let row_el = row![
            common::t(if selected { "●" } else { "○" }, body_px, common::accent(style)),
            copy,
        ].spacing(6).align_y(Alignment::Center).width(Length::Fill);
        let name = choice.name.clone();
        col = col.push(button(row_el)
            .on_press(Message::ConfigSave { section: "Appearance".into(), key: "ThemeFile".into(), value: name })
            .width(Length::Fill).padding(8).style(surface_button_style(style)));
    }
    col = col.push(divider(state));

    // Accent colour
    col = col.push(common::label(state.i18n.pick("Accent colour", "强调色"), heading_px, common::primary(style), style.panel_title_font.clone()));
    col = col.push(common::t(
        state.i18n.pick(
            "Used for highlights, focus rings and active controls. Fixed theme colours take precedence; an explicit override wins when auto-contrast allows it.",
            "用于高亮、焦点环与激活控件；主题固定色优先，显式覆盖在自动对比度允许时生效。",
        ),
        small,
        common::secondary(style),
    ));
    let mut accent_info = Row::new().spacing(6).align_y(Alignment::Center);
    accent_info = accent_info.push(swatch(style::iced(style.tokens.accent), 16.0, false, None));
    accent_info = accent_info.push(common::label(style.accent_name.clone(), body_px, common::primary(style), style.panel_body_font.clone()));
    let mut effective = style.accent_effective_hex.clone();
    if style.accent_adjusted {
        if let Some(input) = style.accent_input.as_ref() {
            if !input.trim().is_empty() {
                effective.push_str(&state.i18n.pick(&format!(" (input {input})"), &format!("（输入 {input}）")));
            }
        }
    }
    accent_info = accent_info.push(common::t(effective, small, common::muted(style)));
    accent_info = accent_info.push(badge_chip(state, accent_pill_label(state, style.accent_pill()), common::accent(style)));
    col = col.push(accent_info);
    let configured_accent = state.effective_value("Appearance", "AccentColor");
    let mut presets = Row::new().spacing(6).align_y(Alignment::Center);
    for preset in style::ACCENT_PRESETS {
        let selected = !configured_accent.trim().is_empty() && configured_accent.trim().eq_ignore_ascii_case(preset);
        presets = presets.push(swatch(parse_hex(preset), 18.0, selected, Some(Message::ConfigSave { section: "Appearance".into(), key: "AccentColor".into(), value: preset.into() })));
    }
    col = col.push(presets);
    let follow_enabled = style.accent_custom;
    let mut editor = Row::new().spacing(6).align_y(Alignment::Center);
    editor = editor.push(common::text_button(
        style,
        state.i18n.pick("Follow theme", "跟随主题"),
        small,
        if follow_enabled { Some(Message::ConfigDelete { section: "Appearance".into(), key: "AccentColor".into() }) } else { None },
    ));
    let accent_draft = state.draft_or("Appearance", "AccentColor");
    editor = editor.push(text_input("#rrggbb", &accent_draft)
        .on_input(|v| Message::ConfigDraft { section: "Appearance".into(), key: "AccentColor".into(), value: v })
        .on_submit(Message::ConfigSave { section: "Appearance".into(), key: "AccentColor".into(), value: accent_draft.clone() })
        .padding([5, 8])
        .size(small)
        .font(style.panel_body_font.clone())
        .style(common::text_input_style(style))
        .width(Length::Fixed(110.0)));
    editor = editor.push(common::text_button(
        style,
        state.i18n.pick("Save", "保存"),
        small,
        Some(Message::ConfigSave { section: "Appearance".into(), key: "AccentColor".into(), value: accent_draft.clone() }),
    ));
    col = col.push(editor);
    if let Some(err) = state.config_inline_error("Appearance", "AccentColor") {
        col = col.push(common::label(err.to_string(), small, common::DANGER, style.panel_body_font.clone()));
    }
    col = col.push(common::t(
        state.i18n.pick("Enter #rgb or #rrggbb and press Enter to save.", "输入 #rgb 或 #rrggbb 后按回车保存。"),
        small,
        common::muted(style),
    ));
    col = col.push(divider(state));

    // Component styles (read-only from the prototype)
    col = col.push(common::label(state.i18n.pick("Component styles", "组件样式"), heading_px, common::primary(style), style.panel_title_font.clone()));
    col = col.push(common::t(
        state.i18n.pick(
            "Component tokens declared explicitly by the active theme file. Fonts live in Font configuration.",
            "当前主题文件显式声明的组件令牌；字体相关设置已迁移到字体配置。",
        ),
        small,
        common::secondary(style),
    ));
    let theme_path = style.theme_path.clone().unwrap_or_else(|| if style.theme_requested.trim().is_empty() { state.i18n.pick("Built-in default", "内置默认主题") } else { style.theme_title.clone() });
    col = col.push(common::t(state.i18n.pick(&format!("Current theme file: {theme_path}"), &format!("当前主题文件：{theme_path}")), small, common::muted(style)));
    col = col.push(common::t(
        state.i18n.pick("Component styles can only be edited in a writable custom theme file.", "组件样式只能在可写的自定义主题文件中编辑。"),
        small,
        common::muted(style),
    ));
    for spec in notihub_core::theme::STYLE_SPECS.iter() {
        let label = style.style_label(&state.i18n, spec.key);
        let value = style.component_style(spec.key).unwrap_or("-").to_string();
        let line = row![
            common::t(label, small, common::secondary(style)),
            Space::new(Length::Fill, Length::Shrink),
            common::t(value, small, common::primary(style)),
        ].spacing(8).align_y(Alignment::Center).width(Length::Fill);
        col = col.push(container(line).width(Length::Fill).padding([4, 8]).style(common::surface_style(style)));
    }
    col = col.push(divider(state));

    // Font settings are independent
    let mut callout = Column::new().spacing(4).width(Length::Fill);
    callout = callout.push(common::label(state.i18n.pick("Font settings are independent", "字体设置已独立"), body_px, common::primary(style), style.panel_title_font.clone()));
    callout = callout.push(common::t(
        state.i18n.pick(
            "Main font, fallback fonts, size, weight and letter spacing are set together in Font configuration; switching themes will not overwrite them.",
            "主字体、备用字体与字号、字重、字距统一在「字体配置」中设置；切换主题不会覆盖。",
        ),
        small,
        common::secondary(style),
    ));
    callout = callout.push(common::text_button(style, state.i18n.pick("Go to font configuration", "前往字体配置"), body_px, Some(Message::ConfigCategory(6))));
    col = col.push(container(callout).width(Length::Fill).padding(8).style(common::surface_style(style)));
    let _ = t;
    col.into()
}

fn accent_pill_label(state: &AppState, pill: &str) -> String {
    match pill {
        "来自主题" => state.i18n.pick("From theme", "来自主题"),
        "已自动加深" => state.i18n.pick("Auto darkened", "已自动加深"),
        _ => state.i18n.pick("Custom", "自定义"),
    }
}

fn role_of(role: &str) -> notihub_core::font::FontRole {
    if role == "body" { notihub_core::font::FontRole::Body } else { notihub_core::font::FontRole::Title }
}

fn font_field_display(state: &AppState, region: &str, role: &str, field: &str) -> String {
    let key = format!("{region}.{role}.{field}");
    if let Some(d) = state.local.config_drafts.get(&("__font__".to_string(), key)) {
        return d.clone();
    }
    let settings = state.style.region_settings(region);
    let r = role_of(role);
    match field {
        "size" => settings.font_size(r).to_string(),
        "weight" => settings.font_weight(r).to_string(),
        "spacing" => format!("{}", settings.letter_spacing(r)),
        "main" => settings.main(r).to_string(),
        "shared" => settings.shared.to_string(),
        _ => String::new(),
    }
}

fn font_pane<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let heading_px = (body_px + 1.0).max(style.panel_title_px * 0.75);
    let region = if state.local.font_region == "popup" { "popup" } else { "panel" };
    let region_label = if region == "popup" { state.i18n.pick("Popups & OSD", "弹窗区域") } else { state.i18n.pick("Notification centre & config", "面板区域") };
    let mut col = Column::new().spacing(10).width(Length::Fill);
    col = col.push(common::t(
        state.i18n.pick(
            "Font configuration is independent of the theme file; changes take effect and save immediately. The panel region applies to the notification centre and configuration view, the popup region to notification popups and OSD.",
            "字体配置独立于主题文件，修改后立即生效并保存。面板区域作用于通知中心与配置视图，弹窗区域作用于通知浮层与 OSD。",
        ),
        small,
        common::secondary(style),
    ));
    col = col.push(row![
        seg_button(state, state.i18n.pick("Panel region", "面板区域"), region == "panel", Message::FontRegion("panel".into())),
        seg_button(state, state.i18n.pick("Popup region", "弹窗区域"), region == "popup", Message::FontRegion("popup".into())),
    ].spacing(4));
    let shared = state.font_shared(region);
    let title_main_missing = !state.font_main(region, "title").trim().is_empty() && !style.font_main_installed(region, "title");
    let hint = if shared && title_main_missing {
        state.i18n.pick(
            "Shared main font unavailable: fell back to fallback fonts or the system default; title and body size, weight and letter spacing are still set separately.",
            "共用主字体不可用：已回退到备用字体或系统默认；标题与正文的字号、字重、字距仍分别设置。",
        )
    } else if title_main_missing {
        state.i18n.pick(
            "Title main font unavailable: fell back to fallback fonts or the system default; size, weight and letter spacing are still set separately.",
            "标题主字体不可用：已回退到备用字体或系统默认；字号、字重、字距仍分别设置。",
        )
    } else {
        state.i18n.pick(
            "Title and body sizes, weights and letter spacing are always set separately and persist after closing the configuration view or switching themes.",
            "标题与正文的字号、字重、字距始终分别设置；关闭配置视图或切换主题后仍保持。",
        )
    };
    col = col.push(common::t(hint, small, common::muted(style)));

    // Shared font card
    let shared_desc = if shared {
        state.i18n.pick(
            "Title and body share the main and fallback fonts; size, weight and letter spacing are still set separately.",
            "标题与正文共用主字体和备用字体；字号、字重、字距仍分别设置。",
        )
    } else {
        state.i18n.pick(
            "Configured separately: title and body use independent main and fallback fonts; re-enabling keeps the title settings and applies them to the body.",
            "已分开配置：标题与正文各自使用独立的主字体和备用字体；重新勾选会保留标题并应用到正文。",
        )
    };
    let mut shared_col = Column::new().spacing(2).width(Length::Fill);
    shared_col = shared_col.push(common::label(state.i18n.pick("Shared font", "共用字体"), body_px, common::primary(style), style.panel_title_font.clone()));
    shared_col = shared_col.push(common::t(shared_desc, small, common::secondary(style)));
    let reg = region.to_string();
    let shared_toggle = toggler(shared)
        .on_toggle(move |v| Message::FontSave { region: reg.clone(), role: "title".into(), field: "shared".into(), value: if v { "true" } else { "false" }.into() })
        .style(common::toggler_style(style, shared));
    col = col.push(container(row![shared_col, shared_toggle].spacing(8).align_y(Alignment::Center).width(Length::Fill))
        .width(Length::Fill).padding(8).style(common::surface_style(style)));

    // Main + fallback fonts
    let groups: Vec<(&str, String)> = if shared {
        vec![("title", state.i18n.pick("Title & body · shared fonts", "标题与正文 · 共用字体"))]
    } else {
        vec![("title", state.i18n.pick("Title", "标题")), ("body", state.i18n.pick("Body", "正文"))]
    };
    for (role, group_title) in groups {
        let mut group = Column::new().spacing(5).width(Length::Fill);
        group = group.push(common::label(group_title, body_px, common::primary(style), style.panel_title_font.clone()));
        let main = state.font_main(region, role);
        let main_display = if main.trim().is_empty() { state.i18n.pick("System default", "系统默认") } else { main.clone() };
        let missing = !main.trim().is_empty() && !style.font_main_installed(region, role);
        let mut main_copy = Column::new().spacing(1).width(Length::Fill);
        let mut main_title = Row::new().spacing(4).align_y(Alignment::Center);
        main_title = main_title.push(common::t(state.i18n.pick("Main font", "主字体"), small, common::muted(style)));
        main_title = main_title.push(common::label(main_display, body_px, common::primary(style), style.panel_body_font.clone()));
        if missing {
            main_title = main_title.push(badge_chip(state, state.i18n.pick("Not installed", "不可用"), common::WARNING));
        }
        main_copy = main_copy.push(main_title);
        main_copy = main_copy.push(common::t(
            if missing {
                state.i18n.pick("Not installed · fell back to fallback fonts or the system default", "未安装 · 已回退到备用字体或系统默认")
            } else {
                state.i18n.pick("Current main font", "当前主字体")
            },
            small,
            common::muted(style),
        ));
        let region_s = region.to_string();
        let role_s = role.to_string();
        let main_btn = button(row![
            main_copy,
            common::text_button(style, state.i18n.pick("Choose", "选择"), small, None),
            common::t("›", body_px, common::muted(style)),
        ].spacing(4).align_y(Alignment::Center).width(Length::Fill))
            .on_press(Message::FontPickerOpen { region: region_s.clone(), role: role_s.clone(), kind: "main".into() })
            .width(Length::Fill).padding(8).style(surface_button_style(style));
        group = group.push(main_btn);

        // Fallback fonts
        let fallbacks = state.font_fallbacks(region, role);
        group = group.push(row![
            common::label(state.i18n.pick("Fallback fonts", "备用字体"), small, common::secondary(style), style.panel_body_font.clone()),
            Space::new(Length::Fill, Length::Shrink),
            common::t(format!("{}", fallbacks.len()), small, common::muted(style)),
        ].spacing(4).align_y(Alignment::Center).width(Length::Fill));
        if fallbacks.is_empty() {
            group = group.push(common::t(
                state.i18n.pick("No fallback fonts yet. If the main font lacks glyphs or is unavailable, fallback goes straight to the system default.", "暂无备用字体。主字体缺字或不可用时直接回退到系统默认。"),
                small,
                common::muted(style),
            ));
        }
        for (index, family) in fallbacks.iter().enumerate() {
            let available = style.font_available(family);
            let mut name_row = Row::new().spacing(4).align_y(Alignment::Center);
            name_row = name_row.push(common::t(format!("{}", index + 1), small, common::muted(style)));
            name_row = name_row.push(common::label(family.clone(), small, common::primary(style), style.panel_body_font.clone()));
            if !available {
                name_row = name_row.push(badge_chip(state, state.i18n.pick("Not installed", "不可用"), common::WARNING));
            }
            let up = if index == 0 { None } else { Some(Message::FontFallbackMove { region: region_s.clone(), role: role_s.clone(), from: index as i32, to: index as i32 - 1 }) };
            let down = if index + 1 >= fallbacks.len() { None } else { Some(Message::FontFallbackMove { region: region_s.clone(), role: role_s.clone(), from: index as i32, to: index as i32 + 1 }) };
            let row_el = row![
                common::t("⋮⋮", small, common::muted(style)),
                name_row,
                Space::new(Length::Fill, Length::Shrink),
                common::text_button(style, "↑", small, up),
                common::text_button(style, "↓", small, down),
                common::text_button(style, "×", small, Some(Message::FontFallbackRemove { region: region_s.clone(), role: role_s.clone(), index: index as i32 })),
            ].spacing(2).align_y(Alignment::Center).width(Length::Fill);
            group = group.push(container(row_el).width(Length::Fill).padding([4, 6]).style(common::surface_style(style)));
        }
        group = group.push(common::text_button(
            style,
            state.i18n.pick("+ Add fallback font", "+ 添加备用字体"),
            small,
            Some(Message::FontPickerOpen { region: region.to_string(), role: role.to_string(), kind: "fallback".into() }),
        ));
        col = col.push(container(group).width(Length::Fill).padding(8).style(common::surface_style(style)));
    }

    // Typography
    col = col.push(common::label(state.i18n.pick("Size · weight · letter spacing", "字号 · 字重 · 字距"), heading_px, common::primary(style), style.panel_title_font.clone()));
    for role in ["title", "body"] {
        let role_label = if role == "title" { state.i18n.pick("Title", "标题") } else { state.i18n.pick("Body", "正文") };
        let mut card = Column::new().spacing(4).width(Length::Fill);
        card = card.push(common::label(role_label, body_px, common::primary(style), style.panel_body_font.clone()));
        let size_key = format!("{region}.{role}.size");
        let size_val = font_field_display(state, region, role, "size");
        let reg1 = region.to_string();
        let role1 = role.to_string();
        let s1 = reg1.clone();
        let r1 = role1.clone();
        let size_input = text_input("10–64", &size_val)
            .on_input(move |v| Message::ConfigDraft { section: "__font__".into(), key: format!("{s1}.{r1}.size"), value: v })
            .on_submit(Message::FontSave { region: reg1.clone(), role: role1.clone(), field: "size".into(), value: size_val.clone() })
            .padding([4, 8]).size(small).font(style.panel_body_font.clone()).style(common::text_input_style(style)).width(Length::Fixed(72.0));
        let s2 = region.to_string();
        let r2 = role.to_string();
        let size_row = row![
            common::t(state.i18n.pick("Font size", "字号"), small, common::secondary(style)),
            size_input,
            common::t("px", small, common::muted(style)),
            common::text_button(style, state.i18n.pick("Save", "保存"), small, Some(Message::FontSave { region: s2, role: r2, field: "size".into(), value: size_val.clone() })),
        ].spacing(4).align_y(Alignment::Center);
        card = card.push(size_row);
        if let Some(err) = state.font_inline_error(region, role, "size") {
            card = card.push(common::label(err.to_string(), small, common::DANGER, style.panel_body_font.clone()));
        }
        let _ = size_key;
        let weight_val = style.region_settings(region).font_weight(role_of(role));
        let weight_items: Vec<String> = notihub_core::font::VALID_WEIGHTS.iter().map(|w| w.to_string()).collect();
        let reg_w = region.to_string();
        let role_w = role.to_string();
        let weight_list = pick_list(weight_items, Some(weight_val.to_string()), move |chosen: String| {
            Message::FontSave { region: reg_w.clone(), role: role_w.clone(), field: "weight".into(), value: chosen }
        }).padding([4, 8]).text_size(small).width(Length::Fixed(96.0)).style(common::pick_list_style(style)).menu_style(common::pick_menu_style(style));
        card = card.push(row![
            common::t(state.i18n.pick("Weight", "字重"), small, common::secondary(style)),
            weight_list,
        ].spacing(4).align_y(Alignment::Center));
        let spacing_val = font_field_display(state, region, role, "spacing");
        let reg3 = region.to_string();
        let role3 = role.to_string();
        let s3 = reg3.clone();
        let r3 = role3.clone();
        let spacing_input = text_input("-0.5–2.0", &spacing_val)
            .on_input(move |v| Message::ConfigDraft { section: "__font__".into(), key: format!("{s3}.{r3}.spacing"), value: v })
            .on_submit(Message::FontSave { region: reg3.clone(), role: role3.clone(), field: "spacing".into(), value: spacing_val.clone() })
            .padding([4, 8]).size(small).font(style.panel_body_font.clone()).style(common::text_input_style(style)).width(Length::Fixed(72.0));
        card = card.push(row![
            common::t(state.i18n.pick("Letter spacing", "字距"), small, common::secondary(style)),
            spacing_input,
            common::t("em", small, common::muted(style)),
            common::text_button(style, state.i18n.pick("Save", "保存"), small, Some(Message::FontSave { region: region.to_string(), role: role.to_string(), field: "spacing".into(), value: spacing_val.clone() })),
        ].spacing(4).align_y(Alignment::Center));
        if let Some(err) = state.font_inline_error(region, role, "spacing") {
            card = card.push(common::label(err.to_string(), small, common::DANGER, style.panel_body_font.clone()));
        }
        col = col.push(container(card).width(Length::Fill).padding(8).style(common::surface_style(style)));
    }

    // Live preview
    let (t_font, b_font, t_px, b_px) = if region == "popup" {
        (style.popup_title_font.clone(), style.popup_body_font.clone(), style.popup_title_px, style.popup_body_px)
    } else {
        (style.panel_title_font.clone(), style.panel_body_font.clone(), style.panel_title_px, style.panel_body_px)
    };
    let mut preview = Column::new().spacing(4).width(Length::Fill);
    preview = preview.push(row![
        common::t(state.i18n.pick("Live preview", "实时预览"), small, common::secondary(style)),
        Space::new(Length::Fill, Length::Shrink),
        badge_chip(state, region_label, common::accent(style)),
    ].spacing(4).align_y(Alignment::Center).width(Length::Fill));
    preview = preview.push(common::label(state.i18n.pick("Notification Title", "通知标题"), t_px, common::primary(style), t_font));
    preview = preview.push(common::label(state.i18n.pick("System update complete. Click to view details.", "系统更新已完成，点击查看详情。"), b_px, common::secondary(style), b_font));
    preview = preview.push(common::label("The quick brown fox jumps over the lazy dog.", b_px, common::secondary(style), style.panel_body_font.clone()));
    col = col.push(container(preview).width(Length::Fill).padding(8).style(common::card_style(style, 1.0)));

    if state.local.font_picker.is_some() {
        col = col.push(font_picker(state));
    }
    col.into()
}

fn font_picker<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let Some(picker) = state.local.font_picker.as_ref() else { return ContainerDummy::empty().into(); };
    let region = picker.region.as_str();
    let role = picker.role.as_str();
    let region_label = if region == "popup" { state.i18n.pick("Popup region", "弹窗区域") } else { state.i18n.pick("Panel region", "面板区域") };
    let role_label = if role == "body" { state.i18n.pick("Body", "正文") } else { state.i18n.pick("Title", "标题") };
    let heading = if picker.kind == "main" {
        state.i18n.pick("Choose main font", "选择主字体")
    } else if role == "body" && !state.font_shared(region) {
        state.i18n.pick("Add fallback font (body)", "添加备用字体（正文）")
    } else {
        state.i18n.pick("Add fallback font", "添加备用字体")
    };
    let mut col = Column::new().spacing(6).width(Length::Fill);
    col = col.push(row![
        {
            let mut b = Column::new().spacing(1);
            b = b.push(common::t(state.i18n.pick("FONT PICKER", "字体选择"), (small - 1.0).max(8.0), common::accent(style)));
            b = b.push(common::label(heading, body_px, common::primary(style), style.panel_title_font.clone()));
            b = b.push(common::t(format!("{region_label} · {role_label}"), small, common::muted(style)));
            let b_el: Element<'a, Message> = b.into();
            b_el
        },
        Space::new(Length::Fill, Length::Shrink),
        common::icon_button(style, "close", small + 8.0, Some(Message::FontPickerClose)),
    ].spacing(4).align_y(Alignment::Center).width(Length::Fill));
    let search = picker.search.clone();
    col = col.push(text_input(&state.i18n.pick("Search fonts", "搜索字体"), &search)
        .on_input(Message::FontPickerSearch)
        .padding([5, 8]).size(small).font(style.panel_body_font.clone()).style(common::text_input_style(style)).width(Length::Fill));
    let main = state.font_main(region, role);
    let fallbacks = state.font_fallbacks(region, role);
    let mut candidates: Vec<String> = vec![String::new()];
    for f in &style.installed_fonts {
        if !candidates.contains(f) { candidates.push(f.clone()); }
    }
    if !main.trim().is_empty() && !candidates.contains(&main) { candidates.push(main.clone()); }
    for f in &fallbacks {
        if !candidates.contains(f) { candidates.push(f.clone()); }
    }
    let needle = picker.search.trim().to_lowercase();
    let filtered: Vec<String> = candidates.into_iter().filter(|f| {
        if f.is_empty() { return needle.is_empty() || "system default".contains(&needle) || "系统默认".contains(&needle); }
        needle.is_empty() || f.to_lowercase().contains(&needle)
    }).collect();
    if filtered.iter().all(|f| f.is_empty()) {
        col = col.push(common::t(state.i18n.pick("No matching fonts found", "没有找到匹配的字体"), small, common::secondary(style)));
        col = col.push(common::t(state.i18n.pick("Try a different keyword.", "换一个关键词试试。"), small, common::muted(style)));
    }
    for family in filtered {
        let is_system = family.is_empty();
        let available = is_system || style.font_available(&family);
        let is_main = family == main;
        let is_fallback = fallbacks.iter().any(|f| *f == family);
        let selected = if picker.kind == "main" { is_main } else { is_fallback };
        let (enabled, tail) = if picker.kind == "main" {
            if is_main { (false, state.i18n.pick("Current", "当前")) }
            else if !available { (false, state.i18n.pick("Unavailable", "不可用")) }
            else { (true, String::new()) }
        } else if is_system {
            (false, state.i18n.pick("System default", "系统默认"))
        } else if is_main {
            (false, state.i18n.pick("Main font", "主字体"))
        } else if is_fallback {
            (false, state.i18n.pick("Added", "已添加"))
        } else if !available {
            (false, state.i18n.pick("Unavailable", "不可用"))
        } else {
            (true, String::new())
        };
        let display = if is_system { state.i18n.pick("System default", "系统默认") } else { family.clone() };
        let mut name_row = Row::new().spacing(4).align_y(Alignment::Center);
        name_row = name_row.push(common::label(display, small, if enabled { common::primary(style) } else { common::muted(style) }, style.panel_body_font.clone()));
        if !is_system && !available {
            name_row = name_row.push(badge_chip(state, state.i18n.pick("Not installed", "不可用"), common::WARNING));
        }
        let desc = if !is_system && !available {
            state.i18n.pick("Saved in configuration but not installed; skipped during fallback.", "配置中已保存但已卸载；回退时跳过。")
        } else if is_system {
            state.i18n.pick("No custom family; falls back to the system sans-serif.", "不指定自定义字体；回退到系统无衬线字体。")
        } else {
            state.i18n.pick("Installed on this machine.", "本机已安装。")
        };
        let mut copy = Column::new().spacing(1);
        copy = copy.push(name_row);
        copy = copy.push(common::t(desc, (small - 1.0).max(8.0), common::muted(style)));
        let fam_for_msg = family.clone();
        let row_el = row![
            common::t(if selected { "✓" } else { " " }, small, common::accent(style)),
            copy,
            Space::new(Length::Fill, Length::Shrink),
            common::t(tail, small, common::muted(style)),
        ].spacing(6).align_y(Alignment::Center).width(Length::Fill);
        let btn = button(row_el).on_press_maybe(if enabled { Some(Message::FontPick(fam_for_msg)) } else { None })
            .width(Length::Fill).padding([5, 6]).style(surface_button_style(style));
        col = col.push(btn);
    }
    col = col.push(common::t(
        state.i18n.pick(
            "The list shows only fonts installed on this machine; families saved in the configuration but uninstalled are kept and marked unavailable, skipped during fallback.",
            "列表仅显示本机已安装字体；配置中已保存但已卸载的字体会保留并标注「不可用」，在回退时跳过。",
        ),
        (small - 1.0).max(8.0),
        common::muted(style),
    ));
    container(col).width(Length::Fill).padding(8).style(common::card_style(style, 1.0)).into()
}

struct ContainerDummy;
impl ContainerDummy { fn empty<'a>() -> iced::widget::Space { Space::new(Length::Shrink, Length::Shrink) } }

fn apps_pane<'a>(state: &'a AppState) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let heading_px = (body_px + 1.0).max(style.panel_title_px * 0.75);
    let mut col = Column::new().spacing(8).width(Length::Fill);
    let detail_id = state.local.app_detail.clone();
    let entries: &[crate::backend::AppEntryInfo] = state.local.apps.as_deref().unwrap_or(&[]);
    if let Some(id) = detail_id {
        if let Some(entry) = entries.iter().find(|e| e.id == id) {
            return app_detail(state, entry);
        }
    }
    col = col.push(row![
        {
            let mut h = Column::new().spacing(2);
            h = h.push(common::label(state.i18n.pick("Application management", "应用管理"), heading_px, common::primary(style), style.panel_title_font.clone()));
            h = h.push(common::t(
                state.i18n.pick(
                    "Applications are listed first, then system services. Select an entry to override enable, ignore, collapse, timeout and snooze settings for that application.",
                    "先列出应用，再列出系统服务。选择条目后可为该应用覆盖启用、忽略、折叠、超时与稍后提醒设置。",
                ),
                small,
                common::secondary(style),
            ));
            let h_el: Element<'a, Message> = h.into();
            h_el
        },
        Space::new(Length::Fill, Length::Shrink),
        common::text_button(
            style,
            if state.local.apps_refreshing { state.i18n.pick("Refreshing…", "刷新中…") } else { state.i18n.pick("Refresh", "刷新") },
            small,
            if state.local.apps_refreshing { None } else { Some(Message::AppsRefresh) },
        ),
    ].spacing(4).align_y(Alignment::Start).width(Length::Fill));
    if state.local.apps_refreshing {
        if let Some(status) = state.local.apps_status.as_ref() {
            col = col.push(common::t(status.clone(), small, common::muted(style)));
        }
    }
    if state.local.apps.is_none() && !state.local.apps_refreshing {
        col = col.push(common::t(state.i18n.pick("Loading application list…", "正在加载应用列表…"), small, common::muted(style)));
    }
    let apps: Vec<&crate::backend::AppEntryInfo> = entries.iter().filter(|e| e.kind == "app").collect();
    let services: Vec<&crate::backend::AppEntryInfo> = entries.iter().filter(|e| e.kind != "app").collect();
    if entries.is_empty() && !state.local.apps_refreshing && state.local.apps.is_some() {
        col = col.push(common::t(state.i18n.pick("No applications found.", "未找到应用。"), small, common::secondary(style)));
    }
    if !apps.is_empty() {
        col = col.push(common::label(state.i18n.pick("Applications", "应用"), body_px, common::primary(style), style.panel_title_font.clone()));
        for entry in apps { col = col.push(app_list_row(state, entry)); }
    }
    if !services.is_empty() {
        col = col.push(common::label(state.i18n.pick("System services", "系统服务"), body_px, common::primary(style), style.panel_title_font.clone()));
        for entry in services { col = col.push(app_list_row(state, entry)); }
    }
    col = col.push(common::t(
        state.i18n.pick(
            "Each application maps to a [Rule app-<id>] rule group; only explicit overrides are saved, everything else inherits the global defaults live.",
            "每个应用对应 [Rule app-<id>] 规则组；仅保存显式覆盖值，其余实时继承全局默认。",
        ),
        small,
        common::muted(style),
    ));
    let _ = small;
    col.into()
}

fn app_list_row<'a>(state: &'a AppState, entry: &crate::backend::AppEntryInfo) -> Element<'a, Message> {
    let style = &state.style;
    let small = (style.panel_body_px - 2.0).max(9.0);
    let app = entry.id.clone();
    let ignored = state.app_setting_bool(&app, "Ignored");
    let enabled = state.app_setting_bool(&app, "Enabled");
    let collapsed = state.app_setting_bool(&app, "AlwaysCollapsed");
    let mut flags: Vec<String> = Vec::new();
    if ignored { flags.push(state.i18n.pick("Ignored", "已忽略")); }
    else if !enabled { flags.push(state.i18n.pick("Muted", "已静音")); }
    if collapsed { flags.push(state.i18n.pick("Always collapsed", "始终折叠")); }
    let flags_text = flags.join(" · ");
    let count = state.app_record_count(&app);
    let records = state.i18n.pick(&format!("{count} records"), &format!("{count} 条记录"));
    let mut copy = Column::new().spacing(1).width(Length::Fill);
    copy = copy.push(common::label(entry.name.clone(), style.panel_body_px, common::primary(style), style.panel_body_font.clone()));
    if !entry.detail.trim().is_empty() {
        copy = copy.push(common::t(entry.detail.clone(), small, common::muted(style)));
    }
    let mut meta = Row::new().spacing(6).align_y(Alignment::Center);
    if !flags_text.is_empty() {
        meta = meta.push(badge_chip(state, flags_text, common::WARNING));
    }
    meta = meta.push(common::t(records, small, common::muted(style)));
    copy = copy.push(meta);
    let row_el = row![
        icons::app_icon(&entry.icon_source, &entry.icon, small + 8.0, common::secondary(style)),
        copy,
        common::t("›", style.panel_body_px, common::muted(style)),
    ].spacing(6).align_y(Alignment::Center).width(Length::Fill);
    button(row_el).on_press(Message::AppDetail(Some(entry.id.clone())))
        .width(Length::Fill).padding(8).style(surface_button_style(style)).into()
}

fn app_detail<'a>(state: &'a AppState, entry: &'a crate::backend::AppEntryInfo) -> Element<'a, Message> {
    let style = &state.style;
    let body_px = style.panel_body_px;
    let small = (body_px - 2.0).max(9.0);
    let heading_px = (body_px + 1.0).max(style.panel_title_px * 0.75);
    let app = entry.id.clone();
    let ignored = state.app_setting_bool(&app, "Ignored");
    let enabled = state.app_setting_bool(&app, "Enabled");
    let kind_label = if entry.kind == "app" { state.i18n.pick("Application", "应用") } else { state.i18n.pick("System service", "系统服务") };
    let state_label = if ignored { state.i18n.pick("Ignored", "已忽略") } else if enabled { state.i18n.pick("Enabled", "已启用") } else { state.i18n.pick("Muted", "已静音") };
    let mut col = Column::new().spacing(8).width(Length::Fill);
    col = col.push(common::text_button(style, state.i18n.pick("← Back to list", "← 返回列表"), small, Some(Message::AppDetail(None))));
    let mut head_copy = Column::new().spacing(2).width(Length::Fill);
    head_copy = head_copy.push(row![
        common::label(entry.name.clone(), body_px, common::primary(style), style.panel_title_font.clone()),
        badge_chip(state, format!("{kind_label} · {state_label}"), common::accent(style)),
    ].spacing(6).align_y(Alignment::Center));
    head_copy = head_copy.push(common::t(entry.id.clone(), small, common::muted(style)));
    if !entry.detail.trim().is_empty() {
        head_copy = head_copy.push(common::t(entry.detail.clone(), small, common::secondary(style)));
    }
    let head = row![
        icons::app_icon(&entry.icon_source, &entry.icon, small + 14.0, common::secondary(style)),
        head_copy,
    ].spacing(8).align_y(Alignment::Center).width(Length::Fill);
    col = col.push(container(head).width(Length::Fill).padding(8).style(common::surface_style(style)));
    col = col.push(common::label(state.i18n.pick("Per-application settings", "按应用设置"), heading_px, common::primary(style), style.panel_title_font.clone()));
    col = col.push(common::t(
        state.i18n.pick(
            &format!("Override global notification behaviour for {}; unmodified values inherit the global defaults live.", entry.name),
            &format!("为 {} 单独覆盖全局通知行为；未修改的数值实时继承全局默认。", entry.name),
        ),
        small,
        common::secondary(style),
    ));
    for spec in &APP_FIELDS {
        let disabled = spec.key == "Enabled" && ignored;
        let mut copy = Column::new().spacing(2).width(Length::Fill);
        let mut title_row = Row::new().spacing(4).align_y(Alignment::Center);
        title_row = title_row.push(common::label(state.i18n.pick(spec.title_en, spec.title_zh), body_px, if disabled { common::muted(style) } else { common::primary(style) }, style.panel_body_font.clone()));
        title_row = title_row.push(common::t(state.i18n.pick(spec.title_zh, spec.title_en), small, common::muted(style)));
        copy = copy.push(title_row);
        let desc = if disabled {
            state.i18n.pick("Held off while this app is ignored", "已忽略此应用")
        } else {
            state.i18n.pick(spec.desc_en, spec.desc_zh)
        };
        copy = copy.push(common::t(desc, small, common::secondary(style)));
        if let Some(err) = state.app_inline_error(&app, spec.key) {
            copy = copy.push(common::label(err.to_string(), small, common::DANGER, style.panel_body_font.clone()));
        }
        let draft_key = format!("{}.{}", app, spec.key);
        let value = state.draft_or("__app__", &draft_key);
        let control: Element<'a, Message> = match spec.kind {
            AppKind::Bool => {
                let on = !disabled && style::parse_bool(&value, false);
                let app_c = app.clone();
                let key_c = spec.key.to_string();
                let handler = if disabled { None } else { Some(move |v: bool| Message::AppEdit { app: app_c.clone(), field: key_c.clone(), value: if v { "true" } else { "false" }.into() }) };
                toggler(on).on_toggle_maybe(handler).style(common::toggler_style(style, on)).into()
            }
            AppKind::Number => {
                let max = if spec.key == "SnoozeMinutes" { 1440 } else { 600000 };
                let global = state.effective_value("Notifications", spec.key);
                let placeholder = state.i18n.pick(&format!("Global {global}"), &format!("全局 {global}"));
                let app_in = app.clone();
                let key_in = spec.key.to_string();
                let input = text_input(&placeholder, &value)
                    .on_input(move |v| Message::ConfigDraft { section: "__app__".into(), key: format!("{}.{}", app_in, key_in), value: v })
                    .on_submit(Message::AppEdit { app: app.clone(), field: spec.key.into(), value: value.clone() })
                    .padding([4, 8]).size(small).font(style.panel_body_font.clone()).style(common::text_input_style(style)).width(Length::Fixed(110.0));
                let _ = max;
                row![
                    input,
                    common::text_button(style, state.i18n.pick("Save", "保存"), small, Some(Message::AppEdit { app: app.clone(), field: spec.key.into(), value: value.clone() })),
                ].spacing(4).align_y(Alignment::Center).into()
            }
        };
        col = col.push(container(row![copy, control].spacing(8).align_y(Alignment::Center).width(Length::Fill))
            .width(Length::Fill).padding(8).style(common::surface_style(style)));
    }
    let ignored_val = state.app_setting_bool(&app, "Ignored");
    let enabled_val = state.app_setting_bool(&app, "Enabled");
    let never = state.app_setting_value(&app, "Timeout") == "0";
    col = col.push(common::t(format!("[Rule app-{}]", entry.id), small, common::muted(style)));
    col = col.push(common::t(format!("IGNORED={ignored_val} · ENABLED={enabled_val} · NEVER_EXPIRE={never}"), small, common::muted(style)));
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_alias_matches_canonical_choice() {
        let choices = ["system", "en", "zh_CN"];
        for alias in ["zh-CN", "zh_cn", "ZH_cn", " zh-cn "] {
            assert_eq!(canonical_language_value(alias), "zh_CN");
            assert_eq!(
                matching_choice_index("Language", &choices, alias),
                Some(2),
                "alias {alias:?} must select zh_CN, not fall back to system"
            );
            assert_eq!(
                matching_choice_index("Language", &choices, "zh_CN"),
                Some(2)
            );
        }
        assert_eq!(matching_choice_index("Language", &choices, "EN"), Some(1));
        assert_eq!(matching_choice_index("Language", &choices, "system"), Some(0));
        assert_eq!(matching_choice_index("Language", &choices, "unknown"), None);
    }
}
