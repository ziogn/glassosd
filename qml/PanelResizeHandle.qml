/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import org.glassosd.ui

/* A draggable panel edge. The panel reports its live width through panelWidth
   and lets widthMoved drive a local width while the pointer is down; only the
   release emits widthCommitted, so the config file is written once. */
Item {
    id: root

    property string edge: "left"
    /* A centred surface grows on both sides, so the dragged edge moves half
       the width delta. */
    property bool centred: false
    property real panelWidth: 0
    property int minimum: 240
    property int maximum: 900
    property real scaleFactor: Style.s
    signal widthMoved(real width)
    signal widthCommitted(int configWidth)
    signal widthCanceled()

    readonly property real minWidth: minimum * scaleFactor
    readonly property real maxWidth: maximum * scaleFactor

    width: Style.px(8)

    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Style.px(2)
        height: parent.height
        radius: width / 2
        color: Style.accent
        opacity: pointer.pressed ? 0.7 : (pointer.containsMouse ? 0.35 : 0)
        visible: opacity > 0
    }

    MouseArea {
        id: pointer
        anchors.fill: parent
        hoverEnabled: true
        preventStealing: true
        cursorShape: Qt.SizeHorCursor

        property real startSceneX: 0
        property real startWidth: 0
        property real draggedWidth: 0
        property bool grabbed: false
        property bool moved: false

        onPressed: (mouse) => {
            /* QQuickMouseEvent has no scenePosition; map the local event
               position through the handle into window coordinates. The
               notification window keeps a fixed surface size while it is
               on screen, so this delta matches the pointer movement. */
            startSceneX = pointer.mapToItem(null, mouse.x, mouse.y).x
            startWidth = root.panelWidth
            draggedWidth = startWidth
            grabbed = true
            moved = false
        }

        onPositionChanged: (mouse) => {
            if (!grabbed)
                return
            const dx = pointer.mapToItem(null, mouse.x, mouse.y).x - startSceneX
            if (dx === 0)
                return
            moved = true
            const factor = root.centred ? 2 : 1
            const raw = startWidth + (root.edge === "left" ? -dx : dx) * factor
            draggedWidth = Math.max(root.minWidth, Math.min(root.maxWidth, raw))
            root.widthMoved(draggedWidth)
        }

        onReleased: {
            if (!grabbed)
                return
            grabbed = false
            if (!moved)
                return
            const configWidth = Math.max(root.minimum,
                                         Math.min(root.maximum,
                                                  Math.round(draggedWidth / root.scaleFactor)))
            root.widthCommitted(configWidth)
        }

        onCanceled: {
            const wasMoved = moved
            grabbed = false
            moved = false
            if (wasMoved)
                root.widthCanceled()
        }
    }
}
