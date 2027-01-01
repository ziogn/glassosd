//! Localized CLI messages.
//!
//! Strings shared with the GUI live in `notihub-core::i18n`. The CLI adds a
//! small bilingual catalog for command-specific errors and usage lines that
//! the core catalog does not carry.

use notihub_core::i18n::{interpolate, lookup, Lang};

/// A message identified by its English source text, plus interpolation args.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msg {
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Msg {
    pub fn plain(key: &'static str) -> Self {
        Self { key, args: Vec::new() }
    }

    pub fn new<I, S>(key: &'static str, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            key,
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    pub fn render(&self, lang: Lang) -> String {
        let refs: Vec<&str> = self.args.iter().map(String::as_str).collect();
        trf(lang, self.key, &refs)
    }
}

/// Translate a CLI-only message key. Keys missing from the CLI table fall back
/// to the core catalog (which itself falls back to English).
pub fn tr(lang: Lang, key: &str) -> String {
    if lang == Lang::ZhCn {
        if let Some(zh) = cli_zh(key) {
            return zh.to_string();
        }
    }
    lookup(lang, key)
}

pub fn trf(lang: Lang, key: &str, args: &[&str]) -> String {
    interpolate(&tr(lang, key), args)
}

/// Simplified Chinese translations for keys defined by the CLI itself.
fn cli_zh(key: &str) -> Option<&'static str> {
    EXTRA_ZH.iter().find(|(en, _)| *en == key).map(|(_, zh)| *zh)
}

const EXTRA_ZH: &[(&str, &str)] = &[
    ("Unexpected argument: %1", "多余的参数：%1"),
    ("usage: notihubctl dnd [on|off|toggle]", "用法：notihubctl dnd [on|off|toggle]"),
    ("history takes 'show' or 'hide'", "history 只接受 'show' 或 'hide'"),
    ("usage: notihubctl osd volume|mic|brightness|text …", "用法：notihubctl osd volume|mic|brightness|text …"),
    ("Invalid value for osd volume: %1", "osd volume 的值无效：%1"),
    ("Invalid value for osd mic: %1", "osd mic 的值无效：%1"),
    ("Invalid value for osd brightness: %1", "osd brightness 的值无效：%1"),
    ("usage: notihubctl theme [dark|light]", "用法：notihubctl theme [dark|light]"),
    ("usage: notihubctl layer [top|overlay]", "用法：notihubctl layer [top|overlay]"),
    ("usage: notihubctl blur [auto|on|off]", "用法：notihubctl blur [auto|on|off]"),
    ("usage: notihubctl level [segmented|bar]", "用法：notihubctl level [segmented|bar]"),
    ("usage: notihubctl focus-set <name> [allow=A,B] [block=C,D]", "用法：notihubctl focus-set <name> [allow=A,B] [block=C,D]"),
    ("usage: notihubctl focus-del <name>", "用法：notihubctl focus-del <name>"),
    ("usage: notihubctl search <text>", "用法：notihubctl search <text>"),
    ("usage: notihubctl import <file.tar.gz>", "用法：notihubctl import <file.tar.gz>"),
    ("no wpctl or pactl found", "未找到 wpctl 或 pactl"),
    ("no wpctl found", "未找到 wpctl"),
    ("brightnessctl not found", "未找到 brightnessctl"),
    ("no rule '%1'", "没有规则“%1”"),
    ("no focus mode '%1'", "没有专注模式“%1”"),
    ("no focus mode '%1'; define one with: notihubctl focus-set %1 allow=App,App", "没有专注模式“%1”；可用以下命令创建：notihubctl focus-set %1 allow=App,App"),
    ("no theme '%1' found to copy", "找不到可复制的主题“%1”"),
    ("demo script not found", "未找到演示脚本"),
    ("no such file: %1", "文件不存在：%1"),
    ("could not read %1", "无法读取 %1"),
    ("%1 is not a notiHub export", "%1 不是 notiHub 导出文件"),
    ("unknown module: %1 (notifications, centre, osd, lockkeys)", "未知模块：%1（notifications、centre、osd、lockkeys）"),
    ("use on or off", "请使用 on 或 off"),
    ("accent must be a hex colour, e.g. #d95f02", "强调色必须是十六进制颜色，例如 #d95f02"),
    ("lockscreen takes 'show', 'hide-content' or 'hide'", "lockscreen 只接受 'show'、'hide-content' 或 'hide'"),
    ("quiet-while-busy takes 'on' or 'off'", "quiet-while-busy 只接受 'on' 或 'off'"),
    ("focus-set takes allow= and block=, not '%1'", "focus-set 只接受 allow= 和 block=，不支持 '%1'"),
    ("sound takes 'on' or 'off'", "sound 只接受 'on' 或 'off'"),
    ("badge takes 'on' or 'off'", "badge 只接受 'on' 或 'off'"),
    ("unknown position '%1'; known: %2", "未知位置“%1”；可选值：%2"),
    ("centre-position takes 'left' or 'right'", "centre-position 只接受 'left' 或 'right'"),
    ("osd-position takes 'top', 'centre' or 'bottom'", "osd-position 只接受 'top'、'centre' 或 'bottom'"),
    ("unknown part '%1'; known: %2", "未知部分“%1”；可选值：%2"),
    ("icons takes 'own' or 'theme'", "icons 只接受 'own' 或 'theme'"),
    ("osd-icon takes 'on' or 'off'", "osd-icon 只接受 'on' 或 'off'"),
    ("unknown widget '%1'; known: %2", "未知控件“%1”；可选值：%2"),
    ("unknown command: %1", "未知命令：%1"),
    ("Could not connect to the notiHub daemon: %1", "无法连接到 notiHub 守护进程：%1"),
    ("Command failed: %1", "命令失败：%1"),
    ("Could not run %1: %2", "无法运行 %1：%2"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_catalog_has_both_languages() {
        for (en, zh) in EXTRA_ZH {
            assert!(!en.is_empty());
            assert!(!zh.is_empty());
            assert_eq!(tr(Lang::En, en), *en, "english key must render verbatim: {en}");
            assert_eq!(tr(Lang::ZhCn, en), *zh, "chinese translation for {en}");
        }
    }

    #[test]
    fn core_keys_render_bilingual() {
        let en = Msg::new("Unknown command: %1", ["bogus"]).render(Lang::En);
        assert_eq!(en, "Unknown command: bogus");
        let zh = Msg::new("Unknown command: %1", ["bogus"]).render(Lang::ZhCn);
        assert_eq!(zh, "未知命令：bogus");
    }

    #[test]
    fn args_are_interpolated() {
        let m = Msg::new("Unexpected argument: %1", ["--x"]);
        assert_eq!(m.render(Lang::En), "Unexpected argument: --x");
        assert_eq!(m.render(Lang::ZhCn), "多余的参数：--x");
    }
}
