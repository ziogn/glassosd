//! KConfig-style INI configuration storage for notiHub.
//!
//! The user file (`~/.config/notihubrc`) overlays the read-only system file
//! (`/etc/xdg/notihubrc`). Only the single key a caller changed is written
//! back, through a read-modify-write of the user file that preserves every
//! other group, key and comment and replaces the file atomically.

use std::env;
use std::ffi::CString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::paths;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Why a configuration read or write failed.
#[derive(Debug)]
pub enum ConfigError {
    /// An I/O error on `path`.
    Io { path: PathBuf, source: std::io::Error },
    /// The user configuration file (or its directory) is not writable.
    ReadOnly(PathBuf),
    /// No user configuration path was configured, so nothing can be written.
    NoUserPath,
    /// A section name is empty or contains unsafe characters.
    InvalidName(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io { path, source } => {
                write!(f, "could not write {}: {}", path.display(), source)
            }
            ConfigError::ReadOnly(path) => write!(f, "{} is read-only", path.display()),
            ConfigError::NoUserPath => write!(f, "no user configuration path"),
            ConfigError::InvalidName(msg) => write!(f, "invalid section name: {msg}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Parse a KConfig boolean value. Values KConfig does not recognise are
/// reported as `None` so callers can substitute their own default.
pub fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Parse a KConfig integer value.
pub fn parse_int(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<i64>().ok()
}

/// KConfig-compatible string decoding, with a conservative compatibility
/// superset for quoted values and `\uXXXX` escapes that older hand-edited or
/// QSettings-produced files may contain.
///
/// * A value wrapped in a matching pair of double quotes loses the outer
///   quotes. Single quotes are ordinary characters.
/// * KConfig escapes `\s`, `\t`, `\n`, `\r`, `\\`, `\xHH` are decoded, as
///   are `\,`, `\;`, `\"` and `\'` used by INI/desktop-style writers.
/// * `\uHHHH` (and surrogate pairs) and `\UHHHHHHHH` are decoded when valid.
/// * Any other backslash sequence is preserved verbatim, including a trailing
///   backslash, so ordinary values and unknown future escapes are not eaten.
fn decode_value(raw: &str) -> String {
    let raw = raw.trim();
    if is_outer_double_quoted(raw) {
        decode_escapes(&raw[1..raw.len() - 1])
    } else {
        decode_escapes(raw)
    }
}

fn is_outer_double_quoted(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return false;
    }
    let mut backslashes = 0usize;
    let mut i = bytes.len() - 1;
    while i > 0 && bytes[i - 1] == b'\\' {
        backslashes += 1;
        i -= 1;
    }
    backslashes % 2 == 0
}

fn hex_digit(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as u32),
        b'a'..=b'f' => Some((byte - b'a' + 10) as u32),
        b'A'..=b'F' => Some((byte - b'A' + 10) as u32),
        _ => None,
    }
}

fn parse_hex(bytes: &[u8], start: usize, count: usize) -> Option<u32> {
    if start.checked_add(count)? > bytes.len() {
        return None;
    }
    let mut value = 0u32;
    for &b in &bytes[start..start + count] {
        value = value.checked_mul(16)? + hex_digit(b)?;
    }
    Some(value)
}

fn decode_escapes(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            let ch = s[i..].chars().next().expect("valid UTF-8 boundary");
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if i + 1 >= bytes.len() {
            out.push('\\');
            i += 1;
            continue;
        }
        match bytes[i + 1] {
            b's' => {
                out.push(' ');
                i += 2;
            }
            b't' => {
                out.push('\t');
                i += 2;
            }
            b'n' => {
                out.push('\n');
                i += 2;
            }
            b'r' => {
                out.push('\r');
                i += 2;
            }
            b'\\' => {
                out.push('\\');
                i += 2;
            }
            b',' => {
                out.push(',');
                i += 2;
            }
            b';' => {
                out.push(';');
                i += 2;
            }
            b'"' => {
                out.push('"');
                i += 2;
            }
            b'\'' => {
                out.push('\'');
                i += 2;
            }
            b'x' => {
                if let Some(code) = parse_hex(bytes, i + 2, 2) {
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                        i += 4;
                        continue;
                    }
                }
                out.push('\\');
                i += 1;
            }
            b'u' => {
                if let Some(high) = parse_hex(bytes, i + 2, 4) {
                    if (0xD800..=0xDBFF).contains(&high) {
                        if bytes.get(i + 6) == Some(&b'\\') && bytes.get(i + 7) == Some(&b'u') {
                            if let Some(low) = parse_hex(bytes, i + 8, 4) {
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let scalar = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                                    if let Some(ch) = char::from_u32(scalar) {
                                        out.push(ch);
                                        i += 12;
                                        continue;
                                    }
                                }
                            }
                        }
                        out.push('\\');
                        i += 1;
                    } else if let Some(ch) = char::from_u32(high) {
                        out.push(ch);
                        i += 6;
                    } else {
                        out.push('\\');
                        i += 1;
                    }
                } else {
                    out.push('\\');
                    i += 1;
                }
            }
            b'U' => {
                if let Some(code) = parse_hex(bytes, i + 2, 8) {
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                        i += 10;
                        continue;
                    }
                }
                out.push('\\');
                i += 1;
            }
            _ => {
                // Preserve unknown escapes and lone trailing-looking sequences
                // verbatim; the next iteration copies the escaped character.
                out.push('\\');
                i += 1;
            }
        }
    }
    out
}

/// Encode a logical value for a single INI line such that [`decode_value`]
/// reproduces it exactly and the line stays readable/KConfig-compatible.
fn encode_value(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = value.chars().collect();
    let last = chars.len() - 1;
    let mut out = String::with_capacity(value.len() + 8);
    for (i, &ch) in chars.iter().enumerate() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            // Leading/trailing spaces would be trimmed by the line parser;
            // boundary quotes would be mistaken for an outer quoted value.
            ' ' if i == 0 || i == last => out.push_str("\\s"),
            '"' if i == 0 || i == last => out.push_str("\\x22"),
            c if c.is_control() => {
                let code = c as u32;
                if code <= 0xFF {
                    out.push_str(&format!("\\x{code:02x}"));
                } else {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn section_name(trimmed: &str) -> Option<&str> {
    let t = trimmed.trim();
    if t.len() >= 2 && t.starts_with('[') && t.ends_with(']') {
        Some(t[1..t.len() - 1].trim())
    } else {
        None
    }
}

/// Validate a section-style name (rule set, focus mode, ...) before it is
/// rendered into an INI header. Rejects empty names, control characters
/// (including newlines) and square brackets, which would allow header
/// injection.
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("name must not be empty".to_string());
    }
    if name.chars().any(char::is_control) {
        return Err("name must not contain control characters".to_string());
    }
    if name.contains('[') || name.contains(']') {
        return Err("name must not contain '[' or ']'".to_string());
    }
    Ok(())
}

/// Split a `key=value` line. Comments and section headers return `None`.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, value.trim()))
}

/// Line-preserving INI document, used so comments and foreign keys survive
/// a single-key edit.
#[derive(Debug, Clone, Default)]
struct IniDoc {
    lines: Vec<String>,
}

impl IniDoc {
    fn load(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::from_text(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ConfigError::Io { path: path.to_path_buf(), source: e }),
        }
    }

    fn from_text(text: &str) -> Self {
        Self { lines: text.lines().map(|l| l.to_string()).collect() }
    }

    fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let mut out = self.lines.join("\n");
        out.push('\n');
        out
    }

    /// Index range of a section: (header line, one past the last line).
    fn section_range(&self, section: &str) -> Option<(usize, usize)> {
        let mut current: Option<&str> = None;
        let mut start = 0usize;
        for (i, line) in self.lines.iter().enumerate() {
            if let Some(name) = section_name(line) {
                if let Some(prev) = current {
                    if prev == section {
                        return Some((start, i));
                    }
                }
                current = Some(name);
                start = i;
            }
        }
        if current == Some(section) {
            Some((start, self.lines.len()))
        } else {
            None
        }
    }

    fn get(&self, section: &str, key: &str) -> Option<String> {
        let mut current: Option<&str> = None;
        let mut found = None;
        for line in &self.lines {
            if let Some(name) = section_name(line) {
                current = Some(name);
                continue;
            }
            if current == Some(section) {
                if let Some((k, v)) = key_value(line) {
                    if k == key {
                        found = Some(decode_value(v));
                    }
                }
            }
        }
        found
    }

    fn has_key(&self, section: &str, key: &str) -> bool {
        self.get(section, key).is_some()
    }

    /// Groups that actually contain at least one key, in file order.
    fn groups(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut current: Option<String> = None;
        let mut has_key = false;
        let push = |out: &mut Vec<String>, current: &Option<String>, has_key: bool| {
            if has_key {
                if let Some(name) = current {
                    if !out.iter().any(|g| g == name) {
                        out.push(name.clone());
                    }
                }
            }
        };
        for line in &self.lines {
            if let Some(name) = section_name(line) {
                push(&mut out, &current, has_key);
                current = Some(name.to_string());
                has_key = false;
            } else if current.is_some() && key_value(line).is_some() {
                has_key = true;
            }
        }
        push(&mut out, &current, has_key);
        out
    }

    /// Unique keys in a section, in file order.
    fn keys(&self, section: &str) -> Vec<String> {
        let mut current: Option<&str> = None;
        let mut out: Vec<String> = Vec::new();
        for line in &self.lines {
            if let Some(name) = section_name(line) {
                current = Some(name);
                continue;
            }
            if current == Some(section) {
                if let Some((k, _)) = key_value(line) {
                    if !out.iter().any(|existing| existing == k) {
                        out.push(k.to_string());
                    }
                }
            }
        }
        out
    }

    fn set(&mut self, section: &str, key: &str, value: &str) {
        if validate_name(section).is_err() {
            return;
        }
        let mut current: Option<String> = None;
        let mut existing: Vec<usize> = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            if let Some(name) = section_name(line) {
                current = Some(name.to_string());
                continue;
            }
            if current.as_deref() == Some(section) {
                if let Some((k, _)) = key_value(line) {
                    if k == key {
                        existing.push(i);
                    }
                }
            }
        }
        let encoded = encode_value(value);
        if let Some(&first) = existing.first() {
            let prefix: String = self.lines[first]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            self.lines[first] = format!("{prefix}{key}={encoded}");
            // KConfig keeps a single entry per key when a group is written;
            // fold any additional duplicate lines into that first entry.
            for &i in existing[1..].iter().rev() {
                self.lines.remove(i);
            }
            return;
        }
        if let Some((start, end)) = self.section_range(section) {
            let mut pos = end;
            while pos > start + 1 && self.lines[pos - 1].trim().is_empty() {
                pos -= 1;
            }
            self.lines.insert(pos, format!("{key}={encoded}"));
            return;
        }
        if !self.lines.is_empty() && !self.lines.last().map(|l| l.trim().is_empty()).unwrap_or(true) {
            self.lines.push(String::new());
        }
        self.lines.push(format!("[{section}]"));
        self.lines.push(format!("{key}={encoded}"));
    }

    fn delete(&mut self, section: &str, key: &str) {
        if validate_name(section).is_err() {
            return;
        }
        let mut current: Option<String> = None;
        let mut remove: Vec<usize> = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            if let Some(name) = section_name(line) {
                current = Some(name.to_string());
                continue;
            }
            if current.as_deref() == Some(section) {
                if let Some((k, _)) = key_value(line) {
                    if k == key {
                        remove.push(i);
                    }
                }
            }
        }
        for i in remove.into_iter().rev() {
            self.lines.remove(i);
        }
        // An empty group is not persisted by KConfig either; drop the header
        // and any lines left inside it so the file reads cleanly.
        if self.keys(section).is_empty() {
            if let Some((start, end)) = self.section_range(section) {
                self.lines.drain(start..end);
            }
        }
    }

    fn delete_group(&mut self, section: &str) {
        if validate_name(section).is_err() {
            return;
        }
        while let Some((start, end)) = self.section_range(section) {
            self.lines.drain(start..end);
        }
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<(), ConfigError> {
    if let Ok(meta) = fs::metadata(path) {
        if meta.permissions().readonly() {
            return Err(ConfigError::ReadOnly(path.to_path_buf()));
        }
    }
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&parent).map_err(|e| ConfigError::Io { path: path.to_path_buf(), source: e })?;
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("notihubrc");
    let mut tmp_path = PathBuf::new();
    let mut file = None;
    for _ in 0..100 {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.tmp.{}.{n}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(f) => {
                tmp_path = candidate;
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(ConfigError::Io { path: path.to_path_buf(), source: e }),
        }
    }
    let mut file = match file {
        Some(f) => f,
        None => return Err(ConfigError::Io { path: path.to_path_buf(), source: std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not allocate a temporary file") }),
    };
    let result = (|| -> std::io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(ConfigError::Io { path: path.to_path_buf(), source: e });
    }
    if let Some(perms) = existing_perms {
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ConfigError::Io { path: path.to_path_buf(), source: e });
    }
    Ok(())
}

fn reload_doc(path: Option<&Path>, doc: &mut IniDoc, error: &mut Option<String>) {
    match path {
        None => {
            *doc = IniDoc::default();
            *error = None;
        }
        Some(path) => match IniDoc::load(path) {
            Ok(loaded) => {
                *doc = loaded;
                *error = None;
            }
            Err(e) => {
                // Keep the previously loaded document so a transient read error
                // cannot make a later edit overwrite the file from empty state.
                *error = Some(e.to_string());
            }
        },
    }
}

fn access_allowed(path: &Path, mode: libc::c_int) -> bool {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: cpath is a valid NUL-terminated path string.
    unsafe { libc::access(cpath.as_ptr(), mode) == 0 }
}

fn effective_dir(path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        path.to_path_buf()
    }
}

fn dir_writable(dir: &Path) -> bool {
    let mut current = Some(effective_dir(dir));
    while let Some(path) = current {
        if let Ok(meta) = fs::metadata(&path) {
            if !meta.is_dir() || meta.permissions().readonly() {
                return false;
            }
            return access_allowed(&path, libc::W_OK | libc::X_OK);
        }
        if path.as_os_str() == "." {
            current = None;
        } else {
            current = match path.parent() {
                Some(p) if p.as_os_str().is_empty() => Some(PathBuf::from(".")),
                Some(p) => Some(p.to_path_buf()),
                None => None,
            };
        }
    }
    false
}

/// Check effective writability rather than only the mode's readonly bit.
/// Atomic replacement needs write access to both an existing file and its
/// parent directory (or to the nearest existing ancestor when it is missing).
fn path_is_writable(path: &Path) -> bool {
    if let Ok(meta) = fs::metadata(path) {
        if meta.permissions().readonly() {
            return false;
        }
        if !access_allowed(path, libc::W_OK) {
            return false;
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    dir_writable(&parent)
}

/// Merged view of the user and system configuration files.
#[derive(Debug, Clone)]
pub struct Config {
    user_path: Option<PathBuf>,
    system_path: Option<PathBuf>,
    user: IniDoc,
    system: IniDoc,
    user_load_error: Option<String>,
    system_load_error: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}

impl Config {
    /// Default locations: `~/.config/notihubrc` over `/etc/xdg/notihubrc`.
    pub fn new() -> Self {
        Self::with_paths(paths::user_config_file(), paths::system_config_file())
    }

    /// Explicit locations, for tests and for configuration views that are
    /// handed a path by their caller.
    pub fn with_paths(user: impl Into<PathBuf>, system: impl Into<PathBuf>) -> Self {
        let mut config = Self {
            user_path: Some(user.into()),
            system_path: Some(system.into()),
            user: IniDoc::default(),
            system: IniDoc::default(),
            user_load_error: None,
            system_load_error: None,
        };
        config.reload();
        config
    }

    /// A configuration with no system file (used by tests and portable tools).
    pub fn with_user_path(user: impl Into<PathBuf>) -> Self {
        let mut config = Self {
            user_path: Some(user.into()),
            system_path: None,
            user: IniDoc::default(),
            system: IniDoc::default(),
            user_load_error: None,
            system_load_error: None,
        };
        config.reload();
        config
    }

    pub fn user_path(&self) -> Option<&Path> {
        self.user_path.as_deref()
    }

    pub fn system_path(&self) -> Option<&Path> {
        self.system_path.as_deref()
    }

    /// Re-read both files from disk, discarding any cached content.
    pub fn reload(&mut self) {
        reload_doc(self.user_path.as_deref(), &mut self.user, &mut self.user_load_error);
        reload_doc(self.system_path.as_deref(), &mut self.system, &mut self.system_load_error);
    }

    /// Last error reading the user configuration file, if any. The previous
    /// in-memory document is retained when a reload fails.
    pub fn user_load_error(&self) -> Option<&str> {
        self.user_load_error.as_deref()
    }

    /// Last error reading the system configuration file, if any.
    pub fn system_load_error(&self) -> Option<&str> {
        self.system_load_error.as_deref()
    }

    /// Value for `key` in `section`, user file first, then the system file.
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        self.user.get(section, key).or_else(|| self.system.get(section, key))
    }

    /// Value in the user file only.
    pub fn get_user(&self, section: &str, key: &str) -> Option<String> {
        self.user.get(section, key)
    }

    /// Whether the merged view defines `key` (even if its value is empty).
    pub fn has_key(&self, section: &str, key: &str) -> bool {
        self.get(section, key).is_some()
    }

    pub fn get_bool(&self, section: &str, key: &str, default: bool) -> bool {
        match self.get(section, key) {
            Some(v) => parse_bool(&v).unwrap_or(default),
            None => default,
        }
    }

    pub fn get_int(&self, section: &str, key: &str, default: i64) -> i64 {
        match self.get(section, key) {
            Some(v) => parse_int(&v).unwrap_or(default),
            None => default,
        }
    }

    /// Comma-separated list value (KConfig list encoding).
    pub fn get_list(&self, section: &str, key: &str) -> Vec<String> {
        match self.get(section, key) {
            Some(v) => v
                .split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect(),
            None => Vec::new(),
        }
    }

    /// All groups with at least one key, user groups first.
    pub fn groups(&self) -> Vec<String> {
        let mut out = self.user.groups();
        for group in self.system.groups() {
            if !out.iter().any(|g| *g == group) {
                out.push(group);
            }
        }
        out
    }

    /// Keys of a section in the merged view.
    pub fn keys(&self, section: &str) -> Vec<String> {
        let mut out = self.user.keys(section);
        for key in self.system.keys(section) {
            if !out.iter().any(|k| *k == key) {
                out.push(key);
            }
        }
        out
    }

    /// Whether the user file (or the directory that would hold it) can be
    /// written. `/etc/xdg/notihubrc` is never writable through this type.
    pub fn is_writable(&self) -> bool {
        let Some(path) = &self.user_path else {
            return false;
        };
        path_is_writable(path)
    }

    /// Begin an atomic read-modify-write of the user file.
    pub fn edit(&mut self) -> Result<ConfigEditor<'_>, ConfigError> {
        self.reload();
        let path = self.user_path.clone().ok_or(ConfigError::NoUserPath)?;
        if let Some(err) = &self.user_load_error {
            return Err(ConfigError::Io {
                path,
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("could not read user configuration: {err}"),
                ),
            });
        }
        if !self.is_writable() {
            return Err(ConfigError::ReadOnly(path));
        }
        Ok(ConfigEditor { config: self, pending_error: None })
    }

    /// Write one key into the user file, leaving everything else alone.
    pub fn write_key(&mut self, section: &str, key: &str, value: &str) -> Result<(), ConfigError> {
        let mut editor = self.edit()?;
        editor.set(section, key, value);
        editor.commit()
    }

    /// Remove one key from the user file.
    pub fn delete_key(&mut self, section: &str, key: &str) -> Result<(), ConfigError> {
        let mut editor = self.edit()?;
        editor.delete(section, key);
        editor.commit()
    }

    /// Raw text of the user file (empty when it does not exist).
    pub fn user_raw(&self) -> String {
        self.user.render()
    }
}

/// A read-modify-write transaction against the user configuration file.
pub struct ConfigEditor<'a> {
    config: &'a mut Config,
    pending_error: Option<ConfigError>,
}

impl<'a> ConfigEditor<'a> {
    /// Value in the user document being edited.
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        self.config.user.get(section, key)
    }

    pub fn has_key(&self, section: &str, key: &str) -> bool {
        self.config.user.has_key(section, key)
    }

    /// Value in the merged (user over system) view.
    pub fn get_merged(&self, section: &str, key: &str) -> Option<String> {
        self.config.get(section, key)
    }

    pub fn get_bool_merged(&self, section: &str, key: &str, default: bool) -> bool {
        self.config.get_bool(section, key, default)
    }

    pub fn has_key_merged(&self, section: &str, key: &str) -> bool {
        self.config.has_key(section, key)
    }

    pub fn keys(&self, section: &str) -> Vec<String> {
        self.config.user.keys(section)
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        if let Err(msg) = validate_name(section) {
            self.pending_error.get_or_insert(ConfigError::InvalidName(msg));
            return;
        }
        self.config.user.set(section, key, value);
    }

    pub fn delete(&mut self, section: &str, key: &str) {
        if let Err(msg) = validate_name(section) {
            self.pending_error.get_or_insert(ConfigError::InvalidName(msg));
            return;
        }
        self.config.user.delete(section, key);
    }

    pub fn delete_group(&mut self, section: &str) {
        if let Err(msg) = validate_name(section) {
            self.pending_error.get_or_insert(ConfigError::InvalidName(msg));
            return;
        }
        self.config.user.delete_group(section);
    }

    /// Persist the user file atomically and reload the in-memory view.
    pub fn commit(self) -> Result<(), ConfigError> {
        let config = self.config;
        if let Some(err) = self.pending_error {
            return Err(err);
        }
        let path = config.user_path.clone().ok_or(ConfigError::NoUserPath)?;
        if let Some(err) = &config.user_load_error {
            return Err(ConfigError::Io {
                path,
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("could not read user configuration: {err}"),
                ),
            });
        }
        if !config.is_writable() {
            return Err(ConfigError::ReadOnly(path));
        }
        let content = config.user.render();
        write_atomic(&path, &content)?;
        config.reload();
        Ok(())
    }
}

/// Expand `~` only for display; paths are otherwise used verbatim.
pub fn display_path(path: &Path) -> String {
    if let Some(home) = env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(Path::new(&home)) {
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_booleans_and_ints() {
        assert_eq!(parse_bool("true"), Some(true));
        assert_eq!(parse_bool("false"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
        assert_eq!(parse_int(" 42 "), Some(42));
        assert_eq!(parse_int("4x"), None);
    }

    #[test]
    fn preserves_comments_and_foreign_keys() {
        let mut doc = IniDoc::from_text("# top\n[Other]\nKeep=yes\n\n[Notifications]\n# note\nEnabled=false\n");
        doc.set("Notifications", "Limit", "9");
        let text = doc.render();
        assert!(text.contains("# top"));
        assert!(text.contains("Keep=yes"));
        assert!(text.contains("# note"));
        assert!(text.contains("Limit=9"));
        assert!(text.contains("Enabled=false"));
        assert!(!text.contains("HistoryLength"));
    }

    #[test]
    fn decodes_quotes_backslashes_unicode_and_keeps_unknown_escapes() {
        assert_eq!(decode_value("\"bottom-left\""), "bottom-left");
        assert_eq!(decode_value("'single'"), "'single'");
        assert_eq!(decode_value("C:\\\\temp"), "C:\\temp");
        assert_eq!(decode_value("\\u4e2d\\u6587"), "中文");
        assert_eq!(decode_value("\\uD83D\\uDE00"), "😀");
        assert_eq!(decode_value("\\x41\\x42"), "AB");
        assert_eq!(decode_value("a\\,b\\;c"), "a,b;c");
        assert_eq!(decode_value("line1\\nline2\\tend\\r"), "line1\nline2\tend\r");
        assert_eq!(decode_value("\\sleading\\s"), " leading ");
        assert_eq!(decode_value("foo\\qbar\\zend\\"), "foo\\qbar\\zend\\");
        assert_eq!(decode_value("\\\\u4e2d"), "\\u4e2d");
        assert_eq!(decode_value("\\u12"), "\\u12");
    }

    #[test]
    fn encode_decode_roundtrips_special_values() {
        for value in [
            "",
            "plain",
            "\"bottom-left\"",
            "'",
            " leading and trailing ",
            "a\\b",
            "a\"b",
            "line1\nline2\tend\r",
            "中文 \\u4e2d",
            "a,b;c\\,d",
            "foo\\qbar",
            "\u{0001}control",
        ] {
            let encoded = encode_value(value);
            assert!(!encoded.contains('\n'), "encoded contains newline: {encoded:?}");
            assert_eq!(decode_value(&encoded), value, "encoded={encoded:?}");
        }
    }

    #[test]
    fn rejects_unsafe_section_names() {
        assert!(validate_name("Slack").is_ok());
        assert!(validate_name("Focus work").is_ok());
        for bad in ["", "   ", "bad\nname", "bad\tname", "bad\rname", "[evil]", "a]b", "a[b"] {
            assert!(validate_name(bad).is_err(), "{bad:?} should be rejected");
        }
        let mut doc = IniDoc::from_text("[Notifications]\nLimit=3\n");
        doc.set("Bad\nName", "Limit", "9");
        let text = doc.render();
        assert!(text.contains("[Notifications]"));
        assert!(!text.contains("Bad"));
        assert_eq!(doc.get("Bad\nName", "Limit"), None);

        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("notihubrc");
        let old = "[Notifications]\nLimit=3\n";
        std::fs::write(&user, old).unwrap();
        let mut config = Config::with_paths(user.clone(), dir.path().join("system"));
        let mut editor = config.edit().unwrap();
        editor.set("Bad\nName", "Limit", "9");
        let err = editor.commit().unwrap_err();
        assert!(matches!(err, ConfigError::InvalidName(_)), "unexpected error: {err}");
        assert_eq!(std::fs::read_to_string(&user).unwrap(), old);
    }
}
