#!/bin/bash
# Minimal Debian-family CI: unit tests, .deb build, install, headless smoke,
# uninstall. Run as root inside a clean Debian 12 / Ubuntu 24.04 container.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
SECONDS=0

echo 'APT::Sandbox::User "root";' > /etc/apt/apt.conf.d/99root
apt-get update -qq
apt-get install -y --no-install-recommends \
    ca-certificates curl build-essential pkg-config gzip xz-utils \
    libxkbcommon-dev libwayland-dev \
    dbus dbus-x11 sway fonts-dejavu-core libnotify-bin libglib2.0-bin util-linux passwd

# iced 0.14 requires Rust 1.88 and zbus 5.19 requires 1.87; the distro
# toolchains in Debian 12 / Ubuntu 24.04 are older, so always use rustup.
export RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-toolchain 1.88.0
export PATH="$CARGO_HOME/bin:$PATH"
rustc --version
cargo --version

t=$SECONDS
cargo test --locked --workspace
echo "CI_TIMING unit_tests=$((SECONDS - t))s"

t=$SECONDS
packaging/build-deb.sh
echo "CI_TIMING deb_build=$((SECONDS - t))s"

main_deb="$(realpath "$(ls dist/notihub_*_amd64.deb | head -1)")"
ext_deb="$(realpath "$(ls dist/notihub-notify-config_*_all.deb | head -1)")"
[ -f "$main_deb" ] && [ -f "$ext_deb" ]

contents="$(dpkg-deb -c "$main_deb")"
for path in \
    ./usr/bin/notihub ./usr/bin/notihubctl ./usr/bin/notihub-setup \
    ./usr/lib/systemd/user/notihub.service \
    ./usr/share/dbus-1/services/org.freedesktop.Notifications.service \
    ./usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service \
    ./usr/share/xdg-desktop-portal/portals/notihub.portal \
    ./usr/share/man/man1/notihub.1.gz ./usr/share/man/man1/notihubctl.1.gz \
    ./usr/share/man/man5/notihubrc.5.gz \
    ./usr/share/notihub/themes/ ./usr/share/notihub/locale/en/LC_MESSAGES/notihub.po \
    ./usr/share/notihub/locale/zh_CN/LC_MESSAGES/notihub.po; do
    echo "$contents" | grep -qF "$path" || { echo "main package missing $path" >&2; exit 1; }
done
if echo "$contents" | grep -qF './etc/xdg/notihubrc'; then
    echo "main package must not ship /etc/xdg/notihubrc" >&2
    exit 1
fi
ext_contents="$(dpkg-deb -c "$ext_deb")"
echo "$ext_contents" | grep -qF './etc/xdg/notihubrc'
if echo "$ext_contents" | grep -qF 'themes'; then
    echo "extension package must not contain themes" >&2
    exit 1
fi

# R6 replacement upgrade fixture: build and install a minimal legacy glassosd
# package (same package/file names as the old C++ build), then install notihub
# over it and require apt/dpkg to remove the conflicting old package.
legacy="/tmp/legacy-glassosd"
rm -rf "$legacy"
mkdir -p "$legacy/DEBIAN" "$legacy/usr/bin" "$legacy/usr/lib/systemd/user" \
    "$legacy/usr/share/dbus-1/services" "$legacy/etc/xdg"
printf '#!/bin/sh\necho "glassosd 0.3.5"\n' > "$legacy/usr/bin/glassosd"
chmod 755 "$legacy/usr/bin/glassosd"
printf '[Unit]\nDescription=Legacy glassosd\n[Service]\nExecStart=/usr/bin/glassosd\n' \
    > "$legacy/usr/lib/systemd/user/glassosd.service"
printf '[D-BUS Service]\nName=org.freedesktop.Notifications\nExec=/usr/bin/glassosd\n' \
    > "$legacy/usr/share/dbus-1/services/org.freedesktop.Notifications.service"
printf '[Notifications]\nLimit=5\n' > "$legacy/etc/xdg/glassosdrc"
echo /etc/xdg/glassosdrc > "$legacy/DEBIAN/conffiles"
cat > "$legacy/DEBIAN/control" <<'EOF'
Package: glassosd
Version: 0.3.5-1
Architecture: amd64
Maintainer: Legacy fixture <legacy@example.invalid>
Description: Legacy glassosd replacement-test fixture
EOF
dpkg-deb --root-owner-group --build "$legacy" /tmp/glassosd_0.3.5-1_amd64.deb >/dev/null
apt-get install -y --no-install-recommends /tmp/glassosd_0.3.5-1_amd64.deb
dpkg-query -W glassosd >/dev/null

t=$SECONDS
apt-get install -y --no-install-recommends "$main_deb" "$ext_deb"
echo "CI_TIMING deb_install=$((SECONDS - t))s"

if dpkg-query -W -f='${Status}' glassosd 2>/dev/null | grep -q 'install ok installed'; then
    echo "legacy glassosd package is still installed after installing notihub" >&2
    exit 1
fi
! test -e /usr/lib/systemd/user/glassosd.service
grep -q '/usr/bin/notihub' /usr/share/dbus-1/services/org.freedesktop.Notifications.service

pkg_version="$(dpkg-query -W -f='${Version}' notihub)"
echo "package version: $pkg_version"
notihub --version
notihub --version | grep -qF "1.0.0"
[ -f /etc/xdg/notihubrc ]

id smoke >/dev/null 2>&1 || useradd -m smoke
mkdir -p /home/smoke/.config /home/smoke/.local/share/glassosd
printf '# legacy user config kept across migration and uninstall\n[Notifications]\nLimit=9\n' \
    > /home/smoke/.config/glassosdrc
printf '[{"app":"legacy-app","at":"2026-12-31T10:00:00Z","body":"legacy body","desktopEntry":"","icon":"legacy-icon","id":7,"summary":"legacy summary","urgency":1}]\n' \
    > /home/smoke/.local/share/glassosd/history.json
chown -R smoke:smoke /home/smoke

t=$SECONDS
runuser -u smoke -- bash "$PWD/packaging/smoke.sh"
echo "CI_TIMING smoke=$((SECONDS - t))s"

# KPI-5 / REQ-04: first start from the old data directory migrates the user
# files byte-for-byte and leaves the old files in place.
test -f /home/smoke/.config/notihubrc
cmp /home/smoke/.config/glassosdrc /home/smoke/.config/notihubrc
test -f /home/smoke/.local/share/notihub/history.json
cmp /home/smoke/.local/share/glassosd/history.json /home/smoke/.local/share/notihub/history.json
test -f /home/smoke/.config/glassosdrc
test -f /home/smoke/.local/share/glassosd/history.json

t=$SECONDS
apt-get purge -y notihub notihub-notify-config
echo "CI_TIMING deb_uninstall=$((SECONDS - t))s"
! test -e /usr/bin/notihub
! test -e /usr/bin/notihubctl
! test -e /usr/bin/notihub-setup
! test -e /etc/xdg/notihubrc
test -f /home/smoke/.config/notihubrc
test -f /home/smoke/.local/share/notihub/history.json
echo "CI_DEBIAN_TOTAL_SECONDS=$SECONDS"
echo "CI OK"
