//! D-Bus client for the notiHub control interface.
//!
//! The real client connects lazily, so commands that never talk to the daemon
//! (help, version, config get/set) still work on a machine without a session
//! bus. The D-Bus contract is:
//!
//! * bus name: `org.notihub.Daemon`
//! * object path: `/Control`
//! * interface: `org.notihub.Control`

use std::sync::Mutex;
use std::time::Duration;

use zbus::proxy;

pub const BUS_NAME: &str = "org.notihub.Daemon";
pub const OBJECT_PATH: &str = "/Control";
pub const INTERFACE: &str = "org.notihub.Control";

/// Upper bound for one D-Bus method call (and for connecting).
const CALL_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// The daemon is not running or does not own the bus name/interface.
    NotRunning,
    /// Could not reach the session bus at all.
    Connect(String),
    /// The daemon returned an error for the call.
    Failed(String),
}

/// D-Bus calls used by notihubctl. Tests implement this trait with a fake.
pub trait ControlClient {
    fn is_up(&self) -> bool;
    fn version(&self) -> Result<String, ClientError>;
    fn dismiss_all(&self) -> Result<i32, ClientError>;
    fn toggle_history(&self) -> Result<(), ClientError>;
    fn show_history(&self) -> Result<(), ClientError>;
    fn search(&self, text: &str) -> Result<(), ClientError>;
    fn hide_history(&self) -> Result<(), ClientError>;
    fn toggle_do_not_disturb(&self) -> Result<bool, ClientError>;
    fn set_do_not_disturb(&self, on: bool) -> Result<(), ClientError>;
    fn do_not_disturb(&self) -> Result<bool, ClientError>;
    fn volume_changed(&self, percent: i32, max_percent: i32) -> Result<(), ClientError>;
    fn microphone_volume_changed(&self, percent: i32) -> Result<(), ClientError>;
    fn brightness_changed(&self, percent: i32) -> Result<(), ClientError>;
    fn show_text(&self, icon: &str, text: &str) -> Result<(), ClientError>;
    fn reload(&self) -> Result<(), ClientError>;
    /// Process id owning `org.freedesktop.Notifications`, if any.
    fn notification_owner_pid(&self) -> Result<Option<u32>, ClientError>;
}

#[proxy(
    interface = "org.notihub.Control",
    default_service = "org.notihub.Daemon",
    default_path = "/Control"
)]
trait Control {
    #[zbus(name = "Version")]
    fn version(&self) -> zbus::Result<String>;
    #[zbus(name = "DismissAll")]
    fn dismiss_all(&self) -> zbus::Result<i32>;
    #[zbus(name = "ToggleHistory")]
    fn toggle_history(&self) -> zbus::Result<()>;
    #[zbus(name = "ShowHistory")]
    fn show_history(&self) -> zbus::Result<()>;
    #[zbus(name = "Search")]
    fn search(&self, text: &str) -> zbus::Result<()>;
    #[zbus(name = "HideHistory")]
    fn hide_history(&self) -> zbus::Result<()>;
    #[zbus(name = "ToggleDoNotDisturb")]
    fn toggle_do_not_disturb(&self) -> zbus::Result<bool>;
    #[zbus(name = "SetDoNotDisturb")]
    fn set_do_not_disturb(&self, on: bool) -> zbus::Result<()>;
    #[zbus(name = "DoNotDisturb")]
    fn do_not_disturb(&self) -> zbus::Result<bool>;
    #[zbus(name = "VolumeChanged")]
    fn volume_changed(&self, percent: i32, max_percent: i32) -> zbus::Result<()>;
    #[zbus(name = "MicrophoneVolumeChanged")]
    fn microphone_volume_changed(&self, percent: i32) -> zbus::Result<()>;
    #[zbus(name = "BrightnessChanged")]
    fn brightness_changed(&self, percent: i32) -> zbus::Result<()>;
    #[zbus(name = "ShowText")]
    fn show_text(&self, icon: &str, text: &str) -> zbus::Result<()>;
    #[zbus(name = "Reload")]
    fn reload(&self) -> zbus::Result<()>;
}

struct Connected {
    runtime: tokio::runtime::Runtime,
    conn: zbus::Connection,
}

/// Real control client. Connects on first use and caches the connection.
pub struct ZbusClient {
    address: Option<String>,
    connected: Mutex<Option<Connected>>,
}

impl ZbusClient {
    /// Connect to the session bus from `DBUS_SESSION_BUS_ADDRESS` when needed.
    pub fn from_env() -> Self {
        Self { address: None, connected: Mutex::new(None) }
    }

    /// Connect to an explicit D-Bus address (used by tests with a private bus).
    pub fn at(address: impl Into<String>) -> Self {
        Self { address: Some(address.into()), connected: Mutex::new(None) }
    }

    fn ensure_connected(&self) -> Result<std::sync::MutexGuard<'_, Option<Connected>>, ClientError> {
        let mut guard = self.connected.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| ClientError::Connect(e.to_string()))?;
            match connect(&runtime, self.address.as_deref()) {
                Ok(conn) => *guard = Some(Connected { runtime, conn }),
                Err(e) => return Err(e),
            }
        }
        Ok(guard)
    }
}

macro_rules! proxy_call {
    ($self:expr, $method:ident $(, $arg:expr)*) => {{
        let mut guard = $self.ensure_connected()?;
        let connected = guard.as_ref().expect("connected above");
        let result = connected.runtime.block_on(async {
            let call = async {
                let proxy = ControlProxy::new(&connected.conn).await?;
                proxy.$method($($arg),*).await
            };
            match tokio::time::timeout(CALL_TIMEOUT, call).await {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(err)) => Err(map_zbus(err)),
                Err(_) => Err(timeout_error()),
            }
        });
        if result.is_err() {
            *guard = None;
        }
        result
    }};
}
fn connect(runtime: &tokio::runtime::Runtime, address: Option<&str>) -> Result<zbus::Connection, ClientError> {
    runtime.block_on(async {
        let connect = async {
            match address {
                Some(addr) => {
                    zbus::connection::Builder::address(addr)?
                        .method_timeout(CALL_TIMEOUT)
                        .build()
                        .await
                }
                None => {
                    zbus::connection::Builder::session()?
                        .method_timeout(CALL_TIMEOUT)
                        .build()
                        .await
                }
            }
        };
        match tokio::time::timeout(CALL_TIMEOUT, connect).await {
            Ok(Ok(conn)) => Ok(conn),
            Ok(Err(err)) => Err(map_zbus(err)),
            Err(_) => Err(timeout_error()),
        }
    })
}

fn timeout_error() -> ClientError {
    ClientError::Failed(format!(
        "timed out after {} ms waiting for the notiHub daemon",
        CALL_TIMEOUT.as_millis()
    ))
}

fn map_zbus(err: zbus::Error) -> ClientError {
    match err {
        zbus::Error::MethodError(name, detail, _) => {
            let name = name.to_string();
            if is_not_running_name(&name) {
                ClientError::NotRunning
            } else {
                ClientError::Failed(detail.unwrap_or(name))
            }
        }
        zbus::Error::FDO(inner) => {
            let text = inner.to_string();
            if text.contains("ServiceUnknown") || text.contains("NameHasNoOwner") {
                ClientError::NotRunning
            } else {
                ClientError::Failed(text)
            }
        }
        zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => timeout_error(),
        other => ClientError::Connect(other.to_string()),
    }
}

fn is_not_running_name(name: &str) -> bool {
    matches!(
        name,
        "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner"
            | "org.freedesktop.DBus.Error.UnknownObject"
            | "org.freedesktop.DBus.Error.UnknownInterface"
            | "org.freedesktop.DBus.Error.UnknownMethod"
    )
}

impl ControlClient for ZbusClient {
    fn is_up(&self) -> bool {
        self.version().is_ok()
    }

    fn version(&self) -> Result<String, ClientError> {
        proxy_call!(self, version)
    }

    fn dismiss_all(&self) -> Result<i32, ClientError> {
        proxy_call!(self, dismiss_all)
    }

    fn toggle_history(&self) -> Result<(), ClientError> {
        proxy_call!(self, toggle_history)
    }

    fn show_history(&self) -> Result<(), ClientError> {
        proxy_call!(self, show_history)
    }

    fn search(&self, text: &str) -> Result<(), ClientError> {
        proxy_call!(self, search, text)
    }

    fn hide_history(&self) -> Result<(), ClientError> {
        proxy_call!(self, hide_history)
    }

    fn toggle_do_not_disturb(&self) -> Result<bool, ClientError> {
        proxy_call!(self, toggle_do_not_disturb)
    }

    fn set_do_not_disturb(&self, on: bool) -> Result<(), ClientError> {
        proxy_call!(self, set_do_not_disturb, on)
    }

    fn do_not_disturb(&self) -> Result<bool, ClientError> {
        proxy_call!(self, do_not_disturb)
    }

    fn volume_changed(&self, percent: i32, max_percent: i32) -> Result<(), ClientError> {
        proxy_call!(self, volume_changed, percent, max_percent)
    }

    fn microphone_volume_changed(&self, percent: i32) -> Result<(), ClientError> {
        proxy_call!(self, microphone_volume_changed, percent)
    }

    fn brightness_changed(&self, percent: i32) -> Result<(), ClientError> {
        proxy_call!(self, brightness_changed, percent)
    }

    fn show_text(&self, icon: &str, text: &str) -> Result<(), ClientError> {
        proxy_call!(self, show_text, icon, text)
    }

    fn reload(&self) -> Result<(), ClientError> {
        proxy_call!(self, reload)
    }

    fn notification_owner_pid(&self) -> Result<Option<u32>, ClientError> {
        let mut guard = self.ensure_connected()?;
        let connected = guard.as_ref().expect("connected above");
        let result = connected.runtime.block_on(async {
            let call = async {
                let reply = connected
                    .conn
                    .call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "GetConnectionUnixProcessID",
                        &("org.freedesktop.Notifications",),
                    )
                    .await?;
                reply.body().deserialize::<u32>()
            };
            match tokio::time::timeout(CALL_TIMEOUT, call).await {
                Ok(Ok(pid)) => Ok(Ok(pid)),
                Ok(Err(err)) => Ok(Err(err)),
                Err(_) => Err(timeout_error()),
            }
        });
        let result: Result<zbus::Result<u32>, ClientError> = result;
        if result.is_err() {
            *guard = None;
        }
        match result {
            Ok(Ok(pid)) => Ok(Some(pid)),
            Ok(Err(err)) => match map_zbus(err) {
                ClientError::NotRunning => Ok(None),
                other => Err(other),
            },
            Err(err) => Err(err),
        }
    }
}
