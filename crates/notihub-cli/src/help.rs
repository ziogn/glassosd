//! Structured command table and bilingual help text.

use notihub_core::i18n::{lookupf, Lang};

/// Program version; matches the workspace package version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    /// Command name and argument placeholder, e.g. `set <key> <value>`.
    pub invocation: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
}

impl CommandSpec {
    pub fn description(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.zh,
            _ => self.en,
        }
    }
}

/// Every notihubctl subcommand, in help order.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { invocation: "status", en: "Show daemon, control bus, settings and rules", zh: "显示守护进程、控制总线、设置与规则状态" },
    CommandSpec { invocation: "version", en: "Print the running daemon version", zh: "输出正在运行的守护进程版本" },
    CommandSpec { invocation: "get <key>", en: "Print a setting", zh: "读取一项设置" },
    CommandSpec { invocation: "set <key> <value>", en: "Change a setting and apply it live", zh: "修改设置并即时生效" },
    CommandSpec { invocation: "dnd [on|off|toggle]", en: "Show or change Do Not Disturb", zh: "查看或切换“请勿打扰”" },
    CommandSpec { invocation: "history [show|hide]", en: "Show, hide or toggle the notification history", zh: "显示、隐藏或切换通知历史" },
    CommandSpec { invocation: "dismiss", en: "Dismiss all visible notifications", zh: "关闭所有可见通知" },
    CommandSpec { invocation: "osd volume [raise|lower|mute|0-100]", en: "Change volume and show its OSD", zh: "调节音量并显示 OSD" },
    CommandSpec { invocation: "osd mic [mute|0-100]", en: "Change microphone volume and show its OSD", zh: "调节麦克风音量并显示 OSD" },
    CommandSpec { invocation: "osd brightness [raise|lower|0-100]", en: "Change screen brightness and show its OSD", zh: "调节屏幕亮度并显示 OSD" },
    CommandSpec { invocation: "osd text <icon> <text>", en: "Show an OSD with an icon and text", zh: "显示带图标和文本的 OSD" },
    CommandSpec { invocation: "rules", en: "List notification rules", zh: "列出通知规则" },
    CommandSpec { invocation: "rule-set <name> [key=value]...", en: "Create or update a notification rule", zh: "创建或更新通知规则" },
    CommandSpec { invocation: "rule-del <name>", en: "Delete a notification rule", zh: "删除通知规则" },
    CommandSpec { invocation: "themes", en: "List theme search paths and available themes", zh: "列出主题搜索路径与可用主题" },
    CommandSpec { invocation: "theme-file [name|none]", en: "Show, set or clear the theme file", zh: "查看、设置或清除主题文件" },
    CommandSpec { invocation: "edit-theme", en: "Copy the active theme into your config and edit it", zh: "复制当前主题到用户配置并编辑" },
    CommandSpec { invocation: "module [name] [on|off]", en: "List or toggle modules", zh: "列出或开关模块" },
    CommandSpec { invocation: "theme [dark|light]", en: "Show or set the theme mode", zh: "查看或设置主题模式" },
    CommandSpec { invocation: "accent [#rrggbb]", en: "Show or set the accent colour", zh: "查看或设置强调色" },
    CommandSpec { invocation: "layer [top|overlay]", en: "Show or set the notification layer", zh: "查看或设置通知层" },
    CommandSpec { invocation: "blur [auto|on|off]", en: "Show or set background blur", zh: "查看或设置背景模糊" },
    CommandSpec { invocation: "solidity [value]", en: "Show or set notification opacity", zh: "查看或设置通知不透明度" },
    CommandSpec { invocation: "font [auto|size]", en: "Show or set the notification font size", zh: "查看或设置通知字体大小" },
    CommandSpec { invocation: "lines [count]", en: "Show or set popup body lines", zh: "查看或设置弹窗正文行数" },
    CommandSpec { invocation: "centre-lines [count]", en: "Show or set notification centre body lines", zh: "查看或设置通知中心正文行数" },
    CommandSpec { invocation: "scale [factor]", en: "Show or set the UI scale", zh: "查看或设置界面缩放" },
    CommandSpec { invocation: "width [pixels]", en: "Show or set popup width", zh: "查看或设置弹窗宽度" },
    CommandSpec { invocation: "snooze [minutes]", en: "Show or set the default snooze duration", zh: "查看或设置默认稍后提醒时长" },
    CommandSpec { invocation: "lockscreen [show|hide-content|hide]", en: "Show or set lockscreen privacy", zh: "查看或设置锁屏隐私模式" },
    CommandSpec { invocation: "quiet-while-busy [on|off]", en: "Show or set quiet-while-busy", zh: "查看或设置忙碌时静默" },
    CommandSpec { invocation: "focus [name|off]", en: "Show or select a focus mode", zh: "查看或选择专注模式" },
    CommandSpec { invocation: "focus-set <name> [allow=A,B] [block=C,D]", en: "Create or update a focus mode", zh: "创建或更新专注模式" },
    CommandSpec { invocation: "focus-del <name>", en: "Delete a focus mode", zh: "删除专注模式" },
    CommandSpec { invocation: "search <text>", en: "Search notification history", zh: "搜索通知历史" },
    CommandSpec { invocation: "sounds", en: "List sound themes and available sound names", zh: "列出声音主题与可用声音名" },
    CommandSpec { invocation: "sound [on|off]", en: "Show or toggle notification sounds", zh: "查看或开关通知提示音" },
    CommandSpec { invocation: "osd-sound [on|off|default|name|path]", en: "Show or set the volume OSD sound", zh: "查看或设置音量 OSD 提示音" },
    CommandSpec { invocation: "snoozed", en: "List snoozed notifications", zh: "列出已稍后提醒的通知" },
    CommandSpec { invocation: "badge [on|off]", en: "Show or toggle the tray badge", zh: "查看或开关托盘角标" },
    CommandSpec { invocation: "position [where]", en: "Show or set popup position", zh: "查看或设置弹窗位置" },
    CommandSpec { invocation: "offset [X] [Y]", en: "Show or set popup edge offset", zh: "查看或设置弹窗边距偏移" },
    CommandSpec { invocation: "centre-position [left|right]", en: "Show or set notification centre position", zh: "查看或设置通知中心位置" },
    CommandSpec { invocation: "osd-position [top|centre|bottom]", en: "Show or set OSD position", zh: "查看或设置 OSD 位置" },
    CommandSpec { invocation: "header [list|none|default|parts]", en: "Show or set popup header parts", zh: "查看或设置弹窗标题栏组成部分" },
    CommandSpec { invocation: "icons [own|theme]", en: "Show or set the icon set", zh: "查看或设置图标风格" },
    CommandSpec { invocation: "osd-icon [on|off]", en: "Show or toggle the OSD icon", zh: "查看或开关 OSD 图标" },
    CommandSpec { invocation: "widgets [list|default|names]", en: "Show or set notification centre widgets", zh: "查看或设置通知中心小组件" },
    CommandSpec { invocation: "output [popups|osd|centre] [value]", en: "Show or set the output for notifications", zh: "查看或设置通知输出屏幕" },
    CommandSpec { invocation: "level [segmented|bar]", en: "Show or set the volume level style", zh: "查看或设置音量条样式" },
    CommandSpec { invocation: "test", en: "Send a set of sample notifications", zh: "发送一组示例通知" },
    CommandSpec { invocation: "export [file] [--with-history]", en: "Export configuration and themes to a tarball", zh: "将配置与主题导出为压缩包" },
    CommandSpec { invocation: "import <file>", en: "Import a configuration tarball (backs up first)", zh: "导入配置压缩包（先备份现有配置）" },
    CommandSpec { invocation: "restart", en: "Restart the notiHub user service", zh: "重启 notiHub 用户服务" },
    CommandSpec { invocation: "log", en: "Follow the notiHub user service log", zh: "跟踪 notiHub 用户服务日志" },
];

const NOTES_EN: &[&str] = &[
    "Settings live in ~/.config/notihubrc (system defaults: /etc/xdg/notihubrc).",
    "Most changes apply live; commands that print a restart hint need 'notihubctl restart'.",
    "Run 'notihubctl test' to show sample notifications.",
];

const NOTES_ZH: &[&str] = &[
    "设置保存在 ~/.config/notihubrc（系统默认值：/etc/xdg/notihubrc）。",
    "大多数更改即时生效；提示需要重启的命令请运行 'notihubctl restart'。",
    "运行 'notihubctl test' 可显示示例通知。",
];

/// Full `notihubctl --help` text in the requested language.
pub fn help_text(lang: Lang) -> String {
    let version_word = lookupf(lang, "notiHub %1", &[VERSION]);
    let usage = lookupf(lang, "Usage: notihubctl <command> [arguments]", &[]);
    let mut out = String::new();
    out.push_str(&version_word);
    out.push('\n');
    out.push_str(&usage);
    out.push_str("\n\n");
    out.push_str(&lookupf(lang, "Commands:", &[]));
    out.push('\n');
    for cmd in COMMANDS {
        out.push_str(&format!("  {:<44} {}\n", cmd.invocation, cmd.description(lang)));
    }
    out.push('\n');
    out.push_str(&lookupf(lang, "Options:", &[]));
    out.push('\n');
    out.push_str(&format!(
        "  {:<44} {}\n",
        "-h, --help",
        lookupf(lang, "Show this help and exit", &[])
    ));
    out.push_str(&format!(
        "  {:<44} {}\n",
        "--version",
        lookupf(lang, "Show version information and exit", &[])
    ));
    out.push('\n');
    let notes = match lang {
        Lang::ZhCn => NOTES_ZH,
        _ => NOTES_EN,
    };
    for note in notes {
        out.push_str(note);
        out.push('\n');
    }
    out
}

/// Short usage line printed with unknown-command errors.
pub fn usage_line(lang: Lang) -> String {
    lookupf(lang, "Usage: notihubctl <command> [arguments]", &[])
}

/// Full `notihub-setup --help` text in the requested language.
pub fn setup_help_text(lang: Lang) -> String {
    let version_word = lookupf(lang, "notiHub %1", &[VERSION]);
    let usage = lookupf(lang, "Usage: notihub-setup [--yes] [--undo]", &[]);
    let mut out = String::new();
    out.push_str(&version_word);
    out.push('\n');
    out.push_str(&usage);
    out.push_str("\n\n");
    out.push_str(&lookupf(lang, "Options:", &[]));
    out.push('\n');
    out.push_str(&format!(
        "  {:<20} {}\n",
        "--yes",
        lookupf(lang, "Accept every setup step without asking", &[])
    ));
    out.push_str(&format!(
        "  {:<20} {}\n",
        "--undo",
        lookupf(lang, "Undo changes made by notihub-setup", &[])
    ));
    out.push_str(&format!(
        "  {:<20} {}\n",
        "-h, --help",
        lookupf(lang, "Show this help and exit", &[])
    ));
    out.push_str(&format!(
        "  {:<20} {}\n",
        "--version",
        lookupf(lang, "Show version information and exit", &[])
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_both_languages() {
        assert!(COMMANDS.len() >= 50);
        for cmd in COMMANDS {
            assert!(!cmd.invocation.is_empty());
            assert!(!cmd.en.is_empty(), "missing en for {}", cmd.invocation);
            assert!(!cmd.zh.is_empty(), "missing zh for {}", cmd.invocation);
            assert_ne!(cmd.zh, cmd.en, "zh must be translated for {}", cmd.invocation);
        }
    }

    #[test]
    fn help_is_bilingual_and_lists_every_command() {
        for lang in [Lang::En, Lang::ZhCn] {
            let text = help_text(lang);
            assert!(text.contains(&format!("notiHub {}", VERSION)));
            assert!(text.contains("Usage: notihubctl <command> [arguments]") || text.contains("用法：notihubctl <命令> [参数]"));
            for cmd in COMMANDS {
                assert!(text.contains(cmd.invocation), "missing {} in help", cmd.invocation);
            }
            assert!(text.contains("--version"));
            assert!(text.contains("-h, --help"));
        }
        let zh = help_text(Lang::ZhCn);
        assert!(zh.contains("命令："));
        assert!(zh.contains("选项："));
        let en = help_text(Lang::En);
        assert!(en.contains("Commands:"));
        assert!(en.contains("Options:"));
    }

    #[test]
    fn version_is_derived_from_package_version() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
        assert!(help_text(Lang::En).contains(&format!("notiHub {}", env!("CARGO_PKG_VERSION"))));
    }

    #[test]
    fn setup_help_is_bilingual() {
        let en = setup_help_text(Lang::En);
        let zh = setup_help_text(Lang::ZhCn);
        let version = format!("notiHub {}", VERSION);
        for text in [&en, &zh] {
            for needle in [version.as_str(), "--yes", "--undo", "-h, --help", "--version"] {
                assert!(text.contains(needle), "missing {needle} in {text}");
            }
        }
        assert!(en.contains("Accept every setup step without asking"));
        assert!(zh.contains("不询问，接受所有设置步骤"));
        assert!(zh.contains("用法：notihub-setup [--yes] [--undo]"));
    }
}
