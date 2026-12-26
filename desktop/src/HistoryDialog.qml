import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_dialogs.py::HistoryDialog (virtual paginated viewer + CSV export)
Dialog {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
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

    property var quality: ({})
    signal locate(real t)
    // Pin the selected event while new samples arrive, even if the live ring wraps.
    property var pinnedEvent: null
    readonly property var events: quality.events || []
    readonly property var selectedEvent: pinnedEvent || events[events.length-1] || null
    readonly property var intervals: quality.interval_stats
    function clockName(source) {
        return ({"host":"主机", "demo":"模拟", "hss":"HSS 时间戳", "csv":"CSV 时间戳"})[source] || "—"
    }
    function ms(x) {
        return x === null || x === undefined ? "—" : Number(x).toFixed(3)
    }
    function describe(e) {
        if (!e) return ""
        const kind = e.kind === "overflow" ? "队列丢帧 " + e.count :
                     e.kind === "index_gap" ? "索引缺 " + e.count : "超期 · 丢帧数未知"
        return clockName(e.source) + "   " + e.from.toFixed(6) + " – " + e.to.toFixed(6) + " s   " + kind
    }
    function moveEvent(direction) {
        if (!selectedEvent) return
        if (direction < 0) {
            for (let i=events.length-1; i>=0; --i)
                if (events[i].to < selectedEvent.to) { pinnedEvent = events[i]; return }
        } else {
            for (const e of events)
                if (e.to > selectedEvent.to) { pinnedEvent = e; return }
        }
    }
    onEventsChanged: if (!events.length) pinnedEvent = null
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

    onOpened: { pinnedEvent = null; refresh(true) }

    background: GlassPanel {}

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

        Rectangle {
            Layout.fillWidth: true
            visible: !!dlg.quality.source
            implicitHeight: qualityBox.implicitHeight + 16
            radius: Theme.radiusSm
            color: Theme.statusBg
            ColumnLayout {
                id: qualityBox
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 10 }
                spacing: 5
                Label {
                    objectName: "intervalStats"
                    Layout.fillWidth: true
                    color: Theme.fg
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                    text: dlg.clockName(dlg.quality.source) + "间隔 · 当前段  " + (dlg.intervals ?
                        "最小 " + dlg.ms(dlg.intervals.min_ms) + "   均值 " + dlg.ms(dlg.intervals.mean_ms) +
                        "   最大 " + dlg.ms(dlg.intervals.max_ms) + "   最大相邻差 " +
                        dlg.ms(dlg.intervals.max_change_ms) + " ms" : "等待有效样本")
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.muted
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                    text: dlg.quality.source === "csv" ?
                        "索引缺口 " + dlg.quality.csv_index_gaps + " 段 · 无法从文件推断板端丢帧数" :
                        "本次采集   队列丢帧 " + (dlg.quality.queue_drops || 0) +
                        "   超期 " + (dlg.quality.late_intervals || 0) +
                        (dlg.quality.late_threshold_ms ? "   当前阈值 ≥ " + dlg.ms(dlg.quality.late_threshold_ms) + " ms" :
                         "   当前时基无固定超期阈值") + "   板端周期未知"
                }
                RowLayout {
                    visible: !!dlg.selectedEvent
                    Layout.fillWidth: true
                    spacing: 4
                    Label {
                        Layout.fillWidth: true
                        text: dlg.describe(dlg.selectedEvent)
                        color: dlg.selectedEvent?.kind === "overflow" ? Theme.danger : Theme.warn
                        font.pixelSize: 12
                        elide: Text.ElideRight
                    }
                    PillButton {
                        compact: true; text: "上一段"
                        enabled: dlg.events.length > 0 && dlg.events[0].to < dlg.selectedEvent.to
                        onClicked: dlg.moveEvent(-1)
                    }
                    PillButton {
                        compact: true; text: "下一段"
                        enabled: dlg.events.length > 0 && dlg.events[dlg.events.length-1].to > dlg.selectedEvent.to
                        onClicked: dlg.moveEvent(1)
                    }
                    PillButton { compact: true; text: "跟随"; enabled: !!dlg.pinnedEvent; onClicked: dlg.pinnedEvent = null }
                    PillButton {
                        objectName: "locateEvent"
                        compact: true; text: "定位"; variant: "primary"
                        onClicked: {
                            const t = dlg.selectedEvent.to
                            dlg.close()
                            dlg.locate(t)
                        }
                    }
                }
            }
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
