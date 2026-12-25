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
    moon: "icons.svg#ic-tabler-moon-outline"
  };

  const APP_NAMES = {
    mail: "邮件",
    chat: "聊天",
    calendar: "日历",
    folder: "文件",
    settings: "主题设置"
  };

  const THEMES = {
    soft: {
      name: "柔和立体", file: "themes/soft-neumorphic.json", scheme: "light", accentName: "靛蓝", accent: "#3E5BD8",
      specs: [
        ["卡片圆角", "18px"], ["控件高度", "44px"], ["标题字体", "SF Pro Rounded · 700"], ["表面材质", "同色双阴影"],
        ["通知宽度", "372px"], ["OSD 读数", "24px"], ["分段条", "16 段 · 6×14px"], ["留白倍率", "1.0×"]
      ]
    },
    glass: {
      name: "玻璃质感", file: "themes/glass-light.json", scheme: "light", accentName: "暖橙", accent: "#CC4520",
      specs: [
        ["卡片圆角", "18px"], ["控件高度", "44px"], ["标题字体", "PingFang SC · 600"], ["表面材质", "毛玻璃 · blur 20px"],
        ["通知宽度", "380px"], ["OSD 读数", "24px"], ["分段条", "16 段 · 6×14px"], ["留白倍率", "1.0×"]
      ]
    },
    luxury: {
      name: "深色高级", file: "themes/luxury-dark.json", scheme: "dark", accentName: "香槟金", accent: "#C9A86A",
      specs: [
        ["卡片圆角", "12px"], ["控件高度", "44px"], ["标题字体", "Songti SC · 500"], ["表面材质", "表面分层 · 无阴影"],
        ["通知宽度", "380px"], ["OSD 读数", "24px"], ["分段条", "16 段 · 6×14px"], ["留白倍率", "1.25×"]
      ]
    },
    matte: {
      name: "智控哑光夜", file: "themes/matte-night.json", scheme: "dark", accentName: "暖琥珀", accent: "#F0A35E",
      specs: [
        ["卡片圆角", "20px"], ["控件高度", "64px"], ["标题字体", "PingFang SC · 600"], ["表面材质", "哑光 · 无模糊"],
        ["通知宽度", "380px"], ["OSD 读数", "40px"], ["分段条", "16 段 · 9×22px"], ["留白倍率", "1.0×"]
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
    fallback: false,
    dnd: false,
    wifi: true,
    volume: 65,
    brightness: 85,
    osdKind: "volume",
    search: "",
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
    toast: byId("toast")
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
    ui.themePanel.hidden = state.scene !== "theme";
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
    renderDesktop();
    renderOsd();
    syncSliders();
    renderNotifyStack();
    renderNotifyList();
    renderPanels();
    renderThemePanel();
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
    if (scene !== "notify" && scene !== "center" && scene !== "theme") return;
    state.scene = scene;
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
    else if (key === "t") setScene(state.scene === "theme" ? "notify" : "theme");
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
  }

  function init() {
    const params = new URLSearchParams(window.location.search);
    const theme = params.get("theme");
    const scene = params.get("scene");
    if (theme && THEMES[theme]) state.theme = theme;
    if (scene === "notify" || scene === "center" || scene === "theme") state.scene = scene;
    bindEvents();
    renderAll();
    syncUrl();
  }

  init();
})();
