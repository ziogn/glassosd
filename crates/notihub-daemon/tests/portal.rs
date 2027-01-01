// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Portal backend tests on a private dbus-daemon: direct backend (v2),
//! caller restriction, action/default/reply dispatch and relay mode (v1)
//! used when notiHub does not serve org.freedesktop.Notifications.

mod common;

use std::collections::HashMap;
use std::io::{Cursor, Seek, SeekFrom};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use zbus::zvariant::{OwnedValue, Str, Value};

const PORTAL: &str = "org.freedesktop.impl.portal.desktop.notihub";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.impl.portal.Notification";

fn ov_str(s: &str) -> OwnedValue {
    OwnedValue::from(Str::from(s))
}

fn map(pairs: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
    let mut m = HashMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    m
}

#[derive(Clone, Default)]
struct FakeFdo {
    calls: Arc<Mutex<Vec<(String, u32, String, String, String, Vec<String>, HashMap<String, OwnedValue>, i32)>>>,
    closed: Arc<Mutex<Vec<u32>>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl FakeFdo {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        self.calls.lock().unwrap().push((
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints,
            expire_timeout,
        ));
        42
    }

    fn close_notification(&self, id: u32) {
        self.closed.lock().unwrap().push(id);
    }

    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".to_string()]
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        ("fake".into(), "fake".into(), "1".into(), "1.2".into())
    }
}

async fn subscribe_portal_action(conn: &zbus::Connection) -> zbus::MessageStream {
    signal_stream(conn, PORTAL_IFACE, "ActionInvoked", Some(PORTAL_PATH)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_direct_v2_translation_actions_and_caller_gate() {
    let env = TestEnv::new("portal-direct");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;

    // Caller gate: without owning org.freedesktop.portal.Desktop the call is
    // rejected with AccessDenied.
    let intruder = connect(&bus).await;
    let props = map(vec![("title", ov_str("Nope"))]);
    let err = call(
        &intruder,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.App", "p1", props),
    )
    .await
    .expect_err("non-portal caller must be rejected");
    assert!(
        err.to_string().contains("AccessDenied")
            || format!("{err:?}").contains("AccessDenied"),
        "unexpected error: {err}"
    );

    // Own the portal frontend name: calls from this connection are admitted.
    conn.request_name("org.freedesktop.portal.Desktop")
        .await
        .expect("own portal.Desktop name");

    let v = prop_get(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "version").await;
    let v = u32::try_from(v).unwrap();
    assert_eq!(v, 2, "direct backend advertises version 2");
    let opts = prop_get(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "SupportedOptions").await;
    let opts = HashMap::<String, OwnedValue>::try_from(opts).unwrap();
    assert!(opts.contains_key("category"));
    assert!(opts.contains_key("button-purpose"));

    let mut action_sig = subscribe_portal_action(&conn).await;

    let reply_button = map(vec![
        ("action", ov_str("reply1")),
        ("label", ov_str("Reply")),
        ("purpose", ov_str("im.reply-with-text")),
        ("target", ov_str("conv:1")),
    ]);
    let open_button = map(vec![
        ("action", ov_str("open")),
        ("label", ov_str("Open")),
        ("target", ov_str("conv:2")),
    ]);
    let buttons: Vec<HashMap<String, OwnedValue>> = vec![reply_button, open_button];
    let mut props = map(vec![
        ("title", ov_str("<b>Hello</b> <script>x</script>")),
        ("markup-body", ov_str("<i>Line 1</i>\nLine 2")),
        ("priority", ov_str("urgent")),
        ("category", ov_str("im.received")),
        (
            "icon",
            OwnedValue::try_from(Value::from(("themed", vec!["mail-unread", "mail"]))).unwrap(),
        ),
        ("display-hint", OwnedValue::try_from(Value::from(vec!["transient"])).unwrap()),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:3")),
        ("buttons", OwnedValue::try_from(Value::from(buttons)).unwrap()),
    ]);
    props.insert("sound".into(), ov_str("silent"));

    call_ok(
        &conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.App", "p1", props),
    )
    .await;

    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let snap = handle.snapshot();
    let n = &snap.notifications[0];
    // C++ PortalServer only sets desktopEntry=appId; appName stays empty.
    assert_eq!(n.app_name, "");
    assert_eq!(n.desktop_entry, "org.example.App");
    assert_eq!(n.summary, "<b>Hello</b> x");
    // markup-body is sanitised as-is (newlines preserved); only plain body
    // gets newline -> <br> conversion.
    assert!(n.body.contains("<i>Line 1</i>") && n.body.contains("Line 2"), "body: {}", n.body);
    assert_eq!(n.urgency, 2);
    assert_eq!(n.category, "im.received");
    assert_eq!(n.app_icon, "mail-unread");
    assert!(n.inline_reply);
    // UiNotification.actions only lists drawn buttons; the reserved
    // "default" entry is reported separately via has_default_action.
    assert!(n.has_default_action);
    assert_eq!(n.actions.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), vec!["open"]);
    let id = n.id;
    assert!(id & (1 << 31) != 0, "portal ids carry the high bit: {id}");

    // Non-default button: open -> original action "open" with its target.
    handle.invoke_action(id, "open");
    let msg = next_msg(&mut action_sig, 2000).await.expect("portal ActionInvoked");
    let (app, pid, action, params): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!((app.as_str(), pid.as_str(), action.as_str()), ("org.example.App", "p1", "open"));
    assert!(params.len() >= 2, "params: {params:?}");
    assert!(val_contains(&params[0], "conv:2"), "params: {params:?}");
    assert!(val_contains(&params[1], "activation-token") == false);
    // The portal backend owns the card; closing it removes the card from the
    // model and forgets the entry without emitting fdo NotificationClosed
    // (as in C++, the portal itself is the client and gets ActionInvoked).
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);

    // Inline reply: send_reply maps to the reply action + response.
    let props = map(vec![
        ("title", ov_str("Ping")),
        ("body", ov_str("hi")),
        ("buttons", OwnedValue::try_from(Value::from(vec![map(vec![
            ("action", ov_str("reply1")),
            ("label", ov_str("Reply")),
            ("purpose", ov_str("im.reply-with-text")),
        ])])).unwrap()),
    ]);
    call_ok(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "AddNotification", &("org.example.App", "p2", props)).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let id2 = handle.snapshot().notifications[0].id;
    handle.send_reply(id2, "hello back");
    let msg = next_msg(&mut action_sig, 2000).await.expect("reply ActionInvoked");
    let (app, pid, action, params): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!((app.as_str(), pid.as_str(), action.as_str()), ("org.example.App", "p2", "reply1"));
    assert!(params.iter().any(|p| val_contains(p, "hello back")), "params: {params:?}");

    // Activation token + default action: token lands in platformData
    // (second param) and default maps to the configured default action.
    let props = map(vec![
        ("title", ov_str("Default")),
        ("body", ov_str("b")),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:9")),
    ]);
    call_ok(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "AddNotification", &("org.example.App", "p3", props)).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let id3 = handle.snapshot().notifications[0].id;
    handle.activate(id3, "default", Some("token-xyz"));
    let msg = next_msg(&mut action_sig, 2000).await.expect("default ActionInvoked");
    let (app, pid, action, params): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!((app.as_str(), pid.as_str(), action.as_str()), ("org.example.App", "p3", "open"));
    assert!(params.iter().any(|p| val_contains(p, "conv:9")), "params: {params:?}");
    assert!(params.iter().any(|p| val_contains(p, "token-xyz")), "params: {params:?}");

    // RemoveNotification closes the notification and forgets the entry.
    let props = map(vec![("title", ov_str("Bye"))]);
    call_ok(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "AddNotification", &("org.example.App", "p4", props)).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let id4 = handle.snapshot().notifications[0].id;
    assert!(id4 & (1 << 31) != 0);
    call_ok(&conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "RemoveNotification", &("org.example.App", "p4")).await;
    assert!(wait_snapshot(&handle, |s| s.notifications.is_empty(), 2000).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_relay_v1_when_notifications_module_disabled() {
    let env = TestEnv::new("portal-relay");
    env.write_config("[Modules]\nNotifications=false\n");
    let bus = TestBus::start(&env);

    // Fake org.freedesktop.Notifications owner.
    let fake_conn = connect(&bus).await;
    let fake = FakeFdo::default();
    fake_conn
        .object_server()
        .at("/org/freedesktop/Notifications", fake.clone())
        .await
        .unwrap();
    fake_conn
        .request_name_with_flags(
            "org.freedesktop.Notifications",
            zbus::fdo::RequestNameFlags::DoNotQueue.into(),
        )
        .await
        .unwrap();
    // The test's frontend connection owns org.freedesktop.portal.Desktop so
    // the backend admits its calls.
    let front_conn = connect(&bus).await;
    front_conn.request_name("org.freedesktop.portal.Desktop").await.unwrap();

    // Daemon starts successfully even though the notification name is taken,
    // because Notifications are disabled at startup (N5).
    let daemon = notihub_daemon::Daemon::start(daemon_config(&env, &bus, false))
        .expect("daemon must start without claiming org.freedesktop.Notifications");
    let handle = daemon.handle();
    assert!(handle.is_ready());
    let snap = handle.snapshot();
    assert_eq!(snap.config.values.get("Modules").and_then(|m| m.get("Notifications")).map(|s| s.as_str()), Some("false"));
    assert_eq!(snap.config.values.get("Modules").and_then(|m| m.get("NotificationCentre")).map(|s| s.as_str()), Some("false"));

    // OSD/control remain available at the same level.
    handle.show_text_osd("dialog-information", "still here");
    assert!(handle.osd().is_some());

    let v = prop_get(&front_conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "version").await;
    assert_eq!(u32::try_from(v).unwrap(), 1, "relay backend advertises version 1");
    let opts = prop_get(&front_conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "SupportedOptions").await;
    assert!(HashMap::<String, OwnedValue>::try_from(opts).unwrap().is_empty());

    let mut action_sig = subscribe_portal_action(&front_conn).await;
    let reply = map(vec![
        ("action", ov_str("reply1")),
        ("label", ov_str("Reply")),
        ("purpose", ov_str("im.reply-with-text")),
    ]);
    let props = map(vec![
        ("title", ov_str("Relayed")),
        ("body", ov_str("first line\nsecond")),
        ("priority", ov_str("urgent")),
        ("category", ov_str("im.received")),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:1")),
        ("display-hint", OwnedValue::try_from(Value::from(vec!["transient"])).unwrap()),
        (
            "buttons",
            OwnedValue::try_from(Value::from(vec![reply, map(vec![
                ("action", ov_str("open")),
                ("label", ov_str("Open")),
            ])])).unwrap(),
        ),
    ]);
    call_ok(&front_conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "AddNotification", &("org.example.Relay", "p1", props)).await;

    // Wait for the relayed Notify to reach the fake server.
    assert!(wait_until(|| !fake.calls.lock().unwrap().is_empty(), 2000).await);
    {
        let calls = fake.calls.lock().unwrap();
        let (app, replaces, icon, summary, body, actions, hints, timeout) = &calls[0];
        assert_eq!(app, "org.example.Relay");
        assert_eq!(*replaces, 0);
        assert_eq!(icon, "");
        assert_eq!(summary, "Relayed");
        assert_eq!(body, "first line\nsecond");
        assert_eq!(timeout, &-1);
        assert_eq!(actions, &vec!["default".to_string(), String::new(), "reply1".to_string(), "Reply".to_string(), "open".to_string(), "Open".to_string()]);
        assert_eq!(hints.get("desktop-entry").map(|v| val_contains(v, "org.example.Relay")), Some(true));
        assert!(hints.get("transient").is_some());
        assert!(hints.get("urgency").is_some());
        assert!(hints.get("category").is_some());
    }
    assert!(handle.snapshot().notifications.is_empty(), "relay mode must not create local notification cards");

    // A second AddNotification for the same portal id replaces the tracked id.
    // Replacing the same portal id replaces the whole entry (C++
    // PortalServer::addNotification overwrites m_entries[id]), so the
    // replacement carries its own default action again.
    let props2 = map(vec![
        ("title", ov_str("Relayed 2")),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:1")),
    ]);
    call_ok(&front_conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "AddNotification", &("org.example.Relay", "p1", props2)).await;
    assert!(wait_until(|| fake.calls.lock().unwrap().len() == 2, 2000).await);
    assert_eq!(fake.calls.lock().unwrap()[1].1, 42, "replaces_id carries tracked id");

    // ActionInvoked from the notification daemon maps back through the relay.
    fake_conn
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "ActionInvoked",
            &(42u32, "default"),
        )
        .await
        .unwrap();
    let msg = next_msg(&mut action_sig, 2000).await.expect("portal ActionInvoked from relay");
    let (app, pid, action, params): (String, String, String, Vec<OwnedValue>) = msg.body().deserialize().unwrap();
    assert_eq!((app.as_str(), pid.as_str(), action.as_str()), ("org.example.Relay", "p1", "open"));
    assert!(val_contains(&params[0], "conv:1"), "default action target forwarded: {params:?}");

    // RemoveNotification closes the relayed id on the fake server.
    call_ok(&front_conn, PORTAL, PORTAL_PATH, PORTAL_IFACE, "RemoveNotification", &("org.example.Relay", "p1")).await;
    assert!(wait_until(|| !fake.closed.lock().unwrap().is_empty(), 2000).await);
    assert_eq!(fake.closed.lock().unwrap()[0], 42);
    drop(daemon);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notifications_disabled_without_fdo_owner_serves_no_cards() {
    let env = TestEnv::new("notify-off");
    env.write_config("[Modules]\nNotifications=true\n[Notifications]\nEnabled=false\n");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    assert!(handle.is_ready());
    let snap = handle.snapshot();
    assert_eq!(snap.config.values.get("Notifications").and_then(|n| n.get("Enabled")).map(|s| s.as_str()), Some("false"));
    assert_eq!(snap.config.values.get("Modules").and_then(|m| m.get("Osd")).map(|s| s.as_str()), Some("true"));

    let conn = connect(&bus).await;
    // Query NameHasOwner (never call the notification name: that could
    // trigger D-Bus activation of some other daemon).
    let msg = call_ok(
        &conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        &("org.freedesktop.Notifications",),
    )
    .await;
    let (owned,): (bool,) = msg.body().deserialize().unwrap();
    assert!(!owned, "notification service must not be registered");

    // Control still answers.
    let msg = control_call(&conn, "Version", &()).await.unwrap();
    let (ver,): (String,) = msg.body().deserialize().unwrap();
    assert_eq!(ver, notihub_core::VERSION);
}

/// A relay-mode daemon with a fake org.freedesktop.Notifications owner and a
/// frontend connection owning org.freedesktop.portal.Desktop.
struct RelayHarness {
    fake_conn: zbus::Connection,
    fake: FakeFdo,
    front_conn: zbus::Connection,
    _handle: notihub_daemon::DaemonHandle,
    _daemon: notihub_daemon::Daemon,
    _bus: TestBus,
    _env: TestEnv,
}

async fn start_relay(tag: &str) -> RelayHarness {
    let env = TestEnv::new(tag);
    env.write_config("[Modules]\nNotifications=false\n");
    let bus = TestBus::start(&env);

    let fake_conn = connect(&bus).await;
    let fake = FakeFdo::default();
    fake_conn
        .object_server()
        .at("/org/freedesktop/Notifications", fake.clone())
        .await
        .unwrap();
    fake_conn
        .request_name_with_flags(
            "org.freedesktop.Notifications",
            zbus::fdo::RequestNameFlags::DoNotQueue.into(),
        )
        .await
        .unwrap();
    let front_conn = connect(&bus).await;
    front_conn
        .request_name("org.freedesktop.portal.Desktop")
        .await
        .unwrap();
    let daemon = notihub_daemon::Daemon::start(daemon_config(&env, &bus, false))
        .expect("relay daemon must start");
    let handle = daemon.handle();
    assert!(handle.is_ready());
    RelayHarness { fake_conn, fake, front_conn, _handle: handle, _daemon: daemon, _bus: bus, _env: env }
}

fn tiny_png() -> Vec<u8> {
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        1,
        1,
        image::Rgba([255, 0, 0, 255]),
    ));
    let mut cursor = Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .expect("encode png");
    cursor.into_inner()
}

fn make_pipe() -> (OwnedFd, OwnedFd) {
    let mut fds = [0i32; 2];
    let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
    assert_eq!(rc, 0, "pipe failed");
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

fn write_pipe(fd: &OwnedFd, data: &[u8]) {
    let mut off = 0;
    while off < data.len() {
        let n = unsafe {
            libc::write(
                fd.as_raw_fd(),
                data[off..].as_ptr() as *const libc::c_void,
                data.len() - off,
            )
        };
        assert!(n > 0, "pipe write failed: {}", std::io::Error::last_os_error());
        off += n as usize;
    }
}

fn fd_icon(fd: OwnedFd) -> OwnedValue {
    OwnedValue::try_from(Value::from((
        "file-descriptor",
        Value::Fd(zbus::zvariant::Fd::from(fd)),
    )))
    .expect("fd icon variant")
}

const FDO_PATH: &str = "/org/freedesktop/Notifications";
const FDO_IFACE: &str = "org.freedesktop.Notifications";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_relay_rejects_forged_fdo_signals_and_tracks_owner() {
    let h = start_relay("portal-relay-forged").await;
    let mut action_sig = subscribe_portal_action(&h.front_conn).await;
    let props = map(vec![
        ("title", ov_str("Relayed")),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:1")),
    ]);
    call_ok(
        &h.front_conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.Relay", "p1", props),
    )
    .await;
    assert!(wait_until(|| h.fake.calls.lock().unwrap().len() == 1, 2000).await);

    // A connection that does not own org.freedesktop.Notifications must not
    // be able to impersonate the notification daemon (review #6).
    let intruder = connect(&h._bus).await;
    intruder
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActionInvoked", &(42u32, "default"))
        .await
        .unwrap();
    intruder
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActivationToken", &(42u32, "evil-token"))
        .await
        .unwrap();
    intruder
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "NotificationClosed", &(42u32, 2u32))
        .await
        .unwrap();
    assert!(
        next_msg(&mut action_sig, 400).await.is_none(),
        "signals from a non-owner connection must be ignored"
    );

    // The real owner's signal is accepted and carries no forged token.
    h.fake_conn
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActionInvoked", &(42u32, "default"))
        .await
        .unwrap();
    let msg = next_msg(&mut action_sig, 2000)
        .await
        .expect("genuine ActionInvoked must be relayed");
    let (app, pid, action, params): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!(
        (app.as_str(), pid.as_str(), action.as_str()),
        ("org.example.Relay", "p1", "open")
    );
    assert!(val_contains(&params[0], "conv:1"), "params: {params:?}");
    assert!(
        params.iter().all(|p| !val_contains(p, "evil-token")),
        "forged ActivationToken must not be attached: {params:?}"
    );

    // Ownership changes: the previous owner's signals are rejected, the new
    // owner's are accepted.
    h.fake_conn.release_name(FDO_IFACE).await.unwrap();
    intruder
        .request_name_with_flags(FDO_IFACE, zbus::fdo::RequestNameFlags::DoNotQueue.into())
        .await
        .unwrap();
    h.fake_conn
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActionInvoked", &(42u32, "default"))
        .await
        .unwrap();
    assert!(
        next_msg(&mut action_sig, 400).await.is_none(),
        "signals from the previous owner must be ignored"
    );
    intruder
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActionInvoked", &(42u32, "default"))
        .await
        .unwrap();
    let msg = next_msg(&mut action_sig, 2000)
        .await
        .expect("new owner ActionInvoked must be relayed");
    let (app, pid, action, _): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!(
        (app.as_str(), pid.as_str(), action.as_str()),
        ("org.example.Relay", "p1", "open")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_relay_clips_oversized_title_and_body() {
    let h = start_relay("portal-relay-clip").await;
    let long_title = "T".repeat(4096);
    let long_body = "B".repeat(200_000);
    let props = map(vec![
        ("title", ov_str(&long_title)),
        ("body", ov_str(&long_body)),
    ]);
    call_ok(
        &h.front_conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.Big", "big1", props),
    )
    .await;
    assert!(wait_until(|| h.fake.calls.lock().unwrap().len() == 1, 2000).await);
    let calls = h.fake.calls.lock().unwrap();
    let (_, _, _, summary, body, _, _, _) = &calls[0];
    assert!(
        summary.chars().count() <= 1024 && !summary.is_empty(),
        "relay summary not clipped: {} chars",
        summary.chars().count()
    );
    assert!(
        body.chars().count() <= 64 * 1024 && !body.is_empty(),
        "relay body not clipped: {} chars",
        body.chars().count()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_direct_clips_oversized_title_and_body() {
    let env = TestEnv::new("portal-direct-clip");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;
    conn.request_name("org.freedesktop.portal.Desktop")
        .await
        .unwrap();
    let props = map(vec![
        ("title", ov_str(&"T".repeat(2000))),
        ("body", ov_str(&"B".repeat(70_000))),
    ]);
    call_ok(
        &conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.Big", "big1", props),
    )
    .await;
    assert!(wait_snapshot(&handle, |s| s.notifications.len() == 1, 2000).await);
    let snap = handle.snapshot();
    let n = &snap.notifications[0];
    assert!(
        n.summary.chars().count() <= 1024 && !n.summary.is_empty(),
        "portal summary not clipped: {} chars",
        n.summary.chars().count()
    );
    assert!(
        n.body.chars().count() <= 64 * 1024 && n.body.chars().count() > 60_000,
        "portal body not clipped: {} chars",
        n.body.chars().count()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_direct_reads_non_seekable_pipe_and_rewinds_file_fd_icons() {
    let env = TestEnv::new("portal-fd-icons");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;
    conn.request_name("org.freedesktop.portal.Desktop")
        .await
        .unwrap();
    let png = tiny_png();

    // Non-seekable pipe: icon bytes must be drained before parsing.
    let (read_end, write_end) = make_pipe();
    write_pipe(&write_end, &png);
    drop(write_end);
    let props = map(vec![
        ("title", ov_str("Pipe icon")),
        ("icon", fd_icon(read_end)),
    ]);
    call_ok(
        &conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.Fd", "pipe1", props),
    )
    .await;
    assert!(
        wait_snapshot(
            &handle,
            |s| s
                .notifications
                .iter()
                .any(|n| n.desktop_entry == "org.example.Fd" && n.has_image),
            3000,
        )
        .await,
        "icon read from a non-seekable pipe must decode: {:?}",
        handle
            .snapshot()
            .notifications
            .iter()
            .map(|n| (n.desktop_entry.clone(), n.has_image))
            .collect::<Vec<_>>()
    );

    // Regular file left at EOF: reading must rewind instead of returning
    // zero bytes.
    let icon_path = env.root.join("icon.png");
    std::fs::write(&icon_path, &png).unwrap();
    let mut file = std::fs::File::open(&icon_path).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    let file_fd: OwnedFd = file.into();
    let props = map(vec![
        ("title", ov_str("File icon")),
        ("icon", fd_icon(file_fd)),
    ]);
    call_ok(
        &conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.FdFile", "file1", props),
    )
    .await;
    assert!(
        wait_snapshot(
            &handle,
            |s| s
                .notifications
                .iter()
                .any(|n| n.desktop_entry == "org.example.FdFile" && n.has_image),
            3000,
        )
        .await,
        "file fd positioned at EOF must be rewound before reading: {:?}",
        handle
            .snapshot()
            .notifications
            .iter()
            .map(|n| (n.desktop_entry.clone(), n.has_image))
            .collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_relay_reads_pipe_fd_icon_into_image_data_hint() {
    let h = start_relay("portal-relay-fd-icon").await;
    let png = tiny_png();
    let (read_end, write_end) = make_pipe();
    write_pipe(&write_end, &png);
    drop(write_end);
    let props = map(vec![
        ("title", ov_str("Pipe relay icon")),
        ("icon", fd_icon(read_end)),
    ]);
    call_ok(
        &h.front_conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.RelayFd", "fd1", props),
    )
    .await;
    assert!(wait_until(|| h.fake.calls.lock().unwrap().len() == 1, 3000).await);
    let calls = h.fake.calls.lock().unwrap();
    let (_, _, _, _, _, _, hints, _) = &calls[0];
    assert!(
        hints.contains_key("image-data"),
        "relayed pipe icon must become an image-data hint: {:?}",
        hints.keys().collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_direct_blocking_fd_does_not_stall_daemon() {
    let env = TestEnv::new("portal-fd-blocking");
    let bus = TestBus::start(&env);
    let (_daemon, handle) = start_daemon(&env, &bus);
    let conn = connect(&bus).await;
    conn.request_name("org.freedesktop.portal.Desktop")
        .await
        .unwrap();

    // Keep the write end open and write nothing: the descriptor blocks until
    // the read timeout.
    let (read_end, _write_end) = make_pipe();
    let props = map(vec![
        ("title", ov_str("Blocked fd")),
        ("icon", fd_icon(read_end)),
    ]);
    let portal_call = {
        let conn = conn.clone();
        tokio::spawn(async move {
            call_ok(
                &conn,
                PORTAL,
                PORTAL_PATH,
                PORTAL_IFACE,
                "AddNotification",
                &("org.example.Block", "block1", props),
            )
            .await;
        })
    };
    tokio::time::sleep(Duration::from_millis(250)).await;

    // While the portal handler is stuck reading the fd, the daemon's D-Bus
    // workers and state lock must stay responsive.
    let other = connect(&bus).await;
    let started = Instant::now();
    let fast_id = tokio::time::timeout(
        Duration::from_secs(1),
        notify(&other, "org.example.Fast", "Fast", "still responsive"),
    )
    .await
    .expect("daemon stalled while reading a blocking portal fd");
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "Notify took {:?} while a portal fd was blocking",
        started.elapsed()
    );
    assert_ne!(fast_id, 0);

    tokio::time::timeout(Duration::from_secs(4), portal_call)
        .await
        .expect("blocking fd read must be bounded")
        .expect("portal call task panicked");
    assert!(
        wait_snapshot(
            &handle,
            |s| s
                .notifications
                .iter()
                .any(|n| n.desktop_entry == "org.example.Block" && !n.has_image),
            2000,
        )
        .await,
        "timed-out fd read must still deliver the notification without an image"
    );

    let after = Instant::now();
    let _ = tokio::time::timeout(
        Duration::from_secs(1),
        notify(&other, "org.example.After", "After", "still alive"),
    )
    .await
    .expect("daemon unresponsive after blocking fd read");
    assert!(after.elapsed() < Duration::from_secs(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_relay_ready_after_signal_subscription() {
    // #16: once the daemon reports ready in relay mode, its FDO signal
    // subscription must already be installed so the first notification's
    // ActionInvoked is not lost.
    let h = start_relay("portal-relay-ready-sub").await;
    let mut action_sig = subscribe_portal_action(&h.front_conn).await;
    let props = map(vec![
        ("title", ov_str("ReadyRelay")),
        ("default-action", ov_str("open")),
        ("default-action-target", ov_str("conv:ready")),
    ]);
    call_ok(
        &h.front_conn,
        PORTAL,
        PORTAL_PATH,
        PORTAL_IFACE,
        "AddNotification",
        &("org.example.Ready", "r1", props),
    )
    .await;
    assert!(wait_until(|| h.fake.calls.lock().unwrap().len() == 1, 2000).await);
    h.fake_conn
        .emit_signal(None::<&str>, FDO_PATH, FDO_IFACE, "ActionInvoked", &(42u32, "default"))
        .await
        .unwrap();
    let msg = next_msg(&mut action_sig, 2000)
        .await
        .expect("ActionInvoked must be subscribed before the relay becomes ready");
    let (app, pid, action, _): (String, String, String, Vec<OwnedValue>) =
        msg.body().deserialize().unwrap();
    assert_eq!(
        (app.as_str(), pid.as_str(), action.as_str()),
        ("org.example.Ready", "r1", "open")
    );
}
