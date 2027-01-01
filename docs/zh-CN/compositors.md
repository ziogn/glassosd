<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 各合成器的设置

[English](../compositors.md) | **简体中文**

译自 docs/compositors.md

notiHub 需要 `wlr-layer-shell-unstable-v1`。Plasma 集成在运行时检测，构建时从不要求；凡是某项功能没有可移植的等价物，都提供 CLI 入口。功能本身见[用户指南](../notihub/USER-GUIDE.zh-CN.md)，依赖会话服务的部分见[限制](../notihub/USER-GUIDE.zh-CN.md#限制)。

### Hyprland

模糊由合成器应用，并按 layer namespace 匹配。notiHub 使用三个：`notihub-popup`、`notihub-centre` 与 `notihub-osd`。

```
layerrule = blur on, ignore_alpha 0.2, match:namespace notihub-popup
layerrule = blur on, ignore_alpha 0.2, match:namespace notihub-centre
layerrule = blur on, ignore_alpha 0.2, match:namespace notihub-osd

exec-once = notihub

bind = SUPER, N, exec, notihubctl history
bind = SUPER SHIFT, N, exec, notihubctl dnd toggle

bindl = , XF86AudioRaiseVolume, exec, notihubctl osd volume raise
bindl = , XF86AudioLowerVolume, exec, notihubctl osd volume lower
bindl = , XF86AudioMute,        exec, notihubctl osd volume mute
bindl = , XF86AudioMicMute,     exec, notihubctl osd mic mute
bindl = , XF86MonBrightnessUp,   exec, notihubctl osd brightness raise
bindl = , XF86MonBrightnessDown, exec, notihubctl osd brightness lower
```

如果希望由用户服务托管进程，可以启用 `notihub.service` 而不使用 `exec-once`；打包的 D-Bus 服务文件也可以按需启动守护进程。

### sway

```
exec notihub

bindsym $mod+n exec notihubctl history
bindsym $mod+Shift+n exec notihubctl dnd toggle

bindsym --locked XF86AudioRaiseVolume exec notihubctl osd volume raise
bindsym --locked XF86AudioLowerVolume exec notihubctl osd volume lower
bindsym --locked XF86AudioMute        exec notihubctl osd volume mute
bindsym --locked XF86MonBrightnessUp   exec notihubctl osd brightness raise
bindsym --locked XF86MonBrightnessDown exec notihubctl osd brightness lower
```

sway 没有合成器端的模糊，而在照片壁纸上不加模糊的半透明确实很难看清。要么调高 `solidity`，要么使用某个不透明主题：

```bash
notihubctl solidity 0.8
notihubctl theme-file nord
```

在没有 `org.kde.osdService` 的合成器上，请按上面的方式用 `notihubctl osd` 自行绑定音量、麦克风与亮度。Caps Lock、Num Lock 与 Fn Lock 指示从内核 LED/平台文件读取，无需合成器集成；如果键盘没有暴露这些条目，可在按键绑定中调用 `notihubctl osd text`。
