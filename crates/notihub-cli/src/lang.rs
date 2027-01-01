//! Language selection for the CLI tools.
//!
//! The configured `[Notifications] Language` value takes priority; `system`
//! follows the locale with the POSIX LC_ALL > LC_MESSAGES > LANG precedence.
//! Resolution happens on every invocation so a language change takes effect
//! without restarting anything.

use notihub_core::config::Config;
use notihub_core::i18n::{Lang, Language};
use notihub_core::paths::XdgPaths;

/// Resolve a concrete language from a configured value and explicit locale
/// variables. `None` or an unknown config value behaves like `system`.
pub fn resolve_lang_from(
    config_value: Option<&str>,
    lc_all: Option<&str>,
    lc_messages: Option<&str>,
    lang: Option<&str>,
) -> Lang {
    let configured = Language::from_config_value(config_value);
    match configured {
        Language::System => Lang::from_locale_vars(lc_all, lc_messages, lang),
        Language::En => Lang::En,
        Language::ZhCn => Lang::ZhCn,
    }
}

/// Read the user/system configuration at `paths` and resolve the language.
pub fn resolve_language(paths: &XdgPaths) -> Lang {
    let config = Config::with_paths(paths.user_config_file(), paths.system_config_file());
    let configured = config.get("Notifications", "Language");
    let env_value = |name: &str| std::env::var(name).ok();
    resolve_lang_from(
        configured.as_deref(),
        env_value("LC_ALL").as_deref(),
        env_value("LC_MESSAGES").as_deref(),
        env_value("LANG").as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_language_wins_over_locale() {
        assert_eq!(resolve_lang_from(Some("en"), Some("zh_CN.UTF-8"), None, None), Lang::En);
        assert_eq!(resolve_lang_from(Some("zh_CN"), Some("C"), None, Some("en_US.UTF-8")), Lang::ZhCn);
    }

    #[test]
    fn system_follows_locale_precedence() {
        assert_eq!(resolve_lang_from(Some("system"), Some("zh_CN.UTF-8"), Some("en_US"), Some("en_US")), Lang::ZhCn);
        assert_eq!(resolve_lang_from(None, None, Some("zh_CN.UTF-8"), Some("en_US")), Lang::ZhCn);
        assert_eq!(resolve_lang_from(None, Some(""), Some(""), Some("zh_CN")), Lang::ZhCn);
        assert_eq!(resolve_lang_from(None, Some("C"), Some("zh_CN"), Some("zh_CN")), Lang::En);
        assert_eq!(resolve_lang_from(Some("bogus"), None, None, Some("zh_CN")), Lang::ZhCn);
    }

    #[test]
    fn english_is_the_default() {
        assert_eq!(resolve_lang_from(None, None, None, None), Lang::En);
    }
}
