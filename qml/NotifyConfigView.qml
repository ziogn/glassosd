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

    Left is one of five categories; right shows that category's controls,
    key names and explanations. The first four write through NotifyConfig and
    the theme category through ThemeConfig; both change only their own key in
    ~/.config/glassosdrc and read the file again before writing.
*/
Item {
    id: view

    signal backRequested()

    property int categoryIndex: 0
    readonly property var categories: [
        {
            label: "基础显示",
            items: [
                { key: "Enabled", title: "启用通知弹窗", kind: "bool",
                  detail: "是否显示通知弹窗。关闭后通知仍会进入通知中心。" },
                { key: "Limit", title: "同屏最多弹窗数", kind: "int", minimum: 0, unit: "个",
                  detail: "屏幕上同时显示的通知弹窗数量。" },
                { key: "HistoryLength", title: "历史记录保留条数", kind: "int", minimum: 1, unit: "条",
                  detail: "通知中心保留的历史条数，至少为 1；重复通知会折叠成一条计数记录。" },
                { key: "NewestFirst", title: "历史记录最新在上", kind: "bool",
                  detail: "开启后最新通知排在最上方；关闭时按消息线程的方式排在最下方。" },
                { key: "IndicateHidden", title: "显示「还有 N 条」提示", kind: "bool",
                  detail: "弹窗达到上限时，用 +N 提示还有多少条未显示。" }
            ]
        },
        {
            label: "弹窗与超时",
            items: [
                { key: "Timeout", title: "普通弹窗停留时间", kind: "int", minimum: 0, unit: "毫秒",
                  detail: "普通通知弹窗的停留时间；0 表示一直显示到手动关闭。通知自带超时设置时以通知为准。" },
                { key: "TimeoutLow", title: "低优先级停留时间", kind: "int", minimum: 0, unit: "毫秒",
                  detail: "低优先级通知弹窗的停留时间；0 表示一直显示到手动关闭。" },
                { key: "TimeoutCritical", title: "紧急弹窗停留时间", kind: "int", minimum: 0, unit: "毫秒",
                  detail: "紧急通知弹窗的停留时间；0 表示一直显示到手动关闭。" },
                { key: "HoverPause", title: "鼠标悬停时暂停关闭", kind: "bool",
                  detail: "指针停留在弹窗上时保持显示，移开后继续计时。" },
                { key: "SnoozeMinutes", title: "稍后提醒时长", kind: "int", minimum: 0, unit: "分钟",
                  detail: "点击弹窗上的稍后提醒按钮后，延迟多少分钟再次显示。" }
            ]
        },
        {
            label: "分组与空闲",
            items: [
                { key: "CoalesceThreshold", title: "合并所需条数", kind: "int", minimum: 0, unit: "条",
                  detail: "同一应用在合并时间窗口内收到多少条通知后合并为一张卡片。" },
                { key: "CoalesceWindowMs", title: "合并时间窗口", kind: "int", minimum: 0, unit: "毫秒",
                  detail: "同一应用的通知参与合并的时间窗口长度。" },
                { key: "AutoCollapseOver", title: "自动折叠的分组条数", kind: "int", minimum: 0, unit: "条",
                  detail: "分组达到多少条通知后，通知中心默认将其折叠显示。" },
                { key: "IdleThresholdMs", title: "判定离开的空闲时间", kind: "int", minimum: 0, unit: "毫秒",
                  detail: "超过这段时间没有输入后，glassosd 认为你已离开。" },
                { key: "QuietWhileBusy", title: "忙碌时收起通知", kind: "bool",
                  detail: "应用请求屏幕保持不熄灭时，暂缓显示通知。" }
            ]
        },
        {
            label: "隐私与集成",
            items: [
                { key: "JobProgress", title: "显示文件操作进度卡片", kind: "bool", restart: true,
                  detail: "显示 KDE 文件复制、移动、解压等进度卡片，以及浏览器和 Steam 的任务栏进度。卡片只读，暂停和取消要在 plasmashell 里操作。" },
                { key: "AppProgress", title: "显示应用任务栏进度卡片", kind: "bool", restart: true,
                  detail: "显示终端中 apt、cargo、systemd 等没有 KDE 任务的进度卡片；需要先启用 JobProgress。" },
                { key: "LockscreenPrivacy", title: "锁屏时通知显示方式", kind: "enum",
                  detail: "锁屏时通知的显示方式：show 完整显示，hide-content 隐藏摘要和正文，hide 不显示但保留记录。应用自带的锁屏隐私请求始终优先。",
                  choices: ["show", "hide-content", "hide"] },
                { key: "Portal", title: "由 glassosd 处理门户通知", kind: "bool", restart: true,
                  detail: "是否直接处理沙箱应用通过 xdg-desktop-portal 发送的通知；关闭时转发给其他通知守护进程。" }
            ]
        },
        {
            label: "主题",
            theme: true,
            items: []
        }
    ]
    readonly property var currentItems: categories[categoryIndex].items
    readonly property bool themeCategory: categories[categoryIndex].theme === true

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
        return parts.join("\n")
    }

    /* Built-in defaults first, then the files found in the search path. A
       file configured by absolute path is still selected, but it is not
       listed here; currentThemeListed flags that for the warning row. */
    readonly property var themeChoices: {
        const out = [{
            name: "",
            title: "内置默认",
            path: "不加载主题文件，使用程序内置的深色/浅色配色",
            selected: ThemeConfig.currentTheme === ""
        }]
        const list = ThemeConfig.themes
        for (let i = 0; i < list.length; ++i) {
            const entry = list[i]
            out.push({
                name: entry.name,
                title: entry.name,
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

    /* A numeric field with an explicit unit. Invalid input is rejected before
       reaching the config file, the field returns to the stored value, and the
       reason stays under the control until the next valid edit. */
    component NumberField: Rectangle {
        id: field
        property string configKey: ""
        property int currentValue: 0
        property int minimum: 0
        property string unit: ""
        signal numberCommitted(int value)
        signal validationFailed(string message)

        readonly property bool hasUnit: unit !== ""
        implicitWidth: Style.px(74) + (hasUnit ? unitText.implicitWidth + Style.px(8) : 0)
        implicitHeight: Style.px(32)
        radius: Style.px(8)
        color: numberInput.activeFocus ? Style.controlFillHover : Style.controlFill
        border.color: numberInput.activeFocus ? Style.accent : Style.controlEdge
        border.width: 1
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
            selectedTextColor: "white"
            font.family: Style.fontFamily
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
            font.family: Style.fontFamily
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
                validationFailed("请输入非负整数")
                numberInput.text = String(currentValue)
                return
            }
            const value = Number(raw)
            if (!Number.isSafeInteger(value) || value > 2147483647) {
                validationFailed("数值过大")
                numberInput.text = String(currentValue)
                return
            }
            if (value < minimum) {
                validationFailed(minimum > 0 ? "不能小于 " + minimum : "不能小于 0")
                numberInput.text = String(currentValue)
                return
            }
            numberInput.text = String(value)
            numberCommitted(value)
        }
    }

    /* One setting: title and key on the left, the control on the right for
       booleans and numbers; enum choices sit below the explanation. */
    component SettingRow: Rectangle {
        id: row
        property var setting: ({ key: "", title: "", detail: "", kind: "bool", minimum: 0, unit: "", choices: [], restart: false })
        property string errorText: ""

        readonly property string fieldKey: setting.key
        readonly property var current: NotifyConfig.values[fieldKey]

        implicitHeight: rowContent.implicitHeight + Style.px(20)
        radius: Style.px(10)
        color: Style.entryCard
        border.color: Style.entryCardEdge
        border.width: 1

        function commitValue(next) {
            /* NotifyConfig writes the key and reports failures through its
               error property; values is replaced only after the read-back
               succeeds, so controls keep the old value on a failed write. */
            errorText = ""
            return NotifyConfig.setValue(fieldKey, next)
        }

        function choiceLabel(value) {
            if (value === "show")
                return "show · 完整显示"
            if (value === "hide-content")
                return "hide-content · 隐藏内容"
            if (value === "hide")
                return "hide · 完全隐藏"
            return value
        }

        ColumnLayout {
            id: rowContent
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
                    Layout.alignment: Qt.AlignTop
                    spacing: Style.px(2)

                    Text {
                        Layout.fillWidth: true
                        text: row.setting.title
                        color: Style.foreground
                        font.family: Style.fontFamily
                        font.pointSize: Style.fontSize - 1
                        font.bold: true
                        wrapMode: Text.WordWrap
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Style.px(6)

                        Text {
                            Layout.fillWidth: true
                            text: row.fieldKey
                            color: Style.foregroundDim
                            font.family: Style.fontFamily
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
                                text: "重启后生效"
                                color: Style.accent
                                font.family: Style.fontFamily
                                font.pointSize: Style.fontSize - 4
                            }
                        }
                    }
                }

                Toggle {
                    visible: row.setting.kind === "bool"
                    Layout.alignment: Qt.AlignTop | Qt.AlignRight
                    checked: row.setting.kind === "bool" && row.current === true
                    onToggled: row.commitValue(!checked)
                }

                NumberField {
                    id: numberField
                    visible: row.setting.kind === "int"
                    Layout.alignment: Qt.AlignTop | Qt.AlignRight
                    configKey: row.fieldKey
                    currentValue: row.setting.kind === "int" ? Number(row.current) : 0
                    minimum: row.setting.kind === "int" ? row.setting.minimum : 0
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
                font.family: Style.fontFamily
                font.pointSize: Style.fontSize - 3
                wrapMode: Text.WordWrap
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
                        radius: Style.px(8)
                        color: selected ? Style.controlFill
                                        : (optionHover.containsMouse ? Style.controlFillHover : "transparent")
                        border.color: selected ? Style.accent : Style.controlEdge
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
                            border.color: option.selected ? Style.accent : Style.foregroundDim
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
                            font.family: Style.fontFamily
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
                font.family: Style.fontFamily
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
        color: colorInput.activeFocus ? Style.controlFillHover : Style.controlFill
        border.color: colorInput.activeFocus ? Style.accent : Style.controlEdge
        border.width: 1
        Behavior on color { ColorAnimation { duration: 100 } }

        function resetText() {
            colorInput.text = currentValue
        }

        function commit() {
            const raw = colorInput.text.trim()
            if (!/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(raw)) {
                errorText = "请输入 #rgb 或 #rrggbb 格式的颜色"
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
            selectedTextColor: "white"
            font.family: Style.fontFamily
            font.pointSize: Style.fontSize - 1
            inputMethodHints: Qt.ImhNoPredictiveText
            maximumLength: 7
            selectByMouse: true
            onEditingFinished: field.commit()
            Keys.onReturnPressed: field.commit()
            Keys.onEnterPressed: field.commit()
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
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Style.px(8)

        RowLayout {
            Layout.fillWidth: true
            spacing: Style.px(8)

            PanelButton {
                label: "返回"
                onActivated: view.backRequested()
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                Text {
                    Layout.fillWidth: true
                    text: "通知配置"
                    color: Style.foreground
                    font.family: Style.fontFamily
                    font.pointSize: Style.fontSize + 3
                    font.bold: true
                }

                Text {
                    Layout.fillWidth: true
                    text: "修改后直接保存到 ~/.config/glassosdrc"
                    color: Style.foregroundDim
                    font.family: Style.fontFamily
                    font.pointSize: Style.fontSize - 3
                    elide: Text.ElideRight
                }
            }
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
                font.family: Style.fontFamily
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
                            font.family: Style.fontFamily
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
                    font.family: Style.fontFamily
                    font.pointSize: Style.fontSize + 1
                    font.bold: true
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

                        Column {
                            id: settingsColumn
                            width: flick.width - Style.px(5)
                            spacing: Style.px(8)

                            Repeater {
                                model: view.currentItems
                                delegate: SettingRow {
                                    width: settingsColumn.width
                                    setting: modelData
                                }
                            }

                            /* ---- Theme: colour scheme ---------------------- */
                            Rectangle {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: colorSchemeCard.implicitHeight + Style.px(20)
                                radius: Style.px(10)
                                color: Style.entryCard
                                border.color: Style.entryCardEdge
                                border.width: 1

                                ColumnLayout {
                                    id: colorSchemeCard
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Style.px(10)
                                    spacing: Style.px(5)

                                    Text {
                                        Layout.fillWidth: true
                                        text: "配色模式"
                                        color: Style.foreground
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 1
                                        font.bold: true
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: "Theme"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 3
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: "深色或浅色决定程序的默认配色；主题文件里显式写出的颜色优先。内置主题大多按深色设计，浅色模式主要影响未被主题覆盖的部分。"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }

                                    Repeater {
                                        model: [
                                            { value: "dark", label: "深色 · dark" },
                                            { value: "light", label: "浅色 · light" }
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
                                                font.family: Style.fontFamily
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
                            Rectangle {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: themeCard.implicitHeight + Style.px(20)
                                radius: Style.px(10)
                                color: Style.entryCard
                                border.color: Style.entryCardEdge
                                border.width: 1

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
                                                text: "主题文件"
                                                color: Style.foreground
                                                font.family: Style.fontFamily
                                                font.pointSize: Style.fontSize - 1
                                                font.bold: true
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: "ThemeFile"
                                                color: Style.foregroundDim
                                                font.family: Style.fontFamily
                                                font.pointSize: Style.fontSize - 3
                                            }
                                        }

                                        PanelButton {
                                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                                            label: "刷新"
                                            onActivated: ThemeConfig.reload()
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: "位于 ~/.config/glassosd/themes、~/.local/share/glassosd/themes 或 /usr/share/glassosd/themes；同名时排在前面的目录优先。主题文件保存后即时生效，可用 glassosdctl edit-theme 在终端编辑自定义主题。"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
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
                                            text: "当前配置的主题文件不在搜索路径中：" + ThemeConfig.currentTheme
                                            color: Style.foreground
                                            font.family: Style.fontFamily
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
                                                    font.family: Style.fontFamily
                                                    font.pointSize: Style.fontSize - 2
                                                    font.bold: themeOption.selected
                                                    elide: Text.ElideRight
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    text: themeOption.modelData.path
                                                    color: Style.foregroundDim
                                                    font.family: Style.fontFamily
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
                                        text: "搜索路径中没有找到主题文件，当前仅使用内置配色。"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }

                            /* ---- Theme: accent colour ---------------------- */
                            Rectangle {
                                visible: view.themeCategory
                                width: settingsColumn.width
                                implicitHeight: accentCard.implicitHeight + Style.px(20)
                                radius: Style.px(10)
                                color: Style.entryCard
                                border.color: Style.entryCardEdge
                                border.width: 1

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
                                                text: "强调色"
                                                color: Style.foreground
                                                font.family: Style.fontFamily
                                                font.pointSize: Style.fontSize - 1
                                                font.bold: true
                                            }

                                            Text {
                                                Layout.fillWidth: true
                                                text: "AccentColor"
                                                color: Style.foregroundDim
                                                font.family: Style.fontFamily
                                                font.pointSize: Style.fontSize - 3
                                            }
                                        }

                                        Text {
                                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                                            text: ThemeConfig.accentOverridden ? "已覆盖主题强调色" : "跟随主题强调色"
                                            color: Style.foregroundDim
                                            font.family: Style.fontFamily
                                            font.pointSize: Style.fontSize - 4
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: "用于进度、开关和选中状态。浅色模式下会自动压暗以保证可读性；点击「跟随主题」可清除覆盖，改用主题文件的 accent。"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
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
                                            label: "跟随主题"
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
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 3
                                        wrapMode: Text.WordWrap
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: "输入 #rgb 或 #rrggbb 后按回车保存。"
                                        color: Style.foregroundDim
                                        font.family: Style.fontFamily
                                        font.pointSize: Style.fontSize - 4
                                        wrapMode: Text.WordWrap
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
