/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "appsettings.h"
#include "rules.h"
#include "testenv.h"

#include <KSharedConfig>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSignalSpy>
#include <QStandardPaths>

/* The application management page's backend: per-app values live in the
   [Rule app-<id>] groups of glassosdrc, reuse NotifyConfig's defaults and
   validation, prune empty rule groups, and feed the same rules engine as
   hand-written rules. */
class TestAppSettings : public QObject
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
        KSharedConfig::openConfig(QStringLiteral("glassosdrc"))->reparseConfiguration();
    }

    static QByteArray rawConfig()
    {
        QFile file(configPath());
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.readAll();
    }

    static Rules rules()
    {
        auto config = KSharedConfig::openConfig(QStringLiteral("glassosdrc"));
        config->reparseConfiguration();
        Rules r;
        r.load(config);
        return r;
    }

    static Notification note(const QString &app, Urgency urgency = Urgency::Normal)
    {
        Notification n;
        n.id = 1;
        n.appName = app;
        n.urgency = urgency;
        return n;
    }

private Q_SLOTS:
    void init()
    {
        QFile::setPermissions(configPath(), QFileDevice::ReadOwner | QFileDevice::WriteOwner);
        QFile::remove(configPath());
        QFile::remove(configPath() + QStringLiteral("~"));
        KSharedConfig::openConfig(QStringLiteral("glassosdrc"))->reparseConfiguration();
    }

    void unconfiguredAppUsesGlobalDefaults()
    {
        AppSettings settings;
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Enabled")).toBool(), true);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Ignored")).toBool(), false);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("AlwaysCollapsed")).toBool(), false);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Timeout")).toInt(), 6000);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("TimeoutLow")).toInt(), 4000);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("TimeoutCritical")).toInt(), 0);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("SnoozeMinutes")).toInt(), 10);
        QVERIFY(settings.error().isEmpty());
    }

    void muteWritesRuleAndPrunesWhenCleared()
    {
        AppSettings settings;
        QSignalSpy rulesChanged(&settings, &AppSettings::rulesChanged);

        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Enabled"), false));
        QVERIFY(settings.error().isEmpty());
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Enabled")).toBool(), false);
        QCOMPARE(rulesChanged.count(), 1);
        QVERIFY(settings.revision() >= 1);
        QByteArray raw = rawConfig();
        QVERIFY(raw.contains("[Rule app-Firefox]"));
        QVERIFY(raw.contains("appname=Firefox"));
        QVERIFY(raw.contains("skip_display=true"));

        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Enabled"), true));
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Enabled")).toBool(), true);
        raw = rawConfig();
        QVERIFY(!raw.contains("[Rule app-Firefox]"));
        QVERIFY(!raw.contains("skip_display"));
    }

    void ignoreOwnsMuteAndBlocksReEnable()
    {
        AppSettings settings;
        QVERIFY(settings.setAppValue(QStringLiteral("Slack"), QStringLiteral("Ignored"), true));
        QCOMPARE(settings.value(QStringLiteral("Slack"), QStringLiteral("Ignored")).toBool(), true);
        QCOMPARE(settings.value(QStringLiteral("Slack"), QStringLiteral("Enabled")).toBool(), false);
        QByteArray raw = rawConfig();
        QVERIFY(raw.contains("history_ignore=true"));
        QVERIFY(raw.contains("skip_display=true"));

        QVERIFY(!settings.setAppValue(QStringLiteral("Slack"), QStringLiteral("Enabled"), true));
        QVERIFY(!settings.error().isEmpty());
        QCOMPARE(settings.value(QStringLiteral("Slack"), QStringLiteral("Enabled")).toBool(), false);

        QVERIFY(settings.setAppValue(QStringLiteral("Slack"), QStringLiteral("Ignored"), false));
        QVERIFY(settings.error().isEmpty());
        raw = rawConfig();
        QVERIFY(!raw.contains("[Rule app-Slack]"));
        QVERIFY(!raw.contains("history_ignore"));
    }

    void numericKeysReuseGlobalValidationAndWriteUrgencyGroups()
    {
        AppSettings settings;

        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Timeout"), 1500));
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("TimeoutLow"), 2500));
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("TimeoutCritical"), 3500));
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("SnoozeMinutes"), 15));
        QVERIFY(settings.error().isEmpty());

        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("Timeout")).toInt(), 1500);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("TimeoutLow")).toInt(), 2500);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("TimeoutCritical")).toInt(), 3500);
        QCOMPARE(settings.value(QStringLiteral("Firefox"), QStringLiteral("SnoozeMinutes")).toInt(), 15);

        const QByteArray raw = rawConfig();
        QVERIFY(raw.contains("[Rule app-Firefox]"));
        QVERIFY(raw.contains("timeout=1500"));
        QVERIFY(raw.contains("snooze=15"));
        QVERIFY(raw.contains("[Rule app-Firefox low]"));
        QVERIFY(raw.contains("match_urgency=0"));
        QVERIFY(raw.contains("timeout=2500"));
        QVERIFY(raw.contains("[Rule app-Firefox critical]"));
        QVERIFY(raw.contains("match_urgency=2"));
        QVERIFY(raw.contains("timeout=3500"));

        /* Invalid numbers are rejected without touching the file. */
        const QByteArray before = rawConfig();
        QVERIFY(!settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Timeout"), -1));
        QVERIFY(!settings.error().isEmpty());
        QVERIFY(!settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("SnoozeMinutes"), -1));
        QVERIFY(!settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Timeout"), QStringLiteral("1500")));
        QVERIFY(!settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Enabled"), QStringLiteral("yes")));
        QVERIFY(!settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("NotAKey"), true));
        QCOMPARE(rawConfig(), before);
    }

    void legacyTogglesAndAlwaysCollapsedStillWork()
    {
        AppSettings settings;

        /* The four switches already used by the history panel keep their own
           read/write behaviour, and their rule groups still prune away. */
        settings.setMuted(QStringLiteral("Slack"), true);
        QVERIFY(settings.muted(QStringLiteral("Slack")));
        QVERIFY(rawConfig().contains("skip_display=true"));
        settings.setMuted(QStringLiteral("Slack"), false);
        QVERIFY(!settings.muted(QStringLiteral("Slack")));
        QVERIFY(!rawConfig().contains("[Rule app-Slack]"));

        settings.setNeverExpires(QStringLiteral("Slack"), true);
        QVERIFY(settings.neverExpires(QStringLiteral("Slack")));
        QVERIFY(rawConfig().contains("timeout=0"));
        settings.setNeverExpires(QStringLiteral("Slack"), false);
        QVERIFY(!settings.neverExpires(QStringLiteral("Slack")));
        QVERIFY(!rawConfig().contains("[Rule app-Slack]"));

        settings.setIgnored(QStringLiteral("Slack"), true);
        QVERIFY(settings.ignored(QStringLiteral("Slack")));
        QVERIFY(settings.muted(QStringLiteral("Slack")));
        settings.setIgnored(QStringLiteral("Slack"), false);
        QVERIFY(!settings.ignored(QStringLiteral("Slack")));
        QVERIFY(!rawConfig().contains("[Rule app-Slack]"));

        settings.setAlwaysCollapsed(QStringLiteral("Slack"), true);
        QVERIFY(settings.alwaysCollapsed(QStringLiteral("Slack")));
        settings.setAlwaysCollapsed(QStringLiteral("Slack"), false);
        QVERIFY(!settings.alwaysCollapsed(QStringLiteral("Slack")));
        QVERIFY(!rawConfig().contains("[Rule app-Slack]"));

        /* AlwaysCollapsed through the new generic path writes the same key. */
        QVERIFY(settings.setAppValue(QStringLiteral("Slack"), QStringLiteral("AlwaysCollapsed"), true));
        QCOMPARE(settings.value(QStringLiteral("Slack"), QStringLiteral("AlwaysCollapsed")).toBool(), true);
        QVERIFY(settings.alwaysCollapsed(QStringLiteral("Slack")));
        QVERIFY(rawConfig().contains("always_collapsed=true"));
    }

    void writtenRulesDriveTheEngine()
    {
        AppSettings settings;
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("Timeout"), 1500));
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("TimeoutLow"), 2500));
        QVERIFY(settings.setAppValue(QStringLiteral("Firefox"), QStringLiteral("SnoozeMinutes"), 0));

        const Rules r = rules();
        Notification normal = note(QStringLiteral("Firefox"));
        r.apply(normal);
        QCOMPARE(normal.timeoutMs, 1500);
        QCOMPARE(normal.snoozeMinutes, 0);

        Notification low = note(QStringLiteral("Firefox"), Urgency::Low);
        r.apply(low);
        QCOMPARE(low.timeoutMs, 2500);

        Notification other = note(QStringLiteral("Kate"));
        r.apply(other);
        QCOMPARE(other.timeoutMs, -1);
        QCOMPARE(other.snoozeMinutes, -1);
    }
};

GLASSOSD_TEST_MAIN(TestAppSettings)
#include "tst_appsettings.moc"
