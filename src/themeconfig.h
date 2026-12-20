/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    Theme settings exposed to the built-in configuration view.

    These are the three [Appearance] keys that pick the theme: ThemeFile (a
    file in the theme search path, or unset for the built-in defaults), Theme
    (the dark/light palette) and AccentColor (an override of the theme's
    accent). The same class also edits component style keys in the selected
    custom theme JSON file, leaving the built-in defaults and every other
    theme file alone. Like NotifyConfig, this writes one key/keypair at a time
    and reads the file back before reporting success, so a failed save never
    leaves the view showing a value the daemon will not see.
*/
#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QQmlEngine>
#include <QVariantList>
#include <QVariantMap>

class ThemeConfig : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    /* Theme files found in Theme::searchPaths(), in search order. Entries
       are maps with name, path and selected; a duplicate name in a later
       directory is hidden because the first match is what loads. */
    Q_PROPERTY(QVariantList themes READ themes NOTIFY themesChanged)
    Q_PROPERTY(QString currentTheme READ currentTheme NOTIFY currentThemeChanged)
    Q_PROPERTY(QString colorScheme READ colorScheme NOTIFY colorSchemeChanged)
    Q_PROPERTY(QString accentColor READ accentColor NOTIFY accentChanged)
    Q_PROPERTY(bool accentOverridden READ accentOverridden NOTIFY accentChanged)
    /* Whether the selected theme is a writable JSON file whose component
       styles can be edited. The built-in default (no ThemeFile), a missing,
       unreadable, invalid or read-only file leaves this false and explains
       why in styleMessage. */
    Q_PROPERTY(bool styleEditable READ styleEditable NOTIFY styleChanged)
    /* Resolved path of the selected theme file, or empty when there is none. */
    Q_PROPERTY(QString stylePath READ stylePath NOTIFY styleChanged)
    /* Human-readable reason style editing is unavailable; empty otherwise. */
    Q_PROPERTY(QString styleMessage READ styleMessage NOTIFY styleChanged)
    /* Raw values of the editable style keys in the selected theme file, keyed
       by dotted theme key. Keys absent from the file are absent here. */
    Q_PROPERTY(QVariantMap styleValues READ styleValues NOTIFY styleChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)

public:
    explicit ThemeConfig(QObject *parent = nullptr);

    QVariantList themes() const { return m_themes; }
    QString currentTheme() const { return m_currentTheme; }
    QString colorScheme() const { return m_colorScheme; }
    QString accentColor() const { return m_accentColor; }
    bool accentOverridden() const { return m_accentOverridden; }
    bool styleEditable() const { return m_styleEditable; }
    QString stylePath() const { return m_stylePath; }
    QString styleMessage() const { return m_styleMessage; }
    QVariantMap styleValues() const { return m_styleValues; }
    QString error() const { return m_error; }

    /* Re-read the file and rescan the theme directories. Called when the
       configuration view opens and from its refresh button. */
    Q_INVOKABLE void reload();

    /* Select a theme by its listed name, or pass an empty string to unset
       ThemeFile and use the built-in defaults. */
    Q_INVOKABLE bool setTheme(const QString &name);
    /* "dark" or "light". */
    Q_INVOKABLE bool setColorScheme(const QString &scheme);
    /* "#rgb" or "#rrggbb", or an empty string to remove the override and
       follow the theme's own accent again. */
    Q_INVOKABLE bool setAccentColor(const QString &color);
    /* Validate and write one component style key into the currently selected
       custom theme JSON file. Returns false and leaves the file and the
       displayed values untouched when the key/value is invalid, the theme is
       the built-in default, or the file cannot be written. */
    Q_INVOKABLE bool setStyleValue(const QString &key, const QString &value);

Q_SIGNALS:
    void themesChanged();
    void currentThemeChanged();
    void colorSchemeChanged();
    void accentChanged();
    void styleChanged();
    void errorChanged();

private:
    void setError(const QString &message);
    void readState();
    void scanThemes();
    void refreshStyleState();
    bool writeAppearanceValue(const QString &key, const QString &value);

    KSharedConfig::Ptr m_config;
    QVariantList m_themes;
    QString m_currentTheme;
    QString m_colorScheme = QStringLiteral("dark");
    QString m_accentColor = QStringLiteral("#3daee9");
    bool m_accentOverridden = false;
    bool m_styleEditable = false;
    QString m_stylePath;
    QString m_styleMessage;
    QVariantMap m_styleValues;
    QString m_error;
};
