<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# glassosd-notify-config（Debian 软件包）

[English](README.md) | **简体中文**

译自 extensions/notify-config/README.md

一个独立的 Debian 打包目录，用于构建一个 .deb：`glassosd-notify-config`。它会安装一份系统级 glassosdrc，其中包含一份按文档默认值设置的 `[Notifications]` 预设，因此这些通知键会显式地呈现在一个文件中，而不是隐式存在。

## 构建

```bash
cd extensions/notify-config
dpkg-buildpackage -us -uc -b
```

软件包会写入上一级目录：`extensions/glassosd-notify-config_0.1.0_all.deb`。

## 安装

```bash
sudo apt install ../glassosd-notify-config_0.1.0_all.deb
```

或者让脚本在软件包缺失时构建并安装它：

```bash
sudo ./install.sh
```

请从此目录运行它；从其他地方通过路径调用也可以。它需要 root 权限，从 `debian/changelog` 读取版本，仅当对应的 `../glassosd-notify-config_<version>_all.deb` 不存在时运行 `dpkg-buildpackage -us -uc -b`，并使用 `apt-get install -y --no-install-recommends` 安装软件包。它不会下载其他软件包。

安装的文件：

- `/etc/xdg/glassosdrc` — `[Notifications]` 预设（一个 conffile）。

用户的 `~/.config/glassosdrc` 会覆盖系统级文件，因此安装软件包绝不会重写个人设置。

## 配置界面

配置界面作为原生 QML 视图内置于 glassosd；本软件包只提供 `/etc/xdg/glassosdrc` 预设。打开通知中心并点击 **配置**（它紧邻 **清除** 左侧），即可直接编辑 `~/.config/glassosdrc` 中的 20 个 `[Notifications]` 键，以及 `[Appearance]` 中的 `NotifyPosition`、`NotifyMarginX` 和 `NotifyMarginY`。控件一发生变化，更改就会保存并在 glassosd 中生效；例外是 `JobProgress`、`AppProgress` 和 `Portal`，它们在启动时读取，以及 `Language`，它在低于 6.8 的 KF6 上启动时读取，在 KF6 6.8 或更新版本上实时应用。

左侧边栏可在六个类别之间切换：**基本显示**、**弹窗与超时**、**分组与空闲**、**隐私与集成**、**主题** 和 **应用管理**。**弹窗与超时** 包含弹窗位置（`top-left`、`top-centre`、`top-right`、`bottom-left`、`bottom-centre` 或 `bottom-right`）以及水平和垂直边距（0 到 2000 像素）。右侧面板每次编辑一个键；`~/.config/glassosdrc` 中的其他分组和键会被保留，缺失的键会显示 `man/glassosdrc.5` 中记录的默认值。

**主题** 类别管理用于选择主题的三个 `[Appearance]` 键：**配色方案**（`Theme`，深色/浅色）、**主题文件**（`ThemeFile`，内置默认值或主题搜索路径中的 JSON 文件）和 **强调色**（`AccentColor`，可以是预设值、`#rgb`/`#rrggbb` 值，或选择 **跟随主题** 以清除覆盖）。选择主题或颜色会立即应用，无需重启 glassosd；在磁盘上保存主题文件也会被正在运行的守护进程拾取。选中自定义主题文件后，**主题** 类别中的组件样式部分可以编辑该 JSON 文件里的 `card.background`、`panel.background`、`osd.background`、`accent`、`text.primary`、`radius.card`、`font.family` 和 `font.size`，然后立即重新加载主题。内置默认值没有可编辑的文件，编辑器会被禁用；不会更改其他主题文件。自定义主题文件仍可在终端中用 `glassosdctl edit-theme` 编辑。

**应用管理** 会编辑每个应用的规则分组：弹窗（`Enabled`）、忽略（`Ignored`）、始终折叠（`AlwaysCollapsed`）、超时（`Timeout`、`TimeoutLow`、`TimeoutCritical`）和稍后提醒（`SnoozeMinutes`）。

## 内容

已安装预设中的每个键都来自 `man/glassosdrc.5`（THE NOTIFICATIONS GROUP，第 19-150 行），并设为其中所述的默认值：

| 键 | 值 | man 行号 |
|---|---|---|
| Enabled | true | 22 |
| Limit | 4 | 36 |
| HistoryLength | 200 | 39 |
| Timeout | 6000 | 44 |
| TimeoutLow | 4000 | 44 |
| TimeoutCritical | 0 | 44 |
| HoverPause | true | 48 |
| IndicateHidden | true | 56 |
| CoalesceThreshold | 3 | 60 |
| CoalesceWindowMs | 20000 | 60 |
| AutoCollapseOver | 3 | 63 |
| IdleThresholdMs | 120000 | 66 |
| NewestFirst | false | 69 |
| SnoozeMinutes | 10 | 74 |
| QuietWhileBusy | false | 78 |
| JobProgress | true | 85 |
| AppProgress | true | 96 |
| LockscreenPrivacy | show | 104 |
| Portal | true | 129 |

`Language` 不由预设设置；守护进程的内置默认值为 `system`。`DoNotDisturb` 同样未设置：手册记录了这个键，但没有默认值。请使用 `glassosdctl` 或在 `~/.config/glassosdrc` 中设置二者之一。

## 卸载

```bash
sudo apt remove glassosd-notify-config
```
