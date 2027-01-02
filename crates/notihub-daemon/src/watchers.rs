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
        let mut backoff = WATCH_RETRY_MIN;
        loop {
            if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            // #13: AddMatch can fail transiently (or the bus can restart).
            // Retry with a finite exponential backoff instead of giving up.
            let mut stream = match MessageStream::for_match_rule(rule.clone(), &conn, Some(64)).await {
                Ok(stream) => stream,
                Err(e) => {
                    log::warn!(
                        "could not subscribe to NameOwnerChanged: {e}; retrying in {:?}",
                        backoff
                    );
                    s.watcher_lost(&format!("AddMatch failed: {e}"));
                    tokio::time::sleep(backoff).await;
                    backoff = next_backoff(backoff);
                    continue;
                }
            };
            backoff = WATCH_RETRY_MIN;
            let lost = loop {
                let Some(item) = stream.next().await else {
                    break "stream ended".to_string();
                };
                if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let msg = match item {
                    Ok(msg) => msg,
                    Err(e) => break format!("stream error: {e}"),
                };
                let body = msg.body();
                let Ok((name, _old, new_owner)) = body.deserialize::<(String, String, String)>() else {
                    continue;
                };
                if !name.is_empty() && new_owner.is_empty() {
                    s.service_left_bus(&name);
                }
            };
            if s.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            log::warn!("NameOwnerChanged watcher disconnected ({lost}); retrying in {:?}", backoff);
            s.watcher_lost(&lost);
            tokio::time::sleep(backoff).await;
            backoff = next_backoff(backoff);
        }
    });
}

const WATCH_RETRY_MIN: Duration = Duration::from_millis(250);
const WATCH_RETRY_MAX: Duration = Duration::from_secs(5);

fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(WATCH_RETRY_MAX)
}

// Keep DynamicType import used if the tuple deserialization needs it.
#[allow(dead_code)]
fn _assert_dynamic<T: DynamicType>() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::tests::test_shared;
    use crate::handle::DaemonHandle;

    // #13: retry backoff is finite and capped.
    #[test]
    fn watcher_backoff_doubles_and_caps() {
        let mut d = WATCH_RETRY_MIN;
        for _ in 0..20 {
            d = next_backoff(d);
            assert!(d <= WATCH_RETRY_MAX);
        }
        assert_eq!(d, WATCH_RETRY_MAX);
        assert_eq!(next_backoff(WATCH_RETRY_MAX), WATCH_RETRY_MAX);
    }

    // #13: losing the NameOwnerChanged watcher clears stale inhibitions so
    // vanished clients cannot keep notifications suppressed forever.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn watcher_lost_clears_inhibitions() {
        let shared = test_shared("issue13-watcher-lost");
        shared.inhibit(
            "org.example.Client".into(),
            "org.example.App".into(),
            "working".into(),
        );
        assert!(
            shared.state.lock().unwrap().model.inhibited(),
            "inhibit must mark the model inhibited"
        );
        assert!(shared.state.lock().unwrap().model.is_quiet());
        shared.watcher_lost("stream ended");
        let st = shared.state.lock().unwrap();
        assert!(!st.model.inhibited(), "stale inhibition must be cleared");
        assert!(st.inhibitions.is_empty());
        assert!(!st.model.is_quiet());
    }
}
