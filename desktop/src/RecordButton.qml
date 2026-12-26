import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

PillButton {
    id: button
    compact: true
    variant: active ? "danger" : "tonal"
    signal activity(string message, string level)
    required property QtObject backend
    required property bool collecting
    property string path: ""
    property double rows: 0
    readonly property bool active: path.length > 0
    enabled: collecting || active
    text: active ? "● 结束录制" : "录制…"
    highlighted: active
    onClicked: active ? finish() : picker.open()
    Component.onCompleted: refresh()
    function refresh() {
        path = backend.capturePath()
        rows = backend.captureRows()
    }
    Timer {
        running: button.active
        interval: 250
        repeat: true
        onTriggered: button.refresh()
    }
    function report(message) {
        details.text = message
        status.open()
    }
    function begin(url) {
        const error = backend.beginCapture(url)
        refresh()
        activity("CSV · " + (error || "开始录制 " + path), error ? "error" : "ok")
        if (error) report(error)
        return !error
    }
    function finish() {
        const saved = path
        const error = backend.endCapture()
        refresh()
        activity("CSV · " + (error || "已保存 " + saved), error ? "error" : "ok")
        report(error || ("已保存 " + saved))
        return !error
    }
    ThemedFileDialog {
        id: picker
        rememberKey: "csv"
        backend: button.backend
        title: "录制到新 CSV 文件"
        saveMode: true
        defaultSuffix: "csv"
        filterItems: [{label: "CSV (*.csv)", exts: "csv"}]
        onFileAccepted: p => button.begin(button.backend.localFile(p))
    }
    Dialog {
        id: status
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(460, (parent?.width || 500)-24)
        title: "CSV 录制"
        modal: true
        background: Rectangle {
            radius: Theme.radiusLg
            color: Theme.glassPopup
            border.color: Theme.glassBorder
        }
        header: Rectangle {
            implicitHeight: 36; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "CSV 录制"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Rectangle {
            implicitHeight: 44; color: "transparent"
            Row {
                anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
                PillButton { compact: true; variant: "primary"; text: "确定"; onClicked: status.close() }
            }
        }
        contentItem: Label {
            id: details
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: Theme.fg
        }
    }
}
