// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared test harness: private `dbus-daemon`, temporary HOME/XDG tree and
//! typed D-Bus helpers. Nothing here touches the real session bus or the
//! user's real configuration.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use notihub_daemon::{Daemon, DaemonConfig, DaemonHandle, UISnapshot};
use zbus::zvariant::{OwnedValue, Str, Value};
use zbus::{Connection, MatchRule, Message, MessageStream};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TestEnv {
    pub root: PathBuf,
    pub home: PathBuf,
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub cache_home: PathBuf,
    pub runtime: PathBuf,
}

impl TestEnv {
    pub fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "notihub-daemon-test-{}-{}-{tag}",
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let config_home = root.join("config");
        let data_home = root.join("data");
        let cache_home = root.join("cache");
        let runtime = root.join("runtime");
        for d in [&home, &config_home, &data_home, &cache_home, &runtime] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { root, home, config_home, data_home, cache_home, runtime }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_home.join("notihubrc")
    }

    pub fn history_file(&self) -> PathBuf {
        self.data_home.join("notihub").join("history.json")
    }

    pub fn write_config(&self, text: &str) {
        std::fs::write(self.config_file(), text).unwrap();
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A private session bus owned by one test.
pub struct TestBus {
    child: Child,
    pub address: String,
}

impl TestBus {
    pub fn start(env: &TestEnv) -> Self {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .env("XDG_RUNTIME_DIR", &env.runtime)
            .env("HOME", &env.home)
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon must be installed");
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut address = String::new();
        reader.read_line(&mut address).unwrap();
        let address = address.trim().to_string();
        assert!(address.starts_with("unix:"), "unexpected bus address: {address:?}");
        Self { child, address }
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn daemon_config(env: &TestEnv, bus: &TestBus, watchers: bool) -> DaemonConfig {
    DaemonConfig {
        migrate: false,
        log_to_file: false,
        log_path: None,
        bus_address: Some(bus.address.clone()),
        user_config_path: Some(env.config_file()),
        system_config_path: Some(env.config_home.join("system-notihubrc")),
        history_path: Some(env.history_file()),
        snooze_path: Some(env.data_home.join("notihub").join("snoozed.json")),
        legacy_state_path: Some(env.config_home.join("notihub").join("legacy-hints.json")),
        legacy_notices: Some(Vec::new()),
        enable_watchers: watchers,
        enable_sound: false,
        watch_config_file: false,
    }
}

pub fn start_daemon(env: &TestEnv, bus: &TestBus) -> (Daemon, DaemonHandle) {
    start_daemon_with(env, bus, false)
}

pub fn start_daemon_with(env: &TestEnv, bus: &TestBus, watchers: bool) -> (Daemon, DaemonHandle) {
    let daemon = Daemon::start(daemon_config(env, bus, watchers)).expect("daemon should start");
    let handle = daemon.handle();
    assert!(handle.is_ready());
    (daemon, handle)
}

pub async fn connect(bus: &TestBus) -> Connection {
    zbus::connection::Builder::address(bus.address.as_str())
        .expect("valid address")
        .build()
        .await
        .expect("connect to private bus")
}

pub async fn call<B>(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<Message>
where
    B: serde::Serialize + zbus::zvariant::Type,
{
    conn.call_method(Some(dest), path, Some(iface), method, body).await
}

pub async fn call_ok<B>(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> Message
where
    B: serde::Serialize + zbus::zvariant::Type,
{
    call(conn, dest, path, iface, method, body)
        .await
        .unwrap_or_else(|e| panic!("call {dest} {path} {iface}.{method} failed: {e}"))
}

pub async fn signal_stream(
    conn: &Connection,
    iface: &str,
    member: &str,
    path: Option<&str>,
) -> MessageStream {
    let mut b = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(iface)
        .unwrap()
        .member(member)
        .unwrap();
    if let Some(p) = path {
        b = b.path(p).unwrap();
    }
    MessageStream::for_match_rule(b.build(), conn, Some(128))
        .await
        .expect("subscribe to signal")
}

pub async fn next_msg(stream: &mut MessageStream, ms: u64) -> Option<Message> {
    tokio::time::timeout(Duration::from_millis(ms), stream.next())
        .await
        .ok()
        .flatten()
        .and_then(|r| r.ok())
}

pub async fn wait_until(mut cond: impl FnMut() -> bool, ms: u64) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_millis(ms);
    loop {
        if cond() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub async fn wait_snapshot(
    handle: &DaemonHandle,
    mut pred: impl FnMut(&UISnapshot) -> bool,
    ms: u64,
) -> bool {
    wait_until(|| pred(&handle.snapshot()), ms).await
}

pub fn hints() -> HashMap<String, OwnedValue> {
    HashMap::new()
}

pub fn h_str(map: &mut HashMap<String, OwnedValue>, key: &str, value: &str) {
    map.insert(key.to_string(), OwnedValue::from(Str::from(value)));
}

pub fn h_i32(map: &mut HashMap<String, OwnedValue>, key: &str, value: i32) {
    map.insert(key.to_string(), OwnedValue::from(value));
}

pub fn h_bool(map: &mut HashMap<String, OwnedValue>, key: &str, value: bool) {
    map.insert(key.to_string(), OwnedValue::from(value));
}

pub async fn notify_full(
    conn: &Connection,
    app: &str,
    replaces: u32,
    icon: &str,
    summary: &str,
    body: &str,
    actions: Vec<String>,
    hints: HashMap<String, OwnedValue>,
    timeout: i32,
) -> u32 {
    let msg = call_ok(
        conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        &(app, replaces, icon, summary, body, actions, hints, timeout),
    )
    .await;
    let (id,): (u32,) = msg.body().deserialize().unwrap();
    id
}

pub async fn notify(conn: &Connection, app: &str, summary: &str, body: &str) -> u32 {
    notify_full(conn, app, 0, "", summary, body, Vec::new(), hints(), 5000).await
}

pub async fn close_notification(conn: &Connection, id: u32) {
    call_ok(
        conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "CloseNotification",
        &(id,),
    )
    .await;
}

pub async fn control_call(
    conn: &Connection,
    method: &str,
    body: &(impl serde::Serialize + zbus::zvariant::Type),
) -> zbus::Result<Message> {
    call(
        conn,
        "org.notihub.Daemon",
        "/Control",
        "org.notihub.Control",
        method,
        body,
    )
    .await
}

pub async fn prop_get(conn: &Connection, dest: &str, path: &str, iface: &str, prop: &str) -> OwnedValue {
    let msg = call_ok(
        conn,
        dest,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        &(iface, prop),
    )
    .await;
    msg.body().deserialize().unwrap()
}

pub fn ov_bool(v: &OwnedValue) -> bool {
    bool::try_from(v.clone()).expect("bool value")
}

pub fn val_contains(value: &Value<'_>, needle: &str) -> bool {
    match value {
        Value::Str(s) => s.as_str() == needle,
        Value::Value(inner) => val_contains(inner, needle),
        Value::Array(a) => a.inner().iter().any(|v| val_contains(v, needle)),
        Value::Dict(d) => d.iter().any(|(k, v)| val_contains(k, needle) || val_contains(v, needle)),
        Value::Structure(s) => s.fields().iter().any(|v| val_contains(v, needle)),
        _ => false,
    }
}

pub fn unique_name() -> &'static str {
    "org.freedesktop.Notifications"
}
