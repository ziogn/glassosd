/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "appcatalog.h"
#include "testenv.h"

#include <QDir>
#include <QFile>
#include <QScopeGuard>
#include <QTemporaryDir>

/* Application management's list source: visible .desktop applications,
   NoDisplay components and running systemd user services as system services,
   Hidden entries and non-Application types excluded. */
class TestAppCatalog : public QObject
{
    Q_OBJECT

private:
    static void writeDesktop(const QString &dir, const QString &file, const QByteArray &content)
    {
        QVERIFY(QDir().mkpath(dir));
        QFile f(dir + QLatin1Char('/') + file);
        QVERIFY(f.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(f.write(content), content.size());
    }

private Q_SLOTS:
    void desktopEntriesAreSplitByTypeAndVisibility()
    {
        QTemporaryDir tmp;
        QVERIFY(tmp.isValid());
        const QString dir1 = tmp.path() + QStringLiteral("/applications");
        const QString dir2 = tmp.path() + QStringLiteral("/more-applications");

        writeDesktop(dir1, QStringLiteral("zeta.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Zeta\n");
        writeDesktop(dir1, QStringLiteral("alpha.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Alpha\n");
        writeDesktop(dir1, QStringLiteral("daemon.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Status Daemon\nNoDisplay=true\n");
        writeDesktop(dir1, QStringLiteral("deleted.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Deleted\nHidden=true\n");
        writeDesktop(dir1, QStringLiteral("link.desktop"),
                     "[Desktop Entry]\nType=Link\nName=A Link\n");
        writeDesktop(dir1, QStringLiteral("unnamed.desktop"),
                     "[Desktop Entry]\nType=Application\n");
        /* Duplicate id in a later directory: the first match wins. */
        writeDesktop(dir2, QStringLiteral("alpha.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Alpha Later\n");
        writeDesktop(dir2, QStringLiteral("beta.desktop"),
                     "[Desktop Entry]\nType=Application\nName=Beta\n");

        const AppCatalog::Lists lists =
            AppCatalog::scanDesktopDirs({dir1, dir2});

        QCOMPARE(lists.applications.size(), 3);
        QCOMPARE(lists.applications.at(0).toMap().value("name").toString(), QStringLiteral("Alpha"));
        QCOMPARE(lists.applications.at(0).toMap().value("id").toString(), QStringLiteral("alpha"));
        QCOMPARE(lists.applications.at(1).toMap().value("name").toString(), QStringLiteral("Beta"));
        QCOMPARE(lists.applications.at(2).toMap().value("name").toString(), QStringLiteral("Zeta"));

        QCOMPARE(lists.services.size(), 1);
        QCOMPARE(lists.services.at(0).toMap().value("name").toString(), QStringLiteral("Status Daemon"));
        QCOMPARE(lists.services.at(0).toMap().value("id").toString(), QStringLiteral("daemon"));
    }

    void systemctlOutputIsParsedAndFiltered()
    {
        const QString output = QStringLiteral(
            "pipewire.service loaded active running PipeWire Multimedia Service\n"
            "app-org.kde.kate@123.service loaded active running Kate\n"
            "glassosd.service loaded active running GlassOSD Notifications\n"
            "user@1000.service loaded active running User Manager\n"
            "nameless.service loaded active running\n"
            "socket.socket loaded active running A Socket\n");

        const QVariantList units = AppCatalog::parseSystemctlUnits(output);
        QCOMPARE(units.size(), 3);
        QCOMPARE(units.at(0).toMap().value("id").toString(), QStringLiteral("nameless"));
        QCOMPARE(units.at(0).toMap().value("name").toString(), QStringLiteral("nameless"));
        QCOMPARE(units.at(1).toMap().value("id").toString(), QStringLiteral("pipewire"));
        QCOMPARE(units.at(1).toMap().value("name").toString(), QStringLiteral("PipeWire Multimedia Service"));
        QCOMPARE(units.at(2).toMap().value("id").toString(), QStringLiteral("user@1000"));
        QCOMPARE(units.at(2).toMap().value("name").toString(), QStringLiteral("User Manager"));
    }

    /* Reloading while the previous systemctl is still running must not let the
       old process's finish callback swallow the new process's output. */
    void reloadIgnoresThePreviousSystemctlProcess()
    {
        QTemporaryDir bin;
        QVERIFY(bin.isValid());
        const QString counter = bin.path() + QStringLiteral("/count");
        const QString script = bin.path() + QStringLiteral("/systemctl");
        QFile f(script);
        QVERIFY(f.open(QIODevice::WriteOnly | QIODevice::Truncate));
        const QByteArray body = QByteArrayLiteral(
            "#!/bin/sh\n"
            "n=$(cat '" ) + counter.toUtf8() + QByteArrayLiteral("' 2>/dev/null || echo 0)\n"
            "n=$((n+1))\n"
            "echo \"$n\" > '") + counter.toUtf8() + QByteArrayLiteral("'\n"
            "if [ \"$n\" -eq 1 ]; then\n"
            "  sleep 1\n"
            "  echo 'first.service loaded active running First'\n"
            "else\n"
            "  sleep 0.2\n"
            "  echo 'second.service loaded active running Second'\n"
            "fi\n");
        QCOMPARE(f.write(body), body.size());
        f.close();
        QVERIFY(QFile::setPermissions(script, QFileDevice::ReadOwner | QFileDevice::WriteOwner
                                                  | QFileDevice::ExeOwner));

        const QByteArray oldPath = qgetenv("PATH");
        auto restorePath = qScopeGuard([oldPath] { qputenv("PATH", oldPath); });
        qputenv("PATH", QFile::encodeName(bin.path()) + ':' + oldPath);

        AppCatalog catalog;
        catalog.reload();
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(counter), 2000);
        catalog.reload();
        QVERIFY(catalog.refreshing());
        QTRY_VERIFY_WITH_TIMEOUT(!catalog.refreshing(), 2000);

        QStringList ids;
        for (const QVariant &v : catalog.services()) {
            ids.append(v.toMap().value(QStringLiteral("id")).toString());
        }
        QVERIFY2(ids.contains(QStringLiteral("second")), qPrintable(ids.join(QLatin1Char(','))));
        QVERIFY2(!ids.contains(QStringLiteral("first")), qPrintable(ids.join(QLatin1Char(','))));
    }
};

GLASSOSD_TEST_MAIN(TestAppCatalog)
#include "tst_appcatalog.moc"
