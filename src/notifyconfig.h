/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
/*
    The optional notification configuration page shipped separately as the
    glassosd-notify-config package.

    glassosd itself has no compile-time dependency on the extension: it looks
    for the page at runtime and only offers the Configure button when it is
    actually installed. Checking the file rather than the package database
    keeps this working for unpacked and locally installed copies too, and
    matches how the UI is opened by hand.
*/
#pragma once

#include <QObject>
#include <QQmlEngine>

class NotifyConfig : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(bool available READ available NOTIFY changed)
    Q_PROPERTY(QString path READ path NOTIFY changed)

public:
    explicit NotifyConfig(QObject *parent = nullptr);

    bool available() const { return !m_path.isEmpty(); }
    QString path() const { return m_path; }

    /* Re-check after the extension is installed or removed while the daemon
       is running. Called when the notification centre opens. */
    Q_INVOKABLE void refresh();

    /* Open the configuration page in the default browser. Returns false when
       no page is installed or no browser accepted the URL. */
    Q_INVOKABLE bool open();

Q_SIGNALS:
    void changed();

private:
    QString m_path;
};
