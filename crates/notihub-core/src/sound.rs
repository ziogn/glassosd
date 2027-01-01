// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Notification/OSD sound selection and file resolution.
//!
//! This mirrors the C++ `SoundPlayer` policy without launching processes:
//! the daemon decides *what* to play (name, file, rate limit) and performs
//! the spawn itself. Existence checks, environment and player lookup are
//! injectable so the policy can be unit-tested without a sound theme.

use crate::notification::{Notification, Urgency};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Sound name table from the freedesktop sound naming spec, matching the C++
/// `SoundPlayer::nameFor`. Categories outrank urgency; low urgency is silent.
pub fn name_for(category: &str, urgency: Urgency) -> String {
    let c = category.to_lowercase();
    if c.starts_with("im") {
        return "message-new-instant".to_string();
    }
    if c.starts_with("email") {
        return "message".to_string();
    }
    match c.as_str() {
        "device.added" => return "device-added".to_string(),
        "device.removed" => return "device-removed".to_string(),
        "network.connected" => return "network-connectivity-established".to_string(),
        "network.disconnected" => return "network-connectivity-lost".to_string(),
        "transfer.complete" => return "complete".to_string(),
        "transfer.error" => return "dialog-error".to_string(),
        _ => {}
    }
    match urgency {
        Urgency::Critical => "dialog-warning".to_string(),
        Urgency::Normal => "message".to_string(),
        Urgency::Low => String::new(),
    }
}

/// Integer-urgency variant used by wire/portal conversion code.
pub fn name_for_int(category: &str, urgency: i32) -> String {
    let urgency = match urgency {
        2 => Urgency::Critical,
        1 => Urgency::Normal,
        _ => Urgency::Low,
    };
    name_for(category, urgency)
}

/// Which sound name (if any) a notification should emit when it is inserted.
///
/// `sound == "none"` is explicit silence; any other non-empty value is an
/// explicit override (theme name or path); otherwise category/urgency decide.
pub fn notification_sound_name(n: &Notification) -> Option<String> {
    if n.sound == "none" {
        return None;
    }
    if !n.sound.is_empty() {
        return Some(n.sound.clone());
    }
    let name = name_for(&n.category, n.urgency);
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Default volume-sound burst window in milliseconds.
pub const DEFAULT_QUIET_MS: i64 = 350;

/// Collapses a run of volume-adjustment events into one sound after quiet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BurstGate {
    quiet_ms: i64,
    active: bool,
    last_ms: i64,
}

impl BurstGate {
    pub fn new(quiet_ms: i64) -> Self {
        Self { quiet_ms: quiet_ms.max(0), active: false, last_ms: 0 }
    }

    pub fn quiet_ms(&self) -> i64 {
        self.quiet_ms
    }

    /// Change the quiet window in place, keeping any in-flight burst state.
    pub fn set_quiet_ms(&mut self, quiet_ms: i64) {
        self.quiet_ms = quiet_ms.max(0);
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Record a volume step at `now_ms`; postpones the owed sound.
    pub fn event(&mut self, now_ms: i64) {
        self.active = true;
        self.last_ms = now_ms;
    }

    /// Returns true exactly once when the run has been quiet for the window.
    pub fn finish(&mut self, now_ms: i64) -> bool {
        if !self.active || now_ms - self.last_ms < self.quiet_ms {
            return false;
        }
        self.active = false;
        true
    }

    /// Drop any owed volume sound (OSD disabled or silenced, #25).
    pub fn cancel(&mut self) {
        self.active = false;
    }

    /// Milliseconds still to wait before the owed sound may fire.
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        if !self.active {
            return 0;
        }
        (self.quiet_ms - (now_ms - self.last_ms)).max(0)
    }
}

impl Default for BurstGate {
    fn default() -> Self {
        Self::new(DEFAULT_QUIET_MS)
    }
}

/// Command-line arguments for a player executable (C++ `playerArgs`).
///
/// Every player is told to leave the PipeWire graph quantum and rate alone.
pub fn player_args(tool: &str, name: &str, file: &str) -> Vec<String> {
    let lock_q = "--property=node.lock-quantum=true".to_string();
    let lock_r = "--property=node.lock-rate=true".to_string();
    if tool.ends_with("canberra-gtk-play") {
        let mut args = vec![lock_q, lock_r];
        if file.is_empty() {
            args.push("-i".to_string());
            args.push(name.to_string());
        } else {
            args.push("-f".to_string());
            args.push(file.to_string());
        }
        return args;
    }
    if tool.ends_with("paplay") {
        return vec![lock_q, lock_r, file.to_string()];
    }
    vec![
        "-P".to_string(),
        "{ node.lock-quantum = true node.lock-rate = true }".to_string(),
        file.to_string(),
    ]
}

/// Player lookup order, matching `resolvePlayerExe`.
pub const PLAYER_TOOLS: [&str; 3] = ["canberra-gtk-play", "paplay", "pw-play"];

/// Caches the first player executable found; an empty cache is retried so
/// installing a player while the daemon runs can take effect.
#[derive(Debug, Default, Clone)]
pub struct PlayerCache {
    exe: Option<String>,
}

impl PlayerCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn exe(&self) -> Option<&str> {
        self.exe.as_deref()
    }

    /// Resolve using an injected `lookup(tool) -> Option<executable>` so tests
    /// do not touch the real PATH.
    pub fn resolve_with<F>(&mut self, mut lookup: F) -> Option<String>
    where
        F: FnMut(&str) -> Option<String>,
    {
        if self.exe.is_none() {
            for tool in PLAYER_TOOLS {
                if let Some(found) = lookup(tool) {
                    self.exe = Some(found);
                    break;
                }
            }
        }
        self.exe.clone()
    }

    /// Resolve against the real PATH and executable bit.
    pub fn resolve(&mut self) -> Option<String> {
        self.resolve_with(|tool| resolve_player_exe_in(&tool, std::env::var("PATH").ok().as_deref()))
    }
}

fn is_executable_file(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => {
            if !meta.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                return meta.permissions().mode() & 0o111 != 0;
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        Err(_) => false,
    }
}

/// Find `tool` on a PATH-like string; returns the full path as a String.
pub fn resolve_player_exe_in(tool: &str, path_env: Option<&str>) -> Option<String> {
    let path_env = path_env?;
    for dir in path_env.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(tool);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// Settings for the sound gate; defaults match the C++ SoundPlayer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundSettings {
    pub notifications_enabled: bool,
    pub osd_enabled: bool,
    pub osd_sound: String,
    pub min_notification_gap_ms: i64,
    pub min_osd_gap_ms: i64,
    pub volume_quiet_ms: i64,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            osd_enabled: false,
            osd_sound: String::new(),
            min_notification_gap_ms: 400,
            min_osd_gap_ms: 60,
            volume_quiet_ms: DEFAULT_QUIET_MS,
        }
    }
}

/// Decision for an OSD sound event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsdAction {
    Ignore,
    Play { name: String },
    ScheduleVolume { delay_ms: i64 },
}

/// Result of a volume-gate timer firing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeOutcome {
    /// Nothing is owed.
    NotDue,
    /// Fired early; re-arm the timer for this many milliseconds.
    Wait { delay_ms: i64 },
    /// Play this sound now.
    Play { name: String },
}

/// Rate limiting and volume burst state (the pure part of SoundPlayer).
#[derive(Debug, Clone)]
pub struct SoundGate {
    settings: SoundSettings,
    pub last_notification_ms: Option<i64>,
    pub last_osd_ms: Option<i64>,
    volume_gate: BurstGate,
}

impl SoundGate {
    pub fn new(settings: SoundSettings) -> Self {
        let volume_gate = BurstGate::new(settings.volume_quiet_ms);
        Self { settings, last_notification_ms: None, last_osd_ms: None, volume_gate }
    }

    pub fn volume_gate(&self) -> &BurstGate {
        &self.volume_gate
    }

    pub fn settings(&self) -> &SoundSettings {
        &self.settings
    }

    /// Replace the settings at runtime; the volume quiet window takes effect
    /// immediately without discarding an in-flight volume burst.
    pub fn set_settings(&mut self, settings: SoundSettings) {
        self.settings = settings;
        self.volume_gate.set_quiet_ms(self.settings.volume_quiet_ms);
    }

    /// Update only the volume quiet window (hot-reload path).
    pub fn set_quiet_ms(&mut self, quiet_ms: i64) {
        self.settings.volume_quiet_ms = quiet_ms.max(0);
        self.volume_gate.set_quiet_ms(self.settings.volume_quiet_ms);
    }

    pub fn notification_allowed(&self, now_ms: i64) -> bool {
        self.settings.notifications_enabled
            && self
                .last_notification_ms
                .map_or(true, |last| now_ms - last >= self.settings.min_notification_gap_ms)
    }

    pub fn osd_allowed(&self, now_ms: i64) -> bool {
        self.settings.osd_enabled
            && self
                .last_osd_ms
                .map_or(true, |last| now_ms - last >= self.settings.min_osd_gap_ms)
    }

    /// Decide a notification sound and, when it may play, record the attempt.
    pub fn request_notification(&mut self, name: &str, now_ms: i64) -> Option<String> {
        if name.is_empty() || !self.notification_allowed(now_ms) {
            return None;
        }
        self.last_notification_ms = Some(now_ms);
        Some(name.to_string())
    }

    /// Record a successful notification playback (for callers that spawn
    /// first and only then mark the lease used).
    pub fn mark_notification_played(&mut self, now_ms: i64) {
        self.last_notification_ms = Some(now_ms);
    }

    /// Handle an OSD sound event. Volume adjustments go through the burst
    /// gate and play once, after the adjustment is over.
    pub fn on_osd_event(&mut self, name: &str, now_ms: i64) -> OsdAction {
        if !self.settings.osd_enabled || name.is_empty() {
            return OsdAction::Ignore;
        }
        if name == "audio-volume-change" {
            self.volume_gate.event(now_ms);
            return OsdAction::ScheduleVolume { delay_ms: self.volume_gate.quiet_ms() };
        }
        if !self.osd_allowed(now_ms) {
            return OsdAction::Ignore;
        }
        self.last_osd_ms = Some(now_ms);
        OsdAction::Play { name: name.to_string() }
    }

    /// Mark an OSD sound as played after successful playback.
    pub fn mark_osd_played(&mut self, now_ms: i64) {
        self.last_osd_ms = Some(now_ms);
    }

    /// The configured or default volume-change sound name.
    pub fn volume_sound_name(&self) -> String {
        if self.settings.osd_sound.is_empty() {
            "audio-volume-change".to_string()
        } else {
            self.settings.osd_sound.clone()
        }
    }

    /// Volume timers re-arm on every step; when the timer fires, either ask
    /// for a re-arm (fired early) or play the owed sound exactly once.
    pub fn volume_timer_fired(&mut self, now_ms: i64) -> VolumeOutcome {
        // OSD settings may have changed after the burst was scheduled: re-check
        // at firing time and drop the owed sound instead of playing it.
        if !self.settings.osd_enabled || self.settings.osd_sound == "none" {
            self.volume_gate.cancel();
            return VolumeOutcome::NotDue;
        }
        if !self.volume_gate.is_active() {
            return VolumeOutcome::NotDue;
        }
        let left = self.volume_gate.remaining_ms(now_ms);
        if left > 0 {
            return VolumeOutcome::Wait { delay_ms: left };
        }
        // Share the ordinary OSD throttle: a volume sound must also respect
        // min_osd_gap since the last OSD sound played (#29).
        let gap_wait = self
            .last_osd_ms
            .map_or(0, |last| self.settings.min_osd_gap_ms - (now_ms - last));
        if gap_wait > 0 {
            return VolumeOutcome::Wait { delay_ms: gap_wait };
        }
        if self.volume_gate.finish(now_ms) {
            self.last_osd_ms = Some(now_ms);
            VolumeOutcome::Play { name: self.volume_sound_name() }
        } else {
            VolumeOutcome::NotDue
        }
    }
}

impl Default for SoundGate {
    fn default() -> Self {
        Self::new(SoundSettings::default())
    }
}

/// Default XDG data directories (XDG_DATA_HOME then XDG_DATA_DIRS).
pub fn default_data_dirs() -> (Option<PathBuf>, Vec<PathBuf>) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".local/share")));
    let data_dirs: Vec<PathBuf> = match std::env::var("XDG_DATA_DIRS") {
        Ok(value) if !value.is_empty() => {
            value.split(':').filter(|s| !s.is_empty()).map(PathBuf::from).collect()
        }
        _ => vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")],
    };
    (data_home, data_dirs)
}

/// Candidate file paths for a sound *name*, most specific first: the notiHub
/// directories, then the freedesktop stereo theme path exactly as C++.
pub fn sound_file_candidates(name: &str, data_home: Option<&Path>, data_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut bases: Vec<&Path> = Vec::new();
    if let Some(home) = data_home {
        bases.push(home);
    }
    for dir in data_dirs {
        bases.push(dir.as_path());
    }
    for base in bases {
        out.push(base.join("notihub/sounds").join(format!("{name}.oga")));
        out.push(base.join("notihub/sounds").join(format!("{name}.ogg")));
        out.push(base.join("sounds/freedesktop/stereo").join(format!("{name}.oga")));
    }
    out
}

/// Names that would escape the sound directories or are otherwise unusable.
fn safe_sound_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.chars().any(|c| c.is_control())
}

/// Resolve a direct path (`/...` or `~/...`) the way SoundPlayer does.
pub fn sound_path(name: &str, home: Option<&Path>) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name));
    }
    if let Some(rest) = name.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    None
}

/// Resolve a sound name/path with an injected existence predicate.
pub fn resolve_sound_file_with(
    name: &str,
    home: Option<&Path>,
    data_home: Option<&Path>,
    data_dirs: &[PathBuf],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(path) = sound_path(name, home) {
        return if exists(&path) { Some(path) } else { None };
    }
    if !safe_sound_name(name) {
        return None;
    }
    for candidate in sound_file_candidates(name, data_home, data_dirs) {
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Resolve against the real filesystem and environment.
pub fn resolve_sound_file(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let (data_home, data_dirs) = default_data_dirs();
    resolve_sound_file_with(
        name,
        home.as_deref(),
        data_home.as_deref(),
        &data_dirs,
        &|path| path.exists(),
    )
}

/// Caches only successful sound-file lookups (same policy as C++).
#[derive(Debug, Default, Clone)]
pub struct SoundFileResolver {
    cache: HashMap<String, PathBuf>,
}

impl SoundFileResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cached(&self, name: &str) -> Option<&PathBuf> {
        self.cache.get(name)
    }

    pub fn resolve_with(
        &mut self,
        name: &str,
        home: Option<&Path>,
        data_home: Option<&Path>,
        data_dirs: &[PathBuf],
        exists: &dyn Fn(&Path) -> bool,
    ) -> Option<PathBuf> {
        if let Some(hit) = self.cache.get(name) {
            return Some(hit.clone());
        }
        let resolved = resolve_sound_file_with(name, home, data_home, data_dirs, exists)?;
        self.cache.insert(name.to_string(), resolved.clone());
        Some(resolved)
    }

    pub fn resolve(&mut self, name: &str) -> Option<PathBuf> {
        if let Some(hit) = self.cache.get(name) {
            return Some(hit.clone());
        }
        let resolved = resolve_sound_file(name)?;
        self.cache.insert(name.to_string(), resolved.clone());
        Some(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_table_matches_cpp() {
        assert_eq!(name_for("im", Urgency::Normal), "message-new-instant");
        assert_eq!(name_for("im.received", Urgency::Normal), "message-new-instant");
        assert_eq!(name_for("email", Urgency::Normal), "message");
        assert_eq!(name_for("email.arrived", Urgency::Normal), "message");
        assert_eq!(name_for("device.added", Urgency::Normal), "device-added");
        assert_eq!(name_for("device.removed", Urgency::Normal), "device-removed");
        assert_eq!(name_for("network.connected", Urgency::Normal), "network-connectivity-established");
        assert_eq!(name_for("network.disconnected", Urgency::Normal), "network-connectivity-lost");
        assert_eq!(name_for("transfer.complete", Urgency::Normal), "complete");
        assert_eq!(name_for("transfer.error", Urgency::Normal), "dialog-error");
        assert_eq!(name_for("IM.Received", Urgency::Normal), "message-new-instant");
        assert_eq!(name_for("transfer.complete", Urgency::Critical), "complete");
        assert_eq!(name_for("", Urgency::Critical), "dialog-warning");
        assert_eq!(name_for("", Urgency::Normal), "message");
        assert_eq!(name_for("x-vendor.thing", Urgency::Normal), "message");
        assert_eq!(name_for("", Urgency::Low), "");
        assert_eq!(name_for("x-vendor.thing", Urgency::Low), "");
    }

    #[test]
    fn notification_sound_override_and_silence() {
        let mut n = Notification::new("app", "sum");
        n.urgency = Urgency::Normal;
        assert_eq!(notification_sound_name(&n), Some("message".to_string()));
        n.sound = "none".into();
        assert_eq!(notification_sound_name(&n), None);
        n.sound = "bell".into();
        assert_eq!(notification_sound_name(&n), Some("bell".to_string()));
        n.sound.clear();
        n.urgency = Urgency::Low;
        assert_eq!(notification_sound_name(&n), None);
    }

    #[test]
    fn burst_gate_single_tap_and_held_key() {
        let mut g = BurstGate::new(500);
        g.event(1000);
        assert!(!g.finish(1200));
        assert!(g.finish(1500));
        assert!(!g.finish(2000));

        let mut g = BurstGate::new(500);
        let mut t = 1000;
        for _ in 0..26 {
            g.event(t);
            assert!(!g.finish(t));
            t += 40;
        }
        let last = t - 40;
        assert!(!g.finish(last + 300));
        assert!(g.finish(last + 500));
        assert!(!g.finish(last + 1200));
    }

    #[test]
    fn burst_gate_slow_swipe_is_one_sound() {
        let mut g = BurstGate::new(500);
        let mut sounded = 0;
        for t in [1000, 1100, 1400, 1700, 1800] {
            if g.finish(t) {
                sounded += 1;
            }
            g.event(t);
        }
        assert!(g.finish(2300));
        assert_eq!(sounded, 0);

        let mut g = BurstGate::default();
        assert!(g.quiet_ms() > 300 && g.quiet_ms() <= 400);
        let mut sounded = 0;
        for t in [1000, 1100, 1400, 1700, 1800] {
            if g.finish(t) {
                sounded += 1;
            }
            g.event(t);
        }
        assert_eq!(sounded, 0);
        assert!(g.finish(1800 + g.quiet_ms()));
    }

    #[test]
    fn burst_gate_early_timer_reports_remaining() {
        let mut g = BurstGate::new(500);
        g.event(1000);
        g.event(1040);
        assert!(!g.finish(1515));
        assert_eq!(g.remaining_ms(1515), 25);
        assert_eq!(g.remaining_ms(1540), 0);
        assert!(g.finish(1540));
        assert_eq!(g.remaining_ms(5700), 0);
    }

    #[test]
    fn burst_gate_measured_from_latest_step_and_separate_runs() {
        let mut g = BurstGate::new(500);
        for t in [1000, 1300, 1600, 1900] {
            g.event(t);
        }
        assert!(!g.finish(2300));
        assert!(g.finish(2400));
        g.event(3000);
        assert!(!g.finish(3100));
        assert!(g.finish(3500));
    }

    #[test]
    fn player_args_lock_quantum_and_pass_name_or_file() {
        for (tool, lock) in [
            ("canberra-gtk-play", "--property=node.lock-quantum=true"),
            ("paplay", "--property=node.lock-quantum=true"),
            ("pw-play", "node.lock-quantum = true"),
        ] {
            let args = player_args(tool, "audio-volume-change", "/tmp/x.oga");
            assert!(args.iter().any(|a| a.contains(lock)), "{tool}: {args:?}");
        }
        let name = "message-new-instant";
        let file = "/usr/share/sounds/x.oga";
        assert!(player_args("canberra-gtk-play", name, "").contains(&name.to_string()));
        assert!(player_args("canberra-gtk-play", name, file).contains(&file.to_string()));
        assert!(player_args("paplay", name, file).contains(&file.to_string()));
        assert!(player_args("pw-play", name, file).contains(&file.to_string()));
    }

    #[test]
    fn defaults_match_cpp() {
        let s = SoundSettings::default();
        assert!(s.notifications_enabled);
        assert!(!s.osd_enabled);
        assert_eq!(s.min_notification_gap_ms, 400);
        assert_eq!(s.min_osd_gap_ms, 60);
        assert_eq!(s.volume_quiet_ms, 350);
    }

    #[test]
    fn player_cache_resolves_once_and_retries_empty() {
        let mut cache = PlayerCache::new();
        let mut calls = Vec::new();
        let found = cache.resolve_with(|tool| {
            calls.push(tool.to_string());
            match tool {
                "paplay" => Some("/usr/bin/paplay".to_string()),
                _ => None,
            }
        });
        assert_eq!(found.as_deref(), Some("/usr/bin/paplay"));
        assert_eq!(calls, vec!["canberra-gtk-play", "paplay"]);
        cache.resolve_with(|_| panic!("cached lookup should not run"));
        assert_eq!(cache.exe(), Some("/usr/bin/paplay"));

        let mut empty = PlayerCache::new();
        assert_eq!(empty.resolve_with(|_| None), None);
        assert_eq!(
            empty.resolve_with(|tool| (tool == "pw-play").then(|| "/bin/pw-play".to_string())),
            Some("/bin/pw-play".to_string())
        );
    }

    #[test]
    fn sound_paths_search_notihub_then_xdg_theme() {
        let data_home = PathBuf::from("/home/u/.local/share");
        let data_dirs = vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")];
        let candidates = sound_file_candidates("message", Some(&data_home), &data_dirs);
        assert_eq!(candidates[0], PathBuf::from("/home/u/.local/share/notihub/sounds/message.oga"));
        assert!(candidates.contains(&PathBuf::from("/home/u/.local/share/sounds/freedesktop/stereo/message.oga")));
        assert!(candidates.contains(&PathBuf::from("/usr/share/notihub/sounds/message.oga")));
        assert!(candidates.contains(&PathBuf::from("/usr/share/sounds/freedesktop/stereo/message.oga")));

        let wanted = PathBuf::from("/usr/share/notihub/sounds/message.oga");
        let exists = |p: &Path| p == wanted;
        let resolved = resolve_sound_file_with("message", None, Some(&data_home), &data_dirs, &exists);
        assert_eq!(resolved, Some(wanted));
        assert_eq!(
            resolve_sound_file_with("message", None, Some(&data_home), &data_dirs, &|_| false),
            None
        );
    }

    #[test]
    fn direct_and_tilde_paths_and_traversal_rejected() {
        let home = PathBuf::from("/home/u");
        let exists = |p: &Path| p == Path::new("/tmp/x.oga") || p == Path::new("/home/u/x.oga");
        assert_eq!(
            resolve_sound_file_with("/tmp/x.oga", Some(&home), None, &[], &exists),
            Some(PathBuf::from("/tmp/x.oga"))
        );
        assert_eq!(
            resolve_sound_file_with("~/x.oga", Some(&home), None, &[], &exists),
            Some(PathBuf::from("/home/u/x.oga"))
        );
        assert_eq!(resolve_sound_file_with("/tmp/missing.oga", Some(&home), None, &[], &exists), None);
        assert_eq!(resolve_sound_file_with("../evil", Some(&home), None, &[PathBuf::from("/usr/share")], &|_| true), None);
        assert_eq!(resolve_sound_file_with("a/b", Some(&home), None, &[PathBuf::from("/usr/share")], &|_| true), None);
    }

    #[test]
    fn sound_file_resolver_caches_hits_only() {
        let mut resolver = SoundFileResolver::new();
        let data_home = PathBuf::from("/data");
        let wanted = PathBuf::from("/data/notihub/sounds/message.oga");
        let checks = std::cell::Cell::new(0u32);
        let wanted_ref = wanted.clone();
        let exists = |p: &Path| {
            checks.set(checks.get() + 1);
            p == wanted_ref
        };
        assert_eq!(resolver.resolve_with("message", None, Some(&data_home), &[], &exists), Some(wanted.clone()));
        let first_checks = checks.get();
        assert_eq!(resolver.resolve_with("message", None, Some(&data_home), &[], &exists), Some(wanted));
        assert_eq!(checks.get(), first_checks);
        assert_eq!(resolver.resolve_with("missing", None, Some(&data_home), &[], &|_| false), None);
        assert_eq!(resolver.cached("missing"), None);
    }

    #[test]
    fn sound_gate_rate_limits_notifications_and_osd() {
        let mut gate = SoundGate::default();
        assert_eq!(gate.request_notification("message", 1000), Some("message".to_string()));
        assert_eq!(gate.request_notification("message", 1300), None);
        assert_eq!(gate.request_notification("message", 1400), Some("message".to_string()));
        let mut settings = gate.settings().clone();
        settings.notifications_enabled = false;
        gate.set_settings(settings);
        assert_eq!(gate.request_notification("message", 5000), None);

        let mut gate = SoundGate::default();
        assert_eq!(gate.on_osd_event("bell", 1000), OsdAction::Ignore);
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);
        assert_eq!(gate.on_osd_event("bell", 1000), OsdAction::Play { name: "bell".into() });
        assert_eq!(gate.on_osd_event("bell", 1030), OsdAction::Ignore);
        assert_eq!(gate.on_osd_event("bell", 1060), OsdAction::Play { name: "bell".into() });
    }

    #[test]
    fn sound_gate_volume_burst_and_early_timer() {
        let mut gate = SoundGate::default();
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);
        assert_eq!(gate.on_osd_event("audio-volume-change", 1000), OsdAction::ScheduleVolume { delay_ms: 350 });
        assert_eq!(gate.on_osd_event("audio-volume-change", 1300), OsdAction::ScheduleVolume { delay_ms: 350 });
        assert_eq!(gate.volume_timer_fired(1640), VolumeOutcome::Wait { delay_ms: 10 });
        assert_eq!(gate.volume_timer_fired(1650), VolumeOutcome::Play { name: "audio-volume-change".into() });
        assert_eq!(gate.volume_timer_fired(2000), VolumeOutcome::NotDue);
        let mut settings = gate.settings().clone();
        settings.osd_sound = "custom".into();
        gate.set_settings(settings);
        assert_eq!(gate.volume_sound_name(), "custom");
    }

    #[test]
    fn sound_gate_hot_reload_applies_volume_quiet_ms() {
        let mut gate = SoundGate::default();
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);

        // A burst started under the default window keeps its state when the
        // configuration hot-reloads, but the new window governs timing.
        assert_eq!(
            gate.on_osd_event("audio-volume-change", 1000),
            OsdAction::ScheduleVolume { delay_ms: 350 }
        );
        let mut settings = gate.settings().clone();
        settings.volume_quiet_ms = 800;
        gate.set_settings(settings);
        assert_eq!(gate.volume_gate().quiet_ms(), 800);
        assert_eq!(gate.settings().volume_quiet_ms, 800);
        assert_eq!(gate.on_osd_event("audio-volume-change", 1100), OsdAction::ScheduleVolume { delay_ms: 800 });
        assert_eq!(gate.volume_timer_fired(1700), VolumeOutcome::Wait { delay_ms: 200 });
        assert_eq!(
            gate.volume_timer_fired(1900),
            VolumeOutcome::Play { name: "audio-volume-change".into() }
        );

        // set_quiet_ms updates the same state directly; negative values clamp.
        gate.set_quiet_ms(120);
        assert_eq!(gate.on_osd_event("audio-volume-change", 2000), OsdAction::ScheduleVolume { delay_ms: 120 });
        assert_eq!(gate.volume_timer_fired(2119), VolumeOutcome::Wait { delay_ms: 1 });
        assert_eq!(
            gate.volume_timer_fired(2120),
            VolumeOutcome::Play { name: "audio-volume-change".into() }
        );
        gate.set_quiet_ms(-50);
        assert_eq!(gate.settings().volume_quiet_ms, 0);
        assert_eq!(gate.volume_gate().quiet_ms(), 0);
    }

    #[test]
    fn sound_gate_volume_timer_rechecks_osd_enabled_and_sound() {
        let mut gate = SoundGate::default();
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);
        assert_eq!(
            gate.on_osd_event("audio-volume-change", 1000),
            OsdAction::ScheduleVolume { delay_ms: 350 }
        );
        let mut settings = gate.settings().clone();
        settings.osd_enabled = false;
        gate.set_settings(settings);
        assert_eq!(gate.volume_timer_fired(1350), VolumeOutcome::NotDue);
        assert!(!gate.volume_gate().is_active());
        // Re-enabling later must not revive the dropped burst.
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);
        assert_eq!(gate.volume_timer_fired(1400), VolumeOutcome::NotDue);

        let mut gate = SoundGate::default();
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        gate.set_settings(settings);
        assert_eq!(
            gate.on_osd_event("audio-volume-change", 1000),
            OsdAction::ScheduleVolume { delay_ms: 350 }
        );
        let mut settings = gate.settings().clone();
        settings.osd_sound = "none".into();
        gate.set_settings(settings);
        assert_eq!(gate.volume_timer_fired(1350), VolumeOutcome::NotDue);
        assert!(!gate.volume_gate().is_active());
        let mut settings = gate.settings().clone();
        settings.osd_sound.clear();
        gate.set_settings(settings);
        assert_eq!(gate.volume_timer_fired(1400), VolumeOutcome::NotDue);
    }

    #[test]
    fn sound_gate_volume_shares_osd_min_gap_and_last_osd() {
        let mut gate = SoundGate::default();
        let mut settings = gate.settings().clone();
        settings.osd_enabled = true;
        settings.min_osd_gap_ms = 100;
        gate.set_settings(settings);
        assert_eq!(
            gate.on_osd_event("audio-volume-change", 1000),
            OsdAction::ScheduleVolume { delay_ms: 350 }
        );
        // An ordinary OSD sound plays inside the volume burst window.
        assert_eq!(gate.on_osd_event("bell", 1320), OsdAction::Play { name: "bell".into() });
        // The volume sound is due at 1350 but must wait for the shared gap.
        assert_eq!(
            gate.volume_timer_fired(1350),
            VolumeOutcome::Wait { delay_ms: 70 }
        );
        assert_eq!(
            gate.volume_timer_fired(1419),
            VolumeOutcome::Wait { delay_ms: 1 }
        );
        assert_eq!(
            gate.volume_timer_fired(1420),
            VolumeOutcome::Play { name: "audio-volume-change".into() }
        );
        assert_eq!(gate.last_osd_ms, Some(1420));
        // And the volume sound updates the shared throttle for ordinary OSD.
        assert_eq!(gate.on_osd_event("bell", 1450), OsdAction::Ignore);
        assert_eq!(gate.on_osd_event("bell", 1520), OsdAction::Play { name: "bell".into() });
    }
}
