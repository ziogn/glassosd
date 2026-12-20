/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    Per-app notification settings, exposed to QML.

    These are not a new mechanism: each toggle writes a rule into glassosdrc,
    the same rules engine that already drives stack tags and timeouts. So the
    settings UI and a hand-edited config file cannot disagree, and anything the
    UI can do is equally doable from glassosdctl.

    The panel deliberately offers four *outcomes* rather than the rule keys
    behind them. "timeout=0" and "history_ignore=true" are precise and mean
    nothing to someone who has not read the rules documentation; "Never expire"
    and "Ignore" are what the person actually wants. Each outcome is still one
    rule key (Ignore is the one exception, and says why below), so the mapping
    stays inspectable in the config file.
*/
#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QQmlEngine>
#include <QVariant>

class AppSettings : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
public:
    explicit AppSettings(QObject *parent = nullptr);

    /* Mute: no popup, still recorded. Almost always what people mean by
       "shut this app up" — they still want to find it later. */
    Q_INVOKABLE bool muted(const QString &appName) const;
    Q_INVOKABLE void setMuted(const QString &appName, bool on);

    /* Ignore: dropped entirely, neither shown nor recorded.

       This is the one control that writes two keys. history_ignore on its own
       means "show it but keep no record", which is a legitimate hand-written
       rule for transient things, but it is not what anybody choosing "Ignore"
       in a settings panel is asking for. So Ignore owns skip_display too for
       as long as it is on, and the Mute row goes read-only to show that.
       Turning Ignore back off therefore clears Mute as well; set Mute again if
       that is what you wanted. Hand-written rules can still use either key on
       its own — this coupling lives in the UI, not in the rules engine. */
    Q_INVOKABLE bool ignored(const QString &appName) const;
    Q_INVOKABLE void setIgnored(const QString &appName, bool on);

    /* Never expire: the popup stays until it is dismissed. timeout=0 is the
       freedesktop spec's own encoding of that, not an invention here. */
    Q_INVOKABLE bool neverExpires(const QString &appName) const;
    Q_INVOKABLE void setNeverExpires(const QString &appName, bool on);

    /* Always collapsed: this app's group opens folded in the centre, however
       few entries it has. For an app that is merely chatty rather than
       unwanted — where AutoCollapseOver has not kicked in yet but you still
       do not want it taking the panel. */
    Q_INVOKABLE bool alwaysCollapsed(const QString &appName) const;
    Q_INVOKABLE void setAlwaysCollapsed(const QString &appName, bool on);

    /* Per-app settings exposed by the application management page. Keys are
       the names of the matching global [Notifications] keys where one exists,
       and each value is normalised with NotifyConfig's own default and
       validation rules before it is written into the app's rule group.

       Supported: Enabled, Timeout, TimeoutLow, TimeoutCritical,
       SnoozeMinutes, AlwaysCollapsed and Ignored. Everything else the global
       panel offers has no representation in the rule engine and is
       deliberately absent. */
    Q_INVOKABLE QVariant value(const QString &appName, const QString &key) const;
    Q_INVOKABLE bool setAppValue(const QString &appName, const QString &key,
                                 const QVariant &value);

    /* Bumped on every successful write so QML bindings that called value()
       re-read it; KConfig gives us no change notification of its own. */
    Q_PROPERTY(int revision READ revision NOTIFY rulesChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    int revision() const { return m_revision; }
    QString error() const { return m_error; }

Q_SIGNALS:
    void rulesChanged();
    void errorChanged();

private:
    QString groupFor(const QString &appName) const;
    QString urgencyGroupFor(const QString &appName, int urgency) const;
    void setError(const QString &message);
    void finishWrite();
    KSharedConfig::Ptr m_config;
    int m_revision = 0;
    QString m_error;
};
