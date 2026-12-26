<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# glassosd

[English](README.md) | **简体中文**

译自 [README.md](README.md)。

**一个可换主题的 Wayland 通知守护进程、屏幕显示（OSD）与控制中心。**

大多数桌面把这些功能拆成三个互不相像的程序：一个通知守护进程、合成器
用来显示音量弹窗的某个程序，以及一个独立的控制中心。glassosd 用同一份
样式表绘制这三者，并在桌面繁忙时表现得像一个通知守护进程应有的样子。

![桌面上的通知](screenshots/01-notification.png)

它天生带有玻璃质感的外观，因为这正是它被打造出来的目的。但它并不被局限于此——
每一种颜色、圆角和阴影都来自一个 JSON 主题文件，字体则在配置视图中单独配置并与
主题分开保存。仓库也包含完全不带半透明效果的 Material、Nord 和扁平主题，以及
四套内置预设（柔和立体、玻璃质感、深色高级、智控哑光夜）。参见[主题](#配置)。

```bash
glassosdctl theme-file material-dark   # 或 nord、frosted、rose、glass-dark、liquid-glass
glassosdctl theme-file glass-light     # 或 soft-neumorphic、luxury-dark、matte-night
```

> **模糊强度是合成器的设置，不是我们的。**
> `ext-background-effect-v1` 只允许客户端指定要模糊的*区域*，而不是模糊的
> 强度。在 KWin 上：系统设置 → 桌面效果 → 模糊，或执行
> `kwriteconfig6 --file kwinrc --group Effect-blur --key BlurStrength <1-15>`。
> 更强的模糊会采样更宽的区域，因此在明亮的窗口上会把亮度也拉进来——表面会
> 变得更亮，同时也更朦胧。

## 关于此分支

本仓库是一个独立分支，基于
[SmallTardigrade/glassosd][upstream] **v0.3.5**（提交 `1a08839`，
2026-11-15）。它不跟随上游发布，不合并上游改动，也不向上游回传改动。通知守护进程、
屏幕显示和控制中心源自该版本；本分支在其基础上增加了：

- 通知中心内置的**配置**视图，可在其中实时编辑设置、主题、组件样式和按应用规则——
  无需浏览器，也无需另行安装设置程序；
- **简体中文和英文**翻译，并为守护进程和通知中心提供 `Language` 设置
  （`system`、`en` 或 `zh_CN`）；
- **应用管理**，列出桌面应用和系统服务，并可编辑每个应用的规则组；
- 一个 **Debian 扩展包**（`glassosd-notify-config`），将文档中说明的
  `[Notifications]` 默认值作为 `/etc/xdg/glassosdrc` 随包提供；
- 对 KF6 6.13 和 layer-shell-qt 6.3 的构建兼容性。

本仓库中的所有内容均作为该分支的一部分维护。

---
## 目录

- [关于此分支](#关于此分支)
- [功能概览](#功能概览)
- [横向对比](#横向对比)
- [安装](#安装)
- [初始设置](#初始设置)
- [合成器支持](#合成器支持)
- [配置](#配置)
- [文档](#文档)
- [问题反馈](#问题反馈)
- [许可证](#许可证)

---

## 功能概览

三个模块，每个都可以单独关闭——不必为了使用通知守护进程而接受 OSD，
反之亦然。

### 通知

完整实现 [freedesktop 桌面通知规范][spec]，并支持 KDE
扩展：内联回复、操作图标、原始图像提示以及
`NotificationReplied`。布局没有任何针对单个应用的专门处理——
按钮、回复输入框和进度条之所以出现，是因为发送通知的应用公布了它们。

桌面真正繁忙时真正重要的行为：

| | |
|---|---|
| **限流** | 屏幕上最多显示 *N* 条；其余在“+N more”指示器后排队 |
| **突发合并** | 同时到达的 30 封邮件会合并成一张写着 30 的卡片 |
| **按标签替换** | 堆叠标签和 `replaces_id` 原地更新卡片 |
| **空闲阈值** | 你不在时弹出的通知会等你回来后再显示 |
| **悬停暂停** | 指针停在卡片上时停留计时器暂停 |
| **滑动关闭** | 用指针或手指把卡片拖到一边 |
| **多显示器** | 跟随你正在使用的屏幕，或把弹窗、OSD 和控制中心固定到不同屏幕 |
| **持久历史** | 重启后依然保留，按应用分组，可折叠 |
| **勿扰模式** | 跨登录会话保持 |
| **按应用规则** | 按应用、摘要、正文、类别或紧急程度匹配 |

### 屏幕显示

音量、麦克风、亮度、键盘背光、大写/数字/Fn 锁定、
触摸板、Wi-Fi、蓝牙和电源模式——可以连续条或分段显示。可选的音量反馈音
只在你停止调节时响一次，使用你最终停留的音量，而不是在每一步都
断断续续地响。

### 控制中心

按应用分组的通知历史，以及可选小部件：MPRIS 媒体
播放器、音量和亮度滑块、勿扰模式开关，以及可配置的快捷操作按钮网格。

### 配置界面与语言

通知中心包含一个原生的**配置**视图（按钮紧挨在**清除**左侧）。它直接编辑 `~/.config/glassosdrc` 和
所选主题文件，并在每个控件变化时立即保存。左侧边栏有八个类别：

| 类别 | 更改内容 |
|---|---|
| **基本显示** | 语言、弹窗开关、弹窗数量上限、历史记录长度、最新优先排序、“+N more”提示 |
| **弹窗与超时** | 弹窗位置与边距、普通/低/紧急超时、悬停暂停、稍后提醒时长 |
| **分组与空闲** | 合并阈值与时间窗口、自动折叠大小、空闲阈值、繁忙时保持 |
| **隐私与集成** | 文件操作和任务栏进度卡片、锁屏隐私、门户（portal）处理 |
| **主题配置** | 深色/浅色调色板、主题文件、强调色，以及可写自定义主题中的组件样式 |
| **字体配置** | 面板与弹窗字体、共用或分开的标题/正文主字体与后备字体、标题/正文字号、字重与字距，保存到 `~/.config/glassosd/fonts.json` |
| **应用管理** | 按应用和系统服务的规则组：弹窗、忽略、始终折叠、超时与稍后提醒 |

顶部栏有**测试**（按当前弹窗设置触发一条通知）和**重启**（重启用户服务）。`JobProgress`、
`AppProgress`、`Portal` 以及（在低于 6.8 的 KF6 上）`Language` 需要重启后生效；
视图会相应标记这些行。

界面提供英文和简体中文。`Language = system` 跟随桌面区域设置，
而 `en` 和 `zh_CN` 强制指定语言；在 KF6 6.8 或更新版本上切换会即时生效，
否则在启动时读取。

### 实际效果

| | |
|---|---|
| ![分组、混合应用和一条紧急通知](screenshots/02-grouping.png) | ![内联回复、操作按钮和进度条](screenshots/03-actions.png) |
| 同一应用的 5 条消息折叠成一张带计数的卡片。紧急级别只在应用名称上标出，不显示在其他位置。 | 内联回复、操作按钮和进度条之所以出现，是因为发送方公布了它们——没有任何按应用的特殊处理。 |
| ![通知中心](screenshots/05-centre.png) | ![繁忙的桌面](screenshots/06-busy.png) |
| 按应用分组、可搜索的历史记录；任意分组标题上的滑块图标后面都有按应用的设置。 | 屏幕上最多显示 *N* 条，其余在计数后排队，而不是让 30 张卡片盖住桌面。 |

![音量、亮度、麦克风和锁定键指示器](screenshots/04-osd.png)

OSD 覆盖音量、麦克风、亮度以及大写锁定、数字锁定和 Fn 锁定
指示器。被锁定的按键会用强调色填满其标签，因此无需停下来读文字就能看出状态。

---

---

## 横向对比

glassosd 之所以存在，是因为 dunst 和 swaync 各自只有所需功能的一半。

| | glassosd | dunst | swaync |
|---|---|---|---|
| 限流 | ✅ | ✅ | ✗ |
| 突发合并（从休眠唤醒） | ✅ | 部分¹ | ✗ |
| 空闲阈值 | ✅ | ✅ | ✗ |
| 持久历史 | ✅ | ✗² | ✅ |
| 控制中心 | ✅ | ✗ | ✅ |
| 媒体播放器小部件 | ✅ | ✗ | ✅ |
| 内联回复 | ✅ | ✗ | ✅ |
| 应用图标 | ✅ | ✅ | ✅ |
| 音量/亮度 OSD | ✅ | ✗ | ✗³ |
| 锁定键 OSD | ✅（仅限 KWin） | ✗ | ✗ |
| 主题 | JSON | 配置文件 | CSS |
| X11 | ✗ | ✅ | ✗ |

¹ dunst 的 `notification_limit` 是排队而不是合并，因此 30 条消息的
突发仍会一条一条慢慢显示。
² dunst 只在会话期间将历史记录保存在内存中。
³ swayosd 是一个独立程序。

**如果你需要 X11，dunst 仍然是正确选择。** glassosd 仅支持 Wayland。

---

---

## 安装

### Fedora

```bash
sudo dnf copr enable smalltardigrade/glassosd
sudo dnf install glassosd
```

该软件包安装 `man glassosd`、`man glassosdctl` 和 `man glassosdrc`，
因此完整的配置参考可离线查阅。

面向 Fedora 43、44 和 Rawhide（x86_64）构建。`glassosd --help` 和
`glassosdctl --help` 无需会话即可运行，因此你可以在登录桌面之前检查所安装的内容。

此 COPR 仓库是上游软件包，不包含本分支的配置视图、翻译或应用管理新增功能。
要从源码构建才能获得这些。

### Arch

所有依赖都在 `extra` 中。PKGBUILD 草稿见
[packaging/DEPENDENCIES.md](packaging/DEPENDENCIES.md)。

### Debian 预设包

`extensions/notify-config` 目录用于构建 `glassosd-notify-config`
.deb 包，它会安装 `/etc/xdg/glassosdrc`，其中包含按文档默认值生成的
`[Notifications]` 预设。用户自己的 `~/.config/glassosdrc` 仍会覆盖它。

```bash
cd extensions/notify-config
sudo ./install.sh
```

配置视图本身已内置于 glassosd；此软件包仅提供系统范围的预设。完整键列表和软件包细节
参见 [extensions/notify-config/README.zh-CN.md](extensions/notify-config/README.zh-CN.md)。

### 从源码

参见[从源码构建](#从源码构建)。实时语言切换还需要使用 KF6 6.8+ 提供的 KI18n
QML 上下文；较旧的 KF6 版本仍可构建，并在启动时应用 `Language`。

---

---

## 初始设置

```bash
glassosd-setup
```

它会逐步引导你完成下面的所有设置，并在每次更改前询问；
`glassosd-setup --undo` 可以还原全部更改。如果你更愿意手动操作：

```bash
systemctl --user enable --now glassosd.service
```

glassosd 也支持 D-Bus 激活，因此下一个发送通知的应用无论如何都会启动它——但 OSD
和控制中心需要它在整个会话期间保持运行。

**如果你已经运行了通知守护进程**，请先停掉它。只能有一个程序拥有
`org.freedesktop.Notifications`：

```bash
systemctl --user disable --now dunst.service       # 或 swaync.service、mako.service
```

**在 Plasma 上**，关闭内置弹窗以免重复显示：

```bash
kwriteconfig6 --file plasmarc --group OSD --key Enabled false
```

该设置保存在你自己的 `plasmarc` 中，因此之后移除 glassosd 不会把它恢复，
Plasma 的音量和亮度弹窗会保持关闭。若要恢复它们：

```bash
kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled true
```

如果你想保留现有的通知守护进程，只把 glassosd 用作 OSD：

```bash
glassosdctl module notifications off
glassosdctl restart
```

### 文件操作

Dolphin、Ark 以及所有其他基于 KIO 的程序会把复制或解压报告给 Plasma
的任务视图（`org.kde.JobViewServer`），而不是通知接口。Plasma 会在自己的
通知弹窗中显示这些任务，而当 glassosd 是通知守护进程时这些弹窗并不存在，
因此漫长的传输将没有任何显示。glassosd 监听这些任务，并将每个任务显示为
进度卡片：正在发生什么、发生在哪里、涉及哪个文件、已完成多少、速度以及剩余时间。
任务完成时，卡片会显示结果（“已复制到 Documents”）和总计信息。瞬间完成的任务
不会生成卡片，被取消或跳过的任务不会留下卡片，而你关闭的卡片在任务继续运行期间
会保持关闭。

没有 KDE 任务、但会发布任务栏进度条的应用（基于 Chromium 的浏览器和 Steam
发送的 Unity 启动器条目）也会以同样的方式显示，并带上百分比。基于 Firefox 的浏览器
不会发送它，因此它们的下载不会显示进度卡片。

这些卡片是**只读的**：没有暂停或取消。这些命令必须来自 `org.kde.JobViewServer`
的所有者，也就是 plasmashell，它不能被替换，而监听者也无法发送命令。
glassosd 不从 plasmashell 获取任何内容，因此它的任务栏进度不受影响。关闭此功能
（`glassosdctl set JobProgress false && glassosdctl restart`）不会让 Plasma 的卡片
回来；它意味着完全不显示文件进度。若只想丢弃任务栏进度卡片（终端会以这种方式报告
`apt` 和 `cargo`）而保留 Dolphin 的卡片，请把 `AppProgress` 设为 false；若要隐藏
单个应用，可使用如下规则：
`glassosdctl rule-set no-term-progress category=transfer desktop_entry=org.kde.konsole skip_display=true`。

### 沙盒应用

Flatpak 无法访问 `org.freedesktop.Notifications`——它在沙盒之外。它们通过
`xdg-desktop-portal` 传递，后者会把请求交给桌面指定的任意后端，而且没有回退机制：
没有后端时，它根本不导出通知接口。

glassosd 实现了该后端，因此可以直接为沙盒应用提供服务，而不是通过
`xdg-desktop-portal-gtk` 中转。它声明了接口的版本 2，从而避免声音、类别、
标记正文、显示提示和回复按钮在传递过程中被剥离——并且它收到的应用 ID 由门户
验证，而不是由发送方自行声称，因此按应用规则对 Flatpak 是可靠的。

它不会被自动选中：否则任何仅仅安装了 glassosd 的机器都会把通知从桌面自己的
守护进程那里抢走。`glassosd-setup` 会检测这种情况，并询问是否将门户指向这里。
完整说明以及如何对一个应用进行端到端诊断，见
[docs/zh-CN/portal-routing.md](docs/zh-CN/portal-routing.md)。

---

## 合成器支持

glassosd 需要 `wlr-layer-shell-unstable-v1`。这涵盖 KDE Plasma、
Hyprland、sway、river、Wayfire、labwc 以及任何其他基于 wlroots 的合成器。

**它无法在 GNOME 上运行**，因为 GNOME 未实现 layer-shell；也无法在
X11 上运行。

Plasma 集成在运行时检测，绝不是构建时的必需项。
对于没有可移植等价实现的功能，可以通过命令行完成：

| 功能 | Plasma | 其他环境 |
|---|---|---|
| 通知、中心、历史、勿扰、规则 | ✅ | ✅ |
| 背景模糊 | ✅ 自动 | 合成器配置，见下文 |
| 音量/亮度 OSD | ✅ 自动 | 将媒体键绑定到 `glassosdctl osd` |
| 全局快捷键 | ✅ 已为你注册 | 在你的配置中绑定 `glassosdctl` |
| 大写/数字锁定 OSD | ✅ | ✗ — 需要 `org_kde_kwin_keystate`，仅限 KWin |
| 托盘图标 | ✅ | ✅（配合任意 StatusNotifierItem 宿主，如 waybar） |

按合成器的配置——模糊的图层规则，以及 Hyprland 和 sway 的媒体键与快捷键
绑定——见 [docs/zh-CN/compositors.md](docs/zh-CN/compositors.md)。

---

## 配置

所有配置都在 `~/.config/glassosdrc` 中，几乎每个键都有一个对应的 `glassosdctl`
命令，可即时生效且无需重启。`Modules`、`Blur`、`JobProgress`、`AppProgress` 和 `Portal`
在启动时读取，在低于 6.8 的 KF6 上 `Language` 也是如此；修改它们后请重启服务。

```bash
glassosdctl status               # 正在运行的内容，以及所有当前设置
glassosdctl set Limit 5          # 屏幕上同时显示的弹窗数量
glassosdctl position bottom-right
glassosdctl theme-file nord
glassosdctl test                 # 触发演示序列
```

主题是 JSON 而不是 CSS——QML 没有 CSS 引擎，假装有就意味着要附带一个假的。
主题只需包含它要修改的键，因此两行的主题也是合法的主题：

```json
{
  "accent": "#ff7043",
  "card.background": "#1a1a1a",
  "radius.card": 4
}
```

保存文件会为正在运行的守护进程重新应用主题。[`themes/`](themes/) 中的
`material-dark.json` 和 `nord.json` 是完全关闭玻璃效果的完整示例。

[`themes/`](themes/) 随仓库提供十套主题，其中四套新预设带有在配置视图中显示的
`displayName`：

- `soft-neumorphic.json`（柔和立体）——浅色新拟物，双层外阴影与按压内阴影，
  无毛玻璃、无背景光斑。
- `glass-light.json`（玻璃质感）——浅色半透明玻璃卡片、面板与 OSD，叠加固定的
  双径向光斑，正文/输入/列表保持实色；合成器不支持模糊或 Solidity 为 1.0 时
  降级为 `#F7F9FC`。
- `luxury-dark.json`（深色高级）——`#0E0E10` 底与 `#18181B` 卡片，香槟金限量使用，
  间距约为 1.25 倍。
- `matte-night.json`（智控哑光夜）——哑光深色表面，琥珀主色搭配冰青图形色，
  无玻璃无光晕，64px 命中区与 40px 大号 OSD 读数。

新增令牌全部可选，省略时保持旧行为（单层 `shadow.*`、链接与图形沿用
accent、所有表面沿用玻璃逻辑）。包括
`accent.on`、`accent.graphic`、`link`、`divider`、`font.title.*` / `font.body.*`、
`radius.panel` / `radius.settings` / `radius.osd` / `radius.button`、
`shadow.layers` / `shadow.pressed` / `shadow.cards`、`glass.enabled` / `glass.card` /
`glass.panel` / `glass.osd` / `glass.fallback`、`background.enabled` /
`background.color` / `background.spots`、`input.*`、`toggle.*`、`slider.*`、
`osd.*` 以及 `size.hitTarget` / `size.osdMinHeight` / `size.osdValue`。
`shadow.cards`（默认 false）使设置卡片启用 `shadow.layers` / 玻璃表面；
其余主题保持平面卡片。详见
`man glassosdrc`。`accent.graphic` 只用于图标、图形、大号读数与进度，不用于
正文或按钮文字，且不被 `AccentColor` 覆盖。

主题中的 `font.*` 键（`font.family`、`font.size`、`font.title.*` 和
`font.body.*`）仍会被接受并解析，不会报错，但不再决定任何界面字体。
`[Appearance] FontSize` 同样会被解析并忽略。旧主题字体不会迁移到字体配置中，
切换主题也不会改变已配置的字体。

通知中心的**配置**视图在图形界面中提供相同的控制。在**弹窗与超时**下，
它可以实时更改弹窗位置和边距。其**主题配置**类别可以切换主题文件、深色/浅色调色板
和强调色而无需重启守护进程，并且会在选中的自定义主题 JSON 文件中编辑组件样式
（例如 `card.background`、`panel.background`、`osd.background`、`accent`、
`text.primary` 或 `radius.card`），并立即重新加载。内置默认主题没有可编辑的
文件，也不会修改其他任何主题文件。**字体配置**独立设置面板字体与弹窗字体：
**共享字体**复选框（默认开启）让标题与正文共用一套主字体和后备字体，取消勾选后
可为标题和正文分别选择字体。字体从可搜索的已安装字体列表中选择；后备字体可以添加、
移除、拖动或键盘排序、全部清空，已保存但不再安装的字体会继续显示并标记为
**不可用**。标题与正文始终分别设置字号（10–64 px）、字重（extraLight、light、
regular、medium、bold、heavy）和字距（−0.5–2 em）。默认为标题 20 px、粗体、
1.4 em 字距，正文 14 px、常规、1 em 字距。每次更改都会立即生效并保存到
`~/.config/glassosd/fonts.json`。**应用管理**会把按应用
条目写入与 `glassosdctl rule-set` 相同的 `[Rule app-…]` 分组，因此图形界面和
手动编辑的文件不会不一致。规则引擎无法表达的设置只会出现在全局类别中。

**完整参考是 `man glassosdrc`**——每个设置、规则引擎、焦点模式、声音、小部件、
按钮网格以及所有主题键。

---

## 文档

| | |
|---|---|
| `man glassosd` | 守护进程及其模块 |
| `man glassosdctl` | 每条命令 |
| `man glassosdrc` | **配置、规则、声音、小部件、主题** |
| [docs/zh-CN/troubleshooting.md](docs/zh-CN/troubleshooting.md) | 出问题时怎么办 |
| [docs/zh-CN/portal-routing.md](docs/zh-CN/portal-routing.md) | 通知永远到不了的沙盒应用 |
| [docs/zh-CN/compositors.md](docs/zh-CN/compositors.md) | Hyprland 和 sway 设置 |
| [CONTRIBUTING.zh-CN.md](CONTRIBUTING.zh-CN.md) | 从源码构建 |
| [packaging/DEPENDENCIES.md](packaging/DEPENDENCIES.md) | 各发行版的软件包名称 |
| [extensions/notify-config/README.zh-CN.md](extensions/notify-config/README.zh-CN.md) | Debian 预设包及其 `[Notifications]` 键 |

`glassosdctl` 的所有操作都通过会话总线上的 `org.glassosd.Control` 进行，
因此在每个合成器上的行为都相同：

```bash
busctl --user introspect org.glassosd.Daemon /Control org.glassosd.Control
```

---

## 问题反馈

请使用[问题追踪器][issues]。请附上：

```bash
glassosdctl version
glassosdctl status
journalctl --user -u glassosd -n 100 --no-pager
echo "$XDG_CURRENT_DESKTOP / $XDG_SESSION_TYPE"
```

如果遇到渲染问题，截图会有帮助——附加前请检查其中是否包含隐私内容。

如果某个应用的通知有问题，请捕获它实际发送的内容：

```bash
dbus-monitor --session "interface='org.freedesktop.Notifications'"
```

功能想法和问题都可以提交到本仓库的[问题追踪器][issues]。

---

---

## 从源码构建

参见 [CONTRIBUTING.zh-CN.md](CONTRIBUTING.zh-CN.md)。

---

## 停止或卸载

仅禁用服务本身还不够。glassosd 会按需启动——任何发布通知的应用都会启动它，
而只要 `xdg-desktop-portal` 的配置仍将 glassosd 指定为通知后端，它也会启动
glassosd——因此被禁用的 glassosd 还会回来。如果在另一个守护进程正在显示你的通知时
发生这种情况，glassosd 会把 Flatpak 通知转发给它，并一次性告诉你为什么它被启动，
而不是让门户一直等待。

关闭开关与卸载的第一步相同。它会保留之前要求你更改的设置，因为这些设置属于你
并保存在你自己的配置中，所以请把它们改回去：

```bash
glassosd-setup --undo
```

该命令会重新启用 Plasma 内置的 OSD 并恢复门户通知路由，每项操作前都会询问。
无论这些更改最初是否由 `glassosd-setup` 完成，它都能生效。

然后按你安装的方式移除软件包。你的通知历史、设置、字体配置和主题会保留在
`~/.local/share/glassosd`、`~/.config/glassosd/fonts.json` 和
`~/.config/glassosdrc`；如果不想留下任何东西，也请删除它们。

如果你已经卸载，但音量和亮度弹窗仍然不见了，那是 Plasma 自己的 OSD 仍处于
关闭状态。一条命令即可恢复它：

```bash
kwriteconfig6 --notify --file plasmarc --group OSD --key Enabled true
```

## 许可证

GPL-2.0-or-later。

这不是可以自由选择的。`src/osdmodel.cpp` 是从 [plasma-workspace][pw] 的 `shell/osd.cpp`
移植而来，后者采用 GPL-2.0-or-later；原作者的版权声明保留在该文件头部，
所有衍生内容都继承这些条款。

`qml/icons/` 中的图标集和随附的主题采用 CC0-1.0，因此可以将它们移入状态栏、
主题或其他 shell 中，而无需继承 GPL。

本项目符合 [REUSE][reuse] 规范——每个文件都带有 SPDX 头或被 `REUSE.toml` 覆盖。

---

*使用 [Claude](https://claude.com/claude-code) 开发。*

[spec]: https://specifications.freedesktop.org/notification-spec/latest/
[pw]: https://invent.kde.org/plasma/plasma-workspace
[reuse]: https://reuse.software/
[issues]: https://github.com/ziogn/glassosd/issues
[upstream]: https://github.com/SmallTardigrade/glassosd
