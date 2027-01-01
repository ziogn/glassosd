<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# Migrating from glassosd to notiHub 1.0.0

**English** | [简体中文](MIGRATION.zh-CN.md)

notiHub is a full rewrite of glassosd 0.3.5. Commands, package names, D-Bus
names, configuration paths and environment variables are all renamed to
notihub / notiHub; **no compatibility aliases for the old names are kept**.
This guide explains how to upgrade safely, how old data is copied, what you
must change by hand, and how to roll back.

> Back up `~/.config/glassosdrc`, `~/.config/glassosd/`,
> `~/.local/share/glassosd/` and any system configuration you edited before
> upgrading. notiHub never deletes old files, but a backup is still the first
> step of any rollback.

## 1. Install the new packages

Debian 12 / Ubuntu 24.04:

~~~bash
sudo apt install ./notihub_1.0.0_amd64.deb ./notihub-notify-config_1.0.0_all.deb
~~~

Fedora 42+ / Rawhide:

~~~bash
sudo dnf install ./notihub-1.0.0-1.fc42.x86_64.rpm ./notihub-notify-config-1.0.0-1.fc42.noarch.rpm
~~~

Both packages conflict with and replace the old `glassosd` /
`glassosd-notify-config` packages, so the package manager removes the old
packages; two notification daemon packages are never installed together.
Installation does **not** stop a running old `glassosd.service` process and
does **not** change your systemd user enablement, so it cannot end your
graphical session or lose unsaved work.

The main package provides `notihub`, `notihubctl`, `notihub-setup`, man
pages, the systemd user unit, D-Bus service files (notifications and portal)
and `notihub.portal`. The extension package `notihub-notify-config` provides
only the `/etc/xdg/notihubrc` defaults and no themes.

## 2. Stop the old daemon and enable the new service

The old package is gone, but its process may still own
`org.freedesktop.Notifications`.

1. Try to stop the old user service:

   ~~~bash
   systemctl --user disable --now glassosd.service
   ~~~

2. If the old unit file was removed with the package and this reports `Unit
   glassosd.service not loaded`, end the leftover process or log out and back
   in (recommended, so you do not interrupt unsaved work):

   ~~~bash
   pkill -x glassosd
   ~~~

   Logging out and back in clears any remaining old processes from the user
   session.

3. Enable and start the new service:

   ~~~bash
   systemctl --user enable --now notihub.service
   ~~~

You can also run `notihub-setup`, which asks for each change (or accepts
`--yes`) and writes only user-level files. `notihub-setup --undo` reverts
what it wrote. If `notihub.service` is not enabled, the first notification
can still start notihub through D-Bus activation, but the OSD, lock-key
indicator and tray icon do not run until that first notification arrives.

4. Verify:

   ~~~bash
   notihubctl status
   notify-send "notiHub" "Migration complete"
   ~~~

If notihub cannot acquire `org.freedesktop.Notifications`, it reports a clear
error and exits. This usually means an old `glassosd` process is still
running; stop it as above and retry.

## 3. Name mapping

| Category | Old (glassosd) | New (notiHub) |
| --- | --- | --- |
| Repository and product | glassosd | notiHub |
| Packages | `glassosd`, `glassosd-notify-config` | `notihub`, `notihub-notify-config` |
| Binaries | `glassosd`, `glassosdctl`, `glassosd-setup` | `notihub`, `notihubctl`, `notihub-setup` |
| User configuration | `~/.config/glassosdrc` | `~/.config/notihubrc` |
| Font configuration | `~/.config/glassosd/fonts.json` | `~/.config/notihub/fonts.json` |
| User themes | `~/.config/glassosd/themes/`, `~/.local/share/glassosd/themes/` | `~/.config/notihub/themes/`, `~/.local/share/notihub/themes/` |
| History and snoozes | `~/.local/share/glassosd/history.json`, `snoozed.json` | `~/.local/share/notihub/history.json`, `snoozed.json` |
| System defaults | `/etc/xdg/glassosdrc` | `/etc/xdg/notihubrc` |
| System themes | `/usr/share/glassosd/themes/` | `/usr/share/notihub/themes/` |
| systemd user unit | `glassosd.service` | `notihub.service` |
| Control bus/interface | `org.glassosd.Daemon` / `org.glassosd.Control` | `org.notihub.Daemon` / `org.notihub.Control` |
| Portal backend and descriptor | `org.freedesktop.impl.portal.desktop.glassosd`, `glassosd.portal` | `org.freedesktop.impl.portal.desktop.notihub`, `notihub.portal` |
| Man pages | `glassosd(1)`, `glassosdctl(1)`, `glassosdrc(5)` | `notihub(1)`, `notihubctl(1)`, `notihubrc(5)` |

The standard notification bus name `org.freedesktop.Notifications` is
unchanged; desktop applications need no changes.

## 4. How old user data is migrated

On first start notihub performs a one-time migration that copies the following
files to their new paths **byte for byte**:

- it never deletes or rewrites an old file;
- it never overwrites a file that already exists at the new path;
- a failure on one file is logged and does not stop the others.

Copied items:

- `~/.config/glassosdrc` → `~/.config/notihubrc`
- `~/.config/glassosd/fonts.json` → `~/.config/notihub/fonts.json`
- `~/.config/glassosd/themes/*` → `~/.config/notihub/themes/*`
- `~/.local/share/glassosd/themes/*` → `~/.local/share/notihub/themes/*`
- `~/.local/share/glassosd/history.json` → `~/.local/share/notihub/history.json`
- `~/.local/share/glassosd/snoozed.json` → `~/.local/share/notihub/snoozed.json`

Unrecognized or corrupt theme files are only logged, not copied. Migration
runs only on first start; existing files at the new paths win.

System-wide configuration is **not** migrated automatically. When start-up or
the migration check finds `/etc/xdg/glassosdrc` or a `portals.conf` that
still names the old backend, it logs it and shows a one-time read-only notice
at the top of the notification centre and Configure view (dismissing it hides
it permanently). Nothing under `/etc` is ever written.

### Merge system defaults by hand

If you customised `/etc/xdg/glassosdrc`, merge your non-default keys into
`/etc/xdg/notihubrc` (normally supplied by `notihub-notify-config`). Compare
first:

~~~bash
diff -u /etc/xdg/glassosdrc /etc/xdg/notihubrc
~~~

Then put only the keys you changed into `~/.config/notihubrc` or the system
defaults. Do not rename the old file; the old package may leave it behind as a
reference.

## 5. Portal routing (portals.conf)

notiHub's portal backend is `org.freedesktop.impl.portal.desktop.notihub`. If
an existing `portals.conf` still routes the notification portal to the old
glassosd backend, notihub logs it and shows a one-time read-only notice at the
top of the notification centre and Configure view, but never rewrites any
`portals.conf`.

When you run `notihub-setup` and confirm, it writes the following to the
user-level `~/.config/xdg-desktop-portal/portals.conf`:

~~~ini
[preferred]
org.freedesktop.impl.portal.Notification=notihub
~~~

Other portal interfaces are left untouched. Before writing, the previous file
is backed up to `~/.config/notihub-setup/backup/`. `notihub-setup --undo` restores
the backup and removes what setup added. You can instead edit the user-level
`portals.conf` by hand with the same contents and restart
`xdg-desktop-portal.service` (or log out and back in).

If you previously copied the old `glassosd.portal` into your user directory,
remove that old descriptor so the newly installed `notihub.portal` is used.

## 6. Rule command environment variables

Exactly **one** environment variable is renamed:

| Old | New |
| --- | --- |
| `GLASSOSD_APP` | `NOTIHUB_APP` |

`SUMMARY`, `BODY`, `CATEGORY`, `URGENCY`, `ID` and `DESKTOP_ENTRY` keep
their names; notiHub no longer injects any `GLASSOSD_*` variable. Search the
`Command` / `run=` entries in `~/.config/notihubrc` and replace the old
variable with `NOTIHUB_APP`:

~~~bash
grep -rn 'GLASSOSD_APP' ~/.config/notihubrc /etc/xdg/notihubrc 2>/dev/null
~~~

Rules that still use `GLASSOSD_APP` are not rewritten automatically and must
be updated by hand. Rule commands do not pass through a shell by default; do
not splice variables containing `%s` into an `sh -c` string.

## 7. Known differences

- Commands and man pages are all renamed; old commands no longer exist. Change
  `glassosdctl` in scripts to `notihubctl`; argument semantics are unchanged.
- `notihubctl` help and error output is bilingual (English / Simplified
  Chinese) and follows `Language`.
- Changing `Language` takes effect immediately; no daemon restart is needed
  (the old version prompted for a restart on KF6 < 6.8).
- Configuration key names and semantics, theme JSON fields and history/snooze
  JSON structure are unchanged. Unrecognized input follows the golden
  conventions or is recorded as a documented difference.
- `DoNotDisturb` is not written by the Configure view; immediate language
  switching does not change the accepted value set or semantics.
- The notices for old system configuration and old portal routing are
  one-time and do not reappear after being dismissed.
- Package version, `notihub --version` and the release tag are all 1.0.0.
- Only Layer Shell Wayland compositors are supported; GNOME and X11 are not
  (same as before).

## 8. Backup and rollback

### Backup

Before upgrading, save at least:

~~~bash
cp -a ~/.config/glassosdrc ~/glassosdrc.bak
cp -a ~/.config/glassosd ~/glassosd-config.bak
cp -a ~/.local/share/glassosd ~/glassosd-data.bak
~~~

Back up system edits such as `/etc/xdg/glassosdrc` and any `portals.conf`
separately. The `portals.conf` saved by `notihub-setup` is in
`~/.config/notihub-setup/backup/`.

### Roll back to glassosd

1. Stop and disable the new service:
   `systemctl --user disable --now notihub.service`; if needed kill remaining
   processes with `pkill -x notihub` or log out and back in.
2. Remove the new packages: `sudo apt remove notihub notihub-notify-config`
   (Fedora: `sudo dnf remove notihub notihub-notify-config`).
3. Reinstall the old glassosd 0.3.5 packages or the old binaries built from
   source.
4. Old data is still at the old paths and can normally be used directly. If
   the old version needs the new data, restore the backups from the start of
   section 8. Data written by notihub at the new paths can be kept for the next
   upgrade.
5. Enable `glassosd.service` as documented for the old version. If portal
   routing was changed, run `notihub-setup --undo` first or restore your
   `portals.conf` backup.

Because migration only copies and never deletes old files, rolling back loses
no old configuration or history.
