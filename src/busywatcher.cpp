/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "busywatcher.h"

#include <QDBusConnection>
#include <QDBusError>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDateTime>

namespace
{
constexpr auto kService = "org.freedesktop.PowerManagement";
constexpr auto kPath = "/org/freedesktop/PowerManagement/Inhibit";
constexpr auto kIface = "org.freedesktop.PowerManagement.Inhibit";
constexpr int kTimeoutMs = 1000;
constexpr qint64 kFailureLogIntervalMs = 30000;
} // namespace

BusyWatcher::BusyWatcher(QObject *parent)
    : QObject(parent)
{
    /* Change-signalled, so nothing here polls. Neither signal queries the bus
       until setEnabled(true): construction happens before the config value is
       applied, and QuietWhileBusy is off by default. */
    QDBusConnection::sessionBus().connect(QString::fromLatin1(kService),
                                          QString::fromLatin1(kPath),
                                          QString::fromLatin1(kIface),
                                          QStringLiteral("HasInhibitChanged"),
                                          this,
                                          SLOT(refresh()));
    /* Track the service appearing or leaving so a daemon that starts after us
       (or is restarted) is picked up instead of staying stuck uninhibited. */
    QDBusConnection::sessionBus().connect(QStringLiteral("org.freedesktop.DBus"),
                                          QStringLiteral("/org/freedesktop/DBus"),
                                          QStringLiteral("org.freedesktop.DBus"),
                                          QStringLiteral("NameOwnerChanged"),
                                          QStringLiteral("sss"),
                                          this,
                                          SLOT(onNameOwnerChanged(QString,QString,QString)));
}

void BusyWatcher::setEnabled(bool on)
{
    if (m_enabled == on) {
        return;
    }
    m_enabled = on;
    if (on) {
        /* Pick up the current state now that the feature is on. */
        refresh();
    } else {
        /* Invalidate any in-flight query so switching off never flips state,
           and drop the stale busy flag so re-enabling does not mute on an
           inhibition that ended while the feature was off. */
        ++m_refreshSeq;
        m_busy = false;
    }
    /* Turning it off has to lift the quiet immediately, or a session that was
       busy when the setting changed stays silent with nothing explaining it. */
    Q_EMIT changed(m_enabled && m_busy);
}

void BusyWatcher::refresh()
{
    if (!m_enabled) {
        return;
    }
    /* Asynchronous and bounded: the constructor must not wait on a service
       that may never answer, and the initial state is simply not inhibited. */
    const quint64 seq = ++m_refreshSeq;
    QDBusMessage call = QDBusMessage::createMethodCall(QString::fromLatin1(kService),
                                                       QString::fromLatin1(kPath),
                                                       QString::fromLatin1(kIface),
                                                       QStringLiteral("HasInhibit"));
    auto *watcher = new QDBusPendingCallWatcher(
        QDBusConnection::sessionBus().asyncCall(call, kTimeoutMs), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, seq](QDBusPendingCallWatcher *w) {
                const QDBusPendingReply<bool> reply = *w;
                w->deleteLater();
                if (seq != m_refreshSeq || !m_enabled) {
                    return;
                }
                if (!reply.isError()) {
                    m_suppressedFailures = 0;
                    setBusy(reply.value());
                } else {
                    /* A failed query is not evidence of inhibition; staying
                       busy would mute notifications forever. */
                    setBusy(false);
                    logFailureLimited(reply.error());
                }
            });
}

void BusyWatcher::onNameOwnerChanged(const QString &name, const QString &oldOwner,
                                     const QString &newOwner)
{
    Q_UNUSED(oldOwner);
    if (name != QLatin1String(kService) || !m_enabled) {
        return;
    }
    if (newOwner.isEmpty()) {
        /* The service went away: whatever it was inhibiting is gone too. */
        ++m_refreshSeq;
        setBusy(false);
    } else {
        refresh();
    }
}

void BusyWatcher::logFailureLimited(const QDBusError &error)
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (m_lastFailureLogMs != 0 && now - m_lastFailureLogMs < kFailureLogIntervalMs) {
        ++m_suppressedFailures;
        return;
    }
    if (error.type() == QDBusError::ServiceUnknown) {
        qInfo("glassosd: no power-management inhibit service; "
              "quiet-while-busy will do nothing");
    } else {
        qWarning("glassosd: BusyWatcher HasInhibit query failed: %s",
                 qPrintable(error.message()));
    }
    if (m_suppressedFailures > 0) {
        qInfo("glassosd: BusyWatcher suppressed %d similar failure log(s)",
              m_suppressedFailures);
    }
    m_lastFailureLogMs = now;
    m_suppressedFailures = 0;
}

void BusyWatcher::setBusy(bool busy)
{
    if (m_busy == busy) {
        return;
    }
    m_busy = busy;
    Q_EMIT changed(m_enabled && m_busy);
}
