import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_mem_svd.py::SvdPanel (Screenshot 9)
ColumnLayout {
    id: view
    signal activity(string message, string level)
    required property QtObject backend
    required property string projectSource
    required property var initialState
    required property int panelIndex
    required property bool demoMode
    property bool hardwareConnected: false
    required property bool collecting
    property string deviceHint: ""
    property var discoveredSvds: []
    readonly property var svdChoices: {
        const paths = [""]
        function add(path) {
            if (path && !paths.includes(path)) paths.push(path)
        }
        Theme.recentSvds.forEach(add)
        add(svdPath)
        discoveredSvds.forEach(item => add(item.path))
        return paths
    }
    function recordRecentSvd(path) {
        const recent = [path].concat(Theme.recentSvds.filter(p => p !== path)).slice(0, 12)
        const saved = JSON.parse(backend.saveUiConfig(JSON.stringify({recent_svds: recent})))
        if (saved.ok) Theme.applyConfig({recent_svds: saved.config.recent_svds})
        else statusMsg = saved.error || "保存最近 SVD 失败"
    }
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
    property int lastReadCount: 0
    property string statusMsg: ""

    spacing: 6

    function formatHex(val, bits) {
        if (val === null || val === undefined || !isFinite(val)) return "—"
        const width = Math.max(2, Math.ceil((bits || 32) / 4))
        const unsigned = bits <= 32 ? ((val >>> 0).toString(16)) : Math.floor(val).toString(16)
        return "0x" + unsigned.toUpperCase().padStart(width, "0")
    }
    function formatOffset(reg, periph) {
        const base = Number(periph?.base_address || 0)
        const off = Math.max(0, Number(reg.addr || 0) - base)
        return " (+0x" + off.toString(16).toUpperCase().padStart(2, "0") + ")"
    }
    function formatRegValBoth(val, bits) {
        const u = bits <= 32 ? (val >>> 0) : Math.floor(val)
        return formatHex(val, bits) + " (" + u + ")"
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
    function readHasSideEffects(reg) {
        return !!reg.read_action || (reg.fields || []).some(f => !!f.read_action)
    }
    function isWriteOnly(reg) {
        return reg.access === "WO" || reg.access === "WO1"
    }
    function totalRegCount() {
        if (!device || !device.peripherals) return 0
        let total = 0
        for (const p of device.peripherals) total += (p.registers ? p.registers.length : 0)
        return total
    }
    function parseWriteVal(txt) {
        if (typeof txt !== "string") return NaN
        const s = txt.trim()
        if (!/^(?:0x[0-9a-f](?:_?[0-9a-f])*|0b[01](?:_?[01])*|[0-9](?:_?[0-9])*)$/i.test(s))
            return NaN
        return Number(s.replace(/_/g, ""))
    }
    function fits(v, bits) {
        return Number.isInteger(v) && v >= 0 && v < Math.pow(2, bits)
    }
    function canWriteRegister(reg) {
        return hardwareConnected && !demoMode && !loading
            && ["RW", "RW1", "WO", "WO1"].includes(reg.access)
            && [8, 16, 32].includes(reg.size_bits)
            && fits(reg.addr, 32) && reg.addr % (reg.size_bits / 8) === 0
    }
    function canWriteField(reg, field) {
        return canWriteRegister(reg) && !isWriteOnly(reg) && !reg.read_action
            && !reg.modified_write_values && !field.read_action && !field.modified_write_values
            && !(reg.fields || []).some(f => isWriteOnly(f) || f.read_action || f.modified_write_values)
            && (field.access === "RW" || field.access === "RW1")
            && Number.isInteger(field.bit_offset) && field.bit_offset >= 0
            && Number.isInteger(field.bit_width) && field.bit_width > 0
            && field.bit_offset + field.bit_width <= reg.size_bits
            && fits(regValues[String(reg.addr)], reg.size_bits)
    }
    function rejectWrite(reason) {
        statusMsg = reason
        activity("SVD · " + reason, "error")
    }
    function commitRegisterWrite(reg, text) {
        if (!canWriteRegister(reg)) return rejectWrite("寄存器不可写，或地址、位宽无效")
        const v = parseWriteVal(text)
        if (!fits(v, reg.size_bits)) return rejectWrite("无效或超宽的写入值: " + text)
        const err = backend.writeSvdRegister(reg.addr, v, reg.size_bits)
        statusMsg = err ? ("写入失败 · " + err) : ("已写入 " + reg.name + " = " + formatHex(v >>> 0, reg.size_bits))
        activity("SVD · " + statusMsg, err ? "error" : "ok")
        if (!err) refreshRegisters()
    }
    function commitFieldWrite(reg, field, text) {
        if (!canWriteField(reg, field))
            return rejectWrite("无法安全修改位域，请检查访问权限、副作用、位范围和原值")
        const v = parseWriteVal(text)
        if (!fits(v, field.bit_width)) return rejectWrite("无效或超宽的位域值: " + text)
        const cur = regValues[String(reg.addr)]
        const mask = (Math.pow(2, field.bit_width) - 1) << field.bit_offset
        const nextVal = ((cur & ~mask) | (v << field.bit_offset)) >>> 0
        const err = backend.writeSvdRegister(reg.addr, nextVal, reg.size_bits)
        statusMsg = err ? ("写入位域失败 · " + err) : ("已写入 " + reg.name + "." + field.name + " = " + v)
        activity("SVD · " + statusMsg, err ? "error" : "ok")
        if (!err) refreshRegisters()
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
        lastReadCount = 0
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
    readonly property bool liveReadable: demoMode || hardwareConnected
    onHardwareConnectedChanged: regValues = ({})
    onDemoModeChanged: regValues = ({})
    onLiveReadableChanged: {
        if (liveReadable && device) refreshRegisters()
        else if (!liveReadable) autoRefresh = false
    }
    function refreshRegisters() {
        if (!device || !liveReadable) return
        const cur = currentPeripheral
        if (!cur) return
        const addrs = []
        // Do not read aliases with conflicting widths or bypass a read side effect.
        const widths = new Map()
        const blocked = new Set()
        for (const reg of cur.registers) {
            if ((widths.has(reg.addr) && widths.get(reg.addr) !== reg.size_bits) ||
                    (readHasSideEffects(reg) && !includeSideEffects)) blocked.add(reg.addr)
            widths.set(reg.addr, reg.size_bits)
        }
        for (const reg of cur.registers) {
            if (blocked.has(reg.addr)) continue
            if (isWriteOnly(reg)) continue
            if (readHasSideEffects(reg) && !includeSideEffects) continue
            if ([8,16,32].includes(reg.size_bits) && fits(reg.addr, 32)) addrs.push([reg.addr, reg.size_bits])
        }
        const raw = JSON.parse(backend.readSvdRegisters(JSON.stringify(addrs)))
        const next = {}
        const prev = Object.assign({}, regValues)
        let readOk = 0
        for (const reg of cur.registers) {
            if (isWriteOnly(reg)) continue
            if (readHasSideEffects(reg) && !includeSideEffects) {
                delete next[String(reg.addr)]
                continue
            }
            const k = String(reg.addr)
            if (!blocked.has(reg.addr) && raw[k] !== undefined) {
                next[k] = raw[k]
                ++readOk
            }
        }
        prevValues = prev
        regValues = next
        lastReadCount = readOk
        statusMsg = cur.name + ": 已读取 " + readOk + " 个寄存器"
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
                view.activity("SVD · " + view.loadError, "error")
                view.device = null
                return
            }
            view.loadError = ""
            view.device = parsed
            view.activity("已加载 SVD · " + (parsed.path || parsed.name || "Mock") + " · " + view.totalRegCount() + " 个寄存器", "ok")
            if (!parsed.mock && parsed.path) {
                view.svdPath = parsed.path
                view.recordRecentSvd(parsed.path)
            }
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
        if (!svdPath && discoveredSvds.length > 0 && !initialState.use_mock_svd) {
            requestLoad(discoveredSvds[0].path, false)
        } else {
            requestLoad(svdPath, useMock)
        }
    }
    onDeviceHintChanged: {
        discoveredSvds = JSON.parse(backend.discoverSvds(projectSource, deviceHint))
        if (useMock && !svdPath && !initialState.use_mock_svd && discoveredSvds.length > 0) {
            requestLoad(discoveredSvds[0].path, false)
        }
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

    ThemedFileDialog {
        id: svdPicker
        rememberKey: "svd"
        backend: view.backend
        title: "选择 CMSIS-SVD 文件"
        filterItems: [{label: "CMSIS-SVD (*.svd *.xml)", exts: "svd,xml"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => {
            view.requestLoad(p, false)
            view.emitEdit()
        }
    }

    // Row 1: SVD + full-width SVD picker combo + 导入… + "STM32F401x · 46 外设 / 673 寄存器" (Screenshot 9)
    RowLayout {
        Layout.fillWidth: true
        spacing: 8
        Label { text: "SVD"; color: Theme.muted; font.pixelSize: 12 }
        ThemedComboBox {
            Layout.fillWidth: true
            model: view.svdChoices.map(path => !path ? "内置示例 SVD (STM32F4)"
                : (Theme.recentSvds.includes(path) ? "最近 · " : "") + path.split(/[\\/]/).pop() + " · " + path)
            currentIndex: view.useMock ? 0 : view.svdChoices.indexOf(view.svdPath)
            onActivated: i => {
                const path = view.svdChoices[i]
                view.requestLoad(path, !path)
                view.emitEdit()
            }
        }
        PillButton {
            compact: true
            text: "导入…"
            onClicked: svdPicker.open()
        }
        Label {
            textFormat: Text.PlainText
            font.pixelSize: 12
            color: view.loadError ? Theme.warn : Theme.muted
            text: view.loading ? "正在解析 SVD…"
                : view.loadError ? view.loadError
                : view.device ? (view.device.name + " · " + (view.device.peripherals?.length || 0) + " 外设 / " + view.totalRegCount() + " 寄存器")
                : "未加载 SVD"
        }
    }

    // Row 2: search + 含读副作用 + 自动刷新 + 刷新 (Screenshot 9)
    RowLayout {
        Layout.fillWidth: true
        spacing: 8
        ThemedTextField {
            id: searchBox
            Layout.fillWidth: true
            implicitHeight: 28
            placeholderText: "筛选外设 / 寄存器 / 位域…"
            text: view.searchText
            onTextEdited: { view.searchText = text; view.emitEdit() }
        }
        ThemedCheckBox {
            text: "含读副作用"
            checked: view.includeSideEffects
            onToggled: {
                view.includeSideEffects = checked
                view.emitEdit()
                if (view.liveReadable) view.refreshRegisters()
            }
        }
        ThemedCheckBox {
            text: "自动刷新"
            checked: view.autoRefresh
            onToggled: { view.autoRefresh = checked; view.emitEdit() }
        }
        PillButton {
            compact: true
            text: "刷新"
            enabled: view.liveReadable && !!view.device
            onClicked: view.refreshRegisters()
        }
    }

    // Split view: compact single-line peripheral list + 6-column register/bitfield tree table
    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: 8

        Rectangle {
            Layout.preferredWidth: 196
            Layout.fillHeight: true
            color: Theme.plotBg
            radius: Theme.radiusSm
            border.color: Theme.withAlpha(Theme.border, 0.5)
            clip: true
            ListView {
                id: periphList
                anchors.fill: parent
                anchors.margins: 4
                model: view.filteredPeripherals
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: Rectangle {
                    required property var modelData
                    required property int index
                    readonly property bool selected: view.currentPeripheral?.name === modelData.name
                    width: periphList.width
                    height: 24
                    radius: 5
                    color: selected ? Theme.selBg : pMa.containsMouse ? Theme.withAlpha(Theme.hover, 0.5) : "transparent"
                    Label {
                        anchors { fill: parent; leftMargin: 8; rightMargin: 6 }
                        verticalAlignment: Text.AlignVCenter
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                        font.pixelSize: 12
                        font.bold: selected
                        color: selected ? Theme.containerText : Theme.fg
                        text: modelData.name + " " + view.formatHex(modelData.base_address, 32)
                    }
                    MouseArea {
                        id: pMa
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: {
                            view.selectedPeriph = modelData.name
                            view.emitEdit()
                            if (view.liveReadable) view.refreshRegisters()
                        }
                    }
                }
            }
        }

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
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 28
                    color: Theme.headBg
                    Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.45) }
                    RowLayout {
                        anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                        spacing: 6
                        Label { Layout.preferredWidth: 120; text: "寄存器 / 位域"; color: Theme.muted; font.pixelSize: 12; font.bold: true; elide: Text.ElideRight }
                        Label { Layout.preferredWidth: 122; text: "地址 / 位段"; color: Theme.muted; font.pixelSize: 12; font.bold: true; elide: Text.ElideRight }
                        Label { Layout.preferredWidth: regList.width >= 580 ? 156 : 126; text: "数值"; color: Theme.muted; font.pixelSize: 12; font.bold: true; elide: Text.ElideRight }
                        Label { visible: regList.width >= 540; Layout.fillWidth: true; Layout.minimumWidth: 40; text: "枚举 / 含义"; color: Theme.muted; font.pixelSize: 12; font.bold: true; elide: Text.ElideRight }
                        Label { Layout.preferredWidth: 36; text: "权限"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                        Label { visible: regList.width >= 620; Layout.preferredWidth: 78; text: "复位值"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                    }
                }
                TreeListView {
                    id: regList
                    objectName: "registerTreeList"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    rows: view.registerRows
                    rowHeight: 26
                    resetKey: JSON.stringify([view.svdPath, view.currentPeripheral?.name, view.searchText])
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    delegate: Rectangle {
                        id: regRow
                        required property var modelData
                        required property int index
                        readonly property bool isReg: modelData.kind === "reg"
                        readonly property var reg: modelData.reg
                        readonly property var field: isReg ? null : modelData.field
                        readonly property string addrKey: String(reg.addr)
                        readonly property bool hasVal: view.regValues[addrKey] !== undefined
                        readonly property var regVal: view.regValues[addrKey]
                        readonly property bool changed: isReg && hasVal && view.prevValues[addrKey] !== undefined && view.prevValues[addrKey] !== regVal
                        readonly property bool skippedSide: isReg && view.readHasSideEffects(reg) && !view.includeSideEffects
                        readonly property bool writable: isReg ? view.canWriteRegister(reg) : view.canWriteField(reg, field)
                        property bool editing: false

                        width: regList.width
                        height: regList.rowHeight
                        color: isReg ? (index % 2 ? Theme.withAlpha(Theme.headBg, 0.45) : "transparent") : Theme.withAlpha(Theme.winBg, 0.4)

                        MouseArea {
                            anchors.fill: parent
                            z: 0
                            enabled: isReg && modelData.hasFields
                            onDoubleClicked: view.toggleExpand(reg.name)
                        }

                        RowLayout {
                            anchors { fill: parent; leftMargin: isReg ? 8 : 24; rightMargin: 8 }
                            z: 1
                            spacing: 6

                            Item {
                                Layout.preferredWidth: isReg ? 120 : 104
                                Layout.fillHeight: true
                                Row {
                                    anchors.fill: parent
                                    spacing: 4
                                    Label {
                                        visible: isReg
                                        text: modelData.hasFields ? (modelData.expanded ? "▾" : "▸") : " "
                                        color: Theme.muted
                                        font.pixelSize: 10
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                    Label {
                                        width: Math.max(40, parent.width - (isReg ? 14 : 0))
                                        anchors.verticalCenter: parent.verticalCenter
                                        elide: Text.ElideRight
                                        textFormat: Text.PlainText
                                        font.family: "monospace"
                                        font.pixelSize: 12
                                        color: isReg ? Theme.fg : Theme.muted
                                        text: isReg ? reg.name : field.name
                                    }
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    enabled: isReg && modelData.hasFields
                                    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                                    onClicked: view.toggleExpand(reg.name)
                                }
                            }
                            Label {
                                Layout.preferredWidth: 122
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                font.family: "monospace"
                                font.pixelSize: 11
                                color: Theme.muted
                                text: isReg ? (view.formatHex(reg.addr, 32) + view.formatOffset(reg, view.currentPeripheral)) : view.bitRangeLabel(field)
                            }
                            Item {
                                Layout.preferredWidth: regList.width >= 580 ? 156 : 126
                                Layout.fillHeight: true
                                Label {
                                    visible: !regRow.editing
                                    anchors.fill: parent
                                    verticalAlignment: Text.AlignVCenter
                                    elide: Text.ElideRight
                                    textFormat: Text.PlainText
                                    font.family: "monospace"
                                    font.pixelSize: 11
                                    color: changed ? Theme.warn : skippedSide ? Theme.warn : hasVal ? Theme.accent : Theme.muted
                                    text: {
                                        if (isReg) {
                                            if (view.isWriteOnly(reg)) return "仅写 (WO)"
                                            if (skippedSide) return "跳过(" + reg.read_action + ")"
                                            return hasVal ? view.formatRegValBoth(regVal, reg.size_bits) : "—"
                                        }
                                        if (!hasVal || skippedSide || view.isWriteOnly(reg)) return "—"
                                        return view.formatFieldValue(view.extractField(regVal, field), field)
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: regRow.writable ? Qt.IBeamCursor : Qt.ArrowCursor
                                        onDoubleClicked: {
                                            if (!regRow.writable) return
                                            valEdit.text = isReg
                                                ? (hasVal ? view.formatHex(regVal, reg.size_bits) : "0x0")
                                                : (hasVal ? String(view.extractField(regVal, field)) : "0")
                                            regRow.editing = true
                                            valEdit.forceActiveFocus()
                                            valEdit.selectAll()
                                        }
                                    }
                                }
                                ThemedTextField {
                                    id: valEdit
                                    visible: regRow.editing
                                    anchors { fill: parent; topMargin: 2; bottomMargin: 2 }
                                    font.family: "monospace"
                                    font.pixelSize: 11
                                    onAccepted: {
                                        regRow.editing = false
                                        if (isReg) view.commitRegisterWrite(reg, text)
                                        else view.commitFieldWrite(reg, field, text)
                                    }
                                    Keys.onEscapePressed: regRow.editing = false
                                    onActiveFocusChanged: if (!activeFocus) regRow.editing = false
                                }
                            }
                            Label {
                                visible: regList.width >= 540
                                Layout.fillWidth: true
                                Layout.minimumWidth: 40
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                                font.pixelSize: 12
                                color: Theme.fg
                                text: isReg ? (reg.description || "") : (field.description || "")
                            }
                            Label {
                                Layout.preferredWidth: 36
                                textFormat: Text.PlainText
                                font.pixelSize: 11
                                color: Theme.muted
                                text: isReg ? reg.access : field.access
                            }
                            Label {
                                visible: regList.width >= 620
                                Layout.preferredWidth: 78
                                textFormat: Text.PlainText
                                font.family: "monospace"
                                font.pixelSize: 11
                                color: Theme.muted
                                text: isReg ? view.formatHex(reg.reset_value, reg.size_bits) : ""
                            }
                        }
                    }
                }
            }
        }
    }

    // Bottom status bar ("GPIOA: 已读取 9 个寄存器", Screenshot 9)
    Label {
        Layout.fillWidth: true
        font.pixelSize: 11
        color: Theme.muted
        elide: Text.ElideRight
        text: view.statusMsg || (view.currentPeripheral ? (view.currentPeripheral.name + " · 离线预览") : "")
    }
}
