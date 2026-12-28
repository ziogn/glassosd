/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import org.glassosd.ui

/* Small pill button used in the history panel header. */
Rectangle {
    id: root

    property string label: ""
    property bool accented: false
    property bool labelReady: false
    signal activated()

    onLabelChanged: {
        if (labelReady && Style.animIn > 0)
            labelSwap.restart()
        else
            text.opacity = 1
    }
    Component.onCompleted: labelReady = true

    implicitWidth: text.implicitWidth + 18
    /* Match the 24px height of the round CardButton and the Toggle so the
       history header, notification settings header and notification card
       header all present the same control height. */
    implicitHeight: text.implicitHeight + 7
    radius: Style.buttonRadius >= 0 ? Style.buttonRadius : height / 2
    opacity: enabled ? 1 : 0.4   // Item.enabled, inherited
    scale: hover.pressed && enabled ? 0.97 : 1.0
    color: accented
           ? (hover.pressed ? Qt.darker(Style.chipAccent, 1.12) : Style.chipAccent)
           : (hover.pressed && enabled ? Style.controlFillActive
              : (hover.containsMouse && enabled ? Style.controlFillHover : Style.controlFill))
    border.color: root.activeFocus ? Style.focusColor : Style.controlEdge
    border.width: root.activeFocus ? Style.focusWidth : 1
    Behavior on color { ColorAnimation { duration: 110; easing.type: Easing.OutCubic } }
    Behavior on border.color { ColorAnimation { duration: 110; easing.type: Easing.OutCubic } }
    Behavior on opacity { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }
    Behavior on scale {
        NumberAnimation {
            duration: 80
            easing.type: Easing.OutCubic
        }
    }
    activeFocusOnTab: true
    Keys.onSpacePressed: if (root.enabled) root.activated()
    Keys.onReturnPressed: if (root.enabled) root.activated()

    Text {
        id: text
        anchors.centerIn: parent
        text: root.label
        color: root.accented ? Style.onAccent : Style.foreground
        font: Style.panelFont("body", -2)
    }

    NumberAnimation {
        id: labelSwap
        target: text
        property: "opacity"
        from: 0
        to: 1
        duration: Math.min(140, Math.max(0, Style.animIn))
        easing.type: Easing.OutCubic
    }

    MouseArea {
        id: hover
        /* The matte theme asks for large hit targets while keeping the visible
           pill compact, so grow the pointer area vertically beyond the pill. */
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: Math.max(root.height, Style.hitTarget)
        hoverEnabled: true
        enabled: root.enabled
        onPressed: root.forceActiveFocus()
        onClicked: root.activated()
    }
}
