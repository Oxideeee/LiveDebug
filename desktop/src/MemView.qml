import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

ColumnLayout {
    id: view
    required property QtObject backend
    required property var initialState
    required property var symbols
    required property bool demoMode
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
    property string statusText: ""

    spacing: 6

    function formatAddr(a) {
        return "0x" + ((a >>> 0).toString(16).toUpperCase().padStart(8, "0"))
    }
    function parseAddr(txt) {
        const s = String(txt || "").trim().replace(/_/g, "")
        if (!s) return NaN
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
        emitEdit()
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
    readonly property bool liveReadable: demoMode || (!!backend && backend.isHardware())
    function refreshMemory() {
        if (!liveReadable) {
            rows = []
            statusText = "离线浏览模式（连接模拟或真机探针后可读取内存页）"
            return
        }
        const res = JSON.parse(backend.readMemoryPage(baseAddr, pageSize, unitBytes, lastRawHex))
        if (!res.ok) {
            statusText = res.error || "读取失败"
            return
        }
        lastRawHex = res.raw_hex || ""
        rows = res.rows || []
        statusText = (backend.isHardware() ? "[SWD] " : "") +
                     formatAddr(baseAddr) + " .. " + formatAddr((baseAddr + pageSize - 1) >>> 0) +
                     "  (" + pageSize + " B · " + (unitBytes * 8) + "-bit LE)"
    }
    function exportTo(url) {
        const msg = backend.exportMemory(url, baseAddr, lastRawHex, unitBytes)
        statusText = msg.startsWith("导出失败") ? msg : ("已导出 " + msg)
        return !msg.startsWith("导出失败")
    }

    Timer {
        interval: 250
        repeat: true
        running: view.visible && view.liveReadable && view.collecting && view.autoRefresh
        onTriggered: view.refreshMemory()
    }

    Component.onCompleted: {
        addrEdit.text = formatAddr(baseAddr)
        refreshMemory()
    }

    Dialogs.FileDialog {
        id: exportDialog
        title: "导出内存页 (.txt / .bin)"
        fileMode: Dialogs.FileDialog.SaveFile
        options: Dialogs.FileDialog.DontConfirmOverwrite
        defaultSuffix: "txt"
        nameFilters: ["Hex 文本 (*.txt)", "原始二进制 (*.bin)"]
        onAccepted: view.exportTo(selectedFile)
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        Label { text: "地址"; color: "#acbdd5" }
        ThemedTextField {
            id: addrEdit
            Layout.preferredWidth: 120
            implicitHeight: 28
            onAccepted: {
                const v = view.parseAddr(text)
                if (isFinite(v)) view.jumpTo(v, "")
                else view.statusText = "无效地址: " + text
            }
        }
        PillButton {
            compact: true
            text: "定位"
            onClicked: {
                const v = view.parseAddr(addrEdit.text)
                if (isFinite(v)) view.jumpTo(v, "")
                else view.statusText = "无效地址: " + addrEdit.text
            }
        }
        PillButton {
            compact: true
            text: "◀"
            Layout.preferredWidth: 32
            onClicked: view.jumpTo(Math.max(0, view.baseAddr - view.pageSize), "")
        }
        PillButton {
            compact: true
            text: "▶"
            Layout.preferredWidth: 32
            onClicked: view.jumpTo((view.baseAddr + view.pageSize) >>> 0, "")
        }
        ThemedComboBox {
            Layout.fillWidth: true
            model: ["跳转符号…"].concat((view.symbols || []).filter(s => !s.member).slice(0, 200).map(s => s.name + "  " + s.addr))
            onActivated: i => {
                if (i <= 0) return
                const sym = (view.symbols || []).filter(s => !s.member)[i - 1]
                const v = view.parseAddr(sym?.addr)
                if (isFinite(v)) view.jumpTo(v, sym.name)
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        ThemedComboBox {
            Layout.preferredWidth: 96
            model: ["8-bit", "16-bit", "32-bit"]
            currentIndex: view.unitBytes === 4 ? 2 : view.unitBytes === 2 ? 1 : 0
            onActivated: i => {
                view.unitBytes = [1, 2, 4][i]
                view.emitEdit()
                view.refreshMemory()
            }
        }
        ThemedComboBox {
            Layout.preferredWidth: 96
            model: ["128 B", "256 B", "512 B", "1024 B", "2048 B", "4096 B"]
            currentIndex: Math.max(0, [128, 256, 512, 1024, 2048, 4096].indexOf(view.pageSize))
            onActivated: i => {
                view.pageSize = [128, 256, 512, 1024, 2048, 4096][i]
                view.lastRawHex = ""
                view.emitEdit()
                view.refreshMemory()
            }
        }
        ThemedCheckBox {
            visible: view.liveReadable
            text: "自动"
            checked: view.autoRefresh
            onToggled: { view.autoRefresh = checked; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: "primary"
            text: "刷新"
            enabled: view.liveReadable
            onClicked: view.refreshMemory()
        }
        PillButton {
            compact: true
            text: "导出…"
            enabled: view.lastRawHex.length > 0
            onClicked: exportDialog.open()
        }
        Label {
            Layout.fillWidth: true
            elide: Text.ElideMiddle
            textFormat: Text.PlainText
            color: "#8ea3be"
            text: view.statusText
        }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: "#101620"
        radius: 6
        border.color: "#2b3b4e"
        clip: true
        ListView {
            id: hexList
            anchors.fill: parent
            anchors.margins: 6
            model: view.rows
            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                required property var modelData
                required property int index
                width: hexList.width
                height: 22
                spacing: 8
                Label {
                    Layout.preferredWidth: 92
                    textFormat: Text.PlainText
                    font.family: "monospace"
                    color: "#62dfce"
                    text: modelData.addr
                }
                Row {
                    Layout.fillWidth: true
                    spacing: 6
                    Repeater {
                        model: modelData.cells
                        Label {
                            required property var modelData
                            textFormat: Text.PlainText
                            font.family: "monospace"
                            color: modelData.changed ? "#ffb46a" : "#e6edf6"
                            font.bold: !!modelData.changed
                            text: modelData.text
                        }
                    }
                }
                Label {
                    Layout.preferredWidth: 145
                    textFormat: Text.PlainText
                    font.family: "monospace"
                    color: "#8ea3be"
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

    RowLayout {
        visible: !!view.backend && view.backend.isHardware()
        Layout.fillWidth: true
        spacing: 6
        Label { text: "写入字节"; color: Theme.muted; font.pixelSize: 12 }
        ThemedTextField {
            id: memWriteEdit
            Layout.fillWidth: true
            implicitHeight: 28
            placeholderText: "从当前基址写入 HEX 字节，如 01 02 03 04"
        }
        PillButton {
            compact: true
            variant: "danger"
            text: "写入 SWD"
            enabled: memWriteEdit.text.trim().length > 0
            onClicked: {
                const err = view.backend.writeMemoryBytes(view.baseAddr, memWriteEdit.text)
                view.statusText = err ? ("写入失败 · " + err) : ("已写入 " + view.formatAddr(view.baseAddr))
                if (!err) view.refreshMemory()
            }
        }
    }
}
