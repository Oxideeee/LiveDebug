import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

Row {
    id: openButton
    required property QtObject backend
    property string projectPath: ""
    property bool busy: false
    enabled: !busy
    spacing: 2
    PillButton {
        compact: true
        text: openButton.busy ? "载入中…" : "打开…"
        ToolTip.visible: hovered
        ToolTip.text: "在新离线窗口打开工程、ELF 或 CSV（Ctrl+O）"
        onClicked: picker.open()
    }
    PillButton {
        compact: true
        variant: "ghost"
        text: "▾"
        Accessible.name: "最近工程与回放"
        ToolTip.visible: hovered
        ToolTip.text: projectPath ? "最近工程与 CSV 回放" : "最近工程"
        onClicked: openButton.showRecent()
    }
    function showRecent() {
        history.paths = backend.recent("list", "")
        history.open()
        return history.paths.length
    }
    Popup {
        id: history
        property var paths: []
        parent: Overlay.overlay
        x: Math.max(0, Math.min(parent.width-width, openButton.mapToItem(parent,0,0).x))
        y: openButton.mapToItem(parent,0,openButton.height).y + 4
        width: Math.min(500, parent.width-16)
        height: Math.min(parent.height-y-8, 96+replayButton.height+Math.max(1,paths.length)*44)
        background: Rectangle {
            radius: Theme.radiusMd
            color: Theme.glassPopup
            border.color: Theme.glassBorder
        }
        Column {
            anchors.fill: parent
            ToolButton {
                id: replayButton
                visible: openButton.projectPath.length>0
                height: visible ? 40 : 0
                text: "按当前工程回放 CSV…"
                onClicked: { history.close(); replayPicker.open() }
            }
            Label { text: "最近工程"; font.bold: true; height: 28 }
            ListView {
                width: parent.width
                height: parent.height-68-replayButton.height
                clip: true
                model: history.paths
                ScrollBar.vertical: ScrollBar {}
                Label { anchors.centerIn: parent; visible: !history.paths.length; text: "暂无最近工程" }
                delegate: Row {
                    required property string modelData
                    width: ListView.view.width
                    height: 44
                    ItemDelegate {
                        width: parent.width-52
                        height: parent.height
                        contentItem: Label {
                            text: modelData
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            verticalAlignment: Text.AlignVCenter
                        }
                        ToolTip.visible: hovered
                        ToolTip.text: modelData
                        onClicked: {
                            history.close()
                            openButton.loadFile(openButton.backend.localFile(modelData))
                        }
                    }
                    ToolButton {
                        text: "×"
                        Accessible.name: "移除记录"
                        ToolTip.visible: hovered
                        ToolTip.text: "仅移除记录"
                        onClicked: history.paths = openButton.backend.recent("remove",modelData)
                    }
                }
            }
            ToolButton {
                text: "清空最近记录"
                enabled: history.paths.length>0
                onClicked: history.paths = openButton.backend.recent("clear","")
            }
        }
    }
    Shortcut {
        sequence: StandardKey.Open
        enabled: openButton.enabled && !picker.visible
        onActivated: picker.open()
    }
    Dialogs.FileDialog {
        id: picker
        title: "打开工程、ELF 或 CSV · 新离线窗口"
        nameFilters: ["LiveDebug (*.livedebug *.elf *.axf *.ELF *.AXF *.csv *.CSV)", "所有文件 (*)"]
        onAccepted: openButton.loadFile(selectedFile)
    }
    Dialogs.FileDialog {
        id: replayPicker
        title: "选择回放数据 · 使用当前工程配置"
        nameFilters: ["LiveDebug CSV (*.csv *.CSV)"]
        onAccepted: openButton.loadReplay(selectedFile)
    }
    signal replayRequested(url file)
    function loadReplay(url) {
        if (busy || !projectPath) return
        busy = true
        replayRequested(url)
    }
    function loadFile(url) {
        if (busy) return
        busy = true
        backend.openProject(url)
    }
    Connections {
        target: openButton.backend
        function onHistoryError(error) {
            problem.title = "最近工程记录不可用"
            failure.text = error
            problem.open()
        }
        function onOpenFinished(error) {
            openButton.busy = false
            if (error) {
                problem.title = "打开失败"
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
