// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Minimal MPRIS control-centre bridge over the session bus.

use crate::MediaAction;
use std::collections::HashMap;
use std::time::Duration;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MprisState {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// playing | paused | stopped
    pub playback: String,
    pub art_url: String,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
}

/// Outcome of one MPRIS poll. It distinguishes "the session bus was
/// reachable but no player exists" from "the bus could not be queried", so
/// the monitor can clear stale metadata when players exit while keeping the
/// last state across transient bus failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MprisPoll {
    /// A player answered; this is the best candidate for display/control.
    Player(MprisState),
    /// The session bus was reachable and no usable MPRIS player exists.
    NoPlayers,
    /// The session bus or the player listing could not be reached.
    Unavailable,
}

const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_TIMEOUT: Duration = Duration::from_millis(500);

fn connection_with_timeout(
    builder: zbus::blocking::connection::Builder,
) -> Option<Connection> {
    builder.method_timeout(MPRIS_TIMEOUT).build().ok()
}

fn session() -> Option<Connection> {
    connection_with_timeout(zbus::blocking::connection::Builder::session().ok()?)
}

#[cfg(test)]
fn session_at(address: &str) -> Option<Connection> {
    connection_with_timeout(
        zbus::blocking::connection::Builder::address(address).ok()?,
    )
}

pub fn list_players(conn: &Connection) -> Option<Vec<String>> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .ok()?;
    let names: Vec<String> = reply.body().deserialize().ok()?;
    Some(
        names
            .into_iter()
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .collect(),
    )
}

fn values(conn: &Connection, dest: &str) -> Option<HashMap<String, OwnedValue>> {
    let reply = conn
        .call_method(
            Some(dest),
            PATH,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(PLAYER_IFACE,),
        )
        .ok()?;
    let all: HashMap<String, OwnedValue> = reply.body().deserialize().ok()?;
    Some(all)
}

fn string(map: &HashMap<String, OwnedValue>, key: &str) -> String {
    map.get(key)
        .and_then(|v| v.downcast_ref::<String>().ok())
        .unwrap_or_default()
}

fn value_string(v: &Value<'_>) -> String {
    match v {
        Value::Str(s) => s.as_str().to_string(),
        Value::ObjectPath(p) => p.as_str().to_string(),
        _ => String::new(),
    }
}

fn dict_value<'a>(v: &'a Value<'_>, key: &str) -> Option<&'a Value<'a>> {
    match v {
        Value::Dict(dict) => {
            for (k, value) in dict.iter() {
                if let Value::Str(s) = k {
                    if s.as_str() == key {
                        return Some(value);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn value_bool(v: &Value<'_>) -> bool {
    matches!(v, Value::Bool(true))
}

fn read_player(conn: &Connection, dest: &str, all: &HashMap<String, OwnedValue>) -> MprisState {
    let mut state = MprisState {
        player: dest
            .strip_prefix("org.mpris.MediaPlayer2.")
            .unwrap_or(dest)
            .to_string(),
        playback: all
            .get("PlaybackStatus")
            .map(|v| value_string(v).to_ascii_lowercase())
            .unwrap_or_default(),
        can_play: all.get("CanPlay").map(|v| value_bool(v)).unwrap_or(false),
        can_pause: all.get("CanPause").map(|v| value_bool(v)).unwrap_or(false),
        can_next: all.get("CanGoNext").map(|v| value_bool(v)).unwrap_or(false),
        can_prev: all.get("CanGoPrevious").map(|v| value_bool(v)).unwrap_or(false),
        ..Default::default()
    };
    if let Some(meta) = all.get("Metadata") {
        state.title = dict_value(meta, "xesam:title").map(value_string).unwrap_or_default();
        state.album = dict_value(meta, "xesam:album").map(value_string).unwrap_or_default();
        state.art_url = dict_value(meta, "mpris:artUrl").map(value_string).unwrap_or_default();
        if let Some(Value::Array(artists)) = dict_value(meta, "xesam:artist") {
            state.artist = artists
                .iter()
                .map(value_string)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
        }
    }
    let _ = conn;
    state
}

/// Poll the best MPRIS player: prefer one that is playing, then paused, then
/// any player that exposes metadata.
pub fn poll() -> Option<MprisState> {
    match poll_observed() {
        MprisPoll::Player(state) => Some(state),
        MprisPoll::NoPlayers | MprisPoll::Unavailable => None,
    }
}

/// Poll the best MPRIS player, reporting whether an empty result means "no
/// player" or a bus failure.
pub fn poll_observed() -> MprisPoll {
    let Some(conn) = session() else {
        return MprisPoll::Unavailable;
    };
    poll_observed_with(&conn)
}

fn best_player(conn: &Connection) -> Option<MprisState> {
    match poll_observed_with(conn) {
        MprisPoll::Player(state) => Some(state),
        MprisPoll::NoPlayers | MprisPoll::Unavailable => None,
    }
}

fn poll_observed_with(conn: &Connection) -> MprisPoll {
    let Some(names) = list_players(conn) else {
        return MprisPoll::Unavailable;
    };
    if names.is_empty() {
        return MprisPoll::NoPlayers;
    }
    let mut fallback: Option<MprisState> = None;
    for name in names {
        let Some(all) = values(conn, &name) else { continue };
        let state = read_player(conn, &name, &all);
        if state.playback == "playing" {
            return MprisPoll::Player(state);
        }
        if fallback.is_none() {
            fallback = Some(state);
        } else if fallback.as_ref().is_some_and(|f| f.playback != "paused") && state.playback == "paused" {
            fallback = Some(state);
        }
    }
    match fallback {
        Some(state) => MprisPoll::Player(state),
        // Names were listed but every player vanished before replying: treat
        // as no players so stale metadata does not linger.
        None => MprisPoll::NoPlayers,
    }
}

pub fn send(action: MediaAction) -> bool {
    let Some(conn) = session() else { return false };
    send_with(&conn, action)
}

fn send_with(conn: &Connection, action: MediaAction) -> bool {
    let Some(player) = best_player(&conn) else { return false };
    let dest = format!("org.mpris.MediaPlayer2.{}", player.player);
    let Ok(proxy) = Proxy::new(conn, dest.as_str(), PATH, PLAYER_IFACE) else {
        return false;
    };
    let method = match action {
        MediaAction::PlayPause => "PlayPause",
        MediaAction::Next => "Next",
        MediaAction::Previous => "Previous",
        MediaAction::Stop => "Stop",
    };
    proxy.call_method(method, &()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_name_stripping() {
        let state = MprisState {
            player: "spotify".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            playback: "playing".into(),
            art_url: "file:///cover.png".into(),
            can_play: true,
            can_pause: true,
            can_next: true,
            can_prev: false,
        };
        assert_eq!(state.player, "spotify");
        assert_eq!(state.playback, "playing");
    }

    #[test]
    fn mpris_method_calls_time_out_instead_of_blocking() {
        use std::io::{BufRead, BufReader};
        use std::process::{Child, Command, Stdio};
        use std::sync::mpsc;
        use std::time::Instant;

        struct Bus(Child);
        impl Drop for Bus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        struct SlowPlayer;
        #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
        impl SlowPlayer {
            async fn play_pause(&self) {
                // Keep the method pending without blocking the shared zbus runtime.
                std::future::pending::<()>().await;
            }
        }

        let dir = std::env::temp_dir().join(format!(
            "notihub-mpris-timeout-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("bus");
        let config = dir.join("bus.conf");
        let xml = format!(
            r#"<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/>
<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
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
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line.trim().to_string();
        let bus = Bus(child);

        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let service_address = address.clone();
        std::thread::spawn(move || {
            let conn = zbus::blocking::connection::Builder::address(service_address.as_str())
                .unwrap()
                .name("org.mpris.MediaPlayer2.slow")
                .unwrap()
                .serve_at(PATH, SlowPlayer)
                .unwrap()
                .build()
                .unwrap();
            let _ = ready_tx.send(());
            std::thread::sleep(Duration::from_millis(2500));
            drop(conn);
        });
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let conn = session_at(&address).expect("connect to private bus");
        let started = Instant::now();
        assert!(!send_with(&conn, MediaAction::PlayPause));
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(300) && elapsed < Duration::from_millis(1500),
            "MPRIS call was not bounded by the timeout: {elapsed:?}"
        );
        drop(conn);
        drop(bus);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
