/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    Independent font settings for the panel and popup regions.

    Fonts used to come from the active theme JSON (font.family, font.size and
    the title/body tokens), which meant switching themes changed the user's
    typeface and size. This class owns a separate ~/.config/glassosd/fonts.json
    with two regions (panel and popup), each holding an optional main font,
    ordered fallback fonts, and separate title/body size, weight and letter
    spacing. Theme font.* keys and [Appearance] FontSize are deliberately not
    read or migrated here.

    Every setter validates its input, persists immediately and refuses to alter
    the in-memory state when the file cannot be written. Fonts are resolved to
    a QFont family list (main, fallbacks in order, system default) so Qt does
    character-level fallback.
*/
#pragma once

#include <QFont>
#include <QObject>
#include <QQmlEngine>
#include <QStringList>
#include <QVariantMap>

class FontConfig : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    /* Region maps with keys shared, titleMain, titleFallbacks, bodyMain,
       bodyFallbacks, titleSize, titleWeight, titleSpacing, bodySize,
       bodyWeight, bodySpacing. Replaced atomically on every change. */
    Q_PROPERTY(QVariantMap panel READ panel NOTIFY changed)
    Q_PROPERTY(QVariantMap popup READ popup NOTIFY changed)
    /* Bumped on every change so Style.qml helpers re-evaluate their QFont
       bindings (method calls alone do not register a QML dependency). */
    Q_PROPERTY(int revision READ revision NOTIFY changed)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    /* Installed family names, for the font pickers. */
    Q_PROPERTY(QStringList installedFonts READ installedFonts NOTIFY changed)

public:
    explicit FontConfig(QObject *parent = nullptr);

    QVariantMap panel() const { return m_regions.value(QStringLiteral("panel")); }
    QVariantMap popup() const { return m_regions.value(QStringLiteral("popup")); }
    int revision() const { return m_revision; }
    QString error() const { return m_error; }
    QStringList installedFonts() const;

    /* Re-read fonts.json. A missing or corrupt file falls back to defaults and
       sets error(). */
    Q_INVOKABLE void reload();

    Q_INVOKABLE bool setShared(const QString &region, bool shared);
    /* role is "title" or "body". While shared, both roles address the title
       font settings and the body settings mirror them. Empty means the
       system default font. */
    Q_INVOKABLE bool setMainFont(const QString &region, const QString &role,
                                 const QString &family);
    Q_INVOKABLE bool addFallbackFont(const QString &region, const QString &role,
                                     const QString &family);
    Q_INVOKABLE bool removeFallbackFont(const QString &region, const QString &role,
                                        int index);
    Q_INVOKABLE bool moveFallbackFont(const QString &region, const QString &role,
                                      int from, int to);
    /* Title/body typography is never shared. */
    Q_INVOKABLE bool setFontSize(const QString &region, const QString &role, int size);
    Q_INVOKABLE bool setFontWeight(const QString &region, const QString &role, int weight);
    Q_INVOKABLE bool setLetterSpacing(const QString &region, const QString &role,
                                      double spacing);

    /* QFont for the region/role, with pixelDelta added to the configured pixel
       size (for existing relative offsets such as headings or captions). */
    Q_INVOKABLE QFont font(const QString &region, const QString &role,
                           int pixelDelta = 0, int capitalization = 0) const;

    Q_INVOKABLE bool familyAvailable(const QString &family) const;
    Q_INVOKABLE QString systemFontFamily() const;

Q_SIGNALS:
    void changed();
    void errorChanged();

private:
    using Region = QVariantMap;
    using RegionMap = QMap<QString, Region>;
    void setError(const QString &message);
    void readFromDisk();
    void writeToDisk(const RegionMap &regions);
    Region *regionFor(const QString &region);
    const Region *regionFor(const QString &region) const;
    RegionMap defaults() const;
    QVariantMap sanitiseRegion(const QVariantMap &raw, bool *hadProblem) const;
    QStringList familyList(const Region &r, const QString &role) const;

    RegionMap m_regions;
    int m_revision = 0;
    QString m_error;
};
