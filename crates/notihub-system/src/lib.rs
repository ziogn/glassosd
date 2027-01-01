// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Best-effort probes and command wrappers for the control-centre widgets.
//!
//! Every probe is optional: a missing tool, session bus or MPRIS player yields
//! `None` and the UI shows a disabled placeholder. Commands never pass through
//! a shell.

pub mod audio;
pub mod brightness;
pub mod mpris;

use std::sync::{Arc, RwLock};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelState {
    pub value: i32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SystemState {
    pub volume: Option<LevelState>,
    pub microphone: Option<LevelState>,
    pub brightness: Option<LevelState>,
    pub backlight: Option<LevelState>,
    pub mpris: Option<mpris::MprisState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelKind {
    Volume,
    Microphone,
    Brightness,
    Backlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
    Stop,
}

/// Polls the cheap session probes on a background thread and caches the last
/// good answer, so the 16 ms UI loop never waits on D-Bus or subprocesses.
#[derive(Clone)]
pub struct SystemMonitor {
    state: Arc<RwLock<SystemState>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl SystemMonitor {
    pub fn start() -> Self {
        let monitor = Self {
            state: Arc::new(RwLock::new(SystemState::default())),
            stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let state = monitor.state.clone();
        let stop = monitor.stop.clone();
        std::thread::Builder::new()
            .name("notihub-system".into())
            .spawn(move || {
                let mut last_mpris = None;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    // Poll MPRIS once per tick and merge the outcome into the
                    // cached state before publishing a snapshot.
                    poll_mpris_once(&mut last_mpris, mpris::poll_observed);
                    let next = SystemState {
                        volume: audio::volume(),
                        microphone: audio::microphone(),
                        brightness: brightness::display(),
                        backlight: brightness::keyboard(),
                        mpris: last_mpris.clone(),
                    };
                    if let Ok(mut guard) = state.write() {
                        *guard = next;
                    }
                    for _ in 0..15 {
                        if stop.load(std::sync::atomic::Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            })
            .ok();
        monitor
    }

    pub fn snapshot(&self) -> SystemState {
        self.state.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn set_level(&self, kind: LevelKind, value: i32) -> bool {
        let value = value.clamp(0, 100);
        let ok = match kind {
            LevelKind::Volume => audio::set_volume(value),
            LevelKind::Microphone => audio::set_microphone(value),
            LevelKind::Brightness => brightness::set_display(value),
            LevelKind::Backlight => brightness::set_keyboard(value),
        };
        if ok {
            self.refresh();
        }
        ok
    }

    pub fn set_muted(&self, kind: LevelKind, muted: bool) -> bool {
        let ok = match kind {
            LevelKind::Volume => audio::set_muted(false, muted),
            LevelKind::Microphone => audio::set_muted(true, muted),
            _ => return false,
        };
        if ok {
            self.refresh();
        }
        ok
    }

    pub fn media(&self, action: MediaAction) -> bool {
        let ok = mpris::send(action);
        if ok {
            self.refresh();
        }
        ok
    }

    /// Re-read cheap probes synchronously after a command changed them.
    fn refresh(&self) {
        if let Ok(mut s) = self.state.write() {
            s.volume = audio::volume();
            s.microphone = audio::microphone();
            s.brightness = brightness::display();
            s.backlight = brightness::keyboard();
        }
    }
}

/// Merge one MPRIS poll outcome into the cached player state.
///
/// * A polled player replaces the cache.
/// * An empty bus (no players) clears the cache so the UI stops showing a
///   player that exited.
/// * A bus failure keeps the previous state to avoid flicker, and never
///   invents a player when nothing was cached.
pub fn merge_mpris_poll(
    previous: Option<mpris::MprisState>,
    outcome: mpris::MprisPoll,
) -> Option<mpris::MprisState> {
    match outcome {
        mpris::MprisPoll::Player(state) => Some(state),
        mpris::MprisPoll::NoPlayers => None,
        mpris::MprisPoll::Unavailable => previous,
    }
}

/// Poll MPRIS exactly once for a monitor tick and update the cache.
pub fn poll_mpris_once<F>(cached: &mut Option<mpris::MprisState>, poll: F)
where
    F: FnOnce() -> mpris::MprisPoll,
{
    *cached = merge_mpris_poll(cached.take(), poll());
}

impl Drop for SystemMonitor {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str) -> mpris::MprisState {
        mpris::MprisState {
            player: name.to_string(),
            playback: "playing".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn mpris_poll_clears_state_when_all_players_exit() {
        let mut cached = Some(player("spotify"));
        poll_mpris_once(&mut cached, || mpris::MprisPoll::NoPlayers);
        assert_eq!(cached, None);
    }

    #[test]
    fn mpris_poll_keeps_state_on_bus_failure() {
        let mut cached = Some(player("vlc"));
        poll_mpris_once(&mut cached, || mpris::MprisPoll::Unavailable);
        assert_eq!(cached, Some(player("vlc")));

        let mut empty = None;
        poll_mpris_once(&mut empty, || mpris::MprisPoll::Unavailable);
        assert_eq!(empty, None);
    }

    #[test]
    fn mpris_poll_updates_state_and_polls_once_per_tick() {
        let mut cached = None;
        let mut calls = 0;
        poll_mpris_once(&mut cached, || {
            calls += 1;
            mpris::MprisPoll::Player(player("mpv"))
        });
        assert_eq!(calls, 1);
        assert_eq!(cached, Some(player("mpv")));

        poll_mpris_once(&mut cached, || {
            calls += 1;
            mpris::MprisPoll::Player(player("spotify"))
        });
        assert_eq!(calls, 2);
        assert_eq!(cached, Some(player("spotify")));

        poll_mpris_once(&mut cached, || {
            calls += 1;
            mpris::MprisPoll::NoPlayers
        });
        assert_eq!(calls, 3);
        assert_eq!(cached, None);
    }
}
