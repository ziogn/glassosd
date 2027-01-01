# notiHub 界面原型遵循审查报告

- 审查分支：`feat/prototype-compliance-review`（基于干净 `main`，基线 `559072b`）
- 审查对象：`docs/ui-design/theme-prototype/` 原型与 `crates/notihub-ui` 当前实现
- 审查方式：静态源码对照；未启动 GUI；只新增本报告，未改动 `crates/`、`themes/`、`docs/`

## 1. 摘要

- 共审查 19 项：遵循 4 项、部分遵循 14 项、未实现 1 项、原型未覆盖 0 项。未发现 P0（没有阻断基本使用或造成数据风险的偏差）。
- P1 共 6 项（归为 5 条偏离）：字体配置面板能力缺口、字体渲染忽略备用字体/字距、弹窗四类卡片缺专用布局、OSD 缺 16 分段与锁键状态、应用管理缺分组/刷新/详情 7 项。
- P2 共 9 项（8 条偏离）：配置分类 8→7 规范冲突、主题显示名、路径外告警、Follow theme 与对比度反馈、配置字段原始键名与内联校验、通知中心标题/按钮文案、音量亮度滑块、弹窗堆状态与可点“更多”。
- 两个易误判点：配置分类是“字体并入主题页”而非删除字体配置，且两份 PRD 对 7/8 类写法冲突，应先统一口径再决定拆分；`themes/` 的 10 个 JSON 是 4 套新主题 + 6 套旧主题兼容，不是多出 6 套偏离：soft/glass/luxury/matte 分别对应 `themes/soft-neumorphic.json`、`glass-light.json`、`luxury-dark.json`、`matte-night.json`（`docs/ui-design/theme-prototype/app.js:168-197`），其余 6 个（frosted、glass-dark、liquid-glass、material-dark、nord、rose）由 `crates/notihub-core/src/theme.rs:46-57` 保留以兼容旧主题。
- 原型中的“模拟主字体不可用/配置损坏/主题路径外”是演示开关，已与真实产品能力分开，不计为缺失功能。`notiHub`/`notihubrc` 更名按项目改名处理，不计偏离。

## 2. 审查范围与方法

- 原型基准：`docs/ui-design/theme-prototype/` 下的 `index.html`、`desktop.html`、`app.js`、`app.css`、`tokens.css`（含 `page-settings.json` 对应配置项）。
- 实现范围：`crates/notihub-ui/src/views/{popup,centre,config,osd}.rs`、`style.rs`、`widgets/common.rs`、`model.rs`、`app.rs`，以及 `crates/notihub-core/src/{theme,font}.rs` 和 `themes/*.json`。
- 判定口径：遵循＝原型主要行为和结构均可对应；部分遵循＝能力存在但布局、字段或交互不完整；未实现＝原型要求的独立能力在实现中不存在；原型未覆盖＝原型未定义、无法据原型判断。
- 优先级：P0＝阻断使用或数据安全；P1＝核心功能/明显交互缺失，建议本轮整改；P2＝一致性与体验打磨、规范对齐。
- 证据均取自当前工作树基线；下表及偏离项中的行号均为相对仓库根路径的行号。

## 3. 逐项对照表

| # | 审查项 | 判定 | 原型证据 | 实现证据 | 级别 |
|---|---|---|---|---|---|
| 1 | 四套内置主题与令牌加载 | 遵循 | `docs/ui-design/theme-prototype/desktop.html:207`、`docs/ui-design/theme-prototype/index.html:39-194` | `crates/notihub-ui/src/style.rs:322-340`、`crates/notihub-core/src/theme.rs:46-57`、`themes/soft-neumorphic.json:3-4`、`themes/glass-light.json:3-4`、`themes/luxury-dark.json:3-4`、`themes/matte-night.json:3-4` | — |
| 2 | 主题选择器（显示名与路径） | 部分遵循 | `docs/ui-design/theme-prototype/app.js:168-197,810-822` | `crates/notihub-ui/src/views/config.rs:426-443` | P2 |
| 3 | 主题缺失/损坏/路径外告警 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:170-173`、`docs/ui-design/theme-prototype/app.js:837-838` | `crates/notihub-ui/src/style.rs:332-340`、`crates/notihub-ui/src/views/config.rs:459-468` | P2 |
| 4 | 强调色 presets、Follow theme、对比度提示 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:176-189`、`docs/ui-design/theme-prototype/app.js:828-836` | `crates/notihub-ui/src/views/config.rs:472-523` | P2 |
| 5 | 组件样式 6 字段与只读保护 | 遵循 | `docs/ui-design/theme-prototype/desktop.html:190-199` | `crates/notihub-core/src/theme.rs:1314-1321`、`crates/notihub-ui/src/views/config.rs:530-600` | — |
| 6 | 配置分类导航（8 类） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:133-141`、`docs/ui-design/theme-prototype/app.js:236` | `crates/notihub-ui/src/views/config.rs:128-136,155,170-173` | P2 |
| 7 | 独立字体配置页结构 | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:200-214`、`docs/ui-design/theme-prototype/app.js:1389` | `crates/notihub-ui/src/views/config.rs:603-773` | P2 |
| 8 | 字体选择器、备用字体、实时预览、不可用状态 | 未实现 | `docs/ui-design/theme-prototype/app.js:915-959,997-1001`、`docs/ui-design/theme-prototype/desktop.html:209-214` | `crates/notihub-ui/src/views/config.rs:654-679`（仅有主字体文本输入） | P1 |
| 9 | 备用字体回退与字距渲染 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:947-959,987-991` | `crates/notihub-ui/src/style.rs:202-226`、`crates/notihub-core/src/font.rs:105-110,845-853` | P1 |
| 10 | 配置字段展示与字段内联校验 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:962-995,1127-1155` | `crates/notihub-ui/src/views/config.rs:143-154,275-312` | P2 |
| 11 | 配置页 Test/Restart/Back | 遵循 | `docs/ui-design/theme-prototype/desktop.html:127-129` | `crates/notihub-ui/src/views/config.rs:185-208` | — |
| 12 | 通知中心标题区（Show all/Configure/Clear） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:45-60`、`docs/prd/PRD-glassosd.md:342` | `crates/notihub-ui/src/views/centre.rs:75-104` | P2 |
| 13 | 通知中心控件（MPRIS/音量/亮度/DND/搜索/快捷键） | 部分遵循 | `docs/ui-design/theme-prototype/desktop.html:62-111` | `crates/notihub-ui/src/views/centre.rs:130-186,218-325,327-395`、`crates/notihub-ui/src/style.rs:22-24` | P2 |
| 14 | 通知列表搜索、按应用分组与折叠 | 遵循 | `docs/ui-design/theme-prototype/app.js:744-796` | `crates/notihub-ui/src/views/centre.rs:401-460,574-639` | — |
| 15 | 弹窗堆空态/DND/关闭态/limit/更多提示 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:660-710` | `crates/notihub-ui/src/views/popup.rs:14-20,29-35`、`crates/notihub-ui/src/app.rs:274-281` | P2 |
| 16 | 弹窗四类卡片（chat/progress/plain/calendar） | 部分遵循 | `docs/ui-design/theme-prototype/app.js:584-657` | `crates/notihub-ui/src/views/popup.rs:48-223` | P1 |
| 17 | OSD 16 分段条与 CAPS/NUM/FN 锁键状态 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:538-562`、`docs/prd/PRD-glassosd.md:349-350` | `crates/notihub-ui/src/views/osd.rs:14-82`、`crates/notihub-ui/src/model.rs:136-144`、`crates/notihub-core/src/theme.rs:894-896` | P1 |
| 18 | 应用管理分组与 Refresh/刷新态 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:1175-1224` | `crates/notihub-ui/src/views/config.rs:779-809` | P1 |
| 19 | 应用详情 7 项设置与联动 | 部分遵循 | `docs/ui-design/theme-prototype/app.js:1117-1125,1182-1204` | `crates/notihub-ui/src/views/config.rs:810-861` | P1 |

## 4. 偏离项证据与整改建议

### P1

- **P1-1 字体配置面板缺少备用字体、字体选择器、实时预览与不可用状态**（对照项 8）
  - 原型行为：字体页提供主字体、按序备用列表、字号/字重/字距校验和实时预览，并提示字体不可用/损坏（`docs/ui-design/theme-prototype/app.js:915-959,962-1001`；`docs/ui-design/theme-prototype/desktop.html:209-214`）；演示开关本身不计缺失，但真实字体缺失时仍应有对应状态反馈。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:654-763` 仅用文本输入标题/正文主字体、字号、字重、字距，无备用列表、字体枚举/搜索选择器、预览区和不可用状态；底层有 fallback 与 `letter_spacing` 字段（`crates/notihub-core/src/font.rs:105-110,845-853`）但 UI 未调用。
  - 用户影响：只能手输内部字体名，无法从可用字体中选择、配置回退链或保存前预览，配置错误要到运行后才发现。
  - 整改建议：接入 `core/font` 既有 API，补主字体选择器、fallback 增删/排序、实时预览与不可用/校验反馈，保留单键保存与只读约束。
- **P1-2 字体渲染忽略备用字体与字距**（对照项 9）
  - 原型行为：标题/正文按备用字体顺序回退，并按配置字距渲染（`docs/ui-design/theme-prototype/app.js:947-959,987-991`）。
  - 实现现状：`crates/notihub-ui/src/style.rs:202-216` 的 `font_from_region` 只取 main 与 weight，未把 `title_fallbacks/body_fallbacks` 交给渲染字体；`crates/notihub-ui/src/style.rs:218-225` 的 `font_px` 只取字号，未读 `letter_spacing`。
  - 用户影响：缺字时不会按配置回退；用户调整字距保存后界面无变化。
  - 整改建议：在字体渲染路径落实 fallback 列表与字距（若 iced 对字距支持有限，明确实现方案与限制并同步原型/PRD），补渲染参数单测。
- **P1-3 弹窗堆缺少四类卡片专用布局**（对照项 16）
  - 原型行为：chat 卡有堆叠、头像、未读、内联回复与全部已读/打开聊天；progress 卡有进度条、稍后/详情；plain 卡为标题正文；calendar 卡有稍后/接受（`docs/ui-design/theme-prototype/app.js:584-657`）。
  - 实现现状：`crates/notihub-ui/src/views/popup.rs:48-223` 是统一卡（通用 header、标题、截断正文、图片占位、无百分比进度条 142-145、通用 actions/Open/内联回复），未按通知类别切换布局；缺 chat 堆叠/未读汇总、progress 百分比与稍后/详情、calendar 接受/稍后入口。
  - 用户影响：聊天消息无法按会话聚合与批量处理，下载/进度类缺少关键信息和动作，日历邀请无法直接响应。
  - 整改建议：按通知类型组合专用卡片区域并复用现有 actions/reply 回调；补四类样例、Card 数量与长正文渲染测试。
- **P1-4 OSD 未采用 16 分段条与锁键状态**（对照项 17）
  - 原型行为：音量/亮度/静音/麦克风 OSD 使用 16 分段条，并显示 CAPS/NUM/FN 锁键 On/Off（`docs/ui-design/theme-prototype/app.js:538-562`；`docs/prd/PRD-glassosd.md:349-350`）。
  - 实现现状：`crates/notihub-ui/src/views/osd.rs:14-82` 只渲染图标、标签、百分比和 6px 连续进度条；`crates/notihub-ui/src/model.rs:136-144` 的 `UiOsd` 无级别样式/锁键字段；主题有 `level_segments`（`crates/notihub-core/src/theme.rs:894-896`），但 `crates/notihub-ui/src/style.rs:594` 默认配置未输出 `LevelStyle`。
  - 用户影响：OSD 与主题令牌/PRD 不一致，看不到分段反馈与锁键状态提示。
  - 整改建议：扩展 `UiOsd` 事件携带 level style/segments 与锁键状态，`osd.rs` 按 `level_segments` 绘制分段条，并用强调色显示锁键标签；补 OSD 样式与渲染测试。
- **P1-5 应用管理缺少分组、刷新与详情 7 项**（对照项 18、19）
  - 原型行为：列表分「应用 / 系统服务」，带 Refresh 与刷新态（`docs/ui-design/theme-prototype/app.js:1175-1224`）；详情页有 Enabled/Ignored/AlwaysCollapsed/Timeout/TimeoutLow/TimeoutCritical/SnoozeMinutes 7 项，Ignored 时禁用 Enabled（`docs/ui-design/theme-prototype/app.js:1117-1125,1127-1155,1182-1204`；`docs/prd/PRD-glassosd.md:375-382`）。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:779-869` 是扁平应用卡列表，无分组、Refresh/加载态与详情页；字段只有 skip_display/history_ignore/always_collapsed 三开关和 timeout/snooze 两数值（810-860），缺 timeoutLow/timeoutCritical，也无 Ignored 锁定 Enabled。
  - 用户影响：无法区分应用与服务、刷新新装应用，也不能配置超时分级与忽略联动。
  - 整改建议：按原型/PRD 增加分组列表、Refresh 异步状态与详情页 7 项及字段联动，核对后端配置键映射（I4-I8）后接入。

### P2

- **P2-1 配置分类 8 项与独立字体页口径未统一**（对照项 6、7）
  - 原型行为：8 个分类中 theme 与 font 分开并列，字体有独立页（`docs/ui-design/theme-prototype/desktop.html:133-141,200-214`）；`docs/prd/PRD-字体配置.md:7,49` 要求主题配置与字体配置两个独立分类相邻。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:128-136` 只有 7 类，`170-173` 将 `component_styles` 与 `font_settings` 都挂在 Theme 页（合并非删除）；但 `docs/prd/PRD-glassosd.md:135,428` 与 `docs/prd/PRD-notiHub重写与打包.md:194` 仍写 7 类，与字体 PRD、原型冲突。
  - 用户影响：字体设置混在主题页底部，入口不独立且查找成本高，但当前仍可修改字体。
  - 整改建议：先由产品统一 PRD（7 类或 8 类）及原型；若采用 8 类，将 font_settings 拆为独立分类并加「前往字体配置」callout，保留旧索引兼容。
- **P2-2 主题选择器使用内部文件名，缺中文显示名**（对照项 2）
  - 原型行为：主题列表显示 Built-in default 与四套中文名/文件（`docs/ui-design/theme-prototype/app.js:168-197,813-822`）。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:431-443` 直接用 `BUILTIN_THEME_NAMES` 原始名与 `available_themes` 文件路径作选项，未用 JSON `displayName` 或中文映射。
  - 用户影响：界面暴露内部文件名，用户难以识别「柔和立体/玻璃质感/深色高级/智控哑光夜」。
  - 整改建议：建立 id→显示名映射（优先取主题 JSON `displayName`，缺失回退），选项副行显示文件路径。
- **P2-3 主题路径外缺独立提示**（对照项 3）
  - 原型行为：选中路径外主题时显示独立警告条与路径（`docs/ui-design/theme-prototype/desktop.html:170-173`；`docs/ui-design/theme-prototype/app.js:837-838`）；模拟按钮不计缺失，真实加载到路径外文件时应给出该提示。
  - 实现现状：`crates/notihub-ui/src/style.rs:332-340` 仅在加载失败且 requested 非空/theme.json 时置 `theme_missing`；`crates/notihub-core/src/theme.rs:584-585` 对绝对路径直接读取，主题目录外但有效的文件不会触发缺失状态，也无“已加载但路径外”提示；`crates/notihub-ui/src/views/config.rs:459-468` 只有缺失/损坏 warning。
  - 用户影响：用户不知道当前主题来自主题目录之外，不利于迁移/分享与排查，但主题仍可用。
  - 整改建议：加载后比较 canonical path 与 `ThemePaths.search_dirs`，增加 `theme_outside` 状态和警告条，文案区分缺失/损坏/路径外。
- **P2-4 强调色缺 Follow theme 与自动对比度反馈**（对照项 4）
  - 原型行为：强调色区有 presets、Follow theme、hex 输入，并显示自动加深后的有效色与来源 pill（`docs/ui-design/theme-prototype/desktop.html:176-189`；`docs/ui-design/theme-prototype/app.js:828-836`）。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:472-523` 有 7 个 preset、hex/rgba 输入与 Save/Reset（可清除覆盖），但无名为 Follow theme 的按钮，也无自动调整对比度后的有效色/来源提示。
  - 用户影响：可以恢复主题默认，但不清楚当前颜色来自覆盖与否、是否被自动调整。
  - 整改建议：显示有效色与来源（主题/自定义/已自动加深），增加 Follow theme 按钮并映射为清除 accent override。
- **P2-5 配置字段直接暴露原始 section/key，缺字段内联校验**（对照项 10）
  - 原型行为：设置面板用本地化标签/分组，错误显示在字段旁，应用字段有依赖禁用文案（`docs/ui-design/theme-prototype/app.js:962-995,1003-1115,1127-1155`）。
  - 实现现状：`crates/notihub-ui/src/views/config.rs:275-312` 每字段下方输出原始 `[{section}] {key}`（302），错误只显示在页面顶部 banner（143-154），无字段内联错误。
  - 用户影响：界面暴露内部键名，不熟悉配置文件的用户难理解；校验错误离字段远，修改效率低。
  - 整改建议：为字段补本地化 label/描述并移除默认的 debug 键名展示（可放 tooltip）；校验错误逐字段显示。
- **P2-6 通知中心标题区缺 eyebrow 与 Configure 文案**（对照项 12）
  - 原型行为：标题行有 `NOTIFICATION CENTER` eyebrow、`Notifications` 标题、过滤时 Show all 与 `Configure` 按钮（`docs/ui-design/theme-prototype/desktop.html:45-60`；`docs/prd/PRD-glassosd.md:342`）。
  - 实现现状：`crates/notihub-ui/src/views/centre.rs:75-104` 有 settings 图标、`centre_title()`、未读徽章、过滤时 Show all、Clear all 空时禁用与 close；无 eyebrow，配置入口为纯图标，无 Configure 文案。
  - 用户影响：配置入口依赖图标识别，标题层级与可读性弱于原型。
  - 整改建议：补 eyebrow 文本；配置入口加可见文案或 tooltip「配置」；核对 `centre_title()` 本地化文案。
- **P2-7 通知中心音量/亮度用加减按钮而非滑块**（对照项 13）
  - 原型行为：音量与亮度为 range slider（`docs/ui-design/theme-prototype/desktop.html:74-79,94-99`）；MPRIS、DND、搜索、快捷七键见 `62-73,80-92,101-111`。
  - 实现现状：`crates/notihub-ui/src/views/centre.rs:218-282` 的 level_widget 是 −/百分比/+/进度条而非滑块；MPRIS（130-186）、DND（284-301）、搜索（303-325）、buttons grid（327-395）已实现；默认组件顺序 `crates/notihub-ui/src/style.rs:22-24` 与原型一致。
  - 用户影响：不能拖动快速定位音量/亮度，微调需多次点击，与原型交互预期不一致。
  - 整改建议：替换为可拖拽 slider（保留键盘/无障碍与静音按钮），或确认取舍后反向同步原型。
- **P2-8 弹窗堆缺 DND/关闭/空态文案且“更多”不可操作**（对照项 15）
  - 原型行为：DND、弹窗关闭、无通知时显示对应说明；limit 截断后提供可点击「还有 N 条等待 · 清除全部」（`docs/ui-design/theme-prototype/app.js:660-710`）。
  - 实现现状：`crates/notihub-ui/src/views/popup.rs:14-20` 无卡片直接返回空白；`crates/notihub-ui/src/views/popup.rs:29-35` 以不可交互的 container 显示 `N more`；`crates/notihub-ui/src/app.rs:274-281` 仅统计并输出文本，无清除/打开通知中心动作与 DND/关闭态说明。
  - 用户影响：无通知时弹窗空白无反馈；更多通知只能看到文字，无法一键清除或跳转。
  - 整改建议：空堆按 DND/关闭/无通知分别显示空态；more 提示改为按钮，携带清除全部或打开通知中心消息。

## 5. 未验证项

- 未启动 GUI，无法验证运行时视觉还原（四套主题配色、圆角、阴影、模糊、布局间距、亮/暗切换）；本报告只做静态映射核对。
- 未运行滚动、悬停、过渡动效与键盘/无障碍交互，未验证其实际行为。
- 未验证真实字体环境下的字体枚举、主字体缺失回退与字距显示效果（P1-2 的结论基于源码路径，未做运行时复现）。
- 未验证通知事件端到端（chat/progress/calendar 真实 payload、内联回复、清除/稍后/打开动作）、MPRIS 真实数据与 DND 状态同步。
- 未验证配置写盘、Test/Restart 实际执行、主题重载与配置保存后即时生效；仅确认按钮和调用存在。
- 未做全量 i18n 文案核对，仅抽查审查范围内的关键界面文本。
- 未验证后端应用/系统服务发现、Refresh 并发防旧结果覆盖与运行时列表；本次只审查 UI 层。
