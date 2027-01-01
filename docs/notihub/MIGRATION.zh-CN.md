<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 从 glassosd 迁移到 notiHub 1.0.0

[English](MIGRATION.md) | **简体中文**

notiHub 是 glassosd 0.3.5 的彻底重写版：命令、包名、D-Bus 名、配置路径与
环境变量都更名为 notihub / notiHub，**不保留旧名称的兼容别名**。本指南说明
如何安全升级、旧数据如何复制、需要手动修改哪些内容，以及如何回滚。

> 升级前请备份 `~/.config/glassosdrc`、`~/.config/glassosd/`、
> `~/.local/share/glassosd/` 以及你修改过的系统配置。notiHub 不会删除任何
> 旧文件，但备份始终是回滚的第一步。

## 1. 安装新包

Debian 12 / Ubuntu 24.04：

~~~bash
sudo apt install ./notihub_1.0.0_amd64.deb ./notihub-notify-config_1.0.0_all.deb
~~~

Fedora 42+ / Rawhide：

~~~bash
sudo dnf install ./notihub-1.0.0-1.fc42.x86_64.rpm ./notihub-notify-config-1.0.0-1.fc42.noarch.rpm
~~~

两个包都声明与旧 `glassosd` / `glassosd-notify-config` 包冲突并替换它们，
因此包管理器会在安装时移除旧包；不会同时存在两个通知守护进程包。
安装过程**不会**自动停止正在运行的旧 `glassosd.service` 进程，也**不会**
修改你的 systemd 用户启用状态，以免结束图形会话或丢失未保存的工作。

主包提供 `notihub`、`notihubctl`、`notihub-setup`、man 页、systemd 用户
单元、D-Bus 服务文件（通知与门户）与 `notihub.portal`。扩展包
`notihub-notify-config` 仅提供 `/etc/xdg/notihubrc` 默认预设，不携带主题。

## 2. 停止旧守护进程并启用新服务

旧包已卸载，但旧进程可能仍在占用 `org.freedesktop.Notifications`。

1. 先尝试停止旧用户服务：

   ~~~bash
   systemctl --user disable --now glassosd.service
   ~~~

2. 如果旧 unit 文件已随包卸载而返回 `Unit glassosd.service not loaded`，
   可结束残留进程或注销重新登录（推荐后者，不会打断正在保存的工作）：

   ~~~bash
   pkill -x glassosd
   ~~~

   若仍有进程残留，注销并重新登录即可清空用户会话中的旧进程。

3. 启用并启动新服务：

   ~~~bash
   systemctl --user enable --now notihub.service
   ~~~

也可以运行 `notihub-setup`，它会逐项询问（或使用 `--yes` 跳过询问）并
只写入用户级配置；`notihub-setup --undo` 可回退它写入的内容。未启用
`notihub.service` 时，首条通知仍可通过通知的 D-Bus 激活启动 notihub，
但 OSD、锁键提示与托盘在首条通知到达前不会运行。

4. 验证：

   ~~~bash
   notihubctl status
   notify-send "notiHub" "迁移完成"
   ~~~

如果 notihub 抢不到 `org.freedesktop.Notifications`，会明确报错并退出；
此时通常是旧 `glassosd` 进程仍在运行，按上面步骤停止后重试。

## 3. 命名映射

| 类别 | 旧（glassosd） | 新（notiHub） |
| --- | --- | --- |
| 仓库与产品 | glassosd | notiHub |
| 包 | `glassosd`、`glassosd-notify-config` | `notihub`、`notihub-notify-config` |
| 二进制 | `glassosd`、`glassosdctl`、`glassosd-setup` | `notihub`、`notihubctl`、`notihub-setup` |
| 用户配置 | `~/.config/glassosdrc` | `~/.config/notihubrc` |
| 字体配置 | `~/.config/glassosd/fonts.json` | `~/.config/notihub/fonts.json` |
| 用户主题 | `~/.config/glassosd/themes/`、`~/.local/share/glassosd/themes/` | `~/.config/notihub/themes/`、`~/.local/share/notihub/themes/` |
| 历史与稍后提醒 | `~/.local/share/glassosd/history.json`、`snoozed.json` | `~/.local/share/notihub/history.json`、`snoozed.json` |
| 系统预设 | `/etc/xdg/glassosdrc` | `/etc/xdg/notihubrc` |
| 系统主题 | `/usr/share/glassosd/themes/` | `/usr/share/notihub/themes/` |
| systemd 用户单元 | `glassosd.service` | `notihub.service` |
| 控制总线/接口 | `org.glassosd.Daemon` / `org.glassosd.Control` | `org.notihub.Daemon` / `org.notihub.Control` |
| 门户后端与描述 | `org.freedesktop.impl.portal.desktop.glassosd`、`glassosd.portal` | `org.freedesktop.impl.portal.desktop.notihub`、`notihub.portal` |
| 手册页 | `glassosd(1)`、`glassosdctl(1)`、`glassosdrc(5)` | `notihub(1)`、`notihubctl(1)`、`notihubrc(5)` |

通知的标准总线名 `org.freedesktop.Notifications` 不变，桌面应用无需修改。

## 4. 旧用户数据如何迁移

notihub 首次启动时执行一次性迁移，**逐字节复制**下列文件到新路径，并且：

- 不删除、不改写任何旧文件；
- 不覆盖新路径中已存在的文件；
- 单个文件失败不会阻断其余文件，只记录日志。

复制范围：

- `~/.config/glassosdrc` → `~/.config/notihubrc`
- `~/.config/glassosd/fonts.json` → `~/.config/notihub/fonts.json`
- `~/.config/glassosd/themes/*` → `~/.config/notihub/themes/*`
- `~/.local/share/glassosd/themes/*` → `~/.local/share/notihub/themes/*`
- `~/.local/share/glassosd/history.json` → `~/.local/share/notihub/history.json`
- `~/.local/share/glassosd/snoozed.json` → `~/.local/share/notihub/snoozed.json`

无法识别或损坏的主题文件只记录日志，不会复制。迁移只在首次启动执行；
新路径已有的文件优先保留。

系统级配置**不会**自动迁移：启动或迁移检查发现 `/etc/xdg/glassosdrc`、
旧 `portals.conf` 时只记录日志，并在通知中心与配置视图顶部显示一次性只读
提示（关闭后不再重复），不会写入 `/etc`。

### 手动合并系统预设

若你自定义过 `/etc/xdg/glassosdrc`，将其中非默认内容合并到
`/etc/xdg/notihubrc`（通常由 `notihub-notify-config` 提供）。可先对比：

~~~bash
diff -u /etc/xdg/glassosdrc /etc/xdg/notihubrc
~~~

然后只把你修改过的键写入新的用户配置 `~/.config/notihubrc` 或系统预设。
不要直接改名旧文件；旧包卸载后旧文件可能被保留，仅供参考。

## 5. 门户（portals.conf）

notiHub 的门户后端是 `org.freedesktop.impl.portal.desktop.notihub`。
若现有 `portals.conf` 仍把通知门户指向旧 glassosd 后端，notihub 会在日志、
通知中心与配置视图顶部给出一次性只读提示，但不会改写任何 `portals.conf`。

运行 `notihub-setup` 并在确认后，会让它在用户级
`~/.config/xdg-desktop-portal/portals.conf` 中写入：

~~~ini
[preferred]
org.freedesktop.impl.portal.Notification=notihub
~~~

其他门户接口保持不变；写入前会把原文件备份到
`~/.config/notihub-setup/backup/`。`notihub-setup --undo` 可恢复备份并移除
setup 写入的内容。也可以按同样内容手动编辑用户级 `portals.conf`，
然后重启 `xdg-desktop-portal.service`（或重新登录）。

若你之前把旧 `glassosd.portal` 复制到用户目录，请删除该旧描述文件，
让系统使用新包安装的 `notihub.portal`。

## 6. 规则命令环境变量

规则命令的环境变量只有**一个**改名：

| 旧 | 新 |
| --- | --- |
| `GLASSOSD_APP` | `NOTIHUB_APP` |

`SUMMARY`、`BODY`、`CATEGORY`、`URGENCY`、`ID`、`DESKTOP_ENTRY` 保持原名；
notiHub 不再注入任何 `GLASSOSD_*` 变量。请在 `~/.config/notihubrc` 的规则
`Command`/`run=` 中搜索旧变量并改为 `NOTIHUB_APP`：

~~~bash
grep -rn 'GLASSOSD_APP' ~/.config/notihubrc /etc/xdg/notihubrc 2>/dev/null
~~~

仍使用 `GLASSOSD_APP` 的规则不会自动改写，需手动更新。规则命令默认不经过
shell；不要把含 `%s` 的变量直接拼进 `sh -c` 字符串。

## 7. 已知差异与行为变化

- 命令与 man 页全部更名，旧命令不存在；脚本中的 `glassosdctl` 请改为
  `notihubctl`，参数语义保持一致。
- `notihubctl` 的帮助与错误提示支持英文/简体中文双语，跟随 `Language`。
- `Language` 修改后立即生效，不再需要重启守护进程（旧版在 KF6 < 6.8 上
  会提示重启）。
- 配置键名、语义、主题 JSON 字段、历史与稍后提醒 JSON 结构不变；无法识别
  的输入按 golden 约定处理或记录差异。
- 配置视图中的 `DoNotDisturb` 不写入配置文件；语言即时切换不改变取值集合
  与语义。
- 旧系统配置与旧门户条目的提示是一次性的，关闭后不会再次出现。
- 包版本、`notihub --version` 与发布标签均为 1.0.0。
- 仅支持 Layer Shell Wayland 合成器，不支持 GNOME 与 X11（与旧版一致）。

## 8. 备份与回滚

### 备份

升级前至少保存：

~~~bash
cp -a ~/.config/glassosdrc ~/glassosdrc.bak
cp -a ~/.config/glassosd ~/glassosd-config.bak
cp -a ~/.local/share/glassosd ~/glassosd-data.bak
~~~

系统级自定义配置请另行备份 `/etc/xdg/glassosdrc` 与相关
`portals.conf`。`notihub-setup` 修改前的 `portals.conf` 位于
`~/.config/notihub-setup/backup/`。

### 回滚到 glassosd

1. 停止并禁用新服务：`systemctl --user disable --now notihub.service`，
   必要时结束进程 `pkill -x notihub`，或注销重新登录。
2. 卸载新包：`sudo apt remove notihub notihub-notify-config`（Fedora 用
   `sudo dnf remove notihub notihub-notify-config`）。
3. 重新安装旧版 `glassosd` 0.3.5 包或从源码构建的旧二进制。
4. 旧数据仍在原路径，通常可直接使用；若旧版需要新数据，请从第 8 节开头
   的备份恢复。`notihub` 写入的新路径数据可保留以备再次升级。
5. 按旧版说明启用 `glassosd.service`；若启用了门户路由，先运行
   `notihub-setup --undo` 或恢复 `portals.conf` 备份。

notiHub 的迁移只复制、不删除旧文件，因此回滚不会丢失旧配置与历史。
