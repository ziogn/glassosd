//! Runtime language selection and message lookup for notiHub.
//!
//! The legacy gettext catalogs in `po/` hold the translated strings for the
//! configuration view, the notification centre, OSD and validation messages.
//! They are embedded at build time, parsed once, and re-branded from the old
//! name to notiHub. New strings (CLI help, migration summaries, the setup
//! wizard) live in `NEW_MESSAGES` below. Missing keys fall back to English.

use std::collections::HashMap;
use std::env;
use std::sync::OnceLock;

const PO_ZH: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../po/zh_CN/notihub.po"));
const PO_EN: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../po/en/notihub.po"));

/// Language choice stored in the configuration (`system`, `en`, `zh_CN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    /// Follow the desktop locale (LC_ALL > LC_MESSAGES > LANG).
    #[default]
    System,
    En,
    ZhCn,
}

impl Language {
    /// Parse a configured value. `None` means the value is not supported;
    /// callers should keep the previous setting or fall back to `System`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            v if v.eq_ignore_ascii_case("system") => Some(Language::System),
            v if v.eq_ignore_ascii_case("en") => Some(Language::En),
            v if v.eq_ignore_ascii_case("zh_cn") || v.eq_ignore_ascii_case("zh-cn") => {
                Some(Language::ZhCn)
            }
            _ => None,
        }
    }

    /// Parse a configuration value, defaulting to `System` for unknown or
    /// empty values.
    pub fn from_config_value(value: Option<&str>) -> Self {
        value.and_then(Language::parse).unwrap_or(Language::System)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Language::System => "system",
            Language::En => "en",
            Language::ZhCn => "zh_CN",
        }
    }

    /// Resolve `System` from the current process environment. Called for
    /// every lookup, so changing the configuration or locale takes effect
    /// immediately without restarting the daemon or config view.
    pub fn resolve(self) -> Lang {
        match self {
            Language::System => Lang::from_env(),
            Language::En => Lang::En,
            Language::ZhCn => Lang::ZhCn,
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A concrete language used for lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    En,
    ZhCn,
}

impl Lang {
    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::ZhCn => "zh_CN",
        }
    }

    /// Classify a POSIX locale string: any locale whose language part is
    /// `zh` maps to Simplified Chinese, everything else to English.
    pub fn from_locale(locale: &str) -> Self {
        let value = locale.trim();
        if value.is_empty() {
            return Lang::En;
        }
        let primary = value.split(['.', '@']).next().unwrap_or(value);
        let language = primary.split(['_', '-']).next().unwrap_or(primary);
        if language.eq_ignore_ascii_case("zh") {
            Lang::ZhCn
        } else {
            Lang::En
        }
    }

    /// Resolve from explicit locale values using POSIX precedence:
    /// LC_ALL, then LC_MESSAGES, then LANG. Empty values are ignored.
    pub fn from_locale_vars(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
    ) -> Self {
        for candidate in [lc_all, lc_messages, lang] {
            if let Some(value) = candidate {
                if !value.trim().is_empty() {
                    return Lang::from_locale(value);
                }
            }
        }
        Lang::En
    }

    pub fn from_env() -> Self {
        let value = |name: &str| env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        let lc_all = value("LC_ALL");
        let lc_messages = value("LC_MESSAGES");
        let lang = value("LANG");
        Self::from_locale_vars(lc_all.as_deref(), lc_messages.as_deref(), lang.as_deref())
    }
}

impl std::fmt::Display for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Rewrite legacy glassosd names in translated text to their notiHub
/// equivalents. Used only on the embedded legacy catalog; new strings that
/// deliberately talk about the old installation (e.g. migration notices)
/// are matched verbatim before this transformation.
pub fn rebrand(text: &str) -> String {
    text.replace("glassosdctl", "notihubctl")
        .replace("glassosd-setup", "notihub-setup")
        .replace("glassosd-notify-config", "notihub-notify-config")
        .replace("glassosd.service", "notihub.service")
        .replace("glassosd.portal", "notihub.portal")
        .replace("glassosdrc", "notihubrc")
        .replace("glassosd/", "notihub/")
        .replace("glassosd-", "notihub-")
        .replace("org.glassosd", "org.notihub")
        .replace("GLASSOSD_", "NOTIHUB_")
        .replace("Glassosd", "notiHub")
        .replace("glassosd", "notiHub")
}

fn unescape_po_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let inner = trimmed.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

fn parse_po(text: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut msgid: Option<String> = None;
    let mut msgstr: Option<String> = None;

    fn flush(entries: &mut Vec<(String, String)>, msgid: &mut Option<String>, msgstr: &mut Option<String>) {
        if let (Some(id), Some(tr)) = (msgid.take(), msgstr.take()) {
            if !id.is_empty() {
                entries.push((id, tr));
            }
        } else {
            *msgid = None;
            *msgstr = None;
        }
    }

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut entries, &mut msgid, &mut msgstr);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgid ") {
            if msgstr.is_some() {
                flush(&mut entries, &mut msgid, &mut msgstr);
            }
            msgid = unescape_po_string(rest);
        } else if let Some(rest) = line.strip_prefix("msgid_plural ") {
            // Singular lookup only; the plural form is carried by msgstr[0].
            let _ = unescape_po_string(rest);
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            msgstr = unescape_po_string(rest);
        } else if let Some(rest) = line.strip_prefix("msgstr[") {
            if let Some((index, quoted)) = rest.split_once(']') {
                let index = index.trim();
                if index == "0" || index.is_empty() {
                    msgstr = unescape_po_string(quoted);
                }
            }
        } else if line.starts_with('"') {
            if let Some(fragment) = unescape_po_string(line) {
                if let Some(value) = msgstr.as_mut() {
                    value.push_str(&fragment);
                } else if let Some(value) = msgid.as_mut() {
                    value.push_str(&fragment);
                }
            }
        }
    }
    flush(&mut entries, &mut msgid, &mut msgstr);
    entries
}

/// New strings added by the rewrite that are not in the legacy catalogs.
/// The first element is the English key, the second its Simplified Chinese
/// translation. Keys are matched verbatim (no re-branding) so migration
/// messages can name the legacy files they talk about.
const NEW_MESSAGES: &[(&str, &str)] = &[
    // ---- CLI help and errors ----
    ("notiHub %1", "notiHub %1"),
    ("Usage: notihub [OPTIONS]", "用法：notihub [选项]"),
    ("Usage: notihubctl <command> [arguments]", "用法：notihubctl <命令> [参数]"),
    ("Usage: notihub-setup [--yes] [--undo]", "用法：notihub-setup [--yes] [--undo]"),
    ("Options:", "选项："),
    ("Commands:", "命令："),
    ("Show this help and exit", "显示此帮助并退出"),
    ("Show version information and exit", "显示版本信息并退出"),
    ("Accept every setup step without asking", "不询问，接受所有设置步骤"),
    ("Undo changes made by notihub-setup", "撤销 notihub-setup 所做的更改"),
    ("Unknown command: %1", "未知命令：%1"),
    ("Unknown option: %1", "未知选项：%1"),
    ("Missing argument for %1", "缺少参数：%1"),
    ("Invalid value for %1: %2", "%1 的值无效：%2"),
    ("The notification daemon is not running", "通知守护进程未运行"),
    ("Could not connect to the notiHub daemon", "无法连接到 notiHub 守护进程"),
    ("notiHub is already running", "notiHub 已在运行"),
    ("org.freedesktop.Notifications is already owned by another process", "org.freedesktop.Notifications 已被其他进程占用"),
    ("Command failed", "命令失败"),
    ("Help", "帮助"),
    ("Version", "版本"),

    // ---- Migration ----
    ("Migrating legacy notiHub data…", "正在迁移旧版 notiHub 数据…"),
    ("Migration complete: %1 migrated, %2 skipped, %3 failed, %4 ignored.", "迁移完成：已迁移 %1 个，跳过 %2 个，失败 %3 个，忽略 %4 个。"),
    ("Migrated %1 to %2", "已将 %1 迁移到 %2"),
    ("Skipped %1: destination already exists", "已跳过 %1：目标文件已存在"),
    ("Failed to migrate %1: %2", "迁移 %1 失败：%2"),
    ("Ignored unrecognized file %1", "已忽略无法识别的文件 %1"),
    ("Legacy system configuration found: %1", "检测到旧系统配置：%1"),
    ("Legacy system configuration was found at %1. Merge your custom settings into /etc/xdg/notihubrc manually.", "在 %1 检测到旧系统配置。请手动将自定义设置合并到 /etc/xdg/notihubrc。"),
    ("Old portal routing was found in %1. Set org.freedesktop.impl.portal.Notification=notihub or run notihub-setup.", "在 %1 检测到旧门户路由。请将 org.freedesktop.impl.portal.Notification 设为 notihub，或运行 notihub-setup。"),

    // ---- notihub-setup: common ----
    ("notiHub setup", "notiHub 首次设置"),
    ("Undoing notiHub setup", "正在撤销 notiHub 首次设置"),
    ("Desktop: %1  Session: %2", "桌面：%1  会话：%2"),
    ("This is not a Wayland session. notiHub needs Wayland with wlr-layer-shell; it cannot run on X11. Nothing else to do.", "当前不是 Wayland 会话。notiHub 需要支持 wlr-layer-shell 的 Wayland，无法在 X11 上运行。无需继续。"),
    ("Nothing to undo: no notiHub setup changes were recorded.", "没有可撤销的内容：未记录 notiHub 首次设置所做的更改。"),
    ("Could not read setup state: %1", "无法读取设置状态：%1"),
    ("Could not write setup state: %1", "无法写入设置状态：%1"),
    ("Could not run %1: %2", "无法运行 %1：%2"),
    ("Could not write %1: %2", "无法写入 %1：%2"),
    ("Backed up %1 to %2", "已将 %1 备份到 %2"),
    ("Done", "完成"),

    // ---- notihub-setup: notification daemon ----
    ("1. Notification daemon", "1. 通知守护进程"),
    ("notiHub already owns org.freedesktop.Notifications", "notiHub 已拥有 org.freedesktop.Notifications"),
    ("org.freedesktop.Notifications is currently owned by: %1", "org.freedesktop.Notifications 当前由 %1 占用"),
    ("Nothing currently owns the notification name", "当前没有进程占用通知总线名"),
    ("The legacy glassosd daemon still owns org.freedesktop.Notifications. Stop it manually as described in the migration guide; notihub-setup will not stop it.", "旧版 glassosd 守护进程仍占用 org.freedesktop.Notifications。请按迁移指南手动停止；notihub-setup 不会停止它。"),
    ("Disable %1?", "停用 %1？"),
    ("%1 stopped and disabled", "已停止并停用 %1"),
    ("Could not disable %1: %2", "无法停用 %1：%2"),
    ("Left %1 running", "保留 %1 运行"),
    ("%1 has an XDG autostart entry, so it starts at login", "%1 有 XDG 自启动项，会在登录时启动"),
    ("Disable the %1 autostart entry?", "停用 %1 的自启动项？"),
    ("%1 autostart already disabled", "%1 自启动已停用"),
    ("%1 autostart disabled (%2)", "已停用 %1 自启动（%2）"),
    ("Could not disable the %1 autostart entry: %2", "无法停用 %1 的自启动项：%2"),
    ("Left %1 autostart enabled", "保留 %1 自启动启用"),

    // ---- notihub-setup: portal routing ----
    ("2. Flatpak / portal notification routing", "2. Flatpak / 门户通知路由"),
    ("Portal notifications already route to notiHub", "门户通知已路由到 notiHub"),
    ("The notification portal is currently handled by '%1'.", "通知门户当前由“%1”处理。"),
    ("No notification portal backend is configured.", "未配置通知门户后端。"),
    ("notihub.portal is not installed, so the portal cannot find notiHub.", "未安装 notihub.portal，门户无法找到 notiHub。"),
    ("notiHub can serve the portal directly. Route portal notifications to notiHub?", "notiHub 可以直接提供门户后端。是否将门户通知路由到 notiHub？"),
    ("Portal routing left alone", "保留门户路由不变"),
    ("Portal notifications now route to notiHub", "门户通知现已路由到 notiHub"),
    ("Restart any running Flatpak applications for them to pick this up.", "请重启正在运行的 Flatpak 应用以使其生效。"),

    // ---- notihub-setup: Plasma OSD ----
    ("3. Plasma's built-in OSD", "3. Plasma 内置 OSD"),
    ("Not a KDE session; Plasma OSD left unchanged", "非 KDE 会话；未改动 Plasma OSD"),
    ("kwriteconfig6 is not available; Plasma OSD left unchanged", "kwriteconfig6 不可用；未改动 Plasma OSD"),
    ("Could not read the Plasma OSD setting: %1", "无法读取 Plasma OSD 设置：%1"),
    ("Plasma's built-in OSD is already disabled", "Plasma 内置 OSD 已停用"),
    ("Disable Plasma's built-in OSD?", "停用 Plasma 内置 OSD？"),
    ("Plasma OSD disabled", "已停用 Plasma OSD"),
    ("Could not disable the Plasma OSD: %1", "无法停用 Plasma OSD：%1"),
    ("Left Plasma's built-in OSD enabled — expect double popups", "保留 Plasma 内置 OSD 启用——可能会出现双重弹窗"),

    // ---- notihub-setup: helpers ----
    ("4. Optional helpers", "4. 可选辅助工具"),
    ("%1 found", "已找到 %1"),
    ("No %1 found; the related feature will stay hidden", "未找到 %1；相关功能将保持隐藏"),
    ("Papirus icons found (third-party app icons)", "已找到 Papirus 图标（第三方应用图标）"),
    ("No Papirus icon theme found; third-party app icons stay monochrome", "未找到 Papirus 图标主题；第三方应用图标保持单色"),

    // ---- notihub-setup: service ----
    ("5. Start notiHub", "5. 启动 notiHub"),
    ("notihub.service is already enabled", "notihub.service 已启用"),
    ("Restart notihub.service now?", "现在重启 notihub.service？"),
    ("notihub.service restarted", "已重启 notihub.service"),
    ("Could not restart notihub.service: %1", "无法重启 notihub.service：%1"),
    ("Enable and start notihub.service now?", "现在启用并启动 notihub.service？"),
    ("notihub.service enabled and started", "已启用并启动 notihub.service"),
    ("Could not enable notihub.service: %1", "无法启用 notihub.service：%1"),
    ("Left notihub.service disabled", "保留 notihub.service 未启用"),
    ("notihub.service was not found; install the notiHub package first", "未找到 notihub.service；请先安装 notiHub 软件包"),
    ("Could not check notihub.service: %1", "无法检查 notihub.service：%1"),
    ("notihub.service is not enabled; notifications can still start it through D-Bus activation, but OSD, tray and lock-key hints will not run until then.", "notihub.service 未启用；通知仍可通过 D-Bus 激活启动它，但 OSD、托盘和锁键提示在此之前不会运行。"),

    // ---- notihub-setup: keybindings and undo ----
    ("6. Keybindings", "6. 快捷键"),
    ("Keybindings are managed by your compositor; see the migration guide for notihubctl equivalents.", "快捷键由合成器管理；请查看迁移指南了解 notihubctl 的对应命令。"),
    ("Restore portal file %1 to its previous state?", "将门户文件 %1 恢复为更改前的状态？"),
    ("Restored %1", "已恢复 %1"),
    ("Removed %1", "已删除 %1"),
    ("Could not restore %1: %2", "无法恢复 %1：%2"),
    ("Could not remove %1: %2", "无法删除 %1：%2"),
    ("Re-enable Plasma's built-in OSD?", "重新启用 Plasma 内置 OSD？"),
    ("Plasma's built-in OSD re-enabled", "已重新启用 Plasma 内置 OSD"),
    ("Disable and stop %1?", "停用并停止 %1？"),
    ("Disable %1 and leave it running?", "停用 %1 并保持其运行？"),
    ("%1 disabled and stopped", "已停用并停止 %1"),
    ("%1 disabled and left running", "已停用 %1，保持运行"),
    ("Re-enabled %1", "已重新启用 %1"),
    ("Restore autostart entry %1?", "恢复自启动项 %1？"),
    ("Left %1 unchanged", "保留 %1 不变"),
    ("Portal routing restored to the desktop default", "门户路由已恢复为桌面默认"),
];

fn build_dictionaries() -> (HashMap<String, String>, HashMap<String, String>) {
    let mut en = HashMap::new();
    let mut zh = HashMap::new();

    for (id, tr) in parse_po(PO_EN) {
        let key = rebrand(&id);
        let value = rebrand(&tr);
        en.insert(key, value);
    }
    for (id, tr) in parse_po(PO_ZH) {
        let key = rebrand(&id);
        let value = if tr.trim().is_empty() { key.clone() } else { rebrand(&tr) };
        zh.insert(key, value);
    }
    for (key, translated) in NEW_MESSAGES {
        en.entry((*key).to_string()).or_insert_with(|| (*key).to_string());
        zh.insert((*key).to_string(), (*translated).to_string());
    }
    (en, zh)
}

fn en_dict() -> &'static HashMap<String, String> {
    static DICT: OnceLock<HashMap<String, String>> = OnceLock::new();
    DICT.get_or_init(|| build_dictionaries().0)
}

fn zh_dict() -> &'static HashMap<String, String> {
    static DICT: OnceLock<HashMap<String, String>> = OnceLock::new();
    DICT.get_or_init(|| build_dictionaries().1)
}

fn dict(lang: Lang) -> &'static HashMap<String, String> {
    match lang {
        Lang::En => en_dict(),
        Lang::ZhCn => zh_dict(),
    }
}

/// Replace `%1`, `%2`, ... with positional arguments. Unknown placeholders
/// are kept verbatim; `%%` produces a literal percent sign.
pub fn interpolate(template: &str, args: &[&str]) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' {
            if i + 1 < chars.len() && chars[i + 1] == '%' {
                out.push('%');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                let digits: String = chars[i + 1..j].iter().collect();
                if let Ok(index) = digits.parse::<usize>() {
                    if index >= 1 && index <= args.len() {
                        out.push_str(args[index - 1]);
                        i = j;
                        continue;
                    }
                }
                for c in &chars[i..j] {
                    out.push(*c);
                }
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Look up a message in a concrete language. Exact new-style keys are tried
/// first, then the re-branded canonical form (so either the old or new
/// spelling of a legacy catalog key works). Missing translations fall back
/// to English, then to the key itself.
pub fn lookup(lang: Lang, key: &str) -> String {
    let table = dict(lang);
    if let Some(value) = table.get(key) {
        return value.clone();
    }
    let canonical = rebrand(key);
    if canonical != key {
        if let Some(value) = table.get(&canonical) {
            return value.clone();
        }
    }
    if lang == Lang::ZhCn {
        let english = en_dict();
        if let Some(value) = english.get(key) {
            return value.clone();
        }
        if let Some(value) = english.get(&canonical) {
            return value.clone();
        }
    }
    canonical
}

/// Look up a message and substitute positional `%1`-style arguments.
pub fn lookupf(lang: Lang, key: &str, args: &[&str]) -> String {
    interpolate(&lookup(lang, key), args)
}

/// Look up using the configured `Language` value, resolving `System` now.
pub fn tr(language: Language, key: &str) -> String {
    lookup(language.resolve(), key)
}

/// Look up with arguments using the configured `Language` value.
pub fn trf(language: Language, key: &str, args: &[&str]) -> String {
    lookupf(language.resolve(), key, args)
}

/// Languages offered by the configuration view.
pub fn supported_languages() -> [Language; 3] {
    [Language::System, Language::En, Language::ZhCn]
}

/// Display name for a language option in the language picker.
pub fn language_label(lang: Language) -> String {
    match lang {
        Language::System => "Follow system".to_string(),
        Language::En => "English".to_string(),
        Language::ZhCn => "简体中文".to_string(),
    }
}

/// Marker in the legacy PO file for a source string; exposed for tests and
/// tools that want to check the embedded catalogs are populated.
pub fn catalog_entry_count() -> usize {
    zh_dict().len()
}

// Keep the public surface discoverable: Language and Lang both implement
// conversion helpers used by callers.
impl From<Language> for Lang {
    fn from(value: Language) -> Self {
        value.resolve()
    }
}
