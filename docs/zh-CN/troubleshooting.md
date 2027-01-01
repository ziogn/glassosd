<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->
# 故障排查

[English](../troubleshooting.md) | **简体中文**

译自 docs/troubleshooting.md

**什么都没有出现。**

```bash
systemctl --user status notihub
journalctl --user -u notihub -n 50
```

检查是否有其他程序占用了总线名称：

```bash
notihubctl status     # "notifications: owned by …"
```

**某些应用的通知始终收不到**，日志里也没有任何记录。几乎总是 portal 后端的问题。参见[沙盒应用与 portal 问题](portal-routing.md)。

**出现两套通知。** 另一个守护进程仍在运行，或者 Plasma 自己的 OSD 还开着。停止另一个通知守护进程；运行 `notihub-setup` 会提议禁用竞争守护进程与 Plasma OSD，也可以手动处理并重启 `notihub.service`。

**Surface 透明且难以看清。** 你的合成器没有做模糊。调高 `notihubctl solidity 0.8`，或使用不透明主题，例如 `notihubctl theme-file nord`。

**主题文件不起作用。** 保存时观察日志——JSON 错误会连同其字节偏移一起报告：

```bash
journalctl --user -u notihub -f
```

**弹窗在我阅读时消失。**

```bash
notihubctl set HoverPause true
```

**Caps Lock OSD 不出现。** 锁键指示轮询 `/sys/class/leds/*::capslock` 与 `*::numlock`（Fn Lock 读取 `/sys/bus/platform/devices/*/fn_lock`）。请检查 `LockKeys` 模块是否开启（`notihubctl module lockkeys on`，然后 `notihubctl restart`），以及这些 sysfs 条目是否存在。如果键盘没有暴露这些条目，请在合成器配置中绑定 `notihubctl osd text <icon> <text>` 作为自己的指示。参见[各合成器的设置](compositors.md)。

**在 KDE 之外，全局快捷键不起作用。** 符合预期——KGlobalAccel 动作只在存在 `org.kde.kglobalaccel` 时注册。请在你的合成器配置中绑定 `notihubctl`。参见[各合成器的设置](compositors.md)。

更多日常问题的处理见[用户指南](../notihub/USER-GUIDE.zh-CN.md#故障排查)。
