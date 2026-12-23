/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "systemcontrols.h"

#include <QDebug>
#include <QProcess>
#include <QRegularExpression>
#include <QStandardPaths>

#include <functional>
#include <memory>

namespace
{
constexpr int kQueryTimeoutMs = 400;
/* Trailing-edge coalescing for slider sets: long enough to swallow a drag's
   pointer-event stream, short enough that the value lands before release feels
   detached from the result. */
constexpr int kSetCoalesceMs = 60;
/* `pactl subscribe` pushes sink/source changes; polling only exists as a
   fallback for the brightness path and for systems without pactl. */
constexpr int kPollIntervalMs = 5000;

struct PactlVolumeQuery
{
    int pending = 2;
    qreal percent = 0;
    bool volumeOk = false;
    bool muted = false;
};
} // namespace

SystemControls::SystemControls(QObject *parent)
    : QObject(parent)
{
    detect();

    /* Slow: this is the fallback. Real responsiveness comes from the
       subscription below. */
    m_poll.setInterval(kPollIntervalMs);
    connect(&m_poll, &QTimer::timeout, this, &SystemControls::refresh);

    /* A single volume keypress produces several change events in a row.
       Coalescing them keeps this to one wpctl call per burst. */
    m_debounce.setSingleShot(true);
    m_debounce.setInterval(40);
    connect(&m_debounce, &QTimer::timeout, this, &SystemControls::refreshVolume);

    m_volumeSetTimer.setSingleShot(true);
    m_volumeSetTimer.setInterval(kSetCoalesceMs);
    connect(&m_volumeSetTimer, &QTimer::timeout,
            this, &SystemControls::applyPendingVolumeSet);
    m_brightnessSetTimer.setSingleShot(true);
    m_brightnessSetTimer.setInterval(kSetCoalesceMs);
    connect(&m_brightnessSetTimer, &QTimer::timeout,
            this, &SystemControls::applyPendingBrightnessSet);

    refresh();
}

SystemControls::~SystemControls()
{
    /* The panel may be closing with a trailing set still queued. Commit it
       detached so the final slider value is not lost with the object. */
    if (m_volumeSetPending && !m_volumeTool.isEmpty()) {
        QStringList args;
        if (m_volumeTool == QLatin1String("wpctl")) {
            args << QStringLiteral("set-volume") << QStringLiteral("@DEFAULT_AUDIO_SINK@")
                 << QStringLiteral("%1%").arg(m_pendingVolumePct);
        } else {
            args << QStringLiteral("set-sink-volume") << QStringLiteral("@DEFAULT_SINK@")
                 << QStringLiteral("%1%").arg(m_pendingVolumePct);
        }
        QProcess::startDetached(m_volumeTool, args);
    }
    if (m_brightnessSetPending && !m_brightnessTool.isEmpty()) {
        QProcess::startDetached(m_brightnessTool,
                                {QStringLiteral("-q"), QStringLiteral("set"),
                                 QStringLiteral("%1%").arg(m_pendingBrightnessPct)});
    }
}

void SystemControls::detect()
{
    /* wpctl first: on a PipeWire system pactl is a compatibility shim, and
       asking the shim for a value the native tool owns is a needless hop. */
    for (const QString &t : {QStringLiteral("wpctl"), QStringLiteral("pactl")}) {
        if (!QStandardPaths::findExecutable(t).isEmpty()) {
            m_volumeTool = t;
            break;
        }
    }
    if (!QStandardPaths::findExecutable(QStringLiteral("brightnessctl")).isEmpty()) {
        m_brightnessTool = QStringLiteral("brightnessctl");
    }

    if (m_volumeTool.isEmpty()) {
        qInfo("glassosd: no wpctl or pactl — the volume widget will stay hidden");
    }
    if (m_brightnessTool.isEmpty()) {
        qInfo("glassosd: no brightnessctl — the brightness widget will stay hidden");
    }
}

void SystemControls::runQuery(const QString &program, const QStringList &args, int timeoutMs,
                              std::function<void(const QString &output, bool ok)> cb,
                              bool cancelOnClose)
{
    auto *p = new QProcess(this);
    if (cancelOnClose) {
        m_queries.insert(p);
    }
    auto handled = std::make_shared<bool>(false);
    connect(p, &QProcess::finished, this,
            [this, p, cb, handled, cancelOnClose](int exitCode, QProcess::ExitStatus status) {
                if (*handled) {
                    return;
                }
                *handled = true;
                const bool timedOut = p->property("glassosdTimedOut").toBool();
                const QString out = QString::fromUtf8(p->readAllStandardOutput()).trimmed();
                if (cancelOnClose) {
                    m_queries.remove(p);
                }
                p->deleteLater();
                cb(out, !timedOut && status == QProcess::NormalExit && exitCode == 0);
            });
    connect(p, &QProcess::errorOccurred, this,
            [this, p, cb, handled, cancelOnClose](QProcess::ProcessError err) {
                if (err != QProcess::FailedToStart || *handled) {
                    return;
                }
                *handled = true;
                if (cancelOnClose) {
                    m_queries.remove(p);
                }
                p->deleteLater();
                cb(QString(), false);
            });
    /* These are local queries. A hung audio server must not freeze the UI
       thread, and a stale reading for one tick is harmless. */
    QTimer::singleShot(timeoutMs, p, [p] {
        if (p->state() != QProcess::NotRunning) {
            p->setProperty("glassosdTimedOut", true);
            p->kill();
        }
    });
    p->start(program, args);
}

void SystemControls::cancelQueries()
{
    const QSet<QProcess *> queries = m_queries;
    m_queries.clear();
    for (QProcess *p : queries) {
        p->disconnect(this);
        p->kill();
        p->deleteLater();
    }
    m_volumeInFlight = false;
    m_volumeDirty = false;
    m_brightnessInFlight = false;
    m_brightnessDirty = false;
}

void SystemControls::startSubscription()
{
    if (m_subscription || QStandardPaths::findExecutable(QStringLiteral("pactl")).isEmpty()) {
        return;
    }
    m_subscription = new QProcess(this);
    connect(m_subscription, &QProcess::readyReadStandardOutput, this, [this] {
        const QByteArray out = m_subscription->readAllStandardOutput();
        /* Sink events cover volume and mute; source events cover the mic. */
        if (out.contains("on sink") || out.contains("on source")) {
            m_debounce.start();
        }
    });
    m_subscription->start(QStringLiteral("pactl"), {QStringLiteral("subscribe")});
}

void SystemControls::setPolling(bool on)
{
    if (on) {
        m_polling = true;
        refresh();
        startSubscription();
        m_poll.start();
    } else {
        m_polling = false;
        m_debounce.stop();
        m_poll.stop();
        /* Commit any drag value still waiting on the trailing timer before
           tearing down the panel's normal queries. */
        if (m_volumeSetPending) {
            m_volumeSetTimer.stop();
            applyPendingVolumeSet();
        }
        if (m_brightnessSetPending) {
            m_brightnessSetTimer.stop();
            applyPendingBrightnessSet();
        }
        cancelQueries();
        if (m_subscription) {
            QProcess *sub = m_subscription;
            m_subscription = nullptr;
            sub->disconnect(this);
            if (sub->state() == QProcess::NotRunning) {
                sub->deleteLater();
            } else {
                connect(sub, &QProcess::finished, sub, &QObject::deleteLater);
                sub->terminate();
                QTimer::singleShot(200, sub, [sub] {
                    if (sub->state() != QProcess::NotRunning) {
                        sub->kill();
                    }
                });
            }
        }
    }
}

void SystemControls::refresh()
{
    refreshVolume();
    refreshBrightness();
}

void SystemControls::refreshVolume()
{
    if (m_volumeTool.isEmpty()) {
        return;
    }
    if (m_volumeSetPending || m_volumeSetInFlight) {
        /* A drag value is about to be applied; reading now would see the old
           hardware value and pull the slider backwards. */
        m_volumeDirty = true;
        return;
    }
    /* Keep at most one query in flight per value: a burst of subscription
       events coalesces into one follow-up query instead of a process storm. */
    if (m_volumeInFlight) {
        m_volumeDirty = true;
        return;
    }
    m_volumeInFlight = true;
    m_volumeDirty = false;
    const quint64 seq = m_volumeSeq;

    if (m_volumeTool == QLatin1String("wpctl")) {
        // "Volume: 0.35" or "Volume: 0.35 [MUTED]"
        runQuery(QStringLiteral("wpctl"),
                 {QStringLiteral("get-volume"), QStringLiteral("@DEFAULT_AUDIO_SINK@")},
                 kQueryTimeoutMs,
                 [this, seq](const QString &out, bool ok) {
                     m_volumeInFlight = false;
                     if (seq != m_volumeSeq) {
                         /* Superseded by an optimistic set: drop this old
                            reading instead of bouncing the slider back. */
                         if (m_volumeDirty) {
                             m_volumeDirty = false;
                             refreshVolume();
                         }
                         return;
                     }
                     const qreal oldVol = m_volume;
                     const bool oldMuted = m_muted;
                     const bool oldAvail = m_volumeAvailable;
                     static const QRegularExpression re(QStringLiteral("Volume:\\s*([0-9.]+)"));
                     const auto m = re.match(out);
                     if (ok && m.hasMatch()) {
                         m_volume = qBound(0.0, m.captured(1).toDouble(), 1.0);
                         m_muted = out.contains(QLatin1String("MUTED"));
                         m_volumeAvailable = true;
                     } else {
                         m_volumeAvailable = false;
                     }
                     if (!qFuzzyCompare(oldVol + 1, m_volume + 1) || oldMuted != m_muted
                         || oldAvail != m_volumeAvailable) {
                         Q_EMIT changed();
                     }
                     if (m_volumeDirty) {
                         m_volumeDirty = false;
                         refreshVolume();
                     }
                 });
    } else if (m_volumeTool == QLatin1String("pactl")) {
        auto state = std::make_shared<PactlVolumeQuery>();
        auto apply = [this, state, seq] {
            if (state->pending > 0) {
                return;
            }
            m_volumeInFlight = false;
            if (seq != m_volumeSeq) {
                if (m_volumeDirty) {
                    m_volumeDirty = false;
                    refreshVolume();
                }
                return;
            }
            const qreal oldVol = m_volume;
            const bool oldMuted = m_muted;
            const bool oldAvail = m_volumeAvailable;
            if (state->volumeOk) {
                m_volume = qBound(0.0, state->percent / 100.0, 1.0);
                m_muted = state->muted;
                m_volumeAvailable = true;
            } else {
                m_volumeAvailable = false;
            }
            if (!qFuzzyCompare(oldVol + 1, m_volume + 1) || oldMuted != m_muted
                || oldAvail != m_volumeAvailable) {
                Q_EMIT changed();
            }
            if (m_volumeDirty) {
                m_volumeDirty = false;
                refreshVolume();
            }
        };
        runQuery(QStringLiteral("pactl"),
                 {QStringLiteral("get-sink-volume"), QStringLiteral("@DEFAULT_SINK@")},
                 kQueryTimeoutMs,
                 [state, apply](const QString &out, bool ok) {
                     static const QRegularExpression re(QStringLiteral("(\\d+)%"));
                     const auto m = re.match(out);
                     if (ok && m.hasMatch()) {
                         state->percent = m.captured(1).toDouble();
                         state->volumeOk = true;
                     }
                     --state->pending;
                     apply();
                 });
        runQuery(QStringLiteral("pactl"),
                 {QStringLiteral("get-sink-mute"), QStringLiteral("@DEFAULT_SINK@")},
                 kQueryTimeoutMs,
                 [state, apply](const QString &out, bool ok) {
                     state->muted = ok && out.contains(QLatin1String("yes"));
                     --state->pending;
                     apply();
                 });
    }
}

void SystemControls::refreshBrightness()
{
    if (m_brightnessTool.isEmpty()) {
        return;
    }
    if (m_brightnessSetPending || m_brightnessSetInFlight) {
        m_brightnessDirty = true;
        return;
    }
    if (m_brightnessInFlight) {
        m_brightnessDirty = true;
        return;
    }
    m_brightnessInFlight = true;
    m_brightnessDirty = false;
    const quint64 seq = m_brightnessSeq;

    if (m_brightnessMax <= 0) {
        runQuery(QStringLiteral("brightnessctl"),
                 {QStringLiteral("-m"), QStringLiteral("m")}, kQueryTimeoutMs,
                 [this, seq](const QString &out, bool ok) {
                     bool okm = false;
                     const double mx = out.toDouble(&okm);
                     if (!ok || !okm || mx <= 0) {
                         m_brightnessInFlight = false;
                         const bool oldAvail = m_brightnessAvailable;
                         m_brightnessAvailable = false;
                         if (oldAvail) {
                             Q_EMIT changed();
                         }
                         if (m_brightnessDirty) {
                             m_brightnessDirty = false;
                             refreshBrightness();
                         }
                         return;
                     }
                     m_brightnessMax = mx;
                     if (seq != m_brightnessSeq || m_brightnessSetPending) {
                         m_brightnessInFlight = false;
                         m_brightnessDirty = true;
                         return;
                     }
                     queryBrightnessCurrent(seq);
                 });
    } else {
        queryBrightnessCurrent(seq);
    }
}

void SystemControls::queryBrightnessCurrent(quint64 seq)
{
    runQuery(QStringLiteral("brightnessctl"),
             {QStringLiteral("-m"), QStringLiteral("g")}, kQueryTimeoutMs,
             [this, seq](const QString &out, bool ok) {
                 m_brightnessInFlight = false;
                 if (seq != m_brightnessSeq) {
                     if (m_brightnessDirty) {
                         m_brightnessDirty = false;
                         refreshBrightness();
                     }
                     return;
                 }
                 const qreal oldBri = m_brightness;
                 const bool oldAvail = m_brightnessAvailable;
                 bool okc = false;
                 const double c = out.toDouble(&okc);
                 if (ok && okc && m_brightnessMax > 0) {
                     m_brightness = qBound(0.0, c / m_brightnessMax, 1.0);
                     m_brightnessAvailable = true;
                 } else {
                     m_brightnessAvailable = false;
                 }
                 if (!qFuzzyCompare(oldBri + 1, m_brightness + 1)
                     || oldAvail != m_brightnessAvailable) {
                     Q_EMIT changed();
                 }
                 if (m_brightnessDirty) {
                     m_brightnessDirty = false;
                     refreshBrightness();
                 }
             });
}

void SystemControls::setVolume(qreal v)
{
    if (m_volumeTool.isEmpty()) {
        return;
    }
    const int pct = qBound(0, int(v * 100 + 0.5), 100);
    m_volume = pct / 100.0;
    ++m_volumeSeq;
    m_pendingVolumePct = pct;
    m_volumeSetPending = true;
    m_volumeSetTimer.start();
    Q_EMIT changed();
}

void SystemControls::applyPendingVolumeSet()
{
    if (!m_volumeSetPending) {
        return;
    }
    if (m_volumeTool.isEmpty()) {
        m_volumeSetPending = false;
        return;
    }
    /* A previous set is still running; keep the latest value queued and send
       it when that process finishes, so parallel sets cannot land out of
       order. */
    if (m_volumeSetInFlight) {
        return;
    }
    m_volumeSetPending = false;
    m_volumeSetInFlight = true;
    QStringList args;
    if (m_volumeTool == QLatin1String("wpctl")) {
        args << QStringLiteral("set-volume") << QStringLiteral("@DEFAULT_AUDIO_SINK@")
             << QStringLiteral("%1%").arg(m_pendingVolumePct);
    } else {
        args << QStringLiteral("set-sink-volume") << QStringLiteral("@DEFAULT_SINK@")
             << QStringLiteral("%1%").arg(m_pendingVolumePct);
    }
    runQuery(m_volumeTool, args, kQueryTimeoutMs,
             [this](const QString &, bool) {
                 m_volumeSetInFlight = false;
                 if (m_volumeSetPending) {
                     m_volumeSetTimer.start();
                 } else if (m_polling) {
                     refreshVolume();
                 }
             },
             false);
}

void SystemControls::toggleMute()
{
    if (m_volumeTool.isEmpty()) {
        return;
    }
    if (m_volumeTool == QLatin1String("wpctl")) {
        runQuery(QStringLiteral("wpctl"),
                 {QStringLiteral("set-mute"), QStringLiteral("@DEFAULT_AUDIO_SINK@"),
                  QStringLiteral("toggle")},
                 kQueryTimeoutMs,
                 [this](const QString &, bool) {
                     if (m_polling) {
                         refreshVolume();
                     }
                 },
                 false);
    } else {
        runQuery(QStringLiteral("pactl"),
                 {QStringLiteral("set-sink-mute"), QStringLiteral("@DEFAULT_SINK@"),
                  QStringLiteral("toggle")},
                 kQueryTimeoutMs,
                 [this](const QString &, bool) {
                     if (m_polling) {
                         refreshVolume();
                     }
                 },
                 false);
    }
}

void SystemControls::setBrightness(qreal v)
{
    if (m_brightnessTool.isEmpty()) {
        return;
    }
    /* Never let a slider drag take the screen to literal zero — on most
       panels that is indistinguishable from the machine having died. */
    const int pct = qBound(1, int(v * 100 + 0.5), 100);
    m_brightness = pct / 100.0;
    ++m_brightnessSeq;
    m_pendingBrightnessPct = pct;
    m_brightnessSetPending = true;
    m_brightnessSetTimer.start();
    Q_EMIT changed();
}

void SystemControls::applyPendingBrightnessSet()
{
    if (!m_brightnessSetPending) {
        return;
    }
    if (m_brightnessTool.isEmpty()) {
        m_brightnessSetPending = false;
        return;
    }
    if (m_brightnessSetInFlight) {
        return;
    }
    m_brightnessSetPending = false;
    m_brightnessSetInFlight = true;
    runQuery(m_brightnessTool,
             {QStringLiteral("-q"), QStringLiteral("set"),
              QStringLiteral("%1%").arg(m_pendingBrightnessPct)},
             kQueryTimeoutMs,
             [this](const QString &, bool) {
                 m_brightnessSetInFlight = false;
                 if (m_brightnessSetPending) {
                     m_brightnessSetTimer.start();
                 } else if (m_polling) {
                     refreshBrightness();
                 }
             },
             false);
}
