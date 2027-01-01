<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# notiHub user guide

**English** | [简体中文](USER-GUIDE.zh-CN.md)

notiHub is a Wayland notification daemon with an on-screen display (OSD), lock-key indicators, and a notification centre that can also hold control-centre widgets. It is started by its systemd user unit or by D-Bus activation. This guide covers daily use; [README](../../README.md) covers installation, building, and migrating from glassosd.

## Quick start

notiHub serves `org.freedesktop.Notifications` and must be the process that owns that bus name. The session must be Wayland with a compositor that implements `wlr-layer-shell` (for example Plasma, Hyprland, sway, river, Wayfire, or labwc); GNOME and X11 are not supported. Stop any other notification daemon before starting notiHub.

`notihub-setup` is optional. It offers first-run changes, including portal routing and, after asking, disabling a competing notification daemon or Plasma's built-in OSD. `--yes` accepts the proposed choices and `--undo` reverses only what setup changed; it never writes to `/etc`.

```sh
notihub-setup
systemctl --user enable --now notihub.service
notihubctl status
notify-send "notiHub" "Notifications are working"
```

With the user unit enabled, the OSD, tray badge, and lock-key indicators are ready at login. Without it, the first notification can start the daemon by D-Bus activation, but those parts do not run before that.

## Notifications

notiHub implements the standard notification interface and the KDE extensions: action buttons with icons, inline replies, activation tokens, progress values, images, stack tags, `replaces_id`, sound names, categories, desktop entries, and lock-screen hints. Unknown hints are ignored. It also serves the xdg-desktop-portal notification backend.

Notification content is untrusted input. Summary text is limited to 1024 characters, bodies to 64 KiB, and action buttons to eight. Only a safe whitelist of body markup is rendered; anything else is shown as plain text. Large images are scaled, and malformed images are dropped.

### Popup layout and controls

A popup's top row is set by `NotifyHeader`. By default it shows the icon, application name, time, snooze, settings, and close button in that order. It accepts any ordered subset of `icon`, `appname`, `time`, `snooze`, `settings`, and `close`; an empty value or `none` hides the row, and `default` restores all six. Removing `close` does not strand a popup: clicking the card, middle-clicking, or swiping still closes it. The summary is shown on up to two lines and the body on up to `BodyLines` lines (default 4, range 1–20); an empty summary or body does not leave an empty row. A sender's progress value is drawn on a 0–100 scale. Action buttons follow the sender's order; the default action is not repeated as a button and is invoked by clicking the card. An inline reply shows a text field and a Send button.

A snooze button appears only for a notification that has no stack tag and is not part of a coalesced card. A settings button opens the centre at that application and shows its per-app settings.

- Left-clicking the card invokes its default action if it has one, then closes the popup; without a default action it only closes the popup. The close button closes it, and middle-click always closes it.
- A horizontal swipe past 28% of the card width, or a sufficiently fast flick, closes the popup; otherwise it springs back. Swiping is disabled while an inline reply field has focus.
- Clicking an action button invokes that action and closes the popup. An empty inline reply is not sent.
- Popups never take keyboard focus. Actions use the sender's activation token where one is provided, and activation does not raise an unrelated window.

A popup expires after its timeout: the defaults are 6000 ms for normal, 4000 ms for low, and 0 ms for critical, where 0 means it stays until dismissed. A sender-supplied timeout takes precedence. `HoverPause` (default on) pauses expiry while the pointer is over the popup and resumes it when the pointer leaves. After `IdleThresholdMs` (default 120000 ms) without input, notifications are treated as not being watched and do not expire automatically; input resets that timer, and 0 disables the behaviour. `notihubctl dismiss` closes every popup on screen, including critical notifications and notifications with timeout 0, without clearing history.

### Queue, grouping, and history

`Limit` (default 4) is the number of popups on screen at once; 0 means no limit. Excess notifications wait in arrival order, and `IndicateHidden` (default on) shows a `+N more` row while items are held back. When a popup is closed by the user or expires, the next queued notification takes its place.

Notifications from one application that arrive within `CoalesceWindowMs` (default 20000 ms) and reach `CoalesceThreshold` (default 3) are shown as one counted card. The application is identified by its desktop entry when one is available. A threshold of 0 turns coalescing off, and notifications carrying a stack tag are not coalesced. Each arrival is still recorded in history; `Show N more` on the card opens the centre at that application.

A notification carrying `replaces_id` replaces the popup with that identifier, and two notifications from the same application with the same stack tag replace each other. A replacement with identical content keeps the remaining timeout; different content starts the timeout again. `replaces_id` takes precedence over a stack tag. The `repeat_window` rule action suppresses a byte-identical repeat for a number of seconds while still recording each copy.

History keeps notifications even when display was held back by Do Not Disturb, screen-share inhibition, Quiet While Busy, lock-screen privacy, `skip_display`, the queue limit, or coalescing. Rules can exclude a notification from history with `history_ignore`. `HistoryLength` (default 200, minimum 1) bounds the list, and the oldest entry is trimmed. Identical repeats are stored as one entry with a count. History and pending snoozes live in `~/.local/share/notihub/history.json` and `snoozed.json`; they survive restarts, and `SIGTERM` saves both before the daemon exits. A corrupt history file is moved aside to a backup rather than used.

### Snoozing, Do Not Disturb, and busy mode

- Clicking a popup's snooze button defers it by `SnoozeMinutes` (default 10), or by the value of a `snooze` rule that applies to the notification. The popup is removed immediately and the notification is recorded in history. When the time comes it goes through rules, coalescing, the queue, Do Not Disturb, and lock-screen privacy again; the sender does not need to resend it, and pending snoozes survive restarts. `notihubctl snooze [minutes]` sets the delay used by the snooze button, and `notihubctl snoozed` lists pending items with their due times. A `snooze=<minutes>` rule action does the same to a matching arrival: it is recorded and deferred immediately instead of being shown first.
- Do Not Disturb (`notihubctl dnd [on|off|toggle]`, the `dnd` widget, or `DoNotDisturb` in `[Notifications]`) persists across logins. While it is on, popups and sounds are suppressed, but notifications are still recorded in history unless `history_ignore` applies. Popups already on screen are not removed. It is separate from screen-share inhibition and Quiet While Busy, and turning one off does not clear another. The Configure view does not edit it.
- `QuietWhileBusy` (default off) holds notifications back while an application holds an `org.freedesktop.PowerManagement.Inhibit` lock, and they are still recorded. It is not fullscreen detection: it follows the PowerManagement inhibit signal, which PowerDevil may take a few seconds to update. It is independent of Do Not Disturb and inhibition. Use `notihubctl quiet-while-busy on` or `notihubctl quiet-while-busy off`.

### Screen sharing and lock screen

notiHub implements the notification inhibition API: `Inhibit`, `UnInhibit`, and the `Inhibited` property. Anything that asks Plasma for quiet, such as `xdg-desktop-portal-kde` while casting the screen, is honoured. Inhibited notifications stay off screen and are still recorded. There is no setting for this; an explicit request is always followed. An inhibition belongs to the bus name that requested it and is released automatically if that client disappears. Inhibition and Do Not Disturb are tracked separately.

`LockscreenPrivacy` accepts `show` (default), `hide-content`, and `hide`. `hide-content` keeps the card on screen but withholds its summary and body behind a neutral placeholder, then shows the real content after unlock without the sender resending anything. `hide` shows no new notifications while locked, removes popups that were on screen when the session locked, and shows withheld notifications after unlock; those are still subject to rules. History is kept in both modes. The portal hints `hide-on-lockscreen` and `hide-content-on-lockscreen` take priority over the global mode. Lock state is observed through `org.freedesktop.ScreenSaver`; a session where no service owns that name is treated as unlocked, with a single notice in the journal at startup. Change the mode with `notihubctl lockscreen show|hide-content|hide`; it applies without a restart.

### Progress

`JobProgress` (default on, read at startup) shows KIO operations and taskbar progress from applications such as Chromium-based browsers and Steam as progress cards. notiHub only listens; pause and cancel are still handled by plasmashell's job view. Turning it off shows no file progress and does not restore Plasma's own cards. It has no effect while another daemon serves notifications.

`AppProgress` (default on, read at startup; requires `JobProgress`) adds taskbar progress reported through Unity LauncherEntry by other applications, including terminal tools such as `apt`, `cargo`, or `systemd` when the application reports it. To hide progress from one application, add a rule, for example `notihubctl rule-set no-term-progress category=transfer desktop_entry=org.kde.konsole skip_display=true`.

## On-screen display and lock keys

On Plasma, notiHub listens to `org.kde.osdService` and shows the OSD for volume, microphone and media-player volume, screen brightness, keyboard backlight, keyboard layout, virtual desktop, touchpad, Wi-Fi, Bluetooth, WWAN, virtual keyboard, power inhibition and power profile changes, and free text. On other compositors, bind keys to `notihubctl`:

```sh
notihubctl osd volume raise
notihubctl osd brightness lower
notihubctl osd mic mute
```

`osd volume` and `osd brightness` accept `raise`, `lower`, or a 0–100 level; `osd volume mute` toggles mute. They change the actual volume (through `wpctl`, falling back to `pactl`) or brightness (through `brightnessctl`). `osd mic` accepts `mute` or a 0–100 level and needs `wpctl`. Without a required helper the command reports an error and does nothing. `notihubctl osd text <icon> <text>` shows arbitrary text with an icon.

An OSD hides after about 1.8 seconds; an update refreshes it and restarts the timer. It never takes keyboard focus. `OsdPosition` is `top`, `centre`, or `bottom`; `OsdIcon` toggles the icon; `LevelStyle` chooses `segmented` or `bar`; and the OSD follows `Output` unless `OsdOutput` overrides it.

Caps Lock and Num Lock indicators read the kernel LED class (`/sys/class/leds/*::capslock/brightness` and `*::numlock/brightness`); Fn Lock reads `/sys/bus/platform/devices/*/fn_lock`. All three are polled and work on any compositor; if a device exposes none of these attributes notiHub does not invent lock-key state. On Plasma the OSD service is also followed for `showText` and lock-key OSD updates.

### OSD sound

`[Sounds] Osd` (default off; `notihubctl osd-sound on`) plays feedback for volume changes and lock keys. `OsdSound` sets the theme sound name or a file path; empty selects the theme's `audio-volume-change`. Rapid volume steps produce one sound at the final level, about a third of a second after you stop; a single press makes one sound after the same delay, and consecutive adjustments never overlap. The sound plays through `canberra-gtk-play`, then `paplay`, then `pw-play`. On Plasma, turn off Plasma's own volume feedback first, or every step sounds twice:

```sh
kwriteconfig6 --file plasmaparc --group General --key AudioFeedback false
```

Turn it off in System Settings → Sound if you prefer.

## Notification centre and control centre

The centre combines notification history with optional control-centre widgets. `notihubctl history show` opens it and `notihubctl history hide` closes it; `notihubctl search <text>` opens it with a search filter already filled in.

It slides in from the side set by `CentrePosition` (`left` or `right`) and uses `NotifyWidth`. While open it takes keyboard focus; Escape clears an active search first and closes the centre on the next press. Clicking outside or losing focus also closes it. Opening it clears unread state, resets search and any per-app drill-down, and scrolls to the newest entry. While the centre is open, arriving notifications do not count as unread; arrivals after it closes do. With `TrayBadge` on (default), the tray icon marks unread notifications and the tooltip carries the count; this needs a StatusNotifierItem host and is absent without one. `notihubctl badge [on|off]` toggles the mark.

### History, search, and unread state

History is grouped by application. A group shows the application icon, name, and count; groups with more than `AutoCollapseOver` entries (default 3) start folded, and an `always_collapsed` rule keeps a group folded. Expanding or collapsing a group stays in effect across redraws, and a single-entry group has no header. Choosing `Show N more` on a coalesced popup or opening a group goes into a read-only drill-down that shows only that application; `Show all` removes the filter. Clicking a history entry tries to activate the sender.

Search matches application name, summary, and body case-insensitively, and clears any drill-down. `Clear`, in the `title` widget, empties history and unread state; it is disabled when history is empty and does not change settings, rules, or popups currently on screen. Empty states read `No notifications` or `Nothing from this app`.

### Widgets

`Widgets` in `[Appearance]` lists the centre's widgets in order, and an omitted widget is not built, including `notifications`. The default is `title,mpris,volume,dnd,notifications,backlight,buttons-grid`; `notihubctl widgets default` restores it. The available names are:

| Widget | Contents |
| --- | --- |
| `title` | Heading and the Clear button. |
| `mpris` | Media player art, title, artist, and transport controls; hidden while no player exists. |
| `volume` | Volume slider; clicking its icon mutes; reads `wpctl` and falls back to `pactl`. |
| `dnd` | Do Not Disturb toggle row. |
| `search` | Search field; filters history by application name, summary, and body as you type. |
| `notifications` | Grouped history, empty state, and per-app settings panel. |
| `backlight` | Brightness slider; needs `brightnessctl` and is hidden when it is unavailable. |
| `buttons-grid` | Quick-action grid built from `[Button]` groups. |

A widget list that omits `notifications` is read in the compatibility form: the built-in order is filtered to the requested widgets, with `title` and `notifications` always kept. Listing `notifications` selects the ordered form. `notihubctl widgets` reports which form is in use.

### Quick-action buttons

The button grid is built from `[Button <name>]` groups. Each group can set:

| Key | Meaning |
| --- | --- |
| `Icon` | A bundled icon name or an icon from your icon theme. Bundled names are `wifi`, `bluetooth`, `dnd`, `settings`, `lock`, `power`, `reboot`, `media`, `brightness`, `volume-high`, `volume-muted`, `mic-on`, and `mic-muted`. |
| `Label` | Text or a Nerd Font glyph. Shown alone when no icon is set, and next to the icon when `Span` is greater than 1. |
| `Span` | Columns occupied (default 1). A button spanning more than one column shows icon and label together and drops its tooltip. |
| `Tooltip` | Hover text. |
| `Order` | Sort position in the grid. |
| `Command` | Shell command to run. |
| `Action` | Built-in action. When both `Action` and `Command` are set, only `Action` runs. |

Built-in actions are `toggle-dnd`, `toggle-wifi` (uses `nmcli`), `toggle-bluetooth` (uses `rfkill`), `toggle-power-saver` (uses `power-profiles-daemon`), `clear-all`, `lock`, `reboot`, `poweroff`, and `logout`. Toggle buttons show the live state, read fresh each time the grid is drawn. `ButtonsPerRow` (default 5) sets the number of columns.

## Configuration

### Files and precedence

`notihubrc` uses INI/KConfig syntax: a `[Group]` line followed by `key = value` lines. The groups are `[Notifications]`, `[Appearance]`, `[Modules]`, `[Sounds]`, `[Rule <name>]`, `[Focus <name>]`, and `[Button <name>]`. A key in `~/.config/notihubrc` overrides the same key in `/etc/xdg/notihubrc`; notiHub never writes to `/etc`.

| Path | Purpose |
| --- | --- |
| `~/.config/notihubrc` | User configuration, written by `notihubctl` and the Configure view. |
| `/etc/xdg/notihubrc` | System-wide defaults installed by `notihub-notify-config`; user keys win. |
| `~/.config/notihub/fonts.json` | Interface fonts for panel and popup text. |
| `~/.config/notihub/themes/`, `~/.local/share/notihub/themes/`, `/usr/share/notihub/themes/` | Theme search path, in that order. |
| `~/.local/share/notihub/history.json`, `~/.local/share/notihub/snoozed.json` | Persistent history and pending snoozes. |
| `~/.config/notihub-setup/backup/` | Backups of portal files made by `notihub-setup` before changes; `--undo` restores them. |
| `$XDG_CONFIG_HOME/notihub-backup-*.tar.gz` | Automatic backups made by `notihubctl import` before overwriting existing configuration. |
| `$XDG_CONFIG_HOME/notihub-setup.state` | Changes recorded by `notihub-setup` for `--undo` (defaults to `~/.config/notihub-setup.state`). |

Settings can be edited by hand; most also have a `notihubctl` equivalent. Changes apply live except keys read at startup: `Modules`, `Blur`, `JobProgress`, `AppProgress`, and `Portal`. After changing one of those, run `notihubctl restart` or restart `notihub.service`. `notihubctl get` and `notihubctl set` access only `[Notifications]`; use the dedicated command, the Configure view, or the file for other groups.

### Configure view

The Configure button in the centre opens an overlay inside the centre, not a separate window. `Back` returns to the notification list, and the next time the view opens it starts at the list again. Escape goes back before it closes the centre. Search and drill-down state are reset when returning to the list.

Each time the view opens it re-reads `~/.config/notihubrc`. The save notice says `Changes are saved directly to ~/.config/notihubrc`. Every control writes immediately, one key at a time, and preserves unrelated keys and groups. Missing keys use their defaults; an invalid value is rejected, the old value stays, and the error bar explains the problem. A read-only file keeps its previous value and shows an error. The view writes only its own keys and does not edit Do Not Disturb.

The top actions are:

- `Test` sends demonstration notifications through normal rules, the limit, and suppression handling without changing the configuration.
- `Restart` restarts `notihub.service` through `systemctl --user`. While it runs the button shows `Restarting…` and ignores further presses; a failure is reported and the view stays usable.
- `Back` returns to the notification list.

The view has seven categories. `JobProgress`, `AppProgress`, and `Portal` show a restart marker; `Language` and `LockscreenPrivacy` take effect immediately.

#### Basic display

| Setting | Behaviour |
| --- | --- |
| `Language` | `system` (default), `en`, or `zh_CN`. `system` follows the desktop locale and falls back to English when that locale is neither English nor Simplified Chinese. Changes apply immediately. Application titles and bodies are never translated. `notihubctl` help and errors follow this setting too. |
| `Enabled` | Show notification popups; default on. When off, notifications still go to history and the centre. |
| `Limit` | Popups on screen at once, default 4. 0 means no limit. |
| `HistoryLength` | History entries kept, default 200, minimum 1. |
| `NewestFirst` | On lists the newest entry at the top; off puts it at the bottom like a message thread, where the centre opens. |
| `IndicateHidden` | On by default; shows `+N more` while the limit holds notifications back. |

#### Panel configuration

`NotifyWidth` (240–900, default 380) is shared by notification popups, the notification centre, and the Configure view. It can be dragged at an inner panel edge with live preview; releasing saves the value. `Reset` returns it to 380.

#### Popups & timeouts

| Setting | Behaviour |
| --- | --- |
| `NotifyPosition` | One of `top-left`, `top-centre`, `top-right`, `bottom-left`, `bottom-centre`, or `bottom-right` (default). |
| `NotifyMarginX`, `NotifyMarginY` | Extra clearance from the anchored edges, 0 to 2000 logical pixels. |
| `Timeout` | Normal popup lifetime in milliseconds, default 6000. |
| `TimeoutLow` | Low-urgency lifetime, default 4000. |
| `TimeoutCritical` | Critical lifetime, default 0, meaning it stays until dismissed. |
| `HoverPause` | Pause expiry while the pointer is over a popup, on by default. |
| `SnoozeMinutes` | Delay used by the snooze button, default 10 minutes. |

#### Grouping & idle

| Setting | Behaviour |
| --- | --- |
| `CoalesceThreshold` | Notifications from one application that make a counted card, default 3; 0 disables coalescing. |
| `CoalesceWindowMs` | Window for counting those arrivals, default 20000 ms. |
| `AutoCollapseOver` | History groups larger than this start folded, default 3; 0 disables auto-collapse. |
| `IdleThresholdMs` | Time without input before notifications stop expiring automatically, default 120000 ms; 0 disables. |
| `QuietWhileBusy` | Hold notifications while an application inhibits power management, off by default. |

#### Privacy & integration

| Setting | Behaviour |
| --- | --- |
| `JobProgress` | Show KIO and taskbar progress cards, on by default; read at startup. |
| `AppProgress` | Show Unity LauncherEntry progress from other applications, on by default; requires `JobProgress`; read at startup. |
| `LockscreenPrivacy` | `show` (default), `hide-content`, or `hide`; applies immediately. |
| `Portal` | Serve the xdg-desktop-portal notification backend, on by default; read at startup. |

#### Theme

The Theme category sets the palette (`Theme`, `dark` or `light`), `ThemeFile`, `AccentColor`, component colors for the selected custom theme, and interface typography.

Themes are JSON files searched in `~/.config/notihub/themes`, then `~/.local/share/notihub/themes`, then `/usr/share/notihub/themes`; ten themes are bundled. Selecting a theme applies it immediately. A theme file configured outside the search path is allowed but shows `The configured theme file is not in the search path`. Only a selected custom theme with its own writable file can be edited; built-in, missing, or read-only themes disable editing and show a notice. Edits save only to the selected theme, preserve its nested structure, and reload live. The component fields are `card.background`, `panel.background`, `osd.background`, `accent`, `text.primary`, and `radius.card`. A malformed theme reports its exact byte offset in the journal and falls back to the next search-path candidate. `notihubctl edit-theme` copies the current theme to `~/.config/notihub/themes/` and opens it.

`AccentColor` accepts preset swatches or a custom hex value; a color with insufficient contrast is darkened automatically.

Interface fonts are separate from themes and stored in `~/.config/notihub/fonts.json`. Panel and popup text each have a primary family, fallback families, size in pixels (10–64), weight, and spacing; title and body settings can be shared or separate. Defaults are 20 px bold title and 14 px regular body. Missing glyphs fall back per character through the fallback list and then the system default. A saved font that is not installed stays listed and is marked `Unavailable`. Each change is written immediately. Theme `font.*` keys and `[Appearance] FontSize` are parsed but ignored and are not migrated; switching themes never changes interface fonts.

#### Application management

This category lists applications and system services and edits their seven settings. XDG desktop entries with `Type=Application` are applications; entries with `NoDisplay=true` are listed under System services, and `Hidden=true` entries are skipped. Running systemd user services without a desktop entry are added to System services. Applications come before system services, both sorted case-insensitively. Each row shows display name, id, description, and icon.

`Refresh` runs asynchronously; an older result never overwrites a newer one. A refresh failure keeps the last successful list and shows an error bar rather than an empty list. Opening an application shows a detail page with `Back to list`. The same settings are reachable from a history entry's settings button, a group's settings entry, and this category.

The seven per-app settings are stored in `[Rule app-<id>]`:

| Setting | Default | Stored as | Effect |
| --- | --- | --- | --- |
| `Enabled` | on | off writes `skip_display=true`; on removes it | Show popups for this application; history is still recorded. |
| `Ignored` | off | on writes `history_ignore=true` and `skip_display=true` | No popups, no history, no sound. |
| `AlwaysCollapsed` | off | `always_collapsed` | Keep this application's history group folded. |
| `Timeout` | 6000 ms | `timeout` | Normal popup lifetime. |
| `TimeoutLow` | 4000 ms | `timeout` in `[Rule app-<id> low]` with `match_urgency=0` | Low-urgency lifetime. |
| `TimeoutCritical` | 0 ms | `timeout` in `[Rule app-<id> critical]` with `match_urgency=2` | Critical lifetime; 0 stays until dismissed. |
| `SnoozeMinutes` | 10 | `snooze` | The `snooze` rule action records and defers matching arrivals immediately; the value is also the deferral shown for this app. |

Turning `Ignored` on locks `Enabled` and shows `Held off while this app is ignored`; turning it off restores the previous `Enabled` state. Trying to enable popups while Ignore is on is refused with `Turn off Ignore before enabling popups for this app`. Saving writes only the key for the changed setting, preserves other keys and rules, applies immediately, and follows the same validation and error rules as the rest of the view. A read-only file reports `Could not write ~/.config/notihubrc` and keeps the previous value.

### Rules

A rule is a `[Rule <name>]` group in `notihubrc`. Rules are applied by name in alphabetical order regardless of where they appear in the file, so a later name refines or overrides an earlier one; names such as `10-mail` and `20-chat` make the order visible. Every matcher that is set must match. `appname`, `summary`, `body`, `category`, and `desktop_entry` are shell-style globs matched case-insensitively, `match_urgency` takes 0, 1, or 2, and `focus=<mode>` limits a rule to that active focus mode. The available actions are `set_stack_tag`, `timeout`, `set_urgency`, `skip_display`, `history_ignore`, `always_collapsed`, `sound`, `focus`, `run`, `snooze`, and `repeat_window`.

`skip_display=false` can put a notification suppressed by an earlier rule back on screen. `snooze=<minutes>` records and defers a matching arrival immediately. `repeat_window=<seconds>` suppresses a popup when the application, summary, and body are byte-identical within the window, while still recording each copy in history.

```sh
notihubctl rule-set quiet-mail appname=Thunderbird skip_display=true
notihubctl rule-set signal appname=Signal set_stack_tag=chat timeout=8000
notihubctl rule-set logmail appname=Thunderbird "run=/home/me/bin/log.sh %a %s"
notihubctl rules
notihubctl rule-del quiet-mail
```

The `run` action does not go through a shell. The command is split into arguments first and placeholders are substituted afterwards, so a hostile summary cannot become a command. Placeholders are `%a` (application), `%s` (summary), `%b` (body), `%c` (category), `%u` (urgency), and `%i` (id). The same values are exported as `NOTIHUB_APP`, `SUMMARY`, `BODY`, `CATEGORY`, `URGENCY`, `ID`, and `DESKTOP_ENTRY` (only `GLASSOSD_APP` was renamed to `NOTIHUB_APP`; the other six names are unchanged from glassosd). Shell syntax such as pipes and redirection does not work inline; to use a shell, invoke it explicitly and read the environment rather than substituting a placeholder:

```ini
[Rule logmail]
appname=Thunderbird
run=sh -c 'echo "$SUMMARY" >> ~/notifications.log'
```

Placing `%s` or `$SUMMARY` where the shell parses it is unsafe: anyone can send a notification, so never write `sh -c 'echo %s'` or interpolate a placeholder into a shell command string.

### Focus modes

A focus mode bundles rules and an allow or block list and is switched as a unit. `allow=` silences everything except the named applications; `block=` silences only the named ones. Names are matched against both the application name and its desktop entry. A rule carrying `focus=<mode>` exists only while that mode is active. Allow and block lists are compiled into rules appended after hand-written rules, so the mode has the final say, and silenced notifications are still recorded in history unless another rule excludes them. The active mode is stored in `Focus` under `[Notifications]`; modes live in `[Focus <name>]` with comma-separated `Allow` or `Block`.

```sh
notihubctl focus-set work allow=Signal,Jenkins
notihubctl focus-set gaming block=Slack,Discord
notihubctl focus work
notihubctl focus off
```

`notihubctl focus` with a name switches to that mode, `off` disables it, and `notihubctl focus-del <name>` removes a mode. A mode can carry its own rule, for example `notihubctl rule-set standup focus=work appname=Calendar sound=bell`.

### Sounds

Notification sounds are on by default (`[Sounds] Enabled`). The category selects the sound first, and urgency is the fallback:

| Category | Sound |
| --- | --- |
| `im.*` | `message-new-instant` |
| `email.*` | `message` |
| `device.added`, `device.removed` | `device-added`, `device-removed` |
| `network.connected`, `network.disconnected` | `network-connectivity-established`, `network-connectivity-lost` |
| `transfer.complete`, `transfer.error` | `complete`, `dialog-error` |

Fallback urgency: critical is `dialog-warning`, normal is `message`, low is silent. Only categories with a matching standard name are mapped. `notihubctl sounds` lists every name your installed sound themes provide and which theme is in use. Sounds follow the popup: a muted application, Do Not Disturb, and an inhibition silence the sound as well, and bursts are rate limited. Playback uses `canberra-gtk-play`, then `paplay`, then `pw-play`. The OSD volume sound is described under [OSD sound](#osd-sound).

Custom sounds have two forms. As part of a theme, place `~/.local/share/sounds/<theme>/stereo/<name>.oga` and use `sound=<name>` in a rule; the name then follows theme switching and inheritance. As a path, use `sound=/path/to/ding.ogg` in a rule; `~/` is expanded, and a missing path is logged in the journal. Both are set only through rules.

### Screens, placement, and appearance

`Output` in `[Appearance]` chooses the display for all surfaces: `current` (the default, the display with the last pointer or focus), `primary`, or a connector name. `NotifyOutput`, `OsdOutput`, and `CentreOutput` override it for one surface; unset or empty follows `Output`. A display that is no longer connected falls back to `current` with a warning in the journal. A change applies to a surface the next time it appears. `notihubctl output` lists connected outputs.

```sh
notihubctl output popups HDMI-A-1
notihubctl output osd current
notihubctl output popups default
```

Popups respect panel and taskbar exclusive zones, follow the panel if it moves, and stack away from their anchor so the newest is nearest the chosen corner. `notihubctl offset [X] [Y]` adds clearance in logical pixels for things that reserve no exclusive zone, such as a browser tab strip or game HUD; one value sets both axes, and zero is not flush because the card shadow already insets the stack. `NotifyLayer=overlay` (default) shows popups above fullscreen windows; `top` keeps them beneath. `CentrePosition` chooses left or right. `OsdPosition` chooses top, centre, or bottom.

Other `[Appearance]` keys include `Scale` (0.6–2.0, multiplied on top of display scaling), `Solidity` (0.0–1.0, pushes glass surfaces toward opaque), `Blur` (`auto`, `on`, or `off`; read at startup), `IconStyle` (`own` or `theme`; a few glyph pairs keep their bundled form either way), `BodyLines` and `CentreBodyLines` (1–20, default 4 and 3), `NotifyHeader`, `ButtonsPerRow`, `LevelStyle`, `OsdIcon`, and `TrayBadge`.

### Modules

`[Modules]` has four booleans, all on by default: `Notifications` (`notifications`), `NotificationCentre` (`centre`), `Osd` (`osd`), and `LockKeys` (`lockkeys`). Turning one off means notiHub never constructs its D-Bus names, Wayland surfaces, or watchers; it is not merely hidden. Modules are read at startup. Change one with `notihubctl module centre off` or in the file, then run `notihubctl restart`.

## Command line

`notihubctl` talks to the running daemon and reads or writes `~/.config/notihubrc`. Most value commands print their current value when called without an argument. `notihubctl status` shows the daemon state and every current setting. `notihubctl get <key>` and `notihubctl set <key> <value>` work only on `[Notifications]` keys. `notihubctl restart` is needed only after changing settings that are read at startup, and `notihubctl log` follows the service journal.

| Command | Purpose |
| --- | --- |
| `status`, `version` | Daemon state and current settings; version. |
| `get <key>`, `set <key> <value>` | Read or write a `[Notifications]` key. |
| `dnd on`, `dnd off`, `dnd toggle` | Do Not Disturb. |
| `history show`, `history hide` | Open or close the notification centre. |
| `search <text>` | Open the centre with a search filter. |
| `dismiss` | Close every popup on screen. |
| `snooze [minutes]`, `snoozed` | Set the snooze-button delay; list pending snoozes. |
| `test` | Run the demonstration notifications. |
| `badge on`, `badge off` | Toggle the tray unread mark. |
| `export [file] [--with-history]`, `import <file>` | Back up or restore settings, rules, focus modes, buttons, and themes; history and snoozes are included only with `--with-history`. `import` backs up the current files first; follow it with `restart`. |
| `rules`, `rule-set ...`, `rule-del <name>` | List, add or update, and delete rules. |
| `focus [name/off]`, `focus-set ...`, `focus-del <name>` | Switch, define, or remove focus modes. |
| `lockscreen [show/hide-content/hide]` | Set lock-screen privacy. |
| `quiet-while-busy [on/off]` | Hold notifications during power-management inhibition. |
| `osd volume ...`, `osd mic ...`, `osd brightness ...`, `osd text ...` | Change volume, microphone, or brightness and show the OSD, or show free text. |
| `theme [dark/light]`, `theme-file [name]`, `themes`, `edit-theme` | Select the palette or theme file, list themes, or copy the current theme and open it. |
| `accent [#rrggbb]`, `scale [0.6-2.0]`, `width [240-900]`, `solidity [0.0-1.0]` | Accent color, scale, popup and centre width, glass solidity. |
| `position [POSITION]`, `offset [X] [Y]`, `centre-position [left/right]`, `osd-position [top/centre/bottom]`, `layer [top/overlay]` | Placement, clearance, centre side, OSD side, and popup layer. |
| `output [popups/osd/centre] [current/primary/name/default]` | Choose displays. |
| `widgets [list/default/names]`, `header [LIST/none/default]`, `osd-icon [on/off]`, `icons [own/theme]` | Centre contents, popup header, OSD icon, icon style. |
| `module <name> [on/off]` | Enable or disable a module; restart afterwards. |
| `sound [on/off]`, `osd-sound [on/off/name/default]`, `sounds` | Notification sounds, OSD sound, list sound names. |

```sh
notihubctl dnd toggle
notihubctl history show
notihubctl search meeting
notihubctl snooze 15
notihubctl snoozed
notihubctl export ~/notihub-backup.tar --with-history
notihubctl import ~/notihub-backup.tar
notihubctl restart
```

Button grid entries and most display keys (for example `CentrePosition`, `OsdPosition`, `NotifyLayer`, `NotifyHeader`, `ButtonsPerRow`, and `LevelStyle`) are edited in `notihubrc`; `man notihubctl` is the complete reference for every subcommand and accepted value.

## Service management

`notihub.service` is a systemd user unit. It is wanted by and ordered after `graphical-session.target`, restarts on failure with a two-second delay, and stops cleanly on request. When it receives `SIGTERM` it saves history and snoozes before exiting. The D-Bus service files for `org.freedesktop.Notifications` and the portal backend can start the daemon on demand, but enable the unit if the OSD, tray icon, and lock-key indicators should be available from login.

```sh
systemctl --user restart notihub.service
systemctl --user status notihub.service
systemctl --user disable --now notihub.service
journalctl --user -u notihub -f
```

`notihubctl restart` restarts the same unit. The Configure view's `Restart` button does too.

## Troubleshooting

```sh
notihubctl status
journalctl --user -u notihub -f
notify-send "notiHub test" "Hello from the command line"
```

- **No popups appear.** Check `notihubctl status` and the journal. Make sure notiHub is running and owns `org.freedesktop.Notifications`; if another notification daemon owns it, stop that daemon. Check Do Not Disturb (`notihubctl dnd`), inhibition, `QuietWhileBusy`, `Enabled`, lock-screen privacy, and any rule that sets `skip_display`. `IndicateHidden` shows `+N more` when the popup limit is holding items. With `NotifyLayer=top`, fullscreen windows cover popups.
- **The daemon does not start.** It needs a Wayland session with `wlr-layer-shell`; GNOME and X11 are not supported. Check the journal for compositor, D-Bus, or session errors.
- **No OSD.** Check that the `Osd` module is on (`notihubctl module osd on`, then `notihubctl restart`). On Plasma, notiHub follows `org.kde.osdService`; on other compositors bind keys to `notihubctl osd`. If the command reports a missing helper, install `wpctl` or `pactl` for volume and `brightnessctl` for brightness. Caps/Num/Fn indicators read the kernel LED and platform `fn_lock` sysfs attributes; use `notihubctl osd text` as a fallback.
- **No tray badge or media controls.** A tray badge needs a StatusNotifierItem host and `TrayBadge` on with `badge on`; the MPRIS widget is hidden while no media player is present.
- **No sound.** Check `[Sounds] Enabled`, that the notification is not muted, and that Do Not Disturb or inhibition is not active. Run `notihubctl sounds` to see available names. Install `canberra-gtk-play`, `paplay`, or `pw-play`; if Plasma's own volume feedback is also on, the OSD sound doubles up, so turn it off as described under [OSD sound](#osd-sound).
- **A setting has no effect.** Settings read at startup (`Modules`, `Blur`, `JobProgress`, `AppProgress`, `Portal`) need `notihubctl restart`. Check that `~/.config/notihubrc` is writable. A malformed theme or invalid input is reported in the journal or the error bar, and the previous value is kept. Language changes apply immediately, but application-supplied notification text is never translated.
- **Lock-screen privacy does nothing.** Lock detection needs `org.freedesktop.ScreenSaver`; without it the session is treated as unlocked and one startup notice is logged. A sender's own `hide-on-lockscreen` or `hide-content-on-lockscreen` hint overrides the global mode.

## Limitations

- Wayland with `wlr-layer-shell` only; GNOME and X11 are not supported.
- 1.0.0 does not provide full keyboard navigation or screen-reader accessibility.
- Several features depend on session services and external tools: the OSD service or compositor key bindings, ScreenSaver for lock detection, PowerManagement for busy detection, plasmashell for KIO job controls, a StatusNotifierItem host for the tray icon, an MPRIS player, and helpers such as `wpctl`/`pactl`, `brightnessctl`, `nmcli`, `rfkill`, `power-profiles-daemon`, and `playerctl`. A missing piece is hidden or reports an error without crashing the daemon.
- `QuietWhileBusy` follows power-management inhibition, not fullscreen windows, and PowerDevil can take a few seconds to report a change.
- There is no cloud sync or remote configuration.
- The portal backend receives notifications only when `portals.conf` routes the notification interface to notiHub.
- Only one process can own `org.freedesktop.Notifications`; notiHub does not merge with another notification daemon.

## Related documentation

- [README](../../README.md) — installation, building, migration summary, rollback
- [Migration guide](MIGRATION.md) — naming map, data migration, portal and environment-variable details
- Man pages: [notihub(1)](../../man/notihub.1), [notihubctl(1)](../../man/notihubctl.1), [notihubrc(5)](../../man/notihubrc.5)
- [Product requirements](../prd/PRD-notiHub重写与打包.md)

## License

notiHub is licensed under GPL-2.0-or-later; see [LICENSE](../../LICENSE) and [LICENSES/GPL-2.0-or-later.txt](../../LICENSES/GPL-2.0-or-later.txt). Bundled icons/themes and the documentation are provided under CC0-1.0; see [LICENSES/CC0-1.0.txt](../../LICENSES/CC0-1.0.txt).
