//! Pure, UI-independent logic shared by the notiHub daemon, CLI and config view.
//!
//! Every module here is deterministic and unit-testable without a D-Bus
//! session, Wayland compositor or root privileges.

pub mod config;
pub mod notifyconfig;
pub mod rules;
pub mod apps;
pub mod notification;
pub mod model;
pub mod sound;
pub mod markup;
pub mod history;
pub mod snooze;
pub mod theme;
pub mod font;
pub mod paths;
pub mod migration;
pub mod i18n;
pub mod setup;
pub mod osd;

pub const VERSION: &str = "1.0.0";
pub const APP_ID: &str = "notihub";
