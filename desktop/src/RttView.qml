import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

ColumnLayout {
    id: view
    required property QtObject backend
    required property var initialState
    required property var symbols
    required property bool demoMode
    property bool hardwareConnected: false
    required property bool collecting
    signal edited(var statePatch)

    property string cbAddr: String(initialState.cb_addr || "")
    property bool showTs: !!initialState.ts
    property bool autoScroll: initialState.autoscroll !== false
    property bool streamEnabled: !!initialState.stream_enabled
    property string streamProto: String(initialState.stream_proto || "justfloat")
    property string streamDtype: String(initialState.stream_dtype || "f32")
    property int streamChannels: Math.max(1, Math.min(32, Number(initialState.stream_channels || 3)))
    property string streamHdr: String(initialState.stream_hdr || "")
    property bool hexSend: !!initialState.hex_send
    property string eol: initialState.eol !== undefined ? String(initialState.eol) : "\r\n"

    property bool active: false
    property int seq: 0
    property string filterText: ""
    property var logLines: []
    property var streamValues: []
    property var history: []
    property int historyPos: -1
    property string statusText: ""

    spacing: 6

    function emitEdit() {
        edited({
            cb_addr: cbAddr,
            ts: showTs,
            autoscroll: autoScroll,
            stream_enabled: streamEnabled,
            stream_proto: streamProto,
            stream_dtype: streamDtype,
            stream_channels: streamChannels,
            stream_hdr: streamHdr,
            hex_send: hexSend,
            eol: eol
        })
    }
    function prefillSymbol() {
        if (cbAddr.length > 0) return
        const sym = (symbols || []).find(s => s.name === "_SEGGER_RTT" || s.name === "__SEGGER_RTT")
        if (sym?.addr) cbAddr = String(sym.addr)
    }
    function restore() {
        cbAddr = String(initialState.cb_addr || "")
        showTs = !!initialState.ts
        autoScroll = initialState.autoscroll !== false
        streamEnabled = !!initialState.stream_enabled
        streamProto = String(initialState.stream_proto || "justfloat")
        streamDtype = String(initialState.stream_dtype || "f32")
        streamChannels = Math.max(1, Math.min(32, Number(initialState.stream_channels || 3)))
        streamHdr = String(initialState.stream_hdr || "")
        hexSend = !!initialState.hex_send
        eol = initialState.eol !== undefined ? String(initialState.eol) : "\r\n"
        prefillSymbol()
    }
    function appendLine(html, plain) {
        const prefix = showTs ? ("<span style=\"color:#7F88A0;\">[" + (backend.start() + backend.duration()).toFixed(3) + "s]</span> ") : ""
        const next = logLines.concat([{html: prefix + html, plain: plain}])
        logLines = next.length > 400 ? next.slice(next.length - 400) : next
        if (autoScroll && logList.count > 0) logList.positionViewAtEnd()
    }
    readonly property bool liveCapable: demoMode || hardwareConnected
    onLiveCapableChanged: {
        if (!liveCapable) active = false
    }
    function parsedCbAddr() {
        const s = cbAddr.trim().replace(/_/g, "")
        if (!s) return NaN
        const v = /^0x/i.test(s) ? parseInt(s, 16) : parseInt(s, 16)
        return isFinite(v) && v >= 0x1000 ? (v >>> 0) : NaN
    }
    function pollOnce() {
        if (hardwareConnected) {
            const addr = parsedCbAddr()
            if (!isFinite(addr)) {
                statusText = "请填写 _SEGGER_RTT 控制块地址 (Hex)"
                return
            }
            const res = JSON.parse(backend.pollHardwareRtt(addr, 0))
            if (!res.ok) {
                statusText = res.error || "RTT 读取失败"
                return
            }
            statusText = "SWD RTT · " + (res.channel || "Up#0") + " (" + res.cb_addr + ")"
            if (res.bytes > 0 && res.html) appendLine(res.html, res.text || "")
            return
        }
        if (!demoMode) return
        const res = JSON.parse(backend.demoRttPoll(seq++, backend.start() + backend.duration(), streamProto, streamChannels))
        if (!res.ok) return
        appendLine(res.line_html, res.line_plain)
        if (streamEnabled && Array.isArray(res.stream)) streamValues = res.stream
    }
    function sendCommand(raw) {
        const txt = String(raw || "").trim()
        if (!txt || !liveCapable) return false
        if (hardwareConnected) {
            const addr = parsedCbAddr()
            if (!isFinite(addr)) { statusText = "无效 RTT 控制块地址"; return false }
            const payload = hexSend ? txt : (txt + eol)
            const res = JSON.parse(backend.sendHardwareRtt(addr, 0, payload, hexSend))
            if (!res.ok) { statusText = res.error || "发送失败"; return false }
            history = history.concat([txt]).slice(-50)
            historyPos = history.length
            appendLine("<span style=\"color:#8AB4F8;\">&gt; " + txt + "</span>", "> " + txt)
            statusText = "已发送 " + res.bytes + " B"
            return true
        }
        const res = JSON.parse(backend.demoRttSend(txt, hexSend))
        if (!res.ok) {
            statusText = res.error || "发送失败"
            return false
        }
        history = history.concat([txt]).slice(-50)
        historyPos = history.length
        appendLine(res.line_html, res.line_plain)
        statusText = ""
        return true
    }

    Timer {
        interval: 220
        repeat: true
        running: view.visible && view.active && view.liveCapable && view.collecting
        onTriggered: view.pollOnce()
    }

    Component.onCompleted: {
        prefillSymbol()
        if (demoMode) {
            active = true
            pollOnce()
        }
    }

    readonly property var visibleLines: {
        const q = filterText.trim().toLowerCase()
        if (!q) return logLines
        return logLines.filter(l => (l.plain || "").toLowerCase().includes(q) || (l.html || "").toLowerCase().includes(q))
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        Label { text: "控制块"; color: "#acbdd5" }
        ThemedTextField {
            Layout.preferredWidth: 112
            implicitHeight: 28
            placeholderText: "auto / 0x2000..."
            text: view.cbAddr
            onTextEdited: { view.cbAddr = text; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: view.active ? "danger" : "primary"
            text: view.active ? "停止 RTT" : "启动 RTT"
            highlighted: view.active
            enabled: view.liveCapable
            onClicked: {
                view.active = !view.active
                if (view.active) view.pollOnce()
            }
        }
        ThemedCheckBox {
            text: "时间戳"
            checked: view.showTs
            onToggled: { view.showTs = checked; view.emitEdit() }
        }
        ThemedCheckBox {
            text: "自动滚底"
            checked: view.autoScroll
            onToggled: { view.autoScroll = checked; view.emitEdit() }
        }
        ThemedTextField {
            Layout.fillWidth: true
            implicitHeight: 28
            placeholderText: "过滤关键字…"
            text: view.filterText
            onTextEdited: view.filterText = text
        }
        PillButton { compact: true; variant: "ghost"; text: "清空"; onClicked: view.logLines = [] }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        ThemedCheckBox {
            text: "二进制流"
            checked: view.streamEnabled
            onToggled: { view.streamEnabled = checked; view.emitEdit() }
        }
        ThemedComboBox {
            Layout.preferredWidth: 100
            model: ["justfloat", "fixed"]
            currentIndex: view.streamProto === "fixed" ? 1 : 0
            onActivated: i => { view.streamProto = model[i]; view.emitEdit() }
        }
        ThemedComboBox {
            visible: view.streamProto === "fixed"
            Layout.preferredWidth: 74
            model: ["f32", "i32", "u32", "i16", "u16", "i8", "u8"]
            currentIndex: Math.max(0, model.indexOf(view.streamDtype))
            onActivated: i => { view.streamDtype = model[i]; view.emitEdit() }
        }
        ThemedSpinBox {
            Layout.preferredWidth: 88
            from: 1; to: 32; stepSize: 1; decimals: 0; suffix: " ch"
            value: view.streamChannels
            onValueEdited: v => { view.streamChannels = Math.round(v); view.emitEdit() }
        }
        Label {
            Layout.fillWidth: true
            elide: Text.ElideRight
            textFormat: Text.PlainText
            color: "#62dfce"
            text: view.streamEnabled && view.streamValues.length
                ? view.streamValues.map((v, i) => "rtt.ch" + i + "=" + Number(v).toFixed(3)).join("  ")
                : (view.demoMode ? "模拟 RTT 就绪" : "离线/只读模式（真机 RTT 需连接探针）")
        }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: "#0e141d"
        radius: 6
        border.color: "#2b3b4e"
        clip: true
        ListView {
            id: logList
            anchors.fill: parent
            anchors.margins: 6
            model: view.visibleLines
            ScrollBar.vertical: ScrollBar {}
            delegate: Text {
                required property var modelData
                width: logList.width
                textFormat: Text.RichText
                wrapMode: Text.WrapAnywhere
                font.family: "monospace"
                color: "#e2e6f2"
                text: modelData.html
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        ThemedTextField {
            id: cmdInput
            Layout.fillWidth: true
            enabled: view.liveCapable
            placeholderText: view.hexSend ? "输入 HEX 字节，如 AA 55 01…" : "输入 RTT 下行命令（如 help / status）…"
            onAccepted: {
                if (view.sendCommand(text)) clear()
            }
            Keys.onUpPressed: {
                if (view.history.length && view.historyPos > 0) {
                    --view.historyPos
                    text = view.history[view.historyPos]
                }
            }
            Keys.onDownPressed: {
                if (view.historyPos + 1 < view.history.length) {
                    ++view.historyPos
                    text = view.history[view.historyPos]
                } else {
                    view.historyPos = view.history.length
                    clear()
                }
            }
        }
        ThemedCheckBox {
            text: "HEX"
            checked: view.hexSend
            onToggled: { view.hexSend = checked; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: "primary"
            text: "发送"
            enabled: view.liveCapable && cmdInput.text.trim().length > 0
            onClicked: {
                if (view.sendCommand(cmdInput.text)) cmdInput.clear()
            }
        }
        Label {
            visible: view.statusText.length > 0
            text: view.statusText
            color: Theme.warn
        }
    }
}
