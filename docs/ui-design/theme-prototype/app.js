(() => {
  "use strict";

  const SEG_COUNT = 16;
  const ICONS = {
    volume: "icons.svg#ic-tabler-volume-outline",
    sun: "icons.svg#ic-tabler-sun-outline",
    message: "icons.svg#ic-tabler-message-outline",
    mail: "icons.svg#ic-tabler-mail-outline",
    calendar: "icons.svg#ic-tabler-calendar-outline",
    folder: "icons.svg#ic-tabler-folder-outline",
    refresh: "icons.svg#ic-tabler-refresh-outline",
    lock: "icons.svg#ic-tabler-lock-outline",
    bell: "icons.svg#ic-tabler-bell-outline",
    x: "icons.svg#ic-tabler-x-outline",
    check: "icons.svg#ic-tabler-check-outline",
    search: "icons.svg#ic-tabler-search-outline",
    moon: "icons.svg#ic-tabler-moon-outline",
    chevron: "icons.svg#ic-tabler-chevron-down-outline",
    settings: "icons.svg#ic-tabler-settings-outline",
    bluetooth: "icons.svg#ic-tabler-bluetooth-outline",
    volumeOff: "icons.svg#ic-tabler-volume-off-outline",
    mic: "icons.svg#ic-tabler-microphone-outline",
    play: "icons.svg#ic-tabler-player-play-outline",
    pause: "icons.svg#ic-tabler-player-pause-outline",
    prev: "icons.svg#ic-tabler-player-track-prev-outline",
    next: "icons.svg#ic-tabler-player-track-next-outline"
  };

  const APP_NAMES = {
    mail: "邮件",
    chat: "聊天",
    calendar: "日历",
    folder: "文件",
    settings: "配置视图"
  };

  const FONT_CONFIG_KEY = "glassosd.fontConfig.v1";
  const FONT_WEIGHTS = [
    { value: 200, label: "ExtraLight 200" },
    { value: 300, label: "Light 300" },
    { value: 400, label: "Regular 400" },
    { value: 500, label: "Medium 500" },
    { value: 700, label: "Bold 700" },
    { value: 900, label: "Heavy 900" }
  ];
  const FONT_WEIGHT_VALUES = FONT_WEIGHTS.map((item) => item.value);
  const FONT_SIZE_MIN = 10;
  const FONT_SIZE_MAX = 64;
  const FONT_SPACING_MIN = -0.5;
  const FONT_SPACING_MAX = 2;
  const SYSTEM_FONT = { id: "", name: "系统默认", desc: "跟随系统界面字体", installed: true, stack: "var(--font-ui)" };
  const FONTS = [
    { id: "noto-sans-sc", name: "Noto Sans CJK SC", desc: "思源黑体 · 简体中文", installed: true, stack: '"Noto Sans CJK SC", "Noto Sans SC", "Source Han Sans SC", "PingFang SC", "Microsoft YaHei", sans-serif' },
    { id: "noto-serif-sc", name: "Noto Serif CJK SC", desc: "思源宋体 · 简体中文", installed: true, stack: '"Noto Serif CJK SC", "Noto Serif SC", "Source Han Serif SC", "Songti SC", "SimSun", serif' },
    { id: "source-han-sans-sc", name: "Source Han Sans SC", desc: "思源黑体 · 简体中文", installed: true, stack: '"Source Han Sans SC", "Noto Sans CJK SC", "Noto Sans SC", "PingFang SC", sans-serif' },
    { id: "wenquanyi-micro-hei", name: "WenQuanYi Micro Hei", desc: "文泉驿微米黑 · 简体中文", installed: true, stack: '"WenQuanYi Micro Hei", "Noto Sans CJK SC", sans-serif' },
    { id: "lxgw-wenkai", name: "LXGW WenKai", desc: "霞鹜文楷 · 中文楷体", installed: true, stack: '"LXGW WenKai", "Kaiti SC", "STKaiti", "KaiTi", serif' },
    { id: "fira-code", name: "Fira Code", desc: "西文等宽", installed: true, stack: '"Fira Code", "DejaVu Sans Mono", Consolas, monospace' },
    { id: "dejavu-sans", name: "DejaVu Sans", desc: "西文无衬线", installed: true, stack: '"DejaVu Sans", Verdana, sans-serif' },
    { id: "liberation-serif", name: "Liberation Serif", desc: "西文衬线", installed: true, stack: '"Liberation Serif", "Times New Roman", serif' },
    { id: "noto-color-emoji", name: "Noto Color Emoji", desc: "彩色 emoji · 符号", installed: true, stack: '"Noto Color Emoji", "Apple Color Emoji", "Segoe UI Emoji", sans-serif' }
  ];

  function freshRegion() {
    return {
      shared: true,
      titleMain: "",
      titleFallbacks: [],
      bodyMain: "",
      bodyFallbacks: [],
      titleType: { size: 14, weight: 700, spacing: 1 },
      bodyType: { size: 12, weight: 400, spacing: 1 }
    };
  }

  function freshFontConfig() {
    return { panel: freshRegion(), popup: freshRegion() };
  }

  function cloneFontConfig(source) {
    const copy = {};
    ["panel", "popup"].forEach((regionId) => {
      const region = source[regionId];
      copy[regionId] = {
        shared: region.shared,
        titleMain: region.titleMain,
        titleFallbacks: region.titleFallbacks.slice(),
        bodyMain: region.bodyMain,
        bodyFallbacks: region.bodyFallbacks.slice(),
        titleType: { ...region.titleType },
        bodyType: { ...region.bodyType }
      };
    });
    return copy;
  }

  function fontById(id) {
    if (!id) return SYSTEM_FONT;
    const found = FONTS.find((item) => item.id === id);
    if (found) return found;
    return { id, name: id, desc: "已保存但未安装", installed: false, stack: `"${id.replace(/"/g, "")}"` };
  }

  function isKnownFontId(id) {
    return typeof id === "string" && (id === "" || FONTS.some((item) => item.id === id));
  }

  function normalizeRegion(raw) {
    if (!raw || typeof raw !== "object") return null;
    if (typeof raw.shared !== "boolean") return null;
    if (!isKnownFontId(raw.titleMain) || !isKnownFontId(raw.bodyMain)) return null;
    if (!Array.isArray(raw.titleFallbacks) || !Array.isArray(raw.bodyFallbacks)) return null;
    if (!raw.titleFallbacks.every((id) => typeof id === "string" && id) || !raw.bodyFallbacks.every((id) => typeof id === "string" && id)) return null;
    const types = {};
    for (const role of ["title", "body"]) {
      const type = raw[role === "title" ? "titleType" : "bodyType"];
      if (!type || typeof type !== "object") return null;
      const size = Number(type.size);
      const weight = Number(type.weight);
      const spacing = Number(type.spacing);
      if (!Number.isInteger(size) || size < FONT_SIZE_MIN || size > FONT_SIZE_MAX) return null;
      if (!FONT_WEIGHT_VALUES.includes(weight)) return null;
      if (!Number.isFinite(spacing) || spacing < FONT_SPACING_MIN || spacing > FONT_SPACING_MAX) return null;
      types[role] = { size, weight, spacing };
    }
    return {
      shared: raw.shared,
      titleMain: raw.titleMain,
      titleFallbacks: raw.titleFallbacks.slice(),
      bodyMain: raw.bodyMain,
      bodyFallbacks: raw.bodyFallbacks.slice(),
      titleType: types.title,
      bodyType: types.body
    };
  }

  function loadFontConfig() {
    try {
      const raw = window.localStorage.getItem(FONT_CONFIG_KEY);
      if (raw === null) return { config: freshFontConfig(), corrupt: false };
      const parsed = JSON.parse(raw);
      const panel = normalizeRegion(parsed && parsed.panel);
      const popup = normalizeRegion(parsed && parsed.popup);
      if (!panel || !popup) return { config: freshFontConfig(), corrupt: true };
      return { config: { panel, popup }, corrupt: false };
    } catch (error) {
      return { config: freshFontConfig(), corrupt: true };
    }
  }

  function saveFontConfig() {
    try {
      window.localStorage.setItem(FONT_CONFIG_KEY, JSON.stringify(state.fonts));
    } catch (error) {
      /* file:// 或隐私模式下忽略持久化失败 */
    }
  }

  function clearFontConfig() {
    try {
      window.localStorage.removeItem(FONT_CONFIG_KEY);
    } catch (error) {
      /* ignore */
    }
  }

  const THEMES = {
    soft: {
      name: "柔和立体", file: "themes/soft-neumorphic.json", scheme: "light", accentName: "靛蓝", accent: "#3E5BD8",
      specs: [
        ["card.background", "#E9EDF2"], ["panel.background", "#E9EDF2"], ["osd.background", "#E9EDF2"],
        ["accent", "#3E5BD8"], ["text.primary", "#2D3440"], ["radius.card", "18px"]
      ]
    },
    glass: {
      name: "玻璃质感", file: "themes/glass-light.json", scheme: "light", accentName: "暖橙", accent: "#CC4520",
      specs: [
        ["card.background", "#F7F9FC"], ["panel.background", "rgba(255,255,255,.62)"], ["osd.background", "rgba(255,255,255,.62)"],
        ["accent", "#CC4520"], ["text.primary", "#10151C"], ["radius.card", "18px"]
      ]
    },
    luxury: {
      name: "深色高级", file: "themes/luxury-dark.json", scheme: "dark", accentName: "香槟金", accent: "#C9A86A",
      specs: [
        ["card.background", "#18181B"], ["panel.background", "#18181B"], ["osd.background", "#18181B"],
        ["accent", "#C9A86A"], ["text.primary", "#F2EFE9"], ["radius.card", "12px"]
      ]
    },
    matte: {
      name: "智控哑光夜", file: "themes/matte-night.json", scheme: "dark", accentName: "暖琥珀", accent: "#F0A35E",
      specs: [
        ["card.background", "#1F2124"], ["panel.background", "#1F2124"], ["osd.background", "#1F2124"],
        ["accent", "#F0A35E"], ["text.primary", "#F2EEE8"], ["radius.card", "20px"]
      ]
    }
  };

  const INITIAL_NOTIFICATIONS = [
    {
      id: "chat", group: "today", app: "聊天", icon: "message", kind: "chat", title: "聊天",
      time: "14:32", unread: true, stack: true, count: 3,
      summary: "Marcus Bell：周四的会议还能按原计划吗？",
      lines: [
        { avatar: "M", name: "Marcus Bell", text: "周四的会议还能按原计划吗？" },
        { avatar: "P", name: "Priya Raman", text: "设计评审改到 15:00，会议室 A。" }
      ]
    },
    {
      id: "update", group: "today", app: "系统", icon: "refresh", kind: "progress", title: "系统更新",
      time: "14:20", unread: true, stack: true,
      summary: "glassosd 0.9 正在下载 · 68%",
      text: "glassosd 0.9 正在下载，完成后会提示重启。",
      progress: 68
    },
    {
      id: "calendar", group: "today", app: "日历", icon: "calendar", kind: "calendar", title: "设计评审",
      time: "13:05", unread: true, stack: true,
      summary: "今天 15:00 · 会议室 A",
      text: "今天 15:00 · 会议室 A，Priya 邀请你参加。"
    },
    { id: "mail", group: "today", app: "邮件", icon: "mail", kind: "plain", title: "Priya Raman", time: "11:48", unread: false, summary: "本周设计评审议程", text: "本周设计评审议程" },
    { id: "files", group: "today", app: "文件", icon: "folder", kind: "plain", title: "文件传输", time: "10:12", unread: false, summary: "glassosd-theme.zip 已上传", text: "glassosd-theme.zip 已上传" },
    { id: "security", group: "earlier", app: "系统", icon: "lock", kind: "plain", title: "安全更新", time: "昨天", unread: false, summary: "系统已安装最新的安全补丁。", text: "系统已安装最新的安全补丁。" },
    { id: "family", group: "earlier", app: "聊天", icon: "message", kind: "plain", title: "家庭群", time: "昨天", unread: false, summary: "周六的晚餐改到七点。", text: "周六的晚餐改到七点。" }
  ];

  const CONFIG_DEFAULTS = {
    language: "system", enabled: true, limit: 4, historyLength: 200, newestFirst: false, indicateHidden: true,
    notifyWidth: 380, notifyPosition: "top-right", notifyMarginX: 0, notifyMarginY: 0,
    timeout: 6000, timeoutLow: 4000, timeoutCritical: 0, hoverPause: true, snoozeMinutes: 10,
    coalesceThreshold: 3, coalesceWindowMs: 20000, autoCollapseOver: 3, idleThresholdMs: 120000, quietWhileBusy: false,
    jobProgress: true, appProgress: true, lockscreenPrivacy: "show", portal: true
  };

  const CONFIG_CATS = ["basic", "panel", "popups", "grouping", "privacy", "theme", "font", "apps"];

  const NOTIFY_POSITIONS = [
    ["top-left", "左上"], ["top-center", "顶部居中"], ["top-right", "右上"],
    ["bottom-left", "左下"], ["bottom-center", "底部居中"], ["bottom-right", "右下"]
  ];

  const CONFIG_NUMBER_SCHEMA = {
    limit: { label: "Limit", min: 0, max: 9999, integer: true, unit: "条" },
    historyLength: { label: "History length", min: 1, max: 99999, integer: true, unit: "条" },
    notifyWidth: { label: "Notify width", min: 240, max: 900, integer: true, unit: "px" },
    notifyMarginX: { label: "Horizontal margin", min: 0, max: 2000, integer: true, unit: "px" },
    notifyMarginY: { label: "Vertical margin", min: 0, max: 2000, integer: true, unit: "px" },
    timeout: { label: "Timeout", min: 0, max: 600000, integer: true, unit: "ms" },
    timeoutLow: { label: "Low-priority timeout", min: 0, max: 600000, integer: true, unit: "ms" },
    timeoutCritical: { label: "Critical timeout", min: 0, max: 600000, integer: true, unit: "ms" },
    snoozeMinutes: { label: "Snooze", min: 0, max: 1440, integer: true, unit: "min" },
    coalesceThreshold: { label: "Coalesce threshold", min: 0, max: 100, integer: true, unit: "条" },
    coalesceWindowMs: { label: "Coalesce window", min: 0, max: 600000, integer: true, unit: "ms" },
    autoCollapseOver: { label: "Auto-collapse over", min: 0, max: 100, integer: true, unit: "条" },
    idleThresholdMs: { label: "Idle threshold", min: 0, max: 3600000, integer: true, unit: "ms" }
  };

  const APP_CATALOG = [
    { id: "chat", name: "聊天", kind: "app", icon: "message", detail: "chat.desktop · org.glassosd.Chat" },
    { id: "mail", name: "邮件", kind: "app", icon: "mail", detail: "mail.desktop · org.glassosd.Mail" },
    { id: "calendar", name: "日历", kind: "app", icon: "calendar", detail: "calendar.desktop · org.glassosd.Calendar" },
    { id: "files", name: "文件", kind: "app", icon: "folder", detail: "files.desktop · org.glassosd.Files" },
    { id: "system", name: "系统", kind: "app", icon: "refresh", detail: "system.desktop · org.glassosd.System" },
    { id: "systemd-notify", name: "systemd-notify", kind: "service", icon: "bell", detail: "systemd unit · systemd-notify.service" },
    { id: "polkit", name: "polkit", kind: "service", icon: "lock", detail: "systemd unit · polkit.service" }
  ];

  const ACCENT_PRESETS = ["#3daee9", "#2ecc71", "#f1c40f", "#e67e22", "#e91e63", "#9b59b6", "#e74c3c"];

  const THEME_BG = { soft: "#E9EDF2", glass: "#EAF0F6", luxury: "#0E0E10", matte: "#141517" };

  function freshNotifications() {
    return INITIAL_NOTIFICATIONS.map((note) => ({
      ...note,
      lines: note.lines ? note.lines.map((line) => ({ ...line })) : undefined
    }));
  }

  const state = {
    theme: "glass",
    scene: "notify",
    configCat: "theme",
    fallback: false,
    dnd: false,
    wifi: true,
    volume: 65,
    brightness: 85,
    osdKind: "volume",
    osdLockOn: true,
    search: "",
    fonts: freshFontConfig(),
    region: "panel",
    picker: { open: false, region: "panel", role: "titleMain", search: "" },
    configAlert: false,
    simUnavailable: false,
    fontError: null,
    dragFallback: null,
    notifications: freshNotifications(),
    config: { ...CONFIG_DEFAULTS },
    scheme: null,
    accent: null,
    simThemePath: false,
    bluetooth: true,
    muted: false,
    mprisPlaying: true,
    centerFilter: null,
    collapsed: {},
    appSelected: null,
    appRefreshing: false,
    appRules: {},
    restarting: false,
    configError: null,
    testPopupId: null
  };

  const byId = (id) => document.getElementById(id);
  const all = (selector) => Array.from(document.querySelectorAll(selector));

  const ui = {
    osd: byId("osd"), osdLabel: byId("osdLabel"), osdValue: byId("osdValue"),
    osdSegments: byId("osdSegments"), osdIconUse: byId("osdIconUse"),
    notifyStack: byId("notifyStack"), notifyList: byId("notifyList"),
    notifyBadge: byId("notifyBadge"), notifySearch: byId("notifySearch"),
    centerPanel: byId("centerPanel"), centerClose: byId("centerClose"),
    centerTitle: byId("centerTitle"), centerShowAll: byId("centerShowAll"),
    centerConfigure: byId("centerConfigure"), centerClear: byId("centerClear"),
    panelScroll: byId("panelScroll"),
    themePanel: byId("themePanel"), dndIndicator: byId("dndIndicator"),
    dndToggle: byId("dndToggle"), volumeSlider: byId("volumeSlider"),
    volumeValue: byId("volumeValue"), brightnessSlider: byId("brightnessSlider"),
    brightnessValue: byId("brightnessValue"), themeOptions: byId("themeOptions"),
    schemeOptions: byId("schemeOptions"), schemeNote: byId("schemeNote"),
    accentRow: byId("accentRow"), componentSpecs: byId("componentSpecs"),
    themePill: byId("themePill"), protoPanel: byId("protoPanel"),
    protoCollapse: byId("protoCollapse"), fallbackRow: byId("fallbackRow"),
    fallbackToggle: byId("fallbackToggle"), wifiData: byId("wifiData"),
    wifiQuick: byId("wifiQuick"), bellButton: byId("bellButton"),
    toast: byId("toast"), themePane: byId("themePane"), fontPane: byId("fontPane"),
    regionSwitch: byId("regionSwitch"), fontEditor: byId("fontEditor"),
    fontPicker: byId("fontPicker"), configAlert: byId("configAlert"),
    dismissAlert: byId("dismissAlert"), simUnavailableToggle: byId("simUnavailableToggle"),
    simCorrupt: byId("simCorrupt"), simThemePathToggle: byId("simThemePathToggle"),
    configTest: byId("configTest"), configRestart: byId("configRestart"),
    themeBack: byId("themeBack"), themeReload: byId("themeReload"),
    themePathWarning: byId("themePathWarning"), themePathValue: byId("themePathValue"),
    accentPresets: byId("accentPresets"), followTheme: byId("followTheme"),
    accentHex: byId("accentHex"), saveAccentHex: byId("saveAccentHex"),
    componentPath: byId("componentPath"), componentLocked: byId("componentLocked"),
    settingsPane: byId("settingsPane"), appsPane: byId("appsPane")
  };

  let toastTimer = 0;
  let restartTimer = 0;
  let refreshTimer = 0;
  let refreshToken = 0;

  function escapeHtml(value) {
    return String(value).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  function icon(name) {
    return `<svg class="icon" aria-hidden="true"><use href="${ICONS[name] || ICONS.bell}"></use></svg>`;
  }

  function unreadCount() {
    return state.notifications.filter((note) => note.unread).length;
  }

  function findNotification(id) {
    return state.notifications.find((note) => note.id === id);
  }

  function showToast(message) {
    ui.toast.textContent = message;
    ui.toast.classList.add("is-visible");
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => ui.toast.classList.remove("is-visible"), 2400);
  }

  function normalizeHex(raw) {
    const value = String(raw || "").trim();
    if (/^#[0-9a-fA-F]{3}$/.test(value)) {
      return `#${value[1]}${value[1]}${value[2]}${value[2]}${value[3]}${value[3]}`.toLowerCase();
    }
    if (/^#[0-9a-fA-F]{6}$/.test(value)) return value.toLowerCase();
    return null;
  }

  function hexToRgb(hex) {
    const value = normalizeHex(hex) || "#000000";
    return [1, 3, 5].map((i) => parseInt(value.slice(i, i + 2), 16));
  }

  function mixHex(from, to, ratio) {
    const a = hexToRgb(from);
    const b = hexToRgb(to);
    const mixed = a.map((channel, i) => Math.round(channel + (b[i] - channel) * ratio));
    return `#${mixed.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
  }

  function relLuminance(hex) {
    const channels = hexToRgb(hex).map((c) => {
      const s = c / 255;
      return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
  }

  function contrastRatio(a, b) {
    const la = relLuminance(a);
    const lb = relLuminance(b);
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
  }

  function adjustAccent(hex, themeId) {
    const bg = THEME_BG[themeId] || "#0E0E10";
    let result = normalizeHex(hex) || "#3daee9";
    const target = relLuminance(bg) > 0.4 ? "#000000" : "#ffffff";
    let steps = 0;
    while (contrastRatio(result, bg) < 4.5 && steps < 18) {
      result = mixHex(result, target, 0.12);
      steps += 1;
    }
    return result;
  }

  function effectiveScheme() {
    return state.scheme || THEMES[state.theme].scheme;
  }

  function accentInfo() {
    const theme = THEMES[state.theme];
    if (!state.accent) {
      return { name: theme.accentName, value: theme.accent, adjusted: false, custom: false, effective: theme.accent };
    }
    const norm = normalizeHex(state.accent) || theme.accent;
    const effective = adjustAccent(norm, state.theme);
    return { name: "自定义强调色", value: norm, adjusted: effective !== norm, custom: true, effective };
  }

  function applyAppearance() {
    const body = document.body;
    const limit = state.config.notifyWidth;
    body.style.setProperty("--notify-w", `${limit}px`);
    body.style.setProperty("--panel-w", `${limit}px`);
    if (state.accent) {
      const info = accentInfo();
      const fg = contrastRatio(info.effective, "#ffffff") >= contrastRatio(info.effective, "#000000") ? "#ffffff" : "#000000";
      body.style.setProperty("--accent", info.effective);
      body.style.setProperty("--link", info.effective);
      body.style.setProperty("--on-accent", fg);
    } else {
      body.style.removeProperty("--accent");
      body.style.removeProperty("--link");
      body.style.removeProperty("--on-accent");
    }
    const stack = ui.notifyStack;
    const position = state.config.notifyPosition;
    stack.style.top = "auto";
    stack.style.bottom = "auto";
    stack.style.left = "auto";
    stack.style.right = "auto";
    stack.style.transform = "none";
    const vertical = position.startsWith("top") ? "top" : "bottom";
    stack.style[vertical] = `${18 + state.config.notifyMarginY}px`;
    if (position.endsWith("left")) stack.style.left = `${26 + state.config.notifyMarginX}px`;
    else if (position.endsWith("right")) stack.style.right = `${26 + state.config.notifyMarginX}px`;
    else {
      stack.style.left = "50%";
      stack.style.transform = `translateX(calc(-50% + ${state.config.notifyMarginX}px))`;
    }
  }

  function findApp(nameOrId) {
    return APP_CATALOG.find((item) => item.id === nameOrId || item.name === nameOrId) || null;
  }

  function overridesFor(appId) {
    return state.appRules[appId] || {};
  }

  function effectiveRule(appId) {
    const overrides = overridesFor(appId);
    const ignored = Boolean(overrides.ignored);
    return {
      enabled: ignored ? false : overrides.enabled !== undefined ? Boolean(overrides.enabled) : true,
      ignored,
      alwaysCollapsed: Boolean(overrides.alwaysCollapsed),
      timeout: overrides.timeout !== undefined ? overrides.timeout : state.config.timeout,
      timeoutLow: overrides.timeoutLow !== undefined ? overrides.timeoutLow : state.config.timeoutLow,
      timeoutCritical: overrides.timeoutCritical !== undefined ? overrides.timeoutCritical : state.config.timeoutCritical,
      snoozeMinutes: overrides.snoozeMinutes !== undefined ? overrides.snoozeMinutes : state.config.snoozeMinutes
    };
  }

  function isAppIgnored(appName) {
    const item = findApp(appName);
    if (!item) return false;
    return effectiveRule(item.id).ignored;
  }

  function setSliderFill(input, value) {
    input.style.setProperty("--fill", `${value}%`);
  }

  function syncSliders() {
    ui.volumeSlider.value = String(state.volume);
    ui.volumeValue.textContent = `${state.volume}%`;
    setSliderFill(ui.volumeSlider, state.volume);
    ui.brightnessSlider.value = String(state.brightness);
    ui.brightnessValue.textContent = `${state.brightness}%`;
    setSliderFill(ui.brightnessSlider, state.brightness);
    if (ui.volumeMuteButton) ui.volumeMuteButton.setAttribute("aria-pressed", String(state.muted));
    if (ui.volumeMuteButton) ui.volumeMuteButton.setAttribute("aria-label", state.muted ? "取消静音" : "静音");
    if (ui.volumeMuteUse) ui.volumeMuteUse.setAttribute("href", state.muted ? ICONS.volumeOff : ICONS.volume);
  }

  function popOsd() {
    ui.osd.classList.remove("is-popping");
    void ui.osd.offsetWidth;
    ui.osd.classList.add("is-popping");
  }

  const OSD_PROGRESS = {
    volume: { label: () => state.muted ? "音量（静音）" : "音量", icon: () => state.muted ? ICONS.volumeOff : ICONS.volume, value: () => state.volume },
    brightness: { label: () => "亮度", icon: () => ICONS.sun, value: () => state.brightness },
    mute: { label: () => "已静音", icon: () => ICONS.volumeOff, value: () => 0 },
    mic: { label: () => "麦克风", icon: () => ICONS.mic, value: () => 60 }
  };
  const OSD_LOCKS = { caps: "Caps Lock", num: "Num Lock", fn: "Fn Lock" };

  function osdLabel(kind) {
    if (OSD_LOCKS[kind]) return `${OSD_LOCKS[kind]} ${state.osdLockOn ? "On" : "Off"}`;
    return OSD_PROGRESS[kind] ? OSD_PROGRESS[kind].label() : "音量";
  }

  function renderOsd() {
    const isLock = Object.prototype.hasOwnProperty.call(OSD_LOCKS, state.osdKind);
    ui.osd.classList.toggle("is-status", isLock);
    ui.osd.classList.toggle("is-accent", isLock && state.osdLockOn);
    if (isLock) {
      ui.osdLabel.textContent = OSD_LOCKS[state.osdKind];
      ui.osdValue.textContent = state.osdLockOn ? "On" : "Off";
      ui.osdIconUse.setAttribute("href", ICONS.lock);
      ui.osdSegments.innerHTML = "";
      ui.osd.setAttribute("aria-label", `${OSD_LOCKS[state.osdKind]} ${state.osdLockOn ? "On" : "Off"}`);
      return;
    }
    const info = OSD_PROGRESS[state.osdKind] || OSD_PROGRESS.volume;
    const value = info.value();
    ui.osdLabel.textContent = info.label();
    ui.osdValue.textContent = String(value);
    ui.osdIconUse.setAttribute("href", info.icon());
    const on = Math.round((value / 100) * SEG_COUNT);
    let segments = "";
    for (let i = 0; i < SEG_COUNT; i += 1) {
      segments += `<i class="seg${i < on ? " is-on" : ""}"></i>`;
    }
    ui.osdSegments.innerHTML = segments;
    ui.osd.setAttribute("aria-label", `${info.label()} ${value}%，点击切换为${state.osdKind === "brightness" ? "音量" : "亮度"}`);
  }

  function setOsdKind(kind) {
    if (OSD_LOCKS[kind] && state.osdKind === kind) state.osdLockOn = !state.osdLockOn;
    state.osdKind = kind;
    renderOsd();
    renderProtoPanel();
    popOsd();
    showToast(`OSD：${osdLabel(kind)}`);
  }

  function toggleOsdKind() {
    setOsdKind(state.osdKind === "volume" ? "brightness" : "volume");
  }

  function showVolumeOsd() {
    state.osdKind = "volume";
    renderOsd();
    popOsd();
    showToast(`音量 OSD · ${state.volume}%`);
  }

  function stackCard(note) {
    const unreadCopy = note.unread ? `${note.count} 条未读` : "已读";
    const head = `<div class="notify-head">
      <span class="app-icon">${icon(note.icon)}</span>
      <span class="notify-app">${escapeHtml(note.app)}</span>
      ${note.kind === "chat" ? `<span class="notify-count">${unreadCopy}</span>` : ""}
      <span class="notify-time">${escapeHtml(note.time)}</span>
      <button class="icon-btn tiny" type="button" data-dismiss="${note.id}" aria-label="收起此通知">${icon("x")}</button>
    </div>`;

    if (note.kind === "chat") {
      const lines = note.lines.map((line) => `<div class="chat-line">
        <span class="avatar" aria-hidden="true">${escapeHtml(line.avatar)}</span>
        <div><span class="chat-name">${escapeHtml(line.name)}</span><p>${escapeHtml(line.text)}</p></div>
      </div>`).join("");
      const replyArea = note.replied
        ? `<div class="reply-sent">${icon("check")}<span>已回复：${escapeHtml(note.replied)}</span></div>`
        : `<form class="notify-reply" data-reply-form="${note.id}">
            <input class="input" id="reply-${note.id}" name="reply" type="text" aria-label="回复 ${escapeHtml(note.lines[0].name)}" placeholder="回复 ${escapeHtml(note.lines[0].name)}…" autocomplete="off">
            <button class="btn primary" type="submit">发送</button>
          </form>`;
      const foot = `<div class="notify-foot">
        <button class="text-btn" type="button" data-action="chat-read" data-id="${note.id}" ${note.unread ? "" : "disabled"}>${note.unread ? "全部标为已读" : "已读"}</button>
        <button class="text-btn" type="button" data-action="chat-open" data-id="${note.id}">打开聊天</button>
      </div>`;
      return `<article class="notify-card notify-group" data-notify-id="${note.id}">
        <span class="stack-sheet sheet-2"></span>
        <span class="stack-sheet"></span>
        <div class="notify-surface">${head}${lines}${replyArea}${foot}</div>
      </article>`;
    }

    if (note.kind === "progress") {
      return `<article class="notify-card" data-notify-id="${note.id}">
        <div class="notify-surface">${head}
          <h3 class="notify-title">${escapeHtml(note.title)}</h3>
          <p class="notify-text">${escapeHtml(note.text)}</p>
          <div class="progress-row">
            <div class="progress-copy">
              <span class="notify-app">正在下载</span>
              <span class="progress-meta">${note.progress}%</span>
            </div>
            <div class="progress" role="progressbar" aria-label="下载进度" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${note.progress}"><span class="progress-fill" style="width: ${note.progress}%"></span></div>
          </div>
          <div class="notify-actions">
            <button class="btn secondary" type="button" data-notify-action="later" data-id="${note.id}">稍后提醒</button>
            <button class="btn primary" type="button" data-notify-action="details" data-id="${note.id}">查看详情</button>
          </div>
        </div>
      </article>`;
    }

    if (note.kind === "plain") {
      return `<article class="notify-card" data-notify-id="${note.id}">
        <div class="notify-surface">${head}
          <h3 class="notify-title">${escapeHtml(note.title)}</h3>
          <p class="notify-text">${escapeHtml(note.text || "")}</p>
        </div>
      </article>`;
    }

    const actions = note.accepted
      ? `<div class="reply-sent">${icon("check")}<span>已接受「${escapeHtml(note.title)}」邀请</span></div>`
      : `<div class="notify-actions">
          <button class="btn secondary" type="button" data-notify-action="later" data-id="${note.id}">稍后</button>
          <button class="btn primary" type="button" data-notify-action="accept" data-id="${note.id}">接受</button>
        </div>`;
    return `<article class="notify-card" data-notify-id="${note.id}">
      <div class="notify-surface">${head}
        <h3 class="notify-title">${escapeHtml(note.title)}</h3>
        <p class="notify-text">${escapeHtml(note.text)}</p>
        ${actions}
      </div>
    </article>`;
  }

  function renderNotifyStack() {
    const testNote = state.testPopupId
      ? state.notifications.find((note) => note.id === state.testPopupId && !note.dismissed)
      : null;
    if (state.scene !== "notify" && !testNote) {
      ui.notifyStack.hidden = true;
      ui.notifyStack.classList.remove("is-test-preview");
      return;
    }
    ui.notifyStack.hidden = false;
    ui.notifyStack.classList.toggle("is-test-preview", state.scene !== "notify");
    if (state.scene !== "notify" && testNote) {
      ui.notifyStack.innerHTML = stackCard(testNote);
      return;
    }
    if (state.dnd) {
      ui.notifyStack.innerHTML = `<div class="empty-state">
        <span class="empty-icon">${icon("moon")}</span>
        <p class="empty-title">勿扰模式已开启</p>
        <p class="empty-text">通知已静音，可在通知中心查看全部消息。</p>
        <button class="btn secondary" type="button" data-open-center>查看通知中心</button>
      </div>`;
      return;
    }
    if (!state.config.enabled) {
      ui.notifyStack.innerHTML = `<div class="empty-state">
        <span class="empty-icon">${icon("bell")}</span>
        <p class="empty-title">弹窗通知已关闭</p>
        <p class="empty-text">通知仍会保留在通知中心，不会在桌面弹出。</p>
        <button class="btn secondary" type="button" data-open-center>打开通知中心</button>
      </div>`;
      return;
    }
    const cards = state.notifications.filter((note) => note.stack && !note.dismissed && !isAppIgnored(note.app) && (note.kind === "chat" || note.kind === "progress" || note.kind === "calendar"));
    if (cards.length === 0) {
      ui.notifyStack.innerHTML = `<div class="empty-state">
        <span class="empty-icon">${icon("bell")}</span>
        <p class="empty-title">暂时没有新通知</p>
        <p class="empty-text">新的消息会出现在这里。</p>
        <button class="btn secondary" type="button" data-open-center>打开通知中心</button>
      </div>`;
      return;
    }
    const visible = state.config.limit > 0 ? cards.slice(0, state.config.limit) : cards;
    const hidden = cards.length - visible.length;
    let html = visible.map((note) => stackCard(note)).join("");
    if (hidden > 0 && state.config.indicateHidden) {
      html += `<button class="more-hint" type="button" data-clear-stack>还有 ${hidden} 条等待 · 清除全部</button>`;
    }
    ui.notifyStack.innerHTML = html;
  }

  function notificationMatches(note, query) {
    if (!query) return true;
    const parts = [note.app, note.title, note.text || "", note.summary || ""];
    if (note.lines) {
      note.lines.forEach((line) => {
        parts.push(line.name, line.text);
      });
    }
    return parts.join(" ").toLowerCase().includes(query);
  }

  function entryMarkup(note) {
    const lead = note.lines
      ? `<span class="avatar" aria-hidden="true">${escapeHtml(note.lines[0].avatar)}</span>`
      : `<span class="entry-icon" aria-hidden="true">${icon(note.icon)}</span>`;
    const badge = note.kind === "chat" ? `<span class="notify-count">${note.count} 条</span>` : "";
    return `<div class="entry-wrap">
      <button class="entry row-btn${note.unread ? "" : " is-read"}" type="button" data-notify="${note.id}">
        ${lead}
        <span class="entry-copy">
          <span class="entry-title-row">
            <span class="entry-name">${escapeHtml(note.title)}</span>
            <span class="entry-dot" aria-hidden="true"></span>${badge}
          </span>
          <span class="entry-text">${escapeHtml(note.summary || note.text || "")}</span>
        </span>
        <span class="entry-time">${escapeHtml(note.time)}</span>
      </button>
      <button class="icon-btn tiny entry-gear" type="button" data-open-app-settings="${escapeAttr(note.app)}" aria-label="打开 ${escapeAttr(note.app)} 通知设置">${icon("settings")}</button>
    </div>`;
  }

  function renderNotifyList() {
    const query = state.search.trim().toLowerCase();
    const filtered = state.notifications
      .filter((note) => !isAppIgnored(note.app))
      .filter((note) => !state.centerFilter || note.app === state.centerFilter)
      .filter((note) => notificationMatches(note, query));
    const ordered = state.config.newestFirst ? filtered : filtered.slice().reverse();
    const groupMap = new Map();
    ordered.forEach((note) => {
      if (!groupMap.has(note.app)) groupMap.set(note.app, []);
      groupMap.get(note.app).push(note);
    });
    let html = "";
    if (filtered.length === 0) {
      const appFiltered = state.centerFilter;
      html = `<div class="empty-state center-empty">
        <span class="empty-icon">${icon("search")}</span>
        <p class="empty-title">${appFiltered ? `「${escapeHtml(appFiltered)}」没有通知` : "没有找到通知"}</p>
        <p class="empty-text">${query ? "换一个关键词试试。" : appFiltered ? "点击 Show all 清除按应用筛选。" : "新的通知会出现在这里。"}</p>
        ${appFiltered ? `<button class="btn secondary" type="button" data-center-show-all>Show all</button>` : ""}
      </div>`;
    } else {
      groupMap.forEach((items, appName) => {
        const appItem = findApp(appName);
        const rule = appItem ? effectiveRule(appItem.id) : null;
        const hasGroup = items.length > 1;
        if (!hasGroup) {
          html += entryMarkup(items[0]);
          return;
        }
        const explicit = Object.prototype.hasOwnProperty.call(state.collapsed, appName) ? Boolean(state.collapsed[appName]) : null;
        const over = state.config.autoCollapseOver;
        const collapsed = !query && !state.centerFilter && (explicit !== null ? explicit : Boolean(rule && (rule.alwaysCollapsed || (over > 0 && items.length >= over))));
        const appIcon = appItem ? appItem.icon : (items[0].icon || "bell");
        html += `<section class="center-group">
          <div class="center-group-head">
            <button class="center-group-title" type="button" data-center-filter="${escapeAttr(appName)}" aria-label="只看 ${escapeAttr(appName)} 的通知">
              <span class="app-icon">${icon(appIcon)}</span>
              <span class="center-group-name">${escapeHtml(appName)}</span>
              <span class="notify-count">${items.length}</span>
            </button>
            <span class="center-group-spacer"></span>
            <button class="icon-btn tiny" type="button" data-toggle-group="${escapeAttr(appName)}" aria-expanded="${!collapsed}" aria-label="${collapsed ? "展开" : "折叠"} ${escapeAttr(appName)} 通知组">${icon("chevron")}</button>
            <button class="icon-btn tiny" type="button" data-open-app-settings="${escapeAttr(appName)}" aria-label="打开 ${escapeAttr(appName)} 通知设置">${icon("settings")}</button>
          </div>
          ${collapsed ? "" : `<div class="center-group-items">${items.map((note) => entryMarkup(note)).join("")}</div>`}
        </section>`;
      });
    }
    ui.notifyList.innerHTML = html;
    ui.centerClear.disabled = state.notifications.length === 0;
    ui.centerShowAll.hidden = !state.centerFilter;
  }

  function renderPanels() {
    ui.centerPanel.hidden = state.scene !== "center";
    ui.themePanel.hidden = state.scene !== "theme" && state.scene !== "font";
    ui.configAlert.hidden = !state.configAlert;
    ui.dndIndicator.hidden = !state.dnd;
    ui.dndToggle.setAttribute("aria-checked", String(state.dnd));
    const unread = unreadCount();
    ui.notifyBadge.hidden = state.dnd || unread === 0;
    ui.notifyBadge.textContent = String(unread);
    ui.bellButton.setAttribute("aria-label", unread > 0 ? `打开通知中心，${unread} 条未读` : "打开通知中心");
  }

  function renderThemePanel() {
    const theme = THEMES[state.theme];
    ui.themePill.textContent = theme.name;
    const builtin = `<button class="theme-option" type="button" role="radio" aria-checked="false" data-set-theme="default">
      <span class="theme-radio" aria-hidden="true"></span>
      <span class="theme-copy"><span class="theme-name">Built-in default</span><span class="theme-file">内置默认主题 · 原型仅提示，不写主题文件</span></span>
      <span class="theme-swatch default" aria-hidden="true"></span>
    </button>`;
    ui.themeOptions.innerHTML = builtin + Object.entries(THEMES).map(([id, item]) => `<button class="theme-option" type="button" role="radio" aria-checked="${id === state.theme}" data-set-theme="${id}">
      <span class="theme-radio" aria-hidden="true"></span>
      <span class="theme-copy"><span class="theme-name">${item.name}</span><span class="theme-file">${item.file}</span></span>
      <span class="theme-swatch ${id}" aria-hidden="true"></span>
    </button>`).join("");
    const scheme = effectiveScheme();
    ui.schemeOptions.innerHTML = ["light", "dark"].map((option) => `<button class="segmented-btn" type="button" role="radio" aria-checked="${scheme === option}" data-scheme="${option}">${option === "light" ? "亮色" : "暗色"}</button>`).join("");
    ui.schemeNote.textContent = state.scheme
      ? `已手动选择${state.scheme === "light" ? "亮色" : "暗色"}；四套内置主题都完整声明了亮/暗色，主题文件中的固定色优先，配色方案只影响未固定颜色的控件。`
      : `当前跟随主题固定为${scheme === "light" ? "亮色" : "暗色"}；点击可切换配色偏好，但主题文件中的固定色始终优先。`;
    const info = accentInfo();
    const pill = info.custom ? (info.adjusted ? "已自动加深" : "自定义") : "来自主题";
    ui.accentRow.innerHTML = `<span class="accent-dot" aria-hidden="true" style="background:${info.effective}"></span><span class="accent-name">${info.name}</span><span class="accent-value">${info.effective}${info.adjusted ? ` <small>（输入 ${info.value}）</small>` : ""}</span><span class="pill">${pill}</span>`;
    ui.accentPresets.innerHTML = ACCENT_PRESETS.map((hex) => {
      const active = state.accent && normalizeHex(state.accent) === hex;
      return `<button class="accent-preset" type="button" style="background:${hex}" data-accent-preset="${hex}" aria-label="强调色 ${hex}" aria-pressed="${active}"></button>`;
    }).join("");
    ui.followTheme.disabled = !state.accent;
    if (document.activeElement !== ui.accentHex) ui.accentHex.value = state.accent || "";
    ui.themePathWarning.hidden = !state.simThemePath;
    ui.themePathValue.textContent = "~/Downloads/custom-glass.json";
    ui.componentPath.textContent = `当前主题文件：${theme.file}`;
    ui.componentLocked.hidden = false;
    ui.componentSpecs.innerHTML = theme.specs.map(([label, value]) => `<div class="component-spec"><dt>${label}</dt><dd>${value}</dd></div>`).join("");
  }

  function escapeAttr(value) {
    return escapeHtml(value).replace(/"/g, "&quot;");
  }

  function regionMainId(region, role) {
    if (region.shared) return region.titleMain;
    return role === "title" ? region.titleMain : region.bodyMain;
  }

  function regionFallbacks(region, role) {
    if (region.shared) return region.titleFallbacks;
    return role === "title" ? region.titleFallbacks : region.bodyFallbacks;
  }

  function setRegionMain(region, role, id) {
    if (region.shared) {
      region.titleMain = id;
      region.bodyMain = id;
      return;
    }
    if (role === "title") region.titleMain = id;
    else region.bodyMain = id;
  }

  function mirrorSharedFallbacks(region) {
    if (region.shared) region.bodyFallbacks = region.titleFallbacks.slice();
  }

  function mainIsUnavailable(region, role) {
    const id = regionMainId(region, role);
    if (!id || !state.simUnavailable) return false;
    return region.shared || role === "title";
  }

  function fontStackFor(region, role) {
    const parts = [];
    const mainId = regionMainId(region, role);
    const mainFont = fontById(mainId);
    if (!mainIsUnavailable(region, role) && mainFont.installed) parts.push(mainFont.stack);
    regionFallbacks(region, role).forEach((id) => {
      const font = fontById(id);
      if (font.installed) parts.push(font.stack);
    });
    parts.push(SYSTEM_FONT.stack);
    return parts.join(", ");
  }

  function applyFontVars() {
    const root = document.documentElement;
    ["panel", "popup"].forEach((regionId) => {
      const region = state.fonts[regionId];
      ["title", "body"].forEach((role) => {
        const type = role === "title" ? region.titleType : region.bodyType;
        root.style.setProperty(`--font-${regionId}-${role}`, fontStackFor(region, role));
        root.style.setProperty(`--font-${regionId}-${role}-size`, `${type.size}px`);
        root.style.setProperty(`--font-${regionId}-${role}-weight`, String(type.weight));
        root.style.setProperty(`--font-${regionId}-${role}-spacing`, `${type.spacing}em`);
        root.style.setProperty(`--font-${regionId}-${role}-tracking`, `${((type.spacing - 1) * 0.1).toFixed(3)}em`);
      });
    });
  }

  function typeErrorKey(regionId, role, field) {
    return `${regionId}.${role}.${field}`;
  }

  function typeFieldError(regionId, role, field) {
    if (!state.fontError) return null;
    return state.fontError.key === typeErrorKey(regionId, role, field) ? state.fontError : null;
  }

  function mainFontMarkup(region, regionId, role) {
    const id = regionMainId(region, role);
    const font = fontById(id);
    const unavailable = mainIsUnavailable(region, role);
    return `<button class="font-main-row" type="button" data-open-picker data-region="${regionId}" data-role="${role}" data-kind="main" aria-label="选择主字体，当前 ${escapeAttr(font.name)}">
      <span class="font-main-copy">
        <span class="font-main-label">主字体 <small lang="en">Main font</small></span>
        <span class="font-main-name">${escapeHtml(font.name)}${unavailable ? `<span class="font-status is-unavailable">不可用</span>` : ""}</span>
        <span class="font-main-desc">${escapeHtml(unavailable ? "未安装 · 已回退到备用字体或系统默认" : font.desc)}</span>
      </span>
      <span class="font-main-action">选择${icon("chevron")}</span>
    </button>`;
  }

  function fallbackItemMarkup(regionId, role, id, index, total) {
    const font = fontById(id);
    const unavailable = !font.installed;
    return `<div class="fallback-item" draggable="true" data-fallback-item data-region="${regionId}" data-role="${role}" data-index="${index}">
      <span class="drag-handle" aria-hidden="true">⋮⋮</span>
      <span class="fallback-order">${index + 1}</span>
      <span class="fallback-copy">
        <span class="fallback-name">${escapeHtml(font.name)}${unavailable ? `<span class="font-status is-unavailable">不可用</span>` : ""}</span>
        <span class="fallback-desc">${escapeHtml(font.desc)}</span>
      </span>
      <span class="fallback-actions">
        <button class="icon-btn tiny" type="button" data-fallback-move="up" data-region="${regionId}" data-role="${role}" data-index="${index}" ${index === 0 ? "disabled" : ""} aria-label="上移备用字体">↑</button>
        <button class="icon-btn tiny" type="button" data-fallback-move="down" data-region="${regionId}" data-role="${role}" data-index="${index}" ${index === total - 1 ? "disabled" : ""} aria-label="下移备用字体">↓</button>
        <button class="icon-btn tiny" type="button" data-fallback-remove data-region="${regionId}" data-role="${role}" data-index="${index}" aria-label="移除备用字体 ${escapeAttr(font.name)}">${icon("x")}</button>
      </span>
    </div>`;
  }

  function fallbackSectionMarkup(region, regionId, role) {
    const ids = regionFallbacks(region, role);
    const list = ids.length
      ? `<div class="fallback-list" role="list" aria-label="备用字体顺序">${ids.map((id, index) => fallbackItemMarkup(regionId, role, id, index, ids.length)).join("")}</div>`
      : `<p class="fallback-empty">暂无备用字体。主字体缺字或不可用时直接回退到系统默认。</p>`;
    return `<div class="field-block">
      <div class="field-head">
        <span class="field-label">备用字体 <small lang="en">Fallback fonts</small></span>
        <span class="field-count">${ids.length}</span>
      </div>
      ${list}
      <button class="add-fallback-btn" type="button" data-open-picker data-region="${regionId}" data-role="${role}" data-kind="fallback">+ 添加备用字体</button>
    </div>`;
  }

  function typeCardMarkup(region, regionId, role) {
    const type = role === "title" ? region.titleType : region.bodyType;
    const roleLabel = role === "title" ? "标题" : "正文";
    const roleEn = role === "title" ? "Title" : "Body";
    const sizeError = typeFieldError(regionId, role, "size");
    const spacingError = typeFieldError(regionId, role, "spacing");
    const weights = FONT_WEIGHTS.map((item) => `<option value="${item.value}" ${item.value === type.weight ? "selected" : ""}>${item.label}</option>`).join("");
    return `<div class="type-card" data-type-card="${role}">
      <div class="type-head"><span class="type-name">${roleLabel}</span><span class="type-en" lang="en">${roleEn}</span></div>
      <label class="type-field">
        <span class="type-label">字号 <small lang="en">Font size</small></span>
        <span class="type-input-wrap${sizeError ? " is-invalid" : ""}">
          <input class="input type-input" type="number" inputmode="numeric" min="${FONT_SIZE_MIN}" max="${FONT_SIZE_MAX}" step="1" value="${type.size}" data-type-input data-region="${regionId}" data-role="${role}" data-field="size" aria-label="${roleLabel}字号" ${sizeError ? `aria-invalid="true"` : ""}>
          <span class="type-unit">px</span>
        </span>
        ${sizeError ? `<span class="field-error" role="alert">${escapeHtml(sizeError.message)}</span>` : ""}
      </label>
      <label class="type-field">
        <span class="type-label">字重 <small lang="en">Weight</small></span>
        <span class="select-wrap">
          <select class="input type-select" data-type-input data-region="${regionId}" data-role="${role}" data-field="weight" aria-label="${roleLabel}字重">${weights}</select>
          ${icon("chevron")}
        </span>
      </label>
      <label class="type-field">
        <span class="type-label">字距 <small lang="en">Letter spacing</small></span>
        <span class="type-input-wrap${spacingError ? " is-invalid" : ""}">
          <input class="input type-input" type="number" inputmode="decimal" min="${FONT_SPACING_MIN}" max="${FONT_SPACING_MAX}" step="0.1" value="${type.spacing}" data-type-input data-region="${regionId}" data-role="${role}" data-field="spacing" aria-label="${roleLabel}字距" ${spacingError ? `aria-invalid="true"` : ""}>
          <span class="type-unit">em</span>
        </span>
        ${spacingError ? `<span class="field-error" role="alert">${escapeHtml(spacingError.message)}</span>` : ""}
      </label>
    </div>`;
  }

  function fontPreviewInner(regionId) {
    return `<div class="font-preview-head"><span>实时预览</span><span class="pill">${regionId === "panel" ? "面板区域" : "弹窗区域"}</span></div>
      <p class="font-preview-title">通知标题 Notification Title</p>
      <p class="font-preview-body">系统更新已完成，点击查看详情。The quick brown fox jumps over the lazy dog.</p>`;
  }

  const CONFIG_SECTIONS = {
    basic: {
      label: "基础显示", en: "Basic display",
      intro: "控制通知是否弹出、保留多少历史以及基础显示偏好；所有修改即时保存。",
      rows: [
        { key: "language", kind: "select", title: "语言", en: "Language", desc: "界面语言。KF6 < 6.8 下切换语言需要重启后生效。", options: [["system", "跟随系统"], ["en", "English"], ["zh_CN", "简体中文"]], restart: "重启后生效（KF6 < 6.8）" },
        { key: "enabled", kind: "toggle", title: "启用通知", en: "Enabled", desc: "关闭后不再弹出桌面通知，但新通知仍会写入通知中心历史。" },
        { key: "limit", kind: "number", title: "弹窗数量上限", en: "Limit", desc: "同时显示的通知弹窗上限；0 表示不限制。默认 4。" },
        { key: "historyLength", kind: "number", title: "历史上限", en: "History length", desc: "通知中心保留的最大记录数，至少为 1，默认 200；调小后立即裁剪旧记录。" },
        { key: "newestFirst", kind: "toggle", title: "最新通知置顶", en: "Newest first", desc: "关闭时最新通知在列表底部，打开通知中心自动滚动到最新；默认关闭。" },
        { key: "indicateHidden", kind: "toggle", title: "提示被隐藏的通知", en: "Indicate hidden", desc: "弹窗达到 Limit 被隐藏时，在桌面叠层底部提示还有多少条未显示。" }
      ]
    },
    panel: {
      label: "面板配置", en: "Panel configuration",
      intro: "通知中心、配置视图、弹窗与 OSD 共享同一套宽度和位置设置。",
      rows: [
        { key: "notifyWidth", kind: "number", title: "面板宽度", en: "Notify width", desc: "通知中心、配置视图、弹窗与 OSD 的共享宽度，范围 240–900px，默认 380px。" },
        { key: "notifyPosition", kind: "select", title: "弹窗位置", en: "Notify position", desc: "桌面通知叠层出现的位置，默认右上角。", options: NOTIFY_POSITIONS },
        { key: "notifyMarginX", kind: "number", title: "水平边距", en: "Notify margin X", desc: "叠层距屏幕左右边缘的额外偏移，范围 0–2000px，默认 0。" },
        { key: "notifyMarginY", kind: "number", title: "垂直边距", en: "Notify margin Y", desc: "叠层距屏幕上下边缘的额外偏移，范围 0–2000px，默认 0。" }
      ]
    },
    popups: {
      label: "弹窗与超时", en: "Popups & timeouts",
      intro: "统一管理通知的自动关闭、悬停暂停与稍后提醒间隔。",
      rows: [
        { key: "timeout", kind: "number", title: "默认超时", en: "Timeout", desc: "普通通知的自动关闭时间（毫秒）；0 表示不自动关闭。默认 6000。" },
        { key: "timeoutLow", kind: "number", title: "低优先级超时", en: "Timeout low", desc: "低优先级通知的自动关闭时间（毫秒）；默认 4000。" },
        { key: "timeoutCritical", kind: "number", title: "紧急通知超时", en: "Timeout critical", desc: "紧急通知的自动关闭时间（毫秒）；0 表示保持显示直到手动关闭。默认 0。" },
        { key: "hoverPause", kind: "toggle", title: "悬停暂停", en: "Hover pause", desc: "鼠标悬停在弹窗上时暂停计时器，移开后继续倒计时。" },
        { key: "snoozeMinutes", kind: "number", title: "稍后提醒间隔", en: "Snooze minutes", desc: "点击稍后提醒后再次弹出的分钟数；默认 10，0 表示不自动再次弹出。" }
      ]
    },
    grouping: {
      label: "分组与空闲", en: "Grouping & idle",
      intro: "控制通知合并、自动折叠以及空闲与忙碌时的行为。",
      rows: [
        { key: "coalesceThreshold", kind: "number", title: "合并阈值", en: "Coalesce threshold", desc: "同一应用连续通知达到该数量时合并为一条；默认 3，0 表示不合并。" },
        { key: "coalesceWindowMs", kind: "number", title: "合并窗口", en: "Coalesce window", desc: "合并判定时间窗口（毫秒）；默认 20000。" },
        { key: "autoCollapseOver", kind: "number", title: "自动折叠阈值", en: "Auto collapse over", desc: "通知中心组内条目数达到该值时自动折叠；默认 3，0 表示不自动折叠。" },
        { key: "idleThresholdMs", kind: "number", title: "空闲阈值", en: "Idle threshold", desc: "无操作达到该时长后视为空闲（毫秒）；默认 120000。" },
        { key: "quietWhileBusy", kind: "toggle", title: "忙碌时静默", en: "Quiet while busy", desc: "共享屏幕、全屏演示或通话中抑制弹窗；默认关闭。" }
      ]
    },
    privacy: {
      label: "隐私与集成", en: "Privacy & integration",
      intro: "控制进度通知、锁屏内容与门户集成；部分设置需要重启后生效。",
      rows: [
        { key: "jobProgress", kind: "toggle", title: "任务进度通知", en: "Job progress", desc: "为长时间任务显示进度通知；关闭后依赖它的应用进度通知不可用。", restart: "重启后生效" },
        { key: "appProgress", kind: "toggle", title: "应用进度通知", en: "App progress", desc: "允许应用更新自己的进度通知；依赖「任务进度通知」。", restart: "重启后生效", dependsOn: "jobProgress" },
        { key: "lockscreenPrivacy", kind: "select", title: "锁屏隐私", en: "Lockscreen privacy", desc: "锁屏时通知内容的显示方式。", options: [["show", "显示完整内容"], ["hide-content", "隐藏正文"], ["hide", "完全隐藏"]] },
        { key: "portal", kind: "toggle", title: "Portal 集成", en: "Portal", desc: "允许沙盒应用通过 XDG Desktop Portal 发送通知。", restart: "重启后生效" }
      ]
    }
  };

  function configRowMeta(key) {
    for (const section of Object.values(CONFIG_SECTIONS)) {
      const row = section.rows.find((item) => item.key === key);
      if (row) return row;
    }
    return null;
  }

  function configFieldMarkup(row) {
    const key = row.key;
    const disabled = row.dependsOn ? !state.config[row.dependsOn] : false;
    const error = state.configError && state.configError.key === key
      ? `<span class="field-error" role="alert">${escapeHtml(state.configError.message)}</span>`
      : "";
    let control = "";
    if (row.kind === "toggle") {
      const checked = disabled ? false : Boolean(state.config[key]);
      control = `<button class="toggle-switch" type="button" role="switch" data-config-toggle="${key}" aria-checked="${checked}" aria-label="${escapeAttr(row.title)}" ${disabled ? "disabled" : ""}><span></span></button>`;
    } else if (row.kind === "select") {
      control = `<span class="select-wrap"><select class="input type-select setting-select" data-config-select="${key}" aria-label="${escapeAttr(row.title)}">${row.options.map(([value, label]) => `<option value="${value}" ${state.config[key] === value ? "selected" : ""}>${label}</option>`).join("")}</select>${icon("chevron")}</span>`;
    } else {
      const schema = CONFIG_NUMBER_SCHEMA[key];
      control = `<span class="setting-number"><input class="input type-input setting-input" type="number" inputmode="numeric" min="${schema.min}" max="${schema.max}" step="1" value="${state.config[key]}" data-config-number="${key}" aria-label="${escapeAttr(row.title)}"><span class="setting-unit">${schema.unit}</span></span>`;
    }
    return `<div class="setting-row${disabled ? " is-disabled" : ""}">
      <div class="setting-copy">
        <span class="setting-title">${escapeHtml(row.title)} <small lang="en">${escapeHtml(row.en)}</small>${row.restart ? `<span class="restart-tag">${escapeHtml(row.restart)}</span>` : ""}</span>
        <span class="setting-desc">${escapeHtml(row.desc)}</span>
        ${error}
      </div>
      <div class="setting-control">${control}</div>
    </div>`;
  }

  function renderSettingsPane() {
    const section = CONFIG_SECTIONS[state.configCat];
    ui.settingsPane.hidden = !section;
    if (!section) {
      ui.settingsPane.innerHTML = "";
      return;
    }
    let html = `<section class="setting-section">
      <div class="section-heading">
        <h3>${section.label} <span class="heading-tag" lang="en">${section.en}</span></h3>
        <p>${section.intro}</p>
      </div>
      <div class="setting-rows">${section.rows.map((row) => configFieldMarkup(row)).join("")}</div>`;
    if (state.configCat === "panel") {
      html += `<div class="setting-row">
        <div class="setting-copy"><span class="setting-title">恢复默认宽度 <small lang="en">Reset to 380</small></span><span class="setting-desc">将通知中心、配置视图、弹窗与 OSD 的共享宽度恢复为默认 380px。</span></div>
        <div class="setting-control"><button class="chip-btn" type="button" data-reset-notify-width>Reset</button></div>
      </div>`;
    }
    html += `</section>`;
    ui.settingsPane.innerHTML = html;
  }

  const APP_FIELDS = [
    { field: "enabled", kind: "toggle", title: "启用通知", en: "Enabled", desc: "关闭后写入 skip_display：不再弹出，但通知仍保留在通知中心历史中。" },
    { field: "ignored", kind: "toggle", title: "忽略此应用", en: "Ignored", desc: "写入 history_ignore 与 skip_display：不弹窗，也不进入通知中心历史。" },
    { field: "alwaysCollapsed", kind: "toggle", title: "始终折叠", en: "Always collapsed", desc: "此应用的组始终以折叠状态打开，即使未达到自动折叠阈值。" },
    { field: "timeout", kind: "number", title: "弹窗超时", en: "Timeout", desc: "覆盖全局 Timeout（毫秒）；0 表示不自动关闭。" },
    { field: "timeoutLow", kind: "number", title: "低优先级超时", en: "Timeout low", desc: "覆盖全局低优先级超时（毫秒）。" },
    { field: "timeoutCritical", kind: "number", title: "紧急通知超时", en: "Timeout critical", desc: "覆盖全局紧急通知超时（毫秒）；0 表示不自动关闭。" },
    { field: "snoozeMinutes", kind: "number", title: "稍后提醒间隔", en: "Snooze minutes", desc: "覆盖全局稍后提醒间隔（分钟）。" }
  ];

  function appFieldMarkup(item, field) {
    const appId = item.id;
    const rule = effectiveRule(appId);
    const overrides = overridesFor(appId);
    const errKey = `app.${appId}.${field.field}`;
    const error = state.configError && state.configError.key === errKey
      ? `<span class="field-error" role="alert">${escapeHtml(state.configError.message)}</span>`
      : "";
    let desc = field.desc;
    let control = "";
    if (field.field === "enabled" && rule.ignored) desc = "Held off while this app is ignored";
    if (field.kind === "toggle") {
      const checked = Boolean(rule[field.field]);
      const disabled = field.field === "enabled" && rule.ignored;
      control = `<button class="toggle-switch" type="button" role="switch" data-app-toggle="${field.field}" data-app-id="${appId}" aria-checked="${checked}" aria-label="${escapeAttr(item.name)} ${escapeAttr(field.title)}" ${disabled ? "disabled" : ""}><span></span></button>`;
    } else {
      const schema = CONFIG_NUMBER_SCHEMA[field.field];
      const value = overrides[field.field] !== undefined ? overrides[field.field] : rule[field.field];
      control = `<span class="setting-number"><input class="input type-input setting-input" type="number" inputmode="numeric" min="${schema.min}" max="${schema.max}" step="1" value="${value}" placeholder="全局 ${state.config[field.field]}" data-app-number="${field.field}" data-app-id="${appId}" aria-label="${escapeAttr(item.name)} ${escapeAttr(field.title)}"><span class="setting-unit">${schema.unit}</span></span>`;
    }
    return `<div class="setting-row app-setting${field.field === "enabled" && rule.ignored ? " is-disabled" : ""}">
      <div class="setting-copy">
        <span class="setting-title">${escapeHtml(field.title)} <small lang="en">${escapeHtml(field.en)}</small></span>
        <span class="setting-desc">${escapeHtml(desc)}</span>
        ${error}
      </div>
      <div class="setting-control">${control}</div>
    </div>`;
  }

  function appItemMarkup(item) {
    const rule = effectiveRule(item.id);
    const count = state.notifications.filter((note) => note.app === item.name).length;
    const flags = [];
    if (rule.ignored) flags.push("已忽略");
    else if (!rule.enabled) flags.push("已静音");
    if (rule.alwaysCollapsed) flags.push("始终折叠");
    return `<button class="app-item" type="button" data-app-open="${item.id}">
      <span class="entry-icon" aria-hidden="true">${icon(item.icon)}</span>
      <span class="app-copy">
        <span class="app-name">${escapeHtml(item.name)}</span>
        <span class="app-detail">${escapeHtml(item.detail)}</span>
      </span>
      <span class="app-meta">${flags.length ? `<span class="pill">${flags.join(" · ")}</span>` : ""}<span class="app-count">${count} 条记录</span></span>
      <span class="app-chevron" aria-hidden="true">${icon("chevron")}</span>
    </button>`;
  }

  function renderAppsPane() {
    if (state.configCat !== "apps") {
      ui.appsPane.hidden = true;
      return;
    }
    ui.appsPane.hidden = false;
    const selected = state.appSelected ? findApp(state.appSelected) : null;
    if (selected) {
      const rule = effectiveRule(selected.id);
      const status = rule.ignored ? "已忽略" : rule.enabled ? "已启用" : "已静音";
      ui.appsPane.innerHTML = `<div class="app-detail-head">
          <button class="text-btn" type="button" data-apps-back>← Back to list</button>
        </div>
        <div class="app-detail-card">
          <span class="entry-icon" aria-hidden="true">${icon(selected.icon)}</span>
          <div class="app-detail-copy">
            <div class="app-detail-title"><h3>${escapeHtml(selected.name)}</h3><span class="pill">${selected.kind === "app" ? "应用" : "系统服务"} · ${status}</span></div>
            <code>${escapeHtml(selected.id)}</code>
            <p>${escapeHtml(selected.detail)}</p>
          </div>
        </div>
        <section class="setting-section">
          <div class="section-heading">
            <h3>按应用设置 <span class="heading-tag" lang="en">Per-application settings</span></h3>
            <p>为 <strong>${escapeHtml(selected.name)}</strong> 单独覆盖全局通知行为；未修改的数值实时继承全局默认。</p>
          </div>
          <div class="setting-rows">${APP_FIELDS.map((field) => appFieldMarkup(selected, field)).join("")}</div>
          <div class="app-rule-note"><code>[Rule app-${escapeHtml(selected.id)}]</code><span>IGNORED=${rule.ignored ? "true" : "false"} · ENABLED=${rule.enabled ? "true" : "false"} · NEVER_EXPIRE=${rule.timeout === 0 ? "true" : "false"}</span></div>
        </section>`;
      return;
    }
    const appItems = APP_CATALOG.filter((item) => item.kind === "app");
    const serviceItems = APP_CATALOG.filter((item) => item.kind === "service");
    ui.appsPane.innerHTML = `<section class="setting-section">
      <div class="section-heading section-heading-row">
        <div>
          <h3>应用管理 <span class="heading-tag" lang="en">Application management</span></h3>
          <p>先列出应用，再列出系统服务。选择条目后可为该应用覆盖启用、忽略、折叠、超时与稍后提醒设置。</p>
        </div>
        <button class="chip-btn" type="button" id="appsRefresh" data-apps-refresh ${state.appRefreshing ? "disabled" : ""} aria-busy="${state.appRefreshing}">${state.appRefreshing ? "Refreshing…" : "Refresh"}</button>
      </div>
      ${state.appRefreshing ? `<div class="apps-status" role="status">正在刷新应用列表…旧结果不会覆盖新结果。</div>` : ""}
      <div class="apps-group">
        <h4>应用 <small lang="en">Applications</small></h4>
        <div class="apps-list">${appItems.map((item) => appItemMarkup(item)).join("")}</div>
      </div>
      <div class="apps-group">
        <h4>系统服务 <small lang="en">System services</small></h4>
        <div class="apps-list">${serviceItems.map((item) => appItemMarkup(item)).join("")}</div>
      </div>
      <p class="panel-footnote">每个应用对应 <code>[Rule app-&lt;id&gt;]</code> 规则组；原型仅保存显式覆盖值，其余实时继承全局默认。</p>
    </section>`;
  }

  function setConfigNumberError(key, message) {
    state.configError = { key, message };
  }

  function parseNumberField(raw, schema) {
    const text = String(raw).trim();
    if (text === "") return null;
    const value = Number(text);
    if (!Number.isFinite(value) || (schema.integer && !Number.isInteger(value))) return null;
    if (value < schema.min || value > schema.max) return null;
    return value;
  }

  function commitConfigNumber(input) {
    const key = input.dataset.configNumber;
    const schema = CONFIG_NUMBER_SCHEMA[key];
    if (!schema) return;
    const value = parseNumberField(input.value, schema);
    if (value === null) {
      setConfigNumberError(key, `${schema.label} 需为 ${schema.min}–${schema.max} 之间的整数`);
      showToast(`已拒绝：${schema.label} 无效，已回退`);
      renderAll();
      return;
    }
    state.configError = null;
    state.config[key] = value;
    if (key === "historyLength") {
      state.notifications = state.notifications.slice(0, value);
      showToast(`已保存：History length = ${value} 条，已裁剪旧记录`);
    } else {
      showToast(`已保存：${schema.label} = ${value}${schema.unit}`);
    }
    renderAll();
  }

  function toggleConfig(key) {
    const row = configRowMeta(key);
    if (!row) return;
    if (row.dependsOn && !state.config[row.dependsOn]) {
      showToast("请先开启 Job progress");
      return;
    }
    state.configError = null;
    state.config[key] = !state.config[key];
    if (key === "jobProgress" && !state.config.jobProgress) state.config.appProgress = false;
    renderAll();
    showToast(`${row.en}：${state.config[key] ? "开启" : "关闭"}`);
  }

  function selectConfig(key, value) {
    const row = configRowMeta(key);
    if (!row || !row.options || !row.options.some(([option]) => option === value)) return;
    state.configError = null;
    state.config[key] = value;
    renderAll();
    const label = row.options.find(([option]) => option === value)[1];
    showToast(`已保存：${row.en} = ${label}`);
  }

  function commitAccentHex() {
    const hex = normalizeHex(ui.accentHex.value);
    if (!hex) {
      showToast("已拒绝：请输入 #rgb 或 #rrggbb 格式的强调色");
      ui.accentHex.value = state.accent || "";
      return;
    }
    state.accent = hex;
    renderAll();
    const info = accentInfo();
    showToast(info.adjusted ? `已保存并自动调整对比度：${info.effective}` : `已保存强调色：${info.effective}`);
  }

  function testNotification() {
    const now = new Date();
    const time = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
    const quiet = !state.config.enabled || state.dnd;
    const id = `test-${Date.now()}`;
    state.notifications.unshift({
      id, group: "today", app: "系统", icon: "bell", kind: "plain", stack: true,
      title: "测试通知", text: "来自 Notification settings 的测试通知", time, unread: false
    });
    state.notifications = state.notifications.slice(0, state.config.historyLength);
    state.testPopupId = quiet || !state.notifications.some((note) => note.id === id) ? null : id;
    renderAll();
    showToast(quiet ? "测试通知已写入历史（静默，不弹窗）" : "测试通知已发送（遵循当前弹窗设置）");
  }

  function simulateRestart() {
    if (state.restarting) return;
    state.restarting = true;
    renderAll();
    showToast("正在重启…");
    window.clearTimeout(restartTimer);
    restartTimer = window.setTimeout(() => {
      state.restarting = false;
      renderAll();
      showToast("重启完成，已保存的配置已生效");
    }, 1500);
  }

  function refreshApps() {
    if (state.appRefreshing) return;
    state.appRefreshing = true;
    refreshToken += 1;
    const token = refreshToken;
    renderAll();
    window.clearTimeout(refreshTimer);
    refreshTimer = window.setTimeout(() => {
      if (token !== refreshToken) return;
      state.appRefreshing = false;
      renderAll();
      showToast("应用列表已刷新");
    }, 700);
  }

  function openAppSettings(appNameOrId) {
    const item = findApp(appNameOrId);
    if (!item) {
      showToast("未在应用管理列表中找到该应用");
      return;
    }
    openConfig("apps");
    state.appSelected = item.id;
    state.appRefreshing = false;
    refreshToken += 1;
    renderAll();
  }

  function toggleAppField(appId, field) {
    const item = findApp(appId);
    if (!item) return;
    const rule = effectiveRule(appId);
    const next = !rule[field];
    if (field === "enabled" && rule.ignored) return;
    state.configError = null;
    state.appRules[appId] = { ...overridesFor(appId), [field]: next };
    renderAll();
    const meta = APP_FIELDS.find((entry) => entry.field === field);
    showToast(`${item.name} · ${meta ? meta.en : field}：${next ? "开启" : "关闭"}`);
  }

  function commitAppNumber(input) {
    const appId = input.dataset.appId;
    const field = input.dataset.appNumber;
    const item = findApp(appId);
    const schema = CONFIG_NUMBER_SCHEMA[field];
    if (!item || !schema) return;
    const value = parseNumberField(input.value, schema);
    if (value === null) {
      setConfigNumberError(`app.${appId}.${field}`, `${item.name} ${schema.label} 需为 ${schema.min}–${schema.max} 之间的整数`);
      showToast(`已拒绝：${item.name} ${schema.label} 无效，已回退`);
      renderAll();
      return;
    }
    state.configError = null;
    state.appRules[appId] = { ...overridesFor(appId), [field]: value };
    renderAll();
    showToast(`已保存：${item.name} · ${schema.label} = ${value}${schema.unit}`);
  }

  function renderFontPane() {
    const regionId = state.region;
    const region = state.fonts[regionId];
    ui.regionSwitch.innerHTML = [["panel", "面板区域"], ["popup", "弹窗区域"]].map(([id, label]) => `<button class="segmented-btn" type="button" role="radio" aria-checked="${regionId === id}" data-region-option="${id}">${label}</button>`).join("");
    ui.themePane.hidden = state.configCat !== "theme";
    ui.fontPane.hidden = state.configCat !== "font";
    ui.configAlert.hidden = !state.configAlert;
    all("[data-config-cat]").forEach((button) => {
      const active = button.dataset.configCat === state.configCat;
      if (button.classList.contains("config-cat")) button.setAttribute("aria-current", active ? "page" : "false");
    });
    const hint = ui.fontPane.querySelector(".region-hint");
    if (hint) {
      const unavailable = mainIsUnavailable(region, "title") || mainIsUnavailable(region, "body");
      if (unavailable && region.shared) hint.textContent = "共用主字体不可用：已回退到备用字体或系统默认；标题与正文的字号、字重、字距仍分别设置。";
      else if (unavailable) hint.textContent = "标题主字体不可用：已回退到备用字体或系统默认；字号、字重、字距仍分别设置。";
      else hint.textContent = "标题与正文的字号、字重、字距始终分别设置；关闭配置视图或切换主题后仍保持。";
    }
    const sharedCard = `<div class="shared-card">
      <div class="shared-copy">
        <span class="shared-title">共用字体 <small lang="en">Shared font</small></span>
        <span class="shared-desc">${region.shared ? "标题与正文共用主字体和备用字体；字号、字重、字距仍分别设置。" : "已分开配置：标题与正文各自使用独立的主字体和备用字体；重新勾选会保留标题并应用到正文。"}</span>
      </div>
      <button class="toggle-switch" type="button" role="switch" aria-checked="${region.shared}" aria-label="共用字体" data-toggle-shared="${regionId}"><span></span></button>
    </div>`;
    let fontGroups;
    if (region.shared) {
      fontGroups = `<div class="font-group"><div class="group-head"><span class="role-name">标题与正文</span><span class="role-en" lang="en">Shared fonts</span></div>${mainFontMarkup(region, regionId, "title")}${fallbackSectionMarkup(region, regionId, "title")}</div>`;
    } else {
      fontGroups = ["title", "body"].map((role) => `<div class="font-group"><div class="group-head"><span class="role-name">${role === "title" ? "标题" : "正文"}</span><span class="role-en" lang="en">${role === "title" ? "Title" : "Body"}</span></div>${mainFontMarkup(region, regionId, role)}${fallbackSectionMarkup(region, regionId, role)}</div>`).join("");
    }
    ui.fontEditor.innerHTML = `<div class="font-editor" data-region-editor="${regionId}">
      ${sharedCard}
      ${fontGroups}
      <div class="typography-block">
        <div class="field-head"><span class="field-label">字号 · 字重 · 字距 <small lang="en">Typography</small></span><span class="field-count">Title / Body</span></div>
        <div class="type-grid">${typeCardMarkup(region, regionId, "title")}${typeCardMarkup(region, regionId, "body")}</div>
      </div>
      <div class="font-preview ${regionId === "popup" ? "is-popup" : ""}" id="fontPreview">${fontPreviewInner(regionId)}</div>
    </div>`;
    renderFontPicker();
  }

  function pickerListMarkup(regionId, region, role, kind, query) {
    const currentMain = regionMainId(region, role);
    const currentFallbacks = regionFallbacks(region, role);
    const needle = query.trim().toLowerCase();
    const candidates = [SYSTEM_FONT, ...FONTS].filter((font) => {
      if (!font.installed && font.id !== currentMain && !currentFallbacks.includes(font.id)) return false;
      if (!needle) return true;
      return `${font.name} ${font.id} ${font.desc || ""}`.toLowerCase().includes(needle);
    });
    if (candidates.length === 0) {
      return `<div class="picker-empty"><p>没有找到匹配的字体</p><span>换一个关键词试试。</span></div>`;
    }
    return candidates.map((font) => {
      const isSystem = font.id === "";
      const isMain = font.id === currentMain;
      const isFallback = currentFallbacks.includes(font.id);
      const unavailable = kind === "main" && isMain && mainIsUnavailable(region, role);
      let disabled = false;
      let tail = "";
      let badge = "";
      if (kind === "main") {
        if (isMain) {
          disabled = true;
          tail = "当前";
        }
        if (unavailable) badge = `<span class="font-status is-unavailable">不可用</span>`;
      } else {
        if (isSystem) {
          disabled = true;
          tail = "系统默认";
        } else if (isMain) {
          disabled = true;
          tail = "主字体";
        } else if (isFallback) {
          disabled = true;
          tail = "已添加";
        } else if (!font.installed) {
          disabled = true;
          badge = `<span class="font-status is-unavailable">不可用</span>`;
        }
        if (isMain && mainIsUnavailable(region, role)) badge = `<span class="font-status is-unavailable">不可用</span>`;
      }
      const selectedMain = kind === "main" && isMain;
      return `<button class="picker-option${selectedMain ? " is-selected" : ""}" type="button" data-pick-font="${escapeAttr(font.id)}" ${disabled ? "disabled" : ""}>
        <span class="picker-mark" aria-hidden="true">${selectedMain ? icon("check") : isFallback && kind === "fallback" ? icon("check") : ""}</span>
        <span class="picker-copy"><span class="picker-name">${escapeHtml(font.name)}${badge}</span><span class="picker-desc">${escapeHtml(font.desc || "")}</span></span>
        <span class="picker-tail">${tail}</span>
      </button>`;
    }).join("");
  }

  function renderFontPicker() {
    const picker = state.picker;
    if (!picker.open) {
      ui.fontPicker.hidden = true;
      ui.fontPicker.innerHTML = "";
      return;
    }
    const region = state.fonts[picker.region];
    const role = picker.role === "body" ? "body" : "title";
    const regionLabel = picker.region === "panel" ? "面板区域" : "弹窗区域";
    const roleLabel = role === "title" ? "标题" : "正文";
    const heading = picker.kind === "main" ? "选择主字体" : `添加${region.shared ? "" : roleLabel}备用字体`;
    ui.fontPicker.hidden = false;
    ui.fontPicker.innerHTML = `<div class="picker-panel" role="dialog" aria-modal="true" aria-label="${heading}">
      <div class="picker-head">
        <div><p class="picker-eyebrow">${regionLabel} · ${roleLabel}</p><h3>${heading} <small lang="en">Search fonts</small></h3></div>
        <button class="icon-btn tiny" type="button" data-picker-close aria-label="关闭字体选择">${icon("x")}</button>
      </div>
      <label class="search-field picker-search-field">
        <span class="sr-only">搜索字体 Search fonts</span>
        ${icon("search")}
        <input class="input" id="fontSearch" type="search" placeholder="搜索字体 Search fonts" autocomplete="off" value="${escapeAttr(picker.search)}">
      </label>
      <div class="picker-list" id="pickerList">${pickerListMarkup(picker.region, region, role, picker.kind, picker.search)}</div>
      <p class="picker-note">列表仅显示本机已安装字体；配置中已保存但已卸载的字体会保留并标注「不可用」，在回退时跳过。</p>
    </div>`;
    const input = byId("fontSearch");
    if (input) {
      input.addEventListener("input", () => {
        state.picker.search = input.value;
        const list = byId("pickerList");
        if (list) list.innerHTML = pickerListMarkup(state.picker.region, state.fonts[state.picker.region], role, state.picker.kind, input.value);
      });
    }
  }

  function updateFontPreview() {
    const node = byId("fontPreview");
    if (node) node.innerHTML = fontPreviewInner(state.region);
  }

  function parseTypeValue(field, raw) {
    const text = String(raw).trim();
    if (field === "size") {
      if (!/^\d+$/.test(text)) return null;
      const value = Number(text);
      return value >= FONT_SIZE_MIN && value <= FONT_SIZE_MAX ? value : null;
    }
    if (field === "spacing") {
      if (!/^-?(?:\d+|\d*\.\d+)$/.test(text)) return null;
      const value = Number(text);
      return Number.isFinite(value) && value >= FONT_SPACING_MIN && value <= FONT_SPACING_MAX ? value : null;
    }
    return null;
  }

  function commitTypeInput(input, final) {
    const regionId = input.dataset.region === "popup" ? "popup" : "panel";
    const role = input.dataset.role === "body" ? "body" : "title";
    const field = input.dataset.field;
    const region = state.fonts[regionId];
    const type = role === "title" ? region.titleType : region.bodyType;
    if (field === "weight") {
      const value = Number(input.value);
      if (!FONT_WEIGHT_VALUES.includes(value)) {
        renderFontPane();
        return;
      }
      type.weight = value;
      state.fontError = null;
      saveFontConfig();
      applyFontVars();
      if (final) renderFontPane();
      return;
    }
    const value = parseTypeValue(field, input.value);
    if (value === null) {
      if (!final) return;
      const fieldLabel = field === "size" ? "字号" : "字距";
      const message = field === "size" ? `需为 ${FONT_SIZE_MIN}–${FONT_SIZE_MAX} 的整数，已保留原值` : `需在 ${FONT_SPACING_MIN}–${FONT_SPACING_MAX} 之间，已保留原值`;
      state.fontError = { key: typeErrorKey(regionId, role, field), message };
      renderFontPane();
      showToast(`${fieldLabel}输入无效：${message}`);
      return;
    }
    type[field] = value;
    state.fontError = null;
    saveFontConfig();
    applyFontVars();
    if (final) {
      renderFontPane();
    } else {
      updateFontPreview();
    }
  }

  function setRegion(regionId) {
    if (regionId !== "panel" && regionId !== "popup") return;
    state.region = regionId;
    state.picker.open = false;
    state.fontError = null;
    renderAll();
  }

  function setShared(regionId, shared) {
    const region = state.fonts[regionId];
    if (!region || region.shared === shared) return;
    region.bodyMain = region.titleMain;
    region.bodyFallbacks = region.titleFallbacks.slice();
    region.shared = shared;
    state.fontError = null;
    saveFontConfig();
    renderAll();
    showToast(shared ? "已重新共用：保留标题字体并应用到正文" : "已关闭共用：标题与正文可分别配置");
  }

  function openPicker(regionId, role, kind) {
    state.picker = {
      open: true,
      region: regionId === "popup" ? "popup" : "panel",
      role: role === "body" ? "body" : "title",
      kind: kind === "fallback" ? "fallback" : "main",
      search: ""
    };
    renderAll();
    window.requestAnimationFrame(() => {
      const input = byId("fontSearch");
      if (input) input.focus();
    });
  }

  function closePicker() {
    if (!state.picker.open) return;
    state.picker.open = false;
    state.picker.search = "";
    renderAll();
  }

  function pickFont(id) {
    const picker = state.picker;
    if (!picker.open) return;
    const region = state.fonts[picker.region];
    const role = picker.role;
    const font = id === "" ? SYSTEM_FONT : FONTS.find((item) => item.id === id);
    if (!font) return;
    if (picker.kind === "main") {
      setRegionMain(region, role, font.id);
      if (region.shared) {
        region.titleFallbacks = region.titleFallbacks.filter((item) => item !== font.id);
        region.bodyFallbacks = region.titleFallbacks.slice();
      } else {
        const key = role === "title" ? "titleFallbacks" : "bodyFallbacks";
        region[key] = region[key].filter((item) => item !== font.id);
      }
      closePicker();
      saveFontConfig();
      renderAll();
      showToast(`已设置主字体：${font.name}`);
      return;
    }
    const currentMain = regionMainId(region, role);
    if (font.id === "" || font.id === currentMain || !font.installed) return;
    if (region.shared) {
      if (!region.titleFallbacks.includes(font.id)) region.titleFallbacks.push(font.id);
      region.bodyFallbacks = region.titleFallbacks.slice();
    } else {
      const key = role === "title" ? "titleFallbacks" : "bodyFallbacks";
      if (!region[key].includes(font.id)) region[key].push(font.id);
    }
    closePicker();
    saveFontConfig();
    renderAll();
    showToast(`已添加备用字体：${font.name}`);
  }

  function removeFallback(regionId, role, index) {
    const region = state.fonts[regionId];
    if (!region) return;
    const key = role === "title" ? "titleFallbacks" : "bodyFallbacks";
    const list = region[key];
    if (!list || index < 0 || index >= list.length) return;
    const removed = fontById(list[index]);
    list.splice(index, 1);
    mirrorSharedFallbacks(region);
    state.fontError = null;
    saveFontConfig();
    renderAll();
    showToast(`已移除备用字体：${removed.name}`);
  }

  function moveFallback(regionId, role, index, direction) {
    const region = state.fonts[regionId];
    if (!region) return;
    const key = role === "title" ? "titleFallbacks" : "bodyFallbacks";
    const list = region[key];
    const target = index + (direction === "up" ? -1 : 1);
    if (!list || target < 0 || target >= list.length) return;
    const [item] = list.splice(index, 1);
    list.splice(target, 0, item);
    mirrorSharedFallbacks(region);
    saveFontConfig();
    renderAll();
  }

  function reorderFallback(regionId, role, fromIndex, toIndex) {
    const region = state.fonts[regionId];
    if (!region) return;
    const key = role === "title" ? "titleFallbacks" : "bodyFallbacks";
    const list = region[key];
    if (!list || fromIndex === toIndex || fromIndex < 0 || fromIndex >= list.length || toIndex < 0 || toIndex >= list.length) return;
    const [item] = list.splice(fromIndex, 1);
    list.splice(toIndex, 0, item);
    mirrorSharedFallbacks(region);
    saveFontConfig();
    renderAll();
  }

  function toggleSimUnavailable() {
    state.simUnavailable = !state.simUnavailable;
    if (state.simUnavailable) {
      ["panel", "popup"].forEach((regionId) => {
        const region = state.fonts[regionId];
        if (region.titleMain === "") {
          region.titleMain = "noto-sans-sc";
          if (region.shared) region.bodyMain = "noto-sans-sc";
          else if (region.bodyMain === "") region.bodyMain = "noto-sans-sc";
        }
      });
      saveFontConfig();
    }
    state.fontError = null;
    renderAll();
    if (state.simUnavailable) {
      const region = state.fonts[state.region];
      const shared = region.shared;
      showToast(shared ? "已模拟共用主字体不可用：已回退备用字体或系统默认" : "已模拟标题主字体不可用：已回退备用字体或系统默认");
    } else {
      showToast("已恢复字体可用状态");
    }
  }

  function simulateCorruptConfig() {
    state.fonts = freshFontConfig();
    state.region = "panel";
    state.picker.open = false;
    state.fontError = null;
    state.simUnavailable = false;
    state.configAlert = true;
    try {
      window.localStorage.setItem(FONT_CONFIG_KEY, "{corrupt");
    } catch (error) {
      /* ignore */
    }
    renderAll();
    showToast("字体配置损坏：已回退默认并提示");
  }

  function renderProtoPanel() {
    all("[data-proto-theme]").forEach((button) => {
      const active = button.dataset.protoTheme === state.theme;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
    all("[data-proto-scene]").forEach((button) => {
      const active = button.dataset.protoScene === state.scene;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
    all("[data-proto-osd]").forEach((button) => {
      const active = button.dataset.protoOsd === state.osdKind;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
    ui.fallbackRow.hidden = state.theme !== "glass";
    ui.fallbackToggle.setAttribute("aria-checked", String(state.fallback));
    ui.simUnavailableToggle.setAttribute("aria-checked", String(state.simUnavailable));
    ui.simThemePathToggle.setAttribute("aria-checked", String(state.simThemePath));
  }

  function renderDesktop() {
    document.body.dataset.theme = state.theme;
    document.body.dataset.scene = state.scene;
    document.body.dataset.fallback = state.fallback ? "on" : "off";
    const chatDock = document.querySelector("[data-dock=\"chat\"]");
    const settingsDock = document.querySelector("[data-dock=\"settings\"]");
    if (chatDock) chatDock.classList.toggle("is-active", state.scene === "notify");
    if (settingsDock) settingsDock.classList.toggle("is-active", state.scene === "theme");
    ui.wifiData.classList.toggle("is-off", !state.wifi);
    ui.wifiData.setAttribute("aria-label", state.wifi ? "无线网络：已连接" : "无线网络：已关闭");
    ui.wifiQuick.setAttribute("aria-pressed", String(state.wifi));
    ui.wifiQuick.setAttribute("aria-label", state.wifi ? "关闭无线网络" : "开启无线网络");
    const dndQuick = document.querySelector('[data-quick="dnd"]');
    if (dndQuick) {
      dndQuick.setAttribute("aria-pressed", String(state.dnd));
      dndQuick.setAttribute("aria-label", state.dnd ? "关闭勿扰模式" : "开启勿扰模式");
    }
    const btQuick = document.querySelector('[data-quick="bluetooth"]');
    if (btQuick) {
      btQuick.setAttribute("aria-pressed", String(state.bluetooth));
      btQuick.setAttribute("aria-label", state.bluetooth ? "关闭蓝牙" : "开启蓝牙");
    }
    const mprisToggle = document.querySelector('[data-mpris="toggle"]');
    if (mprisToggle) {
      mprisToggle.setAttribute("aria-label", state.mprisPlaying ? "暂停" : "播放");
      const use = mprisToggle.querySelector("use");
      if (use) use.setAttribute("href", state.mprisPlaying ? ICONS.pause : ICONS.play);
    }
  }

  function renderAll() {
    applyAppearance();
    applyFontVars();
    renderDesktop();
    renderOsd();
    syncSliders();
    renderNotifyStack();
    renderNotifyList();
    renderPanels();
    renderThemePanel();
    renderFontPane();
    renderSettingsPane();
    renderAppsPane();
    renderProtoPanel();
    ui.configRestart.textContent = state.restarting ? "Restarting…" : "Restart";
    ui.configRestart.disabled = state.restarting;
  }

  function syncUrl() {
    try {
      const params = new URLSearchParams(window.location.search);
      params.set("theme", state.theme);
      params.set("scene", state.scene);
      if (state.scene === "theme" || state.scene === "font") params.set("cat", state.configCat);
      else params.delete("cat");
      window.history.replaceState(null, "", `${window.location.pathname}?${params.toString()}${window.location.hash}`);
    } catch (error) {
      /* file:// 下忽略地址同步 */
    }
  }

  function setTheme(id) {
    if (id === "default") {
      showToast("Built-in default 由内置主题文件提供；原型不切换，请选择四套内置主题");
      return;
    }
    if (!THEMES[id]) return;
    if (state.theme === id) {
      showToast(`当前已是「${THEMES[id].name}」`);
      return;
    }
    state.theme = id;
    if (id !== "glass") state.fallback = false;
    syncUrl();
    renderAll();
    showToast(`已切换主题：${THEMES[id].name}`);
  }

  function setScene(scene) {
    if (scene === "center") {
      openCenter();
      return;
    }
    if (scene === "theme" || scene === "font") {
      openConfig(scene);
      return;
    }
    if (scene !== "notify") return;
    state.scene = "notify";
    state.testPopupId = null;
    state.picker.open = false;
    state.picker.search = "";
    state.fontError = null;
    state.configError = null;
    syncUrl();
    renderAll();
  }

  function setConfigCat(cat) {
    openConfig(cat);
  }

  function scrollCenterToNewest() {
    window.requestAnimationFrame(() => {
      if (!ui.panelScroll) return;
      ui.panelScroll.scrollTop = state.config.newestFirst ? 0 : ui.panelScroll.scrollHeight;
    });
  }

  function openCenter() {
    state.scene = "center";
    state.testPopupId = null;
    state.search = "";
    state.centerFilter = null;
    state.collapsed = {};
    state.picker.open = false;
    state.picker.search = "";
    state.fontError = null;
    state.configError = null;
    state.restarting = false;
    window.clearTimeout(restartTimer);
    state.notifications.forEach((note) => {
      note.unread = false;
    });
    if (ui.notifySearch) ui.notifySearch.value = "";
    syncUrl();
    renderAll();
    scrollCenterToNewest();
  }

  function openConfig(cat) {
    if (!CONFIG_CATS.includes(cat)) cat = "basic";
    state.configCat = cat;
    state.testPopupId = null;
    state.scene = cat === "font" ? "font" : "theme";
    state.picker.open = false;
    state.picker.search = "";
    state.fontError = null;
    state.configError = null;
    if (cat === "apps") {
      state.appSelected = null;
      state.appRefreshing = false;
      refreshToken += 1;
      window.clearTimeout(refreshTimer);
    }
    syncUrl();
    renderAll();
  }

  function resetDemo() {
    window.clearTimeout(restartTimer);
    window.clearTimeout(refreshTimer);
    refreshToken += 1;
    state.theme = "glass";
    state.scene = "notify";
    state.fallback = false;
    state.dnd = false;
    state.wifi = true;
    state.volume = 65;
    state.brightness = 85;
    state.osdKind = "volume";
    state.osdLockOn = true;
    state.search = "";
    state.configCat = "basic";
    state.fonts = freshFontConfig();
    state.region = "panel";
    state.picker = { open: false, region: "panel", role: "titleMain", search: "" };
    state.configAlert = false;
    state.simUnavailable = false;
    state.fontError = null;
    state.dragFallback = null;
    state.config = { ...CONFIG_DEFAULTS };
    state.scheme = null;
    state.accent = null;
    state.simThemePath = false;
    state.bluetooth = true;
    state.muted = false;
    state.mprisPlaying = true;
    state.centerFilter = null;
    state.collapsed = {};
    state.appSelected = null;
    state.appRefreshing = false;
    state.appRules = {};
    state.restarting = false;
    state.configError = null;
    state.testPopupId = null;
    clearFontConfig();
    state.notifications = freshNotifications();
    ui.notifySearch.value = "";
    ui.accentHex.value = "";
    syncUrl();
    renderAll();
    showToast("演示已重置");
  }

  function handleSubmit(event) {
    const form = event.target instanceof Element ? event.target.closest("[data-reply-form]") : null;
    if (!form) return;
    event.preventDefault();
    const note = findNotification(form.dataset.replyForm);
    if (!note) return;
    const input = form.querySelector("input");
    const value = input ? input.value.trim() : "";
    if (!value) {
      if (input) {
        input.classList.add("is-invalid");
        input.focus();
        window.setTimeout(() => input.classList.remove("is-invalid"), 1200);
      }
      return;
    }
    note.replied = value;
    note.unread = false;
    renderAll();
    showToast(`已回复 ${note.lines[0].name}`);
  }

  function handleKeydown(event) {
    const target = event.target instanceof Element ? event.target : null;
    if (target && target.closest("#osd") && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      toggleOsdKind();
      return;
    }
    if (event.key === "Escape" && state.picker.open) {
      event.preventDefault();
      closePicker();
      return;
    }
    const editable = target ? target.closest("input, textarea, select, [contenteditable=\"true\"]") : null;
    if (target && event.key === "Enter" && (target.id === "accentHex" || target.matches("[data-config-number], [data-app-number]"))) {
      event.preventDefault();
      if (target.id === "accentHex") commitAccentHex();
      else target.blur();
      return;
    }
    if (event.key === "Escape" && target && target.id === "accentHex") {
      event.preventDefault();
      ui.accentHex.value = state.accent || "";
      target.blur();
      return;
    }
    if (event.key === "Escape") {
      if (state.scene === "theme" || state.scene === "font") {
        event.preventDefault();
        if (editable) target.blur();
        setScene("center");
        return;
      }
      if (state.scene === "center") {
        event.preventDefault();
        if (state.search.trim() !== "") {
          state.search = "";
          if (ui.notifySearch) ui.notifySearch.value = "";
          if (editable) target.blur();
          renderNotifyList();
          return;
        }
        if (editable) {
          target.blur();
          return;
        }
        setScene("notify");
        return;
      }
      if (editable) target.blur();
      return;
    }
    if (editable) return;
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const key = event.key.toLowerCase();
    if (key === "n") {
      if (state.scene === "center") setScene("notify");
      else openCenter();
    } else if (key === "t") {
      if (state.scene === "theme") setScene("notify");
      else openConfig("theme");
    } else if (key === "f") {
      if (state.scene === "font") setScene("notify");
      else openConfig("font");
    }
    else if (key === "v" || key === "o") toggleOsdKind();
  }

  function handleClick(event) {
    const target = event.target instanceof Element ? event.target : null;
    if (!target) return;

    if (target.closest("#osd")) {
      toggleOsdKind();
      return;
    }

    if (target.closest("#protoCollapse")) {
      const collapsed = ui.protoPanel.classList.toggle("is-collapsed");
      ui.protoCollapse.textContent = collapsed ? "+" : "−";
      ui.protoCollapse.setAttribute("aria-expanded", String(!collapsed));
      ui.protoCollapse.setAttribute("aria-label", collapsed ? "展开原型控制面板" : "收起原型控制面板");
      return;
    }

    const configCat = target.closest("[data-config-cat]");
    if (configCat) {
      setConfigCat(configCat.dataset.configCat);
      return;
    }

    if (target.closest("#dismissAlert")) {
      state.configAlert = false;
      renderAll();
      return;
    }

    if (target.closest("#configTest")) {
      testNotification();
      return;
    }

    if (target.closest("#configRestart")) {
      simulateRestart();
      return;
    }

    if (target.closest("#themeReload")) {
      renderAll();
      showToast("已重新加载主题文件（原型演示）");
      return;
    }

    if (target.closest("[data-reset-notify-width]")) {
      state.config.notifyWidth = 380;
      state.configError = null;
      renderAll();
      showToast("已恢复默认宽度：380px");
      return;
    }

    const configToggle = target.closest("[data-config-toggle]");
    if (configToggle) {
      toggleConfig(configToggle.dataset.configToggle);
      return;
    }

    const accentPreset = target.closest("[data-accent-preset]");
    if (accentPreset) {
      state.accent = normalizeHex(accentPreset.dataset.accentPreset);
      renderAll();
      const info = accentInfo();
      showToast(info.adjusted ? `已应用并自动调整对比度：${info.effective}` : `已应用强调色：${info.effective}`);
      return;
    }

    if (target.closest("#followTheme")) {
      if (!state.accent) return;
      state.accent = null;
      renderAll();
      showToast("已清除覆盖，恢复主题强调色");
      return;
    }

    if (target.closest("#saveAccentHex")) {
      commitAccentHex();
      return;
    }

    const appToggle = target.closest("[data-app-toggle]");
    if (appToggle) {
      toggleAppField(appToggle.dataset.appId, appToggle.dataset.appToggle);
      return;
    }

    if (target.closest("#appsRefresh")) {
      refreshApps();
      return;
    }

    const appOpen = target.closest("[data-app-open]");
    if (appOpen) {
      const item = findApp(appOpen.dataset.appOpen);
      if (!item) return;
      state.appSelected = item.id;
      state.configError = null;
      renderAll();
      ui.appsPane.scrollTop = 0;
      return;
    }

    if (target.closest("[data-apps-back]")) {
      state.appSelected = null;
      state.configError = null;
      renderAll();
      ui.appsPane.scrollTop = 0;
      return;
    }

    if (target.closest("#centerShowAll") || target.closest("[data-center-show-all]")) {
      state.centerFilter = null;
      renderNotifyList();
      ui.panelScroll.scrollTop = 0;
      return;
    }

    if (target.closest("#centerClear")) {
      if (state.notifications.length === 0) return;
      state.notifications = [];
      state.centerFilter = null;
      state.collapsed = {};
      state.search = "";
      ui.notifySearch.value = "";
      renderAll();
      showToast("已清空全部通知记录");
      return;
    }

    const filterButton = target.closest("[data-center-filter]");
    if (filterButton) {
      state.centerFilter = filterButton.dataset.centerFilter;
      state.search = "";
      ui.notifySearch.value = "";
      renderNotifyList();
      ui.panelScroll.scrollTop = 0;
      showToast(`只显示「${state.centerFilter}」的通知`);
      return;
    }

    const groupToggle = target.closest("[data-toggle-group]");
    if (groupToggle) {
      const appName = groupToggle.dataset.toggleGroup;
      const appItem = findApp(appName);
      const rule = appItem ? effectiveRule(appItem.id) : null;
      const count = state.notifications.filter((note) => note.app === appName && !isAppIgnored(note.app)).length;
      const over = state.config.autoCollapseOver;
      const explicit = Object.prototype.hasOwnProperty.call(state.collapsed, appName) ? Boolean(state.collapsed[appName]) : null;
      const baseCollapsed = explicit !== null ? explicit : Boolean(rule && (rule.alwaysCollapsed || (over > 0 && count >= over)));
      const forcedExpanded = state.search.trim() !== "" || Boolean(state.centerFilter);
      state.collapsed[appName] = !(forcedExpanded ? false : baseCollapsed);
      renderNotifyList();
      return;
    }

    const appSettingsButton = target.closest("[data-open-app-settings]");
    if (appSettingsButton) {
      openAppSettings(appSettingsButton.dataset.openAppSettings);
      return;
    }

    if (target.closest("#simUnavailableToggle")) {
      toggleSimUnavailable();
      return;
    }

    if (target.closest("#simCorrupt")) {
      simulateCorruptConfig();
      setConfigCat("font");
      return;
    }

    if (target.closest("#simThemePathToggle")) {
      state.simThemePath = !state.simThemePath;
      renderAll();
      showToast(state.simThemePath ? "已模拟：主题文件不在搜索路径" : "已恢复：主题文件位于搜索路径");
      return;
    }

    const regionOption = target.closest("[data-region-option]");
    if (regionOption) {
      setRegion(regionOption.dataset.regionOption);
      return;
    }

    const sharedToggle = target.closest("[data-toggle-shared]");
    if (sharedToggle) {
      const regionId = sharedToggle.dataset.toggleShared;
      setShared(regionId, !state.fonts[regionId].shared);
      return;
    }

    const pickerOpenButton = target.closest("[data-open-picker]");
    if (pickerOpenButton) {
      openPicker(pickerOpenButton.dataset.region, pickerOpenButton.dataset.role, pickerOpenButton.dataset.kind);
      return;
    }

    if (target.closest("[data-picker-close]") || target === ui.fontPicker) {
      closePicker();
      return;
    }

    const pickOption = target.closest("[data-pick-font]");
    if (pickOption) {
      if (pickOption.disabled) return;
      pickFont(pickOption.dataset.pickFont);
      return;
    }

    const fallbackRemove = target.closest("[data-fallback-remove]");
    if (fallbackRemove) {
      removeFallback(fallbackRemove.dataset.region, fallbackRemove.dataset.role, Number(fallbackRemove.dataset.index));
      return;
    }

    const fallbackMove = target.closest("[data-fallback-move]");
    if (fallbackMove) {
      if (fallbackMove.disabled) return;
      moveFallback(fallbackMove.dataset.region, fallbackMove.dataset.role, Number(fallbackMove.dataset.index), fallbackMove.dataset.fallbackMove);
      return;
    }

    const protoTheme = target.closest("[data-proto-theme]");
    if (protoTheme) {
      setTheme(protoTheme.dataset.protoTheme);
      return;
    }

    const themeOption = target.closest("[data-set-theme]");
    if (themeOption) {
      setTheme(themeOption.dataset.setTheme);
      return;
    }

    const protoScene = target.closest("[data-proto-scene]");
    if (protoScene) {
      setScene(protoScene.dataset.protoScene);
      return;
    }

    const protoOsd = target.closest("[data-proto-osd]");
    if (protoOsd) {
      setOsdKind(protoOsd.dataset.protoOsd);
      return;
    }

    if (target.closest("#fallbackToggle")) {
      if (state.theme !== "glass") return;
      state.fallback = !state.fallback;
      renderAll();
      showToast(state.fallback ? "已切换为无模糊回退 · 实色 #F7F9FC" : "已恢复玻璃质感");
      return;
    }

    if (target.closest(".proto-reset")) {
      resetDemo();
      return;
    }

    if (target.closest("#themeBack")) {
      setScene("center");
      return;
    }

    if (target.closest("#centerClose")) {
      setScene("notify");
      return;
    }

    if (target.closest("[data-open-center]")) {
      setScene("center");
      return;
    }

    if (target.closest("[data-clear-stack]")) {
      if (state.notifications.length === 0) return;
      state.notifications = [];
      state.centerFilter = null;
      state.collapsed = {};
      state.search = "";
      ui.notifySearch.value = "";
      renderAll();
      showToast("已清空全部通知");
      return;
    }

    if (target.closest("[data-open-config]")) {
      openConfig("basic");
      return;
    }

    if (target.closest("[data-open-theme]")) {
      openConfig("theme");
      return;
    }

    if (target.closest("[data-open-osd]")) {
      showVolumeOsd();
      return;
    }

    const dismissButton = target.closest("[data-dismiss]");
    if (dismissButton) {
      const note = findNotification(dismissButton.dataset.dismiss);
      if (!note) return;
      const card = dismissButton.closest(".notify-card");
      if (card) card.classList.add("is-leaving");
      window.setTimeout(() => {
        note.dismissed = true;
        if (state.testPopupId === note.id) state.testPopupId = null;
        renderAll();
      }, 190);
      return;
    }

    const entry = target.closest("[data-notify]");
    if (entry) {
      const note = findNotification(entry.dataset.notify);
      if (!note) return;
      const wasUnread = note.unread;
      note.unread = false;
      renderAll();
      showToast(wasUnread ? `已读：${note.title}` : `再次查看：${note.title}`);
      return;
    }

    const actionButton = target.closest("[data-notify-action]");
    if (actionButton) {
      const note = findNotification(actionButton.dataset.id);
      if (!note) return;
      const action = actionButton.dataset.notifyAction;
      if (action === "later") {
        note.dismissed = true;
        renderAll();
        showToast(note.kind === "progress" ? "已稍后提醒更新" : "已稍后提醒");
      } else if (action === "details") {
        setScene("center");
        showToast("已打开通知中心");
      } else if (action === "accept") {
        note.accepted = true;
        note.unread = false;
        renderAll();
        showToast(`已接受「${note.title}」邀请`);
      }
      return;
    }

    const chatAction = target.closest("[data-action]");
    if (chatAction) {
      const note = findNotification(chatAction.dataset.id);
      if (!note) return;
      if (chatAction.dataset.action === "chat-read") {
        note.unread = false;
        renderAll();
        showToast("聊天通知已标为已读");
      } else if (chatAction.dataset.action === "chat-open") {
        showToast("聊天应用不在本原型范围内");
      }
      return;
    }

    if (target.closest("#dndToggle")) {
      state.dnd = !state.dnd;
      renderAll();
      showToast(state.dnd ? "勿扰模式已开启，通知已静音" : "勿扰模式已关闭");
      return;
    }

    if (target.closest("[data-mute-volume]")) {
      state.muted = !state.muted;
      syncSliders();
      renderOsd();
      showToast(state.muted ? "已静音" : `已取消静音 · 音量 ${state.volume}%`);
      return;
    }

    const mpris = target.closest("[data-mpris]");
    if (mpris) {
      const action = mpris.dataset.mpris;
      if (action === "toggle") {
        state.mprisPlaying = !state.mprisPlaying;
        renderDesktop();
        showToast(state.mprisPlaying ? "继续播放：Midnight City" : "已暂停：Midnight City");
      } else {
        showToast(action === "prev" ? "上一首（原型演示）" : "下一首（原型演示）");
      }
      return;
    }

    const scheme = target.closest("[data-scheme]");
    if (scheme) {
      const option = scheme.dataset.scheme;
      if (option !== "light" && option !== "dark") return;
      state.scheme = option;
      renderAll();
      showToast(`已选择${option === "light" ? "亮色" : "暗色"}配色方案；主题固定色优先`);
      return;
    }

    const quick = target.closest("[data-quick]");
    if (quick) {
      const kind = quick.dataset.quick;
      if (kind === "wifi") {
        state.wifi = !state.wifi;
        renderDesktop();
        showToast(state.wifi ? "无线网络已开启" : "无线网络已关闭");
      } else if (kind === "bluetooth") {
        state.bluetooth = !state.bluetooth;
        renderDesktop();
        showToast(state.bluetooth ? "蓝牙已开启" : "蓝牙已关闭");
      } else if (kind === "dnd") {
        state.dnd = !state.dnd;
        renderAll();
        showToast(state.dnd ? "勿扰模式已开启，通知已静音" : "勿扰模式已关闭");
      } else if (kind === "theme") {
        openConfig("theme");
      } else if (kind === "lock") {
        showToast("已锁定屏幕（原型不执行实际操作）");
      } else if (kind === "reboot") {
        simulateRestart();
      } else if (kind === "power") {
        showToast("电源菜单（原型不执行实际操作）");
      }
      return;
    }

    const dock = target.closest("[data-dock]");
    if (dock) {
      const app = dock.dataset.dock;
      if (app === "chat") {
        setScene("notify");
      } else if (app !== "settings") {
        showToast(`「${APP_NAMES[app] || app}」应用不在本原型范围内`);
      }
      return;
    }
  }

  function handleInput(event) {
    const target = event.target instanceof Element ? event.target : null;
    if (!target) return;
    const input = target.closest("[data-type-input]");
    if (!input || input.dataset.field === "weight") return;
    commitTypeInput(input, false);
  }

  function handleChange(event) {
    const target = event.target instanceof Element ? event.target : null;
    if (!target) return;
    const configNumber = target.closest("[data-config-number]");
    if (configNumber) {
      commitConfigNumber(configNumber);
      return;
    }
    const configSelect = target.closest("[data-config-select]");
    if (configSelect) {
      selectConfig(configSelect.dataset.configSelect, configSelect.value);
      return;
    }
    const appNumber = target.closest("[data-app-number]");
    if (appNumber) {
      commitAppNumber(appNumber);
      return;
    }
    const input = target.closest("[data-type-input]");
    if (!input) return;
    commitTypeInput(input, true);
  }

  function clearDragClasses() {
    all(".is-dragging, .is-drop-target").forEach((node) => node.classList.remove("is-dragging", "is-drop-target"));
  }

  function handleDragStart(event) {
    const item = event.target instanceof Element ? event.target.closest("[data-fallback-item]") : null;
    if (!item) return;
    state.dragFallback = {
      regionId: item.dataset.region,
      role: item.dataset.role,
      index: Number(item.dataset.index)
    };
    item.classList.add("is-dragging");
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", String(state.dragFallback.index));
    }
  }

  function handleDragOver(event) {
    const item = event.target instanceof Element ? event.target.closest("[data-fallback-item]") : null;
    if (!item || !state.dragFallback) return;
    if (item.dataset.region !== state.dragFallback.regionId || item.dataset.role !== state.dragFallback.role) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    all(".is-drop-target").forEach((node) => {
      if (node !== item) node.classList.remove("is-drop-target");
    });
    item.classList.add("is-drop-target");
  }

  function handleDrop(event) {
    const item = event.target instanceof Element ? event.target.closest("[data-fallback-item]") : null;
    if (!item || !state.dragFallback) return;
    event.preventDefault();
    const drag = state.dragFallback;
    state.dragFallback = null;
    clearDragClasses();
    if (drag.regionId !== item.dataset.region || drag.role !== item.dataset.role) return;
    reorderFallback(drag.regionId, drag.role, drag.index, Number(item.dataset.index));
  }

  function handleDragEnd() {
    clearDragClasses();
    state.dragFallback = null;
  }

  function bindEvents() {
    ui.volumeSlider.addEventListener("input", () => {
      state.volume = Number(ui.volumeSlider.value);
      ui.volumeValue.textContent = `${state.volume}%`;
      setSliderFill(ui.volumeSlider, state.volume);
      if (state.muted) {
        state.muted = false;
        syncSliders();
      }
      state.osdKind = "volume";
      renderOsd();
    });
    ui.brightnessSlider.addEventListener("input", () => {
      state.brightness = Number(ui.brightnessSlider.value);
      ui.brightnessValue.textContent = `${state.brightness}%`;
      setSliderFill(ui.brightnessSlider, state.brightness);
      state.osdKind = "brightness";
      renderOsd();
    });
    ui.notifySearch.addEventListener("input", () => {
      state.search = ui.notifySearch.value;
      if (state.centerFilter) state.centerFilter = null;
      renderNotifyList();
    });
    document.addEventListener("submit", handleSubmit);
    document.addEventListener("keydown", handleKeydown);
    document.addEventListener("click", handleClick);
    document.addEventListener("input", handleInput);
    document.addEventListener("change", handleChange);
    document.addEventListener("dragstart", handleDragStart);
    document.addEventListener("dragover", handleDragOver);
    document.addEventListener("drop", handleDrop);
    document.addEventListener("dragend", handleDragEnd);
  }

  function init() {
    const params = new URLSearchParams(window.location.search);
    const theme = params.get("theme");
    const scene = params.get("scene");
    if (theme && THEMES[theme]) state.theme = theme;
    if (scene === "notify" || scene === "center" || scene === "theme" || scene === "font") {
      if (scene === "center") {
        state.scene = "center";
        state.notifications.forEach((note) => {
          note.unread = false;
        });
      } else if (scene === "theme" || scene === "font") {
        const cat = params.get("cat");
        state.configCat = cat && CONFIG_CATS.includes(cat) ? cat : scene;
        state.scene = state.configCat === "font" ? "font" : "theme";
      } else {
        state.scene = scene;
      }
    }
    const loaded = loadFontConfig();
    state.fonts = loaded.config;
    state.configAlert = loaded.corrupt;
    bindEvents();
    renderAll();
    syncUrl();
    if (loaded.corrupt) showToast("字体配置损坏：已回退默认并提示");
  }

  init();
})();
