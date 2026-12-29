/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "appsettings.h"

#include "notifyconfig.h"

#include <KConfigGroup>
#include <KLocalizedString>

#include <QMetaType>

AppSettings::AppSettings(QObject *parent)
    : QObject(parent)
    , m_config(KSharedConfig::openConfig(QStringLiteral("glassosdrc")))
{
}

QString AppSettings::groupFor(const QString &appName) const
{
    /* Namespaced so UI-created rules are obviously distinct from hand-written
       ones, and so clearing them cannot clobber a rule someone crafted. */
    return QStringLiteral("Rule app-%1").arg(appName);
}

QString AppSettings::urgencyGroupFor(const QString &appName, int urgency) const
{
    /* A separate group, because match_urgency is a matcher on the whole rule
       and the main group's actions (mute, ignore, collapse) must keep applying
       to every priority. Sorted by group name, this one runs after the main
       rule, so its timeout refines the general one. */
    return groupFor(appName) + (urgency == 0 ? QStringLiteral(" low")
                                             : QStringLiteral(" critical"));
}

namespace
{
/* Every setter needs the matcher written alongside its action, or the rule
   group exists but matches nothing. Reparse first: the config file is also
   written by glassosdctl and by hand, and a stale in-memory copy would drop
   whatever changed there when this group is synced back. */
KConfigGroup writable(const KSharedConfig::Ptr &config, const QString &group,
                      const QString &appName, int urgency = -1)
{
    config->reparseConfiguration();
    KConfigGroup g(config, group);
    g.writeEntry("appname", appName);
    if (urgency >= 0) {
        g.writeEntry("match_urgency", urgency);
    }
    return g;
}

/* A rule group with a matcher and no actions left is dead weight in the file
   and, worse, reads as "this app is configured" when nothing is configured.
   Once the last action is cleared, take the group with it — but only when
   `appname` is genuinely all that is left, so a rule somebody hand-wrote into
   this namespace with matchers or actions we do not know about survives. */
void pruneIfEmpty(KConfigGroup &g)
{
    const QStringList keys = g.keyList();
    if (keys.size() == 1 && keys.first() == QLatin1String("appname")) {
        g.deleteGroup();
    }
}

/* Booleans are stored only when true. Writing `skip_display=false` would work,
   but it leaves the file full of rules that say nothing, and it defeats
   pruneIfEmpty above. */
void writeFlag(KConfigGroup &g, const char *key, bool on)
{
    if (on) {
        g.writeEntry(key, true);
    } else {
        g.deleteEntry(key);
    }
}
} // namespace

void AppSettings::setError(const QString &message)
{
    if (m_error == message) {
        return;
    }
    m_error = message;
    Q_EMIT errorChanged();
}

void AppSettings::finishWrite()
{
    m_config->sync();
    ++m_revision;
    setError(QString());
    Q_EMIT rulesChanged();
}

bool AppSettings::muted(const QString &appName) const
{
    KConfigGroup g(m_config, groupFor(appName));
    return g.readEntry("skip_display", false);
}

void AppSettings::setMuted(const QString &appName, bool on)
{
    KConfigGroup g = writable(m_config, groupFor(appName), appName);
    /* Ignore owns skip_display while it is on; unmuting must not leave an
       ignored app popping up. */
    const bool ignored = g.readEntry("history_ignore", false);
    writeFlag(g, "skip_display", on || ignored);
    pruneIfEmpty(g);
    finishWrite();
}

bool AppSettings::ignored(const QString &appName) const
{
    KConfigGroup g(m_config, groupFor(appName));
    return g.readEntry("history_ignore", false);
}

void AppSettings::setIgnored(const QString &appName, bool on)
{
    KConfigGroup g = writable(m_config, groupFor(appName), appName);
    writeFlag(g, "history_ignore", on);
    /* See the header: Ignore owns skip_display for as long as it is on, so
       that "ignored" cannot mean "invisible in history but still flashing on
       screen" — which is what history_ignore alone would give. */
    writeFlag(g, "skip_display", on);
    pruneIfEmpty(g);
    finishWrite();
}

bool AppSettings::neverExpires(const QString &appName) const
{
    KConfigGroup g(m_config, groupFor(appName));
    /* -2 is the rules engine's "leave the notification's own timeout alone".
       0 is the spec's "never expire". They are different states and the
       default must not be mistaken for the second. */
    return g.readEntry("timeout", -2) == 0;
}

void AppSettings::setNeverExpires(const QString &appName, bool on)
{
    KConfigGroup g = writable(m_config, groupFor(appName), appName);
    if (on) {
        g.writeEntry("timeout", 0);
    } else {
        g.deleteEntry("timeout");
    }
    pruneIfEmpty(g);
    finishWrite();
}

bool AppSettings::alwaysCollapsed(const QString &appName) const
{
    KConfigGroup g(m_config, groupFor(appName));
    return g.readEntry("always_collapsed", false);
}

void AppSettings::setAlwaysCollapsed(const QString &appName, bool on)
{
    KConfigGroup g = writable(m_config, groupFor(appName), appName);
    writeFlag(g, "always_collapsed", on);
    pruneIfEmpty(g);
    finishWrite();
}

QVariant AppSettings::value(const QString &appName, const QString &key) const
{
    const KConfigGroup g(m_config, groupFor(appName));

    if (key == QLatin1String("Enabled")) {
        return !g.readEntry("skip_display", false);
    }
    if (key == QLatin1String("Ignored")) {
        return g.readEntry("history_ignore", false);
    }
    if (key == QLatin1String("AlwaysCollapsed")) {
        return g.readEntry("always_collapsed", false);
    }
    if (key == QLatin1String("Timeout")) {
        return g.readEntry("timeout", NotifyConfig::defaultValueFor(key).toInt());
    }
    if (key == QLatin1String("TimeoutLow") || key == QLatin1String("TimeoutCritical")) {
        const int urgency = key == QLatin1String("TimeoutLow") ? 0 : 2;
        const KConfigGroup ug(m_config, urgencyGroupFor(appName, urgency));
        if (ug.hasKey("timeout")) {
            return ug.readEntry("timeout", 0);
        }
        /* An urgency-specific rule overrides the general timeout rule when
           both are present, so show what the app will actually get. */
        if (g.hasKey("timeout")) {
            return g.readEntry("timeout", 0);
        }
        return NotifyConfig::defaultValueFor(key).toInt();
    }
    if (key == QLatin1String("SnoozeMinutes")) {
        const int snooze = g.readEntry("snooze", -1);
        return snooze < 0 ? NotifyConfig::defaultValueFor(key).toInt() : snooze;
    }
    return QVariant();
}

bool AppSettings::setAppValue(const QString &appName, const QString &key,
                              const QVariant &newValue)
{
    const bool isBool = key == QLatin1String("Enabled") || key == QLatin1String("Ignored")
        || key == QLatin1String("AlwaysCollapsed");
    const bool isNumber = key == QLatin1String("Timeout") || key == QLatin1String("TimeoutLow")
        || key == QLatin1String("TimeoutCritical") || key == QLatin1String("SnoozeMinutes");
    if (!isBool && !isNumber) {
        setError(i18n("Unknown per-app setting: %1", key));
        return false;
    }

    QVariant normalised;
    if (isBool) {
        if (newValue.typeId() != QMetaType::Bool) {
            setError(i18n("%1 must be true or false", key));
            return false;
        }
        normalised = newValue.toBool();
    } else {
        /* All numeric per-app keys exist in the global spec table; reuse its
           type, range and error-message rules rather than keeping a second
           copy of the limits here. */
        QString reason;
        if (!NotifyConfig::normaliseValue(key, newValue, &normalised, &reason)) {
            setError(reason);
            return false;
        }
    }

    m_config->reparseConfiguration();
    if (key == QLatin1String("Enabled") && normalised.toBool()) {
        const KConfigGroup current(m_config, groupFor(appName));
        if (current.readEntry("history_ignore", false)) {
            /* Ignore owns skip_display; clearing it alone would leave an app
               recorded nowhere yet still popping up. Checked after reparse so
               a concurrent Ignore edit is not missed. */
            setError(i18n("Turn off Ignore before enabling popups for this app"));
            return false;
        }
    }
    if (!m_config->isConfigWritable(false)) {
        setError(i18n("Could not write ~/.config/glassosdrc"));
        return false;
    }

    if (key == QLatin1String("Enabled")) {
        KConfigGroup g = writable(m_config, groupFor(appName), appName);
        writeFlag(g, "skip_display", !normalised.toBool());
        pruneIfEmpty(g);
    } else if (key == QLatin1String("Ignored")) {
        KConfigGroup g = writable(m_config, groupFor(appName), appName);
        writeFlag(g, "history_ignore", normalised.toBool());
        writeFlag(g, "skip_display", normalised.toBool());
        pruneIfEmpty(g);
    } else if (key == QLatin1String("AlwaysCollapsed")) {
        KConfigGroup g = writable(m_config, groupFor(appName), appName);
        writeFlag(g, "always_collapsed", normalised.toBool());
        pruneIfEmpty(g);
    } else if (key == QLatin1String("Timeout")) {
        KConfigGroup g = writable(m_config, groupFor(appName), appName);
        g.writeEntry("timeout", normalised.toInt());
    } else if (key == QLatin1String("TimeoutLow")) {
        KConfigGroup g = writable(m_config, urgencyGroupFor(appName, 0), appName, 0);
        g.writeEntry("timeout", normalised.toInt());
    } else if (key == QLatin1String("TimeoutCritical")) {
        KConfigGroup g = writable(m_config, urgencyGroupFor(appName, 2), appName, 2);
        g.writeEntry("timeout", normalised.toInt());
    } else if (key == QLatin1String("SnoozeMinutes")) {
        KConfigGroup g = writable(m_config, groupFor(appName), appName);
        g.writeEntry("snooze", normalised.toInt());
    }

    m_config->sync();

    /* Read back from disk: KConfig::sync() reports nothing, so a failed flush
       would otherwise look like a successful save. */
    m_config->reparseConfiguration();
    if (value(appName, key) != normalised) {
        setError(i18n("Could not save %1 to ~/.config/glassosdrc", key));
        return false;
    }

    finishWrite();
    return true;
}
