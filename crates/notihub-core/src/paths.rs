//! Filesystem locations used by notiHub (XDG base directories with overrides).
//!
//! Non-user configuration under `/etc/xdg` is only ever read, never written.
//!
//! Every writable location in this module is named after notiHub. The
//! `old_*` helpers return legacy glassosd locations and exist solely so the
//! one-time migration and its read-only legacy notices can find them; they
//! must never be used as a destination for new data.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Resolved XDG base directories. Keeping this as an explicit value makes
/// path selection testable without mutating process-wide environment
/// variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgPaths {
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub cache_home: PathBuf,
    pub runtime_dir: PathBuf,
    pub data_dirs: Vec<PathBuf>,
}

fn env_dir_value(value: Option<OsString>, default: PathBuf) -> PathBuf {
    match value {
        Some(v) if !v.is_empty() && Path::new(&v).is_absolute() => PathBuf::from(v),
        _ => default,
    }
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    let default = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")).join(fallback);
    env_dir_value(env::var_os(var), default)
}

fn runtime_dir_from_env() -> PathBuf {
    env_dir_value(env::var_os("XDG_RUNTIME_DIR"), PathBuf::from("/tmp"))
}

fn data_dirs_from_value(raw: Option<OsString>) -> Vec<PathBuf> {
    let raw = raw.unwrap_or_default();
    let mut dirs: Vec<PathBuf> = raw
        .to_string_lossy()
        .split(':')
        .filter(|part| !part.is_empty() && Path::new(part).is_absolute())
        .map(PathBuf::from)
        .collect();
    if dirs.is_empty() {
        dirs.push(PathBuf::from("/usr/local/share"));
        dirs.push(PathBuf::from("/usr/share"));
    }
    dirs
}

fn data_dirs_from_env() -> Vec<PathBuf> {
    data_dirs_from_value(env::var_os("XDG_DATA_DIRS"))
}

impl XdgPaths {
    /// Read the XDG variables from the environment.
    pub fn from_env() -> Self {
        Self {
            config_home: env_dir("XDG_CONFIG_HOME", ".config"),
            data_home: env_dir("XDG_DATA_HOME", ".local/share"),
            cache_home: env_dir("XDG_CACHE_HOME", ".cache"),
            runtime_dir: runtime_dir_from_env(),
            data_dirs: data_dirs_from_env(),
        }
    }

    pub fn notihub_config_dir(&self) -> PathBuf {
        self.config_home.join("notihub")
    }

    pub fn notihub_data_dir(&self) -> PathBuf {
        self.data_home.join("notihub")
    }

    pub fn notihub_cache_dir(&self) -> PathBuf {
        self.cache_home.join("notihub")
    }

    pub fn user_config_file(&self) -> PathBuf {
        self.config_home.join("notihubrc")
    }

    pub fn system_config_file(&self) -> PathBuf {
        PathBuf::from("/etc/xdg/notihubrc")
    }

    pub fn user_fonts_file(&self) -> PathBuf {
        self.notihub_config_dir().join("fonts.json")
    }

    /// User theme overrides, searched first.
    pub fn user_themes_dir(&self) -> PathBuf {
        self.notihub_config_dir().join("themes")
    }

    /// User-local (portable install) themes directory.
    pub fn portable_themes_dir(&self) -> PathBuf {
        self.data_themes_dir()
    }

    pub fn data_themes_dir(&self) -> PathBuf {
        self.notihub_data_dir().join("themes")
    }

    pub fn system_themes_dir(&self) -> PathBuf {
        PathBuf::from("/usr/share/notihub/themes")
    }

    /// Theme lookup order: config overrides, then user data, then every
    /// XDG data directory, then the compiled-in system directory.
    pub fn theme_search_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let mut push = |p: PathBuf| {
            if !paths.contains(&p) {
                paths.push(p);
            }
        };
        push(self.user_themes_dir());
        push(self.data_themes_dir());
        for dir in &self.data_dirs {
            push(dir.join("notihub").join("themes"));
        }
        push(self.system_themes_dir());
        paths
    }

    pub fn history_file(&self) -> PathBuf {
        self.notihub_data_dir().join("history.json")
    }

    pub fn snooze_file(&self) -> PathBuf {
        self.notihub_data_dir().join("snoozed.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.notihub_cache_dir().join("notihub.log")
    }

    /// User portal configuration directory (portals.conf lives here).
    pub fn user_portal_conf_dir(&self) -> PathBuf {
        self.config_home.join("xdg-desktop-portal")
    }

    pub fn user_portals_conf_file(&self) -> PathBuf {
        self.user_portal_conf_dir().join("portals.conf")
    }

    pub fn user_desktop_portals_conf_file(&self, desktop: &str) -> PathBuf {
        self.user_portal_conf_dir().join(format!("{}-portals.conf", desktop.to_ascii_lowercase()))
    }

    /// State written by notihub-setup so --undo only reverts its own changes.
    pub fn setup_state_file(&self) -> PathBuf {
        self.config_home.join("notihub-setup.state")
    }

    pub fn setup_work_dir(&self) -> PathBuf {
        self.config_home.join("notihub-setup")
    }

    pub fn setup_backup_dir(&self) -> PathBuf {
        self.setup_work_dir().join("backup")
    }

    // ---- Legacy (read-only) paths ----------------------------------------

    /// Legacy user config; read-only source for migration/notices.
    pub fn old_config_file(&self) -> PathBuf {
        self.config_home.join("glassosdrc")
    }

    /// Legacy user data directory; read-only source for migration/notices.
    pub fn old_data_dir(&self) -> PathBuf {
        self.data_home.join("glassosd")
    }

    pub fn old_fonts_file(&self) -> PathBuf {
        self.config_home.join("glassosd").join("fonts.json")
    }

    pub fn old_themes_dir(&self) -> PathBuf {
        self.config_home.join("glassosd").join("themes")
    }

    pub fn old_data_themes_dir(&self) -> PathBuf {
        self.old_data_dir().join("themes")
    }

    pub fn old_history_file(&self) -> PathBuf {
        self.old_data_dir().join("history.json")
    }

    pub fn old_snooze_file(&self) -> PathBuf {
        self.old_data_dir().join("snoozed.json")
    }

    /// Legacy system-wide files that must remain untouched by migration.
    pub fn old_system_config_file(&self) -> PathBuf {
        PathBuf::from("/etc/xdg/glassosdrc")
    }

    pub fn old_system_themes_dir(&self) -> PathBuf {
        PathBuf::from("/usr/share/glassosd/themes")
    }
}

pub fn config_dir() -> PathBuf {
    XdgPaths::from_env().config_home
}

pub fn data_dir() -> PathBuf {
    XdgPaths::from_env().data_home
}

pub fn cache_dir() -> PathBuf {
    XdgPaths::from_env().cache_home
}

pub fn runtime_dir() -> PathBuf {
    XdgPaths::from_env().runtime_dir
}

/// XDG data search directories (not including `XDG_DATA_HOME`).
pub fn data_dirs() -> Vec<PathBuf> {
    XdgPaths::from_env().data_dirs
}

pub fn notihub_config_dir() -> PathBuf {
    XdgPaths::from_env().notihub_config_dir()
}

pub fn notihub_data_dir() -> PathBuf {
    XdgPaths::from_env().notihub_data_dir()
}

pub fn user_config_file() -> PathBuf {
    XdgPaths::from_env().user_config_file()
}

pub fn system_config_file() -> PathBuf {
    PathBuf::from("/etc/xdg/notihubrc")
}

pub fn user_fonts_file() -> PathBuf {
    XdgPaths::from_env().user_fonts_file()
}

pub fn user_themes_dir() -> PathBuf {
    XdgPaths::from_env().user_themes_dir()
}

pub fn portable_themes_dir() -> PathBuf {
    XdgPaths::from_env().portable_themes_dir()
}

pub fn data_themes_dir() -> PathBuf {
    XdgPaths::from_env().data_themes_dir()
}

pub fn system_themes_dir() -> PathBuf {
    PathBuf::from("/usr/share/notihub/themes")
}

pub fn theme_search_paths() -> Vec<PathBuf> {
    XdgPaths::from_env().theme_search_paths()
}

pub fn history_file() -> PathBuf {
    XdgPaths::from_env().history_file()
}

pub fn snooze_file() -> PathBuf {
    XdgPaths::from_env().snooze_file()
}

pub fn log_file() -> PathBuf {
    XdgPaths::from_env().log_file()
}

pub fn user_portal_conf_dir() -> PathBuf {
    XdgPaths::from_env().user_portal_conf_dir()
}

pub fn user_portals_conf_file() -> PathBuf {
    XdgPaths::from_env().user_portals_conf_file()
}

pub fn setup_state_file() -> PathBuf {
    XdgPaths::from_env().setup_state_file()
}

pub fn setup_backup_dir() -> PathBuf {
    XdgPaths::from_env().setup_backup_dir()
}

// ---- Legacy (read-only) free functions -----------------------------------

/// Legacy user config; read-only source for migration/notices.
pub fn old_config_file() -> PathBuf {
    XdgPaths::from_env().old_config_file()
}

/// Legacy user data directory; read-only source for migration/notices.
pub fn old_data_dir() -> PathBuf {
    XdgPaths::from_env().old_data_dir()
}

pub fn old_fonts_file() -> PathBuf {
    XdgPaths::from_env().old_fonts_file()
}

pub fn old_themes_dir() -> PathBuf {
    XdgPaths::from_env().old_themes_dir()
}

pub fn old_data_themes_dir() -> PathBuf {
    XdgPaths::from_env().old_data_themes_dir()
}

pub fn old_history_file() -> PathBuf {
    XdgPaths::from_env().old_history_file()
}

pub fn old_snooze_file() -> PathBuf {
    XdgPaths::from_env().old_snooze_file()
}

/// Legacy system-wide files that must remain untouched by migration.
pub fn old_system_config_file() -> PathBuf {
    PathBuf::from("/etc/xdg/glassosdrc")
}

pub fn old_system_themes_dir() -> PathBuf {
    PathBuf::from("/usr/share/glassosd/themes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_xdg_override_falls_back_to_default() {
        assert_eq!(env_dir_value(Some("relative/path".into()), PathBuf::from("/home/u/.config")), PathBuf::from("/home/u/.config"));
        assert_eq!(env_dir_value(Some("".into()), PathBuf::from("/home/u/.config")), PathBuf::from("/home/u/.config"));
        assert_eq!(env_dir_value(None, PathBuf::from("/home/u/.config")), PathBuf::from("/home/u/.config"));
        assert_eq!(env_dir_value(Some("/custom/config".into()), PathBuf::from("/home/u/.config")), PathBuf::from("/custom/config"));
    }

    #[test]
    fn relative_runtime_and_data_dirs_are_ignored() {
        assert_eq!(env_dir_value(Some("./run".into()), PathBuf::from("/tmp")), PathBuf::from("/tmp"));
        assert_eq!(env_dir_value(Some("/run/user/1000".into()), PathBuf::from("/tmp")), PathBuf::from("/run/user/1000"));

        assert_eq!(
            data_dirs_from_value(Some("relative:/usr/local/share:/opt/share".into())),
            vec![PathBuf::from("/usr/local/share"), PathBuf::from("/opt/share")]
        );
        assert_eq!(
            data_dirs_from_value(Some("relative:./also-relative".into())),
            vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]
        );
        assert_eq!(
            data_dirs_from_value(None),
            vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]
        );
    }
}
