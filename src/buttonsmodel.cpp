/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "buttonsmodel.h"

#include "historymodel.h"
#include "notificationmodel.h"

#include <KConfigGroup>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDBusPendingCallWatcher>
#include <QDBusVariant>
#include <QDebug>
#include <QProcess>
#include <QTimer>
#include <QVariant>

#include <algorithm>
#include <memory>

namespace
{
constexpr const char *kPowerProfilesNames[] = {"net.hadess.PowerProfiles",
                                               "org.freedesktop.UPower.PowerProfiles"};
constexpr const char *kPowerProfilesPaths[] = {"/net/hadess/PowerProfiles",
                                               "/org/freedesktop/UPower/PowerProfiles"};
constexpr int kQueryTimeoutMs = 400;
constexpr int kRefreshIntervalMs = 3000;
constexpr int kPowerProfilesTimeoutMs = 1000;
} // namespace

ButtonsModel::ButtonsModel(QObject *parent)
    : QAbstractListModel(parent)
    , m_config(KSharedConfig::openConfig(QStringLiteral("glassosdrc")))
{
    m_refreshTimer = new QTimer(this);
    m_refreshTimer->setInterval(kRefreshIntervalMs);
    connect(m_refreshTimer, &QTimer::timeout, this, &ButtonsModel::requestRefresh);

    /* The profile daemon publishes its active profile as a D-Bus property;
       follow the change directly instead of waiting for the next poll. */
    QDBusConnection systemBus = QDBusConnection::systemBus();
    for (int i = 0; i < 2; ++i) {
        systemBus.connect(QString(),
                          QString::fromLatin1(kPowerProfilesPaths[i]),
                          QStringLiteral("org.freedesktop.DBus.Properties"),
                          QStringLiteral("PropertiesChanged"), this,
                          SLOT(onPowerProfilesPropertiesChanged(QString,QVariantMap,QStringList)));
    }

    load();
}

void ButtonsModel::setTargets(NotificationModel *notifications, HistoryModel *history)
{
    /* setTargets() is called again when the config is reloaded; the old
       connection must not pile up or DND changes would be reported once per
       call. */
    if (m_dndConnection) {
        QObject::disconnect(m_dndConnection);
        m_dndConnection = QMetaObject::Connection();
    }
    m_notifications = notifications;
    m_history = history;
    if (m_notifications) {
        /* A DND toggle that does not track DND changed elsewhere is worse
           than no toggle: it shows the opposite of the truth. */
        m_dndConnection = connect(m_notifications,
                                  &NotificationModel::doNotDisturbChanged, this, [this] {
            if (!m_buttons.empty()) {
                Q_EMIT dataChanged(index(0), index(int(m_buttons.size()) - 1), {ActiveRole});
            }
        });
    }
}

void ButtonsModel::setPolling(bool polling)
{
    if (m_polling == polling) {
        return;
    }
    m_polling = polling;
    const bool needed = m_needWifi || m_needBluetooth || m_needPowerProfile;
    if (m_polling && needed) {
        if (!m_refreshTimer->isActive()) {
            m_refreshTimer->start();
        }
        /* Opening the panel shows the cached state immediately instead of
           waiting for the first 3s tick. */
        requestRefresh();
    } else if (!m_polling) {
        m_refreshTimer->stop();
        /* Do not schedule follow-up queries for a panel that just closed. */
        m_wifiDirty = false;
        m_btDirty = false;
        m_powerGetDirty = false;
    }
}

void ButtonsModel::load()
{
    beginResetModel();
    m_buttons.clear();
    m_config->reparseConfiguration();

    m_perRow = qBound(1, KConfigGroup(m_config, QStringLiteral("Appearance"))
                             .readEntry("ButtonsPerRow", 5), 10);

    const QStringList groups = m_config->groupList();
    for (const QString &g : groups) {
        if (!g.startsWith(QLatin1String("Button "))) {
            continue;
        }
        const KConfigGroup cg(m_config, g);
        QuickButton b;
        b.name = g.mid(7).trimmed();
        b.icon = cg.readEntry("Icon", QString());
        b.label = cg.readEntry("Label", QString());
        b.tooltip = cg.readEntry("Tooltip", b.name);
        b.command = cg.readEntry("Command", QString());
        b.action = cg.readEntry("Action", QString());
        b.order = cg.readEntry("Order", 100);
        b.span = qBound(1, cg.readEntry("Span", 1), 10);

        if (b.icon.isEmpty() && b.label.isEmpty()) {
            qWarning("glassosd: [%s] has neither Icon nor Label; skipping",
                     qUtf8Printable(g));
            continue;
        }
        if (b.command.isEmpty() && b.action.isEmpty()) {
            qWarning("glassosd: [%s] has neither Command nor Action; skipping",
                     qUtf8Printable(g));
            continue;
        }
        m_buttons.push_back(b);
    }

    std::stable_sort(m_buttons.begin(), m_buttons.end(),
                     [](const QuickButton &a, const QuickButton &b) {
                         return a.order < b.order;
                     });

    m_needWifi = false;
    m_needBluetooth = false;
    m_needPowerProfile = false;
    for (const QuickButton &b : m_buttons) {
        if (b.action == QLatin1String("toggle-wifi")) {
            m_needWifi = true;
        } else if (b.action == QLatin1String("toggle-bluetooth")) {
            m_needBluetooth = true;
        } else if (b.action == QLatin1String("toggle-power-saver")) {
            m_needPowerProfile = true;
        }
    }

    endResetModel();
    Q_EMIT changed();

    if (m_polling && (m_needWifi || m_needBluetooth || m_needPowerProfile)) {
        if (!m_refreshTimer->isActive()) {
            m_refreshTimer->start();
        }
        requestRefresh();
    } else {
        m_refreshTimer->stop();
    }
}

QHash<int, QByteArray> ButtonsModel::roleNames() const
{
    return {
        {NameRole, "name"},   {IconRole, "iconName"}, {LabelRole, "label"},
        {TooltipRole, "tooltip"}, {ToggleRole, "isToggle"}, {ActiveRole, "active"},
        {SpanRole, "span"},
    };
}

QVariant ButtonsModel::data(const QModelIndex &index, int role) const
{
    if (index.row() < 0 || index.row() >= int(m_buttons.size())) {
        return {};
    }
    const QuickButton &b = m_buttons[index.row()];
    switch (role) {
    case NameRole:
        return b.name;
    case IconRole:
        return b.icon;
    case LabelRole:
        return b.label;
    case SpanRole:
        return b.span;
    case TooltipRole:
        return b.tooltip;
    case ToggleRole:
        return b.action == QLatin1String("toggle-dnd")
            || b.action == QLatin1String("toggle-wifi")
            || b.action == QLatin1String("toggle-bluetooth")
            || b.action == QLatin1String("toggle-power-saver");
    case ActiveRole:
        /* Never touch nmcli, rfkill or D-Bus from here: QML re-evaluates
           bindings often, and a radio query that hangs must not freeze the
           panel. The background refresh keeps these members current. */
        if (b.action == QLatin1String("toggle-dnd") && m_notifications) {
            return m_notifications->doNotDisturb();
        }
        if (b.action == QLatin1String("toggle-wifi")) {
            return m_wifiOn;
        }
        if (b.action == QLatin1String("toggle-bluetooth")) {
            return m_btOn;
        }
        if (b.action == QLatin1String("toggle-power-saver")) {
            return m_powerProfile == QLatin1String("power-saver");
        }
        return false;
    default:
        return {};
    }
}

void ButtonsModel::emitActiveChanged()
{
    if (!m_buttons.empty()) {
        Q_EMIT dataChanged(index(0), index(int(m_buttons.size()) - 1), {ActiveRole});
    }
}

void ButtonsModel::requestRefresh()
{
    if (m_needWifi) {
        refreshWifi();
    }
    if (m_needBluetooth) {
        refreshBluetooth();
    }
    if (m_needPowerProfile) {
        refreshPowerProfile();
    }
}

void ButtonsModel::refreshWifi()
{
    /* One query in flight at a time; a slow nmcli must not queue more. */
    if (m_wifiProcess) {
        /* A refresh requested while one is in flight (a toggle's 500ms
           follow-up, or a rapid second click) must not be swallowed: run it
           once the in-flight query completes. */
        m_wifiDirty = true;
        return;
    }
    auto *p = new QProcess(this);
    m_wifiProcess = p;
    connect(p, &QProcess::finished, this,
            [this, p](int exitCode, QProcess::ExitStatus status) {
                const bool wasCurrent = (m_wifiProcess == p);
                if (wasCurrent) {
                    m_wifiProcess = nullptr;
                }
                /* A failed or timed-out query keeps the last known state. */
                if (status == QProcess::NormalExit && exitCode == 0) {
                    const QString out = QString::fromUtf8(p->readAllStandardOutput()).trimmed();
                    const bool on = out == QLatin1String("enabled");
                    if (m_wifiOn != on) {
                        m_wifiOn = on;
                        emitActiveChanged();
                    }
                }
                p->deleteLater();
                if (wasCurrent && m_wifiDirty) {
                    m_wifiDirty = false;
                    refreshWifi();
                }
            });
    connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            if (m_wifiProcess != p) {
                return;
            }
            m_wifiProcess = nullptr;
            p->deleteLater();
            if (m_wifiDirty) {
                m_wifiDirty = false;
                refreshWifi();
            }
        }
    });
    QTimer::singleShot(kQueryTimeoutMs, p, [p] {
        if (p->state() != QProcess::NotRunning) {
            p->kill();
        }
    });
    p->start(QStringLiteral("nmcli"), {QStringLiteral("radio"), QStringLiteral("wifi")});
}

void ButtonsModel::refreshBluetooth()
{
    if (m_btProcess) {
        m_btDirty = true;
        return;
    }
    auto *p = new QProcess(this);
    m_btProcess = p;
    connect(p, &QProcess::finished, this,
            [this, p](int exitCode, QProcess::ExitStatus status) {
                const bool wasCurrent = (m_btProcess == p);
                if (wasCurrent) {
                    m_btProcess = nullptr;
                }
                if (status == QProcess::NormalExit && exitCode == 0) {
                    /* "Soft blocked: no" is the state that matters — hard
                       blocks are a physical switch and nothing we can toggle
                       back. */
                    const QString out =
                        QString::fromUtf8(p->readAllStandardOutput()).trimmed();
                    const bool on =
                        !out.isEmpty() && !out.contains(QLatin1String("Soft blocked: yes"));
                    if (m_btOn != on) {
                        m_btOn = on;
                        emitActiveChanged();
                    }
                }
                p->deleteLater();
                if (wasCurrent && m_btDirty) {
                    m_btDirty = false;
                    refreshBluetooth();
                }
            });
    connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            if (m_btProcess != p) {
                return;
            }
            m_btProcess = nullptr;
            p->deleteLater();
            if (m_btDirty) {
                m_btDirty = false;
                refreshBluetooth();
            }
        }
    });
    QTimer::singleShot(kQueryTimeoutMs, p, [p] {
        if (p->state() != QProcess::NotRunning) {
            p->kill();
        }
    });
    p->start(QStringLiteral("rfkill"),
             {QStringLiteral("list"), QStringLiteral("bluetooth")});
}

/* power-profiles-daemon's interface, which on Fedora is served by tuned-ppd
   rather than by power-profiles-daemon itself — the name is what matters, not
   what is behind it. Newer versions also answer on the UPower name, so try
   both rather than depending on which one a distribution shipped.

   Over D-Bus rather than through powerprofilesctl: the CLI is a separate
   package and is not installed here, while the interface it drives is.

   Requests go straight out with QDBusMessage::createMethodCall/asyncCall:
   constructing a QDBusInterface would Introspect synchronously on the UI
   thread, and a hung daemon would freeze the panel. The known service,
   path and interface constants are enough for property Get/Set. If the
   preferred name is not on the bus the other one is tried, and failure is
   retried on the next refresh instead of on every data() call. */

void ButtonsModel::applyPowerProfile(const QString &profile)
{
    if (m_powerProfile == profile) {
        return;
    }
    m_powerProfile = profile;
    emitActiveChanged();
}

void ButtonsModel::refreshPowerProfile()
{
    if (m_powerGetInFlight) {
        /* A refresh arriving while a Get is in flight is merged into one
           follow-up query when that reply lands. */
        m_powerGetDirty = true;
        return;
    }
    m_powerGetInFlight = true;
    issuePowerGet(m_profilesServiceIndex, false);
}

void ButtonsModel::issuePowerGet(int serviceIndex, bool triedOther)
{
    const quint64 seq = ++m_powerGetSeq;
    const QString service = QString::fromLatin1(kPowerProfilesNames[serviceIndex]);
    QDBusMessage msg = QDBusMessage::createMethodCall(
        service, QString::fromLatin1(kPowerProfilesPaths[serviceIndex]),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
    msg << service << QStringLiteral("ActiveProfile");
    const QDBusPendingCall call =
        QDBusConnection::systemBus().asyncCall(msg, kPowerProfilesTimeoutMs);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, seq, serviceIndex, triedOther](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                const bool stale = (seq != m_powerGetSeq);
                if (!stale && reply.type() == QDBusMessage::ReplyMessage
                    && !reply.arguments().isEmpty()) {
                    m_profilesServiceIndex = serviceIndex;
                    QVariant v = reply.arguments().first();
                    if (v.canConvert<QDBusVariant>()) {
                        v = v.value<QDBusVariant>().variant();
                    }
                    applyPowerProfile(v.toString());
                    finishPowerGet();
                    return;
                }
                if (!stale && !triedOther) {
                    issuePowerGet(serviceIndex == 0 ? 1 : 0, true);
                    return;
                }
                finishPowerGet();
            });
}

void ButtonsModel::finishPowerGet()
{
    m_powerGetInFlight = false;
    if (m_powerGetDirty) {
        m_powerGetDirty = false;
        refreshPowerProfile();
    }
}

void ButtonsModel::setPowerProfile(const QString &profile)
{
    /* Set has its own sequence number: polling bumps m_powerGetSeq, never
       m_powerSetSeq, so a Set reply is not discarded by a refresh that
       happened while it was in flight. */
    const quint64 seq = ++m_powerSetSeq;
    issuePowerSet(profile, seq, m_profilesServiceIndex, false);
}

void ButtonsModel::issuePowerSet(const QString &profile, quint64 seq,
                                 int serviceIndex, bool triedOther)
{
    const QString service = QString::fromLatin1(kPowerProfilesNames[serviceIndex]);
    QDBusMessage msg = QDBusMessage::createMethodCall(
        service, QString::fromLatin1(kPowerProfilesPaths[serviceIndex]),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Set"));
    msg << service << QStringLiteral("ActiveProfile")
        << QVariant::fromValue(QDBusVariant(profile));
    const QDBusPendingCall call =
        QDBusConnection::systemBus().asyncCall(msg, kPowerProfilesTimeoutMs);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, seq, profile, serviceIndex, triedOther](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                const bool stale = (seq != m_powerSetSeq);
                if (reply.type() != QDBusMessage::ReplyMessage) {
                    /* Only the current request falls back to the other
                       service name; a newer Set owns that attempt. */
                    if (!stale && !triedOther) {
                        issuePowerSet(profile, seq, serviceIndex == 0 ? 1 : 0, true);
                        return;
                    }
                    /* Failure is always logged, even if a poll or a newer
                       toggle happened while the reply was in flight. */
                    qWarning("glassosd: could not set power profile to '%s': %s",
                             qUtf8Printable(profile),
                             qUtf8Printable(reply.errorMessage()));
                    return;
                }
                if (stale) {
                    return;
                }
                m_profilesServiceIndex = serviceIndex;
                applyPowerProfile(profile);
            });
}

void ButtonsModel::onPowerProfilesPropertiesChanged(const QString &interface,
                                                     const QVariantMap &changed,
                                                     const QStringList &invalidated)
{
    Q_UNUSED(invalidated);
    if (interface != QLatin1String(kPowerProfilesNames[0])
        && interface != QLatin1String(kPowerProfilesNames[1])) {
        return;
    }
    if (!changed.contains(QStringLiteral("ActiveProfile"))) {
        return;
    }
    /* A newer signal invalidates any Get still in flight. */
    ++m_powerGetSeq;
    QVariant v = changed.value(QStringLiteral("ActiveProfile"));
    if (v.canConvert<QDBusVariant>()) {
        v = v.value<QDBusVariant>().variant();
    }
    applyPowerProfile(v.toString());
}

void ButtonsModel::runCommand(const QString &command) const
{
    /* startDetached with a shell, because the whole point of Command is that
       people write shell in it — pipes, quoting, `kitty -e sh -c '…'`. The
       daemon must not wait on it or block on its output. */
    if (!QProcess::startDetached(QStringLiteral("/bin/sh"),
                                 {QStringLiteral("-c"), command})) {
        qWarning("glassosd: could not run button command: %s", qUtf8Printable(command));
    }
}

void ButtonsModel::activate(int row)
{
    if (row < 0 || row >= int(m_buttons.size())) {
        return;
    }
    const QuickButton &b = m_buttons[row];

    if (!b.action.isEmpty()) {
        if (b.action == QLatin1String("toggle-dnd")) {
            if (m_notifications) {
                m_notifications->setDoNotDisturb(!m_notifications->doNotDisturb());
            }
        } else if (b.action == QLatin1String("toggle-wifi")) {
            runCommand(m_wifiOn ? QStringLiteral("nmcli radio wifi off")
                                : QStringLiteral("nmcli radio wifi on"));
            /* The command is detached; pick up its effect on the next poll. */
            QTimer::singleShot(500, this, &ButtonsModel::requestRefresh);
        } else if (b.action == QLatin1String("toggle-bluetooth")) {
            /* rfkill rather than bluetoothctl: it does not need the adapter to
               be powered to unblock it, and it is what actually gates the
               radio. bluetoothctl power on afterwards for the case where the
               adapter is unblocked but off. */
            runCommand(m_btOn
                ? QStringLiteral("rfkill block bluetooth")
                : QStringLiteral("rfkill unblock bluetooth && "
                                 "bluetoothctl power on >/dev/null 2>&1 || true"));
            QTimer::singleShot(500, this, &ButtonsModel::requestRefresh);
        } else if (b.action == QLatin1String("toggle-power-saver")) {
            const QString now = m_powerProfile;
            if (now == QLatin1String("power-saver")) {
                setPowerProfile(m_profileBeforeSaving.isEmpty()
                                    ? QStringLiteral("balanced")
                                    : m_profileBeforeSaving);
            } else {
                m_profileBeforeSaving = now;
                setPowerProfile(QStringLiteral("power-saver"));
            }
        } else if (b.action == QLatin1String("clear-all")) {
            if (m_history) {
                m_history->clearAll();
            }
        } else if (b.action == QLatin1String("lock")) {
            /* No single lock command exists across compositors. Try the
               common ones in order rather than hardcoding one and being
               wrong everywhere else. */
            runCommand(QStringLiteral(
                "loginctl lock-session 2>/dev/null || hyprlock 2>/dev/null || "
                "swaylock 2>/dev/null || qdbus6 org.kde.screensaver /ScreenSaver Lock"));
        } else if (b.action == QLatin1String("reboot")) {
            runCommand(QStringLiteral("systemctl reboot"));
        } else if (b.action == QLatin1String("poweroff")) {
            runCommand(QStringLiteral("systemctl poweroff"));
        } else if (b.action == QLatin1String("logout")) {
            runCommand(QStringLiteral("loginctl terminate-session \"$XDG_SESSION_ID\""));
        } else {
            qWarning("glassosd: unknown Action '%s' on button '%s'",
                     qUtf8Printable(b.action), qUtf8Printable(b.name));
        }
        return;
    }

    runCommand(b.command);
}
