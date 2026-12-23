/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    The notification settings exposed to the built-in configuration view.

    Most values live in the [Notifications] group of ~/.config/glassosdrc, the
    same file glassosdctl and hand edits write; popup placement, margins and
    the shared panel width live in [Appearance]. This class only reads the keys the view manages and
    writes back the single key a control changed; other groups and keys are
    left alone. DoNotDisturb is deliberately not part of this set: it is
    runtime state that glassosd itself persists.
*/
#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QQmlEngine>
#include <QVariantMap>

class NotifyConfig : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    /* Current settings, with defaults filled in for keys missing from the
       file. Replace the whole map on reload/changed so QML bindings refresh. */
    Q_PROPERTY(QVariantMap values READ values NOTIFY valuesChanged)
    /* Empty when the last write succeeded; a human-readable reason otherwise. */
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    /* Whether changing Language updates the running interface immediately. */
    Q_PROPERTY(bool languageSwitchLive READ languageSwitchLive CONSTANT)

public:
    explicit NotifyConfig(QObject *parent = nullptr);

    QVariantMap values() const { return m_values; }
    QString error() const { return m_error; }
    bool languageSwitchLive() const;

    /* Re-read from disk. Called whenever the configuration view opens, and
       after a write, so a value changed by glassosdctl or by hand is picked
       up instead of being overwritten from a stale copy. */
    Q_INVOKABLE void reload();

    /* Validate and persist one key. Returns false without writing anything
       when the key is unknown or the value is not acceptable. */
    Q_INVOKABLE bool setValue(const QString &key, const QVariant &value);

    /* Default value for a known setting key, exposed so the configuration
       view can reset a control without duplicating the defaults. */
    Q_INVOKABLE QVariant defaultValue(const QString &key) const;

    /* Restart the glassosd user service through systemd, the same way
       glassosdctl restart does. Returns false and sets error() when the
       command could not be started. */
    Q_INVOKABLE bool restartDaemon();

    /* Send one notification through org.freedesktop.Notifications so the
       current popup settings can be previewed. Returns false and sets error()
       when the session bus is unavailable or the call fails. */
    Q_INVOKABLE bool sendTestNotification();

    /* The default and validation rules for a setting key. Shared with the
       per-app settings panel so an application value is accepted, clamped and
       rejected exactly like the corresponding global value. */
    static QVariant defaultValueFor(const QString &key);
    static bool normaliseValue(const QString &key, const QVariant &value,
                               QVariant *out, QString *error);

Q_SIGNALS:
    void valuesChanged();
    void errorChanged();

private:
    void setError(const QString &message);
    QVariantMap readAll() const;

    KSharedConfig::Ptr m_config;
    QVariantMap m_values;
    QString m_error;
};
