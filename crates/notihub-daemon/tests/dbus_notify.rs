// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! D-Bus notification server tests on a private dbus-daemon.

mod common;

use std::collections::HashMap;

use common::*;
use notihub_daemon::DaemonHandle;
use zbus::zvariant::OwnedValue;

const NOTIFY: &str = "org.freedesktop.Notifications";
const NOTIFY_PATH: &str = "/org/freedesktop/Notifications";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_info_capabilities_and_notify_close() {
    let env = TestEnv::new("info");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    let msg = call_ok(&conn, NOTIFY, NOTIFY_PATH, NOTIFY, "GetServerInformation", &()).await;
    let (app, vendor, version, spec): (String, String, String, String) =
        msg.body().deserialize().unwrap();
    assert_eq!(app, "notiHub");
    assert_eq!(vendor, "notihub");
    assert_eq!(version, notihub_core::VERSION);
    assert_eq!(spec, "1.2");

    let msg = call_ok(&conn, NOTIFY, NOTIFY_PATH, NOTIFY, "GetCapabilities", &()).await;
    let (caps,): (Vec<String>,) = msg.body().deserialize().unwrap();
    assert_eq!(
        caps,
        vec![
            "body",
            "body-markup",
            "actions",
            "icon-static",
            "persistence",
            "x-kde-display-appname",
            "x-dunst-stack-tag",
            "x-canonical-private-synchronous",
            "inline-reply",
        ]
    );

    let mut closed = signal_stream(&conn, NOTIFY, "NotificationClosed", Some(NOTIFY_PATH)).await;
    let id = notify(&conn, "org.example.App", "Hello", "World").await;
    assert_eq!(id, 1);
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    {
        let snap = handle.snapshot();
        let n = &snap.notifications[0];
        assert_eq!(n.id, 1);
        assert_eq!(n.app_name, "org.example.App");
        assert_eq!(n.raw_summary, "Hello");
        assert_eq!(n.raw_body, "World");
        assert_eq!(snap.version, notihub_core::VERSION);
    }

    close_notification(&conn, id).await;
    let msg = next_msg(&mut closed, 2000).await.expect("NotificationClosed");
    let (cid, reason): (u32, u32) = msg.body().deserialize().unwrap();
    assert_eq!(cid, 1);
    assert_eq!(reason, 3, "CloseNotification uses Closed(3)");
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);

    // DismissAll via the control interface closes the remaining notification.
    let id2 = notify(&conn, "app2", "Second", "Body").await;
    assert_eq!(id2, 2);
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let msg = control_call(&conn, "DismissAll", &()).await.unwrap();
    let (dismissed,): (i32,) = msg.body().deserialize().unwrap();
    assert_eq!(dismissed, 1);
    let msg = next_msg(&mut closed, 2000).await.expect("NotificationClosed");
    let (cid, reason): (u32, u32) = msg.body().deserialize().unwrap();
    assert_eq!(cid, 2);
    assert_eq!(reason, 2, "DismissAll uses Dismissed(2)");
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actions_tokens_reply_and_inline_reply() {
    let env = TestEnv::new("actions");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    let mut action_sig = signal_stream(&conn, NOTIFY, "ActionInvoked", Some(NOTIFY_PATH)).await;
    let mut token_sig = signal_stream(&conn, NOTIFY, "ActivationToken", Some(NOTIFY_PATH)).await;
    let mut closed_sig = signal_stream(&conn, NOTIFY, "NotificationClosed", Some(NOTIFY_PATH)).await;
    let mut replied_sig = signal_stream(&conn, NOTIFY, "NotificationReplied", Some(NOTIFY_PATH)).await;

    let id = notify_full(
        &conn,
        "org.example.App",
        0,
        "",
        "Task",
        "Body",
        vec!["open".into(), "Open".into(), "snooze".into(), "Snooze".into()],
        hints(),
        0,
    )
    .await;
    assert_eq!(id, 1);
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    {
        let snap = handle.snapshot();
        let n = &snap.notifications[0];
        assert_eq!(n.actions.len(), 2);
        assert_eq!(n.actions[0].key, "open");
        assert_eq!(n.actions[0].label, "Open");
    }

    // Activation token is emitted before ActionInvoked and the close.
    handle.activate(id, "open", Some("activation-token-42"));
    let msg = next_msg(&mut token_sig, 2000).await.expect("ActivationToken");
    let (tid, token): (u32, String) = msg.body().deserialize().unwrap();
    assert_eq!(tid, id);
    assert_eq!(token, "activation-token-42");
    let msg = next_msg(&mut action_sig, 2000).await.expect("ActionInvoked");
    let (aid, key): (u32, String) = msg.body().deserialize().unwrap();
    assert_eq!(aid, id);
    assert_eq!(key, "open");
    let msg = next_msg(&mut closed_sig, 2000).await.expect("NotificationClosed");
    let (cid, reason): (u32, u32) = msg.body().deserialize().unwrap();
    assert_eq!(cid, id);
    assert_eq!(reason, 2);
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);

    // Inline reply with KDE reply hints.
    let mut hints = hints();
    h_str(&mut hints, "x-kde-reply-placeholder-text", "Type here");
    h_str(&mut hints, "x-kde-reply-submit-button-text", "Post");
    let id = notify_full(
        &conn,
        "org.example.Chat",
        0,
        "",
        "Alice",
        "Hi",
        vec!["inline-reply".into(), "Send".into()],
        hints,
        0,
    )
    .await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    {
        let snap = handle.snapshot();
        let n = &snap.notifications[0];
        assert!(n.inline_reply);
        assert_eq!(n.reply_placeholder, "Type here");
        assert_eq!(n.reply_submit_text, "Post");
    }
    handle.reply(id, "On my way");
    let msg = next_msg(&mut replied_sig, 2000).await.expect("NotificationReplied");
    let (rid, text): (u32, String) = msg.body().deserialize().unwrap();
    assert_eq!(rid, id);
    assert_eq!(text, "On my way");
    let msg = next_msg(&mut closed_sig, 2000).await.expect("NotificationClosed");
    let (cid, reason): (u32, u32) = msg.body().deserialize().unwrap();
    assert_eq!(cid, id);
    assert_eq!(reason, 2);

    // Sending an empty reply is ignored by the model.
    let id = notify(&conn, "chat", "Empty reply", "body").await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    handle.reply(id, "");
    assert!(handle.snapshot().notifications.iter().any(|n| n.id == id));
    handle.dismiss(id);
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hints_markup_limits_replaces_and_caps() {
    let env = TestEnv::new("hints");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    let mut hint_map = hints();
    h_i32(&mut hint_map, "urgency", 2);
    h_str(&mut hint_map, "category", "im.received");
    h_str(&mut hint_map, "x-dunst-stack-tag", "tag-1");
    h_i32(&mut hint_map, "value", 150);
    let long_summary = format!("<b>{}</b><script>x</script>", "A".repeat(2000));
    let long_body = format!("<i>ok</i><script>bad()</script>{}", "B".repeat(70_000));
    let id = notify_full(
        &conn,
        "org.example.Long",
        0,
        "",
        &long_summary,
        &long_body,
        Vec::new(),
        hint_map,
        -1,
    )
    .await;
    assert_eq!(id, 1);
    // Critical urgency with -1 timeout selects the critical timeout (0).
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    {
        let snap = handle.snapshot();
        let n = &snap.notifications[0];
        assert!(n.raw_summary.chars().count() <= 1024);
        assert!(!n.raw_summary.contains("<script>"));
        assert!(n.raw_summary.contains("<b>"));
        assert!(n.raw_body.chars().count() <= 64 * 1024);
        assert!(!n.raw_body.contains("<script>"));
        assert!(n.raw_body.contains("bad()"));
        assert_eq!(n.urgency, 2);
        assert_eq!(n.category, "im.received");
        assert_eq!(n.stack_tag, "tag-1");
        assert_eq!(n.progress_value, 100);
        assert_eq!(n.timeout_ms, 0);
    }

    // Actions are capped at 8 drawn actions; default is kept but not counted.
    let mut actions = vec!["default".to_string(), "Open".to_string()];
    for i in 0..10 {
        actions.push(format!("a{i}"));
        actions.push(format!("Action {i}"));
    }
    let id2 = notify_full(&conn, "app", 0, "", "Many actions", "", actions, hints(), 0).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 2, 2000).await);
    {
        let snap = handle.snapshot();
        let n = snap.notifications.iter().find(|n| n.id == id2).unwrap();
        assert!(n.has_default_action);
        assert_eq!(n.actions.len(), 8);
        assert_eq!(n.actions[0].key, "a0");
    }

    // Replaces id: same live id is reused, unknown/portal ids mint a new id.
    let rep = notify_full(&conn, "app", id2, "", "Replaced", "", Vec::new(), hints(), 5000).await;
    assert_eq!(rep, id2);
    assert!(wait_snapshot(
        &handle,
        |s| s.notifications.iter().any(|n| n.id == id2 && n.raw_summary == "Replaced"),
        2000
    )
    .await);
    let unknown = notify_full(&conn, "app", 9999, "", "Unknown replace", "", Vec::new(), hints(), 5000).await;
    assert_ne!(unknown, 9999);
    assert!(!notihub_core::notification::is_portal_id(unknown));
    let portal_like = (1u32 << 31) | 7;
    let fresh = notify_full(&conn, "app", portal_like, "", "Portal replace", "", Vec::new(), hints(), 5000).await;
    assert_ne!(fresh, portal_like);
    assert!(!notihub_core::notification::is_portal_id(fresh));
    // Replacing a closed notification mints a new one.
    handle.close(id);
    assert!(wait_snapshot(&handle, |s| !s.notifications.iter().any(|n| n.id == id), 2000).await);
    let again = notify_full(&conn, "app", id, "", "After close", "", Vec::new(), hints(), 5000).await;
    assert_ne!(again, id);

    // Empty summary and body is rejected silently with Closed(Expired=1).
    let mut closed = signal_stream(&conn, NOTIFY, "NotificationClosed", Some(NOTIFY_PATH)).await;
    let empty = notify_full(&conn, "app", 0, "", "", "", Vec::new(), hints(), 5000).await;
    let msg = next_msg(&mut closed, 2000).await.expect("Cold closed");
    let (cid, reason): (u32, u32) = msg.body().deserialize().unwrap();
    assert_eq!(cid, empty);
    assert_eq!(reason, 1);
    assert!(!handle.snapshot().notifications.iter().any(|n| n.id == empty));
}

fn inhibitor_hints() -> HashMap<String, OwnedValue> {
    hints()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inhibit_uninhibit_and_service_owner_cleanup() {
    let env = TestEnv::new("inhibit");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon_with(&env, &bus, true);
    let a = connect(&bus).await;
    let b = connect(&bus).await;
    // Let the watchers subscribe to NameOwnerChanged before inhibiting.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;

    let mut props = signal_stream(
        &a,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        Some(NOTIFY_PATH),
    )
    .await;

    let msg = call_ok(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibit", &("app", "reason", inhibitor_hints())).await;
    let (cookie,): (u32,) = msg.body().deserialize().unwrap();
    assert_eq!(cookie, 1);
    let inhibited = prop_get(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibited").await;
    assert!(ov_bool(&inhibited));
    assert!(wait_snapshot(&handle, |s| s.inhibited, 1000).await);

    let msg = next_msg(&mut props, 2000).await.expect("PropertiesChanged");
    let (iface, changed, invalidated): (String, HashMap<String, OwnedValue>, Vec<String>) =
        msg.body().deserialize().unwrap();
    assert_eq!(iface, NOTIFY);
    assert!(invalidated.is_empty());
    assert!(ov_bool(changed.get("Inhibited").expect("Inhibited changed")));

    // A different caller cannot release another service's inhibition.
    call_ok(&b, NOTIFY, NOTIFY_PATH, NOTIFY, "UnInhibit", &(cookie,)).await;
    assert!(ov_bool(&prop_get(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibited").await));

    call_ok(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "UnInhibit", &(cookie,)).await;
    assert!(!ov_bool(&prop_get(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibited").await));
    assert!(wait_snapshot(&handle, |s| !s.inhibited, 1000).await);
    let msg = next_msg(&mut props, 2000).await.expect("PropertiesChanged");
    let (_, changed, _): (String, HashMap<String, OwnedValue>, Vec<String>) =
        msg.body().deserialize().unwrap();
    assert!(!ov_bool(changed.get("Inhibited").unwrap()));

    // Re-inhibit, then drop the owning connection: the inhibition is removed.
    let msg = call_ok(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibit", &("app", "reason", inhibitor_hints())).await;
    let (cookie2,): (u32,) = msg.body().deserialize().unwrap();
    assert_eq!(cookie2, 2);
    assert!(ov_bool(&prop_get(&a, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibited").await));
    a.close().await.unwrap();
    let cleared = wait_until(
        || !handle.snapshot().inhibited,
        3000,
    )
    .await;
    assert!(cleared, "inhibition must be removed when the caller leaves the bus");
    assert!(!ov_bool(&prop_get(&b, NOTIFY, NOTIFY_PATH, NOTIFY, "Inhibited").await));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urgency_uses_exact_u64_values_and_falls_back_to_normal() {
    let env = TestEnv::new("urgency-u64");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    // Only exact 0/1/2 map to Low/Normal/Critical. Any other u64, including
    // values whose low 32 bits would otherwise look like 0 or 2, is Normal (#43).
    let cases: [(u64, i32); 6] = [
        (0, 0),
        (1, 1),
        (2, 2),
        (3, 1),
        (0x0000_0001_0000_0002, 1),
        (0x0000_0001_0000_0000, 1),
    ];
    for (index, (raw, expected)) in cases.iter().enumerate() {
        let mut hint_map = hints();
        let value = OwnedValue::try_from(zbus::zvariant::Value::U64(*raw)).unwrap();
        hint_map.insert("urgency".to_string(), value);
        let id = notify_full(
            &conn,
            "org.example.Urgency",
            0,
            "",
            &format!("urgency-{index}"),
            "body",
            Vec::new(),
            hint_map,
            5000,
        )
        .await;
        let found = wait_snapshot(&handle, |s| s.notifications.iter().any(|n| n.id == id), 2000).await;
        assert!(found, "notification {id} missing");
        let snap = handle.snapshot();
        let n = snap.notifications.iter().find(|n| n.id == id).unwrap();
        assert_eq!(n.urgency, *expected, "raw urgency {raw:#x} mapped incorrectly");
        handle.dismiss(id);
        assert!(wait_snapshot(&handle, |s| s.notifications.iter().all(|n| n.id != id), 2000).await);
    }
}
