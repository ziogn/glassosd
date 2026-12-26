/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "fontconfig.h"
#include "testenv.h"

#include <QDir>
#include <QFile>
#include <QFontDatabase>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTest>

class TestFontConfig : public QObject
{
    Q_OBJECT

private:
    QString configDir() const
    {
        return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
            + QStringLiteral("/glassosd");
    }
    QString configPath() const { return configDir() + QStringLiteral("/fonts.json"); }

    void seed(const QByteArray &contents)
    {
        QDir().mkpath(configDir());
        QFile file(configPath());
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        file.write(contents);
        file.close();
    }
    QByteArray rawConfig() const
    {
        QFile file(configPath());
        if (!file.open(QIODevice::ReadOnly)) {
            return {};
        }
        return file.readAll();
    }

private Q_SLOTS:
    void init()
    {
        QFile::remove(configPath());
        QDir(configDir()).removeRecursively();
    }

    void defaultsAndMissingFileReportError()
    {
        FontConfig config;
        QVERIFY(!config.error().isEmpty());
        for (const QVariant &regionValue : {QVariant(config.panel()), QVariant(config.popup())}) {
            const QVariantMap region = regionValue.toMap();
            QVERIFY(region.value(QStringLiteral("shared")).toBool());
            QCOMPARE(region.value(QStringLiteral("titleMain")).toString(), QString());
            QVERIFY(region.value(QStringLiteral("titleFallbacks")).toStringList().isEmpty());
            QCOMPARE(region.value(QStringLiteral("bodyMain")).toString(), QString());
            QCOMPARE(region.value(QStringLiteral("titleSize")).toInt(), 20);
            QCOMPARE(region.value(QStringLiteral("titleWeight")).toInt(), 700);
            QCOMPARE(region.value(QStringLiteral("titleSpacing")).toDouble(), 1.4);
            QCOMPARE(region.value(QStringLiteral("bodySize")).toInt(), 14);
            QCOMPARE(region.value(QStringLiteral("bodyWeight")).toInt(), 400);
            QCOMPARE(region.value(QStringLiteral("bodySpacing")).toDouble(), 1.0);
        }
        const QFont title = config.font(QStringLiteral("panel"), QStringLiteral("title"));
        QCOMPARE(title.pixelSize(), 20);
        QCOMPARE(title.weight(), QFont::Bold);
        const QFont body = config.font(QStringLiteral("panel"), QStringLiteral("body"));
        QCOMPARE(body.pixelSize(), 14);
        QCOMPARE(body.weight(), QFont::Normal);
        QCOMPARE(config.font(QStringLiteral("panel"), QStringLiteral("title"), -2).pixelSize(), 18);
    }

    void corruptFileFallsBackToDefaultsAndPersists()
    {
        seed("{ not json");
        FontConfig config;
        QVERIFY(!config.error().isEmpty());
        QCOMPARE(config.panel().value(QStringLiteral("titleSize")).toInt(), 20);
        QCOMPARE(config.panel().value(QStringLiteral("bodySize")).toInt(), 14);

        seed("{\"panel\":{\"shared\":true,\"titleSize\":999,"
             "\"titleWeight\":600,\"titleSpacing\":3,"
             "\"titleFallbacks\":[\"A\",\"A\"]},\"popup\":\"bad\"}");
        config.reload();
        QVERIFY(!config.error().isEmpty());
        QCOMPARE(config.panel().value(QStringLiteral("titleSize")).toInt(), 20);
        QCOMPARE(config.panel().value(QStringLiteral("titleWeight")).toInt(), 700);
        QCOMPARE(config.panel().value(QStringLiteral("titleSpacing")).toDouble(), 1.4);
        QVERIFY(config.panel().value(QStringLiteral("titleFallbacks")).toStringList().isEmpty());
        QCOMPARE(config.popup().value(QStringLiteral("bodySize")).toInt(), 14);
    }

    void settersPersistAndReload()
    {
        FontConfig config;
        QSignalSpy changed(&config, &FontConfig::changed);
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("title"),
                                   QStringLiteral("Panel Main")));
        QVERIFY(config.error().isEmpty());
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("title"),
                                       QStringLiteral("Panel Fallback")));
        QVERIFY(config.setFontSize(QStringLiteral("panel"), QStringLiteral("title"), 20));
        QVERIFY(config.setFontWeight(QStringLiteral("panel"), QStringLiteral("title"), 400));
        QVERIFY(config.setLetterSpacing(QStringLiteral("panel"), QStringLiteral("title"), 1.5));
        QVERIFY(config.setFontSize(QStringLiteral("panel"), QStringLiteral("body"), 18));
        QVERIFY(changed.count() >= 5);

        QCOMPARE(config.popup().value(QStringLiteral("titleSize")).toInt(), 20);
        QCOMPARE(config.popup().value(QStringLiteral("titleMain")).toString(), QString());
        QCOMPARE(config.panel().value(QStringLiteral("bodyMain")).toString(),
                 QStringLiteral("Panel Main"));
        QVERIFY(QFile::exists(configPath()));

        QFile file(configPath());
        QVERIFY(file.open(QIODevice::ReadOnly));
        const QJsonObject root = QJsonDocument::fromJson(file.readAll()).object();
        QCOMPARE(root.value(QStringLiteral("panel")).toObject()
                     .value(QStringLiteral("titleSize")).toInt(), 20);

        FontConfig reread;
        QVERIFY(reread.error().isEmpty());
        QCOMPARE(reread.panel().value(QStringLiteral("titleMain")).toString(),
                 QStringLiteral("Panel Main"));
        QCOMPARE(reread.panel().value(QStringLiteral("titleFallbacks")).toStringList(),
                 QStringList{QStringLiteral("Panel Fallback")});
        QCOMPARE(reread.panel().value(QStringLiteral("titleSize")).toInt(), 20);
        QCOMPARE(reread.panel().value(QStringLiteral("titleWeight")).toInt(), 400);
        QCOMPARE(reread.panel().value(QStringLiteral("titleSpacing")).toDouble(), 1.5);
        QCOMPARE(reread.panel().value(QStringLiteral("bodySize")).toInt(), 18);
        QCOMPARE(reread.popup().value(QStringLiteral("bodySize")).toInt(), 14);

        const QFont font = reread.font(QStringLiteral("panel"), QStringLiteral("title"));
        QCOMPARE(font.pixelSize(), 20);
        QCOMPARE(font.weight(), QFont::Normal);
        /* 1.5 means +10% of an em over the 1.0 default: 0.05em at 20px = 1px. */
        QCOMPARE(font.letterSpacing(), 1.0);
    }

    void sharedToggleSemantics()
    {
        FontConfig config;
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("title"),
                                   QStringLiteral("TitleFont")));
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("title"),
                                       QStringLiteral("SharedFallback")));
        QCOMPARE(config.panel().value(QStringLiteral("bodyMain")).toString(),
                 QStringLiteral("TitleFont"));
        QCOMPARE(config.panel().value(QStringLiteral("bodyFallbacks")).toStringList(),
                 QStringList{QStringLiteral("SharedFallback")});

        QVERIFY(config.setShared(QStringLiteral("panel"), false));
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("title"),
                                   QStringLiteral("OnlyTitle")));
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("body"),
                                   QStringLiteral("OnlyBody")));
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("body"),
                                       QStringLiteral("BodyFallback")));
        QCOMPARE(config.panel().value(QStringLiteral("titleMain")).toString(),
                 QStringLiteral("OnlyTitle"));
        QCOMPARE(config.panel().value(QStringLiteral("bodyMain")).toString(),
                 QStringLiteral("OnlyBody"));
        QCOMPARE(config.panel().value(QStringLiteral("titleFallbacks")).toStringList(),
                 QStringList{QStringLiteral("SharedFallback")});
        /* Unchecking keeps the body list as it was shared; edits then stay independent. */
        QCOMPARE(config.panel().value(QStringLiteral("bodyFallbacks")).toStringList(),
                 (QStringList{QStringLiteral("SharedFallback"), QStringLiteral("BodyFallback")}));

        /* Typography stays separate regardless of sharing. */
        QVERIFY(config.setFontSize(QStringLiteral("panel"), QStringLiteral("title"), 30));
        QVERIFY(config.setFontSize(QStringLiteral("panel"), QStringLiteral("body"), 16));
        QCOMPARE(config.panel().value(QStringLiteral("titleSize")).toInt(), 30);
        QCOMPARE(config.panel().value(QStringLiteral("bodySize")).toInt(), 16);

        QVERIFY(config.setShared(QStringLiteral("panel"), true));
        QCOMPARE(config.panel().value(QStringLiteral("titleMain")).toString(),
                 QStringLiteral("OnlyTitle"));
        QCOMPARE(config.panel().value(QStringLiteral("bodyMain")).toString(),
                 QStringLiteral("OnlyTitle"));
        QCOMPARE(config.panel().value(QStringLiteral("bodyFallbacks")).toStringList(),
                 QStringList{QStringLiteral("SharedFallback")});
        QCOMPARE(config.panel().value(QStringLiteral("titleSize")).toInt(), 30);
        QCOMPARE(config.panel().value(QStringLiteral("bodySize")).toInt(), 16);
        /* Popup was never touched. */
        QCOMPARE(config.popup().value(QStringLiteral("titleMain")).toString(), QString());
    }

    void fallbackOrderingAndValidation()
    {
        FontConfig config;
        QVERIFY(config.addFallbackFont(QStringLiteral("popup"), QStringLiteral("body"),
                                       QStringLiteral("First")));
        QVERIFY(config.addFallbackFont(QStringLiteral("popup"), QStringLiteral("body"),
                                       QStringLiteral("Second")));
        QVERIFY(config.addFallbackFont(QStringLiteral("popup"), QStringLiteral("body"),
                                       QStringLiteral("Third")));
        QVERIFY(!config.addFallbackFont(QStringLiteral("popup"), QStringLiteral("body"),
                                        QStringLiteral("First")));
        QVERIFY(!config.addFallbackFont(QStringLiteral("popup"), QStringLiteral("body"),
                                        QString()));
        QVERIFY(!config.removeFallbackFont(QStringLiteral("popup"), QStringLiteral("body"), 3));
        QVERIFY(!config.moveFallbackFont(QStringLiteral("popup"), QStringLiteral("body"), 0, 9));

        QVERIFY(config.moveFallbackFont(QStringLiteral("popup"), QStringLiteral("body"), 2, 0));
        QCOMPARE(config.popup().value(QStringLiteral("bodyFallbacks")).toStringList(),
                 (QStringList{QStringLiteral("Third"), QStringLiteral("First"),
                              QStringLiteral("Second")}));
        QVERIFY(config.removeFallbackFont(QStringLiteral("popup"), QStringLiteral("body"), 1));
        QCOMPARE(config.popup().value(QStringLiteral("bodyFallbacks")).toStringList(),
                 (QStringList{QStringLiteral("Third"), QStringLiteral("Second")}));

        const QByteArray before = rawConfig();
        QSignalSpy changed(&config, &FontConfig::changed);
        QVERIFY(!config.setFontSize(QStringLiteral("popup"), QStringLiteral("body"), 9));
        QVERIFY(!config.setFontSize(QStringLiteral("popup"), QStringLiteral("body"), 65));
        QVERIFY(!config.setFontWeight(QStringLiteral("popup"), QStringLiteral("body"), 600));
        QVERIFY(!config.setFontWeight(QStringLiteral("popup"), QStringLiteral("body"), 100));
        QVERIFY(!config.setLetterSpacing(QStringLiteral("popup"), QStringLiteral("body"), -0.6));
        QVERIFY(!config.setLetterSpacing(QStringLiteral("popup"), QStringLiteral("body"), 2.1));
        QVERIFY(!config.setFontSize(QStringLiteral("bogus"), QStringLiteral("body"), 12));
        QVERIFY(!config.error().isEmpty());
        QCOMPARE(rawConfig(), before);
        QCOMPARE(changed.count(), 0);
        QCOMPARE(config.popup().value(QStringLiteral("bodySize")).toInt(), 14);
        QCOMPARE(config.popup().value(QStringLiteral("bodyWeight")).toInt(), 400);
        QCOMPARE(config.popup().value(QStringLiteral("bodySpacing")).toDouble(), 1.0);
    }

    void fontResolutionOrdersAvailableFamiliesAndFallsBack()
    {
        const QString system = QFontDatabase::systemFont(QFontDatabase::GeneralFont).family();
        if (system.isEmpty()) {
            QSKIP("No system font is available in this environment");
        }
        const QStringList installed = QFontDatabase::families();
        QString secondInstalled;
        for (const QString &family : installed) {
            if (family != system) {
                secondInstalled = family;
                break;
            }
        }
        if (secondInstalled.isEmpty()) {
            QSKIP("Only one font family is installed");
        }

        FontConfig config;
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("title"),
                                   QStringLiteral("Definitely Missing Font")));
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("title"),
                                       QStringLiteral("Another Missing Font")));
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("title"),
                                       secondInstalled));
        QVERIFY(config.addFallbackFont(QStringLiteral("panel"), QStringLiteral("title"), system));
        QVERIFY(config.familyAvailable(system));
        QVERIFY(!config.familyAvailable(QStringLiteral("Definitely Missing Font")));

        const QFont font = config.font(QStringLiteral("panel"), QStringLiteral("title"));
        const QStringList families = font.families();
        QCOMPARE(families.value(0), secondInstalled);
        QCOMPARE(families.value(1), system);
        QVERIFY(!families.contains(QStringLiteral("Definitely Missing Font")));
        QVERIFY(!families.contains(QStringLiteral("Another Missing Font")));

        /* Unavailable main is skipped; reordering fallbacks changes the order. */
        QVERIFY(config.moveFallbackFont(QStringLiteral("panel"), QStringLiteral("title"), 2, 0));
        QCOMPARE(config.font(QStringLiteral("panel"), QStringLiteral("title")).families().value(0),
                 system);
        QVERIFY(config.setMainFont(QStringLiteral("panel"), QStringLiteral("title"),
                                   secondInstalled));
        const QStringList withMain =
            config.font(QStringLiteral("panel"), QStringLiteral("title")).families();
        QCOMPARE(withMain.value(0), secondInstalled);
        QCOMPARE(withMain.value(1), system);
    }

    void themeFontKeysAndAppearanceFontSizeAreNotRead()
    {
        QDir().mkpath(configDir() + QStringLiteral("/themes"));
        QFile theme(configDir() + QStringLiteral("/themes/font-test.json"));
        QVERIFY(theme.open(QIODevice::WriteOnly | QIODevice::Truncate));
        theme.write("{\"font.family\":\"Drop Me\",\"font.size\":30,"
                    "\"font\":{\"title\":{\"family\":\"X\",\"weight\":300,"
                    "\"letterSpacing\":0.2},\"body\":{\"family\":\"Y\","
                    "\"weight\":200,\"letterSpacing\":0.1}}}");
        theme.close();
        QFile rc(configDir() + QStringLiteral("/glassosdrc"));
        QVERIFY(rc.open(QIODevice::WriteOnly | QIODevice::Truncate));
        rc.write("[Appearance]\nThemeFile=font-test\nFontSize=28\n");
        rc.close();

        FontConfig config;
        /* Missing fonts.json means defaults, never values migrated from old keys. */
        QCOMPARE(config.panel().value(QStringLiteral("titleSize")).toInt(), 20);
        QCOMPARE(config.panel().value(QStringLiteral("bodySize")).toInt(), 14);
        QCOMPARE(config.panel().value(QStringLiteral("titleMain")).toString(), QString());
        QCOMPARE(config.font(QStringLiteral("panel"), QStringLiteral("title")).pixelSize(), 20);
        QCOMPARE(config.font(QStringLiteral("panel"), QStringLiteral("title")).weight(),
                 QFont::Bold);
    }
};

GLASSOSD_TEST_MAIN(TestFontConfig)
#include "tst_fontconfig.moc"
