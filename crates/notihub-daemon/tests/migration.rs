// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup migration: legacy files are copied once, never overwritten,
//! old paths stay untouched, failures do not block the daemon, and logs never
//! contain notification bodies or rule commands.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

use common::*;
use notihub_daemon::Daemon;

/// Serialises tests in this binary that mutate process-wide XDG variables.
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn set_env(env: &TestEnv) {
    std::env::set_var("HOME", &env.home);
    std::env::set_var("XDG_CONFIG_HOME", &env.config_home);
    std::env::set_var("XDG_DATA_HOME", &env.data_home);
    std::env::set_var("XDG_CACHE_HOME", &env.cache_home);
    std::env::set_var("XDG_RUNTIME_DIR", &env.runtime);
    std::env::remove_var("NOTIHUB_CONFIG");
    std::env::remove_var("NOTIHUB_LOG");
}

fn write(path: &std::path::Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

#[tokio::test]
async fn startup_migrates_copies_once_and_does_not_log_private_content() {
    let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Both scenarios live in one test so process-wide XDG variables stay
    // isolated from every other integration test binary.
    let env = TestEnv::new("migrate");
    set_env(&env);
    let bus = TestBus::start(&env);
    let old_config = env.config_home.join("glassosdrc");
    let old_fonts = env.config_home.join("glassosd").join("fonts.json");
    let old_cfg_theme = env.config_home.join("glassosd").join("themes").join("a.json");
    let old_data_theme = env.data_home.join("glassosd").join("themes").join("b.json");
    let old_history = env.data_home.join("glassosd").join("history.json");
    let old_snooze = env.data_home.join("glassosd").join("snoozed.json");
    let config_text = "[Notifications]\nTimeout=5000\n\n[Rule leak]\nappname=RuleApp\nrun=/bin/true SECRET_RULE_ARG\n";
    write(&old_config, config_text);
    write(&old_fonts, "{\"family\":\"Test Sans\"}");
    write(&old_cfg_theme, "{\"name\":\"cfg-theme\"}");
    write(&old_data_theme, "{\"name\":\"data-theme\"}");
    write(&old_history, "[]");
    write(&old_snooze, "[]");

    let log_path = env.root.join("notihub.log");
    let mut cfg = daemon_config(&env, &bus, false);
    cfg.migrate = true;
    cfg.log_to_file = true;
    cfg.log_path = Some(log_path.clone());

    let mut daemon = Daemon::start(cfg).expect("daemon starts after migration");
    let handle = daemon.handle();
    assert!(handle.is_ready());

    // New locations contain the legacy data.
    assert_eq!(fs::read_to_string(env.config_file()).unwrap(), config_text);
    assert_eq!(fs::read_to_string(env.config_home.join("notihub/fonts.json")).unwrap(), "{\"family\":\"Test Sans\"}");
    assert_eq!(fs::read_to_string(env.config_home.join("notihub/themes/a.json")).unwrap(), "{\"name\":\"cfg-theme\"}");
    assert_eq!(fs::read_to_string(env.data_home.join("notihub/themes/b.json")).unwrap(), "{\"name\":\"data-theme\"}");
    assert_eq!(fs::read_to_string(env.history_file()).unwrap(), "[]");
    assert_eq!(fs::read_to_string(env.data_home.join("notihub/snoozed.json")).unwrap(), "[]");
    // Old locations remain untouched (read-only migration).
    for p in [&old_config, &old_fonts, &old_cfg_theme, &old_data_theme, &old_history, &old_snooze] {
        assert!(p.exists(), "old path removed: {}", p.display());
    }

    let log1 = fs::read_to_string(&log_path).unwrap();
    assert!(log1.contains("migration:"), "migration summary missing from log:\n{log1}");
    assert!(log1.contains("6 migrated"), "expected six migrated items:\n{log1}");
    assert!(log1.contains("0 failed"), "unexpected migration failure:\n{log1}");

    // Send a notification with a distinctive private body; it must never reach
    // the log file (neither body nor rule command arguments).
    let conn = connect(&bus).await;
    let secret = "TOP-SECRET-NOTIFICATION-BODY-9f3a";
    let msg = call_ok(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        &("RuleApp", 0u32, "", "Summary", secret, Vec::<&str>::new(), std::collections::HashMap::<&str, zbus::zvariant::Value>::new(), 5000i32),
    )
    .await;
    let id: u32 = msg.body().deserialize().unwrap();
    assert!(id > 0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !handle.snapshot().notifications.iter().any(|n| n.id == id) {
        if std::time::Instant::now() > deadline {
            panic!("notification was not displayed");
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    drop(conn);
    daemon.shutdown();

    let log1 = fs::read_to_string(&log_path).unwrap();
    assert!(!log1.contains(secret), "notification body leaked into log:\n{log1}");
    assert!(!log1.contains("SECRET_RULE_ARG"), "rule command leaked into log:\n{log1}");
    assert!(!log1.contains("Timeout=5000"), "config content leaked into log:\n{log1}");

    // Second daemon: legacy config is unreadable (a directory). Startup must
    // continue, and the log must report the failed item without file content.
    let env2 = TestEnv::new("migrate-fail");
    set_env(&env2);
    let bus2 = TestBus::start(&env2);
    let broken = env2.config_home.join("glassosdrc");
    fs::create_dir_all(&broken).unwrap();
    // Make the directory unreadable so even a privileged user sees EACCES.
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o000)).unwrap();
    let mut cfg2 = daemon_config(&env2, &bus2, false);
    cfg2.migrate = true;
    cfg2.log_to_file = true;
    cfg2.log_path = Some(env2.root.join("notihub.log"));
    let mut daemon2 = Daemon::start(cfg2).expect("migration failure must not block startup");
    let handle2 = daemon2.handle();
    assert!(handle2.is_ready());
    let conn2 = connect(&bus2).await;
    let info = call_ok(
        &conn2,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "GetServerInformation",
        &(),
    )
    .await;
    let (app, vendor, version, spec): (String, String, String, String) = info.body().deserialize().unwrap();
    assert_eq!(
        (app.as_str(), vendor.as_str(), version.as_str(), spec.as_str()),
        (
            "notiHub",
            "notihub",
            notihub_core::VERSION,
            notihub_daemon::dbus_notify::NOTIF_SPEC_VERSION
        )
    );
    drop(conn2);
    daemon2.shutdown();
    let _ = fs::set_permissions(&broken, fs::Permissions::from_mode(0o755));

    // The second daemon re-initialises the logger with its own isolated log
    // path, so diagnostics never leak into the first scenario's log.
    let log2_path = env2.root.join("notihub.log");
    let log2 = fs::read_to_string(&log2_path).unwrap();
    assert!(log2.contains("migration failed:"), "failed item not logged:\n{log2}");
    assert!(log2.contains("glassosdrc"), "failed path not logged:\n{log2}");
    assert!(!log2.contains("migration: 6 migrated"), "second scenario reused first log:\n{log2}");
}
