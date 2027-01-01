// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! State machine, control interface, OSD, rules, snooze, watchers and legacy
//! hint integration tests (private bus + temporary HOME/XDG).

mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use notihub_daemon::{Daemon, DaemonHandle};
use notihub_core::migration::{LegacyNotice, LegacyNoticeKind};
use zbus::zvariant::OwnedValue;

fn write_executable(path: &PathBuf, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_history_dnd_and_legacy_hints() {
    let env = TestEnv::new("control-history");
    env.write_config(
        "[Modules]\nNotifications=true\nNotificationCentre=true\n[Notifications]\nHistoryLength=200\nTimeout=0\nNewestFirst=false\nLanguage=en\n",
    );
    let bus = TestBus::start(&env);
    let mut cfg = daemon_config(&env, &bus, false);
    cfg.legacy_notices = Some(vec![LegacyNotice {
        kind: LegacyNoticeKind::SystemConfig,
        path: PathBuf::from("/etc/xdg/glassosdrc"),
    }]);
    let daemon = Daemon::start(cfg).expect("daemon starts");
    let handle = daemon.handle();
    let conn = connect(&bus).await;

    let snap = handle.snapshot();
    assert_eq!(snap.legacy_hints.len(), 1, "one-time legacy hint is exposed");
    let hint_id = snap.legacy_hints[0].id.clone();
    assert!(hint_id.contains("system-config"));
    assert!(handle.dismiss_legacy_hint(&hint_id));
    assert!(handle.snapshot().legacy_hints.is_empty());
    let state_file = env.config_home.join("notihub").join("legacy-hints.json");
    assert!(state_file.exists(), "dismissal persisted under ~/.config/notihub");
    let saved = std::fs::read_to_string(&state_file).unwrap();
    assert!(saved.contains("system-config"));
    drop(conn);
    drop(daemon);

    // Restart: the dismissed hint must not come back.
    let bus = TestBus::start(&env);
    let mut cfg = daemon_config(&env, &bus, false);
    cfg.legacy_notices = Some(vec![LegacyNotice {
        kind: LegacyNoticeKind::SystemConfig,
        path: PathBuf::from("/etc/xdg/glassosdrc"),
    }]);
    let daemon = Daemon::start(cfg).expect("daemon restarts");
    let handle = daemon.handle();
    assert!(handle.snapshot().legacy_hints.is_empty(), "dismissed hint stays dismissed");
    let conn = connect(&bus).await;

    let id1 = notify(&conn, "Mail", "First", "body one").await;
    let _id2 = notify(&conn, "Chat", "Second", "body two").await;
    let _id3 = notify(&conn, "Mail", "Third", "body three").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 3, 2000).await);
    let snap = handle.snapshot();
    assert_eq!(snap.history.total, 3);
    assert_eq!(snap.history.unread, 3);
    assert_ne!(id1, 0);

    // ToggleHistory opens the centre, hides live popups and clears unread.
    control_call(&conn, "ToggleHistory", &()).await.unwrap();
    assert!(wait_snapshot(&handle, |s| s.history.open && s.notifications.is_empty(), 2000).await);
    let snap = handle.snapshot();
    assert_eq!(snap.history.unread, 0, "opening centre marks history read");
    assert!(snap.history.rows.iter().any(|r| !r.header && r.summary == "Second"));

    // Search narrows the rows.
    control_call(&conn, "Search", &("Second",)).await.unwrap();
    assert!(wait_snapshot(&handle, |s| s.history.applied_search == "Second" && s.history.match_count == 1, 2000).await);
    let snap = handle.snapshot();
    let visible: Vec<_> = snap.history.rows.iter().filter(|r| !r.header).collect();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].summary, "Second");

    // HideHistory closes the centre.
    control_call(&conn, "HideHistory", &()).await.unwrap();
    assert!(wait_snapshot(&handle, |s| !s.history.open, 2000).await);

    // History removal and clearing via the UI handle.
    handle.history_clear_filter();
    assert!(wait_snapshot(&handle, |s| s.history.applied_search.is_empty(), 2000).await);
    let snap = handle.snapshot();
    let first_row = snap
        .history
        .rows
        .iter()
        .find(|r| !r.header && r.summary == "First")
        .map(|r| r.index)
        .expect("First row");
    assert!(handle.history_remove(first_row));
    assert!(wait_snapshot(&handle, |s| s.history.total == 2, 2000).await);
    handle.history_clear();
    assert!(wait_snapshot(&handle, |s| s.history.total == 0, 2000).await);

    // Do Not Disturb: toggle, persist and suppress popups.
    let on: (bool,) = control_call(&conn, "ToggleDoNotDisturb", &())
        .await
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    assert!(on.0);
    assert!(wait_snapshot(&handle, |s| s.do_not_disturb, 2000).await);
    let cfg_text = std::fs::read_to_string(env.config_file()).unwrap();
    assert!(cfg_text.contains("DoNotDisturb=true"), "config: {cfg_text}");
    let quiet_id = notify(&conn, "Chat", "Quiet", "shh").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 1500).await);
    let _ = quiet_id;
    let dnd: (bool,) = control_call(&conn, "DoNotDisturb", &())
        .await
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    assert!(dnd.0);
    control_call(&conn, "SetDoNotDisturb", &(false,)).await.unwrap();
    assert!(wait_snapshot(&handle, |s| !s.do_not_disturb, 2000).await);
    let cfg_text = std::fs::read_to_string(env.config_file()).unwrap();
    assert!(cfg_text.contains("DoNotDisturb=false"), "config: {cfg_text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inhibit_is_owned_by_caller_and_notifies_properties() {
    let env = TestEnv::new("inhibit");
    env.write_config("[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nLanguage=en\n");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn1 = connect(&bus).await;
    let conn2 = connect(&bus).await;

    let mut props_sig = signal_stream(
        &conn1,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        Some("/org/freedesktop/Notifications"),
    )
    .await;

    let (cookie,): (u32,) = call_ok(
        &conn1,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Inhibit",
        &("org.example.App", "presenting", hints()),
    )
    .await
    .body()
    .deserialize()
    .unwrap();
    assert!(cookie >= 1);
    assert!(wait_snapshot(&handle, |s| s.inhibited, 2000).await);

    let msg = next_msg(&mut props_sig, 2000).await.expect("PropertiesChanged Inhibited=true");
    let (iface, changed, invalidated): (String, HashMap<String, OwnedValue>, Vec<String>) =
        msg.body().deserialize().unwrap();
    assert_eq!(iface, "org.freedesktop.Notifications");
    assert!(changed.get("Inhibited").map(ov_bool) == Some(true), "changed: {changed:?}");
    assert!(invalidated.is_empty());

    // A caller that does not own the inhibition cannot clear it.
    call_ok(
        &conn2,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "UnInhibit",
        &(cookie,),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(handle.snapshot().inhibited, "foreign UnInhibit must be ignored");

    call_ok(
        &conn1,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "UnInhibit",
        &(cookie,),
    )
    .await;
    assert!(wait_snapshot(&handle, |s| !s.inhibited, 2000).await);
    let msg = next_msg(&mut props_sig, 2000).await.expect("PropertiesChanged Inhibited=false");
    let (_, changed, _): (String, HashMap<String, OwnedValue>, Vec<String>) =
        msg.body().deserialize().unwrap();
    assert!(changed.get("Inhibited").map(ov_bool) == Some(false));

    // Dropping the owner of an inhibition clears it (NameOwnerChanged).
    let (cookie2,): (u32,) = call_ok(
        &conn2,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Inhibit",
        &("org.example.App", "again", hints()),
    )
    .await
    .body()
    .deserialize()
    .unwrap();
    assert!(wait_snapshot(&handle, |s| s.inhibited, 2000).await);
    drop(conn2);
    assert!(wait_snapshot(&handle, |s| !s.inhibited, 3000).await, "cookie {cookie2} cleared when owner left bus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn snooze_rule_cancel_and_past_wake() {
    let env = TestEnv::new("snooze");
    env.write_config(
        "[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nSnoozeMinutes=7\nLanguage=en\n[Rule snooze]\nappname=SnoozeApp\nsnooze=5\n",
    );
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    let snoozed_id = notify(&conn, "SnoozeApp", "Later", "come back").await;
    assert!(wait_snapshot(&handle, |s| s.snoozed_count == 1 && s.notifications.is_empty(), 2000).await);
    let snap = handle.snapshot();
    assert_eq!(snap.snoozed[0].summary, "Later");
    assert_eq!(snap.snoozed[0].id, snoozed_id);
    assert!(snap.snoozed[0].wake_at_ms > 0);
    assert_eq!(snap.history.total, 1, "snoozed notification is in history");
    assert!(handle.cancel_snooze(0));
    assert!(wait_snapshot(&handle, |s| s.snoozed_count == 0, 2000).await);
    assert!(!handle.cancel_snooze(0));

    // UI-initiated snooze of a live notification.
    let live = notify(&conn, "Chat", "Ping", "hello").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let wake = handle.snooze(live, Some(2)).expect("snooze returns wake ms");
    assert!(wake > 0);
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty() && s.snoozed_count == 1, 2000).await);
    drop(conn);
    drop(_daemon);
    drop(bus);

    // A store whose wake_at already passed wakes on arrival.
    let env2 = TestEnv::new("snooze-wake");
    env2.write_config("[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nLanguage=en\n");
    let snooze_path = env2.data_home.join("notihub").join("snoozed.json");
    std::fs::create_dir_all(snooze_path.parent().unwrap()).unwrap();
    let mut store = notihub_core::snooze::SnoozeStore::new(&snooze_path);
    let sn = notihub_core::snooze::SnoozedNotification::new(
        0,
        "Mail",
        "",
        "mail-unread",
        "Woken",
        "from snooze",
        "",
        "",
        1,
        0,
        Vec::new(),
    );
    store.snooze_at(sn, 1, chrono::Utc::now().fixed_offset() - chrono::Duration::seconds(120));
    assert!(snooze_path.exists());
    let bus2 = TestBus::start(&env2);
    let (_daemon2, handle2) = start_daemon(&env2, &bus2);
    assert!(
        wait_snapshot(&handle2, |s| s.notifications.iter().any(|n| n.summary == "Woken"), 2000).await,
        "past-due snooze wakes into the model"
    );
    assert_eq!(handle2.snapshot().snoozed_count, 0);
    let woken = &handle2.snapshot().notifications[0];
    assert_eq!(woken.app_name, "Mail");
    assert_eq!(woken.body, "from snooze");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn osd_control_requests_and_auto_hide() {
    let env = TestEnv::new("osd");
    env.write_config("[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nLanguage=en\n");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    control_call(&conn, "VolumeChanged", &(30, 100)).await.unwrap();
    let osd = handle.osd().expect("volume OSD");
    assert_eq!(osd.kind, "volume");
    assert_eq!(osd.icon, "volume-medium");
    assert_eq!((osd.value, osd.max), (30, 100));
    assert_eq!(handle.snapshot().osd.as_ref().map(|o| o.seq), Some(osd.seq));

    control_call(&conn, "MicrophoneVolumeChanged", &(0,)).await.unwrap();
    let osd = handle.osd().expect("mic muted OSD");
    assert_eq!(osd.kind, "microphone");
    assert_eq!(osd.icon, "mic-muted");
    assert_eq!(osd.text, "Microphone Muted");
    assert!(!osd.text.is_empty());

    control_call(&conn, "MicrophoneVolumeChanged", &(40,)).await.unwrap();
    let osd = handle.osd().unwrap();
    assert_eq!(osd.icon, "mic-on");
    assert_eq!((osd.value, osd.max), (40, 100));

    control_call(&conn, "BrightnessChanged", &(50,)).await.unwrap();
    let osd = handle.osd().unwrap();
    assert_eq!((osd.kind.as_str(), osd.icon.as_str(), osd.value, osd.max), ("brightness", "brightness", 50, 100));

    control_call(&conn, "KeyboardBrightnessChanged", &(70,)).await.unwrap();
    let osd = handle.osd().unwrap();
    assert_eq!((osd.icon.as_str(), osd.value, osd.max), ("keyboard-brightness", 70, 100));

    control_call(&conn, "ShowText", &("dialog-information", "Hello OSD")).await.unwrap();
    let osd = handle.osd().unwrap();
    assert_eq!((osd.kind.as_str(), osd.icon.as_str(), osd.text.as_str()), ("text", "dialog-information", "Hello OSD"));

    control_call(&conn, "ShowProgress", &("drive-harddisk", 150, 100)).await.unwrap();
    let osd = handle.osd().unwrap();
    assert_eq!(osd.kind, "progress");
    assert_eq!((osd.value, osd.max), (100, 100), "progress clamps to max");

    control_call(&conn, "Hide", &()).await.unwrap();
    assert!(handle.osd().is_none());

    // OSD requests expire on the 1800 ms deadline.
    control_call(&conn, "ShowText", &("dialog-information", "Bye")).await.unwrap();
    assert!(handle.osd().is_some());
    assert!(wait_snapshot(&handle, |s| s.osd.is_none(), 3000).await, "OSD auto-hides");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rules_run_exports_prd_environment_and_args() {
    let env = TestEnv::new("rules-run");
    let out = env.root.join("rule-out.txt");
    let script = env.root.join("rule.sh");
    write_executable(
        &script,
        &format!(
            "#!/bin/sh\n{{\n  echo \"APP=$NOTIHUB_APP\"\n  echo \"SUMMARY=$SUMMARY\"\n  echo \"BODY=$BODY\"\n  echo \"CATEGORY=$CATEGORY\"\n  echo \"URGENCY=$URGENCY\"\n  echo \"ID=$ID\"\n  echo \"DESKTOP=$DESKTOP_ENTRY\"\n  echo \"OLDAPP=${{GLASSOSD_APP-unset}}\"\n  echo \"ARGS=$1|$2|$3|$4|$5|$6\"\n}} > '{}'\n",
            out.display()
        ),
    );
    env.write_config(&format!(
        "[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nLanguage=en\n[Rule env]\nappname=EnvApp\nrun={} %a %s %b %c %u %i\n",
        script.display()
    ));
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;
    let mut hints = hints();
    h_str(&mut hints, "category", "im.received");
    h_str(&mut hints, "desktop-entry", "org.example.Env");
    let id = notify_full(&conn, "EnvApp", 0, "mail-unread", "Sum %x", "Bod", Vec::new(), hints, 0).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    // The shell opens (and truncates) the output before writing, so wait for
    // the complete content rather than mere file existence.
    let deadline = std::time::Instant::now() + Duration::from_millis(3000);
    let text = loop {
        if let Ok(text) = std::fs::read_to_string(&out) {
            if text.contains("ARGS=") && text.ends_with('\n') {
                break text;
            }
        }
        if std::time::Instant::now() > deadline {
            break std::fs::read_to_string(&out).unwrap_or_default();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(text.contains("APP=EnvApp"), "{text}");
    assert!(text.contains("SUMMARY=Sum %x"), "{text}");
    assert!(text.contains("BODY=Bod"), "{text}");
    assert!(text.contains("CATEGORY=im.received"), "{text}");
    assert!(text.contains("URGENCY=1"), "{text}");
    assert!(text.contains(&format!("ID={id}")), "{text}");
    assert!(text.contains("DESKTOP=org.example.Env"), "{text}");
    assert!(text.contains("OLDAPP=unset"), "{text}");
    // %a app, %s raw summary, %b raw body, %c category, %u urgency, %i id
    assert!(text.contains("ARGS=EnvApp|Sum %x|Bod|im.received|1|"), "{text}");
    assert!(text.trim_end().ends_with(&id.to_string()), "{text}");
}

struct FakeLock {
    active: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl FakeLock {
    fn get_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
}

struct FakePower {
    inhibited: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl FakePower {
    fn has_inhibit(&self) -> bool {
        self.inhibited.load(Ordering::SeqCst)
    }
}

async fn fake_watchers(bus: &TestBus) -> (Vec<zbus::Connection>, Arc<AtomicBool>, Arc<AtomicBool>) {
    let lock_active = Arc::new(AtomicBool::new(false));
    let power_busy = Arc::new(AtomicBool::new(false));
    let lock_conn = connect(bus).await;
    lock_conn
        .object_server()
        .at(
            "/org/freedesktop/ScreenSaver",
            FakeLock { active: lock_active.clone() },
        )
        .await
        .unwrap();
    lock_conn.request_name("org.freedesktop.ScreenSaver").await.unwrap();
    let power_conn = connect(bus).await;
    power_conn
        .object_server()
        .at(
            "/org/freedesktop/PowerManagement/Inhibit",
            FakePower { inhibited: power_busy.clone() },
        )
        .await
        .unwrap();
    power_conn.request_name("org.freedesktop.PowerManagement").await.unwrap();
    // Keep both service connections alive for the duration of the test.
    (vec![lock_conn, power_conn], lock_active, power_busy)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watchers_drive_lockscreen_privacy_and_busy_quiet() {
    let env = TestEnv::new("watchers");
    env.write_config(
        "[Modules]\nNotifications=true\n[Notifications]\nTimeout=0\nLanguage=en\nQuietWhileBusy=true\nLockscreenPrivacy=hide\n",
    );
    let bus = TestBus::start(&env);
    let (_keep, lock_active, power_busy) = fake_watchers(&bus).await;
    let (_daemon, handle) = start_daemon_with(&env, &bus, true);
    let conn = connect(&bus).await;

    notify(&conn, "Mail", "Visible", "before lock").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);

    lock_active.store(true, Ordering::SeqCst);
    assert!(wait_snapshot(&handle, |s| s.screen_locked, 4000).await, "ScreenSaver GetActive observed");
    // LockscreenPrivacy=hide: notifications are not displayed while locked.
    notify(&conn, "Secret", "Hidden", "top secret").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let snap = handle.snapshot();
    assert!(
        snap.notifications.iter().all(|n| n.summary != "Hidden"),
        "hidden while locked: {:?}",
        snap.notifications.iter().map(|n| &n.summary).collect::<Vec<_>>()
    );
    lock_active.store(false, Ordering::SeqCst);
    assert!(wait_snapshot(&handle, |s| !s.screen_locked, 4000).await);

    // Busy quiet: notifications arriving while the power-management inhibit
    // is held are not shown; clearing it restores delivery.
    let before = handle.snapshot().history.total;
    power_busy.store(true, Ordering::SeqCst);
    assert!(wait_snapshot(&handle, |s| s.busy_quiet, 4000).await, "PowerManagement.Inhibit observed");
    notify(&conn, "Chat", "Busy", "not now").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let snap = handle.snapshot();
    assert!(snap.notifications.iter().all(|n| n.summary != "Busy"), "busy quiet suppresses:");
    assert!(snap.history.total >= before);
    power_busy.store(false, Ordering::SeqCst);
    assert!(wait_snapshot(&handle, |s| !s.busy_quiet, 4000).await);
    notify(&conn, "Chat", "After", "now ok").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.iter().any(|n| n.summary == "After"), 2000).await);
}

#[test]
fn _assert_handle_is_send_sync() {
    fn assert_send_sync<T: Send + Sync + Clone + 'static>() {}
    assert_send_sync::<DaemonHandle>();
}
