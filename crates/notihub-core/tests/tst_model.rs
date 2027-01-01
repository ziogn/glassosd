// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline port of the C++ NotificationModel tests (tests/tst_notificationmodel.cpp).

use notihub_core::model::{ModelEvent, NotificationModel};
use notihub_core::notification::{CloseReason, LockPrivacy, Notification, Urgency};

const T0: i64 = 1_700_000_000_000;

fn note(app: &str, summary: &str) -> Notification {
    Notification::new(app, summary)
}

/// Model with burst grouping and expiry disabled, like `plain()` in the C++ tests.
fn plain() -> NotificationModel {
    let mut m = NotificationModel::new();
    m.set_coalesce(0, 0);
    m.set_timeouts(0, 0, 0);
    m
}

fn has_closed(events: &[ModelEvent], id: u32, reason: CloseReason) -> bool {
    events
        .iter()
        .any(|e| matches!(e, ModelEvent::Closed { id: i, reason: r } if *i == id && *r == reason))
}

fn closed_events(events: &[ModelEvent]) -> Vec<(u32, CloseReason)> {
    events
        .iter()
        .filter_map(|e| match e {
            ModelEvent::Closed { id, reason } => Some((*id, *reason)),
            _ => None,
        })
        .collect()
}

fn position_of(events: &[ModelEvent], pred: impl Fn(&ModelEvent) -> bool) -> Option<usize> {
    events.iter().position(pred)
}

#[test]
fn inserted_notification_is_shown_with_minted_id() {
    let mut m = NotificationModel::new();
    let id = m.insert(note("app", "hello"), T0);
    assert!(id > 0);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id);
    assert_eq!(m.displayed()[0].received, T0);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0));
    assert_eq!(m.displayed()[0].timeout_ms, 6000);
    assert!(m.is_live(id));
    let events = m.take_events();
    assert!(events.iter().any(|e| matches!(e, ModelEvent::SoundWanted { name } if name == "message")));
    assert!(events.iter().any(|e| matches!(e, ModelEvent::StackChanged { .. })));
    assert!(m.waiting().is_empty());
}

#[test]
fn limit_with_indicate_hidden_reserves_the_indicator_slot() {
    let mut m = plain();
    for i in 0..4 {
        m.insert(note("app", &format!("m{i}")), T0 + i);
    }
    assert_eq!(m.displayed().len(), 4);
    assert_eq!(m.hidden_count(), 0);
    m.insert(note("app", "m4"), T0 + 10);
    assert_eq!(m.displayed().len(), 3);
    assert_eq!(m.live_count(), 3);
    assert_eq!(m.hidden_count(), 2);
}

#[test]
fn indicator_slot_can_be_turned_off() {
    let mut m = plain();
    m.set_indicate_hidden(false, T0);
    for i in 0..5 {
        m.insert(note("app", &format!("m{i}")), T0 + i);
    }
    assert_eq!(m.displayed().len(), 4);
    assert_eq!(m.hidden_count(), 1);
}

#[test]
fn limit_zero_is_unlimited_and_two_displays_rank() {
    let mut m = plain();
    m.set_limit(0, T0);
    for i in 0..10 {
        m.insert(note("app", &format!("m{i}")), T0 + i);
    }
    assert_eq!(m.displayed().len(), 10);
    assert_eq!(m.hidden_count(), 0);

    // limit 2 + hidden indicator: three inserts show one and hide two.
    let mut m = plain();
    m.set_limit(2, T0);
    m.insert(note("app", "a"), T0);
    m.insert(note("app", "b"), T0 + 1);
    m.insert(note("app", "c"), T0 + 2);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.hidden_count(), 2);
}

#[test]
fn hidden_count_signal_fires_on_every_waiting_growth() {
    let mut m = plain();
    m.set_limit(2, T0);
    m.insert(note("app", "a"), T0);
    m.insert(note("app", "b"), T0 + 1);
    m.insert(note("app", "c"), T0 + 2);
    assert_eq!(m.hidden_count(), 2);
    m.take_events();
    m.insert(note("app", "d"), T0 + 3);
    assert_eq!(m.hidden_count(), 3);
    let events = m.take_events();
    assert!(events
        .iter()
        .any(|e| matches!(e, ModelEvent::HiddenCountChanged { count } if *count == 3)));
}

#[test]
fn replace_by_id_updates_in_place_and_inherits_icon() {
    let mut m = NotificationModel::new();
    let mut first = note("app", "v1");
    first.id = 100;
    first.app_icon = "old-icon".into();
    m.insert(first, T0);
    m.take_events();
    let mut second = note("app", "v2");
    second.id = 100;
    second.app_icon = String::new();
    let id = m.insert(second, T0 + 500);
    assert_eq!(id, 100);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].summary, "v2");
    assert_eq!(m.displayed()[0].app_icon, "old-icon");
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 500));
    let events = m.take_events();
    assert!(!has_closed(&events, 100, CloseReason::Expired));
    assert!(events.iter().any(|e| matches!(e, ModelEvent::DataChanged { id: Some(100) })));
}

#[test]
fn replace_by_tag_closes_old_id_with_expired_and_requires_same_app() {
    let mut m = plain();
    let mut a = note("app", "v1");
    a.stack_tag = "tag".into();
    let id1 = m.insert(a, T0);
    m.take_events();

    let mut other = note("other-app", "v1");
    other.stack_tag = "tag".into();
    let id_other = m.insert(other, T0 + 10);
    assert_eq!(m.displayed().len(), 2);
    assert_eq!(m.displayed()[1].id, id_other);

    let mut b = note("app", "v2");
    b.stack_tag = "tag".into();
    let id2 = m.insert(b, T0 + 20);
    assert_ne!(id1, id2);
    let events = m.take_events();
    assert!(has_closed(&events, id1, CloseReason::Expired));
    assert_eq!(m.displayed().len(), 2);
    assert_eq!(m.displayed()[0].id, id2);
    assert_eq!(m.displayed()[0].summary, "v2");
    assert!(m.is_live(id2));
    assert!(!m.is_live(id1));
}

#[test]
fn identical_tag_does_not_restart_dwell_but_changed_content_does() {
    let mut m = NotificationModel::new();
    m.set_timeouts(2000, 2000, 0);
    let mut a = note("app", "same");
    a.stack_tag = "tag".into();
    let id1 = m.insert(a, T0);
    m.take_events();
    let mut b = note("app", "same");
    b.stack_tag = "tag".into();
    let id2 = m.insert(b, T0 + 1200);
    assert_ne!(id1, id2);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0));
    m.tick(T0 + 2000);
    assert!(m.displayed().is_empty());
    let events = m.take_events();
    assert!(has_closed(&events, id2, CloseReason::Expired));

    let mut m = NotificationModel::new();
    m.set_timeouts(2000, 2000, 0);
    let mut a = note("app", "v1");
    a.stack_tag = "tag".into();
    let id1 = m.insert(a, T0);
    m.take_events();
    let mut b = note("app", "v2");
    b.stack_tag = "tag".into();
    let id2 = m.insert(b, T0 + 1200);
    assert_ne!(id1, id2);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 1200));
    m.tick(T0 + 2100);
    assert_eq!(m.displayed().len(), 1);
    m.tick(T0 + 3201);
    assert!(m.displayed().is_empty());
}

#[test]
fn repeat_window_suppresses_identical_repeats_after_card_gone() {
    let mut m = NotificationModel::new();
    m.set_timeouts(200, 200, 0);
    let mut a = note("app", "battery low");
    a.body = "6%".into();
    a.repeat_window_sec = 10;
    let id1 = m.insert(a.clone(), T0);
    assert_eq!(m.displayed().len(), 1);
    m.tick(T0 + 300);
    assert!(m.displayed().is_empty());
    m.take_events();

    // Inside the window: suppressed and reported closed Expired.
    let id2 = m.insert(a.clone(), T0 + 1000);
    assert_ne!(id1, id2);
    assert!(m.displayed().is_empty());
    let events = m.take_events();
    assert!(has_closed(&events, id2, CloseReason::Expired));
    assert!(!events.iter().any(|e| matches!(e, ModelEvent::SoundWanted { .. })));

    // Changed content is shown.
    let mut changed = a.clone();
    changed.body = "5%".into();
    let id3 = m.insert(changed, T0 + 2000);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id3);
    m.tick(T0 + 2300);
    assert!(m.displayed().is_empty());

    // Same content after the window passes is shown again.
    let id4 = m.insert(a.clone(), T0 + 12000);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id4);
}

#[test]
fn repeat_window_off_by_default() {
    let mut m = NotificationModel::new();
    m.set_timeouts(200, 200, 0);
    let a = note("app", "same");
    assert_eq!(a.repeat_window_sec, -1);
    m.insert(a.clone(), T0);
    m.tick(T0 + 300);
    let id2 = m.insert(a, T0 + 400);
    assert!(m.is_live(id2));
    assert_eq!(m.displayed().len(), 1);
}

#[test]
fn coalesce_threshold_merges_burst_into_newest_card_in_place() {
    let mut m = NotificationModel::new();
    m.set_coalesce(3, 20000);
    let id1 = m.insert(note("app", "one"), T0);
    let id2 = m.insert(note("app", "two"), T0 + 100);
    assert_eq!(m.displayed().len(), 2);
    m.take_events();
    let id3 = m.insert(note("app", "three"), T0 + 200);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id3);
    assert_eq!(m.displayed()[0].group_count, 3);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 200));
    let events = m.take_events();
    assert!(has_closed(&events, id2, CloseReason::Expired));
    assert!(has_closed(&events, id1, CloseReason::Expired));
    let id4 = m.insert(note("app", "four"), T0 + 300);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id4);
    assert_eq!(m.displayed()[0].group_count, 4);
}

#[test]
fn coalesce_is_per_app_prefers_desktop_entry_and_skips_tagged() {
    let mut m = NotificationModel::new();
    m.set_coalesce(2, 20000);
    // Different apps do not merge.
    m.insert(note("a", "x"), T0);
    m.insert(note("b", "x"), T0 + 1);
    assert_eq!(m.displayed().len(), 2);

    // Same desktopEntry counts as the same group even with a different appName.
    let mut m = NotificationModel::new();
    m.set_coalesce(2, 20000);
    let mut n1 = note("a", "x");
    n1.desktop_entry = "same.desktop".into();
    let mut n2 = note("b", "y");
    n2.desktop_entry = "same.desktop".into();
    m.insert(n1, T0);
    let id2 = m.insert(n2, T0 + 1);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id2);
    assert_eq!(m.displayed()[0].group_count, 2);

    // Tagged notifications are never coalesced.
    let mut m = NotificationModel::new();
    m.set_coalesce(2, 20000);
    for (i, tag) in ["t1", "t2", "t3"].iter().enumerate() {
        let mut n = note("app", "x");
        n.stack_tag = (*tag).into();
        m.insert(n, T0 + i as i64);
    }
    assert_eq!(m.displayed().len(), 3);
}

#[test]
fn coalesce_zero_is_disabled() {
    let mut m = NotificationModel::new();
    m.set_coalesce(0, 20000);
    for i in 0..4 {
        m.insert(note("app", "x"), T0 + i);
    }
    assert_eq!(m.displayed().len(), 4);
    assert!(m.displayed().iter().all(|n| n.group_count == 1));
}

#[test]
fn coalesce_window_expires_old_arrivals() {
    let mut m = NotificationModel::new();
    m.set_coalesce(2, 1000);
    m.insert(note("app", "x"), T0);
    m.tick(T0 + 5000); // recent arrivals pruned
    let id2 = m.insert(note("app", "y"), T0 + 5000);
    assert_eq!(m.displayed().len(), 2);
    assert_eq!(m.displayed()[1].id, id2);
}

#[test]
fn skip_display_and_quiet_sources_suppress_but_emit_closed() {
    let mut m = NotificationModel::new();
    let mut n = note("app", "skip");
    n.skip_display = true;
    let id = m.insert(n, T0);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    assert_eq!(m.live_count(), 0);
    assert_eq!(m.hidden_count(), 0);

    // Three independent quiet sources.
    for source in 0..3 {
        let mut m = NotificationModel::new();
        match source {
            0 => m.set_do_not_disturb(true),
            1 => m.set_inhibited(true, T0),
            _ => m.set_busy_quiet(true, T0),
        }
        let id = m.insert(note("app", "quiet"), T0);
        let events = m.take_events();
        assert!(has_closed(&events, id, CloseReason::Expired), "source {source}");
        assert_eq!(m.live_count(), 0);
        assert_eq!(m.hidden_count(), 0);
        assert!(!events.iter().any(|e| matches!(e, ModelEvent::SoundWanted { .. })));
    }
}

#[test]
fn quiet_sources_are_independent_and_do_not_disturb_signal_fires() {
    let mut m = NotificationModel::new();
    m.set_inhibited(true, T0);
    m.set_busy_quiet(true, T0);
    assert!(m.is_quiet());
    m.set_inhibited(false, T0);
    assert!(m.is_quiet());
    m.set_busy_quiet(false, T0);
    assert!(!m.is_quiet());
    m.take_events();
    m.set_do_not_disturb(true);
    let events = m.take_events();
    assert!(events.iter().any(|e| matches!(e, ModelEvent::DoNotDisturbChanged { enabled: true })));
    // DND does not close or update existing cards.
    assert!(!events.iter().any(|e| matches!(e, ModelEvent::HiddenCountChanged { .. })));
}

#[test]
fn sound_override_none_low_and_category() {
    let mut m = plain();
    let mut silent = note("app", "a");
    silent.sound = "none".into();
    m.insert(silent, T0);
    assert!(!m.take_events().iter().any(|e| matches!(e, ModelEvent::SoundWanted { .. })));

    let mut bell = note("app", "b");
    bell.sound = "bell".into();
    m.insert(bell, T0 + 1);
    assert!(m.take_events().iter().any(|e| matches!(e, ModelEvent::SoundWanted { name } if name == "bell")));

    let mut low = note("app", "c");
    low.urgency = Urgency::Low;
    m.insert(low, T0 + 2);
    assert!(!m.take_events().iter().any(|e| matches!(e, ModelEvent::SoundWanted { .. })));

    let mut critical = note("app", "d");
    critical.urgency = Urgency::Critical;
    m.insert(critical, T0 + 3);
    assert!(m.take_events().iter().any(|e| matches!(e, ModelEvent::SoundWanted { name } if name == "dialog-warning")));

    let mut im = note("app", "e");
    im.category = "im.received".into();
    m.insert(im, T0 + 4);
    assert!(m.take_events().iter().any(|e| matches!(e, ModelEvent::SoundWanted { name } if name == "message-new-instant")));
}

#[test]
fn queued_notification_still_emits_sound() {
    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    m.insert(note("app", "first"), T0);
    m.take_events();
    let id2 = m.insert(note("app", "second"), T0 + 1);
    assert_eq!(m.hidden_count(), 1);
    assert_eq!(m.displayed().len(), 1);
    assert!(m.is_live(id2), "queued notifications are live but hidden");
    let events = m.take_events();
    assert!(events.iter().any(|e| matches!(e, ModelEvent::SoundWanted { name } if name == "message")));
}

#[test]
fn critical_timeout_zero_never_expires_while_ordinary_expires() {
    let mut m = NotificationModel::new();
    m.set_timeouts(200, 200, 0);
    let id_normal = m.insert(note("app", "normal"), T0);
    let mut crit = note("app", "critical");
    crit.urgency = Urgency::Critical;
    let id_crit = m.insert(crit, T0);
    m.take_events();
    m.tick(T0 + 250);
    let events = m.take_events();
    assert!(has_closed(&events, id_normal, CloseReason::Expired));
    assert!(!has_closed(&events, id_crit, CloseReason::Expired));
    assert!(m.is_live(id_crit));
    m.tick(T0 + 1_000_000);
    assert!(m.is_live(id_crit));

    // A sender-supplied timeout on a critical notification does expire.
    let mut m = NotificationModel::new();
    m.set_timeouts(200, 200, 0);
    let mut crit = note("app", "critical");
    crit.urgency = Urgency::Critical;
    crit.timeout_ms = 200;
    let id = m.insert(crit, T0);
    m.tick(T0 + 250);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    assert!(m.displayed().is_empty());
}

#[test]
fn hover_pauses_expiry_and_release_restarts_dwell() {
    let mut m = NotificationModel::new();
    m.set_timeouts(500, 500, 0);
    let id = m.insert(note("app", "hover"), T0);
    m.set_hovered(id, true, T0 + 100);
    m.tick(T0 + 1000);
    assert!(m.is_live(id));
    m.set_hovered(id, false, T0 + 1200);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 1200));
    m.tick(T0 + 1500);
    assert!(m.is_live(id));
    m.tick(T0 + 1700);
    assert!(!m.is_live(id));
    assert!(m.displayed().is_empty());
}

#[test]
fn disabling_hover_pause_restarts_dwell_for_hovered_cards() {
    let mut m = NotificationModel::new();
    m.set_timeouts(500, 500, 0);
    let id = m.insert(note("app", "hover"), T0);
    m.set_hovered(id, true, T0 + 100);
    m.set_hover_pause(false, T0 + 1200);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 1200));
    m.tick(T0 + 1500);
    assert!(m.is_live(id));
    m.tick(T0 + 1700);
    assert!(!m.is_live(id));
}

#[test]
fn dismiss_all_and_hide_for_centre_return_counts_and_close() {
    let mut m = plain();
    for i in 0..5 {
        m.insert(note("app", &format!("m{i}")), T0 + i);
    }
    assert_eq!(m.displayed().len() + m.hidden_count(), 5);
    m.take_events();
    let count = m.dismiss_all(T0 + 10);
    assert_eq!(count, 5);
    assert_eq!(m.displayed().len(), 0);
    assert_eq!(m.hidden_count(), 0);
    let events = m.take_events();
    let closed = closed_events(&events);
    assert_eq!(closed.len(), 5);
    assert!(closed.iter().all(|(_, r)| *r == CloseReason::Dismissed));

    let mut m = NotificationModel::new();
    let id = m.insert(note("app", "one"), T0);
    m.take_events();
    assert_eq!(m.hide_for_centre(T0 + 1), 1);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    assert!(m.displayed().is_empty());
    assert_eq!(m.dismiss_all(T0 + 2), 0);
    assert_eq!(m.hide_for_centre(T0 + 3), 0);
}

#[test]
fn invoke_action_emits_action_then_closed_and_removes() {
    let mut m = NotificationModel::new();
    let mut n = note("app", "with action");
    n.actions = vec!["default".into(), "Open".into(), "other".into(), "Do".into()];
    let id = m.insert(n, T0);
    m.take_events();
    m.invoke_action(id, "other", T0 + 10);
    let events = m.take_events();
    let action_pos = position_of(&events, |e| matches!(e, ModelEvent::ActionInvoked { id: i, key } if *i == id && key == "other"));
    let closed_pos = position_of(&events, |e| matches!(e, ModelEvent::Closed { id: i, reason: CloseReason::Dismissed } if *i == id));
    assert!(action_pos.is_some());
    assert!(closed_pos.is_some());
    assert!(action_pos.unwrap() < closed_pos.unwrap());
    assert!(!m.is_live(id));
    assert!(m.displayed().is_empty());
}

#[test]
fn action_roles_hide_special_keys_and_ignore_odd_trailing() {
    let m = NotificationModel::new();
    let mut n = note("app", "actions");
    n.actions = vec![
        "default".into(), "Open".into(),
        "inline-reply".into(), "Reply".into(),
        "other".into(), "Label".into(),
        "odd".into(),
    ];
    assert_eq!(m.action_buttons(&n), vec![("other".to_string(), "Label".to_string())]);
    assert!(m.has_default_action(&n));

    let mut odd = note("app", "odd");
    odd.actions = vec!["only-key".into()];
    assert!(m.action_buttons(&odd).is_empty());
    assert!(!m.has_default_action(&odd));

    let mut none = note("app", "none");
    none.actions = vec!["other".into(), "Label".into()];
    assert!(!m.has_default_action(&none));
}

#[test]
fn closing_rows_are_invisible_and_removed_after_exit() {
    let mut m = NotificationModel::new();
    m.set_exit_ms(300);
    let id = m.insert(note("app", "fade"), T0);
    m.take_events();
    assert!(m.close_id(id, CloseReason::Dismissed, T0 + 10));
    assert_eq!(m.displayed().len(), 1);
    assert!(m.displayed()[0].closing);
    assert!(!m.is_live(id));
    assert_eq!(m.row_of(id), None);
    assert_eq!(m.live_count(), 0);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Dismissed));
    assert!(events.iter().any(|e| matches!(e, ModelEvent::LiveCountChanged { count: 0 })));
    assert!(events.iter().any(|e| matches!(e, ModelEvent::DataChanged { id: Some(i) } if *i == id)));
    // A closing card cannot be closed again.
    assert!(!m.close_id(id, CloseReason::Dismissed, T0 + 20));
    m.tick(T0 + 309);
    assert_eq!(m.displayed().len(), 1);
    m.tick(T0 + 310);
    assert!(m.displayed().is_empty());
}

#[test]
fn closing_card_is_not_demoted_to_waiting() {
    let mut m = plain();
    m.set_exit_ms(300);
    m.set_timeouts(10000, 10000, 0);
    let id_a = m.insert(note("app", "a"), T0);
    m.insert(note("app", "b"), T0 + 1);
    m.close_id(id_a, CloseReason::Dismissed, T0 + 2);
    let id_c = m.insert(note("app", "c"), T0 + 3);
    // The closing row is still fading, but it was never queued.
    assert_eq!(m.displayed().iter().filter(|n| n.closing).count(), 1);
    assert!(m.waiting().is_empty());
    assert!(m.displayed().iter().any(|n| n.id == id_c));
    assert!(m.is_live(id_c));
}

#[test]
fn snooze_emits_request_with_payload_then_closes_dismissed() {
    let mut m = NotificationModel::new();
    let mut n = note("app", "snooze me");
    n.snooze_minutes = 5;
    let id = m.insert(n, T0);
    m.take_events();
    assert!(m.snooze(id, T0 + 10));
    let events = m.take_events();
    let req_pos = position_of(&events, |e| matches!(e, ModelEvent::SnoozeRequested { notification } if notification.id == id && notification.snooze_minutes == 5));
    let closed_pos = position_of(&events, |e| matches!(e, ModelEvent::Closed { id: i, reason: CloseReason::Dismissed } if *i == id));
    assert!(req_pos.is_some());
    assert!(closed_pos.is_some());
    assert!(req_pos.unwrap() < closed_pos.unwrap());
    assert!(m.displayed().is_empty());
    assert!(!m.snooze(id, T0 + 20));
    assert!(!m.close_id(424242, CloseReason::Dismissed, T0 + 30));
}

#[test]
fn reply_and_activate_emit_expected_events() {
    let mut m = NotificationModel::new();
    let id = m.insert(note("app", "reply"), T0);
    m.take_events();
    m.send_reply(id, "hello", T0 + 10);
    let events = m.take_events();
    let reply_pos = position_of(&events, |e| matches!(e, ModelEvent::Replied { id: i, text } if *i == id && text == "hello"));
    let closed_pos = position_of(&events, |e| matches!(e, ModelEvent::Closed { id: i, reason: CloseReason::Dismissed } if *i == id));
    assert!(reply_pos.unwrap() < closed_pos.unwrap());

    // Empty reply is ignored.
    let id = m.insert(note("app", "reply2"), T0 + 20);
    m.take_events();
    m.send_reply(id, "", T0 + 30);
    assert!(m.is_live(id));
    assert!(!m.take_events().iter().any(|e| matches!(e, ModelEvent::Replied { .. })));

    let id = m.insert(note("app", "activate"), T0 + 40);
    m.take_events();
    m.activate(id, "default", Some("token-1"), T0 + 50);
    let events = m.take_events();
    let token_pos = position_of(&events, |e| matches!(e, ModelEvent::ActivationToken { id: i, token } if *i == id && token == "token-1"));
    let action_pos = position_of(&events, |e| matches!(e, ModelEvent::ActionInvoked { id: i, key } if *i == id && key == "default"));
    let closed_pos = position_of(&events, |e| matches!(e, ModelEvent::Closed { id: i, reason: CloseReason::Dismissed } if *i == id));
    assert!(token_pos.unwrap() < action_pos.unwrap());
    assert!(action_pos.unwrap() < closed_pos.unwrap());

    // Without a token, activation is simply the action.
    let id = m.insert(note("app", "activate2"), T0 + 60);
    m.take_events();
    m.activate(id, "default", None, T0 + 70);
    let events = m.take_events();
    assert!(!events.iter().any(|e| matches!(e, ModelEvent::ActivationToken { .. })));
    assert!(events.iter().any(|e| matches!(e, ModelEvent::ActionInvoked { .. })));
}

#[test]
fn lock_screen_hide_closes_and_hide_content_redacts() {
    let mut m = NotificationModel::new();
    m.set_screen_locked(true, T0);
    let mut hidden = note("app", "secret");
    hidden.lock_privacy = LockPrivacy::Hide;
    let id_hidden = m.insert(hidden, T0 + 1);
    let events = m.take_events();
    assert!(has_closed(&events, id_hidden, CloseReason::Expired));
    assert_eq!(m.displayed().len(), 0);

    let mut redacted = note("app", "visible summary");
    redacted.body = "visible body".into();
    redacted.lock_privacy = LockPrivacy::HideContent;
    let id_redacted = m.insert(redacted, T0 + 2);
    assert_eq!(m.displayed().len(), 1);
    assert!(m.is_live(id_redacted));
    let shown = m.displayed()[0].clone();
    assert_eq!(m.visible_summary(&shown), "Notification hidden");
    assert_eq!(m.visible_body(&shown), "");
    m.take_events();
    m.set_screen_locked(false, T0 + 3);
    assert_eq!(m.visible_summary(&shown), "visible summary");
    assert_eq!(m.visible_body(&shown), "visible body");
    assert!(m.take_events().iter().any(|e| matches!(e, ModelEvent::DataChanged { id: None })));

    // A notification with Hide is shown while unlocked, then closed when locked.
    let mut m = NotificationModel::new();
    let mut hidden = note("app", "secret");
    hidden.lock_privacy = LockPrivacy::Hide;
    let id = m.insert(hidden, T0);
    assert!(m.is_live(id));
    m.take_events();
    m.set_screen_locked(true, T0 + 1);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    assert!(m.displayed().is_empty());

    // Default privacy HideContent applies when Unset.
    let mut m = NotificationModel::new();
    m.set_lock_privacy_default(LockPrivacy::HideContent);
    m.set_screen_locked(true, T0);
    let id = m.insert(note("app", "sum"), T0 + 1);
    assert!(m.is_live(id));
    let shown = m.displayed()[0].clone();
    assert_eq!(m.visible_summary(&shown), "Notification hidden");
    assert_eq!(m.visible_body(&shown), "");
}

#[test]
fn idle_holds_expiry_and_resume_restarts_dwell_timers() {
    let mut m = NotificationModel::new();
    m.set_timeouts(500, 500, 0);
    let id = m.insert(note("app", "idle"), T0);
    m.set_user_idle(true, T0 + 100);
    assert!(!m.timer_wanted());
    m.tick(T0 + 1000);
    assert!(m.is_live(id));
    m.set_user_idle(false, T0 + 1200);
    assert_eq!(m.displayed()[0].displayed_at, Some(T0 + 1200));
    assert!(m.timer_wanted());
    m.tick(T0 + 1500);
    assert!(m.is_live(id));
    m.tick(T0 + 1700);
    assert!(!m.is_live(id));
    assert!(m.displayed().is_empty());

    // Setting the idle threshold resets the idle flag (KIdleTime re-arm).
    let mut m = NotificationModel::new();
    m.set_user_idle(true, T0);
    assert!(m.user_idle());
    m.set_idle_threshold_ms(5000);
    assert!(!m.user_idle());
    assert_eq!(m.settings.idle_threshold_ms, 5000);
}

#[test]
fn timer_wanted_reflects_waiting_and_expiring_cards() {
    let mut m = plain();
    assert!(!m.timer_wanted());
    assert_eq!(m.next_deadline_ms(), None);
    m.set_timeouts(4000, 6000, 0);
    let id = m.insert(note("app", "normal"), T0);
    assert!(m.is_live(id));
    assert!(m.timer_wanted());
    assert_eq!(m.next_deadline_ms(), Some(T0 + 6000));
    // A never-expiring card stops the timer.
    let mut m = NotificationModel::new();
    m.set_timeouts(0, 0, 0);
    let id = m.insert(note("app", "forever"), T0);
    assert!(!m.timer_wanted());
    m.tick(T0 + 1_000_000);
    assert!(m.is_live(id));
}

#[test]
fn setter_clamps_and_settings_defaults() {
    let mut m = NotificationModel::new();
    assert_eq!(m.settings.limit, 4);
    assert!(m.settings.indicate_hidden);
    assert_eq!(m.settings.timeout_low_ms, 4000);
    assert_eq!(m.settings.timeout_normal_ms, 6000);
    assert_eq!(m.settings.timeout_critical_ms, 0);
    assert!(m.settings.hover_pause);
    assert_eq!(m.settings.exit_ms, 0);
    assert_eq!(m.settings.coalesce_threshold, 3);
    assert_eq!(m.settings.coalesce_window_ms, 20000);
    assert_eq!(m.settings.lock_privacy_default, LockPrivacy::Show);
    m.set_timeouts(-1, -5, -9);
    assert_eq!((m.settings.timeout_low_ms, m.settings.timeout_normal_ms, m.settings.timeout_critical_ms), (0, 0, 0));
    m.set_exit_ms(5000);
    assert_eq!(m.settings.exit_ms, 2000);
    m.set_exit_ms(-5);
    assert_eq!(m.settings.exit_ms, 0);
    m.set_coalesce(10, -100);
    assert_eq!(m.settings.coalesce_threshold, 10);
    assert_eq!(m.settings.coalesce_window_ms, 0);
    m.set_idle_threshold_ms(-5);
    assert_eq!(m.settings.idle_threshold_ms, 0);
}

#[test]
fn ui_roles_for_icons_replies_progress_and_time() {
    let m = NotificationModel::new();
    let mut n = note("app", "summary");
    n.id = 7;
    assert_eq!(m.icon_source(&n), "");
    n.app_icon = "firefox".into();
    assert_eq!(m.icon_source(&n), "image://icon/firefox");
    n.image = notihub_core::notification::ImageData::from_rgba(1, 1, &[1, 2, 3, 4]);
    assert_eq!(m.icon_source(&n), "image://notifyimage/7");
    assert_eq!(m.reply_placeholder(&n), "Reply…");
    assert_eq!(m.reply_submit_text(&n), "Send");
    n.reply_placeholder = "Type…".into();
    n.reply_submit_text = "Go".into();
    assert_eq!(m.reply_placeholder(&n), "Type…");
    assert_eq!(m.reply_submit_text(&n), "Go");
    n.received = T0;
    assert_eq!(m.when_label(&n, T0 + 30_000), "now");
    assert_eq!(m.when_label(&n, T0 + 90_000), "1m ago");
    assert_eq!(m.when_label(&n, T0 + 3_599_000), "59m ago");
    let hhmm = m.when_label(&n, T0 + 3_600_000);
    assert_eq!(hhmm.len(), 5, "{hhmm}");
    assert_eq!(hhmm.as_bytes()[2], b':');
    assert_eq!(n.group_key(), "app");
    n.desktop_entry = "app.desktop".into();
    assert_eq!(n.group_key(), "app.desktop");
}

#[test]
fn image_lookup_covers_displayed_and_waiting() {
    let mut m = NotificationModel::new();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    m.set_timeouts(0, 0, 0);
    let mut shown = note("app", "shown");
    shown.id = 11;
    shown.image = notihub_core::notification::ImageData::from_rgba(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]);
    let mut queued = note("app", "queued");
    queued.id = 12;
    queued.image = notihub_core::notification::ImageData::from_rgba(1, 1, &[9, 9, 9, 9]);
    m.insert(shown, T0);
    m.insert(queued, T0 + 1);
    assert_eq!(m.image_for(11).unwrap().width, 2);
    assert_eq!(m.image_for(12).unwrap().width, 1);
    assert!(m.image_for(99).is_none());
}

#[test]
fn unknown_ids_and_empty_model_are_no_ops() {
    let mut m = NotificationModel::new();
    assert!(!m.close_id(1, CloseReason::Dismissed, T0));
    assert_eq!(m.dismiss_all(T0), 0);
    assert_eq!(m.hide_for_centre(T0), 0);
    assert!(!m.snooze(1, T0));
    m.send_reply(1, "text", T0);
    m.invoke_action(1, "key", T0);
    m.activate(1, "default", Some("token"), T0);
    let events = m.take_events();
    assert!(events.is_empty(), "stale ids must not produce events: {events:?}");
    assert_eq!(m.displayed().len(), 0);
    assert_eq!(m.hidden_count(), 0);
}

#[test]
fn closed_ids_do_not_emit_actions_replies_or_activation_tokens() {
    let mut m = NotificationModel::new();
    let id = m.insert(note("app", "one"), T0);
    m.take_events();
    m.close_id(id, CloseReason::Dismissed, T0 + 1);
    m.take_events();
    assert!(!m.is_live(id));
    m.invoke_action(id, "default", T0 + 2);
    m.send_reply(id, "hello", T0 + 3);
    m.activate(id, "default", Some("token"), T0 + 4);
    let events = m.take_events();
    assert!(events.is_empty(), "closed ids must not produce events: {events:?}");
    assert!(!m.is_live(id));
}

#[test]
fn lock_screen_does_not_promote_queued_hide_notification() {
    // exit_ms == 0: locking closes the displayed Hide card and drops the
    // queued Hide card; the freed slot must not promote it.
    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    let mut shown = note("app", "visible");
    shown.lock_privacy = LockPrivacy::Hide;
    let id_shown = m.insert(shown, T0);
    let mut queued = note("app", "secret");
    queued.lock_privacy = LockPrivacy::Hide;
    let id_hide = m.insert(queued, T0 + 1);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.waiting().len(), 1);
    m.take_events();
    m.set_screen_locked(true, T0 + 2);
    let events = m.take_events();
    assert!(has_closed(&events, id_shown, CloseReason::Expired));
    assert!(has_closed(&events, id_hide, CloseReason::Expired));
    assert!(!m.is_live(id_hide));
    assert!(m.displayed().is_empty());
    assert!(m.waiting().is_empty());

    // A displayed Show card stays visible; the queued Hide row is still
    // dropped on lock and must not appear when the Show card closes later.
    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    let id_show = m.insert(note("app", "visible"), T0);
    let mut queued = note("app", "secret");
    queued.lock_privacy = LockPrivacy::Hide;
    let id_hide = m.insert(queued, T0 + 1);
    m.take_events();
    m.set_screen_locked(true, T0 + 2);
    let events = m.take_events();
    assert!(has_closed(&events, id_hide, CloseReason::Expired));
    assert_eq!(m.waiting().len(), 0);
    assert!(m.is_live(id_show));
    m.close_id(id_show, CloseReason::Dismissed, T0 + 3);
    assert!(m.displayed().is_empty());
    assert!(!m.is_live(id_hide));

    // exit_ms > 0: the Hide card fades out and the queued Hide row is dropped
    // instead of being promoted when the slot frees up.
    let mut m = plain();
    m.set_exit_ms(300);
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    let mut shown = note("app", "visible");
    shown.lock_privacy = LockPrivacy::Hide;
    let id_shown = m.insert(shown, T0);
    let mut queued = note("app", "secret");
    queued.lock_privacy = LockPrivacy::Hide;
    let id_hide = m.insert(queued, T0 + 1);
    m.take_events();
    m.set_screen_locked(true, T0 + 2);
    let events = m.take_events();
    assert!(has_closed(&events, id_shown, CloseReason::Expired));
    assert!(has_closed(&events, id_hide, CloseReason::Expired));
    assert_eq!(m.waiting().len(), 0);
    m.tick(T0 + 400);
    assert!(m.displayed().is_empty());
    assert!(!m.is_live(id_hide));
}

#[test]
fn hot_reloading_lock_privacy_hides_unset_notifications_while_locked() {
    // Default Show -> Hide while locked closes Unset rows in both queues.
    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    m.set_lock_privacy_default(LockPrivacy::Show);
    m.set_screen_locked(true, T0);
    let id_shown = m.insert(note("app", "secret"), T0 + 1);
    let id_queued = m.insert(note("app", "queued secret"), T0 + 2);
    assert!(m.is_live(id_shown));
    assert!(m.is_live(id_queued));
    m.take_events();
    m.set_lock_privacy_default(LockPrivacy::Hide);
    let events = m.take_events();
    assert!(has_closed(&events, id_shown, CloseReason::Expired));
    assert!(has_closed(&events, id_queued, CloseReason::Expired));
    assert!(!m.is_live(id_shown));
    assert!(!m.is_live(id_queued));
    assert!(m.waiting().is_empty());
    assert!(m.timer_wanted());
    m.tick(T0 + 10);
    assert!(m.displayed().is_empty());

    // Default Show -> HideContent while locked redacts existing Unset rows.
    let mut m = plain();
    m.set_lock_privacy_default(LockPrivacy::Show);
    m.set_screen_locked(true, T0);
    let id = m.insert(note("app", "private summary"), T0 + 1);
    let shown = m.displayed()[0].clone();
    assert_eq!(m.visible_summary(&shown), "private summary");
    m.take_events();
    m.set_lock_privacy_default(LockPrivacy::HideContent);
    assert!(m.is_live(id));
    let events = m.take_events();
    assert!(events.iter().any(|e| matches!(e, ModelEvent::DataChanged { id: None })));
    let shown = m.displayed()[0].clone();
    assert_eq!(m.visible_summary(&shown), "Notification hidden");
    assert_eq!(m.visible_body(&shown), "");
}

#[test]
fn demoted_hovered_card_clears_hover_and_expires_after_repromotion() {
    let mut m = NotificationModel::new();
    m.set_coalesce(0, 0);
    m.set_timeouts(500, 500, 0);
    m.set_limit(2, T0);
    let id_a = m.insert(note("app", "a"), T0);
    let id_b = m.insert(note("app", "b"), T0 + 10);
    assert_eq!(m.displayed().len(), 2);
    m.set_hovered(id_b, true, T0 + 20);
    let id_c = m.insert(note("app", "c"), T0 + 30);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, id_a);
    assert_eq!(m.waiting().len(), 2);
    assert_eq!(m.waiting()[0].id, id_b);
    assert_eq!(m.waiting()[1].id, id_c);
    // Closing A frees the slots; the demoted B is promoted fresh and must
    // expire normally instead of staying pinned by its stale hover state.
    assert!(m.close_id(id_a, CloseReason::Dismissed, T0 + 40));
    assert_eq!(m.displayed().len(), 2);
    let b_row = m.displayed().iter().position(|n| n.id == id_b).unwrap();
    assert_eq!(m.displayed()[b_row].displayed_at, Some(T0 + 40));
    assert!(m.timer_wanted());
    m.tick(T0 + 540);
    assert!(!m.is_live(id_b));
    assert!(m.displayed().is_empty());
}

#[test]
fn timer_wanted_true_while_closing_row_waits_for_exit() {
    let mut m = NotificationModel::new();
    m.set_exit_ms(300);
    m.set_timeouts(0, 0, 0);
    let id = m.insert(note("app", "fade"), T0);
    m.close_id(id, CloseReason::Dismissed, T0 + 10);
    assert_eq!(m.live_count(), 0);
    assert!(m.displayed()[0].closing);
    assert!(m.timer_wanted());
    assert_eq!(m.next_deadline_ms(), Some(T0 + 310));
    m.tick(T0 + 310);
    assert!(m.displayed().is_empty());
    assert!(!m.timer_wanted());
}

fn test_image(width: u32) -> notihub_core::notification::ImageData {
    notihub_core::notification::ImageData::from_rgba(width, 1, &vec![7u8; (width * 4) as usize])
}

#[test]
fn locked_closing_hide_rows_clear_content_and_never_expose_visible_text() {
    let mut m = plain();
    m.set_exit_ms(300);
    let mut hidden = note("app", "secret summary");
    hidden.body = "secret body".into();
    hidden.lock_privacy = LockPrivacy::Hide;
    hidden.image = test_image(1);
    let id = m.insert(hidden, T0);
    assert!(m.is_live(id));
    m.take_events();

    m.set_screen_locked(true, T0 + 10);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    // The closing row stays for the fade-out, but its payload is gone at once.
    assert_eq!(m.displayed().len(), 1);
    let row = m.displayed()[0].clone();
    assert!(row.closing);
    assert_eq!(row.summary, "");
    assert_eq!(row.body, "");
    assert!(!row.image.is_valid());
    assert!(!m.image_for(id).unwrap().is_valid());
    assert_eq!(m.visible_summary(&row), "");
    assert_eq!(m.visible_body(&row), "");
    m.tick(T0 + 309);
    assert_eq!(m.displayed().len(), 1);
    m.tick(T0 + 310);
    assert!(m.displayed().is_empty());
}

#[test]
fn hot_reloading_default_to_hide_clears_closing_rows_immediately() {
    let mut m = plain();
    m.set_exit_ms(300);
    m.set_lock_privacy_default(LockPrivacy::Show);
    m.set_screen_locked(true, T0);
    let mut n = note("app", "private summary");
    n.body = "private body".into();
    n.image = test_image(1);
    let id = m.insert(n, T0 + 1);
    assert!(m.is_live(id));
    m.take_events();

    m.set_lock_privacy_default(LockPrivacy::Hide);
    let events = m.take_events();
    assert!(has_closed(&events, id, CloseReason::Expired));
    assert_eq!(m.displayed().len(), 1);
    let row = m.displayed()[0].clone();
    assert!(row.closing);
    assert_eq!(row.summary, "");
    assert_eq!(row.body, "");
    assert!(!row.image.is_valid());
    assert_eq!(m.visible_summary(&row), "");
    assert_eq!(m.visible_body(&row), "");
    // No clock was supplied, so the next tick removes the empty row.
    m.tick(T0 + 2);
    assert!(m.displayed().is_empty());
}

#[test]
fn locking_clears_rows_already_fading_out_with_hide_privacy() {
    let mut m = plain();
    m.set_exit_ms(300);
    m.set_lock_privacy_default(LockPrivacy::Hide);
    let mut n = note("app", "secret summary");
    n.body = "secret body".into();
    n.image = test_image(1);
    let id = m.insert(n, T0);
    assert!(m.close_id(id, CloseReason::Dismissed, T0 + 10));
    assert_eq!(m.displayed()[0].summary, "secret summary");
    assert_eq!(m.displayed()[0].body, "secret body");
    m.take_events();

    m.set_screen_locked(true, T0 + 20);
    let row = m.displayed()[0].clone();
    assert!(row.closing);
    assert_eq!(row.summary, "");
    assert_eq!(row.body, "");
    assert!(!row.image.is_valid());
    assert_eq!(m.visible_summary(&row), "");
    assert_eq!(m.visible_body(&row), "");
    // It was already closed before the lock, so locking must not close it again.
    assert!(!m.take_events().iter().any(|e| matches!(e, ModelEvent::Closed { .. })));
}

#[test]
fn locked_closing_hide_content_row_only_exposes_placeholder() {
    let mut m = plain();
    m.set_exit_ms(300);
    let mut n = note("app", "secret summary");
    n.body = "secret body".into();
    n.lock_privacy = LockPrivacy::HideContent;
    let id = m.insert(n, T0);
    assert!(m.close_id(id, CloseReason::Dismissed, T0 + 10));
    m.set_screen_locked(true, T0 + 20);
    let row = m.displayed()[0].clone();
    assert!(row.closing);
    assert_eq!(m.visible_summary(&row), "Notification hidden");
    assert_eq!(m.visible_body(&row), "");
}

#[test]
fn replace_by_tag_skips_closing_rows() {
    let mut m = plain();
    m.set_exit_ms(300);
    let mut old = note("app", "old");
    old.stack_tag = "tag".into();
    let id_old = m.insert(old, T0);
    assert!(m.close_id(id_old, CloseReason::Dismissed, T0 + 10));
    m.take_events();

    let mut new = note("app", "new");
    new.stack_tag = "tag".into();
    let id_new = m.insert(new, T0 + 20);
    let events = m.take_events();
    assert!(events.iter().all(|e| !matches!(e, ModelEvent::Closed { id, .. } if *id == id_old)),
        "closing row must not be closed/replaced again: {events:?}");
    assert!(m.is_live(id_new));
    assert_eq!(m.displayed().iter().filter(|n| n.id == id_new).count(), 1);
    let old_row = m.displayed().iter().find(|n| n.id == id_old).unwrap();
    assert!(old_row.closing);
    assert_eq!(old_row.summary, "old");
    assert_eq!(m.displayed().iter().filter(|n| n.closing).count(), 1);
    assert!(m.timer_wanted());
    m.tick(T0 + 320);
    assert!(m.displayed().iter().all(|n| n.id != id_old));
    assert!(m.is_live(id_new));
}

#[test]
fn replace_by_id_inherits_image_in_displayed_and_waiting() {
    let mut m = plain();
    let mut first = note("app", "first");
    first.id = 42;
    first.image = test_image(2);
    m.insert(first, T0);
    let mut second = note("app", "second");
    second.id = 42;
    assert_eq!(m.insert(second, T0 + 1), 42);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].summary, "second");
    assert_eq!(m.displayed()[0].image.width, 2);

    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    m.insert(note("app", "shown"), T0);
    let mut queued = note("app", "queued");
    queued.id = 77;
    queued.image = test_image(3);
    m.insert(queued, T0 + 1);
    assert_eq!(m.waiting().len(), 1);
    let mut updated = note("app", "updated");
    updated.id = 77;
    assert_eq!(m.insert(updated, T0 + 2), 77);
    assert_eq!(m.waiting().len(), 1);
    assert_eq!(m.waiting()[0].summary, "updated");
    assert_eq!(m.waiting()[0].image.width, 3);
}

#[test]
fn replace_by_tag_inherits_image_in_displayed_and_waiting() {
    let mut m = plain();
    let mut first = note("app", "old");
    first.id = 10;
    first.stack_tag = "tag".into();
    first.image = test_image(2);
    m.insert(first, T0);
    let mut second = note("app", "new");
    second.id = 11;
    second.stack_tag = "tag".into();
    assert_eq!(m.insert(second, T0 + 1), 11);
    assert_eq!(m.displayed().len(), 1);
    assert_eq!(m.displayed()[0].id, 11);
    assert_eq!(m.displayed()[0].summary, "new");
    assert_eq!(m.displayed()[0].image.width, 2);

    let mut m = plain();
    m.set_limit(1, T0);
    m.set_indicate_hidden(false, T0);
    m.insert(note("other", "shown"), T0);
    let mut queued = note("app", "queued");
    queued.id = 20;
    queued.stack_tag = "tag".into();
    queued.image = test_image(4);
    m.insert(queued, T0 + 1);
    assert_eq!(m.waiting().len(), 1);
    let mut replacement = note("app", "replacement");
    replacement.id = 21;
    replacement.stack_tag = "tag".into();
    assert_eq!(m.insert(replacement, T0 + 2), 21);
    assert_eq!(m.waiting().len(), 1);
    assert_eq!(m.waiting()[0].id, 21);
    assert_eq!(m.waiting()[0].summary, "replacement");
    assert_eq!(m.waiting()[0].image.width, 4);
}

#[test]
fn dismiss_all_and_hide_for_centre_count_only_live_rows() {
    let mut m = plain();
    m.set_exit_ms(300);
    let a = m.insert(note("app", "a"), T0);
    let b = m.insert(note("app", "b"), T0 + 1);
    assert!(m.close_id(a, CloseReason::Dismissed, T0 + 10));
    assert_eq!(m.dismiss_all(T0 + 20), 1);
    assert_eq!(m.dismiss_all(T0 + 30), 0);
    assert!(!m.is_live(b));
    assert_eq!(m.displayed().len(), 2);
    m.tick(T0 + 310);
    assert_eq!(m.displayed().len(), 1);
    m.tick(T0 + 330);
    assert!(m.displayed().is_empty());

    let mut m = plain();
    m.set_exit_ms(300);
    let a = m.insert(note("app", "a"), T0);
    let b = m.insert(note("app", "b"), T0 + 1);
    assert!(m.close_id(a, CloseReason::Dismissed, T0 + 10));
    assert_eq!(m.hide_for_centre(T0 + 20), 1);
    assert_eq!(m.hide_for_centre(T0 + 30), 0);
    assert!(!m.is_live(b));
    assert_eq!(m.displayed().len(), 2);
}

// Failed snooze persistence: the closing row must be revived in place, with
// no duplicate waiting copy, no second Closed event and no new sound.
#[test]
fn restore_snoozed_revives_closing_row_without_duplicate_events() {
    let mut m = plain();
    m.set_exit_ms(300);
    let mut n = note("app", "keep me");
    n.timeout_ms = 0;
    let id = m.insert(n, T0);
    m.take_events();
    assert!(m.snooze(id, T0 + 10));
    let events = m.take_events();
    let payload = events
        .iter()
        .find_map(|e| match e {
            ModelEvent::SnoozeRequested { notification } => Some(notification.clone()),
            _ => None,
        })
        .expect("snooze emits the captured notification");
    assert!(m.displayed().iter().any(|row| row.id == id && row.closing));

    m.restore_snoozed(payload, T0 + 20);

    assert_eq!(m.displayed().len(), 1, "no duplicate row may be inserted");
    assert!(m.waiting().is_empty(), "no waiting duplicate may be created");
    let row = &m.displayed()[0];
    assert_eq!(row.id, id);
    assert!(!row.closing, "restored row must be live again");
    assert_eq!(row.summary, "keep me");
    assert_eq!(row.displayed_at, Some(T0 + 20));
    let events = m.take_events();
    assert!(
        !events.iter().any(|e| matches!(e, ModelEvent::Closed { .. } | ModelEvent::SoundWanted { .. })),
        "rollback must not emit a second Closed or SoundWanted: {events:?}"
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, ModelEvent::DataChanged { id: Some(i) } if *i == id)));
    // The old fade deadline must not remove the revived row later.
    m.tick(T0 + 400);
    assert!(m.is_live(id));
    assert_eq!(m.displayed().len(), 1);
}

// When exit animations are disabled the snoozed row is removed immediately;
// restore must put exactly one live copy back without sound or Closed events.
#[test]
fn restore_snoozed_reinserts_removed_row_without_duplicate_events() {
    let mut m = plain();
    let mut n = note("app", "still here");
    n.timeout_ms = 0;
    let id = m.insert(n, T0);
    let payload = m.notification(id).cloned().unwrap();
    m.take_events();
    assert!(m.snooze(id, T0 + 10));
    assert!(m.displayed().is_empty());
    assert!(!m.is_live(id));
    m.take_events();

    m.restore_snoozed(payload, T0 + 20);

    assert_eq!(m.displayed().len(), 1, "restored card must be displayed once");
    assert!(m.waiting().is_empty());
    assert!(m.is_live(id));
    assert_eq!(m.displayed()[0].id, id);
    assert_eq!(m.displayed()[0].summary, "still here");
    let events = m.take_events();
    assert!(
        !events.iter().any(|e| matches!(e, ModelEvent::Closed { .. } | ModelEvent::SoundWanted { .. })),
        "restore must stay silent: {events:?}"
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, ModelEvent::DataChanged { id: Some(i) } if *i == id)));
}
