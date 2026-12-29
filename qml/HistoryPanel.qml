/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Effects
import org.glassosd.ui

/*
    Notification centre: a single glass sheet holding solid content cards,
    grouped by app and collapsible — the pattern both Windows 11 and macOS
    use, and the thing a flat list cannot do.
*/
Window {
    id: win

    /* Whether the native notification settings view is showing inside the
       centre instead of the notification list. Reset whenever the centre
       closes so the next open starts on notifications. */
    property bool configOpen: false

    /* Local width while a border is being dragged; -1 means use the shared
       Style.historyWidth. Only the release writes the config file. */
    property real dragWidth: -1
    readonly property real panelWidth: dragWidth > 0 ? dragWidth : Style.historyWidth

    /* The window stays mapped until the close fade has finished running.
       panelWanted is the logical open state; visible also covers closing. */
    readonly property bool panelWanted: Modules.notificationCentre && HistoryModel.panelOpen
    property bool closing: false
    /* 0 = closed, 1 = open. Drives opacity and the content rise. */
    property real reveal: panelWanted ? 1 : 0
    /* 0 = notification list, 1 = configuration view. */
    property real pageProgress: 0

    function commitPanelWidth(configWidth) {
        if (!NotifyConfig.setValue("NotifyWidth", configWidth)) {
            dragWidth = -1
            return
        }
        Appearance.reload()
        dragWidth = -1
    }

    flags: Qt.FramelessWindowHint
    color: "transparent"
    visible: panelWanted || closing || reveal > 0.001

    Behavior on reveal {
        NumberAnimation {
            duration: win.panelWanted ? Math.max(0, Style.animIn) : Math.max(0, Style.animOut)
            easing.type: win.panelWanted ? Easing.OutCubic : Easing.InCubic
        }
    }
    Behavior on pageProgress {
        NumberAnimation {
            duration: win.configOpen ? Math.max(0, Style.animIn) : Math.max(0, Style.animOut)
            easing.type: win.configOpen ? Easing.OutCubic : Easing.InCubic
        }
    }

    /* Runs at the end of the close fade. Resetting the configuration view
       here, rather than immediately when panelOpen drops, lets an open
       configuration page fade out with the panel instead of snapping back
       to the notification list first. */
    Timer {
        id: closeTimer
        interval: Style.animOut > 0 ? Math.max(0, Style.animOut) + 16 : 0
        repeat: false
        onTriggered: {
            win.closing = false
            win.configOpen = false
        }
    }

    function syncActivity() {
        Surface.setKeyboardFocus(win, win.panelWanted)
        SystemControls.setPolling(win.panelWanted)
        ButtonsModel.setPolling(win.panelWanted)
    }

    onPanelWantedChanged: {
        if (win.panelWanted) {
            win.closing = false
            closeTimer.stop()
        } else {
            win.closing = true
            closeTimer.restart()
        }
        win.reveal = win.panelWanted ? 1 : 0
        win.syncActivity()
    }
    onConfigOpenChanged: win.pageProgress = win.configOpen ? 1 : 0

    Component.onCompleted: {
        /* Anchored on all four sides so the surface covers the screen: the
           panel takes the right-hand strip and the rest is a click-away
           catcher. Top layer, so screenshot selectors stay above us. */
        /* keyboardFocus starts false and is raised only while the panel is
           actually open. This surface is anchored on all four sides, so it
           covers the whole screen; holding keyboard focus while hidden meant
           it swallowed every global shortcut — Alt+Tab included — with
           nothing visible on screen to explain why. */
        Surface.initLayerShell(win, "glassosd-history", 1 | 2 | 4 | 8,
                               0, 0, 0, 0, false, 0)
        Surface.setOutput(win, Appearance.centreOutput)
        ButtonsModel.setPolling(win.panelWanted)
        win.syncHistoryMirror()
    }

    /* Re-applied on a config change rather than read once, so
       `glassosdctl output centre DP-1` takes effect without a restart — from
       the next time the centre opens, if it is open now. */
    Connections {
        target: Appearance
        function onChanged() { Surface.setOutput(win, Appearance.centreOutput) }
    }

    /* The native settings view is part of glassosd, so Configure is always
       available. Reload the configuration whenever the centre opens: the
       file may have changed through glassosdctl or by hand since last time. */
    Connections {
        target: HistoryModel
        function onPanelOpenChanged() {
            if (HistoryModel.panelOpen) {
                win.configOpen = false
                NotifyConfig.reload()
                ThemeConfig.reload()
                FontConfig.reload()
            }
        }
        function onChanged() { win.syncHistoryMirror() }
    }

    /* HistoryModel reports every rebuild as a model reset, so delegate
       transitions on the view never fire for a removal, a clear or a search.
       This QML-side mirror turns each snapshot into the smallest set of
       insert/remove/move operations a ListModel supports, which is what lets
       the ListView animate those changes. Role numbers mirror
       HistoryModel::Roles in src/historymodel.h. */
    ListModel { id: historyMirror }

    readonly property var historyRoles: ({
        histId: 257,
        appName: 258,
        summary: 259,
        body: 260,
        iconSource: 261,
        urgency: 262,
        when: 263,
        isHeader: 264,
        groupKey: 265,
        groupCount: 266,
        collapsed: 267,
        headerIcon: 268,
        repeatCount: 269
    })
    /* Header rows leave entry-only roles undefined, and a ListModel insert
       rejects undefined members (and drops the role). Defaults keep every
       mirror row fully typed. */
    readonly property var historyRoleDefaults: ({
        histId: 0,
        appName: "",
        summary: "",
        body: "",
        iconSource: "",
        urgency: 0,
        when: "",
        isHeader: false,
        groupKey: "",
        groupCount: 0,
        collapsed: false,
        headerIcon: "",
        repeatCount: 1
    })

    function historyRow(row) {
        const roles = win.historyRoles
        const defaults = win.historyRoleDefaults
        const index = HistoryModel.index(row, 0)
        const entry = {}
        for (const name in roles) {
            const value = HistoryModel.data(index, roles[name])
            entry[name] = value === undefined || value === null ? defaults[name] : value
        }
        return entry
    }

    function historyKey(row) {
        return row.isHeader ? "h:" + row.groupKey : "e:" + row.histId
    }

    function historyRowEquals(a, b) {
        for (const name in win.historyRoles) {
            if (a[name] !== b[name])
                return false
        }
        return true
    }

    function syncHistoryMirror() {
        const rows = []
        const count = HistoryModel.rowCount()
        for (let i = 0; i < count; ++i)
            rows.push(win.historyRow(i))

        const wanted = {}
        for (let i = 0; i < rows.length; ++i)
            wanted[win.historyKey(rows[i])] = true

        /* Drop what is gone, from the end so the rows left behind keep
           their positions and are not displaced for no reason. */
        for (let i = historyMirror.count - 1; i >= 0; --i) {
            const current = historyMirror.get(i)
            if (!wanted[win.historyKey(current)])
                historyMirror.remove(i)
        }

        /* Then put the rest in target order: update in place, move existing
           rows, or insert newly arrived ones. */
        for (let i = 0; i < rows.length; ++i) {
            const key = win.historyKey(rows[i])
            if (i < historyMirror.count
                    && win.historyKey(historyMirror.get(i)) === key) {
                if (!win.historyRowEquals(historyMirror.get(i), rows[i]))
                    historyMirror.set(i, rows[i])
                continue
            }
            let found = -1
            for (let j = i + 1; j < historyMirror.count; ++j) {
                if (win.historyKey(historyMirror.get(j)) === key) {
                    found = j
                    break
                }
            }
            if (found >= 0) {
                historyMirror.move(found, i, 1)
                historyMirror.set(i, rows[i])
            } else {
                historyMirror.insert(i, rows[i])
            }
        }

        while (historyMirror.count > rows.length)
            historyMirror.remove(historyMirror.count - 1)
    }

    /* One row of the per-app settings panel: what the switch does, then why
       you would want it, then the switch. The second line is not decoration —
       "Ignore" and "Mute" are one word apart and four letters different, and
       the difference between them (does a record survive?) is the entire
       reason both exist. */
    component SettingRow: RowLayout {
        id: settingRow
        property alias title: rowTitle.text
        property alias detail: rowDetail.text
        property bool checked: false
        /* Held on with no way to turn it off — Mute while Ignore is set. */
        property bool locked: false
        signal toggled()

        Layout.fillWidth: true
        Layout.minimumHeight: Style.hitTarget > 0 ? Style.hitTarget : 0
        spacing: 10
        opacity: locked ? 0.5 : 1.0

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 1
            Text {
                id: rowTitle
                Layout.fillWidth: true
                color: Style.foreground
                font: Style.panelFont("body", -1)
                elide: Text.ElideRight
            }
            Text {
                id: rowDetail
                Layout.fillWidth: true
                color: Style.foregroundDim
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
            }
        }

        Toggle {
            Layout.alignment: Qt.AlignVCenter
            enabled: !settingRow.locked
            checked: settingRow.checked
            onToggled: settingRow.toggled()
        }
    }

    /* Close when the centre stops being the focused surface. Alt+Tab, or a
       click on another window, should dismiss it the way any other transient
       panel behaves — leaving it floating over whatever you switched to is
       just in the way. Guarded on panelOpen so this cannot fight the opening
       animation. */
    onActiveChanged: {
        if (!active && HistoryModel.panelOpen) {
            HistoryModel.panelOpen = false
        }
    }

    onVisibleChanged: {
        win.syncActivity()
        /* wpctl and brightnessctl are only queried while the centre is open;
           polling them for a panel nobody is looking at is waste.

           This has to hang off the *window*. The GlassPanel inside is always
           visible, so the earlier version — bound to the panel's own visible
           — never fired at all, and the volume and brightness sliders never
           moved when the keys were pressed. */
        /* Same rule for the quick-action grid: wifi/bluetooth/power
           profile queries must not run while the centre is closed, and the
           grid refreshes as soon as it opens. */
    }

    MouseArea {
        anchors.fill: parent
        enabled: win.panelWanted
        onClicked: HistoryModel.panelOpen = false
    }

    /* Optional wallpaper-like backdrop decoration: a flat tinted field with
       soft colour spots. Present only when a theme asks for it, and clipped
       to the panel strip — never the full-screen click-away surface, which
       would hide the desktop behind an opaque sheet. */
    Item {
        id: backdrop
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.left: Appearance.centreSide === 4 ? parent.left : undefined
        anchors.right: Appearance.centreSide === 8 ? parent.right : undefined
        anchors.margins: Style.notifyMargin
        width: win.panelWidth
        visible: Style.backdropEnabled
        opacity: win.reveal
        z: -1

        Canvas {
            id: backdropCanvas
            anchors.fill: parent
            property var spots: Style.backdropSpots
            property color fieldColor: Style.backdropColor
            property real cornerRadius: Style.panelRadius
            onSpotsChanged: requestPaint()
            onFieldColorChanged: requestPaint()
            onCornerRadiusChanged: requestPaint()
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
            onPaint: {
                const ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                if (!Style.backdropEnabled || width <= 0 || height <= 0)
                    return
                const r = Math.min(cornerRadius, width / 2, height / 2)
                ctx.save()
                ctx.beginPath()
                ctx.moveTo(r, 0)
                ctx.lineTo(width - r, 0)
                ctx.arcTo(width, 0, width, r, r)
                ctx.lineTo(width, height - r)
                ctx.arcTo(width, height, width - r, height, r)
                ctx.lineTo(r, height)
                ctx.arcTo(0, height, 0, height - r, r)
                ctx.lineTo(0, r)
                ctx.arcTo(0, 0, r, 0, r)
                ctx.closePath()
                ctx.clip()
                ctx.fillStyle = Style.colorCss(fieldColor)
                ctx.fillRect(0, 0, width, height)
                const list = spots || []
                for (let i = 0; i < list.length; ++i) {
                    const spot = list[i]
                    if (!spot || !spot.color)
                        continue
                    const cx = (spot.x !== undefined ? spot.x : 0.5) * width
                    const cy = (spot.y !== undefined ? spot.y : 0.5) * height
                    const radius = (spot.radius !== undefined ? spot.radius : 0.45)
                        * Math.max(width, height)
                    const c = spot.color
                    const grad = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius)
                    grad.addColorStop(0, Style.colorCss(c))
                    grad.addColorStop(1, Style.colorCss(Qt.rgba(c.r, c.g, c.b, 0)))
                    ctx.fillStyle = grad
                    ctx.fillRect(0, 0, width, height)
                }
                ctx.restore()
            }
        }
    }

    GlassPanel {
        id: panel
        /* Which side the centre lives on — swaync's positionX, and the same
           two values. The surface itself covers the whole screen either way;
           only this strip and the click-away area either side of it move. */
        anchors.right: Appearance.centreSide === 8 ? parent.right : undefined
        anchors.left: Appearance.centreSide === 4 ? parent.left : undefined
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.margins: Style.notifyMargin
        width: win.panelWidth
        radius: Style.panelRadius
        surfaceColor: Style.panelGlass
        glass: true
        shadow: true
        opacity: win.reveal
        enabled: win.panelWanted

        Component.onCompleted: refreshBlur()

        Keys.onEscapePressed: {
            if (win.configOpen)
                win.configOpen = false
            else
                HistoryModel.panelOpen = false
        }

        MouseArea { anchors.fill: parent; onClicked: {} }

        /* Each widget lives in its own Component so [Appearance] Widgets can
           decide both which appear and in what order — see Appearance::reload.
           Two rules make that work through a Loader:

           - the root sets implicitHeight rather than Layout.preferredHeight,
             because Layout attached properties on a Loader's *contents* apply
             to the contents, not to the Loader that the layout actually sees;
           - visibility is a `shown` property rather than `visible`, because
             an item's visible is already forced false by a hidden parent, so
             binding the Loader's visible back to it is a loop. */
        Component {
            id: titleWidget
            // ---- title row ----------------------------------------------
            RowLayout {
                property bool shown: true
                spacing: 8

                Text {
                    Layout.fillWidth: true
                    text: HistoryModel.groupFilter !== ""
                          ? HistoryModel.groupFilterLabel : i18n("Notifications")
                    color: Style.foreground
                    font: Style.panelFont("title", 4)
                    elide: Text.ElideRight
                }

                PanelButton {
                    Layout.alignment: Qt.AlignTop
                    visible: opacity > 0.001
                    enabled: HistoryModel.groupFilter !== ""
                    opacity: enabled ? 1 : 0
                    Behavior on opacity {
                        NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
                    }
                    label: i18n("Show all")
                    accented: true
                    onActivated: HistoryModel.clearFilter()
                }

                PanelButton {
                    Layout.alignment: Qt.AlignTop
                    label: i18n("Configure")
                    onActivated: {
                        win.configOpen = true
                        NotifyConfig.reload()
                        ThemeConfig.reload()
                        FontConfig.reload()
                    }
                }

                PanelButton {
                    Layout.alignment: Qt.AlignTop
                    label: i18n("Clear")
                    enabled: HistoryModel.total > 0
                    onActivated: HistoryModel.clearAll()
                }
            }
        }

        Component {
            id: mprisWidget
            /* Media player widget — swaync can host one in its control centre
               and this was the last thing it had that we did not. Only shown
               when a player is actually on the bus. */
            Rectangle {
                property bool shown: MprisController.available
                implicitHeight: 74
                radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 12
                color: Style.entryCard

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 12

                    // Album art, falling back to a generic glyph
                    Rectangle {
                        Layout.preferredWidth: 50
                        Layout.preferredHeight: 50
                        radius: width * Style.chipRadiusRatio
                        color: Style.chipIdle
                        clip: true

                        Image {
                            anchors.fill: parent
                            source: MprisController.artUrl
                            /* Album art is whatever size the player hands over
                               — often 1000px or more for a 50px chip. Without
                               a cap the full bitmap is decoded and held. */
                            sourceSize: Qt.size(150, 150)
                            fillMode: Image.PreserveAspectCrop
                            visible: MprisController.artUrl !== "" && status === Image.Ready
                            smooth: true
                        }

                        Image {
                            anchors.centerIn: parent
                            width: 22
                            height: 22
                            source: Icons.source("media")
                            /* Every other icon in the project sets this and
                               this one did not. Our glyphs are SVGs with a
                               24px viewBox: without a raster size Qt renders
                               one at its intrinsic 24px and scales that up to
                               fill the item, which on any display above 1x is
                               visibly soft. 3x matches the rest. */
                            sourceSize: Qt.size(66, 66)
                            smooth: true
                            visible: MprisController.artUrl === ""
                            opacity: 0.6
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2

                        Text {
                            Layout.fillWidth: true
                            text: MprisController.title !== "" ? MprisController.title
                                                               : MprisController.identity
                            color: Style.foreground
                            font: Style.panelFont("title", -1)
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: text !== ""
                            text: MprisController.artist
                            color: Style.foregroundDim
                            font: Style.panelFont("body", -2)
                            elide: Text.ElideRight
                        }
                    }

                    CardButton { icon: "media-prev";  onActivated: MprisController.previous() }
                    CardButton {
                        icon: MprisController.playing ? "media-pause" : "media-play"
                        onActivated: MprisController.playPause()
                    }
                    CardButton { icon: "media-next";  onActivated: MprisController.next() }
                }
            }
        }

        Component {
            id: volumeWidget
            // ---- volume ---------------------------------------------------
            /* Wrapped in a card like every other widget rather than floating
               on the panel: a bare slider on glass has nothing to sit on and
               reads as an orphan control. */
            Rectangle {
                property bool shown: SystemControls.volumeAvailable
                implicitHeight: Style.hitTarget > 0 ? Math.max(Style.px(46), Style.hitTarget) : Style.px(46)
                radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 12
                color: Style.entryCard

                SliderRow {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 12
                    iconName: SystemControls.muted ? "volume-muted"
                            : SystemControls.volume <= 0.25 ? "volume-low"
                            : SystemControls.volume <= 0.75 ? "volume-medium" : "volume-high"
                    muted: SystemControls.muted
                    value: SystemControls.volume
                    onMoved: (v) => SystemControls.setVolume(v)
                    onIconClicked: SystemControls.toggleMute()
                }
            }
        }

        Component {
            id: dndWidget

            // ---- Do Not Disturb -----------------------------------------
            Rectangle {
                property bool shown: true
                implicitHeight: Style.hitTarget > 0 ? Math.max(46, Style.hitTarget) : 46
                radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 12
                color: Style.entryCard

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 10

                    Image {
                        Layout.preferredWidth: 18
                        Layout.preferredHeight: 18
                        source: Icons.source("dnd")
                        sourceSize: Qt.size(54, 54)
                        smooth: true
                        opacity: NotificationModel.doNotDisturb ? 1.0 : 0.55
                    }

                    Text {
                        Layout.fillWidth: true
                        text: i18n("Do Not Disturb")
                        color: Style.foreground
                        font: Style.panelFont("body", 0)
                    }

                    Toggle {
                        checked: NotificationModel.doNotDisturb
                        onToggled: NotificationModel.doNotDisturb = !NotificationModel.doNotDisturb
                    }
                }
            }
        }

        Component {
            id: searchWidget
            /* Filter as you type. A widget rather than a fixed part of the
               header, so it can be moved or left out like any other — and so
               someone who never wants it is not carrying a search box. */
            Rectangle {
                property bool shown: true
                implicitHeight: Style.px(38)
                radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 10
                color: Style.hasInputTokens ? Style.inputBackground : Style.entryCard
                border.color: searchInput.activeFocus ? Style.focusColor
                            : (Style.hasInputTokens ? Style.inputEdge : Style.entryCardEdge)
                border.width: searchInput.activeFocus ? Style.focusWidth : 1
                Behavior on border.color { ColorAnimation { duration: 120 } }

                Image {
                    id: searchGlyph
                    anchors.left: parent.left
                    anchors.leftMargin: 11
                    anchors.verticalCenter: parent.verticalCenter
                    width: 15; height: 15
                    source: Icons.source("search")
                    sourceSize: Qt.size(45, 45)
                    visible: false
                }
                MultiEffect {
                    anchors.fill: searchGlyph
                    source: searchGlyph
                    colorization: 1.0
                    colorizationColor: Style.foregroundDim
                }

                TextInput {
                    id: searchInput
                    anchors.left: parent.left
                    anchors.right: clearBtn.left
                    anchors.leftMargin: 34
                    anchors.rightMargin: 6
                    anchors.verticalCenter: parent.verticalCenter
                    verticalAlignment: Text.AlignVCenter
                    color: Style.foreground
                    font: Style.panelFont("body", -1)
                    selectByMouse: true
                    clip: true
                    /* Typed straight into the model: filtering 200 entries on
                       a substring is nothing, so debouncing would only add
                       lag to something that feels instant. */
                    onTextChanged: HistoryModel.search = text
                    /* The panel is built when it opens, so a search set before
                       that — glassosdctl search — has already fired its signal
                       by the time this field exists. Without seeding it the
                       list came up filtered while the box sat empty. */
                    Component.onCompleted: text = HistoryModel.search
                    Keys.onEscapePressed: {
                        if (text !== "") text = ""
                        else HistoryModel.panelOpen = false
                    }

                    Text {
                        anchors.fill: parent
                        verticalAlignment: Text.AlignVCenter
                        visible: searchInput.text === "" && !searchInput.activeFocus
                        text: i18n("Search notifications")
                        color: Style.foregroundDim
                        font: searchInput.font
                    }
                }

                CardButton {
                    id: clearBtn
                    anchors.right: parent.right
                    anchors.rightMargin: 7
                    anchors.verticalCenter: parent.verticalCenter
                    visible: searchInput.text !== ""
                    icon: "close"
                    onActivated: searchInput.text = ""
                }

                Connections {
                    target: HistoryModel
                    /* Reset when the centre closes so it never reopens
                       filtered — the model clears its own copy, this is the
                       field. */
                    function onPanelOpenChanged() {
                        if (!HistoryModel.panelOpen) searchInput.text = ""
                    }
                    /* And follow a search set from outside. The panel's
                       contents are built once at startup, not when it opens,
                       so Component.onCompleted runs long before any
                       `glassosdctl search` and cannot seed this on its own —
                       the list came up filtered while the box sat empty. */
                    function onChanged() {
                        if (HistoryModel.search !== searchInput.text.trimmed())
                            searchInput.text = HistoryModel.search
                    }
                }
            }
        }

        Component {
            id: notificationsWidget
            /* The notification list, and the two things that belong to it:
               the per-app settings panel that the group headers open into,
               and the empty state. These travel together — "notifications"
               names the whole area, the way swaync's widget of that name
               does, not the ListView on its own. */
            Item {
                property bool shown: true

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 10

                    /* Per-app settings, shown when drilled into one app. The gear on a
                       notification card lands here — previously it opened a filtered
                       list and nothing else, which is not "settings" by any reading.

                       Every control writes a rule into glassosdrc, so the UI and
                       glassosdctl manipulate exactly the same mechanism. */
                    Rectangle {
                        id: appSettingsCard
                        readonly property bool shown: HistoryModel.groupFilter !== ""
                            && HistoryModel.appSettingsVisible
                        property real reveal: shown ? 1 : 0
                        enabled: shown
                        Layout.fillWidth: true
                        /* Only when the gear asked for it. Drilling in to read
                           the rest of a group used to put a settings panel
                           above the entries you had come to read, every
                           time. */
                        visible: reveal > 0.001
                        opacity: reveal
                        Layout.preferredHeight: (appSettingsCol.implicitHeight + 20) * reveal
                        radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 12
                        color: Style.entryCard
                        clip: true
                        Behavior on reveal {
                            NumberAnimation {
                                duration: shown ? Math.max(0, Style.animIn) : Math.max(0, Style.animOut)
                                easing.type: Easing.OutCubic
                            }
                        }


                        ColumnLayout {
                            id: appSettingsCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.leftMargin: 12
                            anchors.rightMargin: 12
                            spacing: 10

                            Text {
                                text: i18n("Settings for %1", HistoryModel.groupFilterLabel)
                                color: Style.foregroundMuted
                                font: Style.panelFont("title", -2, Font.AllUppercase)
                            }

                            /* One place holding the four values, re-read from disk
                               rather than bound. AppSettings' accessors are invokable
                               methods, and a binding onto a method call is evaluated
                               once and never again — the old panel bound to them and
                               then assigned `checked` by hand afterwards, which meant
                               the switches showed whatever the last click had been
                               rather than what the config said. Reloading on the app
                               changing and on the panel opening covers every way the
                               file gets edited underneath us. */
                            QtObject {
                                id: appRules
                                readonly property string app: HistoryModel.groupFilterLabel
                                property bool muted: false
                                property bool ignored: false
                                property bool neverExpires: false
                                property bool alwaysCollapsed: false

                                function refresh() {
                                    if (app === "") return
                                    muted = AppSettings.muted(app)
                                    ignored = AppSettings.ignored(app)
                                    neverExpires = AppSettings.neverExpires(app)
                                    alwaysCollapsed = AppSettings.alwaysCollapsed(app)
                                }
                                onAppChanged: refresh()
                            }

                            Connections {
                                target: HistoryModel
                                function onPanelOpenChanged() {
                                    if (HistoryModel.panelOpen) appRules.refresh()
                                }
                            }

                            /* Four outcomes, not four rule keys. Each one is still a
                               single key in glassosdrc — see AppSettings — so nothing
                               here is doing anything a config file cannot say, but the
                               panel asks the question in the form the user has, which
                               is "what should this app be allowed to do", not "what
                               should skip_display be set to".

                               Read back from the config on every open rather than held
                               in QML state: glassosdctl writes the same keys, and a
                               switch showing what this panel last did rather than what
                               the file says would be a lie the moment anyone used the
                               command line. */
                            SettingRow {
                                id: muteRow
                                title: i18n("Mute")
                                detail: locked ? i18n("Held on while this app is ignored")
                                               : i18n("No popup, but still kept in history")
                                locked: ignoreRow.checked
                                checked: appRules.muted
                                onToggled: {
                                    AppSettings.setMuted(appRules.app, !checked)
                                    appRules.refresh()
                                }
                            }

                            SettingRow {
                                id: ignoreRow
                                title: i18n("Ignore")
                                detail: i18n("Dropped entirely — no popup and no record")
                                checked: appRules.ignored
                                onToggled: {
                                    AppSettings.setIgnored(appRules.app, !checked)
                                    appRules.refresh()
                                }
                            }

                            SettingRow {
                                id: expireRow
                                title: i18n("Never expire")
                                detail: i18n("Popups stay on screen until you dismiss them")
                                checked: appRules.neverExpires
                                onToggled: {
                                    AppSettings.setNeverExpires(appRules.app, !checked)
                                    appRules.refresh()
                                }
                            }

                            SettingRow {
                                id: collapseRow
                                title: i18n("Always collapsed")
                                detail: i18n("This app's group opens folded in the centre")
                                checked: appRules.alwaysCollapsed
                                onToggled: {
                                    AppSettings.setAlwaysCollapsed(appRules.app, !checked)
                                    appRules.refresh()
                                }
                            }
                        }
                    }

                    // ---- grouped list -------------------------------------------
                    ListView {
                        id: list

                        /* Open at the newest entry rather than at the top of the
                           backlog. positionViewAtEnd alone runs before the delegates
                           have been sized, so it lands short on a long list; the
                           Timer re-runs it once layout has settled. */
                        function jumpToNewest() {
                            if (HistoryModel.newestFirst) positionViewAtBeginning()
                            else positionViewAtEnd()
                        }
                        Timer {
                            id: settle
                            interval: 30; repeat: false
                            onTriggered: list.jumpToNewest()
                        }
                        Connections {
                            target: HistoryModel
                            function onPanelOpenChanged() {
                                if (HistoryModel.panelOpen) { list.jumpToNewest(); settle.restart() }
                            }
                        }
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        spacing: 6
                        model: historyMirror

                        add: Transition {
                            ParallelAnimation {
                                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Math.max(0, Style.animIn); easing.type: Easing.OutCubic }
                                NumberAnimation { property: "scale"; from: 0.985; to: 1; duration: Math.max(0, Style.animIn); easing.type: Easing.OutCubic }
                            }
                        }
                        remove: Transition {
                            ParallelAnimation {
                                NumberAnimation { property: "opacity"; to: 0; duration: Math.max(0, Style.animOut); easing.type: Easing.InCubic }
                                NumberAnimation { property: "scale"; to: 0.985; duration: Math.max(0, Style.animOut); easing.type: Easing.InCubic }
                            }
                        }
                        displaced: Transition {
                            NumberAnimation { property: "y"; duration: Math.max(0, Style.animOut); easing.type: Easing.OutCubic }
                        }
                        addDisplaced: Transition {
                            NumberAnimation { property: "y"; duration: Math.max(0, Style.animIn); easing.type: Easing.OutCubic }
                        }
                        move: Transition {
                            NumberAnimation { property: "y"; duration: Math.max(0, Style.animOut); easing.type: Easing.OutCubic }
                        }
                        moveDisplaced: Transition {
                            NumberAnimation { property: "y"; duration: Math.max(0, Style.animOut); easing.type: Easing.OutCubic }
                        }

                        /* A list in a desktop panel, not a page on a phone: running
                           off the end and springing back reads as the list refusing
                           to go further rather than as having reached the bottom. */
                        boundsBehavior: Flickable.StopAtBounds
                        /* Touchpad flicks glide roughly twice as far as the defaults
                           (1500 / 2500) allow, which is much closer to what every
                           other scrolling surface on the desktop does. */
                        flickDeceleration: 900
                        maximumFlickVelocity: 6000

                        /* Mouse wheel, handled here rather than by Flickable.

                           Flickable turns one notch into a very short flick and then
                           decelerates it away almost immediately, and — the part that
                           actually makes it feel wrong — a second notch arriving
                           during that deceleration *replaces* the first instead of
                           adding to it. Spinning the wheel therefore moves the list
                           barely further than one notch does. Accumulating onto
                           scrollAnim.to fixes exactly that: each notch extends the
                           distance already being travelled.

                           Mouse only. A touchpad sends pixel deltas that Flickable
                           already tracks one-to-one with your fingers, and taking
                           that over would replace direct manipulation with an
                           animation chasing it. */
                        WheelHandler {
                            id: wheel
                            target: null
                            acceptedDevices: PointerDevice.Mouse
                            property real notch: 180   // px per detent, ~3 entries

                            onWheel: (event) => {
                                const maxY = Math.max(0, list.contentHeight - list.height)
                                if (maxY <= 0)
                                    return
                                const from = scrollAnim.running ? scrollAnim.to : list.contentY
                                const delta = event.angleDelta.y / 120 * wheel.notch
                                scrollAnim.to = Math.max(0, Math.min(maxY, from - delta))
                                scrollAnim.restart()
                            }
                        }
                        NumberAnimation {
                            id: scrollAnim
                            target: list
                            property: "contentY"
                            duration: 220
                            easing.type: Easing.OutCubic
                        }

                        /* Something to show how far down the backlog you are. Without
                           it a list that has stopped scrolling and a list that has
                           run out of entries look identical. */
                        Rectangle {
                            anchors.right: parent.right
                            anchors.rightMargin: 1
                            width: 4
                            radius: 2
                            color: Style.foregroundDim
                            visible: list.contentHeight > list.height
                            opacity: list.moving || scrollAnim.running ? 0.70 : 0.34
                            Behavior on opacity { NumberAnimation { duration: 250 } }

                            height: Math.max(24, list.height * (list.height / list.contentHeight))
                            /* Offset by contentY because a visual child of a
                               Flickable is parented to its contentItem, not to the
                               view — without this the indicator scrolls away with
                               the entries it is supposed to be tracking. */
                            y: list.contentY + (list.contentHeight <= list.height ? 0
                               : (list.contentY / (list.contentHeight - list.height))
                                 * (list.height - height))
                        }

                        /* Edge fades: the list says whether it continues past
                           what you can see.

                           The scroll indicator alone was not doing this job. It
                           is three pixels wide and sits at 0.18 until you touch
                           the list, so "there is more below" had to be inferred
                           from a mark you had to go looking for — and a group of
                           entries that happens to end flush at the bottom edge
                           looks exactly like the end of the list.

                           Both are offset by contentY for the same reason the
                           indicator is: a visual child of a Flickable belongs to
                           its contentItem, so without it they would scroll away
                           with the entries they are describing. */
                        Rectangle {
                            z: 5
                            width: list.width
                            height: Style.px(22)
                            y: list.contentY
                            visible: list.contentY > 1
                            opacity: visible ? 1 : 0
                            Behavior on opacity { NumberAnimation { duration: 140 } }
                            gradient: Gradient {
                                GradientStop { position: 0.0; color: Style.panelGlass }
                                GradientStop { position: 1.0; color: "transparent" }
                            }
                        }

                        Rectangle {
                            z: 5
                            width: list.width
                            height: Style.px(22)
                            y: list.contentY + list.height - height
                            visible: list.contentHeight - list.contentY - list.height > 1
                            opacity: visible ? 1 : 0
                            Behavior on opacity { NumberAnimation { duration: 140 } }
                            gradient: Gradient {
                                GradientStop { position: 0.0; color: "transparent" }
                                GradientStop { position: 1.0; color: Style.panelGlass }
                            }
                        }

                        delegate: Loader {
                            required property int index
                            required property var model
                            width: ListView.view.width
                            sourceComponent: model.isHeader ? groupHeader : entryCard

                            // ---- group header ----
                            Component {
                                id: groupHeader
                                Item {
                                    width: parent ? parent.width : 0
                                    height: 30

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 2
                                        spacing: 6

                                        // Chevron rotates to show collapse state
                                        Text {
                                            text: "▾"
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -1)
                                            rotation: model.collapsed ? -90 : 0
                                            Behavior on rotation {
                                                NumberAnimation { duration: 140; easing.type: Easing.OutCubic }
                                            }
                                        }

                                        /* The app's icon beside its name. A collapsed
                                           group is otherwise a bare word, and a column
                                           of bare words is far slower to scan than a
                                           column of icons — which is the whole point
                                           of collapsing in the first place. */
                                        Image {
                                            Layout.preferredWidth: 16
                                            Layout.preferredHeight: 16
                                            visible: model.headerIcon !== ""
                                            source: model.headerIcon
                                            sourceSize: Qt.size(48, 48)
                                            fillMode: Image.PreserveAspectFit
                                            smooth: true
                                            mipmap: true
                                        }

                                        Text {
                                            text: model.appName
                                            color: Style.foregroundMuted
                                            font: Style.panelFont("title", -2, Font.AllUppercase)
                                            elide: Text.ElideRight
                                        }

                                        Rectangle {
                                            Layout.preferredWidth: cnt.implicitWidth + 12
                                            Layout.preferredHeight: cnt.implicitHeight + 3
                                            radius: height / 2
                                            color: Qt.rgba(1, 1, 1, 0.10)
                                            Text {
                                                id: cnt
                                                anchors.centerIn: parent
                                                text: model.groupCount
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                            }
                                        }

                                        Item { Layout.fillWidth: true }

                                        /* Drills into the app, which is where its
                                           settings live. Reachable from the centre
                                           itself, not only from a live popup. */
                                        CardButton {
                                            icon: "settings"
                                            onActivated: HistoryModel.showGroup(model.groupKey, true)
                                        }

                                        CardButton {
                                            icon: "close"
                                            onActivated: HistoryModel.clearGroup(model.groupKey)
                                        }
                                    }

                                    MouseArea {
                                        anchors.fill: parent
                                        anchors.rightMargin: 62   // leave the gear and clear buttons clickable
                                        onClicked: HistoryModel.toggleGroup(model.groupKey)
                                    }
                                }
                            }

                            // ---- entry card ----
                            Component {
                                id: entryCard
                                Rectangle {
                                    width: parent ? parent.width : 0
                                    /* Style.padding, not a hardcoded 20. The
                                       entries were noticeably tighter than the
                                       popups showing the same notification, and
                                       got relatively tighter still as Scale went
                                       up, because the padding here never scaled
                                       with anything while the text did. */
                                    height: entryBody.implicitHeight + Style.padding * 2
                                    radius: Style.cardRadius - 2
                                    color: entryHover.containsMouse
                                           ? Style.entryCardHover : Style.entryCard
                                    border.color: Style.entryCardEdge
                                    border.width: 1
                                    Behavior on color { ColorAnimation { duration: 110 } }

                                    MouseArea {
                                        id: entryHover
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                                        onClicked: (mouse) => {
                                            if (mouse.button === Qt.MiddleButton) {
                                                HistoryModel.removeAt(index)
                                                return
                                            }
                                            /* Same gesture as a popup: open the thing
                                               the notification was about. For a live
                                               notification that is its default action;
                                               for one that has expired the sender is
                                               gone, so it falls back to launching the
                                               application. */
                                            HistoryModel.activateEntry(index)
                                            HistoryModel.panelOpen = false
                                        }
                                    }

                                    RowLayout {
                                        id: entryBody
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.verticalCenter: parent.verticalCenter
                                        anchors.leftMargin: Style.padding
                                        anchors.rightMargin: Math.round(Style.padding * 0.7)
                                        spacing: Math.round(Style.padding * 0.8)

                                        Image {
                                            Layout.preferredWidth: Style.notifyIconSize - 4
                                            Layout.preferredHeight: Style.notifyIconSize - 4
                                            Layout.alignment: Qt.AlignTop
                                            visible: model.iconSource !== ""
                                            source: model.iconSource
                                            sourceSize: Qt.size(78, 78)
                                            fillMode: Image.PreserveAspectFit
                                            smooth: true
                                            mipmap: true
                                        }

                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: 3

                                            /* Same two sizes the popup uses for
                                               the same two strings. They used to
                                               be a step smaller each, so the
                                               centre read as a cramped version of
                                               the notification rather than as the
                                               same notification. The centre is the
                                               surface you actually *read* — it has
                                               no business being the smaller of the
                                               two. */
                                            Text {
                                                Layout.fillWidth: true
                                                text: model.summary
                                                color: Style.foreground
                                                font: Style.panelFont("title", 0)
                                                elide: Text.ElideRight
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                visible: text !== ""
                                                text: model.body
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -1)
                                                wrapMode: Text.WordWrap
                                                maximumLineCount: Appearance.centreBodyLines
                                                elide: Text.ElideRight
                                            }
                                        }

                                        ColumnLayout {
                                            Layout.alignment: Qt.AlignTop
                                            spacing: 2

                                            Text {
                                                Layout.alignment: Qt.AlignRight
                                                text: model.when
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                            }

                                            /* How many times this exact message
                                               arrived. History keeps one row and
                                               counts, rather than a row each —
                                               without the count the collapse
                                               would be silent, and "it happened
                                               129 times" is the interesting part
                                               of a repeating warning. */
                                            Text {
                                                Layout.alignment: Qt.AlignRight
                                                visible: (model.repeatCount || 1) > 1
                                                text: "×" + model.repeatCount
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                            }

                                            CardButton {
                                                Layout.alignment: Qt.AlignRight
                                                opacity: entryHover.containsMouse ? 1 : 0
                                                Behavior on opacity { NumberAnimation { duration: 110 } }
                                                icon: "close"
                                                onActivated: HistoryModel.removeAt(index)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        visible: opacity > 0.001
                        opacity: list.count === 0 ? 1 : 0
                        transform: Translate { y: (1 - opacity) * 4 }
                        Behavior on opacity {
                            NumberAnimation {
                                duration: list.count === 0 ? Math.max(0, Style.animIn) : Math.max(0, Style.animOut)
                                easing.type: Easing.OutCubic
                            }
                        }
                        text: HistoryModel.groupFilter !== "" ? i18n("Nothing from this app") : i18n("No notifications")
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -1)
                        horizontalAlignment: Text.AlignHCenter
                    }

                    Item { Layout.fillHeight: list.count === 0 }
                }
            }
        }

        Component {
            id: backlightWidget
            // ---- brightness -----------------------------------------------
            Rectangle {
                property bool shown: SystemControls.brightnessAvailable
                implicitHeight: Style.hitTarget > 0 ? Math.max(Style.px(46), Style.hitTarget) : Style.px(46)
                radius: Style.settingsRadius >= 0 ? Style.settingsRadius : 12
                color: Style.entryCard

                SliderRow {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 12
                    iconName: "brightness"
                    minValue: 0.01
                    value: SystemControls.brightness
                    onMoved: (v) => SystemControls.setBrightness(v)
                }
            }
        }

        Component {
            id: buttonsWidget
            // ---- quick actions --------------------------------------------
            ButtonsGrid {
                property bool shown: ButtonsModel.count > 0
            }
        }

        readonly property var widgetComponents: ({
            "title": titleWidget,
            "mpris": mprisWidget,
            "volume": volumeWidget,
            "dnd": dndWidget,
            "search": searchWidget,
            "notifications": notificationsWidget,
            "backlight": backlightWidget,
            "buttons-grid": buttonsWidget
        })

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: Style.padding
            spacing: 10
            visible: win.pageProgress < 1
            opacity: 1 - win.pageProgress
            enabled: !win.configOpen
            transform: Translate {
                x: -win.pageProgress * 16
                y: (1 - win.reveal) * Style.animRise
            }

            /* Order and membership both come from the config. A name the
               build does not know is dropped by Appearance::reload with a
               warning, so widgetComponents never has to answer for one. */
            Repeater {
                model: Appearance.widgets

                delegate: Loader {
                    required property string modelData
                    /* Only the notification list grows; everything else is
                       as tall as it says it is. */
                    readonly property bool fills: modelData === "notifications"

                    Layout.fillWidth: true
                    Layout.fillHeight: fills
                    Layout.preferredHeight: fills ? 0 : (item ? item.implicitHeight : 0)
                    visible: item ? item.shown : false

                    sourceComponent: panel.widgetComponents[modelData] || null
                }
            }
        }

        NotifyConfigView {
            anchors.fill: parent
            anchors.margins: Style.padding
            visible: win.pageProgress > 0
            opacity: win.pageProgress
            enabled: win.configOpen
            transform: Translate {
                x: (1 - win.pageProgress) * 16
                y: (1 - win.reveal) * Style.animRise
            }
            onBackRequested: win.configOpen = false
        }

        /* The surface spans the screen; the panel's inner edge is the one
           facing the middle of it. */
        PanelResizeHandle {
            edge: Appearance.centreSide === 8 ? "left" : "right"
            panelWidth: win.panelWidth
            x: edge === "left" ? 0 : panel.width - width
            y: 0
            height: panel.height
            z: 100
            onWidthMoved: (w) => win.dragWidth = w
            onWidthCommitted: (configWidth) => win.commitPanelWidth(configWidth)
            onWidthCanceled: win.dragWidth = -1
        }
    }
}
