// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Deterministic, Qt-free notification scheduling model.
//!
//! This is a direct port of the C++ `NotificationModel` with the clock made
//! explicit: every mutating operation takes `now_ms` (milliseconds since the
//! Unix epoch, UTC) and returns its side effects as a list of [`ModelEvent`]s
//! drained with [`NotificationModel::take_events`]. The daemon forwards those
//! events to D-Bus (`NotificationClosed`, `ActionInvoked`, ...) and the UI.

use crate::notification::{
    CloseReason, ImageData, LockPrivacy, Notification, PORTAL_MASK, SNOOZE_MASK,
};
use crate::sound;
use std::collections::{HashMap, HashSet, VecDeque};

/// The C++ model runs its expiry timer every 250 ms; the daemon may use this
/// as a default wakeup interval.
pub const TICK_INTERVAL_MS: i64 = 250;

/// Configuration of the model, matching the C++ header defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSettings {
    pub limit: usize,
    pub indicate_hidden: bool,
    pub timeout_low_ms: i64,
    pub timeout_normal_ms: i64,
    pub timeout_critical_ms: i64,
    pub hover_pause: bool,
    pub exit_ms: i64,
    pub idle_threshold_ms: i64,
    pub coalesce_threshold: usize,
    pub coalesce_window_ms: i64,
    pub lock_privacy_default: LockPrivacy,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            limit: 4,
            indicate_hidden: true,
            timeout_low_ms: 4000,
            timeout_normal_ms: 6000,
            timeout_critical_ms: 0,
            hover_pause: true,
            exit_ms: 0,
            idle_threshold_ms: 0,
            coalesce_threshold: 3,
            coalesce_window_ms: 20000,
            lock_privacy_default: LockPrivacy::Show,
        }
    }
}

impl ModelSettings {
    pub fn default_timeout_for(&self, urgency: crate::notification::Urgency) -> i64 {
        match urgency {
            crate::notification::Urgency::Low => self.timeout_low_ms.max(0),
            crate::notification::Urgency::Normal => self.timeout_normal_ms.max(0),
            crate::notification::Urgency::Critical => self.timeout_critical_ms.max(0),
        }
    }
}

/// Side effects produced by model operations.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelEvent {
    /// The notification is logically gone (sender-facing `NotificationClosed`).
    Closed { id: u32, reason: CloseReason },
    /// A button action was invoked; always followed by `Closed(Dismissed)`.
    ActionInvoked { id: u32, key: String },
    /// An inline reply was submitted; followed by `Closed(Dismissed)`.
    Replied { id: u32, text: String },
    /// An xdg activation token was obtained for an activation.
    ActivationToken { id: u32, token: String },
    /// The user asked to snooze; the payload is the notification as displayed.
    SnoozeRequested { notification: Notification },
    /// Play this sound name (the player applies its own rate limiting).
    SoundWanted { name: String },
    /// Number of queued hidden notifications changed.
    HiddenCountChanged { count: usize },
    /// Number of displayed, non-closing notifications changed.
    LiveCountChanged { count: usize },
    DoNotDisturbChanged { enabled: bool },
    InhibitedChanged { enabled: bool },
    /// A displayed notification changed (`Some(id)`) or the whole view did (`None`).
    DataChanged { id: Option<u32> },
    /// Displayed/waiting membership or order changed.
    StackChanged { displayed: Vec<u32>, waiting: Vec<u32> },
}

/// The notification scheduling model.
#[derive(Debug, Clone)]
pub struct NotificationModel {
    pub settings: ModelSettings,
    displayed: Vec<Notification>,
    waiting: VecDeque<Notification>,
    /// Exit-animation deadline per displayed row (parallel to `displayed`).
    closing_deadlines: Vec<Option<i64>>,
    next_synthetic_id: u32,
    hovered: HashSet<u32>,
    /// Coalescing arrival timestamps per group key.
    recent_by_group: HashMap<String, Vec<i64>>,
    /// Last accepted repeat-window timestamp per content key.
    last_shown_by_content: HashMap<String, i64>,
    user_idle: bool,
    screen_locked: bool,
    inhibited: bool,
    busy_quiet: bool,
    do_not_disturb: bool,
    last_hidden_count: usize,
    last_live_count: usize,
    last_stack: (Vec<u32>, Vec<u32>),
    events: Vec<ModelEvent>,
}

impl Default for NotificationModel {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationModel {
    pub fn new() -> Self {
        Self::with_settings(ModelSettings::default())
    }

    pub fn with_settings(settings: ModelSettings) -> Self {
        Self {
            settings,
            displayed: Vec::new(),
            waiting: VecDeque::new(),
            closing_deadlines: Vec::new(),
            next_synthetic_id: SNOOZE_MASK + 1,
            hovered: HashSet::new(),
            recent_by_group: HashMap::new(),
            last_shown_by_content: HashMap::new(),
            user_idle: false,
            screen_locked: false,
            inhibited: false,
            busy_quiet: false,
            do_not_disturb: false,
            last_hidden_count: 0,
            last_live_count: 0,
            last_stack: (Vec::new(), Vec::new()),
            events: Vec::new(),
        }
    }

    // ---- Accessors -----------------------------------------------------

    pub fn displayed(&self) -> &[Notification] {
        &self.displayed
    }

    pub fn waiting(&self) -> &VecDeque<Notification> {
        &self.waiting
    }

    pub fn live_count(&self) -> usize {
        self.displayed.iter().filter(|n| !n.closing).count()
    }

    pub fn hidden_count(&self) -> usize {
        self.waiting.len()
    }

    /// Events accumulated since the last call.
    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn events(&self) -> &[ModelEvent] {
        &self.events
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    /// Index of a displayed, non-closing row.
    pub fn row_of(&self, id: u32) -> Option<usize> {
        self.displayed.iter().position(|n| n.id == id && !n.closing)
    }

    pub fn is_live(&self, id: u32) -> bool {
        self.row_of(id).is_some() || self.waiting.iter().any(|n| n.id == id)
    }

    /// Search displayed (including closing rows) then waiting, like C++.
    pub fn notification(&self, id: u32) -> Option<&Notification> {
        self.displayed
            .iter()
            .find(|n| n.id == id)
            .or_else(|| self.waiting.iter().find(|n| n.id == id))
    }

    /// Image payload for the `image://notifyimage/<id>` provider.
    pub fn image_for(&self, id: u32) -> Option<&ImageData> {
        self.notification(id).map(|n| &n.image)
    }

    pub fn is_quiet(&self) -> bool {
        self.do_not_disturb || self.inhibited || self.busy_quiet
    }

    pub fn quiet(&self) -> bool {
        self.is_quiet()
    }

    pub fn user_idle(&self) -> bool {
        self.user_idle
    }

    pub fn screen_locked(&self) -> bool {
        self.screen_locked
    }

    pub fn do_not_disturb(&self) -> bool {
        self.do_not_disturb
    }

    pub fn inhibited(&self) -> bool {
        self.inhibited
    }

    pub fn busy_quiet(&self) -> bool {
        self.busy_quiet
    }

    // ---- Settings ------------------------------------------------------

    pub fn set_timeouts(&mut self, low_ms: i64, normal_ms: i64, critical_ms: i64) {
        self.settings.timeout_low_ms = low_ms.max(0);
        self.settings.timeout_normal_ms = normal_ms.max(0);
        self.settings.timeout_critical_ms = critical_ms.max(0);
    }

    pub fn set_limit(&mut self, limit: usize, now_ms: i64) {
        self.settings.limit = limit;
        self.update(now_ms);
    }

    pub fn set_indicate_hidden(&mut self, on: bool, now_ms: i64) {
        self.settings.indicate_hidden = on;
        self.update(now_ms);
    }

    pub fn set_coalesce(&mut self, threshold: usize, window_ms: i64) {
        self.settings.coalesce_threshold = threshold;
        self.settings.coalesce_window_ms = window_ms.max(0);
    }

    pub fn set_exit_ms(&mut self, ms: i64) {
        self.settings.exit_ms = ms.clamp(0, 2000);
    }

    pub fn set_idle_threshold_ms(&mut self, ms: i64) {
        self.settings.idle_threshold_ms = ms.max(0);
        self.user_idle = false;
    }

    pub fn set_hover_pause(&mut self, on: bool, now_ms: i64) {
        if self.settings.hover_pause == on {
            return;
        }
        self.settings.hover_pause = on;
        if !on {
            let hovered: Vec<u32> = self.hovered.iter().copied().collect();
            for id in hovered {
                if let Some(row) = self.row_of(id) {
                    self.displayed[row].displayed_at = Some(now_ms);
                }
            }
            self.hovered.clear();
        }
    }

    pub fn set_lock_privacy_default(&mut self, privacy: LockPrivacy) {
        if self.settings.lock_privacy_default == privacy {
            return;
        }
        self.settings.lock_privacy_default = privacy;
        if !self.screen_locked {
            return;
        }
        // Re-evaluate both queues under the new default while locked: Hide rows
        // close right away and HideContent rows are redacted by the data roles
        // (the DataChanged below makes the UI pick that up).
        self.purge_locked_hide(None);
        self.sync_state_events();
        if !self.displayed.is_empty() {
            self.events.push(ModelEvent::DataChanged { id: None });
        }
    }

    pub fn set_screen_locked(&mut self, locked: bool, now_ms: i64) {
        if self.screen_locked == locked {
            return;
        }
        self.screen_locked = locked;
        if locked {
            self.purge_locked_hide(Some(now_ms));
        }
        if !self.displayed.is_empty() {
            self.events.push(ModelEvent::DataChanged { id: None });
        }
        self.sync_state_events();
    }

    /// Close or drop every row whose effective lock privacy is Hide while the
    /// screen is locked, in both the displayed and waiting queues. `now_ms` is
    /// supplied when the caller has a clock (exit animations can start);
    /// without one the rows are marked closing with no deadline so the next
    /// tick removes them.
    fn purge_locked_hide(&mut self, now_ms: Option<i64>) {
        if !self.screen_locked {
            return;
        }
        // Drop queued Hide notifications so they can never be promoted.
        let mut i = 0;
        while i < self.waiting.len() {
            let hides = self.effective_lock_privacy(&self.waiting[i]) == LockPrivacy::Hide;
            if hides {
                if let Some(n) = self.waiting.remove(i) {
                    self.events.push(ModelEvent::Closed { id: n.id, reason: CloseReason::Expired });
                }
            } else {
                i += 1;
            }
        }
        let to_close: Vec<u32> = self
            .displayed
            .iter()
            .filter(|n| !n.closing && self.effective_lock_privacy(n) == LockPrivacy::Hide)
            .map(|n| n.id)
            .collect();
        for id in to_close {
            match now_ms {
                Some(now) => {
                    self.close_id(id, CloseReason::Expired, now);
                }
                None => self.close_hide_without_clock(id),
            }
        }
        // Rows that were already fading out before the lock/privacy change must
        // not keep their payload either (#6).
        let closing_hide: Vec<usize> = self
            .displayed
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.closing
                    && self.screen_locked
                    && self.effective_lock_privacy(n) == LockPrivacy::Hide
            })
            .map(|(row, _)| row)
            .collect();
        for row in closing_hide {
            self.clear_row_content(row);
        }
    }

    /// Close a displayed Hide row when no model clock is available: emit the
    /// close immediately and let the next tick remove the fading row.
    fn close_hide_without_clock(&mut self, id: u32) {
        let Some(row) = self.row_of(id) else {
            return;
        };
        self.hovered.remove(&id);
        self.events.push(ModelEvent::Closed { id, reason: CloseReason::Expired });
        self.displayed[row].closing = true;
        self.closing_deadlines[row] = None;
        if self.screen_locked
            && self.effective_lock_privacy(&self.displayed[row]) == LockPrivacy::Hide
        {
            self.clear_row_content(row);
        }
        self.events.push(ModelEvent::DataChanged { id: Some(id) });
    }

    /// Drop the payload of a Hide row that is fading out while locked, so the
    /// snapshot's raw fields and image never leak it (#6).
    fn clear_row_content(&mut self, row: usize) {
        if let Some(n) = self.displayed.get_mut(row) {
            n.summary.clear();
            n.body.clear();
            n.image = Default::default();
        }
    }

    pub fn set_inhibited(&mut self, on: bool, now_ms: i64) {
        if self.inhibited == on {
            return;
        }
        self.inhibited = on;
        self.events.push(ModelEvent::InhibitedChanged { enabled: on });
        self.update(now_ms);
    }

    pub fn set_busy_quiet(&mut self, on: bool, now_ms: i64) {
        if self.busy_quiet == on {
            return;
        }
        self.busy_quiet = on;
        self.update(now_ms);
    }

    pub fn set_do_not_disturb(&mut self, on: bool) {
        if self.do_not_disturb == on {
            return;
        }
        self.do_not_disturb = on;
        self.events.push(ModelEvent::DoNotDisturbChanged { enabled: on });
    }

    pub fn set_user_idle(&mut self, idle: bool, now_ms: i64) {
        if self.user_idle == idle {
            return;
        }
        self.user_idle = idle;
        if !idle {
            // Restart every visible notification's dwell from the resumption.
            for n in &mut self.displayed {
                n.displayed_at = Some(now_ms);
            }
        }
    }

    pub fn effective_lock_privacy(&self, n: &Notification) -> LockPrivacy {
        if n.lock_privacy == LockPrivacy::Unset {
            self.settings.lock_privacy_default
        } else {
            n.lock_privacy
        }
    }

    // ---- Queue maintenance --------------------------------------------

    fn effective_limit(&self) -> usize {
        if self.settings.limit == 0 {
            return usize::MAX;
        }
        if self.settings.indicate_hidden
            && self.settings.limit > 1
            && self.live_count() + self.waiting.len() > self.settings.limit
        {
            self.settings.limit - 1
        } else {
            self.settings.limit
        }
    }

    fn sync_state_events(&mut self) {
        let live = self.live_count();
        if live != self.last_live_count {
            self.last_live_count = live;
            self.events.push(ModelEvent::LiveCountChanged { count: live });
        }
        let hidden = self.waiting.len();
        if hidden != self.last_hidden_count {
            self.last_hidden_count = hidden;
            self.events.push(ModelEvent::HiddenCountChanged { count: hidden });
        }
        let displayed: Vec<u32> = self.displayed.iter().map(|n| n.id).collect();
        let waiting: Vec<u32> = self.waiting.iter().map(|n| n.id).collect();
        if displayed != self.last_stack.0 || waiting != self.last_stack.1 {
            self.last_stack = (displayed.clone(), waiting.clone());
            self.events.push(ModelEvent::StackChanged { displayed, waiting });
        }
    }

    /// Promote queued notifications up to the effective limit and demote
    /// excess rows to the front of the queue.
    pub fn update(&mut self, now_ms: i64) {
        let limit = self.effective_limit();
        while self.live_count() < limit {
            let Some(mut next) = self.waiting.pop_front() else {
                break;
            };
            if next.closing {
                continue;
            }
            // Never promote a Hide row while the screen is locked.
            if self.screen_locked && self.effective_lock_privacy(&next) == LockPrivacy::Hide {
                self.events.push(ModelEvent::Closed { id: next.id, reason: CloseReason::Expired });
                continue;
            }
            next.displayed_at = Some(now_ms);
            self.displayed.push(next);
            self.closing_deadlines.push(None);
        }
        while self.live_count() > limit {
            let victim = self
                .displayed
                .iter()
                .rposition(|n| !n.closing);
            let Some(row) = victim else {
                break;
            };
            let n = self.displayed.remove(row);
            self.closing_deadlines.remove(row);
            self.hovered.remove(&n.id);
            self.waiting.push_front(n);
        }
        self.sync_state_events();
    }

    // ---- Insert --------------------------------------------------------

    fn mint_synthetic_id(&mut self) -> u32 {
        loop {
            let candidate = self.next_synthetic_id;
            self.next_synthetic_id = candidate.wrapping_add(1);
            if self.next_synthetic_id == 0 || self.next_synthetic_id >= PORTAL_MASK {
                self.next_synthetic_id = SNOOZE_MASK + 1;
            }
            if candidate > SNOOZE_MASK && candidate < PORTAL_MASK && !self.is_live(candidate) {
                return candidate;
            }
        }
    }

    /// Insert a notification at `now_ms`. Returns its (possibly minted) id.
    pub fn insert(&mut self, mut n: Notification, now_ms: i64) -> u32 {
        n.received = now_ms;
        if n.id == 0 {
            n.id = self.mint_synthetic_id();
        }
        if n.timeout_ms < 0 {
            n.timeout_ms = self.settings.default_timeout_for(n.urgency);
        }

        if n.repeat_window_sec >= 0 {
            let key = format!("{}\x1f{}\x1f{}", n.app_name, n.summary, n.body);
            let window_ms = i64::from(n.repeat_window_sec) * 1000;
            if let Some(&last) = self.last_shown_by_content.get(&key) {
                if now_ms - last < window_ms {
                    self.events.push(ModelEvent::Closed { id: n.id, reason: CloseReason::Expired });
                    return n.id;
                }
            }
            self.last_shown_by_content.insert(key, now_ms);
            if self.last_shown_by_content.len() > 512 {
                self.last_shown_by_content.clear();
            }
        }

        if self.screen_locked && self.effective_lock_privacy(&n) == LockPrivacy::Hide {
            self.events.push(ModelEvent::Closed { id: n.id, reason: CloseReason::Expired });
            return n.id;
        }
        if n.skip_display {
            self.events.push(ModelEvent::Closed { id: n.id, reason: CloseReason::Expired });
            return n.id;
        }
        if self.is_quiet() {
            self.events.push(ModelEvent::Closed { id: n.id, reason: CloseReason::Expired });
            return n.id;
        }

        if self.replace_by_id(&n, now_ms) {
            self.update(now_ms);
            return n.id;
        }
        if self.replace_by_tag(&n, now_ms) {
            self.update(now_ms);
            return n.id;
        }
        if self.coalesce(&n, now_ms) {
            self.update(now_ms);
            return n.id;
        }

        if let Some(name) = sound::notification_sound_name(&n) {
            self.events.push(ModelEvent::SoundWanted { name });
        }

        self.waiting.push_back(n.clone());
        self.update(now_ms);
        n.id
    }

    fn replace_by_id(&mut self, n: &Notification, now_ms: i64) -> bool {
        if let Some(row) = self.row_of(n.id) {
            let mut updated = n.clone();
            updated.group_count = self.displayed[row].group_count;
            updated.displayed_at = Some(now_ms);
            if updated.app_icon.is_empty() && !updated.image.is_valid() {
                updated.app_icon = self.displayed[row].app_icon.clone();
            }
            if !updated.image.is_valid() && self.displayed[row].image.is_valid() {
                updated.image = self.displayed[row].image.clone();
            }
            self.displayed[row] = updated;
            self.events.push(ModelEvent::DataChanged { id: Some(n.id) });
            return true;
        }
        for row in 0..self.waiting.len() {
            if self.waiting[row].id == n.id {
                let mut updated = n.clone();
                updated.group_count = self.waiting[row].group_count;
                if updated.app_icon.is_empty() && !updated.image.is_valid() {
                    updated.app_icon = self.waiting[row].app_icon.clone();
                }
                if !updated.image.is_valid() && self.waiting[row].image.is_valid() {
                    updated.image = self.waiting[row].image.clone();
                }
                self.waiting[row] = updated;
                self.events.push(ModelEvent::DataChanged { id: None });
                return true;
            }
        }
        false
    }

    fn replace_by_tag(&mut self, n: &Notification, now_ms: i64) -> bool {
        if n.stack_tag.is_empty() {
            return false;
        }
        for row in 0..self.displayed.len() {
            let matches = !self.displayed[row].stack_tag.is_empty()
                && self.displayed[row].stack_tag == n.stack_tag
                && self.displayed[row].app_name == n.app_name
                && !self.displayed[row].closing;
            if !matches {
                continue;
            }
            let old = self.displayed[row].clone();
            let mut updated = n.clone();
            updated.group_count = old.group_count;
            let same_content = old.summary == n.summary && old.body == n.body;
            updated.displayed_at = if same_content && old.displayed_at.is_some() {
                old.displayed_at
            } else {
                Some(now_ms)
            };
            if updated.app_icon.is_empty() && !updated.image.is_valid() {
                updated.app_icon = old.app_icon.clone();
            }
            if !updated.image.is_valid() && old.image.is_valid() {
                updated.image = old.image.clone();
            }
            if self.hovered.remove(&old.id) {
                self.hovered.insert(updated.id);
            }
            self.displayed[row] = updated;
            self.closing_deadlines[row] = None;
            self.events.push(ModelEvent::DataChanged { id: Some(n.id) });
            self.events.push(ModelEvent::Closed { id: old.id, reason: CloseReason::Expired });
            return true;
        }
        for row in 0..self.waiting.len() {
            let matches = !self.waiting[row].stack_tag.is_empty()
                && self.waiting[row].stack_tag == n.stack_tag
                && self.waiting[row].app_name == n.app_name
                && !self.waiting[row].closing;
            if !matches {
                continue;
            }
            let old_id = self.waiting[row].id;
            let old_group = self.waiting[row].group_count;
            let old_icon = self.waiting[row].app_icon.clone();
            let old_image = self.waiting[row].image.clone();
            let mut updated = n.clone();
            updated.group_count = old_group;
            if updated.app_icon.is_empty() && !updated.image.is_valid() {
                updated.app_icon = old_icon;
            }
            if !updated.image.is_valid() && old_image.is_valid() {
                updated.image = old_image;
            }
            self.waiting[row] = updated;
            self.events.push(ModelEvent::Closed { id: old_id, reason: CloseReason::Expired });
            return true;
        }
        false
    }

    fn coalesce(&mut self, n: &Notification, now_ms: i64) -> bool {
        if !n.stack_tag.is_empty() || self.settings.coalesce_threshold == 0 {
            return false;
        }
        let window = self.settings.coalesce_window_ms;
        if self.recent_by_group.len() > 64 {
            self.recent_by_group.retain(|_, times| {
                times.retain(|&t| now_ms - t <= window);
                !times.is_empty()
            });
        }
        let key = n.group_key().to_string();
        let times = self.recent_by_group.entry(key.clone()).or_default();
        times.retain(|&t| now_ms - t <= window);
        times.push(now_ms);
        if times.len() < self.settings.coalesce_threshold {
            return false;
        }

        let is_member = |old: &Notification| {
            old.group_key() == key && old.stack_tag.is_empty() && !old.closing
        };
        let mut absorbed: u32 = 0;
        let mut on_screen: Vec<u32> = Vec::new();
        for old in &self.displayed {
            if is_member(old) {
                absorbed = absorbed.saturating_add(old.group_count);
                on_screen.push(old.id);
            }
        }
        for i in (0..self.waiting.len()).rev() {
            let member = {
                let old = &self.waiting[i];
                is_member(old)
            };
            if !member {
                continue;
            }
            let old_id = self.waiting[i].id;
            let group = self.waiting[i].group_count;
            absorbed = absorbed.saturating_add(group);
            self.waiting.remove(i);
            self.events.push(ModelEvent::Closed { id: old_id, reason: CloseReason::Expired });
        }
        let mut merged = n.clone();
        merged.group_count = absorbed.saturating_add(1);

        if !on_screen.is_empty() {
            let newest = on_screen.pop().unwrap();
            let Some(row) = self.row_of(newest) else {
                return false;
            };
            merged.displayed_at = Some(now_ms);
            self.hovered.remove(&newest);
            self.displayed[row] = merged.clone();
            self.closing_deadlines[row] = None;
            self.events.push(ModelEvent::DataChanged { id: Some(merged.id) });
            self.events.push(ModelEvent::Closed { id: newest, reason: CloseReason::Expired });
            for id in on_screen {
                self.close_id(id, CloseReason::Expired, now_ms);
            }
            return true;
        }
        self.waiting.push_front(merged);
        true
    }

    // ---- Closing and user actions -------------------------------------

    pub fn close_id(&mut self, id: u32, reason: CloseReason, now_ms: i64) -> bool {
        if let Some(row) = self.row_of(id) {
            self.hovered.remove(&id);
            self.events.push(ModelEvent::Closed { id, reason });
            if self.settings.exit_ms <= 0 {
                self.displayed.remove(row);
                self.closing_deadlines.remove(row);
                self.update(now_ms);
                return true;
            }
            self.displayed[row].closing = true;
            self.closing_deadlines[row] = Some(now_ms.saturating_add(self.settings.exit_ms));
            if self.screen_locked
                && self.effective_lock_privacy(&self.displayed[row]) == LockPrivacy::Hide
            {
                self.clear_row_content(row);
            }
            self.events.push(ModelEvent::DataChanged { id: Some(id) });
            self.sync_state_events();
            return true;
        }
        if let Some(row) = self.waiting.iter().position(|n| n.id == id) {
            self.waiting.remove(row);
            self.events.push(ModelEvent::Closed { id, reason });
            self.update(now_ms);
            return true;
        }
        false
    }

    pub fn dismiss(&mut self, id: u32, now_ms: i64) -> bool {
        self.close_id(id, CloseReason::Dismissed, now_ms)
    }

    pub fn dismiss_all(&mut self, now_ms: i64) -> usize {
        let ids: Vec<u32> = self
            .displayed
            .iter()
            .filter(|n| !n.closing)
            .map(|n| n.id)
            .chain(self.waiting.iter().filter(|n| !n.closing).map(|n| n.id))
            .collect();
        let mut closed = 0;
        for id in ids {
            if self.close_id(id, CloseReason::Dismissed, now_ms) {
                closed += 1;
            }
        }
        closed
    }

    pub fn hide_for_centre(&mut self, now_ms: i64) -> usize {
        let ids: Vec<u32> = self
            .displayed
            .iter()
            .filter(|n| !n.closing)
            .map(|n| n.id)
            .chain(self.waiting.iter().filter(|n| !n.closing).map(|n| n.id))
            .collect();
        let mut closed = 0;
        for id in ids {
            if self.close_id(id, CloseReason::Expired, now_ms) {
                closed += 1;
            }
        }
        closed
    }

    pub fn snooze(&mut self, id: u32, now_ms: i64) -> bool {
        let Some(row) = self.row_of(id) else {
            return false;
        };
        let notification = self.displayed[row].clone();
        self.events.push(ModelEvent::SnoozeRequested { notification });
        self.close_id(id, CloseReason::Dismissed, now_ms);
        true
    }

    /// Restore a notification whose snooze could not be persisted. A row
    /// with the same id that is still fading out is revived in place,
    /// otherwise the notification is queued again. Unlike [`insert`], this
    /// never emits `SoundWanted` or `Closed`: the card was already shown and
    /// its original `Closed` is suppressed by the daemon, so only a
    /// `DataChanged` refresh is emitted.
    pub fn restore_snoozed(&mut self, mut n: Notification, now_ms: i64) {
        n.closing = false;
        if let Some(row) = self.displayed.iter().position(|row| row.id == n.id) {
            n.displayed_at = Some(now_ms);
            self.displayed[row] = n.clone();
            self.closing_deadlines[row] = None;
            self.hovered.remove(&n.id);
        } else if let Some(row) = self.waiting.iter().position(|row| row.id == n.id) {
            self.waiting[row] = n.clone();
        } else {
            self.waiting.push_back(n.clone());
        }
        self.update(now_ms);
        self.events.push(ModelEvent::DataChanged { id: Some(n.id) });
    }

    pub fn send_reply(&mut self, id: u32, text: &str, now_ms: i64) {
        if text.is_empty() || !self.is_live(id) {
            return;
        }
        self.events.push(ModelEvent::Replied { id, text: text.to_string() });
        self.close_id(id, CloseReason::Dismissed, now_ms);
    }

    pub fn invoke_action(&mut self, id: u32, key: &str, now_ms: i64) {
        if !self.is_live(id) {
            return;
        }
        self.events.push(ModelEvent::ActionInvoked { id, key: key.to_string() });
        self.close_id(id, CloseReason::Dismissed, now_ms);
    }

    /// Activate a notification (body click / default action). The daemon is
    /// responsible for obtaining an xdg activation token beforehand; pass it
    /// here and it is emitted before the action. With `token == None` this is
    /// the same as a plain body activation without window focus.
    pub fn activate(&mut self, id: u32, key: &str, token: Option<&str>, now_ms: i64) {
        if !self.is_live(id) {
            return;
        }
        if let Some(token) = token {
            if !token.is_empty() {
                self.events.push(ModelEvent::ActivationToken { id, token: token.to_string() });
            }
        }
        self.invoke_action(id, key, now_ms);
    }

    pub fn set_hovered(&mut self, id: u32, hovered: bool, now_ms: i64) {
        if !self.settings.hover_pause {
            return;
        }
        if hovered {
            self.hovered.insert(id);
        } else if self.hovered.remove(&id) {
            if let Some(row) = self.row_of(id) {
                self.displayed[row].displayed_at = Some(now_ms);
            }
        }
    }

    // ---- Tick / expiry -------------------------------------------------

    /// Expire timed-out notifications and finish exit animations. Call
    /// whenever `timer_wanted()` is true and at or after `next_deadline_ms()`.
    pub fn tick(&mut self, now_ms: i64) {
        // Finish exit animations whose fade deadline has elapsed.
        loop {
            let finished = self.displayed.iter().enumerate().position(|(i, n)| {
                n.closing
                    && self
                        .closing_deadlines
                        .get(i)
                        .and_then(|d| *d)
                        .map_or(true, |deadline| now_ms >= deadline)
            });
            let Some(row) = finished else {
                break;
            };
            self.displayed.remove(row);
            self.closing_deadlines.remove(row);
            self.update(now_ms);
        }

        if self.settings.coalesce_window_ms > 0 {
            let window = self.settings.coalesce_window_ms;
            self.recent_by_group.retain(|_, times| {
                times.retain(|&t| now_ms - t <= window);
                !times.is_empty()
            });
        }

        if self.user_idle {
            self.sync_state_events();
            return;
        }

        let expired: Vec<u32> = self
            .displayed
            .iter()
            .filter(|n| {
                !n.closing
                    && n.timeout_ms > 0
                    && !self.hovered.contains(&n.id)
                    && n.displayed_at
                        .map_or(false, |shown| now_ms - shown >= n.timeout_ms)
            })
            .map(|n| n.id)
            .collect();
        for id in expired {
            self.close_id(id, CloseReason::Expired, now_ms);
        }
        self.sync_state_events();
    }

    /// Whether the daemon needs to arm its expiry timer.
    pub fn timer_wanted(&self) -> bool {
        if !self.waiting.is_empty() {
            return true;
        }
        if self.displayed.iter().any(|n| n.closing) {
            return true;
        }
        if self.user_idle {
            return false;
        }
        self.displayed.iter().any(|n| {
            !n.closing && n.timeout_ms > 0 && !self.hovered.contains(&n.id)
        })
    }

    /// Earliest pending close/expiry deadline, if any. A non-empty waiting
    /// queue should be ticked immediately (or on the next loop turn).
    pub fn next_deadline_ms(&self) -> Option<i64> {
        let mut best: Option<i64> = None;
        let mut consider = |value: i64| {
            best = Some(match best {
                Some(current) => current.min(value),
                None => value,
            });
        };
        for (i, n) in self.displayed.iter().enumerate() {
            if n.closing {
                if let Some(Some(deadline)) = self.closing_deadlines.get(i) {
                    consider(*deadline);
                }
            } else if !self.user_idle
                && n.timeout_ms > 0
                && !self.hovered.contains(&n.id)
            {
                if let Some(shown) = n.displayed_at {
                    consider(shown.saturating_add(n.timeout_ms));
                }
            }
        }
        best
    }

    // ---- UI data roles -------------------------------------------------

    /// Summary role; withheld on the lock screen when privacy demands it.
    pub fn visible_summary(&self, n: &Notification) -> String {
        if self.screen_locked {
            match self.effective_lock_privacy(n) {
                LockPrivacy::HideContent => return "Notification hidden".to_string(),
                LockPrivacy::Hide => return String::new(),
                _ => {}
            }
        }
        n.summary.clone()
    }

    /// Body role; withheld on the lock screen when privacy demands it.
    pub fn visible_body(&self, n: &Notification) -> String {
        if self.screen_locked
            && matches!(
                self.effective_lock_privacy(n),
                LockPrivacy::Hide | LockPrivacy::HideContent
            )
        {
            return String::new();
        }
        n.body.clone()
    }

    /// Action buttons as `(key, label)` pairs; `default` and `inline-reply`
    /// are special keys and never drawn as buttons.
    pub fn action_buttons(&self, n: &Notification) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < n.actions.len() {
            let key = &n.actions[i];
            if key != "default" && key != "inline-reply" {
                out.push((key.clone(), n.actions[i + 1].clone()));
            }
            i += 2;
        }
        out
    }

    pub fn has_default_action(&self, n: &Notification) -> bool {
        let mut i = 0;
        while i + 1 < n.actions.len() {
            if n.actions[i] == "default" {
                return true;
            }
            i += 2;
        }
        false
    }

    pub fn icon_source(&self, n: &Notification) -> String {
        if n.image.is_valid() {
            format!("image://notifyimage/{}", n.id)
        } else if n.app_icon.is_empty() {
            String::new()
        } else {
            format!("image://icon/{}", n.app_icon)
        }
    }

    pub fn reply_placeholder(&self, n: &Notification) -> String {
        if n.reply_placeholder.is_empty() {
            "Reply…".to_string()
        } else {
            n.reply_placeholder.clone()
        }
    }

    pub fn reply_submit_text(&self, n: &Notification) -> String {
        if n.reply_submit_text.is_empty() {
            "Send".to_string()
        } else {
            n.reply_submit_text.clone()
        }
    }

    /// Relative timestamp label (`now`, `Nm ago`, or local `HH:mm`).
    pub fn when_label(&self, n: &Notification, now_ms: i64) -> String {
        let secs = (now_ms - n.received) / 1000;
        if secs < 60 {
            return "now".to_string();
        }
        if secs < 3600 {
            return format!("{}m ago", secs / 60);
        }
        use chrono::TimeZone;
        chrono::Local
            .timestamp_millis_opt(n.received)
            .single()
            .map(|dt| dt.format("%H:%M").to_string())
            .unwrap_or_default()
    }
}
