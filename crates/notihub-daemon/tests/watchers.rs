// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Regression tests for the screen-lock and busy watchers (#7): a failed
//! query must keep the last observed state instead of reporting false.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use zbus::fdo::RequestNameFlags;

struct FakeScreenSaver {
    active: Arc<AtomicBool>,
    fail: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl FakeScreenSaver {
    fn get_active(&self) -> zbus::fdo::Result<bool> {
        if self.fail.load(Ordering::SeqCst) {
            Err(zbus::fdo::Error::Failed("boom".into()))
        } else {
            Ok(self.active.load(Ordering::SeqCst))
        }
    }
}

struct FakeInhibit {
    busy: Arc<AtomicBool>,
    fail: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl FakeInhibit {
    fn has_inhibit(&self) -> zbus::fdo::Result<bool> {
        if self.fail.load(Ordering::SeqCst) {
            Err(zbus::fdo::Error::Failed("boom".into()))
        } else {
            Ok(self.busy.load(Ordering::SeqCst))
        }
    }
}

async fn register_services(
    bus: &TestBus,
    lock_active: Arc<AtomicBool>,
    lock_fail: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    busy_fail: Arc<AtomicBool>,
) -> zbus::Connection {
    let conn = connect(bus).await;
    conn.object_server()
        .at(
            "/org/freedesktop/ScreenSaver",
            FakeScreenSaver {
                active: lock_active,
                fail: lock_fail,
            },
        )
        .await
        .unwrap();
    conn.request_name_with_flags("org.freedesktop.ScreenSaver", RequestNameFlags::DoNotQueue.into())
        .await
        .unwrap();
    conn.object_server()
        .at(
            "/org/freedesktop/PowerManagement/Inhibit",
            FakeInhibit { busy, fail: busy_fail },
        )
        .await
        .unwrap();
    conn.request_name_with_flags("org.freedesktop.PowerManagement", RequestNameFlags::DoNotQueue.into())
        .await
        .unwrap();
    conn
}

#[tokio::test]
async fn watcher_failures_keep_last_observed_state() {
    let env = TestEnv::new("watchers-fail-closed");
    env.write_config("[Notifications]\nQuietWhileBusy=true\n");
    let bus = TestBus::start(&env);
    let lock_active = Arc::new(AtomicBool::new(false));
    let lock_fail = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicBool::new(false));
    let busy_fail = Arc::new(AtomicBool::new(false));
    let _services = register_services(
        &bus,
        lock_active.clone(),
        lock_fail.clone(),
        busy.clone(),
        busy_fail.clone(),
    )
    .await;

    let (_daemon, handle) = start_daemon_with(&env, &bus, true);
    assert!(!handle.snapshot().screen_locked);
    assert!(!handle.snapshot().busy_quiet);

    // Both watchers observe the true state on a successful poll.
    lock_active.store(true, Ordering::SeqCst);
    busy.store(true, Ordering::SeqCst);
    assert!(
        wait_snapshot(&handle, |s| s.screen_locked && s.busy_quiet, 3_000).await,
        "watchers should observe locked + inhibited"
    );

    // Query failures must not reset the observed state to false.
    lock_fail.store(true, Ordering::SeqCst);
    busy_fail.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1_300)).await;
    let snap = handle.snapshot();
    assert!(snap.screen_locked, "lock watcher failure must keep last locked state");
    assert!(snap.busy_quiet, "busy watcher failure must keep last busy state");

    // Recovery updates to the fresh values.
    lock_fail.store(false, Ordering::SeqCst);
    busy_fail.store(false, Ordering::SeqCst);
    lock_active.store(false, Ordering::SeqCst);
    busy.store(false, Ordering::SeqCst);
    assert!(
        wait_snapshot(&handle, |s| !s.screen_locked && !s.busy_quiet, 3_000).await,
        "watchers should recover after queries succeed again"
    );
}

#[tokio::test]
async fn watcher_unavailable_at_start_keeps_false_and_recovers() {
    let env = TestEnv::new("watchers-unavailable");
    env.write_config("[Notifications]\nQuietWhileBusy=true\n");
    let bus = TestBus::start(&env);

    let (_daemon, handle) = start_daemon_with(&env, &bus, true);
    tokio::time::sleep(Duration::from_millis(900)).await;
    let snap = handle.snapshot();
    assert!(!snap.screen_locked, "missing lock service must leave the default state");
    assert!(!snap.busy_quiet, "missing inhibit service must leave the default state");

    let lock_active = Arc::new(AtomicBool::new(true));
    let lock_fail = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicBool::new(true));
    let busy_fail = Arc::new(AtomicBool::new(false));
    let _services = register_services(
        &bus,
        lock_active,
        lock_fail,
        busy,
        busy_fail,
    )
    .await;
    assert!(
        wait_snapshot(&handle, |s| s.screen_locked && s.busy_quiet, 3_000).await,
        "watchers should start reacting once the services appear"
    );
}
