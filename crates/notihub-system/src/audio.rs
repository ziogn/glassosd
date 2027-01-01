// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio probes: WirePlumber (`wpctl`) first, PulseAudio (`pactl`) fallback.

use crate::LevelState;
use std::process::Command;

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parse `wpctl get-volume` ("Volume: 0.45" / "Volume: 0.45 [MUTED]").
pub fn parse_wpctl(text: &str) -> Option<LevelState> {
    let mut parts = text.split_whitespace();
    if parts.next()? != "Volume:" {
        return None;
    }
    let raw: f64 = parts.next()?.parse().ok()?;
    let muted = text.contains("[MUTED]");
    Some(LevelState {
        value: (raw * 100.0).round().clamp(0.0, 100.0) as i32,
        muted,
    })
}

/// Parse `pactl get-sink-volume` ("Volume: front-left: 33000 / 50% / ...").
pub fn parse_pactl_volume(text: &str) -> Option<i32> {
    let rest = &text[text.find(" / ")? + 3..];
    let pct = rest.split('%').next()?;
    Some(pct.trim().parse().ok()?)
}

/// Parse `pactl get-sink-mute` ("Mute: yes" / "Mute: no").
pub fn parse_pactl_mute(text: &str) -> Option<bool> {
    match text.trim().split_whitespace().nth(1)? {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn wpctl(device: &str) -> Option<LevelState> {
    parse_wpctl(&run("wpctl", &["get-volume", device])?)
}

fn pactl(source: bool) -> Option<LevelState> {
    let vol = if source {
        run("pactl", &["get-source-volume", "@DEFAULT_SOURCE@"])
    } else {
        run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
    };
    let mute = if source {
        run("pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])
    } else {
        run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
    };
    Some(LevelState {
        value: parse_pactl_volume(&vol?)?,
        muted: parse_pactl_mute(&mute?)?,
    })
}

pub fn volume() -> Option<LevelState> {
    wpctl("@DEFAULT_AUDIO_SINK@").or_else(|| pactl(false))
}

pub fn microphone() -> Option<LevelState> {
    wpctl("@DEFAULT_AUDIO_SOURCE@").or_else(|| pactl(true))
}

pub fn set_volume(value: i32) -> bool {
    let v = format!("{}%", value.clamp(0, 100));
    if run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &v]).is_some() {
        return true;
    }
    run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &v]).is_some()
}

pub fn set_microphone(value: i32) -> bool {
    let v = format!("{}%", value.clamp(0, 100));
    if run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &v]).is_some() {
        return true;
    }
    run("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &v]).is_some()
}

pub fn set_muted(source: bool, muted: bool) -> bool {
    let (device, flag) = if source {
        ("@DEFAULT_AUDIO_SOURCE@", "1")
    } else {
        ("@DEFAULT_AUDIO_SINK@", "1")
    };
    let wp = if muted { flag } else { "0" };
    if run("wpctl", &["set-mute", device, wp]).is_some() {
        return true;
    }
    let pa = if muted { "1" } else { "0" };
    if source {
        run("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", pa]).is_some()
    } else {
        run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", pa]).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wpctl_volume_and_mute() {
        assert_eq!(parse_wpctl("Volume: 0.45\n"), Some(LevelState { value: 45, muted: false }));
        assert_eq!(parse_wpctl("Volume: 1.00 [MUTED]"), Some(LevelState { value: 100, muted: true }));
        assert_eq!(parse_wpctl("garbage"), None);
        assert_eq!(parse_wpctl("Volume: nope"), None);
    }

    #[test]
    fn pactl_volume_and_mute() {
        assert_eq!(parse_pactl_volume("Volume: front-left: 33000 / 50% / -18.00 dB, front-right: 33000 / 50%"), Some(50));
        assert_eq!(parse_pactl_mute("Mute: yes\n"), Some(true));
        assert_eq!(parse_pactl_mute("Mute: no\n"), Some(false));
        assert_eq!(parse_pactl_mute("what"), None);
    }
}
