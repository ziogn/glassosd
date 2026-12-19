/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "themeconfig.h"

#include "theme.h"

#include <KConfigGroup>

#include <QColor>
#include <QDir>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSet>

namespace
{
const QString kDefaultAccent = QStringLiteral("#3daee9");

/* A listed theme is always a NAME.json in one of the search directories.
   Refuse path separators so a name from QML can never point elsewhere. */
QString themePath(const QString &name)
{
    if (name.isEmpty() || QFileInfo(name).fileName() != name) {
        return {};
    }
    const QString fileName = name + QStringLiteral(".json");
    for (const QString &dir : Theme::searchPaths()) {
        const QString candidate = dir + QLatin1Char('/') + fileName;
        const QFileInfo info(candidate);
        if (info.isFile() && info.isReadable()) {
            return candidate;
        }
    }
    return {};
}
} // namespace

ThemeConfig::ThemeConfig(QObject *parent)
    : QObject(parent)
    , m_config(KSharedConfig::openConfig(QStringLiteral("glassosdrc")))
{
    reload();
}

void ThemeConfig::readState()
{
    m_config->reparseConfiguration();
    const KConfigGroup g(m_config, QStringLiteral("Appearance"));

    m_currentTheme = g.readEntry("ThemeFile", QString()).trimmed();

    const QString scheme = g.readEntry("Theme", QStringLiteral("dark"))
                               .trimmed().toLower();
    m_colorScheme = (scheme == QLatin1String("light")) ? QStringLiteral("light")
                                                        : QStringLiteral("dark");

    /* The raw value is kept for display: Appearance darkens a light-mode
       accent to clear contrast, but the field should still show what is
       stored in the file. An empty or invalid value means no override. */
    const QString rawAccent = g.readEntry("AccentColor", QString()).trimmed();
    const QColor parsed(rawAccent);
    m_accentOverridden = !rawAccent.isEmpty();
    m_accentColor = (m_accentOverridden && parsed.isValid()) ? parsed.name()
                                                            : kDefaultAccent;
}

void ThemeConfig::scanThemes()
{
    QVariantList themes;
    QSet<QString> seen;

    for (const QString &dirPath : Theme::searchPaths()) {
        QDir dir(dirPath);
        if (!dir.exists()) {
            continue;
        }
        const QFileInfoList files = dir.entryInfoList({QStringLiteral("*.json")},
                                                      QDir::Files | QDir::Readable,
                                                      QDir::Name);
        for (const QFileInfo &info : files) {
            const QString name = info.completeBaseName();
            if (name.isEmpty() || seen.contains(name)) {
                continue;
            }
            seen.insert(name);

            bool selected = m_currentTheme == name
                || m_currentTheme == name + QStringLiteral(".json");
            if (!selected && QFileInfo(m_currentTheme).isAbsolute()) {
                selected = QFileInfo(m_currentTheme).canonicalFilePath()
                    == info.canonicalFilePath();
            }

            QVariantMap entry;
            entry.insert(QStringLiteral("name"), name);
            entry.insert(QStringLiteral("path"), info.absoluteFilePath());
            entry.insert(QStringLiteral("selected"), selected);
            themes.append(entry);
        }
    }
    m_themes = themes;
}

void ThemeConfig::reload()
{
    readState();
    scanThemes();
    setError(QString());
    Q_EMIT themesChanged();
    Q_EMIT currentThemeChanged();
    Q_EMIT colorSchemeChanged();
    Q_EMIT accentChanged();
}

bool ThemeConfig::writeAppearanceValue(const QString &key, const QString &value)
{
    /* Reparse first for the same reason NotifyConfig does: glassosdctl or a
       hand edit may have changed another key since the view opened, and
       syncing a stale copy would lose it. */
    m_config->reparseConfiguration();
    if (!m_config->isConfigWritable(false)) {
        setError(QStringLiteral("Could not write ~/.config/glassosdrc"));
        return false;
    }

    KConfigGroup group(m_config, QStringLiteral("Appearance"));
    if (value.isNull()) {
        group.deleteEntry(key);
    } else {
        group.writeEntry(key, value);
    }
    m_config->sync();

    m_config->reparseConfiguration();
    const KConfigGroup check(m_config, QStringLiteral("Appearance"));
    const bool saved = value.isNull()
        ? !check.hasKey(key)
        : check.readEntry(key, QString()) == value;
    if (!saved) {
        setError(QStringLiteral("Could not save %1 to ~/.config/glassosdrc").arg(key));
        return false;
    }
    return true;
}

bool ThemeConfig::setTheme(const QString &name)
{
    const QString wanted = name.trimmed();
    if (!wanted.isEmpty() && themePath(wanted).isEmpty()) {
        setError(QStringLiteral("Unknown theme: %1").arg(wanted));
        return false;
    }

    /* A null QString tells writeAppearanceValue to remove the key. An empty
       value would still count as "set" and keep looking for a missing file. */
    if (!writeAppearanceValue(QStringLiteral("ThemeFile"),
                              wanted.isEmpty() ? QString() : wanted)) {
        return false;
    }
    reload();
    return true;
}

bool ThemeConfig::setColorScheme(const QString &scheme)
{
    const QString wanted = scheme.trimmed().toLower();
    if (wanted != QLatin1String("dark") && wanted != QLatin1String("light")) {
        setError(QStringLiteral("Theme must be dark or light"));
        return false;
    }
    if (!writeAppearanceValue(QStringLiteral("Theme"), wanted)) {
        return false;
    }
    reload();
    return true;
}

bool ThemeConfig::setAccentColor(const QString &color)
{
    const QString raw = color.trimmed();
    if (raw.isEmpty()) {
        if (!writeAppearanceValue(QStringLiteral("AccentColor"), QString())) {
            return false;
        }
        reload();
        return true;
    }

    static const QRegularExpression hex(
        QStringLiteral("^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$"));
    if (!hex.match(raw).hasMatch()) {
        setError(QStringLiteral("AccentColor must be a hex colour such as #3daee9"));
        return false;
    }
    const QColor parsed(raw);
    if (!parsed.isValid()) {
        setError(QStringLiteral("AccentColor must be a hex colour such as #3daee9"));
        return false;
    }
    if (!writeAppearanceValue(QStringLiteral("AccentColor"), parsed.name())) {
        return false;
    }
    reload();
    return true;
}

void ThemeConfig::setError(const QString &message)
{
    if (m_error == message) {
        return;
    }
    m_error = message;
    Q_EMIT errorChanged();
}
