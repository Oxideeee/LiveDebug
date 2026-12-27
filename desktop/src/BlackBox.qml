import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Popup {
    id: panel
    required property QtObject recording
    property bool armed: false
    property var captures: []
    property string notice: ""
    property string exportId: ""
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: false
    focus: true
    width: Math.min(710, (parent?.width || 760) - 32)
    height: Math.min(450, (parent?.height || 510) - 32)
    padding: 18
    enter: PopupMotion {}
    exit: PopupMotion { closing: true }
    background: Rectangle { color: Theme.winBg; radius: 15; border.color: Theme.grid }

    function request(query) {
        const result = JSON.parse(recording.blackboxCommand(JSON.stringify(query)))
        armed = !!result.enabled
        if (result.items && JSON.stringify(result.items) !== JSON.stringify(captures))
            captures = result.items
        if (result.error) notice = result.error
        else if (query.action === "export") notice = "已导出到 " + query.path
        else if (query.action !== "list") notice = ""
    }
    onOpened: request({action:"list"})
    Timer {
        interval: 1500
        running: panel.opened && !saveDialog.visible
        repeat: true
        onTriggered: panel.request({action:"list"})
    }
    ThemedFileDialog {
        id: saveDialog
        backend: panel.recording
        title: "导出黑匣子记录（请选择新文件）"
        rememberKey: "blackbox"
        saveMode: true
        defaultSuffix: "json"
        defaultName: "BlackBox-" + panel.exportId + ".json"
        filterItems: [{label:"JSON (*.json)", exts:"json"}]
        onFileAccepted: p => panel.request({action:"export", id:panel.exportId, path:p})
    }
    contentItem: ColumnLayout {
        spacing: 12
        RowLayout {
            Label { text: "黑匣子"; color: Theme.fg; font.pixelSize: 20; font.bold: true; Layout.fillWidth: true }
            PillButton {
                text: panel.armed ? "停止自动保存" : "启用自动保存"
                variant: panel.armed ? "tonal" : "primary"
                onClicked: panel.request({action:panel.armed ? "disable" : "enable"})
            }
            PillButton { text: "关闭"; variant: "ghost"; onClicked: panel.close() }
        }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: Theme.fg
            text: "沿用示波器触发设置。后窗采满后自动保存原始数据、缺口、频谱和故障上下文。真机诊断报告生成时另存前窗。关闭窗口后继续运行，请留意磁盘空间。"
        }
        ListView {
            id: records
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 6
            model: panel.captures
            ScrollBar.vertical: ScrollBar {}
            Label {
                anchors.centerIn: parent
                visible: records.count === 0
                color: Theme.fg
                text: panel.armed ? "等待示波器触发并采满后窗" : "暂无记录"
            }
            delegate: Rectangle {
                required property var modelData
                width: records.width - 12
                height: 64
                radius: 9
                color: Theme.entryBg
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    ColumnLayout {
                        Layout.fillWidth: true
                        Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            color: Theme.fg
                            text: Qt.formatDateTime(new Date(modelData.created_ms), "yyyy-MM-dd hh:mm:ss") + "    " + (modelData.source || "")
                        }
                        Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            color: Theme.accent
                            text: "触发 " + modelData.trigger.toFixed(6) + " s    " + modelData.frames + " 帧    " + modelData.gaps + " 处缺口"
                        }
                    }
                    PillButton {
                        text: "导出 JSON"
                        compact: true
                        onClicked: { panel.exportId = modelData.id; saveDialog.open() }
                    }
                }
            }
        }
        Label {
            visible: text.length > 0
            text: panel.notice
            textFormat: Text.PlainText
            color: Theme.accent
            Layout.fillWidth: true
            wrapMode: Text.WrapAnywhere
        }
    }
}
