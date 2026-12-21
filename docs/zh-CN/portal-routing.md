<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 沙盒应用与 portal

[English](../portal-routing.md) | **简体中文**

译自 docs/portal-routing.md

Flatpak 及其他沙盒应用无法访问 `org.freedesktop.Notifications`——该名称在其沙盒之外。它们通过 `xdg-desktop-portal` 转发，后者会校验请求并交给某个*后端*。

没有回退机制。如果没有任何后端实现 `org.freedesktop.impl.portal.Notification`，portal 就完全不会导出通知接口，沙盒应用的通知也就无处可去。它绝不会自己去寻找守护进程，无论那个守护进程多么正确。

**glassosd 实现了该后端**，所以解决办法就是让 portal 指向它。

## 查看当前配置

```bash
grep -r "impl.portal.Notification" /usr/share/xdg-desktop-portal/ /etc/xdg-desktop-portal/ ~/.config/xdg-desktop-portal/ 2>/dev/null
```

`plasmanotify` 是 KDE 的默认后端，也是常见的故障原因。该名称由 plasmashell 自身注册，且不附带 D-Bus 服务文件，因此如果 plasmashell 没有在提供通知服务，所有 portal 通知都会直接失败：

```
org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable
```

`gtk` 可以工作，但它是一个中继：它在转发途中把 portal 的格式转换成较旧的 freedesktop 格式，并把自己报告为版本 1。随后 portal 会剥离 `sound`、`category`、`markup-body`、所有显示提示以及所有按钮用途，之后才到达你的守护进程。`priority: high` 和 `priority: normal` 到达时完全相同。

## 让它指向 glassosd

`glassosd-setup` 会检测这种情况并提议完成此操作。手动操作如下：

```bash
mkdir -p ~/.config/xdg-desktop-portal
cat > ~/.config/xdg-desktop-portal/portals.conf <<'EOF'
[preferred]
default=kde
org.freedesktop.impl.portal.Notification=glassosd
EOF
cp ~/.config/xdg-desktop-portal/portals.conf ~/.config/xdg-desktop-portal/kde-portals.conf
systemctl --user restart glassosd.service
systemctl --user restart xdg-desktop-portal.service
```

请**先**重启 glassosd，再重启 portal。portal 在构造其代理时只读取一次后端接口版本，之后不会再查——如果那一刻 glassosd 不在总线上，它就会在 portal 进程的整个生命周期内被视为版本 1，于是你会遇到上面所述的字段剥离。通过软件包安装时，D-Bus 服务文件会让 portal 自行启动 glassosd，从而避免这一竞态；上面的顺序只在手动重启时才重要。

之后重启所有正在运行的 Flatpak——Electron 和 Chromium 在启动时只探测一次，并缓存结果。

## 验证是否生效

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification version
```

`u 2` 表示 glassosd 正在提供服务，且没有任何内容被剥离。`u 1` 表示要么正在使用另一个后端，要么 glassosd 输掉了上面的启动竞态。

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification SupportedOptions
```

该命令列出 glassosd 向应用通告的内容。为空表示正在应答的是版本 1 的后端。

直接通过 portal 发送一条通知：

```bash
gdbus call --session --dest org.freedesktop.portal.Desktop \
    --object-path /org/freedesktop/portal/desktop \
    --method org.freedesktop.portal.Notification.AddNotification \
    "test" "{'title': <'Portal'>, 'body': <'arrived'>}"
```

要对某个具体应用做端到端诊断——哪个守护进程拥有该名称、哪个 portal 后端处于活动状态、应用的沙盒是否阻止了总线访问，以及在你触发通知时是否真的有通知到达：

```bash
tools/verify-routing.sh me.proton.Mail
```

## 停止 glassosd

运行 `glassosd-setup --undo`。仅禁用服务会留下仍指向 glassosd 的 `portals.conf`，而 portal 会启动其中指定的任何程序，所以 glassosd 会不断被重新拉起。

接下来会发生什么取决于当前由谁显示通知。如果是 glassosd，它会照常工作。如果你已经换回另一个守护进程——Plasma 自带的、dunst、swaync——glassosd 会以版本 1 将 Flatpak 通知转发给那个守护进程，并通过它发送一条通知，解释自己为什么被启动。早期版本在这种情况下会拒绝 portal 并让它一直等待：每次启动都会卡住 25 秒，而在 systemd 的 45 秒限制内发生两次时则会彻底失败。

## 如果你安装了两次 glassosd

有两个文件向 portal 注册 glassosd，且两者都会在 XDG 数据搜索路径中被找到：

```
xdg-desktop-portal/portals/glassosd.portal
dbus-1/services/org.freedesktop.impl.portal.desktop.glassosd.service
```

从源码安装之后又从软件包安装——或者手动把 `.portal` 复制到 `~/.local/share`，之后又安装了软件包——每种文件就会各有两个副本。优先级更高的一份会静默胜出：依次为 `$XDG_DATA_HOME`、`/usr/local/share`、`/usr/share`。

只要两者一致，就不会出问题。一旦其中一份较旧并声明了不同的接口集合，它们就会不一致，症状就是更新日志里能看到的功能不起作用，而所有日志里都没有任何说明。

`glassosd-setup` 在发现任意一种文件存在多个副本时会发出警告，并说明正在使用哪一个、哪一个被遮蔽。当没有可依据的状态文件时，`glassosd-setup --undo` 会提议删除你主目录下的副本。如需自行查看：

```bash
for d in "${XDG_DATA_HOME:-$HOME/.local/share}" /usr/local/share /usr/share; do
  ls "$d"/xdg-desktop-portal/portals/glassosd.portal \
     "$d"/dbus-1/services/org.freedesktop.impl.portal.desktop.glassosd.service 2>/dev/null
done
```

被遮蔽的服务文件里过时的 `Exec=` 行*不是*问题所在——D-Bus 优先使用 `SystemdService=`，因此激活会经过 `glassosd.service`，并启动该单元指定的那个二进制文件。

## portal 路径带来的好处

glassosd 在这条路径上收到的 app id 由 portal 根据沙盒推导得出，而不是由发送方自行声称，因此匹配 Flatpak 的 `desktop-entry` 规则不会被另一个自称相同名称的应用欺骗。这是唯一一条身份是事实而非声称的路由。

它还带来两件 freedesktop 规范无法表达的事情。发送方可以把通知标记为 `hide-content-on-lockscreen`——仍然显示，但文本会保留到你解锁之后才展示——或者 `hide-on-lockscreen`，完全不上屏并留在历史记录中。glassosd 两者都遵守，而 `glassosdctl lockscreen hide-content` 会对未提出此类要求的发送方的所有通知应用同样的处理。这需要由某个程序拥有 `org.freedesktop.ScreenSaver`，KWin 和 GNOME 都具备；只有 swaylock 的裸 wlroots 会话无法被观测，会被视为已解锁。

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
