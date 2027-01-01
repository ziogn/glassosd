#!/bin/bash
# Smoke-test an installed notiHub as a regular (non-root) user.
# Starts a private session bus, a headless sway compositor and the daemon,
# then sends one notification through org.freedesktop.Notifications.
set -euo pipefail

if [ "$(id -u)" -eq 0 ]; then
    echo "smoke.sh must run as a non-root user (sway refuses to run as root)" >&2
    exit 2
fi

noti_pid=""
sway_pid=""
bus_pid=""
work="$(mktemp -d)"
export HOME="${HOME:-$work/home}"
export XDG_RUNTIME_DIR="$work/run"
export XDG_CONFIG_HOME="$HOME/.config"
export XDG_DATA_HOME="$HOME/.local/share"
export XDG_CACHE_HOME="$HOME/.cache"
export XDG_STATE_HOME="$HOME/.local/state"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
chmod 700 "$XDG_RUNTIME_DIR"

cleanup() {
    status=$?
    if [ -n "$noti_pid" ]; then kill "$noti_pid" 2>/dev/null || true; wait "$noti_pid" 2>/dev/null || true; fi
    if [ -n "$sway_pid" ]; then kill "$sway_pid" 2>/dev/null || true; wait "$sway_pid" 2>/dev/null || true; fi
    if [ -n "$bus_pid" ]; then kill "$bus_pid" 2>/dev/null || true; fi
    if [ "$status" -ne 0 ]; then
        echo "---- smoke logs ----" >&2
        for f in "$work/bus.log" "$work/sway.log" "$work/notihub.log"; do
            [ -f "$f" ] && { echo "== $f" >&2; tail -40 "$f" >&2; }
        done
    fi
    rm -rf "$work"
    exit "$status"
}
trap cleanup EXIT INT TERM

cat > "$work/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path=$XDG_RUNTIME_DIR/bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
dbus-daemon --config-file="$work/bus.conf" --fork --print-pid=1 > "$work/bus.pid" 2> "$work/bus.log"
bus_pid="$(cat "$work/bus.pid")"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
busctl --user --auto-start=false status org.freedesktop.DBus >/dev/null

cat > "$work/sway.conf" <<'EOF'
output HEADLESS-1 resolution 1280x800
EOF
env WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1 \
    WLR_RENDERER=pixman sway -c "$work/sway.conf" > "$work/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 1 100); do
    sock="$(ls "$XDG_RUNTIME_DIR"/wayland-* 2>/dev/null | head -1 || true)"
    [ -n "$sock" ] && break
    kill -0 "$sway_pid" 2>/dev/null || { echo "sway exited before creating a Wayland socket" >&2; exit 1; }
    sleep 0.1
done
sock="$(ls "$XDG_RUNTIME_DIR"/wayland-* 2>/dev/null | head -1 || true)"
[ -n "$sock" ] || { echo "no Wayland socket in $XDG_RUNTIME_DIR" >&2; exit 1; }
export WAYLAND_DISPLAY="$(basename "$sock")"

notihub > "$work/notihub.log" 2>&1 &
noti_pid=$!
ready=0
for _ in $(seq 1 100); do
    if busctl --user --auto-start=false status org.freedesktop.Notifications >/dev/null 2>&1; then ready=1; break; fi
    kill -0 "$noti_pid" 2>/dev/null || { echo "notihub exited before claiming org.freedesktop.Notifications" >&2; exit 1; }
    sleep 0.2
done
[ "$ready" -eq 1 ] || { echo "timed out waiting for org.freedesktop.Notifications" >&2; exit 1; }

reply="$(gdbus call --session \
    --dest org.freedesktop.Notifications \
    --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify \
    "notihub-ci" 0 "" "notiHub CI" "first notification" "[]" "{}" 5000)"
echo "notify reply: $reply"
case "$reply" in
    *uint32*|*" 1,"*|*", 1"*) ;;
    *) echo "unexpected Notify reply: $reply" >&2; exit 1 ;;
esac
sleep 0.5
kill -0 "$noti_pid" 2>/dev/null || { echo "notihub died after the first notification" >&2; exit 1; }
echo "SMOKE OK: notihub accepted the first notification on a headless Wayland session"
