# notiHub 阶段 0 · 旧版核心界面验收基线

> **状态：候选基线，未冻结。** 需用户或指定验收人确认 §10 冻结清单并签署后，才作为阶段 2 的行为等价验收基线；冻结后任何界面/交互变更均须重新评审（PRD 7.4）。
>
> - 依据：`docs/prd/PRD-notiHub重写与打包.md` §7.4、REQ-06、§7.3 第 22 条；`docs/prd/PRD-glassosd.md` §8.1；旧版源码与运行行为。
> - 基线版本：`build-local/glassosd` 0.3.5，SHA-256 `478ad4d9a42fe4fbace4e659a635b50880fa46ccfcc036ec49e1cb279ffb6bf3`；仓库 HEAD `4aa5d07`；采集时间 2027-01-01T03:23:50+08:00 至 03:25（Asia/Shanghai）。
> - 产出：本文件 + `docs/notihub/ui-baseline/`（38 张隔离实拍 PNG、6 张真实桌面引用 PNG、日志、manifest、SHA256SUMS）+ `tools/ui-baseline/capture.sh` 及 fakeinput 辅助源码。
> - 原则：只冻结**布局与交互行为等价**，不做视觉改版，不要求像素级复刻；完整 Tab 遍历/焦点环/屏幕阅读器（P1，REQ-52）不纳入首版。

## 0. 摘要

- **实拍**：在隔离的私有 D-Bus + 临时 HOME/XDG + 嵌套 `kwin_wayland --virtual 1200x1400` 会话中采集 38 张 PNG（全部 `spectacle` exit 0，1200x1400）；未触碰用户真实桌面进程（采集前后 `/home/ziogn/.local/bin/glassosd` pid 3337182 存活）。
- **引用**：从既有 `screenshots/` 复制 6 张真实桌面图到 `ref-01..06`，保留原尺寸并标注来源；仅作视觉/组件意图参考，不冒充隔离会话实拍。
- **盘点发现**：旧版 0.3.5 配置视图实际为 **8 个类别**（Basic display、Panel configuration、Popups & timeouts、Grouping & idle、Privacy & integration、Theme Configuration、Font Configuration、Application management），PRD 7.4 写「7 类」且未单列 Font；本基线按实际 8 类冻结，列入 §9 待验收人确认。
- **关键缺口**：OSD 因旧版 0.3.5 `OsdSurface.qml:125 ReferenceError: glyphSlot is not defined` 导致图标槽/文字空，未作为验收实拍；仅引用 `ref-04-osd.png`。控制中心全组件（MPRIS/音量/亮度）隔离环境缺服务，仅引用 `ref-05-centre.png`。其余缺口、原因与替代证据见 §8。
- **旧版缺陷记录**：搜索输入可用，但每次变化触发 `HistoryPanel.qml:731 TypeError: Property 'trimmed' of object  is not a function`（本次日志 268 次）；`NotifyConfigView.qml:2422/2424 ReferenceError: shown is not defined`（2 次）；配置页 380 宽顶部标题与 Test/Restart 按钮重叠；缺 `fonts.json` 时红色错误条常驻。以上为旧版现状，不是冻结的期望行为（见 §8.2）。

## 1. 范围与验收口径

覆盖 PRD 7.4 要求的 P0 用户可见表面与关键状态：

1. **OSD**：音量/麦克风/亮度/键盘背光等反馈、锁键提示、外观与自动隐藏。
2. **通知弹窗**：标题、正文、图标/图片、动作、内联回复、进度、合并/替换/队列/堆叠、超时/悬停、稍后/关闭。
3. **通知中心**：历史列表、分组、折叠、按应用钻取、搜索、未读、清空、通知中心内控制中心小组件（title、MPRIS、search、notifications、volume、dnd、backlight、buttons-grid）。
4. **内置配置视图**：Basic display、Panel configuration、Popups & timeouts、Grouping & idle、Privacy & integration、Theme Configuration、Font Configuration、Application management；Test、Restart、Back、保存提示与错误条。
5. **迁移/兼容提示**：旧系统配置与旧 `portals.conf` 的一次性只读提示条（通知中心与配置视图顶部）。
6. **应用管理/按应用设置**、**主题选择/强调色/组件样式/字体字号**、**托盘图标与未读标记**。
7. **规则与焦点模式**：无专用界面入口，沿用配置文件、`notihubctl`/`glassosdctl` 与配置视图规则；基线验证静默/允许/屏蔽及对历史保留与展示的影响。

状态覆盖要求：en / zh_CN / system；100/125/150/200% 与 Scale 0.6–2.0 边界；单屏/多屏/输出回退；空态、历史满 200、长文本；锁屏/DND/Inhibit/忙碌/屏幕共享；深/浅色与强调色；配置缺省/错误/禁用只读；旧配置/旧门户提示出现与关闭后不再重复；主题缺失/损坏回退；DoNotDisturb 不得由配置视图写入。

交互验收点：悬停暂停；动作与默认动作；关闭单条/全部；稍后提醒与取消；搜索清除与 Escape；分组展开/折叠、按应用钻取、Show all；Refresh 与空/失败态；拖动弹窗或通知中心内边调整宽度与 Reset；配置视图 Test/Restart/Back；键盘焦点路径（Escape、Enter/Return、文字输入；配置视图打开时 Escape 优先回通知列表；弹窗与 OSD 不抢焦点）。

## 2. 冻结环境、隔离与复现

### 2.1 隔离要素

- 私有 D-Bus：`dbus-daemon --session --address=unix:path=$WORK/bus`；不接触用户真实 session bus，不触发用户真实通知服务。
- 临时 `HOME`、`XDG_CONFIG_HOME`、`XDG_DATA_HOME`、`XDG_CACHE_HOME`、`XDG_RUNTIME_DIR`；`XDG_CONFIG_DIRS=$WORK/empty-config-dirs` 隔离 `/etc/xdg/glassosdrc`。
- 嵌套合成器：`kwin_wayland --virtual --width 1200 --height 1400 --socket=ui-baseline-$$ --no-lockscreen --no-global-shortcuts`；`KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1`、`KWIN_WAYLAND_NO_PERMISSION_CHECKS=1`。
- 输入：`tools/ui-baseline/fakeinput.c` 通过 `org_kde_kwin_fake_input` v6 提供 click/key/type；截图：`spectacle -b -f -n -o <png>`。
- 数据与配置：`XDG_DATA_HOME=$WORK/data`，复制 `build-local/locale` 与 `build-local/glassosd/themes` 供中文与主题列表；演示配置写入 `$WORK/config/glassosdrc`，除 `Limit=4` 等随附默认值及 widgets/buttons 编排外不覆盖默认行为。
- 临时文件位于 `/tmp/nh-ui-baseline-final2/`，未提交大缓存；未修改 `src/qml`、`crates`、`tools/shoot.sh`，未杀用户真实 `glassosd`。

### 2.2 最终采集命令与退出码

```bash
cd /home/ziogn/vsprojects/glassosd
rm -rf /tmp/nh-ui-baseline-final2
KEEP_WORK=1 tools/ui-baseline/capture.sh docs/notihub/ui-baseline /tmp/nh-ui-baseline-final2 > /tmp/nh-ui-baseline-final2-wrapper.log 2>&1
# EXIT=0（CAPTURE_EXIT=0）
```

- 采集日志（`capture-session.log`）共 180 行；起始 `# ui-baseline capture 2027-01-01T03:23:50+08:00`，结束 `== capture done; glassosd errors counted: 280 ==` 与 `# captured shots: 38`。
- `capture-manifest.tsv` 共 38 行，全部 `spectacle` exit 0、尺寸 1200x1400；截图仍为完整 virtual 输出画布（1200x1400），未裁剪，保留黑底/面板位置供核对。
- 证据校验：`docs/notihub/ui-baseline/SHA256SUMS` 共 49 条（44 PNG + manifest + sources + 3 日志），`sha256sum -c SHA256SUMS` 应全部 OK；`SHA256SUMS` 自身 SHA-256 `f4ccb4f22e290262af0fd9212caa6ed01bb20f344462da0655e4ed11fc0ff2d5`。
- 日志文件：`capture-session.log`（脚本命令、每张图 exit/尺寸、notify/ctl/fakeinput 返回）、`capture-osd.log`（守护/QML 日志，含 trimmed 268 次、glyphSlot 10 次、shown is not defined 2 次）、`capture-kwin.log`（嵌套合成器）。
- 参考图来源映射见 `screenshot-sources.tsv`；参考图尺寸：ref-01 1600x1000、ref-02 620x775、ref-03 620x795、ref-04 1600x279、ref-05 620x1240、ref-06 620x1054。

### 2.3 证据分类约定

- **隔离实拍**：本次在私有总线+嵌套 KWin 中由旧版二进制渲染并用 spectacle 获取，表中「是否实拍=是」。
- **真实桌面引用**：从既有 `screenshots/` 复制，带用户真实桌面顶栏/壁纸，仅作外观/全组件意图参考，表中「是否实拍=否（引用）」。
- **源码/PRD**：无法实拍但行为由旧版源码或 PRD 明确规定的条目，表中「是否实拍=否（未采集）」，证据类型注明源码/PRD；阶段 2 必须补自动化/交互测试。

### 2.4 截图—PRD/REQ 对照与最终 run 结果

图例：`P7.4` = PRD 7.4 核心界面验收基线（同时受 REQ-06 与 7.3 第22条约束）；`8.1#N` = `PRD-glassosd.md` 8.1 第 N 条，与 §7 的 ACC-0N 对应。「最终 run（final2）」是 2027-01-01T03:23:50+08:00 启动的隔离采集，38 张全部成功；`ref-*` 为既有真实桌面截图引用，**不是**本次 run 生成。

| 文件 | 基线用例 | 对应条款（P7.4 / 8.1#N） | 最终 run（final2）结果 | 备注 |
|---|---|---|---|---|
| `01-popup-single.png` | POP-01 | P7.4 弹窗（标题/正文/图标）；8.1#1 | 成功（exit 0，1200x1400） | 深色单条 |
| `02-popup-coalesced.png` | POP-02 | P7.4 弹窗合并；8.1#1 | 成功（exit 0，1200x1400） | 7 条合并为单卡 |
| `03-popup-critical-long.png` | POP-03 | P7.4 弹窗长文本/图标；8.1#1 | 成功（exit 0，1200x1400） | critical 红标 |
| `04-popup-actions.png` | POP-04 | P7.4 动作；8.1#2 | 成功（exit 0，1200x1400） | 动作按钮展示 |
| `05-popup-inline-reply.png` | POP-05 | P7.4 内联回复；8.1#2 | 成功（exit 0，1200x1400） | 输入框+Send |
| `06-popup-progress.png` | POP-06 | P7.4 进度；8.1#10（KIO 进度） | 成功（exit 0，1200x1400） | 只读进度 |
| `07-popup-stack-overflow.png` | POP-07 | P7.4 堆叠；8.1#1 | 成功（exit 0，1200x1400） | 3 卡 + 3 waiting · Clear all |
| `08-centre-existing-history.png` | CEN-01 | P7.4 中心历史/控制中心；8.1#4/#5 | 成功（exit 0，1200x1400） | 已有历史 + 7 键 buttons-grid |
| `09-centre-empty.png` | CEN-02/MIG-07 | P7.4 空态/清空；8.1#4 | 成功（exit 0，1200x1400） | Clear 后的 No notifications |
| `10-centre-empty-dnd.png` | CEN-03 | P7.4 DND/空态；8.1#3/#4 | 成功（exit 0，1200x1400） | DND on |
| `11-centre-populated.png` | CEN-04 | P7.4 分组/中心；8.1#4/#5 | 成功（exit 0，1200x1400） | Mail/Chat/Calendar/Updates |
| `12-centre-search-group-collapsed.png` | CEN-05 | P7.4 搜索/折叠；8.1#4 | 成功（exit 0，1200x1400） | 键入 Inbox 过滤 |
| `13-centre-group-expanded.png` | CEN-06 | P7.4 分组展开；8.1#4 | 成功（exit 0，1200x1400） | 展开 Mail 4 条 |
| `14-centre-app-settings.png` | CEN-07/CFG-19 | P7.4 应用钻取/应用设置；8.1#4/#7 | 成功（exit 0，1200x1400） | Settings for Mail + Show all |
| `15-centre-search-results.png` | CEN-08 | P7.4 搜索；8.1#4 | 成功（exit 0，1200x1400） | 单条结果无组头 |
| `16-centre-search-escape-cleared.png` | CEN-09 | P7.4 搜索清除/Escape；8.1#4 | 成功（exit 0，1200x1400） | Escape 清空并保留面板 |
| `17-centre-search-empty.png` | CEN-10/MIG-07 | P7.4 搜索空态；8.1#4 | 成功（exit 0，1200x1400） | qqqq → No notifications |
| `18-config-basic.png` | CFG-01/CFG-13/CFG-14 | P7.4 配置 7 类/保存提示/错误条/语言；8.1#7/#11 | 成功（exit 0，1200x1400） | Basic display + 字体错误条 |
| `19-config-panel.png` | CFG-02 | P7.4 Panel configuration；8.1#7 | 成功（exit 0，1200x1400） | 含字体错误条 |
| `20-config-popups.png` | CFG-03 | P7.4 Popups & timeouts；8.1#1/#7 | 成功（exit 0，1200x1400） | 含字体错误条 |
| `21-config-grouping.png` | CFG-04 | P7.4 Grouping & idle；8.1#7 | 成功（exit 0，1200x1400） | 含字体错误条 |
| `22-config-privacy.png` | CFG-05 | P7.4 Privacy & integration；8.1#3/#7 | 成功（exit 0，1200x1400） | 含字体错误条 |
| `23-config-theme.png` | CFG-06/15/16/17 | P7.4 Theme/主题选择/强调色/组件样式；8.1#7/#9 | 成功（exit 0，1200x1400） | 主题列表+强调色+Component styles 入口 |
| `24-config-font.png` | CFG-07 | P7.4 字体/字号；8.1#7/#9 | 成功（exit 0，1200x1400） | Font Configuration + 缺 fonts.json 错误条 |
| `25-config-apps.png` | CFG-08/18/19 | P7.4 Application management/按应用设置；8.1#7 | 成功（exit 0，1200x1400） | 应用列表+Refresh |
| `26-config-back-returns-list.png` | CFG-11 | P7.4 Back；8.1#7 | 成功（exit 0，1200x1400） | 返回通知列表 |
| `27-config-escape-returns-list.png` | CFG-12 | P7.4 配置打开时 Escape 优先；8.1#7 | 成功（exit 0，1200x1400） | 返回通知列表 |
| `28-*`（未生成） | OSD | P7.4 OSD；8.1#6 | 有意未拍 | 旧版 OsdSurface.qml:125 glyphSlot 缺陷；以 `ref-04-osd.png` 替代 |
| `29-popup-light-theme.png` | POP-08/CFG-15 | P7.4 浅色主题；8.1#9 | 成功（exit 0，1200x1400） | 浅色弹窗 |
| `30-centre-light-theme.png` | POP-08/CFG-15 | P7.4 浅色中心；8.1#4/#9 | 成功（exit 0，1200x1400） | 浅色中心 |
| `31-popup-accent.png` | POP-08/CFG-16 | P7.4 强调色；8.1#9 | 成功（exit 0，1200x1400） | 深色 + #ff7a00 |
| `32-popup-zh-CN.png` | POP-09/CFG-14 | P7.4 zh_CN；8.1#11 | 成功（exit 0，1200x1400） | 即时切换中文，应用正文不译 |
| `33-centre-zh-CN.png` | POP-09/CFG-14 | P7.4 中心 zh_CN；8.1#11 | 成功（exit 0，1200x1400） | 中文中心 |
| `34-centre-system-zh-locale.png` | POP-09 | P7.4 system 跟随系统；8.1#11 | 成功（exit 0，1200x1400） | LANG=zh_CN.UTF-8，同 33 内容 |
| `35-centre-full-200.png` | CEN-11 | P7.4 历史满 200/DND；8.1#4 | 成功（exit 0，1200x1400） | 205 条发送成功，BULK 200 |
| `36-popup-narrow-scale125.png` | POP-10 | P7.4 宽度/缩放；8.1#9 | 成功（exit 0，1200x1400） | PopupWidth=320 + Scale=1.25 |
| `37-popup-scale150.png` | POP-10 | P7.4 缩放 150%；8.1#9 | 成功（exit 0，1200x1400） | Scale=1.5 |
| `38-popup-scale200.png` | POP-10 | P7.4 缩放 200%；8.1#9 | 成功（exit 0，1200x1400） | Scale=2.0 |
| `39-popup-scale060.png` | POP-10 | P7.4 Scale 0.6 边界；8.1#9 | 成功（exit 0，1200x1400） | Scale=0.6 |
| `ref-01-notification.png` | POP-01/ref | P7.4 弹窗；8.1#1/#2 | 引用（非本次 run） | 源 `screenshots/01-notification.png`，真实桌面 |
| `ref-02-grouping.png` | CEN-04/ref | P7.4 分组/折叠；8.1#4 | 引用（非本次 run） | 含 Show 4 more 折叠 |
| `ref-03-actions.png` | POP-04/05/06/ref | P7.4 动作/内联回复/进度；8.1#2/#10 | 引用（非本次 run） | 真实桌面组合 |
| `ref-04-osd.png` | OSD-01..05/ref | P7.4 OSD；8.1#6 | 引用（非本次 run） | 真实桌面 6 联 OSD |
| `ref-05-centre.png` | CEN-15/ref | P7.4 控制中心小组件；8.1#5 | 引用（非本次 run） | 真实桌面全 8 类组件 |
| `ref-06-busy.png` | POP-07/ref | P7.4 堆叠/忙碌；8.1#1/#3 | 引用（非本次 run） | 真实桌面 5 卡 + 3 waiting |

> `28-*` 未生成是有意为之：旧版 0.3.5 OSD 渲染缺陷，不将其伪造成验收图；编号保留以稳定引用。原始来源、尺寸与 SHA-256 见 `docs/notihub/ui-baseline/screenshot-sources.tsv` 与 `SHA256SUMS`。

## 3. P0 用户可见表面与关键状态盘点

### 3.1 通知弹窗

| ID | 表面 | 状态/变体 | 触发/入口 | 期望布局与交互验收点 | 截图/证据 | 证据类型 | 实拍 |
|---|---|---|---|---|---|---|---|
| POP-01 | 通知弹窗 | 标准单条，深色默认 | `org.freedesktop.Notifications.Notify`（脚本经 gdbus） | 应用名+图标、摘要、正文、时间；卡片靠屏幕右上；右上角有稍后/设置/关闭控件；不抢焦点（焦点行为源码/PRD） | `01-popup-single.png` | 隔离实拍 | 是 |
| POP-02 | 通知弹窗 | 同应用连续突发合并 | 同 app 连续发送 7 条（CoalesceThreshold=3，CoalesceWindowMs=20000） | 合并为单卡，标题/正文取合并结果（实拍 `Message 7`）；卡片层叠阴影表明可展开/计数；一次关闭清该合并组（ctl dismiss 返回 1） | `02-popup-coalesced.png` | 隔离实拍 | 是 |
| POP-03 | 通知弹窗 | critical + 长正文 | `urgency=2` + 超长正文 | critical 红色图标/应用名；正文自动换行，超长在尾部省略；卡片高度扩展但完整可见 | `03-popup-critical-long.png` | 隔离实拍 | 是 |
| POP-04 | 通知弹窗 | 动作按钮 | 通知带 actions（Calendar：Join、Remind me later） | 卡片底部显示动作按钮；点击动作触发对应 action 并关闭/更新卡片（点击未在本轮实拍验证）；默认动作可由点击卡片触发（PRD/源码） | `04-popup-actions.png` | 隔离实拍（布局）；点击=源码/PRD | 是（按钮）；交互否 |
| POP-05 | 通知弹窗 | 内联回复 | 通知带 inline-reply capability（Fractal：Reply to Marcus…） | 卡片内输入框 + Send 按钮；输入并提交回复（Enter/Send，PRD/源码）；弹窗打开时不应抢键盘焦点（PRD） | `05-popup-inline-reply.png` | 隔离实拍（布局）；提交未实拍 | 是（布局）；交互否 |
| POP-06 | 通知弹窗 | 进度卡 | 带 progress（Dolphin：Copying to Backup，30%，12 of 40 files） | 标题、进度条、`12 of 40 files` 文案；进度只读，无暂停/取消（PRD 8.3） | `06-popup-progress.png` | 隔离实拍 | 是 |
| POP-07 | 通知弹窗 | 堆叠上限/队列 | Limit=4，连续发 6 条不同 app | 实拍 3 张卡 + `3 waiting · Clear all` 胶囊；超出卡数进入等待队列；`Clear all` 清空所有弹窗 | `07-popup-stack-overflow.png`；`ref-06-busy.png`（真实桌面堆叠历史参考） | 隔离实拍 + 引用 | 是（另引用） |
| POP-08 | 通知弹窗 | 深/浅主题、强调色 | `Theme=dark/light`、`ThemeFile`、`AccentColor=#ff7a00` | 深色默认；浅色背景/文字；强调色用于进度/按钮/图标等强调元素；主题不改布局 | `29-popup-light-theme.png`（浅色弹窗）、`31-popup-accent.png`（深色+橙色 Accent test）、`01/03`（深色） | 隔离实拍 | 是 |
| POP-09 | 通知弹窗/中心 | 语言 en、zh_CN、system | `Language=en/zh_CN/system`（无重启即时生效，ctl 后 0.9s 截图） | 英文默认；zh_CN 界面文案中文（弹窗时间『刚刚』、中心『通知/勿扰模式/配置/清除/搜索通知』）；应用名/通知标题/正文保持原文不翻译；system 跟随 LANG（本环境 zh_CN.UTF-8，34 与 33 相同 sha 66e17b9a…） | `32-popup-zh-CN.png`、`33-centre-zh-CN.png`、`34-centre-system-zh-locale.png`；英文 `01/11` | 隔离实拍 | 是 |
| POP-10 | 通知弹窗 | 宽度与缩放边界 | PopupWidth=320/380（通过配置 ctl）、Scale=1.25/1.5/2.0/0.6 | 弹窗宽度按 PopupWidth 生效（320 窄卡换行）；Scale 放大/缩小整体 UI 与字号，0.6/2.0 边界仍完整可读；不改布局结构 | `36-popup-narrow-scale125.png`、`37-popup-scale150.png`、`38-popup-scale200.png`、`39-popup-scale060.png`；默认 `01` | 隔离实拍 | 是 |
| POP-11 | 通知弹窗 | 悬停暂停/超时 | 鼠标悬停卡片；`Timeout/HoverPause` | 悬停暂停倒计时，移出恢复；常规超时后自动关闭，critical TimeoutCritical=0 不自动关（PRD/源码）；本轮未做鼠标悬停实拍 | `qml/NotificationCard.qml`、PRD 7.4/8.1 | 源码/PRD | 否（未采集） |
| POP-12 | 通知弹窗 | 关闭单条/全部、稍后与取消 | 卡片关闭/稍后控件；`Clear all`；`glassosdctl snooze/snoozed` | 关闭单条仅移除该条；`Clear all` 清除全部弹窗；稍后按 SnoozeMinutes（10）重发，可在中心/CLI 取消（PRD/源码）；本轮仅拍 `Clear all` 按钮外观与 ctl 清理效果 | `07-popup-stack-overflow.png`；`capture-session.log` 中 `ctl dismiss` 返回 `dismissed N notification(s)` | 隔离实拍（按钮）+ 源码/PRD（交互） | 部分 |
| POP-13 | 通知弹窗 | 替换/去重/输入边界 | 同 `replace_id`/tag 更新；重复通知；超长/含标记文本 | 同 tag 替换旧卡而非新增；重复抑制；输入长度/标签/图片受限，不解析危险 markup（8.1 第1条）；本轮未专门实拍 | PRD 8.1 第1条、旧版源码 | 源码/PRD | 否（未采集） |
| POP-14 | 通知弹窗 | 图标与图片 | 标准图标（应用/警示）与通知 image | 左侧应用/警示图标显示；通知图片按约束缩放（8.1 第1条）；已实拍图标：`01/03/07`；大图/图片未实拍 | `01-popup-single.png`、`03-popup-critical-long.png`、`07-popup-stack-overflow.png` | 隔离实拍（图标） | 部分（图标是；图片否） |

### 3.2 OSD

| ID | 表面 | 状态/变体 | 触发/入口 | 期望布局与交互验收点 | 截图/证据 | 证据类型 | 实拍 |
|---|---|---|---|---|---|---|---|
| OSD-01 | OSD | 音量反馈（65%，分段胶囊） | `glassosdctl osd volume 65` 或控制 DBus `VolumeChanged` | 居中胶囊显示图标+百分比/分段；自动隐藏；不抢焦点 | `ref-04-osd.png`（第 1 联，1600x279 拼图） | 真实桌面引用 | 否（引用） |
| OSD-02 | OSD | 亮度反馈（85%） | `osd brightness 85` / `BrightnessChanged` | 胶囊显示太阳图标+85%；分段/进度与主题一致 | `ref-04-osd.png`（第 2 联） | 真实桌面引用 | 否（引用） |
| OSD-03 | OSD | 麦克风静音 | `osd mic mute` / `MicrophoneVolumeChanged` | 显示『Microphone Muted』/静音图标；自动隐藏 | `ref-04-osd.png`（第 3 联） | 真实桌面引用 | 否（引用） |
| OSD-04 | OSD | Caps Lock On / Off | 锁键状态观测（KWin lock state） | On 时高亮胶囊显示『Caps Lock On』；Off 时显示『Caps Lock Off』（淡化、短暂）；不抢焦点 | `ref-04-osd.png`（第 4、6 联） | 真实桌面引用 | 否（引用） |
| OSD-05 | OSD | Fn Lock On | 锁键状态观测 | 高亮胶囊显示『Fn Lock On』 | `ref-04-osd.png`（第 5 联） | 真实桌面引用 | 否（引用） |
| OSD-06 | OSD | 键盘背光/ShowText/进度反馈、外观与位置、自动隐藏、可选反馈音 | `KeyboardBrightnessChanged`、`ShowText`、`ShowProgress`、`[Osd]` 配置 | OSD 音量/麦克风/亮度/键盘背光等反馈与外观位置（8.1 第6条）；自动隐藏；可选声音；本轮无实拍（隔离会话无键盘背光工具/无声音服务；旧版 OSD 存在渲染缺陷） | PRD 8.1 第6条、`qml/OsdSurface.qml`、`glassosdctl osd` | 源码/PRD | 否（未采集） |
| OSD-07 | OSD | 当前 `build-local` 0.3.5 OSD 渲染现状（缺陷记录） | `osd volume/text` | 旧版 `qml/OsdSurface.qml:125` 在 `OsdModel.onChanged` 中调用不存在的 `glyphSlot.sync()`，抛 `ReferenceError: glyphSlot is not defined`，其后 `readout.sync()` 不执行，实拍胶囊图标槽/文字为空；**不冻结此缺陷为期望行为** | `capture-osd.log`（10 次 glyphSlot）；`docs/notihub/ui-baseline.md` §8.2 | 日志/源码 | 否（缺陷记录） |

### 3.3 通知中心

| ID | 表面 | 状态/变体 | 触发/入口 | 期望布局与交互验收点 | 截图/证据 | 证据类型 | 实拍 |
|---|---|---|---|---|---|---|---|
| CEN-01 | 通知中心 | 已有历史列表 + 底部组件，深色 | 点击顶栏铃铛 / `ctl history show`；本图用 show | 右对齐面板；标题 Notifications、Configure/Clear 按钮、DND 行、搜索框；历史按应用分组；底部 widgets（本隔离会话仅 buttons-grid 7 键） | `08-centre-existing-history.png` | 隔离实拍 | 是 |
| CEN-02 | 通知中心 | 空态（清理后） | 点击标题 Clear / `ctl history clear` | 清空后显示 `No notifications`；Clear 禁用；仍有 DND、搜索、Configure、底部组件 | `09-centre-empty.png` | 隔离实拍 | 是 |
| CEN-03 | 通知中心 | 空态 + 勿扰开启 | 点击 DND 行 / `ctl dnd on`；本图用 ctl 置位 | DND 行开关蓝色开启；空列表提示保留；勿扰时抑制弹窗但仍记录历史（35 验证） | `10-centre-empty-dnd.png` | 隔离实拍（状态）；点击切换=源码 | 是（状态） |
| CEN-04 | 通知中心 | 多分出组填充 | 发送 Mail 4 / Chat 4 / Calendar 2 / Updates 1 条 | 组头含 chevron、应用图标、应用名、计数、填充线、设置齿轮、关闭；默认折叠仅显示最新一条或按 AutoCollapseOver；`Mail 4`/`Chat 4` 折叠、`Calendar 2` 展开；顶部时间、正文摘要 | `11-centre-populated.png` | 隔离实拍 | 是 |
| CEN-05 | 通知中心 | 搜索过滤，组保持折叠 | 点击搜索框 (1000,140) 输入 `Inbox` | 搜索框显示 Inbox 且出现清除 X；仅保留匹配的 Mail 4 组（组头 + 折叠的一条 `Security alert`）；不匹配组隐藏 | `12-centre-search-group-collapsed.png` | 隔离实拍 | 是 |
| CEN-06 | 通知中心 | 展开分组 | 点击组头左区（如 900,181） | 组头 chevron 向下；展开显示该组全部 4 张通知卡（Weekly digest/Invoice 4021/Team sync/Security alert）；分组顺序保持 | `13-centre-group-expanded.png` | 隔离实拍 | 是 |
| CEN-07 | 通知中心 | 按应用钻取 + 应用设置卡 | 点击组头齿轮（约 1136,181） | 标题/搜索区下方出现 `SETTINGS FOR MAIL` 卡：Mute、Ignore、Never expire、Always collapsed 四个开关及说明；标题行出现蓝色 Show all；列表仅显示该应用；设置变更应持久化并影响弹窗/历史 | `14-centre-app-settings.png` | 隔离实拍（界面/开关布局） | 是 |
| CEN-08 | 通知中心 | 搜索单条结果（无组头） | 搜索 `Marcus` | 仅一条 Marcus（Chat）；单条结果不显示组头（符合 REQ-14 单条不分组）；搜索框保留输入与 X | `15-centre-search-results.png` | 隔离实拍 | 是 |
| CEN-09 | 通知中心 | Escape 清搜索并保留面板 | 搜索框有文本时按 Escape（fakeinput key 1） | 搜索框清空、面板保持打开、完整分组列表恢复；不关闭面板 | `16-centre-search-escape-cleared.png` | 隔离实拍 | 是 |
| CEN-10 | 通知中心 | 搜索无结果空态 | 输入 `qqqq` | 列表区显示 `No notifications`；搜索框保留 qqqq 与清除 X；底部组件仍在 | `17-centre-search-empty.png` | 隔离实拍 | 是 |
| CEN-11 | 通知中心 | 历史满容量 200 | DND on，连续发送 205 条（Bulk message 1..205）；205/205 成功 | 历史保留 200 条，组头 `BULK 200`，显示最新 `Bulk message 205`；最旧条目被淘汰；DND 不阻止历史记录；无弹窗 | `35-centre-full-200.png` | 隔离实拍 | 是 |
| CEN-12 | 通知中心 | 清空历史（Clear） | 点击标题栏 Clear（约 1157,30） | 清空全部历史，进入 `No notifications` 空态；DND/搜索/Configure/底部组件保留（由 08→09 验证） | `08` → `09`；`capture-session.log` 中 fakeinput click 1157 30 rc=0 | 隔离实拍 | 是 |
| CEN-13 | 通知中心 | Show all 清除应用过滤 | 进入应用钻取（14）后点击 Show all | 恢复显示全部组、标题回到 Notifications；Show all 仅在 groupFilter 非空时可见 | `14`（按钮可见）；`qml/HistoryPanel.qml:452-463` | 实拍（可见）+ 源码（行为） | 部分（点击未采集） |
| CEN-14 | 通知中心 | DND 开关行 | 点击 DND 行（约 1135,85） | 切换 DND 开/关；开启时抑制弹窗但继续记录历史（35）；关闭后恢复弹窗；配置视图不得写 DND | `10`（就绪状态）；`35`（DND 下入历史）；`qml/HistoryPanel.qml` | 实拍（状态）+ 源码 | 部分 |
| CEN-15 | 通知中心 | 控制中心 widgets：title、MPRIS、search、notifications、volume、dnd、backlight、buttons-grid | 顶部铃铛/`history show`；`[Appearance] Widgets` 编排 | 按编排顺序显示；title 标题行；search 搜索；notifications 历史列表；dnd 行；buttons-grid 7 键（wifi/bluetooth/dnd/settings/lock/reboot/power）；MPRIS 仅播放器在线显示；volume/backlight 仅在服务可用时显示（本隔离会话缺 MPRIS/音频/brightnessctl，08/11 仅见 7 键按钮网格，无 volume/backlight/MPRIS） | `08`、`11`（7 键部分）；`ref-05-centre.png`（真实桌面全组件参考）；环境工具探测见 §8.1 | 隔离实拍（部分）+ 引用 | 部分（引用补全） |
| CEN-16 | 通知中心/托盘 | 托盘图标、未读标记 | 系统托盘图标；未读通知状态 | 托盘图标显示未读计数/标记；中心清空/全部已读后消失；本轮隔离会话无托盘宿主，未实拍 | PRD 7.4、8.1 第4条 | PRD/源码 | 否（未采集） |
| CEN-17 | 通知中心 | Widgets 编排与兼容语义 | `[Appearance] Widgets` 配置（含/不含 notifications） | 缺省 8 类组件按顺序显示；Widgets 不含 notifications 时沿用旧语义：按内置顺序过滤并保留 title 与 notifications（即 notifications 组件仍保留），作为基线兼容行为（PRD 7.3 第35条） | PRD 7.3 第35条、`qml/HistoryPanel.qml` 各 widget Component | PRD/源码 | 否（未采集） |
| CEN-18 | 通知中心 | 历史持久化与恢复 | 重启守护后 history 保留（`HistoryLength=200`） | 历史跨会话恢复并保持分组/折叠状态规则；重启后列表仍在（本轮未做重启用例）；200 上限由 35 覆盖 | PRD 8.1 第4条 | PRD/源码 | 否（未采集） |

### 3.4 内置配置视图（实际 8 类）

| ID | 表面 | 状态/变体 | 触发/入口 | 期望布局与交互验收点 | 截图/证据 | 证据类型 | 实拍 |
|---|---|---|---|---|---|---|---|
| CFG-01 | 配置视图 | Basic display | 通知中心 Configure（约 1086,30）；左栏 Basic display（约 850,149） | 左栏 8 类导航；右侧标题 `Basic display`；显示 Language（system/en/zh_CN 单选）、Enable notification popups、Maximum popups on screen（4 popups）、History entries to keep（200 entries）、Newest history entries first、Show the N more hint 等基础项；说明文字与控件对齐；修改直接保存 | `18-config-basic.png` | 隔离实拍 | 是 |
| CFG-02 | 配置视图 | Panel configuration | 左栏 Panel configuration（约 184） | 面板位置/宽度/屏蔽等面板配置项；控件以当前值回显；保存直接写入配置 | `19-config-panel.png` | 隔离实拍 | 是 |
| CFG-03 | 配置视图 | Popups & timeouts | 左栏 Popups & timeouts（约 238） | 弹窗超时、堆叠上限、动画/位置/静音等弹窗与超时项；字段与默认值可编辑并回显 | `20-config-popups.png` | 隔离实拍 | 是 |
| CFG-04 | 配置视图 | Grouping & idle | 左栏 Grouping & idle（约 290） | 分组/合并阈值、空闲置/自动折叠/空闲阈值等；控件按配置回显；不出现错误控件 | `21-config-grouping.png` | 隔离实拍 | 是 |
| CFG-05 | 配置视图 | Privacy & integration | 左栏 Privacy & integration（约 342） | 锁屏隐私、门户/集成、忙碌静默等隐私与集成项；敏感项默认值安全；不写 DoNotDisturb | `22-config-privacy.png` | 隔离实拍 | 是 |
| CFG-06 | 配置视图 | Theme Configuration | 左栏 Theme Configuration（约 394） | Colour scheme（Dark/Light）；Theme file 列表（Built-in default + 复制 themes 中的 frosted/glass-dark/玻璃质感/liquid-glass/深色高级/material-dark/智控哑光夜/nord/rose/柔和立体）；Reload；Accent colour（预设 + Follow theme + 自定义 #3daee9）；Component styles 入口 | `23-config-theme.png` | 隔离实拍 | 是 |
| CFG-07 | 配置视图 | Font Configuration | 左栏 Font Configuration（约 446） | 字体族/字号等字体项；缺 `fonts.json` 时顶部红色错误条并回退默认；本轮隔离 HOME 无 fonts.json，因此显示错误条；字体选择/字号控件布局见 24 | `24-config-font.png` | 隔离实拍 | 是 |
| CFG-08 | 配置视图 | Application management | 左栏 Application management（约 498） | 标题 `Application management`，说明 `Choose an application or system service to configure its notifications.`；Refresh 按钮；应用列表（应用图标、显示名、desktop id）；点选应用进入按应用设置（7 项，本轮未逐个点击展开）；扫描失败/取消 Ignore 语义见 PRD 7.3 第33–34条 | `25-config-apps.png` | 隔离实拍（列表） | 是（列表）；应用详情未采集 |
| CFG-09 | 配置视图 | Test 按钮 | 配置顶栏 Test（18–27 顶部被标题部分遮挡，属旧版布局瑕疵） | 触发测试通知/测试反馈，验证配置生效；本轮未点击（避免干扰流程；应在隔离会话补测） | `18`–`27`（按钮可见）；源码/PRD | 实拍（可见）+ 源码 | 否（交互未采集） |
| CFG-10 | 配置视图 | Restart 按钮 | 配置顶栏 Restart | 重启守护进程使需重启项生效；本轮未点击（避免中断采集）；阶段 2 在隔离会话验证不丢配置/历史 | `18`–`27`（按钮可见） | 实拍（可见）+ 源码 | 否（交互未采集） |
| CFG-11 | 配置视图 | Back 返回通知列表 | 点击顶栏 Back（约 1157,30） | 关闭配置视图，返回通知中心列表；历史与搜索状态保留 | `26-config-back-returns-list.png` | 隔离实拍 | 是 |
| CFG-12 | 配置视图 | Escape 优先返回通知列表 | 配置打开时按 Escape（key 1） | Escape 先关闭配置视图回到通知列表，而不是关闭整个面板（PRD 7.4；HistoryPanel Keys.onEscapePressed） | `27-config-escape-returns-list.png`；`qml/HistoryPanel.qml:417-422` | 隔离实拍 | 是 |
| CFG-13 | 配置视图 | 保存提示与错误条 | 18–27 所有配置页顶部 | 副标题 `Changes are saved directly to ~/.config/...`；配置缺省/缺失时顶部红色错误条，显示具体错误原因并在修复前持续；实拍错误条：`Font configuration file not found: /tmp/nh-ui-baseline-final2/config/glassosd/fonts.json. Using defaults.` | `18`–`27`（全部可见红条与副标题） | 隔离实拍 | 是 |
| CFG-14 | 配置视图 | Language 即时生效 | Basic display 切换 Language / `ctl set Language` | 切换 system/en/zh_CN 后界面文案即时更新（本基线用 ctl 切换、0.9s 后截图，无重启）；无需 KF6 版本重启提示（REQ-06） | `18`（选项）、`32`/`33`/`34` | 隔离实拍 | 是 |
| CFG-15 | 配置视图 | 主题选择与热重载 | Theme Configuration 下拉/列表、Reload；`ctl theme/theme-file` | 选择内置 preset 或 JSON 主题，颜色方案 Dark/Light；Reload 重新加载主题文件；浅色主题截图 29/30；主题文件列表 23 | `23-config-theme.png`、`29-popup-light-theme.png`、`30-centre-light-theme.png` | 隔离实拍 | 是 |
| CFG-16 | 配置视图 | 强调色选择 | Accent colour 预设 / Follow theme / 自定义色 | 预设色块与自定义颜色输入；切换后弹窗/面板强调元素更新（31 为 #ff7a00）；Follow theme 跟随主题 | `23`、`31-popup-accent.png` | 隔离实拍 | 是 |
| CFG-17 | 配置视图 | 组件样式编辑 | Component styles 区域 | 各组件样式参数（圆角/透明度/字体等）可编辑并即时生效；本轮仅拍到 23 的 Component styles 入口/标题，未展开编辑 | `23-config-theme.png` | 隔离实拍（入口） | 部分 |
| CFG-18 | 配置视图 | 应用管理 Refresh 与失败态 | 点击 Refresh；模拟扫描失败（PRD 7.3 第33条） | Refresh 重扫应用列表；扫描失败保留上一次成功列表并显示错误条；取消 Ignore 后 Enabled 恢复为忽略前的值（7.3 第34条）；本轮仅拍到列表和 Refresh 按钮 | `25-config-apps.png` | 隔离实拍（列表） | 否（交互/失败态未采集） |
| CFG-19 | 配置视图 | 按应用 7 项设置 | 应用管理选择应用 / 中心齿轮设置卡 | 按应用 7 项设置（PRD 8.1 第7条）可读写；中心快捷卡实拍显示其中 4 项（Mute/Ignore/Never expire/Always collapsed）；其余项（如声音/弹窗/历史等）需在 25 中逐应用点击核对，本轮未逐一实拍 | `14-centre-app-settings.png`（4 项）、`25-config-apps.png` | 隔离实拍（4 项/列表） | 部分 |
| CFG-20 | 迁移提示 | 旧系统配置 / 旧 portals.conf 一次性只读提示条 | 存在旧 `/etc/xdg/glassosd` 配置或旧 portals.conf 时，在通知中心与配置视图顶部显示 | 提示条说明发现旧配置/旧门户并仅只读展示，不自动改写；提供关闭后不再重复；本轮隔离 HOME 无旧文件、`XDG_CONFIG_DIRS` 为空，因此未出现也未实拍 | PRD 7.4；源码 | PRD/源码 | 否（未采集） |
| CFG-21 | 配置视图 | 配置禁用/只读/写失败 | 配置文件只读、损坏、缺省回退 | 只读时字段禁用或写入失败显示错误条且保留原值；损坏文件回退默认并提示；恢复可写后错误消失；本轮只覆盖 `fonts.json` 缺失错误条 | `18`–`27`（fonts.json 错误条）；其它场景未采集 | 实拍（部分） | 部分 |
| CFG-22 | 配置视图 | 不写入 DoNotDisturb | 任意配置视图修改/保存 | 配置视图无 DND 控件且不写 `DoNotDisturb`；DND 只由中心开关/CLI 控制（PRD 7.4）；18–25 实拍均无 DND 开关，源码需阶段 2 核对写入路径 | `18`–`25` | 隔离实拍（无控件） | 部分 |

### 3.5 迁移、错误与空状态（补充盘点）

| ID | 表面 | 状态/变体 | 触发/入口 | 期望布局与交互验收点 | 截图/证据 | 证据类型 | 实拍 |
|---|---|---|---|---|---|---|---|
| MIG-01 | 通知中心/配置 | 旧系统配置只读提示条 | 检测到旧系统配置 | 顶部提示条、只读；用户关闭后不再重复出现（PRD 7.4）；不得自动修改系统配置 | —（未采集） | PRD/源码 | 否（未采集） |
| MIG-02 | 通知中心/配置 | 旧 portals.conf 提示条 | 检测到旧 `portals.conf` | 同上，仅提示不自动改写（PRD 8.3） | —（未采集） | PRD/源码 | 否（未采集） |
| MIG-03 | 弹窗/中心 | 主题缺失或损坏回退 | 主题文件缺失/JSON 损坏 | 回退到内置默认主题并在日志/界面提示；不崩溃、不空白；本轮未注入损坏主题 | —（未采集） | PRD/源码 | 否（未采集） |
| MIG-04 | 配置视图 | 字体配置缺失回退 | 无 `fonts.json` | 使用默认字体并显示红色错误条：`Font configuration file not found: <path>. Using defaults.`；修复后恢复 | `18`–`27` | 隔离实拍 | 是 |
| MIG-05 | 配置视图 | 应用扫描失败保留旧列表 | 扫描失败 | 保留上一次成功列表并显示错误条（PRD 7.3 第33条） | —（未采集） | PRD | 否（未采集） |
| MIG-06 | 配置视图/中心 | 取消 Ignore 后 Enabled 恢复 | 取消应用 Ignore | Enabled 恢复为执行忽略前的值（PRD 7.3 第34条） | —（未采集） | PRD | 否（未采集） |
| MIG-07 | 通知中心 | 空历史/无搜索结果/搜索后恢复 | 见 CEN-02/05/09/10/17 | 空态、无结果与 Escape 恢复行为一致 | `09`、`12`、`15`、`16`、`17` | 隔离实拍 | 是 |
| MIG-08 | 弹窗/中心 | 主题/字体/强调色组合 | 见 POP-08/09/10、CFG-15/16/17 | 深/浅+强调色+语言+缩放在同一构建中可叠加 | `29`–`39` | 隔离实拍 | 是 |

## 4. 交互验收清单

下表给出阶段 2 可逐条对照的操作与期望；「已验证」列仅表示阶段 0 有实拍/日志证据，未验证项必须在阶段 2 隔离会话补测。

| ID | 交互 | 操作/入口 | 期望结果 | 阶段0证据/状态 |
|---|---|---|---|---|
| IN-01 | 悬停暂停 | 鼠标移入弹窗卡片，停留后移出；观察 Timeout 倒计时 | 悬停期间不自动关闭，移出后继续剩余超时；critical 不受影响 | 未验证（源码/PRD） |
| IN-02 | 点击动作 | 点击弹窗动作按钮（04 Join/Remind me later） | 触发对应 action；按通知行为关闭/更新卡片 | 未验证（按钮实拍） |
| IN-03 | 默认动作 | 点击弹窗正文/卡片 | 若通知带默认 action 则触发；无默认 action 时按源码行为处理（打开应用/无动作） | 未验证（PRD/源码） |
| IN-04 | 关闭单条 | 点击卡片关闭 X | 仅移除该条；同组计数/列表更新；历史对应项移除 | 未验证（控件可见 03/07） |
| IN-05 | 关闭全部/清空 | 点击弹窗 `Clear all`；点击中心标题 Clear | `Clear all` 清空所有弹窗（含 waiting）；中心 Clear 清空历史并进入空态 | 中心 Clear 已验证（08→09）；弹窗 Clear all 未点击 |
| IN-06 | 稍后提醒/取消 | 点击稍后控件或 `glassosdctl snooze`；中心/CLI 取消 | 稍后 SnoozeMinutes（默认10）后重发；可取消待提醒项 | 未验证（PRD/源码） |
| IN-07 | 搜索过滤 | 点击搜索框输入 Inbox | 实时过滤，组头保留；显示清除 X | 已验证：12（Inbox→Mail 4 折叠） |
| IN-08 | 搜索清除/Escape | 搜索 Marcus 后按 Escape | 第一次 Escape 清搜索并保留面板；搜索为空时再 Escape 关闭面板 | 已验证清搜索保留面板：16；再 Escape 关面板未截图（源码） |
| IN-09 | 分组展开/折叠 | 点击组头左区 | 折叠仅显最新/首条；展开显示该组全部；chevron/计数同步 | 已验证折叠→展开：12→13；展开→折叠未单独拍（源码/同控件） |
| IN-10 | 应用钻取/设置 | 点击组头齿轮 | 进入该应用视图，显示 Settings for <App> 卡与 Show all；列表只显示该应用；设置可改 | 已验证进入与界面：14；修改持久化未验证 |
| IN-11 | Show all | 应用钻取视图点击 Show all | 清除应用过滤，恢复全部组与 Notifications 标题 | 未验证（14 按钮可见；源码） |
| IN-12 | 历史清空 | 点击标题 Clear | 清空历史显示 No notifications；Clear 禁用 | 已验证：08→09 |
| IN-13 | DND 切换 | 点击 DND 行 | 开关切换；开启时抑制弹窗但记录历史；关闭恢复弹窗 | 状态已验证（10、35）；点击切换未执行（脚本用 ctl dnd） |
| IN-14 | 通知中心打开/关闭 | 顶栏铃铛、`history show/hide`、Escape | 打开/关闭面板；Escape 在配置打开时先回列表；否则关面板 | 打开/关闭由 ctl 与 Back 验证；Escape 关列表未单独拍 |
| IN-15 | 配置分类切换 | 点击左栏 8 类 | 右侧切换到对应配置页；选中态高亮；字段按当前值显示 | 已验证：18–25 全部 |
| IN-16 | Test | 点击配置 Test | 发送测试通知/验证配置；不写用户真实服务（阶段 2 在隔离会话） | 未验证（按钮可见 18–27） |
| IN-17 | Restart | 点击配置 Restart | 重启守护，配置/历史保持；界面不崩溃；隔离测试不干扰真实桌面 | 未验证（按钮可见 18–27） |
| IN-18 | Back | 点击配置 Back | 返回通知列表，历史/搜索状态保留 | 已验证：26 |
| IN-19 | 配置 Escape 优先级 | 配置视图按 Escape | 先返回通知列表（不关面板）；回列表后再 Escape 才关面板 | 已验证第一步：27 |
| IN-20 | 拖动/宽度/Reset | 拖动弹窗或中心内边/Reset 控件；`PopupWidth`/`PanelWidth` | 宽度可调并持久化；Reset 恢复默认；缩放边界见 POP-10 | 未验证（PRD 7.4；本轮仅用配置设宽度 320 拍 36） |
| IN-21 | 键盘路径 | Escape、Enter/Return、文字输入 | 搜索文字输入可用；Escape 符合上下文；配置视图打开时 Escape 优先返回通知列表；弹窗与 OSD 不抢焦点；完整 Tab 遍历/屏幕阅读器属 P1 不验收 | 文字输入已验证（12/15/17）；Escape 已验证（16/27）；Enter/不抢焦点未验证 |
| IN-22 | Refresh 与失败态 | Application management 点击 Refresh；模拟扫描失败 | 重扫列表；失败保留上次成功列表并显示错误条 | 未验证（按钮可见 25） |
| IN-23 | 取消 Ignore | 应用设置取消 Ignore | Enabled 恢复为忽略前值 | 未验证（PRD 7.3 第34条） |
| IN-24 | 旧提示条关闭 | 旧系统配置/portals.conf 提示出现后关闭 | 关闭后本次及后续不重复出现（会话级/持久化按 PRD）；不自动改系统配置 | 未验证（未构造旧配置） |

## 5. 状态覆盖矩阵（对照 PRD 7.4 状态清单）

| 状态 | 覆盖证据 | 结论 |
|---|---|---|
| en | `01`–`27`（英文界面）；`32`–`34` 对照 | 已实拍 |
| zh_CN | `32` 弹窗、`33` 中心（即时切换） | 已实拍 |
| system 跟随系统 | `34`（Language=system，LANG=zh_CN.UTF-8，中文中心；与 33 同 sha） | 已实拍 |
| 缩放 100%（默认） | 所有 38 张 1200x1400；`01` 等 | 已实拍 |
| 缩放 125% | `36`（同时 PopupWidth=320） | 已实拍（弹窗） |
| 缩放 150% | `37` | 已实拍（弹窗） |
| 缩放 200% | `38` | 已实拍（弹窗） |
| Scale 0.6 下边界 | `39` | 已实拍（弹窗） |
| 单屏 | 嵌套 KWin 单 virtual 输出 1200x1400（所有图） | 已实拍（单输出） |
| 多屏/输出回退 | 未构造多输出；嵌套虚拟单输出 | 未采集（PRD/源码替代） |
| 空态 | `09`（无历史）、`10`（空+DND）、`17`（搜索无结果） | 已实拍 |
| 历史满容量 200 | `35`（BULK 200，205 条发送成功） | 已实拍 |
| 长文本 | `03`（critical 长正文换行/省略） | 已实拍 |
| 锁屏 | `--no-lockscreen` 嵌套会话；未测 | 未采集（PRD/源码替代） |
| 勿扰 DND | `10`（空+DND 行）、`35`（DND 下 205 条均入历史、无弹窗） | 已实拍 |
| Inhibit / 忙碌静默 / 屏幕共享抑制 | 隔离环境无对应服务/应用抑制声明 | 未采集（PRD/源码替代） |
| 深色/浅色/强调色 | `01/03/11`（深）、`29/30`（浅）、`31`（深+橙） | 已实拍 |
| 配置缺省 | `18`–`25`（默认配置，除演示主题/语言等）；`18` 显示默认值 | 已实拍 |
| 配置错误提示 | `18`–`27` 红色字体缺失错误条 | 已实拍 |
| 配置禁用/只读 | 仅字体缺失错误条；只读/写失败/禁用控件未构造 | 部分未采集 |
| 旧配置/旧门户提示出现 | 隔离 HOME 无旧文件、`XDG_CONFIG_DIRS` 为空；未出现 | 未采集 |
| 旧提示关闭后不重复 | 同上 | 未采集 |
| 主题缺失/损坏回退 | 未注入缺失/损坏主题 | 未采集 |
| 字体配置缺失回退 | `18`–`27` + `capture-osd.log` | 已实拍 |
| DoNotDisturb 不由配置视图写入 | `18`–`25` 无 DND 控件（实拍）；写路径源码核对待阶段2 | 部分（界面已证，运行写入未测） |
| 托盘图标/未读标记 | 隔离会话无托盘宿主 | 未采集 |

## 6. P0 覆盖映射（PRD 7.4 → 本基线）

| PRD 7.4 项 | 对应用例 | 覆盖状态 | 缺口说明 |
|---|---|---|---|
| OSD：音量/亮度/麦克风/键盘背光/锁键提示/外观位置/自动隐藏 | OSD-01..07 | **部分（仅引用）** | 旧版 0.3.5 OSD 渲染缺陷；键盘背光/外观/位置/反馈音未采集；ref-04 为真实桌面 6 联参考 |
| 通知弹窗：标题/正文/图标/动作/进度/堆叠/合并 | POP-01..14 | **大部分实拍，交互部分未验证** | 核心布局/合并/critical/动作按钮/内联回复/进度/堆叠/主题/语言/缩放已实拍；悬停、点击动作/默认动作、稍后、单条关闭、Show all、拖动/Reset 未实跑 |
| 通知中心：历史列表/分组/折叠/应用钻取/搜索/未读/清空 | CEN-01..18 | **大部分实拍，部分未验证** | 列表/空态/DND/分组/折叠/钻取/搜索/Escape/满容量/Clear 已实拍；Show all 点击、未读/托盘、持久化、折叠反向未实跑 |
| 控制中心小组件：title/MPRIS/search/notifications/volume/dnd/backlight/buttons-grid | CEN-15、CEN-17；ref-05 | **部分（引用补全）** | 隔离会话缺 MPRIS/音频/亮度服务，只有 7 键 buttons-grid；Widgets 编排/旧语义未实拍 |
| 配置视图 7 类（Basic/Panel/Popups/Grouping/Privacy/Theme/App management） | CFG-01..08 | **实拍 8 类** | 实际多出 Font Configuration（第8类）；PRD 名称 Theme 对应实际 Theme Configuration；需验收人确认 8 类口径 |
| Test/Restart/Back/保存提示/错误条 | CFG-09..13 | **部分** | Back/Escape/保存副标题/错误条已实拍；Test/Restart 未点击；错误条只触发字体缺失 |
| 旧系统配置与旧 portals.conf 一次性只读提示条 | CFG-20、MIG-01/02 | **未采集** | 隔离 HOME 未构造旧文件；PRD/源码替代 |
| 应用管理与按应用设置 | CFG-08/18/19、CEN-07、MIG-05/06 | **部分** | 应用列表/Refresh 按钮/中心 4 项开关已实拍；7 项详情、Refresh 失败、Ignore 撤销语义未实跑 |
| 主题选择/强调色/组件样式编辑/字体字号 | CFG-06/07/15/16/17、POP-08/10 | **部分** | 主题选择/强调色/字体页/深浅色已实拍；组件样式编辑展开、字体选择/字号交互未实跑 |
| 托盘图标与未读标记 | CEN-16 | **未采集** | 无托盘宿主 |
| 规则与焦点模式（无专用界面） | 无专用 UI（见 §8.1「规则引擎/焦点模式行为」） | **未采集（无 UI）** | 通过配置/CLI；本轮未跑规则/静默/屏蔽行为；阶段 2 用 CLI+历史/展示验证 |
| 状态覆盖（语言/缩放/多屏/空/满/长/DND/锁屏/抑制/主题/缺失/旧提示/回退） | §5 状态矩阵 | **部分** | 多屏、锁屏、Inhibit/忙碌/共享、旧提示、主题回退、只读、托盘未采集 |
| 交互清单（悬停/动作/关闭/稍后/搜索/分组/Show all/Refresh/拖动/Test/Restart/Back/键盘） | §4 IN-01..24 | **部分** | 已验证：搜索输入/Escape、分组展开、钻取进入、Clear、Back、配置 Escape、分类切换；其余见 IN 表 |

## 7. PRD-glassosd 8.1 验收样例编号（供阶段 2 对照）

以下按 `docs/prd/PRD-glassosd.md` §8.1 的 11 个条目拟定编号；不是修改 PRD，仅为阶段 2 逐项提供可执行证据时引用。

| 编号 | PRD 8.1 条目（摘要） | 对应基线用例 | 阶段 2 需补的最小证据 |
|---|---|---|---|
| ACC-01 | 标准通知与 KDE 扩展、输入边界保护；弹窗上限/队列、合并、替换、重复抑制、超时、悬停、空闲、稍后、全部关闭 | POP-01..03、07、11–14；CEN-11；ref-06 | 自动化：替换 tag、重复抑制、超时/悬停、稍后/取消、Clear all；长文本/危险输入边界 |
| ACC-02 | 弹窗交互、动作与内联回复、通知声音 | POP-04、05、POP-14；部署/声音未采集 | 点击动作/默认动作事件回传；内联回复 Enter/Send；通知声音开关/静音 |
| ACC-03 | 勿扰、主动抑制、忙碌静默、锁屏三模式、应用锁屏提示、屏幕共享抑制 | CEN-14、CEN-35（仅 DND）；锁屏/Inhibit/忙碌/屏幕共享未采集 | 锁屏模式/Inhibit/忙碌/共享下弹窗抑制与历史展示；应用锁屏提示 |
| ACC-04 | 历史记录、持久化与恢复；通知中心的分组、折叠、钻取、搜索、清空、未读、托盘标记、焦点与关闭规则 | CEN-01..18、CEN-16（未）、CFG-22 | 重启后历史恢复、未读/托盘标记、焦点规则、Show all、折叠反向 |
| ACC-05 | 控制中心小组件：MPRIS、音量、亮度、勿扰行、按钮网格与组件编排 | CEN-15/17、ref-05；隔离仅 7 键 | 补齐 MPRIS/音频/亮度服务环境；Widgets 编排顺序与不含 notifications 语义 |
| ACC-06 | OSD：音量/麦克风/亮度/键盘背光等反馈、锁键提示、外观与位置、自动隐藏与可选反馈音 | OSD-01..07、ref-04 | 在修复 OSD 渲染或明确降级后补采；键盘背光/外观位置/自动隐藏/反馈音测试 |
| ACC-07 | 配置视图 7 类、主题选择与组件样式编辑、应用管理、按应用 7 项设置 | CFG-01..08、15–19；实拍 8 类 | 8 类口径确认；Test/Restart；组件样式展开编辑；应用 7 项设置 CRUD；扫描失败/Ignore 撤销 |
| ACC-08 | 规则引擎与焦点模式；`run` 命令非 shell 执行与安全约束 | 无专用 UI；见 §8 | CLI/配置文件规则、静默/允许/屏蔽对历史和弹窗影响；`run` 直接执行与输入安全 |
| ACC-09 | JSON 主题、热重载、主题回退、缩放/字号、位置/多屏/层级 | CFG-15..16、POP-08/10、29–31、36–39 | 损坏/缺失主题回退、热重载、字号、多屏/输出回退、层级 |
| ACC-10 | xdg-desktop-portal 通知直连/中继、门户身份隔离、KIO 任务、Unity LauncherEntry 进度 | POP-06（进度卡）、其余未采集 | 门户直连/中继与身份隔离；KIO/Unity 进度更新/只读语义 |
| ACC-11 | 英文与简体中文界面；`glassosdctl` 全套命令；配置/数据恢复；模块开关；导出/导入；系统默认预设与构建基线 | POP-09/32–34；其余未采集 | en/zh_CN 全界面术语；ctl 全命令；恢复/模块/导入导出；预设与构建基线 |

> 说明：PRD 8.1 第1条含声音、第3条含锁屏/抑制、第4条含未读/托盘等，其 UI 基线证据不足，阶段 2 不得以「已冻结截图」替代运行时行为测试。

## 8. 未采集项、原因与替代证据；旧版现状记录

### 8.1 未采集/仅引用项

| 项 | 原因 | 替代证据 / 阶段 2 处理 |
|---|---|---|
| OSD 运行时截图（音量/亮度/麦克风/锁键/键盘背光） | `build-local/glassosd` 0.3.5 的 `qml/OsdSurface.qml:125` 调用不存在的 `glyphSlot.sync()`，抛 `ReferenceError: glyphSlot is not defined`（日志 10 次），导致图标槽/文字空，不能作为验收实拍；且 OSD 显示窗口 <1.1s，需极窄时机抓取。最终捕获脚本有意跳过 OSD 拍摄 | `ref-04-osd.png`（既有真实桌面 6 联：音量/亮度/Microphone Muted/Caps Lock On/Fn Lock On/Caps Lock Off，1600x279）；阶段 2 须修复/替换实现后补自动截图或按设计验证 |
| 控制中心 MPRIS/volume/backlight 小组件、全 8 类 widgets 同时显示 | 隔离嵌套会话无 MPRIS 播放器；PipeWire 不可用（`wpctl` 存在但 `pa_context_connect() failed: Connection refused`）；无 `brightnessctl`（亮度服务不可用）；无 `rfkill`。08/11 只有 buttons-grid 7 键（wifi/bluetooth/dnd/settings/lock/reboot/power） | `ref-05-centre.png`（真实桌面：MPRIS/搜索/notifications/volume/brightness/DND/buttons 全组件）；阶段 2 用 fake MPRIS/带音频服务的隔离环境补测 |
| 托盘图标、未读标记 | 嵌套会话无托盘宿主/无顶栏；未启动真实桌面托盘 | 无既有专用截图；PRD 8.1 第4条 + 源码；阶段 2 在真实桌面隔离会话补测 |
| 悬停暂停、点击动作/默认动作、稍后/取消、单条关闭、清空 waiting | 本轮以截图清单为主，未为每项交互编写点击脚本；fakeinput 可用但未执行这些点击 | 04/07 显示按钮/控件；源码+PRD；阶段 2 自动化点击并校验 D-Bus ActionInvoked/NotificationClosed 与历史 |
| Test、Restart 按钮行为 | 担心 Restart 中断采集/会话；Test 可能干扰采集流程 | 18–27 显示按钮但标题与按钮在 380 宽下重叠（旧版瑕疵）；阶段 2 隔离会话点击验证 |
| 拖动弹窗/中心内边调整宽度与 Reset | 未脚本化拖拽；仅通过配置设 PopupWidth=320 并拍 36 | PRD 7.4；阶段 2 用 fakeinput 拖动并验证持久化/Reset |
| Show all 点击、Refresh/扫描失败、取消 Ignore | 进入 14 后未继续点击 Show all；未模拟数据库/扫描失败与 Ignore 撤销 | 14 按钮可见 + 源码；25 列表/Refresh 可见；PRD 7.3 第33–34 条；阶段 2 补测 |
| 旧系统配置与旧 `portals.conf` 提示条及关闭后不重复 | 隔离 HOME/`XDG_CONFIG_DIRS` 无旧文件，也未构造 | PRD 7.4/8.3；阶段 2 设置临时 HOME 放旧文件后实拍 |
| 主题缺失/损坏回退、主题热重载、字体选择/字号 | 未注入损坏主题；字体页仅拍默认+缺 fonts.json 错误条；主题选择/强调色已拍但热重载/回退未拍 | 23/29/30/31 现有主题/强调色；阶段 2 构造缺失/损坏主题与字体选择交互 |
| 多屏/输出回退、Output 配置 | 嵌套 KWin 只建单个 virtual 输出 1200x1400，无第二输出 | PRD 8.1 第9条/7.4；阶段 2 多输出嵌套或真实多屏隔离验证 |
| 锁屏、Inhibit、忙碌静默、屏幕共享抑制 | 嵌套 `--no-lockscreen`，无 session lock/inhibit 服务；未在真实桌面制造共享 | PRD 8.1 第3条/7.4；阶段 2 需假服务或真实隔离会话；本轮仅 DND 已实拍（10/35） |
| 配置只读/损坏/禁用、应用 7 项设置详情 | 仅覆盖 fonts.json 缺失错误条；未 chmod 只读/损坏配置；未逐应用点开 25 的详情 | 18–27 错误条；25 应用列表；PRD 7.3 第33–34条；阶段 2 补 |
| 规则引擎/焦点模式行为 | 无专用 UI；本轮未用 CLI 建规则/焦点并截图（PRD 7.4 明确沿用配置/CLI） | 源码 + PRD；阶段 2 用 `glassosdctl rules/focus` 与隔离通知验证静默/允许/屏蔽及历史保留 |
| KIO/Unity LauncherEntry 进度、xdg-desktop-portal 直连/中继/身份隔离、通知声音 | 隔离环境无对应服务/门户请求；本轮未构造 | POP-06 进度卡（Copying to Backup）；PRD 8.1 第10条/第2条；阶段 2 使用 portal 客户端/假 KIO 服务测试 |
| 完整 Tab 遍历/焦点环/屏幕阅读器 | 属 P1（REQ-52），PRD 明确不纳入首版 | 不在阶段 0 冻结范围；阶段 2 不做 |
| `glassosdctl search` 与搜索框同步路径 | 旧版 `HistoryPanel.qml:731` 的 `trimmed` TypeError 使模型搜索信号无法回填搜索框文本；直接键入搜索可用（12/15/16/17 已验证） | 该问题为旧版缺陷，不作为用户交互期望；阶段 2 按行为规范重新实现搜索（键入、清除、Escape、空结果），不要求保留报错 |

### 8.2 旧版 0.3.5 观察到的缺陷（记录，不冻结为期望）

1. **OSD 空白**：`qrc:/qt/qml/org/glassosd/ui/qml/OsdSurface.qml:125: ReferenceError: glyphSlot is not defined`（`capture-osd.log` 10 次）；`glyphSlot.sync()` 不存在，`readout.sync()` 不再执行。影响 OSD 截图采集，旧版 OSD 本身不满足外观验收。
2. **搜索同步异常**：`qrc:/qt/qml/org/glassosd/ui/qml/HistoryPanel.qml:731: TypeError: Property 'trimmed' of object  is not a function`（268 次）；实际 UI 键入仍驱动搜索（12/15/16/17），但 `ctl search` 无法回填搜索框，并按 Escape 时 `searchInput` 误以为无文本。
3. **配置视图警告**：`NotifyConfigView.qml:2422/2424 ReferenceError: shown is not defined`（2 次）；界面仍正常显示。
4. **配置顶栏重叠**：380 宽右侧配置视图中 `Notification settings` 标题与 `Test`/`Restart` 按钮重叠（18–27）；不要求阶段 2 像素复刻，但不得因此遮挡可操作按钮。
5. **缺 fonts.json 错误条**：临时 HOME 无 `config/glassosd/fonts.json` 时，所有配置页顶部红色条：`Font configuration file not found: /tmp/nh-ui-baseline-final2/config/glassosd/fonts.json. Using defaults.`；作为「缺失文件回退」现状证据，不表示正式默认环境必有此错误。
6. **Enabled=false 行为异常（run1 观察）**：`src/main.cpp:641-644` 在 `Enabled=false` 时停止对外提供 `org.freedesktop.Notifications` 服务，run1 设置后发送通知失败/守护退出；这与配置页说明「禁用弹窗后通知仍进入中心」及 PRD 7.4 的禁用状态存在冲突。最终采集全程保持 `Enabled=true`，未纳入截图；阶段 2 按 PRD/REQ-06 行为实现，需验收人确认不把旧缺陷当基线。
7. **`glassosdctl theme-file ''` 不是复位**：无参数仅打印当前值；复位需 `theme-file reset/none/default`（capture.sh 已用 reset 修复 29/30 后主题残留问题）；属 CLI 用法现状，非界面行为。

## 9. 待验收人确认的问题

1. **7 类还是 8 类**：PRD 7.4/7.3 第22条写「7 类」，旧版实际 8 类（多 `Font Configuration`）。建议冻结 8 类：Basic display、Panel configuration、Popups & timeouts、Grouping & idle、Privacy & integration、Theme Configuration、Font Configuration、Application management；请确认是否同意在基线中按 8 类验收，并同步修正 PRD 措辞或说明 Font 归入 Theme。
2. **OSD 仅引用**：旧版 0.3.5 OSD 有渲染缺陷，仅 `ref-04-osd.png` 作真实桌面 6 联参考。请确认阶段 0 是否接受「OSD 外观以 ref-04 为意图参考、运行时缺陷记录为已知问题」，还是要求用修复后的二进制补拍 OSD（需改旧版/新构建，超出本轮不改 QML 的限制）。
3. **控制中心全组件仅引用**：隔离会话缺 MPRIS/音频/亮度服务，只有 7 键 buttons-grid；请确认接受 `ref-05-centre.png` 作全组件意图参考，并在阶段 2 用带服务的隔离环境补测。
4. **按应用 4 项 vs 7 项**：中心快捷卡实拍仅 4 项（Mute/Ignore/Never expire/Always collapsed）；PRD 8.1 称按应用 7 项设置。请确认其余 3 项位于 Application management 详情页，并在阶段 2 逐项核对（本轮未展开）。
5. **旧版缺陷不冻结**：trimmed/shown/glyphSlot QML 报错、配置顶栏重叠、Enabled=false 服务停止等不纳入期望行为；请确认。
6. **未采集项接受方式**：§8.1 列表中的交互/服务类项无实拍，以源码/PRD/引用图替代，并在阶段 2 补测；请确认这种分层冻结方式可接受，或指定必须在本阶段补拍的项目。

## 10. 冻结签名区（待验收人确认）

### 10.1 需确认的截图清单（逐项勾选）

- [ ] **通知弹窗核心（隔离实拍）**：`01-popup-single.png`、`02-popup-coalesced.png`、`03-popup-critical-long.png`、`04-popup-actions.png`、`05-popup-inline-reply.png`、`06-popup-progress.png`、`07-popup-stack-overflow.png`。
- [ ] **通知弹窗主题/语言/缩放（隔离实拍）**：`29-popup-light-theme.png`、`31-popup-accent.png`、`32-popup-zh-CN.png`、`36-popup-narrow-scale125.png`、`37-popup-scale150.png`、`38-popup-scale200.png`、`39-popup-scale060.png`。
- [ ] **通知中心（隔离实拍）**：`08-centre-existing-history.png`、`09-centre-empty.png`、`10-centre-empty-dnd.png`、`11-centre-populated.png`、`12-centre-search-group-collapsed.png`、`13-centre-group-expanded.png`、`14-centre-app-settings.png`、`15-centre-search-results.png`、`16-centre-search-escape-cleared.png`、`17-centre-search-empty.png`、`30-centre-light-theme.png`、`33-centre-zh-CN.png`、`34-centre-system-zh-locale.png`、`35-centre-full-200.png`。
- [ ] **配置视图 8 类与导航（隔离实拍）**：`18-config-basic.png`、`19-config-panel.png`、`20-config-popups.png`、`21-config-grouping.png`、`22-config-privacy.png`、`23-config-theme.png`、`24-config-font.png`、`25-config-apps.png`、`26-config-back-returns-list.png`、`27-config-escape-returns-list.png`（以上均含字体缺失错误条现状）。
- [ ] **真实桌面引用（仅供意图参考）**：`ref-01-notification.png`、`ref-02-grouping.png`、`ref-03-actions.png`、`ref-04-osd.png`、`ref-05-centre.png`、`ref-06-busy.png`（来源 `screenshots/`，不以本次实拍计）。
- [ ] **未采集项说明与替代证据**：确认 §8.1 全部未采集原因与阶段 2 补测清单，特别是 OSD（仅 ref-04）、控制中心全组件（仅 ref-05）、锁屏/Inhibit/忙碌/共享、旧配置/旧门户提示、主题回退、多屏。
- [ ] **交互清单**：确认 §4 IN-01..24 与 §7 ACC-01..11 作为阶段 2 对照，且阶段 0 已验证项以本文件「已验证」为准，其余明确列为待补测。
- [ ] **已知旧版缺陷**：确认 §8.2 所列缺陷不冻结为期望行为（UI 修复后无需复刻），且 Enabled=false 行为按 PRD 裁定。

### 10.2 签署

```text
验收人（用户或指定验收人）：______________________
角色：__________________________________________
日期（YYYY-MM-DD）：_____________________________

结论（勾选一项）：
  [ ] 批准冻结：本文件 + docs/notihub/ui-baseline/ 全部 38 张隔离实拍 + 6 张引用图 + 交互清单 + 未采集项说明，作为阶段 2 验收基线。
  [ ] 附条件冻结：条件/需补拍项：______________________________
  [ ] 退回修改：原因：______________________________________

待确认问题决议（对应 §9 编号）：______________________________
备注：______________________________________________________
签名：______________________
```

> 冻结说明：验收人签署「批准冻结」后生效；之后若修改上述表面、状态、交互或截图，须按 PRD 7.4 重新评审。界面基线不阻塞 PRD 定稿，但阻塞阶段 0 退出与阶段 2 验收。

## 11. 交付文件清单

- `docs/notihub/ui-baseline.md`（本文件）
- `docs/notihub/ui-baseline/`：38 张隔离实拍 PNG + 6 张 `ref-*.png` + `capture-manifest.tsv` + `capture-session.log` + `capture-osd.log` + `capture-kwin.log` + `screenshot-sources.tsv` + `SHA256SUMS`
- `tools/ui-baseline/capture.sh`（隔离采集脚本）、`tools/ui-baseline/fakeinput.c`、`tools/ui-baseline/org_kde_kwin_fake_input.xml`；未修改 `tools/shoot.sh`。
