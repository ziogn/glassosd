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

    Left is one of seven categories; right shows that category's controls,
    key names and explanations. The first five write through NotifyConfig
    (the popup position and margins live in [Appearance]) and the theme
    category through ThemeConfig; NotifyConfig touches only its own keys in
    ~/.config/glassosdrc, ThemeConfig edits the selected custom theme file or
    AccentColor, and both read the file again before writing. Application
    management lists applications and services from AppCatalog and edits each
    app's [Rule app-<id>] group through AppSettings, with the same controls
    and validation as the global rows.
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
            label: i18n("Theme"),
            theme: true,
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
    readonly property bool appsCategory: categories[categoryIndex].apps === true

    readonly property var accentPresets: [
        "#3daee9", "#2ecc71", "#f1c40f", "#e67e22",
        "#e91e63", "#9b59b6", "#e74c3c"
    ]

    readonly property string errorText: {
        const parts = []
        if (NotifyConfig.error !== "")
            parts.push(NotifyConfig.error)
        if (ThemeConfig.error !== "")
            parts.push(ThemeConfig.error)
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
            font.family: Style.bodyFamily
            font.pointSize: Style.fontSize - 1
            inputMethodHints: Qt.ImhDigitsOnly
            selectByMouse: true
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
            font.family: Style.bodyFamily
            font.pointSize: Style.fontSize - 3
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
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 1
                        font.weight: Style.titleWeight
                        wrapMode: Text.WordWrap
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Style.px(6)

                        Text {
                            Layout.fillWidth: true
                            text: row.fieldKey
                            color: Style.foregroundDim
                            font.family: Style.bodyFamily
                            font.pointSize: Style.fontSize - 3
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
                                font.family: Style.bodyFamily
                                font.pointSize: Style.fontSize - 4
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
                font.family: Style.bodyFamily
                font.pointSize: Style.fontSize - 3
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

                            Rectangle {
                                anchors.centerIn: parent
                                width: Style.px(6)
                                height: width
                                radius: width / 2
                                color: Style.accent
                                visible: option.selected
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
                            font.family: Style.bodyFamily
                            font.pointSize: Style.fontSize - 2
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
                Layout.fillWidth: true
                visible: row.errorText !== ""
                text: row.errorText
                color: Style.critical
                font.family: Style.bodyFamily
                font.pointSize: Style.fontSize - 3
                wrapMode: Text.WordWrap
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
            font.family: Style.bodyFamily
            font.pointSize: Style.fontSize - 1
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
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 1
                        font.weight: Style.titleWeight
                        wrapMode: Text.WordWrap
                    }

                    Text {
                        Layout.fillWidth: true
                        text: field.styleKey
                        color: Style.foregroundDim
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 3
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
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 1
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
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 1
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
                        font.family: Style.bodyFamily
                        font.pointSize: Style.fontSize - 3
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                text: field.detail
                color: Style.foregroundDim
                font.family: Style.bodyFamily
                font.pointSize: Style.fontSize - 3
                wrapMode: Text.WordWrap
            }

            Text {
                Layout.fillWidth: true
                visible: field.errorText !== ""
                text: field.errorText
                color: Style.critical
                font.family: Style.bodyFamily
                font.pointSize: Style.fontSize - 3
                wrapMode: Text.WordWrap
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
        if (categories[index].apps === true) {
            selectedApp = ""
            AppCatalog.reload()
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
                    font.family: Style.titleFamily
                    font.pointSize: Style.fontSize + 3
                    font.weight: Style.titleWeight
                    font.letterSpacing: Style.titleLetterSpacing
                }

                Text {
                    Layout.fillWidth: true
                    text: i18n("Changes are saved directly to ~/.config/glassosdrc")
                    color: Style.foregroundDim
                    font.family: Style.bodyFamily
                    font.pointSize: Style.fontSize - 3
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
            visible: view.errorText !== ""
            Layout.fillWidth: true
            implicitHeight: errorLabel.implicitHeight + Style.px(14)
            radius: Style.px(8)
            color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.16)
            border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.5)
            border.width: 1

            Text {
                id: errorLabel
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Style.px(7)
                text: view.errorText
                color: Style.foreground
                font.family: Style.bodyFamily
                font.pointSize: Style.fontSize - 2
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
                        border.color: selected ? Style.controlEdge : "transparent"
                        border.width: 1

                        Rectangle {
                            visible: categoryButton.selected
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
                            font.family: Style.bodyFamily
                            font.pointSize: Style.fontSize - 2
                            font.bold: categoryButton.selected
                            wrapMode: Text.WordWrap
                        }

                        MouseArea {
                            id: categoryHover
                            anchors.fill: parent
                            hoverEnabled: true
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
                    font.family: Style.titleFamily
                    font.pointSize: Style.fontSize + 1
                    font.weight: Style.titleWeight
                    font.letterSpacing: Style.titleLetterSpacing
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
                            width: flick.width - Style.px(5)
                            /* Elevated cards need room for their shadow to
                               read instead of being covered by the next row. */
                            spacing: Style.cardShadowEnabled ? Style.px(24) : Style.px(8)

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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 1
                                        font.weight: Style.titleWeight
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Theme")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Dark or light determines the program's default colours; colours explicitly set in a theme file take precedence. Most built-in themes are designed for dark mode, so light mode mainly affects the parts not overridden by a theme.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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

                                                Rectangle {
                                                    anchors.centerIn: parent
                                                    width: Style.px(6)
                                                    height: width
                                                    radius: width / 2
                                                    color: Style.accent
                                                    visible: schemeOption.selected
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
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 2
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
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 1
                                                font.weight: Style.titleWeight
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("ThemeFile")
                                                color: Style.foregroundDim
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 3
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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }

                                    Rectangle {
                                        visible: !view.currentThemeListed
                                        Layout.fillWidth: true
                                        implicitHeight: missingThemeLabel.implicitHeight + Style.px(12)
                                        radius: Style.px(8)
                                        color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.14)
                                        border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.45)
                                        border.width: 1

                                        Text {
                                            id: missingThemeLabel
                                            anchors.left: parent.left
                                            anchors.right: parent.right
                                            anchors.verticalCenter: parent.verticalCenter
                                            anchors.leftMargin: Style.px(8)
                                            anchors.rightMargin: Style.px(8)
                                            text: i18n("The configured theme file is not in the search path: %1", ThemeConfig.currentTheme)
                                            color: Style.foreground
                                            font.family: Style.bodyFamily
                                            font.pointSize: Style.fontSize - 3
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

                                                Rectangle {
                                                    anchors.centerIn: parent
                                                    width: Style.px(6)
                                                    height: width
                                                    radius: width / 2
                                                    color: Style.accent
                                                    visible: themeOption.selected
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
                                                    font.family: Style.bodyFamily
                                                    font.pointSize: Style.fontSize - 2
                                                    font.bold: themeOption.selected
                                                    elide: Text.ElideRight
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: themeOption.modelData.path
                                                    color: Style.foregroundDim
                                                    font.family: Style.bodyFamily
                                                    font.pointSize: Style.fontSize - 4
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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 1
                                                font.weight: Style.titleWeight
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: i18n("AccentColor")
                                                color: Style.foregroundDim
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 3
                                            }
                                        }

                                        Text {
                                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                                            text: ThemeConfig.accentOverridden ? i18n("Overrides the theme accent colour") : i18n("Follows the theme accent colour")
                                            color: Style.foregroundDim
                                            font.family: Style.bodyFamily
                                            font.pointSize: Style.fontSize - 4
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Used for progress bars, switches and selection states. It is dimmed automatically in light mode for readability; click \"Follow theme\" to clear the override and use the theme file's accent instead.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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
                                        Layout.fillWidth: true
                                        visible: accentField.errorText !== ""
                                        text: accentField.errorText
                                        color: Style.critical
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Enter #rgb or #rrggbb and press Enter to save.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 4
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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 1
                                        font.weight: Style.titleWeight
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: ThemeConfig.stylePath !== "" ? ThemeConfig.stylePath : i18n("No custom theme file selected")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
                                        elide: Text.ElideMiddle
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Edit component colours, corners and typography in the selected theme file. Saving writes only that key to the JSON file and reloads the theme immediately; the built-in default and other theme files are never changed.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }

                                    Rectangle {
                                        visible: !ThemeConfig.styleEditable
                                        Layout.fillWidth: true
                                        implicitHeight: styleMessageLabel.implicitHeight + Style.px(12)
                                        radius: Style.px(8)
                                        color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.14)
                                        border.color: Qt.rgba(Style.critical.r, Style.critical.g, Style.critical.b, 0.45)
                                        border.width: 1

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
                                            font.family: Style.bodyFamily
                                            font.pointSize: Style.fontSize - 3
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

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "font.family"
                                            title: i18n("Font family")
                                            detail: i18n("Font family used for glassosd text.")
                                            kind: "text"
                                            placeholder: "Noto Sans"
                                        }

                                        StyleField {
                                            Layout.fillWidth: true
                                            styleKey: "font.size"
                                            title: i18n("Font size")
                                            detail: i18n("Base font size in points (1–512). An Appearance FontSize value overrides this when set.")
                                            kind: "number"
                                            minimum: 1
                                            maximum: 512
                                            unit: i18n("pt")
                                            placeholder: "11"
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: i18n("Press Enter to save. Colours accept #rgb, #rrggbb, #rrggbbaa, rgba(r, g, b, a) or an @reference. Numbers accept 0–512.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 4
                                        wrapMode: Text.WordWrap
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
                                            font.family: Style.bodyFamily
                                            font.pointSize: Style.fontSize - 3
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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 1
                                        font.weight: Style.titleWeight
                                    }

                                    Text {
                                        visible: AppCatalog.applications.length === 0
                                        width: parent.width
                                        text: i18n("No applications found.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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
                                                        font.family: Style.bodyFamily
                                                        font.pointSize: Style.fontSize - 1
                                                        font.weight: Style.titleWeight
                                                        elide: Text.ElideRight
                                                    }

                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: appRow.modelData.detail
                                                        color: Style.foregroundDim
                                                        font.family: Style.bodyFamily
                                                        font.pointSize: Style.fontSize - 3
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
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 1
                                        font.weight: Style.titleWeight
                                    }

                                    Text {
                                        visible: AppCatalog.services.length === 0
                                        width: parent.width
                                        text: i18n("No system services found.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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
                                                    font.family: Style.bodyFamily
                                                    font.pointSize: Style.fontSize - 1
                                                    font.weight: Style.titleWeight
                                                    elide: Text.ElideRight
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: serviceRow.modelData.detail
                                                    color: Style.foregroundDim
                                                    font.family: Style.bodyFamily
                                                    font.pointSize: Style.fontSize - 3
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
                                                font.family: Style.titleFamily
                                                font.pointSize: Style.fontSize + 1
                                                font.weight: Style.titleWeight
                                                font.letterSpacing: Style.titleLetterSpacing
                                                elide: Text.ElideRight
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: view.selectedAppDetail
                                                color: Style.foregroundDim
                                                font.family: Style.bodyFamily
                                                font.pointSize: Style.fontSize - 3
                                                elide: Text.ElideRight
                                            }
                                        }
                                    }

                                    Text {
                                        width: parent.width
                                        text: i18n("Saved to this app's [Rule app-…] group in ~/.config/glassosdrc, using the same validation as the global settings.")
                                        color: Style.foregroundDim
                                        font.family: Style.bodyFamily
                                        font.pointSize: Style.fontSize - 3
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
