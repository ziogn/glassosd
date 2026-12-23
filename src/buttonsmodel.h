/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

/*
    The quick-action grid in the notification centre — swaync's buttons-grid.

    Configured as [Button <name>] groups in glassosdrc, matching the shape of
    the existing [Rule <name>] groups rather than inventing a second config
    format for the same job:

        [Button wifi]
        Icon=wifi
        Command=kitty -e nmtui
        Tooltip=Network
        Order=0

        [Button dnd]
        Icon=dnd
        Action=toggle-dnd          # built-in, needs no external program
        Order=2

    `Action` is one of the built-ins (toggle-dnd, toggle-wifi, toggle-bluetooth,
    toggle-power-saver, clear-all, lock, reboot, poweroff, logout); `Command`
    runs an arbitrary program. A button naming both
    prefers the built-in, because a built-in cannot be mis-typed into something
    that silently does nothing.
*/
#pragma once

#include <KSharedConfig>
#include <QAbstractListModel>
#include <QQmlEngine>

class NotificationModel;
class HistoryModel;
class QProcess;
class QTimer;

struct QuickButton {
    QString name;
    QString icon;
    QString label;
    /* How many columns of the grid this button takes. A button wide enough to
       carry a written label as well as its glyph is the difference between a
       row of anonymous symbols and a control you can read, so the ones that
       matter can be given the room. */
    int span = 1;
    QString tooltip;
    QString command;
    QString action;
    int order = 0;
};

class ButtonsModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(int perRow READ perRow NOTIFY changed)
    Q_PROPERTY(int count READ rowCount NOTIFY changed)

public:
    enum Roles {
        NameRole = Qt::UserRole + 1,
        IconRole,
        LabelRole,
        TooltipRole,
        ToggleRole,   // renders as a state toggle rather than a plain button
        ActiveRole,   // current state, for toggles
        SpanRole,     // how many grid columns this button occupies
    };

    explicit ButtonsModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex & = {}) const override { return int(m_buttons.size()); }
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int perRow() const { return m_perRow; }

    /* Bound so toggles can report and change live state without the QML
       needing to know which built-ins are stateful. */
    void setTargets(NotificationModel *notifications, HistoryModel *history);

    Q_INVOKABLE void activate(int row);

    void load();

    /* Polling is driven by the notification centre's visibility: nmcli,
       rfkill and the power-profile property query only run while someone is
       looking at the grid. Opening the panel refreshes immediately. */
    Q_INVOKABLE void setPolling(bool polling);

Q_SIGNALS:
    void changed();

private:
    void runCommand(const QString &command) const;

    /* data(ActiveRole) only ever reports the cached state below: nmcli and
       rfkill are queried in the background (QProcess, never waited on), and
       the power profile is read asynchronously and tracked through its
       PropertiesChanged signal. A failed query leaves the last known value
       in place; an unknown state starts out as off. */
    void requestRefresh();
    void refreshWifi();
    void refreshBluetooth();
    void refreshPowerProfile();
    void issuePowerGet(int serviceIndex, bool triedOther);
    void finishPowerGet();
    void setPowerProfile(const QString &profile);
    void issuePowerSet(const QString &profile, quint64 seq, int serviceIndex,
                       bool triedOther);
    void applyPowerProfile(const QString &profile);
    void emitActiveChanged();
    Q_SLOT void onPowerProfilesPropertiesChanged(const QString &interface,
                                                 const QVariantMap &changed,
                                                 const QStringList &invalidated);

    KSharedConfig::Ptr m_config;
    std::vector<QuickButton> m_buttons;
    int m_perRow = 5;
    /* What to go back to when power saving is switched off again. Someone on
       "performance" who saves power for a while expects performance back, not
       "balanced" — and the profile daemon does not remember for us. Session
       lifetime only; on a fresh start there is nothing to restore and
       "balanced" is the safe answer. */
    mutable QString m_profileBeforeSaving;
    QProcess *m_wifiProcess = nullptr;
    QProcess *m_btProcess = nullptr;
    QTimer *m_refreshTimer = nullptr;
    bool m_polling = false;
    bool m_wifiOn = false;
    bool m_btOn = false;
    QString m_powerProfile;
    bool m_needWifi = false;
    bool m_needBluetooth = false;
    bool m_needPowerProfile = false;
    bool m_wifiDirty = false;
    bool m_btDirty = false;
    bool m_powerGetInFlight = false;
    bool m_powerGetDirty = false;
    /* Which of the two power-profile service names answered last; the other
       is tried when a request against this one fails. */
    int m_profilesServiceIndex = 0;
    /* Get and Set have independent sequence numbers so a poll cannot
       invalidate the reply of a user-initiated Set. */
    quint64 m_powerGetSeq = 0;
    quint64 m_powerSetSeq = 0;
    NotificationModel *m_notifications = nullptr;
    HistoryModel *m_history = nullptr;
    QMetaObject::Connection m_dndConnection;
};
