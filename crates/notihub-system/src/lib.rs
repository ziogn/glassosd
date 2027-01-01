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

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

/// Upper bound for one external probe/control command.
const COMMAND_TIMEOUT: Duration = Duration::from_millis(500);

/// Run an external command without ever blocking indefinitely. Returns
/// `(success, stdout)`; on timeout the child is killed and `None` is returned.
pub(crate) fn run_command(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<(bool, Vec<u8>)> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (reader_tx, reader_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
        let _ = reader_tx.send(buf);
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                // Do not join the reader: a grandchild may still hold the pipe.
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let out = reader_rx.recv_timeout(remaining).ok()?;
    Some((status.success(), out))
}

pub(crate) fn run_command_output(program: &str, args: &[&str]) -> Option<(bool, Vec<u8>)> {
    run_command(program, args, COMMAND_TIMEOUT)
}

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
pub struct SystemMonitor {
    inner: Arc<Inner>,
}

impl Clone for SystemMonitor {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone() }
    }
}

struct Inner {
    state: Arc<RwLock<SystemState>>,
    stop: Arc<AtomicBool>,
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

static ACTIVE: OnceLock<Mutex<Weak<Inner>>> = OnceLock::new();
static RUNNING_THREADS: AtomicUsize = AtomicUsize::new(0);

fn active() -> &'static Mutex<Weak<Inner>> {
    ACTIVE.get_or_init(|| Mutex::new(Weak::new()))
}

struct RunningGuard;

impl Drop for RunningGuard {
    fn drop(&mut self) {
        RUNNING_THREADS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl SystemMonitor {
    pub fn start() -> Self {
        let mut slot = active().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(inner) = slot.upgrade() {
            return Self { inner };
        }
        let inner = Arc::new(Inner {
            state: Arc::new(RwLock::new(SystemState::default())),
            stop: Arc::new(AtomicBool::new(false)),
            handle: Mutex::new(None),
        });
        let state = inner.state.clone();
        let stop = inner.stop.clone();
        let spawned = std::thread::Builder::new()
            .name("notihub-system".into())
            .spawn(move || {
                let _running = RunningGuard;
                RUNNING_THREADS.fetch_add(1, Ordering::SeqCst);
                let mut last_mpris = None;
                while !stop.load(Ordering::Relaxed) {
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
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            });
        match spawned {
            Ok(handle) => {
                *inner.handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                *slot = Arc::downgrade(&inner);
            }
            Err(_) => {
                // Leave the slot empty so a later start can retry.
            }
        }
        Self { inner }
    }

    pub fn snapshot(&self) -> SystemState {
        self.inner.state.read().map(|s| s.clone()).unwrap_or_default()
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
        if let Ok(mut s) = self.inner.state.write() {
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

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let handle = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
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

    #[test]
    fn external_command_times_out_and_kills_child() {
        let started = Instant::now();
        let timed_out = run_command("sh", &["-c", "exec sleep 5"], Duration::from_millis(100));
        assert!(timed_out.is_none());
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "command timeout did not bound the call: {:?}",
            started.elapsed()
        );
        let (ok, out) = run_command("sh", &["-c", "echo ready"], Duration::from_secs(1)).unwrap();
        assert!(ok);
        assert_eq!(String::from_utf8_lossy(&out).trim(), "ready");
    }

    #[test]
    fn external_command_bounds_reader_wait_when_grandchild_holds_stdout() {
        let started = Instant::now();
        let result = run_command(
            "sh",
            &["-c", "sleep 3 & echo ready"],
            Duration::from_millis(150),
        );
        assert!(result.is_none());
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "reader wait was not bounded by the deadline: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn system_monitor_start_is_singleton_and_drop_joins_the_thread() {
        fn wait_for_threads(expected: usize) {
            let deadline = Instant::now() + Duration::from_secs(2);
            while RUNNING_THREADS.load(Ordering::SeqCst) != expected {
                assert!(
                    Instant::now() < deadline,
                    "expected {expected} monitor threads, got {}",
                    RUNNING_THREADS.load(Ordering::SeqCst)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let first = SystemMonitor::start();
        let second = SystemMonitor::start();
        assert!(Arc::ptr_eq(&first.inner, &second.inner));
        wait_for_threads(1);
        let weak = Arc::downgrade(&first.inner);
        drop(second);
        assert!(weak.upgrade().is_some());
        drop(first);
        assert!(weak.upgrade().is_none());
        assert_eq!(RUNNING_THREADS.load(Ordering::SeqCst), 0);

        let restarted = SystemMonitor::start();
        wait_for_threads(1);
        drop(restarted);
        assert_eq!(RUNNING_THREADS.load(Ordering::SeqCst), 0);
    }
}
