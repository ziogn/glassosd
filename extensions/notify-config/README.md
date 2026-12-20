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
cd extensions/notify-config
dpkg-buildpackage -us -uc -b
```

The package is written one directory up:
`extensions/glassosd-notify-config_0.1.0_all.deb`.

## Install

```bash
sudo apt install ../glassosd-notify-config_0.1.0_all.deb
```

Or let the script build the package when it is missing and install it:

```bash
sudo ./install.sh
```

Run it from this directory; it also works when invoked by path from
elsewhere. It requires root, reads the version from `debian/changelog`,
runs `dpkg-buildpackage -us -uc -b` only when the matching
`../glassosd-notify-config_<version>_all.deb` is absent, and installs the
package with `apt-get install -y --no-install-recommends`. It does not
download other packages.

Installed files:

- `/etc/xdg/glassosdrc` — the `[Notifications]` preset (a conffile).

A user's `~/.config/glassosdrc` overrides the system-wide file, so a
package install never rewrites personal settings.

## Configuration UI

The configuration interface is built into glassosd as a native QML view;
this package only provides the `/etc/xdg/glassosdrc` preset. Open the
notification centre and click **Configure**, immediately left of **Clear**,
to edit the 20 `[Notifications]` keys of `~/.config/glassosdrc` directly,
plus `NotifyPosition`, `NotifyMarginX` and `NotifyMarginY` in `[Appearance]`.
Changes are saved as soon as a control changes and take effect in glassosd,
except `JobProgress`, `AppProgress` and `Portal`, which are read at startup.

The left sidebar switches between five categories: 基础显示, 弹窗与超时,
分组与空闲, 隐私与集成 and 主题. 弹窗与超时 includes the popup position
(`top-left`, `top-centre`, `top-right`, `bottom-left`, `bottom-centre` or
`bottom-right`) and the horizontal and vertical margins (0 to 2000 pixels).
The right panel edits one key at a time; other groups and keys in
`~/.config/glassosdrc` are preserved, and missing keys show the defaults
documented in `man/glassosdrc.5`.

The 主题 category manages the three `[Appearance]` keys that pick the theme:
配色模式 (`Theme`, dark/light), 主题文件 (`ThemeFile`, built-in defaults or a
JSON file found in the theme search path) and 强调色 (`AccentColor`, a preset,
a `#rgb`/`#rrggbb` value, or 「跟随主题」 to clear the override). Selecting a
theme or colour applies immediately without restarting glassosd; saving a
theme file on disk is picked up by the running daemon as well. When a custom
theme file is selected, the Component styles section of the 主题 category can
edit `card.background`, `panel.background`, `osd.background`, `accent`,
`text.primary`, `radius.card`, `font.family` and `font.size` in that JSON
file, then reloads the theme immediately. The built-in default has no file to
edit and the editor is disabled; no other theme file is changed. Custom theme
files can still be edited with `glassosdctl edit-theme` in a terminal.

## Contents

Every key comes from `man/glassosdrc.5` (THE NOTIFICATIONS GROUP,
lines 19-139) and is set to the default stated there:

| key | value | man line |
|---|---|---|
| Enabled | true | 22 |
| Language | system | 24 |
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
