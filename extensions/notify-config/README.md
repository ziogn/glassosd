<!--
SPDX-FileCopyrightText: 2026 glassosd contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# glassosd-notify-config (Debian package)

**English** | [简体中文](README.zh-CN.md)

A standalone Debian packaging directory that builds one .deb:
`glassosd-notify-config`. It installs a system-wide glassosdrc with a
`[Notifications]` preset of the documented defaults, so the notification keys
are visible in one file instead of being implicit.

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
except `JobProgress`, `AppProgress` and `Portal`, which are read at startup,
and `Language`, which is read at startup on KF6 older than 6.8 and applied
live on KF6 6.8 or newer.

The left sidebar switches between six categories: **Basic display**,
**Popups & timeouts**, **Grouping & idle**, **Privacy & integration**,
**Theme** and **Application management**. **Popups & timeouts** includes the
popup position (`top-left`, `top-centre`, `top-right`, `bottom-left`,
`bottom-centre` or `bottom-right`) and the horizontal and vertical margins
(0 to 2000 pixels). The right panel edits one key at a time; other groups and
keys in `~/.config/glassosdrc` are preserved, and missing keys show the
defaults documented in `man/glassosdrc.5`.

The **Theme** category manages the three `[Appearance]` keys that pick the
theme: **Colour scheme** (`Theme`, dark/light), **Theme file** (`ThemeFile`,
built-in defaults or a JSON file found in the theme search path) and **Accent
colour** (`AccentColor`, a preset, a `#rgb`/`#rrggbb` value, or **Follow
theme** to clear the override). Selecting a theme or colour applies
immediately without restarting glassosd; saving a theme file on disk is picked
up by the running daemon as well. When a custom theme file is selected, the
Component styles section of the **Theme** category can edit
`card.background`, `panel.background`, `osd.background`, `accent`,
`text.primary`, `radius.card`, `font.family` and `font.size` in that JSON
file, then reloads the theme immediately. The built-in default has no file to
edit and the editor is disabled; no other theme file is changed. Custom theme
files can still be edited with `glassosdctl edit-theme` in a terminal.

**Application management** edits each application's rule group: popups
(`Enabled`), ignore (`Ignored`), always collapsed (`AlwaysCollapsed`),
timeouts (`Timeout`, `TimeoutLow`, `TimeoutCritical`) and snooze
(`SnoozeMinutes`).

## Contents

Every key in the installed preset comes from `man/glassosdrc.5` (THE
NOTIFICATIONS GROUP, lines 19-150) and is set to the default stated there:

| key | value | man line |
|---|---|---|
| Enabled | true | 22 |
| Limit | 4 | 36 |
| HistoryLength | 200 | 39 |
| Timeout | 6000 | 44 |
| TimeoutLow | 4000 | 44 |
| TimeoutCritical | 0 | 44 |
| HoverPause | true | 48 |
| IndicateHidden | true | 56 |
| CoalesceThreshold | 3 | 60 |
| CoalesceWindowMs | 20000 | 60 |
| AutoCollapseOver | 3 | 63 |
| IdleThresholdMs | 120000 | 66 |
| NewestFirst | false | 69 |
| SnoozeMinutes | 10 | 74 |
| QuietWhileBusy | false | 78 |
| JobProgress | true | 85 |
| AppProgress | true | 96 |
| LockscreenPrivacy | show | 104 |
| Portal | true | 129 |

`Language` is not set by the preset; the daemon's built-in default is
`system`. `DoNotDisturb` is also absent: the manual documents the key but no
default value. Set either with `glassosdctl` or in `~/.config/glassosdrc`.

## Uninstall

```bash
sudo apt remove glassosd-notify-config
```
