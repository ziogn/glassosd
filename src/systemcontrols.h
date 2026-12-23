/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

/*
    Live volume and brightness for the centre's slider widgets.

    Deliberately shells out to wpctl/pactl/brightnessctl rather than linking
    libpulse and libudev. Three reasons: those tools are what every wlroots
    user already has bound to their media keys, the values are only read while
    the centre is open (so polling cost is irrelevant), and it keeps the
    daemon's dependency list short enough to package everywhere.

    Values are 0..1 throughout. Unavailable backends report -1 so the widget
    can hide itself rather than showing a permanently-zero slider.
*/
#pragma once

#include <QObject>
#include <QQmlEngine>
#include <QSet>
#include <QStringList>
#include <QTimer>

#include <functional>

class QProcess;

class SystemControls : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(qreal volume READ volume NOTIFY changed)
    Q_PROPERTY(bool muted READ muted NOTIFY changed)
    Q_PROPERTY(bool volumeAvailable READ volumeAvailable NOTIFY changed)

    Q_PROPERTY(qreal brightness READ brightness NOTIFY changed)
    Q_PROPERTY(bool brightnessAvailable READ brightnessAvailable NOTIFY changed)

public:
    explicit SystemControls(QObject *parent = nullptr);
    ~SystemControls() override;

    qreal volume() const { return m_volume; }
    bool muted() const { return m_muted; }
    bool volumeAvailable() const { return m_volumeAvailable; }

    qreal brightness() const { return m_brightness; }
    bool brightnessAvailable() const { return m_brightnessAvailable; }

    Q_INVOKABLE void setVolume(qreal v);
    Q_INVOKABLE void toggleMute();
    Q_INVOKABLE void setBrightness(qreal v);

    /* Called when the centre opens and stopped when it closes: there is no
       point polling wpctl every second for a panel nobody is looking at. */
    Q_INVOKABLE void setPolling(bool on);
    Q_INVOKABLE void refresh();

Q_SIGNALS:
    void changed();

private:
    void detect();
    void startSubscription();
    void refreshVolume();
    void refreshBrightness();
    void queryBrightnessCurrent(quint64 seq);
    void runQuery(const QString &program, const QStringList &args, int timeoutMs,
                  std::function<void(const QString &output, bool ok)> cb,
                  bool cancelOnClose = true);
    void cancelQueries();
    void applyPendingVolumeSet();
    void applyPendingBrightnessSet();

    /* `pactl subscribe` streams a line whenever a sink or source changes, so
       the slider can follow a volume key instantly instead of waiting for the
       next poll tick. Polling stays as a fallback for the brightness path and
       for systems without pactl, but at a lazy interval — a poll fast enough
       to feel instant would mean spawning subprocesses several times a
       second for as long as the centre is open. */
    QProcess *m_subscription = nullptr;
    QSet<QProcess *> m_queries;

    QTimer m_poll;
    QTimer m_debounce;
    /* Slider drags emit a set on every pointer event. Coalescing to the
       trailing edge means one process per drag, not one per event. */
    QTimer m_volumeSetTimer;
    QTimer m_brightnessSetTimer;
    QString m_volumeTool;      // "wpctl", "pactl" or empty
    QString m_brightnessTool;  // "brightnessctl" or empty
    qreal m_volume = 0;
    qreal m_brightness = 0;
    bool m_muted = false;
    bool m_volumeAvailable = false;
    bool m_brightnessAvailable = false;
    bool m_polling = false;
    bool m_volumeInFlight = false;
    bool m_volumeDirty = false;
    bool m_brightnessInFlight = false;
    bool m_brightnessDirty = false;
    bool m_volumeSetPending = false;
    bool m_volumeSetInFlight = false;
    int m_pendingVolumePct = 0;
    bool m_brightnessSetPending = false;
    bool m_brightnessSetInFlight = false;
    int m_pendingBrightnessPct = 0;
    /* Bumped on every optimistic set: any reading that was already in flight
       belongs to the old generation and must not undo the user's change. */
    quint64 m_volumeSeq = 0;
    quint64 m_brightnessSeq = 0;
    /* `brightnessctl -m m` is a fixed hardware maximum: query it once and
       cache it instead of spawning an extra process on every refresh. */
    double m_brightnessMax = -1.0;
};
