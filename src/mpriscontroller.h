/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    MPRIS2 media player, for the notification centre.

    swaync's control centre can host a player widget and ours could not. This
    watches the session bus for org.mpris.MediaPlayer2.* and drives whichever
    player is currently active.
*/
#pragma once

#include <QDBusServiceWatcher>
#include <QHash>
#include <QObject>
#include <QQmlEngine>
#include <QString>
#include <QStringList>
#include <QVariant>

class MprisController : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(bool available READ available NOTIFY changed)
    Q_PROPERTY(QString title READ title NOTIFY changed)
    Q_PROPERTY(QString artist READ artist NOTIFY changed)
    Q_PROPERTY(QString artUrl READ artUrl NOTIFY changed)
    Q_PROPERTY(bool playing READ playing NOTIFY changed)
    Q_PROPERTY(QString identity READ identity NOTIFY changed)

public:
    explicit MprisController(QObject *parent = nullptr);

    bool available() const { return !m_service.isEmpty(); }
    QString title() const { return m_title; }
    QString artist() const { return m_artist; }
    QString artUrl() const { return m_artUrl; }
    bool playing() const { return m_playing; }
    QString identity() const { return m_identity; }

    Q_INVOKABLE void playPause();
    Q_INVOKABLE void next();
    Q_INVOKABLE void previous();

Q_SIGNALS:
    void changed();

private Q_SLOTS:
    /* Asks the active player for its current state. Never blocks: every
       property is fetched with QDBusPendingCallWatcher. */
    void refresh();
    void onPlayerPropertiesChanged(const QString &service, const QString &interface,
                                   const QVariantMap &properties,
                                   const QStringList &invalidated);

private:
    void call(const QString &method);
    void requestPlayerList();
    /* Verifies the bus still has an owner for the name before adding it, so
       a player that exited while ListNames was in flight cannot be added
       back after NameOwnerChanged already removed it. */
    void addPlayerIfOwned(const QString &service);
    void addPlayer(const QString &service);
    void removePlayer(const QString &service);
    void updateActivePlayer();
    void queryPlaybackStatus(const QString &service);
    void requestStatus();
    void requestMetadata();
    void requestIdentity();
    void applyMetadata(const QVariant &raw);
    void applyPlaybackStatus(const QString &service, const QString &status);
    void clearState();

    QDBusServiceWatcher m_watcher;
    QString m_service;
    /* Known player names, maintained incrementally from the service watcher
       plus one asynchronous initial ListNames scan. */
    QStringList m_players;
    /* Per-player PropertiesChanged receivers, keyed by service name. */
    QHash<QString, QObject *> m_propertyWatchers;
    /* Last seen PlaybackStatus per player, used to prefer a player that is
       actually playing without asking the bus synchronously. */
    QHash<QString, QString> m_playback;
    QHash<QString, quint64> m_playbackSeq;
    QString m_title;
    QString m_artist;
    QString m_artUrl;
    QString m_identity;
    bool m_playing = false;
    quint64 m_seq = 0;
    quint64 m_statusSeq = 0;
    quint64 m_metadataSeq = 0;
    quint64 m_identitySeq = 0;
};
