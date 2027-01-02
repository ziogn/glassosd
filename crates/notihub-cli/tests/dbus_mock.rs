//! Integration test against a private dbus-daemon and a mock `org.notihub.Control`
//! service. It never touches the user session bus or configuration.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use notihub_cli::client::{ControlClient, ZbusClient, BUS_NAME, INTERFACE, OBJECT_PATH};
use notihub_cli::ctl::{run_ctl, CtlEnv};
use notihub_core::i18n::Lang;
use notihub_cli::runner::SystemRunner;
use notihub_core::paths::XdgPaths;

#[derive(Clone, Default)]
struct State {
    calls: Arc<Mutex<Vec<String>>>,
    delay_ms: Arc<AtomicU64>,
}

impl State {
    fn record(&self, call: impl Into<String>) {
        self.calls.lock().unwrap().push(call.into());
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn set_delay_ms(&self, ms: u64) {
        self.delay_ms.store(ms, Ordering::SeqCst);
    }
}

struct MockControl {
    state: State,
}

#[zbus::interface(name = "org.notihub.Control")]
impl MockControl {
    #[zbus(name = "Version")]
    async fn version(&self) -> String {
        self.state.record("Version");
        let delay = self.state.delay_ms.load(Ordering::SeqCst);
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        "1.0.0-test".to_string()
    }

    #[zbus(name = "DismissAll")]
    fn dismiss_all(&self) -> i32 {
        self.state.record("DismissAll");
        7
    }

    #[zbus(name = "ToggleHistory")]
    fn toggle_history(&self) {
        self.state.record("ToggleHistory");
    }

    #[zbus(name = "ShowHistory")]
    fn show_history(&self) {
        self.state.record("ShowHistory");
    }

    #[zbus(name = "Search")]
    fn search(&self, text: String) {
        self.state.record(format!("Search:{text}"));
    }

    #[zbus(name = "HideHistory")]
    fn hide_history(&self) {
        self.state.record("HideHistory");
    }

    #[zbus(name = "ToggleDoNotDisturb")]
    fn toggle_do_not_disturb(&self) -> bool {
        self.state.record("ToggleDoNotDisturb");
        true
    }

    #[zbus(name = "SetDoNotDisturb")]
    fn set_do_not_disturb(&self, on: bool) {
        self.state.record(format!("SetDoNotDisturb:{on}"));
    }

    #[zbus(name = "DoNotDisturb")]
    fn do_not_disturb(&self) -> bool {
        self.state.record("DoNotDisturb");
        false
    }

    #[zbus(name = "VolumeChanged")]
    fn volume_changed(&self, percent: i32, max_percent: i32) {
        self.state.record(format!("VolumeChanged:{percent}/{max_percent}"));
    }

    #[zbus(name = "MicrophoneVolumeChanged")]
    fn microphone_volume_changed(&self, percent: i32) {
        self.state.record(format!("MicrophoneVolumeChanged:{percent}"));
    }

    #[zbus(name = "BrightnessChanged")]
    fn brightness_changed(&self, percent: i32) {
        self.state.record(format!("BrightnessChanged:{percent}"));
    }

    #[zbus(name = "ShowText")]
    fn show_text(&self, icon: String, text: String) {
        self.state.record(format!("ShowText:{icon}:{text}"));
    }

    #[zbus(name = "Reload")]
    fn reload(&self) {
        self.state.record("Reload");
    }
}

struct Bus {
    child: Child,
    address: String,
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_private_bus(dir: &Path) -> Bus {
    let socket = dir.join("bus");
    let config = dir.join("bus.conf");
    let xml = format!(
        r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
        socket.display()
    );
    std::fs::write(&config, xml).unwrap();
    let mut child = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .arg("--print-address=1")
        .arg("--nofork")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("dbus-daemon must be installed for this test");
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("dbus-daemon address");
    let address = line.trim().to_string();
    assert!(address.starts_with("unix:path="), "unexpected address: {address}");
    Bus { child, address }
}

fn spawn_mock_service(address: String, state: State) -> (tokio::sync::oneshot::Sender<()>, std::thread::JoinHandle<()>) {
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let conn = zbus::connection::Builder::address(address.as_str())
                .unwrap()
                .name(BUS_NAME)
                .unwrap()
                .serve_at(OBJECT_PATH, MockControl { state })
                .unwrap()
                .build()
                .await
                .expect("mock service connects to private bus");
            let _ = ready_tx.send(());
            let _ = shutdown_rx.await;
            drop(conn);
        });
    });
    ready_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("mock service becomes ready");
    (shutdown_tx, handle)
}

fn temp_env(root: &Path) -> CtlEnv {
    let config = root.join("config");
    let data = root.join("data");
    std::fs::create_dir_all(config.join("notihub")).unwrap();
    std::fs::create_dir_all(data.join("notihub")).unwrap();
    let paths = XdgPaths {
        config_home: config,
        data_home: data,
        cache_home: root.join("cache"),
        runtime_dir: root.join("runtime"),
        data_dirs: Vec::new(),
    };
    CtlEnv {
        paths,
        system_config: root.join("etc/notihubrc"),
        home: root.join("home"),
        lang: Lang::En,
        self_dir: root.join("bin"),
        visual: Some("true".into()),
        editor: Some("true".into()),
        now: chrono::Local::now(),
    }
}

#[test]
fn real_zbus_client_roundtrips_with_mock_service() {
    let tmp = tempfile::tempdir().unwrap();
    let bus = spawn_private_bus(tmp.path());
    assert!(bus.address.contains("unix:path="), "{}", bus.address);

    let state = State::default();
    let (shutdown, handle) = spawn_mock_service(bus.address.clone(), state.clone());

    let client = ZbusClient::at(bus.address.clone());
    assert!(client.is_up());
    assert_eq!(client.version().unwrap(), "1.0.0-test");
    assert_eq!(client.dismiss_all().unwrap(), 7);
    client.toggle_history().unwrap();
    client.show_history().unwrap();
    client.search("hello world").unwrap();
    client.hide_history().unwrap();
    assert!(client.toggle_do_not_disturb().unwrap());
    client.set_do_not_disturb(true).unwrap();
    assert!(!client.do_not_disturb().unwrap());
    client.volume_changed(42, 100).unwrap();
    client.microphone_volume_changed(17).unwrap();
    client.brightness_changed(88).unwrap();
    client.show_text("audio-volume-high", "Volume 42%").unwrap();
    client.reload().unwrap();
    assert_eq!(client.notification_owner_pid().unwrap(), None);

    assert_eq!(
        state.calls(),
        vec![
            "Version",
            "Version",
            "DismissAll",
            "ToggleHistory",
            "ShowHistory",
            "Search:hello world",
            "HideHistory",
            "ToggleDoNotDisturb",
            "SetDoNotDisturb:true",
            "DoNotDisturb",
            "VolumeChanged:42/100",
            "MicrophoneVolumeChanged:17",
            "BrightnessChanged:88",
            "ShowText:audio-volume-high:Volume 42%",
            "Reload",
        ]
    );
    drop(client);
    let _ = shutdown.send(());
    handle.join().unwrap();
    assert_eq!(INTERFACE, "org.notihub.Control");
}

#[test]
fn ctl_version_and_dnd_use_real_zbus_client() {
    let tmp = tempfile::tempdir().unwrap();
    let bus = spawn_private_bus(tmp.path());
    let state = State::default();
    let (shutdown, handle) = spawn_mock_service(bus.address.clone(), state.clone());
    let client = ZbusClient::at(bus.address.clone());
    let env = temp_env(tmp.path());
    let runner = SystemRunner;

    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_ctl(&["version".into()], &env, &runner, &client, &mut out, &mut err);
    assert_eq!(code, 0, "err={}", String::from_utf8_lossy(&err));
    assert_eq!(String::from_utf8(out).unwrap(), "1.0.0-test\n");

    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_ctl(&["dnd".into(), "toggle".into()], &env, &runner, &client, &mut out, &mut err);
    assert_eq!(code, 0, "err={}", String::from_utf8_lossy(&err));
    assert_eq!(String::from_utf8(out).unwrap(), "DND on\n");

    assert_eq!(state.calls(), vec!["Version", "ToggleDoNotDisturb"]);
    drop(client);
    let _ = shutdown.send(());
    handle.join().unwrap();
}

#[test]
fn zbus_client_times_out_and_reconnects_after_a_stalled_call() {
    let tmp = tempfile::tempdir().unwrap();
    let bus = spawn_private_bus(tmp.path());
    let state = State::default();
    let (shutdown, handle) = spawn_mock_service(bus.address.clone(), state.clone());
    state.set_delay_ms(2500);
    let client = ZbusClient::at(bus.address.clone());
    let started = std::time::Instant::now();
    let err = client.version().unwrap_err();
    let elapsed = started.elapsed();
    match &err {
        notihub_cli::client::ClientError::Failed(msg) => {
            assert!(msg.contains("timed out"), "unexpected error: {msg}");
        }
        other => panic!("expected timeout error, got {other:?}"),
    }
    assert!(
        elapsed >= Duration::from_millis(800) && elapsed < Duration::from_millis(2400),
        "timeout did not bound the call: {elapsed:?}"
    );
    state.set_delay_ms(0);
    assert_eq!(client.version().unwrap(), "1.0.0-test");
    assert_eq!(state.calls(), vec!["Version", "Version"]);
    drop(client);
    let _ = shutdown.send(());
    handle.join().unwrap();
}
