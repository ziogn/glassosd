//! Snoozed notifications: put away now, shown again later.
//!
//! Port of the C++ `SnoozeStore` (src/snoozestore.{h,cpp}). A snoozed
//! notification is closed like any other and kept in `snoozed.json` with the
//! UTC time it should come back. When that time arrives the entry is removed
//! from the store and handed back to the caller as a [`SnoozedNotification`],
//! which the daemon inserts into the live model exactly like a new arrival
//! (so rules, coalescing and the queue run once, through a single path).
//!
//! [`SnoozeStore`] has no timer of its own: the daemon arms one for
//! [`SnoozeStore::next_wake_at`] (or polls [`SnoozeStore::next_delay_ms`]) and
//! calls [`SnoozeStore::wake_due`] with the current time. That keeps the logic
//! deterministic and testable with an injected clock.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{Map, Value};

use crate::history::{
    format_iso_datetime, json_i32, json_string, parse_iso_datetime, read_json_array,
    write_json_array, HistoryImage,
};

/// The longest delay a single wake timer is armed for; the caller re-arms
/// after each fire, so a wake further out than this still happens on time.
pub const MAX_WAKE_DELAY_MS: u64 = 60 * 60 * 1000;

/// The notification content a snoozed item carries, matching the fields
/// `SnoozeStore::load`/`save` persist (plus the transient inline image the
/// live `Notification` would carry; images are never written to disk).
///
/// The notification id is deliberately not persisted: ids are only unique
/// within one daemon run, so a stale id would collide with a live
/// notification after a restart. `insert` assigns a fresh one, and an item
/// loaded from disk has `id == 0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnoozedNotification {
    pub id: u32,
    pub app_name: String,
    /// `desktop-entry` hint, kept so the woken notification groups like the original.
    pub desktop_entry: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub category: String,
    pub stack_tag: String,
    /// 0 low, 1 normal, 2 critical.
    pub urgency: i32,
    /// `timeout` hint in milliseconds: -1 server decides, 0 never expires.
    pub timeout_ms: i32,
    /// Flat `[key, label, key, label, ...]` action list per the spec.
    pub actions: Vec<String>,
    /// Inline pixels carried while the daemon keeps running; never persisted
    /// (a snoozed notification that had one falls back to its app icon after
    /// a restart, as in C++).
    pub image: Option<HistoryImage>,
}

impl Default for SnoozedNotification {
    fn default() -> Self {
        Self {
            id: 0,
            app_name: String::new(),
            desktop_entry: String::new(),
            app_icon: String::new(),
            summary: String::new(),
            body: String::new(),
            category: String::new(),
            stack_tag: String::new(),
            urgency: 1,
            timeout_ms: -1,
            actions: Vec::new(),
            image: None,
        }
    }
}

impl SnoozedNotification {
    /// Build a snoozed copy from the fields a `Notification` exposes. The
    /// daemon can also just assign the public fields directly.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u32,
        app_name: impl Into<String>,
        desktop_entry: impl Into<String>,
        app_icon: impl Into<String>,
        summary: impl Into<String>,
        body: impl Into<String>,
        category: impl Into<String>,
        stack_tag: impl Into<String>,
        urgency: i32,
        timeout_ms: i32,
        actions: Vec<String>,
    ) -> Self {
        Self {
            id,
            app_name: app_name.into(),
            desktop_entry: desktop_entry.into(),
            app_icon: app_icon.into(),
            summary: summary.into(),
            body: body.into(),
            category: category.into(),
            stack_tag: stack_tag.into(),
            urgency,
            timeout_ms,
            actions,
            image: None,
        }
    }
}

/// One stored snooze: the notification and the UTC instant it should return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnoozeItem {
    pub notification: SnoozedNotification,
    pub wake_at: DateTime<FixedOffset>,
}

impl SnoozeItem {
    /// Decode one `snoozed.json` object. Returns `None` when `wakeAt` is
    /// missing or not a valid ISO-8601 timestamp (the C++ store skips such
    /// entries). Missing fields take the C++ defaults: strings empty,
    /// `urgency` 0, `timeout` -1, `actions` empty, id 0.
    pub fn from_json_value(v: &Value) -> Option<Self> {
        let empty = Map::new();
        let o = v.as_object().unwrap_or(&empty);
        let wake_at = parse_iso_datetime(&json_string(o.get("wakeAt")))?;
        let actions = o
            .get("actions")
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().map(|a| json_string(Some(a))).collect())
            .unwrap_or_default();
        let notification = SnoozedNotification {
            id: 0,
            app_name: json_string(o.get("app")),
            desktop_entry: json_string(o.get("desktopEntry")),
            app_icon: json_string(o.get("icon")),
            summary: json_string(o.get("summary")),
            body: json_string(o.get("body")),
            category: json_string(o.get("category")),
            stack_tag: json_string(o.get("stackTag")),
            urgency: json_i32(o.get("urgency"), 0),
            timeout_ms: json_i32(o.get("timeout"), -1),
            actions,
            image: None,
        };
        Some(Self {
            notification,
            wake_at,
        })
    }

    /// Encode exactly as `SnoozeStore::save`: all eleven fields, sorted by
    /// key by `serde_json`, `wakeAt` at second precision in ISO-8601 form.
    pub fn to_json_value(&self) -> Value {
        let mut o = Map::new();
        o.insert(
            "wakeAt".into(),
            Value::from(format_iso_datetime(&self.wake_at)),
        );
        o.insert("app".into(), Value::from(self.notification.app_name.clone()));
        o.insert("desktopEntry".into(), Value::from(self.notification.desktop_entry.clone()));
        o.insert("icon".into(), Value::from(self.notification.app_icon.clone()));
        o.insert("summary".into(), Value::from(self.notification.summary.clone()));
        o.insert("body".into(), Value::from(self.notification.body.clone()));
        o.insert("category".into(), Value::from(self.notification.category.clone()));
        o.insert("stackTag".into(), Value::from(self.notification.stack_tag.clone()));
        o.insert("urgency".into(), Value::from(self.notification.urgency));
        o.insert("timeout".into(), Value::from(self.notification.timeout_ms));
        o.insert(
            "actions".into(),
            Value::Array(
                self.notification
                    .actions
                    .iter()
                    .map(|a| Value::from(a.clone()))
                    .collect(),
            ),
        );
        Value::Object(o)
    }
}

/// Persisted store of snoozed notifications (`snoozed.json`).
///
/// Like the C++ class, constructing it reads the file; items whose wake time
/// is already due stay in the store until the caller asks for them with
/// [`SnoozeStore::wake_due`] (C++ queues that first sweep on the event loop so
/// signal connections are in place before anything is emitted).
#[derive(Debug, Clone)]
pub struct SnoozeStore {
    path: PathBuf,
    items: Vec<SnoozeItem>,
}

impl SnoozeStore {
    /// Default notiHub snooze path (`~/.local/share/notihub/snoozed.json`).
    pub fn default_path() -> PathBuf {
        crate::paths::snooze_file()
    }

    /// Open the default store.
    pub fn open_default() -> Self {
        Self::new(Self::default_path())
    }

    /// Open the store at `path`, loading whatever is there.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let mut store = Self::empty(path);
        store.load();
        store
    }

    /// Construct an empty store without reading the file.
    pub fn empty(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            items: Vec::new(),
        }
    }

    /// Injected store path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read `snoozed.json`, skipping entries with an invalid `wakeAt`. A
    /// missing file is empty; a corrupt file is set aside as `.corrupt` and
    /// treated as empty.
    pub fn load(&mut self) {
        self.items.clear();
        let arr = read_json_array(&self.path);
        for v in &arr {
            if let Some(item) = SnoozeItem::from_json_value(v) {
                self.items.push(item);
            }
        }
    }

    /// Write all items to `path` atomically (compact JSON array). Logs a
    /// warning on failure, like the C++ store.
    pub fn save(&self) -> io::Result<()> {
        let arr: Vec<Value> = self.items.iter().map(|i| i.to_json_value()).collect();
        let result = write_json_array(&self.path, &arr);
        if let Err(e) = &result {
            log::warn!("notihub: could not save {}: {}", self.path.display(), e);
        }
        result
    }

    /// Number of snoozed notifications.
    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// All stored items in insertion order.
    pub fn items(&self) -> &[SnoozeItem] {
        &self.items
    }

    /// The snoozed notifications in insertion order (without their wake times).
    pub fn notifications(&self) -> impl Iterator<Item = &SnoozedNotification> {
        self.items.iter().map(|i| &i.notification)
    }

    /// Snooze `n` for `minutes` (at least 1) from the current UTC time.
    /// Appends, saves and returns the wake time.
    pub fn snooze(&mut self, n: SnoozedNotification, minutes: i32) -> DateTime<FixedOffset> {
        self.snooze_at(n, minutes, Utc::now().fixed_offset())
    }

    /// Fallible variant of [`SnoozeStore::snooze`]: returns the save error
    /// instead of silently rolling back and reporting a wake time.
    pub fn try_snooze(
        &mut self,
        n: SnoozedNotification,
        minutes: i32,
    ) -> io::Result<DateTime<FixedOffset>> {
        self.try_snooze_at(n, minutes, Utc::now().fixed_offset())
    }

    /// Deterministic variant of [`SnoozeStore::snooze`] with an injected
    /// "now": `wakeAt = now + max(1, minutes) minutes`.
    pub fn snooze_at(
        &mut self,
        n: SnoozedNotification,
        minutes: i32,
        now: DateTime<FixedOffset>,
    ) -> DateTime<FixedOffset> {
        let wake_at = now + Duration::seconds(i64::from(minutes.max(1)) * 60);
        if self.try_snooze_at(n, minutes, now).is_err() {
            // Kept for API compatibility; the item was rolled back by
            // try_snooze_at and the caller has no way to observe the error.
        }
        wake_at
    }

    /// Fallible deterministic sibling of [`SnoozeStore::snooze_at`]. On a
    /// save failure the in-memory list is rolled back and the error is
    /// returned to the caller, so it can keep the notification open and
    /// report the failure instead of pretending the snooze succeeded.
    pub fn try_snooze_at(
        &mut self,
        n: SnoozedNotification,
        minutes: i32,
        now: DateTime<FixedOffset>,
    ) -> io::Result<DateTime<FixedOffset>> {
        let wake_at = now + Duration::seconds(i64::from(minutes.max(1)) * 60);
        self.items.push(SnoozeItem {
            notification: n,
            wake_at,
        });
        if let Err(e) = self.save() {
            self.items.pop();
            log::warn!("notihub: rolled back snooze after failed save: {}", self.path.display());
            return Err(e);
        }
        Ok(wake_at)
    }

    /// Remove and return everything whose wake time is `<= now`, in store
    /// order. When anything was due the reduced list is saved first (so a
    /// crash cannot deliver the same wake twice); a store with nothing due is
    /// left untouched and not rewritten.
    pub fn wake_due(&mut self, now: DateTime<FixedOffset>) -> Vec<SnoozedNotification> {
        let mut due = Vec::new();
        let mut keep = Vec::with_capacity(self.items.len());
        let original = self.items.clone();
        for item in self.items.drain(..) {
            if item.wake_at <= now {
                due.push(item.notification);
            } else {
                keep.push(item);
            }
        }
        self.items = keep;
        if !due.is_empty() && self.save().is_err() {
            self.items = original;
            log::warn!("notihub: rolled back due wakes after failed save: {}", self.path.display());
            return Vec::new();
        }
        due
    }

    /// Bring everything back now, whatever it was waiting for: saves an empty
    /// list (unless already empty, in which case nothing is written) and
    /// returns every notification in store order.
    pub fn wake_all(&mut self) -> Vec<SnoozedNotification> {
        if self.items.is_empty() {
            return Vec::new();
        }
        let items = std::mem::take(&mut self.items);
        if self.save().is_err() {
            self.items = items;
            log::warn!("notihub: rolled back wake-all after failed save: {}", self.path.display());
            return Vec::new();
        }
        items.into_iter().map(|i| i.notification).collect()
    }

    /// Remove one item by position (the C++ store has no public equivalent;
    /// this is the per-item removal for the daemon UI). Saves when an item was
    /// removed and returns it.
    pub fn remove(&mut self, index: usize) -> Option<SnoozedNotification> {
        if index >= self.items.len() {
            return None;
        }
        let item = self.items.remove(index);
        if self.save().is_err() {
            self.items.insert(index, item);
            log::warn!("notihub: rolled back snooze removal after failed save: {}", self.path.display());
            return None;
        }
        Some(item.notification)
    }

    /// Earliest wake time, for arming a timer.
    pub fn next_wake_at(&self) -> Option<DateTime<FixedOffset>> {
        self.items.iter().map(|i| i.wake_at).min()
    }

    /// Milliseconds until the earliest wake, clamped to `[0, 1 hour]` like
    /// `SnoozeStore::rearm` (0 = already due, fire now). `None` when empty.
    pub fn next_delay_ms(&self, now: DateTime<FixedOffset>) -> Option<u64> {
        let wake = self.next_wake_at()?;
        let ms = (wake - now).num_milliseconds();
        Some(ms.clamp(0, MAX_WAKE_DELAY_MS as i64) as u64)
    }

    /// Whether the store file exists (for diagnostics).
    pub fn file_exists(&self) -> bool {
        fs::metadata(&self.path).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_snooze_reports_save_failure_and_rolls_back() {
        let dir = std::env::temp_dir().join(format!(
            "notihub-snooze-fail-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        // A path that is itself a directory always fails to save (rename
        // cannot replace a directory with the temporary regular file).
        let blocked = dir.join("snoozed.json");
        fs::create_dir_all(&blocked).unwrap();
        let mut store = SnoozeStore::new(blocked);
        let mut n = SnoozedNotification::default();
        n.id = 7;
        n.app_name = "mail".into();
        n.summary = "hi".into();
        let now = Utc::now().fixed_offset();
        let err = store.try_snooze_at(n, 5, now).unwrap_err();
        assert!(!err.to_string().is_empty());
        assert!(store.is_empty(), "failed snooze must not leave a ghost item");
        assert_eq!(store.count(), 0);
        // The legacy infallible helper must not report success either: no item.
        let mut n2 = SnoozedNotification::default();
        n2.id = 8;
        let _ = store.snooze_at(n2, 5, now);
        assert!(store.is_empty());
    }
}
