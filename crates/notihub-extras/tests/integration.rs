// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration tests against a private dbus-daemon with minimal mock
//! StatusNotifierWatcher and KGlobalAccel services. Tests are skipped when
//! `dbus-daemon` is not installed.

use std::process::Command;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notihub_extras::osd::{OsdCallback, OsdError, OsdEvent, OsdMonitor};
use notihub_extras::shortcuts::{
    ShortcutCallback, ShortcutEvent, ShortcutService, KGE_INTERFACE, KGE_PATH, KGE_SERVICE,
};
use notihub_extras::tray::{
    TrayAction, TrayCallback, TrayConfig, TrayHandle, TrayService, ITEM_PATH, MENU_ID_CLEAR,
    MENU_ID_DND, MENU_ID_OPEN, MENU_INTERFACE, MENU_PATH, SNI_INTERFACE, WATCHER_PATH,
    WATCHER_SERVICE,
};
use notihub_extras::Lang;
use zbus::blocking::connection::Builder as BlockingBuilder;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

struct TestBus {
    address: String,
    pid: u32,
}

impl TestBus {
    fn start() -> Option<Self> {
        let output = Command::new("dbus-daemon")
            .args(["--session", "--fork", "--print-address=1", "--print-pid=1"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut lines = stdout.lines();
        let address = lines.next()?.trim().to_string();
        let pid = lines.next()?.trim().parse().ok()?;
        Some(Self { address, pid })
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.pid.to_string()).status();
    }
}

fn connect(address: &str) -> Connection {
    BlockingBuilder::address(address)
        .expect("valid bus address")
        .method_timeout(Duration::from_secs(2))
        .build()
        .expect("connect to private bus")
}

fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut predicate: F) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    predicate()
}

struct MockWatcher {
    registered: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl MockWatcher {
    #[zbus(name = "RegisterStatusNotifierItem")]
    fn register_status_notifier_item(&self, service: String) {
        self.registered.lock().unwrap().push(service);
    }
}

#[derive(Default)]
struct MockKgeState {
    registrations: Vec<Vec<String>>,
    shortcuts: Vec<(Vec<String>, Vec<i32>, u32)>,
}

struct MockKge {
    state: Arc<Mutex<MockKgeState>>,
}

#[zbus::interface(name = "org.kde.KGlobalAccel")]
impl MockKge {
    #[zbus(name = "doRegister")]
    fn do_register(&self, action_id: Vec<String>) {
        self.state.lock().unwrap().registrations.push(action_id);
    }

    #[zbus(name = "setShortcut")]
    fn set_shortcut(&self, action_id: Vec<String>, keys: Vec<i32>, flags: u32) -> Vec<i32> {
        self.state
            .lock()
            .unwrap()
            .shortcuts
            .push((action_id, keys.clone(), flags));
        keys
    }
}

fn tray_clicked(client: &Connection, service: &str, id: i32) {
    client
        .call_method(
            Some(service),
            MENU_PATH,
            Some(MENU_INTERFACE),
            "Event",
            &(id, "clicked", OwnedValue::from(false), 0u32),
        )
        .expect("dbusmenu Event");
}

#[test]
fn tray_dbus_integration_registers_serves_menu_and_updates_icon() {
    let Some(bus) = TestBus::start() else {
        eprintln!("dbus-daemon unavailable; skipping tray integration test");
        return;
    };
    let (tx, rx) = mpsc::channel();
    let handle_slot: Arc<Mutex<Option<TrayHandle>>> = Arc::new(Mutex::new(None));
    let callback: TrayCallback = {
        let handle_slot = handle_slot.clone();
        Arc::new(move |action| {
            // A realistic daemon callback updates the tray handle from the
            // D-Bus dispatch thread; this must not panic or deadlock.
            if let Some(handle) = handle_slot.lock().unwrap().clone() {
                if let TrayAction::ToggleDnd(dnd) = action {
                    handle.set_dnd(dnd);
                }
            }
            let _ = tx.send(action);
        })
    };
    let service = TrayService::start_at(
        Some(&bus.address),
        TrayConfig {
            dnd: false,
            unread: 2,
            total: 5,
            badge_enabled: true,
            lang: Lang::En,
        },
        callback,
        Duration::from_millis(50),
    )
    .expect("start tray on private bus");
    let handle: TrayHandle = service.handle();
    *handle_slot.lock().unwrap() = Some(handle.clone());
    let name = handle.service_name().to_string();
    assert!(name.starts_with("org.kde.StatusNotifierItem-"));

    // Start the watcher only after the tray; the retry thread must register.
    let registered = Arc::new(Mutex::new(Vec::new()));
    let watcher_conn = BlockingBuilder::address(bus.address.as_str())
        .expect("valid bus address")
        .method_timeout(Duration::from_secs(2))
        .serve_at(
            WATCHER_PATH,
            MockWatcher {
                registered: registered.clone(),
            },
        )
        .expect("serve mock watcher")
        .name(WATCHER_SERVICE)
        .expect("watcher service name")
        .build()
        .expect("connect mock watcher");
    assert!(
        wait_until(Duration::from_secs(3), || {
            registered.lock().unwrap().iter().any(|s| s == &name)
        }),
        "tray should retry and register with the watcher; registered={:?}",
        registered.lock().unwrap()
    );

    let client = connect(&bus.address);
    let item: Proxy = Proxy::new(&client, name.as_str(), ITEM_PATH, SNI_INTERFACE).unwrap();
    let icon: String = item.get_property("IconName").unwrap();
    assert_eq!(icon, "notification-active");
    let id: String = item.get_property("Id").unwrap();
    assert_eq!(id, "notihub");
    let menu: OwnedObjectPath = item.get_property("Menu").unwrap();
    assert_eq!(menu.as_str(), MENU_PATH);
    let category: String = item.get_property("Category").unwrap();
    assert_eq!(category, "SystemServices");

    let menu_proxy: Proxy = Proxy::new(&client, name.as_str(), MENU_PATH, MENU_INTERFACE).unwrap();
    let version: u32 = menu_proxy.get_property("Version").unwrap();
    assert_eq!(version, 3);

    let layout_reply = client
        .call_method(
            Some(name.as_str()),
            MENU_PATH,
            Some(MENU_INTERFACE),
            "GetLayout",
            &(0i32, -1i32, Vec::<String>::new()),
        )
        .expect("GetLayout succeeds");
    let layout_fields = layout_reply.body().deserialize::<(
        u32,
        (i32, std::collections::HashMap<String, OwnedValue>, Vec<OwnedValue>),
    )>();
    assert!(
        layout_fields.is_ok(),
        "GetLayout shape: {:?}",
        layout_reply.body().signature()
    );

    // DND click: requested state is the inverse of current state (false -> true).
    tray_clicked(&client, &name, MENU_ID_DND);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), TrayAction::ToggleDnd(true));
    handle.set_dnd(true);
    // zbus caches proxy properties; build a fresh proxy to read the updated value.
    let item: Proxy = Proxy::new(&client, name.as_str(), ITEM_PATH, SNI_INTERFACE).unwrap();
    let icon: String = item.get_property("IconName").unwrap();
    assert_eq!(icon, "notifications-disabled");

    let toggle = client
        .call_method(
            Some(name.as_str()),
            MENU_PATH,
            Some(MENU_INTERFACE),
            "GetProperty",
            &(MENU_ID_DND, "toggle-state"),
        )
        .expect("GetProperty succeeds");
    let toggle: OwnedValue = toggle.body().deserialize().unwrap();
    assert_eq!(i32::try_from(toggle).unwrap(), 1);

    tray_clicked(&client, &name, MENU_ID_OPEN);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), TrayAction::OpenCentre);
    tray_clicked(&client, &name, MENU_ID_CLEAR);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), TrayAction::ClearAll);

    client
        .call_method(
            Some(name.as_str()),
            ITEM_PATH,
            Some(SNI_INTERFACE),
            "Activate",
            &(10i32, 20i32),
        )
        .expect("Activate");
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), TrayAction::Activate);

    let about = client
        .call_method(
            Some(name.as_str()),
            MENU_PATH,
            Some(MENU_INTERFACE),
            "AboutToShow",
            &(0i32,),
        )
        .unwrap();
    let (needs_update,): (bool,) = about.body().deserialize().unwrap();
    assert!(!needs_update);

    drop(service);
    let _ = watcher_conn.release_name(WATCHER_SERVICE);
}

#[test]
fn shortcuts_dbus_integration_registers_actions_and_receives_signal() {
    let Some(bus) = TestBus::start() else {
        eprintln!("dbus-daemon unavailable; skipping shortcut integration test");
        return;
    };
    let (tx, rx) = mpsc::channel();
    let callback: ShortcutCallback = Arc::new(move |event| {
        let _ = tx.send(event);
    });

    // No kglobalaccel service on this bus yet: start must return Ok(None).
    let absent = ShortcutService::start_at(Some(&bus.address), callback.clone()).unwrap();
    assert!(absent.is_none());

    let state = Arc::new(Mutex::new(MockKgeState::default()));
    let service_conn = BlockingBuilder::address(bus.address.as_str())
        .expect("valid bus address")
        .method_timeout(Duration::from_secs(2))
        .serve_at(
            KGE_PATH,
            MockKge {
                state: state.clone(),
            },
        )
        .expect("serve mock KGlobalAccel")
        .name(KGE_SERVICE)
        .expect("KGlobalAccel service name")
        .build()
        .expect("connect mock KGlobalAccel");

    let service = ShortcutService::start_at(Some(&bus.address), callback)
        .unwrap()
        .expect("kglobalaccel present");
    assert_eq!(service.action_ids().len(), 2);
    assert_eq!(service.action_ids()[0][1], "toggle_dnd");
    assert_eq!(service.action_ids()[1][1], "toggle_history");

    assert!(
        wait_until(Duration::from_secs(3), || {
            let state = state.lock().unwrap();
            state.registrations.len() >= 2
                && state.shortcuts.iter().any(|(id, keys, flags)| {
                    id[1] == "toggle_dnd" && keys == &[0x1200_004E] && *flags == 2
                })
                && state.shortcuts.iter().any(|(id, keys, flags)| {
                    id[1] == "toggle_history" && keys == &[0x1000_004E] && *flags == 2
                })
        }),
        "mock KGlobalAccel should receive registrations and shortcuts: {:?}",
        state.lock().unwrap().shortcuts
    );

    service_conn
        .emit_signal(
            None::<&str>,
            KGE_PATH,
            KGE_INTERFACE,
            "globalShortcutPressed",
            &("notihub", "notihub/toggle_dnd", 42i64),
        )
        .unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        ShortcutEvent::ToggleDnd
    );
    service_conn
        .emit_signal(
            None::<&str>,
            KGE_PATH,
            KGE_INTERFACE,
            "globalShortcutPressed",
            &("notihub", "toggle_history", 43i64),
        )
        .unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        ShortcutEvent::ToggleHistory
    );
    service_conn
        .emit_signal(
            None::<&str>,
            KGE_PATH,
            KGE_INTERFACE,
            "globalShortcutPressed",
            &("other", "toggle_dnd", 44i64),
        )
        .unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());

    // Another connection spoofing the signal name/interface/payload must be
    // ignored: the worker only trusts the current kglobalaccel owner.
    let spoof = connect(&bus.address);
    spoof
        .emit_signal(
            None::<&str>,
            KGE_PATH,
            KGE_INTERFACE,
            "globalShortcutPressed",
            &("notihub", "toggle_dnd", 45i64),
        )
        .unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());

    service.stop();
}

#[test]
fn osd_monitor_receives_method_calls_or_reports_monitor_refusal() {
    let Some(bus) = TestBus::start() else {
        eprintln!("dbus-daemon unavailable; skipping OSD integration test");
        return;
    };
    let (tx, rx) = mpsc::channel();
    let callback: OsdCallback = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    match OsdMonitor::start_at(Some(&bus.address), callback, Lang::En) {
        Ok(monitor) => {
            let client = connect(&bus.address);
            let destination = client.unique_name().unwrap().to_string();
            let _ = client.call_method(
                Some(destination.as_str()),
                "/",
                Some("org.kde.osdService"),
                "showText",
                &("dialog-information", "Hello OSD"),
            );
            let event = rx
                .recv_timeout(Duration::from_secs(3))
                .expect("monitor should deliver showText");
            match event {
                OsdEvent::Text {
                    icon,
                    text,
                    dim,
                    accent,
                    sound,
                } => {
                    assert_eq!(icon, "dialog-information");
                    assert_eq!(text, "Hello OSD");
                    assert!(!dim && !accent && sound.is_none());
                }
                other => panic!("unexpected event: {other:?}"),
            }

            let _ = client.call_method(
                Some(destination.as_str()),
                "/",
                Some("org.kde.osdService"),
                "hide",
                &(),
            );
            let event = rx
                .recv_timeout(Duration::from_secs(3))
                .expect("monitor should deliver hide");
            assert_eq!(event, OsdEvent::Hide);
            monitor.stop();
        }
        Err(OsdError::MonitorRefused(reason)) => {
            eprintln!("BecomeMonitor refused by bus (recorded error path): {reason}");
        }
        Err(other) => panic!("unexpected OSD monitor error: {other}"),
    }
}
