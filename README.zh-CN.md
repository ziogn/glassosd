<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# notiHub

[English](README.md) | **简体中文**

译自 [README.md](README.md)。

notiHub 是一个单一的 Wayland 守护进程，提供通知弹窗、屏幕显示（OSD）、锁定键指示，以及带控制中心小组件的通知中心。它用 Rust 编写，实现 `org.freedesktop.Notifications`（含 KDE 扩展）、xdg-desktop-portal 通知后端和自己的控制接口。

- 二进制文件：`notihub`（守护进程）、`notihubctl`（CLI）、`notihub-setup`（首次运行辅助工具）
- 服务：`notihub.service`（systemd 用户单元）
- 软件包：`notihub` 与 `notihub-notify-config`
- 配置：`~/.config/notihubrc`，系统默认值位于 `/etc/xdg/notihubrc`，主题位于 `/usr/share/notihub/themes`
- D-Bus：`org.notihub.Daemon` / `org.notihub.Control`，以及标准的 `org.freedesktop.Notifications` 和门户后端 `org.freedesktop.impl.portal.desktop.notihub`

发布与源码：<https://github.com/ziogn/notiHub>

## 运行要求

- 需要实现 `wlr-layer-shell` 的 Wayland 会话（例如 Plasma、Hyprland、sway、river、Wayfire 或 labwc）。不支持 GNOME 与 X11。
- 同一时间只能有一个进程拥有 `org.freedesktop.Notifications`；启动 notiHub 前请停止其他通知守护进程。
- 以下可选工具存在时会启用相应功能：`wpctl`（PipeWire）或 `pactl` 控制音量，`brightnessctl` 控制背光，`nmcli` 控制 Wi-Fi，`rfkill` 控制蓝牙，`power-profiles-daemon` 控制省电模式，`playerctl` 提供 MPRIS，`canberra-gtk-play`/`paplay`/`pw-play` 播放声音，`systemctl --user` 供 Restart 按钮使用。
- 模糊为可选项。合成器不支持模糊时，玻璃表面会自动更不透明；需要时可提高 `Solidity`。

## 功能

### 通知

- 原生 `org.freedesktop.Notifications` 服务端，支持 KDE 扩展：动作按钮及图标、内联回复、激活令牌、进度值、图片、堆叠标记、`replaces_id`、声音名称、类别、桌面入口和锁屏提示。
- 队列与显示上限、替换与合并、突发合并、按应用分组、悬停暂停、空闲检测、稍后提醒和滑动关闭手势。
- 持久化通知历史，支持按应用分组、自动折叠、按应用钻取、搜索、未读状态与清空。
- 勿扰（Do Not Disturb）、屏幕共享抑制、Quiet While Busy，以及锁屏隐私（`show`、`hide-content`、`hide`）。
- 按类别与紧急程度选择通知声音；连续调整音量时只播放一次最终值。
- 稍后提醒跨重启保留，且不需要发送方重新发送通知。

### 通知中心与控制中心

- 通知中心从左侧或右侧边缘滑入，按应用分组显示历史，并支持搜索和按应用钻取。
- 可选小组件：标题栏、MPRIS 播放器控制、勿扰、搜索、通知列表、音量、背光和由 `[Button]` 段配置的按钮网格。
- 通知中心关闭期间到达的通知会标记托盘图标（需要 StatusNotifierItem 宿主）。
- 打开时获取键盘焦点，按 Escape 或失焦自动关闭；弹窗与 OSD 从不抢占焦点。

### OSD 与锁定键

- 音量、麦克风、亮度、键盘背光、键盘布局等指示由 Plasma 的 OSD 服务驱动；在其他合成器上，把媒体键绑定到 `notihubctl osd`。
- Caps Lock、Num Lock 与 Fn 指示在任意合成器上读取内核 LED 与 `fn_lock` sysfs 属性。
- 指示约 1.8 秒后自动隐藏，更新时重新计时，且从不获取键盘焦点。

### 配置视图、主题与字体

- 内置配置视图包含 7 个类别：Basic display、Panel configuration、Popups & timeouts、Grouping & idle、Privacy & integration、Theme 和 Application management；提供 Test、Restart、Back、保存提示与错误条。
- 按应用设置保存为 `[Rule app-<id>]` 条目，并即时生效。
- JSON 主题支持搜索路径与热重载，内置 10 套主题：`soft-neumorphic`、`glass-light`、`luxury-dark`、`matte-night`、`frosted`、`glass-dark`、`liquid-glass`、`material-dark`、`nord` 和 `rose`。
- 强调色、深色/浅色配色、缩放、通知宽度，以及可分别设置标题/正文的字体家族、字号、字重和行距。

### 语言

- 支持英文与简体中文。`Language` 可取 `system`、`en` 或 `zh_CN`；设为 `system` 时跟随 locale，无法识别时回退英文。修改即时生效；应用发送的标题和正文不会被翻译。
- `notihubctl` 的帮助与错误信息为双语，并跟随所配置的语言。

## 安装

发行包发布在 [GitHub Releases 页面](https://github.com/ziogn/notiHub/releases)。请下载 1.0.0 版本的软件包以及 `SHA256SUMS`。

1.0.0 支持 Debian 12、Ubuntu 24.04（amd64）以及 Fedora 42+（含 Rawhide，x86_64）。仅提供直接安装包，没有 apt 或 dnf 仓库。

在下载文件所在目录中校验：

```sh
sha256sum -c SHA256SUMS
```

`notihub-notify-config` 是可选的。它只安装 `/etc/xdg/notihubrc`（系统级默认配置）；不安装时，notiHub 使用内置默认值。

### Debian 12 与 Ubuntu 24.04（amd64）

```sh
sudo apt install ./notihub_<version>_amd64.deb ./notihub-notify-config_<version>_all.deb
```

### Fedora 42+ 与 Rawhide（x86_64）

```sh
sudo dnf install ./notihub-<version>-<release>.x86_64.rpm ./notihub-notify-config-<version>-<release>.noarch.rpm
```

请把 `<version>` 和 `<release>` 替换为下载文件名中的实际值。

## 从源码构建

构建需要 Rust 1.88 或更高版本、Cargo 以及仓库中跟踪的 `Cargo.lock`：

```sh
git clone https://github.com/ziogn/notiHub.git
cd notiHub
cargo build --release --locked -p notihub-daemon -p notihub-cli
```

生成的二进制文件为 `target/release/notihub`、`target/release/notihubctl` 和 `target/release/notihub-setup`。运行测试：

```sh
cargo test --locked --workspace
```

`packaging/build-deb.sh` 会在 `dist/` 中构建两个 Debian 包；RPM 打包由 `packaging/notihub.spec` 定义并由 CI 构建。Debian 与 Fedora 的构建环境和冒烟测试见 [CI 说明](docs/notihub/ci.md)。

## 快速开始

```sh
notihub-setup
systemctl --user enable --now notihub.service
notihubctl status
notify-send "notiHub" "Notifications are working"
```

- `notihub-setup` 会逐步引导首次运行选项，包括门户路由，并询问是否禁用与之竞争的通知守护进程或 Plasma 内置 OSD。`--yes` 以非交互方式应用建议的更改，`--undo` 只撤销它自己做出的更改。它绝不写入 `/etc`，也不会停止旧版服务。
- notiHub 可以在首条通知到达时经 D-Bus 激活，但若希望 OSD、托盘图标和锁定键在首条通知之前就可用，请在登录时启用用户服务。
- 用 `notihubctl history show` 打开通知中心，用 `notihubctl dismiss` 关闭全部弹窗，用 `notihubctl test` 运行演示序列。

## 命令行

`notihubctl` 通过 D-Bus 与守护进程通信，并读写 `~/.config/notihubrc`。多数命令不带参数时会打印当前值：

```sh
notihubctl status                # 守护进程状态与当前设置
notihubctl dnd on                # 切换勿扰
notihubctl history show          # 打开通知中心
notihubctl dismiss               # 关闭全部弹窗
notihubctl position bottom-right # 移动弹窗位置
notihubctl theme-file nord       # 切换主题
notihubctl width 420             # 设置弹窗宽度
notihubctl set Limit 5           # 写入 Notifications 设置
notihubctl rule-set quiet-mail appname=Thunderbird skip_display=true
notihubctl focus-set work allow=Slack,Thunderbird
notihubctl focus work            # 切换专注模式；'off' 关闭
notihubctl osd volume 40         # 显示 OSD（非 Plasma 回退）
notihubctl test                  # 运行演示通知
```

除启动时读取的设置外，修改都会即时生效。启动时读取的设置包括 `Modules`、`Blur`、`JobProgress`、`AppProgress` 和 `Portal`；修改后请运行 `notihubctl restart` 或重启服务。

`notihubctl get <key>` 与 `notihubctl set <key> <value>` 只访问 `[Notifications]` 设置；其他分组请使用专用命令或直接编辑文件。完整命令列表（包括 `export`/`import`、`rules`、`focus`、`snooze`、`lockscreen`、`output`、`widgets` 和 `sounds`）见 `man notihubctl`。

## 配置

| 路径 | 用途 |
| --- | --- |
| `~/.config/notihubrc` | 用户配置（INI/KConfig 风格），由 `notihubctl` 与配置视图创建和更新。 |
| `/etc/xdg/notihubrc` | 由 `notihub-notify-config` 安装的系统级默认值。用户键优先；notiHub 从不写入 `/etc`。 |
| `~/.config/notihub/fonts.json` | 面板与弹窗文本的界面字体家族、字号、字重和行距。 |
| `~/.config/notihub/themes/`、`~/.local/share/notihub/themes/`、`/usr/share/notihub/themes/` | 主题搜索路径，按此顺序查找。 |
| `~/.local/share/notihub/history.json`、`~/.local/share/notihub/snoozed.json` | 持久化通知历史与稍后提醒。 |
| `~/.config/notihub-setup/backup/` | `notihub-setup` 修改门户文件前生成的备份，`--undo` 可恢复。 |
| `$XDG_CONFIG_HOME/notihub-backup-*.tar.gz` | `notihubctl import` 覆盖现有配置前自动生成的备份。 |
| `$XDG_CONFIG_HOME/notihub-setup.state` | `notihub-setup` 为 `--undo` 记录的更改（默认位于 `~/.config/notihub-setup.state`）。 |

`notihubrc` 包含 `[Notifications]`、`[Appearance]`、`[Modules]`、`[Sounds]`、`[Rule <name>]`、`[Focus <name>]` 和 `[Button <name>]` 段。每个键的说明见 `man notihubrc`。`Modules` 可用值为 `notifications`、`centre`、`osd` 和 `lockkeys`。

### 配置视图类别

| 类别 | 可修改内容 |
| --- | --- |
| Basic display | Language（即时生效）、Enabled、Limit、HistoryLength、NewestFirst、IndicateHidden。 |
| Panel configuration | NotifyWidth（240–900；Reset 恢复 380）。拖动通知中心内边可实时预览宽度，松开后才保存。 |
| Popups & timeouts | NotifyPosition、NotifyMarginX/Y、Timeout、TimeoutLow、TimeoutCritical、HoverPause、SnoozeMinutes。 |
| Grouping & idle | CoalesceThreshold、CoalesceWindowMs、AutoCollapseOver、IdleThresholdMs、QuietWhileBusy。 |
| Privacy & integration | JobProgress、AppProgress、LockscreenPrivacy、Portal。JobProgress、AppProgress 与 Portal 带有重启标记。 |
| Theme | 深色/浅色配色、ThemeFile、AccentColor、所选自定义主题的组件颜色，以及界面字体与排版选项。 |
| Application management | 应用与系统服务列表；7 项按应用设置保存在 `[Rule app-<id>]` 中。开启 Ignored 会停用并锁定 Enabled；映射关系见[用户指南](docs/notihub/USER-GUIDE.zh-CN.md#application-management)。 |

修改会逐键立即写入 `~/.config/notihubrc`；非法值或不可写文件会保留原值并报告错误。勿扰不属于此视图，请使用控制中心的小组件或 `notihubctl dnd`。

主题是 JSON 文件，解析顺序为 `~/.config/notihub/themes`、`~/.local/share/notihub/themes`、`/usr/share/notihub/themes`；无效文件会报告字节偏移并回退到下一个候选。`notihubctl themes` 列出可用主题与路径，`notihubctl edit-theme` 把当前主题复制到 `~/.config/notihub/themes/` 并打开。主题中的 `font.*` 键与 `[Appearance] FontSize` 会被忽略；界面字体在「配置 → Theme」中设置并保存在 `fonts.json`。

## 从 glassosd 迁移

notiHub 1.0.0 是 glassosd 0.3.5 的完整 Rust 重写，并替换了所有用户可见名称。旧二进制、命令、包名和 D-Bus 名不会作为别名保留。完整映射与边界情况见[迁移指南](docs/notihub/MIGRATION.zh-CN.md)；要点如下。

| 旧名称（glassosd） | notiHub 1.0.0 |
| --- | --- |
| `glassosd`、`glassosdctl`、`glassosd-setup` | `notihub`、`notihubctl`、`notihub-setup` |
| 软件包 `glassosd`、`glassosd-notify-config` | `notihub`、`notihub-notify-config` |
| `~/.config/glassosdrc`、`/etc/xdg/glassosdrc` | `~/.config/notihubrc`、`/etc/xdg/notihubrc` |
| `glassosd.service` | `notihub.service` |
| `org.glassosd.Daemon`、`org.glassosd.Control` | `org.notihub.Daemon`、`org.notihub.Control` |
| `org.freedesktop.impl.portal.desktop.glassosd`、`glassosd.portal` | `org.freedesktop.impl.portal.desktop.notihub`、`notihub.portal` |
| 环境变量 `GLASSOSD_APP` | `NOTIHUB_APP` |

开始前先备份旧用户文件：

```sh
cp -a ~/.config/glassosdrc ~/glassosdrc.bak
cp -a ~/.config/glassosd ~/glassosd-config.bak
cp -a ~/.local/share/glassosd ~/glassosd-data.bak
```

1. 安装 notiHub 软件包。它们会冲突并替换旧包，但不会停止旧服务，也不会修改旧服务的 systemd 启用状态。请手动停止并禁用旧用户服务（`glassosd.service`），然后启用并启动 `notihub.service`。如果旧单元已被移除，请结束残留的旧进程或重新登录。
2. 首次启动时，notiHub 会把已有数据逐字节复制一次，并保留旧文件：`glassosdrc` 复制为 `notihubrc`，同时复制 `fonts.json`、两个主题目录、`history.json` 和 `snoozed.json`。不会覆盖新路径中的文件；单项失败只记录日志。
3. 手动合并系统默认值：先运行 `diff -u /etc/xdg/glassosdrc /etc/xdg/notihubrc`，再只把改动过的键写入 `~/.config/notihubrc` 或系统默认文件。迁移从不写入 `/etc`。若检测到旧 `/etc/xdg/glassosdrc` 或旧门户后端条目，通知中心和配置视图顶部会显示一次性的只读提示。
4. 更新门户路由。运行 `notihub-setup`，在用户的 `~/.config/xdg-desktop-portal/portals.conf` 中加入 `[preferred]` 与 `org.freedesktop.impl.portal.Notification=notihub`；它会将原文件备份到 `~/.config/notihub-setup/backup/`，`--undo` 可恢复。其他门户接口保持不变。也可以手动编辑文件，重启 `xdg-desktop-portal.service` 或重新登录，并删除用户门户目录中的 `glassosd.portal`。
5. 更新脚本与规则。旧命令已不存在，请把 `glassosdctl` 替换为 `notihubctl`（参数语义不变）。规则命令会收到 `NOTIHUB_APP`、`SUMMARY`、`BODY`、`CATEGORY`、`URGENCY`、`ID` 和 `DESKTOP_ENTRY`；只有 `GLASSOSD_APP` 更名为环境变量，notiHub 不会注入旧变量。规则命令不经 shell 执行，禁止把 `%s` 拼进 `sh -c`。
6. 查看下方的[已知差异](#已知差异)，并运行 `notihubctl status`。

## 回滚

1. 停止并禁用新服务，必要时结束残留的守护进程：`systemctl --user disable --now notihub.service`（或 `pkill -x notihub`），或者重新登录。
2. 如果修改过门户路由，运行 `notihub-setup --undo`，或从 `~/.config/notihub-setup/backup/` 恢复 `~/.config/xdg-desktop-portal/portals.conf`。
3. 移除新软件包：`sudo apt remove notihub notihub-notify-config` 或 `sudo dnf remove notihub notihub-notify-config`。
4. 重新安装旧版 glassosd 0.3.5 软件包或二进制文件，并重新启用旧用户服务；如果卸载软件包时移除了旧单元，请先重新安装它。
5. 旧配置和历史从未被删除：迁移只做复制。它们可以直接继续使用。如果旧版本需要读取仅在 notiHub 中修改过的数据，请恢复[迁移章节](#从-glassosd-迁移)中创建的备份。

## 已知差异

- 所有二进制、man 页、软件包、服务单元、D-Bus 名与门户名称都已更改；旧命令不再存在。脚本需要使用上面的替换名称；参数语义不变。
- `notihubctl` 的帮助与错误信息为双语，并跟随所配置的 `Language`。
- `Language` 即时生效。（旧 Qt 版本在 KF6 6.8 之前可能需要重启。）
- 配置键及语义、主题 JSON 字段以及历史/稍后提醒 JSON 结构保持不变。无法解析的输入按文档中的回退规则处理，或被报告并保留，不会被静默重写。
- 勿扰不在配置视图中编辑，也不受语言切换影响。
- 旧系统配置与旧门户后端从不自动迁移或改写，只会显示一次性提示。
- 软件包名、版本、`--version` 输出和发布标签均为 1.0.0。
- 仅支持 Layer Shell Wayland；仍不支持 GNOME 与 X11。完整的键盘导航和屏幕阅读器无障碍支持不属于 1.0.0。

## 文档

- [用户指南](docs/notihub/USER-GUIDE.zh-CN.md) — 通知、OSD、控制中心小组件、配置、规则、服务管理与故障排查
- [各合成器的设置](docs/zh-CN/compositors.md)、[沙盒应用与 portal](docs/zh-CN/portal-routing.md)、[故障排查](docs/zh-CN/troubleshooting.md)
- [迁移指南](docs/notihub/MIGRATION.zh-CN.md) — 完整命名映射、数据迁移、门户与环境变量细节、回滚
- man 页：[notihub(1)](man/notihub.1)、[notihubctl(1)](man/notihubctl.1)、[notihubrc(5)](man/notihubrc.5)
- [CLI 实现说明](docs/notihub/cli.md)、[CI 说明](docs/notihub/ci.md)、[golden 示例](docs/notihub/golden-samples.md)、[性能基线](docs/notihub/performance-baseline.md)、[Rust 选型记录](docs/notihub/rust-selection.md)、[阶段 0 环境](docs/notihub/stage0-environment.md)
- [产品需求](docs/prd/PRD-notiHub重写与打包.md)

## 许可证

代码、主题与文档以 GPL-2.0-or-later 许可；见 [LICENSE](LICENSE) 与 [LICENSES/GPL-2.0-or-later.txt](LICENSES/GPL-2.0-or-later.txt)。`crates/notihub-ui/icons/` 中的图标集以 CC0-1.0 提供；见 [LICENSES/CC0-1.0.txt](LICENSES/CC0-1.0.txt)。`vendor/iced_exdevtools/` 中 vendored 的 `iced_exdevtools` crate 以 MIT 许可；见 [LICENSES/MIT.txt](LICENSES/MIT.txt)。
