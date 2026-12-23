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
    /* Change-signalled, so nothing here polls. */
    QDBusConnection::sessionBus().connect(QString::fromLatin1(kService),
                                          QString::fromLatin1(kPath),
                                          QString::fromLatin1(kIface),
                                          QStringLiteral("HasInhibitChanged"),
                                          this,
                                          SLOT(refresh()));
    refresh();
}

void BusyWatcher::setEnabled(bool on)
{
    if (m_enabled == on) {
        return;
    }
    m_enabled = on;
    /* Turning it off has to lift the quiet immediately, or a session that was
       busy when the setting changed stays silent with nothing explaining it. */
    Q_EMIT changed(m_enabled && m_busy);
}

void BusyWatcher::refresh()
{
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
                if (seq != m_refreshSeq) {
                    return;
                }
                if (!reply.isError()) {
                    m_suppressedFailures = 0;
                    setBusy(reply.value());
                } else {
                    logFailureLimited(reply.error());
                }
            });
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
