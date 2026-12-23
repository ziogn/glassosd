/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "notifyconfig.h"

#include <KConfigGroup>
#include <KLocalizedString>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QProcess>

#include <cmath>
#include <limits>

namespace
{
enum class Kind { Bool, Int, Enum };

struct SettingSpec {
    QString key;
    Kind kind;
    QVariant defaultValue;
    int minimum;
    QStringList choices;
    QString group = QStringLiteral("Notifications");
    int maximum = std::numeric_limits<int>::max();
};

/* The keys the configuration view manages: the 20 [Notifications] keys and
   the four [Appearance] popup placement and panel width keys. Defaults match
   man/glassosdrc.5. */
const QList<SettingSpec> &specs()
{
    static const QList<SettingSpec> list = {
        {QStringLiteral("Language"), Kind::Enum,
         QStringLiteral("system"), 0,
         {QStringLiteral("system"), QStringLiteral("en"), QStringLiteral("zh_CN")}},
        {QStringLiteral("Enabled"), Kind::Bool, true, 0, {}},
        {QStringLiteral("Limit"), Kind::Int, 4, 0, {}},
        {QStringLiteral("HistoryLength"), Kind::Int, 200, 1, {}},
        {QStringLiteral("Timeout"), Kind::Int, 6000, 0, {}},
        {QStringLiteral("TimeoutLow"), Kind::Int, 4000, 0, {}},
        {QStringLiteral("TimeoutCritical"), Kind::Int, 0, 0, {}},
        {QStringLiteral("HoverPause"), Kind::Bool, true, 0, {}},
        {QStringLiteral("IndicateHidden"), Kind::Bool, true, 0, {}},
        {QStringLiteral("CoalesceThreshold"), Kind::Int, 3, 0, {}},
        {QStringLiteral("CoalesceWindowMs"), Kind::Int, 20000, 0, {}},
        {QStringLiteral("AutoCollapseOver"), Kind::Int, 3, 0, {}},
        {QStringLiteral("IdleThresholdMs"), Kind::Int, 120000, 0, {}},
        {QStringLiteral("NewestFirst"), Kind::Bool, false, 0, {}},
        {QStringLiteral("SnoozeMinutes"), Kind::Int, 10, 0, {}},
        {QStringLiteral("QuietWhileBusy"), Kind::Bool, false, 0, {}},
        {QStringLiteral("JobProgress"), Kind::Bool, true, 0, {}},
        {QStringLiteral("AppProgress"), Kind::Bool, true, 0, {}},
        {QStringLiteral("LockscreenPrivacy"), Kind::Enum,
         QStringLiteral("show"), 0,
         {QStringLiteral("show"), QStringLiteral("hide-content"), QStringLiteral("hide")}},
        {QStringLiteral("Portal"), Kind::Bool, true, 0, {}},
        {QStringLiteral("NotifyPosition"), Kind::Enum,
         QStringLiteral("top-right"), 0,
         {QStringLiteral("top-left"), QStringLiteral("top-centre"),
          QStringLiteral("top-right"), QStringLiteral("bottom-left"),
          QStringLiteral("bottom-centre"), QStringLiteral("bottom-right")},
         QStringLiteral("Appearance")},
        {QStringLiteral("NotifyMarginX"), Kind::Int, 0, 0, {},
         QStringLiteral("Appearance"), 2000},
        {QStringLiteral("NotifyMarginY"), Kind::Int, 0, 0, {},
         QStringLiteral("Appearance"), 2000},
        {QStringLiteral("NotifyWidth"), Kind::Int, 380, 240, {},
         QStringLiteral("Appearance"), 900},
    };
    return list;
}

const SettingSpec *specFor(const QString &key)
{
    for (const SettingSpec &spec : specs()) {
        if (spec.key == key) {
            return &spec;
        }
    }
    return nullptr;
}

QVariant readOne(const KConfigGroup &group, const SettingSpec &spec)
{
    switch (spec.kind) {
    case Kind::Bool:
        return group.readEntry(spec.key, spec.defaultValue.toBool());
    case Kind::Int: {
        const int value = group.readEntry(spec.key, spec.defaultValue.toInt());
        /* Keep an invalid hand-edited value from putting the control in a
           state the view does not accept. It is not written back unless the
           user edits this key. */
        return qBound(spec.minimum, value, spec.maximum);
    }
    case Kind::Enum: {
        const QString value = group.readEntry(spec.key, spec.defaultValue.toString());
        return spec.choices.contains(value) ? value : spec.defaultValue.toString();
    }
    }
    return spec.defaultValue;
}

bool normalise(const SettingSpec &spec, const QVariant &value, QVariant *out, QString *error)
{
    switch (spec.kind) {
    case Kind::Bool:
        if (value.typeId() != QMetaType::Bool) {
            *error = i18n("%1 must be true or false", spec.key);
            return false;
        }
        *out = value.toBool();
        return true;
    case Kind::Int: {
        qlonglong number = 0;
        const int type = value.typeId();
        if (type == QMetaType::Int || type == QMetaType::Long || type == QMetaType::LongLong) {
            number = value.toLongLong();
        } else if (type == QMetaType::UInt || type == QMetaType::ULong || type == QMetaType::ULongLong) {
            const qulonglong raw = value.toULongLong();
            if (raw > static_cast<qulonglong>(std::numeric_limits<int>::max())) {
                *error = i18n("%1 is too large", spec.key);
                return false;
            }
            number = static_cast<qlonglong>(raw);
        } else if (type == QMetaType::Double) {
            const double raw = value.toDouble();
            if (!std::isfinite(raw) || std::floor(raw) != raw
                || raw < std::numeric_limits<int>::min()
                || raw > std::numeric_limits<int>::max()) {
                *error = i18n("%1 must be a whole number", spec.key);
                return false;
            }
            number = static_cast<qlonglong>(raw);
        } else {
            *error = i18n("%1 must be a whole number", spec.key);
            return false;
        }
        if (number > std::numeric_limits<int>::max()) {
            *error = i18n("%1 is too large", spec.key);
            return false;
        }
        if (number < spec.minimum) {
            *error = spec.minimum > 0
                ? i18n("%1 must be at least %2", spec.key, spec.minimum)
                : i18n("%1 must not be negative", spec.key);
            return false;
        }
        if (number > spec.maximum) {
            *error = i18n("%1 must be at most %2", spec.key, spec.maximum);
            return false;
        }
        *out = static_cast<int>(number);
        return true;
    }
    case Kind::Enum:
        if (value.typeId() != QMetaType::QString) {
            *error = i18n("%1 must be one of %2",
                           spec.key, spec.choices.join(QStringLiteral(", ")));
            return false;
        }
        if (!spec.choices.contains(value.toString())) {
            *error = i18n("%1 must be one of %2",
                           spec.key, spec.choices.join(QStringLiteral(", ")));
            return false;
        }
        *out = value.toString();
        return true;
    }
    return false;
}
} // namespace

QVariant NotifyConfig::defaultValueFor(const QString &key)
{
    const SettingSpec *spec = specFor(key);
    return spec ? spec->defaultValue : QVariant();
}

QVariant NotifyConfig::defaultValue(const QString &key) const
{
    return defaultValueFor(key);
}

bool NotifyConfig::normaliseValue(const QString &key, const QVariant &value,
                                  QVariant *out, QString *error)
{
    const SettingSpec *spec = specFor(key);
    if (!spec) {
        if (error) {
            *error = i18n("Unknown setting: %1", key);
        }
        return false;
    }
    return normalise(*spec, value, out, error);
}

NotifyConfig::NotifyConfig(QObject *parent)
    : QObject(parent)
    , m_config(KSharedConfig::openConfig(QStringLiteral("glassosdrc")))
{
    m_values = readAll();
}

bool NotifyConfig::languageSwitchLive() const
{
#ifdef GLASSOSD_LIVE_LANGUAGE_SWITCH
    return true;
#else
    return false;
#endif
}

QVariantMap NotifyConfig::readAll() const
{
    m_config->reparseConfiguration();
    QVariantMap values;
    for (const SettingSpec &spec : specs()) {
        const KConfigGroup group(m_config, spec.group);
        values.insert(spec.key, readOne(group, spec));
    }
    return values;
}

void NotifyConfig::reload()
{
    m_config->reparseConfiguration();
    QVariantMap values;
    for (const SettingSpec &spec : specs()) {
        const KConfigGroup group(m_config, spec.group);
        values.insert(spec.key, readOne(group, spec));
    }
    setError(QString());
    m_values = values;
    Q_EMIT valuesChanged();
}

bool NotifyConfig::setValue(const QString &key, const QVariant &value)
{
    const SettingSpec *spec = specFor(key);
    if (!spec) {
        setError(i18n("Unknown setting: %1", key));
        return false;
    }

    QVariant normalised;
    QString reason;
    if (!normalise(*spec, value, &normalised, &reason)) {
        setError(reason);
        return false;
    }

    /* Reparse before writing, matching AppSettings: glassosdctl or a hand
       edit may have changed the file since the view opened, and syncing a
       stale copy would lose it. Only the key that changed is written. */
    m_config->reparseConfiguration();
    if (!m_config->isConfigWritable(false)) {
        setError(i18n("Could not write ~/.config/glassosdrc"));
        return false;
    }

    KConfigGroup group(m_config, spec->group);
    switch (spec->kind) {
    case Kind::Bool:
        group.writeEntry(spec->key, normalised.toBool());
        break;
    case Kind::Int:
        group.writeEntry(spec->key, normalised.toInt());
        break;
    case Kind::Enum:
        group.writeEntry(spec->key, normalised.toString());
        break;
    }
    m_config->sync();

    /* Read it back from disk. KConfig::sync() reports nothing, so a failed
       flush would otherwise look like a successful save and the control would
       hold a value the daemon never sees. */
    m_config->reparseConfiguration();
    const KConfigGroup check(m_config, spec->group);
    if (readOne(check, *spec) != normalised) {
        setError(i18n("Could not save %1 to ~/.config/glassosdrc", spec->key));
        return false;
    }

    setError(QString());
    reload();
    return true;
}

void NotifyConfig::setError(const QString &message)
{
    if (m_error == message) {
        return;
    }
    m_error = message;
    Q_EMIT errorChanged();
}

bool NotifyConfig::restartDaemon()
{
    if (!QProcess::startDetached(QStringLiteral("systemctl"),
                                 {QStringLiteral("--user"), QStringLiteral("restart"),
                                  QStringLiteral("glassosd.service")})) {
        setError(i18n("Could not restart glassosd"));
        return false;
    }
    setError(QString());
    return true;
}

bool NotifyConfig::sendTestNotification()
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        setError(i18n("Could not send test notification"));
        return false;
    }
    QDBusMessage notice = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.Notifications"),
        QStringLiteral("/org/freedesktop/Notifications"),
        QStringLiteral("org.freedesktop.Notifications"),
        QStringLiteral("Notify"));
    notice.setArguments({QStringLiteral("glassosd"), 0u, QStringLiteral("dialog-information"),
                         i18n("Test notification"),
                         i18n("This is a test notification from the notification settings."),
                         QStringList(), QVariantMap(), -1});
    auto *watcher = new QDBusPendingCallWatcher(bus.asyncCall(notice), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this](QDBusPendingCallWatcher *call) {
                call->deleteLater();
                setError(call->isError() ? i18n("Could not send test notification") : QString());
            });
    setError(QString());
    return true;
}
