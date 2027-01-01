# notiHub 界面原型遵循审查报告（R2）

- 审查分支：`feat/prototype-compliance-review-r2`（基于干净 `main`，基线 `398268c`）
- 审查对象：`docs/ui-design/theme-prototype/` 原型与 `crates/notihub-ui`、`crates/notihub-core` 当前实现
- 审查方式：静态源码对照；未启动 GUI；只新增本报告，未改动 `crates/`、`themes/`、`docs/`

## 1. 摘要

- 共审查 22 项：遵循 5 项、部分遵循 16 项、未实现 1 项、原型未覆盖 0 项。未发现 P0（无阻断基本使用或数据风险的偏差）。
- P1 共 6 项（归为 5 条偏离）：字体选择器/备用字体列表/不可用状态未实现（#11）、字体渲染忽略备用回退与字距（#12）、弹窗四类卡片缺专用布局（#19）、OSD 缺 16 分段条与锁键状态（#20）、应用管理缺分组/刷新/详情 7 项（#21、#22）。
- P2 共 11 项（归为 10 条偏离）：配置 7/8 类与独立字体页口径冲突（#7、#10）、主题显示名（#2）、主题告警不区分缺失/损坏/路径外（#3）、强调色 Follow theme 与对比度反馈（#4）、组件样式只读口径（#6）、配置头 eyebrow/themePill（#8）、字段内联校验与依赖禁用（#9）、通知中心标题区（#14）、音量/亮度滑块（#16）、弹窗堆空态与可点“更多”（#18）。
- 两个易误判点：`themes/` 的 10 个 JSON 是 4 套新主题（`themes/soft-neumorphic.json`、`themes/glass-light.json`、`themes/luxury-dark.json`、`themes/matte-night.json`，`docs/ui-design/theme-prototype/app.js:168-197`）加 6 套旧主题兼容（`crates/notihub-core/src/theme.rs:46-57`），不计偏离；原型中的“模拟主字体不可用/配置损坏/主题路径外”按钮是演示开关，开关本身不计缺失，但真实字体缺失、配置损坏与主题路径外的状态反馈缺失已记入 #3、#11。
- 字体配置并非被删除，而是并入主题分类末尾（`crates/notihub-ui/src/views/config.rs:155-174`）；但其独立入口、选择器与回退链仍未按原型实现。

## 2. 审查范围与方法

- 原型基准：`docs/ui-design/theme-prototype/` 下的 `index.html`、`desktop.html`、`app.js`、`app.css`、`tokens.css`（含 `page-settings.json` 对应配置项）。
- 实现范围：`crates/notihub-ui/src/views/{popup,centre,config,osd}.rs`、`style.rs`、`widgets/common.rs`、`model.rs`、`backend.rs`、`i18n.rs`、`app.rs`，`crates/notihub-core/src/{theme,font,history}.rs` 与 `themes/*.json`。
- 判定口径：遵循＝原型主要行为和结构均可对应；部分遵循＝能力存在但布局、字段或交互不完整；未实现＝原型要求的独立能力在实现中不存在；原型未覆盖＝原型未定义、无法据原型判断。
- 优先级：P0＝阻断使用或数据安全；P1＝核心功能/明显交互缺失，建议本轮整改；P2＝一致性与体验打磨、规范对齐。
- 证据均取自当前工作树基线；下表及偏离项中的行号均为相对仓库根路径的行号。

## 3. 逐项对照表

| # | 审查项 | 判定 | 原型证据 | 实现证据 | 级别 |
|---|---|---|---|---|---|
| 1 | 四套内置主题与令牌加载 | 遵循 | `docs/ui-design/theme-prototype/desktop.html:207`、`docs/ui-design/theme-prototype/index.html:39-194`、`docs/ui-design/theme-prototype/app.js:168-197` | `crates/notihub-core/src/theme.rs:46-57`、`crates/notihub-ui/src/style.rs:322-343`、`themes/soft-neumorphic.json:3-4`、`themes/glass-light.json:3-4`、`themes/luxury-dark.json:3-4`、`themes/matte-night.json:3-4` | — |
| 2 | 主题选择器（中文显示名与文件路径） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:167,207`、`docs/ui-design/theme-prototype/app.js:168-197,810-822` | `crates/notihub-ui/src/views/config.rs:426-470`、`crates/notihub-ui/src/style.rs:140-158` | P2 |
| 3 | 主题缺失/损坏/路径外告警 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:170-173`、`docs/ui-design/theme-prototype/app.js:837-838` | `crates/notihub-ui/src/style.rs:332-342`、`crates/notihub-ui/src/views/config.rs:459-469`、`crates/notihub-core/src/theme.rs:366-383,595-648` | P2 |
| 4 | 强调色 presets、Follow theme、有效色与自动对比度 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:176-189`、`docs/ui-design/theme-prototype/app.js:416-440,828-836` | `crates/notihub-ui/src/views/config.rs:472-524`、`crates/notihub-ui/src/style.rs:28-30,352-363` | P2 |
| 5 | 配色方案 dark/light | 遵循 | `docs/ui-design/theme-prototype/desktop.html:153-160` | `crates/notihub-ui/src/views/config.rs:108-114` | — |
| 6 | 组件样式 6 字段与只读/可写口径 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:190-199` | `crates/notihub-ui/src/views/config.rs:530-601`、`crates/notihub-core/src/theme.rs:1300-1325` | P2 |
| 7 | 配置分类导航（8 类、主题改名、字体独立） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:133-141`、`docs/ui-design/theme-prototype/app.js:236`、`docs/prd/PRD-字体配置.md:49,77` | `crates/notihub-ui/src/views/config.rs:3-7,128-136,155-174` | P2 |
| 8 | 配置头（eyebrow、themePill、Test/Restart/Back） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:115-131` | `crates/notihub-ui/src/views/config.rs:185-208` | P2 |
| 9 | 配置字段本地化、内联校验与依赖禁用 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:962-995,1003-1115,1127-1155`、`docs/prd/PRD-glassosd.md:363` | `crates/notihub-ui/src/views/config.rs:150-154,275-312`、`crates/notihub-ui/src/style.rs:629-714` | P2 |
| 10 | 独立字体配置页（区域切换、共用、配置面板 Tab、预览） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:200-214`、`docs/ui-design/theme-prototype/app.js:1389-1516` | `crates/notihub-ui/src/views/config.rs:170-173,603-773` | P2 |
| 11 | 字体选择器、备用字体列表与不可用状态 | 未实现 | `docs/ui-design/theme-prototype/app.js:878-904,929-958,1496-1508,1658-1698`、`docs/prd/PRD-字体配置.md:50,92` | `crates/notihub-ui/src/views/config.rs:655-678`、`crates/notihub-core/src/font.rs:617-808` | P1 |
| 12 | 字体渲染回退栈与字距 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:878-904,947-959,987-991` | `crates/notihub-ui/src/style.rs:202-225,398-405`、`crates/notihub-core/src/font.rs:810-870` | P1 |
| 13 | 字号/字重/字距校验与共用切换 | 遵循 | `docs/ui-design/theme-prototype/app.js:962-995,1587-1598` | `crates/notihub-ui/src/views/config.rs:603-773`、`crates/notihub-ui/src/style.rs:498-550`、`crates/notihub-ui/src/app.rs:856-869` | — |
| 14 | 通知中心标题区（eyebrow/Show all/Configure/Clear） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:45-60` | `crates/notihub-ui/src/views/centre.rs:75-105`、`crates/notihub-ui/src/app.rs:345-352` | P2 |
| 15 | MPRIS 媒体卡 | 遵循 | `docs/ui-design/theme-prototype/desktop.html:62-73` | `crates/notihub-ui/src/views/centre.rs:130-186` | — |
| 16 | 音量/亮度滑块、DND、搜索与快捷七键 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:74-111` | `crates/notihub-ui/src/views/centre.rs:44-68,218-395`、`crates/notihub-ui/src/style.rs:22-24` | P2 |
| 17 | 通知列表搜索、按应用分组与折叠 | 遵循 | `docs/ui-design/theme-prototype/app.js:712-796` | `crates/notihub-ui/src/views/centre.rs:401-460,574-639`、`crates/notihub-core/src/history.rs:766-796,1183-1190` | — |
| 18 | 弹窗堆空态/DND/关闭态/limit/更多提示 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:660-710` | `crates/notihub-ui/src/views/popup.rs:14-46`、`crates/notihub-ui/src/app.rs:269-281` | P2 |
| 19 | 弹窗四类卡片（chat/progress/plain/calendar） | 部分遵循 | `docs/ui-design/theme-prototype/app.js:584-657` | `crates/notihub-ui/src/views/popup.rs:48-223` | P1 |
| 20 | OSD 16 分段条与 CAPS/NUM/FN 锁键状态 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:4,538-562`、`docs/prd/PRD-glassosd.md:350,352` | `crates/notihub-ui/src/views/osd.rs:14-81`、`crates/notihub-ui/src/widgets/common.rs:361-373`、`crates/notihub-ui/src/model.rs:136-144`、`crates/notihub-daemon/src/ui.rs:129` | P1 |
| 21 | 应用管理分组（应用/系统服务）与 Refresh/刷新态 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:1175-1227` | `crates/notihub-ui/src/views/config.rs:779-870`、`crates/notihub-ui/src/backend.rs:11-17` | P1 |
| 22 | 应用详情 7 项设置与 Ignored→Enabled 联动 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:1117-1155,1182-1204` | `crates/notihub-ui/src/views/config.rs:779-870`、`crates/notihub-ui/src/app.rs:870-872` | P1 |

## 4. 偏离项证据与整改建议

### P0

- 未发现 P0 偏离。

### P1

- **P1-1 字体选择器、备用字体列表与不可用状态未实现**（对照项 11）：原型要求主字体/备用字体从可搜索的已安装字体列表选择，备用字体可添加、移除、拖动/上下移排序，已卸载字体标注“不可用”，配置读取失败时显示回退提示（`docs/ui-design/theme-prototype/app.js:929-958,1496-1508,1658-1698`；`docs/ui-design/theme-prototype/desktop.html:144-151`）；实现现状是字体族仅一个文本输入框加保存按钮（`crates/notihub-ui/src/views/config.rs:655-678`），无已安装字体枚举/搜索、无备用字体列表与排序、无不可用标注与读取失败提示，`crates/notihub-core/src/font.rs:479-540,617-808` 已有的回退与错误能力未被 UI 调用；用户影响是只能手输内部字体名，无法配置回退链，字体缺失无可感知反馈；整改建议是接入 core/font 的已安装字体列表、fallback 增删/排序与错误状态，补选择器弹层、不可用标记和读取失败 alert，并保留单键保存。
- **P1-2 字体渲染忽略备用回退与字距**（对照项 12）：原型按 `fontStackFor` 只取已安装的主字体/备用字体并应用 `letterSpacing` 令牌（`docs/ui-design/theme-prototype/app.js:878-904,947-959,987-991`）；实现现状是 `crates/notihub-ui/src/style.rs:202-216` 的 `font_from_region` 只取 `settings.main(effective)` 与字重，未读取 `title_fallbacks/body_fallbacks` 也未校验字体是否已安装，`crates/notihub-ui/src/style.rs:218-225` 的 `font_px` 只取字号，`letter_spacing` 未被应用到任何渲染路径（`crates/notihub-core/src/font.rs:810-870` 虽有解析栈但 UI 未使用）；用户影响是保存备用字体或字距后界面无变化，缺字时不会按配置回退；整改建议是在渲染路径落实 fallback 列表与字距（若 iced 不支持字距则明确限制并同步原型/PRD），补渲染参数单测。
- **P1-3 弹窗堆缺少四类卡片专用布局**（对照项 19）：原型按通知类别渲染 chat（堆叠、头像、M 条未读、内联回复、全部已读/打开聊天）、progress（进度条与百分比、稍后提醒/查看详情）、plain（标题+正文）、calendar（稍后/接受）四类卡（`docs/ui-design/theme-prototype/app.js:584-657`）；实现现状是 `crates/notihub-ui/src/views/popup.rs:48-223` 的统一卡，仅有通用 header、标题、截断正文、图片占位、无百分比的进度条、通用 actions/Open 与内联回复，未按通知类别切换布局，缺 chat 未读汇总与批量操作、progress 百分比与稍后/详情、calendar 接受/稍后入口；用户影响是聊天消息无法按会话聚合处理，下载/进度类缺关键信息与动作，日历邀请无法直接响应；整改建议是按通知类型组合专用卡片区域并复用现有 actions/reply 回调，补四类样例与长正文测试。
- **P1-4 OSD 未采用 16 分段条与锁键状态**（对照项 20）：原型音量/亮度/静音/麦克风 OSD 使用 `SEG_COUNT=16` 分段条并显示 CAPS/NUM/FN 锁键 On/Off（`docs/ui-design/theme-prototype/app.js:4,538-562`；`docs/prd/PRD-glassosd.md:350,352`）；实现现状是 `crates/notihub-ui/src/views/osd.rs:14-81` 只渲染图标、标签、百分比与 `crates/notihub-ui/src/widgets/common.rs:361-373` 的 6px 连续 `progress_bar`，`crates/notihub-ui/src/model.rs:136-144` 与 `crates/notihub-daemon/src/ui.rs:129` 的 `UiOsd` 只有 seq/kind/icon/text/value/max/percent，无锁键语义字段；用户影响是看不到分段反馈与锁键状态提示，OSD 与原型/PRD 不一致；整改建议是扩展 `UiOsd` 携带 level style/segments 与锁键状态，`osd.rs` 按 `level_segments` 绘制分段条并用强调色显示锁键标签，补 OSD 渲染测试。
- **P1-5 应用管理缺少分组、刷新与详情 7 项**（对照项 21、22）：原型列表分“应用/系统服务”，带 Refresh 与 Refreshing… 状态（`docs/ui-design/theme-prototype/app.js:1175-1227`），详情页有 Enabled/Ignored/AlwaysCollapsed/Timeout/TimeoutLow/TimeoutCritical/SnoozeMinutes 7 项，Ignored 时禁用 Enabled（`docs/ui-design/theme-prototype/app.js:1117-1155,1182-1204`）；实现现状是 `crates/notihub-ui/src/views/config.rs:779-870` 的扁平应用卡列表，无分组 tabs、Refresh/刷新态与详情子页，每卡只有 `skip_display`/`history_ignore`/`always_collapsed` 三开关和 `timeout`/`snooze` 两个输入（`crates/notihub-ui/src/views/config.rs:830-862`），缺 `timeoutLow`/`timeoutCritical`、无 Ignored→Enabled 联动与“已忽略/已静音/始终折叠”标记，`crates/notihub-ui/src/backend.rs:11-17` 的 `AppEntryInfo` 也无 kind/status 字段；用户影响是无法区分应用与服务、刷新新装应用，也不能配置超时分级与忽略联动；整改建议是按原型/PRD 增加分组列表、Refresh 异步状态与详情页 7 项及字段联动，先核对后端配置键映射再接入。

### P2

- **P2-1 配置分类 7/8 类与独立字体页口径冲突**（对照项 7、10）：原型为 8 个分类（含独立“字体配置”，主题改名“主题配置”），字体有独立页、区域切换与“前往字体配置”callout（`docs/ui-design/theme-prototype/desktop.html:133-141,200-214`、`docs/ui-design/theme-prototype/app.js:236`）；实现现状是 `crates/notihub-ui/src/views/config.rs:128-136` 只有 7 类且分类名为“主题”，`crates/notihub-ui/src/views/config.rs:155-174` 把 `font_settings` 挂在主题页底部，无区域 segmented、配置面板 Tab 独立组与实时预览（`crates/notihub-ui/src/views/config.rs:603-773`）；用户影响是字体设置混在主题页底部、入口不独立且查找成本高；整改建议是先由产品统一两份 PRD 口径（见第 5 节），若采用 8 类则将字体拆为独立分类、补区域切换/共用/配置面板 Tab 与 callout，保留旧索引兼容。
- **P2-2 主题选择器暴露内部文件名、缺中文显示名**（对照项 2）：原型列出 Built-in default 与四套中文名/文件路径（`docs/ui-design/theme-prototype/app.js:168-197,810-822`）；实现现状是 `crates/notihub-ui/src/views/config.rs:426-470` 直接使用 `BUILTIN_THEME_NAMES` 原始英文名与 `style.available_themes` 的 stem（`crates/notihub-ui/src/style.rs:140-158` 只取文件名），未使用主题 JSON 的 `displayName`，也不显示文件路径；用户影响是界面暴露内部文件名，难以识别“柔和立体/玻璃质感/深色高级/智控哑光夜”；整改建议是建立 id→显示名映射（优先 JSON `displayName`，缺失回退），选项副行显示文件路径。
- **P2-3 主题缺失/损坏/路径外告警未区分**（对照项 3）：原型对主题文件不在搜索路径时显示独立警告条与路径（`docs/ui-design/theme-prototype/desktop.html:170-173`、`docs/ui-design/theme-prototype/app.js:837-838`）；实现现状是 `crates/notihub-ui/src/style.rs:332-342` 仅在加载失败时置 `theme_missing`，`crates/notihub-ui/src/views/config.rs:459-469` 只显示“未找到主题文件或文件损坏”合并文案，`crates/notihub-core/src/theme.rs:366-383` 的错误种类只有 InvalidJson/NotObject，`crates/notihub-core/src/theme.rs:595-648` 加载失败只记录 errors，且 `crates/notihub-core/src/theme.rs:579-593` 会直接读取绝对路径，主题目录外但有效的文件不会触发任何提示；用户影响是不知道当前主题来自目录外，也不清楚是缺失还是损坏；整改建议是加载后比较 canonical path 与 `search_dirs` 增加 `theme_outside` 状态，文案区分缺失/损坏/路径外，并显示当前路径。
- **P2-4 强调色缺 Follow theme 与自动对比度反馈**（对照项 4）：原型强调色区有 presets、Follow theme、hex 输入，并显示名称/有效色/调整前色/来源 pill（主题|自定义|已自动加深），对比度不足自动加深到 4.5（`docs/ui-design/theme-prototype/desktop.html:176-189`、`docs/ui-design/theme-prototype/app.js:416-440,828-836`）；实现现状是 `crates/notihub-ui/src/views/config.rs:472-524` 有 7 个 preset 圆点与 hex/rgba 输入及 Save/Reset，`crates/notihub-ui/src/style.rs:352-363` 直接以覆盖色替换 `tokens.accent`，无自动对比度调整、无有效色/调整前色/来源 pill，也无名为 Follow theme 的按钮；用户影响是可以恢复主题默认，但不清楚当前颜色来源与是否被自动调整；整改建议是增加 Follow theme（映射为清除 `AccentColor`）、显示有效色与来源 pill，并实现/标注自动加深规则。
- **P2-5 组件样式只读口径与路径提示**（对照项 6）：原型只读展示 6 个字段、无字体字段，并展示 `componentPath` 与锁定提示（`docs/ui-design/theme-prototype/desktop.html:190-199`）；实现现状是 `crates/notihub-ui/src/views/config.rs:530-601` 在非内置且配置可写时把 6 个字段渲染为可编辑 text_input+Save，仅内置/不可写时显示只读提示，未显示 `componentPath`；用户影响是编辑面超出原型展示口径，且看不到当前主题文件路径；整改建议是先统一口径（原型 6 字段只读 vs `docs/prd/PRD-glassosd.md:365` H10 的 8 字段可编辑 vs `docs/prd/PRD-字体配置.md:53` 的 6 字段且移除字体），再决定是否开放编辑，并补路径显示。
- **P2-6 配置头缺 eyebrow 与 themePill**（对照项 8）：原型配置头含 `CONFIGURATION` eyebrow、`Notification settings` 标题、副标题、当前主题 pill，以及 Test/Restart/Back（`docs/ui-design/theme-prototype/desktop.html:115-131`）；实现现状是 `crates/notihub-ui/src/views/config.rs:185-208` 有 Back、settings 图标、标题、副标题、Test、Restart，但没有 eyebrow 与 themePill；用户影响是标题层级与当前主题识别弱于原型；整改建议是补 eyebrow 与当前主题名称 pill，并核对副标题中的配置文件名文案。
- **P2-7 配置字段暴露原始键名、缺字段内联校验与依赖禁用**（对照项 9）：原型字段用本地化标签/描述、错误显示在字段旁，并支持依赖禁用（如 JobProgress 关闭时禁用 AppProgress）（`docs/ui-design/theme-prototype/app.js:962-995,1003-1115,1127-1155`、`docs/prd/PRD-glassosd.md:363`）；实现现状是 `crates/notihub-ui/src/views/config.rs:275-312` 在字段下方输出原始 `[{section}] {key}`，错误统一显示在页面顶部 banner（`crates/notihub-ui/src/views/config.rs:150-154`），无字段内联错误，也未对 `AppProgress` 等依赖项置灰（`crates/notihub-ui/src/views/config.rs:328-424` 控件无禁用分支）；用户影响是暴露内部键名、校验错误离字段远、依赖关系不直观；整改建议是移除默认 debug 键名（可放 tooltip）、错误逐字段显示、按 PRD 实现依赖禁用。
- **P2-8 通知中心标题区缺 eyebrow 与 Configure 文案**（对照项 14）：原型标题行有 `NOTIFICATION CENTER` eyebrow、`Notifications` 标题、过滤时 Show all、`Configure` 按钮与 `Clear`（`docs/ui-design/theme-prototype/desktop.html:45-60`）；实现现状是 `crates/notihub-ui/src/views/centre.rs:75-105` 有 settings 图标、`centre_title()`、未读徽章、仅过滤时 Show all、`Clear all` 与 close，无 eyebrow，配置入口为纯图标、无 Configure 文案；用户影响是配置入口依赖图标识别，标题层级与文案与原型不一致；整改建议是补 eyebrow 与 Configure 文案/提示，核对 `Clear all` 文案。
- **P2-9 音量/亮度使用加减按钮而非滑块，默认组件顺序有差异**（对照项 16）：原型音量与亮度为 range slider，MPRIS/DND/搜索/快捷七键见 `docs/ui-design/theme-prototype/desktop.html:62-111`；实现现状是 `crates/notihub-ui/src/views/centre.rs:218-282` 的 `level_widget` 为 −/百分比/+/6px 进度条，`crates/notihub-ui/src/views/centre.rs:44-68` 按 `style.widgets` 渲染且 `crates/notihub-ui/src/style.rs:22-24` 默认组件为 `title,mpris,volume,dnd,search,notifications,backlight,buttons-grid`（含 backlight、无 brightness，与原型亮度滑块不同）；用户影响是不能拖动快速定位音量/亮度，默认少显示亮度控件；整改建议是替换为可拖拽 slider（保留键盘/无障碍与静音按钮），并对齐默认组件列表或反向同步原型。
- **P2-10 弹窗堆缺 DND/关闭/无通知空态且“更多”不可操作**（对照项 18）：原型在 DND 开启、弹窗关闭、无通知时显示对应说明，limit 截断且 `indicateHidden` 时显示可点击“还有 N 条等待 · 清除全部”（`docs/ui-design/theme-prototype/app.js:660-710`）；实现现状是 `crates/notihub-ui/src/views/popup.rs:14-20` 无卡片时直接返回空白，`crates/notihub-ui/src/views/popup.rs:29-36` 用不可交互的 container 显示 `N more`，`crates/notihub-ui/src/app.rs:269-281` 只统计并输出文本，无清除/打开通知中心动作与 DND/关闭态说明；用户影响是无通知时弹窗空白无反馈，更多通知只能看到文字无法一键清除或跳转；整改建议是按 DND/关闭/无通知分别显示空态，把 more 提示改为按钮并携带清除全部或打开通知中心消息。

## 5. 假设与未获取

- 假设：以 `docs/ui-design/theme-prototype/` 为判定基准，PRD 仅用于口径冲突说明；`themes/` 的 10 个 JSON 按 4 套新主题 + 6 套旧主题兼容理解；原型演示开关不计缺失；`notiHub`/`notihubrc` 命名按项目改名处理，不计偏离；按“静态源码对照、不启动 GUI”理解本次任务。
- 口径冲突 1（配置分类 7 类 vs 8 类）：`docs/prd/PRD-glassosd.md:135,251,357` 写配置视图为 7 类且分类名只有 Theme；`docs/prd/PRD-字体配置.md:49,77,90-91` 要求“主题配置”“字体配置”两个分类相邻并新增配置面板 Tab 独立分组（8 类 + Tab 组）。本报告不选边。
- 口径冲突 2（组件样式字段）：`docs/prd/PRD-glassosd.md:365` H10 仍列 `font.family`、`font.size` 共 8 字段且可编辑；`docs/ui-design/theme-prototype/desktop.html:199` 注明原型只读展示 6 个字段、字体字段已移除；`docs/prd/PRD-字体配置.md:53` REQ-05 要求移除字体字段。本报告不选边。
- 未获取：未启动 GUI，无法验证运行时视觉还原（四套主题配色、圆角、阴影、模糊、布局间距、亮/暗切换）；未运行滚动、悬停、过渡动效与键盘/无障碍交互；未验证真实字体环境下的字体枚举、主字体缺失回退与字距显示；未验证通知事件端到端（chat/progress/calendar 真实 payload、内联回复、清除/稍后/打开动作）、MPRIS 真实数据、DND 状态同步、配置写盘与 Test/Restart 实际执行；未做全量 i18n 文案核对，仅抽查审查范围内的关键界面文本；未验证后端应用/系统服务发现与 Refresh 并发行为。上述未获取项影响运行时行为与视觉还原的最终结论，需后续专项验证。

## 6. 改动文件清单与验证记录

- 改动文件：新增 `reports/prototype-compliance-review-r2.md`（本文件）；未修改 `crates/`、`themes/`、`docs/`，未提交。
- `git status --porcelain`：`?? reports/prototype-compliance-review-r2.md`。
- 实际执行的命令与退出码：
  - `git branch --show-current` → EXIT 0，输出 `feat/prototype-compliance-review-r2`
  - `git status --porcelain` → EXIT 0，输出 `?? reports/prototype-compliance-review-r2.md`
  - `wc -l reports/prototype-compliance-review-r2.md` → EXIT 0，输出 `94 reports/prototype-compliance-review-r2.md`
  - `git diff --check` → EXIT 0，无输出
  - `grep -c '^| [0-9]' reports/prototype-compliance-review-r2.md` → EXIT 0，输出 `22`（逐项对照表数据行数）
- 未验证：`cargo check` / `cargo test` 未运行，原因：本次只新增 Markdown 报告，不涉及源码与编译产物；GUI/daemon 运行时未验证，原因：按约束只做静态源码对照、不启动 GUI。
