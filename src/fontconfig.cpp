/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "fontconfig.h"

#include <KLocalizedString>

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFontDatabase>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QSaveFile>
#include <QSet>
#include <QStandardPaths>

#include <cmath>

namespace
{
const QString kPanel = QStringLiteral("panel");
const QString kPopup = QStringLiteral("popup");
const QString kTitle = QStringLiteral("title");
const QString kBody = QStringLiteral("body");

constexpr int kMinSize = 10;
constexpr int kMaxSize = 64;
constexpr double kMinSpacing = -0.5;
constexpr double kMaxSpacing = 2.0;

bool isValidWeight(int weight)
{
    switch (weight) {
    case 200:
    case 300:
    case 400:
    case 500:
    case 700:
    case 900:
        return true;
    default:
        return false;
    }
}

QString configPath()
{
    QString base = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    if (base.isEmpty()) {
        base = QDir::homePath() + QStringLiteral("/.config");
    }
    return base + QStringLiteral("/glassosd/fonts.json");
}

bool cleanFamily(const QString &family)
{
    return !family.contains(QLatin1Char('\n')) && !family.contains(QLatin1Char('\r'));
}

QJsonArray stringArray(const QStringList &list)
{
    QJsonArray array;
    for (const QString &item : list) {
        array.append(item);
    }
    return array;
}

QStringList readStringArray(const QJsonValue &value)
{
    QStringList out;
    if (!value.isArray()) {
        return out;
    }
    const QJsonArray array = value.toArray();
    for (const QJsonValue &entry : array) {
        if (entry.isString()) {
            out.append(entry.toString());
        }
    }
    return out;
}
} // namespace

FontConfig::FontConfig(QObject *parent)
    : QObject(parent)
{
    reload();
}

FontConfig::RegionMap FontConfig::defaults() const
{
    QVariantMap panel;
    panel.insert(QStringLiteral("shared"), true);
    panel.insert(QStringLiteral("titleMain"), QString());
    panel.insert(QStringLiteral("titleFallbacks"), QStringList());
    panel.insert(QStringLiteral("bodyMain"), QString());
    panel.insert(QStringLiteral("bodyFallbacks"), QStringList());
    panel.insert(QStringLiteral("titleSize"), 14);
    panel.insert(QStringLiteral("titleWeight"), 700);
    panel.insert(QStringLiteral("titleSpacing"), 1.0);
    panel.insert(QStringLiteral("bodySize"), 12);
    panel.insert(QStringLiteral("bodyWeight"), 400);
    panel.insert(QStringLiteral("bodySpacing"), 1.0);

    RegionMap root;
    root.insert(kPanel, panel);
    root.insert(kPopup, panel);
    return root;
}

QStringList FontConfig::installedFonts() const
{
    return QFontDatabase::families();
}

QString FontConfig::systemFontFamily() const
{
    return QFontDatabase::systemFont(QFontDatabase::GeneralFont).family();
}

bool FontConfig::familyAvailable(const QString &family) const
{
    if (family.isEmpty()) {
        return false;
    }
    return QFontDatabase::families().contains(family);
}

void FontConfig::setError(const QString &message)
{
    if (m_error == message) {
        return;
    }
    m_error = message;
    Q_EMIT errorChanged();
}

FontConfig::Region *FontConfig::regionFor(const QString &region)
{
    if (region == kPanel || region == kPopup) {
        return &m_regions[region];
    }
    return nullptr;
}

const FontConfig::Region *FontConfig::regionFor(const QString &region) const
{
    if (region == kPanel || region == kPopup) {
        return &m_regions.constFind(region).value();
    }
    return nullptr;
}

QVariantMap FontConfig::sanitiseRegion(const QVariantMap &raw, bool *hadProblem) const
{
    const QVariantMap fallback = defaults().value(kPanel);
    QVariantMap out = fallback;
    auto noteProblem = [hadProblem]() {
        if (hadProblem) {
            *hadProblem = true;
        }
    };

    if (raw.contains(QStringLiteral("shared"))) {
        const QVariant shared = raw.value(QStringLiteral("shared"));
        if (shared.typeId() == QMetaType::Bool) {
            out.insert(QStringLiteral("shared"), shared.toBool());
        } else {
            noteProblem();
        }
    }

    for (const QString &role : {kTitle, kBody}) {
        const QString mainKey = role + QStringLiteral("Main");
        const QString fallbacksKey = role + QStringLiteral("Fallbacks");
        if (raw.contains(mainKey)) {
            const QVariant main = raw.value(mainKey);
            if (main.typeId() == QMetaType::QString && cleanFamily(main.toString())) {
                out.insert(mainKey, main.toString());
            } else {
                noteProblem();
            }
        }
        if (raw.contains(fallbacksKey)) {
            const QVariant listValue = raw.value(fallbacksKey);
            if (listValue.typeId() == QMetaType::QStringList) {
                QStringList list;
                bool ok = true;
                for (const QString &family : listValue.toStringList()) {
                    if (family.isEmpty() || !cleanFamily(family) || list.contains(family)) {
                        ok = false;
                        break;
                    }
                    list.append(family);
                }
                if (ok) {
                    out.insert(fallbacksKey, list);
                } else {
                    noteProblem();
                }
            } else {
                noteProblem();
            }
        }

        const QString sizeKey = role + QStringLiteral("Size");
        if (raw.contains(sizeKey)) {
            bool ok = false;
            const double number = raw.value(sizeKey).toDouble(&ok);
            const bool isInt = ok && std::isfinite(number) && std::floor(number) == number;
            if (isInt && number >= kMinSize && number <= kMaxSize) {
                out.insert(sizeKey, static_cast<int>(number));
            } else {
                noteProblem();
            }
        }
        const QString weightKey = role + QStringLiteral("Weight");
        if (raw.contains(weightKey)) {
            bool ok = false;
            const double number = raw.value(weightKey).toDouble(&ok);
            const bool isInt = ok && std::isfinite(number) && std::floor(number) == number;
            if (isInt && isValidWeight(static_cast<int>(number))) {
                out.insert(weightKey, static_cast<int>(number));
            } else {
                noteProblem();
            }
        }
        const QString spacingKey = role + QStringLiteral("Spacing");
        if (raw.contains(spacingKey)) {
            bool ok = false;
            const double number = raw.value(spacingKey).toDouble(&ok);
            if (ok && std::isfinite(number) && number >= kMinSpacing
                && number <= kMaxSpacing) {
                out.insert(spacingKey, number);
            } else {
                noteProblem();
            }
        }
    }

    if (out.value(QStringLiteral("shared")).toBool()) {
        out.insert(QStringLiteral("bodyMain"), out.value(QStringLiteral("titleMain")));
        out.insert(QStringLiteral("bodyFallbacks"), out.value(QStringLiteral("titleFallbacks")));
    }
    return out;
}

void FontConfig::readFromDisk()
{
    const RegionMap fallback = defaults();
    const QString path = configPath();
    QFile file(path);
    if (!file.exists()) {
        m_regions = fallback;
        setError(i18n("Font configuration file not found: %1. Using defaults.", path));
        return;
    }
    if (!file.open(QIODevice::ReadOnly)) {
        m_regions = fallback;
        setError(i18n("Could not read font configuration file: %1. Using defaults.", path));
        return;
    }

    QJsonParseError parseError;
    const QJsonDocument document = QJsonDocument::fromJson(file.readAll(), &parseError);
    if (parseError.error != QJsonParseError::NoError || !document.isObject()) {
        m_regions = fallback;
        setError(i18n("Font configuration file is not valid JSON: %1. Using defaults.", path));
        return;
    }

    const QJsonObject root = document.object();
    bool problem = false;
    RegionMap regions;
    for (const QString &name : {kPanel, kPopup}) {
        if (!root.contains(name)) {
            regions.insert(name, fallback.value(name));
            continue;
        }
        if (!root.value(name).isObject()) {
            problem = true;
            regions.insert(name, fallback.value(name));
            continue;
        }
        const QJsonObject object = root.value(name).toObject();
        QVariantMap raw;
        for (auto it = object.constBegin(); it != object.constEnd(); ++it) {
            const QString key = it.key();
            if (key.endsWith(QStringLiteral("Fallbacks"))) {
                QStringList list;
                bool ok = true;
                if (!it.value().isArray()) {
                    ok = false;
                } else {
                    for (const QJsonValue &entry : it.value().toArray()) {
                        if (!entry.isString()) {
                            ok = false;
                            break;
                        }
                        list.append(entry.toString());
                    }
                }
                raw.insert(key, ok ? QVariant(list) : QVariant());
            } else if (key == QStringLiteral("shared")) {
                raw.insert(key, it.value().isBool() ? QVariant(it.value().toBool()) : QVariant());
            } else if (key.endsWith(QStringLiteral("Main"))) {
                raw.insert(key, it.value().isString() ? QVariant(it.value().toString()) : QVariant());
            } else if (key.endsWith(QStringLiteral("Size")) || key.endsWith(QStringLiteral("Weight"))
                       || key.endsWith(QStringLiteral("Spacing"))) {
                raw.insert(key, it.value().isDouble() ? QVariant(it.value().toDouble()) : QVariant());
            } else {
                raw.insert(key, QVariant());
            }
        }
        regions.insert(name, sanitiseRegion(raw, &problem));
    }
    m_regions = regions;
    if (problem) {
        setError(i18n("Font configuration file is invalid: %1. Some values were reset to defaults.",
                      path));
    } else {
        setError(QString());
    }
}

void FontConfig::reload()
{
    readFromDisk();
    ++m_revision;
    Q_EMIT changed();
}

void FontConfig::writeToDisk(const RegionMap &regions)
{
    QJsonObject root;
    root.insert(QStringLiteral("version"), 1);
    for (const QString &name : {kPanel, kPopup}) {
        const Region region = regions.value(name);
        QJsonObject object;
        object.insert(QStringLiteral("shared"), region.value(QStringLiteral("shared")).toBool());
        for (const QString &role : {kTitle, kBody}) {
            const QString mainKey = role + QStringLiteral("Main");
            const QString fallbacksKey = role + QStringLiteral("Fallbacks");
            object.insert(mainKey, region.value(mainKey).toString());
            object.insert(fallbacksKey,
                          stringArray(region.value(fallbacksKey).toStringList()));
            object.insert(role + QStringLiteral("Size"),
                          region.value(role + QStringLiteral("Size")).toInt());
            object.insert(role + QStringLiteral("Weight"),
                          region.value(role + QStringLiteral("Weight")).toInt());
            object.insert(role + QStringLiteral("Spacing"),
                          region.value(role + QStringLiteral("Spacing")).toDouble());
        }
        root.insert(name, object);
    }

    const QString path = configPath();
    QDir().mkpath(QFileInfo(path).absolutePath());
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly)) {
        setError(i18n("Could not write font configuration file: %1", path));
        return;
    }
    file.write(QJsonDocument(root).toJson(QJsonDocument::Indented));
    if (!file.commit()) {
        setError(i18n("Could not write font configuration file: %1", path));
        return;
    }
    m_regions = regions;
    setError(QString());
    ++m_revision;
    Q_EMIT changed();
}

QStringList FontConfig::familyList(const Region &r, const QString &role) const
{
    const QString main = r.value(role + QStringLiteral("Main")).toString();
    const QStringList fallbacks = r.value(role + QStringLiteral("Fallbacks")).toStringList();
    const QStringList installed = QFontDatabase::families();
    const QString system = systemFontFamily();

    QStringList families;
    if (!main.isEmpty() && installed.contains(main)) {
        families.append(main);
    }
    for (const QString &fallback : fallbacks) {
        if (installed.contains(fallback) && !families.contains(fallback)) {
            families.append(fallback);
        }
    }
    if (!system.isEmpty() && !families.contains(system)) {
        families.append(system);
    }
    return families;
}

QFont FontConfig::font(const QString &region, const QString &role, int pixelDelta,
                       int capitalization) const
{
    const Region *r = regionFor(region);
    if (!r) {
        r = regionFor(kPanel);
    }
    const bool isTitle = role == kTitle;
    const QString effectiveRole = (r->value(QStringLiteral("shared")).toBool() || isTitle)
        ? kTitle : kBody;
    const int size = (isTitle ? r->value(QStringLiteral("titleSize"))
                              : r->value(QStringLiteral("bodySize"))).toInt()
        + pixelDelta;
    const int weight = (isTitle ? r->value(QStringLiteral("titleWeight"))
                                : r->value(QStringLiteral("bodyWeight"))).toInt();
    const double spacing = (isTitle ? r->value(QStringLiteral("titleSpacing"))
                                    : r->value(QStringLiteral("bodySpacing"))).toDouble();

    const QStringList families = familyList(*r, effectiveRole);
    QFont font;
    if (!families.isEmpty()) {
        font.setFamilies(families);
    }
    const int px = qMax(1, size);
    font.setPixelSize(px);
    font.setWeight(static_cast<QFont::Weight>(weight));
    /* 1em is normal tracking; the range maps to -15%..+10% of an em, matching
       the prototype's ((spacing - 1) * 0.1)em. */
    font.setLetterSpacing(QFont::AbsoluteSpacing, (spacing - 1.0) * 0.1 * px);
    if (capitalization > 0 && capitalization <= int(QFont::Capitalize)) {
        font.setCapitalization(static_cast<QFont::Capitalization>(capitalization));
    }
    return font;
}

bool FontConfig::setShared(const QString &region, bool shared)
{
    Region *r = regionFor(region);
    if (!r) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    updated.insert(QStringLiteral("shared"), shared);
    if (shared) {
        updated.insert(QStringLiteral("bodyMain"), updated.value(QStringLiteral("titleMain")));
        updated.insert(QStringLiteral("bodyFallbacks"),
                       updated.value(QStringLiteral("titleFallbacks")));
    }
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::setMainFont(const QString &region, const QString &role,
                             const QString &family)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    if (!cleanFamily(family)) {
        setError(i18n("A font name must not contain line breaks"));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    const bool shared = updated.value(QStringLiteral("shared")).toBool();
    const QString effectiveRole = shared ? kTitle : role;
    updated.insert(effectiveRole + QStringLiteral("Main"), family);
    if (shared) {
        updated.insert(QStringLiteral("bodyMain"), family);
    }
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::addFallbackFont(const QString &region, const QString &role,
                                 const QString &family)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    if (family.isEmpty()) {
        setError(i18n("A fallback font must not be empty"));
        return false;
    }
    if (!cleanFamily(family)) {
        setError(i18n("A font name must not contain line breaks"));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    const bool shared = updated.value(QStringLiteral("shared")).toBool();
    const QString effectiveRole = shared ? kTitle : role;
    const QString key = effectiveRole + QStringLiteral("Fallbacks");
    QStringList list = updated.value(key).toStringList();
    if (list.contains(family)) {
        setError(i18n("%1 is already in the fallback font list", family));
        return false;
    }
    list.append(family);
    updated.insert(key, list);
    if (shared) {
        updated.insert(QStringLiteral("bodyFallbacks"), list);
    }
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::removeFallbackFont(const QString &region, const QString &role, int index)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    const bool shared = updated.value(QStringLiteral("shared")).toBool();
    const QString effectiveRole = shared ? kTitle : role;
    const QString key = effectiveRole + QStringLiteral("Fallbacks");
    QStringList list = updated.value(key).toStringList();
    if (index < 0 || index >= list.size()) {
        setError(i18n("Fallback font index is out of range"));
        return false;
    }
    list.removeAt(index);
    updated.insert(key, list);
    if (shared) {
        updated.insert(QStringLiteral("bodyFallbacks"), list);
    }
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::moveFallbackFont(const QString &region, const QString &role,
                                  int from, int to)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    const bool shared = updated.value(QStringLiteral("shared")).toBool();
    const QString effectiveRole = shared ? kTitle : role;
    const QString key = effectiveRole + QStringLiteral("Fallbacks");
    QStringList list = updated.value(key).toStringList();
    if (from < 0 || from >= list.size() || to < 0 || to >= list.size()) {
        setError(i18n("Fallback font index is out of range"));
        return false;
    }
    if (from == to) {
        setError(QString());
        return true;
    }
    const QString family = list.takeAt(from);
    list.insert(to, family);
    updated.insert(key, list);
    if (shared) {
        updated.insert(QStringLiteral("bodyFallbacks"), list);
    }
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::setFontSize(const QString &region, const QString &role, int size)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    if (size < kMinSize || size > kMaxSize) {
        setError(i18n("Font size must be an integer between %1 and %2 px", kMinSize, kMaxSize));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    updated.insert(role + QStringLiteral("Size"), size);
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::setFontWeight(const QString &region, const QString &role, int weight)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    if (!isValidWeight(weight)) {
        setError(i18n("Weight must be one of 200, 300, 400, 500, 700 or 900"));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    updated.insert(role + QStringLiteral("Weight"), weight);
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}

bool FontConfig::setLetterSpacing(const QString &region, const QString &role, double spacing)
{
    if (!regionFor(region)) {
        setError(i18n("Unknown font region: %1", region));
        return false;
    }
    if (role != kTitle && role != kBody) {
        setError(i18n("Unknown font role: %1", role));
        return false;
    }
    if (!std::isfinite(spacing) || spacing < kMinSpacing || spacing > kMaxSpacing) {
        setError(i18n("Letter spacing must be between %1 and %2 em", kMinSpacing, kMaxSpacing));
        return false;
    }
    RegionMap candidate = m_regions;
    Region updated = candidate.value(region);
    updated.insert(role + QStringLiteral("Spacing"), spacing);
    candidate.insert(region, updated);
    writeToDisk(candidate);
    return m_error.isEmpty();
}
