#!/bin/sh
# Stage the installed notiHub files into a directory.
# Usage: packaging/stage.sh <prefix> <stage-root> [version]
# Expects release binaries in target/release (override with NOTIHUB_BIN_DIR).
set -eu

prefix="${1:?usage: stage.sh <prefix> <stage-root> [version]}"
stage="${2:?usage: stage.sh <prefix> <stage-root> [version]}"
version="${3:-1.0.0}"
root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
bindir="${NOTIHUB_BIN_DIR:-$root/target/release}"

for bin in notihub notihubctl notihub-setup; do
    test -x "$bindir/$bin" || { echo "missing release binary: $bindir/$bin" >&2; exit 1; }
    install -Dm755 "$bindir/$bin" "$stage$prefix/bin/$bin"
done

install -Dm644 "$root/packaging/notihub/notihub.service" "$stage$prefix/lib/systemd/user/notihub.service"
install -Dm644 "$root/packaging/notihub/org.freedesktop.Notifications.service" "$stage$prefix/share/dbus-1/services/org.freedesktop.Notifications.service"
install -Dm644 "$root/packaging/notihub/org.freedesktop.impl.portal.desktop.notihub.service" "$stage$prefix/share/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service"
install -Dm644 "$root/packaging/notihub/notihub.portal" "$stage$prefix/share/xdg-desktop-portal/portals/notihub.portal"

for page in notihub.1 notihubctl.1; do
    install -Dm644 "$root/man/$page" "$stage$prefix/share/man/man1/$page"
    gzip -9n "$stage$prefix/share/man/man1/$page"
done
install -Dm644 "$root/man/notihubrc.5" "$stage$prefix/share/man/man5/notihubrc.5"
gzip -9n "$stage$prefix/share/man/man5/notihubrc.5"

for theme in "$root"/themes/*.json; do
    install -Dm644 "$theme" "$stage$prefix/share/notihub/themes/$(basename -- "$theme")"
done

# Ship the en/zh_CN translation catalogs under the new product name. The
# embedded legacy catalog is re-branded at build time; the installed copies
# are rewritten the same way so no old command names appear in the package.
for lang in en zh_CN; do
    src="$root/po/$lang/notihub.po"
    test -f "$src"
    dst="$stage$prefix/share/notihub/locale/$lang/LC_MESSAGES/notihub.po"
    install -d "$(dirname -- "$dst")"
    sed -e 's/glassosdctl/notihubctl/g' \
        -e 's/glassosd-setup/notihub-setup/g' \
        -e 's/glassosd-notify-config/notihub-notify-config/g' \
        -e 's/glassosd\.service/notihub.service/g' \
        -e 's/glassosd\.portal/notihub.portal/g' \
        -e 's/glassosdrc/notihubrc/g' \
        -e 's#glassosd/#notihub/#g' \
        -e 's/glassosd-/notihub-/g' \
        -e 's/org\.glassosd/org.notihub/g' \
        -e 's/GLASSOSD_/NOTIHUB_/g' \
        -e 's/Glassosd/notiHub/g' \
        -e 's/glassosd/notiHub/g' "$src" > "$dst"
    chmod 644 "$dst"
done

docdir="$stage$prefix/share/doc/notihub"
install -d "$docdir"
install -m644 "$root/LICENSE" "$docdir/LICENSE"
install -m644 "$root/LICENSES/GPL-2.0-or-later.txt" "$docdir/LICENSE.GPL-2.0-or-later"
install -m644 "$root/LICENSES/CC0-1.0.txt" "$docdir/LICENSE.CC0-1.0"
if [ -f "$root/LICENSES/MIT.txt" ]; then install -m644 "$root/LICENSES/MIT.txt" "$docdir/LICENSE.MIT"; fi
if [ -f "$root/docs/notihub/USER-GUIDE.md" ]; then install -m644 "$root/docs/notihub/USER-GUIDE.md" "$docdir/README.md"; else install -m644 "$root/README.md" "$docdir/README.md"; fi
if [ -f "$root/docs/notihub/USER-GUIDE.zh-CN.md" ]; then install -m644 "$root/docs/notihub/USER-GUIDE.zh-CN.md" "$docdir/README.zh-CN.md"; else install -m644 "$root/README.zh-CN.md" "$docdir/README.zh-CN.md"; fi
if [ -f "$root/docs/notihub/MIGRATION.md" ]; then install -m644 "$root/docs/notihub/MIGRATION.md" "$docdir/MIGRATION.md"; fi
if [ -f "$root/docs/notihub/MIGRATION.zh-CN.md" ]; then install -m644 "$root/docs/notihub/MIGRATION.zh-CN.md" "$docdir/MIGRATION.zh-CN.md"; fi
if [ -f "$root/docs/notihub/CHANGELOG.md" ]; then install -m644 "$root/docs/notihub/CHANGELOG.md" "$docdir/CHANGELOG.md"; fi

if [ -f "$root/tools/demo-notifications.sh" ]; then
    install -Dm755 "$root/tools/demo-notifications.sh" "$stage$prefix/share/notihub/demo-notifications.sh"
fi
