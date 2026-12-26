import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

// 3. Animated collapsible bottom log drawer (matches Python log_drawer)
Rectangle {
    required property var projectWindow
    readonly property alias listView: logList
    Layout.fillWidth: true
    property real logDrawerHeight: projectWindow.logDrawerOpen ? 168 : 0
    Layout.preferredHeight: logDrawerHeight
    visible: logDrawerHeight > 0.5
    clip: true
    color: Theme.withAlpha(Theme.winBg, 0.96)
    Behavior on logDrawerHeight { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.glassBorder }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 4
        RowLayout {
            Layout.fillWidth: true
            Label { text: "日志（" + projectWindow.logEntries.length + " 条）"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 22; text: "复制"
                onClicked: projectWindow.recording.copyTable(projectWindow.logEntries.map(e => "[" + e.ts + "] " + e.msg).join("\n"))
            }
            PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "清空"; onClicked: { projectWindow.logEntries = []; projectWindow.unreadLogs = 0 } }
            PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "收起"; onClicked: projectWindow.logDrawerOpen = false }
        }
        ListView {
            id: logList
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: projectWindow.logEntries
            ScrollBar.vertical: ScrollBar {}
            onVisibleChanged: if (visible) Qt.callLater(() => logList.positionViewAtEnd())
            delegate: RowLayout {
                required property var modelData
                width: logList.width - 14
                spacing: 8
                Label {
                    text: "[" + modelData.ts + "]"
                    Layout.alignment: Qt.AlignTop
                    font.family: "monospace"; font.pointSize: Theme.logFontSize
                    color: Theme.muted
                }
                Label {
                    Layout.fillWidth: true
                    text: modelData.msg
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    font.family: "monospace"; font.pointSize: Theme.logFontSize
                    color: modelData.level === "error" ? Theme.danger : modelData.level === "warn" ? Theme.warn :
                           modelData.level === "ok" ? Theme.ok : Theme.fg
                }
            }
        }
    }
}
