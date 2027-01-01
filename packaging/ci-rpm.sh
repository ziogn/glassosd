#!/bin/bash
# Fedora-family CI: build .rpm packages from a clean checkout, install them,
# run the headless smoke test and remove them again.
# Run as root inside a clean Fedora 42+ / Rawhide container.
set -euo pipefail
SECONDS=0

dnf install -y --setopt=install_weak_deps=False \
    rpm-build rpmdevtools cargo rust gcc gzip tar \
    libxkbcommon-devel wayland-devel \
    systemd-rpm-macros systemd dbus-daemon dbus-tools glib2 \
    sway dejavu-sans-fonts fontconfig util-linux passwd which findutils libcap

# Fedora ships sway with file capabilities; containers without CAP_SYS_NICE
# cannot exec it as a regular user (sway refuses root), so drop the xattr.
setcap -r /usr/bin/sway 2>/dev/null || true

rustc --version
cargo --version

version="1.0.0"
name="notihub"
work="/tmp/notihub-rpmbuild"
rm -rf "$work"
mkdir -p "$work"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS,SRPM}
tar --exclude='./target' --exclude='./dist' --exclude='./build' --exclude='./build-local' \
    --exclude='./.git' --exclude='./.srpm-src' --exclude='./.srpm-top' \
    --exclude='./prototype' \
    --transform "s,^\\./,${name}-${version}/," -czf "$work/SOURCES/${name}-${version}.tar.gz" .

t=$SECONDS
rpmbuild -bb packaging/notihub.spec \
    --define "_topdir $work" \
    --define "_sourcedir $work/SOURCES"
echo "CI_TIMING rpm_build=$((SECONDS - t))s"

mkdir -p dist
rm -f dist/*.rpm
cp "$work"/RPMS/*/notihub-${version}-*.rpm dist/
cp "$work"/RPMS/*/notihub-notify-config-${version}-*.rpm dist/

main_rpm="$(realpath "$(ls dist/notihub-${version}-*.rpm | head -1)")"
ext_rpm="$(realpath "$(ls dist/notihub-notify-config-${version}-*.rpm | head -1)")"
rpm_files="$(rpm -qlp "$main_rpm")"
for path in \
    /usr/bin/notihub /usr/bin/notihubctl /usr/bin/notihub-setup \
    /usr/lib/systemd/user/notihub.service \
    /usr/share/dbus-1/services/org.freedesktop.Notifications.service \
    /usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service \
    /usr/share/xdg-desktop-portal/portals/notihub.portal \
    /usr/share/man/man1/notihub.1.gz /usr/share/man/man1/notihubctl.1.gz \
    /usr/share/man/man5/notihubrc.5.gz \
    /usr/share/notihub/themes/ /usr/share/notihub/locale/en/LC_MESSAGES/notihub.po \
    /usr/share/notihub/locale/zh_CN/LC_MESSAGES/notihub.po; do
    echo "$rpm_files" | grep -qF "$path" || { echo "main rpm missing $path" >&2; exit 1; }
done
if echo "$rpm_files" | grep -qF '/etc/xdg/notihubrc'; then
    echo "main rpm must not ship /etc/xdg/notihubrc" >&2
    exit 1
fi
ext_files="$(rpm -qlp "$ext_rpm")"
echo "$ext_files" | grep -qF '/etc/xdg/notihubrc'
if echo "$ext_files" | grep -qF 'themes'; then
    echo "extension rpm must not contain themes" >&2
    exit 1
fi

# R6 replacement upgrade fixture: build and install a minimal legacy glassosd
# package (same package/file names as the old C++ build), then install notihub
# over it and require dnf/rpm to obsolete the old package.
legacy_top="/tmp/legacy-glassosd-rpm"
rm -rf "$legacy_top"
mkdir -p "$legacy_top/BUILD" "$legacy_top/RPMS" "$legacy_top/SOURCES" "$legacy_top/SPECS"
cat > "$legacy_top/SPECS/glassosd.spec" <<'EOF'
Name: glassosd
Version: 0.3.5
Release: 1
Summary: Legacy glassosd replacement-test fixture
License: GPL-2.0-or-later
BuildArch: x86_64
%description
Minimal legacy fixture used to test the glassosd -> notihub package replacement.
%install
mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/lib/systemd/user \
    %{buildroot}/usr/share/dbus-1/services %{buildroot}/etc/xdg
printf '#!/bin/sh\necho "glassosd 0.3.5"\n' > %{buildroot}/usr/bin/glassosd
chmod 755 %{buildroot}/usr/bin/glassosd
printf '[Unit]\nDescription=Legacy glassosd\n[Service]\nExecStart=/usr/bin/glassosd\n' \
    > %{buildroot}/usr/lib/systemd/user/glassosd.service
printf '[D-BUS Service]\nName=org.freedesktop.Notifications\nExec=/usr/bin/glassosd\n' \
    > %{buildroot}/usr/share/dbus-1/services/org.freedesktop.Notifications.service
printf '[Notifications]\nLimit=5\n' > %{buildroot}/etc/xdg/glassosdrc
%files
/usr/bin/glassosd
/usr/lib/systemd/user/glassosd.service
/usr/share/dbus-1/services/org.freedesktop.Notifications.service
%config(noreplace) /etc/xdg/glassosdrc
EOF
rpmbuild -bb "$legacy_top/SPECS/glassosd.spec" --define "_topdir $legacy_top" >/dev/null
legacy_rpm="$(ls "$legacy_top"/RPMS/x86_64/glassosd-0.3.5-1*.rpm | head -1)"
dnf install -y --nogpgcheck --setopt=install_weak_deps=False "$legacy_rpm"
rpm -q glassosd >/dev/null

t=$SECONDS
dnf install -y --nogpgcheck --setopt=install_weak_deps=False "$main_rpm" "$ext_rpm"
echo "CI_TIMING rpm_install=$((SECONDS - t))s"

if rpm -q glassosd >/dev/null 2>&1; then
    echo "legacy glassosd package is still installed after installing notihub" >&2
    exit 1
fi
! test -e /usr/lib/systemd/user/glassosd.service
grep -q '/usr/bin/notihub' /usr/share/dbus-1/services/org.freedesktop.Notifications.service

rpm_version="$(rpm -q --qf '%{VERSION}' notihub)"
echo "package version: $rpm_version"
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
dnf remove -y notihub notihub-notify-config
echo "CI_TIMING rpm_uninstall=$((SECONDS - t))s"
! test -e /usr/bin/notihub
! test -e /usr/bin/notihubctl
! test -e /usr/bin/notihub-setup
! test -e /etc/xdg/notihubrc
test -f /home/smoke/.config/notihubrc
test -f /home/smoke/.local/share/notihub/history.json
echo "CI_RPM_TOTAL_SECONDS=$SECONDS"
echo "CI OK"
