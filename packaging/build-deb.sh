#!/bin/sh
# Build notihub and notihub-notify-config .deb packages.
# Usage: packaging/build-deb.sh [--no-build] [--outdir DIR] [--version X]
set -eu

root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
outdir="$root/dist"
version="1.0.0"
build=1

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) build=0 ;;
        --outdir) shift; outdir="${1:?--outdir needs a path}" ;;
        --version) shift; version="${1:?--version needs a value}" ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

if [ "$build" = 1 ]; then
    (cd "$root" && cargo build --release --locked -p notihub-daemon -p notihub-cli)
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT INT TERM
mkdir -p "$outdir"
outdir="$(CDPATH= cd -- "$outdir" && pwd)"

# ---- main package ----
main="$work/notihub"
"$root/packaging/stage.sh" /usr "$main" "$version"

mkdir -p "$main/DEBIAN"
cat > "$main/DEBIAN/control" <<EOF
Package: notihub
Version: $version
Architecture: amd64
Maintainer: notiHub contributors <notihub@users.noreply.github.com>
Installed-Size: $(du -sk "$main" | cut -f1)
Section: x11
Priority: optional
Depends: libc6 (>= 2.36)
Recommends: notihub-notify-config, xdg-desktop-portal, wireplumber, brightnessctl, network-manager
Suggests: playerctl, libnotify-bin, libcanberra0, systemd, power-profiles-daemon, rfkill
Conflicts: glassosd, glassosd-notify-config
Replaces: glassosd, glassosd-notify-config
Description: notification daemon, OSD and notification centre for Wayland
 A unified notification daemon, on-screen display, notification centre and
 control panel for Wayland compositors implementing wlr-layer-shell.
 .
 It implements org.freedesktop.Notifications, the KDE extensions, the XDG
 desktop portal notification backend and the org.notihub.Daemon control
 interface, with persistent history, do-not-disturb, per-app rules, themes
 and bilingual English / Simplified Chinese UI.
EOF

cat > "$main/usr/share/doc/notihub/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: notiHub
Source: https://github.com/ziogn/notiHub
Comment: The packaging metadata declares Replaces/Conflicts with the legacy
 glassosd packages so the old and new notification daemons cannot be
 installed side by side.

Files: *
Copyright: 2026 notiHub contributors
License: GPL-2.0-or-later

Files: usr/share/notihub/themes/*
Copyright: 2026 notiHub contributors
License: CC0-1.0

Files: debian/*
Copyright: 2026 notiHub contributors
License: GPL-2.0-or-later
EOF

find "$main" -type f ! -path '*/DEBIAN/*' -printf '%P\0' | sort -z | \
    (cd "$main" && xargs -0 md5sum) > "$main/DEBIAN/md5sums"
chmod 644 "$main/DEBIAN/control" "$main/DEBIAN/md5sums"

main_deb="$outdir/notihub_${version}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$main" "$main_deb" >/dev/null

# ---- extension package: only /etc/xdg/notihubrc ----
ext="$work/notihub-notify-config"
install -Dm644 "$root/packaging/notihub/notihubrc" "$ext/etc/xdg/notihubrc"
install -d "$ext/DEBIAN" "$ext/usr/share/doc/notihub-notify-config"
cat > "$ext/DEBIAN/control" <<EOF
Package: notihub-notify-config
Version: $version
Architecture: all
Maintainer: notiHub contributors <notihub@users.noreply.github.com>
Installed-Size: $(du -sk "$ext" | cut -f1)
Section: misc
Priority: optional
Depends: notihub (>= $version)
Conflicts: glassosd-notify-config
Replaces: glassosd-notify-config
Recommends: notihub
Description: system-wide notification preset for notiHub
 Ships /etc/xdg/notihubrc with the 20 default notification and placement
 keys (Language and DoNotDisturb are deliberately not set). A user's
 ~/.config/notihubrc takes precedence. Contains no themes.
EOF
echo "/etc/xdg/notihubrc" > "$ext/DEBIAN/conffiles"
cat > "$ext/usr/share/doc/notihub-notify-config/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: notiHub
Source: https://github.com/ziogn/notiHub

Files: *
Copyright: 2026 notiHub contributors
License: GPL-2.0-or-later
EOF
find "$ext" -type f ! -path '*/DEBIAN/*' -printf '%P\0' | sort -z | \
    (cd "$ext" && xargs -0 md5sum) > "$ext/DEBIAN/md5sums"
chmod 644 "$ext/DEBIAN/control" "$ext/DEBIAN/md5sums" "$ext/DEBIAN/conffiles"

ext_deb="$outdir/notihub-notify-config_${version}_all.deb"
dpkg-deb --root-owner-group -Zxz --build "$ext" "$ext_deb" >/dev/null

echo "$main_deb"
echo "$ext_deb"
