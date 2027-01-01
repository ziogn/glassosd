<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->
# Troubleshooting

[简体中文](zh-CN/troubleshooting.md)

**Nothing appears at all.**

```bash
systemctl --user status notihub
journalctl --user -u notihub -n 50
```

Check something else has not taken the bus name:

```bash
notihubctl status     # "notifications: owned by …"
```

**Some apps' notifications never arrive**, and nothing appears in the log.
Almost always the portal backend. See
[Sandboxed apps and the portal problem](portal-routing.md).

**Two sets of notifications.** Another daemon is still running, or Plasma's own
OSD is still on. Stop the other notification daemon; run `notihub-setup` to
have it offer to disable competing daemons and Plasma's OSD, or do it by hand
and restart `notihub.service`.

**Surfaces are transparent and unreadable.** Your compositor is not blurring.
Raise `notihubctl solidity 0.8`, or use an opaque theme such as
`notihubctl theme-file nord`.

**The theme file does nothing.** Watch the log while you save it — a JSON error
is reported with its byte offset:

```bash
journalctl --user -u notihub -f
```

**Popups vanish while I am reading them.**

```bash
notihubctl set HoverPause true
```

**Caps Lock OSD never appears.** The lock-key indicators poll
`/sys/class/leds/*::capslock` and `*::numlock` (Fn Lock from
`/sys/bus/platform/devices/*/fn_lock`). Check that the `LockKeys` module is on
(`notihubctl module lockkeys on`, then `notihubctl restart`) and that those
sysfs entries exist. If your keyboard does not expose them, bind
`notihubctl osd text <icon> <text>` in your compositor for your own indicator.
See [per-compositor setup](compositors.md).

**Global shortcuts do nothing off KDE.** Expected — the KGlobalAccel actions are
registered only where `org.kde.kglobalaccel` exists. Bind `notihubctl` in your
compositor config. See [per-compositor setup](compositors.md).

More everyday fixes are in the [user guide](notihub/USER-GUIDE.md#troubleshooting).
