# notihub-extras

Optional desktop integration helpers for notiHub 1.0.0, ported from the old
C++ implementation (GPL-2.0-or-later):

- `osd` – KDE OSD D-Bus monitor (`org.kde.osdService`) → `OsdEvent`
- `lock` – Caps Lock / Num Lock / Fn Lock watcher → `LockEvent` / `OsdEvent`
- `tray` – StatusNotifierItem + dbusmenu tray icon and menu
- `shortcuts` – KGlobalAccel global shortcuts (`Meta+Shift+N`, `Meta+N`)

All services use `zbus`'s blocking API on their own worker threads; callers do
not need to build a Tokio runtime. Callback types are
`Arc<dyn Fn(Event) + Send + Sync>`; callbacks may block briefly (send on an
`mpsc::Sender` is typical) but should not run long work on the D-Bus/worker
thread.

## OSD (`notihub_extras::osd`)

```rust
pub enum OsdEvent {
    Progress { icon: String, value: i32, max: i32, text: String, sound: Option<String> },
    Text { icon: String, text: String, dim: bool, accent: bool, sound: Option<String> },
    Hide,
}
pub enum OsdError { Bus(String), MonitorRefused(String), Worker(String) }

pub fn convert_osd_call(member: &str, args: &[OsdArg], lang: Lang) -> Option<OsdEvent>;
pub fn convert_message(msg: &zbus::Message, lang: Lang) -> Option<OsdEvent>;
pub fn extract_args(msg: &zbus::Message) -> Vec<OsdArg>;
pub fn volume_icon(percent: i32) -> &'static str;

impl OsdMonitor {
    pub fn start(callback: OsdCallback, lang: Lang) -> Result<Self, OsdError>;
    pub fn start_with_lang(callback: OsdCallback, lang: LangProvider) -> Result<Self, OsdError>;
    pub fn start_at(address: Option<&str>, callback: OsdCallback, lang: Lang) -> Result<Self, OsdError>;
    pub fn start_at_with_lang(address: Option<&str>, callback: OsdCallback, lang: LangProvider) -> Result<Self, OsdError>;
    pub fn stop(self);
}
```

`OsdMonitor` calls `org.freedesktop.DBus.Monitoring.BecomeMonitor` with the
rule `interface='org.kde.osdService'`, then maps method calls exactly like
`src/osdmodel.cpp` (`volumeChanged`, `microphoneVolumeChanged`,
`mediaPlayerVolumeChanged`, `brightnessChanged`/`screenBrightnessChanged`,
`keyboardBrightnessChanged`, `kbdLayoutChanged`, `virtualDesktopChanged`,
`*EnabledChanged`, `powerManagementInhibitedChanged`, `powerProfileChanged`,
`showText`, `hide`; unknown members are ignored).

Limitations: `BecomeMonitor` needs a permissive bus policy. When refused
(for example `AccessDenied` in a sandboxed session) `start*` returns
`Err(OsdError::MonitorRefused(..))` and leaves no worker running; callers
should log it and continue without OSD. The default OSD monitor uses a private
D-Bus connection because monitoring disconnects the connection from normal
bus traffic.

## Lock keys (`notihub_extras::lock`)

```rust
pub enum LockEvent { CapsLock(bool), NumLock(bool), FnLock(bool) }
impl LockEvent { pub fn to_osd_event(self, lang: Lang) -> OsdEvent; }

pub struct LockState { /* ... */ }
impl LockState {
    pub fn new() -> Self;
    pub fn update(&mut self, caps: Option<bool>, num: Option<bool>, fn_lock: Option<bool>) -> Vec<LockEvent>;
}

impl LockWatcher {
    pub fn start(callback: LockOsdCallback, lang: Lang) -> Self;
    pub fn start_with(callback: LockOsdCallback, lang: Lang, paths: LockPaths, interval: Duration) -> Self;
    pub fn start_with_lang(callback: LockOsdCallback, lang: Arc<dyn Fn() -> Lang + Send + Sync>, paths: LockPaths, interval: Duration) -> Self;
    pub fn start_events(callback: LockCallback) -> Self;
    pub fn start_events_with(callback: LockCallback, paths: LockPaths, interval: Duration) -> Self;
    pub fn stop(&mut self);
}
```

Polling interval is 400 ms (`POLL_INTERVAL`). Caps/Num Lock are read from
`/sys/class/leds/*::capslock` and `*::numlock` (`brightness` > 0); Fn Lock is
read from `/sys/bus/platform/devices/*/fn_lock`. The first successful sample
seeds state silently (no OSD). Changes produce legacy texts
`Caps Lock On/Off`, `Num Lock On/Off`, `Fn Lock On/Off` via
`notihub_core::i18n::lookup`; Caps/Num use icon `lock-caps`/`lock-num` with
`sound: Some("bell")`, Fn uses `lock-fn` with no sound. The KWin-only
`org_kde_kwin_keystate` protocol is not used; sysfs LED polling works on
generic kernels as well. Unreadable files keep the previous state.

## Tray (`notihub_extras::tray`)

```rust
pub enum TrayAction { ToggleDnd(bool), OpenCentre, ClearAll, Activate }
pub struct TrayConfig { pub dnd: bool, pub unread: u32, pub total: u32, pub badge_enabled: bool, pub lang: Lang }
pub struct TrayState { /* dnd, unread, total, badge_enabled, lang, notify_icon, tooltip_title, tooltip_description, revision */ }
pub struct TraySnapshot { pub dnd: bool, pub unread: u32, pub total: u32, pub badge_enabled: bool, pub icon_name: String, pub tooltip_title: String, pub tooltip_description: String }

impl TrayService {
    pub fn start(callback: TrayCallback) -> Result<Self, TrayError>;
    pub fn start_with(config: TrayConfig, callback: TrayCallback) -> Result<Self, TrayError>;
    pub fn start_at(address: Option<&str>, config: TrayConfig, callback: TrayCallback, retry_interval: Duration) -> Result<Self, TrayError>;
    pub fn handle(&self) -> TrayHandle;
}
impl TrayHandle {
    pub fn service_name(&self) -> &str;
    pub fn set_dnd(&self, dnd: bool);
    pub fn set_unread(&self, unread: u32);
    pub fn set_total(&self, total: u32);
    pub fn set_badge_enabled(&self, enabled: bool);
    pub fn set_language(&self, lang: Lang);
    pub fn set_notify_icon(&self, icon: Option<String>);
    pub fn set_tooltip(&self, title: Option<String>, description: Option<String>);
    pub fn snapshot(&self) -> TraySnapshot;
}
```

Exports `org.kde.StatusNotifierItem` at `/StatusNotifierItem` and a minimal
`com.canonical.dbusmenu` at `/MenuBar`, owned name
`org.kde.StatusNotifierItem-<pid>-<instance>`. Icon selection:
`dnd ? "notifications-disabled" : badge_enabled && unread > 0 ?
"notification-active" : "notifications"`. Stable menu ids: root 0, Do Not
Disturb 1 (checkable `toggle-state`), Open notification centre 2, separator 3,
Clear all 4. `ToggleDnd(bool)` carries the requested state (inverse of the
tray's current known state); the caller applies it via `handle.set_dnd`.

The watcher (`org.kde.StatusNotifierWatcher`) is contacted once at startup;
if it is missing the service still starts and a background thread retries
every `retry_interval` (default 5 s). Menu callbacks are invoked from the
zbus dispatch runtime; `TrayHandle` update methods detect that context and
emit D-Bus signals asynchronously, so they are safe to call from a callback
(the caller must still update its own persistent state).

Dropping `TrayService` stops watcher retries and closes its D-Bus connection,
removing the tray item; existing `TrayHandle` clones become inert once the
connection is closed.

## Shortcuts (`notihub_extras::shortcuts`)

```rust
pub enum ShortcutEvent { ToggleDnd, ToggleHistory }
pub enum ShortcutError { Bus(String), Registration(String), Worker(String) }
impl ShortcutService {
    pub fn start(callback: ShortcutCallback) -> Result<Option<Self>, ShortcutError>;
    pub fn start_at(address: Option<&str>, callback: ShortcutCallback) -> Result<Option<Self>, ShortcutError>;
    pub fn action_ids(&self) -> &[Vec<String>];
    pub fn stop(self);
}
pub fn toggle_dnd_action_id() -> Vec<String>;
pub fn toggle_history_action_id() -> Vec<String>;
pub fn shortcut_event_from_action(action: &str) -> Option<ShortcutEvent>;
```

Actions are component `notihub`, objects `toggle_dnd`
("Toggle Do Not Disturb", default `Meta+Shift+N` = `0x1200_004E`) and
`toggle_history` ("Toggle notification history", default `Meta+N` =
`0x1000_004E`). Action ids have four fields: `[component_unique, action_unique,
component_friendly, action_friendly]` = `["notihub", "toggle_dnd", "notiHub",
"Toggle Do Not Disturb"]`. Registration calls `doRegister` (tolerating older
daemons without it), then `setShortcut(..., flags=2 /*SetPresent*/)` and
`setShortcut(..., flags=8 /*IsDefault*/)` (falling back to `setShortcutKeys`).
`globalShortcutPressed(componentName, actionId, timestamp)` is decoded from
the raw message; both single-string (`/`-joined) and string-list action ids
are accepted. If `org.kde.kglobalaccel` has no bus owner, `start*` logs at
info and returns `Ok(None)`.

## Integration example

```rust
use std::sync::{Arc, Mutex};
use notihub_extras::osd::{OsdEvent, OsdMonitor};
use notihub_extras::tray::{TrayAction, TrayConfig, TrayHandle, TrayService};
use notihub_extras::shortcuts::{ShortcutEvent, ShortcutService};
use notihub_extras::lock::LockWatcher;
use notihub_extras::Lang;

let lang = Lang::En;
let osd = OsdMonitor::start(Arc::new(|ev: OsdEvent| { /* render OSD */ }), lang);
let _lock = LockWatcher::start(Arc::new(|ev: OsdEvent| { /* reuse OSD */ }), lang);

let slot: Arc<Mutex<Option<TrayHandle>>> = Arc::new(Mutex::new(None));
let slot_cb = slot.clone();
let tray = TrayService::start_with(
    TrayConfig { dnd: false, unread: 0, total: 0, badge_enabled: true, lang },
    Arc::new(move |action: TrayAction| match action {
        TrayAction::ToggleDnd(dnd) => {
            if let Some(h) = slot_cb.lock().unwrap().clone() { h.set_dnd(dnd); }
        }
        TrayAction::OpenCentre | TrayAction::Activate => { /* open history */ }
        TrayAction::ClearAll => { /* clear notifications */ }
    }),
)?;
let tray_handle = tray.handle();
*slot.lock().unwrap() = Some(tray_handle.clone());
tray_handle.set_unread(3);

let shortcuts = ShortcutService::start(Arc::new(|ev: ShortcutEvent| {
    match ev {
        ShortcutEvent::ToggleDnd => { /* flip dnd + tray_handle.set_dnd */ }
        ShortcutEvent::ToggleHistory => { /* toggle history window */ }
    }
}))?;
```

## Tests

`cargo test -p notihub-extras` runs unit tests and, when `dbus-daemon` is
available, integration tests against a private session bus with mock
StatusNotifierWatcher and KGlobalAccel services (BecomeMonitor is exercised
for real on that private bus). Tests are skipped gracefully if `dbus-daemon`
is absent.
