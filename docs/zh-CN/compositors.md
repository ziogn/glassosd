<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 各合成器的设置

[English](../compositors.md) | **简体中文**

译自 docs/compositors.md

glassosd 需要 `wlr-layer-shell-unstable-v1`。Plasma 集成在运行时检测，构建时从不要求；凡是某项功能没有可移植的等价物，都提供 CLI 入口。参见 [README](../../README.zh-CN.md#合成器支持) 中的表格。

### Hyprland

模糊由合成器应用，并按 layer namespace 匹配。glassosd 使用三个：`glassosd-osd`、`glassosd-notifications`、`glassosd-history`。

```
layerrule = blur on, ignore_alpha 0.2, match:namespace glassosd-osd
layerrule = blur on, ignore_alpha 0.2, match:namespace glassosd-notifications
layerrule = blur on, ignore_alpha 0.2, match:namespace glassosd-history

exec-once = glassosd

bind = SUPER, N, exec, glassosdctl history
bind = SUPER SHIFT, N, exec, glassosdctl dnd toggle

bindl = , XF86AudioRaiseVolume, exec, glassosdctl osd volume raise
bindl = , XF86AudioLowerVolume, exec, glassosdctl osd volume lower
bindl = , XF86AudioMute,        exec, glassosdctl osd volume mute
bindl = , XF86AudioMicMute,     exec, glassosdctl osd mic mute
bindl = , XF86MonBrightnessUp,   exec, glassosdctl osd brightness raise
bindl = , XF86MonBrightnessDown, exec, glassosdctl osd brightness lower
```

### sway

```
exec glassosd

bindsym $mod+n exec glassosdctl history
bindsym $mod+Shift+n exec glassosdctl dnd toggle

bindsym --locked XF86AudioRaiseVolume exec glassosdctl osd volume raise
bindsym --locked XF86AudioLowerVolume exec glassosdctl osd volume lower
bindsym --locked XF86AudioMute        exec glassosdctl osd volume mute
bindsym --locked XF86MonBrightnessUp   exec glassosdctl osd brightness raise
bindsym --locked XF86MonBrightnessDown exec glassosdctl osd brightness lower
```

sway 没有合成器端的模糊，而在照片壁纸上不加模糊的半透明确实很难看清。要么调高 `solidity`，要么使用某个不透明主题：

```bash
glassosdctl theme-file nord
```
