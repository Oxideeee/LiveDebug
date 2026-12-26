import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_dialogs.py::HistoryDialog (virtual paginated viewer + CSV export)
Dialog {
    id: dlg
    title: "实时采样历史"
    modal: false
    anchors.centerIn: parent
    width: Math.min(820, (parent?.width || 860) - 32)
    height: Math.min(580, (parent?.height || 620) - 32)
    header: Rectangle {
        implicitHeight: 38
        radius: Theme.radiusLg
        color: Theme.headBg
        Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
        Label { anchors.centerIn: parent; text: "实时采样历史 — Live Debug"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
    }

    required property QtObject backend

    signal exportStatus(string message)
    function openExport() { exportDialog.open() }
    property bool exportable: false
    property int totalRows: 0
    property var columns: []
    property int pageOffset: 0
    readonly property int pageSize: 200
    property var pageRows: []
    property string statusMsg: ""

    function refresh(jumpEnd) {
        try {
            const sum = JSON.parse(backend.historySummary())
            exportable = !!sum.exportable
            totalRows = Number(sum.rows || 0)
            columns = sum.columns || []
            if (jumpEnd) pageOffset = Math.max(0, totalRows - pageSize)
            else pageOffset = Math.max(0, Math.min(pageOffset, Math.max(0, totalRows - 1)))
            pageRows = totalRows > 0 ? JSON.parse(backend.historySlice(pageOffset, pageSize)) : []
        } catch (e) {
            totalRows = 0; pageRows = []
        }
    }

    onOpened: refresh(true)

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.glassPopup
        border.color: Theme.glassBorder
    }

    ThemedFileDialog {
        id: exportDialog
        rememberKey: "csv"
        parent: dlg.parent
        backend: dlg.backend
        title: "导出历史采样到 CSV"
        saveMode: true
        defaultName: "Ozone_DataSampling.csv"
        defaultSuffix: "csv"
        filterItems: [{label: "CSV (*.csv)", exts: "csv"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => {
            dlg.statusMsg = "正在导出 CSV…"
            dlg.exportStatus(dlg.statusMsg)
            dlg.backend.exportHistoryCsvOpts(dlg.backend.localFile(p), Theme.csvMode, Theme.csvDecimals)
        }
    }
    Connections {
        target: dlg.backend
        function onHistoryCsvFinished(message) {
            dlg.statusMsg = message
            dlg.exportStatus(message)
        }
    }

    contentItem: ColumnLayout {
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label {
                text: "共 " + dlg.totalRows + " 帧 · " + dlg.columns.length + " 通道"
                color: Theme.fg
                font.bold: true
            }
            Label {
                visible: dlg.totalRows > 0
                text: "(显示 #" + dlg.pageOffset + " .. #" + Math.min(dlg.totalRows - 1, dlg.pageOffset + dlg.pageSize - 1) + ")"
                color: Theme.muted
                font.pixelSize: 12
            }
            Item { Layout.fillWidth: true }
            PillButton { compact: true; text: "首页"; enabled: dlg.pageOffset > 0; onClicked: { dlg.pageOffset = 0; dlg.refresh(false) } }
            PillButton { compact: true; text: "◀ 上页"; enabled: dlg.pageOffset > 0; onClicked: { dlg.pageOffset = Math.max(0, dlg.pageOffset - dlg.pageSize); dlg.refresh(false) } }
            PillButton { compact: true; text: "下页 ▶"; enabled: dlg.pageOffset + dlg.pageSize < dlg.totalRows; onClicked: { dlg.pageOffset = Math.min(Math.max(0, dlg.totalRows - dlg.pageSize), dlg.pageOffset + dlg.pageSize); dlg.refresh(false) } }
            PillButton { compact: true; text: "最新"; enabled: dlg.totalRows > 0; onClicked: dlg.refresh(true) }
            PillButton { compact: true; variant: "primary"; text: "导出 CSV…"; enabled: dlg.exportable; onClicked: dlg.openExport() }
        }

        // Table header
        Rectangle {
            Layout.fillWidth: true
            height: 28
            radius: Theme.radiusSm
            color: Theme.statusBg
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 8
                Label { Layout.preferredWidth: 68; text: "Index"; color: Theme.muted; font.bold: true; font.pixelSize: 11 }
                Label { Layout.preferredWidth: 86; text: "Time (s)"; color: Theme.muted; font.bold: true; font.pixelSize: 11 }
                Repeater {
                    model: dlg.columns.slice(0, 8)
                    Label {
                        required property string modelData
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        text: modelData
                        color: Theme.accent
                        font.bold: true
                        font.pixelSize: 11
                    }
                }
            }
        }

        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 2
            model: dlg.pageRows
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                width: ListView.view.width
                height: 24
                radius: 4
                color: index % 2 ? Theme.withAlpha(Theme.entryBg, 0.45) : "transparent"
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    Label { Layout.preferredWidth: 68; font.family: "monospace"; font.pixelSize: 11; color: Theme.muted; text: String(modelData.index) }
                    Label { Layout.preferredWidth: 86; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: Number(modelData.t).toFixed(4) }
                    Repeater {
                        model: (modelData.values || []).slice(0, 8)
                        Label {
                            required property var modelData
                            Layout.fillWidth: true
                            font.family: "monospace"
                            font.pixelSize: 11
                            color: Theme.fg
                            elide: Text.ElideRight
                            text: modelData === null || modelData === undefined ? "—" : Number(modelData).toPrecision(6).replace(/\.?0+$/, "")
                        }
                    }
                }
            }
            Label {
                anchors.centerIn: parent
                visible: dlg.totalRows === 0
                text: "暂无实时采样历史（请先连接并点击 ▶ 运行）"
                color: Theme.muted
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Label { Layout.fillWidth: true; color: Theme.ok; font.pixelSize: 12; text: dlg.statusMsg; elide: Text.ElideMiddle }
            PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: dlg.close() }
        }
    }
}
