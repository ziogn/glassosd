//! Argument parsing for notihubctl.
//!
//! Parsing is pure and testable: no filesystem, environment or D-Bus access.
//! Validation that depends on configuration/state (focus mode existence,
//! theme names, ...) happens in the command handlers.

use crate::msg::Msg;
use notihub_core::config::validate_name;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Help,
    /// `--version`: print the CLI package version without touching D-Bus.
    CliVersion,
    Status,
    Version,
    Get(String),
    Set(String, String),
    Dnd(Option<String>),
    History(Option<String>),
    Dismiss,
    OsdVolume(String),
    OsdMic(String),
    OsdBrightness(String),
    OsdText(String, String),
    Rules,
    RuleSet { name: String, pairs: Vec<(String, String)> },
    RuleDel(String),
    Themes,
    ThemeFile(Option<String>),
    EditTheme,
    Module { name: Option<String>, value: Option<String> },
    Theme(Option<String>),
    Accent(Option<String>),
    Layer(Option<String>),
    Blur(Option<String>),
    Solidity(Option<String>),
    Font(Option<String>),
    Lines(Option<String>),
    CentreLines(Option<String>),
    Scale(Option<String>),
    Width(Option<String>),
    Snooze(Option<String>),
    Lockscreen(Option<String>),
    QuietWhileBusy(Option<String>),
    Focus(Option<String>),
    FocusSet { name: String, pairs: Vec<(String, String)> },
    FocusDel(String),
    Search(String),
    Sounds,
    Sound(Option<String>),
    OsdSound(Option<String>),
    Snoozed,
    Badge(Option<String>),
    Position(Option<String>),
    Offset(Option<String>, Option<String>),
    CentrePosition(Option<String>),
    OsdPosition(Option<String>),
    Header(Option<String>),
    Icons(Option<String>),
    OsdIcon(Option<String>),
    Widgets(Option<String>),
    Output { surface: Option<String>, value: Option<String> },
    Level(Option<String>),
    Test,
    Export { file: Option<String>, with_history: bool },
    Import(String),
    Restart,
    Log,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub msg: Msg,
    /// Unknown commands also print the short usage line.
    pub show_usage: bool,
}

impl ParseError {
    fn new(msg: Msg) -> Self {
        Self { msg, show_usage: false }
    }

    fn usage(usage: &'static str) -> Self {
        Self::new(Msg::plain(usage))
    }

    fn unknown_command(cmd: &str) -> Self {
        Self { msg: Msg::new("Unknown command: %1", [cmd]), show_usage: true }
    }

    fn unknown_option(opt: &str) -> Self {
        Self { msg: Msg::new("Unknown option: %1", [opt]), show_usage: true }
    }

    fn unexpected(arg: &str) -> Self {
        Self::new(Msg::new("Unexpected argument: %1", [arg]))
    }

    fn missing(what: &'static str) -> Self {
        Self::new(Msg::new("Missing argument for %1", [what]))
    }

    fn invalid(cmd: &'static str, value: &str) -> Self {
        Self::new(Msg::new("Invalid value for %1: %2", [cmd, value]))
    }

    fn invalid_name(cmd: &'static str, name: &str) -> Self {
        match validate_name(name) {
            Ok(()) => Self::new(Msg::plain("invalid name")),
            Err(reason) => Self::new(Msg::new("Invalid name for %1: %2", [cmd, reason.as_str()])),
        }
    }
}

fn check_name(cmd: &'static str, name: &str) -> Result<(), ParseError> {
    if validate_name(name).is_ok() {
        Ok(())
    } else {
        Err(ParseError::invalid_name(cmd, name))
    }
}

/// Parse command-line arguments (without argv[0]).
pub fn parse(args: &[String]) -> Result<Action, ParseError> {
    let Some(cmd) = args.first() else {
        return Ok(Action::Status);
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "-h" | "--help" | "help" => return Ok(Action::Help),
        "--version" => return Ok(Action::CliVersion),
        _ => {}
    }
    let action = match cmd.as_str() {
        "status" => {
            no_args(rest)?;
            Action::Status
        }
        "version" => {
            no_args(rest)?;
            Action::Version
        }
        "get" => {
            if rest.is_empty() {
                return Err(ParseError::missing("get <key>"));
            }
            if rest.len() > 1 {
                return Err(ParseError::unexpected(&rest[1]));
            }
            Action::Get(rest[0].clone())
        }
        "set" => {
            if rest.len() < 2 {
                return Err(ParseError::missing("set <key> <value>"));
            }
            if rest.len() > 2 {
                return Err(ParseError::unexpected(&rest[2]));
            }
            Action::Set(rest[0].clone(), rest[1].clone())
        }
        "dnd" => {
            let v = optional(rest)?;
            if let Some(v) = &v {
                if !matches!(v.as_str(), "on" | "off" | "toggle") {
                    return Err(ParseError::invalid("dnd", v));
                }
            }
            Action::Dnd(v)
        }
        "history" => {
            let v = optional(rest)?;
            if let Some(v) = &v {
                if !matches!(v.as_str(), "show" | "hide") {
                    return Err(ParseError::new(Msg::plain("history takes 'show' or 'hide'")));
                }
            }
            Action::History(v)
        }
        "dismiss" => {
            no_args(rest)?;
            Action::Dismiss
        }
        "osd" => return parse_osd(rest),
        "rules" => {
            no_args(rest)?;
            Action::Rules
        }
        "rule-set" => {
            if rest.is_empty() {
                return Err(ParseError::missing("rule-set <name> [key=value]..."));
            }
            check_name("rule-set", &rest[0])?;
            Action::RuleSet { name: rest[0].clone(), pairs: split_pairs(&rest[1..]) }
        }
        "rule-del" => {
            if rest.is_empty() {
                return Err(ParseError::missing("rule-del <name>"));
            }
            no_more(rest, 1)?;
            check_name("rule-del", &rest[0])?;
            Action::RuleDel(rest[0].clone())
        }
        "themes" => {
            no_args(rest)?;
            Action::Themes
        }
        "theme-file" => Action::ThemeFile(optional(rest)?),
        "edit-theme" => {
            no_args(rest)?;
            Action::EditTheme
        }
        "module" => {
            if rest.len() > 2 {
                return Err(ParseError::unexpected(&rest[2]));
            }
            Action::Module {
                name: rest.first().cloned(),
                value: rest.get(1).cloned(),
            }
        }
        "theme" => Action::Theme(optional(rest)?),
        "accent" => Action::Accent(optional(rest)?),
        "layer" => Action::Layer(optional(rest)?),
        "blur" => Action::Blur(optional(rest)?),
        "solidity" => Action::Solidity(optional(rest)?),
        "font" => Action::Font(optional(rest)?),
        "lines" => Action::Lines(optional(rest)?),
        "centre-lines" | "center-lines" => Action::CentreLines(optional(rest)?),
        "scale" => Action::Scale(optional(rest)?),
        "width" => Action::Width(optional(rest)?),
        "snooze" => Action::Snooze(optional(rest)?),
        "lockscreen" => Action::Lockscreen(optional(rest)?),
        "quiet-while-busy" => Action::QuietWhileBusy(optional(rest)?),
        "focus" => Action::Focus(optional(rest)?),
        "focus-set" => {
            if rest.is_empty() || rest[0].is_empty() {
                return Err(ParseError::usage(
                    "usage: notihubctl focus-set <name> [allow=A,B] [block=C,D]",
                ));
            }
            check_name("focus-set", &rest[0])?;
            Action::FocusSet { name: rest[0].clone(), pairs: split_pairs(&rest[1..]) }
        }
        "focus-del" => {
            if rest.is_empty() || rest[0].is_empty() {
                return Err(ParseError::usage("usage: notihubctl focus-del <name>"));
            }
            no_more(rest, 1)?;
            check_name("focus-del", &rest[0])?;
            Action::FocusDel(rest[0].clone())
        }
        "search" => {
            if rest.is_empty() {
                return Err(ParseError::usage("usage: notihubctl search <text>"));
            }
            let joined = rest.join(" ");
            if joined.trim().is_empty() {
                return Err(ParseError::usage("usage: notihubctl search <text>"));
            }
            Action::Search(joined)
        }
        "sounds" => {
            no_args(rest)?;
            Action::Sounds
        }
        "sound" => Action::Sound(optional(rest)?),
        "osd-sound" => Action::OsdSound(optional(rest)?),
        "snoozed" => {
            no_args(rest)?;
            Action::Snoozed
        }
        "badge" => Action::Badge(optional(rest)?),
        "position" => Action::Position(optional(rest)?),
        "offset" => {
            if rest.len() > 2 {
                return Err(ParseError::unexpected(&rest[2]));
            }
            Action::Offset(rest.first().cloned(), rest.get(1).cloned())
        }
        "centre-position" | "center-position" => Action::CentrePosition(optional(rest)?),
        "osd-position" => Action::OsdPosition(optional(rest)?),
        "header" => Action::Header(optional(rest)?),
        "icons" => Action::Icons(optional(rest)?),
        "osd-icon" => Action::OsdIcon(optional(rest)?),
        "widgets" => Action::Widgets(optional(rest)?),
        "output" => {
            if rest.len() > 2 {
                return Err(ParseError::unexpected(&rest[2]));
            }
            Action::Output {
                surface: rest.first().cloned(),
                value: rest.get(1).cloned(),
            }
        }
        "level" => Action::Level(optional(rest)?),
        "test" => {
            no_args(rest)?;
            Action::Test
        }
        "export" => return parse_export(rest),
        "import" => {
            if rest.is_empty() {
                return Err(ParseError::usage("usage: notihubctl import <file.tar.gz>"));
            }
            no_more(rest, 1)?;
            Action::Import(rest[0].clone())
        }
        "restart" => {
            no_args(rest)?;
            Action::Restart
        }
        "log" => {
            no_args(rest)?;
            Action::Log
        }
        other if other.starts_with('-') => return Err(ParseError::unknown_option(other)),
        other => return Err(ParseError::unknown_command(other)),
    };
    Ok(action)
}

fn no_args(rest: &[String]) -> Result<(), ParseError> {
    if let Some(extra) = rest.first() {
        return Err(ParseError::unexpected(extra));
    }
    Ok(())
}

fn no_more(rest: &[String], allowed: usize) -> Result<(), ParseError> {
    if let Some(extra) = rest.get(allowed) {
        return Err(ParseError::unexpected(extra));
    }
    Ok(())
}

fn optional(rest: &[String]) -> Result<Option<String>, ParseError> {
    if rest.len() > 1 {
        return Err(ParseError::unexpected(&rest[1]));
    }
    Ok(rest.first().cloned())
}

fn split_pairs(args: &[String]) -> Vec<(String, String)> {
    args.iter()
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            // Match the legacy shell ${kv%%=*}/${kv#*=}: an argument without
            // '=' becomes both key and value.
            None => (kv.clone(), kv.clone()),
        })
        .collect()
}

fn parse_osd(rest: &[String]) -> Result<Action, ParseError> {
    let Some(kind) = rest.first() else {
        return Err(ParseError::usage("usage: notihubctl osd volume|mic|brightness|text …"));
    };
    let args = &rest[1..];
    match kind.as_str() {
        "volume" => {
            let mode = optional(args)?.unwrap_or_else(|| "raise".to_string());
            if !is_volume_word(&mode) {
                return Err(ParseError::new(Msg::new("Invalid value for osd volume: %1", [mode])));
            }
            Ok(Action::OsdVolume(mode))
        }
        "mic" => {
            let mode = optional(args)?.unwrap_or_else(|| "mute".to_string());
            if mode != "mute" && !is_percent(&mode) {
                return Err(ParseError::new(Msg::new("Invalid value for osd mic: %1", [mode])));
            }
            Ok(Action::OsdMic(mode))
        }
        "brightness" => {
            let mode = optional(args)?.unwrap_or_else(|| "raise".to_string());
            if !matches!(mode.as_str(), "raise" | "lower") && !is_percent(&mode) {
                return Err(ParseError::new(Msg::new("Invalid value for osd brightness: %1", [mode])));
            }
            Ok(Action::OsdBrightness(mode))
        }
        "text" => {
            if args.len() < 2 {
                return Err(ParseError::missing("osd text <icon> <text>"));
            }
            if args.len() > 2 {
                return Err(ParseError::unexpected(&args[2]));
            }
            Ok(Action::OsdText(args[0].clone(), args[1].clone()))
        }
        other => Err(ParseError::invalid("osd", other)),
    }
}

fn parse_export(rest: &[String]) -> Result<Action, ParseError> {
    let mut file = None;
    let mut with_history = false;
    for arg in rest {
        if arg == "--with-history" {
            with_history = true;
        } else if arg.starts_with('-') {
            return Err(ParseError::unknown_option(arg));
        } else if file.is_none() {
            file = Some(arg.clone());
        } else {
            return Err(ParseError::unexpected(arg));
        }
    }
    Ok(Action::Export { file, with_history })
}

fn is_percent(value: &str) -> bool {
    matches!(value.parse::<u8>(), Ok(0..=100))
}

fn is_volume_word(value: &str) -> bool {
    matches!(value, "raise" | "lower" | "mute") || is_percent(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(args: &[&str]) -> Result<Action, ParseError> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn empty_args_is_status() {
        assert_eq!(parse(&[]), Ok(Action::Status));
    }

    #[test]
    fn help_and_version() {
        for arg in ["-h", "--help", "help"] {
            assert_eq!(a(&[arg]), Ok(Action::Help));
        }
        assert_eq!(a(&["--version"]), Ok(Action::CliVersion));
        assert_eq!(a(&["version"]), Ok(Action::Version));
    }

    #[test]
    fn unknown_command_is_localized_error() {
        let err = a(&["frobnicate"]).unwrap_err();
        assert!(err.show_usage);
        assert_eq!(err.msg.render(notihub_core::i18n::Lang::En), "Unknown command: frobnicate");
        assert_eq!(err.msg.render(notihub_core::i18n::Lang::ZhCn), "未知命令：frobnicate");
    }

    #[test]
    fn unknown_option_is_error() {
        let err = a(&["--bogus"]).unwrap_err();
        assert!(err.show_usage);
        assert!(err.msg.render(notihub_core::i18n::Lang::En).contains("--bogus"));
    }

    #[test]
    fn get_and_set_arity() {
        assert_eq!(a(&["get", "Limit"]), Ok(Action::Get("Limit".into())));
        assert!(a(&["get"]).is_err());
        assert!(a(&["get", "Limit", "x"]).is_err());
        assert_eq!(a(&["set", "Limit", "5"]), Ok(Action::Set("Limit".into(), "5".into())));
        assert!(a(&["set", "Limit"]).is_err());
        assert!(a(&["set", "Limit", "5", "x"]).is_err());
        // Empty is a valid value (used to clear settings).
        assert_eq!(a(&["set", "Focus", ""]), Ok(Action::Set("Focus".into(), "".into())));
    }

    #[test]
    fn no_arg_commands_reject_extras() {
        for cmd in ["status", "dismiss", "rules", "themes", "edit-theme", "sounds", "snoozed", "test", "restart", "log"] {
            assert!(a(&[cmd]).is_ok(), "{cmd} should be accepted");
            assert!(a(&[cmd, "extra"]).is_err(), "{cmd} should reject extra args");
        }
    }

    #[test]
    fn dnd_and_history_validation() {
        assert_eq!(a(&["dnd"]), Ok(Action::Dnd(None)));
        assert_eq!(a(&["dnd", "on"]), Ok(Action::Dnd(Some("on".into()))));
        assert!(a(&["dnd", "maybe"]).is_err());
        assert_eq!(a(&["history"]), Ok(Action::History(None)));
        assert_eq!(a(&["history", "show"]), Ok(Action::History(Some("show".into()))));
        assert!(a(&["history", "bogus"]).is_err());
    }

    #[test]
    fn osd_parsing() {
        assert_eq!(a(&["osd", "volume"]), Ok(Action::OsdVolume("raise".into())));
        assert_eq!(a(&["osd", "volume", "42"]), Ok(Action::OsdVolume("42".into())));
        assert!(a(&["osd", "volume", "101"]).is_err());
        assert!(a(&["osd", "volume", "loud"]).is_err());
        assert_eq!(a(&["osd", "mic"]), Ok(Action::OsdMic("mute".into())));
        assert_eq!(a(&["osd", "brightness", "lower"]), Ok(Action::OsdBrightness("lower".into())));
        assert_eq!(
            a(&["osd", "text", "dialog-information", "hello world"]),
            Ok(Action::OsdText("dialog-information".into(), "hello world".into()))
        );
        assert!(a(&["osd"]).is_err());
        assert!(a(&["osd", "text", "icon"]).is_err());
        assert!(a(&["osd", "text", "icon", "text", "more"]).is_err());
        assert!(a(&["osd", "nope"]).is_err());
    }

    #[test]
    fn pairs_split_at_first_equals() {
        assert_eq!(
            a(&["rule-set", "Slack", "app=Slack", "urgency=2", "keep"]),
            Ok(Action::RuleSet {
                name: "Slack".into(),
                pairs: vec![
                    ("app".into(), "Slack".into()),
                    ("urgency".into(), "2".into()),
                    ("keep".into(), "keep".into())
                ]
            })
        );
        assert_eq!(
            a(&["focus-set", "work", "allow=Slack,Discord"]),
            Ok(Action::FocusSet {
                name: "work".into(),
                pairs: vec![("allow".into(), "Slack,Discord".into())]
            })
        );
        assert!(a(&["focus-set"]).is_err());
    }

    #[test]
    fn rule_and_focus_names_reject_invalid_characters() {
        for args in [
            vec!["rule-set", "", "a=b"],
            vec!["rule-set", "bad\nname", "a=b"],
            vec!["rule-set", "[x]", "a=b"],
            vec!["focus-set", "", "a=b"],
            vec!["focus-set", "x]y", "a=b"],
            vec!["rule-del", ""],
            vec!["rule-del", "a\nb"],
            vec!["focus-del", ""],
            vec!["focus-del", "a[b"],
        ] {
            assert!(a(&args).is_err(), "{args:?} should be rejected");
        }
        assert!(a(&["rule-set", "Good", "a=b"]).is_ok());
        assert!(a(&["focus-del", "Good"]).is_ok());
        assert!(a(&["rule-del", "Good"]).is_ok());
    }

    #[test]
    fn search_joins_words() {
        assert_eq!(a(&["search", "hello", "world"]), Ok(Action::Search("hello world".into())));
        assert!(a(&["search"]).is_err());
    }

    #[test]
    fn export_flags_anywhere() {
        assert_eq!(
            a(&["export", "--with-history", "backup.tar.gz"]),
            Ok(Action::Export { file: Some("backup.tar.gz".into()), with_history: true })
        );
        assert_eq!(
            a(&["export"]),
            Ok(Action::Export { file: None, with_history: false })
        );
        assert!(a(&["export", "--bogus"]).is_err());
        assert!(a(&["export", "a", "b"]).is_err());
    }

    #[test]
    fn aliases_share_actions() {
        assert_eq!(a(&["center-lines", "3"]), a(&["centre-lines", "3"]));
        assert_eq!(a(&["center-position", "left"]), a(&["centre-position", "left"]));
    }

    #[test]
    fn output_and_offset_accept_two_args() {
        assert_eq!(
            a(&["output", "popups", "HDMI-A-1"]),
            Ok(Action::Output {
                surface: Some("popups".into()),
                value: Some("HDMI-A-1".into())
            })
        );
        assert!(a(&["output", "a", "b", "c"]).is_err());
        assert_eq!(
            a(&["offset", "10", "20"]),
            Ok(Action::Offset(Some("10".into()), Some("20".into())))
        );
        assert!(a(&["offset", "1", "2", "3"]).is_err());
    }
}
