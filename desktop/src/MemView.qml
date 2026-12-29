import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_mem_svd.py::MemViewPanel (Screenshot 10)
ColumnLayout {
    id: view
    signal activity(string message, string level)
    required property QtObject backend
    required property var initialState
    required property var symbols
    required property bool demoMode
    property bool hardwareConnected: false
    required property bool collecting
    signal edited(var statePatch)

    property double baseAddr: Math.max(0, Number(initialState.base_addr ?? 0x20000000))
    property int pageSize: [128, 256, 512, 1024, 2048, 4096].includes(Number(initialState.page_size))
        ? Number(initialState.page_size) : 256
    property int unitBytes: [1, 2, 4].includes(Number(initialState.unit_bytes))
        ? Number(initialState.unit_bytes) : 1
    property bool autoRefresh: !!initialState.auto
    property string lastRawHex: ""
    property var rows: []
    property int changedCount: 0
    property string statusText: ""
    property int selRow: -1
    property int selCol: -1
    property bool editingCell: false

    spacing: 6

    readonly property int colsPerRow: Math.max(1, Math.floor(16 / unitBytes))

    function formatAddr(a) {
        return "0x" + ((a >>> 0).toString(16).toUpperCase().padStart(8, "0"))
    }
    function parseAddr(txt) {
        const s = String(txt || "").trim().replace(/_/g, "")
        if (!/^(0x[0-9a-f]+|[0-9]+)$/i.test(s)) return NaN
        const v = /^0x/i.test(s) ? parseInt(s, 16) : parseInt(s, 10)
        return isFinite(v) && v >= 0 && v <= 0xFFFFFFFF ? (v >>> 0) : NaN
    }
    function emitEdit() {
        edited({
            base_addr: baseAddr,
            page_size: pageSize,
            unit_bytes: unitBytes,
            auto: autoRefresh
        })
    }
    function jumpTo(addr, label) {
        baseAddr = (addr >>> 0)
        addrEdit.text = formatAddr(baseAddr)
        lastRawHex = ""
        selRow = -1; selCol = -1; editingCell = false
        emitEdit()
        const roots = (symbols || []).filter(s => !s.member).slice(0, 200)
        const hitIdx = roots.findIndex(s => (label && s.name === label) || parseAddr(s.addr) === baseAddr)
        if (hitIdx >= 0) symCombo.currentIndex = hitIdx + 1
        if (label) statusText = "定位到 " + label + " (" + formatAddr(baseAddr) + ")"
        refreshMemory()
    }
    function restore() {
        baseAddr = Math.max(0, Number(initialState.base_addr ?? 0x20000000))
        pageSize = [128, 256, 512, 1024, 2048, 4096].includes(Number(initialState.page_size))
            ? Number(initialState.page_size) : 256
        unitBytes = [1, 2, 4].includes(Number(initialState.unit_bytes))
            ? Number(initialState.unit_bytes) : 1
        autoRefresh = !!initialState.auto
        addrEdit.text = formatAddr(baseAddr)
        lastRawHex = ""
        refreshMemory()
    }
    readonly property bool liveReadable: demoMode || hardwareConnected
    onLiveReadableChanged: {
        if (liveReadable) refreshMemory()
        else { autoRefresh = false; refreshMemory() }
    }
    function clearPage() {
        editingCell = false
        selRow = -1
        selCol = -1
        rows = []
        lastRawHex = ""
        changedCount = 0
    }
    onBaseAddrChanged: clearPage()
    onPageSizeChanged: clearPage()
    onUnitBytesChanged: clearPage()
    function refreshMemory() {
        if (!liveReadable) {
            clearPage()
            statusText = "离线浏览模式（连接模拟或真机探针后可读取内存页）"
            return
        }
        if (!Number.isInteger(baseAddr) || baseAddr < 0 || baseAddr + pageSize > 0x100000000) {
            clearPage()
            statusText = "内存页超出 32 位地址范围"
            return
        }
        const res = JSON.parse(backend.readMemoryPage(baseAddr, pageSize, unitBytes, lastRawHex))
        if (!res.ok || res.base_addr !== baseAddr || res.unit_bytes !== unitBytes ||
                res.page_size !== pageSize) {
            clearPage()
            statusText = res.error || "读取失败"
            return
        }
        lastRawHex = res.raw_hex || ""
        rows = res.rows || []
        let chg = 0
        for (const r of rows) {
            for (const c of (r.cells || [])) {
                if (c.changed) chg += unitBytes
            }
        }
        changedCount = chg
        statusText = formatAddr(baseAddr) + ".." + formatAddr((baseAddr + pageSize - 1) >>> 0) +
                     " (" + pageSize + " B)" + (chg > 0 ? (" · 变动 " + chg + " 字节") : "")
    }
    function exportTo(url) {
        const msg = backend.exportMemory(url, baseAddr, lastRawHex, unitBytes)
        statusText = msg.startsWith("导出失败") ? msg : ("已导出 " + msg)
        activity("内存 · " + statusText, msg.startsWith("导出失败") ? "error" : "ok")
        return !msg.startsWith("导出失败")
    }
    function writeCellValue(rowIdx, colIdx, text) {
        if (!liveReadable || !rows[rowIdx]?.cells?.[colIdx] ||
                baseAddr + rowIdx * 16 + (colIdx + 1) * unitBytes > 0x100000000) {
            statusText = "请先重新读取当前内存页"
            return
        }
        const clean = text.trim().replace(/^0x/i, "").replace(/\s+/g, "")
        if (clean.length > unitBytes * 2 || !/^[0-9a-fA-F]+$/.test(clean)) {
            statusText = "无效十六进制: " + text
            activity("内存 · " + statusText, "error")
            return
        }
        const cellAddr = (baseAddr + rowIdx * 16 + colIdx * unitBytes) >>> 0
        // Convert little-endian word hex (e.g. 1234 -> 34 12 for 16-bit) or direct byte for 8-bit
        const padded = clean.padStart(unitBytes * 2, "0")
        const bytes = []
        for (let i = padded.length - 2; i >= 0; i -= 2) bytes.push(padded.slice(i, i + 2))
        const err = backend.writeMemoryBytes(cellAddr, bytes.join(" "))
        statusText = err ? ("写入失败 · " + err) : ("已写入 " + formatAddr(cellAddr) + " = 0x" + padded.toUpperCase())
        activity("内存 · " + statusText, err ? "error" : "ok")
        if (!err) refreshMemory()
    }

    Timer {
        interval: 250
        repeat: true
        running: view.visible && view.liveReadable && view.collecting && view.autoRefresh && !view.editingCell
        onTriggered: view.refreshMemory()
    }

    Component.onCompleted: {
        addrEdit.text = formatAddr(baseAddr)
        refreshMemory()
    }

    ThemedFileDialog {
        id: exportDialog
        rememberKey: "csv"
        backend: view.backend
        title: "导出内存页"
        saveMode: true
        defaultSuffix: "txt"
        filterItems: [{label: "Hex 文本 (*.txt)", exts: "txt"}, {label: "原始二进制 (*.bin)", exts: "bin"}]
        onFileAccepted: p => view.exportTo(view.backend.localFile(p))
    }

    // Row 1: 地址 + hex input + wide symbol dropdown + 8-bit + 256 B (Screenshot 10)
    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        Label { text: "地址"; color: Theme.muted; font.pixelSize: 12 }
        ThemedTextField {
            id: addrEdit
            Layout.preferredWidth: 116
            implicitHeight: 28
            font.family: "monospace"
            onAccepted: {
                const v = view.parseAddr(text)
                if (isFinite(v)) view.jumpTo(v, "")
                else view.statusText = "无效地址: " + text
            }
        }
        ThemedComboBox {
            id: symCombo
            Layout.fillWidth: true
            model: ["选择符号…"].concat((view.symbols || []).filter(s => !s.member).slice(0, 200).map(s => s.name + " (" + s.addr + ")"))
            onActivated: i => {
                if (i <= 0) return
                const sym = (view.symbols || []).filter(s => !s.member)[i - 1]
                const v = view.parseAddr(sym?.addr)
                if (isFinite(v)) view.jumpTo(v, sym.name)
            }
        }
        ThemedComboBox {
            Layout.preferredWidth: 84
            model: ["8-bit", "16-bit", "32-bit"]
            currentIndex: view.unitBytes === 4 ? 2 : view.unitBytes === 2 ? 1 : 0
            onActivated: i => {
                view.unitBytes = [1, 2, 4][i]
                view.emitEdit()
                view.refreshMemory()
            }
        }
        ThemedComboBox {
            Layout.preferredWidth: 84
            model: ["128 B", "256 B", "512 B", "1024 B", "2048 B", "4096 B"]
            currentIndex: Math.max(0, [128, 256, 512, 1024, 2048, 4096].indexOf(view.pageSize))
            onActivated: i => {
                view.pageSize = [128, 256, 512, 1024, 2048, 4096][i]
                view.lastRawHex = ""
                view.emitEdit()
                view.refreshMemory()
            }
        }
    }

    // Row 2: [◀ 上页] [下页 ▶] ... [✓] 自动刷新 [读取] [导出…] (Screenshot 10)
    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        PillButton {
            compact: true
            text: "◀ 上页"
            onClicked: view.jumpTo(Math.max(0, view.baseAddr - view.pageSize), "")
        }
        PillButton {
            compact: true
            text: "下页 ▶"
            enabled: view.baseAddr + view.pageSize <= 0xFFFFFFFF
            onClicked: view.jumpTo(view.baseAddr + view.pageSize, "")
        }
        Item { Layout.fillWidth: true }
        ThemedCheckBox {
            text: "自动刷新"
            checked: view.autoRefresh
            onToggled: { view.autoRefresh = checked; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: "primary"
            text: "读取"
            enabled: view.liveReadable
            onClicked: view.refreshMemory()
        }
        PillButton {
            compact: true
            text: "导出…"
            enabled: view.lastRawHex.length > 0
            onClicked: exportDialog.open()
        }
    }

    // 16-column Hex Table with explicit header ("地址 | +00 .. +0F | ASCII") and in-cell edit (Screenshot 10)
    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: Theme.plotBg
        radius: Theme.radiusSm
        border.color: Theme.withAlpha(Theme.border, 0.5)
        clip: true

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // Column headers
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 26
                color: Theme.headBg
                Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.45) }
                RowLayout {
                    anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                    spacing: 4
                    Label { Layout.preferredWidth: 88; text: "地址"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                    Row {
                        Layout.fillWidth: true
                        spacing: 2
                        Repeater {
                            model: view.colsPerRow
                            Label {
                                required property int index
                                width: view.unitBytes === 1 ? 30 : view.unitBytes === 2 ? 56 : 96
                                horizontalAlignment: Text.AlignHCenter
                                font.family: "monospace"
                                font.pixelSize: 11
                                font.bold: true
                                color: Theme.muted
                                text: "+" + (index * view.unitBytes).toString(16).toUpperCase().padStart(2, "0")
                            }
                        }
                    }
                    Label { Layout.preferredWidth: 146; text: "ASCII"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                }
            }

            ListView {
                id: hexList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: view.rows
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: Rectangle {
                    id: memRow
                    required property var modelData
                    required property int index
                    readonly property int rIdx: index
                    width: hexList.width
                    height: 24
                    color: index % 2 ? Theme.withAlpha(Theme.headBg, 0.32) : "transparent"

                    RowLayout {
                        anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                        spacing: 4
                        Label {
                            Layout.preferredWidth: 88
                            textFormat: Text.PlainText
                            font.family: "monospace"
                            font.pixelSize: 11
                            color: Theme.accent
                            text: modelData.addr
                        }
                        Row {
                            Layout.fillWidth: true
                            spacing: 2
                            Repeater {
                                model: modelData.cells
                                Rectangle {
                                    id: cellBox
                                    required property var modelData
                                    required property int index
                                    readonly property bool selected: view.selRow === memRow.rIdx && view.selCol === index
                                    readonly property bool isEditing: selected && view.editingCell
                                    width: view.unitBytes === 1 ? 30 : view.unitBytes === 2 ? 56 : 96
                                    height: 20
                                    radius: 4
                                    color: selected ? Theme.selBg : cellMa.containsMouse ? Theme.withAlpha(Theme.hover, 0.45) : "transparent"
                                    border.width: selected ? 1 : 0
                                    border.color: Theme.primary

                                    Label {
                                        visible: !cellBox.isEditing
                                        anchors.centerIn: parent
                                        textFormat: Text.PlainText
                                        font.family: "monospace"
                                        font.pixelSize: 11
                                        font.bold: !!modelData.changed || cellBox.selected
                                        color: cellBox.selected ? Theme.containerText : (modelData.changed ? Theme.warn : Theme.fg)
                                        text: modelData.text
                                    }
                                    TextInput {
                                        id: cellEdit
                                        visible: cellBox.isEditing
                                        anchors.fill: parent
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                        font.family: "monospace"
                                        font.pixelSize: 11
                                        color: Theme.containerText
                                        selectByMouse: true
                                        onAccepted: {
                                            view.editingCell = false
                                            view.writeCellValue(memRow.rIdx, cellBox.index, text)
                                        }
                                        Keys.onEscapePressed: view.editingCell = false
                                        onActiveFocusChanged: if (!activeFocus && cellBox.isEditing) view.editingCell = false
                                    }
                                    MouseArea {
                                        id: cellMa
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        visible: !cellBox.isEditing
                                        onClicked: {
                                            view.selRow = memRow.rIdx
                                            view.selCol = cellBox.index
                                            view.editingCell = false
                                        }
                                        onDoubleClicked: {
                                            view.selRow = memRow.rIdx
                                            view.selCol = cellBox.index
                                            if (view.backend && view.backend.isHardware()) {
                                                cellEdit.text = modelData.text
                                                view.editingCell = true
                                                cellEdit.forceActiveFocus()
                                                cellEdit.selectAll()
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Label {
                            Layout.preferredWidth: 146
                            textFormat: Text.PlainText
                            font.family: "monospace"
                            font.pixelSize: 11
                            color: Theme.muted
                            text: modelData.ascii
                        }
                    }
                }
                Label {
                    anchors.centerIn: parent
                    visible: !view.rows.length
                    color: Theme.muted
                    text: view.statusText || "无内存数据"
                }
            }
        }
    }

    // Bottom range & changed byte count ("0x20007588..0x20007687 (256 B) · 变动 87 字节", Screenshot 10)
    Label {
        Layout.fillWidth: true
        font.family: "monospace"
        font.pixelSize: 11
        color: Theme.muted
        elide: Text.ElideRight
        text: view.statusText
    }
}
