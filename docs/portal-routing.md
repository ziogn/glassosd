<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# Sandboxed apps and the portal

[简体中文](zh-CN/portal-routing.md)

Flatpaks and other sandboxed apps cannot talk to `org.freedesktop.Notifications`
— the name is outside their sandbox. They go through `xdg-desktop-portal`,
which validates the request and hands it to a *backend*.

There is no fallback. If no backend implements
`org.freedesktop.impl.portal.Notification`, the portal exports no notification
interface at all, and a sandboxed app's notifications go nowhere. It never
looks for a daemon on its own, however correct that daemon is.

**notiHub implements that backend**, so the fix is to point the portal at it.
The backend's bus name is `org.freedesktop.impl.portal.desktop.notihub` and
the descriptor shipped by the package is `notihub.portal`.

## Check what you have now

```bash
grep -r "impl.portal.Notification" /usr/share/xdg-desktop-portal/ /etc/xdg-desktop-portal/ ~/.config/xdg-desktop-portal/ 2>/dev/null
```

`plasmanotify` is the KDE default and the usual cause of trouble. That name is
registered by plasmashell itself and ships no D-Bus service file, so if
plasmashell is not serving notifications, every portal notification fails
outright:

```
org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable
```

`gtk` works, but it is a relay: it translates the portal's format down to the
older freedesktop one on the way through, and reports itself as version 1. The
portal then strips `sound`, `category`, `markup-body`, every display hint and
every button purpose before they reach your daemon. `priority: high` and
`priority: normal` arrive identical.

## Point it at notiHub

`notihub-setup` checks the current routing and, with your confirmation, writes
the user-level configuration. By hand:

```bash
mkdir -p ~/.config/xdg-desktop-portal
cat > ~/.config/xdg-desktop-portal/portals.conf <<'EOF'
[preferred]
org.freedesktop.impl.portal.Notification=notihub
EOF
```

`notihub-setup` writes the same `[preferred]` section to both
`~/.config/xdg-desktop-portal/portals.conf` and
`~/.config/xdg-desktop-portal/<desktop>-portals.conf` (for example
`kde-portals.conf`), including `default=<desktop>` when `XDG_CURRENT_DESKTOP`
names a desktop. If you edit by hand and your desktop looks for its own
`<desktop>-portals.conf`, put the same key there as well — a desktop-specific
file takes precedence over `portals.conf`. Other portal interfaces are left
untouched. Before writing, the previous files are backed up to
`~/.config/notihub-setup/backup/`; after writing, `notihub-setup` restarts
`notihub.service` and then `xdg-desktop-portal.service`.

Then restart the daemon and the portal:

```bash
systemctl --user restart notihub.service
systemctl --user restart xdg-desktop-portal.service
```

Restart notiHub **before** the portal. The portal reads the backend's
interface version once, while constructing its proxy, and never looks again —
if notiHub is not on the bus at that moment it is treated as version 1 for
the life of the portal process, and you get the stripping described above. A
packaged install avoids the race with a D-Bus service file that lets the
portal start notiHub itself; the ordering above only matters when restarting
by hand.

Restart any running Flatpaks afterwards — Electron and Chromium probe once at
startup and cache the answer.

## Verify it took

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification version
```

`u 2` means notiHub is serving it and nothing is being stripped. `u 1` means
either another backend is in use or notiHub lost the startup race above.

```bash
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification SupportedOptions
```

That lists what notiHub advertises to applications. Empty means a version 1
backend is answering.

Send one straight through the portal:

```bash
gdbus call --session --dest org.freedesktop.portal.Desktop \
    --object-path /org/freedesktop/portal/desktop \
    --method org.freedesktop.portal.Notification.AddNotification \
    "test" "{'title': <'Portal'>, 'body': <'arrived'>}"
```

To diagnose a specific app by hand, check which daemon owns the notification
name, which portal backend is live, and whether the notification reaches the
journal:

```bash
notihubctl status
busctl --user get-property org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Notification version
journalctl --user -u notihub -f
```

## Stopping notiHub

Run `notihub-setup --undo`. It reverts the files it recorded, restoring the
previous `portals.conf` from `~/.config/notihub-setup/backup/`, and restarts
`xdg-desktop-portal.service` when a portal file changed. Disabling the service
alone leaves `portals.conf` naming notihub, and the portal starts whatever that
names, so notiHub keeps coming back.

What happens then depends on who is showing notifications. If notiHub is, it
carries on as normal. If you have gone back to another daemon — Plasma's own,
dunst, swaync — notiHub still answers the portal backend in relay mode: it
forwards each portal notification to whoever owns
`org.freedesktop.Notifications` and maps the action signals back. The same
relay mode is used when the `Portal` setting is turned off. Relay mode reports
version 1 and advertises no `SupportedOptions`, so the portal may strip the
newer fields; a failed relay is logged as a warning in the journal.

## If you have installed notiHub twice

Two files register notiHub with the portal, and both are found on the XDG
data search path:

```
xdg-desktop-portal/portals/notihub.portal
dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service
```

Install from source and then from a package — or copy the `.portal` into
`~/.local/share` by hand and later install the package — and you have two
copies of each. The higher-precedence one wins silently:
`$XDG_DATA_HOME`, then `/usr/local/share`, then `/usr/share`.

While they agree, nothing goes wrong. They stop agreeing the moment one of
them is older and declares a different set of interfaces, and the symptom is
that a feature you can see in the changelog does not work, with nothing in any
log to say why.

`notihub-setup` checks that `notihub.portal` is present in the data search
path and reports an error when it is missing, but it does not scan for or
clean up duplicate copies. To look yourself:

```bash
for d in "${XDG_DATA_HOME:-$HOME/.local/share}" /usr/local/share /usr/share; do
  ls "$d"/xdg-desktop-portal/portals/notihub.portal \
     "$d"/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service 2>/dev/null
done
```

Remove the stale copy under your home directory if you find one; if you
previously copied the old `glassosd.portal` there, remove that too. The stale
`Exec=` line inside a shadowing service file is *not* the problem — D-Bus
prefers `SystemdService=`, so activation goes through `notihub.service` and
starts whichever binary that unit names.

## What the portal path gives you

The app id notiHub receives on this path is derived by the portal from the
sandbox rather than claimed by the sender, so a `desktop-entry` rule matching
a Flatpak cannot be fooled by another app naming itself the same thing. It is
the one route where that identity is a fact rather than a claim.

It also carries two things the freedesktop spec has no way to say. A sender
can mark a notification `hide-content-on-lockscreen` — shown, but its text
withheld until you unlock — or `hide-on-lockscreen`, kept off the screen
entirely and left in history. notiHub honours both, and
`notihubctl lockscreen hide-content` applies the same treatment to every
notification from senders that do not ask. That needs something owning
`org.freedesktop.ScreenSaver`, which KWin and GNOME both do; a bare wlroots
session with only swaylock cannot be observed and is treated as unlocked (one
info notice is logged at startup).

One thing does not survive the crossing: the portal format has no equivalent
of the `value` progress hint, so a Flatpak reporting a download gets a card
with no progress bar. Apps using `org.freedesktop.Notifications` directly
still get one. Replacing a notification in place does work — the portal
addresses them by `(app id, string id)`, so reusing the id updates the card,
which is what stack tags achieve on the older interface.

### Apps that draw their own notifications

Separately, an app whose sandbox blocks the notification bus *and* whose
toolkit predates portal support will render its own notification window —
usually unstyled, in a corner you did not choose. Proton Mail is a common
example.

```bash
flatpak info --show-permissions <app.id> | grep -A3 "Session Bus"
```

No `org.freedesktop.Notifications=talk` there means the app cannot reach any
daemon. libnotify 0.8+ uses the portal automatically and needs no permission,
so fix the portal routing above first. If the app still draws its own, grant it
directly — note this does widen that app's sandbox:

```bash
flatpak override --user --talk-name=org.freedesktop.Notifications <app.id>
```

Undo with `flatpak override --user --reset <app.id>`. Either way, **fully quit
and restart the app** — Electron and Chromium probe for a notification server
once at startup and cache the answer for the process lifetime.
