<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# notiHub

**English** | [简体中文](README.zh-CN.md)

notiHub is a single Wayland daemon that provides notification popups, an on-screen display (OSD), lock-key indicators, and a notification centre with control-centre widgets. It is written in Rust and implements `org.freedesktop.Notifications` with the KDE extensions, the xdg-desktop-portal notification backend, and its own control interface.

- Binaries: `notihub` (daemon), `notihubctl` (CLI), `notihub-setup` (first-run helper)
- Service: `notihub.service` (systemd user unit)
- Packages: `notihub` and `notihub-notify-config`
- Configuration: `~/.config/notihubrc`, system defaults in `/etc/xdg/notihubrc`, themes in `/usr/share/notihub/themes`
- D-Bus: `org.notihub.Daemon` / `org.notihub.Control`, plus the standard `org.freedesktop.Notifications` and the portal backend `org.freedesktop.impl.portal.desktop.notihub`

Releases and source: <https://github.com/ziogn/notiHub>

## Requirements

- A Wayland session with a compositor that implements `wlr-layer-shell` (for example Plasma, Hyprland, sway, river, Wayfire, or labwc). GNOME and X11 are not supported.
- One process must own `org.freedesktop.Notifications`; stop any other notification daemon before starting notiHub.
- Optional helpers enable parts of the interface when present: `wpctl` (PipeWire) or `pactl` for volume, `brightnessctl` for backlight, `nmcli` for Wi-Fi, `rfkill` for Bluetooth, `power-profiles-daemon` for power saving, `playerctl` for MPRIS, `canberra-gtk-play`/`paplay`/`pw-play` for sounds, and `systemctl --user` for the Restart button.
- Blur is optional. Without compositor blur, glass surfaces become more opaque; raise `Solidity` if needed.

## Features

### Notifications

- Native `org.freedesktop.Notifications` server with KDE extensions: action buttons and icons, inline replies, activation tokens, progress values, images, stack tags, `replaces_id`, sound names, categories, desktop entries, and lock-screen hints.
- Queue and display limits, replacement and merging, burst coalescing, per-app grouping, hover pause, idle detection, snooze, and dismiss gestures.
- Persistent notification history with per-app groups, auto-collapse, drill-down, search, unread state, and Clear.
- Do Not Disturb, screen-sharing inhibition, Quiet While Busy, and lock-screen privacy (`show`, `hide-content`, `hide`).
- Notification sounds selected by category and urgency, with a single final volume sound for rapid changes.
- Scheduled snoozes that survive restarts and do not require the sender to resend.

### Notification and control centre

- The centre opens at the left or right edge, shows history grouped by application, and supports search and per-app drill-down.
- Optional widgets: title bar, MPRIS player controls, Do Not Disturb, search, notifications list, volume, backlight, and a button grid configured with `[Button]` sections.
- Tray badge for unread notifications received while the centre was closed (requires a StatusNotifierItem host).
- Opens with keyboard focus, closes on Escape or focus loss; popups and the OSD never steal focus.

### OSD and lock keys

- Volume, microphone, brightness, keyboard backlight, keyboard layout, and other indicators driven by Plasma's OSD service; on other compositors bind the media keys to `notihubctl osd`.
- Caps Lock, Num Lock, and Fn indicators read the kernel LED and `fn_lock` sysfs attributes on any compositor.
- Indicators hide after about 1.8 seconds, refresh on updates, and never take keyboard focus.

### Configure view, themes, and fonts

- Built-in Configure view with seven categories: Basic display, Panel configuration, Popups & timeouts, Grouping & idle, Privacy & integration, Theme, and Application management; includes Test, Restart, Back, a save notice, and an error bar.
- Per-application settings are stored as `[Rule app-<id>]` entries and take effect immediately.
- JSON themes with a search path, hot reload, and ten bundled themes: `soft-neumorphic`, `glass-light`, `luxury-dark`, `matte-night`, `frosted`, `glass-dark`, `liquid-glass`, `material-dark`, `nord`, and `rose`.
- Accent color, dark/light palette, scale, notification width, and interface fonts with separate title/body families, sizes, weights, and spacing.

### Languages

- English and Simplified Chinese. `Language` accepts `system`, `en`, or `zh_CN`, follows the locale when set to `system`, and falls back to English. Changes apply immediately; application-supplied titles and bodies are never translated.
- `notihubctl` help and error messages are bilingual and follow the configured language.

## Install

Release packages are published on the [GitHub Releases page](https://github.com/ziogn/notiHub/releases). Download the packages for version 1.0.0 together with `SHA256SUMS`.

1.0.0 supports Debian 12 and Ubuntu 24.04 (amd64) and Fedora 42+, including Rawhide (x86_64). It is distributed as direct packages only; there is no apt or dnf repository.

Verify the downloads in the directory that contains them:

```sh
sha256sum -c SHA256SUMS
```

`notihub-notify-config` is optional. It installs only `/etc/xdg/notihubrc`, the system-wide default configuration; without it, notiHub uses its built-in defaults.

### Debian 12 and Ubuntu 24.04 (amd64)

```sh
sudo apt install ./notihub_<version>_amd64.deb ./notihub-notify-config_<version>_all.deb
```

### Fedora 42+ and Rawhide (x86_64)

```sh
sudo dnf install ./notihub-<version>-<release>.x86_64.rpm ./notihub-notify-config-<version>-<release>.noarch.rpm
```

Replace `<version>` and `<release>` with the values in the downloaded file names.

## Build from source

Building requires Rust 1.88 or newer, Cargo, and the tracked `Cargo.lock`:

```sh
git clone https://github.com/ziogn/notiHub.git
cd notiHub
cargo build --release --locked -p notihub-daemon -p notihub-cli
```

The binaries are `target/release/notihub`, `target/release/notihubctl`, and `target/release/notihub-setup`. Run the test suite with:

```sh
cargo test --locked --workspace
```

`packaging/build-deb.sh` builds the two Debian packages into `dist/`; RPM packaging is described by `packaging/notihub.spec` and built by CI. See [CI notes](docs/notihub/ci.md) for the Debian and Fedora build environments and smoke tests.

## Quick start

```sh
notihub-setup
systemctl --user enable --now notihub.service
notihubctl status
notify-send "notiHub" "Notifications are working"
```

- `notihub-setup` walks through first-run choices, including portal routing and offering to disable a competing notification daemon or Plasma's built-in OSD. `--yes` applies the proposed changes non-interactively and `--undo` reverses only the changes it made. It never writes to `/etc` and never stops an older daemon.
- notiHub can be started by D-Bus when the first notification arrives, but enable the user service at login if you want the OSD, tray badge, and lock-key indicators ready before that.
- Open the centre with `notihubctl history show`, close every popup with `notihubctl dismiss`, and run the demo sequence with `notihubctl test`.

## Command line

`notihubctl` talks to the daemon and reads or writes `~/.config/notihubrc`. Most commands print their current value when called without an argument:

```sh
notihubctl status                # daemon state and current settings
notihubctl dnd on                # toggle Do Not Disturb
notihubctl history show          # open the notification centre
notihubctl dismiss               # close all popups
notihubctl position bottom-right # move popups
notihubctl theme-file nord       # switch theme
notihubctl width 420             # set popup width
notihubctl set Limit 5           # write a Notifications setting
notihubctl rule-set quiet-mail appname=Thunderbird skip_display=true
notihubctl focus-set work allow=Slack,Thunderbird
notihubctl focus work            # switch focus mode; 'off' disables it
notihubctl osd volume 40         # post an OSD (non-Plasma fallback)
notihubctl test                  # run the demo notifications
```

Changes apply live except settings that are read at startup: `Modules`, `Blur`, `JobProgress`, `AppProgress`, and `Portal`. After changing those, run `notihubctl restart` or restart the service.

`notihubctl get <key>` and `notihubctl set <key> <value>` access only `[Notifications]` settings; use the dedicated commands or edit the file for other groups. Run `man notihubctl` for the full command list, including `export`/`import`, `rules`, `focus`, `snooze`, `lockscreen`, `output`, `widgets`, and `sounds`.

## Configuration

| Path | Purpose |
| --- | --- |
| `~/.config/notihubrc` | User configuration (INI/KConfig style). Created and updated by `notihubctl` and the Configure view. |
| `/etc/xdg/notihubrc` | System-wide defaults from `notihub-notify-config`. User keys take precedence; notiHub never writes to `/etc`. |
| `~/.config/notihub/fonts.json` | Interface font families, sizes, weights, and line spacing for panel and popup text. |
| `~/.config/notihub/themes/`, `~/.local/share/notihub/themes/`, `/usr/share/notihub/themes/` | Theme search path, in that order. |
| `~/.local/share/notihub/history.json`, `~/.local/share/notihub/snoozed.json` | Persistent notification history and snoozed notifications. |
| `~/.config/notihub-setup/backup/` | Backups of portal files made by `notihub-setup` before changes; `--undo` restores them. |
| `$XDG_CONFIG_HOME/notihub-backup-*.tar.gz` | Automatic backups made by `notihubctl import` before overwriting existing configuration. |
| `$XDG_CONFIG_HOME/notihub-setup.state` | Changes recorded by `notihub-setup` for `--undo` (defaults to `~/.config/notihub-setup.state`). |

`notihubrc` is divided into `[Notifications]`, `[Appearance]`, `[Modules]`, `[Sounds]`, `[Rule <name>]`, `[Focus <name>]`, and `[Button <name>]`. `man notihubrc` documents every key. `Modules` also accepts `notifications`, `centre`, `osd`, and `lockkeys`.

### Configure view categories

| Category | What it changes |
| --- | --- |
| Basic display | Language (immediate), Enabled, Limit, HistoryLength, NewestFirst, IndicateHidden. |
| Panel configuration | NotifyWidth (240–900; Reset restores 380). Dragging the centre edge previews the width and saves on release. |
| Popups & timeouts | NotifyPosition, NotifyMarginX/Y, Timeout, TimeoutLow, TimeoutCritical, HoverPause, SnoozeMinutes. |
| Grouping & idle | CoalesceThreshold, CoalesceWindowMs, AutoCollapseOver, IdleThresholdMs, QuietWhileBusy. |
| Privacy & integration | JobProgress, AppProgress, LockscreenPrivacy, Portal. JobProgress, AppProgress, and Portal are marked for restart. |
| Theme | Dark/light palette, ThemeFile, AccentColor, component colors for the selected custom theme, and interface font/typography choices. |
| Application management | Application and system-service list; seven per-app settings stored in `[Rule app-<id>]`. Ignored disables and locks Enabled; the mapping is described in the [user guide](docs/notihub/USER-GUIDE.md#application-management). |

Changes are written immediately, one key at a time, to `~/.config/notihubrc`; invalid or unwritable values are rejected and reported without losing the previous value. Do Not Disturb is not part of this view; use the control-centre toggle or `notihubctl dnd`.

Themes are JSON files. Resolution is `~/.config/notihub/themes`, then `~/.local/share/notihub/themes`, then `/usr/share/notihub/themes`; an invalid file reports its byte offset and falls back to the next candidate. `notihubctl themes` lists available themes and paths, and `notihubctl edit-theme` copies the current theme to `~/.config/notihub/themes/` and opens it. Theme `font.*` keys and `[Appearance] FontSize` are ignored; interface fonts are configured in Configure → Theme and stored in `fonts.json`.

## Migrating from glassosd

notiHub 1.0.0 is a full Rust rewrite of glassosd 0.3.5 and replaces every user-visible name. Old binaries, commands, package names, and D-Bus names are not kept as aliases. The [migration guide](docs/notihub/MIGRATION.md) documents every edge case; the essentials follow.

| Previous name (glassosd) | notiHub 1.0.0 |
| --- | --- |
| `glassosd`, `glassosdctl`, `glassosd-setup` | `notihub`, `notihubctl`, `notihub-setup` |
| Packages `glassosd`, `glassosd-notify-config` | `notihub`, `notihub-notify-config` |
| `~/.config/glassosdrc`, `/etc/xdg/glassosdrc` | `~/.config/notihubrc`, `/etc/xdg/notihubrc` |
| `glassosd.service` | `notihub.service` |
| `org.glassosd.Daemon`, `org.glassosd.Control` | `org.notihub.Daemon`, `org.notihub.Control` |
| `org.freedesktop.impl.portal.desktop.glassosd`, `glassosd.portal` | `org.freedesktop.impl.portal.desktop.notihub`, `notihub.portal` |
| Environment variable `GLASSOSD_APP` | `NOTIHUB_APP` |

Back up the old user files before starting:

```sh
cp -a ~/.config/glassosdrc ~/glassosdrc.bak
cp -a ~/.config/glassosd ~/glassosd-config.bak
cp -a ~/.local/share/glassosd ~/glassosd-data.bak
```

1. Install the notiHub packages. They conflict with and replace the old packages, but they do not stop the old service or change its systemd enablement. Stop and disable the old user service manually (`glassosd.service`), then enable and start `notihub.service`. If the old unit was already removed, end any remaining old process or log out.
2. On first start, notiHub copies existing data once, byte for byte, and leaves the old files in place: `glassosdrc` to `notihubrc`, `fonts.json`, both theme directories, `history.json`, and `snoozed.json`. New files are never overwritten; a failed item is only logged.
3. Merge system defaults by hand: `diff -u /etc/xdg/glassosdrc /etc/xdg/notihubrc`, then put only your changed keys in `~/.config/notihubrc` or the system default. The migration never writes `/etc`. If an old `/etc/xdg/glassosdrc` or old portal backend entry is detected, a one-time read-only notice appears in the notification centre and Configure view.
4. Update portal routing. Run `notihub-setup` to add `[preferred]` with `org.freedesktop.impl.portal.Notification=notihub` to the user's `~/.config/xdg-desktop-portal/portals.conf`; it backs up the original under `~/.config/notihub-setup/backup/` and `--undo` restores it. Other portal interfaces are left alone. Alternatively edit the file manually, restart `xdg-desktop-portal.service` or log out, and remove `glassosd.portal` from the user portal directory.
5. Update scripts and rules. Old commands do not exist, so replace `glassosdctl` with `notihubctl` (arguments keep their meaning). Rule commands receive `NOTIHUB_APP`, `SUMMARY`, `BODY`, `CATEGORY`, `URGENCY`, `ID`, and `DESKTOP_ENTRY`; `GLASSOSD_APP` is the only renamed environment variable, and notiHub does not inject old variables. Rule commands do not run through a shell; never interpolate `%s` into `sh -c`.
6. Review the [Known differences](#known-differences) below and run `notihubctl status`.

## Roll back

1. Stop and disable the new service, and end any leftover daemon if needed: `systemctl --user disable --now notihub.service` (or `pkill -x notihub`), or log out.
2. If portal routing was changed, run `notihub-setup --undo`, or restore `~/.config/xdg-desktop-portal/portals.conf` from the backup in `~/.config/notihub-setup/backup/`.
3. Remove the new packages: `sudo apt remove notihub notihub-notify-config` or `sudo dnf remove notihub notihub-notify-config`.
4. Reinstall the old glassosd 0.3.5 packages or binaries and enable the old user service again; reinstall its unit if removing the packages removed it.
5. The old configuration and history were never deleted: the migration only copies. They can be used directly. If the old version needs data that was changed only in notiHub, restore the backups made in the [migration section](#migrating-from-glassosd).

## Known differences

- All binaries, man pages, packages, service units, D-Bus names, and portal names changed; old commands are gone. Scripts need the replacements above; argument semantics are unchanged.
- `notihubctl` help and error messages are bilingual and follow the configured `Language`.
- `Language` takes effect immediately. (The old Qt version could require a restart on KF6 versions before 6.8.)
- Configuration keys and semantics, theme JSON fields, and the history/snooze JSON structures are unchanged. Input that cannot be parsed follows the documented fallback rules or is reported and preserved rather than silently rewritten.
- Do Not Disturb is not edited by the Configure view and is not affected by changing the language.
- The old system configuration and old portal backend are never migrated or rewritten automatically; only a one-time notice is shown.
- Package names, versions, `--version` output, and release tags are 1.0.0.
- Only Layer Shell Wayland is supported; GNOME and X11 remain unsupported. Full keyboard navigation and screen-reader accessibility are not part of 1.0.0.

## Documentation

- [User guide](docs/notihub/USER-GUIDE.md) — notifications, OSD, centre widgets, configuration, rules, service management, troubleshooting
- [Per-compositor setup](docs/compositors.md), [sandboxed apps and the portal](docs/portal-routing.md), [troubleshooting](docs/troubleshooting.md)
- [Migration guide](docs/notihub/MIGRATION.md) — full naming map, data migration, portal and environment-variable details, rollback
- Man pages: [notihub(1)](man/notihub.1), [notihubctl(1)](man/notihubctl.1), [notihubrc(5)](man/notihubrc.5)
- [CLI implementation notes (Chinese)](docs/notihub/cli.md), [CI notes](docs/notihub/ci.md), [golden samples](docs/notihub/golden-samples.md), [performance baseline](docs/notihub/performance-baseline.md), [Rust selection notes](docs/notihub/rust-selection.md), [stage 0 environment](docs/notihub/stage0-environment.md)
- [Product requirements](docs/prd/PRD-notiHub重写与打包.md)

## License

The code, themes and documentation are licensed under GPL-2.0-or-later; see [LICENSE](LICENSE) and [LICENSES/GPL-2.0-or-later.txt](LICENSES/GPL-2.0-or-later.txt). The icon set in `crates/notihub-ui/icons/` is provided under CC0-1.0; see [LICENSES/CC0-1.0.txt](LICENSES/CC0-1.0.txt). The vendored `iced_exdevtools` crate under `vendor/iced_exdevtools/` is MIT-licensed; see [LICENSES/MIT.txt](LICENSES/MIT.txt).
