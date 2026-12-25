import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

ColumnLayout {
    id: view
    required property QtObject backend
    required property string projectSource
    required property var initialState
    required property int panelIndex
    required property bool demoMode
    required property bool collecting
    property string deviceHint: ""
    property var discoveredSvds: []
    signal edited(var statePatch)

    property var device: null
    property string loadError: ""
    property bool loading: false
    property int localSeq: 0
    property int activeRequest: 0
    property string svdPath: String(initialState.svd_path || "")
    property bool useMock: svdPath.length === 0 || !!initialState.use_mock_svd
    property string selectedPeriph: String(initialState.periph_name || "")
    property string searchText: String(initialState.search || "")
    property bool autoRefresh: !!initialState.auto
    property bool includeSideEffects: !!initialState.include_side_effects
    property var regValues: ({})
    property var prevValues: ({})
    property var expandedRegs: ({})
    property int refreshCount: 0

    spacing: 6

    function formatHex(val, bits) {
        if (val === null || val === undefined || !isFinite(val)) return "—"
        const width = Math.max(2, Math.ceil((bits || 32) / 4))
        const unsigned = bits <= 32 ? ((val >>> 0).toString(16)) : Math.floor(val).toString(16)
        return "0x" + unsigned.toUpperCase().padStart(width, "0")
    }
    function extractField(regVal, field) {
        if (field.bit_offset < 32 && field.bit_offset + field.bit_width <= 32) {
            const mask = field.bit_width === 32 ? 0xFFFFFFFF : ((1 << field.bit_width) - 1)
            return (((regVal >>> field.bit_offset) & mask) >>> 0)
        }
        const shifted = Math.floor(regVal / Math.pow(2, field.bit_offset))
        return shifted % Math.pow(2, field.bit_width)
    }
    function formatFieldValue(raw, field) {
        if (field.enums && field.enums[String(raw)] !== undefined)
            return field.enums[String(raw)] + " (" + raw + ")"
        if (field.bit_width > 4) {
            const w = Math.max(1, Math.ceil(field.bit_width / 4))
            return "0x" + raw.toString(16).toUpperCase().padStart(w, "0") + " (" + raw + ")"
        }
        return String(raw)
    }
    function bitRangeLabel(field) {
        return field.bit_width <= 1
            ? "[" + field.bit_offset + "]"
            : "[" + (field.bit_offset + field.bit_width - 1) + ":" + field.bit_offset + "]"
    }
    function isWriteOnly(reg) {
        return reg.access === "WO" || reg.access === "WO1"
    }
    function emitEdit() {
        edited({
            svd_path: svdPath,
            use_mock_svd: useMock,
            periph_name: selectedPeriph,
            search: searchText,
            auto: autoRefresh,
            include_side_effects: includeSideEffects
        })
    }
    function requestLoad(path, mock) {
        svdPath = mock ? "" : String(path || "")
        useMock = mock || svdPath.length === 0
        loading = true
        loadError = ""
        regValues = ({})
        prevValues = ({})
        expandedRegs = ({})
        activeRequest = (panelIndex + 1) * 100000 + (++localSeq)
        backend.loadSvd(activeRequest, projectSource, useMock ? "" : svdPath)
    }
    function restore() {
        svdPath = String(initialState.svd_path || "")
        useMock = svdPath.length === 0 || !!initialState.use_mock_svd
        selectedPeriph = String(initialState.periph_name || "")
        searchText = String(initialState.search || "")
        autoRefresh = !!initialState.auto
        includeSideEffects = !!initialState.include_side_effects
        requestLoad(svdPath, useMock)
    }
    readonly property bool liveReadable: demoMode || (!!backend && backend.isHardware())
    function refreshRegisters() {
        if (!device || !liveReadable) return
        const cur = currentPeripheral
        if (!cur) return
        const addrs = []
        for (const reg of cur.registers) {
            if (isWriteOnly(reg)) continue
            if (reg.read_action && !includeSideEffects) continue
            addrs.push(reg.addr)
        }
        const raw = JSON.parse(backend.readSvdRegisters(JSON.stringify(addrs)))
        const next = Object.assign({}, regValues)
        const prev = Object.assign({}, regValues)
        for (const reg of cur.registers) {
            if (isWriteOnly(reg)) continue
            if (reg.read_action && !includeSideEffects) {
                delete next[String(reg.addr)]
                continue
            }
            const k = String(reg.addr)
            if (raw[k] !== undefined) next[k] = raw[k]
        }
        prevValues = prev
        regValues = next
        ++refreshCount
    }
    function toggleExpand(name) {
        const copy = Object.assign({}, expandedRegs)
        copy[name] = !copy[name]
        expandedRegs = copy
    }

    Connections {
        target: view.backend
        function onSvdLoaded(reqId, jsonText) {
            if (reqId !== view.activeRequest) return
            view.loading = false
            const parsed = JSON.parse(jsonText)
            if (!parsed.ok) {
                view.loadError = parsed.error || "SVD 加载失败"
                view.device = null
                return
            }
            view.loadError = ""
            view.device = parsed
            const periphs = parsed.peripherals || []
            if (!periphs.some(p => p.name === view.selectedPeriph))
                view.selectedPeriph = periphs.length ? periphs[0].name : ""
            if (view.liveReadable) view.refreshRegisters()
        }
    }

    Timer {
        interval: 250
        repeat: true
        running: view.visible && view.liveReadable && view.collecting && view.autoRefresh
        onTriggered: view.refreshRegisters()
    }

    Component.onCompleted: {
        discoveredSvds = JSON.parse(backend.discoverSvds(projectSource, deviceHint))
        requestLoad(svdPath, useMock)
    }

    readonly property var filteredPeripherals: {
        if (!device || !device.peripherals) return []
        const q = searchText.trim().toLowerCase()
        if (!q) return device.peripherals
        return device.peripherals.filter(p => {
            if (p.name.toLowerCase().includes(q) || (p.description || "").toLowerCase().includes(q))
                return true
            return (p.registers || []).some(r =>
                r.name.toLowerCase().includes(q) ||
                (r.description || "").toLowerCase().includes(q) ||
                (r.fields || []).some(f =>
                    f.name.toLowerCase().includes(q) ||
                    (f.description || "").toLowerCase().includes(q)))
        })
    }
    readonly property var currentPeripheral: {
        const list = filteredPeripherals
        if (!list.length) return null
        return list.find(p => p.name === selectedPeriph) || list[0]
    }
    readonly property var registerRows: {
        const p = currentPeripheral
        if (!p) return []
        const q = searchText.trim().toLowerCase()
        const pMatches = !q || p.name.toLowerCase().includes(q) || (p.description || "").toLowerCase().includes(q)
        const rows = []
        for (const reg of (p.registers || [])) {
            const fields = reg.fields || []
            const rMatches = pMatches || reg.name.toLowerCase().includes(q) || (reg.description || "").toLowerCase().includes(q)
            const matchedFields = q ? fields.filter(f =>
                f.name.toLowerCase().includes(q) || (f.description || "").toLowerCase().includes(q)) : fields
            if (!rMatches && !matchedFields.length) continue
            const expanded = !!expandedRegs[reg.name] || (q.length > 0 && !rMatches && matchedFields.length > 0)
            rows.push({kind: "reg", reg: reg, expanded: expanded, hasFields: fields.length > 0})
            if (expanded) {
                for (const field of (rMatches ? fields : matchedFields))
                    rows.push({kind: "field", reg: reg, field: field})
            }
        }
        return rows
    }

    Dialogs.FileDialog {
        id: svdPicker
        title: "选择 CMSIS-SVD 描述文件"
        nameFilters: ["CMSIS-SVD (*.svd *.SVD *.xml *.XML)"]
        onAccepted: {
            view.requestLoad(view.backend.localPath(selectedFile), false)
            view.emitEdit()
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        PillButton {
            compact: true
            text: "内置示例"
            highlighted: view.useMock
            onClicked: { view.requestLoad("", true); view.emitEdit() }
        }
        ComboBox {
            visible: view.discoveredSvds.length > 0
            Layout.preferredWidth: 185
            implicitHeight: 28
            model: ["本机 SVD (" + view.discoveredSvds.length + ")…"].concat(view.discoveredSvds.map(x => x.label))
            contentItem: Text { leftPadding: 10; text: parent.displayText; font.pixelSize: 12; color: Theme.fg; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight }
            background: Rectangle { radius: Theme.radiusPill; color: Theme.entryBg; border.color: Theme.glassBorder }
            onActivated: i => {
                if (i <= 0) return
                const item = view.discoveredSvds[i - 1]
                if (item?.path) {
                    view.requestLoad(item.path, false)
                    view.emitEdit()
                }
            }
        }
        PillButton {
            compact: true
            text: "导入 .svd…"
            onClicked: svdPicker.open()
        }
        Label {
            Layout.fillWidth: true
            elide: Text.ElideMiddle
            textFormat: Text.PlainText
            color: view.loadError ? Theme.warn : Theme.accent
            text: view.loading ? "正在解析 SVD…"
                : view.loadError ? view.loadError
                : view.device ? (view.device.name + (view.device.cpu_name ? " · " + view.device.cpu_name : "") +
                    " · " + (view.device.peripherals?.length || 0) + " 外设" + (view.useMock ? "（内置示例）" : ""))
                : "未加载 SVD"
            HoverHandler { id: devHover }
            ToolTip.visible: devHover.hovered && !!view.svdPath
            ToolTip.text: view.svdPath
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        TextField {
            id: searchBox
            Layout.fillWidth: true
            implicitHeight: 28
            placeholderText: "筛选外设 / 寄存器 / 位域…"
            color: Theme.fg
            placeholderTextColor: Theme.muted
            text: view.searchText
            selectByMouse: true
            background: Rectangle { radius: Theme.radiusPill; color: Theme.entryBg; border.color: searchBox.activeFocus ? Theme.primary : Theme.glassBorder }
            onTextEdited: { view.searchText = text; view.emitEdit() }
        }
        CheckBox {
            text: "含读副作用"
            checked: view.includeSideEffects
            palette.windowText: Theme.muted
            ToolTip.visible: hovered
            ToolTip.text: "包含带有 SVD readAction（如清标志/FIFO 出队）的寄存器"
            onToggled: {
                view.includeSideEffects = checked
                view.emitEdit()
                if (view.liveReadable) view.refreshRegisters()
            }
        }
        CheckBox {
            visible: view.liveReadable
            text: "自动"
            checked: view.autoRefresh
            palette.windowText: Theme.muted
            onToggled: { view.autoRefresh = checked; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: "primary"
            text: "刷新"
            enabled: view.liveReadable && !!view.device
            ToolTip.visible: hovered
            ToolTip.text: view.liveReadable ? (view.backend.isHardware() ? "通过 SWD 只读刷新外设寄存器" : "只读刷新模拟外设寄存器") : "当前为离线浏览模式"
            onClicked: view.refreshRegisters()
        }
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: 8
        Rectangle {
            Layout.preferredWidth: 158
            Layout.fillHeight: true
            color: "#101620"
            radius: 6
            border.color: "#2b3b4e"
            clip: true
            ListView {
                id: periphList
                anchors.fill: parent
                anchors.margins: 4
                model: view.filteredPeripherals
                ScrollBar.vertical: ScrollBar {}
                delegate: Rectangle {
                    required property var modelData
                    required property int index
                    readonly property bool selected: view.currentPeripheral?.name === modelData.name
                    width: periphList.width
                    height: 36
                    radius: 4
                    color: selected ? "#264170" : index % 2 ? "#141d2b" : "transparent"
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 6
                        spacing: 0
                        Label {
                            text: modelData.name
                            textFormat: Text.PlainText
                            color: selected ? "#ffffff" : "#e6edf6"
                            font.bold: selected
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        Label {
                            text: view.formatHex(modelData.base_address, 32)
                            textFormat: Text.PlainText
                            color: "#8ea3be"
                            font.pixelSize: 11
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        onClicked: {
                            view.selectedPeriph = modelData.name
                            view.emitEdit()
                            if (view.demoMode) view.refreshRegisters()
                        }
                    }
                }
            }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: "#101620"
            radius: 6
            border.color: "#2b3b4e"
            clip: true
            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 4
                spacing: 2
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Label { Layout.preferredWidth: 130; text: "寄存器 / 位域"; color: "#8ea3be"; font.bold: true; leftPadding: 6 }
                    Label { Layout.preferredWidth: 94; text: "地址 / 位段"; color: "#8ea3be"; font.bold: true }
                    Label { Layout.preferredWidth: 118; text: "数值"; color: "#8ea3be"; font.bold: true }
                    Label { Layout.fillWidth: true; text: "说明"; color: "#8ea3be"; font.bold: true }
                    Label { Layout.preferredWidth: 40; text: "权限"; color: "#8ea3be"; font.bold: true }
                    Label { Layout.preferredWidth: 86; text: "复位值"; color: "#8ea3be"; font.bold: true }
                }
                ListView {
                    id: regList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: view.registerRows
                    ScrollBar.vertical: ScrollBar {}
                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        readonly property bool isReg: modelData.kind === "reg"
                        readonly property var reg: modelData.reg
                        readonly property var field: isReg ? null : modelData.field
                        readonly property string addrKey: String(reg.addr)
                        readonly property bool hasVal: view.regValues[addrKey] !== undefined
                        readonly property var regVal: view.regValues[addrKey]
                        readonly property bool changed: isReg && hasVal && view.prevValues[addrKey] !== undefined && view.prevValues[addrKey] !== regVal
                        readonly property bool skippedSide: isReg && !!reg.read_action && !view.includeSideEffects
                        width: regList.width
                        height: 28
                        color: isReg ? (index % 2 ? "#162030" : "#1a2638") : "#121a26"
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: isReg ? 6 : 22
                            anchors.rightMargin: 6
                            spacing: 6
                            Label {
                                Layout.preferredWidth: isReg ? 124 : 108
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                color: isReg ? "#e6edf6" : "#b9cbe0"
                                font.bold: isReg
                                text: isReg
                                    ? ((modelData.hasFields ? (modelData.expanded ? "▾ " : "▸ ") : "  ") + reg.name)
                                    : field.name
                            }
                            Label {
                                Layout.preferredWidth: 94
                                textFormat: Text.PlainText
                                color: "#8ea3be"
                                text: isReg ? view.formatHex(reg.addr, 32) : view.bitRangeLabel(field)
                            }
                            Label {
                                Layout.preferredWidth: 118
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                color: changed ? "#ffb46a" : skippedSide ? "#ffb46a" : hasVal ? "#62dfce" : "#7b8fa8"
                                text: {
                                    if (isReg) {
                                        if (view.isWriteOnly(reg)) return "只写 (WO)"
                                        if (skippedSide) return "跳过(" + reg.read_action + ")"
                                        return hasVal ? view.formatHex(regVal, reg.size_bits) : "—"
                                    }
                                    if (!hasVal || skippedSide || view.isWriteOnly(reg)) return "—"
                                    return view.formatFieldValue(view.extractField(regVal, field), field)
                                }
                            }
                            Label {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                color: "#acbdd5"
                                text: isReg ? (reg.description || "") : (field.description || "")
                                HoverHandler { id: descHover }
                                ToolTip.visible: descHover.hovered && text.length > 0
                                ToolTip.text: text
                            }
                            Label {
                                Layout.preferredWidth: 40
                                textFormat: Text.PlainText
                                color: "#8ea3be"
                                text: isReg ? reg.access : field.access
                            }
                            Label {
                                Layout.preferredWidth: 86
                                textFormat: Text.PlainText
                                color: "#8ea3be"
                                text: isReg ? view.formatHex(reg.reset_value, reg.size_bits) : ""
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            enabled: isReg && modelData.hasFields
                            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                            onClicked: view.toggleExpand(reg.name)
                        }
                    }
                }
            }
        }
    }
}
