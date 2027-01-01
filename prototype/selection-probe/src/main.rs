use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use futures_util::StreamExt;
use notihub_core::config::Config;
use notihub_core::font::{FontConfig, FontRole};
use notihub_core::rules::{CommandPlan, RuleNotification};
use notihub_core::theme::{Theme, ThemePaths};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};

// ---------------------------------------------------------------------------
// D-Bus: org.notihub.Control and org.freedesktop.impl.portal.Notification
// ---------------------------------------------------------------------------

struct ControlService {
    dnd: bool,
    version: u32,
}

#[zbus::interface(name = "org.notihub.Control")]
impl ControlService {
    #[zbus(property)]
    fn version(&self) -> u32 {
        self.version
    }

    #[zbus(property)]
    fn dnd(&self) -> bool {
        self.dnd
    }

    #[zbus(property)]
    fn set_dnd(&mut self, enabled: bool) -> zbus::fdo::Result<()> {
        self.dnd = enabled;
        println!("[server] Properties.Set Dnd -> {enabled}");
        Ok(())
    }

    fn ping(&self, message: String) -> String {
        format!("pong:{message}")
    }

    async fn announce(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>, dnd: bool) {
        emitter.state_changed(dnd).await.expect("emit StateChanged");
    }

    #[zbus(signal)]
    async fn state_changed(emitter: SignalEmitter<'_>, dnd: bool) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.notihub.Control", default_service = "org.notihub.Daemon", default_path = "/org/notihub/Control")]
trait ControlClient {
    fn ping(&self, message: &str) -> zbus::Result<String>;
    fn announce(&self, dnd: bool) -> zbus::Result<()>;
    #[zbus(property)]
    fn version(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn dnd(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_dnd(&self, dnd: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    fn state_changed(&self, dnd: bool) -> zbus::Result<()>;
}

struct PortalService {
    version: u32,
    supported: HashMap<String, OwnedValue>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Notification")]
impl PortalService {
    #[zbus(property)]
    fn version(&self) -> u32 {
        self.version
    }

    #[zbus(property)]
    fn supported_options(&self) -> HashMap<String, OwnedValue> {
        self.supported.clone()
    }

    async fn add_notification(
        &self,
        app_name: String,
        id: String,
        notification: HashMap<String, OwnedValue>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let mut keys: Vec<&str> = notification.keys().map(String::as_str).collect();
        keys.sort();
        println!("[server] AddNotification app={app_name} id={id} keys={keys:?}");
        emitter
            .action_invoked(app_name, id, "default".to_string(), Vec::new())
            .await
            .expect("emit ActionInvoked");
    }

    async fn remove_notification(&self, app_name: String, id: String) {
        println!("[server] RemoveNotification app={app_name} id={id}");
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: SignalEmitter<'_>,
        app_name: String,
        id: String,
        action_key: String,
        parameter: Vec<OwnedValue>,
    ) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.freedesktop.impl.portal.Notification", default_service = "org.freedesktop.impl.portal.desktop.notihub", default_path = "/org/freedesktop/portal/desktop")]
trait PortalClient {
    fn add_notification(
        &self,
        app_name: &str,
        id: &str,
        notification: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;
    fn remove_notification(&self, app_name: &str, id: &str) -> zbus::Result<()>;
    #[zbus(property)]
    fn version(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn supported_options(&self) -> zbus::Result<HashMap<String, OwnedValue>>;
    #[zbus(signal)]
    fn action_invoked(
        &self,
        app_name: &str,
        id: &str,
        action_key: &str,
        parameter: Vec<OwnedValue>,
    ) -> zbus::Result<()>;
}

async fn dbus_server() -> Result<(), Box<dyn std::error::Error>> {
    let daemon_conn = zbus::connection::Builder::session()?
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .name("org.notihub.Daemon")?
        .serve_at("/org/notihub/Control", ControlService { dnd: false, version: 1 })?
        .build()
        .await?;
    let mut supported = HashMap::new();
    supported.insert(
        "button-purpose".to_string(),
        OwnedValue::try_from(Value::from(vec!["im.reply-with-text".to_string()]))?,
    );
    supported.insert(
        "category".to_string(),
        OwnedValue::try_from(Value::from(vec!["im.received".to_string()]))?,
    );
    let portal_conn = zbus::connection::Builder::session()?
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .name("org.freedesktop.impl.portal.desktop.notihub")?
        .serve_at(
            "/org/freedesktop/portal/desktop",
            PortalService { version: 2, supported },
        )?
        .build()
        .await?;
    println!(
        "READY daemon={} portal={}",
        daemon_conn.unique_name().map(|n| n.to_string()).unwrap_or_default(),
        portal_conn.unique_name().map(|n| n.to_string()).unwrap_or_default()
    );
    std::future::pending::<()>().await;
    Ok(())
}

async fn dbus_client() -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::Connection::session().await?;
    let names = zbus::fdo::DBusProxy::new(&conn).await?.list_names().await?;
    let mut relevant: Vec<String> = names
        .iter()
        .map(|n| n.to_string())
        .filter(|n| n.contains("notihub") || n.contains("portal.desktop"))
        .collect();
    relevant.sort();
    println!("[client] bus names={relevant:?}");

    let dup = zbus::connection::Builder::session()?
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .name("org.notihub.Daemon")?
        .build()
        .await;
    match dup {
        Ok(_) => println!("[client] duplicate-name=UNEXPECTED_OK"),
        Err(e) => println!("[client] duplicate-name=Err({e:?})"),
    }

    let ctrl = ControlClientProxy::new(&conn).await?;
    let version = ctrl.version().await?;
    let dnd = ctrl.dnd().await?;
    println!("[client] Control version={version} dnd={dnd}");
    println!("[client] Control ping={:?}", ctrl.ping("hello").await?);
    let mut dnd_stream = ctrl.receive_dnd_changed().await;
    let mut state_stream = ctrl.receive_state_changed().await?;
    let initial = dnd_stream.next().await.expect("initial dnd value").get().await?;
    println!("[client] dnd stream initial={initial}");
    let (set_res, ann_res, dnd_item, state_item) = tokio::join!(
        ctrl.set_dnd(true),
        ctrl.announce(true),
        dnd_stream.next(),
        state_stream.next(),
    );
    set_res?;
    ann_res?;
    let changed = dnd_item.expect("dnd change item").get().await?;
    println!("[client] PropertiesChanged Dnd -> {changed}");
    if let Some(msg) = state_item {
        let args = msg.args()?;
        println!("[client] StateChanged signal dnd={}", args.dnd);
    } else {
        println!("[client] StateChanged signal MISSING");
    }
    println!("[client] Control after set dnd={}", ctrl.dnd().await?);

    let portal = PortalClientProxy::new(&conn).await?;
    let pver = portal.version().await?;
    let opts = portal.supported_options().await?;
    let mut opt_keys: Vec<&str> = opts.keys().map(String::as_str).collect();
    opt_keys.sort();
    println!("[client] Portal version={pver} SupportedOptions.keys={opt_keys:?}");
    let mut action_stream = portal.receive_action_invoked().await?;
    let mut map = HashMap::new();
    map.insert("title".to_string(), OwnedValue::try_from(Value::from("Hello from probe"))?);
    map.insert("body".to_string(), OwnedValue::try_from(Value::from("Portal probe body"))?);
    let (add_res, sig_item) = tokio::join!(
        portal.add_notification("notihub-probe", "n-1", map),
        action_stream.next(),
    );
    add_res?;
    if let Some(msg) = sig_item {
        let args = msg.args()?;
        println!(
            "[client] ActionInvoked signal body=({},{},{},params_len={})",
            args.app_name,
            args.id,
            args.action_key,
            args.parameter.len()
        );
    } else {
        println!("[client] ActionInvoked signal MISSING");
    }
    portal.remove_notification("notihub-probe", "n-1").await?;
    println!("[client] portal add+signal+remove done");
    Ok(())
}

// ---------------------------------------------------------------------------
// KGlobalAccel mock and client
// ---------------------------------------------------------------------------

struct KGlobalMock {
    shortcuts: Mutex<HashMap<Vec<String>, Vec<i32>>>,
}

#[zbus::interface(name = "org.kde.KGlobalAccel")]
impl KGlobalMock {
    fn do_register(&self, action_id: Vec<String>) {
        println!("[kglobal-mock] doRegister action_id={action_id:?}");
    }

    async fn set_shortcut(
        &self,
        action_id: Vec<String>,
        keys: Vec<i32>,
        flags: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> Vec<i32> {
        println!("[kglobal-mock] setShortcut action_id={action_id:?} keys={keys:?} flags={flags}");
        self.shortcuts.lock().unwrap().insert(action_id.clone(), keys.clone());
        emitter
            .your_shortcut_got_changed(action_id, keys.clone())
            .await
            .expect("emit YourShortcutGotChanged");
        keys
    }

    fn shortcut(&self, action_id: Vec<String>) -> Vec<i32> {
        self.shortcuts.lock().unwrap().get(&action_id).cloned().unwrap_or_default()
    }

    fn is_global_shortcut_available(&self, component: String, key: String) -> bool {
        println!("[kglobal-mock] isGlobalShortcutAvailable component={component} key={key}");
        true
    }

    #[zbus(signal)]
    async fn your_shortcut_got_changed(
        emitter: SignalEmitter<'_>,
        action_id: Vec<String>,
        keys: Vec<i32>,
    ) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.kde.KGlobalAccel", default_service = "org.kde.kglobalaccel", default_path = "/kglobalaccel")]
trait KGlobalClient {
    fn do_register(&self, action_id: Vec<String>) -> zbus::Result<()>;
    fn set_shortcut(&self, action_id: Vec<String>, keys: Vec<i32>, flags: u32) -> zbus::Result<Vec<i32>>;
    fn shortcut(&self, action_id: Vec<String>) -> zbus::Result<Vec<i32>>;
    fn is_global_shortcut_available(&self, component: String, key: String) -> zbus::Result<bool>;
    #[zbus(signal)]
    fn your_shortcut_got_changed(&self, action_id: Vec<String>, keys: Vec<i32>) -> zbus::Result<()>;
}

async fn kglobal_mock() -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::connection::Builder::session()?
        .name("org.kde.kglobalaccel")?
        .serve_at("/kglobalaccel", KGlobalMock { shortcuts: Mutex::new(HashMap::new()) })?
        .build()
        .await?;
    println!(
        "READY kglobalaccel={}",
        conn.unique_name().map(|n| n.to_string()).unwrap_or_default()
    );
    std::future::pending::<()>().await;
    Ok(())
}

async fn kglobal_client() -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::Connection::session().await?;
    let k = KGlobalClientProxy::new(&conn).await?;
    let mut stream = k.receive_your_shortcut_got_changed().await?;
    let action = vec!["notihub".to_string(), "toggle-dnd".to_string()];
    k.do_register(action.clone()).await?;
    let keys = vec![0x1008ff12u32 as i32, 0];
    let (set_res, item) = tokio::join!(
        k.set_shortcut(action.clone(), keys.clone(), 0),
        stream.next(),
    );
    println!("[kglobal-client] setShortcut returned={:?}", set_res?);
    match item {
        Some(msg) => {
            let args = msg.args()?;
            println!(
                "[kglobal-client] YourShortcutGotChanged body={:?}",
                (args.action_id, args.keys)
            );
        }
        None => println!("[kglobal-client] YourShortcutGotChanged MISSING"),
    }
    println!("[kglobal-client] shortcut readback={:?}", k.shortcut(action.clone()).await?);
    println!(
        "[kglobal-client] isGlobalShortcutAvailable={:?}",
        k.is_global_shortcut_available("notihub".to_string(), "toggle-dnd".to_string()).await?
    );
    Ok(())
}

async fn kglobal_absent() -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::Connection::session().await?;
    let k = KGlobalClientProxy::new(&conn).await?;
    let action = vec!["notihub".to_string(), "toggle-dnd".to_string()];
    let res = tokio::time::timeout(Duration::from_secs(3), k.do_register(action)).await;
    match res {
        Ok(Ok(())) => println!("[kglobal-absent] UNEXPECTED_OK"),
        Ok(Err(e)) => println!("[kglobal-absent] doRegister=Err({e:?})"),
        Err(_) => println!("[kglobal-absent] TIMEOUT"),
    }
    let res2 = tokio::time::timeout(Duration::from_secs(3), k.shortcut(vec!["notihub".into()])).await;
    match res2 {
        Ok(Ok(v)) => println!("[kglobal-absent] shortcut=Ok({v:?})"),
        Ok(Err(e)) => println!("[kglobal-absent] shortcut=Err({e:?})"),
        Err(_) => println!("[kglobal-absent] shortcut=TIMEOUT"),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// StatusNotifierItem tray via ksni
// ---------------------------------------------------------------------------

struct NotiTray;

impl ksni::Tray for NotiTray {
    fn id(&self) -> String {
        "notihub-probe".to_string()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::SystemServices
    }
    fn status(&self) -> ksni::Status {
        ksni::Status::Active
    }
    fn title(&self) -> String {
        "notiHub probe".to_string()
    }
    fn icon_name(&self) -> String {
        "notifications".to_string()
    }
}

struct WatcherMock {
    items: Mutex<Vec<String>>,
    host: Mutex<bool>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl WatcherMock {
    fn register_status_notifier_item(&self, service: String) {
        println!("[watcher-mock] RegisterStatusNotifierItem service={service}");
        self.items.lock().unwrap().push(service);
    }
    fn register_status_notifier_host(&self, service: String) {
        println!("[watcher-mock] RegisterStatusNotifierHost service={service}");
        *self.host.lock().unwrap() = true;
    }
    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap().clone()
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        *self.host.lock().unwrap()
    }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

async fn tray_mode(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use ksni::TrayMethods;
    match mode {
        "nowatcher" => {
            let res = NotiTray.spawn().await;
            match res {
                Ok(_) => println!("[tray] default no-watcher spawn=Ok(handle)"),
                Err(e) => println!("[tray] default no-watcher spawn=Err({e:?})"),
            }
            println!("[tray] nowatcher exit without panic");
        }
        "assume" => {
            let res = NotiTray.assume_sni_available(true).spawn().await;
            match res {
                Ok(_handle) => {
                    println!("[tray] assume_sni_available+no-watcher spawn=Ok(handle)");
                    println!("READY pid={}", std::process::id());
                    std::future::pending::<()>().await;
                }
                Err(e) => println!("[tray] assume spawn=Err({e:?})"),
            }
        }
        "watcher" => {
            let watcher = WatcherMock {
                items: Mutex::new(Vec::new()),
                host: Mutex::new(true),
            };
            let _watcher_conn = zbus::connection::Builder::session()?
                .name("org.kde.StatusNotifierWatcher")?
                .serve_at("/StatusNotifierWatcher", watcher)?
                .build()
                .await?;
            tokio::time::sleep(Duration::from_millis(100)).await;
            match NotiTray.spawn().await {
                Ok(_handle) => {
                    println!("[tray] watcher-present spawn=Ok(handle)");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    println!("READY pid={}", std::process::id());
                    std::future::pending::<()>().await;
                }
                Err(e) => println!("[tray] watcher-present spawn=Err({e:?})"),
            }
        }
        other => println!("[tray] unknown mode {other}"),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// MPRIS: mock service + real-session read-only probe
// ---------------------------------------------------------------------------

struct MprisRootIface {
    identity: String,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl MprisRootIface {
    #[zbus(property)]
    fn identity(&self) -> String {
        self.identity.clone()
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
}

struct MprisPlayerIface {
    status: Mutex<String>,
    metadata: Mutex<HashMap<String, OwnedValue>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayerIface {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.metadata.lock().unwrap().clone()
    }
}

#[zbus::proxy(interface = "org.mpris.MediaPlayer2", default_service = "org.mpris.MediaPlayer2.probe", default_path = "/org/mpris/MediaPlayer2")]
trait MprisRootClient {
    #[zbus(property)]
    fn identity(&self) -> zbus::Result<String>;
}

#[zbus::proxy(interface = "org.mpris.MediaPlayer2.Player", default_service = "org.mpris.MediaPlayer2.probe", default_path = "/org/mpris/MediaPlayer2")]
trait MprisPlayerClient {
    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn metadata(&self) -> zbus::Result<HashMap<String, OwnedValue>>;
}

async fn mpris_mock() -> Result<(), Box<dyn std::error::Error>> {
    let mut metadata = HashMap::new();
    metadata.insert("xesam:title".to_string(), OwnedValue::try_from(Value::from("Probe Song"))?);
    metadata.insert("xesam:artist".to_string(), OwnedValue::try_from(Value::from(vec!["Probe Artist".to_string()]))?);
    let _server_conn = zbus::connection::Builder::session()?
        .name("org.mpris.MediaPlayer2.probe")?
        .serve_at("/org/mpris/MediaPlayer2", MprisRootIface { identity: "notiHub MPRIS probe".to_string() })?
        .serve_at(
            "/org/mpris/MediaPlayer2",
            MprisPlayerIface { status: Mutex::new("Playing".to_string()), metadata: Mutex::new(metadata) },
        )?
        .build()
        .await?;
    let conn = zbus::Connection::session().await?;
    let root = MprisRootClientProxy::new(&conn).await?;
    let player = MprisPlayerClientProxy::new(&conn).await?;
    println!("[mpris-mock] Identity={:?}", root.identity().await?);
    println!("[mpris-mock] PlaybackStatus={:?}", player.playback_status().await?);
    let meta = player.metadata().await?;
    let mut keys: Vec<&str> = meta.keys().map(String::as_str).collect();
    keys.sort();
    println!("[mpris-mock] Metadata keys={keys:?}");
    Ok(())
}

async fn mpris_real() -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::Connection::session().await?;
    let names = zbus::fdo::DBusProxy::new(&conn).await?.list_names().await?;
    let mut players: Vec<String> = names
        .iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2.") && n != "org.mpris.MediaPlayer2.probe")
        .collect();
    players.sort();
    println!("[mpris-real] players={players:?}");
    for dest in players {
        let root_res = tokio::time::timeout(Duration::from_secs(2), async {
            let root = MprisRootClientProxy::builder(&conn).destination(dest.as_str())?.build().await?;
            root.identity().await
        })
        .await;
        match root_res {
            Ok(Ok(identity)) => println!("[mpris-real] {dest} Identity={identity:?}"),
            Ok(Err(e)) => println!("[mpris-real] {dest} Identity=Err({e:?})"),
            Err(_) => println!("[mpris-real] {dest} Identity=TIMEOUT"),
        }
        let player_res = tokio::time::timeout(Duration::from_secs(2), async {
            let player = MprisPlayerClientProxy::builder(&conn).destination(dest.as_str())?.build().await?;
            let st = player.playback_status().await?;
            let meta = player.metadata().await?;
            Ok::<_, zbus::Error>((st, meta))
        })
        .await;
        match player_res {
            Ok(Ok((st, meta))) => {
                let title = meta
                    .get("xesam:title")
                    .map(|v| format!("{v:?}"))
                    .unwrap_or_else(|| "<none>".to_string());
                println!(
                    "[mpris-real] {dest} PlaybackStatus={st:?} MetadataKeys={} Title={title}",
                    meta.len()
                );
            }
            Ok(Err(e)) => println!("[mpris-real] {dest} Player=Err({e:?})"),
            Err(_) => println!("[mpris-real] {dest} Player=TIMEOUT"),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Config / font / theme / KConfig compatibility
// ---------------------------------------------------------------------------

fn run_cmd(program: &str, args: &[&str], envs: &[(&str, &str)]) -> std::io::Result<std::process::Output> {
    let mut command = Command::new(program);
    command.args(args);
    for (k, v) in envs {
        command.env(k, v);
    }
    command.output()
}

fn config_probe() -> Result<(), Box<dyn std::error::Error>> {
    let home = PathBuf::from(std::env::var("HOME")?);
    let tmp = std::env::temp_dir().join(format!("notihub-selection-probe-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    println!("[config] tmp={}", tmp.display());

    // 1. Real legacy config copy (user + system), read only.
    let user_src = home.join(".config/glassosdrc");
    let sys_src = PathBuf::from("/etc/xdg/glassosdrc");
    let user_copy = tmp.join("user/glassosdrc");
    let sys_copy = tmp.join("system/glassosdrc");
    fs::create_dir_all(user_copy.parent().unwrap())?;
    fs::create_dir_all(sys_copy.parent().unwrap())?;
    fs::copy(&user_src, &user_copy)?;
    fs::copy(&sys_src, &sys_copy)?;
    let mut cfg = Config::with_paths(user_copy.clone(), sys_copy.clone());
    println!(
        "[config] user_path={} system_path={} writable={}",
        cfg.user_path().map(|p| p.display().to_string()).unwrap_or_default(),
        cfg.system_path().map(|p| p.display().to_string()).unwrap_or_default(),
        cfg.is_writable()
    );
    for (section, key) in [
        ("Notifications", "Limit"),
        ("Notifications", "HistoryLength"),
        ("Notifications", "Timeout"),
        ("Notifications", "TimeoutLow"),
        ("Notifications", "TimeoutCritical"),
        ("Notifications", "HoverPause"),
        ("Notifications", "NewestFirst"),
        ("Notifications", "Portal"),
        ("Appearance", "NotifyWidth"),
        ("Appearance", "ThemeFile"),
        ("Appearance", "Theme"),
        ("Appearance", "NotifyPosition"),
        ("Notifications", "QuietWhileBusy"),
        ("Notifications", "LockscreenPrivacy"),
    ] {
        println!("[config] {section}.{key} raw={:?}", cfg.get(section, key));
    }
    println!(
        "[config] Limit={} HistoryLength={} Timeout={} TimeoutLow={} TimeoutCritical={} HoverPause={} NewestFirst={} Portal={} NotifyWidth={} ThemeFile={:?}",
        cfg.get_int("Notifications", "Limit", -1),
        cfg.get_int("Notifications", "HistoryLength", -1),
        cfg.get_int("Notifications", "Timeout", -1),
        cfg.get_int("Notifications", "TimeoutLow", -1),
        cfg.get_int("Notifications", "TimeoutCritical", -1),
        cfg.get_bool("Notifications", "HoverPause", false),
        cfg.get_bool("Notifications", "NewestFirst", false),
        cfg.get_bool("Notifications", "Portal", false),
        cfg.get_int("Appearance", "NotifyWidth", -1),
        cfg.get("Appearance", "ThemeFile")
    );
    println!("[config] groups={:?}", cfg.groups());
    println!("[config] user keys Notifications={:?}", cfg.keys("Notifications"));

    // 2. Comment / unknown-key preservation and atomic write on a temp copy.
    let comment_path = tmp.join("comments.rc");
    fs::write(
        &comment_path,
        "# top comment\n[Notifications]\n# key comment\nLimit=4\nUnknownKey=keep\n[Appearance]\nNotifyWidth=571\n",
    )?;
    let mut c2 = Config::with_user_path(&comment_path);
    {
        let mut ed = c2.edit()?;
        ed.set("Notifications", "Limit", "9");
        ed.set("Notifications", "NewKey", "hello world");
        ed.commit()?;
    }
    println!("[config] comments.rc after edit:\n{}", fs::read_to_string(&comment_path)?);
    c2.reload();
    println!(
        "[config] after edit Limit={} NewKey={:?} UnknownKey={:?} top_comment_present={} key_comment_present={}",
        c2.get_int("Notifications", "Limit", -1),
        c2.get("Notifications", "NewKey"),
        c2.get("Notifications", "UnknownKey"),
        fs::read_to_string(&comment_path)?.contains("# top comment"),
        fs::read_to_string(&comment_path)?.contains("# key comment")
    );

    // 3. KConfig (kwriteconfig6) file read by notiHub Config.
    let xdg = tmp.join("xdg");
    fs::create_dir_all(&xdg)?;
    let xdg_s = xdg.to_string_lossy().to_string();
    let envs = [("XDG_CONFIG_HOME", xdg_s.as_str())];
    let kc_values = [
        ("Backslash", "a\\b", false),
        ("Leading", "  sp  ", false),
        ("Multiline", "line1\nline2", false),
        ("Dollar", "$HOME", false),
        ("Comma", "a,b", false),
        ("ListEscaped", "a,b\\,c", false),
        ("Hash", "#notcomment", false),
        ("Equals", "x=y", false),
        ("BoolTrue", "true", true),
    ];
    for (key, value, is_bool) in kc_values {
        let mut cmd_args: Vec<&str> = vec!["--file", "kcprobe.rc", "--group", "Probe", "--key", key];
        if is_bool {
            cmd_args.push("--type");
            cmd_args.push("bool");
        }
        cmd_args.push(value);
        let out = run_cmd("kwriteconfig6", &cmd_args, &envs)?;
        println!(
            "[kconfig] write {key} exit={:?} stderr={:?}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let kc_file = xdg.join("kcprobe.rc");
    println!("[kconfig] raw kwriteconfig6 file:\n{}", fs::read_to_string(&kc_file)?);
    let kc = Config::with_user_path(&kc_file);
    for key in ["Backslash", "Leading", "Multiline", "Dollar", "Comma", "ListEscaped", "Hash", "Equals"] {
        println!("[kconfig] Config.get(Probe,{key})={:?}", kc.get("Probe", key));
    }
    println!(
        "[kconfig] Config.get_bool(Probe,BoolTrue)={} get_list(Probe,ListEscaped)={:?} get_list(Probe,Comma)={:?}",
        kc.get_bool("Probe", "BoolTrue", false),
        kc.get_list("Probe", "ListEscaped"),
        kc.get_list("Probe", "Comma")
    );

    // 4. notiHub Config write read back by KConfig (kreadconfig6).
    let out_rc = xdg.join("notihub-out.rc");
    fs::write(&out_rc, "")?;
    let mut out_cfg = Config::with_user_path(&out_rc);
    out_cfg.write_key("Probe", "Backslash", "a\\b")?;
    out_cfg.write_key("Probe", "Leading", "  sp  ")?;
    out_cfg.write_key("Probe", "Multiline", "line1\nline2")?;
    out_cfg.write_key("Probe", "Dollar", "$HOME")?;
    out_cfg.write_key("Probe", "Escape", "a[$e]b")?;
    out_cfg.write_key("Probe", "Comma", "a,b")?;
    out_cfg.write_key("Probe", "Hash", "#notcomment")?;
    out_cfg.write_key("Probe", "Equals", "x=y")?;
    let raw = fs::read_to_string(&out_rc)?;
    println!("[kconfig] notiHub-written raw (escaped)={:?}", raw);
    for key in ["Backslash", "Leading", "Multiline", "Dollar", "Escape", "Comma", "Hash", "Equals"] {
        let out = run_cmd(
            "kreadconfig6",
            &["--file", "notihub-out.rc", "--group", "Probe", "--key", key],
            &envs,
        )?;
        println!(
            "[kconfig] kreadconfig6 {key} exit={:?} stdout={:?} stderr={:?}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    // 5. KConfig key flags / escape handling not implemented by Config.
    let flags_rc = xdg.join("flags.rc");
    fs::write(
        &flags_rc,
        "[Probe]\nExpand[$e]=$HOME\nTrans[$i]=hello\nRaw=$HOME\nPlain=line1\\nline2\n",
    )?;
    let flags_cfg = Config::with_user_path(&flags_rc);
    println!(
        "[kconfig] flags get(Expand)={:?} get(Expand[$e])={:?} get(Trans)={:?} get(Trans[$i])={:?} get(Raw)={:?} get(Plain)={:?}",
        flags_cfg.get("Probe", "Expand"),
        flags_cfg.get("Probe", "Expand[$e]"),
        flags_cfg.get("Probe", "Trans"),
        flags_cfg.get("Probe", "Trans[$i]"),
        flags_cfg.get("Probe", "Raw"),
        flags_cfg.get("Probe", "Plain")
    );
    let expand_kread = run_cmd(
        "kreadconfig6",
        &["--file", "flags.rc", "--group", "Probe", "--key", "Expand"],
        &envs,
    )?;
    println!(
        "[kconfig] kreadconfig6 flags Expand exit={:?} stdout={:?}",
        expand_kread.status.code(),
        String::from_utf8_lossy(&expand_kread.stdout)
    );

    // 6. Font config on a copy (unknown fields preserved).
    let fonts_src = home.join(".config/glassosd/fonts.json");
    let fonts_copy = tmp.join("fonts.json");
    fs::copy(&fonts_src, &fonts_copy)?;
    let mut fonts_json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&fonts_copy)?)?;
    fonts_json["unknownTop"] = serde_json::json!({"keep": true});
    fonts_json["panel"]["unknownPanel"] = serde_json::json!("keep");
    fs::write(&fonts_copy, serde_json::to_string_pretty(&fonts_json)?)?;
    let mut fc = FontConfig::new(&fonts_copy);
    println!("[font] load error={:?}", fc.error());
    let p = fc.panel();
    println!(
        "[font] panel titleMain={:?} titleSize={} titleWeight={} bodyMain={:?} bodySize={} bodyWeight={} titleFallbacks={:?} shared={}",
        p.main(FontRole::Title),
        p.font_size(FontRole::Title),
        p.font_weight(FontRole::Title),
        p.main(FontRole::Body),
        p.font_size(FontRole::Body),
        p.font_weight(FontRole::Body),
        p.fallbacks(FontRole::Title),
        p.shared
    );
    let pop = fc.popup();
    println!(
        "[font] popup titleSize={} titleWeight={} bodySize={} shared={}",
        pop.font_size(FontRole::Title),
        pop.font_weight(FontRole::Title),
        pop.font_size(FontRole::Body),
        pop.shared
    );
    let ok = fc.set_font_size("panel", "title", 22);
    fc.reload();
    println!(
        "[font] set_font_size(panel,title,22)={ok} reloaded_titleSize={} reload_error={:?}",
        fc.panel().font_size(FontRole::Title),
        fc.error()
    );
    let after: serde_json::Value = serde_json::from_str(&fs::read_to_string(&fonts_copy)?)?;
    println!(
        "[font] unknownTop kept={} unknownPanel kept={} version={}",
        after.get("unknownTop").is_some(),
        after["panel"].get("unknownPanel").is_some(),
        after.get("version").map(|v| v.to_string()).unwrap_or_default()
    );

    // 7. Theme JSON on copies of all legacy themes.
    let themes_src = home.join(".local/share/glassosd/themes");
    let themes_dst = tmp.join("themes");
    fs::create_dir_all(&themes_dst)?;
    let mut theme_names = Vec::new();
    for entry in fs::read_dir(&themes_src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".json") {
            fs::copy(entry.path(), themes_dst.join(&name))?;
            theme_names.push(name.trim_end_matches(".json").to_string());
        }
    }
    theme_names.sort();
    let paths = ThemePaths::new(tmp.join("theme-config"), vec![themes_dst.clone()]);
    let mut loaded = 0;
    for name in &theme_names {
        let t = Theme::load(name, &paths);
        if t.loaded() {
            loaded += 1;
            println!("[theme] {name} loaded=true keys={} path={:?}", t.values().len(), t.path().map(|p| p.display().to_string()));
        } else {
            println!("[theme] {name} loaded=false errors={:?}", t.errors());
        }
    }
    println!("[theme] parsed {}/{} legacy themes", loaded, theme_names.len());
    let legacy_cfg = Config::with_paths(user_copy.clone(), sys_copy.clone());
    let selected = Theme::from_config(&legacy_cfg, &paths);
    println!(
        "[theme] from_config requested={:?} name={:?} loaded={} keys={} errors={} first_key={:?}",
        selected.requested(),
        selected.name(),
        selected.loaded(),
        selected.values().len(),
        selected.errors().len(),
        selected.values().keys().next()
    );
    let broken_path = tmp.join("themes/broken.json");
    fs::write(&broken_path, "{not json")?;
    let broken = Theme::load("broken", &paths);
    println!(
        "[theme] broken loaded={} errors={}",
        broken.loaded(),
        broken.errors().len()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// External command execution without a shell
// ---------------------------------------------------------------------------

fn exec_probe() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = std::env::temp_dir().join(format!("notihub-exec-probe-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    let out_path = tmp.join("out.txt");
    let out_s = out_path.to_string_lossy().to_string();
    let pid = std::process::id();
    let marker = |n: &str| format!("/tmp/notihub-exec-pwned-{pid}-{n}");
    let evil_summary = format!(
        "x; touch {} $(touch {}) `touch {}` | touch {}",
        marker("1"),
        marker("2"),
        marker("3"),
        marker("4")
    );
    let evil_body = format!(
        "hello world\nsecond line; echo PWNED && touch {}",
        marker("5")
    );
    let note = RuleNotification {
        id: 1,
        app_name: "probe-app".to_string(),
        summary: evil_summary.clone(),
        body: evil_body.clone(),
        desktop_entry: "probe.desktop".to_string(),
        ..Default::default()
    };
    let run = format!(
        "/bin/sh -c 'echo \"$1\" > \"$2\"; echo \"$3\" >> \"$2\"' _ %s {} %b",
        out_s
    );
    let plan = CommandPlan::from_run(&run, &note).expect("parse run");
    println!("[exec] program={:?}", plan.program);
    println!("[exec] args={:?}", plan.args);
    println!(
        "[exec] env_keys={:?}",
        plan.env.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
    );
    let mut child = plan.spawn()?;
    let status = child.wait()?;
    println!("[exec] rule spawn exit={status}");
    let out = fs::read_to_string(&out_path)?;
    println!(
        "[exec] arg_exact_summary={}",
        out == format!("{evil_summary}\n{evil_body}\n")
    );
    println!("[exec] out_len={}", out.len());
    let mut pwned = Vec::new();
    for n in ["1", "2", "3", "4", "5"] {
        let p = marker(n);
        if std::path::Path::new(&p).exists() {
            pwned.push(p);
        }
    }
    println!("[exec] shell_side_effect_files={pwned:?}");
    let direct = CommandPlan {
        program: "/usr/bin/printf".to_string(),
        args: vec![
            "[%s]".to_string(),
            format!("a; touch {} | $(id) `id`", marker("6")),
        ],
        env: Vec::new(),
    };
    let mut cmd = direct.to_command();
    cmd.stdout(Stdio::piped());
    let output = cmd.output()?;
    println!(
        "[exec] direct printf stdout={:?} exit={:?} pwned6_exists={}",
        String::from_utf8_lossy(&output.stdout),
        output.status.code(),
        std::path::Path::new(&marker("6")).exists()
    );
    println!("[exec] env_isolation: direct CommandPlan env_len={}", direct.env.len());
    let inline_marker = format!("/tmp/notihub-exec-pwned-{pid}-inline");
    let inline_note = RuleNotification {
        id: 2,
        app_name: "probe-app".to_string(),
        summary: format!("x $(touch {inline_marker})"),
        ..Default::default()
    };
    let inline_run = "/bin/sh -c 'echo \"%s\"'";
    let mut inline_child = CommandPlan::from_run(inline_run, &inline_note)
        .expect("inline plan")
        .spawn()?;
    let _ = inline_child.wait()?;
    let inline_exists = std::path::Path::new(&inline_marker).exists();
    println!("[exec] inline_placeholder_inside_sh_script_injection_file_exists={inline_exists}");
    if inline_exists {
        let _ = fs::remove_file(&inline_marker);
    }
    Ok(())
}

async fn monitor_probe(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use futures_util::TryStreamExt;
    use zbus::message::Type;
    use zbus::{Connection, MatchRule, MessageStream};

    let mon_conn = Connection::session().await?;
    let iface = if mode == "emit" { "org.kde.osdService" } else { "org.notihub.monitor.probe.absent" };
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(iface)?
        .build();
    let monitoring = zbus::fdo::MonitoringProxy::builder(&mon_conn).build().await?;
    match monitoring.become_monitor(&[rule], 0).await {
        Ok(()) => println!("[monitor] BecomeMonitor({iface})=Ok"),
        Err(e) => {
            println!("[monitor] BecomeMonitor({iface})=Err({e:?})");
            return Ok(());
        }
    }
    if mode != "emit" {
        return Ok(());
    }
    let mut stream = MessageStream::from(mon_conn);
    let sender = Connection::session().await?;
    sender
        .emit_signal(
            None::<&str>,
            "/org/kde/osdService",
            "org.kde.osdService",
            "showText",
            &("probe-text", 42i32),
        )
        .await?;
    let res = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match stream.try_next().await {
                Ok(Some(msg)) => {
                    let h = msg.header();
                    let is_target = h.interface().map(|i| i.as_str() == iface).unwrap_or(false);
                    if is_target {
                        println!(
                            "[monitor] captured type={:?} interface={:?} member={:?} path={:?} body={:?}",
                            h.message_type(),
                            h.interface().map(|i| i.to_string()),
                            h.member().map(|m| m.to_string()),
                            h.path().map(|p| p.to_string()),
                            msg.body().deserialize::<(String, i32)>()
                        );
                        return Ok::<(), zbus::Error>(());
                    } else {
                        println!(
                            "[monitor] skipped type={:?} interface={:?} member={:?}",
                            h.message_type(),
                            h.interface().map(|i| i.to_string()),
                            h.member().map(|m| m.to_string())
                        );
                    }
                }
                Ok(None) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    })
    .await;
    match res {
        Ok(Ok(())) => println!("[monitor] stream done"),
        Ok(Err(e)) => println!("[monitor] stream err={e:?}"),
        Err(_) => println!("[monitor] timeout waiting signal"),
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    match mode {
        "dbus-server" => dbus_server().await?,
        "dbus-client" => dbus_client().await?,
        "kglobal-mock" => kglobal_mock().await?,
        "kglobal-client" => kglobal_client().await?,
        "kglobal-absent" => kglobal_absent().await?,
        "tray" => tray_mode(args.get(2).map(String::as_str).unwrap_or("nowatcher")).await?,
        "mpris-mock" => mpris_mock().await?,
        "mpris-real" => mpris_real().await?,
        "config" => config_probe()?,
        "exec" => exec_probe()?,
        "monitor" => monitor_probe(args.get(2).map(String::as_str).unwrap_or("emit")).await?,
        _ => {
            eprintln!("usage: selection-probe <dbus-server|dbus-client|kglobal-mock|kglobal-client|kglobal-absent|tray nowatcher|assume|watcher|mpris-mock|mpris-real|config|exec|monitor emit|perm>");
            std::process::exit(2);
        }
    }
    Ok(())
}
