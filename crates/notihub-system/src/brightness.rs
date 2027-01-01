// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Display and keyboard brightness via `brightnessctl`, with a read-only
//! sysfs fallback for the display when the tool is not installed.

use crate::LevelState;
use std::path::{Path, PathBuf};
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
        let Ok(value) = fields[4].trim_end_matches('%').parse::<i32>() else {
            continue;
        };
        return Some(LevelState {
            value: value.clamp(0, 100),
            muted: false,
        });
    }
    None
}

fn sysfs_backlight_in(base: &Path) -> Option<LevelState> {
    let entries = std::fs::read_dir(base).ok()?;
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    for dir in dirs {
        let Ok(cur) = std::fs::read_to_string(dir.join("brightness")) else {
            continue;
        };
        let Ok(max) = std::fs::read_to_string(dir.join("max_brightness")) else {
            continue;
        };
        let Ok(cur) = cur.trim().parse::<f64>() else {
            continue;
        };
        let Ok(max) = max.trim().parse::<f64>() else {
            continue;
        };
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

fn sysfs_backlight() -> Option<LevelState> {
    sysfs_backlight_in(Path::new("/sys/class/backlight"))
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
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEMP_SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "notihub-brightness-{tag}-{}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn machine_info() {
        let text = "intel_backlight,backlight,25000,100000,25%,normal\nkbd_backlight,leds,1,2,50%,normal\n";
        assert_eq!(parse_machine_info(text, "backlight"), Some(LevelState { value: 25, muted: false }));
        assert_eq!(parse_machine_info(text, "leds"), Some(LevelState { value: 50, muted: false }));
        assert_eq!(parse_machine_info(text, "none"), None);
        assert_eq!(parse_machine_info("", "backlight"), None);
    }

    #[test]
    fn machine_info_skips_malformed_lines_until_valid_entry() {
        let text = concat!(
            "broken,backlight,1,2,not-a-number,normal\n",
            "short,line\n",
            "other,leds,1,2,50%,normal\n",
            "badpercent,backlight,1,2,%,normal\n",
            "intel_backlight,backlight,25000,100000,25%,normal\n",
            "kbd_backlight,leds,1,2,50%,normal\n"
        );
        assert_eq!(
            parse_machine_info(text, "backlight"),
            Some(LevelState { value: 25, muted: false })
        );
        assert_eq!(
            parse_machine_info(text, "leds"),
            Some(LevelState { value: 50, muted: false })
        );
        let all_bad = "broken,backlight,1,2,nope,normal\nmissing,backlight,1,2,%\n";
        assert_eq!(parse_machine_info(all_bad, "backlight"), None);
    }

    #[test]
    fn sysfs_backlight_skips_unreadable_and_invalid_devices() {
        let root = temp_dir("devices");
        // Invalid/incomplete device first (sorted by name) would previously
        // abort the whole fallback chain via `?`.
        let missing = root.join("00-missing");
        std::fs::create_dir_all(&missing).unwrap();
        let bad_value = root.join("01-bad-value");
        std::fs::create_dir_all(&bad_value).unwrap();
        std::fs::write(bad_value.join("brightness"), "not-a-number\n").unwrap();
        std::fs::write(bad_value.join("max_brightness"), "100\n").unwrap();
        let zero_max = root.join("02-zero-max");
        std::fs::create_dir_all(&zero_max).unwrap();
        std::fs::write(zero_max.join("brightness"), "10\n").unwrap();
        std::fs::write(zero_max.join("max_brightness"), "0\n").unwrap();
        let good = root.join("03-good");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("brightness"), "25000\n").unwrap();
        std::fs::write(good.join("max_brightness"), "100000\n").unwrap();

        assert_eq!(
            sysfs_backlight_in(&root),
            Some(LevelState { value: 25, muted: false })
        );

        let all_bad = temp_dir("all-bad");
        let broken = all_bad.join("00-broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("brightness"), "nope\n").unwrap();
        std::fs::write(broken.join("max_brightness"), "100\n").unwrap();
        assert_eq!(sysfs_backlight_in(&all_bad), None);
        assert_eq!(sysfs_backlight_in(&all_bad.join("does-not-exist")), None);

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&all_bad);
    }
}
