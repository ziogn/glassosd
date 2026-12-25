/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import QtQuick.Effects
import org.glassosd.ui

/* Small round icon button in a notification card header. */
Rectangle {
    id: root
    property string icon: ""
    signal activated()

    implicitWidth: 24
    implicitHeight: 24
    activeFocusOnTab: true
    radius: width / 2
    color: hover.pressed ? Style.controlFillActive
         : hover.containsMouse ? Style.controlFillHover
                               : Style.controlFill
    /* Takes the press on the way down, so the acknowledgement is immediate
       rather than arriving with whatever the action goes on to do. */
    scale: hover.pressed ? 0.90 : 1.0
    Behavior on scale { NumberAnimation { duration: 70; easing.type: Easing.OutCubic } }
    border.color: root.activeFocus ? Style.focusColor : Style.controlEdge
    border.width: root.activeFocus ? Style.focusWidth : 1
    Behavior on color { ColorAnimation { duration: 100 } }

    Image {
        id: glyph
        anchors.centerIn: parent
        width: 13
        height: 13
        source: Icons.source(root.icon)
        sourceSize: Qt.size(39, 39)
        smooth: true
        visible: false
    }

    /* Tinted, so the same white SVG works on a dark or a light surface. */
    MultiEffect {
        anchors.fill: glyph
        source: glyph
        colorization: 1.0
        colorizationColor: Style.foreground
        opacity: hover.containsMouse ? 1.0 : 0.52
        Behavior on opacity { NumberAnimation { duration: 100 } }
    }

    MouseArea {
        id: hover
        /* Grow vertically only: buttons sit side by side, so a horizontal
           expansion would make neighbouring hit areas overlap. */
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: Math.max(root.height, Style.hitTarget)
        hoverEnabled: true
        enabled: root.enabled
        onPressed: root.forceActiveFocus()
        onClicked: root.activated()
    }
    Keys.onSpacePressed: root.activated()
    Keys.onReturnPressed: root.activated()
}
