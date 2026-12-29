/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "appcatalog.h"

#include <QDir>
#include <QFileInfo>
#include <QHash>
#include <QIcon>
#include <QMetaType>
#include <QProcess>
#include <QPointer>
#include <QSettings>
#include <QSet>
#include <QStandardPaths>
#include <QRunnable>
#include <QThreadPool>
#include <QTimer>

#include <algorithm>
#include <functional>

namespace
{
QVariantMap entry(const QString &name, const QString &id, const QString &detail,
                  const QString &icon = QString())
{
    QVariantMap map;
    map.insert(QStringLiteral("name"), name);
    map.insert(QStringLiteral("id"), id);
    map.insert(QStringLiteral("detail"), detail);
    map.insert(QStringLiteral("icon"), icon);
    return map;
}

/* Turns the Icon value of a desktop entry into an image:// URL the UI can load,
   or an empty string when nothing can be resolved. IconProvider replaces a
   missing icon with the generic dialog-information glyph, so the check has to
   happen here: the application list must leave the icon out, not show a
   placeholder. Must run on the GUI thread. */
QString resolveIconSource(const QString &icon)
{
    const QString trimmed = icon.trimmed();
    if (trimmed.isEmpty()) {
        return {};
    }
    QIcon probe;
    if (QDir::isAbsolutePath(trimmed)) {
        probe = QIcon(trimmed);
    } else {
        probe = QIcon::fromTheme(trimmed);
        if (probe.isNull() && trimmed.endsWith(QLatin1String("-symbolic"))) {
            probe = QIcon::fromTheme(trimmed.chopped(9));
        }
    }
    if (probe.isNull()) {
        return {};
    }
    return QStringLiteral("image://icon/") + trimmed;
}

void sortByName(QVariantList &list)
{
    std::sort(list.begin(), list.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value(QStringLiteral("name")).toString().compare(
                   b.toMap().value(QStringLiteral("name")).toString(),
                   Qt::CaseInsensitive) < 0;
    });
}

/* Walks the desktop-entry directories and parses every .desktop file with
   QSettings. Runs on a worker thread: QSettings is created inside the scan on
   that thread, never shared across threads. */
class DesktopScanTask : public QRunnable
{
public:
    DesktopScanTask(const QStringList &dirs,
                    std::function<void(AppCatalog::Lists)> deliver)
        : m_dirs(dirs)
        , m_deliver(std::move(deliver))
    {
    }

    void run() override
    {
        AppCatalog::Lists lists;
        try {
            lists = AppCatalog::scanDesktopDirs(m_dirs);
        } catch (...) {
            /* Never let an exception escape a pool thread; the reply just
               carries an empty catalog and the next reload retries. */
            lists = AppCatalog::Lists{};
        }
        if (m_deliver) {
            m_deliver(lists);
        }
    }

private:
    QStringList m_dirs;
    std::function<void(AppCatalog::Lists)> m_deliver;
};
} // namespace

AppCatalog::AppCatalog(QObject *parent)
    : QObject(parent)
{
    m_systemctlTimeout.setSingleShot(true);
    connect(&m_systemctlTimeout, &QTimer::timeout, this, [this] {
        if (m_systemctl && m_refreshing) {
            m_systemctl->kill();
        }
    });
}

void AppCatalog::setRefreshing(bool refreshing)
{
    if (m_refreshing == refreshing) {
        return;
    }
    m_refreshing = refreshing;
    Q_EMIT refreshingChanged();
}

void AppCatalog::reload()
{
    const quint64 seq = ++m_scanSeq;
    const QStringList dirs = QStandardPaths::standardLocations(QStandardPaths::ApplicationsLocation);
    QPointer<AppCatalog> self(this);
    QThreadPool::globalInstance()->start(new DesktopScanTask(
        dirs, [self, seq](Lists lists) {
            /* Hop back to the UI thread and apply only if this is still the
               newest reload and the catalog has not been destroyed. */
            if (!self) {
                return;
            }
            QMetaObject::invokeMethod(
                self.data(),
                [self, seq, lists] {
                    if (self && self->m_scanSeq == seq) {
                        self->applyDesktopLists(lists);
                    }
                },
                Qt::QueuedConnection);
        }));

    /* The previous systemd scan is superseded; drop its rows until the new
       one finishes, matching the synchronous reload's reset. */
    m_systemdUnits.clear();
    rebuildServices();
    Q_EMIT changed();

    m_systemctlTimeout.stop();
    if (m_systemctl) {
        m_systemctl->disconnect(this);
        if (m_systemctl->state() != QProcess::NotRunning) {
            m_systemctl->kill();
        }
        m_systemctl->deleteLater();
        m_systemctl = nullptr;
    }

    m_systemctl = new QProcess(this);
    m_systemctl->setProgram(QStringLiteral("systemctl"));
    m_systemctl->setArguments({QStringLiteral("--user"), QStringLiteral("list-units"),
                               QStringLiteral("--type=service"), QStringLiteral("--state=running"),
                               QStringLiteral("--no-legend"), QStringLiteral("--plain")});
    QPointer<QProcess> process(m_systemctl);
    connect(m_systemctl, &QProcess::finished, this, [this, process](int, QProcess::ExitStatus) {
        if (process && process == m_systemctl) {
            finishSystemdScan(process);
        }
    });
    connect(m_systemctl, &QProcess::errorOccurred, this, [this, process](QProcess::ProcessError) {
        if (process && process == m_systemctl) {
            finishSystemdScan(process);
        }
    });
    setRefreshing(true);
    m_systemctl->start();
    /* Do not let a missing or wedged systemctl keep the page spinner alive. */
    m_systemctlTimeout.start(2000);
}

void AppCatalog::finishSystemdScan(QProcess *process)
{
    if (!process || process != m_systemctl) {
        return;
    }
    m_systemctlTimeout.stop();
    const QString output = QString::fromLocal8Bit(process->readAllStandardOutput());
    m_systemdUnits = parseSystemctlUnits(output);
    rebuildServices();
    process->deleteLater();
    m_systemctl = nullptr;
    setRefreshing(false);
    Q_EMIT changed();
}

void AppCatalog::applyDesktopLists(const Lists &lists)
{
    m_applications = lists.applications;
    for (QVariant &value : m_applications) {
        QVariantMap app = value.toMap();
        app.insert(QStringLiteral("iconSource"),
                   resolveIconSource(app.value(QStringLiteral("icon")).toString()));
        value = app;
    }
    m_desktopServices = lists.services;
    rebuildServices();
    Q_EMIT changed();
}

void AppCatalog::rebuildServices()
{
    QVariantList services = m_desktopServices;
    QSet<QString> seenIds;
    seenIds.reserve(m_desktopServices.size());
    for (const QVariant &existing : std::as_const(m_desktopServices)) {
        seenIds.insert(existing.toMap().value(QStringLiteral("id")).toString());
    }
    for (const QVariant &v : std::as_const(m_systemdUnits)) {
        const QVariantMap unit = v.toMap();
        const QString unitName = unit.value(QStringLiteral("id")).toString();
        /* A running service that already has a NoDisplay desktop entry is one
           component, not two rows: skip the unit when its id matches. */
        if (!seenIds.contains(unitName)) {
            seenIds.insert(unitName);
            services.append(unit);
        }
    }
    sortByName(services);
    m_services = services;
}

AppCatalog::Lists AppCatalog::scanDesktopDirs(const QStringList &dirs)
{
    Lists result;
    QHash<QString, bool> seen;

    for (const QString &dirPath : dirs) {
        QDir dir(dirPath);
        if (!dir.exists()) {
            continue;
        }
        const QStringList files =
            dir.entryList({QStringLiteral("*.desktop")}, QDir::Files, QDir::Name);
        for (const QString &file : files) {
            QString id = file;
            id.chop(8);
            if (seen.contains(id)) {
                continue;
            }
            seen.insert(id, true);

            QSettings df(dir.absoluteFilePath(file), QSettings::IniFormat);
            df.beginGroup(QStringLiteral("Desktop Entry"));
            if (df.value(QStringLiteral("Type")).toString() != QLatin1String("Application")) {
                continue;
            }
            if (df.value(QStringLiteral("Hidden"), false).toBool()) {
                continue;
            }
            /* QSettings splits unescaped commas into a list, and toString()
               then yields an empty string; put the display name back together
               instead of dropping the application. */
            const QVariant nameValue = df.value(QStringLiteral("Name"));
            QString name = nameValue.toString();
            if (name.isEmpty() && nameValue.typeId() == QMetaType::QStringList) {
                name = nameValue.toStringList().join(QStringLiteral(", "));
            }
            name = name.trimmed();
            if (name.isEmpty()) {
                continue;
            }
            const bool noDisplay = df.value(QStringLiteral("NoDisplay"), false).toBool();
            const QString icon = df.value(QStringLiteral("Icon")).toString().trimmed();
            if (noDisplay) {
                result.services.append(entry(name, id, id, icon));
            } else {
                result.applications.append(entry(name, id, id, icon));
            }
        }
    }

    sortByName(result.applications);
    sortByName(result.services);
    return result;
}

QVariantList AppCatalog::parseSystemctlUnits(const QString &output)
{
    QVariantList services;
    const QStringList lines = output.split(QLatin1Char('\n'), Qt::SkipEmptyParts);
    for (const QString &raw : lines) {
        const QString line = raw.trimmed();
        if (line.isEmpty()) {
            continue;
        }
        const QStringList fields = line.simplified().split(QLatin1Char(' '));
        if (fields.size() < 4) {
            continue;
        }
        const QString unit = fields.first();
        if (!unit.endsWith(QLatin1String(".service"))) {
            continue;
        }
        /* app-*.service units are transient scopes created by applications and
           glassosd.service is the notification daemon itself; neither is a
           per-app target the user would configure here. */
        if (unit == QLatin1String("glassosd.service") || unit.startsWith(QLatin1String("app-"))) {
            continue;
        }
        const QString unitId = unit.chopped(8);
        QString description = fields.mid(4).join(QLatin1Char(' '));
        if (description.isEmpty()) {
            description = unitId;
        }
        const QString name = description;
        services.append(entry(name, unitId, unit));
    }
    sortByName(services);
    return services;
}
