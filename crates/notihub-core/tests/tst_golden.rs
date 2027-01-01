//! Golden regression tests for legacy glassosd data formats.
//!
//! Fixtures live under `tests/fixtures/golden/`:
//! - `real/`: sanitized copies of the current user's legacy files.
//! - `boundary/`: hand-written edge cases (comments, escapes, corrupt JSON, ...).
//!
//! See `docs/notihub/golden-samples.md` for provenance, sanitization method and
//! the documented differences against the legacy C++/Qt behaviour.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use notihub_core::config::{parse_bool, Config};
use notihub_core::font::{FontConfig, FontRole};
use notihub_core::history::{parse_iso_datetime, HistoryModel};
use notihub_core::migration::{migrate, MigrationKind, MigrationLayout, MigrationStatus};
use notihub_core::snooze::{SnoozeStore, MAX_WAKE_DELAY_MS};
use notihub_core::theme::{
    parse_color, Rgba, Theme, ThemeLoadErrorKind, ThemePaths, ThemeTokens, DEFAULT_ACCENT_RGBA,
    MAX_REF_DEPTH,
};
use serde_json::Value;
use tempfile::TempDir;

fn golden_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/golden")
}

fn fixture(rel: &str) -> PathBuf {
    golden_root().join(rel)
}

fn fixture_text(rel: &str) -> String {
    fs::read_to_string(fixture(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn fixture_bytes(rel: &str) -> Vec<u8> {
    fs::read(fixture(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn temp_copy(dir: &TempDir, name: &str, fixture_rel: &str) -> PathBuf {
    let path = dir.path().join(name);
    fs::copy(fixture(fixture_rel), &path).unwrap();
    path
}

fn aside_corrupt(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".corrupt");
    PathBuf::from(os)
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

// ---- Privacy guard ------------------------------------------------------

#[test]
fn fixtures_contain_no_real_user_data() {
    // Real markers are stored as FNV-1a hashes so the guard itself does not
    // leak the user's name, app names or notification text into the repo.
    // The current user name is added at runtime from $HOME's basename.
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    const FORBIDDEN_MAX_LEN: usize = 30;
    const FORBIDDEN_FNV: [u64; 10] = [
        0xa7d4_cf95_6e55_6eda, // legacy path prefix
        0xdc1e_5b70_68ba_77d7,
        0x9b48_9754_1513_3979,
        0xb2dc_0a69_bd3b_5900,
        0x0d7e_6f92_ed72_c145,
        0x61a4_6c8c_4973_66b5,
        0x0413_5cc4_2578_db1c,
        0x54e6_a414_2d44_c2ac,
        0x8a09_4adc_88eb_28b5,
        0xf1f7_4627_7070_d067,
    ];
    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut h = FNV_OFFSET;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h
    }
    let mut hashes = FORBIDDEN_FNV.to_vec();
    if let Ok(home) = std::env::var("HOME") {
        if let Some(name) = Path::new(&home).file_name().and_then(|s| s.to_str()) {
            let name = name.to_lowercase();
            if !name.is_empty() {
                hashes.push(fnv1a(name.as_bytes()));
            }
        }
    }
    let mut files = Vec::new();
    walk_files(&golden_root(), &mut files);
    assert!(!files.is_empty());
    for path in files {
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let lower = text.to_lowercase();
        let bytes = lower.as_bytes();
        for start in 0..bytes.len() {
            let mut h = FNV_OFFSET;
            for &b in &bytes[start..bytes.len().min(start + FORBIDDEN_MAX_LEN)] {
                h ^= u64::from(b);
                h = h.wrapping_mul(FNV_PRIME);
                assert!(
                    !hashes.contains(&h),
                    "sensitive token (fnv {h:#018x}) found at byte {start} in {}",
                    path.display()
                );
            }
        }
    }
}

// ---- Config (glassosdrc -> notihubrc) -----------------------------------

#[test]
fn config_real_sample_parses() {
    let cfg = Config::with_user_path(fixture("real/glassosdrc"));
    assert_eq!(cfg.groups(), vec!["Appearance", "Notifications"]);
    assert_eq!(cfg.get("Appearance", "NotifyMarginX").as_deref(), Some("0"));
    assert_eq!(cfg.get("Appearance", "NotifyPosition").as_deref(), Some("bottom-right"));
    assert_eq!(cfg.get_int("Appearance", "NotifyWidth", 0), 571);
    assert_eq!(cfg.get("Appearance", "Theme").as_deref(), Some("dark"));
    assert_eq!(cfg.get("Appearance", "ThemeFile").as_deref(), Some("luxury-dark"));
    assert_eq!(cfg.keys("Appearance").len(), 5);
    assert_eq!(cfg.keys("Notifications").len(), 12);
    assert!(cfg.get_bool("Notifications", "AppProgress", false));
    assert_eq!(cfg.get_int("Notifications", "AutoCollapseOver", 0), 8);
    assert_eq!(cfg.get_int("Notifications", "CoalesceThreshold", 0), 8);
    assert_eq!(cfg.get_int("Notifications", "CoalesceWindowMs", 0), 500);
    assert!(!cfg.get_bool("Notifications", "DoNotDisturb", true));
    assert!(cfg.get_bool("Notifications", "IndicateHidden", false));
    assert_eq!(cfg.get("Notifications", "Language").as_deref(), Some("system"));
    assert_eq!(cfg.get_int("Notifications", "Limit", 0), 8);
    assert!(cfg.get_bool("Notifications", "NewestFirst", false));
    assert!(cfg.get_bool("Notifications", "Portal", false));
    assert_eq!(cfg.get_int("Notifications", "Timeout", 0), 2000);
    assert_eq!(cfg.get_int("Notifications", "TimeoutLow", 0), 1000);
    assert_eq!(cfg.get("Missing", "Key"), None);
    // The real config points at a theme that exists in the real fixture set.
    let theme_file = cfg.get("Appearance", "ThemeFile").unwrap();
    assert!(fixture(&format!("real/themes/{theme_file}.json")).is_file());
}

#[test]
fn config_boundary_comments_quotes_unicode_duplicates() {
    let cfg = Config::with_user_path(fixture("boundary/config/comments_unknown_quotes.ini"));
    assert_eq!(cfg.groups(), vec!["Appearance", "Notifications", "UnknownSection"]);
    assert_eq!(cfg.get("Appearance", "UnknownFutureKey").as_deref(), Some("keep-me"));
    // D1 (closed): KConfig-compatible decoding unquotes outer double quotes
    // and decodes backslash escapes.
    assert_eq!(cfg.get("Appearance", "Quoted").as_deref(), Some("bottom-left"));
    // Unknown escapes (\U, \D) stay verbatim while the known \t decodes to a tab.
    assert_eq!(
        cfg.get("Appearance", "PathValue").as_deref(),
        Some("C:\\Users\\Demo\theme.json")
    );
    assert_eq!(
        cfg.get("Appearance", "DoubleBackslash").as_deref(),
        Some("C:\\temp")
    );
    assert_eq!(
        cfg.get("Appearance", "UnicodeValue").as_deref(),
        Some("主题·Ünïcode")
    );
    assert_eq!(
        cfg.get("Appearance", "EscapedUnicode").as_deref(),
        Some("中文")
    );
    assert_eq!(cfg.get("Appearance", "Empty").as_deref(), Some(""));
    assert!(cfg.has_key("Appearance", "Empty"));
    assert!(cfg.get_bool("Appearance", "BoolTrue", false));
    assert!(!cfg.get_bool("Appearance", "BoolFalse", true));
    assert!(cfg.get_bool("Appearance", "BoolYes", false));
    assert!(cfg.get_bool("Appearance", "BoolBad", true)); // invalid -> default
    assert_eq!(parse_bool("ON"), Some(true));
    assert_eq!(parse_bool("No"), Some(false));
    assert_eq!(parse_bool("maybe"), None);
    // Duplicate keys: last one wins, and the key list is de-duplicated.
    assert_eq!(cfg.get("Notifications", "Limit").as_deref(), Some("9"));
    assert_eq!(cfg.keys("Notifications"), vec!["Limit", "Timeout"]);
    assert_eq!(cfg.get_int("Notifications", "Timeout", 0), 5000);
    assert_eq!(cfg.get("UnknownSection", "ForeignKey").as_deref(), Some("foreign value"));
}

#[test]
fn config_escape_decoding_compat_superset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("glassosdrc");
    fs::write(
        &path,
        concat!(
            "[Appearance]\n",
            "Quoted=\"bottom-left\"\n",
            "QuotedEscaped=\"a\\\"b\"\n",
            "EscapedUnicode=\\u4e2d\\u6587\n",
            "Surrogate=\\uD83D\\uDE00\n",
            "LongUnicode=\\U0001F680\n",
            "Escapes=\\s\\t\\n\\r\\\\\\,\\;\\\"\\'\n",
            "Hex=\\x41\\x42\n",
            "Unknown=\\q\\u12\\xZZ\n",
            "Trailing=tail\\\n",
        ),
    )
    .unwrap();
    let cfg = Config::with_user_path(path);
    assert_eq!(cfg.get("Appearance", "Quoted").as_deref(), Some("bottom-left"));
    assert_eq!(cfg.get("Appearance", "QuotedEscaped").as_deref(), Some("a\"b"));
    assert_eq!(cfg.get("Appearance", "EscapedUnicode").as_deref(), Some("中文"));
    assert_eq!(cfg.get("Appearance", "Surrogate").as_deref(), Some("😀"));
    assert_eq!(cfg.get("Appearance", "LongUnicode").as_deref(), Some("🚀"));
    assert_eq!(
        cfg.get("Appearance", "Escapes").as_deref(),
        Some(" \t\n\r\\,;\"'")
    );
    assert_eq!(cfg.get("Appearance", "Hex").as_deref(), Some("AB"));
    assert_eq!(
        cfg.get("Appearance", "Unknown").as_deref(),
        Some("\\q\\u12\\xZZ")
    );
    assert_eq!(cfg.get("Appearance", "Trailing").as_deref(), Some("tail\\"));
}

#[test]
fn config_boundary_missing_section_and_empty_values() {
    let cfg = Config::with_user_path(fixture("boundary/config/missing_section.ini"));
    assert_eq!(cfg.get("Appearance", "Theme").as_deref(), Some("dark"));
    assert_eq!(cfg.get("Notifications", "Limit"), None);
    assert_eq!(cfg.get("", "OrphanKey"), None);
    assert!(cfg.keys("Notifications").is_empty());
    assert_eq!(cfg.groups(), vec!["Appearance"]);
    assert_eq!(cfg.get_int("Notifications", "Limit", 42), 42);

    let cfg = Config::with_user_path(fixture("boundary/config/empty_values.ini"));
    assert_eq!(cfg.get("Appearance", "Theme").as_deref(), Some(""));
    assert!(cfg.has_key("Appearance", "Theme"));
    assert!(cfg.get_bool("Appearance", "Theme", true));
    assert_eq!(cfg.get_int("Appearance", "Limit", 42), 42);
    assert_eq!(cfg.get("Notifications", "Limit"), None);
}

#[test]
fn config_write_preserves_comments_unknown_keys_and_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "notihubrc", "boundary/config/comments_unknown_quotes.ini");
    let mut cfg = Config::with_user_path(path.clone());
    cfg.write_key("Notifications", "Limit", "10").unwrap();
    cfg.write_key("Appearance", "NewKey", "new value").unwrap();
    cfg.write_key("Extra", "Flag", "true").unwrap();
    cfg.delete_key("Notifications", "Timeout").unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    for kept in [
        "# Top-level comment kept across edits",
        "; Semicolon comment is also a comment",
        "# Unknown key from a future version",
        "UnknownFutureKey=keep-me",
        "Quoted=\"bottom-left\"",
        "PathValue=C:\\Users\\Demo\\theme.json",
        "DoubleBackslash=C:\\\\temp",
        "UnicodeValue=主题·Ünïcode",
        "EscapedUnicode=\\u4e2d\\u6587",
        "Empty=",
        "BoolBad=maybe",
        "ForeignKey=foreign value",
        "NewKey=new value",
        "[Extra]",
        "Flag=true",
    ] {
        assert!(raw.contains(kept), "missing preserved line {kept:?} in:\n{raw}");
    }
    assert!(!raw.contains("Timeout=5000"));
    assert!(raw.ends_with('\n'));
    assert_eq!(cfg.get("Notifications", "Limit").as_deref(), Some("10"));
    assert_eq!(cfg.get("Extra", "Flag").as_deref(), Some("true"));
    assert_eq!(cfg.get("Notifications", "Timeout"), None);
    // D2 (closed): writing a key folds duplicate lines into a single line.
    let limit_lines: Vec<&str> = raw
        .lines()
        .filter(|line| line.trim_start().starts_with("Limit="))
        .collect();
    assert_eq!(limit_lines, vec!["Limit=10"], "raw:\n{raw}");
    assert!(!raw.contains("Limit=4"), "raw:\n{raw}");
    assert!(!raw.contains("Limit=9"), "raw:\n{raw}");
    assert!(raw.contains("Limit=10"), "raw:\n{raw}");
    // A second reload sees the same merged view.
    let reloaded = Config::with_user_path(path);
    assert_eq!(reloaded.get("Notifications", "Limit").as_deref(), Some("10"));
}

#[test]
fn config_write_adds_missing_section_without_touching_orphans() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "notihubrc", "boundary/config/missing_section.ini");
    let mut cfg = Config::with_user_path(path.clone());
    cfg.write_key("Notifications", "Limit", "9").unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.contains("OrphanKey=value before any section"));
    assert!(raw.contains("[Notifications]"));
    assert!(raw.contains("Limit=9"));
    assert_eq!(cfg.get("Notifications", "Limit").as_deref(), Some("9"));
}

// ---- Fonts (fonts.json) -------------------------------------------------

#[test]
fn font_real_sample_loads() {
    let cfg = FontConfig::new(fixture("real/fonts.json"));
    assert_eq!(cfg.error(), None);
    let panel = cfg.panel();
    assert!(panel.shared);
    assert_eq!(panel.title_main, "等距更纱黑体 SC");
    assert_eq!(panel.body_main, "等距更纱黑体 SC");
    assert_eq!(panel.title_fallbacks, vec!["Ubuntu Mono derivative Powerline"]);
    assert_eq!(panel.body_fallbacks, vec!["Ubuntu Mono derivative Powerline"]);
    assert_eq!(panel.title_size, 20);
    assert_eq!(panel.title_weight, 900);
    assert_eq!(panel.title_spacing, 1.4);
    assert_eq!(panel.body_size, 16);
    assert_eq!(panel.body_weight, 400);
    assert_eq!(panel.body_spacing, 1.0);
    let popup = cfg.popup();
    assert!(popup.shared);
    assert_eq!(popup.title_main, "等距更纱黑体 SC");
    assert_eq!(popup.title_size, 18);
    assert_eq!(popup.title_weight, 700);
    assert_eq!(popup.title_spacing, 1.0);
    assert_eq!(popup.body_size, 14);
    assert_eq!(popup.body_weight, 400);
    // Shared family list resolution, with an injected font environment.
    let installed = vec![
        "等距更纱黑体 SC".to_string(),
        "Ubuntu Mono derivative Powerline".to_string(),
        "系统字体".to_string(),
    ];
    let resolved = cfg.font("popup", "body", 0, &installed, "系统字体");
    assert_eq!(
        resolved.families,
        vec!["等距更纱黑体 SC", "Ubuntu Mono derivative Powerline", "系统字体"]
    );
    assert_eq!(resolved.pixel_size, 14);
    assert_eq!(resolved.weight, 400);
}

#[test]
fn font_boundary_missing_fields_use_defaults() {
    let cfg = FontConfig::new(fixture("boundary/fonts/missing_fields.json"));
    assert_eq!(cfg.error(), None);
    let panel = cfg.panel();
    assert!(panel.shared);
    assert_eq!(panel.title_main, "合成字体");
    assert_eq!(panel.title_size, 18);
    assert_eq!(panel.title_weight, 700);
    assert_eq!(panel.title_spacing, 1.4);
    // shared defaults to true, so the title family is mirrored into body.
    assert_eq!(panel.body_main, "合成字体");
    assert_eq!(panel.body_size, 14);
    assert!(panel.title_fallbacks.is_empty());
    let popup = cfg.popup();
    assert!(popup.shared);
    assert_eq!(popup.title_main, "");
    assert_eq!(popup.title_size, 20);
    assert_eq!(popup.body_size, 14);
}

#[test]
fn font_unknown_fields_and_unicode_survive_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "fonts.json", "boundary/fonts/unknown_fields.json");
    let mut cfg = FontConfig::new(&path);
    assert_eq!(cfg.error(), None);
    assert!(!cfg.panel().shared);
    assert_eq!(cfg.panel().title_main, "等距更纱黑体 SC");
    assert_eq!(cfg.panel().title_fallbacks, vec!["后备字体 A", "后备字体 B"]);
    assert_eq!(cfg.panel().title_size, 22);
    assert_eq!(cfg.panel().title_spacing, 1.5);
    // Popup is shared: body family is mirrored from the title family.
    assert_eq!(cfg.popup().body_main, "Popup 字体 ✨");
    assert_eq!(cfg.popup().body_fallbacks, vec!["Fallback 一"]);
    assert_eq!(cfg.popup().body_size, 16);
    assert_eq!(cfg.popup().title_weight, 500);
    assert_eq!(cfg.popup().title_spacing, 1.2);
    // Unknown fields are kept on write, and the write succeeds.
    assert!(cfg.set_font_size("panel", "title", 24));
    assert_eq!(cfg.error(), None);
    // In shared mode editing the body family edits and mirrors the title.
    assert!(cfg.set_main_font("popup", "body", "共享字体"));
    assert_eq!(cfg.popup().title_main, "共享字体");
    assert_eq!(cfg.popup().body_main, "共享字体");

    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.ends_with('\n'));
    let root: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(root["version"], 1);
    assert_eq!(root["futureTopLevel"]["nested"], serde_json::json!([1, 2, 3]));
    assert_eq!(root["panel"]["futurePanelKey"], "keep me 保留");
    assert_eq!(root["panel"]["titleSize"], 24);
    assert_eq!(root["panel"]["titleMain"], "等距更纱黑体 SC");
    assert_eq!(root["panel"]["titleFallbacks"], serde_json::json!(["后备字体 A", "后备字体 B"]));
    assert_eq!(root["panel"]["shared"], false);
    assert_eq!(root["popup"]["shared"], true);
    assert_eq!(root["popup"]["titleMain"], "共享字体");
    assert_eq!(root["popup"]["bodyMain"], "共享字体");
    assert!(saved.contains("等距更纱黑体 SC"));
    // KNOWN DIFFERENCE: legacy QJsonDocument::Indented writes 4-space
    // indentation; the Rust writer uses serde_json's 2-space pretty form.
    assert!(saved.contains("\n  \"panel\""), "saved:\n{saved}");
    let reloaded = FontConfig::new(&path);
    assert_eq!(reloaded.error(), None);
    assert_eq!(reloaded.panel().title_size, 24);
    assert_eq!(reloaded.popup().body_main, "共享字体");
}

#[test]
fn font_boundary_invalid_values_reset_and_report_error() {
    let cfg = FontConfig::new(fixture("boundary/fonts/invalid_values.json"));
    let err = cfg.error().expect("invalid values must be reported");
    assert!(err.contains("invalid"), "error was {err:?}");
    let panel = cfg.panel();
    assert!(panel.shared); // invalid "yes" reset to default true
    assert_eq!(panel.title_main, ""); // newline in family reset
    assert_eq!(panel.title_fallbacks, Vec::<String>::new()); // ["ok", ""] rejected
    assert_eq!(panel.title_size, 20);
    assert_eq!(panel.title_weight, 700);
    assert_eq!(panel.title_spacing, 1.4);
    assert_eq!(panel.body_size, 14);
    assert_eq!(panel.body_weight, 400);
    assert_eq!(panel.body_spacing, 1.0);
    // Shared mode mirrors the reset (empty) title family into body.
    assert_eq!(panel.body_main, "");
    let popup = cfg.popup();
    assert!(popup.shared);
    assert_eq!(popup.title_main, "");
    assert_eq!(popup.title_size, 20);
    assert_eq!(popup.body_size, 14);
    // Resolution still works with defaults.
    let resolved = cfg.font("panel", "title", 0, &["系统字体".to_string()], "系统字体");
    assert_eq!(resolved.families, vec!["系统字体"]);
    assert_eq!(resolved.pixel_size, 20);
    assert_eq!(resolved.weight, 700);
    assert_eq!(cfg.region("unknown"), None);
    assert_eq!(cfg.font("unknown", "title", 0, &[], "系统字体").pixel_size, 20);
    let _ = FontRole::Title;
}

// ---- Themes (JSON) ------------------------------------------------------

#[test]
fn theme_real_samples_are_valid_json_with_expected_types() {
    let dir = fixture("real/themes");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 11, "real themes: {names:?}");
    for name in &names {
        let text = fs::read_to_string(dir.join(name)).unwrap();
        let root: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{name} is not valid JSON: {e}"));
        let obj = root.as_object().unwrap_or_else(|| panic!("{name} is not an object"));
        assert!(obj.get("accent").and_then(Value::as_str).is_some(), "{name}: accent");
        assert!(obj.get("_comment").and_then(Value::as_str).is_some(), "{name}: _comment");
        if let Some(v) = obj.get("radius.pill") {
            assert!(v.is_boolean(), "{name}: radius.pill must be bool");
        }
        if let Some(v) = obj.get("radius.chipRatio") {
            assert!(v.is_number(), "{name}: radius.chipRatio must be number");
        }
        if let Some(v) = obj.get("font.family") {
            assert!(v.is_string(), "{name}: font.family must be string");
        }
        if let Some(v) = obj.get("radius.card") {
            assert!(v.is_i64() || v.is_u64(), "{name}: radius.card must be integer");
        }
    }
    let custom: Value = serde_json::from_str(&text_of(&dir.join("custom.json"))).unwrap();
    assert_eq!(custom["radius.pill"], true);
    assert_eq!(custom["radius.chipRatio"], 0.5);
    assert_eq!(custom["blur.intensity"], 1);
    assert_eq!(custom["accent"], "#d0bcff");
    // @-references are part of the legacy theme format.
    let rose: Value = serde_json::from_str(&text_of(&dir.join("rose.json"))).unwrap();
    assert_eq!(rose["control.edge"], "@glass.edge");
}

fn text_of(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn theme_boundary_missing_unknown_and_color_formats() {
    let missing: Value = serde_json::from_str(&fixture_text("boundary/themes/missing_fields.json")).unwrap();
    let obj = missing.as_object().unwrap();
    assert_eq!(obj.len(), 1);
    assert_eq!(obj.get("accent").and_then(Value::as_str), Some("#112233"));

    let unknown: Value = serde_json::from_str(&fixture_text("boundary/themes/unknown_fields.json")).unwrap();
    assert_eq!(unknown["displayName"], "合成主题 ✨");
    assert_eq!(unknown["accent"], "#abc");
    assert_eq!(unknown["accent.on"], "#11223344");
    assert_eq!(unknown["panel.background"], "rgba(255, 0, 0, 0.5)");
    assert_eq!(unknown["card.background"], "@accent");
    assert_eq!(unknown["future.theme.key"]["nested"], true);
    assert_eq!(unknown["radius.card"], 16);
    assert_eq!(unknown["radius.chipRatio"], 0.5);
    assert_eq!(unknown["radius.pill"], true);
    assert_eq!(unknown["font.family"], "合成字体 SC");
    assert_eq!(unknown["motion.in"], 200);
    assert_eq!(unknown["unknown.number"], 1.5);
    // Raw format features are pinned above; the API-level golden checks below
    // exercise Theme::from_json_str / Theme::load / ThemeTokens on the same
    // fixtures.
}

// ---- Theme API golden (Theme::load / from_json_str / ThemeTokens) --------

fn real_theme_paths() -> ThemePaths {
    ThemePaths::new(fixture("real"), vec![fixture("real/themes")])
}

#[test]
fn theme_real_samples_load_via_api_and_resolve_tokens() {
    let dir = fixture("real/themes");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 11, "real themes: {names:?}");
    let paths = real_theme_paths();
    for file_name in &names {
        let stem = file_name.trim_end_matches(".json");
        let theme = Theme::load(stem, &paths);
        assert!(theme.loaded(), "{stem} should load");
        assert_eq!(theme.name(), stem);
        assert_eq!(theme.requested(), stem);
        assert!(theme.errors().is_empty(), "{stem}: {:?}", theme.errors());
        assert_eq!(
            theme.path().unwrap().file_name().unwrap().to_string_lossy(),
            *file_name
        );
        let text = fixture_text(&format!("real/themes/{file_name}"));
        let root: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            Value::Object(theme.values().clone()),
            root,
            "{stem}: values must be preserved verbatim"
        );
        let accent_spec = root["accent"].as_str().unwrap();
        let accent = parse_color(accent_spec)
            .unwrap_or_else(|| panic!("{stem}: bad accent {accent_spec}"));
        if let Some(family) = root.get("font.family").and_then(Value::as_str) {
            assert_eq!(theme.str("font.family", ""), family, "{stem}: font.family");
        }
        for dark in [true, false] {
            let tokens = ThemeTokens::from_theme(&theme, dark);
            assert_eq!(tokens.accent, accent, "{stem}: accent dark={dark}");
            let link = match root.get("link").and_then(Value::as_str) {
                Some(spec) => parse_color(spec).unwrap(),
                None => accent,
            };
            assert_eq!(tokens.link, link, "{stem}: link dark={dark}");
            if let Some(v) = root.get("radius.card").and_then(Value::as_f64) {
                assert_eq!(tokens.radius_card, v.round() as i32, "{stem}: radius.card");
            }
            if let Some(v) = root.get("radius.chipRatio").and_then(Value::as_f64) {
                assert!(
                    (tokens.radius_chip_ratio - v).abs() < 1e-12,
                    "{stem}: radius.chipRatio"
                );
            }
            if let Some(v) = root.get("radius.pill").and_then(Value::as_bool) {
                assert_eq!(tokens.radius_pill, v, "{stem}: radius.pill");
            }
            if let Some(v) = root.get("motion.in").and_then(Value::as_f64) {
                assert_eq!(tokens.motion_in, v.round() as i32, "{stem}: motion.in");
            }
            if let Some(v) = root.get("motion.out").and_then(Value::as_f64) {
                assert_eq!(tokens.motion_out, v.round() as i32, "{stem}: motion.out");
            }
            if let Some(v) = root.get("blur.intensity").and_then(Value::as_f64) {
                assert!(
                    (tokens.blur_intensity - v).abs() < 1e-12,
                    "{stem}: blur.intensity"
                );
            }
            if let Some(spec) = root.get("text.primary").and_then(Value::as_str) {
                assert_eq!(
                    tokens.text_primary,
                    parse_color(spec).unwrap(),
                    "{stem}: text.primary"
                );
            }
            if let Some(spec) = root.get("urgency.critical").and_then(Value::as_str) {
                assert_eq!(
                    tokens.urgency_critical,
                    parse_color(spec).unwrap(),
                    "{stem}: urgency.critical"
                );
            }
            // glass.* overrides win over card/panel/osd.background.
            let surface = |glass_key: &str, bg_key: &str| -> Rgba {
                match root.get(glass_key).and_then(Value::as_str) {
                    Some(spec) => parse_color(spec).unwrap(),
                    None => parse_color(root[bg_key].as_str().unwrap()).unwrap(),
                }
            };
            assert_eq!(
                tokens.card_background,
                surface("glass.card", "card.background"),
                "{stem}: card background dark={dark}"
            );
            assert_eq!(
                tokens.panel_background,
                surface("glass.panel", "panel.background"),
                "{stem}: panel background dark={dark}"
            );
            assert_eq!(
                tokens.osd_background,
                surface("glass.osd", "osd.background"),
                "{stem}: osd background dark={dark}"
            );
            assert_eq!(
                tokens.glass_enabled,
                root.get("glass.enabled").and_then(Value::as_bool).unwrap_or(true),
                "{stem}: glass.enabled default"
            );
        }
    }
    // @-reference in a real theme: rose.control.edge = "@glass.edge".
    let rose = Theme::load("rose", &paths);
    let rose_json: Value =
        serde_json::from_str(&fixture_text("real/themes/rose.json")).unwrap();
    let glass_edge = parse_color(rose_json["glass.edge"].as_str().unwrap()).unwrap();
    assert_eq!(rose.values()["control.edge"], "@glass.edge");
    assert_eq!(
        rose.lookup("control.edge").and_then(Value::as_str),
        rose_json["glass.edge"].as_str()
    );
    assert_eq!(rose.color("control.edge", Rgba::BLACK), glass_edge);
    assert_eq!(
        ThemeTokens::from_theme(&rose, true).control_edge,
        glass_edge
    );
    // glass-light: background spots, glass fallback and glass.card override.
    let light = Theme::load("glass-light", &paths);
    let lt = ThemeTokens::from_theme(&light, false);
    assert!(lt.background_enabled);
    assert_eq!(lt.background_spots.len(), 2);
    assert_eq!(lt.background_spots[0].color, Rgba::new(0xff, 0xd9, 0xc7, 1.0));
    assert!((lt.background_spots[0].x - 0.2).abs() < 1e-12);
    assert!((lt.background_spots[1].y - 0.7).abs() < 1e-12);
    assert!(lt.glass_enabled);
    assert!(lt.has_glass_fallback);
    assert_eq!(lt.glass_fallback, Some(Rgba::new(0xf7, 0xf9, 0xfc, 1.0)));
    assert_eq!(lt.card_background, Rgba::new(255, 255, 255, 0.62));
}

#[test]
fn theme_load_from_rc_and_absolute_request() {
    let paths = real_theme_paths();
    let theme = Theme::load_from_rc(&paths, fixture("real/glassosdrc"), None);
    assert!(theme.loaded());
    assert_eq!(theme.name(), "luxury-dark");
    assert_eq!(theme.requested(), "luxury-dark");
    let accent = Rgba::new(0xc9, 0xa8, 0x6a, 1.0);
    assert_eq!(theme.color("accent", Rgba::BLACK), accent);
    let tokens = ThemeTokens::from_theme(&theme, true);
    assert_eq!(tokens.accent, accent);
    assert_eq!(tokens.radius_card, 12);
    assert!(tokens.background_spots.is_empty());
    // An absolute ThemeFile request loads that file directly.
    let abs = fixture("real/themes/nord.json");
    let abs_theme = Theme::load(abs.to_str().unwrap(), &paths);
    assert!(abs_theme.loaded());
    assert_eq!(abs_theme.name(), "nord");
    assert_eq!(abs_theme.path().unwrap(), abs);
    assert_eq!(abs_theme.color("accent", Rgba::BLACK), parse_color("#88c0d0").unwrap());
    assert!(!ThemeTokens::from_theme(&abs_theme, true).radius_pill);
    assert_eq!(abs_theme.str("font.family", ""), "JetBrains Mono");
}

#[test]
fn theme_boundary_samples_via_api_resolve_fallbacks_and_refs() {
    let missing = Theme::from_json_str(
        "missing_fields.json",
        &fixture_text("boundary/themes/missing_fields.json"),
    )
    .unwrap();
    assert!(missing.loaded());
    assert_eq!(missing.name(), "missing_fields");
    assert!(missing.errors().is_empty());
    assert_eq!(missing.values().len(), 1);
    assert_eq!(
        missing.lookup("accent").and_then(Value::as_str),
        Some("#112233")
    );
    assert!(missing.lookup("radius.card").is_none());
    assert_eq!(
        missing.color("accent", Rgba::BLACK),
        Rgba::new(0x11, 0x22, 0x33, 1.0)
    );
    let fallback = Rgba::new(1, 2, 3, 0.5);
    assert_eq!(missing.color("radius.card", fallback), fallback);
    assert_eq!(missing.num("radius.card", 16.0), 16.0);
    assert_eq!(missing.str("font.family", "fallback"), "fallback");
    assert!(missing.flag("radius.pill", true));
    assert!(missing.list("shadow.layers").is_empty());
    let t = ThemeTokens::from_theme(&missing, true);
    assert_eq!(t.accent, Rgba::new(0x11, 0x22, 0x33, 1.0));
    assert_eq!(t.accent_on, Rgba::WHITE);
    assert_eq!(t.link, t.accent);
    assert_eq!(t.card_background, Rgba::new(0x16, 0x19, 0x1d, 0.975));
    assert_eq!(t.panel_background, Rgba::new(0x14, 0x17, 0x1b, 0.93));
    assert_eq!(t.radius_card, 16);
    assert_eq!(t.radius_panel, 20);
    assert!(t.radius_pill);
    assert!((t.radius_chip_ratio - 0.32).abs() < 1e-12);
    assert_eq!(t.motion_in, 225);
    assert!((t.blur_intensity - 0.92).abs() < 1e-12);
    let lt = ThemeTokens::from_theme(&missing, false);
    assert_eq!(lt.text_primary, Rgba::new(0x16, 0x18, 0x1c, 1.0));
    assert!((lt.blur_intensity - 1.12).abs() < 1e-12);

    let unknown = Theme::from_json_str(
        "unknown_fields.json",
        &fixture_text("boundary/themes/unknown_fields.json"),
    )
    .unwrap();
    assert!(unknown.loaded());
    // Raw value keeps the @reference; lookup resolves it.
    assert_eq!(unknown.values()["card.background"], "@accent");
    assert_eq!(
        unknown.lookup("card.background").and_then(Value::as_str),
        Some("#abc")
    );
    assert_eq!(
        unknown.color("accent", Rgba::BLACK),
        Rgba::new(0xaa, 0xbb, 0xcc, 1.0)
    );
    let on = unknown.color("accent.on", Rgba::BLACK);
    assert_eq!((on.r, on.g, on.b), (0x11, 0x22, 0x33));
    assert!((on.a - 0x44 as f64 / 255.0).abs() < 1e-12);
    assert_eq!(
        unknown.color("panel.background", Rgba::BLACK),
        Rgba::new(255, 0, 0, 0.5)
    );
    assert_eq!(
        unknown.color("card.background", Rgba::BLACK),
        Rgba::new(0xaa, 0xbb, 0xcc, 1.0)
    );
    // Non-colour strings fall back instead of panicking.
    assert_eq!(unknown.color("displayName", Rgba::WHITE), Rgba::WHITE);
    assert_eq!(unknown.num("radius.card", 0.0), 16.0);
    assert!((unknown.num("radius.chipRatio", 0.0) - 0.5).abs() < 1e-12);
    assert!(unknown.flag("radius.pill", false));
    assert_eq!(unknown.str("font.family", ""), "合成字体 SC");
    assert_eq!(unknown.str("displayName", ""), "合成主题 ✨");
    assert!((unknown.num("unknown.number", 0.0) - 1.5).abs() < 1e-12);
    assert_eq!(unknown.values()["future.theme.key"]["nested"], true);
    let ut = ThemeTokens::from_theme(&unknown, true);
    assert_eq!(ut.accent, Rgba::new(0xaa, 0xbb, 0xcc, 1.0));
    assert_eq!(ut.accent_on, Rgba::new(0x11, 0x22, 0x33, 0x44 as f64 / 255.0));
    assert_eq!(ut.panel_background, Rgba::new(255, 0, 0, 0.5));
    assert_eq!(ut.card_background, Rgba::new(0xaa, 0xbb, 0xcc, 1.0));
    assert_eq!(ut.radius_card, 16);
    assert!((ut.radius_chip_ratio - 0.5).abs() < 1e-12);
    assert!(ut.radius_pill);
    assert_eq!(ut.motion_in, 200);
    assert!(ut.glass_enabled); // missing glass.enabled defaults to true
}

#[test]
fn theme_ref_depth_limit_cycle_and_list_members() {
    let mut obj = serde_json::Map::new();
    for i in 0..8 {
        obj.insert(format!("c{i}"), Value::String(format!("@c{}", i + 1)));
    }
    obj.insert("c8".into(), Value::String("#010203".into()));
    for i in 0..9 {
        obj.insert(format!("d{i}"), Value::String(format!("@d{}", i + 1)));
    }
    obj.insert("d9".into(), Value::String("#010203".into()));
    obj.insert("x".into(), Value::String("@y".into()));
    obj.insert("y".into(), Value::String("@x".into()));
    obj.insert("literal".into(), Value::String("@".into()));
    obj.insert("flat".into(), Value::String("nested-value".into()));
    obj.insert("nested".into(), serde_json::json!({"key": "nested"}));
    obj.insert(
        "items".into(),
        serde_json::json!([
            {"color": "@c8", "missing": "@nope", "num": 1, "flag": true, "bad": {"a": 1}},
            "@c8",
            7,
            false,
            null
        ]),
    );
    let json = serde_json::to_string(&Value::Object(obj)).unwrap();
    let theme = Theme::from_json_str("refs.json", &json).unwrap();
    // 8 hops resolve, 9 hops stop at MAX_REF_DEPTH.
    assert_eq!(MAX_REF_DEPTH, 8);
    assert_eq!(theme.lookup("c0").and_then(Value::as_str), Some("#010203"));
    assert!(theme.lookup("d0").is_none());
    assert!(theme.lookup("x").is_none());
    assert_eq!(theme.color("x", Rgba::BLACK), Rgba::BLACK);
    assert_eq!(theme.str("d0", "fallback"), "fallback");
    assert_eq!(theme.lookup("literal").and_then(Value::as_str), Some("@"));
    // Nested dotted lookup and flat-key precedence.
    assert_eq!(
        theme.lookup("nested.key").and_then(Value::as_str),
        Some("nested")
    );
    let flat = Theme::from_json_str("flat.json", r#"{"a.b":"flat","a":{"b":"nested"}}"#).unwrap();
    assert_eq!(flat.lookup("a.b").and_then(Value::as_str), Some("flat"));
    // List members: object member @refs resolve, primitive entries are kept
    // as-is (legacy behaviour), object members keep primitives only.
    let list = theme.list("items");
    assert_eq!(list.len(), 4);
    assert_eq!(list[0]["color"], "#010203");
    assert!(list[0].get("missing").is_none());
    assert_eq!(list[0]["num"], 1);
    assert_eq!(list[0]["flag"], true);
    assert!(list[0].get("bad").is_none());
    assert_eq!(list[1], "@c8");
    assert_eq!(list[2], 7);
    assert_eq!(list[3], false);
}

#[test]
fn theme_error_offsets_and_load_fallback() {
    let invalid = "{\n  \"accent\": \"#fff\",\n  \"radius.card\": ,\n}\n";
    let err = Theme::from_json_str("bad.json", invalid).unwrap_err();
    assert_eq!(err.kind, ThemeLoadErrorKind::InvalidJson);
    assert_eq!(err.path, PathBuf::from("bad.json"));
    assert_eq!(err.line, 3);
    assert_eq!(err.column, 18);
    let line_start: usize = invalid.lines().take(2).map(|l| l.len() + 1).sum();
    assert_eq!(err.offset, line_start + 17);
    assert_eq!(invalid.as_bytes()[err.offset], b',');
    assert!(
        err.message.contains("bad.json is not valid JSON at offset"),
        "{}",
        err.message
    );
    assert!(err.to_string().contains("offset"));
    let not_object = Theme::from_json_str("arr.json", "[1,2,3]").unwrap_err();
    assert_eq!(not_object.kind, ThemeLoadErrorKind::NotObject);
    assert_eq!(
        (not_object.offset, not_object.line, not_object.column),
        (0, 0, 0)
    );
    assert!(not_object.message.contains("must contain a JSON object"));
    // Multi-byte text: offset is a byte offset, line/column match serde_json.
    let utf8 = "{\n  \"合成\": }\n}";
    let err = Theme::from_json_str("utf8.json", utf8).unwrap_err();
    assert_eq!(err.kind, ThemeLoadErrorKind::InvalidJson);
    assert_eq!(err.line, 2);
    assert_eq!(utf8.as_bytes()[err.offset], b'}');
    assert_eq!(err.offset, 2 + err.column - 1);

    // Search fallback: a corrupt candidate is skipped and reported, the next
    // candidate (second directory) loads.
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("fallback.json"), invalid).unwrap();
    fs::write(
        second.join("fallback.json"),
        r##"{"accent":"#00ff00","radius.card":7}"##,
    )
    .unwrap();
    let paths = ThemePaths::new(dir.path().join("config"), vec![first.clone(), second.clone()]);
    let theme = Theme::load("fallback", &paths);
    assert!(theme.loaded());
    assert_eq!(theme.name(), "fallback");
    assert_eq!(theme.path().unwrap(), second.join("fallback.json"));
    assert_eq!(theme.errors().len(), 1);
    assert_eq!(theme.errors()[0].kind, ThemeLoadErrorKind::InvalidJson);
    assert_eq!(theme.errors()[0].path, first.join("fallback.json"));
    assert_eq!(theme.errors()[0].offset, line_start + 17);
    assert_eq!(
        theme.color("accent", Rgba::BLACK),
        Rgba::new(0, 255, 0, 1.0)
    );
    assert_eq!(ThemeTokens::from_theme(&theme, true).radius_card, 7);
    // Earlier directory wins when its candidate is valid.
    fs::write(first.join("fallback.json"), r##"{"accent":"#0000ff"}"##).unwrap();
    let theme = Theme::load("fallback", &paths);
    assert!(theme.loaded());
    assert_eq!(theme.path().unwrap(), first.join("fallback.json"));
    assert!(theme.errors().is_empty());
    assert_eq!(
        theme.color("accent", Rgba::BLACK),
        Rgba::new(0, 0, 255, 1.0)
    );
    // No candidate at all: built-in defaults apply, loaded() is false.
    let missing = Theme::load("does-not-exist", &paths);
    assert!(!missing.loaded());
    assert!(missing.errors().is_empty());
    assert!(missing.values().is_empty());
    let mt = ThemeTokens::from_theme(&missing, true);
    assert_eq!(mt.accent, DEFAULT_ACCENT_RGBA);
    assert_eq!(mt.radius_card, 16);
    // Empty request: config_dir/theme.json is the legacy fallback.
    let config_dir = dir.path().join("config");
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(config_dir.join("theme.json"), r##"{"accent":"#123456"}"##).unwrap();
    let legacy = Theme::load("", &paths);
    assert!(legacy.loaded());
    assert_eq!(legacy.name(), "theme");
    assert_eq!(legacy.path().unwrap(), config_dir.join("theme.json"));
    assert_eq!(
        legacy.color("accent", Rgba::BLACK),
        Rgba::new(0x12, 0x34, 0x56, 1.0)
    );
}

// ---- Font API golden (FontConfig::reload / family_list / font) -----------

#[test]
fn font_reload_and_family_resolution_api() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "fonts.json", "real/fonts.json");
    let mut cfg = FontConfig::new(&path);
    assert_eq!(cfg.error(), None);
    assert_eq!(cfg.revision(), 1);
    assert_eq!(cfg.panel().title_size, 20);
    assert_eq!(cfg.popup().body_size, 14);

    // reload() picks up an on-disk replacement and bumps the revision.
    fs::write(&path, fixture_bytes("boundary/fonts/unknown_fields.json")).unwrap();
    cfg.reload();
    assert_eq!(cfg.revision(), 2);
    assert_eq!(cfg.error(), None);
    assert!(!cfg.panel().shared);
    assert_eq!(cfg.panel().title_size, 22);
    assert_eq!(cfg.panel().title_main, "等距更纱黑体 SC");
    assert_eq!(cfg.panel().body_main, "正文字体");
    assert_eq!(cfg.panel().title_fallbacks, vec!["后备字体 A", "后备字体 B"]);
    assert_eq!(cfg.panel().body_fallbacks, Vec::<String>::new());
    assert!(cfg.popup().shared);
    assert_eq!(cfg.popup().body_main, "Popup 字体 ✨");
    assert_eq!(cfg.popup().title_weight, 500);

    // Unshared region: title and body resolve their own family lists.
    let installed: Vec<String> = [
        "等距更纱黑体 SC",
        "后备字体 A",
        "后备字体 B",
        "正文字体",
        "系统字体",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(
        cfg.family_list("panel", "title", &installed, "系统字体"),
        vec![
            "等距更纱黑体 SC",
            "后备字体 A",
            "后备字体 B",
            "系统字体"
        ]
    );
    assert_eq!(
        cfg.family_list("panel", "body", &installed, "系统字体"),
        vec!["正文字体", "系统字体"]
    );
    let title = cfg.font("panel", "title", 0, &installed, "系统字体");
    assert_eq!(title.pixel_size, 22);
    assert_eq!(title.weight, 700);
    assert!((title.letter_spacing - 1.1).abs() < 1e-9);
    assert_eq!(
        title.families,
        vec![
            "等距更纱黑体 SC",
            "后备字体 A",
            "后备字体 B",
            "系统字体"
        ]
    );
    let tiny = cfg.font("panel", "title", -100, &installed, "系统字体");
    assert_eq!(tiny.pixel_size, 1);
    assert!((tiny.letter_spacing - 0.05).abs() < 1e-9);
    // Unknown role resolves as body; unknown region falls back to panel.
    let body = cfg.font("panel", "unknown-role", 0, &installed, "系统字体");
    assert_eq!(body.pixel_size, 14);
    assert_eq!(body.weight, 400);
    assert!(body.letter_spacing.abs() < 1e-12);
    assert_eq!(body.families, vec!["正文字体", "系统字体"]);
    assert_eq!(cfg.region("nope"), None);
    assert_eq!(
        cfg.font("nope", "title", 0, &installed, "系统字体").families,
        title.families
    );
    // Shared region: body uses the title family list.
    let shared_installed = vec![
        "Popup 字体 ✨".to_string(),
        "Fallback 一".to_string(),
        "系统字体".to_string(),
    ];
    assert_eq!(
        cfg.family_list("popup", "body", &shared_installed, "系统字体"),
        vec!["Popup 字体 ✨", "Fallback 一", "系统字体"]
    );
    // Missing (not installed) families are skipped.
    let only_system = vec!["系统字体".to_string()];
    assert_eq!(
        cfg.family_list("panel", "title", &only_system, "系统字体"),
        vec!["系统字体"]
    );

    // reload() with invalid values resets to defaults and reports the error.
    fs::write(&path, fixture_bytes("boundary/fonts/invalid_values.json")).unwrap();
    cfg.reload();
    assert_eq!(cfg.revision(), 3);
    assert!(cfg.error().unwrap().contains("invalid"));
    assert!(cfg.panel().shared);
    assert_eq!(cfg.panel().title_size, 20);
    assert_eq!(cfg.panel().title_main, "");
    // reload() with a missing file -> defaults + not-found error.
    fs::remove_file(&path).unwrap();
    cfg.reload();
    assert_eq!(cfg.revision(), 4);
    assert!(cfg.error().unwrap().contains("not found"));
    assert_eq!(cfg.panel().title_size, 20);
    // Restoring the real sample clears the error and restores values.
    fs::write(&path, fixture_bytes("real/fonts.json")).unwrap();
    cfg.reload();
    assert_eq!(cfg.revision(), 5);
    assert_eq!(cfg.error(), None);
    assert_eq!(cfg.panel().title_size, 20);
    assert_eq!(cfg.panel().title_weight, 900);
    assert_eq!(cfg.popup().title_size, 18);

    // Fresh FontConfig on missing/corrupt files reports an error and defaults.
    let missing = FontConfig::new(dir.path().join("nope.json"));
    assert!(missing.error().unwrap().contains("not found"));
    assert_eq!(missing.panel().title_size, 20);
    assert_eq!(missing.revision(), 1);
    let bad_path = dir.path().join("bad.json");
    fs::write(&bad_path, "{not json").unwrap();
    let bad = FontConfig::new(&bad_path);
    assert!(bad.error().unwrap().contains("not valid JSON"));
    assert_eq!(bad.panel().title_size, 20);
    assert_eq!(bad.popup().title_size, 20);
}

// ---- History (history.json) ---------------------------------------------

#[test]
fn history_real_sample_golden_roundtrip_is_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "history.json", "real/history.json");
    let original = fixture_bytes("real/history.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 64);
    assert!(model.max_loaded_portal_id() == 0);
    // Newest first by arrival; every persisted field decoded.
    let entries = model.entries();
    for pair in entries.windows(2) {
        assert!(pair[0].received >= pair[1].received);
    }
    assert_eq!(entries[0].received, parse_iso_datetime("2026-12-31T18:32:06Z"));
    assert!(entries.iter().all(|e| e.app_name.starts_with("合成应用 ")));
    assert!(entries.iter().all(|e| e.summary.starts_with("合成通知标题 ")));
    let escaped = entries.iter().find(|e| e.body.contains("反斜杠")).unwrap();
    assert!(escaped.body.contains('"'));
    assert!(escaped.body.contains('\\'));
    assert!(escaped.body.contains('\t'));
    assert!(escaped.body.contains('\n'));
    assert!(escaped.body.contains('🚀'));
    assert!(entries.iter().any(|e| e.body.is_empty()));
    assert!(entries.iter().any(|e| e.repeat_count > 1));
    assert!(entries.iter().any(|e| !e.desktop_entry.is_empty()));
    // Legacy load sorts by arrival (newest first) and save writes compact JSON
    // with sorted keys and repeats only when > 1. The sanitized real sample
    // keeps the original file order, which has one out-of-order pair, so the
    // canonical write-back is the stable newest-first form in
    // `real/history.canonical.json`.
    let canonical = fixture_bytes("real/history.canonical.json");
    assert_ne!(original, canonical, "sample should exercise out-of-order input");
    model.save().unwrap();
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&saved),
        String::from_utf8_lossy(&canonical),
        "history.json round-trip did not match canonical bytes"
    );
    // A second load+save is byte-stable.
    let mut again = HistoryModel::new(path.clone(), 200);
    again.save().unwrap();
    assert_eq!(fs::read(&path).unwrap(), canonical);
    let reloaded = HistoryModel::new(path, 200);
    assert_eq!(reloaded.entries().len(), 64);
    assert_eq!(reloaded.entries(), model.entries());
}

#[test]
fn history_boundary_empty_and_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "empty.json", "boundary/history/empty.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 0);
    assert!(!aside_corrupt(&path).exists());
    model.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");

    // A zero-byte file is treated as empty, not as corruption.
    let path = temp_copy(&dir, "empty_file.json", "boundary/history/empty_file.json");
    let model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 0);
    assert!(!aside_corrupt(&path).exists());

    // Corrupt JSON is copied aside as .corrupt and yields an empty model.
    let path = temp_copy(&dir, "corrupt.json", "boundary/history/corrupt.json");
    let bad = fixture_bytes("boundary/history/corrupt.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 0);
    let aside = aside_corrupt(&path);
    assert!(aside.exists());
    assert_eq!(fs::read(&aside).unwrap(), bad);
    model.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert_eq!(fs::read(&aside).unwrap(), bad);

    // A valid JSON document that is not an array is also set aside.
    let path = temp_copy(&dir, "not_array.json", "boundary/history/not_array.json");
    let bad = fixture_bytes("boundary/history/not_array.json");
    let model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 0);
    assert_eq!(fs::read(aside_corrupt(&path)).unwrap(), bad);
}

#[test]
fn history_boundary_duplicate_app_repeats_and_folding() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "history.json", "boundary/history/duplicate_app.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    let entries = model.entries();
    // The two byte-identical rows are folded into one with summed repeats.
    assert_eq!(entries.len(), 3);
    let dup = entries.iter().find(|e| e.summary == "重复标题").unwrap();
    assert_eq!(dup.repeat_count, 2);
    assert_eq!(dup.id, 2); // newest occurrence keeps its position/id
    let other = entries.iter().find(|e| e.summary == "不同标题").unwrap();
    assert_eq!(other.repeat_count, 1);
    let merged = entries.iter().find(|e| e.summary == "合并标题").unwrap();
    assert_eq!(merged.repeat_count, 6);
    assert_eq!(merged.urgency, 2);
    // desktopEntry wins over app_name when present; otherwise app_name is used.
    assert_eq!(merged.group_key(), "合成应用 B");
    assert_eq!(dup.group_key(), "org.example.a");
    assert_eq!(model.max_loaded_id(), 4);
    model.save().unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let arr = saved.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    let mut keys: Vec<&str> = arr[0].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["app", "at", "body", "desktopEntry", "icon", "id", "repeats", "summary", "urgency"]
    );
    assert_eq!(arr[0]["repeats"], 6);
    // repeats == 1 is omitted on write.
    assert!(arr[1].get("repeats").is_none());
    assert_eq!(arr[2]["repeats"], 2);
    let reloaded = HistoryModel::new(path, 200);
    assert_eq!(reloaded.entries().len(), 3);
    assert_eq!(
        reloaded.entries().iter().find(|e| e.summary == "重复标题").unwrap().repeat_count,
        2
    );
}

#[test]
fn history_boundary_portal_big_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "history.json", "boundary/history/portal_big_id.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    assert_eq!(model.entries().len(), 4);
    assert_eq!(model.max_loaded_portal_id(), 4294967295);
    assert_eq!(model.max_loaded_id(), 42);
    let mut ids: Vec<u32> = model.entries().iter().map(|e| e.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![42, 2147483648, 2147483649, 4294967295]);
    model.save().unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let ids: Vec<u64> = saved
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_u64().unwrap())
        .collect();
    assert!(ids.contains(&4294967295));
    assert!(ids.contains(&2147483648));
    let reloaded = HistoryModel::new(path, 200);
    assert_eq!(reloaded.max_loaded_portal_id(), 4294967295);
    assert_eq!(reloaded.max_loaded_id(), 42);
}

#[test]
fn history_boundary_unknown_and_missing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "history.json", "boundary/history/unknown_keys.json");
    let mut model = HistoryModel::new(path.clone(), 200);
    let entries = model.entries();
    assert_eq!(entries.len(), 2);
    let full = entries.iter().find(|e| e.id == 7).unwrap();
    assert_eq!(full.app_name, "合成应用 U");
    assert_eq!(full.summary, "未知键标题");
    assert_eq!(full.body, "未知键");
    assert_eq!(full.urgency, 1);
    assert_eq!(full.desktop_entry, "");
    assert_eq!(full.app_icon, "");
    assert_eq!(full.received, parse_iso_datetime("2026-01-01T10:00:00Z"));
    let sparse = entries.iter().find(|e| e.app_name == "仅有两个字段").unwrap();
    assert_eq!(sparse.id, 0);
    assert_eq!(sparse.summary, "缺失字段");
    assert_eq!(sparse.body, "");
    assert_eq!(sparse.urgency, 1);
    assert_eq!(sparse.received, None);
    assert_eq!(sparse.repeat_count, 1);
    model.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    for dropped in ["futureField", "image-data", "category", "timeout"] {
        assert!(!text.contains(dropped), "unknown key {dropped} survived: {text}");
    }
    let saved: Value = serde_json::from_str(&text).unwrap();
    let arr = saved.as_array().unwrap();
    let sparse = arr.iter().find(|v| v["app"] == "仅有两个字段").unwrap();
    assert_eq!(sparse["at"], "");
    assert_eq!(sparse["urgency"], 1);
    assert!(sparse.get("repeats").is_none());
    let mut keys: Vec<&str> = arr[0].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["app", "at", "body", "desktopEntry", "icon", "id", "summary", "urgency"]);
}

// ---- Snoozed notifications (snoozed.json) -------------------------------

#[test]
fn snooze_real_sample_is_empty_list() {
    let store = SnoozeStore::new(fixture("real/snoozed.json"));
    assert_eq!(store.count(), 0);
    assert!(store.is_empty());
    assert_eq!(fixture_text("real/snoozed.json").trim(), "[]");
}

#[test]
fn snooze_boundary_missing_fields_take_legacy_defaults() {
    let store = SnoozeStore::new(fixture("boundary/snoozed/missing_defaults.json"));
    assert_eq!(store.count(), 2);
    let first = &store.items()[0];
    assert_eq!(first.notification.id, 0);
    assert_eq!(first.notification.app_name, "合成应用 S");
    assert_eq!(first.notification.summary, "缺省字段");
    assert_eq!(first.notification.body, "缺省正文");
    assert_eq!(first.notification.urgency, 0); // missing urgency defaults to 0 in legacy load
    assert_eq!(first.notification.timeout_ms, -1);
    assert!(first.notification.actions.is_empty());
    assert_eq!(first.notification.desktop_entry, "");
    assert_eq!(first.notification.category, "");
    assert_eq!(first.notification.stack_tag, "");
    assert_eq!(first.wake_at, parse_iso_datetime("2030-01-01T00:00:00Z").unwrap());
    let second = &store.items()[1];
    assert_eq!(second.notification.urgency, 2);
    assert_eq!(second.notification.timeout_ms, 5000);
    assert_eq!(second.notification.actions, vec!["default", "打开", "dismiss", "关闭"]);
    assert_eq!(second.notification.desktop_entry, "org.example.s");
    assert_eq!(second.notification.app_icon, "synthetic-s");
    assert_eq!(second.notification.category, "im");
    assert_eq!(second.notification.stack_tag, "tag-1");
    // Serialization matches QJsonDocument: sorted keys, compact, raw UTF-8.
    let text = serde_json::to_string(&second.to_json_value()).unwrap();
    assert_eq!(
        text,
        "{\"actions\":[\"default\",\"打开\",\"dismiss\",\"关闭\"],\"app\":\"合成应用 S\",\"body\":\"显式正文\",\"category\":\"im\",\"desktopEntry\":\"org.example.s\",\"icon\":\"synthetic-s\",\"stackTag\":\"tag-1\",\"summary\":\"显式字段\",\"timeout\":5000,\"urgency\":2,\"wakeAt\":\"2030-01-02T00:00:00Z\"}"
    );
}

#[test]
fn snooze_boundary_invalid_wake_at_entries_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "snoozed.json", "boundary/snoozed/invalid_wake_at.json");
    let store = SnoozeStore::new(path.clone());
    assert_eq!(store.count(), 1);
    assert_eq!(store.items()[0].notification.app_name, "有效条目");
    assert_eq!(store.items()[0].notification.summary, "保留");
    // A valid JSON array with bad entries is not corruption.
    assert!(!aside_corrupt(&path).exists());
}

#[test]
fn snooze_boundary_empty_and_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "empty.json", "boundary/snoozed/empty_file.json");
    let store = SnoozeStore::new(path.clone());
    assert_eq!(store.count(), 0);
    assert!(!aside_corrupt(&path).exists());
    store.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");

    let path = temp_copy(&dir, "corrupt.json", "boundary/snoozed/corrupt.json");
    let bad = fixture_bytes("boundary/snoozed/corrupt.json");
    let store = SnoozeStore::new(path.clone());
    assert_eq!(store.count(), 0);
    let aside = aside_corrupt(&path);
    assert!(aside.exists());
    assert_eq!(fs::read(&aside).unwrap(), bad);
    store.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    assert_eq!(fs::read(&aside).unwrap(), bad);
}

#[test]
fn snooze_boundary_due_and_future_wake() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_copy(&dir, "snoozed.json", "boundary/snoozed/due_and_future.json");
    let mut store = SnoozeStore::new(path.clone());
    assert_eq!(store.count(), 3);
    let now = parse_iso_datetime("2030-01-01T00:00:00Z").unwrap();
    assert_eq!(store.next_wake_at(), parse_iso_datetime("2020-01-01T00:00:00Z"));
    assert_eq!(store.next_delay_ms(now), Some(0));
    let due = store.wake_due(now);
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].summary, "已到期 1");
    assert_eq!(due[1].summary, "已到期 2");
    assert_eq!(store.count(), 1);
    assert_eq!(store.items()[0].notification.summary, "未到期");
    // Offset +08:00 is preserved from the file.
    assert_eq!(store.items()[0].wake_at.offset().local_minus_utc(), 0);
    assert_eq!(
        store.next_wake_at(),
        parse_iso_datetime("2099-01-01T00:00:00Z")
    );
    assert_eq!(store.next_delay_ms(now), Some(MAX_WAKE_DELAY_MS));
    // wake_due saved the reduced list before returning.
    let reloaded = SnoozeStore::new(path.clone());
    assert_eq!(reloaded.count(), 1);
    assert_eq!(reloaded.items()[0].notification.summary, "未到期");
    let rest = store.wake_all();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].summary, "未到期");
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
}

#[test]
fn snooze_boundary_offset_and_deterministic_snooze_at() {
    let store = SnoozeStore::new(fixture("boundary/snoozed/due_and_future.json"));
    let offset_item = store
        .items()
        .iter()
        .find(|i| i.notification.summary == "已到期 2")
        .unwrap();
    assert_eq!(offset_item.wake_at.offset().local_minus_utc(), 8 * 3600);
    assert_eq!(
        offset_item.wake_at,
        parse_iso_datetime("2021-01-01T00:00:00+08:00").unwrap()
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snoozed.json");
    let mut store = SnoozeStore::new(path.clone());
    let now = parse_iso_datetime("2030-01-01T00:00:00Z").unwrap();
    let n = notihub_core::snooze::SnoozedNotification {
        app_name: "合成应用 N".to_string(),
        summary: "稍后提醒".to_string(),
        ..Default::default()
    };
    let wake = store.snooze_at(n, 5, now);
    assert_eq!(wake, parse_iso_datetime("2030-01-01T00:05:00Z").unwrap());
    assert_eq!(store.count(), 1);
    assert!(store.wake_due(now + chrono::Duration::minutes(4)).is_empty());
    assert_eq!(store.count(), 1);
    let due = store.wake_due(now + chrono::Duration::minutes(5));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].summary, "稍后提醒");
    assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
}

// ---- Migration (byte-for-byte copy, no overwrite, bad file isolation) ---

fn copy_fixture_to(src: &Path, fixture_rel: &str) {
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    fs::copy(fixture(fixture_rel), src).unwrap();
}

#[test]
fn migration_specs_match_prd_mapping() {
    let layout = MigrationLayout::new("/s/config", "/s/data", "/t/config", "/t/data");
    let specs = layout.specs();
    assert_eq!(specs.len(), 6);
    let kinds: Vec<MigrationKind> = specs.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        vec![
            MigrationKind::Config,
            MigrationKind::Fonts,
            MigrationKind::UserConfigThemes,
            MigrationKind::UserDataThemes,
            MigrationKind::History,
            MigrationKind::Snooze,
        ]
    );
    assert_eq!(specs[0].source, PathBuf::from("/s/config/glassosdrc"));
    assert_eq!(specs[0].destination, PathBuf::from("/t/config/notihubrc"));
    assert_eq!(specs[1].source, PathBuf::from("/s/config/glassosd/fonts.json"));
    assert_eq!(specs[1].destination, PathBuf::from("/t/config/notihub/fonts.json"));
    assert_eq!(specs[2].source, PathBuf::from("/s/config/glassosd/themes"));
    assert_eq!(specs[2].destination, PathBuf::from("/t/config/notihub/themes"));
    assert!(specs[2].directory);
    assert_eq!(specs[3].source, PathBuf::from("/s/data/glassosd/themes"));
    assert_eq!(specs[3].destination, PathBuf::from("/t/data/notihub/themes"));
    assert!(specs[3].directory);
    assert_eq!(specs[4].source, PathBuf::from("/s/data/glassosd/history.json"));
    assert_eq!(specs[4].destination, PathBuf::from("/t/data/notihub/history.json"));
    assert_eq!(specs[5].source, PathBuf::from("/s/data/glassosd/snoozed.json"));
    assert_eq!(specs[5].destination, PathBuf::from("/t/data/notihub/snoozed.json"));
    assert_eq!(MigrationKind::Config.id(), "config");
    assert_eq!(MigrationKind::UserConfigThemes.id(), "config-themes");
}

#[test]
fn migration_copies_real_samples_byte_for_byte_and_keeps_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src_cfg = root.join("src/.config");
    let src_data = root.join("src/.local/share");
    let dst_cfg = root.join("dst/.config");
    let dst_data = root.join("dst/.local/share");
    let old_cfg = src_cfg.join("glassosd");
    let old_data = src_data.join("glassosd");

    // Real, sanitized legacy samples.
    let src_config = src_cfg.join("glassosdrc");
    copy_fixture_to(&src_config, "real/glassosdrc");
    fs::set_permissions(&src_config, fs::Permissions::from_mode(0o640)).unwrap();
    copy_fixture_to(&old_cfg.join("fonts.json"), "real/fonts.json");
    copy_fixture_to(&old_cfg.join("themes/override.json"), "boundary/themes/missing_fields.json");
    fs::write(old_cfg.join("themes/notes.txt"), "not a theme").unwrap();

    let real_themes = fixture("real/themes");
    let mut theme_names: Vec<String> = Vec::new();
    for entry in fs::read_dir(&real_themes).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        theme_names.push(name.clone());
        copy_fixture_to(&old_data.join("themes").join(&name), &format!("real/themes/{name}"));
    }
    theme_names.sort();
    assert_eq!(theme_names.len(), 11);
    // A .json file with corrupt content is still copied byte-for-byte.
    copy_fixture_to(
        &old_data.join("themes/bad.json"),
        "boundary/history/corrupt.json",
    );
    // Unrecognized entries in a themes directory are ignored, not copied.
    symlink(
        old_data.join("themes/nord.json"),
        old_data.join("themes/link.json"),
    )
    .unwrap();
    fs::create_dir_all(old_data.join("themes/subdir")).unwrap();
    copy_fixture_to(&old_data.join("history.json"), "real/history.json");
    copy_fixture_to(&old_data.join("snoozed.json"), "boundary/snoozed/due_and_future.json");

    let layout = MigrationLayout::new(&src_cfg, &src_data, &dst_cfg, &dst_data);
    let report = migrate(&layout);
    let summary = report.summary();
    // 1 config + 1 fonts + 1 config theme + 11 real themes + 1 bad.json +
    // 1 history + 1 snooze.
    assert_eq!(summary.migrated, 17, "report: {report:?}");
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.failed, 0, "report: {report:?}");
    assert_eq!(summary.ignored, 3, "report: {report:?}"); // notes.txt, link.json, subdir
    assert_eq!(summary.missing, 0);
    assert!(!report.had_failures());

    let mut pairs: Vec<(PathBuf, PathBuf)> = vec![
        (src_config.clone(), dst_cfg.join("notihubrc")),
        (old_cfg.join("fonts.json"), dst_cfg.join("notihub/fonts.json")),
        (
            old_cfg.join("themes/override.json"),
            dst_cfg.join("notihub/themes/override.json"),
        ),
        (old_data.join("history.json"), dst_data.join("notihub/history.json")),
        (old_data.join("snoozed.json"), dst_data.join("notihub/snoozed.json")),
        (old_data.join("themes/bad.json"), dst_data.join("notihub/themes/bad.json")),
    ];
    for name in &theme_names {
        pairs.push((
            old_data.join("themes").join(name),
            dst_data.join("notihub/themes").join(name),
        ));
    }
    for (src, dst) in &pairs {
        assert_eq!(
            fs::read(src).unwrap(),
            fs::read(dst).unwrap(),
            "copy differs: {} -> {}",
            src.display(),
            dst.display()
        );
        // Old files remain in place as backups.
        assert!(src.is_file(), "source removed: {}", src.display());
    }
    assert_eq!(
        fs::metadata(dst_cfg.join("notihubrc")).unwrap().permissions().mode() & 0o7777,
        0o640
    );
    // Ignored entries are not copied.
    assert!(!dst_cfg.join("notihub/themes/notes.txt").exists());
    assert!(!dst_data.join("notihub/themes/link.json").exists());
    assert!(!dst_data.join("notihub/themes/subdir").exists());
    // The real history fixture is still readable after migration.
    let migrated_history = HistoryModel::new(dst_data.join("notihub/history.json"), 200);
    assert_eq!(migrated_history.entries().len(), 64);

    // A second run is idempotent: every destination already exists.
    let again = migrate(&layout);
    let summary = again.summary();
    assert_eq!(summary.migrated, 0, "second report: {again:?}");
    assert_eq!(summary.skipped, 17);
    assert_eq!(summary.ignored, 3);
    assert_eq!(summary.failed, 0);
    assert_eq!(summary.missing, 0);
    for (src, dst) in &pairs {
        assert_eq!(fs::read(src).unwrap(), fs::read(dst).unwrap());
    }
}

#[test]
fn migration_bad_item_does_not_block_and_existing_target_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src_cfg = root.join("src/.config");
    let src_data = root.join("src/.local/share");
    let dst_cfg = root.join("dst/.config");
    let dst_data = root.join("dst/.local/share");

    copy_fixture_to(&src_cfg.join("glassosdrc"), "real/glassosdrc");
    // A directory where a file is expected makes the fonts item fail.
    fs::create_dir_all(src_cfg.join("glassosd/fonts.json")).unwrap();
    copy_fixture_to(&src_data.join("glassosd/history.json"), "real/history.json");
    // A corrupt snoozed.json is still copied byte-for-byte.
    copy_fixture_to(
        &src_data.join("glassosd/snoozed.json"),
        "boundary/snoozed/corrupt.json",
    );
    let bad_snooze = fixture_bytes("boundary/snoozed/corrupt.json");
    // Pre-existing targets must never be overwritten.
    fs::create_dir_all(dst_cfg.join("notihub")).unwrap();
    fs::create_dir_all(dst_data.join("notihub")).unwrap();
    fs::write(dst_cfg.join("notihubrc"), "existing-config\n").unwrap();
    fs::write(dst_data.join("notihub/history.json"), "existing-history\n").unwrap();

    let layout = MigrationLayout::new(&src_cfg, &src_data, &dst_cfg, &dst_data);
    let report = migrate(&layout);
    let summary = report.summary();
    assert_eq!(summary.migrated, 1, "report: {report:?}"); // snoozed only
    assert_eq!(summary.skipped, 2, "report: {report:?}"); // config + history
    assert_eq!(summary.failed, 1, "report: {report:?}"); // fonts is a directory
    assert_eq!(summary.missing, 2, "report: {report:?}"); // both themes dirs
    assert_eq!(summary.ignored, 0);
    assert!(report.had_failures());
    let fonts = report
        .items
        .iter()
        .find(|i| i.kind == MigrationKind::Fonts)
        .unwrap();
    assert!(matches!(fonts.status, MigrationStatus::Failed(_)), "{fonts:?}");
    let history = report
        .items
        .iter()
        .find(|i| i.kind == MigrationKind::History)
        .unwrap();
    assert_eq!(history.status, MigrationStatus::SkippedExisting);
    let snooze = report
        .items
        .iter()
        .find(|i| i.kind == MigrationKind::Snooze)
        .unwrap();
    assert_eq!(snooze.status, MigrationStatus::Migrated);
    // Existing files untouched; the corrupt source copied verbatim and kept.
    assert_eq!(fs::read_to_string(dst_cfg.join("notihubrc")).unwrap(), "existing-config\n");
    assert_eq!(
        fs::read_to_string(dst_data.join("notihub/history.json")).unwrap(),
        "existing-history\n"
    );
    assert_eq!(fs::read(dst_data.join("notihub/snoozed.json")).unwrap(), bad_snooze);
    assert_eq!(fs::read(src_data.join("glassosd/snoozed.json")).unwrap(), bad_snooze);
    assert!(src_cfg.join("glassosd/fonts.json").is_dir());
}
