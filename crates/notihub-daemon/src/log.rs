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
    file: Option<Mutex<File>>,
    path: Option<PathBuf>,
    max_bytes: u64,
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
        if let Some(file) = &self.file {
            if let Ok(mut guard) = file.lock() {
                let _ = guard.write_all(line.as_bytes());
                let _ = guard.flush();
                if let Some(path) = &self.path {
                    if self.max_bytes > 0 {
                        if let Ok(meta) = fs::metadata(path) {
                            if meta.len() > self.max_bytes {
                                let rotated = path.with_extension("log.1");
                                drop(guard);
                                let _ = fs::rename(path, &rotated);
                                if let Ok(new_file) = open_append(path) {
                                    if let Ok(mut g) = file.lock() {
                                        *g = new_file;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn flush(&self) {
        if let Some(file) = &self.file {
            if let Ok(mut guard) = file.lock() {
                let _ = guard.flush();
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

/// Initialise the process logger once. Subsequent calls only adjust the
/// maximum level; the file target is fixed by the first call.
pub fn init(path: Option<&Path>, level: log::LevelFilter) {
    let _ = LOGGER.get_or_init(|| {
        let file = path.and_then(|p| open_append(p).ok());
        let logger: &'static Logger = Box::leak(Box::new(Logger {
            file: file.map(Mutex::new),
            path: path.map(|p| p.to_path_buf()),
            max_bytes: 2 * 1024 * 1024,
        }));
        let _ = log::set_logger(logger);
        logger
    });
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
