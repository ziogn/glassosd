//! One-time, non-destructive migration of legacy glassosd user data.
//!
//! Migration only *reads* the old files and copies them byte-for-byte to the
//! notiHub locations. Old files are never deleted or modified, existing
//! destinations are never overwritten, and one failing file does not stop
//! the rest. Files outside the PRD mapping (notably `/etc/xdg/glassosdrc`,
//! `/usr/share/glassosd/themes` and legacy `portals.conf` files) are only
//! reported by the read-only legacy checks and are never copied or written.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::i18n::{self, Lang};
use crate::paths;

/// Extension accepted inside legacy theme directories.
pub const THEME_FILE_EXTENSION: &str = "json";

/// Logical kind of a migrated item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MigrationKind {
    /// `~/.config/glassosdrc` -> `~/.config/notihubrc`.
    Config,
    /// `~/.config/glassosd/fonts.json` -> `~/.config/notihub/fonts.json`.
    Fonts,
    /// `~/.config/glassosd/themes/*.json` -> `~/.config/notihub/themes/`.
    UserConfigThemes,
    /// `~/.local/share/glassosd/themes/*.json` -> `~/.local/share/notihub/themes/`.
    UserDataThemes,
    /// `~/.local/share/glassosd/history.json` -> `~/.local/share/notihub/history.json`.
    History,
    /// `~/.local/share/glassosd/snoozed.json` -> `~/.local/share/notihub/snoozed.json`.
    Snooze,
}

impl MigrationKind {
    pub fn id(self) -> &'static str {
        match self {
            MigrationKind::Config => "config",
            MigrationKind::Fonts => "fonts",
            MigrationKind::UserConfigThemes => "config-themes",
            MigrationKind::UserDataThemes => "data-themes",
            MigrationKind::History => "history",
            MigrationKind::Snooze => "snooze",
        }
    }

    /// Whether the mapped source is a directory of `*.json` files.
    pub fn is_directory(self) -> bool {
        matches!(self, MigrationKind::UserConfigThemes | MigrationKind::UserDataThemes)
    }
}

/// One source -> destination rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSpec {
    pub kind: MigrationKind,
    pub source: PathBuf,
    pub destination: PathBuf,
    pub directory: bool,
}

/// Injectable config/data roots. In production source and target roots are
/// the same XDG directories; tests point them at temporary directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationLayout {
    pub source_config_home: PathBuf,
    pub source_data_home: PathBuf,
    pub target_config_home: PathBuf,
    pub target_data_home: PathBuf,
}

impl MigrationLayout {
    pub fn new(
        source_config_home: impl Into<PathBuf>,
        source_data_home: impl Into<PathBuf>,
        target_config_home: impl Into<PathBuf>,
        target_data_home: impl Into<PathBuf>,
    ) -> Self {
        Self {
            source_config_home: source_config_home.into(),
            source_data_home: source_data_home.into(),
            target_config_home: target_config_home.into(),
            target_data_home: target_data_home.into(),
        }
    }

    /// Same-directory layout for the current user.
    pub fn current() -> Self {
        let xdg = paths::XdgPaths::from_env();
        Self::new(
            xdg.config_home.clone(),
            xdg.data_home.clone(),
            xdg.config_home,
            xdg.data_home,
        )
    }

    /// The six legacy mappings from PRD section 7.4, in report order.
    pub fn specs(&self) -> Vec<MigrationSpec> {
        let old_config_dir = self.source_config_home.join("glassosd");
        let old_data_dir = self.source_data_home.join("glassosd");
        let new_config_dir = self.target_config_home.join("notihub");
        let new_data_dir = self.target_data_home.join("notihub");
        vec![
            MigrationSpec {
                kind: MigrationKind::Config,
                source: self.source_config_home.join("glassosdrc"),
                destination: self.target_config_home.join("notihubrc"),
                directory: false,
            },
            MigrationSpec {
                kind: MigrationKind::Fonts,
                source: old_config_dir.join("fonts.json"),
                destination: new_config_dir.join("fonts.json"),
                directory: false,
            },
            MigrationSpec {
                kind: MigrationKind::UserConfigThemes,
                source: old_config_dir.join("themes"),
                destination: new_config_dir.join("themes"),
                directory: true,
            },
            MigrationSpec {
                kind: MigrationKind::UserDataThemes,
                source: old_data_dir.join("themes"),
                destination: new_data_dir.join("themes"),
                directory: true,
            },
            MigrationSpec {
                kind: MigrationKind::History,
                source: old_data_dir.join("history.json"),
                destination: new_data_dir.join("history.json"),
                directory: false,
            },
            MigrationSpec {
                kind: MigrationKind::Snooze,
                source: old_data_dir.join("snoozed.json"),
                destination: new_data_dir.join("snoozed.json"),
                directory: false,
            },
        ]
    }
}

/// Result for one migrated/checked item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationStatus {
    /// Copied byte-for-byte (including permissions).
    Migrated,
    /// Destination existed already; it was left untouched.
    SkippedExisting,
    /// Not a recognized migratable file (e.g. symlink, non-JSON) or a
    /// themes directory that is itself a symlink; reason is a diagnostic.
    SkippedUnrecognized(String),
    /// Legacy source does not exist. This is a normal outcome.
    Missing,
    /// The source could not be read or the destination could not be written;
    /// the reason is a diagnostic. Other items continue.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationItemReport {
    pub kind: MigrationKind,
    pub source: PathBuf,
    pub destination: PathBuf,
    pub status: MigrationStatus,
}

/// Counts used for the migration log line and summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MigrationSummary {
    pub migrated: usize,
    /// Destination already existed.
    pub skipped: usize,
    pub failed: usize,
    /// Unrecognized/unmigratable files (symlinks, non-JSON, non-regular).
    pub ignored: usize,
    pub missing: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub items: Vec<MigrationItemReport>,
}

impl MigrationReport {
    pub fn summary(&self) -> MigrationSummary {
        let mut s = MigrationSummary::default();
        for item in &self.items {
            match &item.status {
                MigrationStatus::Migrated => s.migrated += 1,
                MigrationStatus::SkippedExisting => s.skipped += 1,
                MigrationStatus::SkippedUnrecognized(_) => s.ignored += 1,
                MigrationStatus::Missing => s.missing += 1,
                MigrationStatus::Failed(_) => s.failed += 1,
            }
        }
        s
    }

    pub fn had_failures(&self) -> bool {
        self.items.iter().any(|item| matches!(item.status, MigrationStatus::Failed(_)))
    }

    /// Localized one-line summary: migrated, skipped, failed, ignored.
    pub fn summary_message(&self, lang: Lang) -> String {
        let s = self.summary();
        let migrated = s.migrated.to_string();
        let skipped = s.skipped.to_string();
        let failed = s.failed.to_string();
        let ignored = s.ignored.to_string();
        i18n::lookupf(
            lang,
            "Migration complete: %1 migrated, %2 skipped, %3 failed, %4 ignored.",
            &[&migrated, &skipped, &failed, &ignored],
        )
    }
}

/// Run the full one-time migration and log a per-item diagnostic plus the
/// summary. The old files are only ever opened for reading.
pub fn migrate(layout: &MigrationLayout) -> MigrationReport {
    let mut report = MigrationReport::default();
    log::info!("notihub: starting legacy data migration");
    for spec in layout.specs() {
        if spec.directory {
            migrate_directory(&spec, &mut report);
        } else {
            let item = migrate_file(spec.kind, &spec.source, &spec.destination);
            log_item(&item);
            report.items.push(item);
        }
    }
    let s = report.summary();
    log::info!(
        "notihub migration: {} migrated, {} skipped, {} failed, {} ignored, {} missing",
        s.migrated,
        s.skipped,
        s.failed,
        s.ignored,
        s.missing
    );
    report
}

/// Migrate using the current XDG locations.
pub fn migrate_current() -> MigrationReport {
    migrate(&MigrationLayout::current())
}

fn log_item(item: &MigrationItemReport) {
    let source = item.source.display();
    let destination = item.destination.display();
    match &item.status {
        MigrationStatus::Migrated => log::info!("migrated {} -> {}", source, destination),
        MigrationStatus::SkippedExisting => {
            log::info!("skipped {}: destination already exists", source)
        }
        MigrationStatus::SkippedUnrecognized(reason) => {
            log::warn!("ignored {}: {}", source, reason)
        }
        MigrationStatus::Missing => log::debug!("no legacy file at {}", source),
        MigrationStatus::Failed(reason) => {
            log::error!("failed to migrate {}: {}", source, reason)
        }
    }
}

fn migrate_directory(spec: &MigrationSpec, report: &mut MigrationReport) {
    let dir_meta = match fs::symlink_metadata(&spec.source) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: spec.source.clone(),
                destination: spec.destination.clone(),
                status: MigrationStatus::Missing,
            };
            log_item(&item);
            report.items.push(item);
            return;
        }
        Err(e) => {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: spec.source.clone(),
                destination: spec.destination.clone(),
                status: MigrationStatus::Failed(format!("Could not inspect source: {e}")),
            };
            log_item(&item);
            report.items.push(item);
            return;
        }
    };
    if dir_meta.file_type().is_symlink() {
        let item = MigrationItemReport {
            kind: spec.kind,
            source: spec.source.clone(),
            destination: spec.destination.clone(),
            status: MigrationStatus::SkippedUnrecognized(
                "Source themes directory is a symbolic link".to_string(),
            ),
        };
        log_item(&item);
        report.items.push(item);
        return;
    }
    if !dir_meta.is_dir() {
        let item = MigrationItemReport {
            kind: spec.kind,
            source: spec.source.clone(),
            destination: spec.destination.clone(),
            status: MigrationStatus::Failed("Source themes directory is not a directory".to_string()),
        };
        log_item(&item);
        report.items.push(item);
        return;
    }
    let entries = match fs::read_dir(&spec.source) {
        Ok(entries) => entries,
        Err(e) => {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: spec.source.clone(),
                destination: spec.destination.clone(),
                status: MigrationStatus::Failed(format!("Could not read directory: {e}")),
            };
            log_item(&item);
            report.items.push(item);
            return;
        }
    };
    let mut names: Vec<OsString> = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => names.push(entry.file_name()),
            Err(e) => {
                let item = MigrationItemReport {
                    kind: spec.kind,
                    source: spec.source.clone(),
                    destination: spec.destination.clone(),
                    status: MigrationStatus::Failed(format!("Could not read directory entry: {e}")),
                };
                log_item(&item);
                report.items.push(item);
            }
        }
    }
    names.sort();
    for name in names {
        let src = spec.source.join(&name);
        let dst = spec.destination.join(&name);
        let meta = match fs::symlink_metadata(&src) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                let item = MigrationItemReport {
                    kind: spec.kind,
                    source: src,
                    destination: dst,
                    status: MigrationStatus::Failed(format!("Could not inspect source: {e}")),
                };
                log_item(&item);
                report.items.push(item);
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: src,
                destination: dst,
                status: MigrationStatus::SkippedUnrecognized("Source is a symbolic link".to_string()),
            };
            log_item(&item);
            report.items.push(item);
            continue;
        }
        if !meta.is_file() {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: src,
                destination: dst,
                status: MigrationStatus::SkippedUnrecognized("Source is not a regular file".to_string()),
            };
            log_item(&item);
            report.items.push(item);
            continue;
        }
        if src.extension().and_then(|e| e.to_str()) != Some(THEME_FILE_EXTENSION) {
            let item = MigrationItemReport {
                kind: spec.kind,
                source: src,
                destination: dst,
                status: MigrationStatus::SkippedUnrecognized(
                    "Unrecognized file in themes directory".to_string(),
                ),
            };
            log_item(&item);
            report.items.push(item);
            continue;
        }
        let item = migrate_file(spec.kind, &src, &dst);
        log_item(&item);
        report.items.push(item);
    }
}

/// Copy a single file. Never follows source symlinks, never overwrites an
/// existing destination (even a dangling symlink), preserves mode bits, and
/// cleans up a partially written destination on failure.
fn migrate_file(kind: MigrationKind, source: &Path, destination: &Path) -> MigrationItemReport {
    let status = copy_one(source, destination);
    MigrationItemReport {
        kind,
        source: source.to_path_buf(),
        destination: destination.to_path_buf(),
        status,
    }
}

fn copy_one(source: &Path, destination: &Path) -> MigrationStatus {
    copy_one_impl(source, destination, |_, _| {})
}

/// Shared implementation of `copy_one` with a hook right before the atomic
/// install step, so tests can inspect the staged temporary file and simulate
/// a concurrent writer without changing production behavior.
fn copy_one_impl(
    source: &Path,
    destination: &Path,
    before_install: impl FnOnce(&Path, &Path),
) -> MigrationStatus {
    match fs::symlink_metadata(source) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                // Still report existing destinations as skipped first, so an
                // idempotent re-run is quiet even if the source was replaced.
                return match fs::symlink_metadata(destination) {
                    Ok(_) => MigrationStatus::SkippedExisting,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        MigrationStatus::SkippedUnrecognized("Source is a symbolic link".to_string())
                    }
                    Err(e) => MigrationStatus::Failed(format!("Could not inspect destination: {e}")),
                };
            }
            if !meta.is_file() {
                return match fs::symlink_metadata(destination) {
                    Ok(_) => MigrationStatus::SkippedExisting,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        MigrationStatus::Failed("Source is not a regular file".to_string())
                    }
                    Err(e) => MigrationStatus::Failed(format!("Could not inspect destination: {e}")),
                };
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return MigrationStatus::Missing,
        Err(e) => return MigrationStatus::Failed(format!("Could not inspect source: {e}")),
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => return MigrationStatus::SkippedExisting,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return MigrationStatus::Failed(format!("Could not inspect destination: {e}")),
    }
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return MigrationStatus::Failed(format!("Could not create destination directory: {e}"));
            }
        }
    }
    let src_file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(source)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return MigrationStatus::Missing,
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return MigrationStatus::SkippedUnrecognized("Source is a symbolic link".to_string())
        }
        Err(e) => return MigrationStatus::Failed(format!("Could not read source: {e}")),
    };
    let meta = match src_file.metadata() {
        Ok(meta) => meta,
        Err(e) => return MigrationStatus::Failed(format!("Could not read source metadata: {e}")),
    };
    if !meta.is_file() {
        return MigrationStatus::Failed("Source is not a regular file".to_string());
    }
    let mode = meta.permissions().mode() & 0o7777;
    let mut tmp_path = PathBuf::new();
    let mut dst_file = None;
    let file_name = destination
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| OsString::from("notihub-migrate"));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for attempt in 0..100u32 {
        let mut name = OsString::from(".");
        name.push(&file_name);
        name.push(format!(".tmp.{}.{}.{}.", std::process::id(), nanos, attempt));
        let candidate = destination.with_file_name(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&candidate)
        {
            Ok(file) => {
                tmp_path = candidate;
                dst_file = Some(file);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return MigrationStatus::Failed(format!("Could not create temporary destination file: {e}")),
        }
    }
    let Some(mut dst_file) = dst_file else {
        return MigrationStatus::Failed("Could not allocate a temporary destination file".to_string());
    };
    let copy_result = (|| -> io::Result<()> {
        let mut reader = BufReader::new(&src_file);
        let mut writer = BufWriter::new(&mut dst_file);
        io::copy(&mut reader, &mut writer)?;
        writer.flush()?;
        drop(writer);
        dst_file.sync_all()
    })();
    if let Err(e) = copy_result {
        drop(dst_file);
        let _ = fs::remove_file(&tmp_path);
        return MigrationStatus::Failed(format!("Could not write destination file: {e}"));
    }
    drop(dst_file);
    if let Err(e) = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(mode)) {
        let _ = fs::remove_file(&tmp_path);
        return MigrationStatus::Failed(format!("Could not preserve file permissions: {e}"));
    }
    before_install(&tmp_path, destination);
    // Hard-linking into place is atomic and never overwrites an existing
    // destination, unlike rename(2). Remove the temporary link afterwards.
    match fs::hard_link(&tmp_path, destination) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp_path);
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp_path);
            return MigrationStatus::SkippedExisting;
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return MigrationStatus::Failed(format!("Could not install destination file: {e}"));
        }
    }
    MigrationStatus::Migrated
}

// ---- Read-only legacy notices -------------------------------------------

/// Legacy things that warrant a one-time message. They are detected only;
/// nothing under `/etc` or any old `portals.conf` is ever modified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyNoticeKind {
    /// `/etc/xdg/glassosdrc` exists; tell the user to merge it by hand.
    SystemConfig,
    /// A `portals.conf` still routes notifications to the old backend.
    PortalRouting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyNotice {
    pub kind: LegacyNoticeKind,
    pub path: PathBuf,
}

impl LegacyNotice {
    pub fn message_key(&self) -> &'static str {
        match self.kind {
            LegacyNoticeKind::SystemConfig => {
                "Legacy system configuration was found at %1. Merge your custom settings into /etc/xdg/notihubrc manually."
            }
            LegacyNoticeKind::PortalRouting => {
                "Old portal routing was found in %1. Set org.freedesktop.impl.portal.Notification=notihub or run notihub-setup."
            }
        }
    }

    pub fn message(&self, lang: Lang) -> String {
        let path = self.path.display().to_string();
        i18n::lookupf(lang, self.message_key(), &[&path])
    }
}

/// Whether a `portals.conf` still names the legacy backend for the
/// notification portal interface. Only `#` starts a comment; `;` separates
/// backends and every entry is inspected.
pub fn portals_conf_uses_legacy_backend(contents: &str) -> bool {
    for raw in contents.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "org.freedesktop.impl.portal.Notification" {
            continue;
        }
        let value = value.split('#').next().unwrap_or(value);
        if value
            .split([';', ','])
            .any(|backend| backend.trim() == "glassosd")
        {
            return true;
        }
    }
    false
}

/// Candidate `portals.conf` files in portal lookup order: user config first,
/// then each system portal config directory. `desktop` is the desktop slug
/// (lower-case primary desktop name).
pub fn portal_conf_candidates(
    config_home: &Path,
    desktop: &str,
    system_portal_dirs: &[PathBuf],
) -> Vec<PathBuf> {
    let slug = desktop.trim().to_ascii_lowercase();
    let user_dir = config_home.join("xdg-desktop-portal");
    let mut files: Vec<PathBuf> = Vec::new();
    let mut push = |candidate: PathBuf| {
        if !files.contains(&candidate) {
            files.push(candidate);
        }
    };
    if !slug.is_empty() {
        push(user_dir.join(format!("{slug}-portals.conf")));
    }
    push(user_dir.join("portals.conf"));
    for dir in system_portal_dirs {
        if !slug.is_empty() {
            push(dir.join(format!("{slug}-portals.conf")));
        }
        push(dir.join("portals.conf"));
    }
    files
}

/// Check explicit paths for legacy configuration and portal routing.
pub fn check_legacy_paths(system_config: &Path, portal_files: &[PathBuf]) -> Vec<LegacyNotice> {
    let mut notices = Vec::new();
    if fs::metadata(system_config).map(|m| m.is_file()).unwrap_or(false) {
        notices.push(LegacyNotice {
            kind: LegacyNoticeKind::SystemConfig,
            path: system_config.to_path_buf(),
        });
    }
    let mut seen = Vec::new();
    for file in portal_files {
        if seen.contains(file) {
            continue;
        }
        seen.push(file.clone());
        let Ok(contents) = fs::read_to_string(file) else {
            continue;
        };
        if portals_conf_uses_legacy_backend(&contents) {
            notices.push(LegacyNotice {
                kind: LegacyNoticeKind::PortalRouting,
                path: file.clone(),
            });
        }
    }
    notices
}

/// Check the environment's standard locations. Never writes anything.
pub fn check_legacy_environment(
    config_home: &Path,
    desktop: &str,
    system_portal_dirs: &[PathBuf],
    system_config: &Path,
) -> Vec<LegacyNotice> {
    let candidates = portal_conf_candidates(config_home, desktop, system_portal_dirs);
    check_legacy_paths(system_config, &candidates)
}

/// Detect legacy notices using the current XDG environment and desktop.
pub fn current_legacy_notices() -> Vec<LegacyNotice> {
    let xdg = paths::XdgPaths::from_env();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let slug = desktop
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let mut system_portal_dirs = vec![PathBuf::from("/etc/xdg-desktop-portal")];
    for dir in &xdg.data_dirs {
        system_portal_dirs.push(dir.join("xdg-desktop-portal"));
    }
    let system_config = xdg.old_system_config_file();
    check_legacy_environment(&xdg.config_home, &slug, &system_portal_dirs, &system_config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn copy_one_stages_atomically_and_never_overwrites_a_concurrent_writer() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let destination = dir.path().join("destination");
        fs::write(&source, b"payload").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();

        let mut hook_ran = false;
        let status = copy_one_impl(&source, &destination, |tmp, dest| {
            hook_ran = true;
            // The destination must not be visible before the atomic install,
            // while the fully written and permission-restored temp file is.
            assert!(!dest.exists(), "destination visible before install");
            assert_eq!(fs::read(tmp).unwrap(), b"payload");
            assert_eq!(
                fs::symlink_metadata(tmp).unwrap().permissions().mode() & 0o7777,
                0o600
            );
            // Simulate a concurrent writer landing the destination during the
            // copy window; the atomic install must not overwrite it.
            fs::write(dest, b"concurrent").unwrap();
        });

        assert!(hook_ran);
        assert_eq!(status, MigrationStatus::SkippedExisting);
        assert_eq!(fs::read(&destination).unwrap(), b"concurrent");
        let mut names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["destination".to_string(), "source".to_string()]);
    }
}
