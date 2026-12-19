/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "notifyconfig.h"
#include "testenv.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSignalSpy>
#include <QStandardPaths>

/* The built-in settings view reads defaults for missing keys, writes one
   changed key at a time into ~/.config/glassosdrc, and never persists a
   value its controls would reject. */
class TestNotifyConfig : public QObject
{
    Q_OBJECT

private:
    static QString configPath()
    {
        return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
            + QStringLiteral("/glassosdrc");
    }

    static void seed(const QByteArray &content)
    {
        QVERIFY(QDir().mkpath(QFileInfo(configPath()).path()));
        QFile file(configPath());
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(file.write(content), content.size());
        file.close();
    }

    static QByteArray rawConfig()
    {
        QFile file(configPath());
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.readAll();
    }

private Q_SLOTS:
    void init()
    {
        QFile::setPermissions(configPath(), QFileDevice::ReadOwner | QFileDevice::WriteOwner);
        QFile::remove(configPath());
        QFile::remove(configPath() + QStringLiteral("~"));
    }

    void missingKeysUseManPageDefaults()
    {
        seed("[Other]\nKeep=yes\n\n[Notifications]\nEnabled=false\nLimit=7\n");
        NotifyConfig config;

        const QVariantMap v = config.values();
        QCOMPARE(v.size(), 20);
        QCOMPARE(v.value("Language").toString(), QStringLiteral("system"));
        QCOMPARE(v.value("Enabled").toBool(), false);
        QCOMPARE(v.value("Limit").toInt(), 7);
        QCOMPARE(v.value("HistoryLength").toInt(), 200);
        QCOMPARE(v.value("Timeout").toInt(), 6000);
        QCOMPARE(v.value("TimeoutLow").toInt(), 4000);
        QCOMPARE(v.value("TimeoutCritical").toInt(), 0);
        QCOMPARE(v.value("HoverPause").toBool(), true);
        QCOMPARE(v.value("IndicateHidden").toBool(), true);
        QCOMPARE(v.value("CoalesceThreshold").toInt(), 3);
        QCOMPARE(v.value("CoalesceWindowMs").toInt(), 20000);
        QCOMPARE(v.value("AutoCollapseOver").toInt(), 3);
        QCOMPARE(v.value("IdleThresholdMs").toInt(), 120000);
        QCOMPARE(v.value("NewestFirst").toBool(), false);
        QCOMPARE(v.value("SnoozeMinutes").toInt(), 10);
        QCOMPARE(v.value("QuietWhileBusy").toBool(), false);
        QCOMPARE(v.value("JobProgress").toBool(), true);
        QCOMPARE(v.value("AppProgress").toBool(), true);
        QCOMPARE(v.value("LockscreenPrivacy").toString(), QStringLiteral("show"));
        QCOMPARE(v.value("Portal").toBool(), true);
        QVERIFY(!v.contains("DoNotDisturb"));
        QVERIFY(config.error().isEmpty());
    }

    void writingOneKeyKeepsOtherGroupsAndKeys()
    {
        seed("[Other]\nKeep=yes\n\n[Notifications]\nEnabled=false\nLimit=4\nHoverPause=false\n");
        NotifyConfig config;
        QSignalSpy valuesChanged(&config, &NotifyConfig::valuesChanged);

        QVERIFY(config.setValue(QStringLiteral("Limit"), QVariant(9)));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.values().value("Limit").toInt(), 9);
        QCOMPARE(valuesChanged.count(), 1);

        const QByteArray raw = rawConfig();
        QVERIFY(raw.contains("Limit=9"));
        QVERIFY(raw.contains("Enabled=false"));
        QVERIFY(raw.contains("HoverPause=false"));
        QVERIFY(raw.contains("[Other]"));
        QVERIFY(raw.contains("Keep=yes"));
        /* The other 17 defaults are display-only until edited; they must not
           be written back as full [Notifications] groups. */
        QVERIFY(!raw.contains("HistoryLength"));
        QVERIFY(!raw.contains("Timeout="));
        QVERIFY(!raw.contains("DoNotDisturb"));

        /* A fresh reader sees the same single edit. */
        NotifyConfig reread;
        QCOMPARE(reread.values().value("Limit").toInt(), 9);
        QCOMPARE(reread.values().value("Enabled").toBool(), false);
    }

    void writingWhenFileIsMissingCreatesIt()
    {
        QVERIFY(!QFile::exists(configPath()));
        NotifyConfig config;
        QCOMPARE(config.values().value("Limit").toInt(), 4);

        QVERIFY(config.setValue(QStringLiteral("Limit"), QVariant(2)));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.values().value("Limit").toInt(), 2);
        const QByteArray raw = rawConfig();
        QVERIFY(raw.contains("Limit=2"));
        QVERIFY(raw.contains("[Notifications]"));
        QVERIFY(!raw.contains("HistoryLength"));
    }

    void boolAndEnumEditsPersist()
    {
        seed("[Notifications]\nEnabled=true\nLockscreenPrivacy=show\n");
        NotifyConfig config;

        QVERIFY(config.setValue(QStringLiteral("Enabled"), QVariant(false)));
        QCOMPARE(config.values().value("Enabled").toBool(), false);
        QVERIFY(config.setValue(QStringLiteral("LockscreenPrivacy"), QVariant(QStringLiteral("hide-content"))));
        QCOMPARE(config.values().value("LockscreenPrivacy").toString(), QStringLiteral("hide-content"));

        const QByteArray raw = rawConfig();
        QVERIFY(raw.contains("Enabled=false"));
        QVERIFY(raw.contains("LockscreenPrivacy=hide-content"));
        QVERIFY(raw.contains("Limit=") == false);
    }

    void languageDefaultsToSystemAndPersists()
    {
        QVERIFY(!QFile::exists(configPath()));
        NotifyConfig config;
        QCOMPARE(config.values().value("Language").toString(), QStringLiteral("system"));
        QSignalSpy valuesChanged(&config, &NotifyConfig::valuesChanged);

        QVERIFY(config.setValue(QStringLiteral("Language"), QVariant(QStringLiteral("zh_CN"))));
        QVERIFY(config.error().isEmpty());
        QCOMPARE(config.values().value("Language").toString(), QStringLiteral("zh_CN"));
        QCOMPARE(valuesChanged.count(), 1);
        QVERIFY(rawConfig().contains("Language=zh_CN"));

        QVERIFY(!config.setValue(QStringLiteral("Language"), QVariant(QStringLiteral("fr"))));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(config.error().contains(QStringLiteral("system")));
        QCOMPARE(config.values().value("Language").toString(), QStringLiteral("zh_CN"));

        NotifyConfig reread;
        QCOMPARE(reread.values().value("Language").toString(), QStringLiteral("zh_CN"));
    }

    void reloadPicksUpExternalEdits()
    {
        seed("[Notifications]\nLimit=4\n");
        NotifyConfig config;
        QCOMPARE(config.values().value("Limit").toInt(), 4);

        seed("[Notifications]\nLimit=11\nEnabled=false\n");
        config.reload();
        QCOMPARE(config.values().value("Limit").toInt(), 11);
        QCOMPARE(config.values().value("Enabled").toBool(), false);
        QCOMPARE(config.values().value("HistoryLength").toInt(), 200);
        QVERIFY(config.error().isEmpty());
    }

    void invalidValuesAreRejectedWithoutWriting()
    {
        seed("[Notifications]\nEnabled=true\nLimit=4\nHistoryLength=200\nLockscreenPrivacy=show\n");
        const QByteArray before = rawConfig();
        NotifyConfig config;
        QSignalSpy valuesChanged(&config, &NotifyConfig::valuesChanged);

        QVERIFY(!config.setValue(QStringLiteral("Limit"), QVariant(-1)));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setValue(QStringLiteral("Limit"), QVariant(1.5)));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setValue(QStringLiteral("Limit"), QVariant(QStringLiteral("5"))));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setValue(QStringLiteral("Limit"), QVariant(2147483648.0)));
        QVERIFY(!config.error().isEmpty());
        QVERIFY(!config.setValue(QStringLiteral("HistoryLength"), QVariant(0)));
        QVERIFY(config.error().contains(QStringLiteral("at least 1")));
        QVERIFY(!config.setValue(QStringLiteral("HistoryLength"), QVariant(-3)));
        QVERIFY(!config.setValue(QStringLiteral("Enabled"), QVariant(QStringLiteral("yes"))));
        QVERIFY(!config.setValue(QStringLiteral("LockscreenPrivacy"), QVariant(QStringLiteral("bogus"))));
        QVERIFY(!config.setValue(QStringLiteral("DoesNotExist"), QVariant(true)));
        QVERIFY(!config.setValue(QStringLiteral("DoNotDisturb"), QVariant(true)));

        QCOMPARE(rawConfig(), before);
        QCOMPARE(config.values().value("Limit").toInt(), 4);
        QCOMPARE(config.values().value("HistoryLength").toInt(), 200);
        QCOMPARE(config.values().value("Enabled").toBool(), true);
        QCOMPARE(config.values().value("LockscreenPrivacy").toString(), QStringLiteral("show"));
        QCOMPARE(valuesChanged.count(), 0);
    }

    void readOnlyFileFailsAndKeepsThePreviousValue()
    {
        seed("[Notifications]\nLimit=4\n");
        QFile file(configPath());
        QVERIFY(file.setPermissions(QFileDevice::ReadOwner | QFileDevice::ReadGroup
                                    | QFileDevice::ReadOther));
        file.close();
        if (QFileInfo(configPath()).isWritable())
            QSKIP("read-only files are still writable for this user");

        NotifyConfig config;
        QSignalSpy valuesChanged(&config, &NotifyConfig::valuesChanged);
        QVERIFY(!config.setValue(QStringLiteral("Limit"), QVariant(8)));
        QVERIFY(!config.error().isEmpty());
        QCOMPARE(config.values().value("Limit").toInt(), 4);
        QCOMPARE(valuesChanged.count(), 0);
        QVERIFY(rawConfig().contains("Limit=4"));

        QVERIFY(file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner));
    }
};

GLASSOSD_TEST_MAIN(TestNotifyConfig)
#include "tst_notifyconfig.moc"
