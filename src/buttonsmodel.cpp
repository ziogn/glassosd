/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "buttonsmodel.h"

#include "historymodel.h"
#include "notificationmodel.h"

#include <KConfigGroup>

#include <QDBusConnection>
#include <QDBusInterface>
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
    m_notifications = notifications;
    m_history = history;
    if (m_notifications) {
        /* A DND toggle that does not track DND changed elsewhere is worse
           than no toggle: it shows the opposite of the truth. */
        connect(m_notifications, &NotificationModel::doNotDisturbChanged, this, [this] {
            if (!m_buttons.empty()) {
                Q_EMIT dataChanged(index(0), index(int(m_buttons.size()) - 1), {ActiveRole});
            }
        });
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

    if (m_needWifi || m_needBluetooth || m_needPowerProfile) {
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
        return;
    }
    auto *p = new QProcess(this);
    m_wifiProcess = p;
    connect(p, &QProcess::finished, this,
            [this, p](int exitCode, QProcess::ExitStatus status) {
                if (m_wifiProcess == p) {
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
            });
    connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            if (m_wifiProcess == p) {
                m_wifiProcess = nullptr;
            }
            p->deleteLater();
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
        return;
    }
    auto *p = new QProcess(this);
    m_btProcess = p;
    connect(p, &QProcess::finished, this,
            [this, p](int exitCode, QProcess::ExitStatus status) {
                if (m_btProcess == p) {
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
            });
    connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            if (m_btProcess == p) {
                m_btProcess = nullptr;
            }
            p->deleteLater();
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

   The interface is created once and reused; if neither name is on the bus yet
   it is retried on the next refresh instead of on every data() call. */
QDBusInterface *ButtonsModel::ensureProfilesInterface()
{
    if (m_profiles) {
        return m_profiles;
    }
    for (int i = 0; i < 2; ++i) {
        auto *iface = new QDBusInterface(QString::fromLatin1(kPowerProfilesNames[i]),
                                         QString::fromLatin1(kPowerProfilesPaths[i]),
                                         QString::fromLatin1(kPowerProfilesNames[i]),
                                         QDBusConnection::systemBus(), this);
        if (iface->isValid()) {
            m_profiles = iface;
            return m_profiles;
        }
        delete iface;
    }
    return nullptr;
}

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
    QDBusInterface *iface = ensureProfilesInterface();
    if (!iface) {
        return;
    }
    const quint64 seq = ++m_powerSeq;
    QDBusMessage msg = QDBusMessage::createMethodCall(
        iface->service(), iface->path(),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
    msg << iface->interface() << QStringLiteral("ActiveProfile");
    const QDBusPendingCall call = QDBusConnection::systemBus().asyncCall(msg, 1000);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, seq](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                if (seq != m_powerSeq) {
                    return;
                }
                if (reply.type() != QDBusMessage::ReplyMessage
                    || reply.arguments().isEmpty()) {
                    return;
                }
                QVariant v = reply.arguments().first();
                if (v.canConvert<QDBusVariant>()) {
                    v = v.value<QDBusVariant>().variant();
                }
                applyPowerProfile(v.toString());
            });
}

void ButtonsModel::setPowerProfile(const QString &profile)
{
    QDBusInterface *iface = ensureProfilesInterface();
    if (!iface) {
        return;
    }
    const quint64 seq = ++m_powerSeq;
    QDBusMessage msg = QDBusMessage::createMethodCall(
        iface->service(), iface->path(),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Set"));
    msg << iface->interface() << QStringLiteral("ActiveProfile")
        << QVariant::fromValue(QDBusVariant(profile));
    const QDBusPendingCall call = QDBusConnection::systemBus().asyncCall(msg, 1000);
    auto *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, seq, profile](QDBusPendingCallWatcher *w) {
                const QDBusMessage reply = w->reply();
                w->deleteLater();
                if (seq != m_powerSeq) {
                    return;
                }
                if (reply.type() != QDBusMessage::ReplyMessage) {
                    qWarning("glassosd: could not set power profile: %s",
                             qUtf8Printable(reply.errorMessage()));
                    return;
                }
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
    ++m_powerSeq;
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
