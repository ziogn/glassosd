//! Notification history: persistence, grouping, collapsing and search.
//!
//! Port of the C++ `HistoryModel` (src/historymodel.{h,cpp}) and the shared
//! `JsonStore` helpers (src/jsonstore.h). The module owns its own records so it
//! has no dependency on the daemon's `notification`/`model` modules; a
//! notification is projected into a [`HistoryEntry`] by the caller.
//!
//! Persistence contract (REQ-08): the `history.json` array, field names, ISO
//! date format, compact serialisation, atomic replace and `.corrupt` backup
//! match the C++ implementation byte for byte for data it writes.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use serde_json::{Map, Value};

/// Default history capacity (`Notifications/HistoryLength`).
pub const DEFAULT_CAPACITY: usize = 200;
/// Default `Notifications/AutoCollapseOver`.
pub const DEFAULT_AUTO_COLLAPSE_OVER: i32 = 3;
/// Default `Notifications/NewestFirst` (the C++ model starts newest-first).
pub const DEFAULT_NEWEST_FIRST: bool = true;
/// Debounce interval for writing history back to disk.
pub const SAVE_DEBOUNCE_MS: u64 = 1500;
/// Delay before retrying a failed history write (#30).
pub const SAVE_RETRY_MS: u64 = 5_000;
/// Debounce interval for applying a search term.
pub const SEARCH_DEBOUNCE_MS: u64 = 150;
/// Top bit reserved for notification ids minted by the portal backend.
pub const PORTAL_ID_MASK: u32 = 1 << 31;

// ---------------------------------------------------------------------------
// Shared JSON / filesystem helpers (also used by `snooze`)
// ---------------------------------------------------------------------------

/// `QJsonValue::toString()`: only a JSON string yields a value.
pub(crate) fn json_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// `QJsonValue::toInteger()` with a fallback (integral numbers, including
/// `1.0`-style doubles; strings/bools are not numbers and yield the default).
pub(crate) fn json_i64(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(u) = n.as_u64() {
                u as i64
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() {
                    f.trunc() as i64
                } else {
                    default
                }
            } else {
                default
            }
        }
        _ => default,
    }
}

/// `QJsonValue::toInt()` with a fallback.
pub(crate) fn json_i32(v: Option<&Value>, default: i32) -> i32 {
    match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i32::try_from(i).unwrap_or(default)
            } else if let Some(u) = n.as_u64() {
                i32::try_from(u).unwrap_or(default)
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f >= i32::MIN as f64 && f <= i32::MAX as f64 {
                    f.trunc() as i32
                } else {
                    default
                }
            } else {
                default
            }
        }
        _ => default,
    }
}

fn truncate_to_millis(dt: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
    let nanos = dt.nanosecond();
    let truncated = (nanos / 1_000_000) * 1_000_000;
    dt.with_nanosecond(truncated).unwrap_or(dt)
}

/// Normalise a trailing `+HHMM` / `-HHMM` offset to `+HH:MM` / `-HH:MM`, which
/// Qt's ISO parser accepts alongside the colon form.
fn normalize_zone(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() >= 5 {
        let sign = bytes[bytes.len() - 5];
        if (sign == b'+' || sign == b'-')
            && bytes[bytes.len() - 4..].iter().all(|b| b.is_ascii_digit())
        {
            let mut out = String::with_capacity(s.len() + 1);
            out.push_str(&s[..s.len() - 2]);
            out.push(':');
            out.push_str(&s[s.len() - 2..]);
            return out;
        }
    }
    s.to_string()
}

/// Parse the ISO-8601 subset `QDateTime::fromString(..., Qt::ISODate)` accepts:
/// `Z` / offset / no suffix (interpreted as local time), optional fractional
/// seconds (kept to millisecond precision, like Qt), date-only at midnight.
/// Returns `None` for an invalid timestamp.
pub fn parse_iso_datetime(s: &str) -> Option<DateTime<FixedOffset>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(truncate_to_millis(dt));
    }
    let normalized = normalize_zone(s);
    if normalized != s {
        if let Ok(dt) = DateTime::parse_from_rfc3339(&normalized) {
            return Some(truncate_to_millis(dt));
        }
    }
    let naive = NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%dT%H:%M").ok())
        .or_else(|| {
            NaiveDate::parse_from_str(&normalized, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
        })?;
    let local = Local.from_local_datetime(&naive).earliest()?;
    Some(truncate_to_millis(local.fixed_offset()))
}

/// Format like `QDateTime::toString(Qt::ISODate)`: seconds precision, `Z` for
/// a zero offset, `+HH:MM`/`-HH:MM` otherwise (an offset loaded from disk is
/// preserved on write-back, matching Qt).
pub fn format_iso_datetime(dt: &DateTime<FixedOffset>) -> String {
    let secs = dt.format("%Y-%m-%dT%H:%M:%S").to_string();
    let offset = dt.offset().local_minus_utc();
    if offset == 0 {
        format!("{secs}Z")
    } else {
        let sign = if offset < 0 { '-' } else { '+' };
        let abs = offset.abs();
        format!("{secs}{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60)
    }
}

fn aside_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn temp_path_for(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut name = path
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("tmp"));
    name.push(format!(".tmp.{}.{}.{}", std::process::id(), n, nanos));
    path.with_file_name(name)
}

/// Write `bytes` to a fresh file beside `path` and rename it over `path`, so a
/// reader never observes a half-written file (`QSaveFile`). Returns an error
/// (and removes the temporary file) without touching the destination on
/// failure.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp = temp_path_for(path);
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    let write_result = (|| -> io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        if let Some(perms) = existing_perms {
            fs::set_permissions(&tmp, perms)?;
        }
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Read a JSON array exactly like `JsonStore::read`: a missing/unreadable file
/// is an empty list (not an error); an empty/whitespace file is an empty list;
/// anything that does not parse as an array is copied aside to
/// `<path>.corrupt` atomically before returning an empty list.
pub(crate) fn read_json_array(path: &Path) -> Vec<Value> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(_) => return Vec::new(),
    };
    let parsed: Result<Value, serde_json::Error> = serde_json::from_slice(&bytes);
    let reason = match &parsed {
        Ok(Value::Array(arr)) => return arr.clone(),
        Ok(_) => "not a list".to_string(),
        Err(e) => {
            if bytes.iter().all(|b| b.is_ascii_whitespace()) {
                return Vec::new();
            }
            e.to_string()
        }
    };
    let aside = aside_path(path, ".corrupt");
    let kept = write_atomic(&aside, &bytes).is_ok();
    log::warn!(
        "notihub: {} could not be read ({}){}",
        path.display(),
        reason,
        if kept {
            format!("; the file has been kept as {}", aside.display())
        } else {
            "; it could not be copied aside either".to_string()
        }
    );
    Vec::new()
}

pub(crate) fn write_json_array(path: &Path, arr: &[Value]) -> io::Result<()> {
    let bytes = serde_json::to_vec(&Value::Array(arr.to_vec())).map_err(io::Error::other)?;
    write_atomic(path, &bytes)
}

/// `QUrl::toPercentEncoding()` with its default exclude set: unreserved
/// `A-Za-z0-9-._~` pass through, every other UTF-8 byte becomes `%XX`.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

/// Inline image pixels attached to a notification (the freedesktop
/// `image-data` hint), mirroring `ImageData` in src/notification.h. History
/// keeps it in memory for the image provider and never writes it to disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryImage {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub has_alpha: bool,
    pub bits_per_sample: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

impl HistoryImage {
    /// Largest edge accepted off the wire (`ImageData::maxWireEdge`).
    pub const MAX_WIRE_EDGE: i32 = 8192;
    /// Largest edge kept once an image has arrived (`ImageData::maxStoredEdge`).
    pub const MAX_STORED_EDGE: i32 = 512;

    /// Length excluding padding in the final row, matching `ImageData::expectedLength`.
    pub fn expected_length(&self) -> i64 {
        (self.height as i64 - 1) * self.rowstride as i64
            + self.width as i64
                * ((self.channels as i64 * self.bits_per_sample as i64 + 7) / 8)
    }

    /// `ImageData::isValid`: header describes 8-bit RGB/RGBA pixels the buffer
    /// actually holds.
    pub fn is_valid(&self) -> bool {
        if self.width <= 0
            || self.height <= 0
            || self.width > Self::MAX_WIRE_EDGE
            || self.height > Self::MAX_WIRE_EDGE
        {
            return false;
        }
        if self.bits_per_sample != 8 || (self.channels != 3 && self.channels != 4) {
            return false;
        }
        if (self.rowstride as i64) < self.width as i64 * self.channels as i64 {
            return false;
        }
        self.data.len() as i64 >= self.expected_length()
    }
}

/// One notification in the history backlog. The persisted fields match
/// `HistoryModel::save`/`load`; `image` and `history_ignore` are transient
/// (never written), like the corresponding `Notification` fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: u32,
    pub app_name: String,
    /// `desktop-entry` hint; the better group key when present.
    pub desktop_entry: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    /// 0 low, 1 normal, 2 critical; kept as the raw integer from the file.
    pub urgency: i32,
    /// Arrival time. `None` is an invalid/missing `at` field (printed as `""`).
    pub received: Option<DateTime<FixedOffset>>,
    /// How many identical arrivals this row stands for (1 = once).
    pub repeat_count: i32,
    /// Inline pixels, never persisted.
    pub image: Option<HistoryImage>,
    /// Rule flag from an incoming notification: do not record at all.
    pub history_ignore: bool,
}

impl Default for HistoryEntry {
    fn default() -> Self {
        Self {
            id: 0,
            app_name: String::new(),
            desktop_entry: String::new(),
            app_icon: String::new(),
            summary: String::new(),
            body: String::new(),
            urgency: 1,
            received: None,
            repeat_count: 1,
            image: None,
            history_ignore: false,
        }
    }
}

impl HistoryEntry {
    /// `Notification::groupKey()`: desktop entry if set, otherwise app name.
    pub fn group_key(&self) -> &str {
        if self.desktop_entry.is_empty() {
            &self.app_name
        } else {
            &self.desktop_entry
        }
    }

    /// Whether an inline image is present and structurally valid.
    pub fn has_valid_image(&self) -> bool {
        self.image.as_ref().is_some_and(|i| i.is_valid())
    }

    /// Set the arrival time from a UTC instant (what `QDateTime::currentDateTimeUtc()` gives).
    pub fn set_received_utc(&mut self, now: DateTime<Utc>) {
        self.received = Some(now.fixed_offset());
    }

    /// Decode one entry from its `history.json` object. Missing/wrongly-typed
    /// fields take the same defaults as `HistoryModel::load`.
    pub fn from_json_value(v: &Value) -> Self {
        let empty = Map::new();
        let o = v.as_object().unwrap_or(&empty);
        Self {
            id: json_i64(o.get("id"), 0) as u32,
            app_name: json_string(o.get("app")),
            desktop_entry: json_string(o.get("desktopEntry")),
            app_icon: json_string(o.get("icon")),
            summary: json_string(o.get("summary")),
            body: json_string(o.get("body")),
            urgency: json_i32(o.get("urgency"), 1),
            received: parse_iso_datetime(&json_string(o.get("at"))),
            repeat_count: json_i32(o.get("repeats"), 1),
            image: None,
            history_ignore: false,
        }
    }

    /// Encode one entry exactly as `HistoryModel::save` does: all fields
    /// present, `repeats` only when > 1, image omitted.
    pub fn to_json_value(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), Value::from(self.id));
        o.insert("app".into(), Value::from(self.app_name.clone()));
        o.insert("desktopEntry".into(), Value::from(self.desktop_entry.clone()));
        o.insert("icon".into(), Value::from(self.app_icon.clone()));
        o.insert("summary".into(), Value::from(self.summary.clone()));
        o.insert("body".into(), Value::from(self.body.clone()));
        o.insert("urgency".into(), Value::from(self.urgency));
        o.insert(
            "at".into(),
            Value::from(
                self.received
                    .as_ref()
                    .map(format_iso_datetime)
                    .unwrap_or_default(),
            ),
        );
        if self.repeat_count > 1 {
            o.insert("repeats".into(), Value::from(self.repeat_count));
        }
        Value::Object(o)
    }
}

/// One visible row: either a group header or a notification entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub header: bool,
    pub group_key: String,
    /// Header rows only: the group's app name.
    pub app_name: String,
    /// Header rows only: the group's icon name (raw, not the image:// URL).
    pub icon: String,
    /// Header rows only: occurrences (arrivals, not rows) in the group.
    pub count: i32,
    /// Header rows only: whether the group is folded.
    pub collapsed: bool,
    /// Entry rows only.
    pub entry: Option<HistoryEntry>,
}

impl HistoryRow {
    /// `AppNameRole`: header app name, or the entry's app name.
    pub fn display_app_name(&self) -> &str {
        if self.header {
            &self.app_name
        } else {
            self.entry.as_ref().map_or("", |e| e.app_name.as_str())
        }
    }

    /// `HeaderIconRole`: `image://icon/<name>` for a header with an icon.
    pub fn header_icon_source(&self) -> String {
        if self.icon.is_empty() {
            String::new()
        } else {
            format!("image://icon/{}", self.icon)
        }
    }

    /// `IdRole` (entry rows only).
    pub fn id(&self) -> Option<u32> {
        self.entry.as_ref().map(|e| e.id)
    }

    /// `SummaryRole` (entry rows only).
    pub fn summary(&self) -> Option<&str> {
        self.entry.as_ref().map(|e| e.summary.as_str())
    }

    /// `BodyRole` (entry rows only).
    pub fn body(&self) -> Option<&str> {
        self.entry.as_ref().map(|e| e.body.as_str())
    }

    /// `UrgencyRole` (entry rows only).
    pub fn urgency(&self) -> Option<i32> {
        self.entry.as_ref().map(|e| e.urgency)
    }

    /// `RepeatCountRole` (entry rows only).
    pub fn repeat_count(&self) -> Option<i32> {
        self.entry.as_ref().map(|e| e.repeat_count)
    }

    /// `WhenRole`: local `HH:mm`, empty when the arrival time is invalid.
    pub fn when(&self) -> Option<String> {
        self.entry.as_ref().map(|e| {
            e.received
                .as_ref()
                .map(|dt| dt.with_timezone(&Local).format("%H:%M").to_string())
                .unwrap_or_default()
        })
    }

    /// `IconSourceRole` (entry rows only): inline image URL when the entry
    /// carries valid pixels, otherwise the app icon, otherwise empty.
    pub fn icon_source(&self) -> Option<String> {
        let e = self.entry.as_ref()?;
        if e.has_valid_image() {
            return Some(format!(
                "image://notifyimage/h{}/{}",
                e.id,
                percent_encode(&e.app_name)
            ));
        }
        if e.app_icon.is_empty() {
            Some(String::new())
        } else {
            Some(format!("image://icon/{}", e.app_icon))
        }
    }
}

/// What `activate_entry` asks the daemon to do: open the original
/// notification's default action if still live, else launch the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryActivation {
    pub id: u32,
    pub desktop_entry: String,
}

/// Result of [`HistoryModel::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickOutcome {
    /// The pending search term was applied (rows rebuilt).
    pub search_applied: bool,
    /// The pending history write ran successfully.
    pub saved: bool,
    /// The pending history write ran and failed.
    pub save_failed: bool,
}

/// A serialized history snapshot ready to be written outside the state lock
/// (#5/#17). Call [`HistorySaveJob::write`] and report the result through
/// [`HistoryModel::finish_save`].
#[derive(Debug, Clone)]
pub struct HistorySaveJob {
    pub path: PathBuf,
    pub json: String,
    generation: u64,
}

impl HistorySaveJob {
    /// Atomically replace `path` with this snapshot. Blocking IO; safe to call
    /// while not holding the daemon state lock.
    pub fn write(&self) -> io::Result<()> {
        write_atomic(&self.path, self.json.as_bytes())
    }
}

// ---------------------------------------------------------------------------
// HistoryModel
// ---------------------------------------------------------------------------

/// Pure port of the C++ `HistoryModel`: the full backlog, the flat row list
/// (group headers + entries), collapse state, search/filter, capacity and the
/// debounced write-back.
///
/// Timers are explicit: the daemon drives [`HistoryModel::tick`] with elapsed
/// milliseconds (or calls [`HistoryModel::apply_search`] /
/// [`HistoryModel::save`] directly), so behaviour is deterministic in tests.
pub struct HistoryModel {
    path: PathBuf,
    all: Vec<HistoryEntry>,
    rows: Vec<HistoryRow>,
    filter: String,
    search: String,
    applied_search: String,
    match_count: usize,
    filter_label: String,
    capacity: usize,
    panel_open: bool,
    newest_first: bool,
    app_settings_visible: bool,
    unread: usize,
    max_loaded_id: u32,
    max_loaded_portal_id: u32,
    collapsed: HashSet<String>,
    expanded: HashSet<String>,
    always_collapsed: HashSet<String>,
    auto_collapse_over: i32,
    save_timer_ms: Option<u64>,
    search_timer_ms: Option<u64>,
    save_generation: u64,
}

impl HistoryModel {
    /// Default notiHub history path (`~/.local/share/notihub/history.json`).
    pub fn default_path() -> PathBuf {
        crate::paths::history_file()
    }

    /// Open the default store with the given capacity (from `HistoryLength`).
    pub fn open_default(capacity: usize) -> Self {
        Self::new(Self::default_path(), capacity)
    }

    /// Construct a model at `path` with `capacity` applied *before* the file is
    /// read, then load it — matching the C++ constructor, which reads
    /// `HistoryLength` up front so a raised limit does not lose entries past
    /// 200 on the next start. Capacity is clamped to at least 1.
    pub fn new(path: impl Into<PathBuf>, capacity: usize) -> Self {
        let mut model = Self::empty(path, capacity);
        model.load();
        model
    }

    /// Construct an empty model (no file read) with the given capacity.
    pub fn empty(path: impl Into<PathBuf>, capacity: usize) -> Self {
        Self {
            path: path.into(),
            all: Vec::new(),
            rows: Vec::new(),
            filter: String::new(),
            search: String::new(),
            applied_search: String::new(),
            match_count: 0,
            filter_label: String::new(),
            capacity: capacity.max(1),
            panel_open: false,
            newest_first: DEFAULT_NEWEST_FIRST,
            app_settings_visible: false,
            unread: 0,
            max_loaded_id: 0,
            max_loaded_portal_id: 0,
            collapsed: HashSet::new(),
            expanded: HashSet::new(),
            always_collapsed: HashSet::new(),
            auto_collapse_over: DEFAULT_AUTO_COLLAPSE_OVER,
            save_timer_ms: None,
            search_timer_ms: None,
            save_generation: 0,
        }
    }

    /// Injected store path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read `history.json` from `path` (missing file = empty, corrupt file is
    /// set aside as `.corrupt`), sort by arrival, fold duplicates written by
    /// older builds, trim to capacity and rebuild rows. Never schedules a save.
    pub fn load(&mut self) {
        let arr = read_json_array(&self.path);
        self.all.clear();
        self.max_loaded_id = 0;
        self.max_loaded_portal_id = 0;
        for v in &arr {
            let n = HistoryEntry::from_json_value(v);
            if n.id & PORTAL_ID_MASK != 0 {
                self.max_loaded_portal_id = self.max_loaded_portal_id.max(n.id);
            } else {
                self.max_loaded_id = self.max_loaded_id.max(n.id);
            }
            self.all.push(n);
        }

        // Newest first by arrival; stable so equal timestamps keep file order.
        // An invalid timestamp is `None` and sorts after every valid one, as
        // Qt's invalid QDateTime does.
        self.all.sort_by(|a, b| b.received.cmp(&a.received));

        // Fold byte-identical rows an older build wrote one per arrival. The
        // newest occurrence keeps its position and the counts add up.
        let mut first_at: HashMap<(String, String, String), usize> = HashMap::new();
        let mut i = 0;
        while i < self.all.len() {
            let key = (
                self.all[i].app_name.clone(),
                self.all[i].summary.clone(),
                self.all[i].body.clone(),
            );
            if let Some(&seen) = first_at.get(&key) {
                let add = self.all[i].repeat_count;
                self.all[seen].repeat_count = self.all[seen].repeat_count.saturating_add(add);
                self.all.remove(i);
            } else {
                first_at.insert(key, i);
                i += 1;
            }
        }

        // Trim only after sorting and folding: an out-of-order file or a file
        // full of duplicates must not push newer entries out.
        while self.all.len() > self.capacity {
            self.all.pop();
        }
        self.rebuild();
    }

    /// Write the current backlog to `path` atomically (compact JSON array).
    /// Clears a pending debounced save only when the write succeeds; a failure
    /// is logged and arms a retry after [`SAVE_RETRY_MS`] (#30).
    pub fn save(&mut self) -> io::Result<()> {
        self.save_inner()
    }

    fn save_inner(&mut self) -> io::Result<()> {
        let arr: Vec<Value> = self.all.iter().map(|n| n.to_json_value()).collect();
        let result = write_json_array(&self.path, &arr);
        match &result {
            Ok(()) => self.save_timer_ms = None,
            Err(e) => {
                log::warn!("notihub: could not save {}: {}", self.path.display(), e);
                self.save_timer_ms = Some(SAVE_RETRY_MS);
            }
        }
        result
    }

    fn schedule_save(&mut self) {
        self.save_timer_ms = Some(SAVE_DEBOUNCE_MS);
        self.save_generation = self.save_generation.wrapping_add(1);
    }

    fn serialize_backlog(&self) -> io::Result<String> {
        let arr: Vec<Value> = self.all.iter().map(|n| n.to_json_value()).collect();
        serde_json::to_string(&Value::Array(arr)).map_err(io::Error::other)
    }

    /// Advance the model's clocks by `elapsed_ms`. Fires the search debounce
    /// (150 ms) and the save debounce (1500 ms) when due. Deterministic
    /// replacement for the QTimers.
    pub fn tick(&mut self, elapsed_ms: u64) -> TickOutcome {
        let mut out = TickOutcome::default();
        self.tick_search(elapsed_ms, &mut out);
        if let Some(rem) = self.save_timer_ms {
            if elapsed_ms >= rem {
                match self.save_inner() {
                    Ok(()) => out.saved = true,
                    Err(_) => out.save_failed = true,
                }
            } else {
                self.save_timer_ms = Some(rem - elapsed_ms);
            }
        }
        out
    }

    fn tick_search(&mut self, elapsed_ms: u64, out: &mut TickOutcome) {
        if let Some(rem) = self.search_timer_ms {
            if elapsed_ms >= rem {
                self.search_timer_ms = None;
                self.applied_search = self.search.clone();
                self.rebuild();
                out.search_applied = true;
            } else {
                self.search_timer_ms = Some(rem - elapsed_ms);
            }
        }
    }

    /// Advance the search clock like [`HistoryModel::tick`] but never perform
    /// file IO. When the save debounce is due the timer is left at `Some(0)`
    /// so the caller can take a [`HistorySaveJob`] and write outside the lock.
    pub fn tick_without_save(&mut self, elapsed_ms: u64) -> TickOutcome {
        let mut out = TickOutcome::default();
        self.tick_search(elapsed_ms, &mut out);
        if let Some(rem) = self.save_timer_ms {
            if rem == 0 {
                // Already due and waiting for the caller to take the job.
            } else if elapsed_ms >= rem {
                self.save_timer_ms = Some(0);
            } else {
                self.save_timer_ms = Some(rem - elapsed_ms);
            }
        }
        out
    }

    /// Take the pending history snapshot regardless of whether its debounce is
    /// due yet (used for explicit flushes/shutdown). Clears the timer; the
    /// caller writes the job off-lock and reports back via `finish_save`.
    pub fn take_save_job(&mut self) -> Option<HistorySaveJob> {
        self.save_timer_ms?;
        self.save_timer_ms = None;
        match self.serialize_backlog() {
            Ok(json) => Some(HistorySaveJob {
                path: self.path.clone(),
                json,
                generation: self.save_generation,
            }),
            Err(e) => {
                log::warn!("notihub: could not save {}: {}", self.path.display(), e);
                self.save_timer_ms = Some(SAVE_RETRY_MS);
                None
            }
        }
    }

    /// Take a save job once the debounce marked it due via
    /// [`HistoryModel::tick_without_save`].
    pub fn take_pending_save(&mut self) -> Option<HistorySaveJob> {
        if self.save_timer_ms != Some(0) {
            return None;
        }
        self.take_save_job()
    }

    /// Report the result of writing a job obtained from `take_save_job` or
    /// `take_pending_save`. Success clears the timer only if no newer change
    /// was scheduled meanwhile; failure keeps a retry pending (bounded below
    /// by [`SAVE_RETRY_MS`]) and returns the error (#30).
    pub fn finish_save(&mut self, job: HistorySaveJob, result: io::Result<()>) -> io::Result<()> {
        match result {
            Ok(()) => {
                if self.save_generation == job.generation {
                    self.save_timer_ms = None;
                }
                Ok(())
            }
            Err(e) => {
                log::warn!("notihub: could not save {}: {}", job.path.display(), e);
                self.save_timer_ms = Some(
                    self.save_timer_ms
                        .map_or(SAVE_RETRY_MS, |t| t.min(SAVE_RETRY_MS)),
                );
                Err(e)
            }
        }
    }

    /// Synchronously flush any pending history snapshot (shutdown path).
    pub fn flush_pending(&mut self) -> io::Result<()> {
        let Some(job) = self.take_save_job() else {
            return Ok(());
        };
        let result = job.write();
        self.finish_save(job, result)
    }

    /// Whether a debounced save is waiting for `tick`.
    pub fn save_pending(&self) -> bool {
        self.save_timer_ms.is_some()
    }

    /// Whether a debounced search is waiting for `tick`.
    pub fn search_pending(&self) -> bool {
        self.search_timer_ms.is_some()
    }

    /// `total()`: the whole backlog, up to capacity.
    pub fn total(&self) -> usize {
        self.all.len()
    }

    /// Arrivals since the centre was last opened.
    pub fn unread(&self) -> usize {
        self.unread
    }

    /// Filter-as-you-type text (may be ahead of `applied_search` while a
    /// debounce is pending).
    pub fn search(&self) -> &str {
        &self.search
    }

    /// The search text the rows were last filtered with.
    pub fn applied_search(&self) -> &str {
        &self.applied_search
    }

    /// Set the search text. Trims it; ignoring a repeat of the current text.
    /// A non-empty search clears the group filter (searching is a
    /// whole-history question). Filtering itself is debounced: call
    /// [`HistoryModel::tick`] with >= 150 ms, or call
    /// [`HistoryModel::apply_search`] / [`HistoryModel::set_search_immediate`].
    pub fn set_search(&mut self, text: &str) {
        let trimmed = text.trim();
        if self.search == trimmed {
            return;
        }
        self.search = trimmed.to_string();
        if !self.search.is_empty() {
            self.filter.clear();
        }
        self.search_timer_ms = Some(SEARCH_DEBOUNCE_MS);
    }

    /// Set the search text and apply it at once (the synchronous-caller path
    /// the C++ model takes when there is no event loop to deliver a timer).
    pub fn set_search_immediate(&mut self, text: &str) {
        let trimmed = text.trim();
        if self.search == trimmed && self.search_timer_ms.is_none() {
            return;
        }
        self.search = trimmed.to_string();
        if !self.search.is_empty() {
            self.filter.clear();
        }
        self.search_timer_ms = None;
        self.apply_search();
    }

    /// Apply the current search text now (stops the debounce timer).
    pub fn apply_search(&mut self) {
        self.search_timer_ms = None;
        self.applied_search = self.search.clone();
        self.rebuild();
    }

    /// Number of entries matching the current filter and applied search.
    pub fn match_count(&self) -> usize {
        self.match_count
    }

    /// Group key being drilled into; empty shows everything.
    pub fn group_filter(&self) -> &str {
        &self.filter
    }

    /// App name for the active group filter (resolved during rebuild, empty
    /// when there is no filter or no matching entry yet).
    pub fn group_filter_label(&self) -> &str {
        &self.filter_label
    }

    /// Set the group filter (`""` clears it).
    pub fn set_group_filter(&mut self, key: &str) {
        if self.filter == key {
            return;
        }
        self.filter = key.to_string();
        self.rebuild();
    }

    /// `clearFilter()`.
    pub fn clear_filter(&mut self) {
        self.set_group_filter("");
    }

    /// Whether the drill-in should also show the per-app settings panel.
    pub fn app_settings_visible(&self) -> bool {
        self.app_settings_visible
    }

    pub fn panel_open(&self) -> bool {
        self.panel_open
    }

    /// Clear the unread counter without changing the panel or any other view
    /// state (#47). Used by the daemon when a notification is marked read from
    /// outside the notification centre; unread is memory-only, so no save is
    /// scheduled.
    pub fn mark_read(&mut self) {
        self.unread = 0;
    }

    /// Open/close the notification centre. Opening clears unread; closing
    /// drops the group filter, pending/applied search and the app settings
    /// panel, and folds back groups that were expanded only temporarily
    /// because of an `always_collapsed` rule.
    pub fn set_panel_open(&mut self, open: bool) {
        if self.panel_open == open {
            return;
        }
        self.panel_open = open;
        if open {
            self.unread = 0;
        } else {
            self.search_timer_ms = None;
            let had_applied_search = !self.applied_search.is_empty();
            self.search.clear();
            self.applied_search.clear();
            self.app_settings_visible = false;
            let mut expanded_changed = false;
            if !self.always_collapsed.is_empty() {
                for n in &self.all {
                    if self.always_collapsed.contains(&n.app_name) {
                        expanded_changed |= self.expanded.remove(n.group_key());
                    }
                }
            }
            if !self.filter.is_empty() {
                self.set_group_filter("");
            } else if had_applied_search || expanded_changed {
                self.rebuild();
            }
        }
    }

    pub fn toggle_panel(&mut self) {
        let open = !self.panel_open;
        self.set_panel_open(open);
    }

    /// Whether the newest entry is listed at the top (false = message-thread
    /// order with the newest at the bottom).
    pub fn newest_first(&self) -> bool {
        self.newest_first
    }

    pub fn set_newest_first(&mut self, on: bool) {
        if self.newest_first == on {
            return;
        }
        self.newest_first = on;
        self.rebuild();
    }

    /// Highest non-portal id present in the file (seed the server's counter
    /// above this so ids never collide with history after a restart).
    pub fn max_loaded_id(&self) -> u32 {
        self.max_loaded_id
    }

    /// Highest portal id (top bit set) present in the file.
    pub fn max_loaded_portal_id(&self) -> u32 {
        self.max_loaded_portal_id
    }

    /// Current capacity (>= 1).
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Live capacity change (`HistoryLength`): clamps to >= 1, trims the oldest
    /// entries, rebuilds and schedules a save when anything was trimmed.
    pub fn set_capacity(&mut self, n: usize) {
        self.capacity = n.max(1);
        let mut trimmed = false;
        while self.all.len() > self.capacity {
            self.all.pop();
            trimmed = true;
        }
        self.rebuild();
        if trimmed {
            self.schedule_save();
        }
    }

    pub fn auto_collapse_over(&self) -> i32 {
        self.auto_collapse_over
    }

    /// Group size at which a group starts folded (0 disables auto-collapse).
    pub fn set_auto_collapse_over(&mut self, n: i32) {
        self.auto_collapse_over = n.max(0);
        self.rebuild();
    }

    /// Record an arriving notification: ignored when `history_ignore`, counts
    /// unread unless the centre is open, updates in place on a matching
    /// `(id, app)` replacement, folds a byte-identical repeat into a count, or
    /// prepends a new entry and trims to capacity. Data changes schedule the
    /// debounced save.
    pub fn record(&mut self, n: HistoryEntry) {
        if n.history_ignore {
            return;
        }
        if !self.panel_open {
            self.unread += 1;
        }

        // A replaces_id notification is the same message updating itself; the
        // app name must match too, since ids restart every daemon launch.
        if let Some(idx) = self
            .all
            .iter()
            .position(|old| old.id == n.id && old.app_name == n.app_name)
        {
            self.all[idx] = n;
            self.rebuild();
            self.schedule_save();
            return;
        }

        // Byte-identical repeat: one counted entry, moved to the front because
        // history is ordered by when something last occurred.
        if let Some(idx) = self.all.iter().position(|old| {
            old.app_name == n.app_name && old.summary == n.summary && old.body == n.body
        }) {
            let old = self.all[idx].clone();
            let mut merged = n;
            merged.repeat_count = old.repeat_count.saturating_add(1);
            if merged.app_icon.is_empty() && !merged.has_valid_image() {
                merged.app_icon = old.app_icon.clone();
            }
            if !merged.has_valid_image() && old.has_valid_image() {
                merged.image = old.image.clone();
            }
            self.all.remove(idx);
            self.all.insert(0, merged);
            self.rebuild();
            self.schedule_save();
            return;
        }

        self.all.insert(0, n);
        while self.all.len() > self.capacity {
            self.all.pop();
        }
        self.rebuild();
        self.schedule_save();
    }

    /// Inline image for the image provider: first entry with `id` and (when
    /// `app_name` is non-empty) that app name.
    pub fn image_for(&self, id: u32, app_name: &str) -> Option<&HistoryImage> {
        self.all
            .iter()
            .find(|n| n.id == id && (app_name.is_empty() || n.app_name == app_name))
            .and_then(|n| n.image.as_ref())
    }

    /// Flat row list: group headers and entries in display order.
    pub fn rows(&self) -> &[HistoryRow] {
        &self.rows
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn row(&self, index: usize) -> Option<&HistoryRow> {
        self.rows.get(index)
    }

    /// The backlog, newest first (before grouping/filtering).
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.all
    }

    /// Remove an entry row (headers are ignored), matching id and app name.
    /// Returns whether anything was removed.
    pub fn remove_at(&mut self, row: usize) -> bool {
        let Some(r) = self.rows.get(row) else {
            return false;
        };
        if r.header {
            return false;
        }
        let Some(entry) = &r.entry else {
            return false;
        };
        let id = entry.id;
        let app_name = entry.app_name.clone();
        let before = self.all.len();
        self.all
            .retain(|n| !(n.id == id && n.app_name == app_name));
        self.rebuild();
        let removed = self.all.len() != before;
        if removed {
            self.schedule_save();
        }
        removed
    }

    /// Clear everything on screen: the whole backlog, or only the group
    /// currently filtered to. Schedules a save when anything was removed.
    pub fn clear_all(&mut self) {
        let before = self.all.len();
        if self.filter.is_empty() {
            self.all.clear();
        } else {
            let filter = self.filter.clone();
            self.all.retain(|n| n.group_key() != filter);
        }
        self.rebuild();
        if self.all.len() != before {
            self.schedule_save();
        }
    }

    /// Open the centre on one app's notifications. `with_settings` decides
    /// whether the per-app settings panel is shown too.
    pub fn show_group(&mut self, key: &str, with_settings: bool) {
        if key.is_empty() {
            return;
        }
        self.app_settings_visible = with_settings;
        // Expanded, always: "show more" must land on an expanded group even
        // under always_collapsed or auto-collapse.
        self.expanded.insert(key.to_string());
        self.collapsed.remove(key);
        self.filter = key.to_string();
        self.rebuild();
        self.set_panel_open(true);
    }

    /// Toggle a group's folded state, remembering the explicit choice in the
    /// separate collapsed/expanded sets.
    pub fn toggle_group(&mut self, key: &str) {
        let mut count = 0i32;
        for r in &self.rows {
            if r.header && r.group_key == key {
                count = r.count;
                break;
            }
        }
        let app_name = self
            .all
            .iter()
            .find(|n| n.group_key() == key)
            .map(|n| n.app_name.clone())
            .unwrap_or_default();
        if self.is_collapsed(key, &app_name, count) {
            self.expanded.insert(key.to_string());
            self.collapsed.remove(key);
        } else {
            self.collapsed.insert(key.to_string());
            self.expanded.remove(key);
        }
        self.rebuild();
    }

    /// Remove all entries of one group (and its collapse state), scheduling a
    /// save when anything was removed.
    pub fn clear_group(&mut self, key: &str) {
        let before = self.all.len();
        self.all.retain(|n| n.group_key() != key);
        self.collapsed.remove(key);
        self.expanded.remove(key);
        self.rebuild();
        if self.all.len() != before {
            self.schedule_save();
        }
    }

    /// Clicking an entry row: the id and desktop entry to hand to the daemon
    /// (which tries the original default action and otherwise launches the
    /// app). `None` for headers and out-of-range rows.
    pub fn activate_entry(&self, row: usize) -> Option<EntryActivation> {
        let r = self.rows.get(row)?;
        if r.header {
            return None;
        }
        let e = r.entry.as_ref()?;
        Some(EntryActivation {
            id: e.id,
            desktop_entry: e.desktop_entry.clone(),
        })
    }

    /// Replace the set of app names carrying an `always_collapsed` rule.
    /// Rebuilds only when the set changed.
    pub fn reload_rules<I, S>(&mut self, app_names: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let collapsed: HashSet<String> = app_names
            .into_iter()
            .filter_map(|s| {
                let s = s.as_ref();
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_string())
                }
            })
            .collect();
        if collapsed == self.always_collapsed {
            return;
        }
        self.always_collapsed = collapsed;
        self.rebuild();
    }

    /// `reloadRules()` from the contents of the config file (only the
    /// `[Rule ...]` groups with `always_collapsed=true` matter here).
    pub fn reload_rules_from_ini(&mut self, ini: &str) {
        let apps = parse_always_collapsed_rules(ini);
        self.reload_rules(apps);
    }

    /// `reloadRules()` from a config file path. A missing/unreadable file
    /// clears the cached rules.
    pub fn reload_rules_from_file(&mut self, path: &Path) {
        match fs::read_to_string(path) {
            Ok(ini) => self.reload_rules_from_ini(&ini),
            Err(_) => self.reload_rules(Vec::<String>::new()),
        }
    }

    /// Cached app names carrying `always_collapsed`.
    pub fn always_collapsed(&self) -> &HashSet<String> {
        &self.always_collapsed
    }

    fn is_collapsed(&self, key: &str, app_name: &str, count: i32) -> bool {
        // An explicit expand still wins over always_collapsed: the rule sets
        // how the group opens, not a lock.
        if self.expanded.contains(key) {
            return false;
        }
        if self.collapsed.contains(key) {
            return true;
        }
        if self.always_collapsed.contains(app_name) {
            return true;
        }
        self.auto_collapse_over > 0 && count > self.auto_collapse_over
    }

    fn matches_search(&self, n: &HistoryEntry) -> bool {
        if self.applied_search.is_empty() {
            return true;
        }
        let needle = self.applied_search.to_lowercase();
        n.app_name.to_lowercase().contains(&needle)
            || n.summary.to_lowercase().contains(&needle)
            || n.body.to_lowercase().contains(&needle)
    }

    fn append_group_rows(&self, rows: &mut Vec<HistoryRow>, key: &str, items: &[HistoryEntry]) {
        let collapsed = self.is_collapsed(key, &items[0].app_name, items.len() as i32);
        // The newest member of the group; `items` is in display order.
        let newest = if self.newest_first {
            &items[0]
        } else {
            &items[items.len() - 1]
        };
        // Occurrences, not rows: a deduplicated entry stands for many arrivals.
        let occurrences: i32 = items
            .iter()
            .fold(0i32, |acc, it| acc.saturating_add(it.repeat_count.max(1)));

        // A group of one arrival gets no header. One row representing several
        // arrivals keeps its header so it cannot read as part of the group
        // above.
        if items.len() == 1 && occurrences == 1 {
            rows.push(HistoryRow {
                header: false,
                group_key: key.to_string(),
                app_name: String::new(),
                icon: String::new(),
                count: 0,
                collapsed: false,
                entry: Some(items[0].clone()),
            });
            return;
        }

        rows.push(HistoryRow {
            header: true,
            group_key: key.to_string(),
            app_name: newest.app_name.clone(),
            icon: newest.app_icon.clone(),
            count: occurrences,
            collapsed,
            entry: None,
        });

        // A collapsed group still shows its newest entry, not nothing.
        if collapsed {
            let entry = newest.clone();
            rows.push(HistoryRow {
                header: false,
                group_key: key.to_string(),
                app_name: String::new(),
                icon: String::new(),
                count: 0,
                collapsed: false,
                entry: Some(entry),
            });
            return;
        }
        for n in items {
            rows.push(HistoryRow {
                header: false,
                group_key: key.to_string(),
                app_name: String::new(),
                icon: String::new(),
                count: 0,
                collapsed: false,
                entry: Some(n.clone()),
            });
        }
    }

    fn rebuild(&mut self) {
        // Resolved here rather than when the filter is set, so it stays
        // correct as entries arrive.
        let mut filter_label = String::new();
        if !self.filter.is_empty() {
            if let Some(n) = self.all.iter().find(|n| n.group_key() == self.filter) {
                filter_label = n.app_name.clone();
            }
        }

        let mut order: Vec<String> = Vec::new();
        let mut by_group: HashMap<String, Vec<HistoryEntry>> = HashMap::new();
        let mut match_count = 0usize;
        for n in &self.all {
            if !self.filter.is_empty() && n.group_key() != self.filter {
                continue;
            }
            if !self.matches_search(n) {
                continue;
            }
            match_count += 1;
            let key = n.group_key().to_string();
            if !by_group.contains_key(&key) {
                order.push(key.clone());
            }
            by_group.entry(key).or_default().push(n.clone());
        }

        // Newest-last is the default, so groups and their members both reverse
        // but each header still leads its own group.
        if !self.newest_first {
            order.reverse();
            for items in by_group.values_mut() {
                items.reverse();
            }
        }

        let mut rows: Vec<HistoryRow> = Vec::new();
        for key in &order {
            if let Some(items) = by_group.get(key) {
                self.append_group_rows(&mut rows, key, items);
            }
        }

        self.filter_label = filter_label;
        self.match_count = match_count;
        self.rows = rows;
    }
}

/// Extract the app names carrying `always_collapsed=true` from the
/// `[Rule ...]` groups of a KConfig INI file (the subset `reloadRules` reads).
/// Exact app names only; globs are not expanded, matching the C++ model.
pub fn parse_always_collapsed_rules(ini: &str) -> Vec<String> {
    fn unquote(raw: &str) -> String {
        let raw = raw.trim();
        if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
            let inner = &raw[1..raw.len() - 1];
            let mut out = String::with_capacity(inner.len());
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                } else {
                    out.push(c);
                }
            }
            out
        } else {
            raw.to_string()
        }
    }
    fn parse_bool(raw: &str) -> Option<bool> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        }
    }

    let mut out = Vec::new();
    let mut in_rule = false;
    let mut app = String::new();
    let mut collapsed = false;
    for line in ini.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_rule && collapsed && !app.is_empty() {
                out.push(app.clone());
            }
            let group = &line[1..line.len() - 1];
            in_rule = group.starts_with("Rule ");
            app.clear();
            collapsed = false;
            continue;
        }
        if !in_rule {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "appname" => app = unquote(v.trim()),
                "always_collapsed" => {
                    collapsed = parse_bool(&unquote(v.trim())).unwrap_or(false);
                }
                _ => {}
            }
        }
    }
    if in_rule && collapsed && !app.is_empty() {
        out.push(app);
    }
    out
}
