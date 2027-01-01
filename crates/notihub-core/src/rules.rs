//! Notification rules: matchers, actions, focus modes and `run=` commands.
//!
//! Rules live in `[Rule <name>]` groups. They are applied in ascending group
//! name order and every matching rule refines the notification left by the
//! ones before it (dunst-style), rather than the first match winning.
//! `[Focus <mode>]` Allow/Block lists are compiled into extra rules appended
//! after the hand-written ones so a focus mode has the final say.

use std::collections::{BTreeSet, HashSet};
use std::io;
use std::process::{Child, Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::config::{parse_int, Config};

/// Case-insensitive, anchored glob (dunst-compatible): `*`, `?`, `[abc]`,
/// `[a-z]`, `[!abc]` and backslash escapes. `*` and `?` also match `/` and a
/// leading dot, unlike shell pathname expansion.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(lower_char).collect();
    let t: Vec<char> = text.chars().map(lower_char).collect();
    let mut failed = HashSet::new();
    match_here(&p, 0, &t, 0, &mut failed)
}

fn lower_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn match_here(p: &[char], pi: usize, t: &[char], ti: usize, failed: &mut HashSet<(usize, usize)>) -> bool {
    if failed.contains(&(pi, ti)) {
        return false;
    }
    let result = if pi == p.len() {
        ti == t.len()
    } else {
        match p[pi] {
            '*' => {
                let mut next = pi;
                while next < p.len() && p[next] == '*' {
                    next += 1;
                }
                if next == p.len() {
                    true
                } else {
                    let mut found = false;
                    for k in ti..=t.len() {
                        if match_here(p, next, t, k, failed) {
                            found = true;
                            break;
                        }
                    }
                    found
                }
            }
            '?' => ti < t.len() && match_here(p, pi + 1, t, ti + 1, failed),
            '[' => {
                if ti < t.len() {
                    match class_match(p, pi + 1, t[ti]) {
                        Some((matched, next)) => matched && ti < t.len() && match_here(p, next, t, ti + 1, failed),
                        // An unclosed class is a malformed glob, not a literal `[`.
                        // Callers escape literal brackets with `escape_glob_literal`.
                        None => false,
                    }
                } else {
                    false
                }
            }
            '\\' => {
                if pi + 1 < p.len() {
                    ti < t.len() && t[ti] == p[pi + 1] && match_here(p, pi + 2, t, ti + 1, failed)
                } else {
                    ti < t.len() && t[ti] == '\\' && match_here(p, pi + 1, t, ti + 1, failed)
                }
            }
            c => ti < t.len() && t[ti] == c && match_here(p, pi + 1, t, ti + 1, failed),
        }
    };
    if !result {
        failed.insert((pi, ti));
    }
    result
}

fn class_match(p: &[char], start: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = start;
    let mut negate = false;
    if i < p.len() && (p[i] == '!' || p[i] == '^') {
        negate = true;
        i += 1;
    }
    let mut ranges: Vec<(char, char)> = Vec::new();
    let mut first = true;
    while i < p.len() {
        let c = p[i];
        if c == ']' && !first {
            let matched = ranges.iter().any(|(lo, hi)| ch >= *lo && ch <= *hi);
            return Some((if negate { !matched } else { matched }, i + 1));
        }
        first = false;
        let start_char = if c == '\\' && i + 1 < p.len() {
            i += 1;
            p[i]
        } else {
            c
        };
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            let mut end_idx = i + 2;
            let end_char = if p[end_idx] == '\\' && end_idx + 1 < p.len() {
                end_idx += 1;
                p[end_idx]
            } else {
                p[end_idx]
            };
            ranges.push((start_char, end_char));
            i = end_idx + 1;
        } else {
            ranges.push((start_char, start_char));
            i += 1;
        }
    }
    None
}

/// Escape glob metacharacters so a pattern matches the text literally.
pub fn escape_glob_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A notification as seen by the rules engine (and by `run=` commands).
///
/// The trait carries defaults so another notification type in the daemon can
/// adapt to it by overriding only the accessors it actually has; the setters
/// have no-op defaults for read-only views.
pub trait RuleTarget {
    fn id(&self) -> u32 { 0 }
    fn app_name(&self) -> &str { "" }
    fn summary(&self) -> &str { "" }
    fn body(&self) -> &str { "" }
    fn category(&self) -> &str { "" }
    fn desktop_entry(&self) -> &str { "" }
    fn urgency(&self) -> u8 { 1 }

    fn stack_tag(&self) -> &str { "" }
    fn timeout_ms(&self) -> i64 { -1 }
    fn skip_display(&self) -> bool { false }
    fn history_ignore(&self) -> bool { false }
    fn always_collapsed(&self) -> bool { false }
    fn repeat_window_sec(&self) -> i64 { -1 }
    fn sound(&self) -> &str { "" }
    fn run(&self) -> &str { "" }
    fn snooze_minutes(&self) -> i64 { -1 }

    fn set_stack_tag(&mut self, _value: &str) {}
    fn set_timeout_ms(&mut self, _value: i64) {}
    fn set_urgency(&mut self, _value: u8) {}
    fn set_skip_display(&mut self, _value: bool) {}
    fn set_history_ignore(&mut self, _value: bool) {}
    fn set_always_collapsed(&mut self, _value: bool) {}
    fn set_repeat_window_sec(&mut self, _value: i64) {}
    fn set_sound(&mut self, _value: &str) {}
    fn set_run(&mut self, _value: &str) {}
    fn set_snooze_minutes(&mut self, _value: i64) {}
}

/// Concrete notification used by the daemon and tests while rules are applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleNotification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub category: String,
    pub desktop_entry: String,
    pub urgency: u8,
    pub stack_tag: String,
    pub timeout_ms: i64,
    pub skip_display: bool,
    pub history_ignore: bool,
    pub always_collapsed: bool,
    pub repeat_window_sec: i64,
    pub sound: String,
    pub run: String,
    pub snooze_minutes: i64,
}

impl Default for RuleNotification {
    fn default() -> Self {
        Self {
            id: 0,
            app_name: String::new(),
            summary: String::new(),
            body: String::new(),
            category: String::new(),
            desktop_entry: String::new(),
            urgency: 1,
            stack_tag: String::new(),
            timeout_ms: -1,
            skip_display: false,
            history_ignore: false,
            always_collapsed: false,
            repeat_window_sec: -1,
            sound: String::new(),
            run: String::new(),
            snooze_minutes: -1,
        }
    }
}

impl RuleTarget for RuleNotification {
    fn id(&self) -> u32 { self.id }
    fn app_name(&self) -> &str { &self.app_name }
    fn summary(&self) -> &str { &self.summary }
    fn body(&self) -> &str { &self.body }
    fn category(&self) -> &str { &self.category }
    fn desktop_entry(&self) -> &str { &self.desktop_entry }
    fn urgency(&self) -> u8 { self.urgency }
    fn stack_tag(&self) -> &str { &self.stack_tag }
    fn timeout_ms(&self) -> i64 { self.timeout_ms }
    fn skip_display(&self) -> bool { self.skip_display }
    fn history_ignore(&self) -> bool { self.history_ignore }
    fn always_collapsed(&self) -> bool { self.always_collapsed }
    fn repeat_window_sec(&self) -> i64 { self.repeat_window_sec }
    fn sound(&self) -> &str { &self.sound }
    fn run(&self) -> &str { &self.run }
    fn snooze_minutes(&self) -> i64 { self.snooze_minutes }
    fn set_stack_tag(&mut self, value: &str) { self.stack_tag = value.to_string(); }
    fn set_timeout_ms(&mut self, value: i64) { self.timeout_ms = value; }
    fn set_urgency(&mut self, value: u8) { self.urgency = value; }
    fn set_skip_display(&mut self, value: bool) { self.skip_display = value; }
    fn set_history_ignore(&mut self, value: bool) { self.history_ignore = value; }
    fn set_always_collapsed(&mut self, value: bool) { self.always_collapsed = value; }
    fn set_repeat_window_sec(&mut self, value: i64) { self.repeat_window_sec = value; }
    fn set_sound(&mut self, value: &str) { self.sound = value.to_string(); }
    fn set_run(&mut self, value: &str) { self.run = value.to_string(); }
    fn set_snooze_minutes(&mut self, value: i64) { self.snooze_minutes = value; }
}

/// Matchers of one rule. `None` means "not constrained".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Matcher {
    pub app_name: Option<String>,
    pub summary: Option<String>,
    pub body: Option<String>,
    pub category: Option<String>,
    pub desktop_entry: Option<String>,
    pub match_urgency: Option<i64>,
}

impl Matcher {
    pub fn matches(&self, n: &impl RuleTarget) -> bool {
        if let Some(urgency) = self.match_urgency {
            if n.urgency() as i64 != urgency {
                return false;
            }
        }
        match_one(&self.app_name, n.app_name())
            && match_one(&self.summary, n.summary())
            && match_one(&self.body, n.body())
            && match_one(&self.category, n.category())
            && match_one(&self.desktop_entry, n.desktop_entry())
    }
}

fn match_one(pattern: &Option<String>, value: &str) -> bool {
    match pattern {
        Some(p) => glob_match(p, value),
        None => true,
    }
}

/// Actions of one rule. `None` (or `false` for the additive booleans) leaves
/// the value set by an earlier rule alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleAction {
    pub set_stack_tag: Option<String>,
    pub timeout_ms: Option<i64>,
    pub set_urgency: Option<u8>,
    /// Tri-state: `Some(true)` hides, `Some(false)` brings back, `None`
    /// leaves the value earlier rules chose.
    pub skip_display: Option<bool>,
    pub history_ignore: bool,
    pub always_collapsed: bool,
    pub sound: Option<String>,
    /// Focus mode this rule is scoped to; `None` applies in every mode.
    pub focus: Option<String>,
    pub run: Option<String>,
    pub snooze_minutes: Option<i64>,
    pub repeat_window_sec: Option<i64>,
}

/// One parsed rule. `name` is the group name with `Rule ` stripped (or the
/// synthetic name of a compiled focus rule).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    pub matcher: Matcher,
    pub action: RuleAction,
}

impl Rule {
    fn matches(&self, n: &impl RuleTarget) -> bool {
        self.matcher.matches(n)
    }

    /// Whether this rule is skipped because it belongs to another focus mode.
    pub fn is_active_in_focus(&self, active_focus: &str) -> bool {
        match &self.action.focus {
            None => true,
            Some(focus) => !focus.is_empty() && focus == active_focus,
        }
    }
}

fn read_nonempty(config: &Config, group: &str, key: &str) -> Option<String> {
    config
        .get(group, key)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn read_int(config: &Config, group: &str, key: &str, default: i64) -> i64 {
    config.get(group, key).and_then(|v| parse_int(&v)).unwrap_or(default)
}

/// Parse one `[Rule ...]` group (or a per-app rule) into a [`Rule`].
pub fn load_rule(config: &Config, group: &str) -> Rule {
    let name = group.strip_prefix("Rule ").unwrap_or(group).to_string();
    let literal_app = group.starts_with("Rule app-");
    let raw_app = read_nonempty(config, group, "appname").or_else(|| {
        if literal_app {
            group.strip_prefix("Rule app-").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
        } else {
            None
        }
    });
    let app_name = raw_app.map(|v| {
        if literal_app {
            escape_glob_literal(&v)
        } else {
            v
        }
    });
    let matcher = Matcher {
        app_name,
        summary: read_nonempty(config, group, "summary"),
        body: read_nonempty(config, group, "body"),
        category: read_nonempty(config, group, "category"),
        desktop_entry: read_nonempty(config, group, "desktop_entry"),
        match_urgency: match read_int(config, group, "match_urgency", -1) {
            v if v >= 0 => Some(v),
            _ => None,
        },
    };
    let timeout = read_int(config, group, "timeout", -2);
    let set_urgency = read_int(config, group, "set_urgency", -1);
    let snooze = read_int(config, group, "snooze", -1);
    let repeat = read_int(config, group, "repeat_window", -1);
    let action = RuleAction {
        set_stack_tag: read_nonempty(config, group, "set_stack_tag"),
        timeout_ms: if timeout != -2 { Some(timeout) } else { None },
        set_urgency: if set_urgency >= 0 { Some(set_urgency.min(255) as u8) } else { None },
        skip_display: if config.has_key(group, "skip_display") {
            Some(config.get_bool(group, "skip_display", false))
        } else {
            None
        },
        history_ignore: config.get_bool(group, "history_ignore", false),
        always_collapsed: config.get_bool(group, "always_collapsed", false),
        sound: read_nonempty(config, group, "sound"),
        focus: read_nonempty(config, group, "focus"),
        run: read_nonempty(config, group, "run"),
        snooze_minutes: if snooze >= 0 { Some(snooze) } else { None },
        repeat_window_sec: if repeat >= 0 { Some(repeat) } else { None },
    };
    Rule { name, matcher, action }
}

fn focus_rule(name: String, matcher: Matcher, skip_display: bool) -> Rule {
    Rule {
        name,
        matcher,
        action: RuleAction {
            skip_display: Some(skip_display),
            ..RuleAction::default()
        },
    }
}

/// Load all rules for `active_focus`, sorted by name, with the active focus
/// mode's Allow/Block lists compiled in at the end.
pub fn rules_from_config(config: &Config, active_focus: &str) -> Vec<Rule> {
    let mut groups: Vec<String> = config
        .groups()
        .into_iter()
        .filter(|group| group.starts_with("Rule "))
        .collect();
    groups.sort();
    groups.dedup();

    let mut rules: Vec<Rule> = groups.iter().map(|group| load_rule(config, group)).collect();

    if !active_focus.is_empty() {
        let focus_group = format!("Focus {active_focus}");
        let allow = config.get_list(&focus_group, "Allow");
        if !allow.is_empty() {
            rules.push(focus_rule(
                format!("focus:{active_focus}:hide-all"),
                Matcher::default(),
                true,
            ));
            for who in allow {
                let trimmed = who.trim();
                if trimmed.is_empty() {
                    continue;
                }
                rules.push(focus_rule(
                    format!("focus:{active_focus}:allow:{trimmed}"),
                    Matcher { app_name: Some(trimmed.to_string()), ..Matcher::default() },
                    false,
                ));
                rules.push(focus_rule(
                    format!("focus:{active_focus}:allow-entry:{trimmed}"),
                    Matcher { desktop_entry: Some(trimmed.to_string()), ..Matcher::default() },
                    false,
                ));
            }
        }
        for who in config.get_list(&focus_group, "Block") {
            let trimmed = who.trim();
            if trimmed.is_empty() {
                continue;
            }
            rules.push(focus_rule(
                format!("focus:{active_focus}:block:{trimmed}"),
                Matcher { app_name: Some(trimmed.to_string()), ..Matcher::default() },
                true,
            ));
            rules.push(focus_rule(
                format!("focus:{active_focus}:block-entry:{trimmed}"),
                Matcher { desktop_entry: Some(trimmed.to_string()), ..Matcher::default() },
                true,
            ));
        }
    }

    rules
}

/// The loaded rule engine.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    config: Option<Config>,
    active_focus: String,
    rules: Vec<Rule>,
}

impl Rules {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load from an explicit configuration for the given focus mode.
    pub fn with_focus(config: &Config, active_focus: impl Into<String>) -> Self {
        let focus = active_focus.into();
        let rules = rules_from_config(config, &focus);
        Self { config: Some(config.clone()), active_focus: focus, rules }
    }

    /// Load from `config` with no focus mode active. Keeps a copy of the
    /// config so `set_active_focus` can recompile without another argument.
    pub fn load(&mut self, config: &Config) {
        self.config = Some(config.clone());
        self.rules = rules_from_config(config, &self.active_focus);
    }

    /// Load with no focus mode active (consuming constructor).
    pub fn from_config(config: &Config) -> Self {
        Self::with_focus(config, String::new())
    }

    /// Load from the default user/system notihubrc locations.
    pub fn load_default() -> Self {
        Self::from_config(&Config::new())
    }

    pub fn active_focus(&self) -> &str {
        &self.active_focus
    }

    /// Activate (or clear, with an empty string) a focus mode and recompile
    /// the appended focus rules.
    pub fn set_active_focus(&mut self, focus: impl Into<String>) {
        let focus = focus.into();
        if self.active_focus == focus {
            return;
        }
        self.active_focus = focus;
        if let Some(config) = self.config.clone() {
            self.rules = rules_from_config(&config, &self.active_focus);
        } else {
            self.rules.clear();
        }
    }

    pub fn clear_active_focus(&mut self) {
        self.set_active_focus(String::new());
    }

    /// Rules in application order, including compiled focus rules.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    pub fn count(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Apply every active matching rule in order.
    pub fn apply(&self, n: &mut impl RuleTarget) {
        for rule in &self.rules {
            if !rule.is_active_in_focus(&self.active_focus) {
                continue;
            }
            if !rule.matches(n) {
                continue;
            }
            let action = &rule.action;
            if let Some(tag) = &action.set_stack_tag {
                n.set_stack_tag(tag);
            }
            if let Some(timeout) = action.timeout_ms {
                if timeout != -2 {
                    n.set_timeout_ms(timeout);
                }
            }
            if let Some(urgency) = action.set_urgency {
                n.set_urgency(urgency);
            }
            if let Some(skip) = action.skip_display {
                n.set_skip_display(skip);
            }
            if action.history_ignore {
                n.set_history_ignore(true);
            }
            if action.always_collapsed {
                n.set_always_collapsed(true);
            }
            if let Some(window) = action.repeat_window_sec {
                n.set_repeat_window_sec(window);
            }
            if let Some(sound) = &action.sound {
                n.set_sound(sound);
            }
            if let Some(run) = &action.run {
                n.set_run(run);
            }
            if let Some(snooze) = action.snooze_minutes {
                if snooze >= 0 {
                    n.set_snooze_minutes(snooze);
                }
            }
        }
    }

    /// Names of the active rules that matched `n`, in order. Does not mutate.
    pub fn matching_rule_names(&self, n: &impl RuleTarget) -> Vec<&str> {
        self.rules
            .iter()
            .filter(|rule| rule.is_active_in_focus(&self.active_focus) && rule.matches(n))
            .map(|rule| rule.name.as_str())
            .collect()
    }
}

/// Applications whose per-app rule group sets `always_collapsed=true`.
pub fn always_collapsed_apps(config: &Config) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for group in config.groups() {
        if !group.starts_with("Rule app-") {
            continue;
        }
        if !config.get_bool(&group, "always_collapsed", false) {
            continue;
        }
        let app = config
            .get(&group, "appname")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| group.strip_prefix("Rule app-").unwrap_or(&group).to_string());
        out.insert(app);
    }
    out
}

/// Expand `%a %s %b %c %u %i` in one pass, after argument splitting. Unknown
/// placeholders and a trailing `%` are kept verbatim.
pub fn expand_placeholders(arg: &str, n: &impl RuleTarget) -> String {
    let chars: Vec<char> = arg.chars().collect();
    let mut out = String::with_capacity(arg.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' && i + 1 < chars.len() {
            let value: Option<String> = match chars[i + 1] {
                'a' => Some(n.app_name().to_string()),
                's' => Some(n.summary().to_string()),
                'b' => Some(n.body().to_string()),
                'c' => Some(n.category().to_string()),
                'u' => Some(n.urgency().to_string()),
                'i' => Some(n.id().to_string()),
                _ => None,
            };
            if let Some(value) = value {
                out.push_str(&value);
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The seven (and only seven) variables a rule command sees. The inherited
/// environment is left in place; these are overlaid on top of it.
pub fn rule_environment(n: &impl RuleTarget) -> Vec<(String, String)> {
    vec![
        ("NOTIHUB_APP".to_string(), n.app_name().to_string()),
        ("SUMMARY".to_string(), n.summary().to_string()),
        ("BODY".to_string(), n.body().to_string()),
        ("CATEGORY".to_string(), n.category().to_string()),
        ("URGENCY".to_string(), n.urgency().to_string()),
        ("ID".to_string(), n.id().to_string()),
        ("DESKTOP_ENTRY".to_string(), n.desktop_entry().to_string()),
    ]
}

/// A fully split and expanded rule command. Execution never goes through a
/// shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl CommandPlan {
    /// Split `run` with shlex, drop argv[0], and expand placeholders in the
    /// remaining arguments. Returns `None` for an empty or unparseable
    /// command.
    pub fn from_run(run: &str, n: &impl RuleTarget) -> Option<Self> {
        let mut parts = shlex::split(run)?;
        if parts.is_empty() {
            return None;
        }
        let program = parts.remove(0);
        let args = parts.iter().map(|arg| expand_placeholders(arg, n)).collect();
        Some(Self { program, args, env: rule_environment(n) })
    }

    /// A `Command` with the inherited environment plus the seven variables and
    /// stdin/stdout/stderr detached.
    pub fn to_command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
    }

    /// Spawn and return the child so the daemon can reap it.
    pub fn spawn(&self) -> io::Result<Child> {
        self.to_command().spawn()
    }

    pub fn run(&self) -> io::Result<Child> {
        self.spawn()
    }
}

/// Parse and spawn a `run=` command directly.
pub fn run_command(run: &str, n: &impl RuleTarget) -> io::Result<Child> {
    CommandPlan::from_run(run, n)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty or unparseable rule command"))?
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(app: &str, summary: &str) -> RuleNotification {
        RuleNotification {
            id: 42,
            app_name: app.to_string(),
            summary: summary.to_string(),
            body: "low battery".to_string(),
            category: "device".to_string(),
            desktop_entry: "signal-desktop".to_string(),
            urgency: 2,
            ..RuleNotification::default()
        }
    }

    #[test]
    fn globs_cover_wildcards_classes_and_literals() {
        assert!(glob_match("Device Battery Low*", "Device Battery Low (6% Remaining)"));
        assert!(!glob_match("Device Battery Low*", "Warning: Device Battery Low"));
        assert!(glob_match("*mention*", "You were MENTIONED"));
        assert!(glob_match("Disc?rd", "Discord"));
        assert!(glob_match("[!a-c]at", "hat"));
        assert!(!glob_match("[!a-c]at", "bat"));
        assert!(glob_match("a\\*b", "a*b"));
        assert!(!glob_match("a\\*b", "axxb"));
        assert!(glob_match("*", "a/b.c"));
        assert!(!glob_match("abc", "abcd"));
        assert!(!glob_match("[unclosed", "[unclosed"));
        assert!(glob_match("[]x]", "]"));
        assert!(!glob_match("[]x]", "y"));
    }

    #[test]
    fn literal_escape_round_trips_metacharacters() {
        assert_eq!(escape_glob_literal("A*B?C[D]"), "A\\*B\\?C\\[D]");
        assert!(glob_match(&escape_glob_literal("A*B"), "a*b"));
        assert!(!glob_match(&escape_glob_literal("A*B"), "axb"));
    }

    #[test]
    fn matcher_is_and_across_set_fields() {
        let n = note("Discord", "Ping");
        let m = Matcher { app_name: Some("discord".into()), match_urgency: Some(2), desktop_entry: Some("signal*".into()), ..Matcher::default() };
        assert!(m.matches(&n));
        let m2 = Matcher { app_name: Some("discord".into()), match_urgency: Some(0), ..Matcher::default() };
        assert!(!m2.matches(&n));
        assert!(Matcher::default().matches(&n));
    }

    #[test]
    fn placeholders_expand_once_and_leave_unknown_ones() {
        let n = note("Signal", "got %b here");
        let expanded = expand_placeholders("%a|%s|%b|%c|%u|%i|%x|%", &n);
        assert_eq!(expanded, "Signal|got %b here|low battery|device|2|42|%x|%");
        assert_eq!(expand_placeholders("%b", &n), "low battery");
    }

    #[test]
    fn command_plan_uses_shlex_and_exported_environment() {
        let n = note("Signal", "Quote \" test");
        let plan = CommandPlan::from_run("notify-send 'hello world' %s --app=%a", &n).unwrap();
        assert_eq!(plan.program, "notify-send");
        assert_eq!(plan.args, vec!["hello world", "Quote \" test", "--app=Signal"]);
        let keys: Vec<&str> = plan.env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["NOTIHUB_APP", "SUMMARY", "BODY", "CATEGORY", "URGENCY", "ID", "DESKTOP_ENTRY"]);
        assert_eq!(plan.env[0].1, "Signal");
        assert!(CommandPlan::from_run("   ", &n).is_none());
        assert!(CommandPlan::from_run("sh 'unclosed", &n).is_none());
    }

    #[test]
    fn command_plan_executes_without_shell_expansion() {
        let n = note("Signal", "x; echo pwned");
        let marker = std::env::temp_dir().join(format!("notihub-rule-cmd-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let run = format!("sh -c 'printf \"%s\" \"$1\" > \"{}\"' _ %s", marker.display());
        let plan = CommandPlan::from_run(&run, &n).unwrap();
        assert_eq!(plan.args[3], "x; echo pwned");
        let status = plan.to_command().status().unwrap();
        assert!(status.success());
        let written = std::fs::read_to_string(&marker).unwrap();
        let _ = std::fs::remove_file(&marker);
        assert_eq!(written, "x; echo pwned");
    }
}
