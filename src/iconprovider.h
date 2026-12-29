/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    Resolves "image://icon/audio-volume-high" against the icon theme.

    Phase 1 only needs the standard audio/brightness/keyboard icons, which
    Breeze always ships, so plain QIcon::fromTheme (which follows the theme's
    own Inherits= chain down to hicolor) is enough. The Papirus-Dark leg of the
    dunstrc chain exists for third-party *application* icons and is therefore a
    Phase 3 concern, handled when notifications arrive.
*/
#pragma once

#include <QCache>
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QGuiApplication>
#include <QIcon>
#include <QImage>
#include <QImageReader>
#include <QMutex>
#include <QMutexLocker>
#include <QPixmap>
#include <QQuickImageProvider>
#include <QScreen>
#include <QSet>
#include <QThread>
#include <QUrl>

class IconProvider : public QQuickImageProvider
{
public:
    IconProvider()
        : QQuickImageProvider(QQuickImageProvider::Image)
    {
        /* History lists and panels ask for the same handful of icons over and
           over; 200 entries is plenty for a session without letting app icons
           from a long backlog grow without bound. */
        m_cache.setMaxCost(200);
    }

    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override
    {
        /* requestImage can be reached from Qt Quick's image reader thread as
           well as the GUI thread. QIcon, QPixmap and the KDE icon engine are
           GUI-thread objects, so resolve on the GUI thread and hand back a
           QImage, which is safe to share and read from the reader thread. */
        if (QThread::currentThread() != QCoreApplication::instance()->thread()) {
            QImage result;
            QSize resultSize;
            QMetaObject::invokeMethod(QCoreApplication::instance(), [&] {
                result = requestImage(id, &resultSize, requested);
            }, Qt::BlockingQueuedConnection);
            if (size) {
                *size = resultSize;
            }
            return result;
        }
        /* Theme and scale changes invalidate every rendered icon: the same id
           can resolve to a different drawing, or to a different raster size.
           requested is already in device pixels, but folding the primary
           screen's DPR into the epoch also drops the old rasterisations when
           the scale changes without a re-request. IconStyle switches what QML
           asks for (own glyphs bypass this provider; theme names differ), so
           the id part of the key covers that case. */
        QScreen *screen = QGuiApplication::primaryScreen();
        const qreal dpr = screen ? screen->devicePixelRatio() : 1.0;
        const QString epoch = QIcon::themeName() + QLatin1Char('\x1f')
            + QIcon::fallbackThemeName() + QLatin1Char('\x1f')
            + QString::number(dpr, 'f', 2);
        /* A path is a file to load, not a name to look up: QIcon::fromTheme
           only knows names, and given a path Qt's own loader finds nothing.
           Notifications carry paths through app_icon and image-path. A file
           that will not load falls through to the theme, and so to the
           fallback icon, like any other missing icon. Path results are cached
           too, keyed on the file's mtime and size so an edited file is picked
           up without waiting for the theme epoch to change. */
        const QString decoded = QUrl::fromPercentEncoding(id.toUtf8());
        const QString path = decoded.startsWith(QLatin1String("file:")) ? QUrl(decoded).toLocalFile() : decoded;
        const bool isPath = QDir::isAbsolutePath(path);
        QString cacheKey = id + QLatin1Char('\x1f')
            + QString::number(requested.width()) + QLatin1Char('x')
            + QString::number(requested.height());
        if (isPath) {
            const QFileInfo info(path);
            cacheKey += QLatin1Char('\x1f');
            cacheKey += QString::number(info.lastModified().toMSecsSinceEpoch());
            cacheKey += QLatin1Char('\x1f');
            cacheKey += QString::number(info.size());
        }
        {
            /* Lookups are cheap and must hold the lock; rendering is not, so
               release it before touching the disk or the icon theme. */
            QMutexLocker locker(&m_mutex);
            if (epoch != m_cacheEpoch) {
                m_cache.clear();
                m_cacheEpoch = epoch;
            }
            if (const QImage *cached = m_cache.object(cacheKey)) {
                if (size) {
                    *size = cached->size();
                }
                return *cached;
            }
        }

        if (isPath) {
            QImageReader reader(path);
            const int asked = qMax(requested.width(), requested.height());
            const QSize full = reader.size();
            if (asked > 0 && full.isValid() && (full.width() > asked || full.height() > asked)) {
                reader.setScaledSize(full.scaled(asked, asked, Qt::KeepAspectRatio).expandedTo(QSize(1, 1)));
            }
            const QImage img = reader.read();
            if (!img.isNull()) {
                if (size) {
                    *size = img.size();
                }
                if (!img.isNull()) {
                    QMutexLocker locker(&m_mutex);
                    if (epoch == m_cacheEpoch) {
                        m_cache.insert(cacheKey, new QImage(img));
                    }
                }
                return img;
            }
        }

        /* Every step of the chain, because each one has been the answer at
           least once and a missing icon is silent otherwise.

           The -symbolic retry is for the loader that needs it. Plasma
           announces a headset as "portable-symbolic", a name Breeze does not
           ship any file for, while it does ship "portable". KDE's icon engine
           resolves that on its own — measured, it returns an icon for every
           -symbolic name tried — so this line does nothing when the engine is
           present. Qt's built-in loader does no such thing, and that is
           exactly the configuration where icons were reported broken. */
        QIcon icon = QIcon::fromTheme(decoded);
        if (icon.isNull() && decoded.endsWith(QLatin1String("-symbolic"))) {
            icon = QIcon::fromTheme(decoded.chopped(9));
        }
        if (icon.isNull()) {
            icon = QIcon::fromTheme(QStringLiteral("dialog-information"));
        }
        if (icon.isNull()) {
            /* Nothing resolved, which means no usable icon theme rather than
               one missing name — every theme has dialog-information. Said
               once per name: a notification storm must not become a log
               storm, and the first line is the one that explains it. */
            static QSet<QString> reported;
            static QMutex reportMutex;
            bool shouldReport = false;
            {
                QMutexLocker locker(&reportMutex);
                if (!reported.contains(decoded)) {
                    reported.insert(decoded);
                    shouldReport = true;
                }
            }
            if (shouldReport) {
                qWarning("glassosd: no icon for '%s' and no dialog-information either — "
                         "icon theme '%s' is not resolving. Is an icon theme installed?",
                         qPrintable(decoded), qPrintable(QIcon::themeName()));
            }
            return {};
        }

        /* Ask for what the caller wants, but never for more than the theme
           actually has.

           Which matters only when KDE's icon engine is absent. With it — it
           arrives with plasma-integration — Breeze's SVGs are rendered at
           whatever size is asked for, and this cap never binds. Without it,
           Qt's own loader is limited to the sizes a theme ships on disk, and
           Breeze has no scalable directory: audio-volume-high exists at 16,
           22 and 24px and nothing larger, measured on a current Breeze. Ask
           that loader for 90 and it stretches the 24px drawing to 90.

           Taking the largest the theme really has means the scene graph does
           any scaling once, with its own filtering, rather than receiving
           something already stretched. It cannot invent detail the theme
           never drew — an icon that only exists at 24px will still look soft
           at 60 — but it is no longer degraded twice on the way.

           The old floor of 64 is gone with it: raising a request cannot
           improve an icon whose source size is fixed, and on the built-in
           loader it was what triggered the upscale. */
        const int asked = qMax(requested.width(), requested.height());
        const int want = asked > 0 ? asked : 64;
        const QSize available = icon.actualSize(QSize(want, want));
        const int edge = available.isEmpty() ? want : qMin(want, qMax(available.width(),
                                                                     available.height()));

        QPixmap pm = icon.pixmap(QSize(edge, edge));
        const QImage img = pm.toImage();
        if (size) {
            *size = img.size();
        }
        if (!img.isNull()) {
            QMutexLocker locker(&m_mutex);
            if (epoch == m_cacheEpoch) {
                m_cache.insert(cacheKey, new QImage(img));
            }
        }
        return img;
    }

private:
    QCache<QString, QImage> m_cache;
    QString m_cacheEpoch;
    QMutex m_mutex;
};
