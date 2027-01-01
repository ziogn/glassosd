// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! notiHub daemon library: D-Bus notification server, portal backend,
//! control interface, timer/watcher runtime and the UI handle contract.
//!
//! Typical use:
//! ```no_run
//! let daemon = notihub_daemon::Daemon::start(notihub_daemon::DaemonConfig::default())?;
//! let handle = daemon.handle();
//! let snap = handle.snapshot();
//! # Ok::<(), notihub_daemon::DaemonError>(())
//! ```

pub mod adapter;
pub mod daemon;
pub mod dbus_control;
pub mod dbus_notify;
pub mod dbus_portal;
pub mod handle;
pub mod jobs;
pub mod log;
pub mod portal_relay;
pub mod settings;
pub mod state;
pub mod ui;
pub mod watchers;
pub mod wire;

pub use daemon::{Daemon, DaemonError, run_daemon_binary};
pub use handle::DaemonHandle;
pub use settings::{DaemonConfig, DaemonSettings};
pub use ui::*;

pub use notihub_core::VERSION;
