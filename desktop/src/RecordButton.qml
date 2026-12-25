import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

PillButton {
    id: button
    compact: true
    variant: active ? "danger" : "tonal"
    required property QtObject backend
    required property bool collecting
    property string path: ""
    property double rows: 0
    readonly property bool active: path.length > 0
    enabled: collecting || active
    text: active ? "● 结束录制" : "录制…"
    highlighted: active
    ToolTip.visible: hovered
    ToolTip.text: active ? path + "\n" + rows + " 帧" : "录制到新 CSV 文件"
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
        if (error) report(error)
        return !error
    }
    function finish() {
        const saved = path
        const error = backend.endCapture()
        refresh()
        report(error || ("已保存 " + saved))
        return !error
    }
    Dialogs.FileDialog {
        id: picker
        title: "录制到新 CSV 文件"
        fileMode: Dialogs.FileDialog.SaveFile
        options: Dialogs.FileDialog.DontConfirmOverwrite
        defaultSuffix: "csv"
        nameFilters: ["CSV (*.csv *.CSV)"]
        onAccepted: button.begin(selectedFile)
    }
    Dialog {
        id: status
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(460, parent.width-24)
        title: "CSV 录制"
        modal: true
        standardButtons: Dialog.Close
        background: Rectangle {
            radius: Theme.radiusLg
            color: Theme.glassPopup
            border.color: Theme.glassBorder
        }
        contentItem: Label {
            id: details
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: Theme.fg
        }
    }
}
