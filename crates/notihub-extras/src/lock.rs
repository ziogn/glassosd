// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Lock-key watcher for Caps Lock, Num Lock and Fn Lock.
//!
//! KDE's old `KModifierKeyInfo` path is KWin-only and not available through a
//! portable D-Bus protocol; therefore Caps Lock and Num Lock are polled from
//! the kernel LED class (`/sys/class/leds/*::capslock/brightness` and
//! `*::numlock/brightness`). Fn Lock mirrors `src/fnlockwatcher.cpp`: poll
//! `/sys/bus/platform/devices/*/fn_lock` every 400 ms. The first readable
//! value of each key seeds the state silently, so starting the daemon does not
//! flash an OSD; later changes emit a [`LockEvent`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use notihub_core::i18n::{lookup, Lang};

use crate::osd::OsdEvent;

/// Default polling interval, matching the legacy 400 ms timers.
pub const POLL_INTERVAL: Duration = Duration::from_millis(400);

/// Default sysfs roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockPaths {
    /// Directory containing `*::capslock` and `*::numlock` LED entries.
    pub leds: PathBuf,
    /// Directory containing platform devices with a `fn_lock` attribute.
    pub platform_devices: PathBuf,
}

impl Default for LockPaths {
    fn default() -> Self {
        Self {
            leds: PathBuf::from("/sys/class/leds"),
            platform_devices: PathBuf::from("/sys/bus/platform/devices"),
        }
    }
}

/// A change of one lock key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEvent {
    CapsLock(bool),
    NumLock(bool),
    FnLock(bool),
}

impl LockEvent {
    /// Convert the lock event to an OSD message using the legacy icons and
    /// i18n keys. Caps/Num Lock request the `bell` sound; Fn Lock is silent.
    pub fn to_osd_event(self, lang: Lang) -> OsdEvent {
        match self {
            LockEvent::CapsLock(locked) => {
                lock_osd("lock-caps", "Caps Lock On", "Caps Lock Off", locked, true, lang)
            }
            LockEvent::NumLock(locked) => {
                lock_osd("lock-num", "Num Lock On", "Num Lock Off", locked, true, lang)
            }
            LockEvent::FnLock(locked) => {
                lock_osd("lock-fn", "Fn Lock On", "Fn Lock Off", locked, false, lang)
            }
        }
    }
}

fn lock_osd(
    icon: &str,
    on_key: &str,
    off_key: &str,
    locked: bool,
    with_bell: bool,
    lang: Lang,
) -> OsdEvent {
    OsdEvent::Text {
        icon: icon.to_string(),
        text: lookup(lang, if locked { on_key } else { off_key }),
        dim: !locked,
        accent: locked,
        sound: if with_bell {
            Some("bell".to_string())
        } else {
            None
        },
    }
}

/// Polled state with silent first-seed semantics.
///
/// `None` means "not read yet" or "currently unreadable"; a `None` sample
/// never changes the stored value and never emits an event. The first `Some`
/// sample for a key seeds it without emitting.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LockState {
    caps: Option<bool>,
    num: Option<bool>,
    fn_lock: Option<bool>,
}

impl LockState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current known state for tests and callers.
    pub fn caps(&self) -> Option<bool> {
        self.caps
    }

    pub fn num(&self) -> Option<bool> {
        self.num
    }

    pub fn fn_lock(&self) -> Option<bool> {
        self.fn_lock
    }

    /// Feed one poll sample and return the changes since the previous sample.
    pub fn update(&mut self, caps: Option<bool>, num: Option<bool>, fn_lock: Option<bool>) -> Vec<LockEvent> {
        let mut events = Vec::new();
        update_one(&mut self.caps, caps, &mut events, LockEvent::CapsLock);
        update_one(&mut self.num, num, &mut events, LockEvent::NumLock);
        update_one(&mut self.fn_lock, fn_lock, &mut events, LockEvent::FnLock);
        events
    }
}

fn update_one(
    stored: &mut Option<bool>,
    sample: Option<bool>,
    events: &mut Vec<LockEvent>,
    make: fn(bool) -> LockEvent,
) {
    let Some(value) = sample else { return };
    match *stored {
        None => *stored = Some(value),
        Some(previous) if previous != value => {
            *stored = Some(value);
            events.push(make(value));
        }
        Some(_) => {}
    }
}

fn read_bool(path: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed == "1")
}

fn read_led(root: &Path, suffix: &str) -> Option<bool> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut names: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.ends_with(suffix))
                .unwrap_or(false)
        })
        .collect();
    names.sort();
    for dir in names {
        if let Some(value) = read_bool(&dir.join("brightness")) {
            return Some(value);
        }
    }
    None
}

fn read_fn_lock(root: &Path) -> Option<bool> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut devices: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    devices.sort();
    for device in devices {
        let candidate = device.join("fn_lock");
        if let Some(value) = read_bool(&candidate) {
            return Some(value);
        }
    }
    None
}

/// Callback invoked with OSD events for lock changes.
pub type LockOsdCallback = Arc<dyn Fn(OsdEvent) + Send + Sync>;
/// Callback invoked with raw lock events.
pub type LockCallback = Arc<dyn Fn(LockEvent) + Send + Sync>;

/// Polling watcher for Caps Lock, Num Lock and Fn Lock.
pub struct LockWatcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LockWatcher {
    /// Start watching the default sysfs paths and delivering OSD events.
    pub fn start(callback: LockOsdCallback, lang: Lang) -> Self {
        Self::start_with(callback, lang, LockPaths::default(), POLL_INTERVAL)
    }

    /// Start watching explicit paths / interval and delivering OSD events.
    pub fn start_with(
        callback: LockOsdCallback,
        lang: Lang,
        paths: LockPaths,
        interval: Duration,
    ) -> Self {
        Self::start_with_lang(callback, Arc::new(move || lang), paths, interval)
    }

    /// Dynamic-language variant of [`LockWatcher::start_with`].
    pub fn start_with_lang(
        callback: LockOsdCallback,
        lang: Arc<dyn Fn() -> Lang + Send + Sync>,
        paths: LockPaths,
        interval: Duration,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let thread = std::thread::Builder::new()
            .name("notihub-lock-watcher".into())
            .spawn(move || {
                let mut state = LockState::new();
                loop {
                    if stop_thread.load(Ordering::Relaxed) {
                        break;
                    }
                    let caps = read_led(&paths.leds, "::capslock");
                    let num = read_led(&paths.leds, "::numlock");
                    let fn_lock = read_fn_lock(&paths.platform_devices);
                    for event in state.update(caps, num, fn_lock) {
                        callback(event.to_osd_event(lang()));
                    }
                    if !sleep_interruptible(interval, &stop_thread) {
                        break;
                    }
                }
            });
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(err) => {
                log::warn!("notihub-lock-watcher: cannot start thread: {err}");
                None
            }
        };
        Self { stop, thread }
    }

    /// Start watching raw [`LockEvent`] values using the default paths.
    pub fn start_events(callback: LockCallback) -> Self {
        Self::start_events_with(callback, LockPaths::default(), POLL_INTERVAL)
    }

    /// Start watching raw [`LockEvent`] values with explicit paths/interval.
    pub fn start_events_with(callback: LockCallback, paths: LockPaths, interval: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let thread = std::thread::Builder::new()
            .name("notihub-lock-watcher".into())
            .spawn(move || {
                let mut state = LockState::new();
                loop {
                    if stop_thread.load(Ordering::Relaxed) {
                        break;
                    }
                    let caps = read_led(&paths.leds, "::capslock");
                    let num = read_led(&paths.leds, "::numlock");
                    let fn_lock = read_fn_lock(&paths.platform_devices);
                    for event in state.update(caps, num, fn_lock) {
                        callback(event);
                    }
                    if !sleep_interruptible(interval, &stop_thread) {
                        break;
                    }
                }
            });
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(err) => {
                log::warn!("notihub-lock-watcher: cannot start thread: {err}");
                None
            }
        };
        Self { stop, thread }
    }

    /// Signal the worker to stop; the thread is joined when the watcher is
    /// dropped or [`LockWatcher::stop`] is called.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LockWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn sleep_interruptible(interval: Duration, stop: &AtomicBool) -> bool {
    let step = Duration::from_millis(50);
    let mut remaining = interval;
    while !remaining.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let slice = remaining.min(step);
        std::thread::sleep(slice);
        remaining -= slice;
    }
    !stop.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use notihub_core::i18n::lookup;

    #[test]
    fn initial_samples_seed_without_emitting() {
        let mut state = LockState::new();
        assert!(state.update(Some(false), Some(true), Some(false)).is_empty());
        assert_eq!(state.caps(), Some(false));
        assert_eq!(state.num(), Some(true));
        assert_eq!(state.fn_lock(), Some(false));
    }

    #[test]
    fn changed_samples_emit_only_changes() {
        let mut state = LockState::new();
        state.update(Some(false), Some(false), Some(false));
        let events = state.update(Some(true), Some(false), Some(true));
        assert_eq!(events, vec![LockEvent::CapsLock(true), LockEvent::FnLock(true)]);
        assert_eq!(state.caps(), Some(true));
        assert_eq!(state.fn_lock(), Some(true));
        assert!(state.update(Some(true), Some(false), Some(true)).is_empty());
    }

    #[test]
    fn unreadable_samples_keep_previous_state() {
        let mut state = LockState::new();
        state.update(Some(true), None, Some(false));
        assert_eq!(state.num(), None);
        // A failing first read does not seed, a later readable value seeds silently.
        assert!(state.update(None, Some(false), None).is_empty());
        assert_eq!(state.num(), Some(false));
        // Losing a key temporarily keeps the old value and emits nothing.
        assert!(state.update(Some(true), None, Some(false)).is_empty());
    }

    #[test]
    fn caps_and_num_osd_use_legacy_text_sound_and_style() {
        let caps_on = LockEvent::CapsLock(true).to_osd_event(Lang::En);
        match caps_on {
            OsdEvent::Text {
                icon,
                text,
                dim,
                accent,
                sound,
            } => {
                assert_eq!(icon, "lock-caps");
                assert_eq!(text, "Caps Lock On");
                assert!(!dim && accent);
                assert_eq!(sound.as_deref(), Some("bell"));
            }
            other => panic!("unexpected {other:?}"),
        }
        let num_off = LockEvent::NumLock(false).to_osd_event(Lang::ZhCn);
        match num_off {
            OsdEvent::Text {
                icon,
                text,
                dim,
                accent,
                sound,
            } => {
                assert_eq!(icon, "lock-num");
                assert_eq!(text, lookup(Lang::ZhCn, "Num Lock Off"));
                assert!(dim && !accent);
                assert_eq!(sound.as_deref(), Some("bell"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn fn_lock_osd_is_silent() {
        let event = LockEvent::FnLock(true).to_osd_event(Lang::En);
        match event {
            OsdEvent::Text {
                icon,
                text,
                dim,
                accent,
                sound,
            } => {
                assert_eq!(icon, "lock-fn");
                assert_eq!(text, "Fn Lock On");
                assert!(!dim && accent);
                assert_eq!(sound, None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn sysfs_readers_handle_tmpdir_layout() {
        let root = std::env::temp_dir().join(format!(
            "notihub-lock-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let leds = root.join("leds");
        let devices = root.join("devices");
        std::fs::create_dir_all(leds.join("input3::capslock")).unwrap();
        std::fs::create_dir_all(leds.join("input3::numlock")).unwrap();
        std::fs::create_dir_all(devices.join("platform-foo")).unwrap();
        std::fs::write(leds.join("input3::capslock/brightness"), "1
").unwrap();
        std::fs::write(leds.join("input3::numlock/brightness"), "0
").unwrap();
        std::fs::write(devices.join("platform-foo/fn_lock"), "1
").unwrap();

        assert_eq!(read_led(&leds, "::capslock"), Some(true));
        assert_eq!(read_led(&leds, "::numlock"), Some(false));
        assert_eq!(read_fn_lock(&devices), Some(true));
        assert_eq!(read_led(&root.join("missing"), "::capslock"), None);
        assert_eq!(read_fn_lock(&root.join("missing")), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn watcher_emits_after_external_file_change() {
        let root = std::env::temp_dir().join(format!(
            "notihub-lock-watch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let leds = root.join("leds");
        let devices = root.join("devices");
        std::fs::create_dir_all(leds.join("input3::capslock")).unwrap();
        std::fs::create_dir_all(&devices).unwrap();
        std::fs::write(leds.join("input3::capslock/brightness"), "0
").unwrap();

        let (tx, rx) = std::sync::mpsc::channel::<OsdEvent>();
        let callback: LockOsdCallback = Arc::new(move |event| {
            let _ = tx.send(event);
        });
        let mut watcher = LockWatcher::start_with(
            callback,
            Lang::En,
            LockPaths {
                leds: leds.clone(),
                platform_devices: devices,
            },
            Duration::from_millis(20),
        );
        // Give the first poll time to seed silently.
        std::thread::sleep(Duration::from_millis(80));
        assert!(rx.try_recv().is_err(), "initial seed must not emit");
        std::fs::write(leds.join("input3::capslock/brightness"), "1
").unwrap();
        let event = rx.recv_timeout(Duration::from_secs(2)).expect("caps lock event");
        match event {
            OsdEvent::Text { icon, text, .. } => {
                assert_eq!(icon, "lock-caps");
                assert_eq!(text, "Caps Lock On");
            }
            other => panic!("unexpected {other:?}"),
        }
        watcher.stop();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fn_lock_skips_unreadable_candidate_and_uses_next_device() {
        let root = std::env::temp_dir().join(format!(
            "notihub-lock-fallback-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let devices = root.join("devices");
        // Sorted first, but the candidate is empty/unreadable.
        std::fs::create_dir_all(devices.join("platform-a")).unwrap();
        std::fs::write(devices.join("platform-a/fn_lock"), "\n").unwrap();
        // A directory named fn_lock is another unreadable candidate.
        std::fs::create_dir_all(devices.join("platform-b/fn_lock")).unwrap();
        std::fs::create_dir_all(devices.join("platform-c")).unwrap();
        std::fs::write(devices.join("platform-c/fn_lock"), "1\n").unwrap();

        assert_eq!(read_fn_lock(&devices), Some(true));

        // No readable candidate at all still returns None.
        let only_unreadable = root.join("only-unreadable");
        std::fs::create_dir_all(only_unreadable.join("platform-a")).unwrap();
        std::fs::write(only_unreadable.join("platform-a/fn_lock"), "").unwrap();
        assert_eq!(read_fn_lock(&only_unreadable), None);

        let _ = std::fs::remove_dir_all(&root);
    }
}
