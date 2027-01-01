<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# notiHub 用户指南

[English](USER-GUIDE.md) | **简体中文**

译自 [USER-GUIDE.md](USER-GUIDE.md)。

notiHub 是一个 Wayland 通知守护进程，提供屏幕显示（OSD）、锁键指示灯，以及可容纳控制中心小组件的通知中心。它由 systemd 用户单元或 D-Bus 激活启动。本指南介绍日常使用；安装、构建和从 glassosd 迁移见 [README](../../README.zh-CN.md)。

## 快速开始

notiHub 提供 `org.freedesktop.Notifications`，且必须是占用该总线名的进程。会话必须是 Wayland，且合成器实现 `wlr-layer-shell`（例如 Plasma、Hyprland、sway、river、Wayfire 或 labwc）；不支持 GNOME 与 X11。启动 notiHub 前请停止其他通知守护进程。

`notihub-setup` 是可选的。它提供首次运行时的更改选项，包括门户路由，以及在询问后停用竞争的通知守护进程或 Plasma 内置 OSD。`--yes` 接受提议的选项，`--undo` 只撤销 setup 做过的更改；它从不写入 `/etc`。

```sh
notihub-setup
systemctl --user enable --now notihub.service
notihubctl status
notify-send "notiHub" "Notifications are working"
```

启用用户单元后，登录时即可使用 OSD、托盘标记和锁键指示灯。不启用时，第一条通知可以通过 D-Bus 激活启动守护进程，但在此之前这些部分不会运行。

## 通知

notiHub 实现标准通知接口和 KDE 扩展：带图标的操作按钮、内联回复、激活令牌、进度值、图片、stack tag、`replaces_id`、声音名、category、desktop entry 和锁屏提示。未知 hint 会被忽略。它还提供 xdg-desktop-portal 通知后端。

通知内容视为不可信输入。摘要限制为 1024 字符，正文限制为 64 KiB，操作按钮最多 8 个。只有安全白名单内的正文标记会被渲染，其他内容按纯文本显示。过大的图片会被缩放，畸形图片会被丢弃。

### 弹窗布局与操作

弹窗顶部栏由 `NotifyHeader` 设置。默认依次显示图标、应用名、时间、稍后提醒、设置和关闭按钮。它接受 `icon`、`appname`、`time`、`snooze`、`settings`、`close` 的任意有序子集；空值或 `none` 隐藏整行，`default` 恢复全部六项。移除 `close` 不会让弹窗无法关闭：点击卡片、中键点击或滑动仍然可以关闭。摘要最多显示两行，正文最多显示 `BodyLines` 行（默认 4，范围 1–20）；摘要或正文为空时不会留下空行。发送方的进度值按 0–100 绘制。操作按钮按发送方顺序排列；默认操作不会重复显示为按钮，而是通过点击卡片触发。内联回复显示文本框和 Send 按钮。

只有不带 stack tag 且未并入合并卡片的通知才显示稍后提醒按钮。设置按钮会打开通知中心并定位到该应用，展示其按应用设置。

- 左键点击卡片：有默认操作时触发默认操作然后关闭弹窗；没有默认操作时只关闭弹窗。关闭按钮关闭弹窗，中键始终关闭弹窗。
- 水平滑动超过卡片宽度的 28%，或足够快速的轻扫，会关闭弹窗；否则回弹。内联回复输入框获得焦点时禁用滑动。
- 点击操作按钮会执行该操作并关闭弹窗。空的内联回复不会发送。
- 弹窗从不获取键盘焦点。激活操作会使用发送方提供的激活令牌，并且不会抬起无关窗口。

弹窗在超时后过期：默认普通 6000 ms、低优先级 4000 ms、紧急 0 ms，其中 0 表示保留到用户关闭。发送方提供的超时优先。`HoverPause`（默认开启）在指针悬停于弹窗上时暂停过期，指针离开后继续计时。超过 `IdleThresholdMs`（默认 120000 ms）没有输入后，通知视为无人观看且不会自动过期；恢复输入会重置该计时器，0 关闭此行为。`notihubctl dismiss` 关闭屏幕上所有弹窗，包括紧急通知和超时为 0 的通知，但不清空历史。

### 队列、分组与历史

`Limit`（默认 4）是同时显示在屏幕上的弹窗数量；0 表示不限制。多余的通知按到达顺序等待，`IndicateHidden`（默认开启）在有通知被扣留时显示 `+N more` 行。弹窗被用户关闭或过期后，下一条排队通知补位。

同一应用的通知如果在 `CoalesceWindowMs`（默认 20000 ms）内到达并达到 `CoalesceThreshold`（默认 3），会显示为一张带计数的卡片。有 desktop entry 时按其识别应用。阈值为 0 关闭合并；带 stack tag 的通知不参与合并。每次到达仍会记入历史；卡片上的 `Show N more` 会在该应用位置打开通知中心。

带 `replaces_id` 的通知会替换具有该标识的弹窗；同一应用且 stack tag 相同的两条通知也会互相替换。内容完全相同的替换保留剩余超时，内容不同则重新开始计时。`replaces_id` 优先于 stack tag。规则动作 `repeat_window` 会在指定秒数内抑制字节完全相同的重复弹窗，但每一份仍会记入历史。

通知即使因勿扰、屏幕共享抑制、QuietWhileBusy、锁屏隐私、`skip_display`、队列上限或合并而未显示，也会记入历史。规则可以用 `history_ignore` 将通知排除在历史之外。`HistoryLength`（默认 200，最小 1）限制列表长度，超出时裁剪最旧条目。完全相同的重复内容保存为一个带计数的条目。历史和待处理的稍后提醒保存在 `~/.local/share/notihub/history.json` 与 `snoozed.json`；它们在重启后保留，收到 `SIGTERM` 时会在退出前保存两者。损坏的历史文件会移到备份，而不会被读取使用。

### 稍后提醒、勿扰与忙碌模式

- 点击弹窗的稍后提醒按钮，会将其延后 `SnoozeMinutes`（默认 10），或按适用于该通知的 `snooze` 规则值延后。弹窗立即移除，通知记入历史。到期后它会再次经过规则、合并、队列、勿扰和锁屏隐私处理；发送方无需重发，待处理的稍后提醒在重启后保留。`notihubctl snooze [minutes]` 设置稍后按钮使用的延迟，`notihubctl snoozed` 列出待处理项及其到期时间。规则动作 `snooze=<minutes>` 对匹配的到达通知做同样的事：立即记入历史并延后，而不是先显示。
- 勿扰（`notihubctl dnd [on|off|toggle]`、`dnd` 小组件或 `[Notifications]` 中的 `DoNotDisturb`）跨登录保留。开启时弹窗和声音被抑制，但除 `history_ignore` 外，通知仍会记入历史。已经在屏幕上的弹窗不会被移除。勿扰与屏幕共享抑制、QuietWhileBusy 彼此独立，关闭其中一项不会清除另一项。配置视图不编辑勿扰。
- `QuietWhileBusy`（默认关闭）会在应用持有 `org.freedesktop.PowerManagement.Inhibit` 锁时扣留通知，通知仍会被记录。它不是全屏检测：它跟随 PowerManagement 抑制信号，PowerDevil 可能需要几秒才会更新。它与勿扰和抑制相互独立。使用 `notihubctl quiet-while-busy on` 或 `notihubctl quiet-while-busy off`。

### 屏幕共享与锁屏

notiHub 实现通知抑制接口：`Inhibit`、`UnInhibit` 和 `Inhibited` 属性。任何请求 Plasma 保持安静的一方，例如投屏时的 `xdg-desktop-portal-kde`，都会被遵循。被抑制的通知不显示，但仍会记录。没有对应设置；显式请求总是会被执行。抑制归发起请求的总线名所有，客户端消失时会自动释放。抑制与勿扰分别跟踪。

`LockscreenPrivacy` 接受 `show`（默认）、`hide-content` 和 `hide`。`hide-content` 保留卡片在屏幕上，但用不含敏感信息的占位内容遮住摘要和正文，解锁后无需发送方重发即可显示真实内容。`hide` 在锁屏时不显示新通知，移除锁屏时已经显示的弹窗，并在解锁后显示被扣留的通知；这些通知仍受规则约束。两种模式都会保留历史。门户提示 `hide-on-lockscreen` 与 `hide-content-on-lockscreen` 优先于全局模式。锁屏状态通过 `org.freedesktop.ScreenSaver` 观察；如果会话中没有服务占用该名称，则视为未锁屏，并在启动时向日志写入一次提示。用 `notihubctl lockscreen show|hide-content|hide` 更改模式；无需重启即可生效。

### 进度

`JobProgress`（默认开启，启动时读取）将 KIO 操作以及 Chromium 系浏览器、Steam 等应用的任务栏进度显示为进度卡片。notiHub 只负责监听；暂停和取消仍由 plasmashell 的任务视图处理。关闭后不显示文件进度，也不会恢复 Plasma 自带的卡片。其他守护进程提供通知服务时，此功能无效。

`AppProgress`（默认开启，启动时读取；需要 `JobProgress`）添加其他应用通过 Unity LauncherEntry 报告的进度，包括 `apt`、`cargo` 或 `systemd` 等终端工具在应用报告进度时。要隐藏单个应用的进度，可添加规则，例如 `notihubctl rule-set no-term-progress category=transfer desktop_entry=org.kde.konsole skip_display=true`。

## 屏幕显示（OSD）与锁键指示

在 Plasma 上，notiHub 监听 `org.kde.osdService`，为音量、麦克风和媒体播放器音量、屏幕亮度、键盘背光、键盘布局、虚拟桌面、触摸板、Wi-Fi、蓝牙、WWAN、虚拟键盘、电源抑制和电源模式变化以及自由文本显示 OSD。其他合成器请将按键绑定到 `notihubctl`：

```sh
notihubctl osd volume raise
notihubctl osd brightness lower
notihubctl osd mic mute
```

`osd volume` 与 `osd brightness` 接受 `raise`、`lower` 或 0–100 的数值；`osd volume mute` 切换静音。它们会修改实际音量（通过 `wpctl`，回退到 `pactl`）或亮度（通过 `brightnessctl`）。`osd mic` 接受 `mute` 或 0–100 的数值，并且需要 `wpctl`。缺少所需辅助工具时命令会报错并且不执行任何操作。`notihubctl osd text <icon> <text>` 用图标显示任意文本。

OSD 约 1.8 秒后隐藏；更新会刷新内容并重新计时。它从不获取键盘焦点。`OsdPosition` 为 `top`、`centre` 或 `bottom`；`OsdIcon` 切换图标；`LevelStyle` 选择 `segmented` 或 `bar`；除非 `OsdOutput` 覆盖，OSD 跟随 `Output`。

Caps Lock 与 Num Lock 指示灯读取内核 LED 类（`/sys/class/leds/*::capslock/brightness` 与 `*::numlock/brightness`），Fn Lock 读取 `/sys/bus/platform/devices/*/fn_lock`。三者均轮询读取，适用于任意合成器；若设备不暴露这些属性，notiHub 不会伪造锁键状态。在 Plasma 上还会跟随 OSD 服务的 `showText` 与锁键 OSD 更新。

### OSD 声音

`[Sounds] Osd`（默认关闭；`notihubctl osd-sound on`）为音量变化和锁键播放反馈。`OsdSound` 设置主题声音名或文件路径；留空时使用主题的 `audio-volume-change`。连续的音量步进只会在最终电平响一次，约在停手后三分之一秒；单次按键在同样的延迟后响一次，相邻调整绝不会重叠。声音依次通过 `canberra-gtk-play`、`paplay`、`pw-play` 播放。在 Plasma 上，先关闭 Plasma 自己的音量反馈，否则每一步会响两次：

```sh
kwriteconfig6 --file plasmaparc --group General --key AudioFeedback false
```

如果愿意，也可以在 System Settings → Sound 中关闭。

## 通知中心与控制中心

通知中心将通知历史与可选的控制中心小组件合并在一起。`notihubctl history show` 打开它，`notihubctl history hide` 关闭它；`notihubctl search <text>` 打开它并预先填入搜索条件。

它从 `CentrePosition`（`left` 或 `right`）指定的一侧滑入，宽度使用 `NotifyWidth`。打开时获取键盘焦点；Escape 先清除当前搜索，再按一次关闭中心。点击外部或失去焦点也会关闭。打开中心会清除未读状态、重置搜索和按应用钻取，并滚动到最新条目。中心打开期间到达的通知不计未读；关闭后到达的通知才计入未读。`TrayBadge` 开启时（默认）托盘图标标记未读通知，tooltip 显示计数；这需要 StatusNotifierItem 宿主，没有宿主时不显示。`notihubctl badge [on|off]` 切换该标记。

### 历史、搜索与未读状态

历史按应用分组。每个组显示应用图标、名称和计数；条目超过 `AutoCollapseOver`（默认 3）的组初始折叠，带 `always_collapsed` 规则的应用组保持折叠。展开或折叠状态在重绘之间保持；只有一条记录的组不显示组头。点击合并弹窗上的 `Show N more` 或打开某个组会进入只读钻取，只显示该应用；`Show all` 清除过滤。点击历史条目会尝试激活发送方。

搜索按应用名、摘要和正文进行不区分大小写的匹配，并清除任何钻取。`Clear`（位于 `title` 小组件中）清空历史与未读状态；历史为空时禁用，且不会更改设置、规则或当前屏幕上的弹窗。空态显示 `No notifications` 或 `Nothing from this app`。

### 小组件

`[Appearance]` 中的 `Widgets` 按顺序列出中心的小组件，省略的组件不会被构建，`notifications` 也不例外。默认为 `title,mpris,volume,dnd,notifications,backlight,buttons-grid`；`notihubctl widgets default` 恢复默认值。可用名称如下：

| 小组件 | 内容 |
| --- | --- |
| `title` | 标题和 Clear 按钮。 |
| `mpris` | 媒体播放器的封面、标题、艺人和播放控制；没有播放器时隐藏。 |
| `volume` | 音量滑杆；点击图标静音；读取 `wpctl`，回退到 `pactl`。 |
| `dnd` | 勿扰切换行。 |
| `search` | 搜索框；输入时按应用名、摘要和正文过滤历史。 |
| `notifications` | 分组历史、空态和按应用设置面板。 |
| `backlight` | 亮度滑杆；需要 `brightnessctl`，不可用时隐藏。 |
| `buttons-grid` | 由 `[Button]` 组构建的快捷操作网格。 |

未包含 `notifications` 的小组件列表按兼容形式读取：按内置顺序过滤所需组件，并始终保留 `title` 与 `notifications`。列出 `notifications` 才启用有序形式。`notihubctl widgets` 报告当前使用哪种形式。

### 快捷操作按钮

按钮网格由 `[Button <name>]` 组构建。每个组可以设置：

| 键 | 含义 |
| --- | --- |
| `Icon` | 内置图标名或图标主题中的图标。内置名称有 `wifi`、`bluetooth`、`dnd`、`settings`、`lock`、`power`、`reboot`、`media`、`brightness`、`volume-high`、`volume-muted`、`mic-on` 和 `mic-muted`。 |
| `Label` | 文本或 Nerd Font 字形。没有设置图标时单独显示；`Span` 大于 1 时与图标并列显示。 |
| `Span` | 占用的列数（默认 1）。跨越多列的按钮同时显示图标和标签，并去掉 tooltip。 |
| `Tooltip` | 悬停文本。 |
| `Order` | 在网格中的排序位置。 |
| `Command` | 要执行的 shell 命令。 |
| `Action` | 内置操作。同时设置 `Action` 与 `Command` 时只执行 `Action`。 |

内置操作有 `toggle-dnd`、`toggle-wifi`（使用 `nmcli`）、`toggle-bluetooth`（使用 `rfkill`）、`toggle-power-saver`（使用 `power-profiles-daemon`）、`clear-all`、`lock`、`reboot`、`poweroff` 和 `logout`。切换按钮显示实时状态，每次绘制网格时重新读取。`ButtonsPerRow`（默认 5）设置列数。

## 配置

### 文件与优先级

`notihubrc` 使用 INI/KConfig 语法：一行 `[Group]` 后跟若干 `key = value` 行。组包括 `[Notifications]`、`[Appearance]`、`[Modules]`、`[Sounds]`、`[Rule <name>]`、`[Focus <name>]` 和 `[Button <name>]`。`~/.config/notihubrc` 中的键会覆盖 `/etc/xdg/notihubrc` 中的同名键；notiHub 从不写入 `/etc`。

| 路径 | 用途 |
| --- | --- |
| `~/.config/notihubrc` | 用户配置，由 `notihubctl` 与配置视图写入。 |
| `/etc/xdg/notihubrc` | 由 `notihub-notify-config` 安装的系统级默认值；用户键优先。 |
| `~/.config/notihub/fonts.json` | 面板与弹窗文本的界面字体。 |
| `~/.config/notihub/themes/`、`~/.local/share/notihub/themes/`、`/usr/share/notihub/themes/` | 主题搜索路径，按此顺序查找。 |
| `~/.local/share/notihub/history.json`、`~/.local/share/notihub/snoozed.json` | 持久化历史和待处理的稍后提醒。 |
| `~/.config/notihub-setup/backup/` | `notihub-setup` 修改门户文件前生成的备份，`--undo` 可恢复。 |
| `$XDG_CONFIG_HOME/notihub-backup-*.tar.gz` | `notihubctl import` 覆盖现有配置前自动生成的备份。 |
| `$XDG_CONFIG_HOME/notihub-setup.state` | `notihub-setup` 为 `--undo` 记录的更改（默认位于 `~/.config/notihub-setup.state`）。 |

设置可以手动编辑；大多数也有等价的 `notihubctl` 命令。除启动时读取的键（`Modules`、`Blur`、`JobProgress`、`AppProgress`、`Portal`）外，更改即时生效。修改这些键后运行 `notihubctl restart` 或重启 `notihub.service`。`notihubctl get` 与 `notihubctl set` 只访问 `[Notifications]`；其他组请使用专用命令、配置视图或直接编辑文件。

### 配置视图

通知中心里的 Configure 按钮会在中心内部打开覆盖层，而不是独立窗口。`Back` 返回通知列表，下次打开视图时仍从列表开始。Escape 先返回，再按一次关闭中心。返回列表时会重置搜索与钻取状态。

每次打开视图都会重新读取 `~/.config/notihubrc`。保存提示写着 `Changes are saved directly to ~/.config/notihubrc`。每个控件都会立即逐键写入，并保留无关的键和组。缺失的键使用默认值；非法值会被拒绝，保留原值，错误条会说明问题。只读文件会保留原值并显示错误。视图只写入自己的键，不编辑勿扰。

顶部操作有：

- `Test` 按正常规则、队列上限和抑制处理发送演示通知，不改动配置。
- `Restart` 通过 `systemctl --user` 重启 `notihub.service`。运行期间按钮显示 `Restarting…` 并忽略再次按下；失败时会报告错误，视图仍可正常使用。
- `Back` 返回通知列表。

视图有七类配置。`JobProgress`、`AppProgress` 和 `Portal` 显示需要重启的标记；`Language` 与 `LockscreenPrivacy` 立即生效。

#### Basic display

| 设置 | 行为 |
| --- | --- |
| `Language` | `system`（默认）、`en` 或 `zh_CN`。`system` 跟随桌面 locale，当既不是英文也不是简体中文时回退到英文。更改立即生效。应用提供的标题和正文从不翻译。`notihubctl` 的帮助和错误信息也遵循此设置。 |
| `Enabled` | 显示通知弹窗；默认开启。关闭后通知仍会进入历史与通知中心。 |
| `Limit` | 同时显示的弹窗数量，默认 4。0 表示不限制。 |
| `HistoryLength` | 保留的历史条目数，默认 200，最小 1。 |
| `NewestFirst` | 开启时最新条目在顶部；关闭时最新条目在底部（类似消息对话），也就是打开中心时的位置。 |
| `IndicateHidden` | 默认开启；队列上限扣留通知时显示 `+N more`。 |

#### Panel configuration

`NotifyWidth`（240–900，默认 380）由通知弹窗、通知中心和配置视图共用。拖动内面板边缘可实时预览；松开时保存数值。`Reset` 将其恢复为 380。

#### Popups & timeouts

| 设置 | 行为 |
| --- | --- |
| `NotifyPosition` | `top-left`、`top-centre`、`top-right`、`bottom-left`、`bottom-centre` 或 `bottom-right`（默认）之一。 |
| `NotifyMarginX`、`NotifyMarginY` | 从锚定边缘额外留出的间距，0 到 2000 逻辑像素。 |
| `Timeout` | 普通弹窗存活时间，单位为毫秒，默认 6000。 |
| `TimeoutLow` | 低优先级存活时间，默认 4000。 |
| `TimeoutCritical` | 紧急通知存活时间，默认 0，表示保留到用户关闭。 |
| `HoverPause` | 指针悬停在弹窗上时暂停过期，默认开启。 |
| `SnoozeMinutes` | 稍后提醒按钮使用的延迟，默认 10 分钟。 |

#### Grouping & idle

| 设置 | 行为 |
| --- | --- |
| `CoalesceThreshold` | 同一应用的通知合并为计数卡片的阈值，默认 3；0 关闭合并。 |
| `CoalesceWindowMs` | 计数的时间窗口，默认 20000 ms。 |
| `AutoCollapseOver` | 历史组大于此值时初始折叠，默认 3；0 关闭自动折叠。 |
| `IdleThresholdMs` | 无输入多久后通知不再自动过期，默认 120000 ms；0 关闭。 |
| `QuietWhileBusy` | 应用抑制电源管理时扣留通知，默认关闭。 |

#### Privacy & integration

| 设置 | 行为 |
| --- | --- |
| `JobProgress` | 显示 KIO 与任务栏进度卡片，默认开启；启动时读取。 |
| `AppProgress` | 显示其他应用通过 Unity LauncherEntry 报告的进度，默认开启；需要 `JobProgress`；启动时读取。 |
| `LockscreenPrivacy` | `show`（默认）、`hide-content` 或 `hide`；立即生效。 |
| `Portal` | 提供 xdg-desktop-portal 通知后端，默认开启；启动时读取。 |

#### Theme

Theme 类别设置配色方案（`Theme`，`dark` 或 `light`）、`ThemeFile`、`AccentColor`、所选自定义主题的组件颜色，以及界面排版。

主题是 JSON 文件，搜索顺序为 `~/.config/notihub/themes`、`~/.local/share/notihub/themes`、`/usr/share/notihub/themes`；随包提供十个主题。选中主题会立即应用。配置在搜索路径之外的绝对主题文件路径会被允许，但会显示 `The configured theme file is not in the search path`。只有所选自定义主题拥有自己的可写文件时才能编辑；内置、缺失或只读主题会禁用编辑并显示提示。编辑只保存到所选主题，保留其嵌套结构，并实时重载。可编辑的组件字段为 `card.background`、`panel.background`、`osd.background`、`accent`、`text.primary` 和 `radius.card`。格式错误的主题会在日志中报告精确字节偏移，并回退到搜索路径中的下一个候选。`notihubctl edit-theme` 会把当前主题复制到 `~/.config/notihub/themes/` 并打开它。

`AccentColor` 接受预设色块或自定义十六进制颜色；对比度不足的颜色会自动加深。

界面字体独立于主题，保存在 `~/.config/notihub/fonts.json`。面板和弹窗文本各自可以设置主字体家族、备用字体家族、字号（像素，10–64）、字重和行距；标题与正文可以共享或分开设置。默认为 20 px 粗体标题和 14 px 常规正文。缺失字形会按字符依次通过备用字体列表和系统默认字体回退。已保存但未安装的字体仍会保留在列表中，并标记为 `Unavailable`。每次更改都会立即写入。主题中的 `font.*` 键与 `[Appearance] FontSize` 会被解析但忽略，且不迁移；切换主题从不改变界面字体。

#### Application management

此类别列出应用与系统服务，并编辑它们的七项设置。带 `Type=Application` 的 XDG desktop entry 是应用；带 `NoDisplay=true` 的条目列在 System services 下，带 `Hidden=true` 的条目会被跳过。没有 desktop entry 的运行中 systemd 用户服务会追加到 System services。应用排在系统服务之前，两者都按不区分大小写排序。每行显示名称、id、描述和图标。

`Refresh` 异步运行；旧结果绝不会覆盖新结果。刷新失败时保留上一次成功的列表并显示错误条，而不是显示空列表。打开应用会显示详情页，带有 `Back to list`。同样的设置也可以从历史条目的设置按钮、分组的设置入口以及此类别进入。

七项按应用设置保存在 `[Rule app-<id>]` 中：

| 设置 | 默认值 | 存储为 | 效果 |
| --- | --- | --- | --- |
| `Enabled` | 开启 | 关闭时写入 `skip_display=true`；开启时删除它 | 显示此应用的弹窗；历史仍会记录。 |
| `Ignored` | 关闭 | 开启时写入 `history_ignore=true` 与 `skip_display=true` | 不弹窗、不记历史、不发声。 |
| `AlwaysCollapsed` | 关闭 | `always_collapsed` | 保持此应用的历史组折叠。 |
| `Timeout` | 6000 ms | `timeout` | 普通弹窗存活时间。 |
| `TimeoutLow` | 4000 ms | `[Rule app-<id> low]` 中的 `timeout`，并带 `match_urgency=0` | 低优先级存活时间。 |
| `TimeoutCritical` | 0 ms | `[Rule app-<id> critical]` 中的 `timeout`，并带 `match_urgency=2` | 紧急通知存活时间；0 表示保留到用户关闭。 |
| `SnoozeMinutes` | 10 | `snooze` | `snooze` 规则动作会立即记录并延后匹配的到达通知；该值也是此应用显示的延后时间。 |

开启 `Ignored` 会锁定 `Enabled` 并显示 `Held off while this app is ignored`；关闭后会恢复之前的 `Enabled` 状态。Ignored 开启时尝试启用弹窗会被拒绝，并显示 `Turn off Ignore before enabling popups for this app`。保存时只写入变更设置对应的键，保留其他键和规则，立即生效，并遵循与视图其余部分相同的校验和错误处理。只读文件会报告 `Could not write ~/.config/notihubrc` 并保留原值。

### 规则

规则是 `notihubrc` 中的 `[Rule <name>]` 组。规则按名称字母顺序应用，与在文件中的位置无关，因此靠后的名称会细化或覆盖靠前的名称；使用 `10-mail`、`20-chat` 这样的名称可以让顺序更直观。所有已设置的匹配条件都必须满足。`appname`、`summary`、`body`、`category` 和 `desktop_entry` 是不区分大小写的 shell 风格 glob，`match_urgency` 取 0、1 或 2，`focus=<mode>` 将规则限定在对应的焦点模式激活时。可用动作有 `set_stack_tag`、`timeout`、`set_urgency`、`skip_display`、`history_ignore`、`always_collapsed`、`sound`、`focus`、`run`、`snooze` 和 `repeat_window`。

`skip_display=false` 可以把被前面规则抑制的通知重新放回屏幕。`snooze=<minutes>` 会立即记录并延后匹配的到达通知。`repeat_window=<seconds>` 在时间窗口内对应用、摘要和正文字节完全相同的通知不再弹窗，但每一份仍会记入历史。

```sh
notihubctl rule-set quiet-mail appname=Thunderbird skip_display=true
notihubctl rule-set signal appname=Signal set_stack_tag=chat timeout=8000
notihubctl rule-set logmail appname=Thunderbird "run=/home/me/bin/log.sh %a %s"
notihubctl rules
notihubctl rule-del quiet-mail
```

`run` 动作不经过 shell。命令先切分为参数，然后替换占位符，因此恶意摘要无法变成命令。占位符有 `%a`（应用）、`%s`（摘要）、`%b`（正文）、`%c`（category）、`%u`（urgency）和 `%i`（id）。同样的值会导出为 `NOTIHUB_APP`、`SUMMARY`、`BODY`、`CATEGORY`、`URGENCY`、`ID` 和 `DESKTOP_ENTRY`（只有 `GLASSOSD_APP` 改名为 `NOTIHUB_APP`，其余六个变量名保持不变）。管道、重定向等 shell 语法不能内联使用；需要使用 shell 时，请显式调用它并读取环境变量，而不是替换占位符：

```ini
[Rule logmail]
appname=Thunderbird
run=sh -c 'echo "$SUMMARY" >> ~/notifications.log'
```

把 `%s` 或 `$SUMMARY` 放在 shell 会解析的位置是不安全的：任何人都能发送通知，因此绝不要写 `sh -c 'echo %s'`，也不要把占位符拼进 shell 命令字符串。

### 焦点模式

焦点模式把一组规则和一个允许或阻止列表打包在一起，作为一个整体切换。`allow=` 会静默除列出应用之外的一切；`block=` 只静默列出的应用。名称同时匹配应用名与 desktop entry。带 `focus=<mode>` 的规则只在该模式激活时存在。allow 和 block 列表会编译为规则，追加在手写规则之后，因此模式拥有最终决定权；被静默的通知仍会记入历史，除非另一条规则另行排除。当前模式保存在 `[Notifications]` 的 `Focus` 中；各模式位于 `[Focus <name>]`，包含逗号分隔的 `Allow` 或 `Block`。

```sh
notihubctl focus-set work allow=Signal,Jenkins
notihubctl focus-set gaming block=Slack,Discord
notihubctl focus work
notihubctl focus off
```

`notihubctl focus` 带名称时切换到该模式，`off` 关闭它，`notihubctl focus-del <name>` 删除模式。一个模式可以携带自己的规则，例如 `notihubctl rule-set standup focus=work appname=Calendar sound=bell`。

### 声音

通知声音默认开启（`[Sounds] Enabled`）。声音先按 category 选择，urgency 作为回退：

| Category | 声音 |
| --- | --- |
| `im.*` | `message-new-instant` |
| `email.*` | `message` |
| `device.added`、`device.removed` | `device-added`、`device-removed` |
| `network.connected`、`network.disconnected` | `network-connectivity-established`、`network-connectivity-lost` |
| `transfer.complete`、`transfer.error` | `complete`、`dialog-error` |

回退到 urgency：critical 为 `dialog-warning`，normal 为 `message`，low 静音。只有具备匹配标准名称的 category 才会映射。`notihubctl sounds` 列出已安装声音主题提供的所有名称以及当前使用的主题。声音跟随弹窗：被静音的应用、勿扰和抑制同样会让声音静音，突发通知会限频。播放依次使用 `canberra-gtk-play`、`paplay`、`pw-play`。OSD 音量声音见「OSD 声音」一节。

自定义声音有两种形式。作为主题的一部分，将文件放到 `~/.local/share/sounds/<theme>/stereo/<name>.oga`，并在规则中使用 `sound=<name>`；该名称会跟随主题切换和继承。作为路径，在规则中使用 `sound=/path/to/ding.ogg`；`~/` 会被展开，不存在的路径会记录到日志。两种形式都只能通过规则设置。

### 屏幕、位置与外观

`[Appearance]` 中的 `Output` 为所有界面选择显示器：`current`（默认，最后指针或焦点所在的显示器）、`primary`，或连接器名称。`NotifyOutput`、`OsdOutput` 和 `CentreOutput` 为单个界面覆盖该值；未设置或留空时跟随 `Output`。已断开连接的显示器会回退到 `current`，并在日志中警告。更改会在界面下次出现时生效。`notihubctl output` 列出已连接的输出。

```sh
notihubctl output popups HDMI-A-1
notihubctl output osd current
notihubctl output popups default
```

弹窗会避开面板和任务栏的独占区，在面板移动时跟随，并从锚点向外堆叠，因此最新通知最靠近所选角落。`notihubctl offset [X] [Y]` 以逻辑像素为没有预留独占区的对象（如浏览器标签栏或游戏 HUD）增加间距；只给一个值时同时设置两个轴；0 并不紧贴屏幕边缘，因为卡片阴影已自带内缩。`NotifyLayer=overlay`（默认）让弹窗显示在全屏窗口之上；`top` 则保持在其下。`CentrePosition` 选择左侧或右侧。`OsdPosition` 选择顶部、中央或底部。

其他 `[Appearance]` 键包括 `Scale`（0.6–2.0，乘在显示器缩放之上）、`Solidity`（0.0–1.0，让玻璃界面更接近不透明）、`Blur`（`auto`、`on` 或 `off`；启动时读取）、`IconStyle`（`own` 或 `theme`；少数成对图标无论哪种模式都保留自带形式）、`BodyLines` 与 `CentreBodyLines`（1–20，默认 4 和 3）、`NotifyHeader`、`ButtonsPerRow`、`LevelStyle`、`OsdIcon` 和 `TrayBadge`。

### 模块

`[Modules]` 有四个布尔项，默认全部开启：`Notifications`（`notifications`）、`NotificationCentre`（`centre`）、`Osd`（`osd`）和 `LockKeys`（`lockkeys`）。关闭某一项意味着 notiHub 绝不会构造对应的 D-Bus 名、Wayland surface 或 watcher；而不只是隐藏。模块在启动时读取。使用 `notihubctl module centre off` 或在文件中修改，然后运行 `notihubctl restart`。

## 命令行

`notihubctl` 与正在运行的守护进程通信，并读写 `~/.config/notihubrc`。大多数取值命令在不带参数时打印当前值。`notihubctl status` 显示守护进程状态和所有当前设置。`notihubctl get <key>` 与 `notihubctl set <key> <value>` 只作用于 `[Notifications]` 的键。只有在更改启动时读取的设置后才需要 `notihubctl restart`；`notihubctl log` 跟随服务日志。

| 命令 | 用途 |
| --- | --- |
| `status`、`version` | 守护进程状态与当前设置；版本。 |
| `get <key>`、`set <key> <value>` | 读取或写入一个 `[Notifications]` 键。 |
| `dnd on`、`dnd off`、`dnd toggle` | 勿扰。 |
| `history show`、`history hide` | 打开或关闭通知中心。 |
| `search <text>` | 打开通知中心并带搜索条件。 |
| `dismiss` | 关闭屏幕上所有弹窗。 |
| `snooze [minutes]`、`snoozed` | 设置稍后提醒按钮的延迟；列出待处理的稍后提醒。 |
| `test` | 运行演示通知。 |
| `badge on`、`badge off` | 切换托盘未读标记。 |
| `export [file] [--with-history]`、`import <file>` | 备份或恢复设置、规则、焦点模式、按钮和主题；历史和稍后提醒只在带 `--with-history` 时包含。`import` 会先备份当前文件；之后请执行 `restart`。 |
| `rules`、`rule-set ...`、`rule-del <name>` | 列出、添加或更新、删除规则。 |
| `focus [name/off]`、`focus-set ...`、`focus-del <name>` | 切换、定义或删除焦点模式。 |
| `lockscreen [show/hide-content/hide]` | 设置锁屏隐私。 |
| `quiet-while-busy [on/off]` | 在电源管理抑制期间扣留通知。 |
| `osd volume ...`、`osd mic ...`、`osd brightness ...`、`osd text ...` | 修改音量、麦克风或亮度并显示 OSD，或显示自由文本。 |
| `theme [dark/light]`、`theme-file [name]`、`themes`、`edit-theme` | 选择配色或主题文件、列出主题，或复制当前主题并打开。 |
| `accent [#rrggbb]`、`scale [0.6-2.0]`、`width [240-900]`、`solidity [0.0-1.0]` | 强调色、缩放、弹窗与中心宽度、玻璃不透明度。 |
| `position [POSITION]`、`offset [X] [Y]`、`centre-position [left/right]`、`osd-position [top/centre/bottom]`、`layer [top/overlay]` | 位置、间距、中心侧别、OSD 侧别和弹窗层。 |
| `output [popups/osd/centre] [current/primary/name/default]` | 选择显示器。 |
| `widgets [list/default/names]`、`header [LIST/none/default]`、`osd-icon [on/off]`、`icons [own/theme]` | 中心内容、弹窗头部、OSD 图标、图标样式。 |
| `module <name> [on/off]` | 启用或停用模块；之后需要重启。 |
| `sound [on/off]`、`osd-sound [on/off/name/default]`、`sounds` | 通知声音、OSD 声音、列出声音名称。 |

```sh
notihubctl dnd toggle
notihubctl history show
notihubctl search meeting
notihubctl snooze 15
notihubctl snoozed
notihubctl export ~/notihub-backup.tar --with-history
notihubctl import ~/notihub-backup.tar
notihubctl restart
```

按钮网格条目和大多数显示键（例如 `CentrePosition`、`OsdPosition`、`NotifyLayer`、`NotifyHeader`、`ButtonsPerRow` 和 `LevelStyle`）在 `notihubrc` 中编辑；完整子命令与取值见 `man notihubctl`。

## 服务管理

`notihub.service` 是 systemd 用户单元。它被 `graphical-session.target` 需要并排在之后，失败后延迟两秒重启，并在收到停止请求时干净退出。收到 `SIGTERM` 时会在退出前保存历史和稍后提醒。`org.freedesktop.Notifications` 与门户后端的 D-Bus 服务文件可以按需启动守护进程，但如果希望登录后即可使用 OSD、托盘图标和锁键指示，请启用该单元。

```sh
systemctl --user restart notihub.service
systemctl --user status notihub.service
systemctl --user disable --now notihub.service
journalctl --user -u notihub -f
```

`notihubctl restart` 重启同一个单元。配置视图中的 `Restart` 按钮亦然。

## 故障排查

```sh
notihubctl status
journalctl --user -u notihub -f
notify-send "notiHub test" "Hello from the command line"
```

- **没有弹窗。** 检查 `notihubctl status` 和日志。确认 notiHub 正在运行并占用 `org.freedesktop.Notifications`；如果另一个通知守护进程占用了它，请停止那个守护进程。检查勿扰（`notihubctl dnd`）、抑制、`QuietWhileBusy`、`Enabled`、锁屏隐私，以及任何设置 `skip_display` 的规则。弹窗数量达到上限时 `IndicateHidden` 会显示 `+N more`。`NotifyLayer=top` 时全屏窗口会盖住弹窗。
- **守护进程无法启动。** 它需要带 `wlr-layer-shell` 的 Wayland 会话；不支持 GNOME 与 X11。请在日志中检查合成器、D-Bus 或会话错误。
- **没有 OSD。** 检查 `Osd` 模块是否开启（`notihubctl module osd on`，然后 `notihubctl restart`）。在 Plasma 上 notiHub 跟随 `org.kde.osdService`；其他合成器请将按键绑定到 `notihubctl osd`。如果命令报告缺少辅助工具，请安装 `wpctl` 或 `pactl`（音量）以及 `brightnessctl`（亮度）。Caps/Num/Fn 指示读取内核 LED 与平台 `fn_lock` sysfs 属性；可用 `notihubctl osd text` 作为回退。
- **没有托盘标记或媒体控制。** 托盘标记需要 StatusNotifierItem 宿主、开启 `TrayBadge` 并执行 `badge on`；没有媒体播放器时 MPRIS 小组件隐藏。
- **没有声音。** 检查 `[Sounds] Enabled`，确认通知未被静音，且勿扰或抑制未开启。运行 `notihubctl sounds` 查看可用名称。安装 `canberra-gtk-play`、`paplay` 或 `pw-play`；如果 Plasma 自己的音量反馈也开着，OSD 声音会重复，请按「OSD 声音」一节关闭。
- **设置没有生效。** 启动时读取的设置（`Modules`、`Blur`、`JobProgress`、`AppProgress`、`Portal`）需要 `notihubctl restart`。检查 `~/.config/notihubrc` 是否可写。格式错误的主题或非法输入会在日志或错误条中报告，并保留原值。语言更改立即生效，但应用提供的通知文本从不翻译。
- **锁屏隐私无效。** 锁屏检测需要 `org.freedesktop.ScreenSaver`；没有它时会话被视为未锁屏，并在启动时记录一次提示。发送方自己的 `hide-on-lockscreen` 或 `hide-content-on-lockscreen` 提示优先于全局模式。

## 限制

- 仅支持带 `wlr-layer-shell` 的 Wayland；不支持 GNOME 与 X11。
- 1.0.0 不提供完整的键盘导航或屏幕阅读器无障碍支持。
- 若干功能依赖会话服务和外部工具：OSD 服务或合成器按键绑定、用于锁屏检测的 ScreenSaver、用于忙碌检测的 PowerManagement、用于 KIO 任务控制的 plasmashell、用于托盘图标的 StatusNotifierItem 宿主、MPRIS 播放器，以及 `wpctl`/`pactl`、`brightnessctl`、`nmcli`、`rfkill`、`power-profiles-daemon` 和 `playerctl` 等辅助工具。缺少某一部分时相应功能会隐藏或报错，不会导致守护进程崩溃。
- `QuietWhileBusy` 跟随电源管理抑制，而不是全屏窗口；PowerDevil 报告变化可能需要几秒。
- 没有云同步或远程配置。
- 只有当 `portals.conf` 将通知接口路由到 notiHub 时，门户后端才会收到通知。
- 只有一个进程能占用 `org.freedesktop.Notifications`；notiHub 不会与另一个通知守护进程合并。

## 相关文档

- [README](../../README.zh-CN.md) — 安装、构建、迁移摘要、回滚
- [迁移指南](MIGRATION.zh-CN.md) — 命名映射、数据迁移、门户与环境变量细节
- 手册页：[notihub(1)](../../man/notihub.1)、[notihubctl(1)](../../man/notihubctl.1)、[notihubrc(5)](../../man/notihubrc.5)
- [产品需求](../prd/PRD-notiHub重写与打包.md)

## 许可

notiHub 以 GPL-2.0-or-later 授权；见 [LICENSE](../../LICENSE) 与 [LICENSES/GPL-2.0-or-later.txt](../../LICENSES/GPL-2.0-or-later.txt)。随包图标/主题与文档以 CC0-1.0 提供；见 [LICENSES/CC0-1.0.txt](../../LICENSES/CC0-1.0.txt)。
