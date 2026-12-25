/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "themeconfig.h"

#include "theme.h"

#include <KConfigGroup>
#include <KLocalizedString>

#include <QColor>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QJsonValue>
#include <QRegularExpression>
#include <QSaveFile>
#include <QSet>

#include <cmath>

namespace
{
const QString kDefaultAccent = QStringLiteral("#3daee9");

enum class StyleKind { Color, Number, String };

struct StyleSpec {
    QString key;
    StyleKind kind;
    double minimum = 0.0;
    double maximum = 0.0;
};

/* The component style keys the panel can edit. These are existing Theme
   keys documented in man/glassosdrc.5; the editor never invents new ones. */
const QList<StyleSpec> &styleSpecs()
{
    static const QList<StyleSpec> list = {
        {QStringLiteral("card.background"), StyleKind::Color},
        {QStringLiteral("panel.background"), StyleKind::Color},
        {QStringLiteral("osd.background"), StyleKind::Color},
        {QStringLiteral("accent"), StyleKind::Color},
        {QStringLiteral("text.primary"), StyleKind::Color},
        {QStringLiteral("radius.card"), StyleKind::Number, 0.0, 512.0},
        {QStringLiteral("font.family"), StyleKind::String},
        {QStringLiteral("font.size"), StyleKind::Number, 1.0, 512.0},
    };
    return list;
}

const StyleSpec *styleSpecFor(const QString &key)
{
    for (const StyleSpec &spec : styleSpecs()) {
        if (spec.key == key) {
            return &spec;
        }
    }
    return nullptr;
}

bool isValidStyleColor(const QString &value)
{
    /* Theme supports @references to another key; accept the same syntax so an
       existing reference can be saved back unchanged. */
    if (value.startsWith(QLatin1Char('@'))) {
        return value.size() > 1 && !value.contains(QRegularExpression(QStringLiteral("\\s")));
    }
    static const QRegularExpression hex(
        QStringLiteral("^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"));
    if (hex.match(value).hasMatch()) {
        return true;
    }
    /* Match the forms Theme::parseColor understands, including rgba(). */
    static const QRegularExpression rgba(
        QStringLiteral("^rgba?\\(\\s*[0-9]+(?:\\.[0-9]+)?\\s*,\\s*"
                       "[0-9]+(?:\\.[0-9]+)?\\s*,\\s*[0-9]+(?:\\.[0-9]+)?\\s*"
                       "(?:,\\s*[0-9]+(?:\\.[0-9]+)?\\s*)?\\)$"),
        QRegularExpression::CaseInsensitiveOption);
    return rgba.match(value).hasMatch();
}

bool findStyleValue(const QJsonObject &root, const QString &key, QJsonValue *out)
{
    if (root.contains(key)) {
        *out = root.value(key);
        return true;
    }
    const QStringList parts = key.split(QLatin1Char('.'));
    QJsonValue current = root;
    for (const QString &part : parts) {
        if (!current.isObject()) {
            return false;
        }
        const QJsonObject object = current.toObject();
        if (!object.contains(part)) {
            return false;
        }
        current = object.value(part);
    }
    *out = current;
    return true;
}

/* Update an existing nested key in place so a theme that uses nested objects
   keeps its shape; otherwise insert at the top level (flat dotted keys win in
   Theme's lookup). */
bool updateNestedStyleValue(QJsonObject &object, const QStringList &parts,
                            int index, const QJsonValue &value)
{
    const QString &part = parts.at(index);
    if (index == parts.size() - 1) {
        if (!object.contains(part)) {
            return false;
        }
        object.insert(part, value);
        return true;
    }
    if (!object.contains(part) || !object.value(part).isObject()) {
        return false;
    }
    QJsonObject child = object.value(part).toObject();
    if (!updateNestedStyleValue(child, parts, index + 1, value)) {
        return false;
    }
    object.insert(part, child);
    return true;
}

void setStyleValueInObject(QJsonObject &root, const QString &key,
                           const QJsonValue &value)
{
    if (root.contains(key)) {
        root.insert(key, value);
        return;
    }
    if (key.contains(QLatin1Char('.'))) {
        const QStringList parts = key.split(QLatin1Char('.'));
        if (updateNestedStyleValue(root, parts, 0, value)) {
            return;
        }
    }
    root.insert(key, value);
}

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
            /* Human-readable name from the theme file's displayName (or
               title), so the picker does not have to show file names. */
            QString title = name;
            QFile themeFile(info.absoluteFilePath());
            if (themeFile.open(QIODevice::ReadOnly)) {
                QJsonParseError parseError;
                const QJsonDocument document = QJsonDocument::fromJson(themeFile.readAll(), &parseError);
                if (parseError.error == QJsonParseError::NoError && document.isObject()) {
                    const QJsonObject object = document.object();
                    const QString displayName = object.value(QStringLiteral("displayName")).toString().trimmed();
                    const QString altTitle = object.value(QStringLiteral("title")).toString().trimmed();
                    if (!displayName.isEmpty()) {
                        title = displayName;
                    } else if (!altTitle.isEmpty()) {
                        title = altTitle;
                    }
                }
            }
            entry.insert(QStringLiteral("title"), title);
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
    refreshStyleState();
    setError(QString());
    Q_EMIT themesChanged();
    Q_EMIT currentThemeChanged();
    Q_EMIT colorSchemeChanged();
    Q_EMIT accentChanged();
    Q_EMIT styleChanged();
}

void ThemeConfig::refreshStyleState()
{
    m_styleEditable = false;
    m_stylePath.clear();
    m_styleMessage.clear();
    m_styleValues.clear();

    if (m_currentTheme.isEmpty()) {
        m_styleMessage = i18n("The built-in theme has no theme file. Select a custom theme file to edit component styles.");
        return;
    }

    /* Resolve ThemeFile exactly as Theme does: an absolute path directly,
       otherwise NAME.json (and then NAME) in each search path. */
    QStringList candidates;
    if (QFileInfo(m_currentTheme).isAbsolute()) {
        candidates.append(m_currentTheme);
    } else {
        for (const QString &dir : Theme::searchPaths()) {
            candidates.append(dir + QLatin1Char('/') + m_currentTheme + QStringLiteral(".json"));
            candidates.append(dir + QLatin1Char('/') + m_currentTheme);
        }
    }

    QJsonObject root;
    QString problem;
    for (const QString &path : candidates) {
        const QFileInfo info(path);
        if (!info.isFile()) {
            continue;
        }
        if (!info.isReadable()) {
            if (problem.isEmpty()) {
                problem = i18n("Theme file is not readable: %1", path);
            }
            continue;
        }
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly)) {
            if (problem.isEmpty()) {
                problem = i18n("Could not read theme file: %1", path);
            }
            continue;
        }
        QJsonParseError parseError;
        const QJsonDocument document = QJsonDocument::fromJson(file.readAll(), &parseError);
        if (parseError.error != QJsonParseError::NoError || !document.isObject()) {
            problem = i18n("Theme file is not valid JSON: %1", path);
            continue;
        }
        m_stylePath = path;
        root = document.object();
        break;
    }

    if (m_stylePath.isEmpty()) {
        m_styleMessage = problem.isEmpty()
            ? i18n("Theme file not found: %1", m_currentTheme)
            : problem;
        return;
    }

    for (const StyleSpec &spec : styleSpecs()) {
        QJsonValue value;
        if (!findStyleValue(root, spec.key, &value)) {
            continue;
        }
        if (value.isString()) {
            m_styleValues.insert(spec.key, value.toString());
        } else if (value.isDouble()) {
            m_styleValues.insert(spec.key, QString::number(value.toDouble(), 'g', 15));
        }
    }

    if (!QFileInfo(m_stylePath).isWritable()) {
        m_styleMessage = i18n("Theme file is read-only: %1", m_stylePath);
        return;
    }
    m_styleEditable = true;
}

bool ThemeConfig::setStyleValue(const QString &key, const QString &value)
{
    const StyleSpec *spec = styleSpecFor(key);
    if (!spec) {
        setError(i18n("Unknown theme style: %1", key));
        return false;
    }
    /* Do not fall back to another file when the selected theme is built-in,
       missing, invalid or read-only; refreshStyleState already explained why
       in styleMessage. */
    if (!m_styleEditable || m_stylePath.isEmpty()) {
        setError(m_styleMessage.isEmpty()
                     ? i18n("No writable theme file is selected")
                     : m_styleMessage);
        return false;
    }

    const QString raw = value.trimmed();
    QJsonValue stored;
    switch (spec->kind) {
    case StyleKind::Color:
        if (!isValidStyleColor(raw)) {
            setError(i18n("%1 must be a colour such as #rrggbb or rgba(r, g, b, a)", spec->key));
            return false;
        }
        stored = raw;
        break;
    case StyleKind::Number: {
        bool ok = false;
        const double number = raw.toDouble(&ok);
        if (!ok || !std::isfinite(number)) {
            setError(i18n("%1 must be a number", spec->key));
            return false;
        }
        if (number < spec->minimum || number > spec->maximum) {
            setError(i18n("%1 must be between %2 and %3", spec->key,
                          QString::number(spec->minimum, 'g', 15),
                          QString::number(spec->maximum, 'g', 15)));
            return false;
        }
        stored = number;
        break;
    }
    case StyleKind::String:
        if (raw.isEmpty()) {
            setError(i18n("%1 must not be empty", spec->key));
            return false;
        }
        if (raw.contains(QLatin1Char('\n')) || raw.contains(QLatin1Char('\r'))) {
            setError(i18n("%1 must not contain line breaks", spec->key));
            return false;
        }
        stored = raw;
        break;
    }

    QFile file(m_stylePath);
    if (!file.open(QIODevice::ReadOnly)) {
        setError(i18n("Could not read theme file: %1", m_stylePath));
        return false;
    }
    QJsonParseError parseError;
    const QJsonDocument document = QJsonDocument::fromJson(file.readAll(), &parseError);
    file.close();
    if (parseError.error != QJsonParseError::NoError || !document.isObject()) {
        setError(i18n("Theme file is not valid JSON: %1", m_stylePath));
        return false;
    }

    QJsonObject root = document.object();
    setStyleValueInObject(root, spec->key, stored);

    /* QSaveFile replaces the file through rename, which can replace a file
       whose permissions are read-only; check ourselves so the user gets a
       clear error and the file keeps its contents. */
    if (!QFileInfo(m_stylePath).isWritable()) {
        setError(i18n("Theme file is read-only: %1", m_stylePath));
        return false;
    }
    QSaveFile output(m_stylePath);
    if (!output.open(QIODevice::WriteOnly)) {
        setError(i18n("Could not write theme file: %1", m_stylePath));
        return false;
    }
    const QByteArray data = QJsonDocument(root).toJson(QJsonDocument::Indented);
    if (output.write(data) != data.size() || !output.commit()) {
        setError(i18n("Could not write theme file: %1", m_stylePath));
        return false;
    }

    QFile verify(m_stylePath);
    if (!verify.open(QIODevice::ReadOnly)) {
        setError(i18n("Could not read theme file: %1", m_stylePath));
        return false;
    }
    QJsonParseError verifyError;
    const QJsonDocument verifyDocument = QJsonDocument::fromJson(verify.readAll(), &verifyError);
    QJsonValue savedValue;
    bool matches = false;
    if (verifyError.error == QJsonParseError::NoError && verifyDocument.isObject()
        && findStyleValue(verifyDocument.object(), spec->key, &savedValue)) {
        if (spec->kind == StyleKind::Number) {
            matches = savedValue.isDouble()
                && std::abs(savedValue.toDouble() - stored.toDouble()) < 1e-9;
        } else {
            matches = savedValue.isString() && savedValue.toString() == stored.toString();
        }
    }
    if (!matches) {
        setError(i18n("Could not save %1 to %2", spec->key, m_stylePath));
        return false;
    }

    refreshStyleState();
    setError(QString());
    Q_EMIT styleChanged();
    return true;
}

bool ThemeConfig::writeAppearanceValue(const QString &key, const QString &value)
{
    /* Reparse first for the same reason NotifyConfig does: glassosdctl or a
       hand edit may have changed another key since the view opened, and
       syncing a stale copy would lose it. */
    m_config->reparseConfiguration();
    if (!m_config->isConfigWritable(false)) {
        setError(i18n("Could not write ~/.config/glassosdrc"));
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
        setError(i18n("Could not save %1 to ~/.config/glassosdrc", key));
        return false;
    }
    return true;
}

bool ThemeConfig::setTheme(const QString &name)
{
    const QString wanted = name.trimmed();
    if (!wanted.isEmpty() && themePath(wanted).isEmpty()) {
        setError(i18n("Unknown theme: %1", wanted));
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
        setError(i18n("Theme must be dark or light"));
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
        setError(i18n("AccentColor must be a hex colour such as #3daee9"));
        return false;
    }
    const QColor parsed(raw);
    if (!parsed.isValid()) {
        setError(i18n("AccentColor must be a hex colour such as #3daee9"));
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
