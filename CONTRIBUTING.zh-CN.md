<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 贡献指南

[English](CONTRIBUTING.md) | **简体中文**

译自 CONTRIBUTING.md

## 主题

主题是最容易、也最有用的贡献方式。主题是一个 JSON 文件——每个键的说明见 `man glassosdrc`。

```bash
glassosdctl edit-theme        # copies the current theme locally and opens it
```

把它放进 `themes/` 并提交 PR。请附上一张在纯色背景上拍摄的截图。主题采用 CC0-1.0，任何人都可以在其基础上继续构建。

## 构建

```bash
sudo dnf install cmake gcc-c++ ninja-build extra-cmake-modules dbus-devel \
  qt6-qtbase-devel qt6-qtdeclarative-devel layer-shell-qt-devel \
  kf6-kwindowsystem-devel kf6-kguiaddons-devel kf6-kconfig-devel \
  kf6-ki18n-devel kf6-kglobalaccel-devel kf6-kstatusnotifieritem-devel \
  kf6-kidletime-devel systemd-rpm-macros

cmake -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build -j$(nproc)
sudo cmake --install build
```

Arch、Debian 和 openSUSE 的软件包名称见 [packaging/DEPENDENCIES.md](packaging/DEPENDENCIES.md)。发布与打包说明见 [packaging/PUBLISHING.md](packaging/PUBLISHING.md)。

运行时可选依赖：`wireplumber`（或 `pulseaudio-utils`）用于音量小组件，`brightnessctl` 用于亮度小组件，`papirus-icon-theme` 用于第三方应用图标。

## 代码

```bash
cmake -B build -DCMAKE_BUILD_TYPE=Debug
cmake --build build -j$(nproc)
systemctl --user stop glassosd     # free the bus name
./build/glassosd
```

### 测试

```bash
cmake -B build -DCMAKE_BUILD_TYPE=Debug
cmake --build build -j$(nproc)
ctest --test-dir build --output-on-failure
```

该套件覆盖无需合成器即可运行的逻辑：弹窗队列、历史记录、规则引擎、声音选择、通知服务器与 portal 转发、文件与任务栏进度卡片、稍后提醒存储、配置/主题/应用设置以及 CLI 的键列表。它在临时 XDG 目录树上离屏运行，因此既不需要会话，也不会触碰你自己的历史记录。CI 会在推送到 `main` 和拉取请求时运行它，`%check` 会在每次 RPM 构建时运行它。

其中几乎每个用例都对应一个曾先影响到用户的 bug——一个带标签的通知，其重复通知会重置停留计时并生成一张永远无法过期的卡片；一个在文件已被截断后才读取的 `HistoryLength`；一个在四个通知排队时屏幕上仍留有“+2 more”的队列。如果你修复了 `src/notificationmodel.cpp`、`src/historymodel.cpp`、`src/rules.cpp` 或 `src/soundplayer.cpp` 中的某个问题，请补上本可以捕获它的用例。这四个文件是 bug 的聚集地，因为决策就发生在这里；其他部分都只是绘制。

少数测试会等待真实时间，因为过期*就是*真实时间。它们的余量刻意设得很宽——一个在机器繁忙时失败的测试只会教人忽略它。

### 手动测试

`tools/stress-test.sh` 会触发各种棘手情况：空正文、2000 字符的正文、无法换行的单个单词、RTL、标记滥用、缺失图标、零和负超时，以及 60 条通知的洪泛。在提交 PR 前运行它；守护进程应能在不重启、无警告的情况下存活。

`tools/demo-notifications.sh` 是用于肉眼检查布局的更温和版本。

### 项目规范

- **每个文件都需要 SPDX 头。** CI 会强制检查；`REUSE.toml` 覆盖无法携带注释的文件。
- **`Style.qml` 是唯一存放字面量的地方。** 在组件中内联写入颜色或圆角半径就是一个 bug——请通过 `Style` 路由，它再通过 `Theme` 路由，从而免费获得可主题化的能力。
- **注释解释为什么，而不是做什么。** `Style.qml` 中有几个值看起来随意，其实并非如此；说明尝试过哪个值以及为何失败的那条注释才是关键。
- **任何 Plasma 特有的功能都必须降级，而不是失败。** 请在运行时检查，并在 info 级别记录日志。glassosd 也可在 Hyprland 和 sway 上运行。
- 许可证为 GPL-2.0-or-later，不可更改——原因见[许可证](README.zh-CN.md#许可证)。

## 报告 bug

请参见 issue 模板。最常见的报告——“应用 X 的通知永远收不到”——通常是 [portal 后端](docs/zh-CN/portal-routing.md)的问题，而不是 bug。
