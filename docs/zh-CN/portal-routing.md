<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 沙盒应用与 portal

[English](../portal-routing.md) | **简体中文**

译自 docs/portal-routing.md

Flatpak 及其他沙盒应用无法访问 `org.freedesktop.Notifications`——该名称在其沙盒之外。它们通过 `xdg-desktop-portal` 转发，后者会校验请求并交给某个*后端*。

没有回退机制。如果没有任何后端实现 `org.freedesktop.impl.portal.Notification`，portal 就完全不会导出通知接口，沙盒应用的通知也就无处可去。它绝不会自己去寻找守护进程，无论那个守护进程多么正确。

**notiHub 实现了该后端**，所以解决办法就是让 portal 指向它。该后端的总线名是 `org.freedesktop.impl.portal.desktop.notihub`，软件包附带的描述文件是 `notihub.portal`。

## 查看当前配置

```bash
grep -r "impl.portal.Notification" /usr/share/xdg-desktop-portal/ /etc/xdg-desktop-portal/ ~/.config/xdg-desktop-portal/ 2>/dev/null
```

`plasmanotify` 是 KDE 的默认后端，也是常见的故障原因。该名称由 plasmashell 自身注册，且不附带 D-Bus 服务文件，因此如果 plasmashell 没有在提供通知服务，所有 portal 通知都会直接失败：

```
org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable
```

`gtk` 可以工作，但它是一个中继：它在转发途中把 portal 的格式转换成较旧的 freedesktop 格式，并把自己报告为版本 1。随后 portal 会剥离 `sound`、`category`、`markup-body`、所有显示提示以及所有按钮用途，之后才到达你的守护进程。`priority: high` 和 `priority: normal` 到达时完全相同。

## 让它指向 notiHub

`notihub-setup` 会检查当前路由，并在你确认后写入用户级配置。手动操作如下：

```bash
mkdir -p ~/.config/xdg-desktop-portal
cat > ~/.config/xdg-desktop-portal/portals.conf <<'EOF'
[preferred]
org.freedesktop.impl.portal.Notification=notihub
EOF
```

`notihub-setup` 会把同样的 `[preferred]` 段写入 `~/.config/xdg-desktop-portal/portals.conf` 与 `~/.config/xdg-desktop-portal/<desktop>-portals.conf`（例如 `kde-portals.conf`）；当 `XDG_CURRENT_DESKTOP` 指定了桌面时，还会包含 `default=<desktop>`。如果你手动编辑且你的桌面会读取自己的 `<desktop>-portals.conf`，请把同一个键也写进那个文件——桌面专属文件优先于 `portals.conf`。其他 portal 接口不会被改动。写入前，原有文件会备份到 `~/.config/notihub-setup/backup/`；写入后，`notihub-setup` 会依次重启 `notihub.service` 与 `xdg-desktop-portal.service`。

然后重启守护进程与 portal：

```bash
systemctl --user restart notihub.service
systemctl --user restart xdg-desktop-portal.service
```

请**先**重启 notiHub，再重启 portal。portal 在构造其代理时只读取一次后端接口版本，之后不会再查——如果那一刻 notiHub 不在总线上，它就会在 portal 进程的整个生命周期内被视为版本 1，于是你会遇到上面所述的字段剥离。通过软件包安装时，D-Bus 服务文件会让 portal 自行启动 notiHub，从而避免这一竞态；上面的顺序只在手动重启时才重要。

之后重启所有正在运行的 Flatpak——Electron 和 Chromium 在启动时只探测一次，并缓存结果。

## 验证是否生效

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification version
```

`u 2` 表示 notiHub 正在提供服务，且没有任何内容被剥离。`u 1` 表示要么正在使用另一个后端，要么 notiHub 输掉了上面的启动竞态。

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification SupportedOptions
```

该命令列出 notiHub 向应用通告的内容。为空表示正在应答的是版本 1 的后端。

直接通过 portal 发送一条通知：

```bash
gdbus call --session --dest org.freedesktop.portal.Desktop \
    --object-path /org/freedesktop/portal/desktop \
    --method org.freedesktop.portal.Notification.AddNotification \
    "test" "{'title': <'Portal'>, 'body': <'arrived'>}"
```

如需手动诊断某个具体应用，可检查哪个守护进程拥有通知名称、哪个 portal 后端处于活动状态，以及通知是否到达日志：

```bash
notihubctl status
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification version
journalctl --user -u notihub -f
```

## 停止 notiHub

运行 `notihub-setup --undo`。它会恢复自己记录过的文件（从 `~/.config/notihub-setup/backup/` 恢复先前的 `portals.conf`），并在 portal 文件发生变化时重启 `xdg-desktop-portal.service`。仅禁用服务会留下仍指向 notihub 的 `portals.conf`，而 portal 会启动其中指定的任何程序，所以 notiHub 会不断被重新拉起。

接下来会发生什么取决于当前由谁显示通知。如果是 notiHub，它会照常工作。如果你已经换回另一个守护进程——Plasma 自带的、dunst、swaync——notiHub 仍会以中继模式应答 portal 后端：把每条 portal 通知转发给当前拥有 `org.freedesktop.Notifications` 的进程，并把动作信号映射回去。关闭 `Portal` 设置时也会使用同样的中继模式。中继模式报告版本 1 且不通告任何 `SupportedOptions`，因此 portal 可能会剥离较新的字段；转发失败会在日志中记录一条警告。

## 如果你安装了两次 notiHub

有两个文件向 portal 注册 notiHub，且两者都会在 XDG 数据搜索路径中被找到：

```
xdg-desktop-portal/portals/notihub.portal
dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service
```

从源码安装之后又从软件包安装——或者手动把 `.portal` 复制到 `~/.local/share`，之后又安装了软件包——每种文件就会各有两个副本。优先级更高的一份会静默胜出：依次为 `$XDG_DATA_HOME`、`/usr/local/share`、`/usr/share`。

只要两者一致，就不会出问题。一旦其中一份较旧并声明了不同的接口集合，它们就会不一致，症状就是更新日志里能看到的功能不起作用，而所有日志里都没有任何说明。

`notihub-setup` 会检查数据搜索路径中是否存在 `notihub.portal`，缺失时报告错误，但不会扫描或清理重复副本。如需自行查看：

```bash
for d in "${XDG_DATA_HOME:-$HOME/.local/share}" /usr/local/share /usr/share; do
  ls "$d"/xdg-desktop-portal/portals/notihub.portal \
     "$d"/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service 2>/dev/null
done
```

如果发现主目录下有旧副本请删除；若你之前把旧的 `glassosd.portal` 复制到了那里，也请一并删除。被遮蔽的服务文件里过时的 `Exec=` 行*不是*问题所在——D-Bus 优先使用 `SystemdService=`，因此激活会经过 `notihub.service`，并启动该单元指定的那个二进制文件。

## portal 路径带来的好处

notiHub 在这条路径上收到的 app id 由 portal 根据沙盒推导得出，而不是由发送方自行声称，因此匹配 Flatpak 的 `desktop-entry` 规则不会被另一个自称相同名称的应用欺骗。这是唯一一条身份是事实而非声称的路由。

它还带来两件 freedesktop 规范无法表达的事情。发送方可以把通知标记为 `hide-content-on-lockscreen`——仍然显示，但文本会保留到你解锁之后才展示——或者 `hide-on-lockscreen`，完全不上屏并留在历史记录中。notiHub 两者都遵守，而 `notihubctl lockscreen hide-content` 会对未提出此类要求的发送方的所有通知应用同样的处理。这需要由某个程序拥有 `org.freedesktop.ScreenSaver`，KWin 和 GNOME 都具备；只有 swaylock 的裸 wlroots 会话无法被观测，会被视为已解锁（启动时会记录一条 info 日志）。

有一项东西无法跨过这道桥：portal 格式没有 `value` 进度提示的等价物，因此 Flatpak 报告下载时得到的卡片没有进度条。直接使用 `org.freedesktop.Notifications` 的应用仍然会有。原地替换通知是可以的——portal 通过 `(app id, string id)` 来寻址通知，因此复用 id 会更新卡片，这正是旧接口上 stack tag 所实现的效果。

### 自行绘制通知的应用

另外，如果一个应用的沙盒阻止了通知总线，且其工具包早于 portal 支持，它会自行渲染通知窗口——通常没有样式，出现在你没选的角落。Proton Mail 就是一个常见例子。

```bash
flatpak info --show-permissions <app.id> | grep -A3 "Session Bus"
```

那里没有 `org.freedesktop.Notifications=talk` 意味着该应用无法访问任何守护进程。libnotify 0.8+ 会自动使用 portal，无需权限，所以请先修复上面的 portal 路由。如果应用仍然自行绘制，就直接授予权限——注意这确实会扩大该应用的沙盒：

```bash
flatpak override --user --talk-name=org.freedesktop.Notifications <app.id>
```

用 `flatpak override --user --reset <app.id>` 撤销。无论哪种方式，都要**完全退出并重新启动该应用**——Electron 和 Chromium 在启动时只探测一次通知服务器，并在进程生命周期内缓存结果。
