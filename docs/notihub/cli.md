# notiHub CLI (notihubctl / notihub-setup)

状态：阶段 1 实现。源码位于 `crates/notihub-cli`，包含两个二进制目标：

- `notihubctl`：旧 `tools/glassosdctl` 的 Rust 重写，命令名、参数与脚本可解析输出保持兼容；
- `notihub-setup`：`notihub_core::setup` 的命令行包装，负责按用户确认执行首次设置或 `--undo`。

两个工具都不修改 `crates/notihub-core` / `crates/notihub-daemon`，安装或启动本身不会写用户配置；只有用户主动运行设置或在 CLI 中执行写配置的命令时才会写入。无需 root。

## 命名与 D-Bus 映射

| 旧（glassosd） | 新（notiHub） |
| --- | --- |
| `glassosdctl` | `notihubctl` |
| `glassosd-setup` | `notihub-setup` |
| `glassosd.service` | `notihub.service` |
| `glassosd.portal` | `notihub.portal` |
| `glassosdrc` / `/etc/xdg/glassosdrc` | `notihubrc` / `/etc/xdg/notihubrc` |
| `~/.config/glassosd/`、`~/.local/share/glassosd/` | `~/.config/notihub/`、`~/.local/share/notihub/` |
| 总线名 `org.glassosd.Daemon` | 总线名 `org.notihub.Daemon` |
| 对象路径 `/Control` | 对象路径 `/Control`（不变） |
| 接口 `org.glassosd.Control` | 接口 `org.notihub.Control` |

`notihubctl` 不再依赖 `kreadconfig6` / `kwriteconfig6` / `busctl` 来读写配置或调用控制接口：配置通过 `notihub_core::config` 直接读写 INI，D-Bus 通过网络 `zbus` 连接会话总线（`DBUS_SESSION_BUS_ADDRESS`）。音量/亮度 OSD 仍按旧语义调用系统工具（如 `wpctl`、`brightnessctl`）。

## notihubctl 命令对照表

所有旧 `tools/glassosdctl` 子命令均已提供；除品牌和 D-Bus 名称外，命令名、参数及输出语义保持不变。`--help` / `-h` 与错误提示使用 `Language` 双语；普通命令输出保持旧 CLI 的英文脚本格式。

| 用法（旧命令名相同） | English description | 中文说明 |
| --- | --- | --- |
| `status` | Show daemon, control bus, settings and rules | 显示守护进程、控制总线、设置与规则状态 |
| `version` | Print the running daemon version | 输出正在运行的守护进程版本 |
| `get <key>` | Print a setting | 读取一项设置 |
| `set <key> <value>` | Change a setting and apply it live | 修改设置并即时生效 |
| `dnd [on\|off\|toggle]` | Show or change Do Not Disturb | 查看或切换“请勿打扰” |
| `history [show\|hide]` | Show, hide or toggle the notification history | 显示、隐藏或切换通知历史 |
| `dismiss` | Dismiss all visible notifications | 关闭所有可见通知 |
| `osd volume [raise\|lower\|mute\|0-100]` | Change volume and show its OSD | 调节音量并显示 OSD |
| `osd mic [mute\|0-100]` | Change microphone volume and show its OSD | 调节麦克风音量并显示 OSD |
| `osd brightness [raise\|lower\|0-100]` | Change screen brightness and show its OSD | 调节屏幕亮度并显示 OSD |
| `osd text <icon> <text>` | Show an OSD with an icon and text | 显示带图标和文本的 OSD |
| `rules` | List notification rules | 列出通知规则 |
| `rule-set <name> [key=value]...` | Create or update a notification rule | 创建或更新通知规则 |
| `rule-del <name>` | Delete a notification rule | 删除通知规则 |
| `themes` | List theme search paths and available themes | 列出主题搜索路径与可用主题 |
| `theme-file [name\|none]` | Show, set or clear the theme file | 查看、设置或清除主题文件 |
| `edit-theme` | Copy the active theme into your config and edit it | 复制当前主题到用户配置并编辑 |
| `module [name] [on\|off]` | List or toggle modules | 列出或开关模块 |
| `theme [dark\|light]` | Show or set the theme mode | 查看或设置主题模式 |
| `accent [#rrggbb]` | Show or set the accent colour | 查看或设置强调色 |
| `layer [top\|overlay]` | Show or set the notification layer | 查看或设置通知层 |
| `blur [auto\|on\|off]` | Show or set background blur | 查看或设置背景模糊 |
| `solidity [value]` | Show or set notification opacity | 查看或设置通知不透明度 |
| `font [auto\|size]` | Show or set the notification font size | 查看或设置通知字体大小 |
| `lines [count]` | Show or set popup body lines | 查看或设置弹窗正文行数 |
| `centre-lines [count]` | Show or set notification centre body lines | 查看或设置通知中心正文行数 |
| `scale [factor]` | Show or set the UI scale | 查看或设置界面缩放 |
| `width [pixels]` | Show or set popup width | 查看或设置弹窗宽度 |
| `snooze [minutes]` | Show or set the default snooze duration | 查看或设置默认稍后提醒时长 |
| `lockscreen [show\|hide-content\|hide]` | Show or set lockscreen privacy | 查看或设置锁屏隐私模式 |
| `quiet-while-busy [on\|off]` | Show or set quiet-while-busy | 查看或设置忙碌时静默 |
| `focus [name\|off]` | Show or select a focus mode | 查看或选择专注模式 |
| `focus-set <name> [allow=A,B] [block=C,D]` | Create or update a focus mode | 创建或更新专注模式 |
| `focus-del <name>` | Delete a focus mode | 删除专注模式 |
| `search <text>` | Search notification history | 搜索通知历史 |
| `sounds` | List sound themes and available sound names | 列出声音主题与可用声音名 |
| `sound [on\|off]` | Show or toggle notification sounds | 查看或开关通知提示音 |
| `osd-sound [on\|off\|default\|name\|path]` | Show or set the volume OSD sound | 查看或设置音量 OSD 提示音 |
| `snoozed` | List snoozed notifications | 列出已稍后提醒的通知 |
| `badge [on\|off]` | Show or toggle the tray badge | 查看或开关托盘角标 |
| `position [where]` | Show or set popup position | 查看或设置弹窗位置 |
| `offset [X] [Y]` | Show or set popup edge offset | 查看或设置弹窗边距偏移 |
| `centre-position [left\|right]` | Show or set notification centre position | 查看或设置通知中心位置 |
| `osd-position [top\|centre\|bottom]` | Show or set OSD position | 查看或设置 OSD 位置 |
| `header [list\|none\|default\|parts]` | Show or set popup header parts | 查看或设置弹窗标题栏组成部分 |
| `icons [own\|theme]` | Show or set the icon set | 查看或设置图标风格 |
| `osd-icon [on\|off]` | Show or toggle the OSD icon | 查看或开关 OSD 图标 |
| `widgets [list\|default\|names]` | Show or set notification centre widgets | 查看或设置通知中心小组件 |
| `output [popups\|osd\|centre] [value]` | Show or set the output for notifications | 查看或设置通知输出屏幕 |
| `level [segmented\|bar]` | Show or set the volume level style | 查看或设置音量条样式 |
| `test` | Send a set of sample notifications | 发送一组示例通知 |
| `export [file] [--with-history]` | Export configuration and themes to a tarball | 将配置与主题导出为压缩包 |
| `import <file>` | Import a configuration tarball (backs up first) | 导入配置压缩包（先备份现有配置） |
| `restart` | Restart the notiHub user service | 重启 notiHub 用户服务 |
| `log` | Follow the notiHub user service log | 跟踪 notiHub 用户服务日志 |

兼容别名：`center-lines` 等同 `centre-lines`，`center-position` 等同 `centre-position`。

特殊行为：

- 无参数等同 `status`；`status` 不要求守护进程在线，会显示配置与规则状态。
- `notihubctl --version` 只输出 CLI 包版本 `1.0.0`（不连接 D-Bus）；`notihubctl version` 输出运行中的守护进程版本。
- 未知命令、未知选项、缺少/多余参数会向 stderr 输出中英双语可读错误并返回非 0 退出码（解析错误为 2）。
- `restart` 调用 `systemctl --user restart notihub.service`，`log` 执行 `journalctl --user -u notihub -f`（与旧 CLI 行为一致）。
- `export` / `import` 使用系统 `tar` 打包/解包 `notihubrc`、用户主题与可选历史；`import` 前先备份。
- `edit-theme` 将当前主题复制到用户配置并使用 `VISUAL` / `EDITOR` 打开（无编辑器时回退）。

## 双语与 Language 规则

`notihubctl` 和 `notihub-setup` 的 `--help` 与错误提示均为英文/简体中文双语。每次启动时按 `core::i18n` 规则解析：

1. 优先读取 `[Notifications] Language`（`system`、`en`、`zh_CN`，不区分大小写）；
2. 值为 `system`、缺省或未知时跟随 locale：`LC_ALL` > `LC_MESSAGES` > `LANG` 中第一个非空值，语言部分为 `zh` 时使用 `zh_CN`，否则英文；
3. 每次调用重新解析，修改配置或 locale 后无需重启。

示例（均已实际运行验证）：

```sh
# LANG=en_US -> 英文
LANG=en_US.UTF-8 notihubctl --help
# LANG=zh_CN -> 中文
LANG=zh_CN.UTF-8 notihubctl --help
# 配置 [Notifications] Language=zh_CN 覆盖 LANG=en_US
LANG=en_US.UTF-8 notihubctl --help
# 配置 [Notifications] Language=en 覆盖 LANG=zh_CN
LANG=zh_CN.UTF-8 notihubctl --help
```

错误示例：

```text
$ LANG=en_US.UTF-8 notihubctl does-not-exist
Unknown command: does-not-exist
Usage: notihubctl <command> [arguments]   # EXIT 2

$ LANG=zh_CN.UTF-8 notihubctl --bad-flag
未知选项：--bad-flag
用法：notihubctl <命令> [参数]                 # EXIT 2

$ LANG=en_US.UTF-8 notihubctl version          # 守护进程未运行
Could not connect to the notiHub daemon: ...    # stderr, EXIT 1
```

## notihub-setup

仅做参数解析、语言解析和真实 `SystemFs` / `SystemRunner` 装配，全部设置/恢复逻辑与确认规则来自 `notihub_core::setup`。

| 选项 | 说明 |
| --- | --- |
| 无参数 | 交互式逐项确认，默认接受（回车 / `y` / `yes` / `是`；EOF 视为拒绝） |
| `--yes` | 不询问，接受所有设置步骤 |
| `--undo` | 撤销 `notihub-setup` 记录过的更改（按 core 语义恢复） |
| `-h`, `--help` | 显示双语帮助并退出（不写配置） |
| `--version` | 显示 `1.0.0` 并退出（不写配置） |

`--help` / `--version` 不会触碰真实 HOME 配置；未加 `--yes` 时逐项确认来自 core 的确认回调，本二进制不绕过该逻辑。

英文/中文示例：

```text
$ LANG=en_US.UTF-8 notihub-setup --help
notiHub 1.0.0
Usage: notihub-setup [--yes] [--undo]
Options:
  --yes                Accept every setup step without asking
  --undo               Undo changes made by notihub-setup

$ LANG=zh_CN.UTF-8 notihub-setup --help
notiHub 1.0.0
用法：notihub-setup [--yes] [--undo]
选项：
  --yes                不询问，接受所有设置步骤
  --undo               撤销 notihub-setup 所做的更改
```

## 调用的守护进程控制接口

客户端常量：`BUS_NAME = "org.notihub.Daemon"`、`OBJECT_PATH = "/Control"`、`INTERFACE = "org.notihub.Control"`。`notihubctl` 通过 `ControlClient` 抽象调用，D-Bus 方法为 PascalCase（与旧 `controller.cpp` 对应新名）；连接惰性建立，仅在需要的命令中调用。

| D-Bus 方法 | 签名（入参 -> 返回） | notihubctl 使用场景 |
| --- | --- | --- |
| `Version` | `() -> s` | `version`、`status`、在线检测 |
| `DismissAll` | `() -> i` | `dismiss`（输出关闭数量） |
| `ToggleHistory` | `() -> ()` | `history`（无参数切换） |
| `ShowHistory` | `() -> ()` | `history show` |
| `Search` | `(s) -> ()` | `search <text>` |
| `HideHistory` | `() -> ()` | `history hide` |
| `ToggleDoNotDisturb` | `() -> b` | `dnd toggle`、`dnd` 切换 |
| `SetDoNotDisturb` | `(b) -> ()` | `dnd on` / `dnd off` |
| `DoNotDisturb` | `() -> b` | `dnd` 无参数查询 |
| `VolumeChanged` | `(ii) -> ()` | `osd volume` |
| `MicrophoneVolumeChanged` | `(i) -> ()` | `osd mic` |
| `BrightnessChanged` | `(i) -> ()` | `osd brightness` |
| `ShowText` | `(ss) -> ()` | `osd text <icon> <text>` |
| `Reload` | `() -> ()` | `set` 写配置后及规则修改后的热重载 |

另外 `status` 会查询 `org.freedesktop.DBus.GetConnectionUnixProcessID("org.freedesktop.Notifications")` 以显示通知归属；旧 `controller.cpp` 中 `Hide`、`ShowProgress`、`KeyboardBrightnessChanged` 未被 CLI 使用。最终方法名与签名以 `crates/notihub-daemon` 为准；若 daemon 实现不同，需要对齐 `src/client.rs` 中的 `Control` proxy。

## 验证记录

在 `/home/ziogn/vsprojects/glassosd` 实际运行（无真实用户会话/配置改动）：

| 命令 | EXIT | 结果 |
| --- | --- | --- |
| `cargo test -p notihub-cli` | 0 | 47 个库单元测试 + 2 个 D-Bus mock 集成测试通过（共 49；bin/doc 0） |
| `cargo test -p notihub-cli --test dbus_mock` | 0 | 2 passed（私有 `dbus-daemon` + mock `org.notihub.Control`） |
| `cargo build -p notihub-cli` | 0 | 生成 `target/debug/notihubctl`、`target/debug/notihub-setup` |
| `LANG=en_US.UTF-8 target/debug/notihubctl --help` | 0 | 英文帮助 |
| `LANG=zh_CN.UTF-8 target/debug/notihubctl --help` | 0 | 中文帮助 |
| `target/debug/notihubctl --version` | 0 | 输出 `1.0.0` |
| `LANG=en_US.UTF-8 target/debug/notihubctl does-not-exist` | 2 | stderr: `Unknown command: does-not-exist` + usage |
| `LANG=en_US.UTF-8 target/debug/notihubctl --bad-flag` | 2 | stderr: `Unknown option: --bad-flag` + usage |
| `DBUS_SESSION_BUS_ADDRESS=unix:path=<temp>/no-bus target/debug/notihubctl version` | 1 | stderr: `Could not connect to the notiHub daemon: ...` |
| `LANG=en_US.UTF-8 target/debug/notihub-setup --help` | 0 | 英文帮助 |
| `LANG=zh_CN.UTF-8 target/debug/notihub-setup --help` | 0 | 中文帮助 |
| `target/debug/notihub-setup --version` | 0 | 输出 `1.0.0` |

smoke 测试使用隔离的 `HOME`、`XDG_CONFIG_HOME`、`XDG_DATA_HOME`、`XDG_CACHE_HOME`、`XDG_RUNTIME_DIR` 和不存在的 `DBUS_SESSION_BUS_ADDRESS`；运行结束后临时目录中无任何新文件。

测试覆盖：命令表双语完整性、参数解析/校验/别名、`--help`/`--version` 不触碰 D-Bus/配置、配置读写与 `Reload`、规则/专注模式、外观校验、主题/模块、OSD/音量/麦克风解析、稍后提醒、导出/导入、未知命令/选项错误与退出码、`notihub-setup` 的 `--yes`、交互确认/拒绝、`--undo`、X11 中止、EOF 安全拒绝（均用内存文件系统/假 runner，不触碰真实 systemd/portal）。

## 未验证项与风险

- 未与真实 `crates/notihub-daemon` 做端到端验证（该 crate 由另一代理实现中）；已用私有 `dbus-daemon` + mock 服务验证全部 14 个控制方法与参数序列化/返回解析。
- 未对真实 HOME/systemd/xdg-desktop-portal 运行 `notihub-setup --yes` / `--undo`；相关行为仅在内存 `MemFs` + `FakeRunner` 中验证。
- `notihubctl` 的 `osd volume/mic/brightness`、`restart`、`log`、`test`、`export/import` 等依赖外部命令的路径未在本机真实调用；其参数拼装与失败处理由单元测试覆盖。
- 最终守护进程方法名/签名若与上表不同，需要更新 `crates/notihub-cli/src/client.rs` 的 proxy 并与 daemon 对齐后补端到端验证。
