<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->
# 故障排查

[English](../troubleshooting.md) | **简体中文**

译自 docs/troubleshooting.md

**什么都没有出现。**

```bash
systemctl --user status glassosd
journalctl --user -u glassosd -n 50
```

检查是否有其他程序占用了总线名称：

```bash
glassosdctl status     # "notifications: owned by …"
```

**某些应用的通知始终收不到**，日志里也没有任何记录。几乎总是 portal 后端的问题。参见[沙盒应用与 portal 问题](portal-routing.md)。

**出现两套通知。** 另一个守护进程仍在运行，或者 Plasma 自己的 OSD 还开着。参见[设置](../../README.zh-CN.md#初始设置)。

**Surface 透明且难以看清。** 你的合成器没有做模糊。调高 `glassosdctl solidity 0.8`，或使用不透明主题。

**主题文件不起作用。** 保存时观察日志——JSON 错误会连同其字节偏移一起报告：

```bash
journalctl --user -u glassosd -f
```

**弹窗在我阅读时消失。**

```bash
glassosdctl set HoverPause true
```

**在 KDE 之外，Caps Lock OSD 从不出现。** 符合预期。`org_kde_kwin_keystate` 仅 KWin 支持，没有可移植的等价物。

**在 KDE 之外，全局快捷键不起作用。** 符合预期——在你的合成器配置中绑定 `glassosdctl`。参见[各合成器的设置](compositors.md)。
