// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Daemon runtime: builds its own tokio runtime and thread, runs the
//! one-time migration, registers the D-Bus objects and names, then marks
//! the shared state ready for UI consumers.

use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use notihub_core::i18n::Language;
use notihub_core::sound::PlayerCache;
use tokio::sync::{broadcast, watch};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::Connection;

use crate::dbus_control::ControlIface;
use crate::dbus_notify::NotificationsIface;
use crate::dbus_portal::PortalNotificationsIface;
use crate::handle::DaemonHandle;
use crate::log as dlog;
use crate::settings::{DaemonConfig, DataPaths};
use crate::state::{Shared, State};
use crate::ui::UiEvent;

pub const NOTIFY_SERVICE: &str = "org.freedesktop.Notifications";
pub const NOTIFY_PATH: &str = "/org/freedesktop/Notifications";
pub const DAEMON_SERVICE: &str = "org.notihub.Daemon";
pub const CONTROL_PATH: &str = "/Control";
pub const PORTAL_SERVICE: &str = "org.freedesktop.impl.portal.desktop.notihub";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

pub(crate) const TICK_MS: u64 = 250;
const CONFIG_POLL_MS: u64 = 1000;

/// Failures that prevent the daemon from starting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonError {
    /// Another notiHub daemon already owns org.notihub.Daemon.
    AlreadyRunning,
    /// A well-known D-Bus name needed by the daemon is owned by another process.
    NameTaken(String),
    /// The session bus could not be reached or an interface failed to register.
    Bus(String),
}

impl fmt::Display for DaemonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DaemonError::AlreadyRunning => write!(f, "notiHub is already running on this session bus"),
            DaemonError::NameTaken(name) => write!(
                f,
                "D-Bus name {name} is already owned by another process; notiHub cannot start as the notification server"
            ),
            DaemonError::Bus(msg) => write!(f, "D-Bus setup failed: {msg}"),
        }
    }
}

impl std::error::Error for DaemonError {}

/// Running daemon instance. Owns the background thread/runtime; dropping it
/// (or calling [`Daemon::shutdown`]) stops the daemon.
pub struct Daemon {
    shared: Arc<Shared>,
    handle: DaemonHandle,
    thread: Option<JoinHandle<()>>,
}

impl Daemon {
    /// Start the daemon. Registers all D-Bus objects and names before
    /// returning, so a `Notify`/`GetServerInformation` call succeeds as soon
    /// as this returns `Ok`. Does not require the caller to run a tokio
    /// runtime; the daemon owns its own runtime thread.
    pub fn start(cfg: DaemonConfig) -> Result<Daemon, DaemonError> {
        init_logging(&cfg);
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Arc<Shared>, DaemonError>>(1);
        let thread_cfg = cfg.clone();
        let thread = thread::Builder::new()
            .name("notihub-daemon".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .thread_name("notihub-rt")
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = tx.send(Err(DaemonError::Bus(format!("tokio runtime: {e}"))));
                        return;
                    }
                };
                let handle = rt.handle().clone();
                let result = rt.block_on(setup(thread_cfg, handle.clone()));
                match result {
                    Ok(shared) => {
                        let _ = tx.send(Ok(shared.clone()));
                        while !shared.shutdown_flag.load(Ordering::SeqCst) {
                            thread::sleep(Duration::from_millis(25));
                        }
                        rt.shutdown_timeout(Duration::from_millis(500));
                        if let Err(e) = shared.flush_history_on_shutdown() {
                            ::log::warn!("could not flush history on shutdown: {e}");
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| DaemonError::Bus(format!("spawn runtime thread: {e}")))?;
        match rx.recv() {
            Ok(Ok(shared)) => {
                let handle = DaemonHandle::new(shared.clone());
                Ok(Daemon {
                    shared,
                    handle,
                    thread: Some(thread),
                })
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(DaemonError::Bus("runtime thread exited during startup".into()))
            }
        }
    }

    /// Clonable handle for UI and control consumers.
    pub fn handle(&self) -> DaemonHandle {
        self.handle.clone()
    }

    pub fn is_ready(&self) -> bool {
        self.shared.ready_flag.load(Ordering::SeqCst)
    }

    /// Request shutdown and join the runtime thread.
    pub fn shutdown(&mut self) {
        self.shared.shutdown();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    /// Request shutdown without joining (safe from any thread).
    pub fn stop(&self) {
        self.shared.shutdown();
    }

    /// Block until the daemon is asked to stop.
    pub fn wait(&self) {
        while !self.shared.shutdown_flag.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn init_logging(cfg: &DaemonConfig) {
    let level = dlog::level_from_env();
    let path = if cfg.log_to_file {
        Some(
            cfg.log_path
                .clone()
                .unwrap_or_else(|| DataPaths::resolve(cfg).log),
        )
    } else {
        None
    };
    dlog::init(path.as_deref(), level);
}

/// Run the one-time migration. Failures are logged and never block startup;
/// summaries contain counts and paths only, never notification bodies or
/// rule commands.
fn run_migration() {
    let lang = Language::System.resolve();
    match std::panic::catch_unwind(notihub_core::migration::migrate_current) {
        Ok(report) => {
            let s = report.summary();
            ::log::info!(
                "migration: {} migrated, {} skipped, {} failed, {} ignored, {} missing",
                s.migrated, s.skipped, s.failed, s.ignored, s.missing
            );
            let msg = report.summary_message(lang);
            ::log::info!("{msg}");
            for item in &report.items {
                match &item.status {
                    notihub_core::migration::MigrationStatus::Failed(reason) => {
                        ::log::warn!(
                            "migration failed: {} -> {}: {reason}",
                            item.source.display(),
                            item.destination.display()
                        );
                    }
                    notihub_core::migration::MigrationStatus::SkippedUnrecognized(reason) => {
                        ::log::info!(
                            "migration skipped {}: {reason}",
                            item.source.display()
                        );
                    }
                    notihub_core::migration::MigrationStatus::Migrated => {
                        ::log::info!(
                            "migration copied {} -> {}",
                            item.source.display(),
                            item.destination.display()
                        );
                    }
                    _ => {}
                }
            }
        }
        Err(_) => {
            ::log::warn!("migration aborted with an internal error; continuing with existing data");
        }
    }
}

async fn acquire_name(
    conn: &Connection,
    name: &str,
    already_running_check: bool,
) -> Result<(), DaemonError> {
    let reply = conn
        .request_name_with_flags(name, RequestNameFlags::DoNotQueue.into())
        .await
        .map_err(|e| DaemonError::Bus(format!("request name {name}: {e}")))?;
    match reply {
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => Ok(()),
        RequestNameReply::Exists => {
            if already_running_check {
                Err(DaemonError::AlreadyRunning)
            } else {
                Err(DaemonError::NameTaken(name.to_string()))
            }
        }
        RequestNameReply::InQueue => Err(DaemonError::NameTaken(name.to_string())),
    }
}

async fn setup(cfg: DaemonConfig, rt: tokio::runtime::Handle) -> Result<Arc<Shared>, DaemonError> {
    if cfg.migrate {
        let res = tokio::task::spawn_blocking(run_migration).await;
        if let Err(e) = res {
            ::log::warn!("migration task failed: {e}");
        }
    }
    let state = State::load(&cfg);
    let serving = state.modules.serving_notifications();
    let portal_direct = serving && state.settings.portal;
    let job_progress = state.settings.job_progress;
    let (revision_tx, _) = watch::channel(0u64);
    let (events_tx, _) = broadcast::channel::<UiEvent>(256);
    let (ready_tx, _) = watch::channel(false);
    let shared = Arc::new(Shared {
        state: Mutex::new(state),
        revision_tx,
        events_tx,
        ready_tx,
        rt: rt.clone(),
        cfg: cfg.clone(),
        conn: OnceLock::new(),
        players: Mutex::new(PlayerCache::new()),
        portal_direct,
        relay: Mutex::new(crate::portal_relay::RelayState::default()),
        relay_warned: std::sync::atomic::AtomicBool::new(false),
        ready_flag: std::sync::atomic::AtomicBool::new(false),
        started: std::time::Instant::now(),
        shutdown_flag: std::sync::atomic::AtomicBool::new(false),
        loop_tasks: Mutex::new(Vec::new()),
        config_io: Mutex::new(()),
    });

    let address = match &cfg.bus_address {
        Some(a) if !a.is_empty() => a.clone(),
        _ => std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .map_err(|_| DaemonError::Bus("DBUS_SESSION_BUS_ADDRESS is not set".into()))?,
    };
    let conn = zbus::connection::Builder::address(address.as_str())
        .map_err(|e| DaemonError::Bus(format!("invalid bus address: {e}")))?
        .build()
        .await
        .map_err(|e| DaemonError::Bus(format!("connect to session bus: {e}")))?;

    // Register all objects before requesting names so the first call after
    // the name appears is never lost.
    let obj = conn.object_server();
    if serving {
        obj.at(
            NOTIFY_PATH,
            NotificationsIface { shared: shared.clone() },
        )
        .await
        .map_err(|e| DaemonError::Bus(format!("register {NOTIFY_PATH}: {e}")))?;
    }
    obj.at(
        PORTAL_PATH,
        PortalNotificationsIface { shared: shared.clone() },
    )
    .await
    .map_err(|e| DaemonError::Bus(format!("register {PORTAL_PATH}: {e}")))?;
    obj.at(CONTROL_PATH, ControlIface::new(shared.clone()))
        .await
        .map_err(|e| DaemonError::Bus(format!("register {CONTROL_PATH}: {e}")))?;

    // Ownership checks first: a second instance must report AlreadyRunning
    // rather than claiming the notification name.
    acquire_name(&conn, DAEMON_SERVICE, true).await?;
    if serving {
        acquire_name(&conn, NOTIFY_SERVICE, false).await?;
    }
    let _ = shared.conn.set(conn.clone());

    // Tick loop: timers, closing animations, snooze wake-ups, history saves.
    {
        let s = shared.clone();
        rt.spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_millis(TICK_MS));
            iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                iv.tick().await;
                if s.shutdown_flag.load(Ordering::SeqCst) {
                    break;
                }
                s.tick();
            }
        });
    }

    if cfg.watch_config_file {
        let s = shared.clone();
        let path = cfg
            .user_config_path
            .clone()
            .unwrap_or_else(notihub_core::paths::user_config_file);
        rt.spawn(async move {
            let mut last = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let mut iv = tokio::time::interval(Duration::from_millis(CONFIG_POLL_MS));
            iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                iv.tick().await;
                if s.shutdown_flag.load(Ordering::SeqCst) {
                    break;
                }
                let now = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                if now != last {
                    last = now;
                    s.control_reload();
                }
            }
        });
    }

    crate::watchers::spawn(&shared, cfg.enable_watchers);
    if serving && job_progress {
        crate::jobs::spawn(&shared);
    }
    let mut portal_relay_ready = true;
    if !portal_direct {
        // Await the signal subscription before publishing the portal name or
        // reporting ready (review #16). If it cannot be established, do not
        // register the portal backend at all rather than relaying blind.
        portal_relay_ready = crate::portal_relay::spawn(&shared).await;
        if !portal_relay_ready {
            ::log::warn!("portal relay subscription failed; not registering the portal backend");
        }
    }
    // Request the portal name last so the relay subscription (or the direct
    // notification service) is in place before the first portal call arrives.
    if portal_direct || portal_relay_ready {
        match acquire_name(&conn, PORTAL_SERVICE, false).await {
            Ok(()) => {}
            Err(e) => {
                ::log::warn!("{e}; portal backend disabled");
            }
        }
    }
    if !serving {
        ::log::info!(
            "not serving notifications ([Modules] Notifications=false or [Notifications] Enabled=false); OSD/control only{}",
            if portal_direct { "" } else { ", portal relay active" }
        );
    }

    // Publish the initial snapshot and mark ready.
    {
        let mut st = shared.state.lock().unwrap();
        shared.bump(&mut st);
    }
    shared.mark_ready();
    ::log::info!(
        "notiHub daemon ready on {} (pid {})",
        address,
        std::process::id()
    );
    Ok(shared)
}

// ---- Binary entry -------------------------------------------------------

static SIGNAL_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_signal(_sig: libc::c_int) {
    SIGNAL_STOP.store(true, Ordering::SeqCst);
}

/// Install SIGINT/SIGTERM handlers that set the process-wide stop flag.
/// The handler itself only sets an atomic; the owning entry point is
/// responsible for waking up and running the graceful shutdown path.
pub(crate) fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGINT, on_signal as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as libc::sighandler_t);
    }
}

/// Whether a handled SIGINT/SIGTERM has requested process shutdown.
pub(crate) fn stop_requested() -> bool {
    SIGNAL_STOP.load(Ordering::SeqCst)
}

/// Default headless daemon entry used by the `notihub` binary when no UI is
/// wired. Installs SIGINT/SIGTERM handlers, waits for shutdown and returns
/// the process exit code.
pub fn run_daemon_binary() -> i32 {
    install_signal_handlers();
    let mut daemon = match Daemon::start(DaemonConfig::default()) {
        Ok(d) => d,
        Err(e) => {
            ::log::error!("{e}");
            eprintln!("notihub: {e}");
            return 1;
        }
    };
    while !SIGNAL_STOP.load(Ordering::SeqCst) {
        if daemon.shared.shutdown_flag.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    daemon.shutdown();
    0
}
