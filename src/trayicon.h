/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    System tray entry: a persistent way into the notification centre, and a
    visible indicator of Do Not Disturb.

    Until now the centre was reachable only by Meta+N — discoverable if you
    remember it, invisible if you do not.
*/
#pragma once

#include "historymodel.h"
#include "notificationmodel.h"

#include <KConfigWatcher>
#include <KSharedConfig>

#include <QObject>

class KStatusNotifierItem;

class TrayIcon : public QObject
{
    Q_OBJECT
public:
    TrayIcon(NotificationModel *notifications, HistoryModel *history, QObject *parent = nullptr);

    /* Re-read the cached TrayBadge setting and refresh the tray if it changed.
       Called by our own KConfigWatcher; main.cpp may also call it after it has
       reparsed the config. */
    void reloadAppearance();

private:
    void refresh();
    bool readTrayBadge() const;

    KSharedConfig::Ptr m_config;
    KConfigWatcher::Ptr m_watcher;
    bool m_badge = true;

    KStatusNotifierItem *m_item = nullptr;
    NotificationModel *m_notifications;
    HistoryModel *m_history;
};
