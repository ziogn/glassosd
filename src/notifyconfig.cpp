/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "notifyconfig.h"

#include <QDebug>
#include <QDesktopServices>
#include <QStandardPaths>
#include <QUrl>

namespace {
const QString kUiPath = QStringLiteral("glassosd-notify-config/ui/index.html");
}

NotifyConfig::NotifyConfig(QObject *parent)
    : QObject(parent)
{
    refresh();
}

void NotifyConfig::refresh()
{
    const QString found = QStandardPaths::locate(QStandardPaths::GenericDataLocation,
                                                  kUiPath);
    if (found == m_path) {
        return;
    }
    m_path = found;
    Q_EMIT changed();
}

bool NotifyConfig::open()
{
    refresh();
    if (m_path.isEmpty()) {
        qWarning("glassosd: glassosd-notify-config is not installed; cannot open its UI");
        return false;
    }
    if (!QDesktopServices::openUrl(QUrl::fromLocalFile(m_path))) {
        qWarning("glassosd: could not open %s in the browser", qUtf8Printable(m_path));
        return false;
    }
    return true;
}
