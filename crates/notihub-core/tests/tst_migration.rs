//! Integration tests for paths, i18n, one-time migration and setup logic.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use notihub_core::i18n::{self, Lang, Language};
use notihub_core::migration::{
    check_legacy_environment, check_legacy_paths, migrate, portal_conf_candidates,
    portals_conf_uses_legacy_backend, LegacyNoticeKind, MigrationKind, MigrationLayout,
    MigrationStatus, THEME_FILE_EXTENSION,
};
use notihub_core::paths::XdgPaths;
use notihub_core::setup::{
    portal_conf_contents, portal_conf_notification_backend, run, run_setup, run_undo, CmdOutput,
    Message, SetupEnv, SetupFs, SetupOptions, SetupReport, SetupRunner, StepStatus, SystemFs,
    CONFLICTING_DAEMONS, PORTAL_INTERFACE_KEY, SETUP_STATE_FILE,
};

const BUSCTL_ARGS: [&str; 8] = [
    "--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
    "org.freedesktop.DBus", "GetConnectionUnixProcessID", "s", "org.freedesktop.Notifications",
];

const CONFIG_DIR: &str = "/home/tester/.config";
const DATA_DIR: &str = "/home/tester/.local/share";
const STATE_FILE: &str = "/home/tester/.config/notihub-setup.state";

// ---- In-memory setup doubles -------------------------------------------

#[derive(Default)]
struct MemFs {
    files: RefCell<HashMap<PathBuf, Vec<u8>>>,
    dirs: RefCell<HashSet<PathBuf>>,
    writes: RefCell<Vec<PathBuf>>,
    removals: RefCell<Vec<PathBuf>>,
    fail_atomic: RefCell<Option<PathBuf>>,
    fail_write: RefCell<Option<PathBuf>>,
}

impl MemFs {
    fn new() -> Self { Self::default() }
    fn put(&self, path: &str, data: &[u8]) {
        self.files.borrow_mut().insert(PathBuf::from(path), data.to_vec());
    }
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(&PathBuf::from(path)).cloned()
    }
    fn add_dirs(&self, path: &Path) {
        let mut dirs = self.dirs.borrow_mut();
        for anc in path.ancestors() {
            if anc.as_os_str().is_empty() { break; }
            dirs.insert(anc.to_path_buf());
        }
    }
    fn clear_logs(&self) {
        self.writes.borrow_mut().clear();
        self.removals.borrow_mut().clear();
    }
    fn fail_atomic(&self, path: &str) {
        *self.fail_atomic.borrow_mut() = Some(PathBuf::from(path));
    }
    fn fail_write(&self, path: &str) {
        *self.fail_write.borrow_mut() = Some(PathBuf::from(path));
    }
}

impl SetupFs for MemFs {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files.borrow().get(path).cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
    }
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        if self.fail_write.borrow().as_deref() == Some(path) {
            return Err(io::Error::new(io::ErrorKind::Other, "injected write failure"));
        }
        if let Some(parent) = path.parent() { self.add_dirs(parent); }
        self.files.borrow_mut().insert(path.to_path_buf(), data.to_vec());
        self.writes.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
    fn write_atomic(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        if self.fail_atomic.borrow().as_deref() == Some(path) {
            return Err(io::Error::new(io::ErrorKind::Other, "injected atomic write failure"));
        }
        self.write(path, data)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        let removed = self.files.borrow_mut().remove(path);
        if removed.is_some() {
            self.removals.borrow_mut().push(path.to_path_buf());
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
        }
    }
    fn exists(&self, path: &Path) -> bool {
        self.files.borrow().contains_key(path) || self.dirs.borrow().contains(path)
    }
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        self.add_dirs(path);
        Ok(())
    }
}

#[derive(Default)]
struct TestRunner {
    have: RefCell<HashSet<String>>,
    commands: RefCell<Vec<String>>,
    responses: RefCell<HashMap<String, CmdOutput>>,
}

fn cmd_key(program: &str, args: &[&str]) -> String {
    format!("{program} {}", args.join(" "))
}

impl TestRunner {
    fn new() -> Self { Self::default() }
    fn with(self, program: &str) -> Self {
        self.have.borrow_mut().insert(program.to_string());
        self
    }
    fn ok(&self, program: &str, args: &[&str], stdout: &str) {
        self.responses.borrow_mut().insert(cmd_key(program, args), CmdOutput::new(Some(0), stdout, ""));
    }
    fn fail(&self, program: &str, args: &[&str], stdout: &str, stderr: &str) {
        self.responses.borrow_mut().insert(cmd_key(program, args), CmdOutput::new(Some(1), stdout, stderr));
    }
    fn commands(&self) -> Vec<String> { self.commands.borrow().clone() }
    fn ran(&self, needle: &str) -> bool {
        self.commands().iter().any(|command| command.contains(needle))
    }
    fn position(&self, needle: &str) -> Option<usize> {
        self.commands().iter().position(|command| command.contains(needle))
    }
    fn clear_logs(&self) { self.commands.borrow_mut().clear(); }
}

impl SetupRunner for TestRunner {
    fn have(&self, program: &str) -> bool { self.have.borrow().contains(program) }
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CmdOutput> {
        let key = cmd_key(program, args);
        self.commands.borrow_mut().push(key.clone());
        if let Some(output) = self.responses.borrow().get(&key) {
            Ok(output.clone())
        } else {
            Ok(CmdOutput::new(Some(0), "", ""))
        }
    }
}

fn full_env() -> SetupEnv {
    SetupEnv {
        config_dir: PathBuf::from(CONFIG_DIR),
        data_dir: PathBuf::from(DATA_DIR),
        data_search_dirs: vec![PathBuf::from(DATA_DIR), PathBuf::from("/usr/share")],
        desktop: "KDE".to_string(),
        session: "wayland".to_string(),
        system_portal_dir: PathBuf::from("/etc/xdg-desktop-portal"),
        system_autostart_dir: PathBuf::from("/etc/xdg/autostart"),
    }
}

const OLD_SYSTEM_RC: &[u8] = b"OLD SYSTEM RC\n";
const OLD_PORTAL: &[u8] = b"[preferred]\norg.freedesktop.impl.portal.Notification=gtk\n";

fn full_fs() -> MemFs {
    let fs = MemFs::new();
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"[portal]\nDBusName=org.freedesktop.impl.portal.desktop.notihub\n");
    fs.put("/etc/xdg/autostart/dunst.desktop", b"[Desktop Entry]\nType=Application\nName=dunst\nExec=dunst\n");
    fs.put("/etc/xdg/glassosdrc", OLD_SYSTEM_RC);
    fs.put("/etc/xdg-desktop-portal/portals.conf", OLD_PORTAL);
    fs.put("/home/tester/.config/xdg-desktop-portal/portals.conf", OLD_PORTAL);
    fs.put("/home/tester/.local/share/notihub/history.json", b"USER HISTORY\n");
    fs
}

fn full_runner() -> TestRunner {
    let runner = TestRunner::new().with("kwriteconfig6");
    runner.ok("busctl", &BUSCTL_ARGS, "u 42\n");
    runner.ok("ps", &["-o", "comm=", "-p", "42"], "dunst\n");
    runner.ok("systemctl", &["--user", "is-enabled", "dunst.service"], "enabled\n");
    runner.ok("systemctl", &["--user", "is-active", "dunst.service"], "active\n");
    runner.fail("systemctl", &["--user", "is-enabled", "notihub.service"], "disabled\n", "");
    runner.ok("kreadconfig6", &["--file", "plasmarc", "--group", "OSD", "--key", "Enabled"], "true\n");
    runner
}

fn step_status<'a>(report: &'a SetupReport, id: &str) -> Vec<&'a StepStatus> {
    report.steps.iter().filter(|step| step.id == id).map(|step| &step.status).collect()
}

// ---- paths.rs ----------------------------------------------------------

#[test]
fn paths_use_only_notihub_targets_and_read_only_legacy_sources() {
    let paths = XdgPaths {
        config_home: PathBuf::from("/home/u/.config"),
        data_home: PathBuf::from("/home/u/.local/share"),
        cache_home: PathBuf::from("/home/u/.cache"),
        runtime_dir: PathBuf::from("/run/user/1000"),
        data_dirs: vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")],
    };
    let cfg = Path::new("/home/u/.config");
    let data = Path::new("/home/u/.local/share");
    assert_eq!(paths.user_config_file(), cfg.join("notihubrc"));
    assert_eq!(paths.system_config_file(), PathBuf::from("/etc/xdg/notihubrc"));
    assert_eq!(paths.user_fonts_file(), cfg.join("notihub/fonts.json"));
    assert_eq!(paths.user_themes_dir(), cfg.join("notihub/themes"));
    assert_eq!(paths.portable_themes_dir(), data.join("notihub/themes"));
    assert_eq!(paths.data_themes_dir(), data.join("notihub/themes"));
    assert_eq!(paths.system_themes_dir(), PathBuf::from("/usr/share/notihub/themes"));
    assert_eq!(paths.history_file(), data.join("notihub/history.json"));
    assert_eq!(paths.snooze_file(), data.join("notihub/snoozed.json"));
    assert_eq!(paths.log_file(), Path::new("/home/u/.cache").join("notihub/notihub.log"));
    assert_eq!(paths.user_portal_conf_dir(), cfg.join("xdg-desktop-portal"));
    assert_eq!(paths.user_portals_conf_file(), cfg.join("xdg-desktop-portal/portals.conf"));
    assert_eq!(paths.user_desktop_portals_conf_file("KDE"), cfg.join("xdg-desktop-portal/kde-portals.conf"));
    assert_eq!(paths.setup_state_file(), cfg.join("notihub-setup.state"));
    assert_eq!(paths.setup_backup_dir(), cfg.join("notihub-setup/backup"));
    assert_eq!(paths.theme_search_paths(), vec![
        cfg.join("notihub/themes"),
        data.join("notihub/themes"),
        PathBuf::from("/usr/local/share/notihub/themes"),
        PathBuf::from("/usr/share/notihub/themes"),
    ]);
    assert_eq!(paths.old_config_file(), cfg.join("glassosdrc"));
    assert_eq!(paths.old_fonts_file(), cfg.join("glassosd/fonts.json"));
    assert_eq!(paths.old_themes_dir(), cfg.join("glassosd/themes"));
    assert_eq!(paths.old_data_themes_dir(), data.join("glassosd/themes"));
    assert_eq!(paths.old_history_file(), data.join("glassosd/history.json"));
    assert_eq!(paths.old_snooze_file(), data.join("glassosd/snoozed.json"));
    assert_eq!(paths.old_system_config_file(), PathBuf::from("/etc/xdg/glassosdrc"));
    assert!(!paths.user_config_file().to_string_lossy().contains("glassosd"));
    assert!(!paths.system_themes_dir().to_string_lossy().contains("glassosd"));
}

// ---- i18n.rs -----------------------------------------------------------

#[test]
fn language_parsing_and_locale_resolution() {
    assert_eq!(Language::parse("system"), Some(Language::System));
    assert_eq!(Language::parse("  EN "), Some(Language::En));
    assert_eq!(Language::parse("zh_CN"), Some(Language::ZhCn));
    assert_eq!(Language::parse("zh-cn"), Some(Language::ZhCn));
    assert_eq!(Language::parse("fr"), None);
    assert_eq!(Language::from_config_value(Some("nonsense")), Language::System);
    assert_eq!(Language::from_config_value(None), Language::System);
    assert_eq!(Language::System.as_str(), "system");
    assert_eq!(Language::ZhCn.as_str(), "zh_CN");
    assert_eq!(Language::ZhCn.resolve(), Lang::ZhCn);
    assert_eq!(Language::En.resolve(), Lang::En);
    assert_eq!(Lang::from_locale("zh_CN.UTF-8"), Lang::ZhCn);
    assert_eq!(Lang::from_locale("zh_TW"), Lang::ZhCn);
    assert_eq!(Lang::from_locale("zh"), Lang::ZhCn);
    assert_eq!(Lang::from_locale("en_US.UTF-8"), Lang::En);
    assert_eq!(Lang::from_locale("C"), Lang::En);
    assert_eq!(Lang::from_locale(""), Lang::En);
    assert_eq!(Lang::from_locale_vars(Some("en_US.UTF-8"), Some("zh_CN.UTF-8"), Some("zh_CN.UTF-8")), Lang::En);
    assert_eq!(Lang::from_locale_vars(None, Some("zh_CN.UTF-8"), Some("en_US.UTF-8")), Lang::ZhCn);
    assert_eq!(Lang::from_locale_vars(Some(""), Some(""), Some("zh_CN.UTF-8")), Lang::ZhCn);
    assert_eq!(Lang::from_locale_vars(Some(""), Some("en_US.UTF-8"), Some("zh_CN.UTF-8")), Lang::En);
    assert_eq!(Lang::from_locale_vars(None, None, None), Lang::En);
}

#[test]
fn catalog_rebrands_legacy_names_and_falls_back_to_english() {
    assert_eq!(i18n::lookup(Lang::ZhCn, "Basic display"), "基础显示");
    assert_eq!(i18n::lookup(Lang::En, "Basic display"), "Basic display");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Theme"), "主题");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Popups & timeouts"), "弹窗与超时");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Grouping & idle"), "分组与空闲");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Application management"), "应用管理");
    let legacy = i18n::lookup(Lang::ZhCn, "Could not write ~/.config/glassosdrc");
    assert_eq!(legacy, "无法写入 ~/.config/notihubrc");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Could not write ~/.config/notihubrc"), legacy);
    assert_eq!(i18n::tr(Language::En, "Basic display"), "Basic display");
    assert_eq!(i18n::tr(Language::ZhCn, "Basic display"), "基础显示");
    assert_eq!(i18n::tr(Language::En, "Basic display"), "Basic display");
    assert_eq!(i18n::lookup(Lang::ZhCn, "no such message %1"), "no such message %1");
    assert_eq!(i18n::lookupf(Lang::ZhCn, "no such message %1", &["x"]), "no such message x");
    assert_eq!(i18n::lookupf(Lang::En, "Unknown option: %1", &["--bad"]), "Unknown option: --bad");
    let summary = i18n::lookupf(Lang::En, "Migration complete: %1 migrated, %2 skipped, %3 failed, %4 ignored.", &["7", "0", "0", "3"]);
    assert_eq!(summary, "Migration complete: 7 migrated, 0 skipped, 0 failed, 3 ignored.");
    assert!(i18n::lookup(Lang::ZhCn, "Migration complete: %1 migrated, %2 skipped, %3 failed, %4 ignored.").contains("迁移完成"));
    assert!(i18n::lookup(Lang::ZhCn, "Legacy system configuration was found at %1. Merge your custom settings into /etc/xdg/notihubrc manually.").contains("旧系统配置"));
    assert_eq!(i18n::lookup(Lang::ZhCn, "Portal notifications now route to notiHub"), "门户通知现已路由到 notiHub");
    assert_eq!(i18n::lookup(Lang::ZhCn, "Unknown option: %1"), "未知选项：%1");
    let rebranded = i18n::rebrand("glassosdctl, glassosd-setup, glassosd.service, ~/.config/glassosdrc, GLASSOSD_APP, glassosd");
    assert!(!rebranded.contains("glassosd"));
    assert!(rebranded.contains("notihubctl"));
    assert!(rebranded.contains("notihub-setup"));
    assert!(rebranded.contains("notihub.service"));
    assert!(rebranded.contains("notihubrc"));
    assert!(rebranded.contains("NOTIHUB_APP"));
    assert_eq!(i18n::interpolate("%1 + %2 = %%", &["a", "b"]), "a + b = %");
    assert_eq!(i18n::interpolate("keep %9", &["x"]), "keep %9");
    assert_eq!(i18n::interpolate("%1 of %2", &["只", "二"]), "只 of 二");
    assert!(i18n::catalog_entry_count() > 300);
    assert_eq!(i18n::supported_languages(), [Language::System, Language::En, Language::ZhCn]);
    assert_eq!(i18n::language_label(Language::System), "Follow system");
    assert_eq!(i18n::language_label(Language::En), "English");
    assert_eq!(i18n::language_label(Language::ZhCn), "简体中文");
}

// ---- migration.rs: pure migration -------------------------------------

fn write_file(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).unwrap(); }
    fs::write(path, data).unwrap();
}

#[test]
fn migration_specs_match_prd_and_copy_byte_for_byte() {
    let root = tempfile::tempdir().unwrap();
    let src_cfg = root.path().join("src/config");
    let src_data = root.path().join("src/data");
    let dst_cfg = root.path().join("dst/config");
    let dst_data = root.path().join("dst/data");
    let layout = MigrationLayout::new(&src_cfg, &src_data, &dst_cfg, &dst_data);
    let specs = layout.specs();
    let pairs: Vec<(MigrationKind, PathBuf, PathBuf)> = specs.iter()
        .map(|spec| (spec.kind, spec.source.clone(), spec.destination.clone())).collect();
    assert_eq!(pairs, vec![
        (MigrationKind::Config, src_cfg.join("glassosdrc"), dst_cfg.join("notihubrc")),
        (MigrationKind::Fonts, src_cfg.join("glassosd/fonts.json"), dst_cfg.join("notihub/fonts.json")),
        (MigrationKind::UserConfigThemes, src_cfg.join("glassosd/themes"), dst_cfg.join("notihub/themes")),
        (MigrationKind::UserDataThemes, src_data.join("glassosd/themes"), dst_data.join("notihub/themes")),
        (MigrationKind::History, src_data.join("glassosd/history.json"), dst_data.join("notihub/history.json")),
        (MigrationKind::Snooze, src_data.join("glassosd/snoozed.json"), dst_data.join("notihub/snoozed.json")),
    ]);
    assert!(MigrationKind::UserConfigThemes.is_directory());
    assert!(!MigrationKind::Config.is_directory());
    assert_eq!(THEME_FILE_EXTENSION, "json");

    let rc = b"font = Sans 12\n# binary \x00\xff bytes".to_vec();
    let fonts = b"{\"sans\": \"Inter\"}".to_vec();
    let theme_a = b"{\"name\": \"A\"}".to_vec();
    let data_theme = b"{\"name\": \"Portable\"}".to_vec();
    let history = b"[\"item\"]".to_vec();
    let snooze = b"{\"until\": 1}".to_vec();
    write_file(&src_cfg.join("glassosdrc"), &rc);
    write_file(&src_cfg.join("glassosd/fonts.json"), &fonts);
    write_file(&src_cfg.join("glassosd/themes/a.json"), &theme_a);
    write_file(&src_data.join("glassosd/themes/portable.json"), &data_theme);
    write_file(&src_data.join("glassosd/history.json"), &history);
    write_file(&src_data.join("glassosd/snoozed.json"), &snooze);
    fs::set_permissions(&src_cfg.join("glassosdrc"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(&src_cfg.join("glassosd/fonts.json"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&src_cfg.join("glassosd/themes/a.json"), fs::Permissions::from_mode(0o664)).unwrap();

    let report = migrate(&layout);
    // Four file items plus one entry from each themes directory.
    assert_eq!(report.items.len(), 6);
    assert!(report.items.iter().all(|item| item.status == MigrationStatus::Migrated));
    let s = report.summary();
    assert_eq!((s.migrated, s.skipped, s.failed, s.ignored, s.missing), (6, 0, 0, 0, 0));
    assert!(!report.had_failures());
    assert_eq!(fs::read(dst_cfg.join("notihubrc")).unwrap(), rc);
    assert_eq!(fs::read(dst_cfg.join("notihub/fonts.json")).unwrap(), fonts);
    assert_eq!(fs::read(dst_cfg.join("notihub/themes/a.json")).unwrap(), theme_a);
    assert_eq!(fs::read(dst_data.join("notihub/themes/portable.json")).unwrap(), data_theme);
    assert_eq!(fs::read(dst_data.join("notihub/history.json")).unwrap(), history);
    assert_eq!(fs::read(dst_data.join("notihub/snoozed.json")).unwrap(), snooze);
    assert_eq!(fs::metadata(dst_cfg.join("notihubrc")).unwrap().permissions().mode() & 0o777, 0o640);
    assert_eq!(fs::metadata(dst_cfg.join("notihub/fonts.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(dst_cfg.join("notihub/themes/a.json")).unwrap().permissions().mode() & 0o777, 0o664);
    assert_eq!(fs::read(src_cfg.join("glassosdrc")).unwrap(), rc);
    assert_eq!(fs::read(src_cfg.join("glassosd/themes/a.json")).unwrap(), theme_a);
    assert_eq!(fs::read(src_data.join("glassosd/snoozed.json")).unwrap(), snooze);
    let second = migrate(&layout);
    assert_eq!(second.items.len(), 6);
    assert!(second.items.iter().all(|item| item.status == MigrationStatus::SkippedExisting));
    let s2 = second.summary();
    assert_eq!((s2.migrated, s2.skipped, s2.failed, s2.ignored), (0, 6, 0, 0));
    assert_eq!(fs::read(dst_cfg.join("notihubrc")).unwrap(), rc);
    let en = second.summary_message(Lang::En);
    assert!(en.contains("0 migrated") && en.contains("6 skipped"));
    assert!(second.summary_message(Lang::ZhCn).contains("迁移完成"));
}

#[test]
fn migration_does_not_overwrite_existing_or_follow_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let src_cfg = root.path().join("src/config");
    let src_data = root.path().join("src/data");
    let dst_cfg = root.path().join("dst/config");
    let dst_data = root.path().join("dst/data");
    let layout = MigrationLayout::new(&src_cfg, &src_data, &dst_cfg, &dst_data);
    write_file(&src_cfg.join("glassosdrc"), b"SOURCE");
    write_file(&dst_cfg.join("notihubrc"), b"KEEP ME");
    write_file(&src_data.join("glassosd/history.json"), b"SOURCE HISTORY");
    fs::create_dir_all(dst_data.join("notihub")).unwrap();
    symlink(dst_data.join("missing-target"), dst_data.join("notihub/history.json")).unwrap();
    write_file(&root.path().join("outside.json"), b"OUTSIDE");
    fs::create_dir_all(src_data.join("glassosd")).unwrap();
    symlink(root.path().join("outside.json"), src_data.join("glassosd/snoozed.json")).unwrap();
    fs::create_dir_all(src_cfg.join("glassosd/fonts.json")).unwrap();
    write_file(&src_data.join("glassosd/themes/ok.json"), b"{}");

    let report = migrate(&layout);
    // config, fonts, missing config themes dir, history, snooze, data theme.
    assert_eq!(report.items.len(), 6);
    let by_kind = |kind: MigrationKind| report.items.iter().find(|item| item.kind == kind).unwrap();
    assert_eq!(by_kind(MigrationKind::Config).status, MigrationStatus::SkippedExisting);
    assert_eq!(fs::read(dst_cfg.join("notihubrc")).unwrap(), b"KEEP ME");
    assert_eq!(by_kind(MigrationKind::History).status, MigrationStatus::SkippedExisting);
    assert!(!dst_data.join("notihub/missing-target").exists());
    match &by_kind(MigrationKind::Snooze).status {
        MigrationStatus::SkippedUnrecognized(reason) => assert!(reason.contains("symbolic link")),
        other => panic!("unexpected snooze status: {other:?}"),
    }
    assert!(!dst_data.join("notihub/snoozed.json").exists());
    match &by_kind(MigrationKind::Fonts).status {
        MigrationStatus::Failed(reason) => assert!(reason.contains("regular file")),
        other => panic!("unexpected fonts status: {other:?}"),
    }
    assert_eq!(by_kind(MigrationKind::UserDataThemes).status, MigrationStatus::Migrated);
    assert_eq!(fs::read(dst_data.join("notihub/themes/ok.json")).unwrap(), b"{}");
    let s = report.summary();
    assert_eq!((s.migrated, s.skipped, s.failed, s.ignored, s.missing), (1, 2, 1, 1, 1));
    assert!(report.had_failures());
}

#[test]
fn migration_handles_missing_and_unrecognized_theme_entries() {
    let root = tempfile::tempdir().unwrap();
    let src_cfg = root.path().join("src/config");
    let src_data = root.path().join("src/data");
    let dst_cfg = root.path().join("dst/config");
    let dst_data = root.path().join("dst/data");
    let layout = MigrationLayout::new(&src_cfg, &src_data, &dst_cfg, &dst_data);
    let empty = migrate(&layout);
    // Four files plus the two missing themes directories.
    assert_eq!(empty.items.len(), 6);
    assert!(empty.items.iter().all(|item| item.status == MigrationStatus::Missing));
    assert_eq!(empty.summary().missing, 6);
    assert!(!empty.had_failures());
    assert!(!dst_cfg.exists() && !dst_data.exists());

    write_file(&src_cfg.join("glassosd/themes/good.json"), b"{\"ok\":true}");
    write_file(&src_cfg.join("glassosd/themes/notes.txt"), b"not a theme");
    fs::create_dir_all(src_cfg.join("glassosd/themes/subdir")).unwrap();
    write_file(&root.path().join("linked.json"), b"{}");
    symlink(root.path().join("linked.json"), src_cfg.join("glassosd/themes/link.json")).unwrap();
    let real_themes = root.path().join("real-themes");
    fs::create_dir_all(&real_themes).unwrap();
    write_file(&real_themes.join("x.json"), b"{}");
    fs::create_dir_all(src_data.join("glassosd")).unwrap();
    symlink(&real_themes, src_data.join("glassosd/themes")).unwrap();

    let report = migrate(&layout);
    let config_theme_items: Vec<_> = report.items.iter()
        .filter(|item| item.destination.starts_with(dst_cfg.join("notihub/themes")))
        .collect();
    assert_eq!(config_theme_items.len(), 4);
    assert_eq!(config_theme_items[0].destination, dst_cfg.join("notihub/themes/good.json"));
    assert_eq!(config_theme_items[0].status, MigrationStatus::Migrated);
    assert_eq!(config_theme_items[1].destination, dst_cfg.join("notihub/themes/link.json"));
    assert!(matches!(&config_theme_items[1].status, MigrationStatus::SkippedUnrecognized(r) if r.contains("symbolic link")));
    assert_eq!(config_theme_items[2].destination, dst_cfg.join("notihub/themes/notes.txt"));
    assert!(matches!(&config_theme_items[2].status, MigrationStatus::SkippedUnrecognized(r) if r.contains("Unrecognized file")));
    assert_eq!(config_theme_items[3].destination, dst_cfg.join("notihub/themes/subdir"));
    assert!(matches!(&config_theme_items[3].status, MigrationStatus::SkippedUnrecognized(r) if r.contains("regular file")));
    assert!(!dst_cfg.join("notihub/themes/notes.txt").exists());
    assert!(!dst_cfg.join("notihub/themes/subdir").exists());
    let data_theme = report.items.iter().find(|item| item.kind == MigrationKind::UserDataThemes).unwrap();
    assert!(matches!(&data_theme.status, MigrationStatus::SkippedUnrecognized(r) if r.contains("symbolic link")));
    assert!(!dst_data.join("notihub/themes/x.json").exists());
    let s = report.summary();
    assert_eq!((s.migrated, s.ignored, s.missing), (1, 4, 4));
}

// ---- migration.rs: legacy notices -------------------------------------

#[test]
fn legacy_portal_detection_reads_config_without_modifying_it() {
    assert!(portals_conf_uses_legacy_backend("[preferred]\norg.freedesktop.impl.portal.Notification=glassosd\n"));
    assert!(portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.Notification = gtk, glassosd # fallback"));
    assert!(portals_conf_uses_legacy_backend("[preferred]\norg.freedesktop.impl.portal.Notification=gtk;glassosd\n"));
    assert!(portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.Notification=glassosd;gtk"));
    assert!(!portals_conf_uses_legacy_backend("# org.freedesktop.impl.portal.Notification=glassosd"));
    assert!(!portals_conf_uses_legacy_backend("; org.freedesktop.impl.portal.Notification=glassosd"));
    assert!(!portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.Notification=notihub"));
    assert!(!portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.Notification=notihub;gtk"));
    assert!(!portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.Notification=gtk # glassosd"));
    assert!(!portals_conf_uses_legacy_backend("org.freedesktop.impl.portal.FileChooser=glassosd"));

    let root = tempfile::tempdir().unwrap();
    let cfg = root.path().join("config");
    let sys1 = root.path().join("sys1");
    let sys2 = root.path().join("sys2");
    let system_rc = root.path().join("etc/glassosdrc");
    let candidates = portal_conf_candidates(&cfg, "KDE", &[sys1.clone(), sys2.clone()]);
    assert_eq!(candidates, vec![
        cfg.join("xdg-desktop-portal/kde-portals.conf"),
        cfg.join("xdg-desktop-portal/portals.conf"),
        sys1.join("kde-portals.conf"),
        sys1.join("portals.conf"),
        sys2.join("kde-portals.conf"),
        sys2.join("portals.conf"),
    ]);
    assert!(check_legacy_paths(&system_rc, &[]).is_empty());
    write_file(&system_rc, b"font=Sans\n");
    let user_conf = cfg.join("xdg-desktop-portal/portals.conf");
    write_file(&user_conf, b"[preferred]\norg.freedesktop.impl.portal.Notification=glassosd\n");
    write_file(&sys2.join("portals.conf"), b"[preferred]\norg.freedesktop.impl.portal.Notification=gtk\n");
    let notices = check_legacy_environment(&cfg, "KDE", &[sys1, sys2], &system_rc);
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0].kind, LegacyNoticeKind::SystemConfig);
    assert_eq!(notices[0].path, system_rc);
    assert_eq!(notices[1].kind, LegacyNoticeKind::PortalRouting);
    assert_eq!(notices[1].path, user_conf);
    let en = notices[0].message(Lang::En);
    assert!(en.contains("/etc/xdg/notihubrc"));
    assert!(notices[1].message(Lang::En).contains("notihub-setup"));
    assert!(notices[1].message(Lang::ZhCn).contains("旧门户路由"));
    assert_eq!(fs::read(&system_rc).unwrap(), b"font=Sans\n");
    assert!(fs::read_to_string(&user_conf).unwrap().contains("glassosd"));
}

// ---- setup.rs ----------------------------------------------------------

#[test]
fn setup_yes_writes_only_user_config_and_records_rollback() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let mut prompts = 0;
    let report = run(&env, &fs, &runner, SetupOptions { assume_yes: true, undo: false }, &mut |_: &Message| {
        prompts += 1;
        false
    });
    assert_eq!(prompts, 0, "assume_yes must not prompt");
    assert!(report.is_success(), "steps: {:?}, aborted: {:?}", report.steps, report.aborted);
    assert_eq!(report.changed_count(), 5);
    assert_eq!(fs.get("/etc/xdg/glassosdrc"), Some(OLD_SYSTEM_RC.to_vec()));
    assert_eq!(fs.get("/etc/xdg-desktop-portal/portals.conf"), Some(OLD_PORTAL.to_vec()));
    assert!(fs.get("/usr/share/xdg-desktop-portal/portals/notihub.portal").is_some());
    let portals = String::from_utf8(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf").unwrap()).unwrap();
    assert!(portals.contains("org.freedesktop.impl.portal.Notification=notihub"));
    assert!(portals.contains("default=kde"));
    assert!(portals.contains("Written by notihub-setup"));
    let kde = String::from_utf8(fs.get("/home/tester/.config/xdg-desktop-portal/kde-portals.conf").unwrap()).unwrap();
    assert!(kde.contains("org.freedesktop.impl.portal.Notification=notihub"));
    let autostart = String::from_utf8(fs.get("/home/tester/.config/autostart/dunst.desktop").unwrap()).unwrap();
    assert!(autostart.contains("Hidden=true"));
    assert!(autostart.contains("X-GNOME-Autostart-enabled=false"));
    assert!(!autostart.contains("Exec=dunst"));
    // The system autostart file is not backed up; only replaced user files are.
    assert!(!fs.exists(Path::new("/home/tester/.config/notihub-setup/backup/2-dunst.desktop")));
    assert_eq!(fs.get("/home/tester/.config/notihub-setup/backup/3-portals.conf"), Some(OLD_PORTAL.to_vec()));
    let state = String::from_utf8(fs.get(STATE_FILE).unwrap()).unwrap();
    for kind in ["unit_disabled", "autostart", "portal_file", "plasma_osd", "service_enabled"] {
        assert!(state.contains(&format!("\"{kind}\"")), "state missing {kind}: {state}");
    }
    for write in fs.writes.borrow().iter() {
        assert!(write.starts_with(CONFIG_DIR), "write outside config: {}", write.display());
        assert!(!write.to_string_lossy().contains("glassosd"), "legacy path written: {}", write.display());
    }
    assert_eq!(fs.get("/home/tester/.local/share/notihub/history.json"), Some(b"USER HISTORY\n".to_vec()));
    assert!(runner.ran("systemctl --user disable --now dunst.service"));
    assert!(runner.ran("systemctl --user stop app-dunst.desktop@autostart.service"));
    assert!(runner.ran("systemctl --user enable --now notihub.service"));
    assert!(runner.ran("kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled false"));
    assert!(runner.ran("sleep 1"));
    let restart_notihub = runner.position("systemctl --user restart notihub.service").unwrap();
    let restart_portal = runner.position("systemctl --user restart xdg-desktop-portal.service").unwrap();
    assert!(restart_notihub < restart_portal);
    assert!(!runner.commands().iter().any(|command| command.contains("glassosd")));
    assert_eq!(CONFLICTING_DAEMONS.len(), 3);
    let portal_status = step_status(&report, "portal");
    assert!(portal_status.contains(&&StepStatus::Changed));
}

#[test]
fn setup_without_confirmation_writes_nothing() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let mut prompts = 0;
    let report = run_setup(&env, &fs, &runner, false, &mut |_: &Message| {
        prompts += 1;
        false
    });
    assert!(report.is_success(), "steps: {:?}", report.steps);
    assert_eq!(report.changed_count(), 0);
    assert_eq!(prompts, 5);
    assert_eq!(report.steps.iter().filter(|step| step.status == StepStatus::Declined).count(), 5);
    assert!(fs.writes.borrow().is_empty(), "writes: {:?}", fs.writes.borrow());
    assert!(fs.removals.borrow().is_empty());
    assert!(!fs.exists(Path::new(STATE_FILE)));
    assert_eq!(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf"), Some(OLD_PORTAL.to_vec()));
    assert!(!fs.exists(Path::new("/home/tester/.config/xdg-desktop-portal/kde-portals.conf")));
    assert!(!fs.exists(Path::new("/home/tester/.config/autostart/dunst.desktop")));
    for banned in ["--user disable", "--user stop", "--user enable", "--user restart", "kwriteconfig6 --notify"] {
        assert!(!runner.ran(banned), "unexpected mutating command containing {banned}");
    }
}

#[test]
fn setup_undo_restores_only_its_own_changes_and_keeps_user_data() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let setup = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(setup.is_success());
    assert_eq!(setup.changed_count(), 5);

    let mut declined = 0;
    let report = run(&env, &fs, &runner, SetupOptions { assume_yes: false, undo: true }, &mut |_: &Message| {
        declined += 1;
        false
    });
    assert!(report.is_success());
    assert_eq!(declined, 6);
    assert_eq!(report.changed_count(), 0);
    assert!(fs.get(STATE_FILE).is_some());
    assert!(fs.get("/home/tester/.config/xdg-desktop-portal/kde-portals.conf").is_some());
    assert!(!runner.ran("systemctl --user disable --now notihub.service"));

    fs.clear_logs();
    runner.clear_logs();
    let report = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}", report.steps);
    assert_eq!(report.changed_count(), 7);
    assert_eq!(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf"), Some(OLD_PORTAL.to_vec()));
    assert!(!fs.exists(Path::new("/home/tester/.config/xdg-desktop-portal/kde-portals.conf")));
    assert!(!fs.exists(Path::new("/home/tester/.config/autostart/dunst.desktop")));
    assert!(!fs.exists(Path::new(STATE_FILE)));
    assert_eq!(fs.get("/home/tester/.config/notihub-setup/backup/3-portals.conf"), Some(OLD_PORTAL.to_vec()));
    assert_eq!(fs.get("/home/tester/.local/share/notihub/history.json"), Some(b"USER HISTORY\n".to_vec()));
    assert_eq!(fs.get("/etc/xdg/glassosdrc"), Some(OLD_SYSTEM_RC.to_vec()));
    let removals = fs.removals.borrow();
    assert!(removals.iter().any(|path| path.ends_with("kde-portals.conf")));
    assert!(removals.iter().any(|path| path.ends_with("autostart/dunst.desktop")));
    assert!(removals.iter().any(|path| path.ends_with(SETUP_STATE_FILE)));
    assert!(runner.ran("systemctl --user disable --now notihub.service"));
    assert!(runner.ran("systemctl --user enable --now dunst.service"));
    assert!(runner.ran("kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled true"));
    assert!(runner.ran("systemctl --user restart xdg-desktop-portal.service"));
    assert!(!runner.commands().iter().any(|command| command.contains("glassosd")));
    for write in fs.writes.borrow().iter() {
        assert!(write.starts_with(CONFIG_DIR), "undo wrote outside config: {}", write.display());
    }
    let again = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(again.is_success());
    assert_eq!(again.changed_count(), 0);
    assert!(again.steps[0].message.render(Lang::En).contains("Nothing to undo"));
}

#[test]
fn setup_state_write_failure_rolls_back_every_step() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    fs.fail_atomic(STATE_FILE);

    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!report.is_success());
    assert_eq!(report.changed_count(), 0);
    assert!(report.failed_count() >= 4, "steps: {:?}", report.steps);
    assert!(!fs.exists(Path::new(STATE_FILE)));

    // Unit, autostart, portal, Plasma and service changes are all undone.
    assert!(runner.ran("systemctl --user disable --now dunst.service"));
    assert!(runner.ran("systemctl --user enable --now dunst.service"));
    assert!(!fs.exists(Path::new("/home/tester/.config/autostart/dunst.desktop")));
    assert_eq!(
        fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf"),
        Some(OLD_PORTAL.to_vec())
    );
    assert!(!fs.exists(Path::new("/home/tester/.config/notihub-setup/backup/1-portals.conf")));
    let commands = runner.commands();
    assert!(commands.contains(
        &"kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled false".to_string()
    ));
    assert!(commands.contains(
        &"kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled true".to_string()
    ));
    assert!(runner.ran("systemctl --user enable --now notihub.service"));
    assert!(runner.ran("systemctl --user disable --now notihub.service"));
}

#[test]
fn setup_state_write_failure_keeps_existing_state_file() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let first = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(first.is_success());
    let original = fs.get(STATE_FILE).expect("state file written by setup");
    fs.clear_logs();
    runner.clear_logs();
    fs.fail_atomic(STATE_FILE);

    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!report.is_success());
    assert_eq!(report.failed_count(), 3, "steps: {:?}", report.steps);
    assert_eq!(fs.get(STATE_FILE), Some(original));
    assert!(runner.ran("systemctl --user disable --now dunst.service"));
    assert!(runner.ran("systemctl --user enable --now dunst.service"));
    assert!(runner.ran("kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled false"));
    assert!(runner.ran("kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled true"));
    assert!(runner.ran("systemctl --user enable --now notihub.service"));
    assert!(runner.ran("systemctl --user disable --now notihub.service"));
}

#[test]
fn undo_disables_service_without_stopping_when_it_was_already_active() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    runner.ok("systemctl", &["--user", "is-active", "notihub.service"], "active\n");
    let setup = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(setup.is_success(), "steps: {:?}", setup.steps);
    let state = String::from_utf8(fs.get(STATE_FILE).unwrap()).unwrap();
    assert!(state.contains("\"was_active\": true"), "{state}");

    runner.clear_logs();
    let report = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}", report.steps);
    let commands = runner.commands();
    assert!(commands.contains(&"systemctl --user disable notihub.service".to_string()));
    assert!(!runner.ran("disable --now notihub.service"));
    assert!(report
        .steps
        .iter()
        .any(|step| step.message.render(Lang::En).contains("notihub.service disabled and left running")));
    assert!(!fs.exists(Path::new(STATE_FILE)));
}

#[test]
fn setup_never_stops_legacy_glassosd_and_warns() {
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    env.data_search_dirs = vec![PathBuf::from(DATA_DIR), PathBuf::from("/usr/share")];
    let fs = MemFs::new();
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    fs.put("/etc/xdg/glassosdrc", OLD_SYSTEM_RC);
    let runner = TestRunner::new();
    runner.ok("busctl", &BUSCTL_ARGS, "u 7\n");
    runner.ok("ps", &["-o", "comm=", "-p", "7"], "glassosd\n");
    runner.ok("systemctl", &["--user", "is-enabled", "notihub.service"], "enabled\n");
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}, aborted: {:?}", report.steps, report.aborted);
    assert!(report.steps.iter().any(|step| step.id == "daemon" && step.message.render(Lang::En).contains("legacy glassosd daemon")));
    assert!(!runner.commands().iter().any(|command| command.contains("glassosd")));
    assert!(!runner.ran("dunst.service"));
    assert!(!runner.ran("systemctl --user enable --now notihub.service"));
    assert!(runner.ran("systemctl --user restart notihub.service"));
    assert_eq!(report.changed_count(), 2);
    assert!(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf").is_some());
    assert!(fs.get("/home/tester/.config/xdg-desktop-portal/sway-portals.conf").is_some());
    assert_eq!(fs.get("/etc/xdg/glassosdrc"), Some(OLD_SYSTEM_RC.to_vec()));
    for write in fs.writes.borrow().iter() {
        assert!(write.starts_with(CONFIG_DIR), "write outside config: {}", write.display());
        assert!(!write.to_string_lossy().contains("glassosd"));
    }
    assert!(report.notes.iter().any(|note| note.render(Lang::En).contains("Keybindings")));
    assert!(step_status(&report, "plasma-osd").contains(&&StepStatus::Skipped));
}

#[test]
fn setup_aborts_on_x11_or_corrupt_state() {
    let mut env = full_env();
    env.session = "x11".to_string();
    let fs = MemFs::new();
    let runner = TestRunner::new();
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.aborted.is_some());
    assert!(report.aborted.as_ref().unwrap().render(Lang::En).contains("not a Wayland session"));
    assert!(fs.writes.borrow().is_empty());
    assert!(runner.commands().is_empty());

    let env = full_env();
    let fs = MemFs::new();
    fs.put(STATE_FILE, b"{not json");
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.aborted.is_some());
    assert!(report.aborted.as_ref().unwrap().render(Lang::En).contains("Could not read setup state"));
    assert!(fs.writes.borrow().is_empty());
    assert_eq!(fs.get(STATE_FILE), Some(b"{not json".to_vec()));
}

#[test]
fn setup_skips_portal_when_already_routed() {
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    let fs = MemFs::new();
    let already = b"[preferred]\norg.freedesktop.impl.portal.Notification=notihub\n".to_vec();
    fs.put("/home/tester/.config/xdg-desktop-portal/portals.conf", &already);
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    let runner = TestRunner::new();
    runner.fail("systemctl", &["--user", "is-enabled", "notihub.service"], "disabled\n", "");
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}", report.steps);
    assert!(step_status(&report, "portal").contains(&&StepStatus::AlreadyDone));
    assert!(!runner.ran("systemctl --user restart xdg-desktop-portal.service"));
    assert_eq!(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf"), Some(already));
    assert!(!fs.exists(Path::new("/home/tester/.config/xdg-desktop-portal/sway-portals.conf")));
    let writes = fs.writes.borrow();
    assert_eq!(writes.len(), 1);
    assert!(writes[0].ends_with(SETUP_STATE_FILE));
}

#[test]
fn setup_disables_existing_user_autostart_and_backs_it_up() {
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    let fs = MemFs::new();
    let autostart = "/home/tester/.config/autostart/dunst.desktop";
    let original = b"[Desktop Entry]\nType=Application\nName=dunst\nExec=dunst\nHidden=false\nX-GNOME-Autostart-enabled=true\n";
    fs.put(autostart, original);
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    fs.put(
        "/home/tester/.config/xdg-desktop-portal/portals.conf",
        b"[preferred]\norg.freedesktop.impl.portal.Notification=notihub\n",
    );
    let runner = TestRunner::new();
    runner.ok("systemctl", &["--user", "is-enabled", "notihub.service"], "enabled\n");

    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}, aborted: {:?}", report.steps, report.aborted);
    assert_eq!(fs.get("/home/tester/.config/notihub-setup/backup/1-dunst.desktop"), Some(original.to_vec()));
    let updated = String::from_utf8(fs.get(autostart).unwrap()).unwrap();
    assert!(updated.contains("Name=dunst"));
    assert!(updated.contains("Exec=dunst"));
    assert!(!updated.contains("Hidden=false"));
    assert!(updated.contains("Hidden=true"));
    assert!(updated.contains("X-GNOME-Autostart-enabled=false"));
    // Autostart change plus the already-enabled service restart.
    assert_eq!(report.changed_count(), 2);
    assert!(!runner.ran("systemctl --user enable"));
}

#[test]
fn undo_without_state_is_a_noop_and_cleans_empty_state() {
    let env = full_env();
    let fs = MemFs::new();
    let runner = TestRunner::new();
    let report = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success());
    assert!(report.steps[0].message.render(Lang::En).contains("Nothing to undo"));
    assert!(fs.writes.borrow().is_empty());
    assert!(fs.removals.borrow().is_empty());
    assert!(runner.commands().is_empty());

    fs.put(STATE_FILE, b"{}");
    let report = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success());
    assert!(!fs.exists(Path::new(STATE_FILE)));
    assert!(!runner.commands().iter().any(|command| command.contains("systemctl")));
}

#[test]
fn setup_options_messages_and_portal_helpers() {
    assert_eq!(SetupOptions::parse_args(["--yes"]).unwrap(), SetupOptions { assume_yes: true, undo: false });
    assert_eq!(SetupOptions::parse_args(["--undo"]).unwrap(), SetupOptions { assume_yes: false, undo: true });
    assert_eq!(SetupOptions::parse_args(["--yes", "--undo"]).unwrap(), SetupOptions { assume_yes: true, undo: true });
    assert_eq!(SetupOptions::parse_args(Vec::<&str>::new()).unwrap(), SetupOptions::default());
    let err = SetupOptions::parse_args(["--bogus"]).unwrap_err();
    assert_eq!(err.render(Lang::En), "Unknown option: --bogus");
    assert!(err.render(Lang::ZhCn).contains("未知选项"));
    let msg = Message::new("%1 of %2", ["1", "2"]);
    assert_eq!(msg.render(Lang::En), "1 of 2");
    assert_eq!(Message::plain("Portal notifications now route to notiHub").render(Lang::ZhCn), "门户通知现已路由到 notiHub");
    assert!(Message::new("Could not read setup state: %1", ["boom"]).render(Lang::ZhCn).starts_with("无法读取"));

    let contents = portal_conf_contents("kde");
    assert!(contents.contains("[preferred]"));
    assert!(contents.contains("default=kde"));
    assert!(contents.contains("org.freedesktop.impl.portal.Notification=notihub"));
    assert!(contents.contains("notihub-setup"));
    let sway = portal_conf_contents("sway");
    assert!(sway.contains("default=sway"));
    assert_eq!(portal_conf_notification_backend(&contents).as_deref(), Some("notihub"));
    assert_eq!(portal_conf_notification_backend("[preferred]\norg.freedesktop.impl.portal.Notification = gtk, glassosd ; x\n").as_deref(), Some("gtk, glassosd ; x"));
    assert_eq!(portal_conf_notification_backend("[preferred]\norg.freedesktop.impl.portal.Notification=notihub;glassosd # comment\n").as_deref(), Some("notihub;glassosd"));
    assert_eq!(portal_conf_notification_backend("# org.freedesktop.impl.portal.Notification=glassosd\n").as_deref(), None);
    assert_eq!(portal_conf_notification_backend("").as_deref(), None);
    assert_eq!(PORTAL_INTERFACE_KEY, "org.freedesktop.impl.portal.Notification");
}

#[test]
fn setup_recognizes_notihub_in_multi_backend_portal_config() {
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    let fs = MemFs::new();
    let multi = b"[preferred]\norg.freedesktop.impl.portal.Notification=notihub;glassosd\n".to_vec();
    fs.put("/home/tester/.config/xdg-desktop-portal/portals.conf", &multi);
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    let runner = TestRunner::new();
    runner.ok("systemctl", &["--user", "is-enabled", "notihub.service"], "enabled\n");

    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}", report.steps);
    assert!(step_status(&report, "portal").contains(&&StepStatus::AlreadyDone), "steps: {:?}", report.steps);
    let written = String::from_utf8(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf").unwrap()).unwrap();
    assert_eq!(written.as_bytes(), multi.as_slice(), "multi-backend config must be left intact");
    assert!(!runner.ran("restart xdg-desktop-portal.service"));
}

#[test]
fn setup_preserves_other_backends_when_adding_notihub() {
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    let fs = MemFs::new();
    let original = b"[preferred]\norg.freedesktop.impl.portal.Notification=gtk;glassosd\n".to_vec();
    fs.put("/home/tester/.config/xdg-desktop-portal/portals.conf", &original);
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    let runner = TestRunner::new();
    runner.ok("systemctl", &["--user", "is-enabled", "notihub.service"], "enabled\n");

    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(report.is_success(), "steps: {:?}", report.steps);
    assert!(step_status(&report, "portal").contains(&&StepStatus::Changed));
    let written = String::from_utf8(fs.get("/home/tester/.config/xdg-desktop-portal/portals.conf").unwrap()).unwrap();
    assert!(written.contains("Notification=notihub;gtk;glassosd\n"), "{written}");
    let sway = String::from_utf8(fs.get("/home/tester/.config/xdg-desktop-portal/sway-portals.conf").unwrap()).unwrap();
    assert!(sway.contains("Notification=notihub;gtk;glassosd\n"), "{sway}");
}

#[test]
fn setup_retries_portal_restart_after_previous_failure() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let portal = "/home/tester/.config/xdg-desktop-portal/portals.conf";
    runner.fail(
        "systemctl",
        &["--user", "restart", "xdg-desktop-portal.service"],
        "",
        "restart failed",
    );
    let first = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!first.is_success(), "first run must fail");
    assert!(step_status(&first, "portal").iter().any(|status| matches!(status, StepStatus::Failed(_))), "steps: {:?}", first.steps);
    let written = fs.get(portal).expect("portal config written before restart");
    assert!(String::from_utf8(written.clone()).unwrap().contains("Notification=notihub"));
    let state = String::from_utf8(fs.get(STATE_FILE).expect("state file")).unwrap();
    assert!(state.contains("portal_restart_pending"), "state must remember the unfinished restart: {state}");

    runner.ok("systemctl", &["--user", "restart", "xdg-desktop-portal.service"], "");
    fs.clear_logs();
    runner.clear_logs();
    let second = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(second.is_success(), "retry must succeed, steps: {:?}, aborted: {:?}", second.steps, second.aborted);
    assert!(step_status(&second, "portal").contains(&&StepStatus::Changed), "steps: {:?}", second.steps);
    assert!(runner.ran("systemctl --user restart notihub.service"));
    assert!(runner.ran("sleep 1"));
    assert!(runner.ran("systemctl --user restart xdg-desktop-portal.service"));
    assert_eq!(fs.get(portal), Some(written), "retry must not rewrite the already written portal config");
    assert!(!fs.writes.borrow().iter().any(|path| path == Path::new(portal)), "portal config was rewritten");

    fs.clear_logs();
    runner.clear_logs();
    let third = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(third.is_success(), "steps: {:?}", third.steps);
    assert!(step_status(&third, "portal").contains(&&StepStatus::AlreadyDone), "steps: {:?}", third.steps);
    assert!(!runner.ran("restart xdg-desktop-portal.service"));
    assert!(!runner.ran("sleep 1"));
}

#[test]
fn setup_reports_restart_failures_as_failed_steps() {
    for (program, args) in [
        ("systemctl", vec!["--user", "restart", "notihub.service"]),
        ("systemctl", vec!["--user", "restart", "xdg-desktop-portal.service"]),
        ("sleep", vec!["1"]),
    ] {
        let env = full_env();
        let fs = full_fs();
        let runner = full_runner();
        runner.fail(program, &args, "", "restart failed");
        let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
        assert!(!report.is_success(), "restart failure must fail setup");
        assert!(step_status(&report, "portal").iter().any(|status| matches!(status, StepStatus::Failed(_))), "steps: {:?}", report.steps);
        assert!(!step_status(&report, "portal").contains(&&StepStatus::Changed));
        let failed = report.steps.iter().find(|step| step.id == "portal" && matches!(step.status, StepStatus::Failed(_))).unwrap();
        assert!(failed.message.render(Lang::En).contains("restart failed"), "{}", failed.message.render(Lang::En));
        assert!(failed.message.render(Lang::En).contains("notihub-setup"), "{}", failed.message.render(Lang::En));
    }
}

#[test]
fn setup_cleans_up_backup_when_portal_or_autostart_write_fails() {
    // Portal write failure after the backup was created.
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let portal = "/home/tester/.config/xdg-desktop-portal/portals.conf";
    fs.fail_write(portal);
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!report.is_success());
    assert!(step_status(&report, "portal").iter().any(|status| matches!(status, StepStatus::Failed(_))));
    assert_eq!(fs.get(portal), Some(OLD_PORTAL.to_vec()));
    assert!(fs.files.borrow().keys().all(|path| !(path.starts_with(CONFIG_DIR)
        && path.to_string_lossy().contains("notihub-setup/backup")
        && path.to_string_lossy().ends_with("portals.conf"))));
    let state = String::from_utf8(fs.get(STATE_FILE).unwrap_or_default()).unwrap_or_default();
    assert!(!state.contains("portal_file"), "state must not record failed portal write: {state}");

    // Autostart write failure after the backup was created.
    let mut env = full_env();
    env.desktop = "Sway".to_string();
    let fs = MemFs::new();
    let autostart = "/home/tester/.config/autostart/dunst.desktop";
    let original = b"[Desktop Entry]\nType=Application\nName=dunst\nExec=dunst\n";
    fs.put(autostart, original);
    fs.put("/usr/share/xdg-desktop-portal/portals/notihub.portal", b"portal\n");
    fs.put(
        "/home/tester/.config/xdg-desktop-portal/portals.conf",
        b"[preferred]\norg.freedesktop.impl.portal.Notification=notihub\n",
    );
    fs.fail_write(autostart);
    let runner = TestRunner::new();
    runner.ok("systemctl", &["--user", "is-enabled", "notihub.service"], "enabled\n");
    let report = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!report.is_success());
    assert!(step_status(&report, "autostart").iter().any(|status| matches!(status, StepStatus::Failed(_))));
    assert_eq!(fs.get(autostart), Some(original.to_vec()));
    assert!(fs.files.borrow().keys().all(|path| !(path.starts_with(CONFIG_DIR)
        && path.to_string_lossy().contains("notihub-setup/backup")
        && path.to_string_lossy().ends_with("dunst.desktop"))));
    let state = String::from_utf8(fs.get(STATE_FILE).unwrap_or_default()).unwrap_or_default();
    assert!(!state.contains("autostart"), "state must not record failed autostart write: {state}");
}

#[test]
fn setup_atomic_writes_preserve_existing_mode_and_create_new_files_0600() {
    let tmp = tempfile::tempdir().unwrap();
    let existing = tmp.path().join("existing.conf");
    fs::write(&existing, b"old").unwrap();
    fs::set_permissions(&existing, fs::Permissions::from_mode(0o640)).unwrap();
    SystemFs.write_atomic(&existing, b"new").unwrap();
    assert_eq!(fs::read(&existing).unwrap(), b"new");
    assert_eq!(fs::metadata(&existing).unwrap().permissions().mode() & 0o777, 0o640);

    let fresh = tmp.path().join("fresh.state");
    SystemFs.write_atomic(&fresh, b"state").unwrap();
    assert_eq!(fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);

    let backup = tmp.path().join("backup.bin");
    SystemFs.write(&backup, b"secret").unwrap();
    assert_eq!(fs::metadata(&backup).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn undo_refuses_to_overwrite_a_file_modified_after_setup() {
    let env = full_env();
    let fs = full_fs();
    let runner = full_runner();
    let setup = run_setup(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(setup.is_success(), "steps: {:?}", setup.steps);

    let portal = "/home/tester/.config/xdg-desktop-portal/portals.conf";
    let user_edit = b"[preferred]\norg.freedesktop.impl.portal.Notification=gtk\n# user edit\n".to_vec();
    fs.put(portal, &user_edit);
    fs.clear_logs();
    runner.clear_logs();
    let report = run_undo(&env, &fs, &runner, true, &mut |_: &Message| panic!("assume_yes prompted"));
    assert!(!report.is_success());
    assert!(step_status(&report, "undo-portal").iter().any(|status| matches!(status, StepStatus::Failed(_))), "steps: {:?}", report.steps);
    assert_eq!(fs.get(portal), Some(user_edit), "conflicting file must not be overwritten");
    assert!(fs.exists(Path::new(STATE_FILE)), "failed entry must remain for retry");
    let state = String::from_utf8(fs.get(STATE_FILE).unwrap()).unwrap();
    assert!(state.contains("portal_file"), "portal entry must remain in state: {state}");
}
