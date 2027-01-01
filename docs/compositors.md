<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# Per-compositor setup

[简体中文](zh-CN/compositors.md)

notiHub needs `wlr-layer-shell-unstable-v1`. Plasma integration is detected
at runtime and never required at build time; where a feature has no portable
equivalent there is a CLI way in. See the [user guide](notihub/USER-GUIDE.md)
for the features themselves and the [limitations](notihub/USER-GUIDE.md#limitations)
for what depends on session services.

### Hyprland

Blur is applied by the compositor, matched on layer namespace. notiHub uses
three: `notihub-popup`, `notihub-centre` and `notihub-osd`.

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

If you prefer the user service to own the process, enable `notihub.service`
instead of using `exec-once`; the packaged D-Bus service files can also start
the daemon on demand.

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

sway has no compositor-side blur, and unblurred translucency over a photo
wallpaper is genuinely hard to read. Either raise `solidity` or use one of the
opaque themes:

```bash
notihubctl solidity 0.8
notihubctl theme-file nord
```

On compositors without `org.kde.osdService`, bind the volume, microphone and
brightness commands yourself with `notihubctl osd`, as shown above. Caps Lock,
Num Lock and Fn Lock indicators are read from the kernel LED/platform files and
need no compositor integration; if your keyboard does not expose them, use
`notihubctl osd text` from a key binding.
