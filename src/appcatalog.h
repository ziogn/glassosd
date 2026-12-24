/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    Enumerates the applications and system services offered on the
    "Application management" page of the notification configuration view.

    Applications come from the XDG desktop-entry directories: a visible
    Type=Application entry is an application. Entries marked NoDisplay=true
    are components without a menu presence (status notifiers, daemons) and
    are listed as system services instead. Hidden=true means the entry was
    deleted and is ignored. Running systemd user services that are not
    already represented by a desktop entry are appended to the service list.

    Entries are maps with:
      name   - display name, used as the appname matched by notification rules
      id     - stable identifier (desktop-entry id or systemd unit name)
      detail - secondary line shown under the name
      icon   - the desktop entry's Icon= value, empty when absent
      iconSource - resolved image:// URL for applications, empty when no icon
                   could be resolved; services carry only icon
*/
#pragma once

#include <QList>
#include <QObject>
#include <QQmlEngine>
#include <QTimer>
#include <QVariantList>

class QProcess;

class AppCatalog : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QVariantList applications READ applications NOTIFY changed)
    Q_PROPERTY(QVariantList services READ services NOTIFY changed)
    Q_PROPERTY(bool refreshing READ refreshing NOTIFY refreshingChanged)

public:
    explicit AppCatalog(QObject *parent = nullptr);

    QVariantList applications() const { return m_applications; }
    QVariantList services() const { return m_services; }
    bool refreshing() const { return m_refreshing; }

    /* Rescan the desktop-entry directories and, asynchronously, the user's
       running systemd services. Safe to call whenever the page is opened. */
    Q_INVOKABLE void reload();

    /* Testable building blocks, also used by reload(). */
    struct Lists {
        QVariantList applications;
        QVariantList services;
    };
    static Lists scanDesktopDirs(const QStringList &dirs);
    static QVariantList parseSystemctlUnits(const QString &output);

Q_SIGNALS:
    void changed();
    void refreshingChanged();

private:
    void setRefreshing(bool refreshing);
    void finishSystemdScan(QProcess *process);
    void applyDesktopLists(const Lists &lists);
    void rebuildServices();

    QVariantList m_applications;
    QVariantList m_services;
    QVariantList m_desktopServices;
    QVariantList m_systemdUnits;
    /* Incremented by each reload(); a desktop scan result is applied only when
       it belongs to the newest reload, so a slow earlier scan cannot overwrite
       a later one. */
    quint64 m_scanSeq = 0;
    bool m_refreshing = false;
    QProcess *m_systemctl = nullptr;
    QTimer m_systemctlTimeout;
};
