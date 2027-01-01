//! Integration tests ported from the C++ oracle suites (tst_notifyconfig,
//! tst_rules, tst_appsettings, tst_appcatalog) plus config storage tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use notihub_core::apps::{
    parse_systemctl_units, scan_desktop_dirs, AppCatalog, AppEntry, AppSettings, CatalogLists,
};
use notihub_core::config::{parse_bool, parse_int, Config, ConfigError};
use notihub_core::i18n::Language;
use notihub_core::notifyconfig::{
    normalise_value, NotifyConfig, TestNotification, Value, RESTART_ARGS, TEST_NOTIFICATION_APP_NAME,
    TEST_NOTIFICATION_SUMMARY,
};
use notihub_core::rules::{CommandPlan, RuleNotification, Rules, rule_environment};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "notihub-cfg-test-{}-{}-{tag}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn notify_view(seed: Option<&str>) -> (TempDir, PathBuf, NotifyConfig) {
    let tmp = TempDir::new("notify");
    let user = tmp.path().join("config/notihubrc");
    let system = tmp.path().join("system/notihubrc");
    if let Some(content) = seed {
        write(&user, content);
    }
    let view = NotifyConfig::with_paths(&user, &system);
    (tmp, user, view)
}

fn int_of(view: &NotifyConfig, key: &str) -> i64 {
    view.get(key).and_then(Value::as_int).unwrap()
}

fn bool_of(view: &NotifyConfig, key: &str) -> bool {
    view.get(key).and_then(Value::as_bool).unwrap()
}

fn str_of(view: &NotifyConfig, key: &str) -> String {
    view.get(key).and_then(Value::as_str).unwrap().to_string()
}

fn app_settings(seed: Option<&str>) -> (TempDir, PathBuf, AppSettings) {
    let tmp = TempDir::new("apps");
    let user = tmp.path().join("config/notihubrc");
    let system = tmp.path().join("system/notihubrc");
    if let Some(content) = seed {
        write(&user, content);
    }
    let settings = AppSettings::with_paths(&user, &system);
    (tmp, user, settings)
}

fn rule_engine(ini: &str, focus: &str) -> Rules {
    let tmp = TempDir::new("rules");
    let user = tmp.path().join("notihubrc");
    let system = tmp.path().join("systemrc");
    write(&user, ini);
    let config = Config::with_paths(&user, &system);
    Rules::with_focus(&config, focus)
}

fn assert_rejected(view: &mut NotifyConfig, key: &str, value: Value) {
    assert!(!view.set_value(key, value), "{key} should be rejected");
    assert!(!view.error().is_empty());
}

fn note(app: &str, summary: &str) -> RuleNotification {
    RuleNotification {
        app_name: app.to_string(),
        summary: summary.to_string(),
        ..RuleNotification::default()
    }
}

fn app_by_id(catalog: &AppCatalog, id: &str) -> AppEntry {
    catalog.applications().iter().find(|a| a.id == id).unwrap().clone()
}

// ---------------------------------------------------------------- config

#[test]
fn config_ini_reads_overlay_preserves_comments_and_writes_atomically() {
    let tmp = TempDir::new("config");
    let user = tmp.path().join("config/notihubrc");
    let system = tmp.path().join("system/notihubrc");
    write(
        &user,
        "# top comment\n[Other]\nKeep=yes\n\n[Notifications]\n# limit comment\nEnabled=false\nLimit=4\n",
    );
    write(
        &system,
        "[Notifications]\nLimit=7\nTimeout=6000\nLanguage=zh_CN\n\n[SystemOnly]\nValue=from-system\n",
    );
    let mut config = Config::with_paths(&user, &system);
    assert_eq!(config.get("Notifications", "Enabled").as_deref(), Some("false"));
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("4"));
    assert_eq!(config.get("Notifications", "Timeout").as_deref(), Some("6000"));
    assert_eq!(config.get("Notifications", "Language").as_deref(), Some("zh_CN"));
    assert_eq!(config.get("SystemOnly", "Value").as_deref(), Some("from-system"));
    assert_eq!(config.get_user("Notifications", "Limit").as_deref(), Some("4"));
    assert_eq!(config.get_user("Notifications", "Timeout"), None);
    assert!(config.has_key("Notifications", "Timeout"));
    assert_eq!(config.get_bool("Notifications", "Enabled", true), false);
    assert_eq!(config.get_int("Notifications", "Timeout", 0), 6000);
    assert_eq!(config.get_int("Notifications", "Missing", 123), 123);
    assert_eq!(config.get_list("Focus work", "Allow"), Vec::<String>::new());
    let groups = config.groups();
    assert!(groups.contains(&"Other".to_string()));
    assert!(groups.contains(&"Notifications".to_string()));
    assert!(groups.contains(&"SystemOnly".to_string()));
    let keys = config.keys("Notifications");
    for key in ["Enabled", "Limit", "Timeout", "Language"] {
        assert!(keys.contains(&key.to_string()), "missing {key}");
    }
    assert_eq!(parse_bool("yes"), Some(true));
    assert_eq!(parse_bool("OFF"), Some(false));
    assert_eq!(parse_bool("maybe"), None);
    assert_eq!(parse_int(" 12 "), Some(12));
    assert_eq!(parse_int("1.5"), None);
    assert!(config.is_writable());

    config.write_key("Other", "Added", "1").unwrap();
    let raw = read(&user);
    assert!(raw.contains("# top comment"));
    assert!(raw.contains("# limit comment"));
    assert!(raw.contains("Keep=yes"));
    assert!(raw.contains("Added=1"));
    assert!(raw.contains("Limit=4"));
    assert!(!raw.contains("Timeout=6000"));
    assert!(!raw.contains("Value=from-system"));
    assert!(read(&system).contains("Timeout=6000"));
    assert_eq!(fs::read_dir(user.parent().unwrap()).unwrap().count(), 1);

    let reread = Config::with_paths(&user, &system);
    assert_eq!(reread.get("Other", "Added").as_deref(), Some("1"));

    config.delete_key("Other", "Added").unwrap();
    assert!(!read(&user).contains("Added=1"));
    assert!(read(&user).contains("Keep=yes"));
}

#[test]
fn config_decodes_quoted_escaped_and_unicode_values() {
    let tmp = TempDir::new("config-decode");
    let user = tmp.path().join("notihubrc");
    let system = tmp.path().join("systemrc");
    write(
        &user,
        r#"[Appearance]
# Keep this comment
Quoted="bottom-left"
Single='single-quoted'
DoubleBackslash=C:\\temp
UnicodeValue=主题·Ünïcode
EscapedUnicode=\u4e2d\u6587
Surrogate=\uD83D\uDE00
Hex=\x41\x42
Whitespace=\sleading\sand\strailing\s
Controls=line1\nline2\tend\r
Comma=a\,b
Semicolon=a\;b
QuoteInside="a\"b"
Unknown=foo\qbar\zend\
BackslashSpace=foo\ bar
LiteralBackslashUnicode=\\u4e2d
Empty=
[Notifications]
# duplicate order matters
Limit=4
Limit=9
"#,
    );
    let config = Config::with_paths(&user, &system);
    assert_eq!(config.get("Appearance", "Quoted").as_deref(), Some("bottom-left"));
    assert_eq!(config.get("Appearance", "Single").as_deref(), Some("'single-quoted'"));
    assert_eq!(config.get("Appearance", "DoubleBackslash").as_deref(), Some("C:\\temp"));
    assert_eq!(
        config.get("Appearance", "UnicodeValue").as_deref(),
        Some("主题·Ünïcode")
    );
    assert_eq!(config.get("Appearance", "EscapedUnicode").as_deref(), Some("中文"));
    assert_eq!(config.get("Appearance", "Surrogate").as_deref(), Some("😀"));
    assert_eq!(config.get("Appearance", "Hex").as_deref(), Some("AB"));
    assert_eq!(
        config.get("Appearance", "Whitespace").as_deref(),
        Some(" leading and trailing ")
    );
    assert_eq!(
        config.get("Appearance", "Controls").as_deref(),
        Some("line1\nline2\tend\r")
    );
    assert_eq!(config.get("Appearance", "Comma").as_deref(), Some("a,b"));
    assert_eq!(config.get("Appearance", "Semicolon").as_deref(), Some("a;b"));
    assert_eq!(config.get("Appearance", "QuoteInside").as_deref(), Some("a\"b"));
    assert_eq!(
        config.get("Appearance", "Unknown").as_deref(),
        Some("foo\\qbar\\zend\\")
    );
    assert_eq!(
        config.get("Appearance", "BackslashSpace").as_deref(),
        Some("foo\\ bar")
    );
    assert_eq!(
        config.get("Appearance", "LiteralBackslashUnicode").as_deref(),
        Some("\\u4e2d")
    );
    assert_eq!(config.get("Appearance", "Empty").as_deref(), Some(""));
    assert!(config.has_key("Appearance", "Empty"));
    // Duplicate keys: the last occurrence wins for reads, keys stay unique.
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("9"));
    assert_eq!(config.get_user("Notifications", "Limit").as_deref(), Some("9"));
    assert_eq!(config.keys("Notifications"), vec!["Limit"]);
    assert!(config.user_raw().contains("Limit=4"));
    assert!(config.user_raw().contains("Limit=9"));
}

#[test]
fn config_write_folds_duplicate_keys_and_roundtrips_escaped_values() {
    let tmp = TempDir::new("config-write-fold");
    let user = tmp.path().join("notihubrc");
    let system = tmp.path().join("systemrc");
    write(
        &user,
        "# top\n[Notifications]\n# before first\nLimit=4\nEnabled=true\nLimit=9\n# after second\nTimeout=5000\n[Other]\nKeep=yes\n",
    );
    let mut config = Config::with_paths(&user, &system);
    config.write_key("Notifications", "Limit", "10").unwrap();
    let raw = read(&user);
    let limit_lines: Vec<&str> = raw
        .lines()
        .filter(|line| line.trim_start().starts_with("Limit="))
        .collect();
    assert_eq!(limit_lines, vec!["Limit=10"], "raw:\n{raw}");
    assert!(!raw.contains("Limit=4"));
    assert!(!raw.contains("Limit=9"));
    for kept in [
        "# top",
        "# before first",
        "# after second",
        "Enabled=true",
        "Timeout=5000",
        "[Other]",
        "Keep=yes",
    ] {
        assert!(raw.contains(kept), "missing {kept:?} in:\n{raw}");
    }
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("10"));
    assert_eq!(config.get_user("Notifications", "Limit").as_deref(), Some("10"));

    let logical = [
        ("Quoted", "\"bottom-left\""),
        ("Backslash", "C:\\temp\\new"),
        ("Unicode", "中文 \\u4e2d"),
        ("Whitespace", " leading and trailing "),
        ("Controls", "line1\nline2\tend\r"),
        ("CommaSemicolon", "a,b;c\\,d"),
        ("Quote", "a\"b"),
        ("Empty", ""),
    ];
    for (key, value) in logical {
        config.write_key("Appearance", key, value).unwrap();
    }
    let raw = read(&user);
    assert!(raw.contains("Quoted=\\x22bottom-left\\x22"), "raw:\n{raw}");
    assert!(raw.contains("Backslash=C:\\\\temp\\\\new"), "raw:\n{raw}");
    assert!(raw.contains("Whitespace=\\sleading and trailing\\s"), "raw:\n{raw}");
    assert!(raw.contains("Controls=line1\\nline2\\tend\\r"), "raw:\n{raw}");
    assert!(raw.contains("Empty="), "raw:\n{raw}");
    assert!(!raw.contains("Controls=line1\n"), "raw contains a physical newline");
    assert_eq!(raw.matches("Limit=").count(), 1, "raw:\n{raw}");

    let reloaded = Config::with_paths(&user, &system);
    for (key, value) in logical {
        assert_eq!(reloaded.get("Appearance", key).as_deref(), Some(value), "key={key}");
    }
    assert!(reloaded.has_key("Appearance", "Empty"));
    assert_eq!(reloaded.get("Notifications", "Limit").as_deref(), Some("10"));
    assert!(reloaded.user_raw().contains("# before first"));
    assert!(reloaded.user_raw().contains("# after second"));
    assert!(reloaded.user_raw().contains("Keep=yes"));
}

#[test]
fn config_creates_missing_user_file_and_rejects_readonly() {
    let tmp = TempDir::new("config-missing");
    let user = tmp.path().join("newdir/notihubrc");
    let system = tmp.path().join("system/notihubrc");
    let mut config = Config::with_paths(&user, &system);
    assert!(!user.exists());
    config.write_key("Notifications", "Limit", "2").unwrap();
    assert!(user.exists());
    let raw = read(&user);
    assert!(raw.contains("[Notifications]"));
    assert!(raw.contains("Limit=2"));

    #[cfg(unix)]
    {
        fs::set_permissions(&user, fs::Permissions::from_mode(0o444)).unwrap();
        let mut ro = Config::with_paths(&user, &system);
        assert!(!ro.is_writable());
        let before = read(&user);
        assert!(ro.write_key("Notifications", "Limit", "8").is_err());
        assert_eq!(read(&user), before);
        fs::set_permissions(&user, fs::Permissions::from_mode(0o644)).unwrap();
        let mut rw = Config::with_paths(&user, &system);
        rw.write_key("Notifications", "Limit", "8").unwrap();
        assert!(read(&user).contains("Limit=8"));
    }
}

#[test]
fn config_load_error_keeps_previous_values_and_refuses_edits() {
    let tmp = TempDir::new("config-invalid");
    let user = tmp.path().join("config/notihubrc");
    let system = tmp.path().join("system/notihubrc");
    write(&user, "[Notifications]\nLimit=5\n");
    let mut config = Config::with_paths(&user, &system);
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("5"));
    assert!(config.user_load_error().is_none());

    fs::write(&user, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    config.reload();
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("5"));
    assert!(config.user_load_error().is_some());
    let before = fs::read(&user).unwrap();
    assert!(matches!(config.edit(), Err(ConfigError::Io { .. })));
    assert!(config.write_key("Notifications", "Limit", "9").is_err());
    assert_eq!(fs::read(&user).unwrap(), before);
    assert_eq!(config.get("Notifications", "Limit").as_deref(), Some("5"));

    let fresh = Config::with_paths(&user, &system);
    assert!(fresh.user_load_error().is_some());
    assert_eq!(fresh.get("Notifications", "Limit"), None);
}

#[test]
fn config_writability_checks_directory_and_permissions() {
    let tmp = TempDir::new("config-writable");
    let parent = tmp.path().join("config");
    let user = parent.join("notihubrc");
    let system = tmp.path().join("system/notihubrc");
    write(&user, "[Notifications]\nLimit=1\n");

    #[cfg(unix)]
    {
        // Root bypasses permission bits; the read-only cases below are only
        // meaningful for an unprivileged user.
        let root = unsafe { libc::geteuid() == 0 };
        fs::set_permissions(&user, fs::Permissions::from_mode(0o644)).unwrap();
        let mut config = Config::with_paths(&user, &system);
        assert!(config.is_writable());
        config.write_key("Notifications", "Limit", "2").unwrap();
        assert!(read(&user).contains("Limit=2"));
        if root {
            return;
        }

        fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
        let mut ro = Config::with_paths(&user, &system);
        assert!(!ro.is_writable());
        let before = read(&user);
        assert!(matches!(
            ro.write_key("Notifications", "Limit", "3"),
            Err(ConfigError::ReadOnly(_))
        ));
        assert_eq!(read(&user), before);

        let nested = parent.join("missing/notihubrc");
        let nested_config = Config::with_paths(&nested, &system);
        assert!(!nested_config.is_writable());
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

// ------------------------------------------------------------ notifyconfig

#[test]
fn missing_keys_use_man_page_defaults() {
    let (_tmp, _user, view) = notify_view(Some(
        "[Other]\nKeep=yes\n\n[Notifications]\nEnabled=false\nLimit=7\n",
    ));
    assert_eq!(view.values().len(), 24);
    assert_eq!(str_of(&view, "Language"), "system");
    assert_eq!(bool_of(&view, "Enabled"), false);
    assert_eq!(int_of(&view, "Limit"), 7);
    assert_eq!(int_of(&view, "HistoryLength"), 200);
    assert_eq!(int_of(&view, "Timeout"), 6000);
    assert_eq!(int_of(&view, "TimeoutLow"), 4000);
    assert_eq!(int_of(&view, "TimeoutCritical"), 0);
    assert_eq!(bool_of(&view, "HoverPause"), true);
    assert_eq!(bool_of(&view, "IndicateHidden"), true);
    assert_eq!(int_of(&view, "CoalesceThreshold"), 3);
    assert_eq!(int_of(&view, "CoalesceWindowMs"), 20000);
    assert_eq!(int_of(&view, "AutoCollapseOver"), 3);
    assert_eq!(int_of(&view, "IdleThresholdMs"), 120000);
    assert_eq!(bool_of(&view, "NewestFirst"), false);
    assert_eq!(int_of(&view, "SnoozeMinutes"), 10);
    assert_eq!(bool_of(&view, "QuietWhileBusy"), false);
    assert_eq!(bool_of(&view, "JobProgress"), true);
    assert_eq!(bool_of(&view, "AppProgress"), true);
    assert_eq!(str_of(&view, "LockscreenPrivacy"), "show");
    assert_eq!(bool_of(&view, "Portal"), true);
    assert_eq!(str_of(&view, "NotifyPosition"), "top-right");
    assert_eq!(int_of(&view, "NotifyMarginX"), 0);
    assert_eq!(int_of(&view, "NotifyMarginY"), 0);
    assert_eq!(int_of(&view, "NotifyWidth"), 380);
    assert!(!view.values().contains_key("DoNotDisturb"));
    assert!(view.error().is_empty());
}

#[test]
fn writing_one_key_keeps_other_groups_and_keys() {
    let (_tmp, user, mut view) = notify_view(Some(
        "[Other]\nKeep=yes\n\n[Notifications]\nEnabled=false\nLimit=4\nHoverPause=false\n",
    ));
    let before_rev = view.revision();
    assert!(view.set_value("Limit", Value::from(9)));
    assert!(view.error().is_empty());
    assert_eq!(int_of(&view, "Limit"), 9);
    assert!(view.revision() > before_rev);

    let raw = read(&user);
    assert!(raw.contains("Limit=9"));
    assert!(raw.contains("Enabled=false"));
    assert!(raw.contains("HoverPause=false"));
    assert!(raw.contains("[Other]"));
    assert!(raw.contains("Keep=yes"));
    assert!(!raw.contains("HistoryLength"));
    assert!(!raw.contains("Timeout="));
    assert!(!raw.contains("DoNotDisturb"));

    let reread = NotifyConfig::with_paths(&user, _tmp.path().join("system/notihubrc"));
    assert_eq!(int_of(&reread, "Limit"), 9);
    assert_eq!(bool_of(&reread, "Enabled"), false);
}

#[test]
fn writing_when_file_is_missing_creates_it() {
    let (_tmp, user, mut view) = notify_view(None);
    assert!(!user.exists());
    assert_eq!(int_of(&view, "Limit"), 4);
    assert!(view.set_value("Limit", Value::from(2)));
    assert!(view.error().is_empty());
    assert_eq!(int_of(&view, "Limit"), 2);
    let raw = read(&user);
    assert!(raw.contains("Limit=2"));
    assert!(raw.contains("[Notifications]"));
    assert!(!raw.contains("HistoryLength"));
}

#[test]
fn bool_and_enum_edits_persist() {
    let (_tmp, user, mut view) = notify_view(Some(
        "[Notifications]\nEnabled=true\nLockscreenPrivacy=show\n",
    ));
    assert!(view.set_value("Enabled", Value::from(false)));
    assert_eq!(bool_of(&view, "Enabled"), false);
    assert!(view.set_value("LockscreenPrivacy", Value::from("hide-content")));
    assert!(view.error().is_empty());
    assert_eq!(str_of(&view, "LockscreenPrivacy"), "hide-content");
    let raw = read(&user);
    assert!(raw.contains("Enabled=false"));
    assert!(raw.contains("LockscreenPrivacy=hide-content"));
    assert!(!raw.contains("Limit="));
}

#[test]
fn language_defaults_to_system_and_persists() {
    let (_tmp, user, mut view) = notify_view(None);
    assert_eq!(str_of(&view, "Language"), "system");
    let before_rev = view.revision();
    assert!(view.set_value("Language", Value::from("zh_CN")));
    assert!(view.error().is_empty());
    assert_eq!(str_of(&view, "Language"), "zh_CN");
    assert!(view.revision() > before_rev);
    assert!(read(&user).contains("Language=zh_CN"));

    assert!(!view.set_value("Language", Value::from("fr")));
    assert!(!view.error().is_empty());
    assert!(view.error().contains("system"));
    assert_eq!(str_of(&view, "Language"), "zh_CN");

    let reread = NotifyConfig::with_paths(&user, _tmp.path().join("system/notihubrc"));
    assert_eq!(str_of(&reread, "Language"), "zh_CN");
}

#[test]
fn reload_picks_up_external_edits() {
    let (_tmp, user, mut view) = notify_view(Some("[Notifications]\nLimit=4\n"));
    assert_eq!(int_of(&view, "Limit"), 4);
    write(&user, "[Notifications]\nLimit=11\nEnabled=false\n");
    view.reload();
    assert_eq!(int_of(&view, "Limit"), 11);
    assert_eq!(bool_of(&view, "Enabled"), false);
    assert_eq!(int_of(&view, "HistoryLength"), 200);
    assert!(view.error().is_empty());
}

#[test]
fn popup_position_and_margins_write_to_appearance_group() {
    let (_tmp, user, mut view) = notify_view(Some(
        "[Other]\nKeep=yes\n\n[Appearance]\nTheme=default\n\n[Notifications]\nLimit=4\n",
    ));
    let before_rev = view.revision();
    assert!(view.set_value("NotifyPosition", Value::from("bottom-left")));
    assert!(view.set_value("NotifyMarginX", Value::from(40)));
    assert!(view.set_value("NotifyMarginY", Value::from(2000)));
    assert!(view.error().is_empty());
    assert!(view.revision() > before_rev + 2);
    assert_eq!(str_of(&view, "NotifyPosition"), "bottom-left");
    assert_eq!(int_of(&view, "NotifyMarginX"), 40);
    assert_eq!(int_of(&view, "NotifyMarginY"), 2000);

    let raw = read(&user);
    assert!(raw.contains("[Appearance]"));
    assert!(raw.contains("Theme=default"));
    assert!(raw.contains("NotifyPosition=bottom-left"));
    assert!(raw.contains("NotifyMarginX=40"));
    assert!(raw.contains("NotifyMarginY=2000"));
    assert!(raw.contains("Limit=4"));
    assert!(raw.contains("Keep=yes"));
    let notifications = raw.find("[Notifications]").unwrap();
    let notifications_section = &raw[notifications..];
    assert!(!notifications_section.contains("NotifyPosition"));
    assert!(!notifications_section.contains("NotifyMargin"));

    let reread = NotifyConfig::with_paths(&user, _tmp.path().join("system/notihubrc"));
    assert_eq!(str_of(&reread, "NotifyPosition"), "bottom-left");
    assert_eq!(int_of(&reread, "NotifyMarginX"), 40);
    assert_eq!(int_of(&reread, "NotifyMarginY"), 2000);
    assert_eq!(int_of(&reread, "Limit"), 4);
}

#[test]
fn invalid_values_are_rejected_without_writing() {
    let (_tmp, user, mut view) = notify_view(Some(
        "[Notifications]\nEnabled=true\nLimit=4\nHistoryLength=200\nLockscreenPrivacy=show\n",
    ));
    let before = read(&user);
    let before_rev = view.revision();

    assert_rejected(&mut view, "Limit", Value::from(-1));
    assert_rejected(&mut view, "Limit", Value::from(1.5));
    assert_rejected(&mut view, "Limit", Value::from("5"));
    assert_rejected(&mut view, "Limit", Value::from(2147483648.0));
    assert_rejected(&mut view, "HistoryLength", Value::from(0));
    assert!(view.error().contains("at least 1"));
    assert_rejected(&mut view, "HistoryLength", Value::from(-3));
    assert_rejected(&mut view, "Enabled", Value::from("yes"));
    assert_rejected(&mut view, "LockscreenPrivacy", Value::from("bogus"));
    assert_rejected(&mut view, "NotifyPosition", Value::from("middle"));
    assert_rejected(&mut view, "NotifyMarginX", Value::from(2001));
    assert!(view.error().contains("at most"));
    assert_rejected(&mut view, "NotifyMarginY", Value::from(-1));
    assert_rejected(&mut view, "NotifyMarginX", Value::from("40"));
    assert_rejected(&mut view, "NotifyWidth", Value::from(239));
    assert!(view.error().contains("at least 240"));
    assert_rejected(&mut view, "NotifyWidth", Value::from(901));
    assert!(view.error().contains("at most 900"));
    assert_rejected(&mut view, "NotifyWidth", Value::from("400"));
    assert_rejected(&mut view, "DoesNotExist", Value::from(true));
    assert_rejected(&mut view, "DoNotDisturb", Value::from(true));

    assert_eq!(read(&user), before);
    assert_eq!(int_of(&view, "Limit"), 4);
    assert_eq!(int_of(&view, "HistoryLength"), 200);
    assert_eq!(bool_of(&view, "Enabled"), true);
    assert_eq!(str_of(&view, "LockscreenPrivacy"), "show");
    assert_eq!(str_of(&view, "NotifyPosition"), "top-right");
    assert_eq!(int_of(&view, "NotifyMarginX"), 0);
    assert_eq!(int_of(&view, "NotifyMarginY"), 0);
    assert_eq!(int_of(&view, "NotifyWidth"), 380);
    assert_eq!(view.revision(), before_rev);
}

#[test]
fn normalise_errors_are_exact_english_messages() {
    assert_eq!(
        normalise_value("DoNotDisturb", Value::from(true)).unwrap_err(),
        "Unknown setting: DoNotDisturb"
    );
    assert_eq!(
        normalise_value("Enabled", Value::from("yes")).unwrap_err(),
        "Enabled must be true or false"
    );
    assert_eq!(
        normalise_value("Limit", Value::from("5")).unwrap_err(),
        "Limit must be a whole number"
    );
    assert_eq!(
        normalise_value("Limit", Value::from(1.5)).unwrap_err(),
        "Limit must be a whole number"
    );
    assert_eq!(
        normalise_value("Limit", Value::from(2147483648_i64)).unwrap_err(),
        "Limit is too large"
    );
    assert_eq!(
        normalise_value("Limit", Value::from(-1)).unwrap_err(),
        "Limit must not be negative"
    );
    assert_eq!(
        normalise_value("HistoryLength", Value::from(0)).unwrap_err(),
        "HistoryLength must be at least 1"
    );
    assert_eq!(
        normalise_value("NotifyMarginX", Value::from(2001)).unwrap_err(),
        "NotifyMarginX must be at most 2000"
    );
    assert_eq!(
        normalise_value("NotifyMarginY", Value::from(-1)).unwrap_err(),
        "NotifyMarginY must not be negative"
    );
    assert_eq!(
        normalise_value("NotifyWidth", Value::from(239)).unwrap_err(),
        "NotifyWidth must be at least 240"
    );
    assert_eq!(
        normalise_value("NotifyWidth", Value::from(901)).unwrap_err(),
        "NotifyWidth must be at most 900"
    );
    assert_eq!(
        normalise_value("NotifyPosition", Value::from("middle")).unwrap_err(),
        "NotifyPosition must be one of top-left, top-centre, top-right, bottom-left, bottom-centre, bottom-right"
    );
    assert_eq!(
        normalise_value("LockscreenPrivacy", Value::from("bogus")).unwrap_err(),
        "LockscreenPrivacy must be one of show, hide-content, hide"
    );
    assert_eq!(
        normalise_value("NotifyWidth", Value::from(640)).unwrap(),
        Value::Int(640)
    );
}

#[test]
fn panel_width_writes_to_appearance_group_and_resets_to_default() {
    let (_tmp, user, mut view) = notify_view(Some(
        "[Other]\nKeep=yes\n\n[Appearance]\nTheme=default\nNotifyWidth=520\n\n[Notifications]\nLimit=4\n",
    ));
    assert_eq!(int_of(&view, "NotifyWidth"), 520);
    assert_eq!(view.default_value("NotifyWidth"), Some(Value::Int(380)));
    assert_eq!(view.default_value("DoesNotExist"), None);

    let before_rev = view.revision();
    assert!(view.set_value("NotifyWidth", Value::from(640)));
    assert!(view.error().is_empty());
    assert!(view.revision() > before_rev);
    assert_eq!(int_of(&view, "NotifyWidth"), 640);
    let raw = read(&user);
    assert!(raw.contains("NotifyWidth=640"));
    assert!(raw.contains("Theme=default"));
    assert!(raw.contains("Limit=4"));
    assert!(raw.contains("Keep=yes"));

    let default_width = view.default_value("NotifyWidth").unwrap();
    assert!(view.set_value("NotifyWidth", default_width));
    assert_eq!(int_of(&view, "NotifyWidth"), 380);
    assert!(read(&user).contains("NotifyWidth=380"));
    let reread = NotifyConfig::with_paths(&user, _tmp.path().join("system/notihubrc"));
    assert_eq!(int_of(&reread, "NotifyWidth"), 380);
}

#[test]
fn panel_width_is_clamped_on_read() {
    let (_t1, _u1, high) = notify_view(Some("[Appearance]\nNotifyWidth=1000\n"));
    assert_eq!(int_of(&high, "NotifyWidth"), 900);
    let (_t2, _u2, low) = notify_view(Some("[Appearance]\nNotifyWidth=20\n"));
    assert_eq!(int_of(&low, "NotifyWidth"), 240);
}

#[test]
fn read_only_file_fails_and_keeps_the_previous_value() {
    #[cfg(unix)]
    {
        let tmp = TempDir::new("notify-ro");
        let user = tmp.path().join("config/notihubrc");
        let system = tmp.path().join("system/notihubrc");
        write(&user, "[Notifications]\nLimit=4\n");
        fs::set_permissions(&user, fs::Permissions::from_mode(0o444)).unwrap();
        let mut view = NotifyConfig::with_paths(&user, &system);
        let before_rev = view.revision();
        assert!(!view.set_value("Limit", Value::from(8)));
        assert!(!view.error().is_empty());
        assert_eq!(int_of(&view, "Limit"), 4);
        assert_eq!(view.revision(), before_rev);
        assert!(read(&user).contains("Limit=4"));
        fs::set_permissions(&user, fs::Permissions::from_mode(0o644)).unwrap();
    }
}

#[test]
fn restart_and_test_notification_use_notihub_names() {
    assert_eq!(RESTART_ARGS, ["--user", "restart", "notihub.service"]);
    assert_eq!(notihub_core::notifyconfig::restart_command().0, "systemctl");
    assert_eq!(TEST_NOTIFICATION_APP_NAME, "notihub");
    let test = TestNotification::new();
    assert_eq!(test.app_name, "notihub");
    assert_eq!(test.app_icon, "dialog-information");
    let custom = TestNotification::with_text("标题", "正文");
    assert_eq!(custom.app_name, "notihub");
    assert_eq!(custom.summary, "标题");
    assert_eq!(custom.body, "正文");

    let zh = TestNotification::localized(Language::ZhCn);
    assert_eq!(zh.app_name, "notihub");
    assert_eq!(zh.summary, "测试通知");
    assert_eq!(zh.body, "这是一条来自通知设置的测试通知。");
    assert_eq!(TestNotification::localized(Language::En).summary, TEST_NOTIFICATION_SUMMARY);
    let (_tmp, _user, view) = notify_view(Some("[Notifications]\nLanguage=zh_CN\n"));
    assert_eq!(view.test_notification().summary, "测试通知");
}

// ------------------------------------------------------------------- rules

#[test]
fn rules_glob_not_regex() {
    let rules = rule_engine(
        "[Rule pen]\nappname=Battery Monitor\nsummary=Device Battery Low*\nset_stack_tag=pen-battery\n",
        "",
    );
    let mut hit = note("Battery Monitor", "Device Battery Low (6% Remaining)");
    rules.apply(&mut hit);
    assert_eq!(hit.stack_tag, "pen-battery");
    let mut other = note("Battery Monitor", "Warning: Device Battery Low");
    rules.apply(&mut other);
    assert!(other.stack_tag.is_empty());
}

#[test]
fn rule_app_group_without_appname_matches_literal_suffix() {
    let rules = rule_engine("[Rule app-Firefox*]\nset_stack_tag=app-rule\n", "");
    let mut literal = note("Firefox*", "");
    rules.apply(&mut literal);
    assert_eq!(literal.stack_tag, "app-rule");
    let mut glob = note("Firefoxes", "");
    rules.apply(&mut glob);
    assert!(glob.stack_tag.is_empty());

    let named = rule_engine("[Rule app-Firefox]\nset_stack_tag=firefox\n", "");
    let mut firefox = note("firefox", "");
    named.apply(&mut firefox);
    assert_eq!(firefox.stack_tag, "firefox");
    let mut other = note("Slack", "");
    named.apply(&mut other);
    assert!(other.stack_tag.is_empty());

    let non_app = rule_engine("[Rule Firefox]\nset_stack_tag=any-app\n", "");
    let mut any = note("Slack", "");
    non_app.apply(&mut any);
    assert_eq!(any.stack_tag, "any-app");
}

#[test]
fn rules_matching_is_case_insensitive() {
    let rules = rule_engine("[Rule x]\nappname=discord\nset_urgency=0\n", "");
    let mut n = note("Discord", "");
    rules.apply(&mut n);
    assert_eq!(n.urgency, 0);
}

#[test]
fn rules_all_matchers_must_match() {
    let rules = rule_engine(
        "[Rule x]\nappname=Thunderbird\nsummary=Meeting*\nset_stack_tag=cal\n",
        "",
    );
    let mut hit = note("Thunderbird", "Meeting at 3");
    rules.apply(&mut hit);
    assert_eq!(hit.stack_tag, "cal");
    let mut wrong_summary = note("Thunderbird", "New mail");
    rules.apply(&mut wrong_summary);
    assert!(wrong_summary.stack_tag.is_empty());
    let mut wrong_app = note("Evolution", "Meeting at 3");
    rules.apply(&mut wrong_app);
    assert!(wrong_app.stack_tag.is_empty());
}

#[test]
fn rules_match_urgency_is_exact() {
    let rules = rule_engine("[Rule x]\nmatch_urgency=2\nsound=dialog-error\n", "");
    let mut critical = note("App", "");
    critical.urgency = 2;
    rules.apply(&mut critical);
    assert_eq!(critical.sound, "dialog-error");
    let mut normal = note("App", "");
    rules.apply(&mut normal);
    assert!(normal.sound.is_empty());
}

#[test]
fn rules_unmatched_fields_are_wildcards() {
    let rules = rule_engine("[Rule all]\ntimeout=1000\n", "");
    let mut n = note("Anything", "");
    rules.apply(&mut n);
    assert_eq!(n.timeout_ms, 1000);
}

#[test]
fn rules_later_rules_refine_earlier() {
    let rules = rule_engine(
        "[Rule a-broad]\nappname=Slack\nset_urgency=0\ntimeout=2000\n[Rule b-narrow]\nappname=Slack\nsummary=*mentioned you*\nset_urgency=2\n",
        "",
    );
    let mut mention = note("Slack", "alex mentioned you in #dev");
    rules.apply(&mut mention);
    assert_eq!(mention.urgency, 2);
    assert_eq!(mention.timeout_ms, 2000);
    let mut ordinary = note("Slack", "new message");
    rules.apply(&mut ordinary);
    assert_eq!(ordinary.urgency, 0);
}

#[test]
fn rules_skip_display_can_be_turned_back_on() {
    let rules = rule_engine(
        "[Rule a-hide-all]\nskip_display=true\n[Rule b-except-signal]\nappname=Signal\nskip_display=false\n",
        "",
    );
    let mut signal = note("Signal", "");
    rules.apply(&mut signal);
    assert!(!signal.skip_display);
    let mut other = note("Steam", "");
    rules.apply(&mut other);
    assert!(other.skip_display);
}

#[test]
fn rules_absent_skip_display_leaves_it_alone() {
    let rules = rule_engine(
        "[Rule a-hide]\nappname=Steam\nskip_display=true\n[Rule b-tag]\nappname=Steam\nset_stack_tag=steam\n",
        "",
    );
    let mut n = note("Steam", "");
    rules.apply(&mut n);
    assert!(n.skip_display);
    assert_eq!(n.stack_tag, "steam");
}

#[test]
fn rules_repeat_window_and_other_actions() {
    let rules = rule_engine(
        "[Rule pen]\nappname=Battery Monitor\nrepeat_window=300\nhistory_ignore=true\nsnooze=15\nsound=none\nrun=/usr/bin/true\n",
        "",
    );
    let mut n = note("Battery Monitor", "");
    assert_eq!(n.repeat_window_sec, -1);
    rules.apply(&mut n);
    assert_eq!(n.repeat_window_sec, 300);
    assert!(n.history_ignore);
    assert_eq!(n.snooze_minutes, 15);
    assert_eq!(n.sound, "none");
    assert_eq!(n.run, "/usr/bin/true");
}

#[test]
fn rules_focus_scoped_rule_only_applies_in_that_mode() {
    let ini = "[Rule quiet-slack]\nappname=Slack\nfocus=work\nskip_display=true\n";
    let mut off = note("Slack", "");
    rule_engine(ini, "").apply(&mut off);
    assert!(!off.skip_display);
    let mut on = note("Slack", "");
    rule_engine(ini, "work").apply(&mut on);
    assert!(on.skip_display);
}

#[test]
fn rules_focus_allow_list_hides_everything_else() {
    let ini = "[Focus work]\nAllow=Signal,Thunderbird\n";
    let mut allowed = note("Signal", "");
    rule_engine(ini, "work").apply(&mut allowed);
    assert!(!allowed.skip_display);
    let mut blocked = note("Steam", "");
    rule_engine(ini, "work").apply(&mut blocked);
    assert!(blocked.skip_display);
    let mut mode_off = note("Steam", "");
    rule_engine(ini, "").apply(&mut mode_off);
    assert!(!mode_off.skip_display);
}

#[test]
fn rules_focus_allow_matches_desktop_entry_too() {
    let mut n = note("Signal Desktop", "");
    n.desktop_entry = "signal-desktop".to_string();
    rule_engine("[Focus work]\nAllow=signal-desktop\n", "work").apply(&mut n);
    assert!(!n.skip_display);
}

#[test]
fn rules_focus_block_list() {
    let ini = "[Focus focus]\nBlock=Steam\n";
    let mut blocked = note("Steam", "");
    rule_engine(ini, "focus").apply(&mut blocked);
    assert!(blocked.skip_display);
    let mut other = note("Signal", "");
    rule_engine(ini, "focus").apply(&mut other);
    assert!(!other.skip_display);
}

#[test]
fn rules_focus_outranks_hand_written_rules() {
    let mut n = note("Steam", "");
    rule_engine(
        "[Rule show-steam]\nappname=Steam\nskip_display=false\n[Focus focus]\nBlock=Steam\n",
        "focus",
    )
    .apply(&mut n);
    assert!(n.skip_display);
}

#[test]
fn rules_are_ordered_by_name_not_file_position() {
    let rules = rule_engine(
        "[Rule 30-c]\nappname=App\ntimeout=3000\n[Rule 60-f]\nappname=App\ntimeout=6000\n[Rule 10-a]\nappname=App\ntimeout=1000\n[Rule 40-d]\nappname=App\ntimeout=4000\n[Rule 20-b]\nappname=App\ntimeout=2000\n[Rule 50-e]\nappname=App\ntimeout=5000\n",
        "",
    );
    assert_eq!(rules.count(), 6);
    let mut n = note("App", "");
    rules.apply(&mut n);
    assert_eq!(n.timeout_ms, 6000);
}

#[test]
fn rules_loading_is_deterministic() {
    let ini = "[Rule zulu]\nappname=App\nset_urgency=0\n[Rule alpha]\nappname=App\nset_urgency=2\n[Rule mike]\nappname=App\ntimeout=5000\n";
    for _ in 0..5 {
        let mut n = note("App", "");
        rule_engine(ini, "").apply(&mut n);
        assert_eq!(n.urgency, 0);
        assert_eq!(n.timeout_ms, 5000);
    }
}

#[test]
fn rules_non_rule_groups_are_ignored() {
    let rules = rule_engine(
        "[Notifications]\nappname=Slack\n[Appearance]\nTheme=frosted\n",
        "",
    );
    assert_eq!(rules.count(), 0);
}

#[test]
fn rules_command_plan_uses_shlex_placeholders_and_only_seven_env_vars() {
    let mut n = RuleNotification {
        id: 42,
        app_name: "Discord".to_string(),
        summary: "Hi there".to_string(),
        body: "Body text".to_string(),
        category: "chat".to_string(),
        desktop_entry: "discord".to_string(),
        urgency: 2,
        ..RuleNotification::default()
    };
    let plan = CommandPlan::from_run(
        "/bin/echo 'hello world' %a %s %b %c %u %i %x",
        &n,
    )
    .unwrap();
    assert_eq!(plan.program, "/bin/echo");
    assert_eq!(
        plan.args,
        vec!["hello world", "Discord", "Hi there", "Body text", "chat", "2", "42", "%x"]
    );
    assert_eq!(plan.env.len(), 7);
    assert!(plan.env.contains(&("NOTIHUB_APP".to_string(), "Discord".to_string())));
    assert!(plan.env.contains(&("SUMMARY".to_string(), "Hi there".to_string())));
    assert!(plan.env.contains(&("BODY".to_string(), "Body text".to_string())));
    assert!(plan.env.contains(&("CATEGORY".to_string(), "chat".to_string())));
    assert!(plan.env.contains(&("URGENCY".to_string(), "2".to_string())));
    assert!(plan.env.contains(&("ID".to_string(), "42".to_string())));
    assert!(plan.env.contains(&("DESKTOP_ENTRY".to_string(), "discord".to_string())));
    let env = rule_environment(&n);
    assert!(env.iter().all(|(k, _)| !k.starts_with("GLASSOSD")));

    n.app_name = "$(echo pwned)".to_string();
    let plan = CommandPlan::from_run("echo %a", &n).unwrap();
    assert_eq!(plan.args, vec!["$(echo pwned)"]);
    assert!(CommandPlan::from_run("   ", &n).is_none());
    assert!(CommandPlan::from_run("echo 'unterminated", &n).is_none());
}

// -------------------------------------------------------------------- apps

#[test]
fn app_unconfigured_app_uses_global_defaults() {
    let (_tmp, _user, settings) = app_settings(None);
    assert_eq!(settings.value("Firefox", "Enabled"), Some(Value::Bool(true)));
    assert_eq!(settings.value("Firefox", "Ignored"), Some(Value::Bool(false)));
    assert_eq!(settings.value("Firefox", "AlwaysCollapsed"), Some(Value::Bool(false)));
    assert_eq!(settings.value("Firefox", "Timeout"), Some(Value::Int(6000)));
    assert_eq!(settings.value("Firefox", "TimeoutLow"), Some(Value::Int(4000)));
    assert_eq!(settings.value("Firefox", "TimeoutCritical"), Some(Value::Int(0)));
    assert_eq!(settings.value("Firefox", "SnoozeMinutes"), Some(Value::Int(10)));
    assert!(settings.error().is_empty());
    assert_eq!(settings.value("Firefox", "NotAKey"), None);
}

#[test]
fn app_mute_writes_rule_and_prunes_when_cleared() {
    let (_tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_app_value("Firefox", "Enabled", Value::from(false)));
    assert!(settings.error().is_empty());
    assert_eq!(settings.value("Firefox", "Enabled"), Some(Value::Bool(false)));
    assert!(settings.revision() >= 1);
    let raw = read(&user);
    assert!(raw.contains("[Rule app-Firefox]"));
    assert!(raw.contains("appname=Firefox"));
    assert!(raw.contains("skip_display=true"));

    assert!(settings.set_app_value("Firefox", "Enabled", Value::from(true)));
    assert_eq!(settings.value("Firefox", "Enabled"), Some(Value::Bool(true)));
    let raw = read(&user);
    assert!(!raw.contains("[Rule app-Firefox]"));
    assert!(!raw.contains("skip_display"));
}

#[test]
fn app_ignore_owns_mute_and_blocks_re_enable() {
    let (_tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_app_value("Slack", "Ignored", Value::from(true)));
    assert_eq!(settings.value("Slack", "Ignored"), Some(Value::Bool(true)));
    assert_eq!(settings.value("Slack", "Enabled"), Some(Value::Bool(false)));
    let raw = read(&user);
    assert!(raw.contains("history_ignore=true"));
    assert!(raw.contains("skip_display=true"));

    assert!(!settings.set_app_value("Slack", "Enabled", Value::from(true)));
    assert!(!settings.error().is_empty());
    assert_eq!(settings.value("Slack", "Enabled"), Some(Value::Bool(false)));

    assert!(settings.set_app_value("Slack", "Ignored", Value::from(false)));
    assert!(settings.error().is_empty());
    let raw = read(&user);
    assert!(!raw.contains("[Rule app-Slack]"));
    assert!(!raw.contains("history_ignore"));
}

#[test]
fn app_ignore_restores_previous_disabled_state_without_re_enabling() {
    let (_tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_app_value("Slack", "Enabled", Value::from(false)));
    assert!(settings.set_app_value("Slack", "Ignored", Value::from(true)));
    assert_eq!(settings.value("Slack", "Enabled"), Some(Value::Bool(false)));
    assert_eq!(settings.value("Slack", "Ignored"), Some(Value::Bool(true)));
    assert!(settings.set_app_value("Slack", "Ignored", Value::from(false)));
    assert_eq!(settings.value("Slack", "Ignored"), Some(Value::Bool(false)));
    assert_eq!(settings.value("Slack", "Enabled"), Some(Value::Bool(false)));
    assert_eq!(settings.value("Slack", "AlwaysCollapsed"), Some(Value::Bool(false)));
    let raw = read(&user);
    assert!(!raw.contains("history_ignore"));
    assert!(!raw.contains("previous_enabled"));
    assert!(raw.contains("skip_display=true"));
    assert!(settings.set_app_value("Slack", "Enabled", Value::from(true)));
    assert_eq!(settings.value("Slack", "Enabled"), Some(Value::Bool(true)));
    assert!(!read(&user).contains("[Rule app-Slack]"));
}

#[test]
fn app_numeric_keys_validate_and_write_urgency_groups() {
    let (_tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_app_value("Firefox", "Timeout", Value::from(1500)));
    assert!(settings.set_app_value("Firefox", "TimeoutLow", Value::from(2500)));
    assert!(settings.set_app_value("Firefox", "TimeoutCritical", Value::from(3500)));
    assert!(settings.set_app_value("Firefox", "SnoozeMinutes", Value::from(15)));
    assert!(settings.error().is_empty());
    assert_eq!(settings.value("Firefox", "Timeout"), Some(Value::Int(1500)));
    assert_eq!(settings.value("Firefox", "TimeoutLow"), Some(Value::Int(2500)));
    assert_eq!(settings.value("Firefox", "TimeoutCritical"), Some(Value::Int(3500)));
    assert_eq!(settings.value("Firefox", "SnoozeMinutes"), Some(Value::Int(15)));

    let raw = read(&user);
    assert!(raw.contains("[Rule app-Firefox]"));
    assert!(raw.contains("timeout=1500"));
    assert!(raw.contains("snooze=15"));
    assert!(raw.contains("[Rule app-Firefox low]"));
    assert!(raw.contains("match_urgency=0"));
    assert!(raw.contains("timeout=2500"));
    assert!(raw.contains("[Rule app-Firefox critical]"));
    assert!(raw.contains("match_urgency=2"));
    assert!(raw.contains("timeout=3500"));

    let before = read(&user);
    assert!(!settings.set_app_value("Firefox", "Timeout", Value::from(-1)));
    assert!(!settings.error().is_empty());
    assert!(!settings.set_app_value("Firefox", "SnoozeMinutes", Value::from(-1)));
    assert!(!settings.set_app_value("Firefox", "Timeout", Value::from("1500")));
    assert!(!settings.set_app_value("Firefox", "Enabled", Value::from("yes")));
    assert!(!settings.set_app_value("Firefox", "NotAKey", Value::from(true)));
    assert_eq!(read(&user), before);
}

#[test]
fn app_legacy_toggles_and_always_collapsed_still_work() {
    let (_tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_muted("Slack", true));
    assert!(settings.muted("Slack"));
    assert!(read(&user).contains("skip_display=true"));
    assert!(settings.set_muted("Slack", false));
    assert!(!settings.muted("Slack"));
    assert!(!read(&user).contains("[Rule app-Slack]"));

    assert!(settings.set_never_expires("Slack", true));
    assert!(settings.never_expires("Slack"));
    assert!(read(&user).contains("timeout=0"));
    assert!(settings.set_never_expires("Slack", false));
    assert!(!settings.never_expires("Slack"));
    assert!(!read(&user).contains("[Rule app-Slack]"));

    assert!(settings.set_ignored("Slack", true));
    assert!(settings.ignored("Slack"));
    assert!(settings.muted("Slack"));
    assert!(settings.set_ignored("Slack", false));
    assert!(!settings.ignored("Slack"));
    assert!(!read(&user).contains("[Rule app-Slack]"));

    assert!(settings.set_always_collapsed("Slack", true));
    assert!(settings.always_collapsed("Slack"));
    assert!(settings.set_always_collapsed("Slack", false));
    assert!(!settings.always_collapsed("Slack"));
    assert!(!read(&user).contains("[Rule app-Slack]"));

    assert!(settings.set_app_value("Slack", "AlwaysCollapsed", Value::from(true)));
    assert_eq!(settings.value("Slack", "AlwaysCollapsed"), Some(Value::Bool(true)));
    assert!(settings.always_collapsed("Slack"));
    assert!(read(&user).contains("always_collapsed=true"));
}

#[test]
fn app_written_rules_drive_the_engine() {
    let (tmp, user, mut settings) = app_settings(None);
    assert!(settings.set_app_value("Firefox", "Timeout", Value::from(1500)));
    assert!(settings.set_app_value("Firefox", "TimeoutLow", Value::from(2500)));
    assert!(settings.set_app_value("Firefox", "SnoozeMinutes", Value::from(0)));
    let config = Config::with_paths(&user, tmp.path().join("system/notihubrc"));
    let rules = Rules::from_config(&config);

    let mut normal = note("Firefox", "");
    rules.apply(&mut normal);
    assert_eq!(normal.timeout_ms, 1500);
    assert_eq!(normal.snooze_minutes, 0);

    let mut low = note("Firefox", "");
    low.urgency = 0;
    rules.apply(&mut low);
    assert_eq!(low.timeout_ms, 2500);

    let mut other = note("Kate", "");
    rules.apply(&mut other);
    assert_eq!(other.timeout_ms, -1);
    assert_eq!(other.snooze_minutes, -1);
}

#[test]
fn app_settings_fail_cleanly_when_file_is_read_only() {
    #[cfg(unix)]
    {
        let (tmp, user, mut settings) = app_settings(Some(""));
        fs::set_permissions(&user, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(!settings.set_app_value("Firefox", "Enabled", Value::from(false)));
        assert!(!settings.error().is_empty());
        assert!(!read(&user).contains("[Rule app-Firefox]"));
        fs::set_permissions(&user, fs::Permissions::from_mode(0o644)).unwrap();
        let _ = tmp;
    }
}

// ---------------------------------------------------------------- catalog

#[test]
fn catalog_desktop_entries_are_split_by_type_and_visibility() {
    let tmp = TempDir::new("catalog-scan");
    let dir1 = tmp.path().join("applications");
    let dir2 = tmp.path().join("more-applications");
    write(&dir1.join("zeta.desktop"), "[Desktop Entry]\nType=Application\nName=Zeta\n");
    write(&dir1.join("alpha.desktop"), "[Desktop Entry]\nType=Application\nName=Alpha\n");
    write(&dir1.join("daemon.desktop"), "[Desktop Entry]\nType=Application\nName=Status Daemon\nNoDisplay=true\n");
    write(&dir1.join("deleted.desktop"), "[Desktop Entry]\nType=Application\nName=Deleted\nHidden=true\n");
    write(&dir1.join("link.desktop"), "[Desktop Entry]\nType=Link\nName=A Link\n");
    write(&dir1.join("unnamed.desktop"), "[Desktop Entry]\nType=Application\n");
    write(&dir2.join("alpha.desktop"), "[Desktop Entry]\nType=Application\nName=Alpha Later\n");
    write(&dir2.join("beta.desktop"), "[Desktop Entry]\nType=Application\nName=Beta\n");

    let lists = scan_desktop_dirs(&[dir1, dir2]);
    assert_eq!(lists.applications.len(), 3);
    assert_eq!(lists.applications[0].name, "Alpha");
    assert_eq!(lists.applications[0].id, "alpha");
    assert_eq!(lists.applications[1].name, "Beta");
    assert_eq!(lists.applications[2].name, "Zeta");
    assert_eq!(lists.services.len(), 1);
    assert_eq!(lists.services[0].name, "Status Daemon");
    assert_eq!(lists.services[0].id, "daemon");
}

#[test]
fn catalog_systemctl_output_is_parsed_and_filtered() {
    let sample = concat!(
        "pipewire.service loaded active running PipeWire Multimedia Service\n",
        "app-org.kde.kate@123.service loaded active running Kate\n",
        "notihub.service loaded active running notiHub Notifications\n",
        "user@1000.service loaded active running User Manager\n",
        "nameless.service loaded active running\n",
        "socket.socket loaded active running A Socket\n"
    );
    let units = parse_systemctl_units(sample);
    assert_eq!(units.len(), 3);
    assert_eq!(units[0].id, "nameless");
    assert_eq!(units[0].name, "nameless");
    assert_eq!(units[1].id, "pipewire");
    assert_eq!(units[1].name, "PipeWire Multimedia Service");
    assert_eq!(units[2].id, "user@1000");
    assert_eq!(units[2].name, "User Manager");
    assert!(units.iter().all(|u| u.id != "notihub" && u.id != "app-org.kde.kate@123"));

    let mut catalog = AppCatalog::new();
    catalog.set_systemd_output(sample);
    assert_eq!(catalog.services().len(), 3);
    catalog.begin_reload();
    assert!(catalog.services().is_empty());
    catalog.set_systemd_output("second.service loaded active running Second\n");
    assert_eq!(catalog.services().len(), 1);
    assert_eq!(catalog.services()[0].id, "second");
    assert_eq!(catalog.services()[0].name, "Second");
    catalog.clear_systemd_units();
    assert!(catalog.services().is_empty());
}

#[test]
fn catalog_desktop_entries_carry_the_icon_field() {
    let tmp = TempDir::new("catalog-icons");
    let dir = tmp.path().join("applications");
    write(&dir.join("named.desktop"), "[Desktop Entry]\nType=Application\nName=Named\nIcon=org.example.Named\n");
    write(&dir.join("pathed.desktop"), "[Desktop Entry]\nType=Application\nName=Pathed\nIcon=/usr/share/icons/pathed.png\n");
    write(&dir.join("plain.desktop"), "[Desktop Entry]\nType=Application\nName=Plain\n");
    let lists = scan_desktop_dirs(&[dir]);
    assert_eq!(lists.applications.len(), 3);
    assert_eq!(lists.applications[0].icon, "org.example.Named");
    assert_eq!(lists.applications[1].icon, "/usr/share/icons/pathed.png");
    assert_eq!(lists.applications[2].icon, "");
}

#[test]
fn catalog_icon_source_is_empty_when_icon_cannot_be_resolved() {
    let tmp = TempDir::new("catalog-icon-source");
    let icon_path = tmp.path().join("app-icon.png");
    fs::write(&icon_path, [0x89_u8, 0x50, 0x4e, 0x47]).unwrap();
    let dir = tmp.path().join("applications");
    write(
        &dir.join("valid.desktop"),
        &format!("[Desktop Entry]\nType=Application\nName=Valid\nIcon={}\n", icon_path.display()),
    );
    write(
        &dir.join("missing.desktop"),
        "[Desktop Entry]\nType=Application\nName=Missing\nIcon=notihub-no-such-icon-for-tests\n",
    );
    write(&dir.join("plain.desktop"), "[Desktop Entry]\nType=Application\nName=Plain\n");

    let mut catalog = AppCatalog::new().with_icon_dirs(Vec::new());
    assert!(catalog.reload_desktop(&[dir]));
    assert!(catalog.error().is_none());
    let valid = app_by_id(&catalog, "valid");
    assert_eq!(
        valid.icon_source,
        Some(format!("image://icon/{}", icon_path.display()))
    );
    let missing = app_by_id(&catalog, "missing");
    assert_eq!(missing.icon_source, Some(String::new()));
    assert_eq!(missing.icon, "notihub-no-such-icon-for-tests");
    let plain = app_by_id(&catalog, "plain");
    assert_eq!(plain.icon_source, Some(String::new()));
}

#[test]
fn catalog_scan_failure_keeps_previous_lists_and_clears_error_on_success() {
    let tmp = TempDir::new("catalog-failure");
    let dir = tmp.path().join("applications");
    write(&dir.join("alpha.desktop"), "[Desktop Entry]\nType=Application\nName=Alpha\n");
    write(&dir.join("beta.desktop"), "[Desktop Entry]\nType=Application\nName=Beta\n");
    let mut catalog = AppCatalog::new().with_icon_dirs(Vec::new());
    assert!(catalog.reload_desktop(&[dir.clone()]));
    let before_apps = catalog.applications().to_vec();
    let before_services = catalog.services().to_vec();
    assert_eq!(before_apps.len(), 2);

    assert!(!catalog.apply_scan_result(Err("scan failed".to_string())));
    assert_eq!(catalog.error(), Some("scan failed"));
    assert_eq!(catalog.applications(), before_apps.as_slice());
    assert_eq!(catalog.services(), before_services.as_slice());

    let fresh = scan_desktop_dirs(&[dir]);
    assert!(catalog.apply_scan_result(Ok(fresh)));
    assert!(catalog.error().is_none());
    assert_eq!(catalog.applications().len(), 2);

    let empty = CatalogLists::default();
    assert!(catalog.apply_scan_result(Ok(empty)));
    assert!(catalog.error().is_none());
    assert!(catalog.applications().is_empty());
}
