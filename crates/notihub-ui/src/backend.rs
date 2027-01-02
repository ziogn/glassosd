// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Backend contract between the interface and the daemon bridge.

use crate::model::{Command, ControlExtras, UISnapshot};
use crate::style::StyleOverrides;
use std::sync::Arc;

/// One desktop entry discovered for the application-management view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppEntryInfo {
    /// `app` for desktop applications, `service` for system services.
    pub kind: String,
    pub name: String,
    pub id: String,
    pub detail: String,
    pub icon: String,
    pub icon_source: String,
}

/// The interface reads every piece of state from `snapshot` and emits every
/// user action through `send`. Implementations are expected to be cheap and
/// non-blocking: `snapshot` is polled several times per second.
pub trait Backend: Send + Sync + 'static {
    /// Latest state; must never block on D-Bus or disk.
    fn snapshot(&self) -> UISnapshot;
    /// Fire-and-forget user action.
    fn send(&self, cmd: Command);
    /// True once the owning daemon has been asked to shut down (for example
    /// after SIGTERM from the service manager). The UI must then exit its
    /// event loop so the process can flush pending state and terminate.
    fn shutdown_requested(&self) -> bool {
        false
    }
    /// Optional control-centre data (media, levels, buttons, save errors).
    fn extras(&self) -> ControlExtras {
        ControlExtras::default()
    }
    /// Theme / font overrides that are not part of the daemon snapshot.
    /// Implementations backed by files (the real daemon bridge) should re-read
    /// them on every call, or at least when the underlying file mtime changes,
    /// because `SetThemeStyle` / `SetFont` do not bump the snapshot revision.
    fn style_overrides(&self) -> StyleOverrides {
        StyleOverrides::default()
    }
    /// Applications shown by the application-management config page. The
    /// default scans the standard .desktop locations through the core catalog.
    fn apps(&self) -> Vec<AppEntryInfo> {
        let mut catalog = notihub_core::apps::AppCatalog::new();
        catalog.reload_desktop_standard();
        catalog.applications().iter().map(|entry| entry_info(entry, "app")).collect()
    }
    /// System services shown by the application-management config page.
    fn services(&self) -> Vec<AppEntryInfo> {
        let mut catalog = notihub_core::apps::AppCatalog::new();
        catalog.reload_desktop_standard();
        if let Ok(output) = std::process::Command::new("systemctl")
            .args(["--user", "list-units", "--type=service", "--state=running", "--no-legend", "--plain"])
            .output()
        {
            if output.status.success() {
                catalog.set_systemd_output(&String::from_utf8_lossy(&output.stdout));
            }
        }
        catalog.services().iter().map(|entry| entry_info(entry, "service")).collect()
    }
}

fn entry_info(entry: &notihub_core::apps::AppEntry, kind: &str) -> AppEntryInfo {
    AppEntryInfo {
        kind: kind.to_string(),
        name: entry.name.clone(),
        id: entry.id.clone(),
        detail: entry.detail.clone(),
        icon: entry.icon.clone(),
        icon_source: entry.icon_source.clone().unwrap_or_default(),
    }
}

/// Shared handle stored by the interface state.
pub type SharedBackend = Arc<dyn Backend>;

/// Convenience wrapper used by the daemon bridge to hand over a closure set.
pub struct FnBackend<F, G, E> {
    pub snapshot: F,
    pub send: G,
    pub extras: E,
}

impl<F, G, E> FnBackend<F, G, E> {
    pub fn new(snapshot: F, send: G, extras: E) -> Self {
        Self { snapshot, send, extras }
    }
}

impl<F, G, E> Backend for FnBackend<F, G, E>
where
    F: Fn() -> UISnapshot + Send + Sync + 'static,
    G: Fn(Command) + Send + Sync + 'static,
    E: Fn() -> ControlExtras + Send + Sync + 'static,
{
    fn snapshot(&self) -> UISnapshot { (self.snapshot)() }
    fn send(&self, cmd: Command) { (self.send)(cmd) }
    fn extras(&self) -> ControlExtras { (self.extras)() }
}
