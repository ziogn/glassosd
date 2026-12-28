/*
    SPDX-FileCopyrightText: 2026 glassosd contributors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
import QtQuick
import QtQuick.Layouts
import org.glassosd.ui

/*
    The built-in notification settings view. It lives inside the notification
    centre so Configure never needs a browser or a separately installed UI.

    Left is one of eight categories; right shows that category's controls,
    key names and explanations. The first five write through NotifyConfig
    (the popup position and margins live in [Appearance]) and the theme
    category through ThemeConfig; NotifyConfig touches only its own keys in
    ~/.config/glassosdrc, ThemeConfig edits the selected custom theme file or
    AccentColor, and both read the file again before writing. Fonts live in
    FontConfig (~/.config/glassosd/fonts.json), independently of the theme.
    Application management lists applications and services from AppCatalog and
    edits each app's [Rule app-<id>] group through AppSettings, with the same
    controls and validation as the global rows.
*/
Item {
    id: view

    signal backRequested()

    property int categoryIndex: 0
    /* Application management drill-down: empty selectedApp shows the list. */
    property string selectedApp: ""
    property string selectedAppDetail: ""
    /* True between clicking the restart button and the daemon going away.
       The reset timer covers a systemctl that fails without taking glassosd
       down, so the button does not stay disabled forever. */
    property bool restarting: false
    readonly property var categories: [
        {
            label: i18n("Basic display"),
            items: [
                { key: "Language", title: i18n("Language"), kind: "enum",
                  restart: !NotifyConfig.languageSwitchLive,
                  detail: i18n("Language used by glassosd and the notification centre. Follow system uses the desktop locale; English and Simplified Chinese can be chosen explicitly."),
                  choices: ["system", "en", "zh_CN"] },
                { key: "Enabled", title: i18n("Enable notification popups"), kind: "bool",
                  detail: i18n("Whether to show notification popups. When disabled, notifications still go to the notification centre.") },
                { key: "Limit", title: i18n("Maximum popups on screen"), kind: "int", minimum: 0, unit: i18n("popups"),
                  detail: i18n("Number of notification popups shown on screen at once.") },
                { key: "HistoryLength", title: i18n("History entries to keep"), kind: "int", minimum: 1, unit: i18n("entries"),
                  detail: i18n("Number of history entries kept in the notification centre, at least 1; repeated notifications are folded into a single counted entry.") },
                { key: "NewestFirst", title: i18n("Newest history entries first"), kind: "bool",
                  detail: i18n("When on, the newest notifications appear at the top; when off, they appear at the bottom like a message thread.") },
                { key: "IndicateHidden", title: i18n("Show the \"N more\" hint"), kind: "bool",
                  detail: i18n("When the popup limit is reached, show +N to indicate how many notifications are hidden.") }
            ]
        },
        {
            label: i18n("Panel configuration"),
            items: [
                { key: "NotifyWidth", title: i18n("Panel width"), kind: "int", minimum: 240, maximum: 900, unit: i18n("px"), reset: true,
                  detail: i18n("Shared width of the notification popups and the notification centre, in pixels (240-900). Drag an inner panel border to resize, or use Reset to restore the default 380.") }
            ]
        },
        {
            label: i18n("Popups & timeouts"),
            items: [
                { key: "NotifyPosition", title: i18n("Popup position"), kind: "enum",
                  detail: i18n("Screen corner where notification popups appear. The margins below shift the stack away from that corner."),
                  choices: ["top-left", "top-centre", "top-right", "bottom-left", "bottom-centre", "bottom-right"] },
                { key: "NotifyMarginX", title: i18n("Horizontal margin"), kind: "int", minimum: 0, maximum: 2000, unit: i18n("px"),
                  detail: i18n("Distance from the left or right screen edge to the popup stack, in pixels (0–2000).") },
                { key: "NotifyMarginY", title: i18n("Vertical margin"), kind: "int", minimum: 0, maximum: 2000, unit: i18n("px"),
                  detail: i18n("Distance from the top or bottom screen edge to the popup stack, in pixels (0–2000).") },
                { key: "Timeout", title: i18n("Normal popup duration"), kind: "int", minimum: 0, unit: i18n("ms"),
                  detail: i18n("How long a normal notification popup stays on screen; 0 keeps it visible until dismissed manually. A timeout supplied by the notification takes precedence.") },
                { key: "TimeoutLow", title: i18n("Low priority duration"), kind: "int", minimum: 0, unit: i18n("ms"),
                  detail: i18n("How long a low-priority notification popup stays on screen; 0 keeps it visible until dismissed manually.") },
                { key: "TimeoutCritical", title: i18n("Critical popup duration"), kind: "int", minimum: 0, unit: i18n("ms"),
                  detail: i18n("How long a critical notification popup stays on screen; 0 keeps it visible until dismissed manually.") },
                { key: "HoverPause", title: i18n("Pause dismissal on hover"), kind: "bool",
                  detail: i18n("Keep the popup visible while the pointer is over it; the timer resumes when the pointer leaves.") },
                { key: "SnoozeMinutes", title: i18n("Snooze duration"), kind: "int", minimum: 0, unit: i18n("min"),
                  detail: i18n("How many minutes to wait before showing the notification again after clicking the snooze button on a popup.") }
            ]
        },
        {
            label: i18n("Grouping & idle"),
            items: [
                { key: "CoalesceThreshold", title: i18n("Notifications needed to merge"), kind: "int", minimum: 0, unit: i18n("entries"),
                  detail: i18n("How many notifications from the same app within the merge window are combined into a single card.") },
                { key: "CoalesceWindowMs", title: i18n("Merge window"), kind: "int", minimum: 0, unit: i18n("ms"),
                  detail: i18n("Length of the time window in which notifications from the same app are merged.") },
                { key: "AutoCollapseOver", title: i18n("Group size that auto-collapses"), kind: "int", minimum: 0, unit: i18n("entries"),
                  detail: i18n("Once a group reaches this many notifications, the notification centre folds it by default.") },
                { key: "IdleThresholdMs", title: i18n("Idle time before away"), kind: "int", minimum: 0, unit: i18n("ms"),
                  detail: i18n("After this long without input, glassosd considers you away.") },
                { key: "QuietWhileBusy", title: i18n("Hold notifications while busy"), kind: "bool",
                  detail: i18n("Defer notifications while an application requests that the screen stay on.") }
            ]
        },
        {
            label: i18n("Privacy & integration"),
            items: [
                { key: "JobProgress", title: i18n("Show file operation progress cards"), kind: "bool", restart: true,
                  detail: i18n("Show progress cards for KDE file copies, moves, extractions and similar operations, plus taskbar progress from browsers and Steam. The cards are read-only; pause and cancel in plasmashell.") },
                { key: "AppProgress", title: i18n("Show application taskbar progress cards"), kind: "bool", restart: true,
                  detail: i18n("Show progress cards for terminal operations such as apt, cargo and systemd that have no KDE job; requires JobProgress to be enabled first.") },
                { key: "LockscreenPrivacy", title: i18n("Notifications on the lock screen"), kind: "enum",
                  detail: i18n("How notifications appear when the screen is locked: show displays them in full, hide-content hides the summary and body, hide does not show them but keeps history. A privacy request made by the app itself always wins."),
                  choices: ["show", "hide-content", "hide"] },
                { key: "Portal", title: i18n("Handle portal notifications in glassosd"), kind: "bool", restart: true,
                  detail: i18n("Whether to handle notifications sent by sandboxed apps through xdg-desktop-portal directly; when off, they are forwarded to other notification daemons.") }
            ]
        },
        {
            label: i18n("Theme Configuration"),
            theme: true,
            items: []
        },
        {
            label: i18n("Font Configuration"),
            font: true,
            items: []
        },
        {
            label: i18n("Application management"),
            apps: true,
            items: []
        }
    ]
    readonly property var currentItems: categories[categoryIndex].items
    readonly property bool themeCategory: categories[categoryIndex].theme === true
    readonly property bool fontCategory: categories[categoryIndex].font === true
    readonly property bool appsCategory: categories[categoryIndex].apps === true
    property string fontRegionName: "panel"
    readonly property var fontRegionMap: fontRegionName === "popup" ? FontConfig.popup : FontConfig.panel

    readonly property var accentPresets: [
        "#3daee9", "#2ecc71", "#f1c40f", "#e67e22",
        "#e91e63", "#9b59b6", "#e74c3c"
    ]
    readonly property var weightChoices: [
        { value: 200, label: "extraLight" },
        { value: 300, label: "light" },
        { value: 400, label: "regular" },
        { value: 500, label: "medium" },
        { value: 700, label: "bold" },
        { value: 900, label: "heavy" }
    ]

    property string titleSizeError: ""
    property string titleSpacingError: ""
    property string bodySizeError: ""
    property string bodySpacingError: ""

    onFontRegionNameChanged: {
        titleSizeError = ""
        titleSpacingError = ""
        bodySizeError = ""
        bodySpacingError = ""
    }

    onCategoryIndexChanged: view.playContentSwitch(0)
    onSelectedAppChanged: {
        if (view.appsCategory)
            view.playContentSwitch(view.selectedApp !== "" ? 16 : -16)
    }

    readonly property string errorText: {
        const parts = []
        if (NotifyConfig.error !== "")
            parts.push(NotifyConfig.error)
        if (ThemeConfig.error !== "")
            parts.push(ThemeConfig.error)
        if (FontConfig.error !== "")
            parts.push(FontConfig.error)
        if (AppSettings.error !== "")
            parts.push(AppSettings.error)
        return parts.join("\n")
    }

    /* Per-app rows mirror the global settings where a rule-engine equivalent
       exists. The binding reads AppSettings.revision so rows re-read the rule
       group after every save. */
    readonly property var appItems: {
        const revision = AppSettings.revision
        const ignored = view.selectedApp !== ""
            && AppSettings.value(view.selectedApp, "Ignored") === true
        return [
            { key: "Enabled", title: i18n("Enable notification popups"), kind: "bool",
              locked: ignored,
              detail: ignored ? i18n("Held off while this app is ignored")
                              : i18n("Whether notifications from this app pop up on screen. When disabled, they still go to the notification centre.") },
            { key: "Ignored", title: i18n("Ignore this app"), kind: "bool",
              detail: i18n("Dropped entirely — no popup and no record in history.") },
            { key: "AlwaysCollapsed", title: i18n("Always collapsed"), kind: "bool",
              detail: i18n("This app's group opens folded in the notification centre.") },
            { key: "Timeout", title: i18n("Normal popup duration"), kind: "int", minimum: 0, unit: i18n("ms"),
              detail: i18n("How long a normal notification popup from this app stays on screen; 0 keeps it visible until dismissed manually.") },
            { key: "TimeoutLow", title: i18n("Low priority duration"), kind: "int", minimum: 0, unit: i18n("ms"),
              detail: i18n("How long a low-priority notification popup from this app stays on screen; 0 keeps it visible until dismissed manually.") },
            { key: "TimeoutCritical", title: i18n("Critical popup duration"), kind: "int", minimum: 0, unit: i18n("ms"),
              detail: i18n("How long a critical notification popup from this app stays on screen; 0 keeps it visible until dismissed manually.") },
            { key: "SnoozeMinutes", title: i18n("Snooze duration"), kind: "int", minimum: 0, unit: i18n("min"),
              detail: i18n("How many minutes to wait before showing a notification from this app again after clicking snooze.") }
        ]
    }

    /* Built-in defaults first, then the files found in the search path. A
       file configured by absolute path is still selected, but it is not
       listed here; currentThemeListed flags that for the warning row. */
    readonly property var themeChoices: {
        const out = [{
            name: "",
            title: i18n("Built-in default"),
            path: i18n("Don't load a theme file; use the built-in dark/light colours"),
            selected: ThemeConfig.currentTheme === ""
        }]
        const list = ThemeConfig.themes
        for (let i = 0; i < list.length; ++i) {
            const entry = list[i]
            out.push({
                name: entry.name,
                title: entry.title || entry.name,
                path: entry.path,
                selected: entry.selected === true
            })
        }
        return out
    }

    readonly property bool currentThemeListed: {
        if (ThemeConfig.currentTheme === "")
            return true
        const list = ThemeConfig.themes
        for (let i = 0; i < list.length; ++i) {
            if (list[i].selected === true)
                return true
        }
        return false
    }

    /* Setting cards. Themes with shadow.cards get an elevated GlassPanel (the
       soft theme's double outer shadow, the glass theme's translucent card);
       every other theme keeps the plain solid rectangle it always had. */
    component CardBackground: Item {
        id: background
        property color fillColor: Style.entryCard
        property color borderColor: Style.entryCardEdge
        property real cornerRadius: Style.settingsRadius >= 0
                                          ? Style.settingsRadius : Style.px(10)

        GlassPanel {
            visible: Style.cardShadowEnabled
            anchors.fill: parent
            shadow: true
            glass: Style.glassEnabled
            surfaceColor: Style.glassEnabled ? Style.cardBackground : background.fillColor
            edgeColor: Style.glassEnabled ? Style.glassEdge : background.borderColor
            radius: background.cornerRadius
        }
        Rectangle {
            visible: !Style.cardShadowEnabled
            anchors.fill: parent
            radius: background.cornerRadius
            color: background.fillColor
            border.color: background.borderColor
            border.width: 1
        }
    }

    /* A numeric field with an explicit unit. Invalid input is rejected before
       reaching the config file, the field returns to the stored value, and the
       reason stays under the control until the next valid edit. */
    component NumberField: Rectangle {
        id: field
        property string configKey: ""
        property int currentValue: 0
        property int minimum: 0
        property int maximum: 2147483647
        property string unit: ""
        signal numberCommitted(int value)
        signal validationFailed(string message)

        readonly property bool hasUnit: unit !== ""
        implicitWidth: Style.px(74) + (hasUnit ? unitText.implicitWidth + Style.px(8) : 0)
        implicitHeight: Style.px(32)
        radius: Style.px(8)
        color: Style.hasInputTokens
            ? Style.inputBackground
            : (numberInput.activeFocus ? Style.controlFillHover : Style.controlFill)
        border.color: numberInput.activeFocus
            ? Style.focusColor
            : (Style.hasInputTokens ? Style.inputEdge : Style.controlEdge)
        border.width: numberInput.activeFocus ? Style.focusWidth : 1
        Behavior on color { ColorAnimation { duration: 100 } }

        TextInput {
            id: numberInput
            anchors.left: parent.left
            anchors.leftMargin: Style.px(8)
            anchors.right: unitText.visible ? unitText.left : parent.right
            anchors.rightMargin: unitText.visible ? Style.px(5) : Style.px(8)
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            horizontalAlignment: TextInput.AlignRight
            verticalAlignment: TextInput.AlignVCenter
            color: Style.foreground
            selectionColor: Style.accent
            selectedTextColor: Style.onAccent
            font: Style.panelFont("body", -1)
            inputMethodHints: Qt.ImhDigitsOnly
            selectByMouse: true
            activeFocusOnTab: true
            onEditingFinished: field.commit()
        }

        Text {
            id: unitText
            visible: field.hasUnit
            anchors.right: parent.right
            anchors.rightMargin: Style.px(8)
            anchors.verticalCenter: parent.verticalCenter
            text: field.unit
            color: Style.foregroundDim
            font: Style.panelFont("body", -3)
        }

        onCurrentValueChanged: {
            if (!numberInput.activeFocus)
                numberInput.text = String(currentValue)
        }

        Component.onCompleted: numberInput.text = String(currentValue)

        function resetText() {
            numberInput.text = String(currentValue)
        }

        function commit() {
            const raw = numberInput.text.trim()
            if (raw === String(currentValue)) {
                numberInput.text = String(currentValue)
                return
            }
            if (!/^[0-9]+$/.test(raw)) {
                validationFailed(i18n("Please enter a non-negative whole number"))
                numberInput.text = String(currentValue)
                return
            }
            const value = Number(raw)
            if (!Number.isSafeInteger(value) || value > 2147483647) {
                validationFailed(i18n("Value is too large"))
                numberInput.text = String(currentValue)
                return
            }
            if (value < minimum) {
                validationFailed(minimum > 0 ? i18n("Must not be less than %1", minimum) : i18n("Must not be less than 0"))
                numberInput.text = String(currentValue)
                return
            }
            if (value > maximum) {
                validationFailed(i18n("Must not be more than %1", maximum))
                numberInput.text = String(currentValue)
                return
            }
            numberInput.text = String(value)
            numberCommitted(value)
        }
    }

    /* One setting: title and key on the left, the control on the right for
       booleans and numbers; enum choices sit below the explanation. */
    component SettingRow: Item {
        id: row
        property var setting: ({ key: "", title: "", detail: "", kind: "bool", minimum: 0, maximum: 2147483647, unit: "", choices: [], restart: false })
        /* Non-empty switches the row from the global NotifyConfig keys to
           that application's AppSettings rule group. */
        property string appName: ""
        property bool locked: false
        property string errorText: ""

        readonly property string fieldKey: setting.key
        readonly property bool perApp: appName !== ""
        readonly property var current: {
            if (perApp) {
                const revision = AppSettings.revision
                return AppSettings.value(appName, fieldKey)
            }
            return NotifyConfig.values[fieldKey]
        }

        implicitHeight: Math.max(rowContent.implicitHeight + Style.px(20),
                                 Style.hitTarget > 0 ? Style.hitTarget : 0)
        /* Themes that declare shadow.cards get a real elevated card (the
           soft theme's double outer shadow, the glass theme's translucent
           card); every other theme keeps the exact solid row from before. */
        CardBackground { anchors.fill: parent }

        function commitValue(next) {
            /* NotifyConfig writes the key and reports failures through its
               error property; values is replaced only after the read-back
               succeeds, so controls keep the old value on a failed write. */
            errorText = ""
            let saved = false
            if (perApp) {
                saved = AppSettings.setAppValue(appName, fieldKey, next)
                if (!saved)
                    errorText = AppSettings.error
            } else {
                saved = NotifyConfig.setValue(fieldKey, next)
            }
            if (saved && (fieldKey === "NotifyPosition" || fieldKey === "NotifyMarginX"
                          || fieldKey === "NotifyMarginY" || fieldKey === "NotifyWidth"))
                Appearance.reload()
            return saved
        }

        function choiceLabel(value) {
            if (value === "system")
                return i18n("system · Follow system")
            if (value === "en")
                return i18n("en · English")
            if (value === "zh_CN")
                return i18n("zh_CN · Simplified Chinese")
            if (value === "show")
                return i18n("show · Show in full")
            if (value === "hide-content")
                return i18n("hide-content · Hide content")
            if (value === "hide")
                return i18n("hide · Hide completely")
            if (value === "top-left")
                return i18n("top-left · Top left")
            if (value === "top-centre")
                return i18n("top-centre · Top centre")
            if (value === "top-right")
                return i18n("top-right · Top right")
            if (value === "bottom-left")
                return i18n("bottom-left · Bottom left")
            if (value === "bottom-centre")
                return i18n("bottom-centre · Bottom centre")
            if (value === "bottom-right")
                return i18n("bottom-right · Bottom right")
            return value
        }

        ColumnLayout {
            id: rowContent
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.margins: Style.px(10)
            spacing: Style.px(5)

            RowLayout {
                Layout.fillWidth: true
                spacing: Style.px(8)

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignTop
                    spacing: Style.px(2)

                    Text {
                        Layout.fillWidth: true
                        text: row.setting.title
                        color: Style.foreground
                        font: Style.panelFont("title", -1)
                        wrapMode: Text.WordWrap
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Style.px(6)

                        Text {
                            Layout.fillWidth: true
                            text: row.fieldKey
                            color: Style.foregroundDim
                            font: Style.panelFont("body", -3)
                            elide: Text.ElideRight
                        }

                        Rectangle {
                            visible: row.setting.restart === true
                            implicitWidth: restartLabel.implicitWidth + Style.px(10)
                            implicitHeight: restartLabel.implicitHeight + Style.px(4)
                            radius: height / 2
                            color: Qt.rgba(Style.accent.r, Style.accent.g, Style.accent.b, 0.16)
                            border.color: Qt.rgba(Style.accent.r, Style.accent.g, Style.accent.b, 0.45)
                            border.width: 1

                            Text {
                                id: restartLabel
                                anchors.centerIn: parent
                                text: i18n("Restart required")
                                color: Style.accent
                                font: Style.panelFont("body", -4)
                            }
                        }
                    }
                }

                Toggle {
                    visible: row.setting.kind === "bool"
                    enabled: !row.locked
                    Layout.alignment: Qt.AlignTop | Qt.AlignRight
                    checked: row.setting.kind === "bool" && row.locked ? false : (row.setting.kind === "bool" && row.current === true)
                    onToggled: row.commitValue(!checked)
                }

                NumberField {
                    id: numberField
                    visible: row.setting.kind === "int"
                    Layout.alignment: Qt.AlignTop | Qt.AlignRight
                    configKey: row.fieldKey
                    currentValue: row.setting.kind === "int" ? Number(row.current) : 0
                    minimum: row.setting.kind === "int" ? row.setting.minimum : 0
                    maximum: row.setting.kind === "int" && row.setting.maximum !== undefined ? Number(row.setting.maximum) : 2147483647
                    unit: row.setting.kind === "int" ? row.setting.unit : ""
                    onNumberCommitted: (value) => {
                        if (!row.commitValue(value))
                            numberField.resetText()
                    }
                    onValidationFailed: (message) => row.errorText = message
                }
            }

            Text {
                Layout.fillWidth: true
                text: row.setting.detail
                color: Style.foregroundDim
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
            }

            RowLayout {
                visible: row.setting.kind === "int" && row.setting.reset === true && !row.perApp
                Layout.fillWidth: true
                spacing: Style.px(6)

                Item { Layout.fillWidth: true }

                PanelButton {
                    label: i18n("Reset")
                    onActivated: {
                        if (row.commitValue(NotifyConfig.defaultValue(row.fieldKey)))
                            numberField.resetText()
                    }
                }
            }

            ColumnLayout {
                visible: row.setting.kind === "enum"
                Layout.fillWidth: true
                spacing: Style.px(4)

                Repeater {
                    model: row.setting.kind === "enum" ? row.setting.choices : []
                    delegate: Rectangle {
                        id: option
                        required property string modelData
                        readonly property bool selected: row.current === modelData

                        Layout.fillWidth: true
                        implicitHeight: optionText.implicitHeight + Style.px(12)
                        radius: Style.buttonRadius >= 0 ? Style.buttonRadius : Style.px(8)
                        color: selected ? Style.controlFill
                                        : (optionHover.containsMouse ? Style.controlFillHover : "transparent")
                        border.color: selected ? Style.focusColor : Style.controlEdge
                        border.width: 1
                        Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                        Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                        Rectangle {
                            id: radio
                            anchors.left: parent.left
                            anchors.leftMargin: Style.px(8)
                            anchors.verticalCenter: parent.verticalCenter
                            width: Style.px(14)
                            height: width
                            radius: width / 2
                            color: "transparent"
                            border.color: option.selected ? Style.focusColor : Style.foregroundDim
                            border.width: 1.5
                            Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                            Rectangle {
                                anchors.centerIn: parent
                                width: Style.px(6)
                                height: width
                                radius: width / 2
                                color: Style.accent
                                visible: opacity > 0.001
                                opacity: option.selected ? 1 : 0
                                scale: option.selected ? 1 : 0.5
                                Behavior on opacity { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                            }
                        }

                        Text {
                            id: optionText
                            anchors.left: radio.right
                            anchors.leftMargin: Style.px(8)
                            anchors.right: parent.right
                            anchors.rightMargin: Style.px(8)
                            anchors.verticalCenter: parent.verticalCenter
                            text: row.choiceLabel(option.modelData)
                            color: Style.foreground
                            font: Style.panelFont("body", -2)
                            wrapMode: Text.WordWrap
                        }

                        MouseArea {
                            id: optionHover
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: row.commitValue(option.modelData)
                        }
                    }
                }
            }

            Text {
                readonly property bool shown: row.errorText !== ""
                property real reveal: shown ? 1 : 0
                Layout.fillWidth: true
                visible: shown || reveal > 0.001
                opacity: reveal
                Layout.preferredHeight: implicitHeight * reveal
                clip: true
                text: row.errorText
                color: Style.critical
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
                Behavior on reveal {
                    NumberAnimation {
                        duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                         : Math.max(0, Math.min(180, Style.animOut))
                        easing.type: shown ? Easing.OutCubic : Easing.InCubic
                    }
                }
            }
        }
    }

    /* A hex colour input for AccentColor. Format errors stay under the
       control; a failed save is reported by ThemeConfig.error at the top. */
    component HexColorField: Rectangle {
        id: field
        property string currentValue: "#3daee9"
        property string errorText: ""
        signal colorCommitted(string value)

        implicitWidth: Style.px(98)
        implicitHeight: Style.px(32)
        radius: Style.px(8)
        color: Style.hasInputTokens
            ? Style.inputBackground
            : (colorInput.activeFocus ? Style.controlFillHover : Style.controlFill)
        border.color: colorInput.activeFocus
            ? Style.focusColor
            : (Style.hasInputTokens ? Style.inputEdge : Style.controlEdge)
        border.width: colorInput.activeFocus ? Style.focusWidth : 1
        Behavior on color { ColorAnimation { duration: 100 } }

        function resetText() {
            colorInput.text = currentValue
        }

        function commit() {
            const raw = colorInput.text.trim()
            if (!/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(raw)) {
                errorText = i18n("Please enter a colour in #rgb or #rrggbb format")
                colorInput.text = currentValue
                return
            }
            errorText = ""
            colorCommitted(raw)
        }

        onCurrentValueChanged: {
            if (!colorInput.activeFocus)
                colorInput.text = currentValue
        }

        Component.onCompleted: colorInput.text = currentValue

        TextInput {
            id: colorInput
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.leftMargin: Style.px(8)
            anchors.rightMargin: Style.px(8)
            verticalAlignment: TextInput.AlignVCenter
            color: Style.foreground
            selectionColor: Style.accent
            selectedTextColor: Style.onAccent
            font: Style.panelFont("body", -1)
            inputMethodHints: Qt.ImhNoPredictiveText
            maximumLength: 7
            selectByMouse: true
            onEditingFinished: field.commit()
            Keys.onReturnPressed: field.commit()
            Keys.onEnterPressed: field.commit()
        }
    }

    /* One component style key from the selected theme file. Format errors are
       rejected locally and a failed save resets the text to the stored value;
       the theme file is reloaded so Style.qml repaints immediately. */
    component StyleField: Item {
        id: field
        property string styleKey: ""
        property string title: ""
        property string detail: ""
        property string kind: "color"
        property real minimum: 0
        property real maximum: 0
        property string unit: ""
        property string placeholder: ""
        property string errorText: ""

        readonly property string currentValue: {
            const map = ThemeConfig.styleValues
            return map[styleKey] !== undefined ? String(map[styleKey]) : ""
        }
        readonly property bool editable: ThemeConfig.styleEditable
        readonly property int maximumLength: kind === "color" ? 64 : (kind === "number" ? 12 : 128)
        implicitHeight: styleContent.implicitHeight + Style.px(20)
        opacity: editable ? 1.0 : 0.65

        CardBackground { anchors.fill: parent }

        function validColor(raw) {
            if (/^@\S+$/.test(raw))
                return true
            if (/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(raw))
                return true
            return /^rgba?\(\s*[0-9]+(?:\.[0-9]+)?\s*,\s*[0-9]+(?:\.[0-9]+)?\s*,\s*[0-9]+(?:\.[0-9]+)?\s*(?:,\s*[0-9]+(?:\.[0-9]+)?\s*)?\)$/i.test(raw)
        }

        function commit() {
            if (!editable)
                return
            const raw = styleInput.text.trim()
            if (raw === currentValue) {
                styleInput.text = currentValue
                return
            }
            let message = ""
            if (kind === "color") {
                if (!validColor(raw))
                    message = i18n("Please enter a colour such as #rrggbb or rgba(r, g, b, a)")
            } else if (kind === "number") {
                const value = Number(raw)
                if (!/^[0-9]+(?:\.[0-9]+)?$/.test(raw) || !Number.isFinite(value))
                    message = i18n("Please enter a number")
                else if (value < minimum || value > maximum)
                    message = i18n("Must be between %1 and %2", minimum, maximum)
            } else {
                if (raw === "")
                    message = i18n("Must not be empty")
                else if (raw.indexOf("\n") >= 0 || raw.indexOf("\r") >= 0)
                    message = i18n("Must not contain line breaks")
            }
            if (message !== "") {
                errorText = message
                styleInput.text = currentValue
                return
            }
            if (!ThemeConfig.setStyleValue(styleKey, raw)) {
                errorText = ThemeConfig.error !== "" ? ThemeConfig.error : i18n("Could not save %1", styleKey)
                styleInput.text = currentValue
                return
            }
            errorText = ""
            Theme.reload()
            styleInput.text = currentValue
        }

        onCurrentValueChanged: {
            if (!styleInput.activeFocus)
                styleInput.text = currentValue
        }

        Component.onCompleted: styleInput.text = currentValue

        ColumnLayout {
            id: styleContent
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Style.px(10)
            spacing: Style.px(5)

            ColumnLayout {
                Layout.fillWidth: true
                spacing: Style.px(8)

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Style.px(2)

                    Text {
                        Layout.fillWidth: true
                        text: field.title
                        color: Style.foreground
                        font: Style.panelFont("title", -1)
                        wrapMode: Text.WordWrap
                    }

                    Text {
                        Layout.fillWidth: true
                        text: field.styleKey
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -3)
                        elide: Text.ElideRight
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: Style.px(32)
                    radius: Style.px(8)
                    color: Style.hasInputTokens
                        ? Style.inputBackground
                        : (styleInput.activeFocus ? Style.controlFillHover : Style.controlFill)
                    border.color: styleInput.activeFocus
                        ? Style.focusColor
                        : (Style.hasInputTokens ? Style.inputEdge : Style.controlEdge)
                    border.width: styleInput.activeFocus ? Style.focusWidth : 1
                    Behavior on color { ColorAnimation { duration: 100 } }

                    Text {
                        id: stylePlaceholder
                        visible: styleInput.text.length === 0 && field.placeholder !== ""
                        anchors.left: parent.left
                        anchors.leftMargin: Style.px(8)
                        anchors.right: styleUnit.visible ? styleUnit.left : parent.right
                        anchors.rightMargin: styleUnit.visible ? Style.px(5) : Style.px(8)
                        anchors.verticalCenter: parent.verticalCenter
                        text: field.placeholder
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -1)
                        elide: Text.ElideRight
                    }

                    TextInput {
                        id: styleInput
                        enabled: field.editable
                        anchors.left: parent.left
                        anchors.leftMargin: Style.px(8)
                        anchors.right: styleUnit.visible ? styleUnit.left : parent.right
                        anchors.rightMargin: styleUnit.visible ? Style.px(5) : Style.px(8)
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        horizontalAlignment: field.kind === "number" ? TextInput.AlignRight : TextInput.AlignLeft
                        verticalAlignment: TextInput.AlignVCenter
                        color: Style.foreground
                        selectionColor: Style.accent
                        selectedTextColor: Style.onAccent
                        font: Style.panelFont("body", -1)
                        inputMethodHints: field.kind === "number" ? Qt.ImhFormattedNumbersOnly : Qt.ImhNoPredictiveText
                        maximumLength: field.maximumLength
                        selectByMouse: true
                        clip: true
                        onEditingFinished: field.commit()
                        Keys.onReturnPressed: field.commit()
                        Keys.onEnterPressed: field.commit()
                    }

                    Text {
                        id: styleUnit
                        visible: field.unit !== ""
                        anchors.right: parent.right
                        anchors.rightMargin: Style.px(8)
                        anchors.verticalCenter: parent.verticalCenter
                        text: field.unit
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -3)
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                text: field.detail
                color: Style.foregroundDim
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
            }

            Text {
                readonly property bool shown: field.errorText !== ""
                property real reveal: shown ? 1 : 0
                Layout.fillWidth: true
                visible: shown || reveal > 0.001
                opacity: reveal
                Layout.preferredHeight: implicitHeight * reveal
                clip: true
                text: field.errorText
                color: Style.critical
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
                Behavior on reveal {
                    NumberAnimation {
                        duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                         : Math.max(0, Math.min(180, Style.animOut))
                        easing.type: shown ? Easing.OutCubic : Easing.InCubic
                    }
                }
            }
        }
    }

    /* Small focusable button for font rows (reorder and remove). */
    component FontMiniButton: Rectangle {
        id: root
        property string label: ""
        property string accessibleName: ""
        signal activated()

        implicitWidth: Math.max(Style.px(24), labelText.implicitWidth + Style.px(12))
        implicitHeight: Style.px(24)
        radius: Style.buttonRadius >= 0 ? Style.buttonRadius : Style.px(6)
        opacity: root.enabled ? 1.0 : 0.4
        color: hover.pressed && root.enabled ? Style.controlFillActive
               : (hover.containsMouse && root.enabled ? Style.controlFillHover : Style.controlFill)
        border.color: root.activeFocus ? Style.focusColor : Style.controlEdge
        border.width: root.activeFocus ? Style.focusWidth : 1
        activeFocusOnTab: true
        Keys.onSpacePressed: if (root.enabled) root.activated()
        Keys.onReturnPressed: if (root.enabled) root.activated()
        Keys.onEnterPressed: if (root.enabled) root.activated()
        Accessible.name: root.accessibleName !== "" ? root.accessibleName : root.label
        Accessible.role: Accessible.Button

        Text {
            id: labelText
            anchors.centerIn: parent
            text: root.label
            color: Style.foreground
            font: Style.panelFont("body", -2)
        }

        MouseArea {
            id: hover
            anchors.fill: parent
            hoverEnabled: true
            enabled: root.enabled
            onPressed: root.forceActiveFocus()
            onClicked: root.activated()
        }
    }

    /* Decimal field for letter spacing (-0.5 to 2 em). Invalid input is
       rejected locally, the old value is restored and the hint stays read-
       able under the field until the next valid edit. */
    component FontDecimalField: Rectangle {
        id: field
        property real currentValue: 1
        property real minimum: -0.5
        property real maximum: 2
        property string unit: "em"
        signal valueCommitted(real value)
        signal validationFailed(string message)

        readonly property bool hasUnit: unit !== ""
        implicitWidth: Style.px(78) + (hasUnit ? unitText.implicitWidth + Style.px(8) : 0)
        implicitHeight: Style.px(32)
        radius: Style.px(8)
        color: Style.hasInputTokens
               ? Style.inputBackground
               : (decimalInput.activeFocus ? Style.controlFillHover : Style.controlFill)
        border.color: decimalInput.activeFocus
                      ? Style.focusColor
                      : (Style.hasInputTokens ? Style.inputEdge : Style.controlEdge)
        border.width: decimalInput.activeFocus ? Style.focusWidth : 1
        Behavior on color { ColorAnimation { duration: 100 } }

        function displayValue() {
            return String(Number(currentValue))
        }

        function resetText() {
            decimalInput.text = displayValue()
        }

        onCurrentValueChanged: {
            if (!decimalInput.activeFocus)
                resetText()
        }

        Component.onCompleted: resetText()

        function commit() {
            const raw = decimalInput.text.trim()
            if (raw === displayValue()) {
                resetText()
                return
            }
            if (!/^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)$/.test(raw)) {
                validationFailed(i18n("Please enter a number"))
                resetText()
                return
            }
            const value = Number(raw)
            if (!Number.isFinite(value) || value < minimum || value > maximum) {
                validationFailed(i18n("Must be between %1 and %2", minimum, maximum))
                resetText()
                return
            }
            decimalInput.text = String(value)
            valueCommitted(value)
        }

        TextInput {
            id: decimalInput
            anchors.left: parent.left
            anchors.leftMargin: Style.px(8)
            anchors.right: unitText.visible ? unitText.left : parent.right
            anchors.rightMargin: unitText.visible ? Style.px(5) : Style.px(8)
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            horizontalAlignment: TextInput.AlignRight
            verticalAlignment: TextInput.AlignVCenter
            color: Style.foreground
            selectionColor: Style.accent
            selectedTextColor: Style.onAccent
            font: Style.panelFont("body", -1)
            inputMethodHints: Qt.ImhFormattedNumbersOnly
            selectByMouse: true
            activeFocusOnTab: true
            onEditingFinished: field.commit()
            Keys.onReturnPressed: field.commit()
            Keys.onEnterPressed: field.commit()
        }

        Text {
            id: unitText
            visible: field.hasUnit
            anchors.right: parent.right
            anchors.rightMargin: Style.px(8)
            anchors.verticalCenter: parent.verticalCenter
            text: field.unit
            color: Style.foregroundDim
            font: Style.panelFont("body", -3)
        }
    }

    /* Main + fallback fonts for one role of one region. When the region
       shares fonts the caller always passes role "title"; FontConfig mirrors
       it to body. The picker is inline (no QtQuick.Controls) and fully
       keyboard reachable: search box, font list and every row action. */
    component FontFamilyEditor: Item {
        id: editor
        property string region: "panel"
        property string role: "title"
        property string heading: ""
        property string pickerTarget: ""
        property string searchText: ""
        property bool dragging: false

        readonly property var fontMap: region === "popup" ? FontConfig.popup : FontConfig.panel
        readonly property string mainFamily: role === "title" ? (fontMap.titleMain || "") : (fontMap.bodyMain || "")
        readonly property var fallbacks: role === "title" ? (fontMap.titleFallbacks || []) : (fontMap.bodyFallbacks || [])
        readonly property string mainDisplay: {
            if (mainFamily === "") {
                const system = FontConfig.systemFontFamily()
                return system !== "" ? i18n("System default (%1)", system) : i18n("System default")
            }
            if (FontConfig.familyAvailable(mainFamily))
                return mainFamily
            return mainFamily + " — " + i18n("Unavailable")
        }
        readonly property var filteredFonts: {
            const query = searchText.trim().toLowerCase()
            const installed = FontConfig.installedFonts
            const out = []
            for (let i = 0; i < installed.length; ++i) {
                const family = installed[i]
                if (query === "" || family.toLowerCase().indexOf(query) >= 0)
                    out.push(family)
            }
            return out
        }

        implicitHeight: editorContent.implicitHeight
        onRegionChanged: pickerTarget = ""
        onRoleChanged: pickerTarget = ""

        function openPicker(target) {
            if (pickerTarget === target) {
                pickerTarget = ""
                return
            }
            pickerTarget = target
            searchText = ""
            searchInput.text = ""
            fontList.currentIndex = -1
            Qt.callLater(function() { searchInput.forceActiveFocus() })
        }

        function chooseFamily(family) {
            if (pickerTarget === "main") {
                if (FontConfig.setMainFont(editor.region, editor.role, family))
                    pickerTarget = ""
            } else if (pickerTarget === "fallback") {
                if (editor.fallbacks.indexOf(family) >= 0)
                    return
                FontConfig.addFallbackFont(editor.region, editor.role, family)
            }
        }

        function clearFallbacks() {
            const count = editor.fallbacks.length
            for (let i = 0; i < count; ++i) {
                const item = fallbackRepeater.itemAt(i)
                if (item)
                    item.beginRemoval()
            }
        }

        ColumnLayout {
            id: editorContent
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            spacing: Style.px(6)

            Text {
                visible: editor.heading !== ""
                Layout.fillWidth: true
                text: editor.heading
                color: Style.foreground
                font: Style.panelFont("title", -1)
                wrapMode: Text.WordWrap
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: Style.px(6)

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Style.px(1)

                    Text {
                        Layout.fillWidth: true
                        text: i18n("Main font")
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -3)
                    }

                    Text {
                        Layout.fillWidth: true
                        text: editor.mainDisplay
                        color: Style.foreground
                        font: Style.panelFont("body", -2)
                        wrapMode: Text.WordWrap
                    }
                }

                PanelButton {
                    Layout.alignment: Qt.AlignVCenter
                    label: i18n("Change")
                    accented: editor.pickerTarget === "main"
                    onActivated: editor.openPicker("main")
                }

                PanelButton {
                    Layout.alignment: Qt.AlignVCenter
                    label: i18n("System default")
                    enabled: editor.mainFamily !== ""
                    onActivated: {
                        editor.pickerTarget = ""
                        FontConfig.setMainFont(editor.region, editor.role, "")
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: Style.px(6)

                Text {
                    Layout.fillWidth: true
                    text: i18n("Fallback fonts")
                    color: Style.foregroundDim
                    font: Style.panelFont("body", -3)
                }

                PanelButton {
                    label: i18n("Add fallback")
                    accented: editor.pickerTarget === "fallback"
                    onActivated: editor.openPicker("fallback")
                }

                PanelButton {
                    label: i18n("Clear all")
                    enabled: editor.fallbacks.length > 0
                    onActivated: editor.clearFallbacks()
                }
            }

            Text {
                readonly property bool shown: editor.fallbacks.length === 0
                property real reveal: shown ? 1 : 0
                Layout.fillWidth: true
                visible: shown || reveal > 0.001
                opacity: reveal
                Layout.preferredHeight: implicitHeight * reveal
                clip: true
                text: i18n("No fallback fonts. Missing glyphs use the system default font.")
                color: Style.foregroundDim
                font: Style.panelFont("body", -3)
                wrapMode: Text.WordWrap
                Behavior on reveal {
                    NumberAnimation {
                        duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                         : Math.max(0, Math.min(180, Style.animOut))
                        easing.type: shown ? Easing.OutCubic : Easing.InCubic
                    }
                }
            }

            Column {
                id: fallbackColumn
                Layout.fillWidth: true
                spacing: Style.px(4)
                visible: editor.fallbacks.length > 0

                Repeater {
                    id: fallbackRepeater
                    model: editor.fallbacks
                    delegate: Rectangle {
                        id: fallbackRow
                        required property string modelData
                        required property int index
                        readonly property bool available: FontConfig.familyAvailable(modelData)
                        property bool removing: false
                        property real appear: 0

                        function beginRemoval() {
                            if (removing)
                                return
                            removing = true
                            removeTimer.restart()
                        }

                        function removeRow() {
                            const at = editor.fallbacks.indexOf(fallbackRow.modelData)
                            if (at >= 0 && !FontConfig.removeFallbackFont(editor.region, editor.role, at)) {
                                fallbackRow.removing = false
                                fallbackRow.appear = 1
                            }
                        }

                        Component.onCompleted: appear = 1
                        width: fallbackColumn.width
                        height: Style.px(34) * opacity
                        visible: opacity > 0.001
                        clip: true
                        opacity: removing ? 0 : appear
                        enabled: !removing
                        radius: Style.px(6)
                        color: Style.controlFill
                        border.color: Style.controlEdge
                        border.width: 1
                        Behavior on opacity {
                            NumberAnimation {
                                duration: fallbackRow.removing ? Math.max(0, Style.animOut)
                                                              : Math.max(0, Style.animIn)
                                easing.type: fallbackRow.removing ? Easing.InCubic : Easing.OutCubic
                            }
                        }

                        Timer {
                            id: removeTimer
                            interval: Math.max(0, Style.animOut) + 16
                            onTriggered: fallbackRow.removeRow()
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Style.px(4)
                            anchors.rightMargin: Style.px(4)
                            spacing: Style.px(3)

                            Rectangle {
                                Layout.preferredWidth: Style.px(20)
                                Layout.fillHeight: true
                                radius: Style.px(4)
                                color: dragArea.containsMouse ? Style.controlFillHover : "transparent"
                                Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                Text {
                                    anchors.centerIn: parent
                                    text: "≡"
                                    color: Style.foregroundDim
                                    font: Style.panelFont("body", -1)
                                }

                                MouseArea {
                                    id: dragArea
                                    anchors.fill: parent
                                    enabled: !fallbackRow.removing
                                    hoverEnabled: true
                                    cursorShape: Qt.SizeVerCursor
                                    preventStealing: true
                                    property real pressY: 0
                                    property real baseY: 0
                                    property bool moved: false
                                    onPressed: (mouse) => {
                                        const point = mapToItem(fallbackColumn, mouse.x, mouse.y)
                                        pressY = point.y
                                        baseY = fallbackRow.y
                                        moved = false
                                        editor.dragging = true
                                    }
                                    onPositionChanged: (mouse) => {
                                        if (!pressed)
                                            return
                                        const point = mapToItem(fallbackColumn, mouse.x, mouse.y)
                                        const dy = point.y - pressY
                                        if (Math.abs(dy) > Style.px(4))
                                            moved = true
                                        if (moved)
                                            fallbackRow.y = Math.max(0, baseY + dy)
                                    }
                                    onReleased: {
                                        editor.dragging = false
                                        if (moved) {
                                            const step = fallbackRow.height + fallbackColumn.spacing
                                            const delta = Math.round((fallbackRow.y - baseY) / step)
                                            const target = Math.max(0, Math.min(editor.fallbacks.length - 1, fallbackRow.index + delta))
                                            const from = fallbackRow.index
                                            fallbackRow.y = baseY
                                            if (target !== from)
                                                FontConfig.moveFallbackFont(editor.region, editor.role, from, target)
                                        }
                                        fallbackRow.y = baseY
                                    }
                                    onCanceled: {
                                        editor.dragging = false
                                        fallbackRow.y = baseY
                                    }
                                }
                            }

                            Text {
                                Layout.fillWidth: true
                                text: fallbackRow.modelData
                                color: Style.foreground
                                font: Style.panelFont("body", -2)
                                elide: Text.ElideRight
                            }

                            Text {
                                visible: !fallbackRow.available
                                text: i18n("Unavailable")
                                color: Style.critical
                                font: Style.panelFont("body", -3)
                            }

                            FontMiniButton {
                                label: "↑"
                                accessibleName: i18n("Move %1 up", fallbackRow.modelData)
                                enabled: !fallbackRow.removing && fallbackRow.index > 0
                                onActivated: FontConfig.moveFallbackFont(editor.region, editor.role, fallbackRow.index, fallbackRow.index - 1)
                            }

                            FontMiniButton {
                                label: "↓"
                                accessibleName: i18n("Move %1 down", fallbackRow.modelData)
                                enabled: !fallbackRow.removing && fallbackRow.index < editor.fallbacks.length - 1
                                onActivated: FontConfig.moveFallbackFont(editor.region, editor.role, fallbackRow.index, fallbackRow.index + 1)
                            }

                            FontMiniButton {
                                label: "×"
                                accessibleName: i18n("Remove %1", fallbackRow.modelData)
                                enabled: !fallbackRow.removing
                                onActivated: fallbackRow.beginRemoval()
                            }
                        }
                    }
                }
            }

            Rectangle {
                id: pickerPanel
                readonly property bool shown: editor.pickerTarget !== ""
                property real reveal: shown ? 1 : 0
                visible: shown || reveal > 0.001
                enabled: shown
                opacity: reveal
                Layout.fillWidth: true
                implicitHeight: (pickerContent.implicitHeight + Style.px(12)) * reveal
                clip: true
                radius: Style.px(8)
                color: Style.hasInputTokens ? Style.inputBackground : Style.controlFill
                border.color: Style.controlEdge
                border.width: 1
                transform: Translate { x: (1 - pickerPanel.reveal) * 24 }
                Behavior on reveal {
                    NumberAnimation {
                        duration: shown ? Math.max(0, Style.animIn) : Math.max(0, Style.animOut)
                        easing.type: shown ? Easing.OutCubic : Easing.InCubic
                    }
                }

                ColumnLayout {
                    id: pickerContent
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: Style.px(6)
                    spacing: Style.px(5)

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Style.px(6)

                        Text {
                            Layout.fillWidth: true
                            text: editor.pickerTarget === "main" ? i18n("Choose main font") : i18n("Add fallback font")
                            color: Style.foreground
                            font: Style.panelFont("body", -2)
                            wrapMode: Text.WordWrap
                        }

                        PanelButton {
                            label: i18n("Done")
                            onActivated: editor.pickerTarget = ""
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: i18n("Search fonts")
                        color: Style.foregroundDim
                        font: Style.panelFont("body", -3)
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: Style.px(32)
                        radius: Style.px(6)
                        color: searchInput.activeFocus ? Style.controlFillHover : Style.controlFill
                        border.color: searchInput.activeFocus ? Style.focusColor : Style.controlEdge
                        border.width: searchInput.activeFocus ? Style.focusWidth : 1

                        TextInput {
                            id: searchInput
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.bottom: parent.bottom
                            anchors.leftMargin: Style.px(8)
                            anchors.rightMargin: Style.px(8)
                            verticalAlignment: TextInput.AlignVCenter
                            color: Style.foreground
                            selectionColor: Style.accent
                            selectedTextColor: Style.onAccent
                            font: Style.panelFont("body", -1)
                            activeFocusOnTab: true
                            selectByMouse: true
                            Accessible.name: i18n("Search fonts")
                            onTextChanged: if (editor.searchText !== text) editor.searchText = text
                            Keys.onDownPressed: {
                                if (fontList.count > 0) {
                                    fontList.currentIndex = 0
                                    fontList.forceActiveFocus()
                                }
                            }
                            Keys.onReturnPressed: {
                                if (editor.filteredFonts.length > 0)
                                    editor.chooseFamily(editor.filteredFonts[0])
                            }
                            Keys.onEnterPressed: {
                                if (editor.filteredFonts.length > 0)
                                    editor.chooseFamily(editor.filteredFonts[0])
                            }
                            Keys.onEscapePressed: editor.pickerTarget = ""
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(Style.px(180), Math.max(Style.px(34), fontList.count * Style.px(30)))
                        radius: Style.px(6)
                        color: "transparent"
                        border.color: fontList.activeFocus ? Style.focusColor : Style.controlEdge
                        border.width: fontList.activeFocus ? Style.focusWidth : 1
                        clip: true

                        ListView {
                            id: fontList
                            anchors.fill: parent
                            anchors.margins: 1
                            clip: true
                            activeFocusOnTab: true
                            model: editor.filteredFonts
                            currentIndex: count > 0 ? 0 : -1
                            boundsBehavior: Flickable.StopAtBounds
                            Accessible.name: i18n("Installed fonts")
                            onCountChanged: {
                                if (count === 0)
                                    currentIndex = -1
                                else if (currentIndex < 0 || currentIndex >= count)
                                    currentIndex = 0
                            }
                            Keys.onUpPressed: {
                                if (currentIndex > 0)
                                    currentIndex -= 1
                                else if (count > 0)
                                    currentIndex = 0
                                positionViewAtIndex(currentIndex, ListView.Contain)
                            }
                            Keys.onDownPressed: {
                                if (currentIndex < count - 1)
                                    currentIndex += 1
                                else if (count > 0)
                                    currentIndex = count - 1
                                positionViewAtIndex(currentIndex, ListView.Contain)
                            }
                            Keys.onReturnPressed: {
                                if (currentIndex >= 0 && currentIndex < editor.filteredFonts.length)
                                    editor.chooseFamily(editor.filteredFonts[currentIndex])
                            }
                            Keys.onEnterPressed: {
                                if (currentIndex >= 0 && currentIndex < editor.filteredFonts.length)
                                    editor.chooseFamily(editor.filteredFonts[currentIndex])
                            }
                            Keys.onEscapePressed: editor.pickerTarget = ""

                            delegate: Rectangle {
                                id: fontRow
                                required property string modelData
                                required property int index
                                readonly property bool current: fontRow.index === fontList.currentIndex
                                readonly property bool added: editor.pickerTarget === "fallback"
                                    && editor.fallbacks.indexOf(fontRow.modelData) >= 0

                                width: fontList.width
                                height: Style.px(30)
                                color: fontRow.current ? Style.controlFillHover
                                       : (fontHover.containsMouse ? Style.controlFillHover : "transparent")
                                Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                Text {
                                    anchors.left: parent.left
                                    anchors.leftMargin: Style.px(8)
                                    anchors.right: addedMark.left
                                    anchors.rightMargin: Style.px(4)
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: fontRow.modelData
                                    color: fontRow.added ? Style.foregroundDim : Style.foreground
                                    font: Style.panelFont("body", -2)
                                    elide: Text.ElideRight
                                }

                                Text {
                                    id: addedMark
                                    visible: fontRow.added
                                    anchors.right: parent.right
                                    anchors.rightMargin: Style.px(8)
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "✓"
                                    color: Style.accent
                                    font: Style.panelFont("body", -2)
                                }

                                MouseArea {
                                    id: fontHover
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    onClicked: {
                                        fontList.currentIndex = fontRow.index
                                        fontList.forceActiveFocus()
                                        editor.chooseFamily(fontRow.modelData)
                                    }
                                }
                            }
                        }

                        Text {
                            anchors.centerIn: parent
                            visible: fontList.count === 0
                            text: i18n("No fonts match")
                            color: Style.foregroundDim
                            font: Style.panelFont("body", -3)
                        }
                    }
                }
            }
        }
    }

    function chooseTheme(name) {
        if (ThemeConfig.setTheme(name))
            Theme.reload()
    }

    function chooseColorScheme(scheme) {
        if (ThemeConfig.setColorScheme(scheme))
            Appearance.reload()
    }

    function applyAccent(color) {
        if (!ThemeConfig.setAccentColor(color))
            return false
        Appearance.reload()
        return true
    }

    function selectCategory(index) {
        categoryIndex = index
        flick.contentY = 0
        if (categories[index].theme === true)
            ThemeConfig.reload()
        if (categories[index].font === true)
            FontConfig.reload()
        if (categories[index].apps === true) {
            selectedApp = ""
            AppCatalog.reload()
        }
    }

    /* Fade and slide the settings column in when its content changes.
       directionX is the horizontal offset (px) the new content starts from:
       0 for a category switch, +16 when drilling into an app, -16 returning
       to the list. */
    function playContentSwitch(directionX) {
        const duration = Math.max(0, Style.animIn)
        if (duration <= 0) {
            contentSwitch.stop()
            settingsColumn.opacity = 1
            settingsColumn.contentShift = 0
            settingsColumn.contentShiftX = 0
            return
        }
        const wasRunning = contentSwitch.running
        contentSwitch.stop()
        /* A rapid tab tap should not flash the pane empty: only the first
           switch starts from zero, retargets continue from where they are. */
        if (!wasRunning)
            settingsColumn.opacity = 0
        settingsColumn.contentShift = 8
        settingsColumn.contentShiftX = directionX
        contentSwitch.restart()
    }

    ParallelAnimation {
        id: contentSwitch
        NumberAnimation {
            target: settingsColumn
            property: "opacity"
            to: 1
            duration: Math.max(0, Style.animIn)
            easing.type: Easing.OutCubic
        }
        NumberAnimation {
            target: settingsColumn
            property: "contentShift"
            to: 0
            duration: Math.max(0, Style.animIn)
            easing.type: Easing.OutCubic
        }
        NumberAnimation {
            target: settingsColumn
            property: "contentShiftX"
            to: 0
            duration: Math.max(0, Style.animIn)
            easing.type: Easing.OutCubic
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Style.px(8)

        RowLayout {
            Layout.fillWidth: true
            spacing: Style.px(8)

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                Text {
                    Layout.fillWidth: true
                    text: i18n("Notification settings")
                    color: Style.foreground
                    font: Style.panelFont("title", 3)
                }

                Text {
                    Layout.fillWidth: true
                    text: i18n("Changes are saved directly to ~/.config/glassosdrc")
                    color: Style.foregroundDim
                    font: Style.panelFont("body", -3)
                    elide: Text.ElideRight
                }
            }

            PanelButton {
                Layout.alignment: Qt.AlignTop
                label: i18n("Test")
                onActivated: NotifyConfig.sendTestNotification()
            }

            PanelButton {
                Layout.alignment: Qt.AlignTop
                label: view.restarting ? i18n("Restarting…") : i18n("Restart")
                enabled: !view.restarting
                onActivated: {
                    if (view.restarting)
                        return
                    view.restarting = true
                    if (!NotifyConfig.restartDaemon()) {
                        view.restarting = false
                        return
                    }
                    restartReset.restart()
                }
            }

            PanelButton {
                Layout.alignment: Qt.AlignTop
                label: i18n("Back")
                onActivated: view.backRequested()
            }
        }

        Timer {
            id: restartReset
            interval: 5000
            onTriggered: view.restarting = false
        }

        Rectangle {
            id: errorBanner
            readonly property bool shown: view.errorText !== ""
            property real reveal: shown ? 1 : 0
            visible: shown || reveal > 0.001
            opacity: reveal
            Layout.fillWidth: true
            Layout.preferredHeight: (errorLabel.implicitHeight + Style.px(14)) * reveal
            clip: true
            radius: Style.px(8)
            color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.16)
            border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.5)
            border.width: 1
            Behavior on reveal {
                NumberAnimation {
                    duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                     : Math.max(0, Math.min(180, Style.animOut))
                    easing.type: shown ? Easing.OutCubic : Easing.InCubic
                }
            }

            Text {
                id: errorLabel
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Style.px(7)
                text: view.errorText
                color: Style.foreground
                font: Style.panelFont("body", -2)
                wrapMode: Text.WordWrap
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Style.px(8)

            Column {
                Layout.alignment: Qt.AlignTop
                Layout.preferredWidth: Style.px(94)
                spacing: Style.px(4)

                Repeater {
                    model: view.categories
                    delegate: Rectangle {
                        id: categoryButton
                        required property var modelData
                        required property int index
                        readonly property bool selected: view.categoryIndex === index

                        width: parent.width
                        implicitHeight: categoryText.implicitHeight + Style.px(14)
                        radius: Style.px(9)
                        color: selected ? Style.controlFillHover
                                        : (categoryHover.containsMouse ? Style.controlFill : "transparent")
                        border.color: categoryButton.activeFocus ? Style.focusColor
                                      : (selected ? Style.controlEdge : "transparent")
                        border.width: categoryButton.activeFocus ? Style.focusWidth : 1
                        Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                        Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                        activeFocusOnTab: true
                        Keys.onReturnPressed: view.selectCategory(categoryButton.index)
                        Keys.onEnterPressed: view.selectCategory(categoryButton.index)
                        Keys.onSpacePressed: view.selectCategory(categoryButton.index)

                        Rectangle {
                            visible: opacity > 0.001
                            opacity: categoryButton.selected ? 1 : 0
                            scale: categoryButton.selected ? 1 : 0.6
                            Behavior on opacity { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                            Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                            anchors.left: parent.left
                            anchors.leftMargin: Style.px(4)
                            anchors.verticalCenter: parent.verticalCenter
                            width: Style.px(3)
                            height: Style.px(16)
                            radius: width / 2
                            color: Style.accent
                        }

                        Text {
                            id: categoryText
                            anchors.left: parent.left
                            anchors.leftMargin: Style.px(12)
                            anchors.right: parent.right
                            anchors.rightMargin: Style.px(5)
                            anchors.verticalCenter: parent.verticalCenter
                            text: categoryButton.modelData.label
                            color: categoryButton.selected ? Style.foreground : Style.foregroundDim
                            font: Style.panelFont("body", -2)
                            wrapMode: Text.WordWrap
                            Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                        }

                        MouseArea {
                            id: categoryHover
                            anchors.fill: parent
                            hoverEnabled: true
                            onPressed: categoryButton.forceActiveFocus()
                            onClicked: view.selectCategory(categoryButton.index)
                        }
                    }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: Style.px(6)

                Text {
                    Layout.fillWidth: true
                    text: view.categories[view.categoryIndex].label
                    color: Style.foreground
                    font: Style.panelFont("title", 1)
                }

                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true

                    Flickable {
                        id: flick
                        anchors.fill: parent
                        clip: true
                        contentWidth: width
                        contentHeight: settingsColumn.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds
                        flickableDirection: Flickable.VerticalFlick
                        /* Touchpad flicks glide closer to native desktop scrolling. */
                        flickDeceleration: 900
                        maximumFlickVelocity: 6000

                        /* Flickable's built-in wheel handling turns each notch
                           into a short flick and replaces it when the next notch
                           arrives, so spinning the wheel barely moves the page.
                           Accumulate onto an animation instead; touchpads keep
                           using Flickable's direct pixel-delta tracking. */
                        WheelHandler {
                            id: wheel
                            target: null
                            acceptedDevices: PointerDevice.Mouse
                            property real notch: 180   // px per detent

                            onWheel: (event) => {
                                const maxY = Math.max(0, flick.contentHeight - flick.height)
                                if (maxY <= 0)
                                    return
                                const from = scrollAnim.running ? scrollAnim.to : flick.contentY
                                const delta = event.angleDelta.y / 120 * wheel.notch
                                scrollAnim.to = Math.max(0, Math.min(maxY, from - delta))
                                scrollAnim.restart()
                            }
                        }
                        NumberAnimation {
                            id: scrollAnim
                            target: flick
                            property: "contentY"
                            duration: 220
                            easing.type: Easing.OutCubic
                        }

                        Column {
                            id: settingsColumn
                            property real contentShift: 0
                            property real contentShiftX: 0
                            width: flick.width - Style.px(5)
                            /* Elevated cards need room for their shadow to
                               read instead of being covered by the next row. */
                            spacing: Style.cardShadowEnabled ? Style.px(24) : Style.px(8)
                            transform: Translate {
                                x: settingsColumn.contentShiftX
                                y: settingsColumn.contentShift
                            }

                            Repeater {
                                model: view.currentItems
                                delegate: SettingRow {
                                    width: settingsColumn.width
                                    setting: modelData
                                }
                            }

                            /* ---- Theme: colour scheme ---------------------- */
                            Item {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: colorSchemeCard.implicitHeight + Style.px(20)

                                CardBackground { anchors.fill: parent }

                                ColumnLayout {
                                    id: colorSchemeCard
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Style.px(10)
                                    spacing: Style.px(5)

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Colour scheme")
                                        color: Style.foreground
                                        font: Style.panelFont("title", -1)
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Theme")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Dark or light determines the program's default colours; colours explicitly set in a theme file take precedence. Most built-in themes are designed for dark mode, so light mode mainly affects the parts not overridden by a theme.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Repeater {
                                        model: [
                                            { value: "dark", label: i18n("Dark · dark") },
                                            { value: "light", label: i18n("Light · light") }
                                        ]
                                        delegate: Rectangle {
                                            id: schemeOption
                                            required property var modelData
                                            readonly property bool selected: ThemeConfig.colorScheme === modelData.value

                                            Layout.fillWidth: true
                                            implicitHeight: schemeText.implicitHeight + Style.px(12)
                                            radius: Style.px(8)
                                            color: selected ? Style.controlFill
                                                            : (schemeHover.containsMouse ? Style.controlFillHover : "transparent")
                                            border.color: selected ? Style.accent : Style.controlEdge
                                            border.width: 1
                                            Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                            Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                            Rectangle {
                                                id: schemeRadio
                                                anchors.left: parent.left
                                                anchors.leftMargin: Style.px(8)
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: Style.px(14)
                                                height: width
                                                radius: width / 2
                                                color: "transparent"
                                                border.color: schemeOption.selected ? Style.accent : Style.foregroundDim
                                                border.width: 1.5
                                                Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                                Rectangle {
                                                    anchors.centerIn: parent
                                                    width: Style.px(6)
                                                    height: width
                                                    radius: width / 2
                                                    color: Style.accent
                                                    visible: opacity > 0.001
                                                    opacity: schemeOption.selected ? 1 : 0
                                                    scale: schemeOption.selected ? 1 : 0.5
                                                    Behavior on opacity { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                                    Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                                }
                                            }

                                            Text {
                                                id: schemeText
                                                anchors.left: schemeRadio.right
                                                anchors.leftMargin: Style.px(8)
                                                anchors.right: parent.right
                                                anchors.rightMargin: Style.px(8)
                                                anchors.verticalCenter: parent.verticalCenter
                                                text: schemeOption.modelData.label
                                                color: Style.foreground
                                                font: Style.panelFont("body", -2)
                                                wrapMode: Text.WordWrap
                                            }

                                            MouseArea {
                                                id: schemeHover
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                onClicked: view.chooseColorScheme(schemeOption.modelData.value)
                                            }
                                        }
                                    }
                                }
                            }

                            /* ---- Theme: theme file ------------------------- */
                            Item {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: themeCard.implicitHeight + Style.px(20)

                                CardBackground { anchors.fill: parent }

                                ColumnLayout {
                                    id: themeCard
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Style.px(10)
                                    spacing: Style.px(5)

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: Style.px(8)

                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(2)

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("Theme file")
                                                color: Style.foreground
                                                font: Style.panelFont("title", -1)
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("ThemeFile")
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                            }
                                        }

                                        PanelButton {
                                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                                            label: i18n("Reload")
                                            onActivated: ThemeConfig.reload()
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("In ~/.config/glassosd/themes, ~/.local/share/glassosd/themes or /usr/share/glassosd/themes; earlier directories win when names collide. Theme files take effect as soon as they are saved; use Component styles below to edit the selected custom theme.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Rectangle {
                                        readonly property bool shown: !view.currentThemeListed
                                        property real reveal: shown ? 1 : 0
                                        visible: shown || reveal > 0.001
                                        opacity: reveal
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: (missingThemeLabel.implicitHeight + Style.px(12)) * reveal
                                        clip: true
                                        radius: Style.px(8)
                                        color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.14)
                                        border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.45)
                                        border.width: 1
                                        Behavior on reveal {
                                            NumberAnimation {
                                                duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                 : Math.max(0, Math.min(180, Style.animOut))
                                                easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                            }
                                        }

                                        Text {
                                            id: missingThemeLabel
                                            anchors.left: parent.left
                                            anchors.right: parent.right
                                            anchors.verticalCenter: parent.verticalCenter
                                            anchors.leftMargin: Style.px(8)
                                            anchors.rightMargin: Style.px(8)
                                            text: i18n("The configured theme file is not in the search path: %1", ThemeConfig.currentTheme)
                                            color: Style.foreground
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                        }
                                    }

                                    Repeater {
                                        model: view.themeChoices
                                        delegate: Rectangle {
                                            id: themeOption
                                            required property var modelData
                                            readonly property bool selected: modelData.selected === true

                                            Layout.fillWidth: true
                                            implicitHeight: themeOptionContent.implicitHeight + Style.px(12)
                                            radius: Style.px(8)
                                            color: selected ? Style.controlFill
                                                            : (themeHover.containsMouse ? Style.controlFillHover : "transparent")
                                            border.color: selected ? Style.accent : Style.controlEdge
                                            border.width: 1
                                            Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                            Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                            Rectangle {
                                                id: themeRadio
                                                anchors.left: parent.left
                                                anchors.leftMargin: Style.px(8)
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: Style.px(14)
                                                height: width
                                                radius: width / 2
                                                color: "transparent"
                                                border.color: themeOption.selected ? Style.accent : Style.foregroundDim
                                                border.width: 1.5
                                                Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                                Rectangle {
                                                    anchors.centerIn: parent
                                                    width: Style.px(6)
                                                    height: width
                                                    radius: width / 2
                                                    color: Style.accent
                                                    visible: opacity > 0.001
                                                    opacity: themeOption.selected ? 1 : 0
                                                    scale: themeOption.selected ? 1 : 0.5
                                                    Behavior on opacity { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                                    Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                                }
                                            }

                                            ColumnLayout {
                                                id: themeOptionContent
                                                anchors.left: themeRadio.right
                                                anchors.leftMargin: Style.px(8)
                                                anchors.right: parent.right
                                                anchors.rightMargin: Style.px(8)
                                                anchors.verticalCenter: parent.verticalCenter
                                                spacing: Style.px(1)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: themeOption.modelData.title
                                                    color: Style.foreground
                                                    font: Style.panelFont("body", -2)
                                                    elide: Text.ElideRight
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: themeOption.modelData.path
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -4)
                                                    elide: Text.ElideMiddle
                                                }
                                            }

                                            MouseArea {
                                                id: themeHover
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                onClicked: view.chooseTheme(themeOption.modelData.name)
                                            }
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        visible: ThemeConfig.themes.length === 0
                                        text: i18n("No theme files found in the search path; using only the built-in colours.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }

                            /* ---- Theme: accent colour ---------------------- */
                            Item {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: accentCard.implicitHeight + Style.px(20)

                                CardBackground { anchors.fill: parent }

                                ColumnLayout {
                                    id: accentCard
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Style.px(10)
                                    spacing: Style.px(6)

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: Style.px(8)

                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(2)

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("Accent colour")
                                                color: Style.foreground
                                                font: Style.panelFont("title", -1)
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("AccentColor")
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                            }
                                        }

                                        Text {
                                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                                            text: ThemeConfig.accentOverridden ? i18n("Overrides the theme accent colour") : i18n("Follows the theme accent colour")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -4)
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Used for progress bars, switches and selection states. It is dimmed automatically in light mode for readability; click \"Follow theme\" to clear the override and use the theme file's accent instead.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: Style.px(7)

                                        Repeater {
                                            model: view.accentPresets
                                            delegate: Rectangle {
                                                id: swatch
                                                required property string modelData
                                                readonly property bool selected: ThemeConfig.accentOverridden
                                                    && ThemeConfig.accentColor.toLowerCase() === modelData.toLowerCase()
                                                width: Style.px(26)
                                                height: width
                                                radius: width / 2
                                                color: modelData
                                                border.color: selected ? Style.foreground : Style.controlEdge
                                                border.width: selected ? 2 : 1
                                                scale: swatchHover.containsMouse ? 1.08 : 1.0
                                                Behavior on scale { NumberAnimation { duration: 90 } }
                                                Behavior on border.color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                                MouseArea {
                                                    id: swatchHover
                                                    anchors.fill: parent
                                                    hoverEnabled: true
                                                    onClicked: {
                                                        if (view.applyAccent(modelData)) {
                                                            accentField.errorText = ""
                                                            accentField.resetText()
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: Style.px(8)

                                        PanelButton {
                                            label: i18n("Follow theme")
                                            accented: !ThemeConfig.accentOverridden
                                            onActivated: {
                                                if (ThemeConfig.setAccentColor("")) {
                                                    Appearance.reload()
                                                    accentField.errorText = ""
                                                    accentField.resetText()
                                                }
                                            }
                                        }

                                        HexColorField {
                                            id: accentField
                                            currentValue: ThemeConfig.accentColor
                                            onColorCommitted: (value) => {
                                                if (view.applyAccent(value))
                                                    accentField.errorText = ""
                                                accentField.resetText()
                                            }
                                        }
                                    }

                                    Text {
                                        readonly property bool shown: accentField.errorText !== ""
                                        property real reveal: shown ? 1 : 0
                                        Layout.fillWidth: true
                                        visible: shown || reveal > 0.001
                                        opacity: reveal
                                        Layout.preferredHeight: implicitHeight * reveal
                                        clip: true
                                        text: accentField.errorText
                                        color: Style.critical
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                        Behavior on reveal {
                                            NumberAnimation {
                                                duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                 : Math.max(0, Math.min(180, Style.animOut))
                                                easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                            }
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Enter #rgb or #rrggbb and press Enter to save.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -4)
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }

                            /* ---- Theme: component styles ------------------- */
                            Item {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: styleCard.implicitHeight + Style.px(20)

                                CardBackground { anchors.fill: parent }

                                ColumnLayout {
                                    id: styleCard
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Style.px(10)
                                    spacing: Style.px(6)

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Component styles")
                                        color: Style.foreground
                                        font: Style.panelFont("title", -1)
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: ThemeConfig.stylePath !== "" ? ThemeConfig.stylePath : i18n("No custom theme file selected")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        elide: Text.ElideMiddle
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Edit component colours, corners and typography in the selected theme file. Saving writes only that key to the JSON file and reloads the theme immediately; the built-in default and other theme files are never changed.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Rectangle {
                                        readonly property bool shown: !ThemeConfig.styleEditable
                                        property real reveal: shown ? 1 : 0
                                        visible: shown || reveal > 0.001
                                        opacity: reveal
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: (styleMessageLabel.implicitHeight + Style.px(12)) * reveal
                                        clip: true
                                        radius: Style.px(8)
                                        color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.14)
                                        border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.45)
                                        border.width: 1
                                        Behavior on reveal {
                                            NumberAnimation {
                                                duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                 : Math.max(0, Math.min(180, Style.animOut))
                                                easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                            }
                                        }

                                        Text {
                                            id: styleMessageLabel
                                            anchors.left: parent.left
                                            anchors.right: parent.right
                                            anchors.verticalCenter: parent.verticalCenter
                                            anchors.leftMargin: Style.px(8)
                                            anchors.rightMargin: Style.px(8)
                                            text: ThemeConfig.styleMessage !== "" ? ThemeConfig.styleMessage
                                                : i18n("Component styles can only be edited in a writable custom theme file.")
                                            color: Style.foreground
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                        }
                                    }

                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: Style.px(5)

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "card.background"
                                            title: i18n("Notification card background")
                                            detail: i18n("Background colour of notification popup cards.")
                                            kind: "color"
                                            placeholder: i18n("#rrggbb or rgba()")
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "panel.background"
                                            title: i18n("Panel background")
                                            detail: i18n("Background colour of the notification centre panel.")
                                            kind: "color"
                                            placeholder: i18n("#rrggbb or rgba()")
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "osd.background"
                                            title: i18n("OSD background")
                                            detail: i18n("Background colour of on-screen displays such as volume and brightness.")
                                            kind: "color"
                                            placeholder: i18n("#rrggbb or rgba()")
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "accent"
                                            title: i18n("Theme accent")
                                            detail: i18n("Accent colour defined by the theme. The AccentColor override above takes precedence when set.")
                                            kind: "color"
                                            placeholder: i18n("#rrggbb or rgba()")
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "text.primary"
                                            title: i18n("Primary text")
                                            detail: i18n("Main text colour on glassosd surfaces.")
                                            kind: "color"
                                            placeholder: i18n("#rrggbb or rgba()")
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "radius.card"
                                            title: i18n("Card corner radius")
                                            detail: i18n("Corner radius of notification and settings cards, in pixels (0–512).")
                                            kind: "number"
                                            minimum: 0
                                            maximum: 512
                                            unit: i18n("px")
                                            placeholder: "16"
                                        }

                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Press Enter to save. Colours accept #rgb, #rrggbb, #rrggbbaa, rgba(r, g, b, a) or an @reference. Numbers accept 0–512.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -4)
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }

                            /* ---- Font configuration ------------------------ */
                            Column {
                                visible: view.fontCategory
                                width: settingsColumn.width
                                spacing: Style.px(8)

                                /* Panel or popup region. */
                                Item {
                                    width: parent.width
                                    implicitHeight: regionContent.implicitHeight + Style.px(20)
                                    CardBackground { anchors.fill: parent }

                                    ColumnLayout {
                                        id: regionContent
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.top: parent.top
                                        anchors.margins: Style.px(10)
                                        spacing: Style.px(6)

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Font region")
                                            color: Style.foreground
                                            font: Style.panelFont("title", -1)
                                            wrapMode: Text.WordWrap
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(6)

                                            PanelButton {
                                                label: i18n("Panel fonts")
                                                accented: view.fontRegionName === "panel"
                                                onActivated: view.fontRegionName = "panel"
                                            }

                                            PanelButton {
                                                label: i18n("Popup fonts")
                                                accented: view.fontRegionName === "popup"
                                                onActivated: view.fontRegionName = "popup"
                                            }
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Panel fonts cover the notification centre and this settings view. Popup fonts cover notifications and on-screen displays. Each region is stored independently.")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                        }
                                    }
                                }

                                /* Main and fallback fonts for the selected region. */
                                Item {
                                    width: parent.width
                                    implicitHeight: fontsContent.implicitHeight + Style.px(20)
                                    CardBackground { anchors.fill: parent }

                                    ColumnLayout {
                                        id: fontsContent
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.top: parent.top
                                        anchors.margins: Style.px(10)
                                        spacing: Style.px(8)

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(8)

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: Style.px(2)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Shared font")
                                                    color: Style.foreground
                                                    font: Style.panelFont("title", -1)
                                                    wrapMode: Text.WordWrap
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Use one main font and fallback list for both title and body text.")
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                    wrapMode: Text.WordWrap
                                                }
                                            }

                                            Toggle {
                                                Layout.alignment: Qt.AlignVCenter
                                                checked: view.fontRegionMap.shared === true
                                                onToggled: FontConfig.setShared(view.fontRegionName, !(view.fontRegionMap.shared === true))
                                            }
                                        }

                                        FontFamilyEditor {
                                            visible: view.fontRegionMap.shared === true
                                            Layout.fillWidth: true
                                            region: view.fontRegionName
                                            role: "title"
                                        }

                                        Column {
                                            visible: view.fontRegionMap.shared !== true
                                            Layout.fillWidth: true
                                            spacing: Style.px(10)

                                            FontFamilyEditor {
                                                width: parent.width
                                                region: view.fontRegionName
                                                role: "title"
                                                heading: i18n("Title")
                                            }

                                            Rectangle {
                                                width: parent.width
                                                height: 1
                                                color: Style.controlEdge
                                            }

                                            FontFamilyEditor {
                                                width: parent.width
                                                region: view.fontRegionName
                                                role: "body"
                                                heading: i18n("Body")
                                            }
                                        }
                                    }
                                }

                                /* Size, weight and spacing are always per role. */
                                Item {
                                    width: parent.width
                                    implicitHeight: typographyContent.implicitHeight + Style.px(20)
                                    CardBackground { anchors.fill: parent }

                                    ColumnLayout {
                                        id: typographyContent
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.top: parent.top
                                        anchors.margins: Style.px(10)
                                        spacing: Style.px(6)

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Typography")
                                            color: Style.foreground
                                            font: Style.panelFont("title", -1)
                                            wrapMode: Text.WordWrap
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Size, weight and letter spacing are always configured separately for title and body.")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Title")
                                            color: Style.foreground
                                            font: Style.panelFont("title", -1)
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(8)

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: Style.px(3)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Font size")
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                }

                                                NumberField {
                                                    id: titleSizeField
                                                    Layout.alignment: Qt.AlignLeft
                                                    currentValue: Number(view.fontRegionMap.titleSize)
                                                    minimum: 10
                                                    maximum: 64
                                                    unit: "px"
                                                    onNumberCommitted: (value) => {
                                                        if (FontConfig.setFontSize(view.fontRegionName, "title", value))
                                                            view.titleSizeError = ""
                                                        else {
                                                            view.titleSizeError = FontConfig.error !== "" ? FontConfig.error : i18n("Could not save the font size")
                                                            titleSizeField.resetText()
                                                        }
                                                    }
                                                    onValidationFailed: (message) => view.titleSizeError = message
                                                }
                                            }

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: Style.px(3)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Letter spacing")
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                }

                                                FontDecimalField {
                                                    id: titleSpacingField
                                                    Layout.alignment: Qt.AlignLeft
                                                    currentValue: Number(view.fontRegionMap.titleSpacing)
                                                    minimum: -0.5
                                                    maximum: 2
                                                    unit: "em"
                                                    onValueCommitted: (value) => {
                                                        if (FontConfig.setLetterSpacing(view.fontRegionName, "title", value))
                                                            view.titleSpacingError = ""
                                                        else {
                                                            view.titleSpacingError = FontConfig.error !== "" ? FontConfig.error : i18n("Could not save the letter spacing")
                                                            titleSpacingField.resetText()
                                                        }
                                                    }
                                                    onValidationFailed: (message) => view.titleSpacingError = message
                                                }
                                            }
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Weight")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -3)
                                        }

                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: Style.px(4)

                                            Repeater {
                                                model: view.weightChoices
                                                delegate: PanelButton {
                                                    required property var modelData
                                                    label: modelData.label
                                                    accented: Number(view.fontRegionMap.titleWeight) === modelData.value
                                                    onActivated: FontConfig.setFontWeight(view.fontRegionName, "title", modelData.value)
                                                }
                                            }
                                        }

                                        Text {
                                            readonly property bool shown: view.titleSizeError !== ""
                                            property real reveal: shown ? 1 : 0
                                            Layout.fillWidth: true
                                            visible: shown || reveal > 0.001
                                            opacity: reveal
                                            Layout.preferredHeight: implicitHeight * reveal
                                            clip: true
                                            text: view.titleSizeError
                                            color: Style.critical
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                            Behavior on reveal {
                                                NumberAnimation {
                                                    duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                     : Math.max(0, Math.min(180, Style.animOut))
                                                    easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                                }
                                            }
                                        }

                                        Text {
                                            readonly property bool shown: view.titleSpacingError !== ""
                                            property real reveal: shown ? 1 : 0
                                            Layout.fillWidth: true
                                            visible: shown || reveal > 0.001
                                            opacity: reveal
                                            Layout.preferredHeight: implicitHeight * reveal
                                            clip: true
                                            text: view.titleSpacingError
                                            color: Style.critical
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                            Behavior on reveal {
                                                NumberAnimation {
                                                    duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                     : Math.max(0, Math.min(180, Style.animOut))
                                                    easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                                }
                                            }
                                        }

                                        Rectangle {
                                            Layout.fillWidth: true
                                            Layout.topMargin: Style.px(2)
                                            Layout.bottomMargin: Style.px(2)
                                            Layout.preferredHeight: 1
                                            color: Style.controlEdge
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Body")
                                            color: Style.foreground
                                            font: Style.panelFont("title", -1)
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: Style.px(8)

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: Style.px(3)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Font size")
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                }

                                                NumberField {
                                                    id: bodySizeField
                                                    Layout.alignment: Qt.AlignLeft
                                                    currentValue: Number(view.fontRegionMap.bodySize)
                                                    minimum: 10
                                                    maximum: 64
                                                    unit: "px"
                                                    onNumberCommitted: (value) => {
                                                        if (FontConfig.setFontSize(view.fontRegionName, "body", value))
                                                            view.bodySizeError = ""
                                                        else {
                                                            view.bodySizeError = FontConfig.error !== "" ? FontConfig.error : i18n("Could not save the font size")
                                                            bodySizeField.resetText()
                                                        }
                                                    }
                                                    onValidationFailed: (message) => view.bodySizeError = message
                                                }
                                            }

                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: Style.px(3)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: i18n("Letter spacing")
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                }

                                                FontDecimalField {
                                                    id: bodySpacingField
                                                    Layout.alignment: Qt.AlignLeft
                                                    currentValue: Number(view.fontRegionMap.bodySpacing)
                                                    minimum: -0.5
                                                    maximum: 2
                                                    unit: "em"
                                                    onValueCommitted: (value) => {
                                                        if (FontConfig.setLetterSpacing(view.fontRegionName, "body", value))
                                                            view.bodySpacingError = ""
                                                        else {
                                                            view.bodySpacingError = FontConfig.error !== "" ? FontConfig.error : i18n("Could not save the letter spacing")
                                                            bodySpacingField.resetText()
                                                        }
                                                    }
                                                    onValidationFailed: (message) => view.bodySpacingError = message
                                                }
                                            }
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: i18n("Weight")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -3)
                                        }

                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: Style.px(4)

                                            Repeater {
                                                model: view.weightChoices
                                                delegate: PanelButton {
                                                    required property var modelData
                                                    label: modelData.label
                                                    accented: Number(view.fontRegionMap.bodyWeight) === modelData.value
                                                    onActivated: FontConfig.setFontWeight(view.fontRegionName, "body", modelData.value)
                                                }
                                            }
                                        }

                                        Text {
                                            readonly property bool shown: view.bodySizeError !== ""
                                            property real reveal: shown ? 1 : 0
                                            Layout.fillWidth: true
                                            visible: shown || reveal > 0.001
                                            opacity: reveal
                                            Layout.preferredHeight: implicitHeight * reveal
                                            clip: true
                                            text: view.bodySizeError
                                            color: Style.critical
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                            Behavior on reveal {
                                                NumberAnimation {
                                                    duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                     : Math.max(0, Math.min(180, Style.animOut))
                                                    easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                                }
                                            }
                                        }

                                        Text {
                                            readonly property bool shown: view.bodySpacingError !== ""
                                            property real reveal: shown ? 1 : 0
                                            Layout.fillWidth: true
                                            visible: shown || reveal > 0.001
                                            opacity: reveal
                                            Layout.preferredHeight: implicitHeight * reveal
                                            clip: true
                                            text: view.bodySpacingError
                                            color: Style.critical
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                            Behavior on reveal {
                                                NumberAnimation {
                                                    duration: shown ? Math.max(0, Math.min(180, Style.animIn))
                                                                     : Math.max(0, Math.min(180, Style.animOut))
                                                    easing.type: shown ? Easing.OutCubic : Easing.InCubic
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            /* ---- Application management --------------------- */
                            Column {
                                visible: view.appsCategory
                                width: settingsColumn.width
                                spacing: Style.px(8)

                                /* List: applications first, then system services. */
                                Column {
                                    visible: view.selectedApp === ""
                                    width: parent.width
                                    spacing: Style.px(8)

                                    RowLayout {
                                        width: parent.width
                                        spacing: Style.px(8)

                                        Text {
                                            Layout.fillWidth: true
                                            text: AppCatalog.refreshing
                                                ? i18n("Refreshing the application list…")
                                                : i18n("Choose an application or system service to configure its notifications.")
                                            color: Style.foregroundDim
                                            font: Style.panelFont("body", -3)
                                            wrapMode: Text.WordWrap
                                        }

                                        PanelButton {
                                            label: i18n("Refresh")
                                            onActivated: AppCatalog.reload()
                                        }
                                    }

                                    Text {
                                        width: parent.width
                                        text: i18n("Applications")
                                        color: Style.foreground
                                        font: Style.panelFont("title", -1)
                                    }

                                    Text {
                                        visible: AppCatalog.applications.length === 0
                                        width: parent.width
                                        text: i18n("No applications found.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Repeater {
                                        model: AppCatalog.applications
                                        delegate: Rectangle {
                                            id: appRow
                                            required property var modelData
                                            readonly property bool hovered: appHover.containsMouse

                                            width: parent.width
                                            implicitHeight: appContent.implicitHeight + Style.px(16)
                                            radius: Style.settingsRadius >= 0 ? Style.settingsRadius : Style.px(10)
                                            color: hovered ? Style.controlFillHover : Style.entryCard
                                            border.color: Style.entryCardEdge
                                            border.width: 1
                                            Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                            RowLayout {
                                                id: appContent
                                                anchors.left: parent.left
                                                anchors.right: parent.right
                                                anchors.top: parent.top
                                                anchors.margins: Style.px(8)
                                                spacing: Style.px(8)

                                                Image {
                                                    id: appIcon
                                                    readonly property string sourceIcon:
                                                        appRow.modelData.iconSource
                                                            ? appRow.modelData.iconSource : ""
                                                    visible: sourceIcon !== ""
                                                    Layout.preferredWidth: Style.px(24)
                                                    Layout.preferredHeight: Style.px(24)
                                                    Layout.alignment: Qt.AlignVCenter
                                                    source: sourceIcon
                                                    sourceSize.width: Style.px(24)
                                                    sourceSize.height: Style.px(24)
                                                    fillMode: Image.PreserveAspectFit
                                                    smooth: true
                                                }

                                                ColumnLayout {
                                                    Layout.fillWidth: true
                                                    spacing: Style.px(2)

                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: appRow.modelData.name
                                                        color: Style.foreground
                                                        font: Style.panelFont("title", -1)
                                                        elide: Text.ElideRight
                                                    }

                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: appRow.modelData.detail
                                                        color: Style.foregroundDim
                                                        font: Style.panelFont("body", -3)
                                                        elide: Text.ElideRight
                                                    }
                                                }
                                            }

                                            MouseArea {
                                                id: appHover
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                onClicked: {
                                                    view.selectedApp = appRow.modelData.name
                                                    view.selectedAppDetail = appRow.modelData.detail
                                                    flick.contentY = 0
                                                }
                                            }
                                        }
                                    }

                                    Text {
                                        width: parent.width
                                        text: i18n("System services")
                                        color: Style.foreground
                                        font: Style.panelFont("title", -1)
                                    }

                                    Text {
                                        visible: AppCatalog.services.length === 0
                                        width: parent.width
                                        text: i18n("No system services found.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Repeater {
                                        model: AppCatalog.services
                                        delegate: Rectangle {
                                            id: serviceRow
                                            required property var modelData
                                            readonly property bool hovered: serviceHover.containsMouse

                                            width: parent.width
                                            implicitHeight: serviceContent.implicitHeight + Style.px(16)
                                            radius: Style.settingsRadius >= 0 ? Style.settingsRadius : Style.px(10)
                                            color: hovered ? Style.controlFillHover : Style.entryCard
                                            border.color: Style.entryCardEdge
                                            border.width: 1
                                            Behavior on color { ColorAnimation { duration: 120; easing.type: Easing.OutCubic } }

                                            ColumnLayout {
                                                id: serviceContent
                                                anchors.left: parent.left
                                                anchors.right: parent.right
                                                anchors.top: parent.top
                                                anchors.margins: Style.px(8)
                                                spacing: Style.px(2)

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: serviceRow.modelData.name
                                                    color: Style.foreground
                                                    font: Style.panelFont("title", -1)
                                                    elide: Text.ElideRight
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: serviceRow.modelData.detail
                                                    color: Style.foregroundDim
                                                    font: Style.panelFont("body", -3)
                                                    elide: Text.ElideRight
                                                }
                                            }

                                            MouseArea {
                                                id: serviceHover
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                onClicked: {
                                                    view.selectedApp = serviceRow.modelData.name
                                                    view.selectedAppDetail = serviceRow.modelData.detail
                                                    flick.contentY = 0
                                                }
                                            }
                                        }
                                    }
                                }

                                /* Detail: that application's notification settings. */
                                Column {
                                    visible: view.selectedApp !== ""
                                    width: parent.width
                                    spacing: Style.px(8)

                                    RowLayout {
                                        width: parent.width
                                        spacing: Style.px(8)

                                        PanelButton {
                                            label: i18n("Back to list")
                                            onActivated: {
                                                view.selectedApp = ""
                                                flick.contentY = 0
                                            }
                                        }

                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: 0

                                            Text {
                                                Layout.fillWidth: true
                                                text: view.selectedApp
                                                color: Style.foreground
                                                font: Style.panelFont("title", 1)
                                                elide: Text.ElideRight
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: view.selectedAppDetail
                                                color: Style.foregroundDim
                                                font: Style.panelFont("body", -3)
                                                elide: Text.ElideRight
                                            }
                                        }
                                    }

                                    Text {
                                        width: parent.width
                                        text: i18n("Saved to this app's [Rule app-…] group in ~/.config/glassosdrc, using the same validation as the global settings.")
                                        color: Style.foregroundDim
                                        font: Style.panelFont("body", -3)
                                        wrapMode: Text.WordWrap
                                    }

                                    Repeater {
                                        model: view.appItems
                                        delegate: SettingRow {
                                            width: parent.width
                                            appName: view.selectedApp
                                            setting: modelData
                                            locked: modelData.locked === true
                                        }
                                    }
                                }
                            }

                            Item { width: 1; height: 2 }
                        }
                    }

                    Rectangle {
                        visible: flick.contentHeight > flick.height
                        anchors.right: parent.right
                        anchors.rightMargin: Style.px(1)
                        width: Style.px(3)
                        radius: width / 2
                        color: Style.controlEdge
                        height: Math.max(Style.px(24), flick.height * flick.height / Math.max(1, flick.contentHeight))
                        y: flick.contentY + (flick.height - height) * (flick.contentY / Math.max(1, flick.contentHeight - flick.height))
                    }
                }
            }
        }
    }
}
