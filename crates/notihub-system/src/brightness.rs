// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Display and keyboard brightness via `brightnessctl`, with a read-only
//! sysfs fallback for the display when the tool is not installed.

use crate::LevelState;
use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> Option<String> {
    let out = Command::new("brightnessctl").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parse `brightnessctl -m info`:
/// `device,class,current,max,percent,...`.
pub fn parse_machine_info(text: &str, class: &str) -> Option<LevelState> {
    for line in text.lines() {
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() < 6 || fields[1] != class {
            continue;
        }
        let value: i32 = fields[4].trim_end_matches('%').parse().ok()?;
        return Some(LevelState {
            value: value.clamp(0, 100),
            muted: false,
        });
    }
    None
}

fn sysfs_backlight() -> Option<LevelState> {
    let entries = std::fs::read_dir("/sys/class/backlight").ok()?;
    for entry in entries.flatten() {
        let dir: PathBuf = entry.path();
        let cur = std::fs::read_to_string(dir.join("brightness")).ok()?;
        let max = std::fs::read_to_string(dir.join("max_brightness")).ok()?;
        let cur: f64 = cur.trim().parse().ok()?;
        let max: f64 = max.trim().parse().ok()?;
        if max <= 0.0 {
            continue;
        }
        return Some(LevelState {
            value: ((cur / max) * 100.0).round().clamp(0.0, 100.0) as i32,
            muted: false,
        });
    }
    None
}

pub fn display() -> Option<LevelState> {
    if let Some(out) = run(&["-m", "info"]) {
        if let Some(level) = parse_machine_info(&out, "backlight") {
            return Some(level);
        }
    }
    sysfs_backlight()
}

pub fn keyboard() -> Option<LevelState> {
    let out = run(&["-m", "-c", "leds", "info"])?;
    parse_machine_info(&out, "leds")
}

pub fn set_display(value: i32) -> bool {
    let arg = format!("{}%", value.clamp(0, 100));
    run(&["-q", "set", &arg]).is_some()
}

pub fn set_keyboard(value: i32) -> bool {
    let arg = format!("{}%", value.clamp(0, 100));
    run(&["-q", "-c", "leds", "set", &arg]).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_info() {
        let text = "intel_backlight,backlight,25000,100000,25%,normal\nkbd_backlight,leds,1,2,50%,normal\n";
        assert_eq!(parse_machine_info(text, "backlight"), Some(LevelState { value: 25, muted: false }));
        assert_eq!(parse_machine_info(text, "leds"), Some(LevelState { value: 50, muted: false }));
        assert_eq!(parse_machine_info(text, "none"), None);
        assert_eq!(parse_machine_info("", "backlight"), None);
    }
}
