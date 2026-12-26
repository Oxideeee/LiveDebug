import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Dialog {
    id: dlg
    required property QtObject backend
    property var info: ({})
    property string status: ""
    property bool failed: false
    property bool applied: false
    title: "发现新版本 · Live Debug"
    modal: true
    anchors.centerIn: parent
    width: Math.min(540, (parent?.width || 580) - 32)
    height: Math.min(390, (parent?.height || 430) - 32)
    padding: 18
    closePolicy: applyPoll.running ? Popup.NoAutoClose : Popup.CloseOnEscape
    header: Item { visible: false; height: 0 }
    footer: Item { visible: false; height: 0 }
    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.winBg
        border.color: Theme.glassBorder
    }

    function showUpdate(result) {
        if (visible) return
        info = result
        applied = false
        failed = false
        status = result.can_apply ? "" : "请打开发布页下载新版。"
        notes.cursorPosition = 0
        open()
    }

    function skip() {
        const saved = JSON.parse(backend.saveUiConfig(JSON.stringify({skipped_update_version: info.latest})))
        if (saved.ok) {
            Theme.loadPayload(saved)
            close()
        } else {
            failed = true
            status = "无法保存跳过设置：" + saved.error
        }
    }

    function handleApply(result) {
        applyPoll.running = result.state === "running"
        failed = result.state === "error"
        applied = result.ok
        status = applyPoll.running ? "正在检查工作区并拉取更新…" : result.message
    }

    Timer {
        id: applyPoll
        repeat: true
        interval: 100
        onTriggered: dlg.handleApply(JSON.parse(dlg.backend.pollUpdateApply()))
    }

    contentItem: ColumnLayout {
        spacing: 10
        RowLayout {
            Label {
                Layout.fillWidth: true
                text: dlg.title
                font.pixelSize: 18
                font.weight: Font.DemiBold
                color: Theme.fg
            }
            PillButton {
                compact: true; variant: "ghost"; text: "✕"
                enabled: !applyPoll.running
                onClicked: dlg.close()
            }
        }
        Label {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            text: "当前版本：v" + (dlg.info.current || "")
                + (dlg.info.current_commit ? " (" + dlg.info.current_commit + ")" : "")
                + "   →   最新版本：v" + String(dlg.info.latest || "").replace(/^[vV]/, "")
            color: Theme.accent
            font.weight: Font.DemiBold
        }
        Label {
            text: "安装方式：" + (dlg.info.install_mode === "git" ? "Git 仓库"
                : dlg.info.install_mode === "source_zip" ? "源码包" : "安装包/可执行文件")
                + (dlg.info.behind_commits ? " · 远程有 " + dlg.info.behind_commits + " 个新提交" : "")
            color: Theme.muted
        }
        Label { text: "更新日志"; color: Theme.fg; font.weight: Font.DemiBold }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            TextArea {
                id: notes
                readOnly: true
                selectByMouse: true
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                text: dlg.info.notes || "此版本未提供更新日志。"
                color: Theme.fg
                padding: 10
                background: Rectangle { color: Theme.entryBg; radius: Theme.radiusSm }
            }
        }
        Label {
            Layout.fillWidth: true
            visible: text.length > 0
            text: dlg.status
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: dlg.failed ? Theme.danger : Theme.muted
        }
        RowLayout {
            spacing: 6
            PillButton {
                compact: true; variant: "ghost"; text: "跳过此版本"
                enabled: !applyPoll.running && !dlg.applied
                onClicked: dlg.skip()
            }
            PillButton {
                compact: true; variant: "ghost"; text: "打开发布页"
                onClicked: Qt.openUrlExternally(dlg.info.url)
            }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; text: dlg.applied ? "关闭" : "稍后提醒"
                enabled: !applyPoll.running
                onClicked: dlg.close()
            }
            PillButton {
                compact: true; variant: "primary"
                text: applyPoll.running ? "正在更新…" : "立即更新"
                enabled: !!dlg.info.can_apply && !applyPoll.running && !dlg.applied
                onClicked: dlg.handleApply(JSON.parse(dlg.backend.startUpdateApply()))
            }
        }
    }
}
