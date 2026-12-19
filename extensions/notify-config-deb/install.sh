#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 glassosd contributors
# SPDX-License-Identifier: GPL-2.0-or-later
set -euo pipefail

PACKAGE="glassosd-notify-config"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT_PATH="${SCRIPT_DIR}/$(basename -- "${BASH_SOURCE[0]}")"
CONFIG_PATH="/etc/xdg/glassosdrc"
UI_PATH="/usr/share/glassosd-notify-config/ui/index.html"

if [ "${EUID:-$(id -u)}" -ne 0 ]; then
  echo "error: 需要 root 权限，请改用: sudo ${SCRIPT_PATH}" >&2
  exit 1
fi

cd -- "$SCRIPT_DIR"

if [ ! -f debian/changelog ]; then
  echo "error: 未找到 $SCRIPT_DIR/debian/changelog" >&2
  exit 1
fi

if command -v dpkg-parsechangelog >/dev/null 2>&1; then
  VERSION="$(dpkg-parsechangelog -l debian/changelog -S Version)"
else
  VERSION="$(sed -n '1s/^[^(]*(\([^)]*\)).*/\1/p' debian/changelog)"
fi
if [ -z "$VERSION" ]; then
  echo "error: 无法从 debian/changelog 读取版本" >&2
  exit 1
fi

DEB="$SCRIPT_DIR/../${PACKAGE}_${VERSION}_all.deb"

if [ ! -f "$DEB" ]; then
  if ! command -v dpkg-buildpackage >/dev/null 2>&1; then
    echo "error: 缺少 dpkg-buildpackage，请先安装 dpkg-dev" >&2
    exit 1
  fi
  echo "==> 构建 ${PACKAGE} ${VERSION}"
  dpkg-buildpackage -us -uc -b
  if [ ! -f "$DEB" ]; then
    echo "error: 构建结束但未找到 $DEB" >&2
    exit 1
  fi
fi

if ! command -v apt-get >/dev/null 2>&1; then
  echo "error: 缺少 apt-get" >&2
  exit 1
fi

echo "==> 安装 $DEB"
apt-get install -y --no-install-recommends "$DEB"

if [ ! -f "$CONFIG_PATH" ] || [ ! -f "$UI_PATH" ]; then
  echo "error: 安装命令已结束，但未找到 $CONFIG_PATH 或 $UI_PATH" >&2
  exit 1
fi

echo "已安装 ${PACKAGE} ${VERSION}"
echo "配置: $CONFIG_PATH"
echo "界面: $UI_PATH"
