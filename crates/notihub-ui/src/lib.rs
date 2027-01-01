// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! notiHub user interface: iced + iced_layershell surfaces for notification
//! popups, the notification centre / control centre, configuration pages and
//! the on-screen display. State comes from a [`Backend`] snapshot; every
//! user action is emitted as a [`Command`].

pub mod app;
pub mod backend;
pub mod i18n;
pub mod icons;
pub mod mock;
pub mod model;
pub mod style;
pub mod views;
pub mod widgets;

pub use app::run;
pub use backend::{AppEntryInfo, Backend, FnBackend, SharedBackend};
pub use mock::MockBackend;
pub use model::*;
pub use style::{StyleOverrides, UiStyle};
