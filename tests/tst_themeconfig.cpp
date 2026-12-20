/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "themeconfig.h"
#include "testenv.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QStandardPaths>

/* The theme page of the built-in configuration view picks ThemeFile, Theme
   and AccentColor, writes one key at a time into [Appearance], and reads the
   file back before reporting success. */
class TestThemeConfig : public QObject
{
    Q_OBJECT

private:
    static QString configPath()
    {
        return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
            + QStringLiteral("/glassosdrc");
    }

    static QStringList themeDirs()
    {
        QStringList dirs;
        dirs << QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
                    + QStringLiteral("/glassosd/themes");
        const QStringList data = QStandardPaths::standardLocations(QStandardPaths::GenericDataLocation);
        for (const QString &d : data)
            dirs << d + QStringLiteral("/glassosd/themes");
        return dirs;
    }

    static void seed(const QByteArray &content)
    {
        QVERIFY(QDir().mkpath(QFileInfo(configPath()).path()));
        QFile file(configPath());
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(file.write(content), content.size());
        file.close();
    }

    static void seedTheme(const QString &dir, const QString &name)
    {
        QVERIFY(QDir().mkpath(dir));
        QFile file(dir + QLatin1Char('/') + name + QStringLiteral(".json"));
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(file.write(QByteArrayLiteral("{\"accent\": \"#123456\"}")), 21);
        file.close();
    }

    static QString themeFile(const QString &dir, const QString &name)
    {
        return dir + QLatin1Char('/') + name + QStringLiteral(".json");
    }

    static void seedThemeContent(const QString &path, const QByteArray &content)
    {
        QVERIFY(QDir().mkpath(QFileInfo(path).path()));
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(file.write(content), content.size());
        file.close();
    }

    static QByteArray rawFile(const QString &path)
    {
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.readAll();
    }

    static QByteArray rawConfig()
    {
        QFile file(configPath());
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.readAll();
    }

    static QVariantList names(const QVariantList &themes)
    {
        QVariantList out;
        for (const QVariant &v : themes)
            out << v.toMap().value(QStringLiteral("name")).toString();
        return out;
    }

    static QVariantMap byName(const QVariantList &themes, const QString &name)
    {
        for (const QVariant &v : themes) {
            const QVariantMap map = v.toMap();
            if (map.value(QStringLiteral("name")).toString() == name)
                return map;
        }
        return {};
    }

private Q_SLOTS:
    void init()
    {
        QFile::setPermissions(configPath(), QFileDevice::ReadOwner | QFileDevice::WriteOwner);
        QFile::remove(configPath());
        QFile::remove(configPath() + QStringLiteral("~"));
        for (const QString &dir : themeDirs())
            QDir(dir).removeRecursively();
    }

    void defaultsAndThemeListFollowSearchOrder()
    {
        const QStringList dirs = themeDirs();
        QVERIFY(dirs.size() >= 2);
        seedTheme(dirs[0], QStringLiteral("nord"));
        seedTheme(dirs[1], QStringLiteral("nord"));
        seedTheme(dirs[1], QStringLiteral("material-dark"));
        seed("[Other]\nKeep=yes\n\n[Appearance]\nThemeFile=nord\nTheme=light\nAccentColor=#abc\n");

        ThemeConfig config;
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QStringLiteral("nord"));
        QCOMPARE(config.colorScheme(), QStringLiteral("light"));
        QVERIFY(config.accentOverridden());
        QCOMPARE(config.accentColor(), QStringLiteral("#aabbcc"));

        const QVariantList themes = config.themes();
        QCOMPARE(themes.size(), 2);
        QCOMPARE(names(themes), QVariantList({QStringLiteral("nord"), QStringLiteral("material-dark")}));
        const QVariantMap nord = byName(themes, QStringLiteral("nord"));
        QVERIFY(nord.value(QStringLiteral("selected")).toBool());
        QCOMPARE(nord.value(QStringLiteral("path")).toString(),
                 dirs[0] + QStringLiteral("/nord.json"));
        QVERIFY(!byName(themes, QStringLiteral("material-dark"))
                     .value(QStringLiteral("selected")).toBool());
        QVERIFY(!nord.value(QStringLiteral("path")).toString().contains(QStringLiteral("/nord.json~")));
    }

    void emptyConfigUsesBuiltInDefaults()
    {
        const QString dir = themeDirs().first();
        seedTheme(dir, QStringLiteral("rose"));
        ThemeConfig config;

        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QString());
        QCOMPARE(config.colorScheme(), QStringLiteral("dark"));
        QVERIFY(!config.accentOverridden());
        QCOMPARE(config.accentColor(), QStringLiteral("#3daee9"));
        QCOMPARE(names(config.themes()), QVariantList({QStringLiteral("rose")}));
        QVERIFY(!byName(config.themes(), QStringLiteral("rose"))
                     .value(QStringLiteral("selected")).toBool());
    }

    void selectingThemeWritesOnlyThemeFileAndKeepsOtherKeys()
    {
        const QString dir = themeDirs().first();
        seedTheme(dir, QStringLiteral("rose"));
        seedTheme(themeDirs()[1], QStringLiteral("nord"));
        seed("[Other]\nKeep=yes\n\n[Appearance]\nTheme=light\nAccentColor=#abcdef\n");

        ThemeConfig config;
        QSignalSpy currentChanged(&config, &ThemeConfig::currentThemeChanged);
        QSignalSpy themesChanged(&config, &ThemeConfig::themesChanged);

        QVERIFY(config.setTheme(QStringLiteral("rose")));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QStringLiteral("rose"));
        QVERIFY(byName(config.themes(), QStringLiteral("rose"))
                    .value(QStringLiteral("selected")).toBool());
        QVERIFY(!byName(config.themes(), QStringLiteral("nord"))
                     .value(QStringLiteral("selected")).toBool());
        QVERIFY(currentChanged.count() >= 1);
        QVERIFY(themesChanged.count() >= 1);

        QByteArray raw = rawConfig();
        QVERIFY(raw.contains("ThemeFile=rose\n"));
        QVERIFY(!raw.contains("ThemeFile=rose.json"));
        QVERIFY(raw.contains("Theme=light"));
        QVERIFY(raw.contains("AccentColor=#abcdef"));
        QVERIFY(raw.contains("[Other]"));
        QVERIFY(raw.contains("Keep=yes"));

        QVERIFY(config.setTheme(QString()));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QString());
        raw = rawConfig();
        QVERIFY(!raw.contains("ThemeFile"));
        QVERIFY(raw.contains("Theme=light"));
        QVERIFY(raw.contains("AccentColor=#abcdef"));
        QVERIFY(raw.contains("Keep=yes"));

        ThemeConfig reread;
        QCOMPARE(reread.currentTheme(), QString());
    }

    void absoluteThemePathSelectsMatchingListEntry()
    {
        const QString dir = themeDirs().first();
        seedTheme(dir, QStringLiteral("rose"));
        const QString abs = dir + QStringLiteral("/rose.json");
        seed(QStringLiteral("[Appearance]\nThemeFile=%1\n").arg(abs).toUtf8());

        ThemeConfig config;
        QCOMPARE(config.currentTheme(), abs);
        QVERIFY(byName(config.themes(), QStringLiteral("rose"))
                    .value(QStringLiteral("selected")).toBool());

        QVERIFY(config.setTheme(QStringLiteral("rose")));
        QCOMPARE(config.currentTheme(), QStringLiteral("rose"));
        QVERIFY(rawConfig().contains("ThemeFile=rose\n"));
    }

    void validEditsPersist()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        seed("[Other]\nKeep=yes\n\n[Appearance]\n");
        ThemeConfig config;

        QVERIFY(config.setColorScheme(QStringLiteral("Light")));
        QCOMPARE(config.colorScheme(), QStringLiteral("light"));
        QVERIFY(rawConfig().contains("Theme=light"));

        QVERIFY(config.setAccentColor(QStringLiteral("#ABC")));
        QVERIFY(config.accentOverridden());
        QCOMPARE(config.accentColor(), QStringLiteral("#aabbcc"));
        QVERIFY(rawConfig().contains("AccentColor=#aabbcc"));

        QVERIFY(config.setAccentColor(QStringLiteral("#ff8800")));
        QCOMPARE(config.accentColor(), QStringLiteral("#ff8800"));
        QVERIFY(rawConfig().contains("AccentColor=#ff8800"));

        QVERIFY(config.setAccentColor(QString()));
        QVERIFY(!config.accentOverridden());
        QCOMPARE(config.accentColor(), QStringLiteral("#3daee9"));
        QVERIFY(!rawConfig().contains("AccentColor"));

        QVERIFY(config.setColorScheme(QStringLiteral("dark")));
        QCOMPARE(config.colorScheme(), QStringLiteral("dark"));
        QVERIFY(rawConfig().contains("Theme=dark"));
        QVERIFY(rawConfig().contains("Keep=yes"));
        QVERIFY(!rawConfig().contains("ThemeFile"));
    }

    void reloadPicksUpExternalEdits()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        seed("[Appearance]\nThemeFile=rose\nTheme=dark\n");
        ThemeConfig config;
        QCOMPARE(config.currentTheme(), QStringLiteral("rose"));
        QCOMPARE(config.colorScheme(), QStringLiteral("dark"));
        QVERIFY(!config.accentOverridden());

        seed("[Appearance]\nThemeFile=missing\nTheme=light\nAccentColor=#ff0000\n");
        config.reload();
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QStringLiteral("missing"));
        QCOMPARE(config.colorScheme(), QStringLiteral("light"));
        QVERIFY(config.accentOverridden());
        QCOMPARE(config.accentColor(), QStringLiteral("#ff0000"));
        for (const QVariant &v : config.themes())
            QVERIFY(!v.toMap().value(QStringLiteral("selected")).toBool());
    }

    void writingWhenFileIsMissingCreatesIt()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        QVERIFY(!QFile::exists(configPath()));
        ThemeConfig config;

        QVERIFY(config.setTheme(QStringLiteral("rose")));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QStringLiteral("rose"));
        const QByteArray raw = rawConfig();
        QVERIFY(raw.contains("[Appearance]"));
        QVERIFY(raw.contains("ThemeFile=rose"));
        QVERIFY(!raw.contains("Theme="));
    }

    void invalidValuesAreRejectedWithoutWriting()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        seed("[Appearance]\nTheme=dark\nAccentColor=#3daee9\n");
        const QByteArray before = rawConfig();
        ThemeConfig config;
        QSignalSpy themesChanged(&config, &ThemeConfig::themesChanged);
        QSignalSpy currentChanged(&config, &ThemeConfig::currentThemeChanged);
        QSignalSpy schemeChanged(&config, &ThemeConfig::colorSchemeChanged);
        QSignalSpy accentChanged(&config, &ThemeConfig::accentChanged);

        QVERIFY(!config.setTheme(QStringLiteral("does-not-exist")));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setTheme(QStringLiteral("../rose")));
        QVERIFY(!config.setTheme(QStringLiteral("rose/other")));
        QVERIFY(!config.setColorScheme(QStringLiteral("solarized")));
        QVERIFY(!config.setAccentColor(QStringLiteral("#12")));
        QVERIFY(!config.setAccentColor(QStringLiteral("#1234567")));
        QVERIFY(!config.setAccentColor(QStringLiteral("red")));
        QVERIFY(!config.setAccentColor(QStringLiteral("#gggggg")));

        QCOMPARE(rawConfig(), before);
        QCOMPARE(config.currentTheme(), QString());
        QCOMPARE(config.colorScheme(), QStringLiteral("dark"));
        QCOMPARE(config.accentColor(), QStringLiteral("#3daee9"));
        QCOMPARE(themesChanged.count(), 0);
        QCOMPARE(currentChanged.count(), 0);
        QCOMPARE(schemeChanged.count(), 0);
        QCOMPARE(accentChanged.count(), 0);
    }

    void readOnlyFileFailsAndKeepsThePreviousValue()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        seed("[Appearance]\nThemeFile=rose\nTheme=dark\nAccentColor=#112233\n");
        QFile file(configPath());
        QVERIFY(file.setPermissions(QFileDevice::ReadOwner | QFileDevice::ReadGroup
                                    | QFileDevice::ReadOther));
        file.close();
        if (QFileInfo(configPath()).isWritable())
            QSKIP("read-only files are still writable for this user");

        ThemeConfig config;
        QSignalSpy currentChanged(&config, &ThemeConfig::currentThemeChanged);
        QSignalSpy schemeChanged(&config, &ThemeConfig::colorSchemeChanged);
        QSignalSpy accentChanged(&config, &ThemeConfig::accentChanged);

        QVERIFY(!config.setTheme(QString()));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setColorScheme(QStringLiteral("light")));
        QVERIFY(!config.setAccentColor(QStringLiteral("#ffffff")));

        QCOMPARE(config.currentTheme(), QStringLiteral("rose"));
        QCOMPARE(config.colorScheme(), QStringLiteral("dark"));
        QCOMPARE(config.accentColor(), QStringLiteral("#112233"));
        QVERIFY(config.accentOverridden());
        QCOMPARE(currentChanged.count(), 0);
        QCOMPARE(schemeChanged.count(), 0);
        QCOMPARE(accentChanged.count(), 0);
        QVERIFY(rawConfig().contains("ThemeFile=rose"));

        QVERIFY(file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner));
    }

    void builtInThemeDisablesStyleEditing()
    {
        seedTheme(themeDirs().first(), QStringLiteral("rose"));
        seed("[Other]\nKeep=yes\n");
        const QByteArray before = rawConfig();
        ThemeConfig config;

        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.currentTheme(), QString());
        QVERIFY(!config.styleEditable());
        QVERIFY(config.stylePath().isEmpty());
        QVERIFY(!config.styleMessage().isEmpty());
        QVERIFY(config.styleValues().isEmpty());

        QVERIFY(!config.setStyleValue(QStringLiteral("accent"), QStringLiteral("#ff0000")));
        QVERIFY(!config.error().isEmpty());
        QCOMPARE(rawConfig(), before);
    }

    void styleEditsWriteOnlySelectedThemeFileAndPersist()
    {
        const QString dir = themeDirs().first();
        const QString rose = themeFile(dir, QStringLiteral("rose"));
        const QString nord = themeFile(dir, QStringLiteral("nord"));
        seedThemeContent(rose, QByteArrayLiteral("{\n  \"accent\": \"#123456\",\n  \"text.primary\": \"#eeeeee\"\n}\n"));
        seedThemeContent(nord, QByteArrayLiteral("{\"accent\": \"#654321\"}\n"));
        const QByteArray nordBefore = rawFile(nord);
        seed("[Other]\nKeep=yes\n\n[Appearance]\nThemeFile=rose\nTheme=dark\n");
        const QByteArray configBefore = rawConfig();

        ThemeConfig config;
        QSignalSpy styleChanged(&config, &ThemeConfig::styleChanged);
        QVERIFY(config.error().isEmpty());
        QVERIFY(config.styleEditable());
        QCOMPARE(config.stylePath(), rose);
        QVERIFY(config.styleMessage().isEmpty());
        QCOMPARE(config.styleValues().value("accent").toString(), QStringLiteral("#123456"));
        QCOMPARE(config.styleValues().value("text.primary").toString(), QStringLiteral("#eeeeee"));

        QVERIFY(config.setStyleValue(QStringLiteral("card.background"), QStringLiteral("#112233")));
        QVERIFY(config.setStyleValue(QStringLiteral("panel.background"), QStringLiteral("rgba(1, 2, 3, 0.5)")));
        QVERIFY(config.setStyleValue(QStringLiteral("radius.card"), QStringLiteral("24")));
        QVERIFY(config.setStyleValue(QStringLiteral("font.family"), QStringLiteral("Inter")));
        QVERIFY(config.setStyleValue(QStringLiteral("font.size"), QStringLiteral("13")));
        QVERIFY(config.setStyleValue(QStringLiteral("accent"), QStringLiteral("#abcdef")));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(styleChanged.count(), 6);
        QCOMPARE(config.styleValues().value("card.background").toString(), QStringLiteral("#112233"));
        QCOMPARE(config.styleValues().value("accent").toString(), QStringLiteral("#abcdef"));
        QCOMPARE(config.styleValues().value("radius.card").toString(), QStringLiteral("24"));
        QCOMPARE(config.styleValues().value("font.family").toString(), QStringLiteral("Inter"));

        QFile saved(rose);
        QVERIFY(saved.open(QIODevice::ReadOnly));
        const QJsonDocument document = QJsonDocument::fromJson(saved.readAll());
        QVERIFY(document.isObject());
        const QJsonObject root = document.object();
        QCOMPARE(root.value(QStringLiteral("card.background")).toString(), QStringLiteral("#112233"));
        QCOMPARE(root.value(QStringLiteral("panel.background")).toString(), QStringLiteral("rgba(1, 2, 3, 0.5)"));
        QCOMPARE(root.value(QStringLiteral("accent")).toString(), QStringLiteral("#abcdef"));
        QCOMPARE(root.value(QStringLiteral("radius.card")).toDouble(), 24.0);
        QCOMPARE(root.value(QStringLiteral("font.family")).toString(), QStringLiteral("Inter"));
        QCOMPARE(root.value(QStringLiteral("font.size")).toDouble(), 13.0);
        QCOMPARE(root.value(QStringLiteral("text.primary")).toString(), QStringLiteral("#eeeeee"));

        QCOMPARE(rawFile(nord), nordBefore);
        QCOMPARE(rawConfig(), configBefore);

        ThemeConfig reread;
        QCOMPARE(reread.styleValues().value("accent").toString(), QStringLiteral("#abcdef"));
        QCOMPARE(reread.styleValues().value("font.size").toString(), QStringLiteral("13"));
    }

    void styleEditsKeepNestedThemeStructure()
    {
        const QString dir = themeDirs().first();
        const QString rose = themeFile(dir, QStringLiteral("rose"));
        seedThemeContent(rose, QByteArrayLiteral("{\n  \"card\": {\"background\": \"#010203\", \"sheen\": true},\n  \"accent\": \"#123456\"\n}\n"));
        seed("[Appearance]\nThemeFile=rose\n");

        ThemeConfig config;
        QVERIFY(config.styleEditable());
        QCOMPARE(config.styleValues().value("card.background").toString(), QStringLiteral("#010203"));
        QVERIFY(config.setStyleValue(QStringLiteral("card.background"), QStringLiteral("#aabbcc")));

        QFile saved(rose);
        QVERIFY(saved.open(QIODevice::ReadOnly));
        const QJsonObject root = QJsonDocument::fromJson(saved.readAll()).object();
        QVERIFY(!root.contains(QStringLiteral("card.background")));
        const QJsonObject card = root.value(QStringLiteral("card")).toObject();
        QCOMPARE(card.value(QStringLiteral("background")).toString(), QStringLiteral("#aabbcc"));
        QCOMPARE(card.value(QStringLiteral("sheen")).toBool(), true);
        QCOMPARE(root.value(QStringLiteral("accent")).toString(), QStringLiteral("#123456"));
    }

    void styleValidationRejectsInvalidValuesWithoutWriting()
    {
        const QString dir = themeDirs().first();
        const QString rose = themeFile(dir, QStringLiteral("rose"));
        seedThemeContent(rose, QByteArrayLiteral("{\n  \"accent\": \"#123456\",\n  \"radius.card\": 16,\n  \"font.family\": \"Noto Sans\"\n}\n"));
        seed("[Appearance]\nThemeFile=rose\n");
        const QByteArray before = rawFile(rose);

        ThemeConfig config;
        QSignalSpy styleChanged(&config, &ThemeConfig::styleChanged);
        QVERIFY(!config.setStyleValue(QStringLiteral("does.not.exist"), QStringLiteral("1")));
        QVERIFY(!config.setStyleValue(QStringLiteral("accent"), QStringLiteral("red")));
        QVERIFY(!config.setStyleValue(QStringLiteral("accent"), QStringLiteral("#12")));
        QVERIFY(!config.setStyleValue(QStringLiteral("accent"), QStringLiteral("rgba(1, 2, 3, 4")));
        QVERIFY(!config.setStyleValue(QStringLiteral("radius.card"), QStringLiteral("-1")));
        QVERIFY(!config.setStyleValue(QStringLiteral("radius.card"), QStringLiteral("513")));
        QVERIFY(!config.setStyleValue(QStringLiteral("radius.card"), QStringLiteral("wide")));
        QVERIFY(!config.setStyleValue(QStringLiteral("font.size"), QStringLiteral("0")));
        QVERIFY(!config.setStyleValue(QStringLiteral("font.size"), QStringLiteral("513")));
        QVERIFY(!config.setStyleValue(QStringLiteral("font.family"), QString()));
        QVERIFY(!config.setStyleValue(QStringLiteral("font.family"), QStringLiteral("a\nb")));

        QVERIFY(!config.error().isEmpty());
        QCOMPARE(rawFile(rose), before);
        QCOMPARE(config.styleValues().value("accent").toString(), QStringLiteral("#123456"));
        QCOMPARE(config.styleValues().value("radius.card").toString(), QStringLiteral("16"));
        QCOMPARE(config.styleValues().value("font.family").toString(), QStringLiteral("Noto Sans"));
        QCOMPARE(styleChanged.count(), 0);
    }

    void missingAndReadOnlyThemeFilesRejectStyleEdits()
    {
        const QString dir = themeDirs().first();
        seed("[Appearance]\nThemeFile=missing\n");
        ThemeConfig missing;
        QVERIFY(!missing.styleEditable());
        QVERIFY(missing.styleMessage().contains(QStringLiteral("not found")));
        QVERIFY(!missing.setStyleValue(QStringLiteral("accent"), QStringLiteral("#ff0000")));
        QVERIFY(!missing.error().isEmpty());
        QVERIFY(!QFile::exists(themeFile(dir, QStringLiteral("missing"))));

        const QString rose = themeFile(dir, QStringLiteral("rose"));
        seedThemeContent(rose, QByteArrayLiteral("{\"accent\": \"#123456\"}\n"));
        const QByteArray before = rawFile(rose);
        QFile file(rose);
        QVERIFY(file.setPermissions(QFileDevice::ReadOwner | QFileDevice::ReadGroup
                                    | QFileDevice::ReadOther));
        file.close();
        if (QFileInfo(rose).isWritable()) {
            QFile::setPermissions(rose, QFileDevice::ReadOwner | QFileDevice::WriteOwner);
            QSKIP("read-only files are still writable for this user");
        }

        seed("[Appearance]\nThemeFile=rose\n");
        ThemeConfig readOnly;
        QVERIFY(!readOnly.styleEditable());
        QVERIFY(readOnly.styleMessage().contains(QStringLiteral("read-only")));
        QVERIFY(!readOnly.setStyleValue(QStringLiteral("accent"), QStringLiteral("#ff0000")));
        QVERIFY(!readOnly.error().isEmpty());
        QCOMPARE(rawFile(rose), before);
        QCOMPARE(readOnly.styleValues().value("accent").toString(), QStringLiteral("#123456"));

        QVERIFY(QFile::setPermissions(rose, QFileDevice::ReadOwner | QFileDevice::WriteOwner));
    }
};

GLASSOSD_TEST_MAIN(TestThemeConfig)
#include "tst_themeconfig.moc"
