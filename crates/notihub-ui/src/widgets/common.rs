// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared styling helpers, small composite widgets and pure layout math used
//! by the popup, centre, configuration and OSD views.

use crate::icons;
use crate::model::{UiNotification, UISnapshot};
use crate::style::{self, UiStyle};
use iced::widget::{button, container, progress_bar, svg, text};
use iced::{Background, Border, Color, Element, Length, Shadow, Vector};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity};

pub const DANGER: Color = Color::from_rgb(0.91, 0.30, 0.24);
pub const SUCCESS: Color = Color::from_rgb(0.18, 0.80, 0.44);
pub const WARNING: Color = Color::from_rgb(0.95, 0.77, 0.06);

/// Compatibility shim around `iced::widget::Space`: iced 0.14's `Space::new`
/// takes no arguments, while the views were written against the older
/// `Space::new(width, height)` shape.
pub struct Space;

impl Space {
    pub fn new(width: impl Into<Length>, height: impl Into<Length>) -> iced::widget::Space {
        iced::widget::Space::new().width(width).height(height)
    }
}

pub fn radius(v: f32) -> iced::border::Radius {
    iced::border::Radius::from(v.max(0.0))
}

pub fn card_bg(style: &UiStyle, alpha: f32) -> Color {
    style::iced_alpha(style.tokens.card_background, alpha)
}

pub fn panel_bg(style: &UiStyle, alpha: f32) -> Color {
    style::iced_alpha(style.tokens.panel_background, alpha)
}

pub fn card_style(style: &UiStyle, alpha: f32) -> impl Fn(&iced::Theme) -> container::Style + '_ {
    let t = &style.tokens;
    let s = container::Style {
        text_color: Some(style::iced(t.text_primary)),
        background: Some(Background::Color(style::iced_alpha(t.card_background, alpha))),
        border: Border {
            color: style::iced_alpha(t.edge_outer, alpha),
            width: t.edge_width.max(1) as f32,
            radius: radius(t.radius_card as f32),
        },
        shadow: Shadow {
            color: style::iced_alpha(t.shadow_color, alpha * t.shadow_opacity as f32),
            offset: Vector::new(0.0, t.shadow_offset_y as f32),
            blur_radius: t.shadow_blur as f32,
        },
        snap: false,
    };
    move |_| s.clone()
}

pub fn panel_style(style: &UiStyle, alpha: f32) -> impl Fn(&iced::Theme) -> container::Style + '_ {
    let t = &style.tokens;
    let s = container::Style {
        text_color: Some(style::iced(t.text_primary)),
        background: Some(Background::Color(style::iced_alpha(t.panel_background, alpha))),
        border: Border {
            color: style::iced_alpha(t.edge_outer, alpha),
            width: t.edge_width.max(1) as f32,
            radius: radius(t.radius_panel as f32),
        },
        shadow: Shadow {
            color: style::iced_alpha(t.shadow_color, alpha * t.shadow_opacity as f32),
            offset: Vector::new(0.0, t.shadow_offset_y as f32),
            blur_radius: t.shadow_blur as f32,
        },
        snap: false,
    };
    move |_| s.clone()
}

/// Plain rounded surface used for cards inside the centre (media widget,
/// level widgets, config rows).
pub fn surface_style(style: &UiStyle) -> impl Fn(&iced::Theme) -> container::Style + '_ {
    let t = &style.tokens;
    let s = container::Style {
        text_color: Some(style::iced(t.text_primary)),
        background: Some(Background::Color(style::iced(t.entry_background))),
        border: Border {
            color: style::iced(t.entry_edge),
            width: 1.0,
            radius: radius(t.radius_card as f32),
        },
        ..container::Style::default()
    };
    move |_| s.clone()
}

pub fn t<'a, M: 'a>(s: impl Into<String>, size: f32, color: Color) -> Element<'a, M> {
    text(s.into()).size(size).color(color).into()
}

pub fn label<'a, M: 'a>(s: impl Into<String>, size: f32, color: Color, font: iced::Font) -> Element<'a, M> {
    text(s.into()).size(size).color(color).font(font).into()
}

pub fn muted(style: &UiStyle) -> Color {
    style::iced(style.tokens.text_muted)
}

pub fn primary(style: &UiStyle) -> Color {
    style::iced(style.tokens.text_primary)
}

pub fn secondary(style: &UiStyle) -> Color {
    style::iced(style.tokens.text_secondary)
}

pub fn accent(style: &UiStyle) -> Color {
    style::iced(style.tokens.accent)
}

pub fn icon_button_style(style: &UiStyle, radius_px: f32) -> impl Fn(&iced::Theme, button::Status) -> button::Style + '_ {
    let t = &style.tokens;
    let idle = style::iced(t.control_fill);
    let hover = style::iced(t.control_fill_hover);
    let pressed = style::iced(t.control_fill_active);
    let edge = style::iced(t.control_edge);
    let fg = style::iced(t.text_primary);
    let muted_c = style::iced(t.text_muted);
    move |_, status| {
        let (bg, fg_c) = match status {
            button::Status::Active => (idle, fg),
            button::Status::Hovered => (hover, fg),
            button::Status::Pressed => (pressed, fg),
            button::Status::Disabled => (idle, muted_c),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg_c,
            border: Border { color: edge, width: 1.0, radius: radius(radius_px) },
            ..button::Style::default()
        }
    }
}

pub fn flat_button_style(style: &UiStyle) -> impl Fn(&iced::Theme, button::Status) -> button::Style + '_ {
    let t = &style.tokens;
    let hover = style::iced(t.control_fill_hover);
    let pressed = style::iced(t.control_fill_active);
    let fg = style::iced(t.text_primary);
    let muted_c = style::iced(t.text_muted);
    let accent_c = style::iced(t.accent);
    move |_, status| match status {
        button::Status::Active => button::Style {
            background: None,
            text_color: fg,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius(t.radius_button as f32) },
            ..button::Style::default()
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(hover)),
            text_color: accent_c,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius(t.radius_button as f32) },
            ..button::Style::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(pressed)),
            text_color: accent_c,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius(t.radius_button as f32) },
            ..button::Style::default()
        },
        button::Status::Disabled => button::Style {
            background: None,
            text_color: muted_c,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius(t.radius_button as f32) },
            ..button::Style::default()
        },
    }
}

/// Round icon button with a bundled icon. Without a message it is rendered
/// disabled (used for disabled media/backlight controls).
pub fn icon_button<'a, M: Clone + 'a>(
    style: &'a UiStyle,
    name: &str,
    size: f32,
    on_press: Option<M>,
) -> Element<'a, M> {
    let t = &style.tokens;
    let color = style::iced(t.text_primary);
    let disabled_color = style::iced(t.text_muted);
    let (handler, c) = match on_press {
        Some(msg) => (Some(msg), color),
        None => (None, disabled_color),
    };
    let content: Element<'a, M> = svg(svg::Handle::from_memory(icons::bytes(name).unwrap_or(icons::DND)))
        .width(size * 0.62)
        .height(size * 0.62)
        .style(move |_, _| svg::Style { color: Some(c) })
        .into();
    button(content)
        .on_press_maybe(handler)
        .padding(0)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(icon_button_style(style, size / 2.0))
        .into()
}

/// Text button in the flat style used across the centre and configuration.
pub fn text_button<'a, M: Clone + 'a>(
    style: &'a UiStyle,
    label_text: impl Into<String>,
    size: f32,
    on_press: Option<M>,
) -> Element<'a, M> {
    let content: Element<'a, M> = t(label_text, size, primary(style));
    button(content)
        .on_press_maybe(on_press)
        .padding([4, 8])
        .style(flat_button_style(style))
        .into()
}

/// Small primary action button (Send / Save / Show all).
pub fn action_button<'a, M: Clone + 'a>(
    style: &'a UiStyle,
    label_text: impl Into<String>,
    size: f32,
    on_press: Option<M>,
) -> Element<'a, M> {
    let tokens = &style.tokens;
    let accent_c = style::iced(tokens.accent);
    let fg = style::iced(tokens.accent_on);
    let bg = style::iced(tokens.control_fill);
    let hover = style::iced(tokens.control_fill_hover);
    let pressed = style::iced(tokens.control_fill_active);
    let edge = style::iced(tokens.control_edge);
    let content: Element<'a, M> = t(label_text, size, primary(style));
    button(content)
        .on_press_maybe(on_press)
        .padding([4, 10])
        .style(move |_, status| {
            let (b, f) = match status {
                button::Status::Active => (bg, primary_color(fg, accent_c)),
                button::Status::Hovered => (hover, fg),
                button::Status::Pressed => (pressed, fg),
                button::Status::Disabled => (bg, style_muted(edge)),
            };
            button::Style {
                background: Some(Background::Color(b)),
                text_color: f,
                border: Border { color: edge, width: 1.0, radius: radius(tokens.radius_button as f32) },
                ..button::Style::default()
            }
        })
        .into()
}

/// Text input styled with the theme's entry tokens. Used for inline replies,
/// the history search box and configuration text fields.
pub fn text_input_style(style: &UiStyle) -> impl Fn(&iced::Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style + '_ {
    let t = &style.tokens;
    let bg = style::iced(t.entry_background);
    let edge = style::iced(t.entry_edge);
    let focus = style::iced(t.focus_color);
    let value = style::iced(t.text_primary);
    let placeholder = style::iced(t.text_muted);
    let radius_px = t.radius_button.max(4) as f32;
    move |_, status| {
        let border_color = match status {
            iced::widget::text_input::Status::Focused { .. } => focus,
            _ => edge,
        };
        iced::widget::text_input::Style {
            background: Background::Color(bg),
            border: Border { color: border_color, width: 1.0, radius: radius(radius_px) },
            icon: value,
            placeholder,
            value,
            selection: style::iced_alpha(t.accent, 0.4),
        }
    }
}

/// Pick-list (dropdown) style for enum configuration fields and theme choices.
pub fn pick_list_style(style: &UiStyle) -> impl Fn(&iced::Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style + '_ {
    let t = &style.tokens;
    let bg = style::iced(t.entry_background);
    let edge = style::iced(t.entry_edge);
    let value = style::iced(t.text_primary);
    let placeholder = style::iced(t.text_muted);
    let handle = style::iced(t.text_secondary);
    let radius_px = t.radius_button.max(4) as f32;
    move |_, status| {
        let (background, border_color) = match status {
            iced::widget::pick_list::Status::Hovered => (style::iced(t.entry_background_hover), style::iced(t.focus_color)),
            iced::widget::pick_list::Status::Opened { .. } => (style::iced(t.entry_background_hover), style::iced(t.focus_color)),
            _ => (bg, edge),
        };
        iced::widget::pick_list::Style {
            text_color: value,
            placeholder_color: placeholder,
            handle_color: handle,
            background: Background::Color(background),
            border: Border { color: border_color, width: 1.0, radius: radius(radius_px) },
        }
    }
}

/// Menu style used by pick lists' open dropdown.
pub fn pick_menu_style(style: &UiStyle) -> impl Fn(&iced::Theme) -> iced::overlay::menu::Style + '_ {
    let t = &style.tokens;
    let bg = style::iced(t.panel_background);
    let edge = style::iced(t.entry_edge);
    let text_c = style::iced(t.text_primary);
    let hover = style::iced(t.control_fill_hover);
    let radius_px = t.radius_card.max(4) as f32;
    let selected_text = style::iced(t.accent);
    move |_| iced::overlay::menu::Style {
        background: Background::Color(bg),
        border: Border { color: edge, width: 1.0, radius: radius(radius_px) },
        text_color: text_c,
        selected_background: Background::Color(hover),
        selected_text_color: selected_text,
        shadow: Shadow::default(),
    }
}

/// Toggler style reflecting the active state with the theme accent.
pub fn toggler_style(style: &UiStyle, on: bool) -> impl Fn(&iced::Theme, iced::widget::toggler::Status) -> iced::widget::toggler::Style + '_ {
    let t = &style.tokens;
    let accent = style::iced(t.accent);
    let accent_on = style::iced(t.accent_on);
    let off = style::iced(t.toggle_off);
    let thumb = style::iced(t.toggle_thumb);
    let knob = style::iced(t.toggle_knob);
    let edge = style::iced(t.control_edge);
    move |_, _| iced::widget::toggler::Style {
        background: Background::Color(if on { accent } else { off }),
        background_border_width: 1.0,
        background_border_color: edge,
        foreground: Background::Color(if on { accent_on } else { thumb }),
        foreground_border_width: 0.0,
        foreground_border_color: knob,
        text_color: Some(style::iced(t.text_primary)),
        border_radius: Some(radius(if t.radius_pill { 999.0 } else { t.radius_button.max(4) as f32 })),
        padding_ratio: 0.14,
    }
}

fn primary_color(a: Color, b: Color) -> Color {
    // Keep the accent-on colour readable on active fills, falling back to the
    // regular primary text when the theme has no accent-on token.
    if a.a > 0.0 && a != Color::BLACK { a } else { b }
}

fn style_muted(c: Color) -> Color {
    Color { a: c.a * 0.7, ..c }
}

pub fn bar<'a, M: 'a>(value: i32, max: i32, girth: f32, color: Color, track: Color) -> Element<'a, M> {
    let max = max.max(1);
    let v = (value.clamp(0, max) as f32) / (max as f32);
    progress_bar(0.0..=1.0, v)
        .girth(Length::Fixed(girth))
        .length(Length::Fill)
        .style(move |_| progress_bar::Style {
            background: Background::Color(track),
            bar: Background::Color(color),
            border: Border { radius: radius(girth / 2.0), ..Border::default() },
        })
        .into()
}

pub fn divider<'a, M: 'a>(color: Color) -> Element<'a, M> {
    container(iced::widget::Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..container::Style::default()
        })
        .into()
}

pub fn hspace<'a, M: 'a>(w: f32) -> Element<'a, M> {
    iced::widget::Space::new().width(Length::Fixed(w)).height(Length::Shrink).into()
}

pub fn vspace<'a, M: 'a>(h: f32) -> Element<'a, M> {
    iced::widget::Space::new().width(Length::Shrink).height(Length::Fixed(h)).into()
}

// ---------------------------------------------------------------------------
// Popup card merging and window sizing (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PopupCard {
    pub primary: UiNotification,
    /// Notifications merged into this card (newest first), used by the chat
    /// stack layout to render individual messages.
    pub items: Vec<UiNotification>,
    pub ids: Vec<u32>,
    pub count: u32,
    pub closing: bool,
}

impl PopupCard {
    pub fn id(&self) -> u32 {
        self.primary.id
    }
}

/// Merge notifications belonging to the same application/group into one card.
/// The representative is the newest notification of the group. Returns the
/// visible cards (newest first, capped at the configured limit) and the number
/// of cards that did not fit.
pub fn popup_cards(notifications: &[UiNotification], limit: usize) -> (Vec<PopupCard>, usize) {
    let mut groups: Vec<PopupCard> = Vec::new();
    for n in notifications {
        let key = if !n.stack_tag.is_empty() {
            format!("tag:{}", n.stack_tag)
        } else if !n.group_key.is_empty() {
            format!("grp:{}", n.group_key)
        } else if !n.desktop_entry.is_empty() {
            format!("app:{}", n.desktop_entry)
        } else {
            format!("id:{}", n.id)
        };
        if let Some(card) = groups.iter_mut().find(|c| card_key(&c.primary) == key) {
            card.ids.push(n.id);
            card.items.push(n.clone());
            card.count = card.count.max(n.group_count).max(card.ids.len() as u32);
            if newer(n, &card.primary) {
                card.primary = n.clone();
            }
            card.closing = card.closing && n.closing;
        } else {
            groups.push(PopupCard {
                primary: n.clone(),
                items: vec![n.clone()],
                ids: vec![n.id],
                count: n.group_count.max(1),
                closing: n.closing,
            });
        }
    }
    groups.sort_by(|a, b| {
        (b.primary.received_ms, b.primary.id).cmp(&(a.primary.received_ms, a.primary.id))
    });
    for card in groups.iter_mut() {
        card.count = card.count.max(card.ids.len() as u32);
    }
    if limit == 0 {
        return (Vec::new(), groups.len());
    }
    let hidden = groups.len().saturating_sub(limit);
    groups.truncate(limit);
    (groups, hidden)
}

fn card_key(n: &UiNotification) -> String {
    if !n.stack_tag.is_empty() {
        format!("tag:{}", n.stack_tag)
    } else if !n.group_key.is_empty() {
        format!("grp:{}", n.group_key)
    } else if !n.desktop_entry.is_empty() {
        format!("app:{}", n.desktop_entry)
    } else {
        format!("id:{}", n.id)
    }
}

fn newer(a: &UiNotification, b: &UiNotification) -> bool {
    (a.received_ms, a.id) > (b.received_ms, b.id)
}

/// Clamp a body string to at most `max_lines` lines, appending an ellipsis when
/// content was dropped. An explicit line break counts as a line boundary.
pub fn truncate_lines(body: &str, max_lines: usize) -> String {
    if max_lines == 0 || body.is_empty() {
        return String::new();
    }
    let mut lines: Vec<&str> = body.split('\n').collect();
    let overflow = lines.len() > max_lines;
    lines.truncate(max_lines);
    let mut out = lines.join("\n");
    if overflow {
        out.push('…');
    }
    out
}

/// Estimate the content height of the popup window for the given cards. The
/// transparent shadow safe margin (`shadow.pad`) is added by [`popup_spec`].
pub fn estimate_popup_height(style: &UiStyle, cards: &[PopupCard], more_hint: bool) -> u32 {
    if cards.is_empty() {
        return 1;
    }
    let t = &style.tokens;
    let pad = t.spacing_padding.max(0) as f32;
    let gap = t.spacing_card_gap.max(0) as f32;
    let mut total = 0.0;
    for card in cards {
        let mut h = pad * 2.0 + 8.0;
        if style.header_visible() {
            h += 26.0_f32.max(t.size_icon as f32 * 0.75) + 6.0;
        }
        h += style.popup_title_px * 1.25 + 4.0;
        let body = truncate_lines(&card.primary.body, style.body_lines);
        let lines = (body.split('\n').count().max(1)) as f32;
        if !body.is_empty() {
            h += style.popup_body_px * 1.35 * lines;
        }
        if card.primary.has_image {
            h += 72.0;
        }
        if card.primary.progress_value >= 0 {
            h += 10.0;
        }
        if !card.primary.actions.is_empty() || card.primary.has_default_action {
            h += 38.0;
        }
        if card.primary.inline_reply {
            h += 38.0;
        }
        total += h;
    }
    total += gap * (cards.len().saturating_sub(1)) as f32;
    if more_hint {
        total += 22.0;
    }
    total.ceil().clamp(40.0, 1600.0) as u32
}

/// Estimate the OSD window dimensions.
pub fn estimate_osd_size(style: &UiStyle, osd: Option<&crate::model::UiOsd>) -> (u32, u32) {
    let Some(osd) = osd else { return (1, 1) };
    let t = &style.tokens;
    let pad = t.spacing_padding.max(0) as f32;
    let min_w = t.size_osd_min_width.max(240) as f32;
    let min_h = t.size_osd_min_height.max(48) as f32;
    let text_w = osd.text.chars().count() as f32 * (style.panel_body_px * 0.65).max(9.0);
    let mut w = min_w.max(text_w + (t.size_icon.max(32) as f32 * 1.6) + pad * 2.0);
    if osd.percent.is_some() || osd.max > 0 { w = w.max(min_w + 60.0); }
    let mut h = min_h.max(style.panel_body_px * 2.6);
    if osd.percent.is_some() || osd.max > 0 { h += 12.0; }
    (w.ceil().min(1600.0) as u32, h.ceil().min(400.0) as u32)
}

// ---------------------------------------------------------------------------
// Layer-shell window specs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceSpec {
    pub anchor: Anchor,
    pub size: (u32, u32),
    pub margin: (i32, i32, i32, i32),
    pub keyboard: KeyboardInteractivity,
    pub output: Option<String>,
}

pub fn popup_anchor(position: &str) -> Anchor {
    match position {
        "top-left" => Anchor::Top | Anchor::Left,
        "bottom-left" => Anchor::Bottom | Anchor::Left,
        "bottom-ce" | "bottom-centre" | "bottom-center" => Anchor::Bottom,
        "bottom-right" => Anchor::Bottom | Anchor::Right,
        "top-ce" | "top-centre" | "top-center" => Anchor::Top,
        _ => Anchor::Top | Anchor::Right,
    }
}

pub fn popup_spec(style: &UiStyle, height: u32, keyboard: KeyboardInteractivity, visible: bool) -> SurfaceSpec {
    let anchor = popup_anchor(&style.notify_position);
    let (top, right, bottom, left) = if !visible {
        (style.margin_y, style.margin_x, 0, 0)
    } else {
        match &style.notify_position[..] {
            "bottom-left" => (0, 0, style.margin_y, style.margin_x),
            "bottom-ce" | "bottom-centre" | "bottom-center" => (0, 0, style.margin_y, 0),
            "bottom-right" => (0, style.margin_x, style.margin_y, 0),
            "top-left" => (style.margin_y, 0, 0, style.margin_x),
            "top-ce" | "top-centre" | "top-center" => (style.margin_y, 0, 0, 0),
            _ => (style.margin_y, style.margin_x, 0, 0),
        }
    };
    // A hidden popup must be a 1x1 surface. A blank 1px-high strip the width of
    // the panel (e.g. 380x1) makes kwin stop releasing its wl_buffer, which
    // deadlocks softbuffer's blocking buffer_mut on the next frame.
    let size = if visible {
        let shadow_pad = style.tokens.shadow_pad.max(0) as u32;
        let margin = shadow_pad.saturating_mul(2);
        (
            style.notify_width.round().max(1.0) as u32 + margin,
            height.max(1) + margin,
        )
    } else {
        (1, 1)
    };
    SurfaceSpec {
        anchor,
        size,
        margin: (top, right, bottom, left),
        keyboard,
        output: style.popup_output.clone(),
    }
}

pub fn centre_spec(style: &UiStyle, open: bool) -> SurfaceSpec {
    let anchor = if style.centre_position == "left" {
        Anchor::Top | Anchor::Bottom | Anchor::Left
    } else {
        Anchor::Top | Anchor::Bottom | Anchor::Right
    };
    SurfaceSpec {
        anchor,
        // Closed centre collapses to a 1x1 surface for the same softbuffer /
        // compositor buffer-release reason as the hidden popup.
        size: if open {
            (style.notify_width.round().max(1.0) as u32, 0)
        } else {
            (1, 1)
        },
        margin: (0, 0, 0, 0),
        keyboard: if open { KeyboardInteractivity::OnDemand } else { KeyboardInteractivity::None },
        output: style.centre_output.clone(),
    }
}

pub fn osd_spec(style: &UiStyle, osd: Option<&crate::model::UiOsd>) -> SurfaceSpec {
    let (w, h) = estimate_osd_size(style, osd);
    let anchor = Anchor::Top;
    let margin = (style.tokens.spacing_osd_top_margin.max(0), 0, 0, 0);
    SurfaceSpec {
        anchor,
        size: (w, h),
        margin,
        keyboard: KeyboardInteractivity::None,
        output: style.osd_output.clone(),
    }
}

// ---------------------------------------------------------------------------
// Control-centre data helpers (pure)
// ---------------------------------------------------------------------------

/// Fallback parser for `[Button <name>]` groups in the configuration values,
/// used when the backend does not provide `ControlExtras.buttons`.
pub fn parse_config_buttons(snapshot: &UISnapshot) -> Vec<crate::model::ControlButton> {
    let mut buttons: Vec<(i32, crate::model::ControlButton)> = Vec::new();
    for (section_name, group) in &snapshot.config.values {
        let trimmed = section_name.trim();
        let Some(name) = trimmed.strip_prefix("Button ") else { continue };
        let name = name.trim();
        let get = |k: &str| group.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
        let icon = get("Icon");
        let label = get("Label");
        let command = get("Command");
        let action = get("Action");
        if (icon.is_empty() && label.is_empty()) || (command.is_empty() && action.is_empty()) {
            continue;
        }
        let tooltip = {
            let raw = get("Tooltip");
            if raw.is_empty() { name.to_string() } else { raw }
        };
        let order = group
            .get("Order")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(100);
        let span = group
            .get("Span")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(1)
            .clamp(1, 10) as u8;
        let toggle = matches!(
            action.as_str(),
            "toggle-dnd" | "toggle-wifi" | "toggle-bluetooth" | "toggle-power-saver"
        );
        let id = if action.is_empty() { name.to_string() } else { format!("{name}:{action}") };
        let active = get("Active").eq_ignore_ascii_case("true");
        buttons.push((
            order,
            crate::model::ControlButton {
                id,
                icon,
                label,
                tooltip,
                toggle,
                active,
                span,
                enabled: true,
            },
        ));
    }
    buttons.sort_by_key(|b| b.0);
    buttons.into_iter().map(|(_, b)| b).collect()
}

/// Resolve an app's rule values from `[Rule app-<name>]` config groups.
pub fn app_rule_bool(snapshot: &UISnapshot, app: &str, key: &str, default: bool) -> bool {
    let group = format!("Rule app-{app}");
    style::section(snapshot, &group)
        .and_then(|g| g.get(key))
        .map(|v| style::parse_bool(v, default))
        .unwrap_or(default)
}

pub fn app_rule_str(snapshot: &UISnapshot, app: &str, key: &str, default: &str) -> String {
    let group = format!("Rule app-{app}");
    style::section(snapshot, &group)
        .and_then(|g| g.get(key))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UiAction;

    fn note(id: u32, app: &str, tag: &str, received: i64) -> UiNotification {
        UiNotification {
            id,
            app_name: app.into(),
            desktop_entry: app.into(),
            stack_tag: tag.into(),
            group_key: format!("app:{app}"),
            summary: format!("s{id}"),
            body: "body".into(),
            received_ms: received,
            ..UiNotification::default()
        }
    }

    fn button_group(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn popup_cards_merge_and_limit() {
        let mut a1 = note(1, "mail", "", 10);
        a1.group_count = 1;
        let a2 = note(2, "mail", "", 20);
        let mut b = note(3, "chat", "", 30);
        b.actions = vec![UiAction { key: "open".into(), label: "Open".into() }];
        let (cards, hidden) = popup_cards(&[a1, a2, b.clone()], 4);
        assert_eq!(cards.len(), 2);
        assert_eq!(hidden, 0);
        let mail = cards.iter().find(|c| c.primary.app_name == "mail").unwrap();
        assert_eq!(mail.ids, vec![1, 2]);
        assert_eq!(mail.count, 2);
        assert_eq!(mail.primary.id, 2);
        assert_eq!(cards[0].primary.app_name, "chat");

        let (cards, hidden) = popup_cards(&[note(1, "a", "", 1), note(2, "b", "", 2), note(3, "c", "", 3)], 2);
        assert_eq!(cards.len(), 2);
        assert_eq!(hidden, 1);
    }

    #[test]
    fn stack_tag_merges_different_apps() {
        let a = note(1, "a", "tag", 1);
        let b = note(2, "b", "tag", 2);
        let (cards, _) = popup_cards(&[a, b], 4);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].count, 2);
    }

    #[test]
    fn truncate_lines_respects_limit() {
        assert_eq!(truncate_lines("a\nb\nc", 2), "a\nb…");
        assert_eq!(truncate_lines("a\nb", 4), "a\nb");
        assert_eq!(truncate_lines("x", 1), "x");
        assert_eq!(truncate_lines("a", 0), "");
    }

    #[test]
    fn anchors_follow_position() {
        assert_eq!(popup_anchor("top-right"), Anchor::Top | Anchor::Right);
        assert_eq!(popup_anchor("top-left"), Anchor::Top | Anchor::Left);
        assert_eq!(popup_anchor("bottom-centre"), Anchor::Bottom);
        assert_eq!(popup_anchor("bogus"), Anchor::Top | Anchor::Right);
    }

    #[test]
    fn hidden_surfaces_collapse_to_one_pixel() {
        let style = UiStyle::default();
        let hidden = popup_spec(&style, 1, KeyboardInteractivity::None, false);
        assert_eq!(hidden.size, (1, 1));
        let shown = popup_spec(&style, 220, KeyboardInteractivity::None, true);
        let shadow = style.tokens.shadow_pad.max(0) as u32 * 2;
        assert_eq!(shown.size, (style.notify_width.round() as u32 + shadow, 220 + shadow));
        assert_eq!(centre_spec(&style, false).size, (1, 1));
        assert_eq!(centre_spec(&style, true).size, (style.notify_width.round() as u32, 0));
        assert_eq!(osd_spec(&style, None).size, (1, 1));
    }

    #[test]
    fn popup_surface_reserves_theme_shadow_pad() {
        let mut style = UiStyle::default();
        style.tokens.shadow_pad = 64;
        let spec = popup_spec(&style, 200, KeyboardInteractivity::None, true);
        assert_eq!(
            spec.size,
            (style.notify_width.round() as u32 + 128, 200 + 128)
        );
    }

    #[test]
    fn estimate_popup_height_counts_default_action() {
        let style = UiStyle::default();
        let (plain, _) = popup_cards(&[note(1, "app", "", 1)], 4);
        let base = estimate_popup_height(&style, &plain, false);

        let mut with_default = note(1, "app", "", 1);
        with_default.has_default_action = true;
        let (default_action, _) = popup_cards(&[with_default.clone()], 4);
        let with_button = estimate_popup_height(&style, &default_action, false);
        assert_eq!(with_button - base, 38);

        // Explicit actions and a default action share one button row.
        with_default.actions = vec![UiAction { key: "open".into(), label: "Open".into() }];
        let (both, _) = popup_cards(&[with_default], 4);
        assert_eq!(estimate_popup_height(&style, &both, false), with_button);
    }

    #[test]
    fn config_button_fallback_parses_groups() {
        let mut snap = UISnapshot::default();
        snap.config.values.insert(
            "Button Lock".into(),
            button_group(&[("Label", "Lock"), ("Command", "loginctl lock-session"), ("Order", "1")]),
        );
        snap.config.values.insert(
            "Button Dnd".into(),
            button_group(&[("Label", "Do_nothing"), ("Action", "toggle-dnd"), ("Order", "2")]),
        );
        let buttons = parse_config_buttons(&snap);
        assert_eq!(buttons.len(), 2);
        assert_eq!(buttons[0].id, "Lock");
        assert_eq!(buttons[0].label, "Lock");
        assert_eq!(buttons[0].tooltip, "Lock");
        assert_eq!(buttons[0].span, 1);
        assert!(buttons[0].enabled);
        assert!(!buttons[0].toggle);
        assert_eq!(buttons[1].id, "Dnd:toggle-dnd");
        assert_eq!(buttons[1].label, "Do_nothing");
        assert_eq!(buttons[1].tooltip, "Dnd");
        assert!(buttons[1].toggle);
        assert!(buttons[1].enabled);
    }

    #[test]
    fn config_button_fallback_defaults_skip_and_clamp() {
        let mut snap = UISnapshot::default();
        snap.config.values.insert(
            "Button Broken".into(),
            button_group(&[("Label", "Broken")]),
        );
        snap.config.values.insert(
            "Button Unnamed".into(),
            button_group(&[("Command", "true")]),
        );
        snap.config.values.insert(
            " Button  Minimal ".into(),
            button_group(&[("Icon", "  gear  "), ("Command", "  echo hi "), ("Order", "5"), ("Span", "0")]),
        );
        snap.config.values.insert(
            "Button Custom".into(),
            button_group(&[
                ("Icon", "star"),
                ("Label", "Custom"),
                ("Action", "toggle-custom"),
                ("Tooltip", "Custom tip"),
                ("Order", "abc"),
                ("Span", "99"),
                ("Active", "TRUE"),
            ]),
        );
        snap.config.values.insert(
            "Button Late".into(),
            button_group(&[("Label", "Late"), ("Command", "true"), ("Order", "200")]),
        );
        let buttons = parse_config_buttons(&snap);
        assert_eq!(buttons.len(), 3);
        assert_eq!(buttons[0].id, "Minimal");
        assert_eq!(buttons[0].icon, "gear");
        assert_eq!(buttons[0].label, "");
        assert_eq!(buttons[0].tooltip, "Minimal");
        assert_eq!(buttons[0].span, 1);
        assert!(!buttons[0].toggle);
        assert!(buttons[0].enabled);
        assert_eq!(buttons[1].id, "Custom:toggle-custom");
        assert_eq!(buttons[1].tooltip, "Custom tip");
        assert_eq!(buttons[1].span, 10);
        assert!(buttons[1].active);
        assert!(!buttons[1].toggle);
        assert_eq!(buttons[2].id, "Late");
    }

    #[test]
    fn config_button_fallback_toggle_only_known_actions() {
        let mut snap = UISnapshot::default();
        let actions = [
            "toggle-dnd",
            "toggle-wifi",
            "toggle-bluetooth",
            "toggle-power-saver",
            "toggle-custom",
            "toggle-",
        ];
        for (i, action) in actions.iter().enumerate() {
            let order = i.to_string();
            snap.config.values.insert(
                format!("Button B{i}"),
                button_group(&[("Label", "L"), ("Action", action), ("Order", order.as_str())]),
            );
        }
        let buttons = parse_config_buttons(&snap);
        let toggles: Vec<(String, bool)> = buttons
            .into_iter()
            .map(|b| (b.id, b.toggle))
            .collect();
        assert_eq!(
            toggles,
            vec![
                ("B0:toggle-dnd".to_string(), true),
                ("B1:toggle-wifi".to_string(), true),
                ("B2:toggle-bluetooth".to_string(), true),
                ("B3:toggle-power-saver".to_string(), true),
                ("B4:toggle-custom".to_string(), false),
                ("B5:toggle-".to_string(), false),
            ]
        );
    }
}
