//! Pure logic for `notihub-setup`: first-run guidance, portal routing,
//! optionally disabling competing daemons/Plasma OSD, and `--undo`.
//!
//! Nothing is changed until the user confirms each step (or passes
//! `--yes`). The module never writes `/etc/xdg/glassosdrc`, legacy
//! `portals.conf` files or any system-wide configuration, never stops the
//! legacy glassosd service, and never changes glassosd's systemd enablement.
//! Every change it makes is recorded in `$XDG_CONFIG_HOME/notihub-setup.state`
//! together with a backup of the previous content, so `--undo` reverts only
//! those changes and leaves user data alone.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::i18n::{self, Lang};
use crate::migration;
use crate::paths;

/// State file written under the user configuration directory.
pub const SETUP_STATE_FILE: &str = "notihub-setup.state";
/// Working directory under the user configuration directory.
pub const SETUP_WORK_DIR: &str = "notihub-setup";
/// Backups of files replaced by setup live here.
pub const SETUP_BACKUP_DIR: &str = "backup";
/// Backend name written to `portals.conf`.
pub const PORTAL_BACKEND: &str = "notihub";
/// Portal interface key routed by setup.
pub const PORTAL_INTERFACE_KEY: &str = "org.freedesktop.impl.portal.Notification";
/// The notiHub user service.
pub const NOTIHUB_SERVICE: &str = "notihub.service";
/// The desktop portal service restarted after routing changes.
pub const PORTAL_SERVICE: &str = "xdg-desktop-portal.service";
/// Notification daemons that commonly compete for the notification name.
pub const CONFLICTING_DAEMONS: [&str; 3] = ["dunst", "swaync", "mako"];
const STATE_VERSION: u32 = 1;
const PAPIRUS_DIR: &str = "/usr/share/icons/Papirus";

/// Captured stdout/stderr/exit status of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdOutput {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CmdOutput {
    pub fn new(status: Option<i32>, stdout: impl Into<String>, stderr: impl Into<String>) -> Self {
        Self {
            status,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// Injectable command execution (systemctl, busctl, kwriteconfig6, ...).
pub trait SetupRunner {
    fn have(&self, program: &str) -> bool;
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CmdOutput>;
}

/// Real process runner used by the CLI.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl SetupRunner for SystemRunner {
    fn have(&self, program: &str) -> bool {
        if program.contains('/') {
            return is_executable(Path::new(program));
        }
        env::var_os("PATH")
            .map(|path| env::split_paths(&path).any(|dir| is_executable(&dir.join(program))))
            .unwrap_or(false)
    }

    fn run(&self, program: &str, args: &[&str]) -> io::Result<CmdOutput> {
        let output = Command::new(program).args(args).output()?;
        Ok(CmdOutput {
            status: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Injectable filesystem access for unit tests.
pub trait SetupFs {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()>;
    /// Atomically replace `path` with `data` (or create it), preserving the
    /// previous content if writing or sync fails.
    fn write_atomic(&self, path: &Path, data: &[u8]) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn exists(&self, path: &Path) -> bool;
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
}

/// Real filesystem used by the CLI.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemFs;

impl SetupFs for SystemFs {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let existed = path.exists();
        fs::write(path, data)?;
        if !existed {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn write_atomic(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        fs::create_dir_all(&parent)?;
        let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("notihub-setup");
        let mut tmp_path = None;
        let mut file = None;
        for _ in 0..100 {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = parent.join(format!(".{file_name}.tmp.{}.{n}", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&candidate) {
                Ok(f) => {
                    tmp_path = Some(candidate);
                    file = Some(f);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        let (Some(tmp), Some(mut file)) = (tmp_path, file) else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not allocate a temporary setup state file",
            ));
        };
        let write_result = (|| -> io::Result<()> {
            file.write_all(data)?;
            file.flush()?;
            file.sync_all()?;
            Ok(())
        })();
        drop(file);
        if let Err(e) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let perms = existing_perms
            .unwrap_or_else(|| fs::Permissions::from_mode(0o600));
        if let Err(e) = fs::set_permissions(&tmp, perms) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Ok(dir) = fs::File::open(&parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path)
    }
}

/// Everything setup needs to know about the environment. Kept explicit so
/// tests can exercise KDE/non-KDE, Wayland/X11 and portal routing without
/// touching the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupEnv {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// XDG data search directories including `data_dir` first; used to find
    /// `notihub.portal` and portal configs.
    pub data_search_dirs: Vec<PathBuf>,
    pub desktop: String,
    pub session: String,
    /// `/etc/xdg-desktop-portal` (read-only).
    pub system_portal_dir: PathBuf,
    /// `/etc/xdg/autostart` (read-only).
    pub system_autostart_dir: PathBuf,
}

impl SetupEnv {
    pub fn from_env() -> Self {
        let mut data_search_dirs = vec![paths::data_dir()];
        for dir in paths::data_dirs() {
            if !data_search_dirs.contains(&dir) {
                data_search_dirs.push(dir);
            }
        }
        Self {
            config_dir: paths::config_dir(),
            data_dir: paths::data_dir(),
            data_search_dirs,
            desktop: env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            session: env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            system_portal_dir: PathBuf::from("/etc/xdg-desktop-portal"),
            system_autostart_dir: PathBuf::from("/etc/xdg/autostart"),
        }
    }

    pub fn is_wayland(&self) -> bool {
        self.session.eq_ignore_ascii_case("wayland")
    }

    pub fn is_kde(&self) -> bool {
        self.desktop.to_ascii_uppercase().contains("KDE")
    }

    /// Lower-case primary desktop name used in file names and `default=`.
    pub fn desktop_name(&self) -> String {
        self.desktop
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    }

    pub fn portal_conf_dir(&self) -> PathBuf {
        self.config_dir.join("xdg-desktop-portal")
    }

    pub fn state_file(&self) -> PathBuf {
        self.config_dir.join(SETUP_STATE_FILE)
    }

    pub fn work_dir(&self) -> PathBuf {
        self.config_dir.join(SETUP_WORK_DIR)
    }

    pub fn backup_dir(&self) -> PathBuf {
        self.work_dir().join(SETUP_BACKUP_DIR)
    }

    pub fn autostart_dir(&self) -> PathBuf {
        self.config_dir.join("autostart")
    }

    pub fn autostart_user_file(&self, app: &str) -> PathBuf {
        self.autostart_dir().join(format!("{app}.desktop"))
    }

    pub fn autostart_system_file(&self, app: &str) -> PathBuf {
        self.system_autostart_dir.join(format!("{app}.desktop"))
    }

    /// System portal configuration directories searched after the user's.
    pub fn system_portal_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.system_portal_dir.clone()];
        for dir in &self.data_search_dirs {
            let candidate = dir.join("xdg-desktop-portal");
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        }
        dirs
    }

    pub fn user_portal_descriptor(&self) -> PathBuf {
        self.data_dir
            .join("xdg-desktop-portal")
            .join("portals")
            .join("notihub.portal")
    }
}

/// Command-line flags relevant to setup logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SetupOptions {
    pub assume_yes: bool,
    pub undo: bool,
}

impl SetupOptions {
    /// Parse `--yes` / `--undo`. Unknown options are returned as a localized
    /// message key so the CLI can print it in the selected language.
    pub fn parse_args<I, S>(args: I) -> Result<Self, Message>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut options = SetupOptions::default();
        for arg in args {
            match arg.as_ref() {
                "--yes" => options.assume_yes = true,
                "--undo" => options.undo = true,
                other => {
                    return Err(Message::new("Unknown option: %1", [other.to_string()]));
                }
            }
        }
        Ok(options)
    }
}

/// A localizable message: English key plus positional interpolation args.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Message {
    pub fn new<I, S>(key: &'static str, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            key,
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    pub fn plain(key: &'static str) -> Self {
        Self { key, args: Vec::new() }
    }

    pub fn render(&self, lang: Lang) -> String {
        let refs: Vec<&str> = self.args.iter().map(String::as_str).collect();
        i18n::lookupf(lang, self.key, &refs)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Changed,
    AlreadyDone,
    Declined,
    Skipped,
    Failed(String),
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupStepReport {
    pub id: &'static str,
    pub status: StepStatus,
    pub message: Message,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupReport {
    pub steps: Vec<SetupStepReport>,
    pub notes: Vec<Message>,
    /// Set when setup refused to continue (e.g. not Wayland, corrupt state).
    pub aborted: Option<Message>,
}

impl SetupReport {
    fn step(&mut self, id: &'static str, status: StepStatus, message: Message) {
        self.steps.push(SetupStepReport { id, status, message });
    }

    fn note(&mut self, message: Message) {
        self.notes.push(message);
    }

    pub fn changed_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| step.status == StepStatus::Changed)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| matches!(step.status, StepStatus::Failed(_)))
            .count()
    }

    pub fn is_success(&self) -> bool {
        self.aborted.is_none() && self.failed_count() == 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum RecordedChange {
    PortalFile {
        path: String,
        original: Option<Vec<u8>>,
        backup: Option<String>,
        #[serde(default)]
        written: Option<Vec<u8>>,
    },
    PlasmaOsd {
        previous: Option<String>,
    },
    ServiceEnabled {
        unit: String,
        #[serde(default)]
        was_active: bool,
    },
    UnitDisabled {
        unit: String,
        was_active: bool,
    },
    Autostart {
        path: String,
        original: Option<Vec<u8>>,
        backup: Option<String>,
        #[serde(default)]
        written: Option<Vec<u8>>,
    },
}

fn state_version() -> u32 {
    STATE_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SetupState {
    #[serde(default = "state_version")]
    version: u32,
    #[serde(default)]
    changes: Vec<RecordedChange>,
    /// Set before restarting services after portal files were written and
    /// cleared only after every restart command succeeds. A failed restart
    /// leaves this set so a later setup run retries the restart instead of
    /// reporting the portal step as already done.
    #[serde(default)]
    portal_restart_pending: bool,
}

impl SetupState {
    fn empty() -> Self {
        Self { version: STATE_VERSION, changes: Vec::new(), portal_restart_pending: false }
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn load_state(env: &SetupEnv, fs: &dyn SetupFs) -> Result<SetupState, String> {
    let path = env.state_file();
    if !fs.exists(&path) {
        return Ok(SetupState::empty());
    }
    let bytes = fs.read(&path).map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Ok(SetupState::empty());
    }
    let state: SetupState = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if state.version != STATE_VERSION {
        return Err(format!("unsupported state version {}", state.version));
    }
    Ok(state)
}

fn save_state(env: &SetupEnv, fs: &dyn SetupFs, state: &SetupState) -> Result<(), String> {
    let path = env.state_file();
    if state.changes.is_empty() && !state.portal_restart_pending {
        if fs.exists(&path) {
            fs.remove_file(&path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs.create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    fs.write_atomic(&path, &bytes).map_err(|e| e.to_string())
}

fn record_change(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    state: &mut SetupState,
    change: RecordedChange,
) -> Result<(), String> {
    state.changes.push(change);
    if let Err(e) = save_state(env, fs, state) {
        state.changes.pop();
        return Err(e);
    }
    Ok(())
}

fn write_new_file(fs: &dyn SetupFs, path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs.create_dir_all(parent)?;
        }
    }
    fs.write_atomic(path, data)
}

fn backup_bytes(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    state: &SetupState,
    path: &Path,
    original: &[u8],
) -> io::Result<String> {
    let dir = env.backup_dir();
    fs.create_dir_all(&dir)?;
    let base = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let mut index = state.changes.len() + 1;
    let candidate = loop {
        let candidate = dir.join(format!("{index}-{base}"));
        if !fs.exists(&candidate) {
            break candidate;
        }
        index += 1;
    };
    fs.write(&candidate, original)?;
    Ok(path_string(&candidate))
}

fn ask(confirm: &mut dyn FnMut(&Message) -> bool, assume_yes: bool, message: Message) -> bool {
    if assume_yes {
        true
    } else {
        confirm(&message)
    }
}

/// Run either setup or undo according to `options`.
pub fn run(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    options: SetupOptions,
    confirm: &mut dyn FnMut(&Message) -> bool,
) -> SetupReport {
    if options.undo {
        run_undo(env, fs, runner, options.assume_yes, confirm)
    } else {
        run_setup(env, fs, runner, options.assume_yes, confirm)
    }
}

/// First-run setup. With `assume_yes` no confirmation callback is invoked.
pub fn run_setup(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
) -> SetupReport {
    let mut report = SetupReport::default();
    if !env.is_wayland() {
        report.aborted = Some(Message::plain(
            "This is not a Wayland session. notiHub needs Wayland with wlr-layer-shell; it cannot run on X11. Nothing else to do.",
        ));
        return report;
    }
    let mut state = match load_state(env, fs) {
        Ok(state) => state,
        Err(e) => {
            report.aborted = Some(Message::new("Could not read setup state: %1", [e]));
            return report;
        }
    };
    report.note(Message::new(
        "Desktop: %1  Session: %2",
        [env.desktop.clone(), env.session.clone()],
    ));

    daemon_step(env, fs, runner, assume_yes, confirm, &mut state, &mut report);
    portal_step(env, fs, runner, assume_yes, confirm, &mut state, &mut report);
    plasma_step(env, fs, runner, assume_yes, confirm, &mut state, &mut report);
    helpers_step(fs, runner, &mut report);
    service_step(env, fs, runner, assume_yes, confirm, &mut state, &mut report);
    keybindings_step(env, &mut report);
    report
}

fn notification_owner(runner: &dyn SetupRunner) -> Option<String> {
    let output = runner
        .run(
            "busctl",
            &[
                "--user",
                "call",
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetConnectionUnixProcessID",
                "s",
                "org.freedesktop.Notifications",
            ],
        )
        .ok()?;
    if !output.success() {
        return None;
    }
    let pid = output
        .stdout
        .split_whitespace()
        .find(|token| !token.is_empty() && token.chars().all(|c| c.is_ascii_digit()))?;
    let ps = runner.run("ps", &["-o", "comm=", "-p", pid]).ok()?;
    let comm = ps.stdout.trim();
    if comm.is_empty() {
        None
    } else {
        Some(comm.lines().next().unwrap_or(comm).trim().to_string())
    }
}

fn daemon_step(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    report.step("daemon", StepStatus::Info, Message::plain("1. Notification daemon"));
    let owner = notification_owner(runner);
    match owner.as_deref() {
        Some("notihub") => report.step(
            "daemon",
            StepStatus::AlreadyDone,
            Message::plain("notiHub already owns org.freedesktop.Notifications"),
        ),
        Some("glassosd") => {
            // The legacy daemon is never stopped or disabled by notihub-setup.
            report.step(
                "daemon",
                StepStatus::Info,
                Message::plain(
                    "The legacy glassosd daemon still owns org.freedesktop.Notifications. Stop it manually as described in the migration guide; notihub-setup will not stop it.",
                ),
            );
        }
        Some(other) => {
            report.step(
                "daemon",
                StepStatus::Info,
                Message::new(
                    "org.freedesktop.Notifications is currently owned by: %1",
                    [other.to_string()],
                ),
            );
            for app in CONFLICTING_DAEMONS {
                disable_unit(app, env, fs, runner, assume_yes, confirm, state, report);
            }
        }
        None => report.step(
            "daemon",
            StepStatus::Info,
            Message::plain("Nothing currently owns the notification name"),
        ),
    }
    // Autostart entries are handled for every owner, matching the old tool.
    for app in CONFLICTING_DAEMONS {
        disable_autostart(app, env, fs, runner, assume_yes, confirm, state, report);
    }
}

fn disable_unit(
    app: &str,
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    let unit = format!("{app}.service");
    let enabled = match runner.run("systemctl", &["--user", "is-enabled", &unit]) {
        Ok(output) => output.success() && output.stdout.trim().starts_with("enabled"),
        Err(_) => false,
    };
    if !enabled {
        return;
    }
    if !ask(confirm, assume_yes, Message::new("Disable %1?", [unit.clone()])) {
        report.step(
            "daemon",
            StepStatus::Declined,
            Message::new("Left %1 running", [unit]),
        );
        return;
    }
    let was_active = matches!(
        runner.run("systemctl", &["--user", "is-active", &unit]),
        Ok(output) if output.success() && output.stdout.trim() == "active"
    );
    match runner.run("systemctl", &["--user", "disable", "--now", &unit]) {
        Ok(output) if output.success() => {
            let change = RecordedChange::UnitDisabled { unit: unit.clone(), was_active };
            match record_change(env, fs, state, change) {
                Ok(()) => report.step(
                    "daemon",
                    StepStatus::Changed,
                    Message::new("%1 stopped and disabled", [unit]),
                ),
                Err(e) => {
                    let mut args = vec!["--user", "enable"];
                    if was_active {
                        args.push("--now");
                    }
                    args.push(&unit);
                    let rolled_back = matches!(
                        runner.run("systemctl", &args),
                        Ok(output) if output.success()
                    );
                    let detail = if rolled_back {
                        e.clone()
                    } else {
                        format!("{e}; could not roll back {unit}")
                    };
                    report.step(
                        "daemon",
                        StepStatus::Failed(detail.clone()),
                        Message::new("Could not write setup state: %1", [detail]),
                    );
                }
            }
        }
        Ok(output) => {
            let detail = command_detail(&output);
            report.step(
                "daemon",
                StepStatus::Failed(detail.clone()),
                Message::new("Could not disable %1: %2", [unit, detail]),
            );
        }
        Err(e) => report.step(
            "daemon",
            StepStatus::Failed(e.to_string()),
            Message::new("Could not disable %1: %2", [unit, e.to_string()]),
        ),
    }
}

fn command_detail(output: &CmdOutput) -> String {
    let stdout = output.stdout.trim();
    let stderr = output.stderr.trim();
    let detail = match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => format!("exit status {:?}", output.status),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (false, false) => format!("{stdout}; {stderr}"),
    };
    detail
}

fn autostart_already_disabled(contents: &str) -> bool {
    contents.lines().any(|line| {
        let trimmed = line.trim();
        if let Some((key, value)) = trimmed.split_once('=') {
            key.trim().eq_ignore_ascii_case("Hidden") && value.trim().eq_ignore_ascii_case("true")
        } else {
            false
        }
    })
}

fn disable_autostart_content(original: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for line in original.lines() {
        let trimmed = line.trim();
        let key = trimmed.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
        if key.eq_ignore_ascii_case("Hidden")
            || key.eq_ignore_ascii_case("X-GNOME-Autostart-enabled")
        {
            continue;
        }
        kept.push(line);
    }
    let mut out = kept.join("\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("Hidden=true\nX-GNOME-Autostart-enabled=false\n");
    out
}

fn disable_autostart(
    app: &str,
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    let user_path = env.autostart_user_file(app);
    let system_path = env.autostart_system_file(app);
    let user_exists = fs.exists(&user_path);
    let system_exists = fs.exists(&system_path);
    if !user_exists && !system_exists {
        return;
    }
    if user_exists {
        match fs.read(&user_path) {
            Ok(bytes) => {
                if autostart_already_disabled(&String::from_utf8_lossy(&bytes)) {
                    report.step(
                        "autostart",
                        StepStatus::AlreadyDone,
                        Message::new("%1 autostart already disabled", [app]),
                    );
                    return;
                }
            }
            Err(e) => {
                report.step(
                    "autostart",
                    StepStatus::Failed(e.to_string()),
                    Message::new("Could not disable the %1 autostart entry: %2", [app.to_string(), e.to_string()]),
                );
                return;
            }
        }
    }
    report.note(Message::new(
        "%1 has an XDG autostart entry, so it starts at login",
        [app],
    ));
    if !ask(
        confirm,
        assume_yes,
        Message::new("Disable the %1 autostart entry?", [app]),
    ) {
        report.step(
            "autostart",
            StepStatus::Declined,
            Message::new("Left %1 autostart enabled", [app]),
        );
        return;
    }
    let original = if user_exists {
        match fs.read(&user_path) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                report.step(
                    "autostart",
                    StepStatus::Failed(e.to_string()),
                    Message::new("Could not disable the %1 autostart entry: %2", [app.to_string(), e.to_string()]),
                );
                return;
            }
        }
    } else {
        None
    };
    let new_contents = match &original {
        Some(bytes) => disable_autostart_content(&String::from_utf8_lossy(bytes)),
        None => format!(
            "[Desktop Entry]\nType=Application\nName={app}\nHidden=true\nX-GNOME-Autostart-enabled=false\n"
        ),
    };
    let backup = match &original {
        Some(bytes) => match backup_bytes(env, fs, state, &user_path, bytes) {
            Ok(path) => Some(path),
            Err(e) => {
                report.step(
                    "autostart",
                    StepStatus::Failed(e.to_string()),
                    Message::new("Could not disable the %1 autostart entry: %2", [app.to_string(), e.to_string()]),
                );
                return;
            }
        },
        None => None,
    };
    if let Err(e) = write_new_file(fs, &user_path, new_contents.as_bytes()) {
        if let Some(backup_path) = &backup {
            let _ = fs.remove_file(Path::new(backup_path));
        }
        report.step(
            "autostart",
            StepStatus::Failed(e.to_string()),
            Message::new("Could not disable the %1 autostart entry: %2", [app.to_string(), e.to_string()]),
        );
        return;
    }
    let change = RecordedChange::Autostart {
        path: path_string(&user_path),
        original: original.clone(),
        backup: backup.clone(),
        written: Some(new_contents.as_bytes().to_vec()),
    };
    if let Err(e) = record_change(env, fs, state, change) {
        let restored = match &original {
            Some(bytes) => write_new_file(fs, &user_path, bytes),
            None => {
                if fs.exists(&user_path) {
                    fs.remove_file(&user_path)
                } else {
                    Ok(())
                }
            }
        };
        if restored.is_ok() {
            if let Some(backup_path) = &backup {
                let _ = fs.remove_file(Path::new(backup_path));
            }
        }
        let detail = if restored.is_ok() {
            e.clone()
        } else {
            format!("{e}; could not roll back {}", user_path.display())
        };
        report.step(
            "autostart",
            StepStatus::Failed(detail.clone()),
            Message::new("Could not write setup state: %1", [detail]),
        );
        return;
    }
    let unit = format!("app-{app}.desktop@autostart.service");
    let _ = runner.run("systemctl", &["--user", "stop", &unit]);
    report.step(
        "autostart",
        StepStatus::Changed,
        Message::new("%1 autostart disabled (%2)", [app.to_string(), path_string(&user_path)]),
    );
}

/// Extract the notification backend from a portals.conf document.
pub fn portal_conf_notification_backend(contents: &str) -> Option<String> {
    for raw in contents.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == PORTAL_INTERFACE_KEY {
            let value = value.split('#').next().unwrap_or(value).trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn current_portal_backend(env: &SetupEnv, fs: &dyn SetupFs) -> Option<String> {
    let system_dirs = env.system_portal_dirs();
    for file in migration::portal_conf_candidates(&env.config_dir, &env.desktop_name(), &system_dirs) {
        if !fs.exists(&file) {
            continue;
        }
        let Ok(bytes) = fs.read(&file) else {
            continue;
        };
        if let Some(backend) = portal_conf_notification_backend(&String::from_utf8_lossy(&bytes)) {
            return Some(backend);
        }
    }
    None
}

/// Content written to portal config files.
pub fn portal_conf_contents(desktop: &str) -> String {
    portal_conf_contents_preserving(desktop, &[])
}

/// Content written to portal config files, keeping other configured backends
/// after notiHub so they remain available as fallbacks.
fn portal_conf_contents_preserving(desktop: &str, other_backends: &[String]) -> String {
    let mut contents = String::from(
        "# Written by notihub-setup.\n\
# Sandboxed apps reach a notification daemon only through the portal, and the\n\
# portal has no fallback to org.freedesktop.Notifications — without a backend\n\
# it exports no notification interface at all.\n\
[preferred]\n",
    );
    if !desktop.is_empty() {
        contents.push_str(&format!("default={desktop}\n"));
    }
    let mut backends = vec![PORTAL_BACKEND.to_string()];
    for backend in other_backends {
        if !backend.is_empty() && !backends.contains(backend) {
            backends.push(backend.clone());
        }
    }
    contents.push_str(&format!(
        "org.freedesktop.impl.portal.Notification={}\n",
        backends.join(";")
    ));
    contents
}

fn portal_backend_list(value: &str) -> Vec<String> {
    value
        .split([';', ','])
        .map(str::trim)
        .filter(|backend| !backend.is_empty())
        .map(str::to_string)
        .collect()
}

fn portal_conf_file_names(desktop: &str) -> Vec<String> {
    let mut names = vec!["portals.conf".to_string()];
    if !desktop.is_empty() {
        names.push(format!("{desktop}-portals.conf"));
    }
    names
}

fn portal_step(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    report.step(
        "portal",
        StepStatus::Info,
        Message::plain("2. Flatpak / portal notification routing"),
    );
    let current = current_portal_backend(env, fs);
    let current_backends = current
        .as_deref()
        .map(portal_backend_list)
        .unwrap_or_default();
    let routes_to_notihub = current_backends.iter().any(|backend| backend == PORTAL_BACKEND);
    match &current {
        Some(_) if routes_to_notihub && !state.portal_restart_pending => {
            report.step(
                "portal",
                StepStatus::AlreadyDone,
                Message::plain("Portal notifications already route to notiHub"),
            );
            return;
        }
        Some(_) if routes_to_notihub => {
            report.note(Message::plain(
                "Portal routing was written by an earlier run whose service restart failed; retrying the restart.",
            ));
        }
        Some(backend) => report.note(Message::new(
            "The notification portal is currently handled by '%1'.",
            [backend.clone()],
        )),
        None => report.note(Message::plain("No notification portal backend is configured.")),
    }
    if !routes_to_notihub {
        let descriptor_found = env.data_search_dirs.iter().any(|dir| {
            fs.exists(
                &dir.join("xdg-desktop-portal")
                    .join("portals")
                    .join("notihub.portal"),
            )
        });
        if !descriptor_found {
            report.step(
                "portal",
                StepStatus::Failed("notihub.portal is not installed".to_string()),
                Message::plain("notihub.portal is not installed, so the portal cannot find notiHub."),
            );
            return;
        }
        if !ask(
            confirm,
            assume_yes,
            Message::plain(
                "notiHub can serve the portal directly. Route portal notifications to notiHub?",
            ),
        ) {
            report.step(
                "portal",
                StepStatus::Declined,
                Message::plain("Portal routing left alone"),
            );
            return;
        }
        let desktop = env.desktop_name();
        let contents = portal_conf_contents_preserving(&desktop, &current_backends);
        state.portal_restart_pending = true;
        if let Err(e) = save_state(env, fs, state) {
            state.portal_restart_pending = false;
            report.step(
                "portal",
                StepStatus::Failed(e.clone()),
                Message::new("Could not write setup state: %1", [e]),
            );
            return;
        }
        for name in portal_conf_file_names(&desktop) {
            let path = env.portal_conf_dir().join(&name);
            let original = if fs.exists(&path) {
                match fs.read(&path) {
                    Ok(bytes) => Some(bytes),
                    Err(e) => {
                        let detail = e.to_string();
                        report.step(
                            "portal",
                            StepStatus::Failed(detail.clone()),
                            Message::new(
                                "Could not write %1: %2",
                                [path_string(&path), detail],
                            ),
                        );
                        return;
                    }
                }
            } else {
                None
            };
            let backup = match &original {
                Some(bytes) => match backup_bytes(env, fs, state, &path, bytes) {
                    Ok(path) => Some(path),
                    Err(e) => {
                        let detail = e.to_string();
                        report.step(
                            "portal",
                            StepStatus::Failed(detail.clone()),
                            Message::new(
                                "Could not write %1: %2",
                                [path_string(&path), detail],
                            ),
                        );
                        return;
                    }
                },
                None => None,
            };
            if let Err(e) = write_new_file(fs, &path, contents.as_bytes()) {
                if let Some(backup_path) = &backup {
                    let _ = fs.remove_file(Path::new(backup_path));
                }
                let detail = e.to_string();
                report.step(
                    "portal",
                    StepStatus::Failed(detail.clone()),
                    Message::new(
                        "Could not write %1: %2",
                        [path_string(&path), detail],
                    ),
                );
                return;
            }
            let change = RecordedChange::PortalFile {
                path: path_string(&path),
                original: original.clone(),
                backup: backup.clone(),
                written: Some(contents.as_bytes().to_vec()),
            };
            if let Err(e) = record_change(env, fs, state, change) {
                let restored = match &original {
                    Some(bytes) => write_new_file(fs, &path, bytes),
                    None => {
                        if fs.exists(&path) {
                            fs.remove_file(&path)
                        } else {
                            Ok(())
                        }
                    }
                };
                if restored.is_ok() {
                    if let Some(backup_path) = &backup {
                        let _ = fs.remove_file(Path::new(backup_path));
                    }
                }
                let detail = if restored.is_ok() {
                    e.clone()
                } else {
                    format!("{e}; could not roll back {}", path.display())
                };
                report.step(
                    "portal",
                    StepStatus::Failed(detail.clone()),
                    Message::new("Could not write setup state: %1", [detail]),
                );
                return;
            }
        }
    }
    let check = |program: &str, args: &[&str], label: &str| -> Result<(), String> {
        match runner.run(program, args) {
            Ok(output) if output.success() => Ok(()),
            Ok(output) => Err(format!("{label}: {}", command_detail(&output))),
            Err(e) => Err(format!("{label}: {e}")),
        }
    };
    let commands: [(&str, &[&str], &str); 3] = [
        ("systemctl", &["--user", "restart", NOTIHUB_SERVICE], "Could not restart notiHub"),
        ("sleep", &["1"], "Could not wait for notiHub"),
        (
            "systemctl",
            &["--user", "restart", PORTAL_SERVICE],
            "Could not restart xdg-desktop-portal",
        ),
    ];
    for (program, args, label) in commands {
        if let Err(detail) = check(program, args, label) {
            report.step(
                "portal",
                StepStatus::Failed(detail.clone()),
                Message::new(
                    "Could not finish portal setup: %1. Fix the service and run notihub-setup again.",
                    [detail],
                ),
            );
            report.note(Message::plain(
                "The portal configuration files were written; run notihub-setup again after fixing the service.",
            ));
            return;
        }
    }
    if state.portal_restart_pending {
        state.portal_restart_pending = false;
        if let Err(e) = save_state(env, fs, state) {
            report.step(
                "portal",
                StepStatus::Failed(e.clone()),
                Message::new("Could not write setup state: %1", [e]),
            );
            return;
        }
    }
    report.step(
        "portal",
        StepStatus::Changed,
        Message::plain("Portal notifications now route to notiHub"),
    );
    report.note(Message::plain(
        "Restart any running Flatpak applications for them to pick this up.",
    ));
}

fn plasma_step(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    report.step("plasma-osd", StepStatus::Info, Message::plain("3. Plasma's built-in OSD"));
    if !env.is_kde() {
        report.step(
            "plasma-osd",
            StepStatus::Skipped,
            Message::plain("Not a KDE session; Plasma OSD left unchanged"),
        );
        return;
    }
    if !runner.have("kwriteconfig6") {
        report.step(
            "plasma-osd",
            StepStatus::Skipped,
            Message::plain("kwriteconfig6 is not available; Plasma OSD left unchanged"),
        );
        return;
    }
    let previous = match runner.run(
        "kreadconfig6",
        &["--file", "plasmarc", "--group", "OSD", "--key", "Enabled"],
    ) {
        Ok(output) if output.success() => {
            let value = output.stdout.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        }
        Ok(output) => {
            let detail = command_detail(&output);
            report.step(
                "plasma-osd",
                StepStatus::Failed(detail.clone()),
                Message::new("Could not read the Plasma OSD setting: %1", [detail]),
            );
            return;
        }
        Err(e) => {
            report.step(
                "plasma-osd",
                StepStatus::Failed(e.to_string()),
                Message::new("Could not read the Plasma OSD setting: %1", [e.to_string()]),
            );
            return;
        }
    };
    if previous
        .as_deref()
        .map(|value| value.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
    {
        report.step(
            "plasma-osd",
            StepStatus::AlreadyDone,
            Message::plain("Plasma's built-in OSD is already disabled"),
        );
        return;
    }
    if !ask(
        confirm,
        assume_yes,
        Message::plain("Disable Plasma's built-in OSD?"),
    ) {
        report.step(
            "plasma-osd",
            StepStatus::Declined,
            Message::plain("Left Plasma's built-in OSD enabled — expect double popups"),
        );
        return;
    }
    match runner.run(
        "kwriteconfig6",
        &[
            "--notify",
            "--file",
            "plasmarc",
            "--group",
            "OSD",
            "--key",
            "Enabled",
            "false",
        ],
    ) {
        Ok(output) if output.success() => {
            if let Err(e) = record_change(
                env,
                fs,
                state,
                RecordedChange::PlasmaOsd { previous: previous.clone() },
            ) {
                let value = previous.as_deref().unwrap_or("true");
                let rolled_back = matches!(
                    runner.run(
                        "kwriteconfig6",
                        &[
                            "--notify",
                            "--file",
                            "plasmarc",
                            "--group",
                            "OSD",
                            "--key",
                            "Enabled",
                            value,
                        ],
                    ),
                    Ok(output) if output.success()
                );
                let detail = if rolled_back {
                    e.clone()
                } else {
                    format!("{e}; could not restore the Plasma OSD setting")
                };
                report.step(
                    "plasma-osd",
                    StepStatus::Failed(detail.clone()),
                    Message::new("Could not write setup state: %1", [detail]),
                );
                return;
            }
            report.step(
                "plasma-osd",
                StepStatus::Changed,
                Message::plain("Plasma OSD disabled"),
            );
        }
        Ok(output) => {
            let detail = command_detail(&output);
            report.step(
                "plasma-osd",
                StepStatus::Failed(detail.clone()),
                Message::new("Could not disable the Plasma OSD: %1", [detail]),
            );
        }
        Err(e) => report.step(
            "plasma-osd",
            StepStatus::Failed(e.to_string()),
            Message::new("Could not disable the Plasma OSD: %1", [e.to_string()]),
        ),
    }
}

fn helpers_step(fs: &dyn SetupFs, runner: &dyn SetupRunner, report: &mut SetupReport) {
    report.step("helpers", StepStatus::Info, Message::plain("4. Optional helpers"));
    if runner.have("wpctl") {
        report.step("helpers", StepStatus::Info, Message::new("%1 found", ["wpctl"]));
    } else if runner.have("pactl") {
        report.step("helpers", StepStatus::Info, Message::new("%1 found", ["pactl"]));
    } else {
        report.step(
            "helpers",
            StepStatus::Info,
            Message::new(
                "No %1 found; the related feature will stay hidden",
                ["wpctl/pactl"],
            ),
        );
    }
    if runner.have("brightnessctl") {
        report.step("helpers", StepStatus::Info, Message::new("%1 found", ["brightnessctl"]));
    } else {
        report.step(
            "helpers",
            StepStatus::Info,
            Message::new(
                "No %1 found; the related feature will stay hidden",
                ["brightnessctl"],
            ),
        );
    }
    if fs.exists(Path::new(PAPIRUS_DIR)) {
        report.step(
            "helpers",
            StepStatus::Info,
            Message::plain("Papirus icons found (third-party app icons)"),
        );
    } else {
        report.step(
            "helpers",
            StepStatus::Info,
            Message::plain(
                "No Papirus icon theme found; third-party app icons stay monochrome",
            ),
        );
    }
}

fn unit_state(output: &Result<CmdOutput, io::Error>) -> Result<bool, String> {
    match output {
        Err(e) => Err(e.to_string()),
        Ok(output) => {
            let stdout = output.stdout.trim();
            let combined = format!("{} {}", output.stdout, output.stderr).to_ascii_lowercase();
            if output.success() && stdout.starts_with("enabled") {
                Ok(true)
            } else if stdout == "disabled" {
                Ok(false)
            } else if combined.contains("not-found")
                || combined.contains("no such file")
                || combined.contains("does not exist")
            {
                Err("notihub.service was not found; install the notiHub package first".to_string())
            } else {
                Err(command_detail(output))
            }
        }
    }
}

fn service_step(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
    state: &mut SetupState,
    report: &mut SetupReport,
) {
    report.step("service", StepStatus::Info, Message::plain("5. Start notiHub"));
    let output = runner.run("systemctl", &["--user", "is-enabled", NOTIHUB_SERVICE]);
    let enabled = match unit_state(&output) {
        Ok(enabled) => enabled,
        Err(detail) if detail == "notihub.service was not found; install the notiHub package first" => {
            report.step(
                "service",
                StepStatus::Failed(detail),
                Message::plain(
                    "notihub.service was not found; install the notiHub package first",
                ),
            );
            return;
        }
        Err(detail) => {
            if let Err(e) = &output {
                report.step(
                    "service",
                    StepStatus::Failed(e.to_string()),
                    Message::new("Could not run %1: %2", ["systemctl".to_string(), e.to_string()]),
                );
            } else {
                report.step(
                    "service",
                    StepStatus::Failed(detail.clone()),
                    Message::new("Could not check notihub.service: %1", [detail]),
                );
            }
            return;
        }
    };
    if enabled {
        if ask(
            confirm,
            assume_yes,
            Message::plain("Restart notihub.service now?"),
        ) {
            match runner.run("systemctl", &["--user", "restart", NOTIHUB_SERVICE]) {
                Ok(output) if output.success() => report.step(
                    "service",
                    StepStatus::Changed,
                    Message::plain("notihub.service restarted"),
                ),
                Ok(output) => {
                    let detail = command_detail(&output);
                    report.step(
                        "service",
                        StepStatus::Failed(detail.clone()),
                        Message::new("Could not restart notihub.service: %1", [detail]),
                    );
                }
                Err(e) => report.step(
                    "service",
                    StepStatus::Failed(e.to_string()),
                    Message::new("Could not restart notihub.service: %1", [e.to_string()]),
                ),
            }
        } else {
            report.step(
                "service",
                StepStatus::AlreadyDone,
                Message::plain("notihub.service is already enabled"),
            );
        }
        return;
    }
    if !ask(
        confirm,
        assume_yes,
        Message::plain("Enable and start notihub.service now?"),
    ) {
        report.step(
            "service",
            StepStatus::Declined,
            Message::plain("Left notihub.service disabled"),
        );
        report.note(Message::plain(
            "notihub.service is not enabled; notifications can still start it through D-Bus activation, but OSD, tray and lock-key hints will not run until then.",
        ));
        return;
    }
    let was_active = matches!(
        runner.run("systemctl", &["--user", "is-active", NOTIHUB_SERVICE]),
        Ok(output) if output.success() && output.stdout.trim() == "active"
    );
    match runner.run(
        "systemctl",
        &["--user", "enable", "--now", NOTIHUB_SERVICE],
    ) {
        Ok(output) if output.success() => {
            let change = RecordedChange::ServiceEnabled {
                unit: NOTIHUB_SERVICE.to_string(),
                was_active,
            };
            match record_change(env, fs, state, change) {
                Ok(()) => report.step(
                    "service",
                    StepStatus::Changed,
                    Message::plain("notihub.service enabled and started"),
                ),
                Err(e) => {
                    let mut args = vec!["--user", "disable"];
                    if !was_active {
                        args.push("--now");
                    }
                    args.push(NOTIHUB_SERVICE);
                    let rolled_back = matches!(
                        runner.run("systemctl", &args),
                        Ok(output) if output.success()
                    );
                    let detail = if rolled_back {
                        e.clone()
                    } else {
                        format!("{e}; could not roll back {NOTIHUB_SERVICE}")
                    };
                    report.step(
                        "service",
                        StepStatus::Failed(detail.clone()),
                        Message::new("Could not write setup state: %1", [detail]),
                    );
                }
            }
        }
        Ok(output) => {
            let detail = command_detail(&output);
            report.step(
                "service",
                StepStatus::Failed(detail.clone()),
                Message::new("Could not enable notihub.service: %1", [detail]),
            );
        }
        Err(e) => report.step(
            "service",
            StepStatus::Failed(e.to_string()),
            Message::new("Could not enable notihub.service: %1", [e.to_string()]),
        ),
    }
}

fn keybindings_step(env: &SetupEnv, report: &mut SetupReport) {
    if env.is_kde() {
        return;
    }
    report.step("keybindings", StepStatus::Info, Message::plain("6. Keybindings"));
    report.note(Message::plain(
        "Keybindings are managed by your compositor; see the migration guide for notihubctl equivalents.",
    ));
}

fn undo_question(change: &RecordedChange) -> Message {
    match change {
        RecordedChange::PortalFile { path, .. } => {
            Message::new("Restore portal file %1 to its previous state?", [path.clone()])
        }
        RecordedChange::PlasmaOsd { .. } => Message::plain("Re-enable Plasma's built-in OSD?"),
        RecordedChange::ServiceEnabled { unit, was_active } => {
            if *was_active {
                Message::new("Disable %1 and leave it running?", [unit.clone()])
            } else {
                Message::new("Disable and stop %1?", [unit.clone()])
            }
        }
        RecordedChange::UnitDisabled { unit, .. } => {
            Message::new("Re-enable %1?", [unit.clone()])
        }
        RecordedChange::Autostart { path, .. } => {
            Message::new("Restore autostart entry %1?", [path.clone()])
        }
    }
}

fn change_description(change: &RecordedChange) -> String {
    match change {
        RecordedChange::PortalFile { path, .. } => path.clone(),
        RecordedChange::PlasmaOsd { .. } => "Plasma OSD".to_string(),
        RecordedChange::ServiceEnabled { unit, .. } => unit.clone(),
        RecordedChange::UnitDisabled { unit, .. } => unit.clone(),
        RecordedChange::Autostart { path, .. } => path.clone(),
    }
}

struct UndoOutcome {
    step_id: &'static str,
    message: Message,
    portal_file_changed: bool,
}

fn undo_file_change(
    step_id: &'static str,
    path: &str,
    original: &Option<Vec<u8>>,
    written: &Option<Vec<u8>>,
    fs: &dyn SetupFs,
    portal_file_changed: bool,
) -> Result<UndoOutcome, (&'static str, String, Message)> {
    let target = PathBuf::from(path);
    if let Some(expected) = written {
        match fs.read(&target) {
            Ok(current) if &current == expected => {}
            Ok(_) => {
                let detail = "file was modified after setup".to_string();
                return Err((
                    step_id,
                    detail,
                    Message::new("Could not restore %1: the file changed since setup", [path.to_string()]),
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if original.is_none() {
                    return Ok(UndoOutcome {
                        step_id,
                        message: Message::new("Removed %1", [path.to_string()]),
                        portal_file_changed: false,
                    });
                }
                let detail = "file was removed after setup".to_string();
                return Err((
                    step_id,
                    detail,
                    Message::new("Could not restore %1: the file changed since setup", [path.to_string()]),
                ));
            }
            Err(e) => {
                let detail = e.to_string();
                return Err((
                    step_id,
                    detail.clone(),
                    Message::new("Could not restore %1: %2", [path.to_string(), detail]),
                ));
            }
        }
    }
    match original {
        Some(bytes) => {
            if let Err(e) = write_new_file(fs, &target, bytes) {
                let detail = e.to_string();
                return Err((
                    step_id,
                    detail.clone(),
                    Message::new(
                        "Could not restore %1: %2",
                        [path.to_string(), detail],
                    ),
                ));
            }
            Ok(UndoOutcome {
                step_id,
                message: Message::new("Restored %1", [path.to_string()]),
                portal_file_changed,
            })
        }
        None => {
            let existed = fs.exists(&target);
            if existed {
                if let Err(e) = fs.remove_file(&target) {
                    if e.kind() != io::ErrorKind::NotFound {
                        let detail = e.to_string();
                        return Err((
                            step_id,
                            detail.clone(),
                            Message::new(
                                "Could not remove %1: %2",
                                [path.to_string(), detail],
                            ),
                        ));
                    }
                }
            }
            Ok(UndoOutcome {
                step_id,
                message: Message::new("Removed %1", [path.to_string()]),
                portal_file_changed: portal_file_changed && existed,
            })
        }
    }
}

fn undo_change(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    change: &RecordedChange,
) -> Result<UndoOutcome, (&'static str, String, Message)> {
    let _ = env;
    match change {
        RecordedChange::PortalFile { path, original, written, .. } => {
            undo_file_change("undo-portal", path, original, written, fs, true)
        }
        RecordedChange::Autostart { path, original, written, .. } => {
            undo_file_change("undo-autostart", path, original, written, fs, false)
        }
        RecordedChange::PlasmaOsd { previous } => {
            let value = previous.as_deref().unwrap_or("true");
            let result = runner.run(
                "kwriteconfig6",
                &[
                    "--notify",
                    "--file",
                    "plasmarc",
                    "--group",
                    "OSD",
                    "--key",
                    "Enabled",
                    value,
                ],
            );
            match result {
                Ok(output) if output.success() => Ok(UndoOutcome {
                    step_id: "undo-plasma-osd",
                    message: Message::plain("Plasma's built-in OSD re-enabled"),
                    portal_file_changed: false,
                }),
                Ok(output) => {
                    let detail = command_detail(&output);
                    Err((
                        "undo-plasma-osd",
                        detail.clone(),
                        Message::new("Could not restore %1: %2", ["Plasma OSD".to_string(), detail]),
                    ))
                }
                Err(e) => {
                    let detail = e.to_string();
                    Err((
                        "undo-plasma-osd",
                        detail.clone(),
                        Message::new("Could not restore %1: %2", ["Plasma OSD".to_string(), detail]),
                    ))
                }
            }
        }
        RecordedChange::ServiceEnabled { unit, was_active } => {
            let mut args = vec!["--user", "disable"];
            if !*was_active {
                args.push("--now");
            }
            args.push(unit);
            match runner.run("systemctl", &args) {
                Ok(output) if output.success() => Ok(UndoOutcome {
                    step_id: "undo-service",
                    message: if *was_active {
                        Message::new("%1 disabled and left running", [unit.clone()])
                    } else {
                        Message::new("%1 disabled and stopped", [unit.clone()])
                    },
                    portal_file_changed: false,
                }),
                Ok(output) => {
                    let detail = command_detail(&output);
                    Err((
                        "undo-service",
                        detail.clone(),
                        Message::new("Could not disable %1: %2", [unit.clone(), detail]),
                    ))
                }
                Err(e) => {
                    let detail = e.to_string();
                    Err((
                        "undo-service",
                        detail.clone(),
                        Message::new("Could not disable %1: %2", [unit.clone(), detail]),
                    ))
                }
            }
        }
        RecordedChange::UnitDisabled { unit, was_active } => {
            let mut args = vec!["--user", "enable"];
            if *was_active {
                args.push("--now");
            }
            args.push(unit);
            match runner.run("systemctl", &args) {
                Ok(output) if output.success() => Ok(UndoOutcome {
                    step_id: "undo-unit",
                    message: Message::new("Re-enabled %1", [unit.clone()]),
                    portal_file_changed: false,
                }),
                Ok(output) => {
                    let detail = command_detail(&output);
                    Err((
                        "undo-unit",
                        detail.clone(),
                        Message::new("Could not restore %1: %2", [unit.clone(), detail]),
                    ))
                }
                Err(e) => {
                    let detail = e.to_string();
                    Err((
                        "undo-unit",
                        detail.clone(),
                        Message::new("Could not restore %1: %2", [unit.clone(), detail]),
                    ))
                }
            }
        }
    }
}

/// Undo only the changes recorded by previous setup runs. Each entry is
/// confirmed separately unless `assume_yes` is set; declined or failed
/// entries stay in the state file for a later retry. User data that setup
/// did not create or replace is never touched.
pub fn run_undo(
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    assume_yes: bool,
    confirm: &mut dyn FnMut(&Message) -> bool,
) -> SetupReport {
    let mut report = SetupReport::default();
    let mut state = match load_state(env, fs) {
        Ok(state) => state,
        Err(e) => {
            report.aborted = Some(Message::new("Could not read setup state: %1", [e]));
            return report;
        }
    };
    if state.changes.is_empty() {
        if fs.exists(&env.state_file()) {
            let _ = fs.remove_file(&env.state_file());
        }
        report.step(
            "undo",
            StepStatus::AlreadyDone,
            Message::plain("Nothing to undo: no notiHub setup changes were recorded."),
        );
        return report;
    }
    report.step("undo", StepStatus::Info, Message::plain("Undoing notiHub setup"));
    let recorded = state.changes.clone();
    let mut remaining: Vec<RecordedChange> = Vec::new();
    let mut portal_touched = false;
    for change in recorded.into_iter().rev() {
        if !ask(confirm, assume_yes, undo_question(&change)) {
            report.step(
                "undo",
                StepStatus::Declined,
                Message::new("Left %1 unchanged", [change_description(&change)]),
            );
            remaining.push(change);
            continue;
        }
        match undo_change(env, fs, runner, &change) {
            Ok(outcome) => {
                report.step(outcome.step_id, StepStatus::Changed, outcome.message);
                if outcome.portal_file_changed {
                    portal_touched = true;
                }
            }
            Err((step_id, detail, message)) => {
                report.step(step_id, StepStatus::Failed(detail), message);
                remaining.push(change);
            }
        }
    }
    remaining.reverse();
    state.changes = remaining;
    if portal_touched {
        state.portal_restart_pending = false;
    }
    if let Err(e) = save_state(env, fs, &state) {
        report.step(
            "undo",
            StepStatus::Failed(e.clone()),
            Message::new("Could not write setup state: %1", [e]),
        );
    }
    if portal_touched {
        let _ = runner.run("systemctl", &["--user", "restart", PORTAL_SERVICE]);
        report.step(
            "undo-portal",
            StepStatus::Changed,
            Message::plain("Portal routing restored to the desktop default"),
        );
    }
    report
}
