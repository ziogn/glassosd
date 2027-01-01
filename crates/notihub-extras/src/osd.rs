// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! KDE Plasma OSD source monitor.
//!
//! Plasma's `org.kde.osdService` interface is a set of method calls addressed
//! to `org.kde.plasmashell` rather than an exported service. The only way to
//! observe them is a D-Bus monitor connection created with
//! `org.freedesktop.DBus.Monitoring.BecomeMonitor` and the match rule
//! `interface='org.kde.osdService'`. A monitor connection is receive-only and
//! must be private.
//!
//! This module mirrors the legacy C++ model (`src/osdmodel.cpp`) and monitor
//! (`src/osdmonitor.cpp`): arguments are mapped to [`OsdEvent`] with the
//! same icons, text and sound names. Unknown members are ignored.

use std::fmt;
use std::sync::Arc;
use std::thread::JoinHandle;

use notihub_core::i18n::{lookup, lookupf, Lang};
use tokio::sync::oneshot;
use zbus::zvariant::Value;

/// Match rule used for the Plasma OSD channel.
pub const OSD_MATCH_RULE: &str = "interface='org.kde.osdService'";
/// D-Bus interface whose method calls are observed.
pub const OSD_INTERFACE: &str = "org.kde.osdService";

/// A single OSD argument extracted from a D-Bus message.
///
/// Only the types used by `org.kde.osdService` are interpreted; every other
/// D-Bus type becomes [`OsdArg::Other`] and is ignored by the mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsdArg {
    Int(i64),
    Bool(bool),
    Str(String),
    Other,
}

/// An OSD event ready to be displayed by the UI.
///
/// `dim` / `accent` are used by lock-key messages: when a lock is turned off
/// the icon is dimmed, when it is turned on the icon is accented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsdEvent {
    Progress {
        icon: String,
        value: i32,
        max: i32,
        text: String,
        sound: Option<String>,
    },
    Text {
        icon: String,
        text: String,
        dim: bool,
        accent: bool,
        sound: Option<String>,
    },
    Hide,
}

/// Callback invoked for every converted OSD event.
pub type OsdCallback = Arc<dyn Fn(OsdEvent) + Send + Sync>;

/// Language provider allowing the daemon to change language at runtime.
pub type LangProvider = Arc<dyn Fn() -> Lang + Send + Sync>;

/// Errors from starting the OSD monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsdError {
    /// The session bus could not be connected or the address was invalid.
    Bus(String),
    /// `BecomeMonitor` was refused (for example `AccessDenied` in a sandbox
    /// or systemd service without the needed D-Bus policy).
    MonitorRefused(String),
    /// The worker thread could not be started or did not report readiness.
    Worker(String),
}

impl fmt::Display for OsdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OsdError::Bus(msg) => write!(f, "OSD monitor: cannot connect to D-Bus: {msg}"),
            OsdError::MonitorRefused(msg) => {
                write!(f, "OSD monitor: BecomeMonitor refused: {msg}")
            }
            OsdError::Worker(msg) => write!(f, "OSD monitor: worker failed: {msg}"),
        }
    }
}

impl std::error::Error for OsdError {}

/// Map a volume percentage to the legacy Plasma icon name.
pub fn volume_icon(percent: i32) -> &'static str {
    if percent <= 25 {
        "volume-low"
    } else if percent <= 75 {
        "volume-medium"
    } else {
        "volume-high"
    }
}

fn int_arg(args: &[OsdArg], index: usize, fallback: i32) -> i32 {
    match args.get(index) {
        Some(OsdArg::Int(value)) => i32::try_from(*value).unwrap_or(fallback),
        _ => fallback,
    }
}

fn bool_arg(args: &[OsdArg], index: usize) -> bool {
    matches!(args.get(index), Some(OsdArg::Bool(true)))
}

fn str_arg(args: &[OsdArg], index: usize) -> String {
    match args.get(index) {
        Some(OsdArg::Str(value)) => value.clone(),
        _ => String::new(),
    }
}

fn show_progress(icon: &str, value: i32, max: i32, text: String) -> OsdEvent {
    let sound = if icon.contains("volume") || icon.contains("audio") {
        Some("audio-volume-change".to_string())
    } else {
        None
    };
    let clamped = value.clamp(0, max.max(0));
    OsdEvent::Progress {
        icon: icon.to_string(),
        value: clamped,
        max,
        text,
        sound,
    }
}

fn show_text(icon: &str, text: String, dim: bool, accent: bool) -> OsdEvent {
    OsdEvent::Text {
        icon: icon.to_string(),
        text,
        dim,
        accent,
        sound: None,
    }
}

/// Convert one `org.kde.osdService` member call to an [`OsdEvent`].
///
/// `lang` controls only the localized text strings; icons, sounds and values
/// follow the legacy mapping. Returns `None` for unknown members and for
/// unknown power profiles.
pub fn convert_osd_call(member: &str, args: &[OsdArg], lang: Lang) -> Option<OsdEvent> {
    match member {
        "volumeChanged" => {
            let percent = int_arg(args, 0, 0);
            let max = if args.len() > 1 { int_arg(args, 1, 100) } else { 100 };
            if percent <= 0 {
                Some(show_text("volume-muted", lookup(lang, "Audio Muted"), false, false))
            } else {
                Some(show_progress(volume_icon(percent), percent, max, String::new()))
            }
        }
        "microphoneVolumeChanged" => {
            let percent = int_arg(args, 0, 0);
            if percent <= 0 {
                Some(show_text(
                    "mic-muted",
                    lookup(lang, "Microphone Muted"),
                    false,
                    false,
                ))
            } else {
                Some(show_progress("mic-on", percent, 100, String::new()))
            }
        }
        "mediaPlayerVolumeChanged" => {
            let percent = int_arg(args, 0, 0);
            let player = str_arg(args, 1);
            if percent == 0 {
                Some(show_text(
                    "media",
                    lookupf(lang, "%1 Muted", &[player.as_str()]),
                    false,
                    false,
                ))
            } else {
                Some(show_progress("media", percent, 100, player))
            }
        }
        "brightnessChanged" | "screenBrightnessChanged" => {
            Some(show_progress("brightness", int_arg(args, 0, 0), 100, String::new()))
        }
        "keyboardBrightnessChanged" => Some(show_progress(
            "keyboard-brightness",
            int_arg(args, 0, 0),
            100,
            String::new(),
        )),
        "kbdLayoutChanged" => Some(show_text(
            "keyboard-layout",
            str_arg(args, 0),
            false,
            false,
        )),
        "virtualDesktopChanged" => {
            Some(show_text("", str_arg(args, 0), false, false))
        }
        "touchpadEnabledChanged" => {
            let on = bool_arg(args, 0);
            Some(show_text(
                if on { "input-touchpad-on" } else { "input-touchpad-off" },
                lookup(lang, if on { "Touchpad On" } else { "Touchpad Off" }),
                false,
                false,
            ))
        }
        "wifiEnabledChanged" => {
            let on = bool_arg(args, 0);
            Some(show_text(
                if on { "network-wireless-on" } else { "network-wireless-off" },
                lookup(lang, if on { "Wifi On" } else { "Wifi Off" }),
                false,
                false,
            ))
        }
        "bluetoothEnabledChanged" => {
            let on = bool_arg(args, 0);
            Some(show_text(
                if on {
                    "preferences-system-bluetooth"
                } else {
                    "preferences-system-bluetooth-inactive"
                },
                lookup(lang, if on { "Bluetooth On" } else { "Bluetooth Off" }),
                false,
                false,
            ))
        }
        "wwanEnabledChanged" => {
            let on = bool_arg(args, 0);
            Some(show_text(
                if on { "network-mobile-on" } else { "network-mobile-off" },
                lookup(
                    lang,
                    if on { "Mobile Internet On" } else { "Mobile Internet Off" },
                ),
                false,
                false,
            ))
        }
        "virtualKeyboardEnabledChanged" => {
            let on = bool_arg(args, 0);
            Some(show_text(
                if on {
                    "input-keyboard-virtual-on"
                } else {
                    "input-keyboard-virtual-off"
                },
                lookup(
                    lang,
                    if on {
                        "On-Screen Keyboard Activated"
                    } else {
                        "On-Screen Keyboard Deactivated"
                    },
                ),
                false,
                false,
            ))
        }
        "powerManagementInhibitedChanged" => {
            let inhibited = bool_arg(args, 0);
            Some(show_text(
                if inhibited {
                    "system-suspend-inhibited"
                } else {
                    "system-suspend-uninhibited"
                },
                lookup(
                    lang,
                    if inhibited {
                        "Sleep and Screen Locking Blocked"
                    } else {
                        "Sleep and Screen Locking Unblocked"
                    },
                ),
                false,
                false,
            ))
        }
        "powerProfileChanged" => {
            let profile = str_arg(args, 0);
            match profile.as_str() {
                "power-saver" => Some(show_text(
                    "battery-profile-powersave",
                    lookup(lang, "Power Save Mode"),
                    false,
                    false,
                )),
                "balanced" => Some(show_text(
                    "speedometer",
                    lookup(lang, "Balanced Power Mode"),
                    false,
                    false,
                )),
                "performance" => Some(show_text(
                    "battery-profile-performance",
                    lookup(lang, "Performance Mode"),
                    false,
                    false,
                )),
                _ => None,
            }
        }
        "showText" => Some(show_text(
            &str_arg(args, 0),
            str_arg(args, 1),
            false,
            false,
        )),
        "hide" => Some(OsdEvent::Hide),
        _ => None,
    }
}

fn arg_from_value(value: Value<'_>) -> OsdArg {
    match value {
        Value::U8(v) => OsdArg::Int(i64::from(v)),
        Value::Bool(v) => OsdArg::Bool(v),
        Value::I16(v) => OsdArg::Int(i64::from(v)),
        Value::U16(v) => OsdArg::Int(i64::from(v)),
        Value::I32(v) => OsdArg::Int(i64::from(v)),
        Value::U32(v) => OsdArg::Int(i64::from(v)),
        Value::I64(v) => OsdArg::Int(v),
        Value::U64(v) => OsdArg::Int(i64::try_from(v).unwrap_or(i64::MAX)),
        Value::Str(v) => OsdArg::Str(v.to_string()),
        Value::Structure(_) => OsdArg::Other,
        _ => OsdArg::Other,
    }
}

/// Extract the top-level arguments of a D-Bus message.
pub fn extract_args(msg: &zbus::Message) -> Vec<OsdArg> {
    if msg.body().is_empty() {
        return Vec::new();
    }
    let Ok(structure) = msg.body().deserialize::<zbus::zvariant::OwnedStructure>() else {
        return Vec::new();
    };
    structure
        .0
        .into_fields()
        .into_iter()
        .map(arg_from_value)
        .collect()
}

/// Convert a raw D-Bus message into an [`OsdEvent`] when it is a method call
/// on `org.kde.osdService` with a recognized member.
pub fn convert_message(msg: &zbus::Message, lang: Lang) -> Option<OsdEvent> {
    if msg.message_type() != zbus::message::Type::MethodCall {
        return None;
    }
    let header = msg.header();
    if header.interface()?.as_str() != OSD_INTERFACE {
        return None;
    }
    let member = header.member()?.as_str().to_string();
    let args = extract_args(msg);
    convert_osd_call(&member, &args, lang)
}

struct WorkerHandle {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Running OSD monitor. Dropping it stops the worker thread.
pub struct OsdMonitor {
    worker: WorkerHandle,
}

impl OsdMonitor {
    /// Start monitoring the session bus with a fixed language.
    pub fn start(callback: OsdCallback, lang: Lang) -> Result<Self, OsdError> {
        Self::start_with_lang(callback, Arc::new(move || lang))
    }

    /// Start monitoring the session bus with a language provider evaluated
    /// for each event.
    pub fn start_with_lang(callback: OsdCallback, lang: LangProvider) -> Result<Self, OsdError> {
        Self::start_at_with_lang(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().as_deref(),
            callback,
            lang,
        )
    }

    /// Start monitoring an explicit D-Bus address. `None` uses the session
    /// bus environment / default session bus.
    pub fn start_at(
        address: Option<&str>,
        callback: OsdCallback,
        lang: Lang,
    ) -> Result<Self, OsdError> {
        Self::start_at_with_lang(address, callback, Arc::new(move || lang))
    }

    /// Start monitoring an explicit D-Bus address with a dynamic language
    /// provider. Errors from connecting or `BecomeMonitor` are returned
    /// synchronously and never panic.
    pub fn start_at_with_lang(
        address: Option<&str>,
        callback: OsdCallback,
        lang: LangProvider,
    ) -> Result<Self, OsdError> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), OsdError>>();
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let address = address.map(str::to_string);
        let thread = std::thread::Builder::new()
            .name("notihub-osd-monitor".into())
            .spawn(move || {
                run_worker(address, callback, lang, ready_tx, stop_rx);
            })
            .map_err(|e| OsdError::Worker(e.to_string()))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                worker: WorkerHandle {
                    stop: Some(stop_tx),
                    thread: Some(thread),
                },
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err(OsdError::Worker("monitor worker exited before reporting".into()))
            }
        }
    }

    /// Stop the monitor and wait for its thread to exit.
    pub fn stop(mut self) {
        // WorkerHandle::drop performs the actual stop.
        self.worker.stop.take().map(|tx| tx.send(()));
        if let Some(thread) = self.worker.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_worker(
    address: Option<String>,
    callback: OsdCallback,
    lang: LangProvider,
    ready_tx: std::sync::mpsc::Sender<Result<(), OsdError>>,
    mut stop_rx: oneshot::Receiver<()>,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        let _ = ready_tx.send(Err(OsdError::Worker(
            "cannot start tokio runtime".to_string(),
        )));
        return;
    };

    runtime.block_on(async move {
        let setup = async {
            let connection = match address.as_deref() {
                Some(address) => {
                    let builder = zbus::connection::Builder::address(address)
                        .map_err(|e| OsdError::Bus(e.to_string()))?;
                    builder.build().await.map_err(|e| OsdError::Bus(e.to_string()))?
                }
                None => {
                    let builder = zbus::connection::Builder::session()
                        .map_err(|e| OsdError::Bus(e.to_string()))?;
                    builder.build().await.map_err(|e| OsdError::Bus(e.to_string()))?
                }
            };
            let proxy = zbus::fdo::MonitoringProxy::new(&connection)
                .await
                .map_err(|e| OsdError::Bus(e.to_string()))?;
            let rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::MethodCall)
                .interface(OSD_INTERFACE)
                .map_err(|e| OsdError::Bus(e.to_string()))?
                .build();
            proxy
                .become_monitor(&[rule], 0u32)
                .await
                .map_err(|e| OsdError::MonitorRefused(e.to_string()))?;
            Ok::<zbus::Connection, OsdError>(connection)
        }
        .await;

        let connection = match setup {
            Ok(connection) => {
                let _ = ready_tx.send(Ok(()));
                connection
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

        use futures_util::StreamExt;
        let mut stream = zbus::MessageStream::from(&connection);
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                message = stream.next() => {
                    match message {
                        Some(Ok(msg)) => {
                            if let Some(event) = convert_message(&msg, lang()) {
                                callback(event);
                            }
                        }
                        Some(Err(err)) => {
                            log::warn!("notihub-osd-monitor: D-Bus message error: {err}");
                        }
                        None => break,
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(event: Option<OsdEvent>) -> (String, i32, i32, String, Option<String>) {
        match event {
            Some(OsdEvent::Progress {
                icon,
                value,
                max,
                text,
                sound,
            }) => (icon, value, max, text, sound),
            other => panic!("expected progress, got {other:?}"),
        }
    }

    fn text(event: Option<OsdEvent>) -> (String, String, bool, bool, Option<String>) {
        match event {
            Some(OsdEvent::Text {
                icon,
                text,
                dim,
                accent,
                sound,
            }) => (icon, text, dim, accent, sound),
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn volume_icons_follow_legacy_thresholds() {
        assert_eq!(volume_icon(0), "volume-low");
        assert_eq!(volume_icon(25), "volume-low");
        assert_eq!(volume_icon(26), "volume-medium");
        assert_eq!(volume_icon(75), "volume-medium");
        assert_eq!(volume_icon(76), "volume-high");
        assert_eq!(volume_icon(100), "volume-high");
    }

    #[test]
    fn volume_muted_and_progress() {
        let muted = text(convert_osd_call(
            "volumeChanged",
            &[OsdArg::Int(0)],
            Lang::En,
        ));
        assert_eq!(muted.0, "volume-muted");
        assert_eq!(muted.1, "Audio Muted");
        assert_eq!(muted.4, None);

        let (icon, value, max, txt, sound) = progress(convert_osd_call(
            "volumeChanged",
            &[OsdArg::Int(40), OsdArg::Int(80)],
            Lang::En,
        ));
        assert_eq!((icon.as_str(), value, max, txt.as_str()), ("volume-medium", 40, 80, ""));
        assert_eq!(sound.as_deref(), Some("audio-volume-change"));
    }

    #[test]
    fn volume_clamps_value_and_defaults_max_to_100() {
        let (_, value, max, _, _) = progress(convert_osd_call(
            "volumeChanged",
            &[OsdArg::Int(150)],
            Lang::En,
        ));
        assert_eq!((value, max), (100, 100));
        let muted = text(convert_osd_call(
            "volumeChanged",
            &[OsdArg::Int(-5)],
            Lang::En,
        ));
        assert_eq!(muted.0, "volume-muted");
    }

    #[test]
    fn microphone_and_media_volume() {
        let muted = text(convert_osd_call("microphoneVolumeChanged", &[OsdArg::Int(0)], Lang::ZhCn));
        assert_eq!(muted.0, "mic-muted");
        assert_eq!(muted.1, lookup(Lang::ZhCn, "Microphone Muted"));

        let (icon, value, max, txt, sound) = progress(convert_osd_call(
            "microphoneVolumeChanged",
            &[OsdArg::Int(30)],
            Lang::En,
        ));
        assert_eq!((icon.as_str(), value, max, txt.as_str()), ("mic-on", 30, 100, ""));
        assert_eq!(sound, None);

        let muted_media = text(convert_osd_call(
            "mediaPlayerVolumeChanged",
            &[OsdArg::Int(0), OsdArg::Str("Spotify".into())],
            Lang::En,
        ));
        assert_eq!(muted_media.0, "media");
        assert_eq!(muted_media.1, "Spotify Muted");

        let (icon, _, _, txt, sound) = progress(convert_osd_call(
            "mediaPlayerVolumeChanged",
            &[OsdArg::Int(55), OsdArg::Str("Spotify".into())],
            Lang::En,
        ));
        assert_eq!((icon.as_str(), txt.as_str()), ("media", "Spotify"));
        assert_eq!(sound, None);
    }

    #[test]
    fn brightness_and_layout_events() {
        assert_eq!(
            progress(convert_osd_call("brightnessChanged", &[OsdArg::Int(70)], Lang::En)).0,
            "brightness"
        );
        assert_eq!(
            progress(convert_osd_call(
                "screenBrightnessChanged",
                &[OsdArg::Int(65), OsdArg::Int(0), OsdArg::Other],
                Lang::En
            ))
            .1,
            65
        );
        assert_eq!(
            progress(convert_osd_call("keyboardBrightnessChanged", &[OsdArg::Int(20)], Lang::En)).0,
            "keyboard-brightness"
        );
        let layout = text(convert_osd_call(
            "kbdLayoutChanged",
            &[OsdArg::Str("us".into())],
            Lang::En,
        ));
        assert_eq!((layout.0.as_str(), layout.1.as_str()), ("keyboard-layout", "us"));
        let desktop = text(convert_osd_call(
            "virtualDesktopChanged",
            &[OsdArg::Str("Desktop 2".into())],
            Lang::En,
        ));
        assert_eq!((desktop.0.as_str(), desktop.1.as_str()), ("", "Desktop 2"));
    }

    #[test]
    fn toggle_events_and_i18n() {
        let touchpad = text(convert_osd_call(
            "touchpadEnabledChanged",
            &[OsdArg::Bool(true)],
            Lang::ZhCn,
        ));
        assert_eq!(
            (touchpad.0.as_str(), touchpad.1.as_str()),
            ("input-touchpad-on", lookup(Lang::ZhCn, "Touchpad On").as_str())
        );
        let wifi = text(convert_osd_call(
            "wifiEnabledChanged",
            &[OsdArg::Bool(false)],
            Lang::En,
        ));
        assert_eq!((wifi.0.as_str(), wifi.1.as_str()), ("network-wireless-off", "Wifi Off"));
        let bt = text(convert_osd_call(
            "bluetoothEnabledChanged",
            &[OsdArg::Bool(false)],
            Lang::En,
        ));
        assert_eq!(bt.0, "preferences-system-bluetooth-inactive");
        let wwan = text(convert_osd_call(
            "wwanEnabledChanged",
            &[OsdArg::Bool(true)],
            Lang::En,
        ));
        assert_eq!((wwan.0.as_str(), wwan.1.as_str()), ("network-mobile-on", "Mobile Internet On"));
        let vk = text(convert_osd_call(
            "virtualKeyboardEnabledChanged",
            &[OsdArg::Bool(true)],
            Lang::En,
        ));
        assert_eq!(vk.1, "On-Screen Keyboard Activated");
        let inhib = text(convert_osd_call(
            "powerManagementInhibitedChanged",
            &[OsdArg::Bool(true)],
            Lang::En,
        ));
        assert_eq!(
            (inhib.0.as_str(), inhib.1.as_str()),
            ("system-suspend-inhibited", "Sleep and Screen Locking Blocked")
        );
        let uninhib = text(convert_osd_call(
            "powerManagementInhibitedChanged",
            &[OsdArg::Bool(false)],
            Lang::En,
        ));
        assert_eq!(uninhib.0, "system-suspend-uninhibited");
    }

    #[test]
    fn power_profiles_show_text_or_nothing() {
        let balanced = text(convert_osd_call(
            "powerProfileChanged",
            &[OsdArg::Str("balanced".into())],
            Lang::En,
        ));
        assert_eq!((balanced.0.as_str(), balanced.1.as_str()), ("speedometer", "Balanced Power Mode"));
        let saver = text(convert_osd_call(
            "powerProfileChanged",
            &[OsdArg::Str("power-saver".into())],
            Lang::En,
        ));
        assert_eq!(saver.0, "battery-profile-powersave");
        let perf = text(convert_osd_call(
            "powerProfileChanged",
            &[OsdArg::Str("performance".into())],
            Lang::En,
        ));
        assert_eq!(perf.0, "battery-profile-performance");
        assert_eq!(
            convert_osd_call(
                "powerProfileChanged",
                &[OsdArg::Str("unknown".into())],
                Lang::En
            ),
            None
        );
    }

    #[test]
    fn show_text_hide_and_unknown() {
        let shown = text(convert_osd_call(
            "showText",
            &[OsdArg::Str("dialog-information".into()), OsdArg::Str("Hello".into())],
            Lang::En,
        ));
        assert_eq!((shown.0.as_str(), shown.1.as_str()), ("dialog-information", "Hello"));
        assert_eq!(convert_osd_call("hide", &[], Lang::En), Some(OsdEvent::Hide));
        assert_eq!(convert_osd_call("madeUpMember", &[OsdArg::Int(1)], Lang::En), None);
    }

    #[test]
    fn non_monitor_address_fails_without_panicking() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let callback: OsdCallback = {
            let calls = calls.clone();
            Arc::new(move |_| {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
        };
        let result = OsdMonitor::start_at(Some("unix:path=/nonexistent/notihub-test-bus"), callback, Lang::En);
        assert!(matches!(result, Err(OsdError::Bus(_)) | Err(OsdError::MonitorRefused(_))));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn invalid_address_scheme_is_an_error() {
        let callback: OsdCallback = Arc::new(|_| {});
        let result = OsdMonitor::start_at(Some("not-a-dbus-address"), callback, Lang::En);
        assert!(matches!(result, Err(OsdError::Bus(_))));
    }
}
