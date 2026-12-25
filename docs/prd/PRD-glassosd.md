# glassosd 产品需求文档（PRD）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（详细版） |
| 基线 | `main` 分支，提交 `b7261c6`（2026-12-25） |
| 状态 | 草案，待评审 |
| 适用范围 | glassosd（可换主题的 Wayland 通知守护进程、通知中心、OSD 与配置中心） |
| 文档位置 | `docs/prd/PRD-glassosd.md` |

## 1. 摘要

### 1.1 问题

在 Wayland 桌面（KDE Plasma、Hyprland、sway、river、Wayfire、labwc 等）上，用户收到通知时经常面临三个问题：

1. **打扰无法精细控制**：同一应用连续消息刷屏、正在看通知时它却自动消失、锁屏或录屏时弹出敏感内容、同一类通知反复提示，用户只能一刀切关闭全部通知。
2. **配置门槛高**：调整弹窗数量、超时、按应用静音、稍后提醒、主题或 OSD 外观，往往要改配置文件、记命令行，或者依赖单独的设置程序；普通用户难以完成“看到当前值—修改—确认生效”的闭环。
3. **信息不可追溯**：没看到、误关或稍后想再看一条通知时，缺少统一的历史入口；通知与 OSD、控制中心、主题之间也常常割裂。

### 1.2 方案

glassosd 是面向 Wayland 的通知守护进程、通知中心、OSD 与控制中心，采用可替换的 JSON 主题。本分支在通知中心内提供**内置配置视图**，把最常用的通知设置、主题编辑和按应用规则放进同一个界面，并补充简体中文界面与英文界面切换。用户不必修改文件或离开桌面，即可完成日常通知管理；应用可继续通过 `org.freedesktop.Notifications` 及 KDE 扩展发送通知；KIO 任务、Unity LauncherEntry 进度和 xdg-desktop-portal 通知也在统一体验内呈现。

### 1.3 成功标准（KPI）

| KPI | 指标定义 | 目标值 | 度量方式 |
| --- | --- | --- | --- |
| KPI-1 配置可闭环 | 配置视图 7 个类别中列出的字段可在界面内修改，且有明确的生效方式 | 7/7 类目覆盖；非重启字段保存后即时生效，需重启字段 100% 标注 | 界面走查 + 配置回读 + 发布验收清单 |
| KPI-2 按应用设置效率 | 用户从通知中心 Configure 入口到达按应用设置并在 <=4 次点击内完成一次设置 | 4 次点击内可达；7 项设置全部可用 | 可用性走查与点击路径记录 |
| KPI-3 打扰可控且可追溯 | 勿扰、主动抑制、锁屏、屏幕共享、重复抑制等场景按预期静默/弹出；未命中 `history_ignore` 的通知进入历史 | 覆盖用例通过率 100%；应保留历史的通知 100% 有记录 | 验收用例 + 历史数据核对 |
| KPI-4 主题可定制 | 自定义主题的组件样式可在界面中微调并即时预览；非法输入不落盘 | 8 个组件样式字段全部可编辑；非法输入写入次数为 0；损坏主题不导致无样式启动 | 主题编辑走查 + 文件系统核对 |
| KPI-5 中英双语可用 | 弹窗、通知中心、配置视图、OSD 与托盘界面的英文、简体中文文案及术语 | 两套界面未翻译字符串为 0；7 类配置和 7 项按应用设置术语一致 | 发布前逐屏核对 `po/en` 与 `po/zh_CN` |

> KPI 当前只能通过发布验收与文件核对度量，工程内没有线上埋点；详见 7.6。

## 2. 背景与时机

glassosd 是 SmallTardigrade/glassosd v0.3.5 的独立分支，不合并上游，遵循 GPL-2.0-or-later。它只支持 Wayland，依赖 `wlr-layer-shell-unstable-v1`，因此不支持 GNOME 与 X11。

与上游相比，本分支已经实现了三类能力：通知中心内置配置视图、简体中文/英文翻译与 Language 设置、应用管理（桌面应用与系统服务、按应用规则）。同时提供了安装默认预设的 Debian 扩展包 `glassosd-notify-config`，并完成了 KF6 6.13 / layer-shell-qt 6.3 的构建兼容。

现在需要一份完整 PRD，原因有三点：

- 功能面已经覆盖通知、历史、OSD、主题、规则、门户和打包，单靠 README 已无法作为发布验收和排期的共同基线。
- 现有文档存在滞后：README 与扩展 README 仍把配置视图写成 6 个类别，而当前界面与手册是 7 类；上游 Fedora COPR 包不包含本分支新增功能。发布前需要统一口径。
- 按应用规则、锁屏隐私、门户转发、主题回退等能力互相影响，需要产品级行为不变量来支撑测试与后续改版。

## 3. 目标与关键结果

### 3.1 目标

1. **降低配置门槛**：让用户不打开终端、不写配置文件，就能完成日常通知设置、按应用规则和基础主题调整。
2. **让打扰可预期**：弹窗数量、合并、替换、超时、稍后提醒、勿扰、锁屏和屏幕共享抑制按统一规则运行，既不过度打扰，也不漏掉历史。
3. **让信息可追溯、可操作**：通知中心能按应用整理历史，支持搜索、清空、未读提示和点击回到发送方。
4. **让外观可扩展、可回退**：主题可局部覆盖、即时预览；错误输入不破坏现有主题，不导致界面无样式。
5. **让平台集成可降级**：在 Plasma 之外的合成器和缺少外部工具时，核心通知能力仍可用；依赖不可用处有明确隐藏或替代手段。

### 3.2 关键结果

- **KR-1（首版发布前）**：配置视图 7 个类别全部可打开并编辑；除明确标注重启的字段外，修改保存后无需重启即可在界面和实际行为中生效；所有启动读取字段均有重启提示。
- **KR-2（首版发布前）**：在覆盖默认路径、边界与异常的验收用例集中，弹窗上限与排队、同应用合并、替换、重复抑制、稍后提醒、勿扰、锁屏隐私、屏幕共享抑制的通过率达到 100%。
- **KR-3（首版发布前）**：弹窗、通知中心、配置视图与 OSD 的界面文案在 en 和 zh_CN 下均可完整操作；配置视图 7 类与按应用设置 7 项的术语在两种语言下保持一致，未翻译字符串为 0。

## 4. 目标用户与干系人

### 4.1 目标用户细分

首版聚焦 3 类用户，按要完成的任务划分：

| 细分 | 要完成的任务 | 当前折中方案 | 首版对应能力 |
| --- | --- | --- | --- |
| U1 日常 Wayland 桌面用户 | 不错过重要通知，同时不让通知刷屏；随时回看误关的通知 | 一刀切关闭通知，或忍受弹窗堆积；必要时翻日志 | 弹窗数量与队列、合并、替换、稍后提醒、历史与通知中心、勿扰与抑制 |
| U2 不熟悉命令行、偏好中文的普通用户 | 改设置、调主题、处理某个应用的通知，不想手改文件或打开浏览器 | 放弃修改；或照教程改 `~/.config/glassosdrc`、记住 `glassosdctl` | 内置配置视图、应用管理、按应用设置、简体中文界面 |
| U3 主题作者与外观定制者 | 快速选择/切换主题，微调卡片、面板、OSD 的背景、文字颜色、强调色、圆角、字体与字号 | 手改 JSON、重启或反复切换主题看效果；无法预览 | JSON 主题与热重载、组件样式编辑、主题选择与回退、强调色 |

说明：应用开发者和打包者是重要干系人，但不是首版界面功能的直接使用者，列在 4.2。

### 4.2 干系人

| 角色 | 诉求 | 权限 / 限制 | 主要参与点 |
| --- | --- | --- | --- |
| 终端用户 | 通知可控、隐私不泄露、配置简单、界面跟随语言 | 只能操作用户级配置与数据；无法控制合成器能力 | 5.1–5.4 全部需求；7.3 全部行为 |
| 主题作者 | 只写必要键覆盖默认；错误可见可回退；组件样式可在线微调 | 只能改主题文件；内置/只读主题不可改 | 5.4 REQ-40–42；7.3 K 组 |
| 维护者（本分支） | 行为可测、文档与实现一致、不破坏上游已有功能 | 不合并上游；自行维护分支与测试 | 需求优先级、7.6、8、9 |
| 应用与桌面集成方 | 标准通知接口、KDE 扩展、门户与进度接口可预期；不抢焦点 | 无法绕过门户对应用标识的校验 | REQ-01、10、12、45–46；7.4 |
| 打包者与发行版 | 构建依赖明确、系统默认预设可覆盖、可回退 | 系统预设会被用户配置覆盖；上游 COPR 不含本分支功能 | REQ-49–51；9 风险 |
| 翻译与文档贡献者 | 术语统一、两套界面字符串齐全、文档分类一致 | 仅改翻译与文档，不影响运行时行为 | KPI-5；REQ-47；7.6 |

## 5. 需求清单

优先级定义：**P0** 首版必须；**P1** 首版可延后；**P2** 后续版本或不做。行为编号指向 7.3。所有 P0 需求以当前分支已实现能力为基线，验收时应按 7.3 的行为逐条核对。

### 5.1 通知接入与打扰控制

| 需求ID | 用户故事 | 优先级 | 验收标准 | 约束 / 业务规则 | 缺口 |
| --- | --- | --- | --- | --- | --- |
| REQ-01 | 作为应用开发者，我想通过标准通知接口和 KDE 扩展发送通知，以便现有应用无需专门适配即可显示动作、回复与进度。 | P0 | 正确应答 `GetCapabilities`、`GetServerInformation`、`Notify`、`CloseNotification`；动作、内联回复、图标、图片、进度、替换、stack tag、sound、锁屏提示可用；畸形或超限输入不导致崩溃（A1–A3）。 | 同一会话仅一个进程拥有 `org.freedesktop.Notifications`；summary <=1024 字符、body <=64KiB、actions <=8。 | 无 |
| REQ-02 | 作为收到通知的用户，我想弹窗只展示必要信息并按我配置的行数折叠，以便不遮挡屏幕。 | P0 | summary 最多 2 行、body 默认 4 行（1–20 可配）且超出省略；紧急程度只给应用名着色；默认动作不重复成按钮；头部按 `NotifyHeader` 显示（A5–A6）。 | 头项从 icon/appname/time/snooze/settings/close 选择；空列表隐藏整行；snooze 按钮仅在无 stack tag 时显示。 | 无 |
| REQ-03 | 作为用户，我希望同一时间屏幕上不要堆满弹窗。 | P0 | 同时可见不超过 `Limit`；超出进入队列；显示 “+N more” 提示，可关闭提示；弹窗结束后按序补位且动作/回复/进度不丢失（B1–B3）。 | `Limit` 默认 4，0 表示不限，负值按 0；隐藏提示开关不改变队列。 | 无 |
| REQ-04 | 作为用户，我希望同一应用短时间内连续多条通知合并展示。 | P0 | 同一应用在窗口内达到阈值时合并为一张计数卡；阈值 0 关闭合并；带 stack tag 的通知不参与；历史仍逐条记录；Show N more 打开中心并定位该应用（B4–B5）。 | 默认 `CoalesceThreshold=3`、`CoalesceWindowMs=20000ms`；应用识别优先 desktop-entry。 | 无 |
| REQ-05 | 作为用户，我希望更新同一条通知而不是重复弹出；相同内容不应在短时间内反复提醒。 | P0 | `replaces_id` 优先；其次同应用同 stack tag 替换；不同应用同 tag 不替换；内容相同保留倒计时、不同则重新计时；`repeat_window` 内字节级相同不再弹窗但仍写历史（B6–B9）。 | 被替换条目关闭；替换仅限同应用；重复抑制要求 app、summary、body 都相同。 | 无 |
| REQ-06 | 作为用户，我希望通知该消失时消失，而我在看它时不要消失。 | P0 | 默认超时普通 6000ms、低 4000ms、紧急 0（不自动关闭）；发送方 `expire_timeout` 优先；`HoverPause` 默认开启，悬停暂停、移出重新计时；空闲超过阈值不自动过期（B9–B11）。 | `IdleThresholdMs` 默认 120000，0 关闭；`HoverPause=false` 时悬停不影响计时。 | 远程或无输入会话下的空闲检测准确性尚未验证。 |
| REQ-07 | 作为用户，我想把暂时处理不了的通知稍后再看。 | P0 | 无 stack tag 的弹窗显示稍后提醒按钮；点击后按 `SnoozeMinutes`（默认 10）延迟并立即从屏幕移除、写入历史；状态跨重启保留；到期重新走规则、合并与队列（B13）。 | 可按应用/规则覆盖分钟数；稍后提醒仍受静默与锁屏约束。 | 无 |
| REQ-08 | 作为用户，我想直接点击、滑动、关闭通知，或通过动作按钮和内联回复处理它。 | P0 | 左键有默认动作则执行并关闭，否则关闭；中键始终关闭；横向滑动达到阈值关闭，未达阈值回弹；动作按钮、默认动作、内联回复发送后关闭弹窗（C1–C7）。 | 滑动阈值约卡片宽 28% 或速度 >600；回复输入聚焦时禁用横向滑动；关闭未知 id 不报错。 | 无 |
| REQ-09 | 作为用户，我希望通过声音区分通知类型，但不要被连续提示音轰炸。 | P0 | 按 category 映射优先、再按 urgency；低优先级静音；规则 `sound` 可覆盖为音效名/路径/none；文件不存在只记日志；突发通知只响一次；静默时不响（C8–C10）。 | 仅使用规范中存在的音效名；播放器按 canberra-gtk-play -> paplay -> pw-play 回退。 | 无 |
| REQ-10 | 作为用户，我希望在专注、演示或录屏时不被通知打扰。 | P0 | DoNotDisturb 持久跨登录；Inhibit 归属发起方并在其崩溃后自动释放；`QuietWhileBusy` 默认关闭；三源独立；静默仍写历史且不响；屏幕共享/录制通过 Inhibit 自动抑制（D1–D3、D7）。 | 静默来源包括 DoNotDisturb、Inhibit、QuietWhileBusy；屏幕共享抑制不额外提供设置。 | 不声明 Inhibit 的共享/录制方式无法被感知；每源需单独验收。 |
| REQ-11 | 作为用户，我希望锁屏时敏感通知被隐藏内容或完全不显示。 | P0 | `show`/`hide-content`/`hide` 三模式；应用自带锁屏提示优先于全局；hide-content 解锁后无需重发即显示；hide 模式下锁屏时移除已显示弹窗；无 ScreenSaver 服务时按未锁处理并记日志（D4–D6）。 | 锁屏状态来自 `org.freedesktop.ScreenSaver`；全局与应用提示并存时应用优先。 | 裸 wlroots 无 ScreenSaver 服务时无法观测锁屏，内容可能按未锁显示。 |
| REQ-12 | 作为用户，我想在桌面直接看到文件任务与应用任务的进度，而不是去任务栏寻找。 | P0 | `JobProgress` 监听 `org.kde.JobViewServer` 显示 KIO 任务卡（做什么、在哪、哪个文件、完成量、速度、剩余时间、结果与总计）；进行中原地替换；完成显示结果；瞬间完成/取消/跳过不出卡；用户关闭后任务继续不再出现；只读（L5–L7）。 | 依赖 `plasmashell` 回传暂停/取消命令；不影响 Plasma 任务栏进度；关闭只影响 glassosd 自身；`AppProgress` 依赖 `JobProgress`。 | Flatpak 门户无进度数值，只能显示不确定进度；KIO 任务的暂停/取消不在本产品范围。 |

### 5.2 历史、控制中心与 OSD

| 需求ID | 用户故事 | 优先级 | 验收标准 | 约束 / 业务规则 | 缺口 |
| --- | --- | --- | --- | --- | --- |
| REQ-13 | 作为用户，我想回看没看到或被误关的通知，重启后也不要丢。 | P0 | 通知到达先写历史（`history_ignore` 除外）；相同内容合并为计数，内容变化分开；容量默认 200 且至少 1，超出裁剪最旧；`history.json` 原子写；损坏文件另存备份；重启载入并预留最大 id（E1–E5）。 | 历史按应用保留；替换同应用条目而非重复追加。 | 无 |
| REQ-14 | 作为用户，我想在通知中心按应用查看、折叠和整理通知。 | P0 | 按应用分组；组大小达到 `AutoCollapseOver`（默认 3）自动折叠；用户显式展开/折叠跨重建保留；单条不显示组头；Show N more 或组内按钮可进入该应用视图（E6–E8）。 | 组标题含应用图标/计数/设置入口；Show all 清除钻取过滤；打开中心重置搜索与分组过滤，并恢复 always_collapsed 折叠。 | “Widgets 不含 notifications”时的旧语义仍需验收确认（见 7.6）。 |
| REQ-15 | 作为用户，我想在通知中心按应用名、标题或正文搜索通知。 | P0 | 输入即搜，大小写不敏感，范围含 app/summary/body；搜索清除按应用钻取过滤；无结果显示对应文案；Escape 先清空搜索再关闭；`glassosdctl search text` 打开中心并带入搜索词（E6–E7）。 | 打开和关闭中心时重置搜索；搜索不修改历史存储。 | 无 |
| REQ-16 | 作为用户，我想点击历史通知回到原应用，或在不想保留时一次清空。 | P0 | 点击条目激活发送方（发送方仍存活或有桌面入口时）；无可用入口时保持只读、不崩溃；Clear 清空全部历史，历史为空时按钮禁用（E11–E12）。 | 点击历史不删除条目；发送方已退出且无桌面入口时仅可查看。 | 无 |
| REQ-17 | 作为用户，我想知道有未读通知，并可在托盘中看到标记。 | P0 | 中心打开期间新到通知不计未读；关闭后新到计未读；打开中心清零；托盘图标显示标记，计数在 tooltip；`glassosdctl badge on/off` 可开关（E10、E13）。 | 托盘图标依赖 StatusNotifierItem 宿主（如 waybar）。 | 无 SNI 宿主时不显示托盘图标与标记。 |
| REQ-18 | 作为用户，我希望通知中心打开时可用键盘关闭，隐藏时不要吞掉全局快捷键。 | P0 | 打开时取得键盘焦点，Escape 关闭（配置视图打开时优先返回列表）；点击面板外或失焦关闭；隐藏时释放键盘焦点与全局快捷键（E9）。 | 弹窗和 OSD 从不抢焦点；中心仅在打开时抓键盘。 | 完整 Tab 遍历与屏幕阅读器支持未覆盖，见 REQ-52。 |
| REQ-19 | 作为音乐用户，我想在控制中心直接看到并控制当前播放器。 | P0 | 总线存在播放器时显示专辑图、标题、艺人、播放/暂停、上一首/下一首；无播放器时隐藏；专辑图缺失回退通用图标；播放器变化异步生效（F1）。 | 基于 MPRIS 提供的播放器；仅显示有有效所有者（NameOwner）的播放器。 | 无 |
| REQ-20 | 作为用户，我想在控制中心拖动音量/亮度滑块并切换静音。 | P0 | 音量用 `wpctl`，回退 `pactl`；点图标切换静音；亮度用 `brightnessctl`，不可用时隐藏；仅中心打开时轮询；拖动中乐观更新、最终只提交最后值并丢弃旧回读（F2–F3）。 | 无对应工具时返回不可用并隐藏控件，不影响其他组件。 | 无 |
| REQ-21 | 作为用户，我想用快捷按钮开关 Wi-Fi、蓝牙、勿扰、电源模式等。 | P0 | 读取 `[Button <name>]` 的 Icon/Label/Span/Tooltip/Order/Command/Action；内置 toggle 动作可用；Action 与 Command 并存时使用 Action；开关显示实时状态；关电源省电后恢复先前 profile，没有则 balanced（F4–F6）。 | 内置 toggle 依赖 `nmcli`、`rfkill`、`power-profiles-daemon`；失败保留上次值，未知状态显示为关。 | 无 |
| REQ-22 | 作为用户，我想控制中心按我的顺序显示小组件，并可关闭不需要的组件。 | P0 | 按 `Widgets` 顺序显示 title、mpris、search、notifications、volume、dnd、backlight、buttons-grid；未列出的不构建；未知名称忽略并警告；`buttons-grid` 无可用按钮时无内容；backlight 无工具时隐藏（F7–F8）。 | 特殊兼容：`Widgets` 不含 notifications 时采用旧语义（内置顺序过滤并保留 title/notifications）；需验收确认。 | 旧语义保留到何时待确认。 |
| REQ-23 | 作为用户，我希望音量、亮度、Wi-Fi 等变化时看到屏幕显示（OSD）。 | P0 | Plasma 通过 `org.kde.osdService` 自动驱动；命令行 `glassosdctl osd volume/mic/brightness/text` 可触发；非 Plasma 可将媒体键绑定到 CLI；覆盖音量、麦克风、亮度、键盘背光、触摸板、Wi-Fi、蓝牙、电源模式等（G1）。 | 非 Plasma 无自动 OSD 驱动协议；需要用户或桌面环境自行绑定快捷键。 | 非 Plasma 环境缺少通用自动触发协议。 |
| REQ-24 | 作为用户，我希望 OSD 自动消失、不挡住我正在输入的内容。 | P0 | 约 1.8 秒后自动隐藏；连续更新重置计时并刷新内容；显示文本/进度/分段；无键盘焦点、不抓输入（G2–G4）。 | 更新包括 `showProgress` 与 `showText`。 | 无 |
| REQ-25 | 作为用户，我希望 OSD 的位置、宽度、图标和样式符合我的主题。 | P0 | 位置支持 top/centre/bottom；宽度与弹窗共享 `NotifyWidth`；`OsdIcon` 默认开启；`IconStyle` 为 own/theme，缺少等价图标时保留内置；支持连续条与分段样式（G4）。 | `LevelStyle` 默认 segmented，`LevelSegments` 默认 16；图标不可替换项（Fn Lock、键盘背光、蓝牙、麦克风静音对）保留内置。 | 无 |
| REQ-26 | 作为用户，我希望大小写锁定、数字锁定和 Fn 锁定有清楚提示，并能选择是否播放提示音。 | P0 | Caps/Num 变化通过 KWin `org_kde_kwin_keystate` 显示 OSD，锁定时标签/芯片用强调色填充；Fn 锁定由 OSD 服务驱动；非 KWin 会话可用 `glassosdctl osd text` 自行绑定；`[Sounds] Osd` 默认关闭，开启后音量/亮度反馈声音使用 `audio-volume-change`，一连串调整只响一次且使用最终音量（G5–G7）。 | 自动 Caps/Num 提示仅 KWin；启用 OSD 声音时不应与 Plasma 自带反馈重复；连续更新约 40ms 间隔，静默约 1/3 秒后响一次。 | 非 KWin 合成器的锁键自动观测未实现；需确认是否作为后续能力。 |

### 5.3 配置视图、应用管理与规则

| 需求ID | 用户故事 | 优先级 | 验收标准 | 约束 / 业务规则 | 缺口 |
| --- | --- | --- | --- | --- | --- |
| REQ-27 | 作为用户，我想在通知中心直接打开设置，而不用另装设置程序或打开浏览器。 | P0 | 点击 Configure 在内置覆盖层打开配置视图；进入时重读配置；左侧 7 个类别、右侧可滚动内容；顶部有 Test、Restart、Back、标题、保存提示与错误条；Back 返回通知列表；重新打开默认回到通知列表（H1–H3）。 | 配置视图是通知中心内覆盖层，不是独立窗口；Escape 优先从配置返回列表。 | README 与扩展 README 仍写 6 类，需在发布前同步为 7 类。 |
| REQ-28 | 作为用户，我想在界面里看到并修改常用的显示、超时、分组、隐私、主题和应用管理设置。 | P0 | 7 类字段均可查看/编辑：基本显示、面板配置、弹窗与超时、分组与空闲、隐私与集成、主题、应用管理；范围与枚举按 H3–H10；Language 默认 system；DoNotDisturb 不在配置视图（H3–H10、H16）。 | 缺失键以默认值显示；DoNotDisturb 由守护进程作为运行时状态持久化。 | 无 |
| REQ-29 | 作为用户，我希望修改立即保存且错误输入不会破坏现有配置。 | P0 | 修改单键立即写入；保留其他组与键；文件缺失时创建；非法值拒绝且不写盘，字段回退为已存值并在顶部/字段附近显示错误；只读文件失败保留原值并报错；写入前重读（H11）。 | 只管理 `~/.config/glassosdrc` 中自身键；错误提示持续到下一次有效编辑。 | 无 |
| REQ-30 | 作为用户，我想知道哪些设置立刻生效、哪些需要重启。 | P0 | 非重启字段保存后即时生效并反映在界面；Language 在 KF6 >=6.8 即时生效、低于 6.8 标注重启；JobProgress、AppProgress、Portal 标注重启；AppProgress 仅在 JobProgress 开启时有意义；CLI 与界面保存结果一致（H4、H8、N5）。 | 启动时读取：Modules、Blur、JobProgress、AppProgress、Portal；KF6 <6.8 时 Language 也需重启。 | KF6 <6.8 环境下语言切换体验受限，需在依赖/发布说明中明确。 |
| REQ-31 | 作为用户，我想拖动弹窗或通知中心的内边来调整宽度，并随时恢复默认。 | P0 | `NotifyWidth` 范围 240–900px，默认 380；拖动时实时预览，释放时保存并重载；保存失败回退；Reset 恢复 380；弹窗与中心共享宽度（H12）。 | 值写入 `[Appearance]`；旧 `historyWidth`/`centreWidth` 已废弃，不得作为新配置来源。 | 无 |
| REQ-32 | 作为用户，我想测试通知效果，并在改完设置后重启服务。 | P0 | Test 使用当前弹窗设置发一条演示通知；Restart 经 systemctl 重启用户服务，期间显示 “Restarting…”，失败后按钮恢复可点；Back 返回通知列表（H13–H15）。 | 重启失败不得把界面留在不可操作状态；重启过程中不得重复触发。 | 无 |
| REQ-33 | 作为用户，我想在应用管理里看到所有桌面应用和系统服务，并识别它们。 | P0 | 扫描 XDG desktop entry：可见 `Type=Application` 为应用；`NoDisplay=true` 为系统服务；`Hidden=true` 忽略；运行中且无桌面条目的 systemd 用户服务补入系统服务；应用排在系统服务上方；条目含 name/id/detail/icon；Refresh 异步且旧结果不覆盖新结果；空态与刷新中状态有提示（I1–I3）。 | 应用图标可从主题解析；列表分组为“应用”和“系统服务”。 | 扫描失败时的列表保留与错误提示未定义，需在实现/验收中确认。 |
| REQ-34 | 作为用户，我想对某个应用静音、忽略、设置不自动过期、始终折叠或调整稍后提醒时间。 | P0 | 7 项设置：Enabled、Ignored、AlwaysCollapsed、Timeout、TimeoutLow、TimeoutCritical、SnoozeMinutes；Mute -> `skip_display`，Ignore -> `history_ignore + skip_display`，Never expire -> `timeout=0`，Always collapsed -> `always_collapsed`；写入 `[Rule app-<id>]`；Ignored 时 Enabled 锁定并显示 “Held off while this app is ignored”（I4–I7）。 | 组名 `app-<id>`；默认值和校验复用全局配置；保存后即时刷新 revision，并与 CLI 写入同一文件。 | 取消 Ignore 后 Enabled 是否恢复忽略前的值，行为待确认。 |
| REQ-35 | 作为用户，我想在应用详情页集中查看该应用的设置说明并返回列表。 | P0 | 应用管理详情显示 7 项设置及控件；保存、错误提示和写入规则与按应用设置一致；提供 Back to list（I8）。 | 详情页与按应用面板操作同一规则组。 | 无 |
| REQ-36 | 作为高级用户，我想用 glob 规则匹配应用、标题、正文、类别、桌面入口和紧急程度。 | P0 | `[Rule <name>]` 匹配 appname/summary/body/category/desktop_entry/match_urgency/focus；glob 非正则；未设置项为通配；所有已设置条件均需匹配；不区分大小写；按规则名典序应用，后规则细化前规则；与文件位置无关（J1–J3、J9）。 | 规则建议用 10-/20-/30- 前缀排序；加载结果确定。 | 无 |
| REQ-37 | 作为高级用户，我想用规则设置 stack tag、超时、紧急程度、隐藏、历史忽略、声音、焦点、命令、稍后提醒和重复窗口。 | P0 | 支持 `set_stack_tag`、`timeout`、`set_urgency`、`skip_display`、`history_ignore`、`always_collapsed`、`sound`、`focus`、`run`、`snooze`、`repeat_window`；`skip_display` 为三态，false 可恢复显示；带 `focus=` 的规则仅在对应模式激活（J2–J5）。 | 不支持 shell 占位符式 `run`；动作效果按规则应用顺序叠加。 | 无 |
| REQ-38 | 作为高级用户，我想在通知到达时运行本机命令，同时不能让通知正文被当作 shell 代码执行。 | P0 | `run=` 按参数拆分后直接执行，不经过 shell；占位符 `%a/%s/%b/%c/%u/%i` 与 `GLASSOSD_*` 环境变量提供字段；管道/重定向须显式 `sh -c` 并从环境变量读取（J6）。 | 通知文本可能包含恶意内容，禁止把占位符拼进 shell 字符串。 | 用户自行写 `sh -c` 并拼接文本时仍可能引入注入；需要对规则作者给出文档警示。 |
| REQ-39 | 作为高级用户，我想按专注模式允许或屏蔽指定应用的通知，并让模式规则拥有最终决定权。 | P0 | `[Focus <name>]` 的 Allow/Block 用逗号列表；`Focus` 键指定当前模式；名称同时匹配 appname 与 desktop-entry；Allow 静默列表之外的通知，Block 静默列表内的通知；静默仍写历史；焦点规则追加在手写规则之后并拥有最终决定权（J7–J8）。 | Allow/Block 不能与手写规则同时声明冲突时，以焦点模式为最终裁决；CLI 提供 focus/focus-set/focus-del。 | 无 |

### 5.4 主题、集成、国际化与运行

| 需求ID | 用户故事 | 优先级 | 验收标准 | 约束 / 业务规则 | 缺口 |
| --- | --- | --- | --- | --- | --- |
| REQ-40 | 作为主题作者，我想只写需要覆盖的 JSON 键，让其余样式继承内置主题。 | P0 | 主题只覆盖声明键，其余回退内置；支持 `@` 引用与颜色格式；Scale 0.6–2.0、FontSize 6–32（0/auto）；无效文件报告字节偏移并回退搜索路径下的下一个主题，不出现无样式启动；保存后热重载（K1–K2）。 | 主题为 JSON，不是 CSS；完整键表见 `man/glassosdrc.5` 与工程内置主题。 | 无 |
| REQ-41 | 作为用户，我想在界面中选择浅色/深色、主题文件和强调色，并看到即时效果。 | P0 | 配色方案 dark/light 可切换；ThemeFile 选中即生效；列出内置默认与搜索路径中的主题；当前配置为搜索路径外的绝对路径时显示警告；强调色有预设/自定义/跟随主题，对比度不足时自动加深（K3–K4）。 | 搜索顺序：`~/.config/glassosd/themes` > `~/.local/share/glassosd/themes` > `/usr/share/glassosd/themes`；CLI 提供 themes/theme-file/edit-theme。 | 无 |
| REQ-42 | 作为主题作者，我想在界面中微调卡片、面板、OSD 背景、文字颜色、强调色、圆角、字体与字号，并在保存后立即看到效果。 | P0 | 仅当选中可写的自定义主题时启用组件样式编辑；8 个字段为 card.background、panel.background、osd.background、accent、text.primary、radius.card、font.family、font.size；支持颜色格式或 `@` 引用；保存即重载；只写所选文件并保留嵌套结构；内置、缺失、只读主题禁用并提示；非法值不写盘（K5）。 | radius 与字号按界面范围校验（0–512）；不改动其他主题文件。 | 无 |
| REQ-43 | 作为用户，我想通过缩放、字号、正文行数等设置改善可读性。 | P0 | Scale 与 FontSize 生效；BodyLines 默认 4、CentreBodyLines 默认 3，范围 1–20；中英文与 CJK 内容正常显示；如字体配置缺失则回退（K6、K8）。 | FontSize=0/auto 时由 Scale 推导；Scale 叠加在显示缩放上而不是替换系统缩放。 | 未定义专门的无障碍对比度/字号合规指标，详见 REQ-52 与 7.6。 |
| REQ-44 | 作为多屏用户，我想弹窗、OSD 和中心出现在我指定的屏幕和位置，并且不挡住已有面板。 | P0 | 支持六锚点、X/Y 边距（0–2000）、额外偏移；自动避让其他窗口的独占区；堆叠背离锚点增长、最新靠近锚点；Output 默认 current，可指定 primary/连接器名；NotifyOutput/OsdOutput/CentreOutput 可分别覆盖；未连接时回退并警告；改屏下次出现生效（K10–K12）。 | 已显示内容不随改屏移动；不占用独占区，但尊重其他程序声明的独占区。 | 无 |
| REQ-45 | 作为 Flatpak 用户，我希望通过 xdg-desktop-portal 发来的通知也能正常工作，且门户不会卡住。 | P0 | 始终应答 portal；当 glassosd 拥有通知总线名且 Portal 开启时直接处理门户通知，接口版本 2，保留 sound/category/markup/显示提示/回复按钮；否则中继到当前守护进程，版本 1，不丢消息；支持门户锁屏提示（L1–L3）。 | 门户路由由 `portals.conf` 决定；修改路由后需重启 glassosd 再重启 portal；Portal 默认 true 且启动读取。 | 路由配置依赖 `glassosd-setup` 或手动修改；没有自动全局修复。 |
| REQ-46 | 作为用户，我希望门户通知与普通通知的 ID 不冲突，重复更新同一条通知而不是叠加。 | P0 | 门户 ID 与 freedesktop ID 区间隔离；持久历史最大 ID 预留；同一 (app id, string id) 原地替换；不同 app 同 id 独立；空 id 拒绝；移除他人通知无操作；Flatpak 无 value 进度时显示不确定进度（L3–L4）。 | 门户校验 app id，desktop-entry 不可伪造；替换需同应用身份。 | Flatpak 下载进度没有百分比数值。 |
| REQ-47 | 作为中文用户，我希望界面使用简体中文，并可随时切回英文或跟随系统。 | P0 | Language 支持 system/en/zh_CN；弹窗、通知中心、配置视图、OSD/托盘等界面文案在 en 与 zh_CN 下可用；应用发送的通知正文不翻译；KF6 >=6.8 即时切换，低于 6.8 标注重启；默认 system（M1–M4）。 | 翻译文件位于 `po/en`、`po/zh_CN`；CLI 帮助不承诺本地化。 | CLI 帮助本地化未保证；翻译完整度需发布前核对。 |
| REQ-48 | 作为高级用户，我想用 `glassosdctl` 读写设置、触发动作并查看状态。 | P0 | 所有命令经 `org.glassosd.Control` D-Bus；支持 status/version/get/set/restart/log、dnd、history、dismiss、search、snooze、snoozed、badge、test、export/import、rules/focus、lockscreen、quiet-while-busy、osd、theme、position、output、widgets、header、osd-icon、module、sound 等；无参数读当前值；修改热生效（启动键除外）（N1–N3）。 | 非法参数报错且不改状态；需重启的命令要输出明确提示。 | 无 |
| REQ-49 | 作为用户，我希望配置和数据存放位置稳定，重启后能恢复历史和稍后提醒，配置损坏时不丢数据。 | P0 | 配置存于 `~/.config/glassosdrc`（KConfig INI），使用 `[Notifications]`、`[Appearance]`、`[Modules]`、`[Sounds]`、`[Rule <name>]`、`[Focus <name>]`、`[Button <name>]`；用户配置覆盖 `/etc/xdg` 预设与内置默认；历史与稍后提醒存于 `~/.local/share/glassosd/history.json`、`snoozed.json`；原子写；损坏文件另存备份（N4–N6）。 | 缺失键采用默认值；写单键前重读；不以其他守护进程的配置为输入。 | 无 |
| REQ-50 | 作为用户，我想关闭不需要的模块，并能备份/恢复整套配置。 | P0 | notifications、centre、osd、lockkeys 可独立关闭，关闭后不构造对应服务/界面/监听，重启生效（配置或 `glassosdctl module`）；`export [file] [--with-history]` 导出配置、规则、焦点、按钮、主题，默认不含历史/稍后提醒；`import` 先备份现有配置，导入后需重启（N7–N9）。 | 模块开关启动读取；导入前必须自动备份。 | 导出/导入仅 CLI，暂无图形界面。 |
| REQ-51 | 作为打包者，我希望系统默认预设可安装且不覆盖用户设置，并清楚本分支的构建要求。 | P0 | Debian 扩展包 `glassosd-notify-config` 安装 `/etc/xdg/glassosdrc` 的 `[Notifications]` 默认预设（20 个键，不含 Language/DoNotDisturb）；`~/.config` 覆盖系统预设；源码可在 KF6 6.13 / layer-shell-qt 6.3 兼容基线上构建；`glassosd-setup` 提供引导并支持 `--undo`（N10、7.4）。 | 上游 Fedora COPR 包不含本分支功能；需要从源码构建或由本分支另行打包。 | 本分支的发布渠道、版本号与发布时间未定。 |
| REQ-52 | 作为依赖键盘或屏幕阅读器的用户，我想不用鼠标完成通知中心与配置视图的操作。 | P1 | 所有可交互控件可通过 Tab 聚焦并有可见焦点；可键盘打开/关闭中心、切换配置分类、编辑并保存字段；可访问名称与状态可被屏幕阅读器朗读（O7）。 | 首版现有实现仅覆盖 Escape、Enter/Return、文字输入与指针操作；新增不得破坏“弹窗和 OSD 不抢焦点”的规则。 | 完整键盘遍历、可访问名称与屏幕阅读器支持尚未实现；首版不包含。 |

## 6. 价值主张

### 6.1 细分一：日常 Wayland 桌面用户（U1）

- **谁**：在 Plasma、Hyprland、sway、river、Wayfire、labwc 等 Wayland 桌面中使用 IM、邮件、下载和系统通知的日常用户。
- **为什么**：他们需要及时看到重要通知，但连续消息、长时间停留的弹窗、锁屏泄露和录屏打扰会消耗注意力；同时，误关或没看到的消息需要能找回来。
- **之前怎么做**：一刀切关闭全部通知；忍着弹窗堆积；或者换用其他通知守护进程并手写配置/规则，通知历史与 OSD 仍分散在不同组件。
- **我们怎么做**：提供弹窗上限与队列、同应用合并、替换与重复抑制、悬停/空闲/稍后提醒；用勿扰、主动抑制、锁屏隐私和屏幕共享抑制控制打扰；用通知中心统一回看、搜索与清空；按应用规则把控制落到单个应用。
- **做成之后**：常见场景下通知可预期地出现、静默、排队或稍后再来；用户不需要在“全开”和“全关”之间选择，也能在中心回看错过的信息。
- **替代方案**：关闭通知；使用其他通知守护进程配合手写规则/脚本；或接受默认桌面通知而无法按应用精细设置。

### 6.2 细分二：不熟悉命令行、偏好中文的普通用户（U2）

- **谁**：已经使用 Wayland 桌面、希望调整通知行为但不愿意编辑配置文件、记住命令或打开浏览器设置页的用户，包括中文用户。
- **为什么**：现有能力大多通过配置文件、CLI 或独立设置程序提供，改错后没有即时反馈，容易放弃；部分用户还需要在中文界面下理解按应用规则、主题和隐私设置。
- **之前怎么做**：照教程改 `~/.config/glassosdrc` 并重启；使用 CLI 逐项试探；或干脆不改，忍受不合适的行为。
- **我们怎么做**：在通知中心内置配置视图，将常用字段按 7 类组织；提供 Test、Restart、Back；保存单键并即时校验；提供应用管理与 7 项按应用设置；界面支持英文与简体中文，默认跟随系统。
- **做成之后**：用户从 Configure 入口即可看到当前值和说明，4 次点击内完成一次按应用设置；错误输入有提示且不会破坏已有配置；界面语言与系统一致。
- **替代方案**：命令行/配置文件；独立设置程序；浏览器配置页（本分支未提供）。

### 6.3 细分三：主题作者与外观定制者（U3）

- **谁**：希望让通知、面板和 OSD 与桌面整体风格一致，或为社区制作并分享 glassosd 主题的作者与高级用户。
- **为什么**：外观调整需要反复修改 JSON、切换主题、观察效果；JSON 写错还可能导致界面失去样式，影响正常使用。
- **之前怎么做**：手改主题 JSON 文件并重载/重启；反复切换主题预览；用 `glassosdctl edit-theme` 复制并打开文件。
- **我们怎么做**：保留只写必要覆盖键的 JSON 主题与 `@` 引用；支持热重载；在配置视图内提供主题选择、浅/深色、强调色和 8 个组件样式字段；写错时给出错误并拒绝落盘，损坏主题回退到下一个可用主题。
- **做成之后**：常规调整可在界面内即时预览并保存到选中的自定义主题文件，不必改其他主题；配置错误不会使界面无样式。
- **替代方案**：直接编辑 JSON 并重启；或切换到完全不同的主题，放弃精细覆盖。

### 6.4 价值主张陈述

对希望通知“不打扰但不漏掉”的 Wayland 用户，glassosd 用可控弹窗、可回看的历史和可降级的桌面集成，把通知变成可管理的信息流；对不愿改文件或使用命令行的用户和主题作者，它把设置、按应用规则、主题微调和中英切换放进通知中心，让个性化与隐私控制不必以手写配置为代价。

## 7. 解决方案与功能规格

### 7.1 关键流程与原型

**Figma：未提供。** 当前仓库有 `screenshots/` 中的界面截图，可作为现有视觉参考；没有可点击原型。以下流程描述用户可见路径，具体边界、异常与不变量以 7.3 为准。

**流程一：一条通知从到达到离开**

1. 应用经 `org.freedesktop.Notifications` 或 xdg-desktop-portal 发送通知；glassosd 校验字段并解析应用身份。
2. 按规则名典序应用 `[Rule]` 与当前 `[Focus]` 模式的规则；`history_ignore` 的通知不记历史，其余先写入历史（重复内容合并为计数）。
3. 判断锁屏隐私、勿扰、主动抑制、`QuietWhileBusy` 与重复窗口；需要静默的来源不弹窗且不播声音，但已写入历史的条目保留。
4. 需要显示时，优先按 `replaces_id` 替换；否则同应用同 stack tag 替换、同应用达到阈值合并，或进入/离开队列。队列超出 `Limit` 时显示 “+N more”。
5. 弹窗按超时、悬停和空闲规则消失；用户点击卡片、动作按钮、内联回复、关闭按钮或滑动处理它。默认动作触发发送方，并关闭弹窗。
6. 用户选择稍后提醒时，弹窗立即移除、记录保留，到期后重新按规则、合并与队列流程显示；其余通知保留在通知中心，直到被清空或容量裁剪。

**流程二：修改一项设置**

1. 用户点击通知中心 Configure，进入配置视图；视图重新读取当前配置，显示 7 个类别。
2. 用户选择类别并修改字段；输入过程中不落盘，输入框按范围与类型校验。
3. 合法值立即以单键写入 `~/.config/glassosdrc`；非法值被拒绝，显示错误并回退到已存值。
4. 视图即时刷新；不需要重启的字段立即作用于界面和行为，启动读取字段显示重启标记。
5. Test 用当前弹窗设置发演示通知；Restart 重启用户服务；Back 返回通知列表。

**流程三：为某个应用设置通知行为**

1. 用户从弹窗设置按钮、通知中心分组设置入口，或 Configure -> Application management 进入应用。
2. 应用列表先显示“应用”，再显示“系统服务”；条目显示名称、标识、说明与可解析图标。
3. 进入应用后显示 7 项：Enabled、Ignored、AlwaysCollapsed、Timeout、TimeoutLow、TimeoutCritical、SnoozeMinutes。
4. 修改即时写入 `[Rule app-<id>]`；Ignored 使 Enabled 锁定并提示；下次通知到达即按新规则执行。
5. Back to list 返回列表；保存错误显示在界面顶部/字段附近，且不覆盖原值。

**流程四：OSD 与锁键提示**

1. Plasma 通过 `org.kde.osdService` 发出音量/亮度等变化，或用户/会话调用 `glassosdctl osd volume/mic/brightness/text`；KWin 会话的 Caps/Num 变化由 `org_kde_kwin_keystate` 驱动。
2. OSD 按配置的位置、宽度、图标与样式显示，不获取键盘焦点。
3. 约 1.8 秒后自动隐藏；连续变化刷新内容并重置计时。
4. 如果启用了 OSD 反馈音，一连串调整在结束后播放一次提示音（使用最终音量）；未启用时不发声。

**流程五：门户通知、任务进度与屏幕共享**

1. 应用经 xdg-desktop-portal 发通知；若 glassosd 拥有通知总线名且 Portal 开启，则直接以门户接口版本 2 处理；否则中继给当前通知守护进程，版本 1。
2. KIO 任务经 `org.kde.JobViewServer` 显示进度卡；任务进行中同一张卡更新，完成时显示结果；Unity LauncherEntry 进度卡覆盖没有 KDE 任务的应用。
3. 屏幕共享/录制开始时，相关组件通过通知 inhibit 声明抑制；通知静默但不丢历史，抑制结束后恢复。

### 7.2 关键功能

- **标准通知接入**：实现 `org.freedesktop.Notifications` 与 KDE 扩展，支持动作、内联回复、进度、替换、图片、图标和锁屏提示；对畸形/超限输入做边界保护。
- **弹窗调度**：数量上限与队列、同应用合并、替换与重复窗口、按紧急程度的超时、悬停暂停、空闲暂停、稍后提醒和全部关闭。
- **打扰与隐私**：勿扰、主动抑制、忙碌时静默、锁屏三模式、应用级锁屏提示、屏幕共享抑制；所有静默来源独立并保留历史。
- **历史与通知中心**：按应用分组、自动折叠、按应用钻取、搜索、未读与托盘标记、清空、持久化与损坏恢复；历史可点击激活发送方。
- **控制中心小组件**：MPRIS、音量与亮度、勿扰行、可配置按钮网格、title/notifications 等组件按顺序编排，组件缺依赖时隐藏或降级。
- **OSD**：音量、麦克风、亮度、键盘背光、触摸板、网络/蓝牙/电源模式等反馈，以及锁键提示；约 1.8 秒自动隐藏，无键盘焦点。
- **内置配置视图**：通知中心内的 7 类设置面板，覆盖基本显示、面板配置、弹窗与超时、分组与空闲、隐私与集成、主题、应用管理。
- **应用管理与按应用设置**：从 XDG desktop entry 与运行中的 systemd 用户服务构建列表；提供 7 项按应用设置，并写入统一规则组。
- **规则与焦点模式**：glob 规则按名典序细化，支持隐藏、历史忽略、超时、stack tag、紧急程度、声音、焦点、命令、稍后提醒和重复窗口；焦点模式可覆盖手写规则。
- **主题与多语言**：JSON 局部覆盖主题、热重载、损坏回退、主题/强调色/组件样式编辑；英文与简体中文界面。
- **门户与任务进度**：避免门户 25 秒卡顿；门户通知直连或中继；KIO 任务与 Unity LauncherEntry 进度；门户与普通通知 ID 隔离。
- **CLI、配置与打包**：`glassosdctl` 覆盖配置、通知、OSD、主题、规则/焦点、模块与导出导入；KConfig INI 配置、原子数据文件、系统默认预设与兼容构建基线。

### 7.3 功能行为与验收标准

以下编号为可独立验收的用户视角行为不变量。每条按“默认路径—状态切换—输入响应—空/错/加载/取消—边界”覆盖；标有“**待确认：**”的条目按 7.6 处理。除特别说明外，静音均指不弹窗、不播放声音；保留历史指进入通知中心。

#### A. 通知接入与展示

- **A1** 应用经 `org.freedesktop.Notifications` 发来的通知必须被正确应答：`Notify` 返回有效 id，`CloseNotification` 关闭对应通知（同应用范围），`GetCapabilities` 与 `GetServerInformation` 返回可解析结果；同一会话只有当前守护进程显示这些通知。
- **A2** 支持 KDE 扩展：动作及动作图标、内联回复（`inline-reply`）、激活令牌、`sound`、`desktop_entry`、`category`、图片 hints、进度 value、`replaces_id`、stack tag、锁屏提示与抑制接口；未知或不支持的 hint 被忽略，不阻塞通知显示。
- **A3** 输入上限生效：summary 最多 1024 字符、body 最多 64KiB、动作最多 8 个；超出或格式畸形的输入被截断、丢弃或忽略（按当前实现），不崩溃、不阻塞后续通知；图片按显示需求缩放，超大或畸形图片被拒绝。
- **A4** body 的标记只按白名单渲染，不能执行脚本；不在白名单内或无法解析的标记按纯文本显示，不出现空白内容或错误标签。
- **A5** 默认弹窗展示：图标、应用名、时间、summary（最多 2 行）、body（最多 `Appearance.bodyLines` 行，默认 4，范围 1–20，超出省略）；摘要/正文缺失时不留空行；紧急程度只把应用名用于警示色；有 `progress` 时显示 0–100 进度；动作按钮按发送方顺序出现在分段行；默认动作不重复成按钮；带内联回复时显示输入框与发送按钮。
- **A6** 头部严格按 `NotifyHeader` 配置显示控件及顺序，可选值为 icon、appname、time、snooze、settings、close；未设置时显示全部，设为空列表时隐藏整行；snooze 按钮仅在 stack tag 为空时显示；settings 按钮打开通知中心并进入该应用设置视图。
- **A7** 应用图标按发送方提供的图标/桌面条目解析；解析失败时显示通用占位，不出现破图；点击默认动作时使用发送方激活令牌激活原窗口，glassosd 自身不抢键盘焦点。

#### B. 显示调度、替换与稍后提醒

- **B1** 同时显示的弹窗数量不超过 `Limit`；`Limit` 默认 4，0 表示不限，负值按 0 处理；超出的通知进入队列，不堆叠显示。
- **B2** 队列非空且 `IndicateHidden` 为真（默认）时显示 “+N more”；N 为当前隐藏条数，隐藏条数每次变化都更新；`IndicateHidden=false` 时不显示提示，但不改变队列。
- **B3** 弹窗关闭或过期后，队列中的通知按到达顺序补位；补位保留原动作、内联回复、进度与发送方信息；正在显示的通知被替换时按替换结果处理，不重复占用队列。
- **B4** 同一应用在 `CoalesceWindowMs`（默认 20000ms）内到达达到 `CoalesceThreshold`（默认 3）条时合并为一张带计数的卡；应用识别优先 `desktop_entry`；阈值 0 关闭合并；带 stack tag 的通知不参与合并；合并卡随新通知原地更新并显示总计数，不额外堆叠；历史仍逐条记录；Show N more 打开中心并定位到该应用。
- **B5** 带 `replaces_id` 的通知优先替换同应用对应通知；替换时原位更新并关闭被替换条目，不产生第二条；目标不存在或 id 无效时作为新通知处理；显式替换优先于 stack tag 替换。
- **B6** 未提供 `replaces_id` 时，同应用且相同 stack tag 的通知可互相替换；不同应用即使 tag 相同也不替换；被替换的通知从屏幕移除。
- **B7** 替换前后展示内容完全相同（应用、summary、body 等）时，保留原倒计时的剩余时间；内容发生变化时，从替换到达时刻重新计时；被替换的通知不重复计入历史。
- **B8** 规则设置 `repeat_window` 后，窗口内同应用、同 summary、同 body 的字节级相同通知不再弹窗且不提示，但仍写历史；任一字段变化后作为新通知弹出；窗口外恢复正常。
- **B9** 默认超时：普通 6000ms、低 4000ms、紧急 0（不自动关闭）；可由全局设置、规则或 CLI 修改；发送方提供 `expire_timeout` 时以其为准（0 表示不自动过期）；超时关闭的通知仍保留历史；`timeout=0` 的通知只能被用户关闭或被 `dismissAll` 清除。
- **B10** `HoverPause` 默认开启：指针位于弹窗上时不自动过期；移出后重新计时，不立即关闭；将其关闭后，悬停不影响计时。
- **B11** 连续 `IdleThresholdMs`（默认 120000ms）无输入后视为离开；离开期间弹窗不自动过期；输入恢复后重新计时；设为 0 关闭空闲检测。
- **B12** 无 stack tag 的通知在弹窗头部显示稍后提醒按钮；`SnoozeMinutes` 默认 10 分钟，可由按应用设置、规则或全局配置覆盖；对带 stack tag 或已进入合并卡的通知不显示该按钮。
- **B13** 点击稍后提醒后，弹窗立即从屏幕移除，通知立即记录/更新到历史；稍后提醒状态跨重启保留；到期时重新进入规则、合并、队列、静默与锁屏流程，不要求发送方重发；同一通知不会被重复显示为两条。
- **B14** 全部关闭会清除当前屏幕上所有弹窗，包括紧急通知和 `timeout=0` 的通知；历史不受影响；随后队列中的通知可继续按顺序补位。
- **B15** 所有关闭、过期、替换与移除操作幂等：关闭未知 id、重复关闭同一 id、或关闭已被替换的 id 不报错，也不影响其他通知。

#### C. 弹窗操作与通知声音

- **C1** 左键点击弹窗主体：存在默认动作时触发 `default` 动作并关闭弹窗；不存在默认动作时仅关闭弹窗；触发动作同时向发送方发送激活信号，并关闭弹窗。
- **C2** 中键点击弹窗始终关闭弹窗，不触发默认动作；关闭按钮关闭对应弹窗；按下与抬起之间不误触发点击。
- **C3** 横向滑动弹窗时卡片跟随指针；释放位置超过卡片宽度的 28% 或速度超过 600 则关闭并滑出；未达阈值则回弹；内联回复输入框聚焦时禁用横向滑动；滑动不与点击互相误触。
- **C4** 动作按钮按发送方顺序显示；默认动作不渲染为按钮；点击动作按钮调用对应 key 并关闭弹窗，同时通知发送方动作已执行；`inline-reply` 不渲染为普通动作按钮。
- **C5** 内联回复：显示输入框与发送按钮（默认占位文案 “Reply…”、按钮 “Send”），支持发送方自定义占位与按钮文案；发送后调用回复动作并关闭弹窗；空回复不发送；发送失败不崩溃。
- **C6** 头部 settings 按钮打开通知中心并定位到该应用、展开该组并显示按应用设置；snooze 按钮按 B12–B13 执行；header 未包含这些按钮时不显示。
- **C7** 用户点击动作或默认动作时，通过发送方提供的激活令牌把焦点交还原窗口；没有任何弹窗或 OSD 获取键盘焦点，也不抢占当前输入。
- **C8** 通知声音按 category 优先映射规范音效名（例如 `im.*` -> message-new-instant、`email.*` -> message、`device.added/removed`、`network.connected/disconnected`、`transfer.complete/error`），再按 urgency（紧急 -> dialog-warning、普通 -> message、低 -> 静音）；只使用规范中存在的名字。
- **C9** 规则 `sound` 可设为规范音效名、文件路径或 `none`；文件不存在时写日志且不打断通知显示，不崩溃；音效在主题中查找；播放器按 `canberra-gtk-play`、`paplay`、`pw-play` 顺序回退。
- **C10** 同一瞬间突发到达的多条通知只播放一次声音；通知被静默（勿扰、主动抑制、忙碌、锁屏隐藏、规则隐藏等）时不播放通知声音。

#### D. 静默、锁屏隐私与屏幕共享

- **D1** `DoNotDisturb` 为持久状态，跨登录保留；可通过 CLI、配置或控制中心按钮切换；开启时新通知静默，但仍写历史（`history_ignore` 除外），已显示的弹窗不被强制清除。
- **D2** `Inhibit` 抑制归属发起方的总线名；至少一个有效抑制者存在时静默新通知；发起方退出或崩溃后其抑制自动释放；全部释放后恢复；抑制与勿扰互不清除对方，且都保留历史。
- **D3** `QuietWhileBusy` 默认关闭；开启后监听 `org.freedesktop.PowerManagement.Inhibit`，在应用声明忙碌时静默新通知（响应可能有数秒延迟）；关闭后不再按忙碌状态静默；静默仍保留历史。
- **D4** 全局锁屏隐私三模式：`show` 正常显示；`hide-content` 弹窗仍出现但内容替换为不含敏感信息的占位，解锁后无需发送方重发即显示完整内容；`hide` 锁屏期间不显示新通知，锁屏时已在屏幕上的弹窗被移除，解锁后显示被扣留的内容（仍受规则约束）。
- **D5** 应用可通过 `hide-on-lockscreen` / `hide-content-on-lockscreen` 指定自己的锁屏行为，优先于全局模式；应用未指定时采用全局模式。
- **D6** 锁屏状态从 `org.freedesktop.ScreenSaver` 观察；服务不存在时视为未锁，并在启动日志中提示一次，不得因此崩溃或阻塞通知；锁定期间被移除的弹窗仅按 D4 处理。
- **D7** 屏幕共享、录制或演示时，若相关组件通过通知抑制接口声明抑制，则新通知静默且保留历史，不另设开关；抑制结束后恢复；该行为与勿扰、主动抑制互相独立，不能把其他来源的静默误认为共享结束。

#### E. 历史与通知中心

- **E1** 通知到达时先写入历史，再进入合并与队列流程；`history_ignore` 的通知不记录；相同内容的重复通知合并为同一条计数，内容变化时另记一条；`replaces_id` 更新同应用对应条目而不是追加。
- **E2** 历史容量由 `HistoryLength` 控制，默认 200、最小 1；超出时裁剪最旧条目；数据写入 `~/.local/share/glassosd/history.json` 且采用原子替换；文件损坏时另存备份并以可用状态继续；重启后恢复历史，并保留已用最大 id 以避免新通知 id 冲突。
- **E3** 通知中心按应用分组；组标题显示应用图标与计数；组内达到 `AutoCollapseOver`（默认 3）条时自动折叠；只有一条时不显示组头；展开后显示该应用的通知条目。
- **E4** 用户显式展开或折叠的状态在列表重建后保留；打开通知中心时重置搜索与按应用钻取过滤，并恢复 `always_collapsed` 应用的折叠状态；关闭中心时重置过滤；搜索、折叠、分组等视图操作不改写历史存储。
- **E5** 点击 “Show N more” 或从组内进入应用时，中心定位到该应用并只显示该应用条目；Show all 清除钻取过滤并回到全部通知；搜索会清除钻取过滤；钻取状态只读，不显示按应用设置，除非用户点击设置入口或组标题的设置按钮。
- **E6** 搜索框输入即搜，范围为应用名、summary 与 body，不区分大小写；匹配后立即更新列表；有清除按钮；按应用钻取时无结果显示 “Nothing from this app”，其他情况显示 “No notifications”。
- **E7** 搜索框聚焦时按 Escape 先清空搜索，再按一次关闭中心；关闭或重新打开中心会重置搜索内容；`glassosdctl search text` 打开中心、填入搜索词并同步搜索框。
- **E8** 通知中心从 `CentrePosition` 指定的左侧或右侧滑入，宽度与弹窗共用 `NotifyWidth`；列表正文最多 `CentreBodyLines`（默认 3，范围 1–20）行；`NewestFirst` 默认关闭（最新条目在底部，打开时滚动到最新），开启时最新条目在顶部并滚动到顶部。
- **E9** 中心仅在打开时获取键盘焦点：打开后按 Escape 关闭（配置视图打开时优先返回通知列表）；点击面板外区域、切换窗口或失焦时自动关闭；隐藏后不再占用键盘焦点，不吞全局快捷键。
- **E10** 中心打开期间到达的通知不计入未读；关闭后到达的通知计为未读；打开中心会清零未读；未读计数显示在托盘 tooltip，托盘图标显示未读标记（`TrayBadge` 默认开启；`glassosdctl badge on/off` 可关闭/开启）。
- **E11** 点击历史条目会尝试激活发送方窗口（发送方仍存活或其桌面入口存在时）；发送方已退出且无桌面入口时保持只读、不崩溃；点击不删除该条目，也不改变其他条目。
- **E12** Clear 清空全部历史条目，清空后历史为空、未读为 0；历史为空时 Clear 按钮禁用；清空只影响历史数据，不改变规则、配置或当前弹窗。
- **E13** 托盘图标与未读标记只在 StatusNotifierItem 宿主可用时显示；无宿主时不显示，也不影响通知中心本身；未读为 0 时不显示标记。
- **E14** 历史为空、某应用钻取后为空、搜索无结果时显示对应空态提示，不显示残留条目或错误占位。
- **E15** 列表支持鼠标滚轮、触摸板惯性滚动和滚动条位置指示；惯性在到达边界时停止，不越界、不持续抖动；布局在条目增加或删除后保持可用。
- **E16** 通知中心包含 title（标题与清除按钮）、mpris、search、notifications、volume、dnd、backlight、buttons-grid 等小组件时，分别按其自身规则显示；当前配置无法构造的小组件不占位、不报错。
- **E17** 对空历史执行清空、对不存在的条目执行点击激活、在列表刷新期间执行清空均不崩溃；清空后新到达通知重新从空列表开始记录。

#### F. 控制中心小组件

- **F1** 当会话总线上存在有效播放器（`MPRIS`）时显示 mpris 组件，包括专辑图、标题、艺人以及播放/暂停、上一首、下一首控制；无播放器时组件隐藏；专辑图缺失时使用通用图标；播放器新增/消失异步反映，UI 不因播放器无响应而卡死。
- **F2** 音量组件提供滑块与静音切换；读取/设置优先使用 `wpctl`，不可用时回退 `pactl`；设备不可用或工具缺失时返回不可用并隐藏相关控件；仅在中心打开时轮询，并通过 `pactl subscribe` 跟踪外部变化。
- **F3** 亮度组件读取/设置使用 `brightnessctl`；工具或设备不可用时组件隐藏，不影响其他控件；滑块拖动只在中心打开期间更新。
- **F4** 按钮网格从 `[Button <name>]` 读取 Icon、Label、Span、Tooltip、Order 与 Command/Action；Icon 可使用内置名（wifi、bluetooth、dnd、settings、lock、power、reboot、media、brightness、volume-high、volume-muted、mic-on、mic-muted）或主题图标；Label 与 Tooltip 用于说明；Order 决定显示顺序。
- **F5** 内置 Action 支持 `toggle-dnd`、`toggle-wifi`（nmcli）、`toggle-bluetooth`（rfkill）、`toggle-power-saver`（power-profiles-daemon）、`clear-all`、`lock`、`reboot`、`poweroff`、`logout`；同时提供 Action 与 Command 时只执行 Action；按钮可切换时显示实时状态。
- **F6** 开关按钮状态在中心打开时刷新，并且只在中心可见时轮询；电源节省模式记录并恢复本次会话先前的 profile，没有先前记录时使用 balanced；状态未知时显示为关；操作失败时保留上一次已知值；跨列按钮（`Span>1`）同时显示图标与标签并去除 tooltip，单列按钮按配置显示图标/标签与 tooltip。
- **F7** `Widgets` 决定小组件的包含与排列顺序；未列入的不构造；未知名称被忽略并记录警告；当 `Widgets` 不含 notifications 时，沿用旧语义：按内置顺序过滤，并保留 title/notifications；该兼容行为须在验收中确认。
- **F8** 控制中心提供 dnd 行以切换勿扰；backlight 在 `brightnessctl` 可用时显示、不可用时隐藏；notifications 与 title 的清除按钮在历史为空时禁用；控制中心按钮 Configure 打开配置视图。

#### G. OSD 与锁键

- **G1** OSD 的触发来源包括：Plasma 的 `org.kde.osdService` 信号（音量、麦克风、亮度、键盘背光、键盘布局、虚拟桌面、触摸板、Wi-Fi、蓝牙、WWAN、虚拟键盘、电源抑制、电源模式等）、`glassosdctl osd volume|mic|brightness|text`，以及非 Plasma 会话中用户把媒体键或 compositor 快捷键绑定到这些 CLI 命令。
- **G2** 每次 OSD 展示约 1.8 秒后自动隐藏；在此期间再次更新内容会刷新显示并重新计时，连续更新不会提前消失；文本与进度两种展示都遵循该计时。
- **G3** OSD 不获取键盘焦点、不抓取输入、不接受按键；弹出和隐藏不影响当前窗口的焦点与输入法状态。
- **G4** OSD 外观：位置为 top/centre/bottom；宽度与弹窗共享 `NotifyWidth`；`OsdIcon` 默认开启；`IconStyle` 为 own 或 theme；`LevelStyle` 默认 segmented，也可为 bar；`LevelSegments` 默认 16；缺少等价主题图标时保留内置图标；支持文本与进度条展示。
- **G5** 在 KWin 会话中，Caps Lock / Num Lock 变化经 `org_kde_kwin_keystate` 显示 OSD，锁定时标签或芯片使用强调色填充；Fn 锁定由 OSD 服务驱动；其他合成器可用 `glassosdctl osd text` 自行显示，不保证自动观测。
- **G6** `[Sounds] Osd` 默认关闭；开启后音量/亮度反馈使用 `audio-volume-change`（可配置）；连续调整音量/亮度时，约 40ms 间隔的一连串变化只播放一次，使用最终音量，并在静默约 1/3 秒后播放；单次调整同样延迟播放；相邻两次调整的提示音不重叠；锁键提示音也遵循此开关。
- **G7** 在缺少 `org.kde.osdService`、`org_kde_kwin_keystate` 或相关工具时，OSD 可用 CLI 文本/进度模式工作，不因缺少服务而崩溃；锁键自动 OSD 不可用时不伪造状态。

#### H. 内置配置视图

- **H1** 在通知中心点击 Configure 打开配置视图，视图作为覆盖层显示在中心内，不是独立的模态窗口；关闭配置视图或点击 Back 返回通知列表，下次打开配置视图默认回到通知列表而不是上次编辑的分类。
- **H2** 配置视图左侧为 7 个类别：Basic display、Panel configuration、Popups & timeouts、Grouping & idle、Privacy & integration、Theme、Application management；右侧内容可滚动；顶部显示 Notification settings 标题、保存提示 “Changes are saved directly to ~/.config/glassosdrc”、错误条，以及 Test、Restart、Back 按钮。
- **H3** 每次打开配置视图都会重新读取 `~/.config/glassosdrc`，以吸收 CLI 或外部编辑的修改；视图内显示值应为最新值；视图只管理自身键，不覆盖其他组。
- **H4** Basic display 字段：Language（system/en/zh_CN，默认 system；KF6<6.8 时显示重启标记）、Enabled（弹窗开关，关闭后通知仍进中心）、Limit（最小 0，单位 popups）、HistoryLength（最小 1，单位 entries）、NewestFirst、IndicateHidden。
- **H5** Panel configuration 字段：NotifyWidth（240–900px，可 Reset 为 380；说明可拖内边并实时预览）；宽度对弹窗与通知中心共享。
- **H6** Popups & timeouts 字段：NotifyPosition（top-left/top-centre/top-right/bottom-left/bottom-centre/bottom-right）、NotifyMarginX 与 NotifyMarginY（0–2000px）、Timeout/TimeoutLow/TimeoutCritical（>=0ms，0 表示不自动关闭）、HoverPause、SnoozeMinutes（>=0min）。
- **H7** Grouping & idle 字段：CoalesceThreshold（>=0）、CoalesceWindowMs（>=0）、AutoCollapseOver（>=0）、IdleThresholdMs（>=0）、QuietWhileBusy。
- **H8** Privacy & integration 字段：JobProgress、AppProgress（依赖 JobProgress）、LockscreenPrivacy（show/hide-content/hide）、Portal。JobProgress、AppProgress 与 Portal 显示重启标记；LockscreenPrivacy 不需要重启。重启标记仅在 Language（KF6<6.8）、JobProgress、AppProgress 与 Portal 出现。
- **H9** Theme 类别显示：配色方案（dark/light）、ThemeFile（内置默认 + 搜索路径中的主题，选中即生效；当前配置为搜索路径外的绝对路径时显示警告 “The configured theme file is not in the search path”）、AccentColor（预设色、自定义 hex、Follow theme）；强调色对比度不足时自动加深。
- **H10** 组件样式编辑仅在选中可写的自定义主题文件时可用：字段为 card.background、panel.background、osd.background、accent、text.primary、radius.card、font.family、font.size；颜色值支持 `#rgb/#rrggbb/#rrggbbaa/rgba(...)` 与 `@` 引用；radius/字号按数值范围校验；保存只改选中主题并保留嵌套结构；内置主题、缺失文件或只读文件禁用编辑并提示。
- **H11** 每个控件的变化立即以单键写入 `~/.config/glassosdrc`，不重写其他键或组；文件缺失时创建；写入前重读；缺失键使用手册默认值；非法值被拒绝且不写盘，字段回退为已存值，在顶部或控件附近显示错误，直到下一个有效编辑；只读文件写入失败保留原值并报错。
- **H12** 拖动弹窗或通知中心内边时，本地宽度实时变化用于预览；只松开鼠标/触摸时才保存 `NotifyWidth` 并重载外观；保存失败回退到保存前的宽度；Reset 将宽度恢复为 380。
- **H13** Test 按钮使用当前弹窗设置发送一条演示通知，结果遵循正常通知的规则与展示（包括 Limit、静默等当前状态）；测试不修改任何配置。
- **H14** Restart 按钮通过 user systemctl 重启 glassosd 用户服务；期间按钮显示 “Restarting…” 并禁止重复触发；重启失败（包括 systemctl 调用失败）后界面恢复可操作、按钮恢复可点并显示错误；成功重启后界面继续正常工作。
- **H15** Back 返回通知列表；Escape 在配置视图打开时优先返回通知列表，不直接关闭整个中心；返回后搜索、钻取等中心状态按 E4/E7 重置。
- **H16** `DoNotDisturb` 不在配置视图中作为设置项显示，也不由配置视图写入；它属于运行时状态，由守护进程持久化，可通过 CLI 或控制中心管理。应用管理与按应用设置的错误与保存规则与 H11 一致。

#### I. 应用管理与按应用设置

- **I1** 应用列表由 XDG desktop entry 扫描与运行中的 systemd 用户服务组成：可见的 `Type=Application` 条目列为“应用”；`NoDisplay=true` 的条目列为“系统服务”；`Hidden=true` 的条目忽略；当前运行中且没有桌面条目代表的 systemd 用户服务追加到“系统服务”。
- **I2** 列表先显示“应用”，再显示“系统服务”；条目显示名称、标识（id）、说明与图标；应用图标从当前图标主题解析，可在条目中区分来源；解析失败的图标显示通用占位。
- **I3** Refresh 异步执行，刷新期间显示状态；任何旧的扫描结果不得覆盖较新的结果；列表为空时显示空态提示；扫描失败时不得崩溃。**待确认：** 失败的界面反馈与是否保留上次成功列表。
- **I4** 按应用设置可从通知中心条目弹出面板、通知中心的分组设置入口，或 Application management 的应用详情进入；面板显示 7 项：Enabled、Ignored、AlwaysCollapsed、Timeout、TimeoutLow、TimeoutCritical、SnoozeMinutes，每项有标签、当前值与说明。
- **I5** 按应用设置与规则引擎的映射：关闭 Enabled（静音）写入 `skip_display=true`；Ignored 同时写入 `history_ignore=true` 与 `skip_display=true`；Never expire 写入 `timeout=0`；Always collapsed 写入 `always_collapsed=true`；Timeout/TimeoutLow/TimeoutCritical/SnoozeMinutes 写入同名规则键。
- **I6** 开启 Ignored 时，Enabled 锁定为不可编辑并显示提示 “Held off while this app is ignored”；Ignored 与静音同时生效时，该应用的通知既不弹窗也不进历史。取消 Ignored 后 Enabled 恢复可编辑；**待确认：** Enabled 是否恢复为忽略前的值。
- **I7** 按应用设置保存时仅修改 `[Rule app-<id>]` 中对应键，保留其他键；写入即时生效并刷新界面 revision；校验、错误显示和只读处理与 H11 一致；CLI 与界面写入结果一致。
- **I8** 应用详情页显示该应用的 7 项设置与保存约束说明，并提供 Back to list；保存/错误行为与按应用面板一致；详情页中修改后返回列表，条目的显示与后续通知行为按新规则执行。

#### J. 规则与焦点模式

- **J1** `[Rule <name>]` 的匹配项包括 appname、summary、body、category、desktop_entry、match_urgency、focus；匹配使用 glob（不是正则）；未设置的匹配项为通配；所有已设置的匹配项都必须匹配；匹配不区分大小写。
- **J2** 规则动作支持 `set_stack_tag`、`timeout`、`set_urgency`、`skip_display`、`history_ignore`、`always_collapsed`、`sound`、`focus`、`run`、`snooze`、`repeat_window`；其中 `skip_display` 是三态：true 隐藏、false 可重新显示、未设置不改变；后应用的规则可以覆盖前应用规则的效果。
- **J3** 所有规则按规则名的字典序依次应用，后应用的规则细化前规则；规则所在文件的位置不影响顺序；当前焦点模式的 Allow/Block 规则追加在手写规则之后并拥有最终决定权；带 `focus=` 的规则仅在指定模式激活。
- **J4** 规则可设置 stack tag、超时、紧急程度、隐藏（含三态）、历史忽略、始终折叠、声音、焦点、命令、稍后提醒与重复窗口；这些动作对通知的最终影响必须与 7.3 B、C、D 组的行为一致，且不因规则文件拆分或重排而改变。
- **J5** 重复窗口（`repeat_window`）与稍后提醒（`snooze`）由规则设置时，分别按 B8 与 B12–B13 执行；规则对同一应用的多个匹配项同时生效时，后应用的规则覆盖先应用的设置。
- **J6** `run=` 的动作按参数拆分后直接执行，不经过 shell；占位符 `%a`、`%s`、`%b`、`%c`、`%u`、`%i` 与 `GLASSOSD_APP/SUMMARY/BODY/CATEGORY/URGENCY/ID/DESKTOP_ENTRY` 环境变量提供字段；需要管道、重定向或命令替换时，规则必须显式使用 `sh -c` 并从环境变量读取对应值，不能把占位符嵌入 shell 字符串。
- **J7** `[Focus <name>]` 通过 `Allow` / `Block` 的逗号列表描述允许或屏蔽的应用；名称同时匹配通知的 appname 与 desktop-entry；Allow 模式下未列入 Allow 的应用静默，Block 模式下列入 Block 的应用静默；被焦点模式静默的通知仍写历史（`history_ignore` 除外）。
- **J8** 当前焦点模式由 `Focus` 键指定，未指定或空模式不启用焦点过滤；CLI 提供 `focus`（读当前）、`focus-set`、`focus-del`；切换模式对后续通知生效，不回溯删除历史。
- **J9** 规则加载是确定性的：同一组规则文件与同一配置多次加载得到相同匹配结果，不依赖文件系统返回顺序；未知或不完整的规则动作不得导致守护进程崩溃。

#### K. 主题与外观

- **K1** 主题是 JSON 文件，只写需要覆盖的键，其余键回退到内置主题；支持 `@` 引用其他键；颜色支持 `#rgb`、`#rrggbb`、`#rrggbbaa` 与 `rgba(r,g,b,a)`；最小主题只需两行也可形成合法覆盖。
- **K2** 主题文件畸形时报告精确的字节偏移，并回退到搜索路径中的下一个主题，不以无样式状态启动；保存主题文件后热重载；主题选择/保存不修改其他主题文件。
- **K3** 主题搜索顺序为 `~/.config/glassosd/themes` > `~/.local/share/glassosd/themes` > `/usr/share/glassosd/themes`；内置主题包括 material-dark、nord、frosted、rose、glass-dark；配置的 ThemeFile 选中后立即生效；CLI 提供 `themes`、`theme-file`、`edit-theme`（复制到用户配置目录并打开）。
- **K4** 配色方案支持 dark 与 light；强调色支持预设 `#3daee9`、`#2ecc71`、`#f1c40f`、`#e67e22`、`#e91e63`、`#9b59b6`、`#e74c3c`、自定义 hex 与 Follow theme；强调色在对比度不足时自动加深；Follow theme 会清除自定义强调色。
- **K5** 组件样式编辑仅在选中可写自定义主题时可用，字段为 card.background、panel.background、osd.background、accent、text.primary、radius.card、font.family、font.size；数字字段按范围校验（radius 与字号为 0–512）；保存后重载主题；只写选中文件并保留未编辑字段与嵌套结构；内置、缺失或只读文件禁用并提示；非法值拒绝且不写盘。
- **K6** `Scale` 范围 0.6–2.0，作为文字与间距的倍率叠加在显示缩放之上；`FontSize` 范围 6–32，值为 0/auto 时由 `Scale` 推导；字号缺失时回退到内置默认。
- **K7** `NotifyWidth` 范围 240–900，默认 380，弹窗、中心和 OSD 共享；`Solidity` 范围 0–1，用于将背景推向不透明；`Blur` 为 auto/on/off，启动时读取，off 用于无模糊合成器并收紧透明度。
- **K8** `BodyLines` 默认 4、`CentreBodyLines` 默认 3，范围均为 1–20；`LevelStyle` 为 segmented/bar，`LevelSegments` 默认 16；`OsdIcon` 默认开启；`IconStyle` 为 own/theme；`ButtonsPerRow` 默认 5；`NotifyHeader` 未设置时为全部控件。
- **K9** 主题可覆盖的令牌包括 accent、text.*、osd/panel/card.background、entry.*、surface.solid、glass.*、control.*、slider.track、chip.idle、card.stack*、urgency.critical、shadow.*、radius.*、edge.width、spacing.*、size.*、level.*、stack.*、blur.*、motion.*、font.* 等；未列出的键回退内置值。
- **K10** 弹窗/中心/OSD 的位置支持六方位（top-left/top-centre/top-right/bottom-left/bottom-centre/bottom-right）；`NotifyMarginX`/`NotifyMarginY` 范围 0–2000px，`Offset` 提供额外 X/Y；OSD 位置为 top/centre/bottom；中心位置为 left/right。
- **K11** 弹窗自动避开其他窗口声明的独占区；堆叠背离锚点生长，最新通知最靠近锚点；新增或移除弹窗不改变其余弹窗的锚定方向。
- **K12** `Output` 默认 current（跟随最近指针/焦点所在屏幕），也可为 primary 或输出连接器名称；`NotifyOutput`、`OsdOutput`、`CentreOutput` 可分别覆盖；指定输出未连接时回退到当前屏并记录警告；改变屏幕设置只对下一次出现生效，不移动当前已显示内容。
- **K13** `NotifyLayer` 默认 overlay，位于全屏窗口之上；设为 top 时位于全屏窗口之下（fullscreen 之上不再默认，避免通知被记录但不可见）；OSD 永不加键盘焦点。
- **K14** `IconStyle=own` 使用内置 glyph；`IconStyle=theme` 使用图标主题；缺少等价图标时，Fn Lock、键盘背光、蓝牙、麦克风未静音/静音对保留内置图标，其他图标按可用主题资源渲染。

#### L. 门户、任务进度与身份

- **L1** 无论路由如何，glassosd 都应答 xdg-desktop-portal 的通知请求，避免门户约 25 秒超时或连续失败；当 glassosd 拥有 `org.freedesktop.Notifications` 且 `Portal=true` 时，直接处理门户通知并声明接口版本 2，保留 sound、category、markup body、显示提示与回复按钮；否则中继给当前通知守护进程，使用接口版本 1，不丢消息；启动/转发时告知用户原因。
- **L2** 门户路由由 `portals.conf` 决定；`glassosd-setup` 检测并询问用户，手动配置方式记录在文档中；修改路由后需要重启 glassosd 再重启 portal；支持直接调用门户 `AddNotification` 进行诊断；重复安装或路由冲突的警告记录在文档与安装输出中。
- **L3** 门户通知应用标识由 portal 校验，应用不能通过 desktop-entry 伪造身份；支持 `hide-on-lockscreen` 与 `hide-content-on-lockscreen` 提示；门户没有 value 进度等价物时显示不确定进度而非空白进度条；复用同一 (app id, string id) 原地替换。
- **L4** freedesktop 通知 ID 与门户通知 ID 区间隔离，不互相碰撞；持久历史中的最大 ID 被预留；同一 app 与 id 原地更新；不同 app 的相同 id 独立；空 id 被拒绝；移除不属于本应用的通知无操作。
- **L5** `JobProgress` 默认开启并在启动时读取；监听 `org.kde.JobViewServer`：Dolphin、Ark 等经 KIO 执行的任务显示进度卡，内容包含正在做什么、在哪里、涉及哪个文件、已完成量与速度、剩余时间、完成结果与总计；进行中的后续更新在同一张卡上原地替换。
- **L6** 任务完成时进度卡显示完成结果；瞬间完成的任务不显示卡片；被取消或跳过的任务不显示卡片；用户关闭的卡片在该任务继续时保持关闭，不再弹出；进度卡只读，不提供暂停/取消；没有 plasmashell 时无法回传命令；不影响 Plasma 任务栏进度，关闭 JobProgress 也不恢复被替代的 Plasma 卡片。
- **L7** `AppProgress` 默认开启且依赖 `JobProgress`；对没有 KDE 任务视图的应用，显示 Unity LauncherEntry 进度（如 Chromium 系、Steam、终端中的 apt/cargo/systemd 任务）；Firefox 不发送该信息；可用规则按应用隐藏，例如 `rule-set no-term-progress category=transfer desktop_entry=org.kde.konsole skip_display=true`；关闭 JobProgress 只影响 glassosd 自身显示，不改变其他组件的进度。

#### M. 国际化

- **M1** 界面支持 English 与简体中文（zh_CN）；`Language` 设置支持 system、en、zh_CN，默认 system；system 跟随系统 locale，无法识别时回退到英文。
- **M2** 弹窗、通知中心、配置视图、OSD、托盘提示和测试通知的界面文案在两种语言下可用；应用发送的通知 title/body 以及应用名不翻译，按原内容展示。
- **M3** Language 修改后，KF6 >=6.8 环境即时切换界面语言并持久化；KF6 <6.8 环境在字段旁标注重启，重启后生效；Language 默认值始终为 system，不在缺失时写入具体语言。
- **M4** 英文与简体中文的术语保持一致：7 个配置类别、7 项按应用设置、勿扰/抑制/锁屏隐私等术语在两种语言中使用同一中文/英文对照；命令行帮助文本不承诺本地化。

#### N. 命令行、配置与数据

- **N1** `glassosdctl` 全部通过会话总线上的 `org.glassosd.Control` 与守护进程交互；命令不带参数时读取并输出当前值；带参数时修改并返回结果；提供 `status`、`version`、`get`、`set`、`restart`、`log`。
- **N2** 命令覆盖：`dnd`、`history show|hide`、`dismiss`、`search text`、`snooze [minutes]`、`snoozed`、`badge on|off`、`test`、`export`、`import`、`rules/rule-set/rule-del`、`focus/focus-set/focus-del`、`lockscreen`、`quiet-while-busy`、`osd volume|mic|brightness|text`、`theme`、`theme-file`、`themes`、`edit-theme`、`accent`、`scale`、`font`、`width`、`solidity`、`level`、`lines`、`centre-lines`、`position`、`offset`、`centre-position`、`osd-position`、`layer`、`output`、`widgets`、`header`、`osd-icon`、`module`、`sound`、`osd-sound`、`sounds`。
- **N3** 参数非法、值超出范围或对象不存在时命令报错且不改变状态；可热更新的键立即生效，启动时读取的键在修改后输出需重启提示；重复执行读取命令不产生副作用。
- **N4** 配置为 KConfig INI，路径 `~/.config/glassosdrc`，使用 `[Notifications]`、`[Appearance]`、`[Modules]`、`[Sounds]`、`[Rule <name>]`、`[Focus <name>]`、`[Button <name>]`；同名键的用户配置覆盖 `/etc/xdg/glassosdrc` 系统预设与内置默认；缺失键使用默认值。
- **N5** `Modules`、`Blur`、`JobProgress`、`AppProgress`、`Portal` 在启动时读取，修改后需重启；KF6 <6.8 时 `Language` 也属于启动读取；其余常用通知、外观、规则、声音与 OSD 键由 CLI/界面写入后可热生效。
- **N6** 历史写入 `~/.local/share/glassosd/history.json`，稍后提醒写入 `snoozed.json`；两者采用原子文件替换，损坏时另存备份后继续运行；重启后恢复历史、稍后提醒与已用最大 ID。
- **N7** `notifications`、`centre`、`osd`、`lockkeys` 可分别在 `[Modules]` 或通过 `glassosdctl module <name> on|off` 关闭；关闭某模块后不构造对应服务、界面或监听；模块开关重启后生效，关闭一个模块不影响其他模块独立工作。
- **N8** `export [file] [--with-history]` 导出配置、规则、焦点模式、按钮与主题；默认不包含历史与稍后提醒，带 `--with-history` 时才包含历史；未指定文件时使用默认导出路径并报告结果。
- **N9** `import file` 导入前先备份当前配置；导入后要求重启；导入失败（文件不存在、格式错误）不覆盖现有配置；导出/导入不改变正在运行的其他守护进程状态。
- **N10** Debian 扩展包 `glassosd-notify-config` 在 `/etc/xdg/glassosdrc` 安装 `[Notifications]` 默认预设（20 个键，Language 与 DoNotDisturb 不设置）；用户 `~/.config/glassosdrc` 覆盖系统预设；`glassosd-setup` 提供初始设置与门户路由引导，并支持 `--undo`。

#### O. 兼容、降级与非功能

- **O1** 仅支持 Wayland 与 `wlr-layer-shell-unstable-v1`；已覆盖的合成器包括 Plasma、Hyprland、sway、river、Wayfire、labwc；不支持 GNOME 与 X11，不承诺在这些环境运行。
- **O2** 依赖合成器/桌面服务的功能按可用性启用：锁屏观察依赖 `org.freedesktop.ScreenSaver`；Caps/Num 锁键自动 OSD 依赖 KWin 的 `org_kde_kwin_keystate`；OSD 自动驱动依赖 Plasma `org.kde.osdService`；KIO 任务进度依赖 `org.kde.JobViewServer`；托盘/未读标记依赖 StatusNotifierItem 宿主。
- **O3** 外部工具按以下关系使用与回退：音量 `wpctl` 回退 `pactl`；亮度 `brightnessctl`；Wi-Fi `nmcli`；蓝牙 `rfkill`；电源模式 `power-profiles-daemon`；服务重启 `systemctl --user`；通知音效 `canberra-gtk-play` 回退 `paplay`、`pw-play`。
- **O4** 外部工具、服务或宿主缺失时，受影响控件隐藏或返回不可用，通知守护进程不崩溃；不得为了“凑齐界面”伪造成功状态；转而有 CLI 文本/进度替代的，按 G7 工作。
- **O5** 焦点与输入契约：弹窗不抢焦点；OSD 永不获取键盘焦点；通知中心只在打开时获取键盘焦点，关闭后释放；点击通知动作只通过激活令牌激活发送方窗口；内联回复输入只在用户主动交互时接收键盘输入。
- **O6** 安全与隐私边界：守护进程以用户会话权限运行，不要求 root；通知正文/摘要按不可信输入处理，有长度上限、标记白名单与图片限制；`run` 不经 shell，门户应用身份由 portal 校验；锁屏隐私与抑制在内容展示前判断；本产品不提供云同步或远程配置入口。
- **O7** 当前可访问性仅覆盖 Escape、Enter/Return、文字输入与指针操作；完整 Tab 遍历、可见焦点环、可访问名称与屏幕阅读器支持尚未实现，属于 P1（REQ-52），不得在发布说明中宣称已支持。
- **O8** 性能目标尚未定义：历史容量 200、突发通知批量到达、打开中心与主题重载的响应时间没有量化指标与线上埋点；**待确认：** 首版验收是否以人工走查为主，以及是否补充基线测量。

### 7.4 技术约束与集成

| 类别 | 约束 / 集成 | 对产品的影响 |
| --- | --- | --- |
| 平台与显示协议 | 仅 Wayland，依赖 `wlr-layer-shell-unstable-v1`；支持 Plasma、Hyprland、sway、river、Wayfire、labwc 等；不支持 GNOME 与 X11。 | 弹窗、通知中心、OSD 的显示与输入行为依赖合成器对 layer-shell 的支持；不在支持列表中的环境不做兼容承诺。 |
| 构建与运行 | Qt6 / KF6 生态；构建兼容基线为 KF6 6.13 与 layer-shell-qt 6.3；KF6 <6.8 时 Language 需要重启后生效；依赖清单见 `packaging/DEPENDENCIES.md`。 | 不同 KF6 版本的语言切换体验不同；发行版需按依赖文档构建。 |
| 通知与抑制接口 | `org.freedesktop.Notifications`（Notify、CloseNotification、GetCapabilities、GetServerInformation），KDE 扩展（actions/inline-reply/activation token/sound/category/desktop-entry/image/progress），Inhibit 扩展；输入上限 summary 1024 字符、body 64KiB、actions 8。 | 动作、内联回复、图片、进度、替换与抑制才能在应用中生效；超限内容被裁剪或忽略。 |
| 门户接口 | `org.freedesktop.impl.portal.Notification` 版本 1/2；路由由 `portals.conf` 决定；glassosd 始终应答；自己拥有通知总线名且 Portal 开启时直接以版本 2 处理，否则中继版本 1。 | 避免门户 25 秒超时；门户通知不丢失；路由修改需按顺序重启 glassosd 与 portal。 |
| 控制接口 | `org.glassosd.Control` D-Bus 接口；`glassosdctl` 全部命令经此接口执行；参数校验与权限沿用用户会话总线。 | 界面、CLI 与规则共享同一配置与运行时状态；外部脚本可通过 CLI 自动化。 |
| 桌面服务 / 协议 | `org.kde.osdService`、`org_kde_kwin_keystate`、`org.freedesktop.ScreenSaver`、`org.freedesktop.PowerManagement.Inhibit`、`org.kde.JobViewServer`、Unity LauncherEntry、MPRIS、StatusNotifierItem、通知抑制接口。 | 自动 OSD、锁键提示、锁屏隐私、忙碌静默、KIO 任务卡、应用进度、媒体控制与托盘标记按服务是否可用启用。 |
| 外部工具 | `wpctl`（回退 `pactl`）、`brightnessctl`、`nmcli`、`rfkill`、`power-profiles-daemon`、`systemctl --user`、`canberra-gtk-play`（回退 `paplay`、`pw-play`）。 | 缺少工具时相关控件隐藏或显示不可用；不影响核心通知接收、历史与配置界面。 |
| 数据与格式 | `~/.config/glassosdrc`（KConfig INI）；`~/.local/share/glassosd/history.json` 与 `snoozed.json`（原子写、损坏备份）；主题为 JSON，搜索路径为用户配置 > 用户数据 > 系统数据目录；系统预设位于 `/etc/xdg/glassosdrc`。 | 配置缺失用默认值；用户配置覆盖系统预设；损坏数据以备份方式保留；主题错误回退到下一个可用主题。 |
| 安全与隐私 | 通知内容按不可信输入处理（长度上限、标记白名单、图片缩放/拒绝）；`run` 不隐式经 shell；门户应用身份由 portal 校验；锁屏与抑制在展示前判定；守护进程不要求 root。 | 需要重点验证 HTML/脚本注入、超大输入、命令注入、锁屏泄露与身份伪造；规则作者显式使用 `sh -c` 的风险需文档说明。 |
| 兼容与打包 | Debian 扩展包 `glassosd-notify-config` 提供系统默认预设；上游 Fedora COPR 包不包含本分支功能；本分支需从源码构建或另行打包；`glassosd-setup` 支持初始设置与 `--undo`。 | 用户可见功能取决于安装来源；打包者需明确区分上游包与本分支构建。 |
| 可访问性与性能 | 现有界面仅覆盖 Escape、Enter/Return、文字输入与指针操作；没有屏幕阅读器支持证据；没有定义性能指标与线上埋点。 | 键盘/屏幕阅读器用户暂不能完成全部流程；性能验收只能依靠人工走查，需在后续补充目标与测量。 |

### 7.5 AI 能力要求

本产品不包含 AI 功能，本节不适用；不设置 AI 工具、接口或输出质量评估要求。未来若引入 AI 能力，需另起 PRD 补充。

### 7.6 假设与未决问题

| 假设 / 问题 | 为什么这么认为 | 谁来确认 | 影响 |
| --- | --- | --- | --- |
| [假设] 目标用户细分与 KPI 来自工程能力与 README 对比推断，没有用户访谈或线上行为数据。 | 当前工程未提供用户研究、埋点或线上统计材料；功能范围由现有实现与文档反推。 | 产品负责人 | KPI 目标值与优先级可能需要按真实用户反馈重排。 |
| [假设] KPI 通过发布验收、界面走查、配置回读和 `history.json` 核对来度量，而不是线上遥测。 | 工程内没有埋点与遥测机制，无法在用户设备上收集指标。 | 产品 / 研发 | 无法持续监测 KPI；发布后的改进需依赖用户反馈或另行实现埋点。 |
| [问题] 本分支的发布渠道、版本号与发布时间尚未确定；上游 Fedora COPR 包不包含本分支新增功能。 | README 说明上游 COPR 不含配置视图、翻译与应用管理；仓库没有本分支发布流程。 | 维护者 / 打包者 | 用户可能安装了上游包却看不到本 PRD 的能力；需要确定源码构建、扩展仓库或新包。 |
| [问题] README 与扩展 README 仍将配置视图描述为 6 个类别，当前界面与手册为 7 类（多出 Panel configuration）。 | 本轮核对 `qml/NotifyConfigView.qml` 与手册确认 7 类；旧 README 未更新。 | 维护者 / 文档贡献者 | 用户预期与验收口径不一致；发布前必须同步文档，否则属于已知文档缺陷。 |
| [假设] 使用 KF6 <6.8 的用户接受 Language 修改后重启才生效；KF6 >=6.8 用户可即时切换。 | 语言即时切换依赖 KF6 6.8 及以上能力，旧版本需重启。 | 研发 / 打包者 | 旧环境用户体验不一致，需在依赖与发布说明中明确。 |
| [问题] 裸 wlroots 等缺少 `org.freedesktop.ScreenSaver` 的会话无法观察锁屏，当前按未锁处理并记录启动日志。 | 锁屏状态依赖 ScreenSaver 服务；没有服务就无法判断锁屏。 | 产品 / 维护者 | 使用 swaylock 等工具的用户可能得不到锁屏隐私保护，存在隐私预期落差。 |
| [假设] 使用托盘标记的用户所在桌面提供 StatusNotifierItem 宿主（如 waybar）；无宿主时托盘的图标与未读标记不可见。 | 托盘图标依赖 SNI 宿主，工程没有在其他位置展示未读标记。 | 打包者 / 产品 | 无宿主环境下 KPI 与用户感知中的“未读可见”能力缺失。 |
| [问题] 完整键盘遍历、可见焦点环、可访问名称与屏幕阅读器支持尚未实现，属于 P1。 | 当前实现只覆盖 Escape、Enter/Return、文字输入与指针事件；无屏幕阅读器验证证据。 | 产品 / 设计 / 研发 | 依赖键盘或辅助技术的用户无法完成全部流程；发布说明不得宣称完全无障碍。 |
| [问题] 性能目标未定义；历史容量 200、突发通知、打开中心、主题重载的响应时间没有基线数据。 | 工程没有性能指标或线上埋点，现有测试不提供产品级时长目标。 | 研发 / 产品 | 无法客观判断是否满足高频使用场景；需先确定测量方法再设定目标。 |
| [待确认] 应用扫描失败时的界面反馈、取消 Ignore 后 Enabled 是否恢复旧值、`Widgets` 不含 notifications 的旧语义保留多久。 | 现有材料只定义了成功路径/部分状态；这些分支行为未在界面或文档中明确。 | 产品 / 研发 | 验收用例无法设定唯一期望，需在开发/验收前定稿。 |
| [假设] “首版”范围等于当前分支已实现的 P0 基线；本次只交付 PRD，不新增运行时功能。 | 用户要求在现有工程基础上生成 PRD；当前分支已经包含配置视图、应用管理、翻译与主题编辑。 | 产品 / 维护者 | 评审若要求额外功能，需要重新排期并调整 KPI/验收范围。 |
| [假设] 第三方任务进度取决于应用是否发送 Unity LauncherEntry；Flatpak 门户没有进度数值，只显示不确定进度。 | 现有实现依赖 Unity LauncherEntry 与门户版本 2 能力；Firefox 等应用不发送。 | 应用开发者 / 桌面集成方 | 部分应用不会出现进度或将进度显示为不确定状态，不能作为缺陷承诺。 |
| [假设] 配置视图只覆盖常用设置；模块开关、`Blur`、完整规则/焦点/按钮网格和多屏输出仍通过 CLI 或配置文件管理。 | 7 类配置字段与当前 QML 面板范围一致；更复杂的规则与按钮编辑不在该视图中。 | 产品 / 维护者 | 高级用户仍需命令行或编辑文件，“无需终端”的 KPI 只对配置视图覆盖的字段成立。 |
| [假设] 没有 Figma 或可点击原型；`screenshots/` 与 7.3 的行为是当前验收依据。 | 仓库没有设计稿，只有截图；用户未提供原型链接。 | 产品 / 设计 | 视觉细节与交互在改动后需重新确认；PRD 只约束行为，不约束像素级设计。 |

## 8. 范围与发布

### 8.1 首版包含

首版范围以当前分支的 P0 需求为基线：

- 标准通知与 KDE 扩展、输入边界保护；弹窗上限/队列、合并、替换、重复抑制、超时、悬停、空闲、稍后提醒与全部关闭。
- 弹窗交互、动作与内联回复、通知声音。
- 勿扰、主动抑制、忙碌静默、锁屏三模式、应用锁屏提示与屏幕共享抑制。
- 历史记录、持久化与恢复；通知中心的分组、折叠、钻取、搜索、清空、未读、托盘标记、焦点与关闭规则。
- 控制中心小组件：MPRIS、音量、亮度、勿扰行、按钮网格与组件编排。
- OSD：音量/麦克风/亮度/键盘背光等反馈、锁键提示、外观与位置、自动隐藏与可选反馈音。
- 通知中心内置配置视图的 7 个类别、主题选择与组件样式编辑、应用管理、按应用 7 项设置。
- 规则引擎与焦点模式；`run` 命令的非 shell 执行与安全约束。
- JSON 主题、热重载、主题回退、缩放/字号、位置/多屏/层级。
- xdg-desktop-portal 通知直连或中继、门户身份隔离、KIO 任务与 Unity LauncherEntry 进度。
- 英文与简体中文界面；`glassosdctl` 全套命令；配置/数据恢复；模块开关；导出/导入；系统默认预设与构建基线。
- 以上范围在当前分支已实现或可验收；本 PRD 的 P1 需求（REQ-52）不属于首版。

### 8.2 后续版本

以下为候选，未承诺具体版本或日期：

- **P1** REQ-52：配置视图与通知中心的完整键盘遍历、可见焦点环、可访问名称与屏幕阅读器支持；验收前需补充设计规范与测试。
- 把规则/焦点模式、按钮网格、多屏输出与模块/`Blur` 等高级设置纳入界面（当前通过 CLI 或配置文件）。
- 补充更多界面语言；翻译流程与术语表固化。
- 若合成器提供可靠协议或服务，支持非 KWin 会话的锁键自动观测。
- 为通知历史、突发通知、中心打开与主题重载定义性能基线与目标，并决定是否引入本地可选的度量能力（需评估隐私）。
- 处理 7.6 中扫描失败、取消 Ignore、旧 `Widgets` 语义等未定行为。
- 可视化导入/导出（当前为 CLI）。

### 8.3 明确不做

| 不做的事 | 原因 |
| --- | --- |
| 支持 GNOME 与 X11 | 仅 Wayland 与 layer-shell 路径，GNOME/X11 不支持；另起实现成本高且与项目定位不符。 |
| 替代 Plasma 自带 OSD、任务栏 KIO 进度，或为 KIO 任务提供暂停/取消 | 这些职责由 plasmashell 与 KIO 任务视图负责；glassosd 的进度卡是只读补充，无法回传命令时不伪造控制。 |
| 在用户未确认时自动改写 `portals.conf`、停用其他通知守护进程或修改合成器配置 | 这些改动影响整个会话与其他应用，应由 `glassosd-setup` 询问并取得用户确认；应支持回退。 |
| 为 `run` 提供隐式 shell 解释 | 通知正文可能包含恶意内容，隐式 shell 会放大命令注入风险；需要管道时由规则作者显式使用 `sh -c`。 |
| 新建浏览器配置页或独立设置程序 | 首版以通知中心内嵌配置视图作为单一入口，避免维护第二套 UI 与配置写入逻辑。 |
| 引入 AI 功能 | 当前产品没有 AI 需求；不将 AI 作为首版能力，以免扩大范围与隐私审查面。 |
| 提供云同步、账号或远程配置 | 产品定位为本地桌面守护进程；首版没有相关基础设施与需求。 |

### 8.4 分阶段与相对周期

以下为相对周期估算，需评审后确认；不以绝对日期承诺。

| 阶段 | 内容 | 预计相对周期 | 退出标准 |
| --- | --- | --- | --- |
| 阶段 A：首版验收与发布准备 | 完成 P0 行为验收；同步 README/扩展 README 为 7 类；确定发布渠道与构建方式；编写安装/迁移与已知限制说明。 | 2–3 周 | 7.3 的 P0 验收全部通过；文档与界面一致；发布包可安装并回退。 |
| 阶段 B：首版后 1–2 个迭代 | 完成 REQ-52 可访问性；定稿 7.6 的未决 UI 行为；确定性能测量方式。 | 2–4 周 | 键盘/屏幕阅读器走查通过；未决问题关闭；性能基线有记录。 |
| 阶段 C：后续按需 | 评估高级设置入界面、更多语言、非 KWin 锁键观测、图形化导入/导出等候选。 | 未排期 | 每项单独立项并更新 PRD/KPI。 |

## 9. 风险

| 风险 | 影响 | 可能性 | 应对 |
| --- | --- | --- | --- |
| R1 上游不合并带来的长期分叉维护成本 | 上游修复与重构难以直接合入；本分支功能与上游冲突，维护工作量上升。 | 中 | 以本 PRD 和 7.3 行为为验收基线；保持测试覆盖；跟踪上游变更并选择性移植；明确本分支发布来源。 |
| R2 依赖服务/协议或外部工具缺失 | 自动 OSD、锁屏隐私、锁键提示、KIO 进度、托盘标记等功能在部分会话不可见；用户误以为故障。 | 高 | 按 O2–O4 降级并隐藏/提示不可用；在发布说明列出依赖；为缺少服务的关键场景提供 CLI 或文档替代。 |
| R3 文档与实现漂移 | README 的 6 类与界面 7 类不一致；上游 COPR 与分支能力不一致，导致支持成本与不信任。 | 高（当前已存在） | 把文档同步列为阶段 A 退出标准；7.3 与 7.6 作为单一事实来源；发布前逐屏核对。 |
| R4 配置并发写入、只读文件或损坏文件导致状态异常 | 用户设置丢失、界面显示与文件不一致、守护进程启动失败。 | 中 | 单键写入前重读；原子写与损坏备份；只读失败保留原值并报错；错误提示持续到下次有效编辑；验收覆盖并发/只读用例。 |
| R5 不可信通知输入与规则命令注入 | 标记/脚本注入、超大输入导致卡顿、恶意正文通过 `sh -c` 拼接进入 shell 命令。 | 中 | 输入上限、标记白名单、图片限制；`run` 默认直接执行并传环境变量；文档明确警示；规则作者培训/示例避免拼接。 |
| R6 锁屏或共享状态无法观测导致隐私泄露 | 用户以为已隐藏，实际在锁屏/共享时显示内容。 | 中 | 无 ScreenSaver 或抑制声明时按未锁/未抑制处理并在日志提示；发布说明明确边界；验收覆盖各锁屏模式与共享抑制。 |
| R7 高频通知或历史较大时性能下降 | 弹窗/中心卡顿，输入响应延迟，影响核心使用。 | 中 | 保留历史容量上限、限制输入与图片、仅中心打开时轮询；补充性能基线测量；对 200 条历史与突发通知做回归。 |
| R8 配置视图范围蔓延或期望过高 | 用户期待所有 CLI 键都能在界面修改；开发被拖慢，首版延迟。 | 中 | 8.1/8.3 明确首版范围；高级设置与未决项进入 8.2 候选；以 KPI-1 的 7 类字段为准。 |
| R9 KPI 无法客观度量或用户需求与推断不符 | 发布后无法证明成功；优先级可能偏离真实痛点。 | 中 | 阶段 A 以验收走查记录证据；收集用户反馈；若后续引入埋点，需另立隐私评审。 |
| R10 键盘与屏幕阅读器用户被排除 | 可访问性缺失，部分用户无法使用配置与中心；可能影响采用与合规。 | 中 | 明确标注 P1 与当前限制；在发布说明中披露；阶段 B 排期补齐并纳入验收。 |
| R11 多静默源组合或切换时行为不一致 | 用户关闭勿扰后仍被共享抑制阻塞，或释放一个来源时其他来源被错误清除。 | 中 | 按 D 组验证 DND、Inhibit、忙碌、锁屏、共享的独立性；每次状态变化重新计算有效静默；在通知中心/DND 行显示当前状态（需按现有 UI 能力验收）。 |

## 附录 A：术语与缩写

| 术语 | 含义 |
| --- | --- |
| OSD | On-Screen Display，屏幕显示；本项目用于音量、亮度、锁键等的短暂反馈。 |
| DND | Do Not Disturb，勿扰模式。 |
| MPRIS | Media Player Remote Interfacing Specification，桌面媒体播放器控制接口。 |
| KIO | KDE Input/Output 框架；Dolphin、Ark 等文件操作任务的进度来源。 |
| xdg-desktop-portal / 门户 | 桌面门户接口；Flatpak 等应用通过它请求通知、屏幕共享等能力。 |
| SNI | StatusNotifierItem，托盘图标与未读标记的宿主接口。 |
| KF6 | KDE Frameworks 6，本项目界面与配置组件的依赖。 |
| D-Bus | 桌面进程间总线；通知、控制与门户均经它通信。 |
| glob | 通配符匹配（如 `*`、`?`），不是正则表达式。 |
| stack tag | 通知的栈标签，用于同一应用内替换与合并等行为。 |

## 附录 B：参考来源

- 需求与能力总览：`README.md`
- 配置键与默认值：`man/glassosdrc.5`
- 门户路由：`docs/portal-routing.md`
- 合成器说明：`docs/compositors.md`
- 故障排查：`docs/troubleshooting.md`
- 依赖清单：`packaging/DEPENDENCIES.md`
- 构建与打包说明：`packaging/`
- 界面截图：`screenshots/`
- 翻译文件：`po/en/glassosd.po`、`po/zh_CN/glassosd.po`
- 界面实现参考：`qml/NotifyConfigView.qml`、`qml/HistoryPanel.qml`（行为以 7.3 为准）



