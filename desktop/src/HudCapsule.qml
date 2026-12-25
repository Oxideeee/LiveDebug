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
    required property var valueFormatter // function(watch) -> string
    required property var typeFormatter  // function(watch) -> string
    required property var formats

    signal openSymbolPalette()
    signal openManualWatch()
    signal toggleWriteUnlock(bool unlocked)
    signal writeRequested(var watch, string currentText)
    signal formatChanged(var watch, string fmt)
    signal jumpMemoryRequested(var watch)
    signal sourceRequested(var watch)
    signal removeRequested(var watch)
    signal positionCommitted(int hx, int hy, bool collapsed)

    property bool collapsed: false
    property real savedX: 16
    property real savedY: 380
    readonly property int expandedWidth: Math.min(340, Math.max(248, (parent?.width || 900) * 0.30))
    readonly property int expandedHeight: Math.min(360, Math.max(116, Math.min(watches.length, 8) * 34 + 62))

    x: Math.max(8, Math.min(savedX, Math.max(8, (parent?.width || 900) - width - 8)))
    y: Math.max(8, Math.min(savedY, Math.max(8, (parent?.height || 600) - height - 8)))
    width: collapsed ? 196 : expandedWidth
    height: collapsed ? 36 : expandedHeight
    radius: Theme.radiusLg
    color: Theme.glassPopup
    border.width: 1
    border.color: Theme.glassBorder
    clip: true

    Behavior on width { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on height { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on color { ColorAnimation { duration: Theme.animMs } }

    // Subtle M3 top sheen gradient
    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0.0; color: Theme.withAlpha(Theme.primary, Theme.isDark ? 0.11 : 0.08) }
            GradientStop { position: 0.35; color: "transparent" }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Drag header bar
        Rectangle {
            Layout.fillWidth: true
            height: 36
            color: Theme.withAlpha(Theme.statusBg, 0.72)
            radius: Theme.radiusLg

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 8
                spacing: 6

                Label {
                    text: "⋮⋮"
                    color: Theme.muted
                    font.pixelSize: 13
                    font.bold: true
                    MouseArea {
                        id: dragArea
                        anchors.fill: parent
                        anchors.margins: -6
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
                Label {
                    text: "监视胶囊 · " + hud.watches.length
                    color: Theme.fg
                    font.pixelSize: 12
                    font.bold: true
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    MouseArea {
                        anchors.fill: parent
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
                    ToolTip.text: "安全锁：解锁后点击变量值可在线写入真机"
                    onClicked: hud.toggleWriteUnlock(!hud.writeUnlocked)
                }
                PillButton {
                    visible: !hud.collapsed
                    compact: true
                    implicitHeight: 22
                    text: "＋"
                    variant: "primary"
                    ToolTip.visible: hovered
                    ToolTip.text: "添加变量 (Ctrl+K)"
                    onClicked: hud.openSymbolPalette()
                }
                PillButton {
                    compact: true
                    implicitHeight: 22
                    text: hud.collapsed ? "▸" : "▾"
                    variant: "ghost"
                    onClicked: {
                        hud.collapsed = !hud.collapsed
                        hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                    }
                }
            }
        }

        // Variable list
        ListView {
            visible: !hud.collapsed
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 6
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
                radius: Theme.radiusSm
                color: rowHover.hovered ? Theme.withAlpha(Theme.hover, 0.7)
                     : (index % 2 === 0 ? Theme.withAlpha(Theme.entryBg, 0.45) : "transparent")
                HoverHandler { id: rowHover }

                readonly property string valText: {
                    const _t = hud.tick
                    return hud.live ? hud.valueFormatter(modelData) : hud.typeFormatter(modelData)
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 6
                    spacing: 6

                    Rectangle {
                        width: 7; height: 7; radius: 4
                        color: modelData.color || Theme.primary
                    }
                    Label {
                        text: modelData.watch_name || modelData.name || "—"
                        color: Theme.fg
                        font.pixelSize: 12
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        textFormat: Text.PlainText
                    }
                    Label {
                        text: rowItem.valText
                        color: hud.live ? Theme.warn : Theme.accent
                        font.family: "monospace"
                        font.pixelSize: 12
                        font.bold: hud.live
                        Layout.maximumWidth: 132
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

            Label {
                anchors.centerIn: parent
                visible: hud.watches.length === 0
                text: "按 Ctrl+K 或点击 ＋ 添加变量"
                color: Theme.muted
                font.pixelSize: 12
            }
        }
    }
}
