/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "soundplayer.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QProcess>
#include <QStandardPaths>

#include <csignal>
#include <sys/types.h>

namespace
{
struct ProcIdentity {
    QByteArray comm;
    quint64 startTime = 0;
    bool valid = false;
};

/* comm and the start time from /proc/<pid>/stat. The start time survives
   pid reuse, so comparing it before signalling keeps a recycled pid from
   being sent SIGTERM. */
ProcIdentity procIdentity(qint64 pid)
{
    ProcIdentity out;
    QFile stat(QStringLiteral("/proc/%1/stat").arg(pid));
    if (!stat.open(QIODevice::ReadOnly)) {
        return out;
    }
    const QByteArray contents = stat.readAll();
    const int open = contents.indexOf('(');
    const int close = contents.lastIndexOf(')');
    if (open < 0 || close <= open) {
        return out;
    }
    out.comm = contents.mid(open + 1, close - open - 1);
    /* After the comm field, field 3 is state; starttime is field 22, so
       index 19 in this split. */
    const QList<QByteArray> fields = contents.mid(close + 1).simplified().split(' ');
    if (fields.size() <= 19) {
        return out;
    }
    bool ok = false;
    const quint64 start = fields.at(19).toULongLong(&ok);
    if (!ok) {
        return out;
    }
    out.startTime = start;
    out.valid = true;
    return out;
}
} // namespace

void BurstGate::event(qint64 nowMs)
{
    m_active = true;
    m_last = nowMs;
}

bool BurstGate::finish(qint64 nowMs)
{
    /* Too early, or no run: leave any run active. The caller asks
       remainingMs() how long to wait before asking again. */
    if (!m_active || nowMs - m_last < m_quietMs) {
        return false;
    }
    m_active = false;
    return true;
}

qint64 BurstGate::remainingMs(qint64 nowMs) const
{
    if (!m_active) {
        return 0;
    }
    return qMax<qint64>(0, m_quietMs - (nowMs - m_last));
}

SoundPlayer::SoundPlayer(QObject *parent)
    : QObject(parent)
{
    m_clock.start();
    m_volumeTrailing.setSingleShot(true);
    connect(&m_volumeTrailing, &QTimer::timeout, this, [this] {
        const qint64 now = m_clock.elapsed();
        /* Fired early: wait out the rest instead of dropping the sound. This
           was the bug — a held key made its first sound and never its last,
           because the timer landed a few milliseconds inside the window,
           finish() correctly said the run was not over, and nothing asked
           again. */
        if (const qint64 left = m_volumeGate.remainingMs(now); left > 0) {
            m_volumeTrailing.start(int(left));
            return;
        }
        if (m_volumeGate.finish(now)) {
            playVolumeChange();
        }
    });
}

bool SoundPlayer::haveBackend() const
{
    return !m_playerExe.isEmpty();
}

QString SoundPlayer::resolvePlayerExe() const
{
    for (const QString &tool : {QStringLiteral("canberra-gtk-play"),
                                QStringLiteral("paplay"),
                                QStringLiteral("pw-play")}) {
        const QString exe = QStandardPaths::findExecutable(tool);
        if (!exe.isEmpty()) {
            return exe;
        }
    }
    return {};
}

QString SoundPlayer::resolveSoundFile(const QString &name)
{
    const auto cached = m_soundFiles.constFind(name);
    if (cached != m_soundFiles.constEnd()) {
        return cached.value();
    }
    /* Search the XDG data directories (XDG_DATA_HOME then XDG_DATA_DIRS,
       which includes /usr/share) rather than hardcoding /usr/share, and keep
       the answer so play() never stats the file tree again. */
    const QString resolved = QStandardPaths::locate(
        QStandardPaths::GenericDataLocation,
        QStringLiteral("sounds/freedesktop/stereo/%1.oga").arg(name));
    if (!resolved.isEmpty()) {
        m_soundFiles.insert(name, resolved);
    }
    return resolved;
}

QStringList SoundPlayer::playerArgs(const QString &tool, const QString &name, const QString &file)
{
    /* Leave the graph as it is. A player asks PipeWire for a latency — 170 ms
       for canberra — and PipeWire sizes its cycle to suit while the stream is
       active, then sizes it back when it ends. Every sound therefore switched
       the quantum twice under whatever music was playing (1024 to 2048 on
       AirPods), and several sounds a minute garbled and then silenced
       AirPods mid-song. With the quantum and rate locked, a sound joins the
       graph as it is. The properties reach the node: pipewire-pulse copies a
       pulse stream's proplist into it, which is where canberra's and
       paplay's --property end up. */
    if (tool.endsWith(QLatin1String("canberra-gtk-play"))) {
        QStringList args{QStringLiteral("--property=node.lock-quantum=true"),
                         QStringLiteral("--property=node.lock-rate=true")};
        /* -i takes a theme name and resolves it through the user's theme and
           its inheritance chain, which is the whole reason to go through
           canberra rather than play a file. */
        args << (file.isEmpty() ? QStringLiteral("-i") : QStringLiteral("-f")) << (file.isEmpty() ? name : file);
        return args;
    }
    if (tool.endsWith(QLatin1String("paplay"))) {
        return {QStringLiteral("--property=node.lock-quantum=true"),
                QStringLiteral("--property=node.lock-rate=true"), file};
    }
    /* pw-play */
    return {QStringLiteral("-P"), QStringLiteral("{ node.lock-quantum = true node.lock-rate = true }"), file};
}

qint64 SoundPlayer::play(const QString &name)
{
    if (name.isEmpty()) {
        return 0;
    }
    /* Resolved once and cached; an empty cache is retried so installing a
       player while the daemon runs can still take effect. */
    if (!haveBackend()) {
        m_playerExe = resolvePlayerExe();
    }
    if (!haveBackend()) {
        return 0;
    }

    /* A path rather than a name. Themes are the better answer — they follow
       whatever the user has chosen and inherit sensibly — but somebody with a
       single .ogg they like should not have to build a theme around it. */
    QString file;
    if (name.startsWith(QLatin1Char('/'))) {
        file = name;
    } else if (name.startsWith(QLatin1String("~/"))) {
        file = QDir::homePath() + name.mid(1);
    }

    if (m_playerExe.endsWith(QLatin1String("canberra-gtk-play"))) {
        if (!file.isEmpty()) {
            if (!QFileInfo::exists(file)) {
                qWarning("glassosd: sound file not found: %s", qUtf8Printable(file));
                return 0;
            }
        }
        qint64 pid = 0;
        QProcess::startDetached(m_playerExe, playerArgs(m_playerExe, name, file), QString(), &pid);
        return pid;
    }

    /* No canberra: play the file, or the freedesktop copy of the name. Loses
       theming — this will not honour a user's chosen sound theme — but a
       daemon that makes the standard sound is better than one that makes
       none. */
    if (file.isEmpty()) {
        file = resolveSoundFile(name);
        if (file.isEmpty()) {
            return 0;
        }
    } else if (!QFileInfo::exists(file)) {
        return 0;
    }
    qint64 pid = 0;
    QProcess::startDetached(m_playerExe, playerArgs(m_playerExe, name, file), QString(), &pid);
    return pid;
}

void SoundPlayer::playNotification(const QString &name)
{
    if (!m_notifications) {
        return;
    }
    const QDateTime now = QDateTime::currentDateTimeUtc();
    if (m_lastNotificationPlayed.isValid()
        && m_lastNotificationPlayed.msecsTo(now) < m_minGapMs) {
        return;
    }
    if (play(name) > 0) {
        m_lastNotificationPlayed = now;
    }
}

void SoundPlayer::playOsd(const QString &name)
{
    if (!m_osd) {
        return;
    }

    /* Volume goes through the burst gate: one sound, once the adjustment is
       over. The timer is re-armed by every step, so it fires quietMs after
       the key is let go or the fingers stop, not quietMs after the run
       began. */
    if (name == QLatin1String("audio-volume-change")) {
        m_volumeGate.event(m_clock.elapsed());
        m_volumeTrailing.start(m_volumeGate.quietMs());
        return;
    }

    /* Deliberately outside the notification rate limit's reach in one
       direction only: holding a volume key is a stream of OSD events and
       should not be silenced by a notification that happened to arrive, but
       neither should it machine-gun. */
    const QDateTime now = QDateTime::currentDateTimeUtc();
    if (m_lastOsdPlayed.isValid() && m_lastOsdPlayed.msecsTo(now) < 60) {
        return;
    }
    if (play(name) > 0) {
        m_lastOsdPlayed = now;
    }
}

void SoundPlayer::playVolumeChange()
{
    stopPreviousVolumeChange();
    const qint64 pid = play(m_osdSound.isEmpty() ? QStringLiteral("audio-volume-change") : m_osdSound);
    m_volumePid = pid;
    m_volumePidStartTime = 0;
    if (pid > 0) {
        const ProcIdentity id = procIdentity(pid);
        if (id.valid) {
            m_volumePidStartTime = id.startTime;
        }
    }
}

void SoundPlayer::stopPreviousVolumeChange()
{
    if (m_volumePid <= 0) {
        return;
    }
    const qint64 pid = m_volumePid;
    const quint64 expectedStart = m_volumePidStartTime;
    m_volumePid = 0;
    m_volumePidStartTime = 0;

    /* Checked before signalling. The player is detached and exits on its own
       after a third of a second, and a pid that has been freed can be handed
       to something else — so a bare kill() on a remembered number could, in
       principle, terminate an unrelated process of the user's. Only signal it
       if it is still one of our players. comm is truncated to 15 characters,
       hence the prefix match. */
    if (expectedStart == 0) {
        return;
    }
    const ProcIdentity id = procIdentity(pid);
    if (!id.valid || id.startTime != expectedStart) {
        return;   // gone, or the pid now belongs to a different process
    }
    if (id.comm.startsWith("canberra-gtk-p") || id.comm == "paplay" || id.comm == "pw-play") {
        ::kill(pid_t(pid), SIGTERM);
    }
}

QString SoundPlayer::nameFor(const QString &category, int urgency)
{
    /* Categories from the freedesktop notification spec. Only the ones with a
       matching sound in the XDG sound naming spec are mapped; anything else
       falls through to urgency, which is the honest answer rather than
       inventing a name no theme ships. */
    const QString c = category.toLower();
    if (c.startsWith(QLatin1String("im"))) {
        return QStringLiteral("message-new-instant");
    }
    if (c.startsWith(QLatin1String("email"))) {
        return QStringLiteral("message");
    }
    if (c == QLatin1String("device.added")) {
        return QStringLiteral("device-added");
    }
    if (c == QLatin1String("device.removed")) {
        return QStringLiteral("device-removed");
    }
    if (c == QLatin1String("network.connected")) {
        return QStringLiteral("network-connectivity-established");
    }
    if (c == QLatin1String("network.disconnected")) {
        return QStringLiteral("network-connectivity-lost");
    }
    if (c == QLatin1String("transfer.complete")) {
        return QStringLiteral("complete");
    }
    if (c == QLatin1String("transfer.error")) {
        return QStringLiteral("dialog-error");
    }

    switch (urgency) {
    case 2:   // critical
        return QStringLiteral("dialog-warning");
    case 1:   // normal
        return QStringLiteral("message");
    default:  // low — arrived, but not worth a noise
        return {};
    }
}
