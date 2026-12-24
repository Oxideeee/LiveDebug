import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs as Dialogs

Button {
    id: openButton
    required property QtObject backend
    property bool busy: false
    text: busy ? "载入中…" : "打开…"
    enabled: !busy
    ToolTip.visible: hovered
    ToolTip.text: "在新离线窗口打开工程或 ELF（Ctrl+O）"
    onClicked: picker.open()
    Shortcut {
        sequence: StandardKey.Open
        enabled: openButton.enabled && !picker.visible
        onActivated: picker.open()
    }
    Dialogs.FileDialog {
        id: picker
        title: "打开工程或 ELF · 新离线窗口"
        nameFilters: ["LiveDebug (*.livedebug *.elf *.axf *.ELF *.AXF)", "所有文件 (*)"]
        onAccepted: openButton.loadFile(selectedFile)
    }
    function loadFile(url) {
        if (busy) return
        busy = true
        backend.openProject(url)
    }
    Connections {
        target: openButton.backend
        function onOpenFinished(error) {
            openButton.busy = false
            if (error) {
                failure.text = error
                problem.open()
            }
        }
    }
    Dialog {
        id: problem
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: "打开失败"
        width: Math.min(480, parent.width - 32)
        standardButtons: Dialog.Close
        contentItem: Label {
            id: failure
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
        }
    }
}
