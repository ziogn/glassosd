// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Observation of the session's screen-lock state, busy/inhibit state and
//! name-owner changes (for dropping inhibitions of vanished clients).
//! Mirrors C++ LockWatcher / BusyWatcher and the NameOwnerChanged handler
//! in NotificationServer, but degrades cleanly when the services are absent.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use zbus::zvariant::DynamicType;
use zbus::{MatchRule, MessageStream};

use crate::state::Shared;

const LOCK_DEST: &str = "org.freedesktop.ScreenSaver";
const LOCK_IFACE: &str = "org.freedesktop.ScreenSaver";
const LOCK_PATHS: [&str; 2] = ["/org/freedesktop/ScreenSaver", "/ScreenSaver"];
const BUSY_DEST: &str = "org.freedesktop.PowerManagement";
const BUSY_PATH: &str = "/org/freedesktop/PowerManagement/Inhibit";
const BUSY_IFACE: &str = "org.freedesktop.PowerManagement.Inhibit";
const POLL_MS: u64 = 400;
const CALL_TIMEOUT: Duration = Duration::from_secs(1);
const BUSY_WARN_GAP: Duration = Duration::from_secs(30);

/// Spawn the watcher tasks on the daemon runtime. They stop when the daemon
/// shuts down.
pub(crate) fn spawn(shared: &Arc<Shared>, watch_lock_busy: bool) {
    if watch_lock_busy {
        spawn_lock(shared);
        spawn_busy(shared);
    }
    // NameOwnerChanged is always observed: NotificationServer needs it to
    // drop inhibitions of clients that leave the bus, even when the
    // lock/busy observation is disabled.
    spawn_name_owner(shared);
}

async fn query_bool(
    conn: &zbus::Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
) -> Result<bool, String> {
    let fut = conn.call_method(
        Some(dest),
        path,
        Some(iface),
        method,
        &(),
    );
    let msg = match tokio::time::timeout(CALL_TIMEOUT, fut).await {
        Err(_) => return Err("timeout".into()),
        Ok(Err(e)) => return Err(e.to_string()),
        Ok(Ok(m)) => m,
    };
    msg.body()
        .deserialize::<bool>()
        .map_err(|e| format!("bad reply: {e}"))
}

async fn query_lock(conn: &zbus::Connection) -> Option<bool> {
    for path in LOCK_PATHS {
        if let Ok(v) = query_bool(conn, LOCK_DEST, path, LOCK_IFACE, "GetActive").await {
            return Some(v);
        }
    }
    None
}

fn spawn_lock(shared: &Arc<Shared>) {
    let s = shared.clone();
    let Some(conn) = shared.conn.get().cloned() else {
        return;
    };
    shared.rt.spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_millis(POLL_MS));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut consecutive_failures: u32 = 0;
        let mut last_warn: Option<Instant> = None;
        loop {
            iv.tick().await;
            if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            match query_lock(&conn).await {
                Some(locked) => {
                    if consecutive_failures > 0 {
                        log::info!(
                            "screen-saver lock service recovered after {consecutive_failures} failed poll(s)"
                        );
                    }
                    consecutive_failures = 0;
                    last_warn = None;
                    s.set_screen_locked_observed(locked);
                }
                None => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    let now = Instant::now();
                    if last_warn.map_or(true, |t| now.duration_since(t) >= BUSY_WARN_GAP) {
                        last_warn = Some(now);
                        log::info!(
                            "no screen-saver lock service available ({} consecutive failed poll(s)); keeping last known lock state",
                            consecutive_failures
                        );
                    }
                    // Fail-safe (#7): never report "unlocked" on a transient
                    // query failure; keep the last confirmed observed state.
                }
            }
        }
    });
}

fn spawn_busy(shared: &Arc<Shared>) {
    let s = shared.clone();
    let Some(conn) = shared.conn.get().cloned() else {
        return;
    };
    shared.rt.spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_millis(POLL_MS));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut consecutive_failures: u32 = 0;
        let mut last_warn: Option<Instant> = None;
        loop {
            iv.tick().await;
            if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            match query_bool(&conn, BUSY_DEST, BUSY_PATH, BUSY_IFACE, "HasInhibit").await {
                Ok(busy) => {
                    if consecutive_failures > 0 {
                        log::info!(
                            "power-management inhibit service recovered after {consecutive_failures} failed poll(s)"
                        );
                    }
                    consecutive_failures = 0;
                    last_warn = None;
                    s.set_busy_observed(busy);
                }
                Err(err) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    let now = Instant::now();
                    if last_warn.map_or(true, |t| now.duration_since(t) >= BUSY_WARN_GAP) {
                        last_warn = Some(now);
                        log::info!(
                            "power-management inhibit query failed ({} consecutive): {err}; keeping last known busy state",
                            consecutive_failures
                        );
                    }
                    // Fail-safe (#7): keep the last confirmed observed state.
                }
            }
        }
    });
}

fn spawn_name_owner(shared: &Arc<Shared>) {
    let s = shared.clone();
    let Some(conn) = shared.conn.get().cloned() else {
        return;
    };
    let rule = match MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus")
        .and_then(|b| b.member("NameOwnerChanged"))
        .map(|b| b.build())
    {
        Ok(r) => r,
        Err(e) => {
            log::warn!("could not build NameOwnerChanged match rule: {e}");
            return;
        }
    };
    shared.rt.spawn(async move {
        let mut stream = match MessageStream::for_match_rule(rule, &conn, Some(64)).await {
            Ok(s) => s,
            Err(e) => {
                log::warn!("could not subscribe to NameOwnerChanged: {e}");
                return;
            }
        };
        while let Some(msg) = stream.next().await {
            if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            let Ok(msg) = msg else { continue };
            let body = msg.body();
            let Ok((name, _old, new_owner)) = body.deserialize::<(String, String, String)>() else {
                continue;
            };
            if !name.is_empty() && new_owner.is_empty() {
                s.service_left_bus(&name);
            }
        }
    });
}

// Keep DynamicType import used if the tuple deserialization needs it.
#[allow(dead_code)]
fn _assert_dynamic<T: DynamicType>() {}
