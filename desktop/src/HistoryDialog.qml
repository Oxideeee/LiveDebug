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
    signal replaySession(string path, string analysis)
    signal sessionSettingsChanged()
    function openSessions() { sessions.open() }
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
            PillButton { compact: true; text: "历史会话…"; onClicked: dlg.openSessions() }
            PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: dlg.close() }
        }
    }

    Popup {
        id: sessions
        objectName: "sessions"
        parent: dlg.parent
        anchors.centerIn: parent
        width: Math.min(980, parent.width - 32)
        height: Math.min(640, parent.height - 32)
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape
        padding: 16
        background: GlassPanel { underlay: true }
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }

        property var recent: []
        property var current: null
        property var names: []
        property var frames: []
        property real offset: 0
        readonly property int limit: 100
        property string storage: ""
        property string message: ""
        property bool failed: false
        property bool busy: false
        property int generation: 0
        readonly property bool validRange: !!current && current.rows > 0 && names.length > 0
            && !!fromField.text.trim() && !!toField.text.trim()
            && isFinite(Number(fromField.text)) && isFinite(Number(toField.text))
            && Number(fromField.text) >= current.start && Number(toField.text) <= current.end
            && Number(fromField.text) <= Number(toField.text)

        function status(text, error = false) {
            message = text
            failed = error
        }

        function request(payload, done) {
            if (busy) return
            busy = true
            status("处理中…")
            const token = ++generation
            dlg.backend.sessionRequest(JSON.stringify(payload), function(json) {
                if (token !== generation) return
                busy = false
                status("")
                const result = JSON.parse(json)
                if (!result.ok) status(result.error || "请求失败", true)
                else done(result)
            })
        }

        function refresh() {
            const id = current?.id
            request({op:"list"}, result => {
                recent = result.sessions
                storage = "已用 " + (result.used / 1048576).toFixed(2) + " MB  ·  " + result.root
                select(recent.find(s => s.id === id) || recent[0] || null)
            })
        }

        function select(item) {
            current = item
            names = item ? item.names.slice() : []
            fromField.text = item ? String(item.start) : ""
            toField.text = item ? String(item.end) : ""
            frames = []
            offset = 0
            if (item?.rows) page(0)
        }

        function page(start) {
            request({op:"page", id:current.id, offset:start, limit:limit}, result => {
                offset = start
                frames = result.rows
                table.positionViewAtBeginning()
            })
        }

        function transfer(op, path) {
            if (!validRange) return
            const payload = {op:op, id:current.id, from:Number(fromField.text), to:Number(toField.text),
                             names:names.length === current.names.length ? [] : names}
            if (op === "export") payload.path = path
            request(payload, result => {
                if (op === "export") {
                    status("已导出 " + result.rows + " 帧到 " + path)
                } else {
                    sessions.close()
                    dlg.close()
                    dlg.replaySession(result.path, JSON.stringify(result.analysis || {}))
                }
            })
        }

        function saveSettings() {
            const gb = Number(capacity.text)
            const days = Number(expiry.text)
            if (!(gb >= 0.1 && gb <= 100 && expiry.text.trim() && Number.isInteger(days)
                  && days >= 0 && days <= 3650)) {
                status("上限为 0.1–100 GB，过期天数为 0–3650 的整数", true)
                return
            }
            const patch = {session_enabled:cache.checked, session_gb:gb, session_days:days}
            const result = JSON.parse(dlg.backend.saveUiConfig(JSON.stringify(patch)))
            if (!result.ok) {
                status(result.error || "保存失败", true)
                return
            }
            Theme.applyConfig(result.config || patch)
            dlg.sessionSettingsChanged()
            status("缓存设置已保存")
        }

        onAboutToShow: {
            cache.checked = Theme.config.session_enabled ?? true
            capacity.text = String(Theme.config.session_gb ?? 5)
            expiry.text = String(Theme.config.session_days ?? 30)
            recent = []
            storage = ""
            select(null)
            refresh()
        }
        onAboutToHide: {
            ++generation
            busy = false
        }

        ThemedFileDialog {
            id: sessionFile
            parent: dlg.parent
            objectName: "sessionFile"
            backend: dlg.backend
            rememberKey: "csv"
            title: "导出历史会话到 CSV"
            saveMode: true
            defaultName: "LiveDebug_session.csv"
            defaultSuffix: "csv"
            filterItems: [{label:"CSV (*.csv)", exts:"csv"}]
            onFileAccepted: path => sessions.transfer("export", path)
        }

        contentItem: ColumnLayout {
            spacing: 10
            RowLayout {
                Label { text: "历史会话"; color: Theme.fg; font.bold: true; font.pixelSize: 16 }
                Label { Layout.fillWidth: true; text: sessions.storage; elide: Text.ElideMiddle; color: Theme.muted }
                PillButton {
                    compact: true; text: "刷新"; enabled: !sessions.busy
                    onClicked: sessions.refresh()
                }
                PillButton { compact: true; text: "关闭"; variant: "ghost"; onClicked: sessions.close() }
            }
            RowLayout {
                enabled: !sessions.busy
                ThemedCheckBox { id: cache; objectName: "cache"; text: "自动缓存" }
                Label { text: "上限 (GB)"; color: Theme.fg }
                ThemedTextField { id: capacity; objectName: "capacity"; Layout.preferredWidth: 80 }
                Label { text: "过期天数（0 不过期）"; color: Theme.fg }
                ThemedTextField { id: expiry; objectName: "expiry"; Layout.preferredWidth: 80 }
                Item { Layout.fillWidth: true }
                PillButton { compact: true; text: "应用并保存"; onClicked: sessions.saveSettings() }
            }
            RowLayout {
                Layout.fillHeight: true
                spacing: 12
                enabled: !sessions.busy
                ListView {
                    Layout.preferredWidth: Math.min(245, sessions.width * 0.28)
                    Layout.fillHeight: true
                    clip: true
                    spacing: 5
                    model: sessions.recent
                    ScrollBar.vertical: ScrollBar {}
                    Label {
                        anchors.centerIn: parent
                        visible: !sessions.recent.length && !sessions.busy
                        text: "暂无历史会话"; color: Theme.muted
                    }
                    delegate: ItemDelegate {
                        required property var modelData
                        width: ListView.view.width
                        height: 74
                        highlighted: sessions.current?.id === modelData.id
                        onClicked: sessions.select(modelData)
                        background: Rectangle {
                            radius: Theme.radiusSm
                            color: parent.highlighted ? Theme.primaryContainer : Theme.statusBg
                        }
                        contentItem: Column {
                            spacing: 3
                            Label {
                                width: parent.width; elide: Text.ElideRight; font.bold: true; color: Theme.fg
                                textFormat: Text.PlainText
                                text: (modelData.favorite ? "★ " : "") + (modelData.label || modelData.id)
                            }
                            Label {
                                color: Theme.muted; font.pixelSize: 12
                                text: Qt.formatDateTime(new Date(modelData.created * 1000), "yyyy-MM-dd hh:mm:ss")
                            }
                            Label {
                                width: parent.width; elide: Text.ElideRight; color: Theme.muted; font.pixelSize: 12
                                text: (modelData.active ? "采集中 · " : "") + (modelData.recovered ? "已恢复 · " : "")
                                      + modelData.rows + " 帧 · " + (modelData.bytes / 1048576).toFixed(2) + " MB"
                            }
                        }
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: !!sessions.current
                    RowLayout {
                        Label { text: "时间 (秒)"; color: Theme.fg }
                        ThemedTextField { id: fromField; objectName: "from"; Layout.fillWidth: true }
                        Label { text: "至"; color: Theme.muted }
                        ThemedTextField { id: toField; objectName: "to"; Layout.fillWidth: true }
                        PillButton {
                            objectName: "favorite"
                            compact: true; text: sessions.current?.favorite ? "取消收藏" : "☆ 收藏"
                            onClicked: {
                                const item = sessions.current
                                sessions.request({op:"favorite", id:item.id, value:!item.favorite}, () => {
                                    const updated = Object.assign({}, item, {favorite:!item.favorite})
                                    sessions.recent = sessions.recent.map(s => s.id === item.id ? updated : s)
                                    sessions.current = updated
                                })
                            }
                        }
                    }
                    RowLayout {
                        PillButton {
                            compact: true; text: "全选"
                            onClicked: sessions.names = sessions.current.names.slice()
                        }
                        ListView {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 36
                            orientation: ListView.Horizontal
                            objectName: "channels"
                            clip: true
                            model: sessions.current?.names || []
                            ScrollBar.horizontal: ScrollBar {}
                            delegate: ThemedCheckBox {
                                required property string modelData
                                text: modelData
                                checked: sessions.names.includes(modelData)
                                onToggled: sessions.names = sessions.current.names.filter(
                                    n => n === modelData ? checked : sessions.names.includes(n))
                            }
                        }
                    }
                    RowLayout {
                        Label {
                            Layout.fillWidth: true; color: sessions.validRange ? Theme.muted : Theme.warn
                            text: !sessions.current?.rows ? "暂无原始帧" : !sessions.names.length ? "请至少选择一个变量"
                                  : !sessions.validRange ? "请检查时间范围" : "已选 " + sessions.names.length + " 个变量"
                            elide: Text.ElideRight
                        }
                        PillButton {
                            objectName: "sessionExport"
                            compact: true; text: "导出 CSV…"; enabled: sessions.validRange
                            onClicked: sessionFile.open()
                        }
                        PillButton {
                            objectName: "replay"
                            compact: true; text: "离线回放"; variant: "primary"; enabled: sessions.validRange
                            onClicked: sessions.transfer("replay")
                        }
                    }
                    RowLayout {
                        Label {
                            Layout.fillWidth: true; color: Theme.fg
                            text: "原始帧  " + (sessions.frames.length ? (sessions.offset + 1) + "–"
                                  + (sessions.offset + sessions.frames.length) : "0") + " / " + (sessions.current?.rows || 0)
                        }
                        PillButton {
                            compact: true; text: "上页"; enabled: sessions.offset > 0
                            onClicked: sessions.page(sessions.offset - sessions.limit)
                        }
                        PillButton {
                            objectName: "next"
                            compact: true; text: "下页"; enabled: sessions.offset + sessions.limit < sessions.current?.rows
                            onClicked: sessions.page(sessions.offset + sessions.limit)
                        }
                    }
                    ListView {
                        id: table
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: sessions.frames
                        contentWidth: 280 + (sessions.current?.names.length || 0) * 160
                        flickableDirection: Flickable.AutoFlickDirection
                        ScrollBar.vertical: ScrollBar {}
                        ScrollBar.horizontal: ScrollBar {}
                        headerPositioning: ListView.OverlayHeader
                        header: Rectangle {
                            z: 1; width: table.contentWidth; height: 26; color: Theme.headBg
                            Row {
                                Repeater {
                                    model: ["索引", "时间 (秒)"].concat(sessions.current?.names || [])
                                    Label {
                                        required property int index
                                        required property string modelData
                                        width: index === 0 ? 120 : 160
                                        text: modelData; textFormat: Text.PlainText; elide: Text.ElideMiddle; color: Theme.accent
                                    }
                                }
                            }
                        }
                        delegate: Row {
                            required property var modelData
                            height: 24
                            Repeater {
                                model: [modelData.index, modelData.t].concat(modelData.values)
                                Label {
                                    required property int index
                                    required property var modelData
                                    width: index === 0 ? 120 : 160
                                    text: modelData ?? "—"; color: Theme.fg; elide: Text.ElideRight
                                    font.family: "monospace"; font.pixelSize: 12
                                }
                            }
                        }
                    }
                }
            }
            Label {
                Layout.fillWidth: true; text: sessions.message; textFormat: Text.PlainText
                color: sessions.failed ? Theme.danger : Theme.muted; elide: Text.ElideMiddle
            }
        }
    }
}
