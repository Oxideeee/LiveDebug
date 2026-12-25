import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Rectangle {
    id: hud
    required property var watches
    required property bool live
    required property bool hardwareConnected
    required property bool writeUnlocked
    required property int tick
    required property var valueFormatter
    required property var typeFormatter
    required property var formats

    signal openSymbolPalette()
    signal openManualWatch()
    signal toggleWriteUnlock(bool unlocked)
    signal writeRequested(var watch, string currentText)
    signal formatChanged(var watch, string fmt)
    signal jumpMemoryRequested(var watch)
    signal sourceRequested(var watch)
    signal removeRequested(var watch)
    signal clearPlotsRequested()
    signal importCsvRequested()
    signal exportCsvRequested()
    signal positionCommitted(int hx, int hy, bool collapsed)

    property bool collapsed: false
    property real savedX: 16
    property real savedY: 44
    readonly property var fallbackColors: ["#62dfce", "#ffa761", "#c5a5ff", "#ff86ad", "#82bcff"]
    readonly property int expandedWidth: Math.min(316, Math.max(256, (parent?.width || 900) * 0.27))
    readonly property int expandedHeight: {
        const listH = watches.length === 0 ? 52 : Math.min(watches.length, 9) * 32 + 12
        return Math.min(410, 38 + listH + 34)
    }

    x: Math.max(8, Math.min(savedX, Math.max(8, (parent?.width || 900) - width - 8)))
    y: Math.max(8, Math.min(savedY, Math.max(8, (parent?.height || 600) - height - 8)))
    width: collapsed ? 156 : expandedWidth
    height: collapsed ? 36 : expandedHeight
    radius: 14
    color: Theme.withAlpha(Theme.headBg, Theme.isDark ? 0.96 : 0.97)
    border.width: 1
    border.color: Theme.glassBorder
    clip: true

    Behavior on width { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on height { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on color { ColorAnimation { duration: Theme.animMs } }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0.0; color: Theme.withAlpha(Theme.primary, Theme.isDark ? 0.09 : 0.07) }
            GradientStop { position: 0.45; color: "transparent" }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Compact drag header matching Python HudWatchOverlay ("⋮ 变量   +  ▾")
        Item {
            Layout.fillWidth: true
            height: 36

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 8
                spacing: 6

                Label {
                    text: "⋮"
                    color: Theme.muted
                    font.pixelSize: 13
                    font.bold: true
                }
                Label {
                    text: hud.watches.length > 0 ? ("变量  " + hud.watches.length) : "变量"
                    color: Theme.fg
                    font.pixelSize: 13
                    font.bold: true
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    MouseArea {
                        anchors.fill: parent
                        anchors.leftMargin: -16
                        cursorShape: Qt.SizeAllCursor
                        property point origin
                        onPressed: mouse => { origin = Qt.point(mouse.x, mouse.y) }
                        onPositionChanged: mouse => {
                            if (!pressed || !hud.parent) return
                            hud.savedX = Math.max(8, Math.min(hud.x + mouse.x - origin.x, hud.parent.width - hud.width - 8))
                            hud.savedY = Math.max(8, Math.min(hud.y + mouse.y - origin.y, hud.parent.height - hud.height - 8))
                        }
                        onReleased: hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                    }
                }
                PillButton {
                    visible: !hud.collapsed && hud.hardwareConnected
                    compact: true
                    implicitHeight: 22
                    text: hud.writeUnlocked ? "写:开" : "写:锁"
                    variant: hud.writeUnlocked ? "danger" : "ghost"
                    ToolTip.visible: hovered
                    ToolTip.text: "安全锁：解锁后可在线修改真机变量"
                    onClicked: hud.toggleWriteUnlock(!hud.writeUnlocked)
                }
                PillButton {
                    visible: !hud.collapsed
                    compact: true
                    variant: "ghost"
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    text: "+"
                    ToolTip.visible: hovered
                    ToolTip.text: "添加变量 (Ctrl+K)"
                    onClicked: hud.openSymbolPalette()
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    text: hud.collapsed ? "▸" : "▾"
                    onClicked: {
                        hud.collapsed = !hud.collapsed
                        hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                    }
                }
            }
        }

        // Variable list body
        Item {
            visible: !hud.collapsed
            Layout.fillWidth: true
            Layout.fillHeight: true

            Label {
                anchors.centerIn: parent
                visible: hud.watches.length === 0
                text: "无变量 (Ctrl+K)"
                color: Theme.muted
                font.pixelSize: 12
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: hud.openSymbolPalette()
                }
            }

            ListView {
                anchors.fill: parent
                anchors.leftMargin: 6
                anchors.rightMargin: 6
                visible: hud.watches.length > 0
                clip: true
                spacing: 2
                model: hud.watches
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    id: rowItem
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    height: 30
                    radius: 8
                    color: rowHover.hovered ? Theme.withAlpha(Theme.hover, 0.72) : "transparent"
                    HoverHandler { id: rowHover }

                    readonly property string valText: {
                        const _t = hud.tick
                        return hud.live ? hud.valueFormatter(modelData) : hud.typeFormatter(modelData)
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 7
                        anchors.rightMargin: 6
                        spacing: 7

                        // Python WatchRowWidget-style vertical 4x15 color pill bar
                        Rectangle {
                            width: 4; height: 15; radius: 2
                            color: modelData.color || hud.fallbackColors[index % hud.fallbackColors.length]
                        }
                        Label {
                            text: modelData.watch_name || modelData.name || "—"
                            color: Theme.fg
                            font.pixelSize: 12
                            font.weight: Font.Medium
                            Layout.fillWidth: true
                            elide: Text.ElideMiddle
                            textFormat: Text.PlainText
                        }
                        Label {
                            text: rowItem.valText
                            color: hud.live ? Theme.fg : Theme.muted
                            font.family: "monospace"
                            font.pixelSize: 12
                            Layout.maximumWidth: 120
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                        }
                        PillButton {
                            visible: hud.hardwareConnected && hud.writeUnlocked && !modelData.is_struct && Number(modelData.count || 1) === 1
                            compact: true
                            implicitHeight: 20
                            text: "写"
                            variant: "danger"
                            onClicked: hud.writeRequested(modelData, rowItem.valText)
                        }
                    }

                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: rowMenu.popup()
                    }
                    Menu {
                        id: rowMenu
                        Menu {
                            id: fmtSubMenu
                            title: "显示格式"
                            Instantiator {
                                model: hud.formats
                                delegate: MenuItem {
                                    required property string modelData
                                    text: modelData
                                    checkable: true
                                    checked: (rowItem.modelData.fmt || "auto") === modelData
                                    onTriggered: hud.formatChanged(rowItem.modelData, modelData)
                                }
                                onObjectAdded: (i, item) => fmtSubMenu.insertItem(i, item)
                                onObjectRemoved: (i, item) => fmtSubMenu.removeItem(item)
                            }
                        }
                        MenuItem {
                            text: "在内存视图中查看地址"
                            onTriggered: hud.jumpMemoryRequested(rowItem.modelData)
                        }
                        MenuItem {
                            visible: !!rowItem.modelData.decl_file && rowItem.modelData.decl_line > 0
                            text: "查看源码声明"
                            onTriggered: hud.sourceRequested(rowItem.modelData)
                        }
                        MenuSeparator {}
                        MenuItem {
                            text: "移除监视项"
                            onTriggered: hud.removeRequested(rowItem.modelData)
                        }
                    }
                }
            }
        }

        // Bottom quick-action footer matching Python ("清空  地址  导入  录制")
        RowLayout {
            visible: !hud.collapsed
            Layout.fillWidth: true
            Layout.leftMargin: 8
            Layout.rightMargin: 8
            Layout.bottomMargin: 6
            spacing: 2
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "清空"
                ToolTip.visible: hovered; ToolTip.text: "重置波形视角与标尺"
                onClicked: hud.clearPlotsRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "@地址"
                ToolTip.visible: hovered; ToolTip.text: "手动添加内存地址监视"
                onClicked: hud.openManualWatch()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导入"
                ToolTip.visible: hovered; ToolTip.text: "打开或回放 CSV 数据"
                onClicked: hud.importCsvRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导出"
                ToolTip.visible: hovered; ToolTip.text: "录制或另存当前工程"
                onClicked: hud.exportCsvRequested()
            }
            Item { Layout.fillWidth: true }
        }
    }
}
