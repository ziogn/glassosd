// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional desktop integration helpers for the notiHub daemon.
//!
//! The crate is deliberately independent of the daemon, UI and CLI crates so
//! it can be unit-tested without a D-Bus session, a Wayland compositor or
//! root privileges. Each module validates its inputs and returns a typed
//! error instead of panicking; missing desktop services degrade gracefully.
//!
//! - [`osd`]: listens for KDE Plasma `org.kde.osdService` calls through a
//!   D-Bus monitor connection and converts them to [`osd::OsdEvent`].
//! - [`lock`]: polls the kernel LED/Fn-lock attributes and reports lock-key
//!   changes as [`lock::LockEvent`] (with OSD conversion).
//! - [`tray`]: a minimal `org.kde.StatusNotifierItem` / dbusmenu tray
//!   implementation and [`tray::TrayService`].
//! - [`shortcuts`]: registers notiHub actions with KDE KGlobalAccel and
//!   reports presses as [`shortcuts::ShortcutEvent`].

pub mod lock;
pub mod osd;
pub mod shortcuts;
pub mod tray;

pub use notihub_core::i18n::Lang;
