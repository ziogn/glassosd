#!/bin/bash
# SPDX-FileCopyrightText: 2026 glassosd contributors
# SPDX-License-Identifier: GPL-2.0-or-later
#
# Stage 0 UI baseline capture for the notiHub rewrite.
# Runs build-local/glassosd inside a throwaway kwin_wayland virtual session with
# its own private D-Bus daemon, HOME, XDG_* dirs and Wayland socket.  It never
# connects to the user's session bus, compositor, config or data dirs.
#
#   tools/ui-baseline/capture.sh [outdir] [workdir]
#
# outdir defaults to docs/notihub/ui-baseline.  workdir defaults to a fresh
# /tmp/nh-ui-baseline-XXXXXX which is removed on exit (pass a path to inspect).
set -u
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
OUT=${1:-$ROOT/docs/notihub/ui-baseline}
BIN=$ROOT/build-local/glassosd
CTL=$ROOT/tools/glassosdctl
mkdir -p "$OUT"
if [ -n "${2:-}" ]; then WORK=$2; mkdir -p "$WORK"; else WORK=$(mktemp -d /tmp/nh-ui-baseline-XXXXXX); fi
mkdir -p "$WORK"/{config,data,home,cache,run,empty-config-dirs,full}
mkdir -p "$WORK/config/glassosd" "$WORK/data/glassosd/themes"
chmod 700 "$WORK/run"
cp "$ROOT"/themes/*.json "$WORK/data/glassosd/themes/" 2>/dev/null || true
cp -r "$ROOT/build-local/locale" "$WORK/data/locale" 2>/dev/null || true
LOG=$WORK/session.log
MANIFEST=$WORK/manifest.tsv
: > "$MANIFEST"
exec > >(tee -a "$LOG") 2>&1
echo "# ui-baseline capture $(date -Iseconds)"
echo "# root=$ROOT work=$WORK out=$OUT"
echo "# bin=$BIN sha256=$(sha256sum "$BIN" | cut -d' ' -f1)"
export HOME=$WORK/home
export XDG_CONFIG_HOME=$WORK/config XDG_DATA_HOME=$WORK/data XDG_CACHE_HOME=$WORK/cache
export XDG_CONFIG_DIRS=$WORK/empty-config-dirs
export XDG_RUNTIME_DIR=$WORK/run
export QT_QPA_PLATFORM=wayland
export KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1

# ---- private session bus ------------------------------------------------
BUSINFO=$(dbus-daemon --session --fork --print-address=1 --print-pid=1 --address=unix:path=$WORK/bus)
export DBUS_SESSION_BUS_ADDRESS=$(printf '%s\n' "$BUSINFO" | sed -n 1p)
DBUS_PID=$(printf '%s\n' "$BUSINFO" | sed -n 2p)
echo "# dbus address=$DBUS_SESSION_BUS_ADDRESS pid=$DBUS_PID"

# ---- fake input helper (built in workdir, not committed as a binary) -----
XML=$ROOT/tools/ui-baseline/org_kde_kwin_fake_input.xml
wayland-scanner client-header "$XML" "$WORK/fake-input-client-protocol.h"
wayland-scanner private-code "$XML" "$WORK/fake-input-protocol.c"
gcc -O2 -I"$WORK" -o "$WORK/fakeinput" "$ROOT/tools/ui-baseline/fakeinput.c" "$WORK/fake-input-protocol.c" $(pkg-config --cflags --libs wayland-client)
echo "# build fakeinput exit=$?"

# ---- nested compositor ---------------------------------------------------
SOCK=ui-baseline-$$
kwin_wayland --virtual --width 1200 --height 1400 --socket=$SOCK \
    --no-lockscreen --no-global-shortcuts > "$WORK/kwin.log" 2>&1 &
KWIN_PID=$!
for _ in $(seq 1 80); do [ -S "$XDG_RUNTIME_DIR/$SOCK" ] && break; sleep 0.25; done
if [ ! -S "$XDG_RUNTIME_DIR/$SOCK" ]; then echo "nested kwin did not start"; cat "$WORK/kwin.log"; exit 1; fi
export WAYLAND_DISPLAY=$SOCK
echo "# kwin pid=$KWIN_PID socket=$SOCK 1200x1400 virtual"

# ---- demo config (all values are the shipped defaults, except widgets/buttons) ----
cat > "$WORK/config/glassosdrc" <<'RC'
[Notifications]
Language=en
Enabled=true
Limit=4
HistoryLength=200
Timeout=6000
TimeoutLow=4000
TimeoutCritical=0
HoverPause=true
IndicateHidden=true
CoalesceThreshold=3
CoalesceWindowMs=20000
AutoCollapseOver=3
IdleThresholdMs=120000
NewestFirst=false
SnoozeMinutes=10
QuietWhileBusy=false
JobProgress=true
AppProgress=true
LockscreenPrivacy=show
Portal=true
[Appearance]
Widgets=title,mpris,volume,dnd,search,notifications,backlight,buttons-grid
NotifyPosition=top-right
NotifyMarginX=0
NotifyMarginY=0
NotifyWidth=380
Scale=1.0
[Button wifi]
Icon=wifi
Tooltip=Network
Command=true
Order=0
[Button bluetooth]
Icon=bluetooth
Tooltip=Bluetooth
Command=true
Order=1
[Button dnd]
Icon=dnd
Tooltip=Do Not Disturb
Action=toggle-dnd
Order=2
[Button settings]
Icon=settings
Tooltip=Settings
Command=true
Order=3
[Button lock]
Icon=lock
Tooltip=Lock
Command=true
Order=4
[Button reboot]
Icon=reboot
Tooltip=Restart
Command=true
Order=5
[Button power]
Icon=power
Tooltip=Power Off
Command=true
Order=6
RC

# ---- daemon --------------------------------------------------------------
"$BIN" > "$WORK/osd.log" 2>&1 &
OSD_PID=$!
sleep 3
echo "# glassosd pid=$OSD_PID version=$("$CTL" version 2>/dev/null)"

cleanup() {
  kill "${OSD_PID:-}" 2>/dev/null || true
  kill "${KWIN_PID:-}" 2>/dev/null || true
  kill "${DBUS_PID:-}" 2>/dev/null || true
  if [ -z "${KEEP_WORK:-}" ]; then rm -rf "$WORK"; fi
}
trap cleanup EXIT

notify() { # app icon summary body [actions] [hints] [timeout]
  local app=$1 icon=$2 summary=$3 body=$4 actions=${5:-"[]"} hints=${6:-"{}"} timeout=${7:-600000}
  gdbus call --session --dest org.freedesktop.Notifications \
    --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify \
    "$app" 0 "$icon" "$summary" "$body" "$actions" "$hints" "$timeout" >/dev/null 2>"$WORK/notify.err"
  local rc=$?
  echo "# notify rc=$rc app=$app summary=$summary"
}
ctl() { "$CTL" "$@" 2>&1; echo "# ctl rc=$? :: glassosdctl $*"; }
click() { "$WORK/fakeinput" click "$1" "$2"; echo "# fakeinput click $1 $2 rc=$?"; sleep 0.6; }
key() { "$WORK/fakeinput" key "$1"; echo "# fakeinput key $1 rc=$?"; sleep 0.4; }
type_text() { "$WORK/fakeinput" type "$1"; echo "# fakeinput type $1 rc=$?"; sleep 0.5; }

shot() { # name [delay]
  local name=$1
  local delay=${2:-1.1}
  sleep "$delay"
  local full=$WORK/full/$name.png
  local cmd="spectacle -b -f -n -o $full"
  spectacle -b -f -n -o "$full" >"$WORK/spectacle-$name.log" 2>&1
  local rc=$?
  local dims=none
  if [ -s "$full" ]; then dims=$(identify -format '%wx%h' "$full" 2>/dev/null || echo unreadable); fi
  echo "# shot $name cmd=$cmd exit=$rc size=$dims"
  printf '%s\t%s\t%s\t%s\n' "$name" "$rc" "$cmd" "$dims" >> "$MANIFEST"
}

echo "== 1. popups ==============================="
notify "Thunderbird" "mail-unread" "3 new messages" "Inbox — work" "[]" "{}" 600000
shot 01-popup-single
ctl dismiss
sleep 0.4

echo "== 2. coalesced burst ======================"
for i in 1 2 3 4 5 6 7; do notify "Thunderbird" "mail-unread" "Message $i" "Sender $i" "[]" "{}" 600000; sleep 0.1; done
shot 02-popup-coalesced
ctl dismiss
sleep 0.4

echo "== 3. critical + long text ================="
notify "System" "dialog-warning" "Storage almost full" "Only 384 MB of free space remains on the root filesystem. Remove files or move them to an external volume to keep the system running smoothly. This message is intentionally long to check wrapping and line limits on a critical notification." "[]" "{'urgency': <byte 2>}" 600000
shot 03-popup-critical-long
ctl dismiss
sleep 0.4

echo "== 4. actions =============================="
notify "Calendar" "x-office-calendar" "Design review" "Starts in 10 minutes · Meeting room 3" "['default', 'Open event', 'Join', 'Join call', 'snooze', 'Remind me later']" "{'urgency': <byte 1>}" 600000
shot 04-popup-actions
ctl dismiss
sleep 0.4

echo "== 5. inline reply ========================"
notify "Fractal" "message-new" "Marcus" "Can you send the report before lunch?" "['inline-reply', 'Reply', 'default', 'Open']" "{'x-kde-reply-placeholder-text': <'Reply to Marcus…'>, 'x-kde-reply-submit-button-text': <'Send'>, 'x-kde-display-appname': <'Chat'>, 'urgency': <byte 1>}" 600000
shot 05-popup-inline-reply
ctl dismiss
sleep 0.4

echo "== 6. progress ============================"
notify "Dolphin" "system-file-manager" "Copying to Backup" "12 of 40 files · 320 MB/s" "[]" "{'value': <int32 30>, 'urgency': <byte 1>, 'x-kde-display-appname': <'Files'>}" 600000
shot 06-popup-progress
ctl dismiss
sleep 0.4

echo "== 7. stack overflow ======================"
notify "Mail" "mail-unread" "Weekly digest" "5 unread threads" "[]" "{}" 600000
notify "Chat" "message-new" "3 new messages" "Design team" "[]" "{}" 600000
notify "Updates" "system-software-update" "Updates available" "14 packages can be upgraded" "[]" "{}" 600000
notify "Calendar" "x-office-calendar" "Standup in 5 minutes" "Daily sync" "[]" "{}" 600000
notify "Music" "audio-x-generic" "Now playing" "Ambient mix" "[]" "{}" 600000
notify "System" "dialog-warning" "Backup finished" "Last night's backup succeeded" "[]" "{}" 600000
shot 07-popup-stack-overflow
ctl dismiss
sleep 0.5

echo "# locale LANG=${LANG:-unset} LC_ALL=${LC_ALL:-unset}"

echo "== 8. notification centre: existing history, clear, DND =="
ctl history show >/dev/null
sleep 0.8
shot 08-centre-existing-history
click 1157 30   # Clear (all history, no filter)
shot 09-centre-empty
ctl dnd on >/dev/null
sleep 0.5
shot 10-centre-empty-dnd
ctl dnd off >/dev/null
ctl history hide >/dev/null
sleep 0.5

echo "== 9. populated centre, grouping, search, drill-down =="
# The group key is the application name, so use the same friendly app names as
# the real-desktop reference captures (MAIL/CHAT/CALENDAR/UPDATES).  Every Mail
# body carries the keyword "Inbox" so a real typed search selects that group.
notify "Mail" "mail-unread" "Weekly digest" "Inbox · 5 unread threads" "[]" "{}" 600000
notify "Mail" "mail-unread" "Invoice 4021" "Inbox · due tomorrow" "[]" "{}" 600000
notify "Mail" "mail-unread" "Team sync" "Inbox · moved to 15:00" "[]" "{}" 600000
notify "Mail" "mail-unread" "Security alert" "Inbox · new sign-in from Firefox" "[]" "{}" 600000
notify "Chat" "message-new" "Design team" "3 new messages" "[]" "{}" 600000
notify "Chat" "message-new" "Marcus" "Can you send the report before lunch?" "[]" "{}" 600000
notify "Chat" "message-new" "Ada" "The build is green" "[]" "{}" 600000
notify "Chat" "message-new" "Ops" "Deploy finished" "[]" "{}" 600000
notify "Calendar" "x-office-calendar" "Design review" "Starts in 10 minutes · Meeting room 3" "['default', 'Open event', 'Join', 'Join call', 'snooze', 'Remind me later']" "{'urgency': <byte 1>}" 600000
notify "Calendar" "x-office-calendar" "Standup in 5 minutes" "Daily sync" "[]" "{}" 600000
notify "Updates" "system-software-update" "Updates available" "14 packages can be upgraded" "[]" "{}" 600000
ctl dismiss >/dev/null
sleep 0.5
ctl history show >/dev/null
sleep 0.8
shot 11-centre-populated
# Type into the real search field: `glassosdctl search` only sets the model
# and the panel's field stays empty (and its onChanged handler throws on the
# 0.3.5 `.trimmed()` typo), so Escape would close the panel instead of
# clearing a query.  Real text input exercises the actual interaction path.
click 1000 140
type_text Inbox
sleep 0.6
shot 12-centre-search-group-collapsed
click 900 181   # click first group header: toggle expand
shot 13-centre-group-expanded
click 1136 181  # group header gear: per-app settings drill-down
shot 14-centre-app-settings
ctl history hide >/dev/null
sleep 0.5

echo "== 10. search results, Escape clear, empty state =="
ctl history show >/dev/null
sleep 0.8
click 1000 140
type_text Marcus
shot 15-centre-search-results
key 1           # Escape clears search text while panel stays open
shot 16-centre-search-escape-cleared
ctl history hide >/dev/null
sleep 0.5
ctl history show >/dev/null
sleep 0.8
click 1000 140
type_text qqqq
shot 17-centre-search-empty
ctl history hide >/dev/null
sleep 0.5

echo "== 11. configure view: 8 categories, Back, Escape =="
ctl history show >/dev/null
sleep 0.8
click 1086 30   # Configure
shot 18-config-basic
click 850 184
shot 19-config-panel
click 850 238
shot 20-config-popups
click 850 290
shot 21-config-grouping
click 850 342
shot 22-config-privacy
click 850 394
shot 23-config-theme
click 850 446
shot 24-config-font
click 850 498
shot 25-config-apps
click 1157 30   # Back
shot 26-config-back-returns-list
click 1086 30   # reopen Configure
sleep 0.5
click 850 149   # focus a category in the config view
key 1           # Escape should return to the notification list
shot 27-config-escape-returns-list
ctl history hide >/dev/null
sleep 0.5

echo "== 12. OSD (NOT captured; known build-local defect) =="
# build-local/glassosd 0.3.5 throws
#   qrc:/qt/qml/org/glassosd/ui/qml/OsdSurface.qml:125:
#   ReferenceError: glyphSlot is not defined
# before readout.sync() runs, so the pill has no glyph/readout and was missed
# by the compositor capture in run1/run2.  No OSD screenshot is submitted as
# accepted evidence; see docs/notihub/ui-baseline.md and capture-osd.log, with
# ref-04-osd.png as the real-desktop intent reference.
ctl osd volume 65 >/dev/null
sleep 0.3
ctl osd mic mute >/dev/null
sleep 0.3
ctl osd text dialog-information "Baseline OSD probe" >/dev/null
sleep 1.4
echo "# OSD shots skipped (known defect; see docs/notihub/ui-baseline.md)"

echo "== 13. light theme =="
ctl theme light >/dev/null
ctl theme-file glass-light.json >/dev/null
sleep 0.8
notify "Thunderbird" "mail-unread" "3 new messages" "Inbox — work" "[]" "{}" 600000
shot 29-popup-light-theme
ctl dismiss >/dev/null
sleep 0.4
ctl history show >/dev/null
sleep 0.8
shot 30-centre-light-theme
ctl history hide >/dev/null
sleep 0.4
# `theme-file` with no value only prints the current setting; reset/none/default
# deletes the key.  Without this reset ThemeFile stayed glass-light.json and
# every shot from section 14 on stayed light despite `ctl theme dark`.
ctl theme-file reset >/dev/null
ctl theme dark >/dev/null
sleep 0.6

echo "== 14. accent colour =="
ctl accent '#ff7a00' >/dev/null
sleep 0.6
notify "Thunderbird" "mail-unread" "Accent test" "Orange accent on dark" "[]" "{}" 600000
shot 31-popup-accent
ctl dismiss >/dev/null
ctl accent '#3daee9' >/dev/null
sleep 0.6

echo "== 15. languages: zh_CN and system =="
ctl set Language zh_CN >/dev/null
sleep 0.9
notify "Thunderbird" "mail-unread" "3 new messages" "Inbox — work" "[]" "{}" 600000
shot 32-popup-zh-CN
ctl dismiss >/dev/null
sleep 0.4
ctl history show >/dev/null
sleep 0.8
shot 33-centre-zh-CN
ctl history hide >/dev/null
sleep 0.4
ctl set Language system >/dev/null
sleep 0.9
ctl history show >/dev/null
sleep 0.8
shot 34-centre-system-zh-locale
ctl history hide >/dev/null
sleep 0.4
ctl set Language en >/dev/null
sleep 0.7

echo "== 16. history at capacity (200) via DND + 205 notifications =="
ctl history show >/dev/null
sleep 0.8
click 1157 30   # Clear history before capacity test
sleep 0.5
ctl history hide >/dev/null
sleep 0.5
ctl dnd off >/dev/null
ctl dnd on >/dev/null
sleep 0.3
BULK_OK=0
for i in $(seq 1 205); do
  if gdbus call --session --dest org.freedesktop.Notifications \
      --object-path /org/freedesktop/Notifications \
      --method org.freedesktop.Notifications.Notify \
      "Bulk" 0 "mail-unread" "Bulk message $i" "Filler body for capacity test $i" "[]" "{'x-kde-display-appname': <'Bulk'>}" 1000 >/dev/null 2>>"$WORK/notify-bulk.err"; then
    BULK_OK=$((BULK_OK + 1))
  fi
done
echo "# bulk notify ok=$BULK_OK/205"
sleep 1.0
ctl history show >/dev/null
sleep 0.8
shot 35-centre-full-200
ctl dismiss >/dev/null
ctl history hide >/dev/null
sleep 0.5
ctl dnd off >/dev/null

echo "== 17. width 320 + scale variants =="
ctl width 320 >/dev/null
ctl scale 1.25 >/dev/null
sleep 0.6
notify "Thunderbird" "mail-unread" "Narrow scale 125" "Inbox — work" "[]" "{}" 600000
shot 36-popup-narrow-scale125
ctl dismiss >/dev/null
ctl width 380 >/dev/null
ctl scale 1.5 >/dev/null
sleep 0.6
notify "Thunderbird" "mail-unread" "Scale 150" "Inbox — work" "[]" "{}" 600000
shot 37-popup-scale150
ctl dismiss >/dev/null
ctl scale 2.0 >/dev/null
sleep 0.6
notify "Thunderbird" "mail-unread" "Scale 200" "Inbox — work" "[]" "{}" 600000
shot 38-popup-scale200
ctl dismiss >/dev/null
ctl scale 0.6 >/dev/null
sleep 0.6
notify "Thunderbird" "mail-unread" "Scale 060" "Inbox — work" "[]" "{}" 600000
shot 39-popup-scale060
ctl dismiss >/dev/null
ctl scale 1.0 >/dev/null
ctl width 380 >/dev/null
sleep 0.6

echo "== 18. reference screenshots (existing real-desktop captures) =="
: > "$WORK/screenshot-sources.tsv"
for name in 01-notification 02-grouping 03-actions 04-osd 05-centre 06-busy; do
  src="$ROOT/screenshots/$name.png"
  if [ -f "$src" ]; then
    cp "$src" "$OUT/ref-$name.png"
    dims=$(identify -format '%wx%h' "$OUT/ref-$name.png" 2>/dev/null || echo unreadable)
    sha=$(sha256sum "$OUT/ref-$name.png" | cut -d' ' -f1)
    echo "# ref ref-$name.png <- screenshots/$name.png size=$dims sha256=$sha"
    printf '%s\t%s\t%s\t%s\n' "ref-$name.png" "screenshots/$name.png" "$dims" "$sha" >> "$WORK/screenshot-sources.tsv"
  else
    echo "# missing reference $src"
  fi
done

echo "== logs ==================================="
echo "--- osd.log (tail) ---"; tail -25 "$WORK/osd.log"
echo "--- kwin.log (tail) ---"; tail -8 "$WORK/kwin.log"
echo "== capture done; glassosd errors counted: $(grep -ci 'error\|TypeError\|ReferenceError' "$WORK/osd.log") =="
echo "# captured shots: $(ls "$WORK"/full/*.png 2>/dev/null | wc -l)"

cp "$WORK/osd.log" "$OUT/capture-osd.log" 2>/dev/null || true
cp "$WORK/kwin.log" "$OUT/capture-kwin.log" 2>/dev/null || true
cp "$WORK/manifest.tsv" "$OUT/capture-manifest.tsv" 2>/dev/null || true
cp "$WORK/session.log" "$OUT/capture-session.log" 2>/dev/null || true
cp "$WORK/screenshot-sources.tsv" "$OUT/screenshot-sources.tsv" 2>/dev/null || true
cp "$WORK"/full/*.png "$OUT/" 2>/dev/null || true
if [ -s "$WORK/notify-bulk.err" ]; then cp "$WORK/notify-bulk.err" "$OUT/capture-notify-bulk.err"; fi
sleep 0.3
exit 0
