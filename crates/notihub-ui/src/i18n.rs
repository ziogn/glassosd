// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Thin wrapper around `notihub_core::i18n` so views can translate with one
//! resolved language per snapshot.

use crate::model::UISnapshot;
use notihub_core::i18n::{self, Lang, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I18n {
    pub lang: Lang,
}

impl Default for I18n {
    fn default() -> Self {
        Self { lang: Lang::En }
    }
}

impl I18n {
    /// Resolve the configured language (`system`, `en`, `zh_CN`) to a concrete
    /// catalog and pick up the value from the snapshot.
    pub fn from_snapshot(snapshot: &UISnapshot) -> Self {
        let configured = snapshot
            .config
            .values
            .get("Notifications")
            .and_then(|g| g.get("Language"))
            .map(String::as_str)
            .or_else(|| {
                if snapshot.config.language.is_empty() { None } else { Some(snapshot.config.language.as_str()) }
            });
        Self { lang: Language::from_config_value(configured).resolve() }
    }

    pub fn t(&self, key: &str) -> String {
        i18n::lookup(self.lang, key)
    }

    pub fn tf(&self, key: &str, args: &[&str]) -> String {
        i18n::lookupf(self.lang, key, args)
    }

    /// Translate a string produced by the daemon: when the catalog has an
    /// entry for it (keys are the English source strings) use the localized
    /// text, otherwise keep the source text untouched.
    pub fn maybe(&self, source: &str) -> String {
        if source.is_empty() { return String::new(); }
        let hit = i18n::lookup(self.lang, source);
        if hit == source { source.to_string() } else { hit }
    }

    /// Pick from an inline `en` / `zh_CN` pair.
    pub fn pick(&self, en: &str, zh: &str) -> String {
        match self.lang {
            Lang::ZhCn => zh.to_string(),
            _ => en.to_string(),
        }
    }
}

/// Map the configured language value to a label without needing a snapshot.
pub fn language_label(value: &str) -> String {
    i18n::language_label(Language::from_config_value(Some(value)))
}

/// Position / enum labels used by the configuration view.
pub fn enum_label(i18n: &I18n, group: &str, key: &str, value: &str) -> String {
    let base = match (group, key) {
        ("Notifications", "LockscreenPrivacy") => match value {
            "show" => i18n.pick("Show in full", "完整显示"),
            "hide-content" => i18n.pick("Hide content", "隐藏内容"),
            "hide" => i18n.pick("Hide completely", "完全隐藏"),
            other => return other.to_string(),
        },
        ("Notifications", "Language") => return language_label(value),
        ("Appearance", "NotifyPosition") | ("Popups", "NotifyPosition") => match value {
            "top-left" => i18n.pick("Top left", "左上"),
            "top-centre" | "top-center" => i18n.pick("Top centre", "顶部居中"),
            "top-right" => i18n.pick("Top right", "右上"),
            "bottom-left" => i18n.pick("Bottom left", "左下"),
            "bottom-centre" | "bottom-center" => i18n.pick("Bottom centre", "底部居中"),
            "bottom-right" => i18n.pick("Bottom right", "右下"),
            other => return other.to_string(),
        },
        ("Appearance", "CentrePosition") => match value {
            "right" => i18n.pick("Right", "右侧"),
            "left" => i18n.pick("Left", "左侧"),
            other => return other.to_string(),
        },
        _ => return value.to_string(),
    };
    format!("{value} · {base}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UISnapshot;

    #[test]
    fn language_switch_changes_catalog() {
        let mut snap = UISnapshot::default();
        snap.config.language = "en".into();
        let en = I18n::from_snapshot(&snap);
        assert_eq!(en.lang, Lang::En);
        snap.config.values.entry("Notifications".into()).or_default().insert("Language".into(), "zh_CN".into());
        let zh = I18n::from_snapshot(&snap);
        assert_eq!(zh.lang, Lang::ZhCn);
        assert_ne!(en.t("Notifications"), zh.t("Notifications"));
    }

    #[test]
    fn maybe_keeps_unknown_text() {
        let i = I18n::default();
        assert_eq!(i.maybe("some raw text"), "some raw text");
    }

    #[test]
    fn position_labels_are_prefixed_with_value() {
        let i = I18n::default();
        assert!(enum_label(&i, "Appearance", "NotifyPosition", "top-right").starts_with("top-right"));
    }
}
