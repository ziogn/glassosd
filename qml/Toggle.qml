/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import org.glassosd.ui

/* A real switch, not a button that says "on" or "off". State should be
   readable from the control's shape rather than from its label. */
Item {
    id: root

    property bool checked: false
    signal toggled()

    implicitWidth: 42
    implicitHeight: 24
    activeFocusOnTab: true
    opacity: enabled ? 1.0 : 0.45

    Keys.onSpacePressed: root.toggled()
    Keys.onReturnPressed: root.toggled()

    /* Geometry is derived from the component's own fixed implicit size, not
       from parent.width. Deriving it from the parent fed back through the
       layout and produced a binding loop on the animation's "to" value. */
    Rectangle {
        id: track
        anchors.fill: parent
        radius: root.implicitHeight / 2
        color: root.checked ? Style.accent : Style.toggleOff
        border.color: root.checked ? "transparent" : Style.controlEdge
        border.width: 1
        Behavior on color { ColorAnimation { duration: 150 } }

        Rectangle {
            id: knob
            width: root.implicitHeight - 6
            height: width
            radius: width / 2
            y: 3
            x: root.checked ? root.implicitWidth - width - 3 : 3
            color: root.checked ? Style.toggleKnob : Style.toggleThumb
            Behavior on x {
                NumberAnimation { duration: 160; easing.type: Easing.OutCubic }
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -2
        radius: height / 2
        color: "transparent"
        border.color: Style.focusColor
        border.width: Style.focusWidth
        visible: root.activeFocus
        antialiasing: true
    }

    MouseArea {
        anchors.fill: parent
        /* Compact visual, generous hit area where a theme asks for it. */
        anchors.margins: Style.hitTarget > 0
            ? -Math.max(0, (Style.hitTarget - root.height) / 2) : 0
        enabled: root.enabled
        onPressed: root.forceActiveFocus()
        onClicked: root.toggled()
    }
}
