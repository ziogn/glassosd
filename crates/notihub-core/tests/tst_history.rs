//! Offline tests for the history and snooze stores: JSON compatibility with
//! the C++ (Qt) implementation, corrupt-file handling, capacity, search,
//! repeat folding, grouping/collapsing, debounce timers and snooze wake-ups.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, FixedOffset, Local, TimeZone, Timelike, Utc};
use notihub_core::history::*;
use notihub_core::snooze::*;
use tempfile::TempDir;

const GOLDEN_HISTORY: &str = r#"[{"app":"Signal","at":"2026-01-01T02:00:00Z","body":"line1\nline2/tab\t","desktopEntry":"signal.desktop","icon":"signal","id":4294967295,"repeats":3,"summary":"你好 \"world\"","urgency":2},{"app":"Dolphin","at":"2025-12-31T18:00:00+08:00","body":"20%","desktopEntry":"","icon":"","id":7,"summary":"Copying","urgency":1}]"#;

const GOLDEN_SNOOZE: &str = r#"[{"actions":["default","Open","inline-reply","Reply"],"app":"App","body":"body","category":"cat","desktopEntry":"app.desktop","icon":"app","stackTag":"tag","summary":"later","timeout":-1,"urgency":1,"wakeAt":"2026-01-01T03:00:00Z"}]"#;

fn dt(s: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(s).unwrap()
}

fn entry(id: u32, app: &str, summary: &str, body: &str) -> HistoryEntry {
    HistoryEntry {
        id,
        app_name: app.to_string(),
        summary: summary.to_string(),
        body: body.to_string(),
        ..Default::default()
    }
}

fn timed(id: u32, app: &str, summary: &str, at: &str) -> HistoryEntry {
    let mut e = entry(id, app, summary, &format!("body-{id}"));
    e.received = Some(dt(at));
    e
}

fn corrupt_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".corrupt");
    PathBuf::from(os)
}

fn summaries(m: &HistoryModel) -> Vec<String> {
    m.entries().iter().map(|e| e.summary.clone()).collect()
}

fn row_summaries(m: &HistoryModel) -> Vec<String> {
    m.rows()
        .iter()
        .filter_map(|r| r.entry.as_ref().map(|e| e.summary.clone()))
        .collect()
}

fn note(summary: &str) -> SnoozedNotification {
    let mut n = SnoozedNotification::default();
    n.app_name = "App".to_string();
    n.summary = summary.to_string();
    n
}

fn snooze_summaries(s: &SnoozeStore) -> Vec<String> {
    s.notifications().map(|n| n.summary.clone()).collect()
}

fn valid_image() -> HistoryImage {
    HistoryImage {
        width: 2,
        height: 2,
        rowstride: 6,
        has_alpha: false,
        bits_per_sample: 8,
        channels: 3,
        data: vec![9u8; 12],
    }
}

#[cfg(unix)]
fn inode(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).unwrap().ino()
}

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

// ---------------------------------------------------------------------------
// HistoryModel: persistence and JSON compatibility
// ---------------------------------------------------------------------------

#[test]
fn history_golden_roundtrip_matches_qt_bytes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    fs::write(&path, GOLDEN_HISTORY).unwrap();

    let mut m = HistoryModel::new(&path, DEFAULT_CAPACITY);
    assert_eq!(m.total(), 2);
    assert_eq!(m.unread(), 0);
    assert!(!m.save_pending());
    assert!(!m.search_pending());

    let signal = &m.entries()[0];
    assert_eq!(signal.id, u32::MAX);
    assert_eq!(signal.app_name, "Signal");
    assert_eq!(signal.desktop_entry, "signal.desktop");
    assert_eq!(signal.app_icon, "signal");
    assert_eq!(signal.summary, "你好 \"world\"");
    assert_eq!(signal.body, "line1\nline2/tab\t");
    assert_eq!(signal.urgency, 2);
    assert_eq!(signal.repeat_count, 3);
    assert_eq!(signal.received, Some(dt("2026-01-01T02:00:00Z")));
    assert!(!signal.history_ignore);
    assert!(signal.image.is_none());

    let dolphin = &m.entries()[1];
    assert_eq!(dolphin.id, 7);
    assert_eq!(dolphin.app_name, "Dolphin");
    assert_eq!(dolphin.summary, "Copying");
    assert_eq!(dolphin.body, "20%");
    assert_eq!(dolphin.urgency, 1);
    assert_eq!(dolphin.repeat_count, 1);
    assert_eq!(
        dolphin.received.unwrap().offset().local_minus_utc(),
        8 * 3600
    );

    m.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), GOLDEN_HISTORY);
    assert!(!corrupt_path(&path).exists());
}

#[test]
fn history_empty_save_is_empty_array_and_creates_parents() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("nested/dir/history.json");
    let mut m = HistoryModel::empty(&path, 10);
    assert!(!m.save_pending());
    m.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert!(!m.save_pending());
}

#[test]
fn history_default_path_is_notihub() {
    let p = HistoryModel::default_path();
    assert!(p.ends_with("notihub/history.json"), "{}", p.display());
    let p = SnoozeStore::default_path();
    assert!(p.ends_with("notihub/snoozed.json"), "{}", p.display());
}

#[cfg(unix)]
#[test]
fn history_save_replaces_the_file_atomically() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    m.record(entry(1, "App", "one", "b"));
    m.save().unwrap();
    let first = inode(&path);
    m.record(entry(2, "App", "two", "b"));
    m.save().unwrap();
    assert_ne!(inode(&path), first);
    // No temporary files are left beside the store.
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty(), "{:?}", leftovers);
}

#[test]
fn history_corrupt_file_is_set_aside_not_lost() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let damaged = b"[{\"at\":\"2030-01-01T00:00:00Z\",\"summary\":\"kept\"},{\"wa";
    fs::write(&path, damaged).unwrap();

    let mut m = HistoryModel::new(&path, 10);
    assert_eq!(m.total(), 0);
    assert_eq!(m.rows().len(), 0);
    let kept = corrupt_path(&path);
    assert_eq!(fs::read(&kept).unwrap(), damaged);

    // The damaged original is still in place; a later save replaces it with
    // the empty history and leaves the .corrupt copy alone.
    m.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert_eq!(fs::read(&kept).unwrap(), damaged);
}

#[test]
fn history_missing_empty_and_non_array_files() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("missing.json");
    let m = HistoryModel::new(&missing, 10);
    assert_eq!(m.total(), 0);
    assert!(!missing.exists());
    assert!(!corrupt_path(&missing).exists());

    let empty = dir.path().join("empty.json");
    fs::write(&empty, "  \n\t ").unwrap();
    let m = HistoryModel::new(&empty, 10);
    assert_eq!(m.total(), 0);
    assert!(!corrupt_path(&empty).exists());

    let object = dir.path().join("object.json");
    fs::write(&object, r#"{"not":"an array"}"#).unwrap();
    let m = HistoryModel::new(&object, 10);
    assert_eq!(m.total(), 0);
    assert_eq!(fs::read_to_string(corrupt_path(&object)).unwrap(), r#"{"not":"an array"}"#);
}

#[test]
fn history_timestamp_parsing_and_formatting() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let json = r#"[
      {"id":1,"app":"A","summary":"ms","body":"","urgency":1,"at":"2026-01-01T02:00:00.123456Z"},
      {"id":2,"app":"A","summary":"plus8","body":"","urgency":1,"at":"2025-12-31T18:00:00+08:00"},
      {"id":3,"app":"A","summary":"nocolon","body":"","urgency":1,"at":"2026-01-01T02:00:00+0000"},
      {"id":4,"app":"A","summary":"local","body":"","urgency":1,"at":"2026-01-01T02:00:00"},
      {"id":5,"app":"A","summary":"bad","body":"","urgency":1,"at":"not-a-date"},
      {"id":6,"app":"A","summary":"missing","body":"","urgency":1}
    ]"#;
    fs::write(&path, json).unwrap();
    let mut m = HistoryModel::new(&path, 10);
    assert_eq!(m.total(), 6);

    let by_summary = |m: &HistoryModel, s: &str| -> HistoryEntry {
        m.entries()
            .iter()
            .find(|e| e.summary == s)
            .unwrap()
            .clone()
    };
    assert_eq!(
        by_summary(&m, "ms").received.unwrap().nanosecond(),
        123_000_000
    );
    assert_eq!(
        by_summary(&m, "plus8").received,
        Some(dt("2025-12-31T18:00:00+08:00"))
    );
    assert_eq!(
        by_summary(&m, "nocolon").received,
        Some(dt("2026-01-01T02:00:00Z"))
    );
    assert!(by_summary(&m, "local").received.is_some());
    assert!(by_summary(&m, "bad").received.is_none());
    assert!(by_summary(&m, "missing").received.is_none());

    // The four valid timestamps sort newest first; invalid ones are last in
    // file order (stable).
    let tail: Vec<_> = m.entries()[4..].iter().map(|e| e.summary.as_str()).collect();
    assert_eq!(tail, vec!["bad", "missing"]);
    let valid: Vec<_> = m.entries()[..4].iter().map(|e| e.summary.clone()).collect();
    // The four timestamps denote the same instant except for "ms" (123 ms
    // later), and "local" depends on the machine's local zone. When several
    // entries share an instant their relative order is unspecified, so assert
    // the set and non-increasing timestamps instead of a fixed name order.
    for name in ["ms", "plus8", "nocolon", "local"] {
        assert!(valid.contains(&name.to_string()), "missing {name}");
    }
    for pair in m.entries()[..4].windows(2) {
        assert!(pair[0].received >= pair[1].received, "not newest-first: {:?} then {:?}", pair[0].summary, pair[1].summary);
    }

    m.save().unwrap();
    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let saved_at = |s: &str| -> String {
        saved
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["summary"] == s)
            .unwrap()["at"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(saved_at("ms"), "2026-01-01T02:00:00Z");
    assert_eq!(saved_at("plus8"), "2025-12-31T18:00:00+08:00");
    assert_eq!(saved_at("nocolon"), "2026-01-01T02:00:00Z");
    assert_eq!(saved_at("bad"), "");
    assert_eq!(saved_at("missing"), "");
    assert!(!saved_at("local").is_empty());

    // A non-zero offset loaded from disk is preserved; +00:00 normalises to Z.
    // Equal timestamps keep their file order (stable sort).
    let tie = dir.path().join("tie.json");
    fs::write(
        &tie,
        r#"[
          {"id":1,"app":"A","summary":"first","at":"2026-01-01T00:00:00Z"},
          {"id":2,"app":"A","summary":"second","at":"2026-01-01T08:00:00+08:00"}
        ]"#,
    )
    .unwrap();
    let m = HistoryModel::new(&tie, 10);
    assert_eq!(summaries(&m), vec!["first", "second"]);
}

#[test]
fn history_load_defaults_and_type_mismatches() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    fs::write(
        &path,
        r#"[{"id":"not-a-number","app":"A","at":"2026-01-01T00:00:00Z","urgency":"high"}]"#,
    )
    .unwrap();
    let m = HistoryModel::new(&path, 10);
    assert_eq!(m.total(), 1);
    let e = &m.entries()[0];
    assert_eq!(e.id, 0);
    assert_eq!(e.urgency, 1);
    assert_eq!(e.repeat_count, 1);
    assert_eq!(e.app_name, "A");
    assert_eq!(e.body, "");
    assert_eq!(e.desktop_entry, "");
    assert_eq!(e.app_icon, "");
}

// ---------------------------------------------------------------------------
// HistoryModel: capacity, ids, dedup, unread
// ---------------------------------------------------------------------------

#[test]
fn history_capacity_trims_oldest_and_live_change_schedules_save() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 3);
    for i in 1..=5 {
        m.record(entry(i, "App", &format!("s{i}"), "b"));
    }
    assert_eq!(m.capacity(), 3);
    assert_eq!(m.total(), 3);
    assert_eq!(summaries(&m), vec!["s5", "s4", "s3"]);

    m.save().unwrap();
    assert!(!m.save_pending());
    m.set_capacity(2);
    assert_eq!(m.total(), 2);
    assert_eq!(summaries(&m), vec!["s5", "s4"]);
    assert!(m.save_pending());
    let outcome = m.tick(SAVE_DEBOUNCE_MS);
    assert!(outcome.saved);
    let reloaded = HistoryModel::new(&path, 2);
    assert_eq!(summaries(&reloaded), vec!["s5", "s4"]);

    // Lowering the capacity below 1 clamps to 1; raising it keeps everything.
    m.set_capacity(0);
    assert_eq!(m.capacity(), 1);
    assert_eq!(m.total(), 1);
    m.set_capacity(50);
    assert_eq!(m.total(), 1);
}

#[test]
fn history_constructor_capacity_is_applied_before_load() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut arr = Vec::new();
    for i in 1..=5 {
        let mut e = timed(i as u32, "App", &format!("s{i}"), &format!("2026-01-0{i}T00:00:00Z"));
        e.id = i as u32;
        arr.push(e.to_json_value());
    }
    fs::write(&path, serde_json::to_vec(&arr).unwrap()).unwrap();

    // A file written under a larger limit is read whole when the limit allows.
    let big = HistoryModel::new(&path, 300);
    assert_eq!(big.total(), 5);
    let small = HistoryModel::new(&path, 3);
    assert_eq!(small.total(), 3);
    assert_eq!(summaries(&small), vec!["s5", "s4", "s3"]);
    // Loading itself never schedules a rewrite.
    assert!(!small.save_pending());
}

#[test]
fn history_load_sorts_trims_after_folding_and_keeps_newest_id() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let json = r#"[
      {"id":1,"app":"A","summary":"old","body":"x","at":"2026-01-01T01:00:00Z"},
      {"id":9,"app":"A","summary":"dup","body":"x","at":"2026-01-01T03:00:00Z","repeats":2},
      {"id":10,"app":"A","summary":"dup","body":"x","at":"2026-01-01T02:00:00Z","repeats":5},
      {"id":3,"app":"B","summary":"other","body":"x","at":"2026-01-01T02:30:00Z"}
    ]"#;
    fs::write(&path, json).unwrap();
    // Out-of-order file: newest kept, duplicates folded with the newest
    // occurrence's id, and capacity 1 trims only after folding.
    let m = HistoryModel::new(&path, 1);
    assert_eq!(m.total(), 1);
    let e = &m.entries()[0];
    assert_eq!(e.summary, "dup");
    assert_eq!(e.id, 9);
    assert_eq!(e.repeat_count, 7);

    let m = HistoryModel::new(&path, 10);
    assert_eq!(summaries(&m), vec!["dup", "other", "old"]);
    assert_eq!(m.entries()[0].repeat_count, 7);
    assert_eq!(m.entries()[0].id, 9);
}

#[test]
fn history_max_loaded_ids_are_split_by_portal_bit_and_wrap_to_u32() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let json = r#"[
      {"id":5,"app":"A","summary":"five","at":"2026-01-01T01:00:00Z"},
      {"id":1000,"app":"A","summary":"thousand","at":"2026-01-01T02:00:00Z"},
      {"id":2147483648,"app":"P","summary":"portal-zero","at":"2026-01-01T03:00:00Z"},
      {"id":4294967295,"app":"P","summary":"portal-max","at":"2026-01-01T04:00:00Z"},
      {"id":4294967301,"app":"A","summary":"wrapped","at":"2026-01-01T05:00:00Z"}
    ]"#;
    fs::write(&path, json).unwrap();
    let m = HistoryModel::new(&path, 10);
    assert_eq!(m.max_loaded_id(), 1000);
    assert_eq!(m.max_loaded_portal_id(), 4294967295);
    assert_eq!(m.entries()[0].id, 5); // 4294967301 truncated to u32
    assert_eq!(m.entries()[0].summary, "wrapped");
}

#[test]
fn history_record_folds_repeats_and_replaces_in_place() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);

    let mut first = entry(1, "App", "same", "body");
    first.received = Some(dt("2026-01-01T01:00:00Z"));
    first.app_icon = "old-icon".into();
    first.image = Some(valid_image());
    m.record(first);
    let second = entry(2, "App", "same", "body");
    m.record(second);
    assert_eq!(m.total(), 1);
    let e = &m.entries()[0];
    assert_eq!(e.repeat_count, 2);
    assert_eq!(e.id, 2);
    // A repeat carries over icon/image when the new arrival has none.
    assert_eq!(e.app_icon, "old-icon");
    assert!(e.has_valid_image());
    assert_eq!(m.unread(), 2);
    assert!(m.image_for(2, "App").is_some());
    assert!(m.image_for(2, "Other").is_none());
    assert!(m.image_for(1, "App").is_none());

    // Same app+summary+body from a different app is a separate entry.
    let other = entry(3, "Other", "same", "body");
    m.record(other);
    assert_eq!(m.total(), 2);
    // Folded entry was moved to the top on repeat; now Other arrived on top.
    assert_eq!(summaries(&m), vec!["same", "same"]);
    assert_eq!(m.entries()[0].app_name, "Other");
    assert_eq!(m.entries()[1].id, 2);

    // Same id + app replaces the existing message in place.
    let mut replacement = entry(2, "App", "changed", "new body");
    replacement.received = Some(dt("2026-01-01T03:00:00Z"));
    m.record(replacement);
    assert_eq!(m.total(), 2);
    assert_eq!(m.entries()[0].id, 3);
    assert_eq!(m.entries()[1].summary, "changed");
    assert_eq!(m.entries()[1].body, "new body");
    assert_eq!(m.entries()[1].repeat_count, 1);
    assert_eq!(m.unread(), 4);

    // history_ignore is skipped entirely, without unread or a save timer.
    let mut m = HistoryModel::empty(&dir.path().join("ignored.json"), 10);
    let mut ignored = entry(9, "App", "skip", "body");
    ignored.history_ignore = true;
    m.record(ignored);
    assert_eq!(m.total(), 0);
    assert_eq!(m.unread(), 0);
    assert!(!m.save_pending());
}

#[test]
fn history_group_rows_headers_counts_and_collapsing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 50);
    m.record(timed(1, "App", "first", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "App", "second", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Other", "only", "2026-01-01T03:00:00Z"));

    assert_eq!(m.row_count(), 4);
    let r0 = m.row(0).unwrap();
    assert!(!r0.header);
    assert_eq!(r0.id(), Some(3));
    assert_eq!(r0.display_app_name(), "Other");
    assert_eq!(r0.summary(), Some("only"));
    assert_eq!(r0.body(), Some("body-3"));
    assert_eq!(r0.urgency(), Some(1));
    assert_eq!(r0.repeat_count(), Some(1));
    let r1 = m.row(1).unwrap();
    assert!(r1.header);
    assert_eq!(r1.group_key, "App");
    assert_eq!(r1.app_name, "App");
    assert_eq!(r1.count, 2);
    assert!(!r1.collapsed);
    assert!(r1.entry.is_none());
    assert!(r1.id().is_none());
    assert_eq!(r1.display_app_name(), "App");
    assert_eq!(m.row(2).unwrap().id(), Some(2));
    assert_eq!(m.row(3).unwrap().id(), Some(1));
    assert_eq!(m.activate_entry(1), None);
    assert_eq!(m.activate_entry(99), None);
    assert_eq!(
        m.activate_entry(2),
        Some(EntryActivation {
            id: 2,
            desktop_entry: String::new(),
        })
    );

    // Auto-collapse kicks in above the threshold; a collapsed group still
    // shows its newest entry.
    m.set_auto_collapse_over(1);
    assert_eq!(m.auto_collapse_over(), 1);
    assert_eq!(m.row_count(), 3);
    let header = m.row(1).unwrap();
    assert!(header.header && header.collapsed);
    assert_eq!(header.count, 2);
    assert_eq!(m.row(2).unwrap().id(), Some(2));
    assert_eq!(row_summaries(&m), vec!["only", "second"]);

    // Toggling expands, toggling again collapses.
    m.toggle_group("App");
    assert_eq!(m.row_count(), 4);
    assert!(!m.row(1).unwrap().collapsed);
    m.toggle_group("App");
    assert_eq!(m.row_count(), 3);
    assert!(m.row(1).unwrap().collapsed);

    // A deduplicated single row representing several arrivals keeps its header.
    let mut m = HistoryModel::empty(&dir.path().join("count.json"), 10);
    m.record(entry(1, "Battery", "Low", "20%"));
    m.record(entry(2, "Battery", "Low", "20%"));
    m.record(entry(3, "Battery", "Low", "20%"));
    assert_eq!(m.total(), 1);
    assert_eq!(m.rows().len(), 2);
    assert!(m.rows()[0].header);
    assert_eq!(m.rows()[0].count, 3);
    assert!(!m.rows()[1].header);
    assert_eq!(m.rows()[1].repeat_count(), Some(3));
}

#[test]
fn history_desktop_entry_is_the_group_key() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    let mut a = timed(1, "Signal", "one", "2026-01-01T01:00:00Z");
    a.desktop_entry = "signal.desktop".into();
    let mut b = timed(2, "Signal", "two", "2026-01-01T02:00:00Z");
    b.desktop_entry = "signal.desktop".into();
    let c = timed(3, "Signal", "three", "2026-01-01T03:00:00Z");
    m.record(a);
    m.record(b);
    m.record(c);
    // signal.desktop group holds one+two; the desktop-entry-less entry is its
    // own group named by app name.
    let keys: Vec<_> = m.rows().iter().map(|r| r.group_key.clone()).collect();
    assert_eq!(keys, vec!["Signal", "signal.desktop", "signal.desktop", "signal.desktop"]);
    assert!(!m.rows()[0].header);
    assert!(m.rows()[1].header);
    assert_eq!(m.rows()[1].app_name, "Signal");
    assert_eq!(m.rows()[1].count, 2);
}

#[test]
fn history_newest_first_reverses_groups_and_members_but_header_leads() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    m.record(timed(1, "App", "a1", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "Other", "b1", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "App", "a2", "2026-01-01T03:00:00Z"));
    assert!(m.newest_first());
    assert_eq!(
        row_summaries(&m),
        vec!["a2", "a1", "b1"]
    );
    assert!(m.row(0).unwrap().header);
    assert_eq!(m.row(0).unwrap().group_key, "App");

    m.set_newest_first(false);
    assert!(!m.newest_first());
    // Groups reverse too (Other now before App), each header still leads its
    // own group, and members run oldest-first.
    assert_eq!(
        row_summaries(&m),
        vec!["b1", "a1", "a2"]
    );
    assert!(!m.row(0).unwrap().header);
    let header = m.row(1).unwrap();
    assert!(header.header);
    assert_eq!(header.group_key, "App");
    assert_eq!(header.count, 2);

    // With a collapsed group the shown entry is the newest, i.e. the last
    // member in display order when newest-last.
    m.set_auto_collapse_over(1);
    assert_eq!(row_summaries(&m), vec!["b1", "a2"]);
    m.set_auto_collapse_over(3);
    m.set_newest_first(true);
    assert_eq!(row_summaries(&m), vec!["a2", "a1", "b1"]);
}

#[test]
fn history_remove_clear_and_activation() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    let mut a = timed(1, "App", "first", "2026-01-01T01:00:00Z");
    a.desktop_entry = "app.desktop".into();
    m.record(a);
    let mut b = timed(2, "App", "second", "2026-01-01T02:00:00Z");
    b.desktop_entry = "app.desktop".into();
    m.record(b);
    m.record(timed(3, "Other", "only", "2026-01-01T03:00:00Z"));
    m.save().unwrap();
    assert!(!m.save_pending());

    // rows: Other entry, App header, App second, App first
    assert_eq!(m.rows().len(), 4);
    assert!(!m.remove_at(1)); // header ignored
    assert!(!m.remove_at(99));
    assert!(!m.save_pending());
    assert!(m.remove_at(2));
    assert_eq!(m.total(), 2);
    assert_eq!(summaries(&m), vec!["only", "first"]);
    assert!(m.save_pending());
    // App now has a single row: no header.
    assert_eq!(m.rows().len(), 2);
    assert!(!m.rows()[1].header);
    assert_eq!(
        m.activate_entry(1),
        Some(EntryActivation {
            id: 1,
            desktop_entry: "app.desktop".into(),
        })
    );

    // clear_group removes one group and its remembered collapse state.
    let mut m = HistoryModel::empty(&dir.path().join("clear.json"), 10);
    m.record(timed(1, "App", "a1", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "App", "a2", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Other", "b1", "2026-01-01T03:00:00Z"));
    m.save().unwrap();
    m.toggle_group("App");
    m.clear_group("App");
    assert_eq!(m.total(), 1);
    assert_eq!(summaries(&m), vec!["b1"]);
    assert!(m.save_pending());
    m.save().unwrap();
    m.clear_group("Missing");
    assert!(!m.save_pending());

    // clear_all with a group filter clears only that group; without one it
    // clears everything.
    let mut m = HistoryModel::empty(&dir.path().join("clearall.json"), 10);
    m.record(timed(1, "App", "a1", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "App", "a2", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Other", "b1", "2026-01-01T03:00:00Z"));
    m.save().unwrap();
    m.set_group_filter("App");
    assert_eq!(m.group_filter(), "App");
    assert_eq!(m.group_filter_label(), "App");
    assert_eq!(m.match_count(), 2);
    m.clear_all();
    assert_eq!(m.total(), 1);
    assert_eq!(summaries(&m), vec!["b1"]);
    assert!(m.save_pending());
    m.save().unwrap();
    // Still filtered to App: nothing left in that group, so nothing removed
    // and no save scheduled.
    m.clear_all();
    assert_eq!(m.total(), 1);
    assert!(!m.save_pending());
    m.clear_filter();
    m.clear_all();
    assert_eq!(m.total(), 0);
    assert!(m.save_pending());
    m.save().unwrap();
    m.clear_all(); // already empty: no save scheduled
    assert!(!m.save_pending());
}

// ---------------------------------------------------------------------------
// HistoryModel: search, filter, panel, always_collapsed
// ---------------------------------------------------------------------------

#[test]
fn history_search_is_debounced_case_insensitive_and_clears_group_filter() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    m.record(timed(1, "Signal", "Build finished", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "Dolphin", "Copying", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Signal", "Lunch", "2026-01-01T03:00:00Z"));
    assert_eq!(m.match_count(), 3);

    m.set_search("  SIGNAL  ");
    assert_eq!(m.search(), "SIGNAL");
    assert_eq!(m.applied_search(), "");
    assert_eq!(m.match_count(), 3);
    assert!(m.search_pending());
    let outcome = m.tick(SEARCH_DEBOUNCE_MS - 1);
    assert!(!outcome.search_applied);
    assert_eq!(m.match_count(), 3);
    let outcome = m.tick(1);
    assert!(outcome.search_applied);
    assert!(!m.search_pending());
    assert_eq!(m.applied_search(), "SIGNAL");
    assert_eq!(m.match_count(), 2);
    assert_eq!(row_summaries(&m), vec!["Lunch", "Build finished"]);

    // A non-empty search clears the group filter (search is whole-history).
    m.set_search_immediate("");
    assert_eq!(m.match_count(), 3);
    m.set_group_filter("Dolphin");
    assert_eq!(m.group_filter_label(), "Dolphin");
    assert_eq!(m.match_count(), 1);
    m.set_search("signal");
    assert_eq!(m.group_filter(), "");
    // As in C++ with an event loop, the rows/label stay at their last
    // applied view until the debounce fires.
    assert_eq!(m.group_filter_label(), "Dolphin");
    assert_eq!(m.match_count(), 1);
    m.tick(SEARCH_DEBOUNCE_MS);
    assert_eq!(m.group_filter_label(), "");
    assert_eq!(m.match_count(), 2);

    // Body matches case-insensitively; whitespace-only is no search.
    m.set_search_immediate("");
    let mut by_body = entry(4, "App", "Title", "Body NEEDLE here");
    by_body.received = Some(dt("2026-01-01T04:00:00Z"));
    m.record(by_body);
    m.set_search_immediate("  needle ");
    assert_eq!(m.search(), "needle");
    assert_eq!(m.match_count(), 1);
    assert_eq!(row_summaries(&m), vec!["Title"]);
    m.set_search_immediate("zzz");
    assert_eq!(m.match_count(), 0);
    assert!(m.rows().is_empty());
    m.set_search_immediate("");
    assert_eq!(m.match_count(), 4);
    m.set_search("   ");
    assert_eq!(m.search(), "");
    assert!(!m.search_pending());
}

#[test]
fn history_set_search_immediate_and_direct_apply_stop_timer() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    m.record(entry(1, "App", "Alpha", "b"));
    m.set_search("alpha");
    assert!(m.search_pending());
    m.apply_search();
    assert!(!m.search_pending());
    assert_eq!(m.applied_search(), "alpha");
    assert_eq!(m.match_count(), 1);

    // Repeating the same text does not restart the timer.
    m.set_search("beta");
    m.tick(100);
    m.set_search("beta");
    let outcome = m.tick(50);
    assert!(outcome.search_applied);
    assert_eq!(m.applied_search(), "beta");
    assert_eq!(m.match_count(), 0);
    m.set_search_immediate("beta"); // already equal: no rebuild needed
    assert_eq!(m.applied_search(), "beta");

    // Immediate search with the same pending text must still stop the timer.
    m.set_search("gamma");
    assert!(m.search_pending());
    m.set_search_immediate("gamma");
    assert!(!m.search_pending());
    assert_eq!(m.applied_search(), "gamma");
}

#[test]
fn history_unread_panel_and_view_operations_do_not_save() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 20);
    m.record(timed(1, "Signal", "one", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "Signal", "two", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Dolphin", "three", "2026-01-01T03:00:00Z"));
    assert_eq!(m.unread(), 3);
    m.save().unwrap();
    assert!(!m.save_pending());

    // Opening clears unread and records arriving while open are not unread.
    m.set_panel_open(true);
    assert!(m.panel_open());
    assert_eq!(m.unread(), 0);
    m.record(timed(4, "Signal", "four", "2026-01-01T04:00:00Z"));
    assert_eq!(m.unread(), 0);
    m.save().unwrap();

    // View-only operations never schedule a save.
    m.set_panel_open(false);
    assert_eq!(m.unread(), 0); // closing keeps the count cleared by opening
    m.record(timed(5, "Signal", "five", "2026-01-01T05:00:00Z"));
    assert_eq!(m.unread(), 1);
    m.save().unwrap();
    m.toggle_group("Signal");
    m.toggle_group("Signal");
    m.set_newest_first(false);
    m.set_newest_first(true);
    m.set_group_filter("Signal");
    m.set_search("five");
    m.apply_search();
    m.clear_filter();
    m.tick(SEARCH_DEBOUNCE_MS);
    m.reload_rules(["Signal"]);
    m.show_group("Signal", true);
    m.set_panel_open(false);
    assert!(!m.save_pending());

    m.set_panel_open(false); // already closed: no-op
    assert!(!m.save_pending());
}

#[test]
fn history_show_group_and_panel_close_clear_view_state() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 20);
    m.record(timed(1, "Signal", "a", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "Signal", "b", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Dolphin", "c", "2026-01-01T03:00:00Z"));
    m.set_panel_open(true);
    m.set_group_filter("Dolphin");
    assert_eq!(m.match_count(), 1);

    m.show_group("Signal", true);
    assert!(m.panel_open());
    assert_eq!(m.group_filter(), "Signal");
    assert_eq!(m.group_filter_label(), "Signal");
    assert!(m.app_settings_visible());
    assert_eq!(m.unread(), 0);
    assert_eq!(m.match_count(), 2);
    assert!(m.rows().iter().all(|r| r.group_key == "Signal"));
    assert!(m.row(0).unwrap().header);
    assert_eq!(m.row(0).unwrap().count, 2);

    m.set_search("c");
    assert_eq!(m.group_filter(), "");
    m.tick(SEARCH_DEBOUNCE_MS);
    assert_eq!(m.match_count(), 1);

    // Closing drops filter, search and the app settings panel, and rebuilds
    // to the whole history.
    m.set_panel_open(false);
    assert!(!m.panel_open());
    assert_eq!(m.search(), "");
    assert_eq!(m.applied_search(), "");
    assert_eq!(m.group_filter(), "");
    assert!(!m.app_settings_visible());
    assert_eq!(m.match_count(), 3);
    assert_eq!(row_summaries(&m), vec!["c", "b", "a"]);

    // show_group ignores an empty key.
    m.set_panel_open(true);
    m.show_group("", true);
    assert_eq!(m.group_filter(), "");
    assert!(!m.app_settings_visible());
    // with_settings=false leaves the settings panel hidden.
    m.show_group("Signal", false);
    assert!(!m.app_settings_visible());
    assert_eq!(m.group_filter(), "Signal");
}

#[test]
fn history_always_collapsed_rules_and_panel_close() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 20);
    m.record(timed(1, "App", "one", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "App", "two", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Other", "only", "2026-01-01T03:00:00Z"));
    assert!(!m.row(1).unwrap().collapsed);

    m.reload_rules(["App"]);
    assert!(m.always_collapsed().contains("App"));
    assert_eq!(m.rows().len(), 3);
    assert!(m.row(1).unwrap().header && m.row(1).unwrap().collapsed);
    assert_eq!(row_summaries(&m), vec!["only", "two"]);

    // Repeating the same rule set changes nothing.
    m.reload_rules(["App", ""]);
    assert!(m.row(1).unwrap().collapsed);

    // An explicit expand wins over the rule.
    m.toggle_group("App");
    assert_eq!(m.rows().len(), 4);
    assert!(!m.row(1).unwrap().collapsed);
    // ... until the panel closes: always_collapsed is literal across opens.
    m.set_panel_open(true);
    assert!(!m.row(1).unwrap().collapsed);
    m.set_panel_open(false);
    assert!(m.row(1).unwrap().collapsed);
    assert_eq!(m.rows().len(), 3);

    // show_group forces the group expanded even under always_collapsed.
    m.show_group("App", false);
    assert_eq!(m.rows().len(), 3); // header + 2 expanded entries
    assert!(!m.row(0).unwrap().collapsed);
    m.set_panel_open(false);
    assert!(m.row(1).unwrap().collapsed);

    // Removing the rule opens the group again.
    m.reload_rules(Vec::<String>::new());
    assert!(!m.always_collapsed().contains("App"));
    assert_eq!(m.rows().len(), 4);
    assert!(!m.row(1).unwrap().collapsed);
}

#[test]
fn always_collapsed_rules_parse_from_kconfig_ini() {
    let ini = r#"
[General]
foo=1

[Rule 1]
appname=Slack
always_collapsed=true

[Rule 2]
appname="Discord"
always_collapsed = false

[Rule 3]
appname="Tele gram"
always_collapsed=1

# trailing comment
[Other]
appname=NotARule
always_collapsed=true

[Rule 4]
always_collapsed = true
appname = Quoted
"#;
    assert_eq!(
        parse_always_collapsed_rules(ini),
        vec![
            "Slack".to_string(),
            "Tele gram".to_string(),
            "Quoted".to_string()
        ]
    );

    let dir = TempDir::new().unwrap();
    let path = dir.path().join("notihubrc");
    fs::write(&path, ini).unwrap();
    let mut m = HistoryModel::empty(dir.path().join("history.json"), 10);
    m.reload_rules_from_file(&path);
    assert!(m.always_collapsed().contains("Slack"));
    assert!(m.always_collapsed().contains("Tele gram"));
    assert!(!m.always_collapsed().contains("Discord"));
    assert!(!m.always_collapsed().contains("NotARule"));
    assert!(!m.always_collapsed().contains(""));
    // A missing config file clears the cached rules.
    m.reload_rules_from_file(&dir.path().join("missing.rc"));
    assert!(m.always_collapsed().is_empty());
}

// ---------------------------------------------------------------------------
// HistoryModel: timers, images, row helpers
// ---------------------------------------------------------------------------

#[test]
fn history_save_debounce_fires_after_1500ms() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    assert!(!m.save_pending());
    m.record(entry(1, "App", "one", "b"));
    assert!(m.save_pending());
    let outcome = m.tick(SAVE_DEBOUNCE_MS - 1);
    assert!(!outcome.saved && !outcome.save_failed);
    assert!(m.save_pending());
    assert!(!path.exists());
    let outcome = m.tick(1);
    assert!(outcome.saved);
    assert!(!outcome.save_failed);
    assert!(!m.save_pending());
    assert!(path.exists());
    // A fresh record restarts the debounce.
    m.record(entry(2, "App", "two", "b"));
    assert!(m.tick(1000).saved == false);
    m.tick(499);
    assert!(m.save_pending());
    assert!(m.tick(1).saved);
    let reloaded = HistoryModel::new(&path, 10);
    assert_eq!(summaries(&reloaded), vec!["two", "one"]);
}

#[test]
fn history_save_failure_reports_and_leaves_history_intact() {
    let dir = TempDir::new().unwrap();
    // A directory at the target path makes rename fail (EISDIR).
    let path = dir.path().join("history.json");
    fs::create_dir(&path).unwrap();
    let mut m = HistoryModel::empty(&path, 10);
    m.record(entry(1, "App", "one", "b"));
    let outcome = m.tick(SAVE_DEBOUNCE_MS);
    assert!(outcome.save_failed);
    assert!(!outcome.saved);
    assert_eq!(m.total(), 1);
    // The failed save keeps a dirty retry pending instead of dropping it (#30).
    assert!(m.save_pending());
    assert!(m.save().is_err());
    assert_eq!(m.total(), 1);
    // No .tmp file is left behind after a failed write.
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty(), "{:?}", leftovers);
}

#[test]
fn history_save_failure_retries_after_bounded_delay() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    // A directory at the target path makes rename fail (EISDIR).
    fs::create_dir(&path).unwrap();
    let mut m = HistoryModel::empty(&path, 10);
    m.record(entry(1, "App", "one", "b"));

    let outcome = m.tick(SAVE_DEBOUNCE_MS);
    assert!(outcome.save_failed);
    assert!(!outcome.saved);
    assert!(m.save_pending());

    // No retry before SAVE_RETRY_MS has elapsed.
    let outcome = m.tick(SAVE_RETRY_MS - 1);
    assert!(!outcome.saved);
    assert!(!outcome.save_failed);
    assert!(m.save_pending());

    // Once the obstruction is gone, the bounded retry writes the backlog and
    // clears the pending flag.
    fs::remove_dir(&path).unwrap();
    let outcome = m.tick(1);
    assert!(outcome.saved);
    assert!(!outcome.save_failed);
    assert!(!m.save_pending());
    assert!(path.is_file());
    let reloaded = HistoryModel::new(&path, 10);
    assert_eq!(summaries(&reloaded), vec!["one"]);
}

#[test]
fn history_mark_read_clears_unread_without_touching_view_or_saving() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 20);
    m.record(timed(1, "Signal", "one", "2026-01-01T01:00:00Z"));
    m.record(timed(2, "Dolphin", "two", "2026-01-01T02:00:00Z"));
    m.record(timed(3, "Signal", "three", "2026-01-01T03:00:00Z"));
    assert!(!m.panel_open());
    assert_eq!(m.unread(), 3);
    m.save().unwrap();
    assert!(!m.save_pending());
    let saved_bytes = fs::read(&path).unwrap();

    // Put the view into a non-default state; none of these schedule a save.
    m.set_search_immediate("o");
    m.set_group_filter("Signal");
    m.set_newest_first(false);
    assert!(!m.save_pending());
    let search_before = m.search().to_string();
    let applied_before = m.applied_search().to_string();
    let filter_before = m.group_filter().to_string();
    let rows_before = row_summaries(&m);
    assert_eq!(m.unread(), 3);

    m.mark_read();

    assert_eq!(m.unread(), 0);
    assert!(!m.panel_open());
    assert_eq!(m.search(), search_before);
    assert_eq!(m.applied_search(), applied_before);
    assert_eq!(m.group_filter(), filter_before);
    assert_eq!(row_summaries(&m), rows_before);
    assert!(!m.newest_first());
    assert!(!m.save_pending());
    assert_eq!(fs::read(&path).unwrap(), saved_bytes);
}

#[test]
fn history_split_save_api_hands_off_and_finishes_off_lock() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    m.record(entry(1, "App", "one", "b"));

    let outcome = m.tick_without_save(SAVE_DEBOUNCE_MS - 1);
    assert!(!outcome.saved && !outcome.save_failed);
    assert!(m.save_pending());
    assert!(m.take_pending_save().is_none());
    assert!(!path.exists());

    let outcome = m.tick_without_save(1);
    assert!(!outcome.saved && !outcome.save_failed);
    assert!(m.save_pending());
    let job = m.take_pending_save().expect("due job");
    assert!(!m.save_pending());
    job.write().unwrap();
    m.finish_save(job, Ok(())).unwrap();
    assert!(!m.save_pending());
    assert_eq!(summaries(&HistoryModel::new(&path, 10)), vec!["one"]);

    // A failed off-lock write leaves a bounded retry pending.
    m.record(entry(2, "App", "two", "b"));
    let job = m.take_save_job().expect("pending job");
    let result = m.finish_save(job, Err(std::io::Error::other("disk full")));
    assert!(result.is_err());
    assert!(m.save_pending());
    let outcome = m.tick_without_save(SAVE_RETRY_MS - 1);
    assert!(!outcome.saved && !outcome.save_failed);
    assert!(m.take_pending_save().is_none());
    m.tick_without_save(1);
    let job = m.take_pending_save().expect("retry job");
    let result = job.write();
    m.finish_save(job, result).unwrap();
    assert!(!m.save_pending());
    assert_eq!(
        summaries(&HistoryModel::new(&path, 10)),
        vec!["two", "one"]
    );
}

#[test]
fn history_images_are_memory_only_and_url_encoded() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("history.json");
    let mut m = HistoryModel::empty(&path, 10);
    let mut n = entry(1, "My App", "Pic", "b");
    n.app_icon = "fallback".into();
    n.image = Some(valid_image());
    m.record(n);
    let row = m.row(0).unwrap();
    assert_eq!(
        row.icon_source().as_deref(),
        Some("image://notifyimage/h1/My%20App")
    );
    assert_eq!(row.when(), Some(String::new())); // no received time
    assert!(m.image_for(1, "My App").is_some());
    assert!(m.image_for(1, "").is_some()); // empty app matches any

    m.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("image"));
    assert!(!text.contains("data"));
    let reloaded = HistoryModel::new(&path, 10);
    assert!(reloaded.entries()[0].image.is_none());
    assert_eq!(
        reloaded.row(0).unwrap().icon_source().as_deref(),
        Some("image://icon/fallback")
    );

    // Without an icon the fallback source is empty.
    let mut plain = HistoryModel::empty(&dir.path().join("plain.json"), 10);
    let mut n = entry(2, "App", "Text", "b");
    n.app_icon = "ic".into();
    n.received = Some(dt("2026-01-01T02:15:00Z"));
    plain.record(n);
    assert_eq!(
        plain.row(0).unwrap().icon_source().as_deref(),
        Some("image://icon/ic")
    );
    let expected_when = dt("2026-01-01T02:15:00Z")
        .with_timezone(&Local)
        .format("%H:%M")
        .to_string();
    assert_eq!(plain.row(0).unwrap().when().as_deref(), Some(expected_when.as_str()));
    let mut plain = HistoryModel::empty(&dir.path().join("plain2.json"), 10);
    plain.record(entry(3, "App", "Text", "b"));
    assert_eq!(plain.row(0).unwrap().icon_source().as_deref(), Some(""));

    // Header icon source uses the icon role (not a URL) through helper.
    let mut grouped = HistoryModel::empty(&dir.path().join("grouped.json"), 10);
    let mut a = entry(1, "App", "one", "b");
    a.app_icon = "myicon".into();
    grouped.record(a);
    let mut b = entry(2, "App", "two", "b");
    b.app_icon = "myicon".into();
    grouped.record(b);
    let header = &grouped.rows()[0];
    assert!(header.header);
    assert_eq!(header.icon, "myicon");
    assert_eq!(header.header_icon_source(), "image://icon/myicon");
    assert_eq!(header.icon_source(), None);
}

#[test]
fn history_image_validity_and_percent_encoding() {
    let img = valid_image();
    assert!(img.is_valid());
    assert_eq!(img.expected_length(), 12);
    let mut bad = img.clone();
    bad.channels = 2;
    assert!(!bad.is_valid());
    let mut bad = img.clone();
    bad.bits_per_sample = 16;
    assert!(!bad.is_valid());
    let mut bad = img.clone();
    bad.rowstride = 5;
    assert!(!bad.is_valid());
    let mut bad = img.clone();
    bad.data.truncate(11);
    assert!(!bad.is_valid());
    let mut bad = img.clone();
    bad.width = HistoryImage::MAX_WIRE_EDGE + 1;
    bad.rowstride = bad.width * 3;
    assert!(!bad.is_valid());
    let mut m = HistoryModel::empty("/nonexistent/history.json", 10);
    let mut n = entry(1, "App", "s", "b");
    n.image = Some(bad);
    m.record(n);
    assert!(!m.entries()[0].has_valid_image());
    assert_eq!(m.row(0).unwrap().icon_source(), Some(String::new()));

    assert_eq!(percent_encode("Slack App"), "Slack%20App");
    assert_eq!(percent_encode("a/b?c#d"), "a%2Fb%3Fc%23d");
    assert_eq!(percent_encode("AZaz09-._~"), "AZaz09-._~");
    assert_eq!(percent_encode("é"), "%C3%A9");
}

// ---------------------------------------------------------------------------
// SnoozeStore
// ---------------------------------------------------------------------------

#[test]
fn snooze_golden_roundtrip_matches_qt_bytes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    fs::write(&path, GOLDEN_SNOOZE).unwrap();

    let s = SnoozeStore::new(&path);
    assert_eq!(s.count(), 1);
    assert!(!s.is_empty());
    let item = &s.items()[0];
    assert_eq!(item.wake_at, dt("2026-01-01T03:00:00Z"));
    let n = &item.notification;
    assert_eq!(n.id, 0);
    assert_eq!(n.app_name, "App");
    assert_eq!(n.desktop_entry, "app.desktop");
    assert_eq!(n.app_icon, "app");
    assert_eq!(n.summary, "later");
    assert_eq!(n.body, "body");
    assert_eq!(n.category, "cat");
    assert_eq!(n.stack_tag, "tag");
    assert_eq!(n.urgency, 1);
    assert_eq!(n.timeout_ms, -1);
    assert_eq!(n.actions, vec!["default", "Open", "inline-reply", "Reply"]);
    assert!(n.image.is_none());
    assert_eq!(snooze_summaries(&s), vec!["later"]);

    s.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), GOLDEN_SNOOZE);
    assert!(!corrupt_path(&path).exists());
}

#[test]
fn snooze_persists_and_restores_all_fields_without_id_or_image() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    assert_eq!(s.count(), 0);
    assert!(!path.exists());

    let now = dt("2026-01-01T02:00:00Z");
    let mut n = note("later");
    n.id = 77;
    n.desktop_entry = "app.desktop".into();
    n.app_icon = "ic".into();
    n.body = "body".into();
    n.category = "cat".into();
    n.stack_tag = "tag".into();
    n.urgency = 2;
    n.timeout_ms = 5000;
    n.actions = vec!["default".into(), "Open".into()];
    n.image = Some(valid_image());
    let wake = s.snooze_at(n.clone(), 60, now);
    assert_eq!(wake, dt("2026-01-01T03:00:00Z"));
    assert_eq!(s.next_wake_at(), Some(wake));

    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("image"));
    let reloaded = SnoozeStore::new(&path);
    assert_eq!(reloaded.count(), 1);
    let item = &reloaded.items()[0];
    assert_eq!(item.wake_at, wake);
    let mut expected = n.clone();
    expected.id = 0;
    expected.image = None;
    assert_eq!(&item.notification, &expected);
    // Still in memory before a restart, the id and image survive.
    assert_eq!(s.notifications().next().unwrap().id, 77);
    assert!(s.notifications().next().unwrap().image.is_some());
}

#[test]
fn snooze_minutes_are_clamped_to_at_least_one() {
    let dir = TempDir::new().unwrap();
    let mut s = SnoozeStore::empty(dir.path().join("snoozed.json"));
    let now = dt("2026-01-01T02:00:00Z");
    assert_eq!(s.snooze_at(note("zero"), 0, now), dt("2026-01-01T02:01:00Z"));
    assert_eq!(s.snooze_at(note("neg"), -10, now), dt("2026-01-01T02:01:00Z"));
    let max = s.snooze_at(note("max"), i32::MAX, now);
    assert_eq!(max.signed_duration_since(now).num_minutes(), i64::from(i32::MAX));
    assert_eq!(s.count(), 3);
}

#[test]
fn snooze_wake_due_returns_due_items_in_store_order_and_saves() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    let base = dt("2026-01-01T00:00:00Z");
    s.snooze_at(note("one"), 60, base); // 01:00
    s.snooze_at(note("two"), 120, base); // 02:00
    s.snooze_at(note("three"), 90, base); // 01:30
    let saved_inode = {
        #[cfg(unix)]
        {
            inode(&path)
        }
        #[cfg(not(unix))]
        {
            0u64
        }
    };

    // Nothing due: no rewrite of the file (same inode).
    assert!(s.wake_due(dt("2026-01-01T00:30:00Z")).is_empty());
    assert_eq!(s.count(), 3);
    #[cfg(unix)]
    assert_eq!(inode(&path), saved_inode);

    let due = s.wake_due(dt("2026-01-01T01:30:00Z"));
    let names: Vec<_> = due.iter().map(|n| n.summary.as_str()).collect();
    assert_eq!(names, vec!["one", "three"]);
    assert_eq!(snooze_summaries(&s), vec!["two"]);
    let reloaded = SnoozeStore::new(&path);
    assert_eq!(snooze_summaries(&reloaded), vec!["two"]);
    assert_eq!(reloaded.items()[0].wake_at, dt("2026-01-01T02:00:00Z"));
    #[cfg(unix)]
    assert_ne!(inode(&path), saved_inode);

    // Exactly at wakeAt counts as due.
    let due = s.wake_due(dt("2026-01-01T02:00:00Z"));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].summary, "two");
    assert!(s.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert!(s.wake_due(dt("2030-01-01T00:00:00Z")).is_empty());
}

#[test]
fn snooze_wake_all_returns_everything_and_keeps_file_in_sync() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    assert!(s.wake_all().is_empty());
    assert_eq!(s.count(), 0);
    assert!(!path.exists());

    let base = dt("2026-01-01T00:00:00Z");
    s.snooze_at(note("a"), 60, base);
    s.snooze_at(note("b"), 120, base);
    let all = s.wake_all();
    let names: Vec<_> = all.iter().map(|n| n.summary.as_str()).collect();
    assert_eq!(names, vec!["a", "b"]);
    assert_eq!(s.count(), 0);
    assert!(s.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    // Calling wake_all on an empty store does not rewrite the file.
    #[cfg(unix)]
    {
        let ino = inode(&path);
        assert!(s.wake_all().is_empty());
        assert_eq!(inode(&path), ino);
    }
}

#[test]
fn snooze_remove_and_delay_calculation() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    let now = dt("2026-01-01T00:00:00Z");
    assert_eq!(s.next_delay_ms(now), None);
    s.snooze_at(note("far"), 120, now); // 02:00, two hours out
    s.snooze_at(note("soon"), 10, now); // 00:10
    s.snooze_at(note("mid"), 30, now); // 00:30
    assert_eq!(s.next_wake_at(), Some(now + Duration::minutes(10)));
    assert_eq!(s.next_delay_ms(now), Some(10 * 60 * 1000));
    assert_eq!(s.next_delay_ms(now + Duration::minutes(5)), Some(5 * 60 * 1000));
    assert_eq!(s.next_delay_ms(now + Duration::minutes(20)), Some(0));
    assert_eq!(s.next_delay_ms(now - Duration::hours(5)), Some(MAX_WAKE_DELAY_MS));

    let removed = s.remove(1).unwrap();
    assert_eq!(removed.summary, "soon");
    assert_eq!(s.count(), 2);
    let reloaded = SnoozeStore::new(&path);
    assert_eq!(snooze_summaries(&reloaded), vec!["far", "mid"]);
    assert!(s.remove(9).is_none());
    assert_eq!(s.count(), 2);
    // Removing the earliest re-arms to the next one.
    assert_eq!(s.next_wake_at(), Some(now + Duration::minutes(30)));
    s.remove(1).unwrap();
    assert_eq!(s.next_delay_ms(now), Some(MAX_WAKE_DELAY_MS));
    s.remove(0).unwrap();
    assert_eq!(s.next_delay_ms(now), None);
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
}

#[test]
fn snooze_load_skips_invalid_wake_and_applies_defaults() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    fs::write(
        &path,
        r#"[
          {"wakeAt":"bogus","summary":"bad"},
          {"wakeAt":"2030-01-01T00:00:00Z","summary":"kept"},
          {"summary":"missing"},
          {"wakeAt":"2030-01-02T00:00:00+08:00","app":"A","urgency":"x","timeout":"y","actions":["k",1,"l"]}
        ]"#,
    )
    .unwrap();
    let s = SnoozeStore::new(&path);
    assert_eq!(s.count(), 2);
    let kept = &s.items()[0].notification;
    assert_eq!(kept.summary, "kept");
    assert_eq!(kept.urgency, 0);
    assert_eq!(kept.timeout_ms, -1);
    assert_eq!(kept.id, 0);
    assert!(kept.actions.is_empty());
    assert_eq!(kept.app_name, "");
    assert_eq!(kept.desktop_entry, "");
    assert_eq!(kept.category, "");
    let second = &s.items()[1];
    assert_eq!(
        second.wake_at.offset().local_minus_utc(),
        8 * 3600
    );
    assert_eq!(second.notification.urgency, 0);
    assert_eq!(second.notification.timeout_ms, -1);
    assert_eq!(second.notification.actions, vec!["k", "", "l"]);
    assert_eq!(second.notification.app_name, "A");
}

#[test]
fn snooze_corrupt_file_is_set_aside_and_empty_file_is_empty() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let damaged =
        b"[{\"wakeAt\":\"2030-01-01T00:00:00Z\",\"summary\":\"kept\"},{\"wa";
    fs::write(&path, damaged).unwrap();
    let s = SnoozeStore::new(&path);
    assert_eq!(s.count(), 0);
    assert_eq!(fs::read(corrupt_path(&path)).unwrap(), damaged);
    s.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert_eq!(fs::read(corrupt_path(&path)).unwrap(), damaged);

    let empty = dir.path().join("empty.json");
    fs::write(&empty, " \n").unwrap();
    let s = SnoozeStore::new(&empty);
    assert_eq!(s.count(), 0);
    assert!(!corrupt_path(&empty).exists());

    // A file that is not a JSON array is also kept aside.
    let object = dir.path().join("object.json");
    fs::write(&object, r#"{"wakeAt":"2030-01-01T00:00:00Z"}"#).unwrap();
    let s = SnoozeStore::new(&object);
    assert_eq!(s.count(), 0);
    assert!(corrupt_path(&object).exists());
}

#[cfg(unix)]
#[test]
fn snooze_save_replaces_the_file_atomically() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    let now = Utc::now().fixed_offset();
    s.snooze_at(note("one"), 60, now);
    let first = inode(&path);
    s.snooze_at(note("two"), 60, now);
    assert_ne!(inode(&path), first);
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty(), "{:?}", leftovers);
}

#[test]
fn snooze_snooze_uses_injectable_clock_and_second_precision_on_disk() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut s = SnoozeStore::empty(&path);
    let now = Local
        .with_ymd_and_hms(2026, 1, 1, 10, 0, 0)
        .unwrap()
        .with_nanosecond(987_654_000)
        .unwrap()
        .fixed_offset();
    // `snooze` (without an injected time) uses the real clock; just make sure
    // it returns a future time and stores the item.
    let wake = s.snooze(note("real-clock"), 1);
    assert!(wake > Utc::now().fixed_offset());
    assert_eq!(s.count(), 1);

    // `snooze_at` with millisecond-precision now keeps those in memory; the
    // file stores second precision, like QDateTime::toString(Qt::ISODate).
    let wake = s.snooze_at(note("precise"), 1, now);
    assert_eq!(wake.nanosecond(), 987_654_000);
    let text = fs::read_to_string(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
    let at = saved.as_array().unwrap()[1]["wakeAt"].as_str().unwrap();
    assert_eq!(&at[..19], &format_iso_datetime(&wake)[..19]);
    // The loaded item compares equal to the truncated in-memory time.
    let reloaded = SnoozeStore::new(&path);
    assert_eq!(reloaded.count(), 2);
    assert_eq!(
        reloaded.items()[1].wake_at,
        parse_iso_datetime(at).unwrap()
    );
}

#[test]
fn snooze_mutations_roll_back_when_saving_fails() {
    let dir = TempDir::new().unwrap();
    let blocked = dir.path().join("blocker");
    fs::write(&blocked, "not a directory").unwrap();
    let base = dt("2026-01-01T00:00:00Z");

    let mut empty = SnoozeStore::empty(blocked.join("snoozed.json"));
    let wake = empty.snooze_at(note("new"), 5, base);
    assert_eq!(wake, dt("2026-01-01T00:05:00Z"));
    assert_eq!(empty.count(), 0);

    let path = dir.path().join("snoozed.json");
    let mut store = SnoozeStore::empty(&path);
    store.snooze_at(note("due"), 1, base);
    store.snooze_at(note("later"), 60, base);
    let before = snooze_summaries(&store);
    // A directory in place of the file makes the atomic rename fail.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();

    assert!(store.wake_due(dt("2026-01-01T00:02:00Z")).is_empty());
    assert_eq!(snooze_summaries(&store), before);
    assert!(store.wake_all().is_empty());
    assert_eq!(snooze_summaries(&store), before);
    assert!(store.remove(0).is_none());
    assert_eq!(snooze_summaries(&store), before);
}

#[cfg(unix)]
#[test]
fn history_and_snooze_saves_preserve_permissions_and_create_private() {
    let dir = TempDir::new().unwrap();
    let history_path = dir.path().join("history.json");
    let mut model = HistoryModel::empty(&history_path, 10);
    model.record(entry(1, "App", "one", "body"));
    model.save().unwrap();
    assert_eq!(
        fs::metadata(&history_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::set_permissions(&history_path, fs::Permissions::from_mode(0o644)).unwrap();
    model.record(entry(2, "App", "two", "body"));
    model.save().unwrap();
    assert_eq!(
        fs::metadata(&history_path).unwrap().permissions().mode() & 0o777,
        0o644
    );

    let snooze_path = dir.path().join("snoozed.json");
    let mut store = SnoozeStore::empty(&snooze_path);
    let base = dt("2026-01-01T00:00:00Z");
    store.snooze_at(note("one"), 60, base);
    assert_eq!(
        fs::metadata(&snooze_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::set_permissions(&snooze_path, fs::Permissions::from_mode(0o644)).unwrap();
    store.snooze_at(note("two"), 60, base);
    assert_eq!(
        fs::metadata(&snooze_path).unwrap().permissions().mode() & 0o777,
        0o644
    );
}
