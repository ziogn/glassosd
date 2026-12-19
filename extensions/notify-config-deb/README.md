<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# glassosd-notify-config (Debian package)

A standalone Debian packaging directory that builds one .deb:
`glassosd-notify-config`. It installs a system-wide glassosdrc with a
complete `[Notifications]` group at the documented defaults, so the
notification keys are visible in one file instead of being implicit.

## Build

```bash
cd extensions/notify-config-deb
dpkg-buildpackage -us -uc -b
```

The package is written one directory up:
`extensions/glassosd-notify-config_0.1.0_all.deb`.

## Install

```bash
sudo apt install ../glassosd-notify-config_0.1.0_all.deb
```

Installed files:

- `/etc/xdg/glassosdrc` — the `[Notifications]` preset (a conffile).

A user's `~/.config/glassosdrc` overrides the system-wide file, so a
package install never rewrites personal settings.

## Contents

Every key comes from `man/glassosdrc.5` (THE NOTIFICATIONS GROUP,
lines 19-139) and is set to the default stated there:

| key | value | man line |
|---|---|---|
| Enabled | true | 22 |
| Limit | 4 | 25 |
| HistoryLength | 200 | 28 |
| Timeout | 6000 | 33 |
| TimeoutLow | 4000 | 33 |
| TimeoutCritical | 0 | 33 |
| HoverPause | true | 37 |
| IndicateHidden | true | 45 |
| CoalesceThreshold | 3 | 49 |
| CoalesceWindowMs | 20000 | 49 |
| AutoCollapseOver | 3 | 52 |
| IdleThresholdMs | 120000 | 55 |
| NewestFirst | false | 58 |
| SnoozeMinutes | 10 | 63 |
| QuietWhileBusy | false | 67 |
| JobProgress | true | 74 |
| AppProgress | true | 85 |
| LockscreenPrivacy | show | 93 |
| Portal | true | 118 |

`DoNotDisturb` is deliberately left out: the manual documents the key
but no default value. Set it with `glassosdctl` or in
`~/.config/glassosdrc`.

## Uninstall

```bash
sudo apt remove glassosd-notify-config
```
