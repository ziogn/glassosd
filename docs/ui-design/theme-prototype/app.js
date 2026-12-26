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
    chevron: "icons.svg#ic-tabler-chevron-down-outline"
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
    search: "",
    fonts: freshFontConfig(),
    region: "panel",
    picker: { open: false, region: "panel", role: "titleMain", search: "" },
    configAlert: false,
    simUnavailable: false,
    fontError: null,
    dragFallback: null,
    notifications: freshNotifications()
  };

  const byId = (id) => document.getElementById(id);
  const all = (selector) => Array.from(document.querySelectorAll(selector));

  const ui = {
    osd: byId("osd"), osdLabel: byId("osdLabel"), osdValue: byId("osdValue"),
    osdSegments: byId("osdSegments"), osdIconUse: byId("osdIconUse"),
    notifyStack: byId("notifyStack"), notifyList: byId("notifyList"),
    notifyBadge: byId("notifyBadge"), notifySearch: byId("notifySearch"),
    markAllRead: byId("markAllRead"), centerPanel: byId("centerPanel"),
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
    simCorrupt: byId("simCorrupt")
  };

  let toastTimer = 0;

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
  }

  function popOsd() {
    ui.osd.classList.remove("is-popping");
    void ui.osd.offsetWidth;
    ui.osd.classList.add("is-popping");
  }

  function renderOsd() {
    const isVolume = state.osdKind === "volume";
    const value = isVolume ? state.volume : state.brightness;
    ui.osdLabel.textContent = isVolume ? "音量" : "亮度";
    ui.osdValue.textContent = String(value);
    ui.osdIconUse.setAttribute("href", isVolume ? ICONS.volume : ICONS.sun);
    const on = Math.round((value / 100) * SEG_COUNT);
    let segments = "";
    for (let i = 0; i < SEG_COUNT; i += 1) {
      segments += `<i class="seg${i < on ? " is-on" : ""}"></i>`;
    }
    ui.osdSegments.innerHTML = segments;
    ui.osd.setAttribute("aria-label", `${isVolume ? "音量" : "亮度"} ${value}%，点击切换为${isVolume ? "亮度" : "音量"}`);
  }

  function toggleOsdKind() {
    state.osdKind = state.osdKind === "volume" ? "brightness" : "volume";
    renderOsd();
    popOsd();
    const value = state.osdKind === "volume" ? state.volume : state.brightness;
    showToast(`OSD 已切换为${state.osdKind === "volume" ? "音量" : "亮度"} · ${value}%`);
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
    if (state.scene !== "notify") {
      ui.notifyStack.hidden = true;
      return;
    }
    ui.notifyStack.hidden = false;
    if (state.dnd) {
      ui.notifyStack.innerHTML = `<div class="empty-state">
        <span class="empty-icon">${icon("moon")}</span>
        <p class="empty-title">勿扰模式已开启</p>
        <p class="empty-text">通知已静音，可在通知中心查看全部消息。</p>
        <button class="btn secondary" type="button" data-open-center>查看通知中心</button>
      </div>`;
      return;
    }
    const cards = state.notifications.filter((note) => note.stack && !note.dismissed && (note.kind === "chat" || note.kind === "progress" || note.kind === "calendar"));
    if (cards.length === 0) {
      ui.notifyStack.innerHTML = `<div class="empty-state">
        <span class="empty-icon">${icon("bell")}</span>
        <p class="empty-title">暂时没有新通知</p>
        <p class="empty-text">新的消息会出现在这里。</p>
        <button class="btn secondary" type="button" data-open-center>打开通知中心</button>
      </div>`;
      return;
    }
    ui.notifyStack.innerHTML = cards.map((note) => stackCard(note)).join("");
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
    return `<button class="entry row-btn${note.unread ? "" : " is-read"}" type="button" data-notify="${note.id}">
      ${lead}
      <span class="entry-copy">
        <span class="entry-title-row">
          <span class="entry-name">${escapeHtml(note.title)}</span>
          <span class="entry-dot" aria-hidden="true"></span>${badge}
        </span>
        <span class="entry-text">${escapeHtml(note.summary || note.text || "")}</span>
      </span>
      <span class="entry-time">${escapeHtml(note.time)}</span>
    </button>`;
  }

  function renderNotifyList() {
    const query = state.search.trim().toLowerCase();
    const filtered = state.notifications.filter((note) => notificationMatches(note, query));
    const groups = [
      { id: "today", label: "今天" },
      { id: "earlier", label: "更早" }
    ];
    let html = "";
    if (filtered.length === 0) {
      html = `<div class="empty-state center-empty">
        <span class="empty-icon">${icon("search")}</span>
        <p class="empty-title">没有找到通知</p>
        <p class="empty-text">换一个关键词试试。</p>
      </div>`;
    } else {
      groups.forEach((group) => {
        const items = filtered.filter((note) => note.group === group.id);
        if (items.length === 0) return;
        const unread = items.some((note) => note.unread);
        html += `<div class="list-label">${group.label}<span class="list-count">${items.length}</span><span class="list-spacer"></span>${unread ? `<button class="text-btn" type="button" data-mark-group="${group.id}">标为已读</button>` : ""}</div>`;
        html += items.map((note) => entryMarkup(note)).join("");
      });
    }
    ui.notifyList.innerHTML = html;
    ui.markAllRead.disabled = unreadCount() === 0;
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
    ui.themeOptions.innerHTML = Object.entries(THEMES).map(([id, item]) => `<button class="theme-option" type="button" role="radio" aria-checked="${id === state.theme}" data-set-theme="${id}">
      <span class="theme-radio" aria-hidden="true"></span>
      <span class="theme-copy"><span class="theme-name">${item.name}</span><span class="theme-file">${item.file}</span></span>
      <span class="theme-swatch ${id}" aria-hidden="true"></span>
    </button>`).join("");
    ui.schemeOptions.innerHTML = ["light", "dark"].map((option) => `<button class="segmented-btn" type="button" role="radio" aria-checked="${theme.scheme === option}" data-scheme="${option}">${option === "light" ? "亮色" : "暗色"}</button>`).join("");
    ui.schemeNote.textContent = `当前主题固定为${theme.scheme === "light" ? "亮色" : "暗色"}；切换到${theme.scheme === "light" ? "暗色" : "亮色"}主题时，配色方案会自动跟随。`;
    ui.accentRow.innerHTML = `<span class="accent-dot" aria-hidden="true"></span><span class="accent-name">${theme.accentName}</span><span class="accent-value">${theme.accent}</span><span class="pill">来自主题</span>`;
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

  function renderFontPane() {
    const regionId = state.region;
    const region = state.fonts[regionId];
    const panelTitle = ui.themePanel.querySelector(".panel-title");
    if (panelTitle) panelTitle.textContent = state.configCat === "font" ? "字体配置" : "主题配置";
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
    ui.fallbackRow.hidden = state.theme !== "glass";
    ui.fallbackToggle.setAttribute("aria-checked", String(state.fallback));
    ui.simUnavailableToggle.setAttribute("aria-checked", String(state.simUnavailable));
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
  }

  function renderAll() {
    applyFontVars();
    renderDesktop();
    renderOsd();
    syncSliders();
    renderNotifyStack();
    renderNotifyList();
    renderPanels();
    renderThemePanel();
    renderFontPane();
    renderProtoPanel();
  }

  function syncUrl() {
    try {
      const params = new URLSearchParams(window.location.search);
      params.set("theme", state.theme);
      params.set("scene", state.scene);
      window.history.replaceState(null, "", `${window.location.pathname}?${params.toString()}${window.location.hash}`);
    } catch (error) {
      /* file:// 下忽略地址同步 */
    }
  }

  function setTheme(id) {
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
    if (scene !== "notify" && scene !== "center" && scene !== "theme" && scene !== "font") return;
    state.scene = scene;
    if (scene === "theme" || scene === "font") state.configCat = scene;
    state.picker.open = false;
    state.picker.search = "";
    state.fontError = null;
    syncUrl();
    renderAll();
  }

  function setConfigCat(cat) {
    if (cat !== "theme" && cat !== "font") return;
    state.configCat = cat;
    state.scene = cat;
    state.picker.open = false;
    state.picker.search = "";
    state.fontError = null;
    syncUrl();
    renderAll();
  }

  function resetDemo() {
    state.theme = "glass";
    state.scene = "notify";
    state.fallback = false;
    state.dnd = false;
    state.wifi = true;
    state.volume = 65;
    state.brightness = 85;
    state.osdKind = "volume";
    state.search = "";
    state.configCat = "theme";
    state.fonts = freshFontConfig();
    state.region = "panel";
    state.picker = { open: false, region: "panel", role: "titleMain", search: "" };
    state.configAlert = false;
    state.simUnavailable = false;
    state.fontError = null;
    state.dragFallback = null;
    clearFontConfig();
    state.notifications = freshNotifications();
    ui.notifySearch.value = "";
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
    if (editable) {
      if (event.key === "Escape") target.blur();
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "Escape") {
      if (state.scene !== "notify") setScene("notify");
      return;
    }
    const key = event.key.toLowerCase();
    if (key === "n") setScene(state.scene === "center" ? "notify" : "center");
    else if (key === "t") setScene(state.scene === "theme" || state.scene === "font" ? "notify" : "theme");
    else if (key === "f") setScene(state.scene === "font" ? "notify" : "font");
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

    if (target.closest("#simUnavailableToggle")) {
      toggleSimUnavailable();
      return;
    }

    if (target.closest("#simCorrupt")) {
      simulateCorruptConfig();
      setConfigCat("font");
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

    if (target.closest("#centerClose") || target.closest("#themeClose")) {
      setScene("notify");
      return;
    }

    if (target.closest("[data-open-center]")) {
      setScene("center");
      return;
    }

    if (target.closest("[data-open-theme]")) {
      setScene("theme");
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

    if (target.closest("#markAllRead")) {
      if (unreadCount() === 0) return;
      state.notifications.forEach((note) => {
        note.unread = false;
      });
      renderAll();
      showToast("全部通知已标为已读");
      return;
    }

    const groupButton = target.closest("[data-mark-group]");
    if (groupButton) {
      const group = groupButton.dataset.markGroup;
      state.notifications.forEach((note) => {
        if (note.group === group) note.unread = false;
      });
      renderAll();
      showToast("已标为已读");
      return;
    }

    if (target.closest("#dndToggle")) {
      state.dnd = !state.dnd;
      renderAll();
      showToast(state.dnd ? "勿扰模式已开启，通知已静音" : "勿扰模式已关闭");
      return;
    }

    const scheme = target.closest("[data-scheme]");
    if (scheme) {
      const theme = THEMES[state.theme];
      showToast(`「${theme.name}」由主题文件固定为${theme.scheme === "light" ? "亮色" : "暗色"}，切换主题时自动跟随`);
      return;
    }

    const quick = target.closest("[data-quick]");
    if (quick) {
      const kind = quick.dataset.quick;
      if (kind === "wifi") {
        state.wifi = !state.wifi;
        renderDesktop();
        showToast(state.wifi ? "无线网络已开启" : "无线网络已关闭");
      } else if (kind === "theme") {
        setScene("theme");
      } else if (kind === "lock") {
        showToast("已锁定屏幕（原型不执行实际操作）");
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
      state.scene = scene;
      if (scene === "theme" || scene === "font") state.configCat = scene;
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
