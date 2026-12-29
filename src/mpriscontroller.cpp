/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "mpriscontroller.h"

#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDBusPendingCallWatcher>
#include <QDBusVariant>
#include <QStringList>
#include <QVariant>

#include <functional>

namespace
{
constexpr const char *kPath = "/org/mpris/MediaPlayer2";
constexpr const char *kPlayerIface = "org.mpris.MediaPlayer2.Player";
constexpr const char *kRootIface = "org.mpris.MediaPlayer2";
constexpr const char *kPropsIface = "org.freedesktop.DBus.Properties";
constexpr const char *kPrefix = "org.mpris.MediaPlayer2.";
constexpr int kQueryTimeoutMs = 500;
constexpr int kListTimeoutMs = 1000;

/* QDBusInterface::property() cannot read a{sv} without the type being
   registered, and fails with "QDBusRawType ... must be registered". Going
   through Properties.Get and demarshalling by hand avoids the registration
   dance entirely. */
QVariant unwrapVariant(const QVariant &v)
{
    if (v.canConvert<QDBusVariant>()) {
        return v.value<QDBusVariant>().variant();
    }
    return v;
}

QVariantMap metadataFromVariant(const QVariant &raw)
{
    const QVariant v = unwrapVariant(raw);
    if (v.canConvert<QDBusArgument>()) {
        QVariantMap out;
        const QDBusArgument arg = v.value<QDBusArgument>();
        arg.beginMap();
        while (!arg.atEnd()) {
            QString key;
            QDBusVariant value;
            arg.beginMapEntry();
            arg >> key >> value;
            arg.endMapEntry();
            out.insert(key, value.variant());
        }
        arg.endMap();
        return out;
    }
    return v.toMap();
}

/* Asynchronous Properties.Get. The callback runs with the reply value and
   whether a reply arrived at all; a timeout or error is reported as ok=false
   so the caller can keep showing its last known state instead of blanking. */
void asyncGetProperty(QObject *context, const QString &service, const QString &iface,
                      const QString &name,
                      std::function<void(const QVariant &, bool)> callback)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(service, QLatin1String(kPath),
                                                      QLatin1String(kPropsIface),
                                                      QStringLiteral("Get"));
    msg << iface << name;
    const QDBusPendingCall call =
        QDBusConnection::sessionBus().asyncCall(msg, kQueryTimeoutMs);
    auto *watcher = new QDBusPendingCallWatcher(call, context);
    QObject::connect(watcher, &QDBusPendingCallWatcher::finished, context,
                     [watcher, callback](QDBusPendingCallWatcher *w) {
                         bool ok = false;
                         QVariant result;
                         const QDBusMessage reply = w->reply();
                         if (reply.type() == QDBusMessage::ReplyMessage
                             && !reply.arguments().isEmpty()) {
                             ok = true;
                             result = unwrapVariant(reply.arguments().first());
                         }
                         watcher->deleteLater();
                         callback(result, ok);
                     });
}
} // namespace

/* One receiver per player, so PropertiesChanged can be attributed to the
   player that sent it and applied straight from the signal arguments instead
   of re-reading three properties over synchronous D-Bus calls. */
class MprisPropertiesWatcher : public QObject
{
    Q_OBJECT
public:
    explicit MprisPropertiesWatcher(const QString &service, QObject *parent = nullptr)
        : QObject(parent)
        , m_service(service)
    {
        QDBusConnection::sessionBus().connect(
            m_service, QLatin1String(kPath), QLatin1String(kPropsIface),
            QStringLiteral("PropertiesChanged"), this,
            SLOT(onPropertiesChanged(QString,QVariantMap,QStringList)));
    }

    ~MprisPropertiesWatcher() override
    {
        QDBusConnection::sessionBus().disconnect(
            m_service, QLatin1String(kPath), QLatin1String(kPropsIface),
            QStringLiteral("PropertiesChanged"), this,
            SLOT(onPropertiesChanged(QString,QVariantMap,QStringList)));
    }

Q_SIGNALS:
    void propertiesChanged(const QString &service, const QString &interface,
                           const QVariantMap &changed, const QStringList &invalidated);

private Q_SLOTS:
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed,
                             const QStringList &invalidated)
    {
        Q_EMIT propertiesChanged(m_service, interface, changed, invalidated);
    }

private:
    QString m_service;
};

MprisController::MprisController(QObject *parent)
    : QObject(parent)
{
    /* Watch for players coming and going rather than polling. The service
       watcher is the NameOwnerChanged feed for org.mpris.MediaPlayer2.*. */
    m_watcher.setConnection(QDBusConnection::sessionBus());
    m_watcher.setWatchMode(QDBusServiceWatcher::WatchForOwnerChange);
    m_watcher.addWatchedService(QStringLiteral("org.mpris.MediaPlayer2*"));
    connect(&m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &service, const QString &oldOwner,
                   const QString &newOwner) {
        Q_UNUSED(oldOwner);
        if (!service.startsWith(QLatin1String(kPrefix))) {
            return;
        }
        if (newOwner.isEmpty()) {
            removePlayer(service);
        } else {
            addPlayer(service);
        }
        updateActivePlayer();
    });

    requestPlayerList();
}

void MprisController::requestPlayerList()
{
    QDBusMessage msg = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("/org/freedesktop/DBus"),
        QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("ListNames"));
    const QDBusPendingCall call =
        QDBusConnection::sessionBus().asyncCall(msg, kListTimeoutMs);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                if (reply.type() != QDBusMessage::ReplyMessage
                    || reply.arguments().isEmpty()) {
                    return;
                }
                const QStringList names = reply.arguments().first().toStringList();
                for (const QString &name : names) {
                    if (name.startsWith(QLatin1String(kPrefix))) {
                        /* ListNames is a snapshot from the time the bus handled
                           it. A player can have exited since, with its
                           NameOwnerChanged already processed and removePlayer
                           done; re-checking the current owner before adding
                           keeps a ghost entry from being resurrected. */
                        addPlayerIfOwned(name);
                    }
                }
            });
}

void MprisController::addPlayerIfOwned(const QString &service)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("/org/freedesktop/DBus"),
        QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("GetNameOwner"));
    msg << service;
    const QDBusPendingCall call =
        QDBusConnection::sessionBus().asyncCall(msg, kListTimeoutMs);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, service](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                if (reply.type() != QDBusMessage::ReplyMessage
                    || reply.arguments().isEmpty()) {
                    return;
                }
                if (reply.arguments().first().toString().isEmpty()) {
                    return;
                }
                addPlayer(service);
                updateActivePlayer();
            });
}

void MprisController::addPlayer(const QString &service)
{
    if (service.isEmpty() || !service.startsWith(QLatin1String(kPrefix))) {
        return;
    }
    if (!m_players.contains(service)) {
        m_players.append(service);
    }
    if (!m_propertyWatchers.contains(service)) {
        auto *pw = new MprisPropertiesWatcher(service, this);
        connect(pw, &MprisPropertiesWatcher::propertiesChanged, this,
                &MprisController::onPlayerPropertiesChanged);
        m_propertyWatchers.insert(service, pw);
    }
    queryPlaybackStatus(service);
}

void MprisController::removePlayer(const QString &service)
{
    m_players.removeAll(service);
    m_playback.remove(service);
    m_playbackSeq.remove(service);
    if (QObject *pw = m_propertyWatchers.take(service)) {
        pw->disconnect(this);
        pw->deleteLater();
    }
    if (m_service == service) {
        m_service.clear();
        ++m_statusSeq;
        ++m_metadataSeq;
        ++m_identitySeq;
        clearState();
        Q_EMIT changed();
    }
}

void MprisController::updateActivePlayer()
{
    if (m_players.isEmpty()) {
        const bool hadState = !m_service.isEmpty() || !m_title.isEmpty()
            || !m_artist.isEmpty() || !m_artUrl.isEmpty() || !m_identity.isEmpty()
            || m_playing;
        if (!m_service.isEmpty()) {
            m_service.clear();
            ++m_statusSeq;
            ++m_metadataSeq;
            ++m_identitySeq;
            clearState();
        }
        if (hadState) {
            Q_EMIT changed();
        }
        return;
    }

    /* Prefer a player that is actually playing over one merely open. */
    QString preferred;
    for (const QString &player : m_players) {
        if (m_playback.value(player) == QLatin1String("Playing")) {
            preferred = player;
            break;
        }
    }
    if (preferred.isEmpty()) {
        preferred = m_players.contains(m_service) ? m_service : m_players.first();
    }
    if (preferred == m_service) {
        return;
    }

    m_service = preferred;
    ++m_statusSeq;
    ++m_metadataSeq;
    ++m_identitySeq;
    clearState();
    Q_EMIT changed();
    refresh();
}

void MprisController::clearState()
{
    m_title.clear();
    m_artist.clear();
    m_artUrl.clear();
    m_identity.clear();
    m_playing = false;
}

void MprisController::queryPlaybackStatus(const QString &service)
{
    const quint64 seq = ++m_seq;
    m_playbackSeq.insert(service, seq);
    asyncGetProperty(this, service, QLatin1String(kPlayerIface),
                     QStringLiteral("PlaybackStatus"),
                     [this, service, seq](const QVariant &v, bool ok) {
        if (!ok || !m_players.contains(service)
            || m_playbackSeq.value(service) != seq) {
            return;
        }
        applyPlaybackStatus(service, v.toString());
        updateActivePlayer();
    });
}

void MprisController::requestStatus()
{
    const QString service = m_service;
    if (service.isEmpty()) {
        return;
    }
    const quint64 seq = ++m_statusSeq;
    asyncGetProperty(this, service, QLatin1String(kPlayerIface),
                     QStringLiteral("PlaybackStatus"),
                     [this, service, seq](const QVariant &v, bool ok) {
        if (!ok || service != m_service || seq != m_statusSeq) {
            return;
        }
        applyPlaybackStatus(service, v.toString());
        updateActivePlayer();
    });
}

void MprisController::requestMetadata()
{
    const QString service = m_service;
    if (service.isEmpty()) {
        return;
    }
    const quint64 seq = ++m_metadataSeq;
    asyncGetProperty(this, service, QLatin1String(kPlayerIface),
                     QStringLiteral("Metadata"),
                     [this, service, seq](const QVariant &v, bool ok) {
        if (!ok || service != m_service || seq != m_metadataSeq) {
            return;
        }
        applyMetadata(v);
    });
}

void MprisController::requestIdentity()
{
    const QString service = m_service;
    if (service.isEmpty()) {
        return;
    }
    const quint64 seq = ++m_identitySeq;
    asyncGetProperty(this, service, QLatin1String(kRootIface),
                     QStringLiteral("Identity"),
                     [this, service, seq](const QVariant &v, bool ok) {
        if (!ok || service != m_service || seq != m_identitySeq) {
            return;
        }
        const QString identity = v.toString();
        if (m_identity != identity) {
            m_identity = identity;
            Q_EMIT changed();
        }
    });
}

void MprisController::refresh()
{
    if (m_service.isEmpty()) {
        clearState();
        Q_EMIT changed();
        return;
    }
    requestStatus();
    requestMetadata();
    requestIdentity();
}

void MprisController::applyMetadata(const QVariant &raw)
{
    const QVariantMap meta = metadataFromVariant(raw);
    const QString title = meta.value(QStringLiteral("xesam:title")).toString();
    /* xesam:artist is a list; join it rather than showing only the first. */
    const QString artist =
        meta.value(QStringLiteral("xesam:artist")).toStringList().join(QStringLiteral(", "));
    const QString artUrl = meta.value(QStringLiteral("mpris:artUrl")).toString();

    bool metaChanged = false;
    if (m_title != title) {
        m_title = title;
        metaChanged = true;
    }
    if (m_artist != artist) {
        m_artist = artist;
        metaChanged = true;
    }
    if (m_artUrl != artUrl) {
        m_artUrl = artUrl;
        metaChanged = true;
    }
    if (metaChanged) {
        Q_EMIT changed();
    }
}

void MprisController::applyPlaybackStatus(const QString &service, const QString &status)
{
    m_playback.insert(service, status);
    if (service == m_service) {
        const bool playing = status == QLatin1String("Playing");
        if (m_playing != playing) {
            m_playing = playing;
            Q_EMIT changed();
        }
    }
}

void MprisController::onPlayerPropertiesChanged(const QString &service,
                                                const QString &interface,
                                                const QVariantMap &properties,
                                                const QStringList &invalidated)
{
    const bool statusChanged = interface == QLatin1String(kPlayerIface)
        && properties.contains(QStringLiteral("PlaybackStatus"));
    if (statusChanged) {
        /* Invalidate an in-flight queryPlaybackStatus for this player: its
           reply may carry the status we are replacing right now. */
        m_playbackSeq.insert(service, ++m_seq);
        applyPlaybackStatus(
            service,
            unwrapVariant(properties.value(QStringLiteral("PlaybackStatus"))).toString());
    }

    if (service != m_service) {
        if (statusChanged) {
            updateActivePlayer();
        } else if (interface == QLatin1String(kPlayerIface)
                   && invalidated.contains(QStringLiteral("PlaybackStatus"))) {
            queryPlaybackStatus(service);
        }
        return;
    }

    if (interface == QLatin1String(kPlayerIface)) {
        if (statusChanged) {
            /* Invalidate a Get that was already in flight with older data. */
            ++m_statusSeq;
            updateActivePlayer();
        } else if (invalidated.contains(QStringLiteral("PlaybackStatus"))) {
            requestStatus();
        }
        if (properties.contains(QStringLiteral("Metadata"))) {
            ++m_metadataSeq;
            applyMetadata(properties.value(QStringLiteral("Metadata")));
        } else if (invalidated.contains(QStringLiteral("Metadata"))) {
            requestMetadata();
        }
    } else if (interface == QLatin1String(kRootIface)) {
        if (properties.contains(QStringLiteral("Identity"))) {
            ++m_identitySeq;
            const QString identity =
                unwrapVariant(properties.value(QStringLiteral("Identity"))).toString();
            if (m_identity != identity) {
                m_identity = identity;
                Q_EMIT changed();
            }
        } else if (invalidated.contains(QStringLiteral("Identity"))) {
            requestIdentity();
        }
    }
}

void MprisController::call(const QString &method)
{
    if (m_service.isEmpty()) {
        return;
    }
    /* No QDBusInterface: constructing one does a synchronous Introspect and
       blocks the UI thread when a player is slow. The service, path and
       interface are fixed, so build the call directly and stay async. */
    QDBusMessage msg = QDBusMessage::createMethodCall(
        m_service, QLatin1String(kPath), QLatin1String(kPlayerIface), method);
    QDBusConnection::sessionBus().asyncCall(msg, kQueryTimeoutMs);
}

void MprisController::playPause() { call(QStringLiteral("PlayPause")); }
void MprisController::next()      { call(QStringLiteral("Next")); }
void MprisController::previous()  { call(QStringLiteral("Previous")); }

#include "mpriscontroller.moc"
