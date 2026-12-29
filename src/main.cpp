/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "capslockwatcher.h"
#include "appearance.h"
#include "appsettings.h"
#include "controller.h"
#include "modules.h"
#include "theme.h"
#include "buttonsmodel.h"
#include "systemcontrols.h"
#include "trayicon.h"
#include "historymodel.h"
#include "notificationmodel.h"
#include "notifyconfig.h"
#include "notificationserver.h"
#include "lockwatcher.h"
#include "portalrelay.h"
#include "portalserver.h"
#include "snoozestore.h"
#include "soundplayer.h"
#include "busywatcher.h"
#include "notifyimageprovider.h"
#include "fnlockwatcher.h"
#include "iconprovider.h"
#include "surfacewindow.h"

#include <QAction>
#include <QIcon>
#include <QImageReader>
#include <QKeySequence>
#include "osdmodel.h"
#include "jobbridge.h"
#include "jobviewmonitor.h"
#include "osdmonitor.h"

#include <QApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QTimer>
#include <QThread>
#include <QProcess>

#ifdef Q_OS_LINUX
#include <errno.h>
#include <poll.h>
#include <sys/inotify.h>
#include <unistd.h>
#endif
#include <QStandardPaths>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QQmlApplicationEngine>
#include <QQmlContext>

#include <KConfigGroup>
#include <KConfigWatcher>
#include <KGlobalAccel>
#ifdef GLASSOSD_LIVE_LANGUAGE_SWITCH
#include <KLocalizedQmlContext>
#else
#include <KLocalizedContext>
#endif
#include <KLocalizedString>
#include <KSharedConfig>

int main(int argc, char *argv[])
{
    /* --help and --version answer before anything else, and in particular
       before the display guard below. Someone who has just installed the
       package and typed `glassosd --help` to find out what they got is not in
       a Wayland session — they are in a terminal, possibly over ssh — and
       being told "no WAYLAND_DISPLAY, not starting" answers a question they
       did not ask. Everything the daemon can be told at runtime goes through
       glassosdctl, so this is deliberately short and points there. */
    for (int i = 1; i < argc; ++i) {
        const QLatin1String arg(argv[i]);
        if (arg == QLatin1String("--help") || arg == QLatin1String("-h")) {
            printf("glassosd %s — notification daemon, OSD and notification centre\n"
                   "\n"
                   "Usage: glassosd\n"
                   "\n"
                   "Takes no options. It is a session daemon: start it with\n"
                   "    systemctl --user enable --now glassosd.service\n"
                   "or let D-Bus activate it when the first notification arrives.\n"
                   "\n"
                   "Everything configurable is reachable through glassosdctl:\n"
                   "    glassosdctl status        what the daemon is doing now\n"
                   "    glassosdctl --help        the full command list\n"
                   "    glassosd-setup            first-run checks and fixes\n"
                   "\n"
                   "Config:  ~/.config/glassosdrc\n"
                   "Themes:  ~/.config/glassosd/themes, /usr/share/glassosd/themes\n"
                   "Docs:    https://github.com/ziogn/glassosd\n",
                   GLASSOSD_VERSION);
            return 0;
        }
        if (arg == QLatin1String("--version") || arg == QLatin1String("-v")) {
            printf("glassosd %s\n", GLASSOSD_VERSION);
            return 0;
        }
        fprintf(stderr, "glassosd: unrecognised option '%s' — try --help\n", argv[i]);
        return 2;
    }

    /* Exit quietly when there is no display to draw on.

       systemd restarts this daemon while a session is tearing down, at which
       point WAYLAND_DISPLAY is gone. Qt then tries the xcb plugin, fails to
       find one, and calls qFatal — which aborts and dumps core. The user gets
       an "Oops, glassosd crashed" report from abrt on every single logout,
       which is a terrible thing for a notification daemon to do. There is no
       fault here, so do not report one.

       Checked before QApplication is constructed, because the abort happens
       inside its constructor. */
    /* WAYLAND_DISPLAY is put into the systemd user environment by the session
       as it starts, and a unit ordered After=graphical-session.target can
       still be launched before that import has landed. When it is, the guard
       below fires, the daemon exits 0, RestartPreventExitStatus=0 means
       systemd never tries again, and the session runs without a notification
       daemon until the next login — which is how another daemon's D-Bus
       activation file gets to claim org.freedesktop.Notifications instead.
       Observed on a cold boot: started at 10:52:51, gone by :52, dunst up
       at :59.

       The compositor's socket is the fact on the ground, so use that rather
       than trusting the variable to have arrived. */
    /* Wait for the socket rather than checking once.
       Looking exactly once loses a race we do not control: on a cold boot the
       unit can be started before the compositor has created its socket at all,
       and then there is nothing to discover. Observed here on a fresh boot —
       started 10:36:31, "no WAYLAND_DISPLAY", gone by :32, and because exit 0
       is deliberately not restartable the session ran without its notification
       daemon until the next login.
       Ten seconds is generous for a socket that normally exists before the
       unit is even queued, and costs nothing when it does: the first pass
       finds it and falls straight through. */
    if (qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY")) {
        const QString runtimeDir = qEnvironmentVariable("XDG_RUNTIME_DIR");
        /* Only worth waiting if there is somewhere for a socket to appear. Run
           over SSH with no runtime dir and this should say so immediately
           rather than hanging for ten seconds first. */
        if (!runtimeDir.isEmpty() && QDir(runtimeDir).exists()) {
            QElapsedTimer waited;
            waited.start();
            bool announced = false;
            /* Wake on the directory event that creates the socket instead of
               sleeping a fixed 250ms between checks. The poll timeout is an
               exponential backoff fallback for filesystems or kernels where
               inotify is unavailable or misses the event. */
            int inotifyFd = -1;
#ifdef Q_OS_LINUX
            inotifyFd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
            if (inotifyFd >= 0) {
                const QByteArray dirPath = QFile::encodeName(runtimeDir);
                if (inotify_add_watch(inotifyFd, dirPath.constData(),
                                      IN_CREATE | IN_MOVED_TO | IN_ATTRIB) < 0) {
                    ::close(inotifyFd);
                    inotifyFd = -1;
                }
            }
#endif
            auto closeInotify = [&inotifyFd]() {
#ifdef Q_OS_LINUX
                if (inotifyFd >= 0) {
                    ::close(inotifyFd);
                    inotifyFd = -1;
                }
#endif
            };
            int pollDelayMs = 50;
            while (true) {
                const QStringList sockets =
                    QDir(runtimeDir).entryList({QStringLiteral("wayland-*")},
                                               QDir::System | QDir::NoDotAndDotDot);
                QString found;
                for (const QString &name : sockets) {
                    /* The compositor keeps a wayland-N.lock beside the socket. */
                    if (name.endsWith(QLatin1String(".lock"))) {
                        continue;
                    }
                    found = name;
                    break;
                }
                if (!found.isEmpty()) {
                    qputenv("WAYLAND_DISPLAY", found.toLocal8Bit());
                    qWarning("glassosd: WAYLAND_DISPLAY was not set; using %s found in "
                             "XDG_RUNTIME_DIR", qUtf8Printable(found));
                    closeInotify();
                    break;
                }
                const qint64 remaining = 10000 - waited.elapsed();
                if (remaining <= 0) {
                    closeInotify();
                    break;
                }
                if (!announced) {
                    qWarning("glassosd: no Wayland socket yet; waiting up to 10s "
                             "for the compositor");
                    announced = true;
                }
                const int waitMs = static_cast<int>(
                    qMin<qint64>(pollDelayMs, remaining));
                bool wokeOnEvent = false;
#ifdef Q_OS_LINUX
                if (inotifyFd >= 0) {
                    struct pollfd pfd;
                    pfd.fd = inotifyFd;
                    pfd.events = POLLIN;
                    pfd.revents = 0;
                    const int rc = ::poll(&pfd, 1, waitMs);
                    if (rc > 0) {
                        char buf[4096]
                            __attribute__((aligned(__alignof__(struct inotify_event))));
                        while (::read(inotifyFd, buf, sizeof(buf)) > 0) {
                        }
                        wokeOnEvent = true;
                    } else if (rc < 0 && errno != EINTR) {
                        /* inotify stopped working; fall back to polling. */
                        closeInotify();
                    }
                } else
#endif
                {
                    QThread::msleep(static_cast<unsigned long>(waitMs));
                }
                if (wokeOnEvent) {
                    pollDelayMs = 50;
                } else {
                    pollDelayMs = qMin(pollDelayMs * 2, 500);
                }
            }
        }
    }

    if (qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY") && qEnvironmentVariableIsEmpty("DISPLAY")) {
        fprintf(stderr, "glassosd: no WAYLAND_DISPLAY or DISPLAY — not starting\n");
        return 0;
    }
    /* glassosd is Wayland-only: it needs wlr-layer-shell, which has no X11
       equivalent. Pinning the platform stops Qt falling back to xcb and
       aborting with a confusing "xcb-cursor0 is needed" message. */
    qputenv("QT_QPA_PLATFORM", "wayland");

    /* No LayerShellQt::Shell::useLayerShell() call: deprecated since 6.6 and
       unnecessary since Qt 6.5, which wires the platform integration up on
       demand when a Window is given layer-shell properties. */
    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("glassosd"));

    app.setOrganizationName(QStringLiteral("glassosd"));
    app.setQuitOnLastWindowClosed(false); // we are a daemon, not a window

    KLocalizedString::setApplicationDomain(QByteArrayLiteral("glassosd"));

    auto cfg = KSharedConfig::openConfig(QStringLiteral("glassosdrc"));
    KConfigGroup notifyCfg(cfg, QStringLiteral("Notifications"));

    /* Apply the language choice before any model or QML object is built, so
       startup notifications and the first rendered frame already use it.
       "system" follows the desktop locale. */
    QString activeLanguage;
    const auto applyLanguage = [&activeLanguage](const QString &requested) {
        const QString wanted =
            (requested == QLatin1String("en") || requested == QLatin1String("zh_CN"))
            ? requested
            : QStringLiteral("system");
        if (wanted == activeLanguage) {
            return false;
        }
        activeLanguage = wanted;
        if (wanted == QLatin1String("en")) {
            KLocalizedString::setLanguages({QStringLiteral("en")});
        } else if (wanted == QLatin1String("zh_CN")) {
            KLocalizedString::setLanguages({QStringLiteral("zh_CN")});
        } else {
            KLocalizedString::clearLanguages();
        }
        return true;
    };
    applyLanguage(notifyCfg.readEntry("Language", QStringLiteral("system")));

    QQmlApplicationEngine engine;
    /* Expose i18n()/i18nc()/i18np() to QML through the KI18n QML context,
       using the same "glassosd" catalog as the C++ side. KF6 6.8+ gets the
       replacement context, which refreshes i18n() bindings when the language
       changes; older KF6 keeps KLocalizedContext and applies it on restart. */
#ifdef GLASSOSD_LIVE_LANGUAGE_SWITCH
    auto *localizedContext = KLocalization::setupLocalizedContext(&engine);
    localizedContext->setTranslationDomain(QStringLiteral("glassosd"));
#else
    auto *localizedContext = new KLocalizedContext(&engine);
    localizedContext->setTranslationDomain(QStringLiteral("glassosd"));
    engine.rootContext()->setContextObject(localizedContext);
#endif
#ifdef GLASSOSD_LIVE_LANGUAGE_SWITCH
    auto *notifyConfig = engine.singletonInstance<NotifyConfig *>(
        QStringLiteral("org.glassosd.ui"), QStringLiteral("NotifyConfig"));
    if (notifyConfig) {
        QObject::connect(notifyConfig, &NotifyConfig::valuesChanged, &engine, [&]() {
            if (applyLanguage(notifyConfig->values().value(QStringLiteral("Language")).toString())) {
                engine.retranslate();
            }
        });
    }
#endif
    /* Phase 2 finding: Fedora's Papirus-Dark inherits breeze-dark, not
       Papirus, so the dunstrc chain never actually reached Papirus. Naming
       plain Papirus as the fallback is what restores third-party app-icon
       coverage for notifications. */
    QIcon::setFallbackThemeName(QStringLiteral("Papirus"));

    /* Say which icon theme we ended up with, and whether it can actually
       supply the sizes we draw at.

       Deliberately a report and not a correction. QIcon::themeName() comes
       from the platform theme plugin, and on Plasma that plugin also installs
       KDE's icon engine, which renders Breeze's SVGs at whatever size is
       asked for. Qt's own loader cannot: Breeze has no scalable directory, so
       the built-in loader picks the largest shipped size — 24px for
       audio-volume-high, measured — and stretches it. Calling setThemeName()
       here would *replace* KDE's engine with that loader and cause the
       problem rather than avoid it, which is why this only looks.

       A pixelated OSD icon was reported from a distribution package that did
       not depend on plasma-integration, and this line is what will tell the
       next reporter apart from a guess. */
    /* Every glyph this program ships is an SVG, and so is every icon in
       Breeze. Without Qt's SVG image plugin not one of them renders and the
       surfaces come up with blank spaces where the icons should be — with
       nothing logged, because a failed QML Image is not an error anyone sees.
       It is a runtime plugin, so no linker or packaging tool can notice it is
       missing; only this can. */
    if (!QImageReader::supportedImageFormats().contains(QByteArrayLiteral("svg"))) {
        qWarning("glassosd: Qt's SVG image plugin is missing — every icon will be blank. "
                 "Install qt6-qtsvg (Fedora) / qt6-svg (Arch) / libqt6svg6 (Debian).");
    }

    {
        const QIcon probe = QIcon::fromTheme(QStringLiteral("audio-volume-high"));
        const QSize got = probe.actualSize(QSize(96, 96));
        qInfo("glassosd: icon theme '%s' (fallback '%s'); audio-volume-high at 96px -> %dx%d%s",
              qPrintable(QIcon::themeName()), qPrintable(QIcon::fallbackThemeName()),
              got.width(), got.height(),
              probe.isNull()              ? "  [MISSING: no icon theme resolved]"
              : got.width() < 96          ? "  [will be upscaled: no KDE icon engine?]"
                                          : "");
    }


    engine.addImageProvider(QStringLiteral("icon"), new IconProvider);

    auto *model = engine.singletonInstance<OsdModel *>(QStringLiteral("org.glassosd.ui"),
                                                       QStringLiteral("OsdModel"));

    auto *modules = engine.singletonInstance<Modules *>(QStringLiteral("org.glassosd.ui"),
                                                       QStringLiteral("Modules"));

    /* Constructed only when the module is on. A disabled module owns no bus
       name, no Wayland surface and no watcher — "off" has to mean absent, or
       the two halves still interfere with whatever the user runs instead. */
    OsdMonitor *monitor = modules->osd() ? new OsdMonitor(&app) : nullptr;
    if (monitor && monitor->start()) {
        QObject::connect(monitor, &OsdMonitor::osdCall, model, &OsdModel::onOsdCall);
    } else if (monitor) {
        /* Expected off Plasma: there is no org.kde.osdService to monitor. The
           OSD still works — the compositor's own volume/brightness keybinds
           call glassosdctl, which drives the same OsdModel over D-Bus. */
        qInfo("glassosd: no org.kde.osdService to monitor (normal outside Plasma) — "
              "route your volume/brightness keys through `glassosdctl osd`");
        delete monitor;
        monitor = nullptr;
    }

    if (modules->lockKeys()) {
        auto *caps = new CapsLockWatcher(&app);
        QObject::connect(caps, &CapsLockWatcher::lockChanged, model, &OsdModel::onLockChanged);
    }

    auto *notifications = engine.singletonInstance<NotificationModel *>(
        QStringLiteral("org.glassosd.ui"), QStringLiteral("NotificationModel"));

    /* Applied on start and again whenever glassosdrc changes on disk, so
       `kwriteconfig6` (or glassosdctl) takes effect immediately instead of
       needing a restart. */
    /* The caller is responsible for making sure cfg has been reparsed
       (startup: freshly opened; KConfigWatcher: reparsed before branching;
       reloadRequested: reloadAllFromConfig). Reparsing here would read the
       file twice for every change. */
    auto applySettings = [=]() mutable {
        KConfigGroup g(cfg, QStringLiteral("Notifications"));
        notifications->setLimit(g.readEntry("Limit", 4));
        notifications->setIndicateHidden(g.readEntry("IndicateHidden", true));
        notifications->setIdleThresholdMs(g.readEntry("IdleThresholdMs", 120000));
        notifications->setCoalesce(g.readEntry("CoalesceThreshold", 3),
                                   g.readEntry("CoalesceWindowMs", 20000));
        notifications->setDoNotDisturb(g.readEntry("DoNotDisturb", false));
        notifications->setTimeouts(g.readEntry("TimeoutLow", 4000),
                                   g.readEntry("Timeout", 6000),
                                   g.readEntry("TimeoutCritical", 0));
        notifications->setHoverPause(g.readEntry("HoverPause", true));
    };
    applySettings();

    auto *history = engine.singletonInstance<HistoryModel *>(
        QStringLiteral("org.glassosd.ui"), QStringLiteral("HistoryModel"));

    engine.addImageProvider(QStringLiteral("notifyimage"),
                            new NotifyImageProvider(notifications, history));

    history->setAutoCollapseOver(notifyCfg.readEntry("AutoCollapseOver", 3));
    history->setNewestFirst(notifyCfg.readEntry("NewestFirst", true));
    history->setCapacity(notifyCfg.readEntry("HistoryLength", 200));

    /* Flush on shutdown so the last few notifications are not lost to the
       debounce window. */
    /* Popups come off screen while the centre is open.
       Otherwise the same notification is on screen twice at once, in two
       different styles — a transient preview of the thing, floating over the
       list that shows it properly. macOS and Windows both take the preview
       away for the same reason. History already has them: it records on
       arrival, not on close, so nothing is lost and no count is double-counted.
       They are not brought back when the centre closes. A popup is a
       notification asking to be noticed, and it has been. */
    QObject::connect(history, &HistoryModel::panelOpenChanged, notifications,
                     [history, notifications]() {
                         if (history->panelOpen()) {
                             notifications->hideForCentre();
                         }
                     });

    QObject::connect(&app, &QCoreApplication::aboutToQuit, history, [history] { history->save(); });

    auto *server = new NotificationServer(notifications, history, &app);

    /* Snooze. The store owns the wake times and the file they live in; the
       model knows nothing about either, and a woken notification comes back
       through insert() exactly like a new one so it meets the rules,
       coalescing and the queue on the way in rather than bypassing them. */
    /* Sounds. Notifications on by default, OSD off: a desktop that says
       nothing when a message arrives is missing something, whereas a click on
       every volume step is a taste rather than an improvement. */
    auto *sounds = new SoundPlayer(&app);
    auto applySoundSettings = [sounds, cfg]() {
        KConfigGroup g(cfg, QStringLiteral("Sounds"));
        sounds->setNotificationsEnabled(g.readEntry("Enabled", true));
        sounds->setOsdEnabled(g.readEntry("Osd", false));
        sounds->setOsdSound(g.readEntry("OsdSound", QString()).trimmed());
    };
    applySoundSettings();
    /* Sound settings are cached in SoundPlayer and refreshed only when
       [Sounds] (or an unknown/empty group) changes, so the play path no longer
       re-reads KConfig on every notification and OSD. */
    QObject::connect(notifications, &NotificationModel::soundWanted,
                     sounds, [sounds](const QString &name) {
                         sounds->playNotification(name);
                     });

    QObject::connect(model, &OsdModel::soundWanted,
                     sounds, [sounds](const QString &name) {
                         sounds->playOsd(name);
                     });

    /* Quiet while something holds the screen awake. Not fullscreen — that is
       not visible to a Wayland client — but the signal applications actually
       send when the user is watching something; see busywatcher.h. */
    auto *busy = new BusyWatcher(&app);
    busy->setEnabled(KConfigGroup(cfg, QStringLiteral("Notifications"))
                         .readEntry("QuietWhileBusy", false));
    QObject::connect(busy, &BusyWatcher::changed, notifications,
                     [notifications](bool quiet) { notifications->setBusyQuiet(quiet); });

    /* Lock screen privacy. A sender can ask, per notification, not to be
       shown or not to be readable while the session is locked; this is the
       blanket answer for the overwhelming majority that ask nothing. */
    const auto lockPolicy = [](const QString &raw) {
        const QString v = raw.trimmed().toLower();
        if (v == QLatin1String("hide")) {
            return Notification::LockPrivacy::Hide;
        }
        if (v == QLatin1String("hide-content") || v == QLatin1String("hidecontent")) {
            return Notification::LockPrivacy::HideContent;
        }
        return Notification::LockPrivacy::Show;
    };
    notifications->setLockPrivacyDefault(
        lockPolicy(KConfigGroup(cfg, QStringLiteral("Notifications"))
                       .readEntry("LockscreenPrivacy", QString())));

    auto *lock = new LockWatcher(&app);
    notifications->setScreenLocked(lock->locked());
    QObject::connect(lock, &LockWatcher::lockedChanged, notifications,
                     [notifications](bool locked) { notifications->setScreenLocked(locked); });
    if (!lock->available()) {
        /* Worth saying once. Otherwise a hint that is being ignored for want
           of a lock service looks exactly like one no application ever sent. */
        qInfo("glassosd: no org.freedesktop.ScreenSaver on the bus — lock screen "
              "privacy hints cannot be honoured in this session");
    }

    auto *snoozes = new SnoozeStore(&app);
    QObject::connect(notifications, &NotificationModel::snoozeRequested,
                     snoozes, [snoozes, cfg](const Notification &n) {
                         const int minutes =
                             KConfigGroup(cfg, QStringLiteral("Notifications"))
                                 .readEntry("SnoozeMinutes", 10);
                         snoozes->snooze(n, minutes);
                     });
    QObject::connect(server, &NotificationServer::snoozeOnArrival,
                     snoozes, [snoozes](const Notification &n, int minutes) {
                         /* The stored copy must not defer itself again when it
                            comes back, or it would never arrive. */
                         Notification once = n;
                         once.snoozeMinutes = -1;
                         snoozes->snooze(once, minutes);
                     });
    QObject::connect(snoozes, &SnoozeStore::woke,
                     notifications, [notifications](const Notification &n) {
                         notifications->insert(n);
                     });
    server->reserveIds(history->maxLoadedId());
    /* On by default now that we ship a D-Bus activation file. An app that
       posts a notification starts us on demand, and a daemon that starts and
       then declines to claim the name would swallow the message that woke it.
       Set [Notifications] Enabled=false to run the OSD only and leave your
       existing notification daemon alone. */
    server->loadRules(cfg);

    /* Settings changes reload the rules in-process; no need to wait for the
       file watcher, which only fires for writes that emit the KConfig notify
       signal. */
    auto *appearance = engine.singletonInstance<Appearance *>(
        QStringLiteral("org.glassosd.ui"), QStringLiteral("Appearance"));

    auto *theme = engine.singletonInstance<Theme *>(QStringLiteral("org.glassosd.ui"),
                                                   QStringLiteral("Theme"));
    auto *surface = engine.singletonInstance<Surface *>(QStringLiteral("org.glassosd.ui"),
                                                         QStringLiteral("Surface"));

    auto *appSettings = engine.singletonInstance<AppSettings *>(
        QStringLiteral("org.glassosd.ui"), QStringLiteral("AppSettings"));
    /* KConfigWatcher fires asynchronously for the same write that AppSettings
       just synced, which would load the rules a second time. Remember our own
       write so the watcher can skip that one notification; the flag is cleared
       either when the watcher consumes it or shortly afterwards, so a later
       external edit is never swallowed. */
    bool suppressOwnRuleWatch = false;
    QObject::connect(appSettings, &AppSettings::rulesChanged, &app,
                     [=, &suppressOwnRuleWatch, &app]() mutable {
        suppressOwnRuleWatch = true;
        QTimer::singleShot(500, &app, [&suppressOwnRuleWatch] {
            suppressOwnRuleWatch = false;
        });
        server->loadRules(cfg);
        /* always_collapsed is a display property of a group rather than of an
           incoming notification, so the rules engine never sees it and the
           history model has to be told separately. */
        history->reloadRules();
    });
    history->reloadRules();

    /* Resources toggled by Notifications/Enabled, JobProgress, AppProgress
       and Portal. Kept alongside the reload steps so a config change creates
       or tears them down instead of needing a restart. */
    bool serving = false;
    JobViewMonitor *jobs = nullptr;
    JobBridge *bridge = nullptr;
    PortalBackend *portal = nullptr;
    int portalKind = 0; // 1 = relay, 2 = direct
    auto syncJobs = [&]() {
        const KConfigGroup g(cfg, QStringLiteral("Notifications"));
        const bool wanted = serving && g.readEntry("JobProgress", true);
        if (!wanted) {
            delete bridge;
            bridge = nullptr;
            delete jobs;
            jobs = nullptr;
            return;
        }
        if (!jobs) {
            auto *monitor = new JobViewMonitor(&app);
            monitor->setAppProgress(g.readEntry("AppProgress", true));
            if (monitor->start()) {
                jobs = monitor;
                bridge = new JobBridge(server, &app);
                QObject::connect(jobs, &JobViewMonitor::jobStarted, bridge, &JobBridge::jobStarted);
                QObject::connect(jobs, &JobViewMonitor::jobUpdated, bridge, &JobBridge::jobUpdated);
                QObject::connect(jobs, &JobViewMonitor::jobEnded, bridge, &JobBridge::jobEnded);
            } else {
                delete monitor;
            }
        }
        if (jobs) {
            jobs->setAppProgress(g.readEntry("AppProgress", true));
        }
    };
    auto syncPortal = [&]() {
        const int wanted = serving
                && KConfigGroup(cfg, QStringLiteral("Notifications")).readEntry("Portal", true)
            ? 2
            : 1;
        if (portal && portalKind == wanted) {
            return;
        }
        delete portal;
        portal = nullptr;
        if (wanted == 2) {
            auto *direct = new PortalServer(server, notifications, &app);
            direct->reserveIds(history->maxLoadedPortalId());
            portal = direct;
        } else {
            portal = new PortalRelay(&app);
        }
        portalKind = wanted;
        portal->start();
    };

    /* Shared full-reload steps. KConfigWatcher routes by group and calls only
       the affected steps; Controller::reloadRequested calls all of them. Both
       reparse exactly once before reading anything. */
    auto reloadNotificationSettings = [=, &engine, &serving]() mutable {
        applySettings();
#ifdef GLASSOSD_LIVE_LANGUAGE_SWITCH
        if (applyLanguage(KConfigGroup(cfg, QStringLiteral("Notifications"))
                              .readEntry("Language", QStringLiteral("system")))) {
            engine.retranslate();
        }
#endif
        const KConfigGroup g(cfg, QStringLiteral("Notifications"));
        history->setNewestFirst(g.readEntry("NewestFirst", true));
        history->setCapacity(g.readEntry("HistoryLength", 200));
        history->setAutoCollapseOver(g.readEntry("AutoCollapseOver", 3));
        busy->setEnabled(g.readEntry("QuietWhileBusy", false));
        notifications->setLockPrivacyDefault(
            lockPolicy(g.readEntry("LockscreenPrivacy", QString())));
        const bool wantEnabled = modules->notifications() && g.readEntry("Enabled", true);
        if (wantEnabled && !serving) {
            serving = server->start();
        } else if (!wantEnabled && serving) {
            server->stop();
            serving = false;
        }
        syncJobs();
        syncPortal();
    };
    auto reloadAppearanceSettings = [=]() {
        appearance->reload();
        theme->reload();
        if (surface) {
            surface->reloadBlur();
        }
    };
    auto reloadSoundSettings = [=]() {
        applySoundSettings();
    };
    auto reloadRuleSettings = [=]() {
        server->loadRules(cfg);
        history->reloadRules();
    };
    auto reloadAllFromConfig = [=]() mutable {
        cfg->reparseConfiguration();
        reloadNotificationSettings();
        reloadAppearanceSettings();
        reloadSoundSettings();
        reloadRuleSettings();
    };

    /* Hold the Ptr. KConfigWatcher::create() returns a shared pointer; taking
       .get() off the temporary let it be destroyed at the end of the statement
       and connecting to the dangling pointer segfaulted on startup. */
    KConfigWatcher::Ptr watcher = KConfigWatcher::create(cfg);
    QObject::connect(watcher.get(), &KConfigWatcher::configChanged, &app,
                     [=, &engine](const KConfigGroup &group, const QByteArrayList &) mutable {
                         /* Route by group name before refreshing anything, so a
                            write to an unrelated group does not re-read every
                            settings section or reload the theme. Empty or
                            unrecognised group names still take the full path,
                            so a caller we have not thought of gets the old
                            behaviour rather than a stale value. */
                         const QString changed = group.name();
                         const bool knownGroup =
                             changed == QLatin1String("Notifications")
                             || changed == QLatin1String("Appearance")
                             || changed == QLatin1String("Sounds")
                             || changed.startsWith(QLatin1String("Rule "))
                             || changed.startsWith(QLatin1String("Focus "));
                         const bool fullRefresh = changed.isEmpty() || !knownGroup;
                         const bool notificationsChanged =
                             fullRefresh || changed == QLatin1String("Notifications");
                         const bool appearanceChanged =
                             fullRefresh || changed == QLatin1String("Appearance");
                         const bool soundsChanged =
                             fullRefresh || changed == QLatin1String("Sounds");
                         const bool rulesChanged =
                             fullRefresh || changed == QLatin1String("Notifications")
                             || changed.startsWith(QLatin1String("Rule "))
                             || changed.startsWith(QLatin1String("Focus "));

                         /* Reparse once here, before any branch reads the
                            config; applySettings() and the other reload steps
                            deliberately do not reparse on their own. */
                         cfg->reparseConfiguration();
                         if (notificationsChanged) {
                             reloadNotificationSettings();
                         }
                         /* ThemeFile lives in the same config, and Theme's own
                            file watcher only knows about the file it already
                            loaded — switching themes has to come through here. */
                         if (appearanceChanged) {
                             reloadAppearanceSettings();
                         }
                         if (soundsChanged) {
                             reloadSoundSettings();
                         }
                         /* Rules live in their own groups, and the active mode
                            is Notifications/Focus. */
                         if (rulesChanged) {
                             if (suppressOwnRuleWatch) {
                                 suppressOwnRuleWatch = false;
                             } else {
                                 reloadRuleSettings();
                             }
                         }
                     });
    const bool notificationsWanted = modules->notifications() && notifyCfg.readEntry("Enabled", true);
    serving = notificationsWanted && server->start();
    if (!notificationsWanted) {
        qInfo("glassosd: not serving notifications — OSD only "
              "([Modules] Notifications or [Notifications] Enabled is false)");
    }

    /* The portal is always answered, one way or the other.

       portals.conf names a backend and xdg-desktop-portal D-Bus-activates it
       regardless of anything glassosd decides, so a glassosd that declined the
       name would leave the portal waiting: 25 seconds of stalled startup per
       attempt, and an outright failure when two attempts fall inside systemd's
       45-second limit. A packager hit exactly that after switching back to
       Plasma's notifications.

       Serving portal notifications directly needs the freedesktop name too —
       claiming the portal while another daemon shows everything else would
       split the session's notifications between two daemons. When glassosd
       does not have it, or has been told not to handle the portal itself,
       the relay hands each one to whoever does, so they still end up in one
       place. */
    /* File-operation progress (Dolphin, Ark, anything on KIO) is reported to
       plasmashell's job view, not to the notification interface, so a daemon
       that has replaced Plasma's notifications would otherwise never see it.
       Listening costs nothing when Plasma is serving notifications itself, so
       this runs only when glassosd is the one showing them. */
    syncJobs();
    syncPortal();

    /* Another daemon is serving notifications, yet the portal is still routed
       here: almost always configuration left behind by someone who stopped
       using glassosd, and the reason it keeps being started — the portal
       activates whatever portals.conf names. Said where the user will see it,
       through the daemon they did choose, because nobody reads the journal to
       find out why a program they disabled is running. */
    if (notificationsWanted && !serving && PortalWire::routedHere()) {
        qWarning("glassosd: ~/.config/xdg-desktop-portal still routes notifications to glassosd, "
                 "but another daemon is serving them. Relaying. Run glassosd-setup --undo if "
                 "you have stopped using glassosd.");
        QDBusMessage notice = QDBusMessage::createMethodCall(
            QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("/org/freedesktop/Notifications"),
            QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("Notify"));
        notice.setArguments({QStringLiteral("glassosd"), 0u, QStringLiteral("dialog-information"),
                             i18n("glassosd was started by the notification portal"),
                             i18n("Flatpak notifications are still routed to glassosd, which is "
                                  "passing them on to your notification daemon. If you have "
                                  "stopped using glassosd, run glassosd-setup --undo."),
                             QStringList(), QVariantMap(), -1});
        QDBusConnection::sessionBus().call(notice, QDBus::NoBlock);
    }

    /* Do Not Disturb persists: a setting you toggle with a shortcut and then
       forget about is worse than useless if it silently resets at login.
       No feedback loop here — setDoNotDisturb() early-returns when the value
       is unchanged, so a write-then-reload settles immediately. */
    QObject::connect(notifications, &NotificationModel::doNotDisturbChanged, &app, [=]() mutable {
        notifyCfg.writeEntry("DoNotDisturb", notifications->doNotDisturb());
        notifyCfg.sync();
        /* Reuse our own OSD for the confirmation rather than adding a tray
           icon — same surface, same styling, one less moving part. */
        model->showText(QStringLiteral("dnd"),
                        notifications->doNotDisturb()
                            ? i18nc("keep short", "Do Not Disturb On")
                            : i18nc("keep short", "Do Not Disturb Off"),
                        !notifications->doNotDisturb(),
                        notifications->doNotDisturb());
    });

    /* Always available, on every compositor: `glassosdctl` and any keybind a
       wlroots user writes in their own config come in through here. */
    auto *control = new Controller(model, notifications, history, &app);
    if (!control->start()) {
        qCritical("glassosd: failed to claim the control service; exiting");
        return 1;
    }
    QObject::connect(control, &Controller::reloadRequested, &app, [=]() mutable {
        reloadAllFromConfig();
    });

    /* KGlobalAccel is Plasma-only. Registering against a bus name that is not
       there logs a timeout and leaves a dead QAction behind, so check first —
       on Hyprland/sway the compositor owns the keybinding and calls
       glassosdctl instead. */
    const bool haveKGlobalAccel = QDBusConnection::sessionBus().interface()
        && QDBusConnection::sessionBus().interface()->isServiceRegistered(
               QStringLiteral("org.kde.kglobalaccel"));

    if (haveKGlobalAccel) {
        auto *dndAction = new QAction(i18n("Toggle Do Not Disturb"), &app);
        dndAction->setObjectName(QStringLiteral("toggle_dnd"));
        dndAction->setProperty("componentName", QStringLiteral("glassosd"));
        QObject::connect(dndAction, &QAction::triggered, notifications, [notifications] {
            notifications->setDoNotDisturb(!notifications->doNotDisturb());
        });
        KGlobalAccel::setGlobalShortcut(dndAction, QKeySequence(QStringLiteral("Meta+Shift+N")));

        auto *historyAction = new QAction(i18n("Toggle notification history"), &app);
        historyAction->setObjectName(QStringLiteral("toggle_history"));
        historyAction->setProperty("componentName", QStringLiteral("glassosd"));
        QObject::connect(historyAction, &QAction::triggered, history, [history] {
            history->togglePanel();
        });
        KGlobalAccel::setGlobalShortcut(historyAction, QKeySequence(QStringLiteral("Meta+N")));
    } else {
        qInfo("glassosd: no kglobalaccel on the bus — bind your compositor's keys to "
              "`glassosdctl history` and `glassosdctl dnd toggle` instead");
    }

    if (modules->notificationCentre()) {
        new TrayIcon(notifications, history, &app);

        /* Clicking an entry in the centre. If the notification is still on
           screen its sender is still listening, so the real default action
           works. Once it has expired nobody is listening and invoking the
           action is silently nothing — so fall back to launching the
           application it came from, which is what the click meant anyway.
           gio launch runs the .desktop properly (respecting Terminal=,
           DBusActivatable= and the rest) rather than exec'ing a guess. */
        QObject::connect(history, &HistoryModel::entryActivated, &app,
                         [notifications](uint id, const QString &desktopEntry) {
            if (notifications->isLive(id)) {
                notifications->invokeAction(id, QStringLiteral("default"));
                return;
            }
            if (desktopEntry.isEmpty()) {
                return;
            }
            QString id2 = desktopEntry;
            if (!id2.endsWith(QLatin1String(".desktop"))) {
                id2 += QStringLiteral(".desktop");
            }
            const QString path =
                QStandardPaths::locate(QStandardPaths::ApplicationsLocation, id2);
            if (path.isEmpty()) {
                qInfo("glassosd: no .desktop for '%s'; nothing to open",
                      qUtf8Printable(desktopEntry));
                return;
            }
            QProcess::startDetached(QStringLiteral("gio"),
                                    {QStringLiteral("launch"), path});
        });

        /* The grid needs live DND state to render its toggle, and something
           to hand clear-all to. */
        auto *buttons = engine.singletonInstance<ButtonsModel *>(
            QStringLiteral("org.glassosd.ui"), QStringLiteral("ButtonsModel"));
        buttons->setTargets(notifications, history);
        QObject::connect(appSettings, &AppSettings::rulesChanged, buttons, [buttons] {
            buttons->load();
        });
    }

    if (modules->lockKeys()) {
        auto *fn = new FnLockWatcher(&app);
        QObject::connect(fn, &FnLockWatcher::lockChanged, model, &OsdModel::onFnLockChanged);
    }

    engine.loadFromModule(QStringLiteral("org.glassosd.ui"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}
