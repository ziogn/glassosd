//! notihubctl command handlers.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, SecondsFormat};
use notihub_core::config::{validate_name, Config, ConfigError};
use notihub_core::i18n::Lang;
use notihub_core::paths::XdgPaths;
use notihub_core::snooze::SnoozeStore;

use crate::client::{ClientError, ControlClient};
use crate::help;
use crate::lang::resolve_language;
use crate::msg::Msg;
use crate::parse::{parse, Action};
use crate::runner::{split_command_line, CmdResult, CommandRunner};

const SETTINGS_KEYS: &[&str] = &[
    "Enabled",
    "Limit",
    "IndicateHidden",
    "CoalesceThreshold",
    "CoalesceWindowMs",
    "DoNotDisturb",
    "AutoCollapseOver",
    "HistoryLength",
    "IdleThresholdMs",
    "HoverPause",
    "NewestFirst",
    "Timeout",
    "TimeoutLow",
    "TimeoutCritical",
    "SnoozeMinutes",
    "QuietWhileBusy",
    "JobProgress",
    "AppProgress",
    "LockscreenPrivacy",
    "Portal",
    "Language",
    "Focus",
];

const POSITIONS: &[&str] = &[
    "top-left",
    "top-centre",
    "top-right",
    "bottom-left",
    "bottom-centre",
    "bottom-right",
];

const HEADER_DEFAULT: &str = "icon,appname,time,snooze,settings,close";
const HEADER_PARTS: &[&str] = &["icon", "appname", "time", "snooze", "settings", "close"];

const WIDGET_DEFAULT: &str = "title,mpris,volume,dnd,notifications,backlight,buttons-grid";
const WIDGETS: &[&str] = &[
    "title",
    "mpris",
    "volume",
    "dnd",
    "search",
    "notifications",
    "backlight",
    "buttons-grid",
];

/// Keys accepted by `rule-set` (the matchers and actions understood by
/// `notihub_core::rules`).
const RULE_KEYS: &[&str] = &[
    "appname",
    "summary",
    "body",
    "category",
    "desktop_entry",
    "match_urgency",
    "set_stack_tag",
    "timeout",
    "set_urgency",
    "skip_display",
    "history_ignore",
    "always_collapsed",
    "sound",
    "focus",
    "run",
    "snooze",
    "repeat_window",
];

fn validate_rule_value(key: &str, value: &str) -> Result<String, Msg> {
    let trimmed = value.trim();
    match key {
        "skip_display" | "history_ignore" | "always_collapsed" => {
            match notihub_core::config::parse_bool(trimmed) {
                Some(true) => Ok("true".to_string()),
                Some(false) => Ok("false".to_string()),
                None => Err(Msg::new(
                    "invalid value for %1: expected true or false",
                    [key],
                )),
            }
        }
        "match_urgency" | "set_urgency" => match trimmed.parse::<i64>() {
            Ok(v) if (0..=2).contains(&v) => Ok(v.to_string()),
            _ => Err(Msg::new(
                "invalid value for %1: expected 0, 1 or 2",
                [key],
            )),
        },
        "timeout" | "snooze" | "repeat_window" => match trimmed.parse::<i64>() {
            Ok(v) if v >= 0 => Ok(v.to_string()),
            _ => Err(Msg::new(
                "invalid value for %1: expected a non-negative integer",
                [key],
            )),
        },
        _ => {
            if trimmed.is_empty() {
                Err(Msg::new("invalid value for %1: must not be empty", [key]))
            } else {
                Ok(trimmed.to_string())
            }
        }
    }
}

/// A ThemeFile value must be a single theme name, never a path.
fn validate_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && Path::new(name).file_name().and_then(|f| f.to_str()) == Some(name)
}

/// Resolve a theme name inside the user theme directory and reject any target
/// that is not a plain file directly inside it (including symlink escapes).
fn theme_target_in(dest: &Path, name: &str) -> Result<PathBuf, &'static str> {
    if !validate_theme_name(name) {
        return Err("not a single theme name");
    }
    let target = dest.join(format!("{name}.json"));
    if target.parent() != Some(dest) {
        return Err("target is outside the user theme directory");
    }
    let dest_canon = fs::canonicalize(dest).map_err(|_| "theme directory is unavailable")?;
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err("target is not a regular file");
        }
        if let Ok(canon) = fs::canonicalize(&target) {
            if canon.parent() != Some(dest_canon.as_path()) {
                return Err("target is outside the user theme directory");
            }
        }
    }
    Ok(target)
}

/// Everything a command handler needs that is not a daemon call.
#[derive(Debug, Clone)]
pub struct CtlEnv {
    pub paths: XdgPaths,
    /// Path to the system-wide notihubrc. Kept injectable so tests do not
    /// depend on the host's /etc/xdg/notihubrc.
    pub system_config: PathBuf,
    pub home: PathBuf,
    pub lang: Lang,
    pub self_dir: PathBuf,
    pub visual: Option<String>,
    pub editor: Option<String>,
    pub now: DateTime<Local>,
}

impl CtlEnv {
    /// Read paths, language and editor settings from the process environment.
    pub fn from_process() -> Self {
        let paths = XdgPaths::from_env();
        let lang = resolve_language(&paths);
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let self_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let non_empty = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        Self {
            system_config: paths.system_config_file(),
            paths,
            home,
            lang,
            self_dir,
            visual: non_empty("VISUAL"),
            editor: non_empty("EDITOR"),
            now: Local::now(),
        }
    }

    pub fn user_config(&self) -> PathBuf {
        self.paths.user_config_file()
    }

    pub fn search_dirs(&self) -> Vec<PathBuf> {
        vec![
            self.paths.user_themes_dir(),
            self.paths.data_themes_dir(),
            self.paths.system_themes_dir(),
            self.self_dir.join("../themes"),
        ]
    }
}

enum CmdError {
    Msg(Msg),
    Code(i32),
}

fn daemon_msg(err: ClientError) -> CmdError {
    CmdError::Msg(match err {
        ClientError::NotRunning => Msg::plain("The notification daemon is not running"),
        ClientError::Connect(detail) => Msg::new("Could not connect to the notiHub daemon: %1", [detail]),
        ClientError::Failed(detail) => Msg::new("Command failed: %1", [detail]),
    })
}

fn fail<T>(msg: Msg) -> Result<T, CmdError> {
    Err(CmdError::Msg(msg))
}

struct Ctx<'a> {
    env: &'a CtlEnv,
    runner: &'a dyn CommandRunner,
    client: &'a dyn ControlClient,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
}

/// Run a notihubctl invocation. Returns the process exit code.
pub fn run_ctl(
    args: &[String],
    env: &CtlEnv,
    runner: &dyn CommandRunner,
    client: &dyn ControlClient,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let lang = env.lang;
    let action = match parse(args) {
        Ok(action) => action,
        Err(e) => {
            let _ = writeln!(err, "{}", e.msg.render(lang));
            if e.show_usage {
                let _ = writeln!(err, "{}", help::usage_line(lang));
            }
            return 2;
        }
    };
    if action == Action::Help {
        let _ = write!(out, "{}", help::help_text(lang));
        return 0;
    }
    if action == Action::CliVersion {
        let _ = writeln!(out, "{}", help::VERSION);
        return 0;
    }
    let mut ctx = Ctx { env, runner, client, out, err };
    match ctx.dispatch(action) {
        Ok(()) => 0,
        Err(CmdError::Msg(msg)) => {
            let _ = writeln!(ctx.err, "{}", msg.render(lang));
            1
        }
        Err(CmdError::Code(code)) => {
            if code == 0 {
                0
            } else {
                code
            }
        }
    }
}

impl<'a> Ctx<'a> {
    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    fn warn(&mut self, line: &str) {
        let _ = writeln!(self.err, "{line}");
    }

    fn cfg(&self) -> Config {
        Config::with_paths(self.env.paths.user_config_file(), self.env.system_config.clone())
    }

    fn get(&self, section: &str, key: &str) -> Option<String> {
        self.cfg().get(section, key)
    }

    /// Legacy cfg_or: an unset or empty value yields the default.
    fn get_or(&self, section: &str, key: &str, default: &str) -> String {
        self.cfg()
            .get(section, key)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.to_string())
    }

    fn user_raw(&self) -> String {
        self.cfg().user_raw()
    }

    fn user_has_exact_line(&self, line: &str) -> bool {
        self.user_raw().lines().any(|l| l == line)
    }

    fn user_has_key(&self, key: &str) -> bool {
        self.user_raw().lines().any(|l| l.starts_with(key))
    }

    fn write_error(&self, err: ConfigError) -> CmdError {
        CmdError::Msg(Msg::new(
            "Could not write %1: %2",
            [self.env.paths.user_config_file().display().to_string(), err.to_string()],
        ))
    }

    fn write_key(&mut self, section: &str, key: &str, value: &str) -> Result<(), CmdError> {
        let mut cfg = self.cfg();
        if let Err(e) = cfg.write_key(section, key, value) {
            return Err(self.write_error(e));
        }
        let _ = self.client.reload();
        Ok(())
    }

    /// Apply several key writes as one atomic read-modify-write transaction.
    fn write_keys(&mut self, writes: &[(&str, &str, &str)]) -> Result<(), CmdError> {
        let mut cfg = self.cfg();
        let result = (|| -> Result<(), ConfigError> {
            let mut editor = cfg.edit()?;
            for (section, key, value) in writes {
                editor.set(section, key, value);
            }
            editor.commit()
        })();
        if let Err(e) = result {
            return Err(self.write_error(e));
        }
        let _ = self.client.reload();
        Ok(())
    }

    fn delete_key(&mut self, section: &str, key: &str) -> Result<(), CmdError> {
        let mut cfg = self.cfg();
        if let Err(e) = cfg.delete_key(section, key) {
            return Err(self.write_error(e));
        }
        let _ = self.client.reload();
        Ok(())
    }

    fn delete_group(&mut self, section: &str) -> Result<(), CmdError> {
        let mut cfg = self.cfg();
        let result = (|| -> Result<(), ConfigError> {
            let mut editor = cfg.edit()?;
            editor.delete_group(section);
            editor.commit()
        })();
        if let Err(e) = result {
            return Err(self.write_error(e));
        }
        let _ = self.client.reload();
        Ok(())
    }

    fn exec(&mut self, program: &str, args: &[&str]) -> Result<CmdResult, CmdError> {
        self.runner
            .run(program, args)
            .map_err(|e| CmdError::Msg(Msg::new("Could not run %1: %2", [program.to_string(), e.to_string()])))
    }

    /// Run a helper command and treat a non-zero exit as an error.
    fn exec_ok(&mut self, program: &str, args: &[&str]) -> Result<CmdResult, CmdError> {
        let result = self.exec(program, args)?;
        if result.success() {
            Ok(result)
        } else {
            let joined = format!("{program} {}", args.join(" "));
            fail(Msg::new("Command failed: %1", [joined.trim().to_string()]))
        }
    }

    fn dispatch(&mut self, action: Action) -> Result<(), CmdError> {
        match action {
            Action::Help | Action::CliVersion => Ok(()),
            Action::Status => self.cmd_status(),
            Action::Version => {
                let v = self.client.version().map_err(daemon_msg)?;
                self.say(&v);
                Ok(())
            }
            Action::Get(key) => {
                if let Some(v) = self.get("Notifications", &key) {
                    self.say(&v);
                }
                Ok(())
            }
            Action::Set(key, value) => self.cmd_set(&key, &value),
            Action::Dnd(mode) => self.cmd_dnd(mode.as_deref()),
            Action::History(mode) => self.cmd_history(mode.as_deref()),
            Action::Dismiss => {
                let n = self.client.dismiss_all().map_err(daemon_msg)?;
                self.say(&format!("dismissed {n} notification(s)"));
                Ok(())
            }
            Action::OsdVolume(mode) => self.cmd_osd_volume(&mode),
            Action::OsdMic(mode) => self.cmd_osd_mic(&mode),
            Action::OsdBrightness(mode) => self.cmd_osd_brightness(&mode),
            Action::OsdText(icon, text) => {
                self.client.show_text(&icon, &text).map_err(daemon_msg)?;
                Ok(())
            }
            Action::Rules => self.cmd_rules(),
            Action::RuleSet { name, pairs } => {
                if let Err(reason) = validate_name(&name) {
                    return fail(Msg::new("Invalid name for rule-set: %1", [reason]));
                }
                let mut writes = Vec::with_capacity(pairs.len());
                for (k, v) in &pairs {
                    if !RULE_KEYS.contains(&k.as_str()) {
                        return fail(Msg::new(
                            "unknown rule key '%1'; allowed: %2",
                            [k.clone(), RULE_KEYS.join(", ")],
                        ));
                    }
                    let stored = validate_rule_value(k, v).map_err(CmdError::Msg)?;
                    writes.push((k.as_str(), stored));
                }
                let section = format!("Rule {name}");
                let batch: Vec<(&str, &str, &str)> = writes
                    .iter()
                    .map(|(k, v)| (section.as_str(), *k, v.as_str()))
                    .collect();
                self.write_keys(&batch)?;
                self.say(&format!("rule '{name}' saved (applied live)"));
                Ok(())
            }
            Action::RuleDel(name) => {
                if let Err(reason) = validate_name(&name) {
                    return fail(Msg::new("Invalid name for rule-del: %1", [reason]));
                }
                if !self.user_has_exact_line(&format!("[Rule {name}]")) {
                    return fail(Msg::new("no rule '%1'", [name]));
                }
                self.delete_group(&format!("Rule {name}"))?;
                self.say(&format!("rule '{name}' deleted"));
                Ok(())
            }
            Action::Themes => self.cmd_themes(),
            Action::ThemeFile(value) => self.cmd_theme_file(value.as_deref()),
            Action::EditTheme => self.cmd_edit_theme(),
            Action::Module { name, value } => self.cmd_module(name.as_deref(), value.as_deref()),
            Action::Theme(v) => self.cmd_theme(v.as_deref()),
            Action::Accent(v) => self.cmd_accent(v.as_deref()),
            Action::Layer(v) => self.cmd_layer(v.as_deref()),
            Action::Blur(v) => self.cmd_blur(v.as_deref()),
            Action::Solidity(v) => self.cmd_simple(v.as_deref(), "Appearance", "Solidity", "0.0", "solidity", ""),
            Action::Font(v) => self.cmd_font(v.as_deref()),
            Action::Lines(v) => self.cmd_simple(v.as_deref(), "Appearance", "BodyLines", "4", "lines", ""),
            Action::CentreLines(v) => self.cmd_simple(
                v.as_deref(),
                "Appearance",
                "CentreBodyLines",
                "3",
                "centre-lines",
                "",
            ),
            Action::Scale(v) => self.cmd_simple(v.as_deref(), "Appearance", "Scale", "1.0", "scale", ""),
            Action::Width(v) => self.cmd_simple(v.as_deref(), "Appearance", "NotifyWidth", "380", "width", ""),
            Action::Snooze(v) => self.cmd_snooze(v.as_deref()),
            Action::Lockscreen(v) => self.cmd_lockscreen(v.as_deref()),
            Action::QuietWhileBusy(v) => self.cmd_quiet_while_busy(v.as_deref()),
            Action::Focus(v) => self.cmd_focus(v.as_deref()),
            Action::FocusSet { name, pairs } => {
                if let Err(reason) = validate_name(&name) {
                    return fail(Msg::new("Invalid name for focus-set: %1", [reason]));
                }
                let mut writes: Vec<(&str, &str)> = Vec::with_capacity(pairs.len());
                for (k, v) in &pairs {
                    let key = match k.as_str() {
                        "allow" | "Allow" => "Allow",
                        "block" | "Block" => "Block",
                        other => {
                            return fail(Msg::new(
                                "focus-set takes allow= and block=, not '%1'",
                                [other],
                            ));
                        }
                    };
                    writes.push((key, v.as_str()));
                }
                let section = format!("Focus {name}");
                let batch: Vec<(&str, &str, &str)> = writes
                    .iter()
                    .map(|(k, v)| (section.as_str(), *k, *v))
                    .collect();
                self.write_keys(&batch)?;
                self.say(&format!("focus mode '{name}' saved"));
                Ok(())
            }
            Action::FocusDel(name) => {
                if let Err(reason) = validate_name(&name) {
                    return fail(Msg::new("Invalid name for focus-del: %1", [reason]));
                }
                if !self.user_has_exact_line(&format!("[Focus {name}]")) {
                    return fail(Msg::new("no focus mode '%1'", [name]));
                }
                self.delete_group(&format!("Focus {name}"))?;
                if self.get_or("Notifications", "Focus", "") == name {
                    self.write_key("Notifications", "Focus", "")?;
                }
                self.say(&format!("focus mode '{name}' deleted"));
                Ok(())
            }
            Action::Search(text) => {
                self.client.search(&text).map_err(daemon_msg)?;
                self.say(&format!("searching history for: {text}"));
                Ok(())
            }
            Action::Sounds => self.cmd_sounds(),
            Action::Sound(v) => self.cmd_sound(v.as_deref()),
            Action::OsdSound(v) => self.cmd_osd_sound(v.as_deref()),
            Action::Snoozed => self.cmd_snoozed(),
            Action::Badge(v) => self.cmd_badge(v.as_deref()),
            Action::Position(v) => self.cmd_position(v.as_deref()),
            Action::Offset(x, y) => self.cmd_offset(x.as_deref(), y.as_deref()),
            Action::CentrePosition(v) => self.cmd_centre_position(v.as_deref()),
            Action::OsdPosition(v) => self.cmd_osd_position(v.as_deref()),
            Action::Header(v) => self.cmd_header(v.as_deref()),
            Action::Icons(v) => self.cmd_icons(v.as_deref()),
            Action::OsdIcon(v) => self.cmd_osd_icon(v.as_deref()),
            Action::Widgets(v) => self.cmd_widgets(v.as_deref()),
            Action::Output { surface, value } => self.cmd_output(surface.as_deref(), value.as_deref()),
            Action::Level(v) => self.cmd_level(v.as_deref()),
            Action::Test => self.cmd_test(),
            Action::Export { file, with_history } => self.cmd_export(file.as_deref(), with_history),
            Action::Import(file) => self.cmd_import(&file),
            Action::Restart => self.cmd_restart(),
            Action::Log => self.cmd_log(),
        }
    }

    // ---- status / config -------------------------------------------------

    fn cmd_set(&mut self, key: &str, value: &str) -> Result<(), CmdError> {
        if !SETTINGS_KEYS.contains(&key) {
            self.warn(&format!(
                "warning: '{key}' is not a known settings key; writing it anyway (known: {})",
                SETTINGS_KEYS.join(", ")
            ));
        }
        self.write_key("Notifications", key, value)?;
        self.say(&format!("{key} = {value} (applied live)"));
        Ok(())
    }

    fn cmd_status(&mut self) -> Result<(), CmdError> {
        if self.runner.have("systemctl") {
            let state = match self.exec("systemctl", &["--user", "is-active", "notihub.service"]) {
                Ok(r) => {
                    let s = r.stdout.trim();
                    if s.is_empty() { "unknown".to_string() } else { s.to_string() }
                }
                Err(_) => "unknown".to_string(),
            };
            self.say(&format!("daemon:        {state}"));
        }
        let up = if self.client.is_up() { "org.notihub.Daemon (up)" } else { "not responding" };
        self.say(&format!("control bus:   {up}"));
        let owner = match self.client.notification_owner_pid() {
            Ok(Some(pid)) => {
                let from_ps = self
                    .exec("ps", &["-o", "comm=", "-p", &pid.to_string()])
                    .ok()
                    .map(|r| r.stdout.trim().to_string())
                    .filter(|s| !s.is_empty());
                from_ps.unwrap_or_else(|| "nobody".to_string())
            }
            _ => "nobody".to_string(),
        };
        self.say(&format!("notifications: owned by {owner}"));
        self.say("");
        self.say("settings:");
        let settings: &[(&str, &str)] = &[
            ("Enabled", "true"),
            ("Limit", "4"),
            ("IndicateHidden", "true"),
            ("CoalesceThreshold", "3"),
            ("CoalesceWindowMs", "20000"),
            ("DoNotDisturb", "false"),
            ("AutoCollapseOver", "3"),
            ("HistoryLength", "200"),
            ("IdleThresholdMs", "120000"),
            ("HoverPause", "true"),
        ];
        for (k, d) in settings {
            let v = self.get("Notifications", k);
            let line = match v.filter(|s| !s.is_empty()) {
                Some(v) => format!("  {k:<18} {v}"),
                None => format!("  {k:<18} {d} (default)"),
            };
            self.say(&line);
        }
        self.say("");
        self.say("appearance:");
        let appearance: &[(&str, &str)] = &[
            ("Theme", "dark"),
            ("ThemeFile", "(built-in)"),
            ("AccentColor", "#3daee9"),
            ("LevelStyle", "segmented"),
            ("Output", "current"),
            ("NotifyOutput", "(follows Output)"),
            ("OsdOutput", "(follows Output)"),
            ("CentreOutput", "(follows Output)"),
            ("Scale", "1.0"),
            ("FontSize", "auto (from scale)"),
            ("BodyLines", "4"),
            ("CentreBodyLines", "3"),
            ("NotifyWidth", "380"),
            ("Solidity", "0.0"),
            ("Blur", "auto"),
            ("NotifyLayer", "overlay"),
            ("NotifyPosition", "top-right"),
            ("NotifyMarginX", "0"),
            ("NotifyMarginY", "0"),
            ("CentrePosition", "right"),
            ("OsdPosition", "top"),
            ("Widgets", WIDGET_DEFAULT),
        ];
        for (k, d) in appearance {
            let v = self.get("Appearance", k);
            let line = match v.filter(|s| !s.is_empty()) {
                Some(v) => format!("  {k:<18} {v}"),
                None => format!("  {k:<18} {d} (default)"),
            };
            self.say(&line);
        }
        self.say("");
        self.say("modules:");
        for k in ["Notifications", "NotificationCentre", "Osd", "LockKeys"] {
            let v = self.get_or("Modules", k, "true");
            self.say(&format!("  {k:<18} {v}"));
        }
        self.say("");
        self.say("rules:");
        let names = rule_names(&self.user_raw());
        if names.is_empty() {
            self.say("  (none)");
        } else {
            for n in names {
                self.say(&format!("  {n}"));
            }
        }
        Ok(())
    }

    fn cmd_dnd(&mut self, mode: Option<&str>) -> Result<(), CmdError> {
        match mode {
            None => {
                let on = self.client.do_not_disturb().map_err(daemon_msg)?;
                self.say(if on { "DND: on" } else { "DND: off" });
            }
            Some("on") => {
                self.client.set_do_not_disturb(true).map_err(daemon_msg)?;
                self.say("DND on");
            }
            Some("off") => {
                self.client.set_do_not_disturb(false).map_err(daemon_msg)?;
                self.say("DND off");
            }
            Some(_) => {
                let on = self.client.toggle_do_not_disturb().map_err(daemon_msg)?;
                self.say(if on { "DND on" } else { "DND off" });
            }
        }
        Ok(())
    }

    fn cmd_history(&mut self, mode: Option<&str>) -> Result<(), CmdError> {
        match mode {
            Some("show") => self.client.show_history().map_err(daemon_msg),
            Some("hide") => self.client.hide_history().map_err(daemon_msg),
            _ => self.client.toggle_history().map_err(daemon_msg),
        }
    }

    // ---- simple appearance getters/setters -------------------------------

    fn cmd_simple(
        &mut self,
        value: Option<&str>,
        section: &str,
        key: &str,
        default: &str,
        label: &str,
        suffix: &str,
    ) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or(section, key, default);
                self.say(&format!("{label}: {v}{suffix}"));
            }
            Some(v) => {
                self.write_key(section, key, v)?;
                self.say(&format!("{label} = {v}{suffix}"));
            }
        }
        Ok(())
    }

    fn cmd_theme(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "Theme", "dark");
                self.say(&format!("theme: {v}"));
                Ok(())
            }
            Some(v @ ("dark" | "light")) => {
                self.write_key("Appearance", "Theme", v)?;
                self.say(&format!("theme = {v}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("usage: notihubctl theme [dark|light]")),
        }
    }

    fn cmd_accent(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "AccentColor", "#3daee9");
                self.say(&format!("accent: {v}"));
                Ok(())
            }
            Some(v) => {
                let valid = matches!(v.len(), 4 | 7)
                    && v.starts_with('#')
                    && v[1..].chars().all(|c| c.is_ascii_hexdigit());
                if !valid {
                    return fail(Msg::plain("accent must be a hex colour, e.g. #d95f02"));
                }
                self.write_key("Appearance", "AccentColor", v)?;
                self.say(&format!("accent = {v}"));
                Ok(())
            }
        }
    }

    fn cmd_layer(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "NotifyLayer", "overlay");
                self.say(&format!("layer: {v}"));
                Ok(())
            }
            Some(v @ ("top" | "overlay")) => {
                self.write_key("Appearance", "NotifyLayer", v)?;
                self.say(&format!("layer = {v}"));
                self.say("run: notihubctl restart");
                Ok(())
            }
            Some(_) => fail(Msg::plain("usage: notihubctl layer [top|overlay]")),
        }
    }

    fn cmd_blur(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "Blur", "auto");
                self.say(&format!("blur: {v}"));
                Ok(())
            }
            Some(v @ ("auto" | "on" | "off")) => {
                self.write_key("Appearance", "Blur", v)?;
                self.say(&format!("blur = {v}"));
                self.say("blur is read at startup — run: notihubctl restart");
                Ok(())
            }
            Some(_) => fail(Msg::plain("usage: notihubctl blur [auto|on|off]")),
        }
    }

    fn cmd_font(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "FontSize", "auto (from scale)");
                self.say(&format!("font: {v}"));
                Ok(())
            }
            Some("auto" | "0") => {
                self.write_key("Appearance", "FontSize", "0")?;
                self.say("font = auto (from scale)");
                Ok(())
            }
            Some(v) => {
                self.write_key("Appearance", "FontSize", v)?;
                self.say(&format!("font = {v}"));
                Ok(())
            }
        }
    }

    fn cmd_snooze(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Notifications", "SnoozeMinutes", "10");
                self.say(&format!("snooze: {v} minutes"));
                Ok(())
            }
            Some(v) => {
                self.write_key("Notifications", "SnoozeMinutes", v)?;
                self.say(&format!("snooze = {v} minutes"));
                Ok(())
            }
        }
    }

    fn cmd_lockscreen(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Notifications", "LockscreenPrivacy", "show");
                self.say(&format!("lockscreen: {v}"));
                Ok(())
            }
            Some(v @ ("show" | "hide-content" | "hide")) => {
                self.write_key("Notifications", "LockscreenPrivacy", v)?;
                self.say(&format!("lockscreen = {v}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("lockscreen takes 'show', 'hide-content' or 'hide'")),
        }
    }

    fn cmd_quiet_while_busy(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Notifications", "QuietWhileBusy", "false");
                self.say(&format!("quiet-while-busy: {v}"));
                Ok(())
            }
            Some(v @ ("on" | "true" | "off" | "false")) => {
                let (stored, shown) = if v == "on" || v == "true" { ("true", "on") } else { ("false", "off") };
                self.write_key("Notifications", "QuietWhileBusy", stored)?;
                self.say(&format!("quiet-while-busy = {shown}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("quiet-while-busy takes 'on' or 'off'")),
        }
    }

    fn cmd_badge(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "TrayBadge", "on");
                self.say(&format!("badge: {v}"));
                Ok(())
            }
            Some(v @ ("on" | "off")) => {
                self.write_key("Appearance", "TrayBadge", v)?;
                self.say(&format!("badge = {v}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("badge takes 'on' or 'off'")),
        }
    }

    fn cmd_position(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        let known = POSITIONS.join(" ");
        match value {
            None => {
                let v = self.get_or("Appearance", "NotifyPosition", "top-right");
                let x = self.get_or("Appearance", "NotifyMarginX", "0");
                let y = self.get_or("Appearance", "NotifyMarginY", "0");
                self.say(&format!("position: {v}"));
                self.say(&format!("  known:  {known}"));
                self.say(&format!("  offset: x={x} y={y}"));
                Ok(())
            }
            Some(v) => {
                // US spelling in, UK spelling stored.
                let want = v.replacen("center", "centre", 1);
                if !POSITIONS.contains(&want.as_str()) {
                    return fail(Msg::new(
                        "unknown position '%1'; known: %2",
                        [v.to_string(), known],
                    ));
                }
                self.write_key("Appearance", "NotifyPosition", &want)?;
                self.say(&format!("position = {want}"));
                Ok(())
            }
        }
    }

    fn cmd_offset(&mut self, x: Option<&str>, y: Option<&str>) -> Result<(), CmdError> {
        match x {
            None => {
                let x = self.get_or("Appearance", "NotifyMarginX", "0");
                let y = self.get_or("Appearance", "NotifyMarginY", "0");
                self.say(&format!("offset: x={x} y={y}"));
                Ok(())
            }
            Some(x) => {
                let y = y.unwrap_or(x);
                self.write_key("Appearance", "NotifyMarginX", x)?;
                self.write_key("Appearance", "NotifyMarginY", y)?;
                self.say(&format!("offset = x={x} y={y}"));
                Ok(())
            }
        }
    }

    fn cmd_centre_position(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "CentrePosition", "right");
                self.say(&format!("centre-position: {v}"));
                Ok(())
            }
            Some(v @ ("left" | "right")) => {
                self.write_key("Appearance", "CentrePosition", v)?;
                self.say(&format!("centre-position = {v}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("centre-position takes 'left' or 'right'")),
        }
    }

    fn cmd_osd_position(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "OsdPosition", "top");
                self.say(&format!("osd-position: {v}"));
                Ok(())
            }
            Some(v @ ("top" | "bottom")) => {
                self.write_key("Appearance", "OsdPosition", v)?;
                self.say(&format!("osd-position = {v}"));
                Ok(())
            }
            Some("centre" | "center") => {
                self.write_key("Appearance", "OsdPosition", "centre")?;
                self.say("osd-position = centre");
                Ok(())
            }
            Some(_) => fail(Msg::plain("osd-position takes 'top', 'centre' or 'bottom'")),
        }
    }

    fn cmd_header(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        let known = HEADER_PARTS.join(" ");
        match value {
            None => {
                let cur = self.get("Appearance", "NotifyHeader").unwrap_or_default();
                if cur.is_empty() && !self.user_has_key("NotifyHeader") {
                    self.say(&format!("header: {HEADER_DEFAULT}  (default — all of it)"));
                } else if cur.is_empty() {
                    self.say("header: none (the row is hidden)");
                } else {
                    self.say(&format!("header: {cur}"));
                }
                self.say(&format!("  known:  {known}"));
                Ok(())
            }
            Some("none") => {
                self.write_key("Appearance", "NotifyHeader", "")?;
                self.say("header = none (row hidden; the card still shows summary and body)");
                Ok(())
            }
            Some("default" | "reset") => {
                self.write_key("Appearance", "NotifyHeader", HEADER_DEFAULT)?;
                self.say(&format!("header = {HEADER_DEFAULT}"));
                Ok(())
            }
            Some(v) => {
                for part in v.split(',').filter(|p| !p.is_empty()) {
                    if !HEADER_PARTS.contains(&part) {
                        return fail(Msg::new("unknown part '%1'; known: %2", [part.to_string(), known]));
                    }
                }
                self.write_key("Appearance", "NotifyHeader", v)?;
                self.say(&format!("header = {v} (applied live)"));
                Ok(())
            }
        }
    }

    fn cmd_icons(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let cur = self.get_or("Appearance", "IconStyle", "own");
                self.say(&format!("icons: {cur}"));
                if cur == "theme" {
                    self.say("  these have no equivalent in most themes and stay notiHub's:");
                    self.say("    mic-on, mic-muted, keyboard-brightness, bluetooth,");
                    self.say("    lock-caps, lock-num, lock-fn");
                }
                Ok(())
            }
            Some(v @ ("own" | "theme")) => {
                self.write_key("Appearance", "IconStyle", v)?;
                self.say(&format!("icons = {v} (applied live)"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("icons takes 'own' or 'theme'")),
        }
    }

    fn cmd_osd_icon(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "OsdIcon", "true");
                self.say(&format!("osd-icon: {v}"));
                Ok(())
            }
            Some(v @ ("on" | "true")) => {
                self.write_key("Appearance", "OsdIcon", "true")?;
                self.say(&format!("osd-icon = {}", if v == "on" { "on" } else { "on" }));
                Ok(())
            }
            Some("off" | "false") => {
                self.write_key("Appearance", "OsdIcon", "false")?;
                self.say("osd-icon = off");
                Ok(())
            }
            Some(_) => fail(Msg::plain("osd-icon takes 'on' or 'off'")),
        }
    }

    fn cmd_widgets(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        let known = WIDGETS.join(" ");
        match value {
            None => {
                let cur = self.get_or("Appearance", "Widgets", WIDGET_DEFAULT);
                self.say(&format!("widgets: {cur}"));
                if cur.split(',').any(|w| w == "notifications") {
                    self.say("  (an order — the centre lays them out like this)");
                } else {
                    self.say("  (a set — add 'notifications' to control the order)");
                }
                self.say(&format!("  known:   {known}"));
                Ok(())
            }
            Some("default" | "reset") => {
                self.write_key("Appearance", "Widgets", WIDGET_DEFAULT)?;
                self.say(&format!("widgets = {WIDGET_DEFAULT}"));
                Ok(())
            }
            Some(v) => {
                for w in v.split(',').filter(|w| !w.is_empty()) {
                    if !WIDGETS.contains(&w) {
                        return fail(Msg::new("unknown widget '%1'; known: %2", [w.to_string(), known]));
                    }
                }
                if !v.split(',').any(|w| w == "notifications") {
                    self.warn("note: no 'notifications' in the list, so it is read as a set");
                }
                self.write_key("Appearance", "Widgets", v)?;
                self.say(&format!("widgets = {v}"));
                Ok(())
            }
        }
    }

    fn cmd_level(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let v = self.get_or("Appearance", "LevelStyle", "segmented");
                self.say(&format!("level: {v}"));
                Ok(())
            }
            Some(v @ ("segmented" | "bar")) => {
                self.write_key("Appearance", "LevelStyle", v)?;
                self.say(&format!("level = {v}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("usage: notihubctl level [segmented|bar]")),
        }
    }

    // ---- rules / focus ---------------------------------------------------

    fn cmd_rules(&mut self) -> Result<(), CmdError> {
        let raw = self.user_raw();
        let names = rule_names(&raw);
        if names.is_empty() {
            self.say("(no rules)");
            return Ok(());
        }
        for name in names {
            self.say(&format!("\n{name}:"));
            let want = format!("[Rule {name}]");
            let mut inside = false;
            for line in raw.lines() {
                if line == want {
                    inside = true;
                    continue;
                }
                if line.starts_with('[') {
                    inside = false;
                }
                if inside && !line.trim().is_empty() {
                    self.say(&format!("  {line}"));
                }
            }
        }
        Ok(())
    }

    fn cmd_focus(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        let cur = self.get_or("Notifications", "Focus", "");
        match value {
            None => {
                self.say(&format!("focus: {}", if cur.is_empty() { "off" } else { &cur }));
                let modes = focus_names(&self.user_raw());
                if modes.is_empty() {
                    self.say("  (no modes defined — see 'focus-set')");
                } else {
                    self.say(&format!("  defined: {}", modes.join(" ")));
                }
                Ok(())
            }
            Some("off" | "none") => {
                self.write_key("Notifications", "Focus", "")?;
                self.say("focus off");
                Ok(())
            }
            Some(name) => {
                if !self.user_has_exact_line(&format!("[Focus {name}]")) {
                    return fail(Msg::new(
                        "no focus mode '%1'; define one with: notihubctl focus-set %1 allow=App,App",
                        [name, name],
                    ));
                }
                self.write_key("Notifications", "Focus", name)?;
                self.say(&format!("focus = {name}"));
                Ok(())
            }
        }
    }

    // ---- themes ----------------------------------------------------------

    fn cmd_themes(&mut self) -> Result<(), CmdError> {
        self.say("search path (first match wins):");
        for dir in self.env.search_dirs() {
            if !dir.is_dir() {
                continue;
            }
            self.say(&format!("  {}", dir.display()));
            let mut names: Vec<String> = fs::read_dir(&dir)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let path = e.path();
                    if path.extension().and_then(|x| x.to_str()) == Some("json") {
                        path.file_stem().map(|s| s.to_string_lossy().to_string())
                    } else {
                        None
                    }
                })
                .collect();
            names.sort();
            for n in names {
                self.say(&format!("      {n}"));
            }
        }
        self.say("");
        let cur = self.get_or("Appearance", "ThemeFile", "(built-in)");
        self.say(&format!("current: {cur}"));
        Ok(())
    }

    fn cmd_theme_file(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None | Some("") => {
                let cur = self.get_or("Appearance", "ThemeFile", "(built-in)");
                self.say(&format!("theme-file: {cur}"));
                Ok(())
            }
            Some("none" | "default" | "reset") => {
                self.delete_key("Appearance", "ThemeFile")?;
                self.say("theme-file = (built-in)");
                Ok(())
            }
            Some(v) => {
                if !validate_theme_name(v) {
                    return fail(Msg::new(
                        "invalid theme name '%1': use a single theme name without path separators",
                        [v.to_string()],
                    ));
                }
                self.write_key("Appearance", "ThemeFile", v)?;
                self.say(&format!("theme-file = {v}"));
                Ok(())
            }
        }
    }

    fn cmd_edit_theme(&mut self) -> Result<(), CmdError> {
        let dest = self.env.paths.user_themes_dir();
        let cur = self.get_or("Appearance", "ThemeFile", "glass-dark");
        if !validate_theme_name(&cur) {
            return fail(Msg::new(
                "invalid theme name '%1': use a single theme name without path separators",
                [cur],
            ));
        }
        if let Err(e) = fs::create_dir_all(&dest) {
            return fail(Msg::new(
                "Could not write %1: %2",
                [dest.display().to_string(), e.to_string()],
            ));
        }
        let target = match theme_target_in(&dest, &cur) {
            Ok(target) => target,
            Err(reason) => {
                return fail(Msg::new(
                    "invalid theme target for '%1': %2",
                    [cur.clone(), reason.to_string()],
                ))
            }
        };
        if !target.is_file() {
            for dir in [
                self.env.paths.data_themes_dir(),
                self.env.paths.system_themes_dir(),
                self.env.self_dir.join("../themes"),
            ] {
                let src = dir.join(format!("{cur}.json"));
                if src.is_file() {
                    if let Err(e) = fs::copy(&src, &target) {
                        return fail(Msg::new(
                            "Could not write %1: %2",
                            [target.display().to_string(), e.to_string()],
                        ));
                    }
                    break;
                }
            }
        }
        if !target.is_file() {
            return fail(Msg::new("no theme '%1' found to copy", [cur]));
        }
        self.write_key("Appearance", "ThemeFile", &cur)?;
        self.say(&format!("editing {} (saves apply live)", target.display()));
        let editor = self
            .env
            .visual
            .clone()
            .or_else(|| self.env.editor.clone())
            .unwrap_or_else(|| "nano".to_string());
        let parts = split_command_line(&editor).map_err(|e| {
            CmdError::Msg(Msg::new("Could not run %1: %2", [editor.clone(), e]))
        })?;
        let Some((program, extra)) = parts.split_first() else {
            return Err(CmdError::Msg(Msg::new(
                "Could not run %1: %2",
                [editor.clone(), "empty command".to_string()],
            )));
        };
        let mut args: Vec<&OsStr> = extra.iter().map(|s| OsStr::new(s.as_str())).collect();
        args.push(target.as_os_str());
        let _ = self.out.flush();
        let _ = self.err.flush();
        let code = self
            .runner
            .spawn_interactive(program, &args)
            .map_err(|e| CmdError::Msg(Msg::new("Could not run %1: %2", [editor.clone(), e.to_string()])))?;
        if code == 0 {
            Ok(())
        } else {
            Err(CmdError::Code(code))
        }
    }

    fn cmd_module(&mut self, name: Option<&str>, value: Option<&str>) -> Result<(), CmdError> {
        let Some(name) = name else {
            self.say("modules:");
            for k in ["Notifications", "NotificationCentre", "Osd", "LockKeys"] {
                let v = self.get_or("Modules", k, "true");
                self.say(&format!("  {k:<20} {v}"));
            }
            return Ok(());
        };
        let key = match name {
            "notifications" => "Notifications",
            "centre" | "center" => "NotificationCentre",
            "osd" => "Osd",
            "lockkeys" => "LockKeys",
            other => {
                return fail(Msg::new(
                    "unknown module: %1 (notifications, centre, osd, lockkeys)",
                    [other],
                ))
            }
        };
        match value {
            None | Some("") => {
                let v = self.get_or("Modules", key, "true");
                self.say(&format!("{key}: {v}"));
            }
            Some(v) => {
                let stored = match v {
                    "on" | "true" => "true",
                    "off" | "false" => "false",
                    _ => return fail(Msg::plain("use on or off")),
                };
                self.write_key("Modules", key, stored)?;
                self.say(&format!("{key} = {stored}"));
                self.say("modules are read at startup — run: notihubctl restart");
            }
        }
        Ok(())
    }

    // ---- OSD -------------------------------------------------------------

    fn cmd_osd_volume(&mut self, mode: &str) -> Result<(), CmdError> {
        if self.runner.have("wpctl") {
            match mode {
                "raise" => {
                    self.exec_ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])?;
                    self.exec_ok(
                        "wpctl",
                        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"],
                    )?;
                }
                "lower" => {
                    self.exec_ok("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"])?;
                }
                "mute" => {
                    self.exec_ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])?;
                }
                n => {
                    let percent = format!("{n}%");
                    self.exec_ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])?;
                    self.exec_ok("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &percent])?;
                }
            }
        } else if self.runner.have("pactl") {
            match mode {
                "raise" => {
                    self.exec_ok("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "0"])?;
                    self.exec_ok("pactl", &["set-sink-volume", "@DEFAULT_SINK@", "+5%"])?;
                }
                "lower" => {
                    self.exec_ok("pactl", &["set-sink-volume", "@DEFAULT_SINK@", "-5%"])?;
                }
                "mute" => {
                    self.exec_ok("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"])?;
                }
                n => {
                    let percent = format!("{n}%");
                    self.exec_ok("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "0"])?;
                    self.exec_ok("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &percent])?;
                }
            }
        } else {
            return fail(Msg::plain("no wpctl or pactl found"));
        }
        let percent = self.volume_percent();
        self.client.volume_changed(percent, 100).map_err(daemon_msg)
    }

    fn volume_percent(&mut self) -> i32 {
        if self.runner.have("wpctl") {
            return self
                .exec("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
                .ok()
                .map(|r| wpctl_volume(&r.stdout))
                .unwrap_or(0);
        }
        if self.runner.have("pactl") {
            let muted = self
                .exec("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
                .ok()
                .map(|r| r.stdout.split_whitespace().nth(1) == Some("yes"))
                .unwrap_or(false);
            if muted {
                return 0;
            }
            return self
                .exec("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
                .ok()
                .and_then(|r| first_percent(&r.stdout))
                .unwrap_or(0);
        }
        0
    }

    fn mic_percent(&mut self) -> i32 {
        if self.runner.have("wpctl") {
            self.exec("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
                .ok()
                .map(|r| wpctl_volume(&r.stdout))
                .unwrap_or(0)
        } else {
            0
        }
    }

    fn cmd_osd_mic(&mut self, mode: &str) -> Result<(), CmdError> {
        if !self.runner.have("wpctl") {
            return fail(Msg::plain("no wpctl found"));
        }
        if mode == "mute" {
            self.exec_ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])?;
        } else {
            let percent = format!("{mode}%");
            self.exec_ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "0"])?;
            self.exec_ok("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &percent])?;
        }
        let percent = self.mic_percent();
        self.client.microphone_volume_changed(percent).map_err(daemon_msg)
    }

    fn cmd_osd_brightness(&mut self, mode: &str) -> Result<(), CmdError> {
        if !self.runner.have("brightnessctl") {
            return fail(Msg::plain("brightnessctl not found"));
        }
        match mode {
            "raise" => {
                self.exec_ok("brightnessctl", &["-q", "set", "5%+"])?;
            }
            "lower" => {
                self.exec_ok("brightnessctl", &["-q", "set", "5%-"])?;
            }
            n => {
                let percent = format!("{n}%");
                self.exec_ok("brightnessctl", &["-q", "set", &percent])?;
            }
        }
        let percent = self.brightness_percent();
        self.client.brightness_changed(percent).map_err(daemon_msg)
    }

    fn brightness_percent(&mut self) -> i32 {
        if !self.runner.have("brightnessctl") {
            return 0;
        }
        let cur = self
            .exec("brightnessctl", &["g"])
            .ok()
            .and_then(|r| r.stdout.trim().parse::<i64>().ok());
        let max = self
            .exec("brightnessctl", &["m"])
            .ok()
            .and_then(|r| r.stdout.trim().parse::<i64>().ok());
        match (cur, max) {
            (Some(c), Some(m)) if m > 0 => (c * 100 / m) as i32,
            _ => 0,
        }
    }

    // ---- sounds / snoozed ------------------------------------------------

    fn cmd_sounds(&mut self) -> Result<(), CmdError> {
        let theme = kde_sound_theme(&self.env.home);
        let shown = theme
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "freedesktop (default)".to_string());
        self.say(&format!("sound theme in use: {shown}"));
        self.say("");
        self.say("names your themes provide (any of these works as sound=NAME):");
        for base in [self.env.paths.data_home.join("sounds"), PathBuf::from("/usr/share/sounds")] {
            if !base.is_dir() {
                continue;
            }
            let mut themes: Vec<PathBuf> = fs::read_dir(&base)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            themes.sort();
            for dir in themes {
                let mut names = BTreeSet::new();
                collect_sound_names(&dir, &mut names);
                if names.is_empty() {
                    continue;
                }
                let theme_name = dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.say("");
                self.say(&format!("  [{theme_name}]"));
                for line in fold_names(&names) {
                    self.say(&format!("    {line}"));
                }
            }
        }
        self.say("");
        self.say("custom: put a file at ~/.local/share/sounds/<theme>/stereo/<name>.oga");
        self.say("        or point a rule straight at one: sound=/path/to/ding.ogg");
        Ok(())
    }

    fn cmd_sound(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let enabled = self.get_or("Sounds", "Enabled", "true");
                let osd = self.get_or("Sounds", "Osd", "false");
                self.say(&format!("sound: {enabled}  (osd: {osd})"));
                Ok(())
            }
            Some(v @ ("on" | "true" | "off" | "false")) => {
                let stored = if v == "on" || v == "true" { "true" } else { "false" };
                let shown = if stored == "true" { "on" } else { "off" };
                self.write_key("Sounds", "Enabled", stored)?;
                self.say(&format!("sound = {shown}"));
                Ok(())
            }
            Some(_) => fail(Msg::plain("sound takes 'on' or 'off'")),
        }
    }

    fn cmd_osd_sound(&mut self, value: Option<&str>) -> Result<(), CmdError> {
        match value {
            None => {
                let on = self.get_or("Sounds", "Osd", "false");
                self.say(&format!("osd-sound: {on}"));
                let v = self.get("Sounds", "OsdSound").unwrap_or_default();
                let shown = if v.is_empty() { "audio-volume-change (theme)".to_string() } else { v };
                self.say(&format!("volume sound: {shown}"));
                Ok(())
            }
            Some(v @ ("on" | "true")) => {
                self.write_key("Sounds", "Osd", "true")?;
                self.say(&format!("osd-sound = {}", if v == "on" { "on" } else { "on" }));
                Ok(())
            }
            Some("off" | "false") => {
                self.write_key("Sounds", "Osd", "false")?;
                self.say("osd-sound = off");
                Ok(())
            }
            Some("default") => {
                self.write_key("Sounds", "OsdSound", "")?;
                self.say("volume sound = audio-volume-change (theme)");
                Ok(())
            }
            Some(v) => {
                if v.starts_with('/') || v.starts_with("~/") {
                    let expanded = if let Some(rest) = v.strip_prefix("~/") {
                        self.env.home.join(rest)
                    } else {
                        PathBuf::from(v)
                    };
                    if !expanded.is_file() {
                        self.warn(&format!("warning: no file at {v}"));
                    }
                }
                self.write_key("Sounds", "OsdSound", v)?;
                self.say(&format!("volume sound = {v}"));
                if self.get_or("Sounds", "Osd", "false") != "true" {
                    self.say("note: osd-sound is off; 'notihubctl osd-sound on' to hear it");
                }
                Ok(())
            }
        }
    }

    fn cmd_snoozed(&mut self) -> Result<(), CmdError> {
        let store = SnoozeStore::new(self.env.paths.snooze_file());
        let items = store.items();
        if items.is_empty() {
            self.say("nothing snoozed");
            return Ok(());
        }
        let offset = self.env.now.offset();
        let now = self.env.now.with_timezone(offset);
        for item in items {
            let app = item.notification.app_name.as_str();
            let summary = item.notification.summary.as_str();
            let wake = item.wake_at.with_timezone(offset);
            let secs = wake.signed_duration_since(now).num_seconds();
            let mins = secs.div_euclid(60);
            let when = if mins >= 0 {
                format!("{} (in {}m)", wake.format("%H:%M"), mins)
            } else {
                format!("{} (due)", wake.format("%H:%M"))
            };
            self.say(&format!(
                "  {:<18} {:<34} {}",
                truncate_chars(app, 18),
                truncate_chars(summary, 34),
                when
            ));
        }
        Ok(())
    }

    // ---- output ----------------------------------------------------------

    fn output_tools_present(&self) -> bool {
        self.runner.have("kscreen-doctor")
            || self.runner.have("hyprctl")
            || self.runner.have("wlr-randr")
    }

    fn list_outputs(&mut self) -> Vec<String> {
        if self.runner.have("kscreen-doctor") {
            let Some(r) = self.exec("kscreen-doctor", &["-o"]).ok() else {
                return Vec::new();
            };
            let text = strip_ansi(&r.stdout);
            let mut out = Vec::new();
            for line in text.lines() {
                let Some(rest) = line.strip_prefix("Output: ") else { continue };
                let mut parts = rest.split_whitespace();
                let Some(num) = parts.next() else { continue };
                if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if let Some(name) = parts.next() {
                    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                        out.push(name.to_string());
                    }
                }
            }
            return out;
        }
        if self.runner.have("hyprctl") {
            let Some(r) = self.exec("hyprctl", &["monitors", "-j"]).ok() else {
                return Vec::new();
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&r.stdout) else {
                return Vec::new();
            };
            return value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(str::to_string))
                .collect();
        }
        if self.runner.have("wlr-randr") {
            let Some(r) = self.exec("wlr-randr", &[]).ok() else {
                return Vec::new();
            };
            return r
                .stdout
                .lines()
                .filter_map(|line| {
                    let first = line.split_whitespace().next()?;
                    let ok = first
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
                        && first.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false);
                    if ok { Some(first.to_string()) } else { None }
                })
                .collect();
        }
        Vec::new()
    }

    fn cmd_output(&mut self, surface: Option<&str>, value: Option<&str>) -> Result<(), CmdError> {
        let shared = self.get_or("Appearance", "Output", "current");
        let effective = |ctx: &Ctx, key: &str| -> String {
            match ctx.get("Appearance", key).filter(|v| !v.is_empty()) {
                Some(v) => v,
                None => format!("{shared} (shared)"),
            }
        };
        let Some(surface) = surface else {
            let popups = effective(self, "NotifyOutput");
            let osd = effective(self, "OsdOutput");
            let centre = effective(self, "CentreOutput");
            self.say(&format!("shared:  {shared}"));
            self.say(&format!("popups:  {popups}"));
            self.say(&format!("osd:     {osd}"));
            self.say(&format!("centre:  {centre}"));
            self.say("available:");
            if !self.output_tools_present() {
                self.say("  (no kscreen-doctor, hyprctl or wlr-randr found)");
            } else {
                for name in self.list_outputs() {
                    self.say(&format!("  {name}"));
                }
            }
            return Ok(());
        };
        match surface {
            "popups" | "osd" | "centre" => {
                let key = match surface {
                    "popups" => "NotifyOutput",
                    "osd" => "OsdOutput",
                    _ => "CentreOutput",
                };
                let Some(value) = value else {
                    let current = effective(self, key);
                    self.say(&format!("{surface}: {current}"));
                    return Ok(());
                };
                let value = if value == "default" { "" } else { value };
                if !matches!(value, "" | "current" | "primary") {
                    let outputs = self.list_outputs();
                    if !outputs.iter().any(|o| o == value) {
                        self.warn(&format!(
                            "warning: no output named '{value}' right now; it will follow the active screen until one appears"
                        ));
                    }
                }
                self.write_key("Appearance", key, value)?;
                let shown = if value.is_empty() { format!("{shared} (shared)") } else { value.to_string() };
                self.say(&format!("{surface} output = {shown} (applies next time it appears)"));
                Ok(())
            }
            other => {
                if !matches!(other, "current" | "primary") {
                    let outputs = self.list_outputs();
                    if !outputs.iter().any(|o| o == other) {
                        self.warn(&format!(
                            "warning: no output named '{other}' right now; it will follow the active screen until one appears"
                        ));
                    }
                }
                self.write_key("Appearance", "Output", other)?;
                self.say(&format!("shared output = {other} (applies next time each surface appears)"));
                Ok(())
            }
        }
    }

    // ---- test / export / import / service --------------------------------

    fn cmd_test(&mut self) -> Result<(), CmdError> {
        let mut candidates = vec![self.env.self_dir.join("demo-notifications.sh")];
        candidates.push(PathBuf::from("/usr/share/notihub/demo-notifications.sh"));
        let Some(script) = candidates.into_iter().find(|p| is_executable(p)) else {
            return fail(Msg::plain("demo script not found"));
        };
        let _ = self.out.flush();
        let _ = self.err.flush();
        let code = self
            .runner
            .spawn_interactive(&script.to_string_lossy(), &[])
            .map_err(|e| {
                CmdError::Msg(Msg::new(
                    "Could not run %1: %2",
                    [script.display().to_string(), e.to_string()],
                ))
            })?;
        if code == 0 { Ok(()) } else { Err(CmdError::Code(code)) }
    }

    /// Perform the export without printing, used by `import` for the backup.
    fn export_to(&mut self, out_file: &str, with_history: bool) -> Result<Vec<String>, CmdError> {
        let tmp = tempfile::Builder::new()
            .prefix("notihub-export-")
            .tempdir()
            .map_err(|e| CmdError::Msg(Msg::new("Could not write %1: %2", [out_file.to_string(), e.to_string()])))?;
        let stage = tmp.path().join("notihub");
        fs::create_dir_all(&stage)
            .map_err(|e| CmdError::Msg(Msg::new("Could not write %1: %2", [stage.display().to_string(), e.to_string()])))?;
        let copy = |src: &Path, dst: &Path, this: &Ctx| -> Result<(), CmdError> {
            if let Err(e) = fs::copy(src, dst) {
                return Err(CmdError::Msg(Msg::new(
                    "Could not write %1: %2",
                    [dst.display().to_string(), e.to_string()],
                )));
            }
            let _ = this;
            Ok(())
        };
        let user_cfg = self.env.paths.user_config_file();
        if user_cfg.is_file() {
            copy(&user_cfg, &stage.join("notihubrc"), self)?;
        }
        let user_themes = self.env.paths.user_themes_dir();
        if user_themes.is_dir() {
            copy_tree(&user_themes, &stage.join("themes-config")).map_err(|e| {
                CmdError::Msg(Msg::new("Could not write %1: %2", [stage.join("themes-config").display().to_string(), e.to_string()]))
            })?;
        }
        let data_themes = self.env.paths.data_themes_dir();
        if data_themes.is_dir() {
            copy_tree(&data_themes, &stage.join("themes-data")).map_err(|e| {
                CmdError::Msg(Msg::new("Could not write %1: %2", [stage.join("themes-data").display().to_string(), e.to_string()]))
            })?;
        }
        if with_history {
            let history = self.env.paths.history_file();
            if history.is_file() {
                copy(&history, &stage.join("history.json"), self)?;
            }
            let snoozed = self.env.paths.snooze_file();
            if snoozed.is_file() {
                copy(&snoozed, &stage.join("snoozed.json"), self)?;
            }
        }
        let version = self.client.version().unwrap_or_else(|_| "unknown".to_string());
        let manifest = format!(
            "notiHub config export\nversion: {version}\ndate: {}\nhistory: {}\n",
            self.env.now.to_rfc3339_opts(SecondsFormat::Secs, false),
            if with_history { "included" } else { "excluded" }
        );
        let manifest_path = stage.join("MANIFEST");
        fs::write(&manifest_path, manifest)
            .map_err(|e| CmdError::Msg(Msg::new("Could not write %1: %2", [manifest_path.display().to_string(), e.to_string()])))?;
        let tmp_arg = tmp.path().to_string_lossy().to_string();
        self.exec_ok("tar", &["-czf", out_file, "-C", &tmp_arg, "notihub"])?;
        let listing = self.exec_ok("tar", &["-tzf", out_file])?;
        let entries: Vec<String> = listing
            .stdout
            .lines()
            .map(|l| l.to_string())
            .collect();
        Ok(entries)
    }

    fn cmd_export(&mut self, file: Option<&str>, with_history: bool) -> Result<(), CmdError> {
        let default_name = format!("notihub-config-{}.tar.gz", self.env.now.format("%Y%m%d"));
        let out_file = file.unwrap_or(&default_name).to_string();
        let entries = self.export_to(&out_file, with_history)?;
        self.say(&format!("exported to {out_file}"));
        for entry in entries {
            self.say(&format!("  {entry}"));
        }
        Ok(())
    }

    fn cmd_import(&mut self, input: &str) -> Result<(), CmdError> {
        let src = PathBuf::from(input);
        if !src.is_file() {
            return fail(Msg::new("no such file: %1", [input.to_string()]));
        }
        let tmp = tempfile::Builder::new()
            .prefix("notihub-import-")
            .tempdir()
            .map_err(|e| CmdError::Msg(Msg::new("Could not write %1: %2", [input.to_string(), e.to_string()])))?;
        let tmp_arg = tmp.path().to_string_lossy().to_string();
        // Inspect the archive before extracting: reject path traversal and
        // anything that is not a plain file or directory (symlinks, hard
        // links, devices, FIFOs) so extraction cannot escape the temp dir.
        let listing = self.exec("tar", &["-tzf", input])?;
        if !listing.success() {
            return fail(Msg::new("could not read %1", [input.to_string()]));
        }
        let verbose = self.exec("tar", &["-tvzf", input])?;
        if !verbose.success() {
            return fail(Msg::new("could not read %1", [input.to_string()]));
        }
        if let Err(detail) = validate_archive_listing(&listing.stdout, &verbose.stdout) {
            return fail(Msg::new("%1: %2", [input.to_string(), detail]));
        }
        let extract = self.exec(
            "tar",
            &[
                "-xzf",
                input,
                "-C",
                &tmp_arg,
                "--no-same-owner",
                "--no-same-permissions",
            ],
        )?;
        if !extract.success() {
            return fail(Msg::new("could not read %1", [input.to_string()]));
        }
        let stage = tmp.path().join("notihub");
        if !is_dir_nofollow(&stage) {
            return fail(Msg::new("%1 is not a notiHub export", [input.to_string()]));
        }
        let backup_name = format!(
            "notihub-backup-{}.tar.gz",
            self.env.now.format("%Y%m%d%H%M%S")
        );
        let backup = self.env.paths.config_home.join(&backup_name);
        let backup_str = backup.to_string_lossy().to_string();
        self.export_to(&backup_str, false).map_err(|e| {
            let detail = match &e {
                CmdError::Msg(msg) => msg.render(self.env.lang),
                CmdError::Code(code) => format!("exit status {code}"),
            };
            CmdError::Msg(Msg::new(
                "Could not back up existing config to %1: %2",
                [backup_str.clone(), detail],
            ))
        })?;
        self.say(&format!("existing config backed up to {backup_str}"));
        let map_write = |dst: &Path, e: std::io::Error| -> CmdError {
            CmdError::Msg(Msg::new(
                "Could not write %1: %2",
                [dst.display().to_string(), e.to_string()],
            ))
        };
        let src_rc = stage.join("notihubrc");
        if is_regular_file_nofollow(&src_rc) {
            let dst = self.env.paths.user_config_file();
            write_import_file_under(&self.env.paths.config_home, &src_rc, &dst)
                .map_err(|e| map_write(&dst, e))?;
            self.say("  restored notihubrc");
        }
        let src_themes = stage.join("themes-config");
        if is_dir_nofollow(&src_themes) {
            let dst = self.env.paths.user_themes_dir();
            copy_tree_under(&self.env.paths.config_home, &src_themes, &dst)
                .map_err(|e| map_write(&dst, e))?;
            self.say("  restored ~/.config themes");
        }
        let src_data_themes = stage.join("themes-data");
        if is_dir_nofollow(&src_data_themes) {
            let dst = self.env.paths.data_themes_dir();
            copy_tree_under(&self.env.paths.data_home, &src_data_themes, &dst)
                .map_err(|e| map_write(&dst, e))?;
            self.say("  restored ~/.local/share themes");
        }
        for (name, dst) in [
            ("history.json", self.env.paths.history_file()),
            ("snoozed.json", self.env.paths.snooze_file()),
        ] {
            let src_file = stage.join(name);
            if is_regular_file_nofollow(&src_file) {
                write_import_file_under(&self.env.paths.data_home, &src_file, &dst)
                    .map_err(|e| map_write(&dst, e))?;
                self.say(&format!("  restored {name}"));
            }
        }
        self.say(&format!("imported from {input}"));
        self.say("Modules are read at startup; run 'notihubctl restart' to apply everything.");
        Ok(())
    }

    fn cmd_restart(&mut self) -> Result<(), CmdError> {
        self.exec_ok("systemctl", &["--user", "restart", "notihub.service"])?;
        self.say("restarted");
        Ok(())
    }

    fn cmd_log(&mut self) -> Result<(), CmdError> {
        let _ = self.out.flush();
        let _ = self.err.flush();
        let code = self
            .runner
            .spawn_interactive("journalctl", &["--user".as_ref(), "-u".as_ref(), "notihub".as_ref(), "-f".as_ref()])
            .map_err(|e| CmdError::Msg(Msg::new("Could not run %1: %2", ["journalctl".to_string(), e.to_string()])))?;
        if code == 0 { Ok(()) } else { Err(CmdError::Code(code)) }
    }
}

// ---- free helpers --------------------------------------------------------

fn rule_names(raw: &str) -> Vec<String> {
    let mut names: Vec<String> = raw
        .lines()
        .filter_map(|l| l.strip_prefix("[Rule ").and_then(|s| s.strip_suffix(']')))
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

fn focus_names(raw: &str) -> Vec<String> {
    let mut names: Vec<String> = raw
        .lines()
        .filter_map(|l| l.strip_prefix("[Focus ").and_then(|s| s.strip_suffix(']')))
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

fn wpctl_volume(stdout: &str) -> i32 {
    let tokens: Vec<&str> = stdout.split_whitespace().collect();
    if tokens.get(2) == Some(&"[MUTED]") {
        return 0;
    }
    match tokens.get(1).and_then(|t| t.parse::<f64>().ok()) {
        Some(v) => (v * 100.0 + 0.5) as i32,
        None => 0,
    }
}

/// First run of digits immediately followed by '%'.
fn first_percent(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'%' {
                return text[start..i].parse::<i32>().ok();
            }
        } else {
            i += 1;
        }
    }
    None
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(n) = chars.next() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    copy_tree_depth(src, dst, 0)
}

fn copy_tree_under(root: &Path, src: &Path, dst: &Path) -> std::io::Result<()> {
    validate_destination_ancestors(root, dst)?;
    copy_tree(src, dst)
}

const MAX_TREE_DEPTH: usize = 32;

/// Atomically replace `dst` with a copy of `src`, always using mode 0600.
/// The old file is only replaced after the temporary file is fully written,
/// so a failure leaves any existing destination untouched.
fn write_import_file(src: &Path, dst: &Path) -> io::Result<()> {
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut input = fs::File::open(src)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut input, tmp.as_file_mut())?;
    tmp.as_file().flush()?;
    tmp.as_file().sync_all()?;
    tmp.as_file().set_permissions(fs::Permissions::from_mode(0o600))?;
    tmp.persist(dst).map_err(|e| e.error)?;
    Ok(())
}

/// Check every component from the XDG base directory down to `target` for
/// symlinks before any create_dir_all/write can follow one.
fn validate_destination_ancestors(root: &Path, target: &Path) -> io::Result<()> {
    let relative = target.strip_prefix(root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is outside {}", target.display(), root.display()),
        )
    })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("refusing to follow symlink at {}", current.display()),
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_import_file_under(root: &Path, src: &Path, dst: &Path) -> io::Result<()> {
    validate_destination_ancestors(root, dst)?;
    write_import_file(src, dst)
}

fn check_target_has_no_symlink(dst: &Path, want_dir: bool) -> io::Result<()> {
    match fs::symlink_metadata(dst) {
        Ok(meta) => {
            let kind = meta.file_type();
            if kind.is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("refusing to follow symlink at {}", dst.display()),
                ));
            }
            if kind.is_dir() != want_dir {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("destination has an unexpected type: {}", dst.display()),
                ));
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Reject target symlinks anywhere the copy will write, before changing any
/// existing file. This keeps a partially-copied tree from mutating existing
/// data when a later entry turns out to be a symlink.
fn validate_copy_target(src: &Path, dst: &Path, depth: usize) -> io::Result<()> {
    if depth > MAX_TREE_DEPTH {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("directory nesting exceeds {MAX_TREE_DEPTH} levels"),
        ));
    }
    check_target_has_no_symlink(dst, true)?;
    if !is_dir_nofollow(dst) {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(src)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&from)?;
        let kind = meta.file_type();
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            validate_copy_target(&from, &to, depth + 1)?;
        } else if kind.is_file() {
            check_target_has_no_symlink(&to, false)?;
        }
    }
    Ok(())
}

fn copy_tree_depth(src: &Path, dst: &Path, depth: usize) -> std::io::Result<()> {
    if depth > MAX_TREE_DEPTH {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("directory nesting exceeds {MAX_TREE_DEPTH} levels"),
        ));
    }
    if depth == 0 {
        validate_copy_target(src, dst, 0)?;
    }
    fs::create_dir_all(dst)?;
    let mut entries: Vec<_> = fs::read_dir(src)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&from)?;
        let kind = meta.file_type();
        if kind.is_symlink() {
            // Never follow links: they can point outside the tree or loop.
            continue;
        }
        if kind.is_dir() {
            copy_tree_depth(&from, &to, depth + 1)?;
        } else if kind.is_file() {
            write_import_file(&from, &to)?;
        } else {
            // Sockets, FIFOs and device nodes are not part of a config backup.
            continue;
        }
    }
    Ok(())
}

fn is_regular_file_nofollow(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_file())
        .unwrap_or(false)
}

fn is_dir_nofollow(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

fn archive_entry_path_is_safe(entry: &str) -> bool {
    if entry.is_empty() || entry.starts_with('/') || entry.contains('\\') || entry.contains('\0') {
        return false;
    }
    let trimmed = entry.trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    trimmed
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn validate_archive_listing(names: &str, verbose: &str) -> Result<(), String> {
    for entry in names.lines() {
        if !archive_entry_path_is_safe(entry) {
            return Err(format!("unsafe archive entry: {entry}"));
        }
    }
    for line in verbose.lines() {
        if line.is_empty() {
            continue;
        }
        if !matches!(line.chars().next(), Some('-') | Some('d')) {
            return Err(format!("unsupported archive entry: {line}"));
        }
    }
    Ok(())
}

fn collect_sound_names(dir: &Path, names: &mut BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect_sound_names(&path, names);
        } else {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "oga" | "ogg" | "wav") {
                if let Some(stem) = path.file_stem() {
                    names.insert(stem.to_string_lossy().to_string());
                }
            }
        }
    }
}

fn fold_names(names: &BTreeSet<String>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for name in names {
        if line.is_empty() {
            line.push_str(name);
        } else if line.chars().count() + 1 + name.chars().count() > 74 {
            lines.push(std::mem::take(&mut line));
            line.push_str(name);
        } else {
            line.push(' ');
            line.push_str(name);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Read `[Sounds] Theme` from ~/.config/kdeglobals without a KConfig dependency.
fn kde_sound_theme(home: &Path) -> Option<String> {
    let text = fs::read_to_string(home.join(".config/kdeglobals")).ok()?;
    let mut in_sounds = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_sounds = trimmed == "[Sounds]";
            continue;
        }
        if in_sounds {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == "Theme" {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::CmdResult;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeState {
        runs: Vec<String>,
        spawns: Vec<String>,
        have: BTreeSet<String>,
        results: HashMap<String, CmdResult>,
        spawn_code: i32,
        extract: HashMap<String, String>,
        fail_czf: bool,
    }

    struct FakeRunner {
        state: Rc<RefCell<FakeState>>,
    }

    impl FakeRunner {
        fn new(state: &Rc<RefCell<FakeState>>) -> Self {
            Self { state: state.clone() }
        }
    }

    impl CommandRunner for FakeRunner {
        fn have(&self, program: &str) -> bool {
            self.state.borrow().have.contains(program)
        }

        fn run(&self, program: &str, args: &[&str]) -> std::io::Result<CmdResult> {
            let mut st = self.state.borrow_mut();
            let key = format!("{program} {}", args.join(" "));
            st.runs.push(key.clone());
            if program == "tar" && args.first() == Some(&"-xzf") {
                if let Some(pos) = args.iter().position(|a| *a == "-C") {
                    if let Some(dir) = args.get(pos + 1) {
                        let files: Vec<(String, String)> =
                            st.extract.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                        for (rel, content) in files {
                            let path = Path::new(dir).join("notihub").join(rel);
                            if let Some(parent) = path.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            let _ = fs::write(path, content);
                        }
                    }
                }
            }
            if program == "tar" && args.first() == Some(&"-czf") && st.fail_czf {
                return Ok(CmdResult {
                    status: Some(1),
                    stdout: String::new(),
                    stderr: "disk full".into(),
                });
            }
            Ok(st.results.get(&key).cloned().unwrap_or(CmdResult {
                status: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            }))
        }

        fn spawn_interactive(&self, program: &str, args: &[&std::ffi::OsStr]) -> std::io::Result<i32> {
            let mut st = self.state.borrow_mut();
            let mut full = program.to_string();
            for a in args {
                full.push(' ');
                full.push_str(&a.to_string_lossy());
            }
            st.spawns.push(full);
            Ok(st.spawn_code)
        }
    }

    #[derive(Default)]
    struct FakeClient {
        calls: RefCell<Vec<String>>,
        up: RefCell<bool>,
        dnd: RefCell<bool>,
        version: RefCell<String>,
        fail_version: RefCell<bool>,
    }

    impl FakeClient {
        fn new() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                up: RefCell::new(true),
                dnd: RefCell::new(false),
                version: RefCell::new("1.0.0".to_string()),
                fail_version: RefCell::new(false),
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl ControlClient for FakeClient {
        fn is_up(&self) -> bool {
            *self.up.borrow()
        }
        fn version(&self) -> Result<String, ClientError> {
            if *self.fail_version.borrow() {
                Err(ClientError::NotRunning)
            } else {
                self.calls.borrow_mut().push("Version".into());
                Ok(self.version.borrow().clone())
            }
        }
        fn dismiss_all(&self) -> Result<i32, ClientError> {
            self.calls.borrow_mut().push("DismissAll".into());
            Ok(2)
        }
        fn toggle_history(&self) -> Result<(), ClientError> {
            self.calls.borrow_mut().push("ToggleHistory".into());
            Ok(())
        }
        fn show_history(&self) -> Result<(), ClientError> {
            self.calls.borrow_mut().push("ShowHistory".into());
            Ok(())
        }
        fn search(&self, text: &str) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("Search {text}"));
            Ok(())
        }
        fn hide_history(&self) -> Result<(), ClientError> {
            self.calls.borrow_mut().push("HideHistory".into());
            Ok(())
        }
        fn toggle_do_not_disturb(&self) -> Result<bool, ClientError> {
            self.calls.borrow_mut().push("ToggleDoNotDisturb".into());
            let mut d = self.dnd.borrow_mut();
            *d = !*d;
            Ok(*d)
        }
        fn set_do_not_disturb(&self, on: bool) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("SetDoNotDisturb {on}"));
            *self.dnd.borrow_mut() = on;
            Ok(())
        }
        fn do_not_disturb(&self) -> Result<bool, ClientError> {
            self.calls.borrow_mut().push("DoNotDisturb".into());
            Ok(*self.dnd.borrow())
        }
        fn volume_changed(&self, percent: i32, max_percent: i32) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("VolumeChanged {percent} {max_percent}"));
            Ok(())
        }
        fn microphone_volume_changed(&self, percent: i32) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("MicrophoneVolumeChanged {percent}"));
            Ok(())
        }
        fn brightness_changed(&self, percent: i32) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("BrightnessChanged {percent}"));
            Ok(())
        }
        fn show_text(&self, icon: &str, text: &str) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("ShowText {icon} {text}"));
            Ok(())
        }
        fn reload(&self) -> Result<(), ClientError> {
            self.calls.borrow_mut().push("Reload".into());
            Ok(())
        }
        fn notification_owner_pid(&self) -> Result<Option<u32>, ClientError> {
            self.calls.borrow_mut().push("GetConnectionUnixProcessID".into());
            Ok(None)
        }
    }

    struct Harness {
        _tmp: tempfile::TempDir,
        env: CtlEnv,
        runner: Rc<RefCell<FakeState>>,
        client: Rc<FakeClient>,
    }

    impl Harness {
        fn new(lang: Lang) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().to_path_buf();
            let paths = XdgPaths {
                config_home: home.join("config"),
                data_home: home.join("data"),
                cache_home: home.join("cache"),
                runtime_dir: home.join("run"),
                data_dirs: vec![home.join("usrshare")],
            };
            let now = DateTime::parse_from_rfc3339("2027-01-01T12:00:00+00:00")
                .unwrap()
                .with_timezone(&Local);
            let env = CtlEnv {
                paths,
                system_config: home.join("etc/notihubrc"),
                home,
                lang,
                self_dir: tmp.path().join("bin"),
                visual: Some("true".into()),
                editor: Some("true".into()),
                now,
            };
            Self { _tmp: tmp, env, runner: Rc::new(RefCell::new(FakeState::default())), client: Rc::new(FakeClient::new()) }
        }

        fn run(&self, args: &[&str]) -> (i32, String, String) {
            let runner = FakeRunner::new(&self.runner);
            let mut out = Vec::new();
            let mut err = Vec::new();
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let code = run_ctl(&args, &self.env, &runner, self.client.as_ref(), &mut out, &mut err);
            (
                code,
                String::from_utf8(out).unwrap(),
                String::from_utf8(err).unwrap(),
            )
        }
    }

    #[test]
    fn help_and_version_do_not_touch_dbus_or_config() {
        let h = Harness::new(Lang::En);
        let (code, out, err) = h.run(&["--help"]);
        assert_eq!(code, 0);
        assert!(out.contains(&format!("notiHub {}", help::VERSION)));
        assert!(out.contains("Usage: notihubctl <command> [arguments]"));
        assert!(err.is_empty());
        let (code, out, _) = h.run(&["--version"]);
        assert_eq!(code, 0);
        assert_eq!(out, format!("{}\n", help::VERSION));
        assert!(h.client.calls().is_empty());
        assert!(!h.env.paths.user_config_file().exists());
    }

    #[test]
    fn help_is_chinese_for_zh_cn() {
        let h = Harness::new(Lang::ZhCn);
        let (code, out, _) = h.run(&["--help"]);
        assert_eq!(code, 0);
        assert!(out.contains("用法：notihubctl <命令> [参数]"));
        assert!(out.contains("命令："));
        assert!(out.contains("显示守护进程"));
    }

    #[test]
    fn unknown_command_exits_nonzero_with_localized_error() {
        let h = Harness::new(Lang::En);
        let (code, out, err) = h.run(&["frobnicate"]);
        assert_ne!(code, 0);
        assert!(out.is_empty());
        assert!(err.contains("Unknown command: frobnicate"));
        assert!(err.contains("Usage: notihubctl <command> [arguments]"));

        let zh = Harness::new(Lang::ZhCn);
        let (code, _, err) = zh.run(&["frobnicate"]);
        assert_ne!(code, 0);
        assert!(err.contains("未知命令：frobnicate"));
        assert!(err.contains("用法：notihubctl <命令> [参数]"));
    }

    #[test]
    fn unknown_option_and_missing_argument_exit_nonzero() {
        let h = Harness::new(Lang::En);
        let (code, _, err) = h.run(&["--nope"]);
        assert_ne!(code, 0);
        assert!(err.contains("Unknown option: --nope"));
        let (code, _, err) = h.run(&["get"]);
        assert_ne!(code, 0);
        assert!(err.contains("Missing argument for get <key>"));
        let (code, _, err) = h.run(&["dnd", "sometimes"]);
        assert_ne!(code, 0);
        assert!(err.contains("Invalid value for dnd: sometimes"));
    }

    #[test]
    fn status_does_not_require_daemon_and_shows_defaults() {
        let h = Harness::new(Lang::En);
        *h.client.up.borrow_mut() = false;
        let (code, out, _) = h.run(&["status"]);
        assert_eq!(code, 0);
        assert!(out.contains("control bus:   not responding"));
        assert!(out.contains("Enabled            true (default)"));
        assert!(out.contains("ThemeFile          (built-in) (default)"));
        assert!(out.contains("  Notifications      true"));
        assert!(out.contains("  (none)"));
    }

    #[test]
    fn get_set_writes_config_and_reloads() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["set", "Limit", "7"]);
        assert_eq!(code, 0);
        assert!(out.contains("Limit = 7 (applied live)"));
        let (code, out, _) = h.run(&["get", "Limit"]);
        assert_eq!(code, 0);
        assert_eq!(out, "7\n");
        assert_eq!(h.client.calls(), vec!["Reload"]);
    }

    #[test]
    fn set_unknown_key_warns_but_writes() {
        let h = Harness::new(Lang::En);
        let (code, out, err) = h.run(&["set", "Bogus", "1"]);
        assert_eq!(code, 0);
        assert!(out.contains("Bogus = 1 (applied live)"));
        assert!(err.contains("warning: 'Bogus' is not a known settings key"));
    }

    #[test]
    fn dnd_uses_daemon() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["dnd", "on"]);
        assert_eq!(code, 0);
        assert_eq!(out, "DND on\n");
        let (code, out, _) = h.run(&["dnd"]);
        assert_eq!(code, 0);
        assert_eq!(out, "DND: on\n");
        let (code, out, _) = h.run(&["dnd", "toggle"]);
        assert_eq!(code, 0);
        assert_eq!(out, "DND off\n");
        assert_eq!(
            h.client.calls(),
            vec!["SetDoNotDisturb true", "DoNotDisturb", "ToggleDoNotDisturb"]
        );
    }

    #[test]
    fn daemon_not_running_is_reported_on_stderr() {
        let h = Harness::new(Lang::En);
        *h.client.fail_version.borrow_mut() = true;
        let (code, out, err) = h.run(&["version"]);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert_eq!(err, "The notification daemon is not running\n");
        let zh = Harness::new(Lang::ZhCn);
        *zh.client.fail_version.borrow_mut() = true;
        let (code, _, err) = zh.run(&["version"]);
        assert_eq!(code, 1);
        assert_eq!(err, "通知守护进程未运行\n");
    }

    #[test]
    fn rules_and_focus_roundtrip() {
        let h = Harness::new(Lang::En);
        let (code, _, _) = h.run(&["rule-set", "Slack", "set_urgency=2", "skip_display=true"]);
        assert_eq!(code, 0);
        let (code, _, _) = h.run(&["rule-set", "Alpha", "appname=alpha"]);
        assert_eq!(code, 0);
        let (code, out, _) = h.run(&["rules"]);
        assert_eq!(code, 0);
        assert!(out.contains("\nAlpha:\n  appname=alpha\n"));
        assert!(out.contains("\nSlack:\n"));
        let (code, out, _) = h.run(&["rule-del", "Alpha"]);
        assert_eq!(code, 0);
        assert_eq!(out, "rule 'Alpha' deleted\n");
        let (code, _, err) = h.run(&["rule-del", "Alpha"]);
        assert_eq!(code, 1);
        assert!(err.contains("no rule 'Alpha'"));
        let (code, _, _) = h.run(&["rule-del", "Slack"]);
        assert_eq!(code, 0);

        let (code, _, _) = h.run(&["focus-set", "work", "allow=Slack,Discord", "block=Games"]);
        assert_eq!(code, 0);
        let (code, out, _) = h.run(&["focus"]);
        assert_eq!(code, 0);
        assert!(out.contains("focus: off"));
        assert!(out.contains("  defined: work"));
        let (code, _, err) = h.run(&["focus", "missing"]);
        assert_eq!(code, 1, "{err}");
        assert!(err.contains("no focus mode 'missing'"));
        let (code, out, _) = h.run(&["focus", "work"]);
        assert_eq!(code, 0);
        assert_eq!(out, "focus = work\n");
        let (code, _, _) = h.run(&["focus-del", "work"]);
        assert_eq!(code, 0);
        let (code, out, _) = h.run(&["get", "Focus"]);
        assert_eq!(code, 0);
        assert_eq!(out, "\n");
    }

    #[test]
    fn appearance_and_positions_validate() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["position", "top-center"]);
        assert_eq!(code, 0);
        assert_eq!(out, "position = top-centre\n");
        let (code, _, err) = h.run(&["position", "middle"]);
        assert_eq!(code, 1);
        assert!(err.contains("unknown position 'middle'"));
        let (code, _, _) = h.run(&["offset", "10"]);
        assert_eq!(code, 0);
        let (code, out, _) = h.run(&["offset"]);
        assert_eq!(code, 0);
        assert_eq!(out, "offset: x=10 y=10\n");
        let (code, _, _) = h.run(&["header", "none"]);
        assert_eq!(code, 0);
        let (code, out, _) = h.run(&["header"]);
        assert_eq!(code, 0);
        assert!(out.contains("header: none (the row is hidden)"));
        let (code, _, _) = h.run(&["widgets", "title,notifications"]);
        assert_eq!(code, 0);
        let (code, _, err) = h.run(&["widgets", "title,bogus"]);
        assert_eq!(code, 1);
        assert!(err.contains("unknown widget 'bogus'"));
        let (code, _, err) = h.run(&["accent", "blue"]);
        assert_eq!(code, 1);
        assert!(err.contains("accent must be a hex colour"));
        let (code, _, _) = h.run(&["accent", "#ff8800"]);
        assert_eq!(code, 0);
        assert!(h.env.paths.user_config_file().is_file());
    }

    #[test]
    fn accent_accepts_only_rgb_or_rrggbb_hex() {
        let h = Harness::new(Lang::En);
        for bad in [
            "#12345",
            "#1234567",
            "#12",
            "#12345678",
            "#ggg",
            "ff8800",
            "#",
        ] {
            let (code, _, err) = h.run(&["accent", bad]);
            assert_eq!(code, 1, "{bad}");
            assert!(err.contains("accent must be a hex colour"), "{err}");
        }
        for good in ["#abc", "#ABC", "#ff8800", "#FF8800"] {
            let (code, _, err) = h.run(&["accent", good]);
            assert_eq!(code, 0, "{good}: {err}");
        }
        assert_eq!(h.run(&["accent"]).1, "accent: #FF8800\n");
    }

    #[test]
    fn focus_set_is_atomic_and_rule_set_validates() {
        let h = Harness::new(Lang::En);
        let cfg_path = h.env.paths.user_config_file();

        let (code, _, err) = h.run(&["focus-set", "work", "allow=Slack", "bad=x"]);
        assert_eq!(code, 1);
        assert!(err.contains("focus-set takes allow= and block="), "{err}");
        assert!(!cfg_path.exists());
        assert!(h.client.calls().is_empty());

        let (code, _, err) = h.run(&["focus-set", "work", "allow=Slack,Discord", "block=Games"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(h.client.calls(), vec!["Reload"]);
        let cfg = Config::with_paths(cfg_path.clone(), h.env.system_config.clone());
        assert_eq!(cfg.get("Focus work", "Allow").as_deref(), Some("Slack,Discord"));
        assert_eq!(cfg.get("Focus work", "Block").as_deref(), Some("Games"));

        let (code, _, err) = h.run(&["rule-set", "bad", "appname=Thunderbird", "bogus=1"]);
        assert_eq!(code, 1);
        assert!(err.contains("unknown rule key 'bogus'"), "{err}");
        let raw = fs::read_to_string(&cfg_path).unwrap();
        assert!(!raw.contains("[Rule bad]"));

        let (code, _, err) = h.run(&["rule-set", "bad2", "appname=Thunderbird", "skip_display=maybe"]);
        assert_eq!(code, 1);
        assert!(err.contains("invalid value for skip_display"), "{err}");
        assert!(!fs::read_to_string(&cfg_path).unwrap().contains("[Rule bad2]"));

        for (key, value) in [
            ("match_urgency", "3"),
            ("set_urgency", "-1"),
            ("timeout", "-5"),
            ("snooze", "ten"),
            ("repeat_window", "-1"),
            ("appname", " "),
        ] {
            let pair = format!("{key}={value}");
            let (code, _, err) = h.run(&["rule-set", "bad3", &pair]);
            assert_eq!(code, 1, "{pair}");
            assert!(err.contains("invalid value"), "{pair}: {err}");
        }
        assert!(!fs::read_to_string(&cfg_path).unwrap().contains("[Rule bad3]"));

        let reloads_before = h.client.calls().len();
        let (code, out, err) = h.run(&[
            "rule-set",
            "Slack",
            "appname=Slack",
            "set_urgency=2",
            "skip_display=true",
        ]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("rule 'Slack' saved (applied live)"));
        assert_eq!(h.client.calls().len(), reloads_before + 1);
        assert_eq!(h.client.calls().last().map(String::as_str), Some("Reload"));
        let cfg = Config::with_paths(cfg_path, h.env.system_config.clone());
        assert_eq!(cfg.get("Rule Slack", "appname").as_deref(), Some("Slack"));
        assert_eq!(cfg.get("Rule Slack", "set_urgency").as_deref(), Some("2"));
        assert_eq!(cfg.get("Rule Slack", "skip_display").as_deref(), Some("true"));
    }

    #[test]
    fn theme_file_and_edit_theme_reject_path_escape() {
        let h = Harness::new(Lang::En);
        for bad in ["../evil", "/etc/passwd", "a/b", "a\\b", ".", ".."] {
            let (code, _, err) = h.run(&["theme-file", bad]);
            assert_eq!(code, 1, "{bad}");
            assert!(err.contains("invalid theme name"), "{bad}: {err}");
        }
        assert!(!h.env.paths.user_config_file().exists());

        let cfg_path = h.env.paths.user_config_file();
        fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
        fs::write(&cfg_path, "[Appearance]\nThemeFile=../escape\n").unwrap();
        let (code, _, err) = h.run(&["edit-theme"]);
        assert_eq!(code, 1);
        assert!(err.contains("invalid theme name"), "{err}");
        assert!(!h.env.paths.user_themes_dir().join("../escape.json").exists());
        assert!(h.runner.borrow().spawns.is_empty());

        let outside = h.env.home.join("outside.json");
        fs::write(&outside, "do not touch").unwrap();
        let dest = h.env.paths.user_themes_dir();
        fs::create_dir_all(&dest).unwrap();
        std::os::unix::fs::symlink(&outside, dest.join("glass-dark.json")).unwrap();
        fs::write(&cfg_path, "[Appearance]\nThemeFile=glass-dark\n").unwrap();
        let (code, _, err) = h.run(&["edit-theme"]);
        assert_eq!(code, 1);
        assert!(err.contains("invalid theme target"), "{err}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "do not touch");
        assert!(h.runner.borrow().spawns.is_empty());
    }

    #[test]
    fn edit_theme_copies_and_runs_editor_with_arguments() {
        let mut h = Harness::new(Lang::En);
        h.env.visual = Some("code --wait".into());
        let src = h.env.paths.data_themes_dir();
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("glass-dark.json"), "{\"name\":\"glass-dark\"}").unwrap();
        let (code, out, err) = h.run(&["edit-theme"]);
        assert_eq!(code, 0, "{err}");
        let target = h.env.paths.user_themes_dir().join("glass-dark.json");
        assert!(target.is_file());
        assert!(out.contains(&format!("editing {}", target.display())));
        assert_eq!(
            h.runner.borrow().spawns,
            vec![format!("code --wait {}", target.display())]
        );
        let cfg = Config::with_paths(h.env.paths.user_config_file(), h.env.system_config.clone());
        assert_eq!(cfg.get("Appearance", "ThemeFile").as_deref(), Some("glass-dark"));
    }

    #[test]
    fn copy_tree_skips_symlinks_and_limits_depth() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        let outside = tmp.path().join("secret.txt");
        fs::write(&outside, "secret").unwrap();
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/ok.txt"), "ok").unwrap();
        std::os::unix::fs::symlink(&outside, src.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(src.join("sub"), src.join("dirlink")).unwrap();
        std::os::unix::fs::symlink(".", src.join("self")).unwrap();
        copy_tree(&src, &dst).unwrap();
        assert_eq!(fs::read_to_string(dst.join("sub/ok.txt")).unwrap(), "ok");
        assert!(!dst.join("link.txt").exists());
        assert!(!dst.join("dirlink").exists());
        assert!(!dst.join("self").exists());

        let deep_src = tmp.path().join("deep-src");
        let mut p = deep_src.clone();
        for i in 0..(MAX_TREE_DEPTH + 3) {
            p = p.join(format!("d{i}"));
        }
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("leaf.txt"), "x").unwrap();
        let err = copy_tree(&deep_src, &tmp.path().join("deep-dst")).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn archive_listing_rejects_traversal_and_links() {
        assert!(validate_archive_listing(
            "notihub/\nnotihub/notihubrc\n",
            "-rw-r--r-- 0/0 1 2027-01-01 00:00 notihub/notihubrc\n"
        )
        .is_ok());
        assert!(validate_archive_listing("notihub/../evil\n", "-rw-r--r-- x\n").is_err());
        assert!(validate_archive_listing("/etc/passwd\n", "-rw-r--r-- x\n").is_err());
        assert!(validate_archive_listing("notihub/ok\n", "lrwxrwxrwx x\n").is_err());
        assert!(validate_archive_listing("notihub/ok\n", "hrw-r--r-- x\n").is_err());
    }

    #[test]
    fn import_rejects_archives_with_links_or_traversal() {
        let h = Harness::new(Lang::En);
        let archive = h._tmp.path().join("evil.tar.gz");
        fs::write(&archive, b"not a tar").unwrap();
        let path = archive.to_string_lossy().to_string();
        h.runner.borrow_mut().results.insert(
            format!("tar -tzf {path}"),
            CmdResult {
                status: Some(0),
                stdout: "notihub/\nnotihub/link\n".into(),
                stderr: String::new(),
            },
        );
        h.runner.borrow_mut().results.insert(
            format!("tar -tvzf {path}"),
            CmdResult {
                status: Some(0),
                stdout: "lrwxrwxrwx 0/0 0 2027-01-01 00:00 notihub/link -> /etc\n".into(),
                stderr: String::new(),
            },
        );
        let (code, _, err) = h.run(&["import", &path]);
        assert_eq!(code, 1);
        assert!(err.contains("unsupported archive entry"), "{err}");
        assert!(!h.env.paths.user_config_file().exists());
    }

    #[test]
    fn module_and_theme_commands() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["module", "osd", "off"]);
        assert_eq!(code, 0);
        assert!(out.contains("Osd = false"));
        assert!(out.contains("run: notihubctl restart"));
        let (code, out, _) = h.run(&["module", "centre"]);
        assert_eq!(code, 0);
        assert_eq!(out, "NotificationCentre: true\n");
        let (code, _, err) = h.run(&["module", "bogus"]);
        assert_eq!(code, 1);
        assert!(err.contains("unknown module: bogus"));
        let (code, out, _) = h.run(&["theme-file", "custom"]);
        assert_eq!(code, 0);
        assert_eq!(out, "theme-file = custom\n");
        let (code, out, _) = h.run(&["theme-file", "none"]);
        assert_eq!(code, 0);
        assert_eq!(out, "theme-file = (built-in)\n");
        let (code, out, _) = h.run(&["theme-file"]);
        assert_eq!(code, 0);
        assert_eq!(out, "theme-file: (built-in)\n");
    }

    #[test]
    fn osd_volume_reads_and_pushes_percentage() {
        let h = Harness::new(Lang::En);
        h.runner.borrow_mut().have.insert("wpctl".into());
        h.runner.borrow_mut().results.insert(
            "wpctl get-volume @DEFAULT_AUDIO_SINK@".into(),
            CmdResult { status: Some(0), stdout: "Volume: 0.42".into(), stderr: String::new() },
        );
        let (code, out, err) = h.run(&["osd", "volume", "raise"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.is_empty());
        assert_eq!(h.client.calls(), vec!["VolumeChanged 42 100"]);
    }

    #[test]
    fn osd_mic_requires_wpctl_and_muted_reads_zero() {
        let h = Harness::new(Lang::En);
        let (code, _, err) = h.run(&["osd", "mic"]);
        assert_eq!(code, 1);
        assert_eq!(err, "no wpctl found\n");
        h.runner.borrow_mut().have.insert("wpctl".into());
        h.runner.borrow_mut().results.insert(
            "wpctl get-volume @DEFAULT_AUDIO_SOURCE@".into(),
            CmdResult { status: Some(0), stdout: "Volume: 0.70 [MUTED]".into(), stderr: String::new() },
        );
        let (code, _, _) = h.run(&["osd", "mic", "mute"]);
        assert_eq!(code, 0);
        assert_eq!(h.client.calls(), vec!["MicrophoneVolumeChanged 0"]);
    }

    #[test]
    fn snoozed_without_file_says_nothing() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["snoozed"]);
        assert_eq!(code, 0);
        assert_eq!(out, "nothing snoozed\n");
    }

    #[test]
    fn export_creates_archive_and_import_reports_missing_file() {
        let h = Harness::new(Lang::En);
        h.runner.borrow_mut().results.insert(
            "tar -tzf backup.tar.gz".into(),
            CmdResult { status: Some(0), stdout: "notihub/\nnotihub/MANIFEST\n".into(), stderr: String::new() },
        );
        let (code, out, err) = h.run(&["export", "backup.tar.gz"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("exported to backup.tar.gz"));
        assert!(out.contains("notihub/MANIFEST"));
        let (code, _, err) = h.run(&["import", "/nonexistent/file.tar.gz"]);
        assert_eq!(code, 1);
        assert!(err.contains("no such file: /nonexistent/file.tar.gz"));
    }

    fn mock_archive(h: &Harness, archive: &Path, listing: &str, verbose: &str) {
        let path = archive.to_string_lossy().to_string();
        h.runner.borrow_mut().results.insert(
            format!("tar -tzf {path}"),
            CmdResult { status: Some(0), stdout: listing.into(), stderr: String::new() },
        );
        h.runner.borrow_mut().results.insert(
            format!("tar -tvzf {path}"),
            CmdResult { status: Some(0), stdout: verbose.into(), stderr: String::new() },
        );
    }

    #[test]
    fn import_backup_failure_aborts_without_overwriting_existing_config() {
        let h = Harness::new(Lang::En);
        let cfg = h.env.paths.user_config_file();
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        let old = "[Notifications]\nLimit=3\n";
        fs::write(&cfg, old).unwrap();
        let archive = h._tmp.path().join("restore.tar.gz");
        fs::write(&archive, b"archive").unwrap();
        let path = archive.to_string_lossy().to_string();
        mock_archive(
            &h,
            &archive,
            "notihub/\nnotihub/notihubrc\n",
            "-rw-r--r-- 0/0 1 2027-01-01 00:00 notihub/notihubrc\n",
        );
        h.runner.borrow_mut().extract.insert("notihubrc".into(), "[Notifications]\nLimit=99\n".into());
        h.runner.borrow_mut().fail_czf = true;
        let (code, _, err) = h.run(&["import", &path]);
        assert_eq!(code, 1);
        assert!(err.contains("Could not back up existing config"), "{err}");
        assert_eq!(fs::read_to_string(&cfg).unwrap(), old);
    }

    #[test]
    fn import_overwrites_atomically_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let h = Harness::new(Lang::En);
        let cfg = h.env.paths.user_config_file();
        let theme = h.env.paths.user_themes_dir().join("custom.json");
        fs::create_dir_all(theme.parent().unwrap()).unwrap();
        fs::write(&cfg, "[Notifications]\nLimit=3\n").unwrap();
        fs::write(&theme, "old theme").unwrap();
        fs::set_permissions(&cfg, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&theme, fs::Permissions::from_mode(0o644)).unwrap();
        let archive = h._tmp.path().join("restore.tar.gz");
        fs::write(&archive, b"archive").unwrap();
        let path = archive.to_string_lossy().to_string();
        mock_archive(
            &h,
            &archive,
            "notihub/\nnotihub/notihubrc\nnotihub/themes-config/\nnotihub/themes-config/custom.json\n",
            "-rw-r--r-- 0/0 1 2027-01-01 00:00 notihub/notihubrc\n-rw-r--r-- 0/0 1 2027-01-01 00:00 notihub/themes-config/custom.json\n",
        );
        h.runner.borrow_mut().extract.insert("notihubrc".into(), "[Notifications]\nLimit=99\n".into());
        h.runner.borrow_mut().extract.insert("themes-config/custom.json".into(), "new theme".into());
        let (code, _, err) = h.run(&["import", &path]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "[Notifications]\nLimit=99\n");
        assert_eq!(fs::read_to_string(&theme).unwrap(), "new theme");
        assert_eq!(fs::metadata(&cfg).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&theme).unwrap().permissions().mode() & 0o777, 0o600);

        // A failed write keeps the old file intact and leaves no temp file behind.
        let err = write_import_file(&h._tmp.path().join("missing"), &cfg).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "[Notifications]\nLimit=99\n");
        let leftovers: Vec<_> = fs::read_dir(cfg.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
    }

    #[test]
    fn copy_tree_rejects_existing_target_symlinks_before_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "new a").unwrap();
        fs::write(src.join("z.txt"), "new z").unwrap();
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, "keep me").unwrap();
        let dst = tmp.path().join("dst");
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("a.txt"), "old a").unwrap();
        std::os::unix::fs::symlink(&outside, dst.join("z.txt")).unwrap();
        let err = copy_tree(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "{err}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep me");
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "old a");

        let outside_dir = tmp.path().join("outside-dir");
        fs::create_dir_all(&outside_dir).unwrap();
        let linked_dst = tmp.path().join("linked-dst");
        std::os::unix::fs::symlink(&outside_dir, &linked_dst).unwrap();
        assert!(copy_tree(&src, &linked_dst).is_err());
        assert!(!outside_dir.join("a.txt").exists());

        let src_sub = tmp.path().join("src-sub");
        fs::create_dir_all(src_sub.join("sub")).unwrap();
        fs::write(src_sub.join("sub/inner.txt"), "inner").unwrap();
        let dst_sub = tmp.path().join("dst-sub");
        fs::create_dir_all(&dst_sub).unwrap();
        std::os::unix::fs::symlink(&outside_dir, dst_sub.join("sub")).unwrap();
        assert!(copy_tree(&src_sub, &dst_sub).is_err());
        assert!(!outside_dir.join("inner.txt").exists());
    }

    #[test]
    fn rejects_symlinked_ancestor_directories_before_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("config");
        fs::create_dir_all(&base).unwrap();
        let outside = tmp.path().join("outside-config");
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, base.join("notihub")).unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "new a").unwrap();
        let dst = base.join("notihub").join("themes");
        let err = copy_tree_under(&base, &src, &dst).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "{err}");
        assert!(!outside.join("themes").exists());
        assert!(!outside.join("themes/a.txt").exists());

        // The CLI import path must reject a symlinked ~/.config/notihub before
        // creating themes underneath it.
        let h = Harness::new(Lang::En);
        fs::create_dir_all(&h.env.paths.config_home).unwrap();
        let outside_config = h._tmp.path().join("outside-config-home");
        fs::create_dir_all(&outside_config).unwrap();
        std::os::unix::fs::symlink(&outside_config, h.env.paths.config_home.join("notihub")).unwrap();
        let archive = h._tmp.path().join("restore-ancestor.tar.gz");
        fs::write(&archive, b"archive").unwrap();
        let path = archive.to_string_lossy().to_string();
        mock_archive(
            &h,
            &archive,
            "notihub/\nnotihub/themes-config/\nnotihub/themes-config/custom.json\n",
            "-rw-r--r-- 0/0 1 2027-01-01 00:00 notihub/themes-config/custom.json\n",
        );
        h.runner.borrow_mut().extract.insert(
            "themes-config/custom.json".into(),
            "new theme".into(),
        );
        let (code, _, err) = h.run(&["import", &path]);
        assert_eq!(code, 1, "{err}");
        assert!(err.contains("refusing to follow symlink"), "{err}");
        assert!(!outside_config.join("themes/custom.json").exists());
    }

    #[test]
    fn rule_and_focus_names_are_validated_by_cli() {
        let h = Harness::new(Lang::En);
        let (code, _, err) = h.run(&["rule-set", "bad\nname", "app=x"]);
        assert_eq!(code, 2);
        assert!(err.contains("Invalid name for rule-set"), "{err}");
        let (code, _, err) = h.run(&["focus-set", "[evil]", "a=b"]);
        assert_eq!(code, 2);
        assert!(err.contains("Invalid name for focus-set"), "{err}");
        let (code, _, err) = h.run(&["rule-del", ""]);
        assert_eq!(code, 2);
        assert!(err.contains("Invalid name for rule-del"), "{err}");
        let (code, _, err) = h.run(&["focus-del", "bad\tname"]);
        assert_eq!(code, 2);
        assert!(err.contains("Invalid name for focus-del"), "{err}");
        assert!(!h.env.paths.user_config_file().exists());
        let (code, _, err) = h.run(&["rule-set", "Good", "appname=Good"]);
        assert_eq!(code, 0, "{err}");
        let (code, out, _) = h.run(&["rules"]);
        assert_eq!(code, 0);
        assert!(out.contains("Good:"), "{out}");
    }

    #[test]
    fn sounds_and_level() {
        let h = Harness::new(Lang::En);
        let (code, out, _) = h.run(&["level"]);
        assert_eq!(code, 0);
        assert_eq!(out, "level: segmented\n");
        let (code, out, _) = h.run(&["sound", "off"]);
        assert_eq!(code, 0);
        assert_eq!(out, "sound = off\n");
        let (code, out, _) = h.run(&["sound"]);
        assert_eq!(code, 0);
        assert!(out.contains("sound: false  (osd: false)"));
        let (code, out, _) = h.run(&["sounds"]);
        assert_eq!(code, 0);
        assert!(out.contains("sound theme in use: freedesktop (default)"));
    }

    #[test]
    fn wpctl_and_percent_parsers() {
        assert_eq!(wpctl_volume("Volume: 0.42\n"), 42);
        assert_eq!(wpctl_volume("Volume: 0.70 [MUTED]\n"), 0);
        assert_eq!(wpctl_volume("garbage"), 0);
        assert_eq!(first_percent("Volume: front-left: 65536 / 100% / 0.00 dB"), Some(100));
        assert_eq!(first_percent("no percent"), None);
        assert_eq!(strip_ansi("\x1b[32mOutput: 1 HDMI-A-1\x1b[0m"), "Output: 1 HDMI-A-1");
    }
}
