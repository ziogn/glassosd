// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! File-operation progress: KJobViewer (KDE JobViewServerV2/JobViewV3) and
//! Unity LauncherEntry progress observation, ported from C++
//! JobViewMonitor/JobBridge. Observation uses a bus monitor connection; when
//! BecomeMonitor is refused (or no bus is available) the monitor degrades to
//! a no-op with a log line and everything else keeps working.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use notihub_core::i18n;
use notihub_core::notification::Notification;
use notihub_core::sound::PlayerCache;
use zbus::zvariant::{OwnedValue, Value};

use crate::handle::DaemonHandle;
use crate::state::Shared;
use crate::ui::UiEvent;
use crate::ui::UiJob;

const MAX_PENDING: usize = 64;
const MAX_JOBS: usize = 64;
const MAX_STRING: usize = 512;
const SHOW_AFTER_MS: i64 = 700;
const KILLED_JOB_ERROR: u32 = 1;

const REQUEST_RULE: &str = "type='method_call',interface='org.kde.JobViewServerV2',member='requestView'";
const JOB_RULE: &str = "type='method_call',interface='org.kde.JobViewV3'";
const LAUNCHER_RULE: &str =
    "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'";
const REPLY_RULE: &str = "type='method_return',sender='org.kde.JobViewServer'";
const NAME_RULE: &str =
    "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'";

const WANTED_KEYS: &[&str] = &[
    "title",
    "percent",
    "processedBytes",
    "totalBytes",
    "speed",
    "descriptionValue1",
    "descriptionValue2",
    "descriptionLabel1",
    "descriptionLabel2",
    "destUrl",
    "processedFiles",
    "totalFiles",
    "elapsedTime",
    "suspended",
    "infoMessage",
];

const LAUNCHER_KEYS: &[&str] = &["progress", "progress-visible", "proxied-for"];

/// Reduced property value (strings, numbers, booleans).
#[derive(Debug, Clone, PartialEq)]
pub enum JobProp {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl JobProp {
    fn as_i64(&self) -> Option<i64> {
        match self {
            JobProp::Int(i) => Some(*i),
            JobProp::Float(f) => Some(*f as i64),
            JobProp::Bool(b) => Some(*b as i64),
            JobProp::Str(s) => s.parse().ok(),
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            JobProp::Int(i) => Some(*i as f64),
            JobProp::Float(f) => Some(*f),
            JobProp::Bool(b) => Some(*b as i64 as f64),
            JobProp::Str(s) => s.parse().ok(),
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JobProp::Bool(b) => Some(*b),
            JobProp::Int(i) => Some(*i != 0),
            JobProp::Str(s) => match s.as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            },
            JobProp::Float(_) => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JobProp::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

fn convert_value(v: &Value<'_>) -> Option<JobProp> {
    match v {
        Value::Bool(b) => Some(JobProp::Bool(*b)),
        Value::U8(n) => Some(JobProp::Int(*n as i64)),
        Value::I16(n) => Some(JobProp::Int(*n as i64)),
        Value::U16(n) => Some(JobProp::Int(*n as i64)),
        Value::I32(n) => Some(JobProp::Int(*n as i64)),
        Value::U32(n) => Some(JobProp::Int(*n as i64)),
        Value::I64(n) => Some(JobProp::Int(*n)),
        Value::U64(n) => Some(JobProp::Int(*n as i64)),
        Value::F64(f) => Some(JobProp::Float(*f)),
        Value::Str(s) => Some(JobProp::Str(s.as_str().chars().take(MAX_STRING).collect())),
        Value::ObjectPath(s) => Some(JobProp::Str(s.to_string())),
        Value::Value(inner) => convert_value(inner),
        _ => None,
    }
}

fn read_props(map: &HashMap<String, OwnedValue>, wanted: &[&str]) -> BTreeMap<String, JobProp> {
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if wanted.iter().any(|w| *w == k) {
            if let Some(p) = convert_value(v) {
                out.insert(k.clone(), p);
            }
        }
    }
    out
}

/// Decoded monitor event, the same four messages C++ handles.
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    Started { path: String, app_id: String },
    Updated { path: String, props: BTreeMap<String, JobProp> },
    Ended { path: String, code: u32, message: String },
}

/// Testable job-view state tracker (no bus required).
#[derive(Debug, Default)]
pub struct JobTracker {
    pending: HashMap<(String, u32), String>,
    open: BTreeMap<String, JobView>,
    launcher: HashMap<String, f64>,
    owners: HashMap<String, String>,
    app_progress: bool,
}

#[derive(Debug, Clone)]
pub struct JobView {
    pub app_id: String,
    pub props: BTreeMap<String, JobProp>,
}

impl JobTracker {
    pub fn new(app_progress: bool) -> Self {
        Self {
            app_progress,
            ..Self::default()
        }
    }
    pub fn set_app_progress(&mut self, on: bool) {
        self.app_progress = on;
    }
    pub fn job(&self, path: &str) -> Option<&JobView> {
        self.open.get(path)
    }
    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    pub fn on_request_view(&mut self, caller: &str, serial: u32, app_id: &str) {
        if caller.is_empty() {
            return;
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.clear();
        }
        self.pending
            .insert((caller.to_string(), serial), app_id.chars().take(MAX_STRING).collect());
    }

    pub fn on_request_reply(
        &mut self,
        caller: &str,
        reply_serial: u32,
        path: &str,
    ) -> Option<JobEvent> {
        let key = (caller.to_string(), reply_serial);
        let app_id = self.pending.remove(&key)?;
        if self.open.len() >= MAX_JOBS {
            return None;
        }
        self.open.insert(
            path.to_string(),
            JobView {
                app_id: app_id.clone(),
                props: BTreeMap::new(),
            },
        );
        self.owners.insert(path.to_string(), caller.to_string());
        Some(JobEvent::Started {
            path: path.to_string(),
            app_id,
        })
    }

    pub fn on_update(
        &mut self,
        path: &str,
        raw: &HashMap<String, OwnedValue>,
    ) -> Option<JobEvent> {
        let job = self.open.get_mut(path)?;
        let props = read_props(raw, WANTED_KEYS);
        if props.is_empty() {
            return None;
        }
        for (k, v) in props {
            job.props.insert(k, v);
        }
        let snapshot = self.open.get(path)?.props.clone();
        Some(JobEvent::Updated {
            path: path.to_string(),
            props: snapshot,
        })
    }

    pub fn on_terminate(&mut self, path: &str, code: u32, message: &str) -> Option<JobEvent> {
        self.open.remove(path)?;
        self.owners.remove(path);
        let code = if code == 0 { 0 } else { code };
        Some(JobEvent::Ended {
            path: path.to_string(),
            code,
            message: message.to_string(),
        })
    }

    pub fn on_launcher_entry(
        &mut self,
        sender: &str,
        app_uri: &str,
        raw: &HashMap<String, OwnedValue>,
    ) -> Vec<JobEvent> {
        if !self.app_progress {
            return Vec::new();
        }
        let props = read_props(raw, LAUNCHER_KEYS);
        if props.contains_key("proxied-for") {
            return Vec::new();
        }
        if !props.contains_key("progress") && !props.contains_key("progress-visible") {
            return Vec::new();
        }
        let path = format!("launcher:{sender}:{app_uri}");
        let visible = props
            .get("progress-visible")
            .and_then(|p| p.as_bool())
            .unwrap_or_else(|| self.launcher.contains_key(&path));
        let last = self.launcher.get(&path).copied().unwrap_or(0.0);
        let fraction = props
            .get("progress")
            .and_then(|p| p.as_f64())
            .unwrap_or(last)
            .clamp(0.0, 1.0);
        let mut out = Vec::new();
        if !visible {
            if let Some(prev) = self.launcher.remove(&path) {
                let completed = prev >= 0.99;
                self.owners.remove(&path);
                if self.open.remove(&path).is_some() {
                    out.push(JobEvent::Ended {
                        path,
                        code: if completed { 0 } else { 1 },
                        message: String::new(),
                    });
                }
            }
            return out;
        }
        if !self.launcher.contains_key(&path) {
            if self.open.len() >= MAX_JOBS {
                return out;
            }
            let app_id = app_uri
                .trim_start_matches("application://")
                .trim_end_matches(".desktop")
                .to_string();
            self.open.insert(
                path.clone(),
                JobView {
                    app_id: app_id.clone(),
                    props: BTreeMap::new(),
                },
            );
            self.owners.insert(path.clone(), sender.to_string());
            out.push(JobEvent::Started {
                path: path.clone(),
                app_id,
            });
        }
        self.launcher.insert(path.clone(), fraction);
        let percent = (fraction * 100.0 + 0.5) as i64;
        if let Some(job) = self.open.get_mut(&path) {
            job.props.insert("percent".into(), JobProp::Int(percent));
            out.push(JobEvent::Updated {
                path: path.clone(),
                props: job.props.clone(),
            });
        }
        out
    }

    pub fn on_name_owner_changed(&mut self, name: &str, new_owner: &str) -> Vec<JobEvent> {
        if name.is_empty() || !new_owner.is_empty() {
            return Vec::new();
        }
        self.pending.retain(|(caller, _), _| caller != name);
        let owned: Vec<String> = self
            .owners
            .iter()
            .filter(|(_, owner)| owner.as_str() == name)
            .map(|(p, _)| p.clone())
            .collect();
        let mut out = Vec::new();
        for path in owned {
            self.owners.remove(&path);
            self.launcher.remove(&path);
            self.open.remove(&path);
            out.push(JobEvent::Ended {
                path,
                code: KILLED_JOB_ERROR,
                message: String::new(),
            });
        }
        out
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct BridgeJob {
    app_id: String,
    props: BTreeMap<String, JobProp>,
    started_ms: i64,
    notification_id: u32,
    dismissed: bool,
    dirty: bool,
    smooth_speed: f64,
    /// A terminal update that could not be published yet (quiet/locked), kept
    /// so the final card is retried instead of lost (review #4).
    pending_final: Option<(u32, String)>,
}

fn prop_str(props: &BTreeMap<String, JobProp>, key: &str) -> String {
    props
        .get(key)
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .to_string()
}

fn prop_i64(props: &BTreeMap<String, JobProp>, key: &str) -> i64 {
    props.get(key).and_then(|p| p.as_i64()).unwrap_or(0)
}

fn leaf_name(value: &str) -> String {
    if value.starts_with('/') {
        return value.rsplit('/').next().unwrap_or(value).to_string();
    }
    if let Some(pos) = value.find("://") {
        let rest = &value[pos + 3..];
        let name = rest.rsplit('/').next().unwrap_or("");
        if !name.is_empty() {
            return name.to_string();
        }
    }
    value.to_string()
}

fn short_name(name: &str) -> String {
    const KEEP: usize = 34;
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= KEEP {
        return name.to_string();
    }
    let tail = KEEP / 3;
    let head: String = chars[..KEEP - tail - 1].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{head}…{end}")
}

fn size_text(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = b;
    let mut idx = 0;
    while value >= 1024.0 && idx + 1 < units.len() {
        value /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{} B", value as i64)
    } else {
        format!("{value:.1} {}", units[idx])
    }
}

fn progress_text(done: i64, total: i64) -> String {
    let a = size_text(done);
    let b = size_text(total);
    let unit_a = a.rsplit_once(' ').map(|(_, u)| u).unwrap_or("");
    let unit_b = b.rsplit_once(' ').map(|(_, u)| u).unwrap_or("");
    if !unit_a.is_empty() && unit_a == unit_b {
        let num_a = a.rsplit_once(' ').map(|(n, _)| n).unwrap_or(&a);
        format!("{num_a} of {b}")
    } else {
        format!("{a} of {b}")
    }
}

fn duration_text(seconds: i64) -> String {
    let s = seconds.max(1);
    if s < 60 {
        format!("{s} s")
    } else if s < 600 {
        format!("{} min {} s", s / 60, s % 60)
    } else if s < 3600 {
        format!("{} min", (s + 30) / 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    }
}

fn past_tense(title: &str) -> Option<&'static str> {
    let verb = title.split_whitespace().next().unwrap_or("");
    Some(match verb {
        "Copying" => "Copied",
        "Moving" => "Moved",
        "Deleting" => "Deleted",
        "Extracting" => "Extracted",
        "Compressing" => "Compressed",
        "Trashing" => "Moved to trash",
        "Restoring" => "Restored",
        "Downloading" => "Downloaded",
        "Uploading" => "Uploaded",
        _ => return None,
    })
}

fn dest_folder(props: &BTreeMap<String, JobProp>) -> String {
    let dest = prop_str(props, "destUrl");
    let path = dest.strip_prefix("file://").unwrap_or(&dest);
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    short_name(name)
}

fn percent_of(job: &BridgeJob) -> i32 {
    let mut percent = job
        .props
        .get("percent")
        .and_then(|p| p.as_i64())
        .unwrap_or(-1);
    let total = prop_i64(&job.props, "totalBytes");
    if percent < 0 && total > 0 {
        percent = prop_i64(&job.props, "processedBytes") * 100 / total;
    }
    percent.clamp(0, 100) as i32
}

fn seconds_left(job: &BridgeJob) -> i64 {
    let total = prop_i64(&job.props, "totalBytes");
    let done = prop_i64(&job.props, "processedBytes");
    let elapsed_ms = prop_i64(&job.props, "elapsedTime");
    let percent = prop_i64(&job.props, "percent");
    if elapsed_ms < 2000 || percent < 1 || percent >= 100 {
        return -1;
    }
    if total > done && done > 0 && job.smooth_speed > 0.0 {
        return ((total - done) as f64 / job.smooth_speed) as i64;
    }
    (elapsed_ms as f64 / 1000.0 * (100 - percent) as f64 / percent as f64) as i64
}

fn running_summary(job: &BridgeJob) -> String {
    let title = prop_str(&job.props, "title");
    let verb = if title.is_empty() {
        "In progress".to_string()
    } else {
        title
    };
    let folder = dest_folder(&job.props);
    if folder.is_empty() {
        verb
    } else {
        format!("{verb} to {folder}")
    }
}

fn running_body(job: &BridgeJob) -> String {
    let mut lines = Vec::new();
    let name = short_name(&leaf_name(&prop_str(&job.props, "descriptionValue1")));
    if !name.is_empty() {
        lines.push(notihub_core::markup::escape_html(&name));
    }
    let total = prop_i64(&job.props, "totalBytes");
    let done = prop_i64(&job.props, "processedBytes");
    let files = prop_i64(&job.props, "processedFiles");
    let total_files = prop_i64(&job.props, "totalFiles");
    let mut how = vec![format!("{}%", percent_of(job))];
    if total > 0 {
        how.push(progress_text(done, total));
    } else if files > 0 && total_files > 0 {
        how.push(format!("{files} of {total_files} files"));
    } else if done > 0 {
        how.push(size_text(done));
    }
    lines.push(how.join(" · "));
    let mut pace = Vec::new();
    if job.smooth_speed > 0.0 {
        pace.push(format!("{}/s", size_text(job.smooth_speed as i64)));
    }
    let left = seconds_left(job);
    if left >= 0 {
        pace.push(format!("{} left", duration_text(left)));
    }
    if !pace.is_empty() {
        lines.push(pace.join(" · "));
    }
    lines.join("<br>")
}

fn finished_summary(job: &BridgeJob) -> String {
    let title = prop_str(&job.props, "title");
    let folder = dest_folder(&job.props);
    match past_tense(&title) {
        Some(past) => {
            if folder.is_empty() {
                past.to_string()
            } else {
                format!("{past} to {folder}")
            }
        }
        None => {
            if title.is_empty() {
                "Finished".to_string()
            } else {
                format!("Finished: {title}")
            }
        }
    }
}

fn finished_body(job: &BridgeJob) -> String {
    let files = if prop_i64(&job.props, "totalFiles") > 0 {
        prop_i64(&job.props, "totalFiles")
    } else {
        prop_i64(&job.props, "processedFiles")
    };
    let mut bytes = prop_i64(&job.props, "totalBytes");
    if bytes <= 0 {
        bytes = prop_i64(&job.props, "processedBytes");
    }
    let elapsed_ms = prop_i64(&job.props, "elapsedTime");
    let mut what = Vec::new();
    if files > 0 {
        what.push(if files == 1 {
            "1 file".to_string()
        } else {
            format!("{files} files")
        });
    }
    if bytes > 0 {
        what.push(size_text(bytes));
    }
    let mut lines = Vec::new();
    if !what.is_empty() {
        lines.push(what.join(" · "));
    }
    if elapsed_ms >= 1000 {
        lines.push(format!("took {}", duration_text((elapsed_ms + 500) / 1000)));
    }
    lines.join("<br>")
}

fn present(
    shared: &Arc<Shared>,
    handle: &DaemonHandle,
    path: &str,
    job: &mut BridgeJob,
    final_: bool,
    code: u32,
    message: &str,
) -> bool {
    let mut summary = running_summary(job);
    let mut body = if final_ { String::new() } else { running_body(job) };
    let mut percent = percent_of(job);
    let mut category = "transfer".to_string();
    let mut timeout_ms: i64 = 0;
    if final_ {
        if code == 0 {
            percent = 100;
            summary = finished_summary(job);
            body = finished_body(job);
            category = "transfer.complete".into();
            timeout_ms = 4000;
        } else {
            let title = prop_str(&job.props, "title");
            summary = if title.is_empty() {
                i18n::tr(notihub_core::i18n::Language::System, "File operation failed")
            } else {
                format!("{title} failed")
            };
            body = if message.is_empty() {
                "It did not finish.".to_string()
            } else {
                notihub_core::markup::escape_html(message)
            };
            category = "transfer.error".into();
            timeout_ms = -1;
        }
    }
    let mut n = Notification {
        id: job.notification_id,
        desktop_entry: job.app_id.clone(),
        summary,
        body,
        category,
        timeout_ms,
        transient_hint: true,
        ..Notification::default()
    };
    if !final_ || code == 0 {
        n.progress_value = percent;
    }
    // Do not call deliver while Do-Not-Disturb / inhibit / busy quiet or a
    // locked Hide privacy rule would reject the notification: retrying every
    // 250ms would thrash the model and broadcast pointless events (#4).
    let suppressed = {
        let st = shared.state.lock().unwrap();
        st.model.is_quiet()
            || (st.model.screen_locked()
                && st.model.effective_lock_privacy(&n)
                    == notihub_core::notification::LockPrivacy::Hide)
    };
    if suppressed {
        job.dirty = true;
        return false;
    }
    // deliver_checked resolves the desktop entry outside the state lock and
    // confirms liveness while still holding it, so present cannot race a
    // concurrent close/dismiss (reviews #4/#5/#14).
    let (id, live) = shared.deliver_checked(n);
    if live {
        job.notification_id = id;
        job.dirty = false;
    } else {
        job.notification_id = 0;
        job.dirty = true;
    }
    let ui = UiJob {
        path: path.to_string(),
        app_id: job.app_id.clone(),
        summary: running_summary(job),
        body: if final_ && code != 0 {
            message.to_string()
        } else {
            String::new()
        },
        percent,
    };
    if final_ && live {
        handle.remove_job(path);
    } else if !final_ {
        handle.update_job(ui);
    }
    live
}

fn apply_event(
    shared: &Arc<Shared>,
    handle: &DaemonHandle,
    jobs: &mut HashMap<String, BridgeJob>,
    event: JobEvent,
) {
    match event {
        JobEvent::Started { path, app_id } => {
            jobs.insert(
                path,
                BridgeJob {
                    app_id,
                    props: BTreeMap::new(),
                    started_ms: now_ms(),
                    notification_id: 0,
                    dismissed: false,
                    dirty: false,
                    smooth_speed: 0.0,
                    pending_final: None,
                },
            );
        }
        JobEvent::Updated { path, props } => {
            if let Some(job) = jobs.get_mut(&path) {
                let speed = props.get("speed").and_then(|p| p.as_f64()).unwrap_or(0.0);
                for (k, v) in props {
                    job.props.insert(k, v);
                }
                if speed > 0.0 {
                    job.smooth_speed = if job.smooth_speed > 0.0 {
                        job.smooth_speed * 0.8 + speed * 0.2
                    } else {
                        speed
                    };
                }
                job.dirty = true;
            }
        }
        JobEvent::Ended {
            path,
            code,
            message,
        } => {
            let Some(job) = jobs.get_mut(&path) else {
                return;
            };
            if job.dismissed {
                // #10: the user already dismissed the card, so the final
                // update must not re-present a notification, but the stale
                // UiJob entry still has to go away.
                handle.remove_job(&path);
                jobs.remove(&path);
                return;
            }
            let shown = job.notification_id != 0;
            if code == KILLED_JOB_ERROR {
                if shown {
                    shared.mutate(|_s, st, _o, _snd| {
                        st.model.close_id(
                            job.notification_id,
                            notihub_core::notification::CloseReason::Closed,
                            now_ms(),
                        );
                    });
                }
                handle.remove_job(&path);
                jobs.remove(&path);
                return;
            }
            if !shown && code == 0 {
                handle.remove_job(&path);
                jobs.remove(&path);
                return;
            }
            // Keep the job in the map until the final card is actually
            // published; during quiet/lock the retry is deferred to flush (#4).
            job.pending_final = Some((code, message.clone()));
            job.dirty = true;
            if present(shared, handle, &path, job, true, code, &message) {
                jobs.remove(&path);
            }
        }
    }
}

fn flush(shared: &Arc<Shared>, handle: &DaemonHandle, jobs: &mut HashMap<String, BridgeJob>) {
    let now = now_ms();
    let paths: Vec<String> = jobs.keys().cloned().collect();
    for path in paths {
        let Some(job) = jobs.get_mut(&path) else {
            continue;
        };
        if job.dismissed {
            continue;
        }
        if let Some((code, message)) = job.pending_final.clone() {
            job.dirty = true;
            if present(shared, handle, &path, job, true, code, &message) {
                jobs.remove(&path);
            }
            continue;
        }
        if !job.dirty || now - job.started_ms < SHOW_AFTER_MS {
            continue;
        }
        if shared.state.lock().unwrap().model.is_quiet() {
            // Pause retries during Do-Not-Disturb / inhibit / busy quiet (#4).
            continue;
        }
        present(shared, handle, &path, job, false, 0, "");
    }
}

fn handle_owner_change(
    shared: &Arc<Shared>,
    handle: &DaemonHandle,
    tracker: &mut JobTracker,
    jobs: &mut HashMap<String, BridgeJob>,
    name: &str,
    new_owner: &str,
) {
    for ev in tracker.on_name_owner_changed(name, new_owner) {
        apply_event(shared, handle, jobs, ev);
    }
}

/// Spawn the job progress monitor. Uses a dedicated monitor connection; if
/// BecomeMonitor is refused the task logs and exits without affecting the
/// daemon.
pub(crate) fn spawn(shared: &Arc<Shared>) {
    let s = shared.clone();
    let handle = shared.rt.spawn(async move {
        run_monitor(s).await;
    });
    // Track the monitor task so shutdown can account for it (review #12).
    shared.loop_tasks.lock().unwrap().push(handle);
}

const MONITOR_RETRY_MIN_MS: u64 = 250;
const MONITOR_RETRY_MAX_MS: u64 = 5_000;

fn next_monitor_backoff(current_ms: u64) -> u64 {
    (current_ms * 2).min(MONITOR_RETRY_MAX_MS)
}

/// How long a monitor connection must stay up before the retry backoff is
/// considered recovered. Fast connect/disconnect cycles keep escalating so a
/// flapping bus cannot turn into a 250ms reconnect storm.
const MONITOR_STABLE_MS: u64 = 5_000;

fn monitor_backoff_after_disconnect(current_ms: u64, connected_for_ms: u64) -> u64 {
    if connected_for_ms >= MONITOR_STABLE_MS {
        MONITOR_RETRY_MIN_MS
    } else {
        next_monitor_backoff(current_ms)
    }
}

/// Full reconciliation after the broadcast channel lagged: stop presenting
/// notifications that were already closed/dismissed and drop jobs the tracker
/// no longer considers open (review #14).
fn reconcile_jobs(
    shared: &Arc<Shared>,
    handle: &DaemonHandle,
    tracker: &JobTracker,
    jobs: &mut HashMap<String, BridgeJob>,
) {
    let mut remove: Vec<String> = Vec::new();
    {
        let st = shared.state.lock().unwrap();
        for (path, job) in jobs.iter_mut() {
            if !tracker.open.contains_key(path) && job.pending_final.is_none() {
                remove.push(path.clone());
                continue;
            }
            if job.notification_id == 0 {
                continue;
            }
            let id = job.notification_id;
            if let Some(reason) = st.close_reason(id) {
                if reason == notihub_core::notification::CloseReason::Dismissed {
                    job.dismissed = true;
                    job.notification_id = 0;
                } else {
                    job.notification_id = 0;
                    job.dirty = true;
                }
            } else if !st.model.is_live(id) {
                job.notification_id = 0;
                job.dirty = true;
            }
        }
    }
    for path in remove {
        jobs.remove(&path);
        handle.remove_job(&path);
    }
}

/// Called after the monitor connection is (re)established. Any job whose
/// terminate/owner-change event was missed while the stream was down is no
/// longer in the tracker and is dropped here; notifications closed during
/// the gap are also reconciled against the model.
fn on_monitor_connected(
    shared: &Arc<Shared>,
    handle: &DaemonHandle,
    tracker: &JobTracker,
    jobs: &mut HashMap<String, BridgeJob>,
) {
    reconcile_jobs(shared, handle, tracker, jobs);
}

async fn run_monitor(shared: Arc<Shared>) {
    let mut tracker = JobTracker::new(shared.state.lock().unwrap().settings.app_progress);
    let mut jobs: HashMap<String, BridgeJob> = HashMap::new();
    let mut backoff = MONITOR_RETRY_MIN_MS;
    loop {
        if shared.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        let connected_from = Instant::now();
        match monitor_session(&shared, &mut tracker, &mut jobs).await {
            Ok(true) => {
                if shared.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let connected_for = connected_from.elapsed().as_millis() as u64;
                let next = monitor_backoff_after_disconnect(backoff, connected_for);
                log::warn!(
                    "job progress: monitor stream ended after {connected_for}ms; reconnecting in {next}ms"
                );
                backoff = next;
            }
            Ok(false) => break,
            Err(e) => {
                if shared.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let next = next_monitor_backoff(backoff);
                log::warn!(
                    "job progress: monitor unavailable: {e}; retrying in {next}ms"
                );
                backoff = next;
            }
        }
        tokio::time::sleep(Duration::from_millis(backoff)).await;
    }
}

/// Run one monitor connection. Returns Ok(true) if a connection was
/// established and later lost, Ok(false) on shutdown, Err on connect/monitor
/// failure.
async fn monitor_session(
    shared: &Arc<Shared>,
    tracker: &mut JobTracker,
    jobs: &mut HashMap<String, BridgeJob>,
) -> Result<bool, String> {
    let address = match &shared.cfg.bus_address {
        Some(a) if !a.is_empty() => a.clone(),
        _ => match std::env::var("DBUS_SESSION_BUS_ADDRESS") {
            Ok(a) => a,
            Err(_) => return Err("no session bus address".to_string()),
        },
    };
    let conn = match zbus::connection::Builder::address(address.as_str()) {
        Ok(b) => match b.build().await {
            Ok(c) => c,
            Err(e) => return Err(format!("cannot open session bus: {e}")),
        },
        Err(e) => return Err(format!("invalid bus address: {e}")),
    };
    let rules: Vec<&str> = vec![REQUEST_RULE, JOB_RULE, LAUNCHER_RULE, REPLY_RULE, NAME_RULE];
    if let Err(e) = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Monitoring"),
            "BecomeMonitor",
            &(rules, 0u32),
        )
        .await
    {
        return Err(format!("BecomeMonitor refused: {e}"));
    }
    let mut stream = zbus::MessageStream::from(conn);
    let handle = DaemonHandle::new(shared.clone());
    // Reconcile right after (re)connecting: jobs that ended while the stream
    // was down never produced a terminate event and must not linger (#12).
    on_monitor_connected(shared, &handle, tracker, jobs);
    let mut flush_iv = tokio::time::interval(Duration::from_millis(250));
    flush_iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut events = shared.events_tx.subscribe();
    loop {
        tokio::select! {
            _ = flush_iv.tick() => {
                if shared.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Ok(false);
                }
                tracker.set_app_progress(shared.state.lock().unwrap().settings.app_progress);
                flush(shared, &handle, jobs);
            }
            ev = events.recv() => {
                match ev {
                    Ok(UiEvent::NotificationClosed { id, reason }) => {
                        for job in jobs.values_mut() {
                            if job.notification_id == id {
                                if reason == notihub_core::notification::CloseReason::Dismissed.as_u32() {
                                    job.dismissed = true;
                                } else {
                                    job.notification_id = 0;
                                    job.dirty = true;
                                }
                                break;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        log::warn!(
                            "job progress: event broadcast lagged by {n}; reconciling job state"
                        );
                        reconcile_jobs(shared, &handle, tracker, jobs);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(false),
                }
            }
            msg = stream.next() => {
                let msg = match msg {
                    Some(Ok(msg)) => msg,
                    Some(Err(e)) => {
                        log::warn!("job progress: monitor stream error: {e}");
                        return Ok(true);
                    }
                    None => return Ok(true),
                };
                if shared.shutdown_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Ok(false);
                }
                let header = msg.header();
                let member = header.member().map(|m| m.to_string()).unwrap_or_default();
                let iface = header.interface().map(|i| i.to_string()).unwrap_or_default();
                let path = header.path().map(|p| p.to_string()).unwrap_or_default();
                let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
                let msg_type = header.message_type();
                let body = msg.body();
                match msg_type {
                    zbus::message::Type::MethodCall => {
                        if iface == "org.kde.JobViewServerV2" && member == "requestView" {
                            if let Ok(app_id) = body.deserialize::<String>() {
                                tracker.on_request_view(&sender, header.primary().serial_num().get(), &app_id);
                            }
                        } else if iface == "org.kde.JobViewV3" {
                            if member == "update" {
                                if let Ok(map) = body.deserialize::<HashMap<String, OwnedValue>>() {
                                    if let Some(ev) = tracker.on_update(&path, &map) {
                                        apply_event(shared, &handle, jobs, ev);
                                    }
                                }
                            } else if member == "terminate" {
                                if let Ok((code, message)) = body.deserialize::<(u32, String)>() {
                                    if let Some(ev) = tracker.on_terminate(&path, code, &message) {
                                        apply_event(shared, &handle, jobs, ev);
                                    }
                                }
                            }
                        }
                    }
                    zbus::message::Type::MethodReturn => {
                        if let Some(reply_serial) = header.reply_serial() {
                            let dest = header.destination().map(|d| d.to_string()).unwrap_or_default();
                            if let Ok(obj_path) = body.deserialize::<zbus::zvariant::OwnedObjectPath>() {
                                let path_str = obj_path.to_string();
                                if let Some(ev) = tracker.on_request_reply(
                                    &dest,
                                    reply_serial.get(),
                                    &path_str,
                                ) {
                                    apply_event(shared, &handle, jobs, ev);
                                }
                            }
                        }
                    }
                    zbus::message::Type::Signal => {
                        if iface == "org.freedesktop.DBus" && member == "NameOwnerChanged" {
                            if let Ok((name, _old, new_owner)) =
                                body.deserialize::<(String, String, String)>()
                            {
                                handle_owner_change(
                                    shared,
                                    &handle,
                                    tracker,
                                    jobs,
                                    &name,
                                    &new_owner,
                                );
                            }
                        } else if iface == "com.canonical.Unity.LauncherEntry" && member == "Update" {
                            if let Ok((uri, map)) =
                                body.deserialize::<(String, HashMap<String, OwnedValue>)>()
                            {
                                for ev in tracker.on_launcher_entry(&sender, &uri, &map) {
                                    apply_event(shared, &handle, jobs, ev);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(false)
}

// Keep PlayerCache import referenced (shared player cache is owned by Shared).
#[allow(dead_code)]
fn _unused(_p: PlayerCache) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::tests::test_shared;
    use crate::ui::UiJob;
    use notihub_core::notification::Notification;

    fn running_job(_path: &str, notification_id: u32, dismissed: bool) -> BridgeJob {
        BridgeJob {
            app_id: "org.example.Job".into(),
            props: BTreeMap::new(),
            started_ms: 0,
            notification_id,
            dismissed,
            dirty: false,
            smooth_speed: 0.0,
            pending_final: None,
        }
    }

    fn ui_job(path: &str) -> UiJob {
        UiJob {
            path: path.into(),
            app_id: "org.example.Job".into(),
            summary: "Copying".into(),
            body: String::new(),
            percent: 50,
        }
    }

    // #10: a dismissed job still has to clear its UiJob when the job ends;
    // only the user-visible final card/presentation is suppressed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dismissed_job_ended_removes_ui_job_without_presenting() {
        let shared = test_shared("issue10-dismissed");
        let handle = DaemonHandle::new(shared.clone());
        let path = "/org/example/Job/1";
        let mut jobs = HashMap::new();
        jobs.insert(path.to_string(), running_job(path, 0, true));
        handle.update_job(ui_job(path));
        assert_eq!(handle.jobs().len(), 1);

        apply_event(
            &shared,
            &handle,
            &mut jobs,
            JobEvent::Ended {
                path: path.to_string(),
                code: 0,
                message: String::new(),
            },
        );

        assert!(jobs.is_empty(), "BridgeJob entry must be removed");
        assert!(
            handle.jobs().is_empty(),
            "dismissed job Ended must still call handle.remove_job"
        );
        assert!(shared.state.lock().unwrap().jobs.is_empty());
        assert!(
            shared.state.lock().unwrap().model.displayed().is_empty(),
            "dismissed job Ended must not present a new final card"
        );
    }

    // Non-dismissed jobs keep the existing behaviour: a shown job presents a
    // final card and clears its UiJob.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shown_job_ended_presents_final_card_and_removes_ui_job() {
        let shared = test_shared("issue10-shown");
        let handle = DaemonHandle::new(shared.clone());
        let mut progress = Notification::new("org.example.Job", "Copying");
        progress.timeout_ms = 0;
        let id = shared.deliver(progress);
        assert!(shared.state.lock().unwrap().model.is_live(id));

        let path = "/org/example/Job/2";
        let mut jobs = HashMap::new();
        jobs.insert(path.to_string(), running_job(path, id, false));
        handle.update_job(ui_job(path));

        apply_event(
            &shared,
            &handle,
            &mut jobs,
            JobEvent::Ended {
                path: path.to_string(),
                code: 0,
                message: String::new(),
            },
        );

        assert!(jobs.is_empty());
        assert!(handle.jobs().is_empty(), "final card must remove the UiJob");
        let st = shared.state.lock().unwrap();
        let row = st
            .model
            .notification(id)
            .expect("final card should be live under the same id");
        assert_eq!(row.category, "transfer.complete");
    }

    // #4: while Do-Not-Disturb is on, final job failures must be deferred
    // without a 250ms retry storm and must not be lost; once DND ends the
    // final card is presented and the job is cleaned up.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn quiet_retains_final_job_until_dnd_clears() {
        let shared = test_shared("issue4-quiet-final");
        let handle = DaemonHandle::new(shared.clone());
        let path = "/org/example/Job/quiet";
        let mut jobs = HashMap::new();
        apply_event(
            &shared,
            &handle,
            &mut jobs,
            JobEvent::Started {
                path: path.to_string(),
                app_id: "org.example.Job".into(),
            },
        );
        handle.set_dnd(true);
        assert!(shared.state.lock().unwrap().model.is_quiet());
        apply_event(
            &shared,
            &handle,
            &mut jobs,
            JobEvent::Ended {
                path: path.to_string(),
                code: 2,
                message: "disk full".into(),
            },
        );
        assert!(
            jobs.get(path).is_some_and(|j| j.pending_final.is_some()),
            "deferred final failure must stay pending instead of being dropped"
        );
        assert!(shared.state.lock().unwrap().model.displayed().is_empty());
        for _ in 0..20 {
            flush(&shared, &handle, &mut jobs);
        }
        assert!(
            shared.state.lock().unwrap().model.displayed().is_empty(),
            "no card may be presented while DND is active"
        );
        assert!(jobs.contains_key(path));

        handle.set_dnd(false);
        flush(&shared, &handle, &mut jobs);
        assert!(jobs.is_empty(), "final card should consume the pending job");
        let st = shared.state.lock().unwrap();
        let shown = st.model.displayed();
        assert_eq!(shown.len(), 1, "final failure card must be delivered after DND");
        assert!(shown[0].summary.to_lowercase().contains("failed") || shown[0].body.contains("disk full"));
    }

    // #12: the job monitor is tracked in loop_tasks and reconnects after a
    // stream/connection failure until shutdown.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn monitor_task_is_tracked_and_reconnects_until_shutdown() {
        let shared = test_shared("issue12-monitor-loop");
        spawn(&shared);
        assert_eq!(shared.loop_tasks.lock().unwrap().len(), 1);
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        {
            let mut tasks = shared.loop_tasks.lock().unwrap();
            assert_eq!(tasks.len(), 1);
            assert!(
                !tasks[0].is_finished(),
                "monitor must stay alive and retry when the session bus is unavailable"
            );
            shared.shutdown();
            for task in tasks.drain(..) {
                let joined = tokio::time::timeout(std::time::Duration::from_secs(2), task).await;
                assert!(joined.is_ok(), "monitor task must exit promptly after shutdown");
            }
        }
    }

    // #14: after a lagged broadcast, reconciliation drops jobs that are no
    // longer open and marks closed/dismissed notifications so nothing stale
    // is shown.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reconcile_drops_closed_and_untracked_jobs() {
        let shared = test_shared("issue14-reconcile");
        let handle = DaemonHandle::new(shared.clone());
        let path = "/org/example/Job/keep";
        let gone = "/org/example/Job/gone";
        let id = shared.deliver(Notification::new("org.example.Job", "running"));
        assert!(handle.dismiss(id));

        let mut tracker = JobTracker::new(false);
        tracker.on_request_view("org.example.Client", 1, "org.example.Job");
        assert!(tracker
            .on_request_reply("org.example.Client", 1, path)
            .is_some());
        let mut jobs = HashMap::new();
        jobs.insert(path.to_string(), running_job(path, id, false));
        jobs.insert(gone.to_string(), running_job(gone, 0, false));
        handle.update_job(ui_job(gone));

        reconcile_jobs(&shared, &handle, &tracker, &mut jobs);

        assert!(!jobs.contains_key(gone), "job no longer tracked must be dropped");
        assert!(
            handle.jobs().iter().all(|j| j.path != gone),
            "untracked job's UiJob must be removed"
        );
        let keep = jobs.get(path).expect("tracked job remains until it ends");
        assert!(keep.dismissed, "closed notification must mark job dismissed");
        assert_eq!(keep.notification_id, 0);
    }

    // Reconnect (#12): a job that ended while the monitor stream was down
    // produced no terminate event; the reconnect reconcile must drop it
    // instead of leaving a stale progress entry around.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reconnect_reconcile_drops_jobs_ended_during_gap() {
        let shared = test_shared("issue12-reconnect-gap");
        let handle = DaemonHandle::new(shared.clone());
        let path = "/org/example/Job/gap";
        let mut tracker = JobTracker::new(false);
        tracker.on_request_view("org.example.Client", 1, "org.example.Job");
        assert!(tracker.on_request_reply("org.example.Client", 1, path).is_some());
        let mut jobs = HashMap::new();
        jobs.insert(path.to_string(), running_job(path, 0, false));
        handle.update_job(ui_job(path));

        // The job finished while the monitor was disconnected: the tracker
        // no longer has it open, but the bridge never saw the Ended event.
        tracker.open.remove(path);
        assert!(jobs.contains_key(path));

        on_monitor_connected(&shared, &handle, &tracker, &mut jobs);

        assert!(!jobs.contains_key(path), "ended job must not survive reconnect");
        assert!(handle.jobs().iter().all(|j| j.path != path));
    }

    // #12: quick connect/disconnect cycles must keep escalating the retry
    // delay; only a connection that stayed up for a stable period resets it.
    #[test]
    fn monitor_backoff_escalates_on_flapping_and_resets_after_stable_session() {
        let mut backoff = MONITOR_RETRY_MIN_MS;
        for expected in [500, 1000, 2000, 4000, 5000, 5000] {
            backoff = monitor_backoff_after_disconnect(backoff, 10);
            assert_eq!(backoff, expected);
        }
        assert_eq!(monitor_backoff_after_disconnect(backoff, MONITOR_STABLE_MS), 250);
        assert_eq!(monitor_backoff_after_disconnect(backoff, MONITOR_STABLE_MS - 1), 5000);
        assert_eq!(next_monitor_backoff(5000), 5000);
    }
}
