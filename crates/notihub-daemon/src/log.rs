// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Minimal logger: stderr plus `~/.cache/notihub/notihub.log`.
//!
//! Privacy rule: notification bodies, summaries, replies and rule commands
//! must never be passed to the logger. Only ids, names, counts, paths and
//! error strings belong here.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

struct Logger {
    state: Mutex<LoggerState>,
    max_bytes: u64,
}

struct LoggerState {
    file: Option<File>,
    path: Option<PathBuf>,
}

static LOGGER: OnceLock<&'static Logger> = OnceLock::new();

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
        let line = format!(
            "{} [{}] {}: {}\n",
            now,
            record.level(),
            record.target(),
            record.args()
        );
        let _ = std::io::stderr().write_all(line.as_bytes());
        if let Ok(mut state) = self.state.lock() {
            if let Some(file) = state.file.as_mut() {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
            }
            if self.max_bytes > 0 {
                if let Some(path) = state.path.clone() {
                    if let Ok(meta) = fs::metadata(&path) {
                        if meta.len() > self.max_bytes {
                            let rotated = path.with_extension("log.1");
                            drop(state.file.take());
                            let _ = fs::rename(&path, &rotated);
                            state.file = open_append(&path).ok();
                        }
                    }
                }
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(file) = state.file.as_mut() {
                let _ = file.flush();
            }
        }
    }
}

fn open_append(path: &Path) -> std::io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// Initialise the process logger once. Subsequent calls retarget the file
/// sink to the latest caller (used when tests/processes re-initialise logging
/// with an isolated log path) and adjust the maximum level.
pub fn init(path: Option<&Path>, level: log::LevelFilter) {
    let logger: &'static Logger = LOGGER.get_or_init(|| {
        let logger: &'static Logger = Box::leak(Box::new(Logger {
            state: Mutex::new(LoggerState {
                file: path.and_then(|p| open_append(p).ok()),
                path: path.map(|p| p.to_path_buf()),
            }),
            max_bytes: 2 * 1024 * 1024,
        }));
        let _ = log::set_logger(logger);
        logger
    });
    if let Ok(mut state) = logger.state.lock() {
        let wanted = path.map(|p| p.to_path_buf());
        if state.path != wanted {
            state.file = path.and_then(|p| open_append(p).ok());
            state.path = wanted;
        }
    }
    log::set_max_level(level);
}

/// Parse `NOTIHUB_LOG` (error/warn/info/debug/trace) or default to info.
pub fn level_from_env() -> log::LevelFilter {
    match std::env::var("NOTIHUB_LOG")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "error" => log::LevelFilter::Error,
        "warn" | "warning" => log::LevelFilter::Warn,
        "debug" => log::LevelFilter::Debug,
        "trace" => log::LevelFilter::Trace,
        "off" => log::LevelFilter::Off,
        _ => log::LevelFilter::Info,
    }
}

/// Log file path used by the daemon under the current XDG environment.
pub fn default_log_path() -> PathBuf {
    notihub_core::paths::log_file()
}
