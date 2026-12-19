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

/* The Configure button is conditional on the extension being installed,
   which in practice means its UI file being present on the data path. */
class TestNotifyConfig : public QObject
{
    Q_OBJECT

private:
    static QString uiPath()
    {
        return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation)
            + QStringLiteral("/glassosd-notify-config/ui/index.html");
    }

private Q_SLOTS:
    void init()
    {
        QFile::remove(uiPath());
    }

    void remainsUnavailableUntilTheUiExists()
    {
        NotifyConfig config;
        QVERIFY(!config.available());
        QVERIFY(config.path().isEmpty());

        QVERIFY(QDir().mkpath(QFileInfo(uiPath()).path()));
        QFile ui(uiPath());
        QVERIFY(ui.open(QIODevice::WriteOnly | QIODevice::Truncate));
        ui.write("<!doctype html>");
        ui.close();

        QSignalSpy changed(&config, &NotifyConfig::changed);
        config.refresh();
        QCOMPARE(changed.count(), 1);
        QVERIFY(config.available());
        QCOMPARE(config.path(), uiPath());

        /* Repeated checks without a change must not churn QML bindings. */
        config.refresh();
        QCOMPARE(changed.count(), 1);
    }

    void disappearsWhenTheUiIsRemoved()
    {
        QVERIFY(QDir().mkpath(QFileInfo(uiPath()).path()));
        {
            QFile ui(uiPath());
            QVERIFY(ui.open(QIODevice::WriteOnly | QIODevice::Truncate));
        }
        NotifyConfig config;
        QVERIFY(config.available());

        QVERIFY(QFile::remove(uiPath()));
        QSignalSpy changed(&config, &NotifyConfig::changed);
        config.refresh();
        QCOMPARE(changed.count(), 1);
        QVERIFY(!config.available());
    }

    void openWithoutTheUiReportsFailure()
    {
        NotifyConfig config;
        QVERIFY(!config.available());
        QTest::ignoreMessage(QtWarningMsg, "glassosd: glassosd-notify-config is not installed; cannot open its UI");
        QVERIFY(!config.open());
        /* Still absent, so open() did not invent an available state. */
        QVERIFY(!config.available());
    }
};

GLASSOSD_TEST_MAIN(TestNotifyConfig)
#include "tst_notifyconfig.moc"
