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
    function pollOnce() {
        if (!demoMode) return
        const res = JSON.parse(backend.demoRttPoll(seq++, backend.start() + backend.duration(), streamProto, streamChannels))
        if (!res.ok) return
        appendLine(res.line_html, res.line_plain)
        if (streamEnabled && Array.isArray(res.stream)) streamValues = res.stream
    }
    function sendCommand(raw) {
        const txt = String(raw || "").trim()
        if (!txt || !demoMode) return false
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
        running: view.visible && view.active && view.demoMode && view.collecting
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
        TextField {
            Layout.preferredWidth: 112
            placeholderText: "auto / 0x2000..."
            text: view.cbAddr
            selectByMouse: true
            onTextEdited: { view.cbAddr = text; view.emitEdit() }
        }
        PillButton {
            compact: true
            variant: view.active ? "danger" : "primary"
            text: view.active ? "停止 RTT" : "启动 RTT"
            highlighted: view.active
            enabled: view.demoMode
            onClicked: {
                view.active = !view.active
                if (view.active) view.pollOnce()
            }
        }
        CheckBox {
            text: "时间戳"
            checked: view.showTs
            palette.windowText: "#acbdd5"
            onToggled: { view.showTs = checked; view.emitEdit() }
        }
        CheckBox {
            text: "自动滚底"
            checked: view.autoScroll
            palette.windowText: "#acbdd5"
            onToggled: { view.autoScroll = checked; view.emitEdit() }
        }
        TextField {
            Layout.fillWidth: true
            placeholderText: "过滤关键字…"
            text: view.filterText
            selectByMouse: true
            onTextEdited: view.filterText = text
        }
        PillButton { compact: true; variant: "ghost"; text: "清空"; onClicked: view.logLines = [] }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        CheckBox {
            text: "二进制流"
            checked: view.streamEnabled
            palette.windowText: "#acbdd5"
            onToggled: { view.streamEnabled = checked; view.emitEdit() }
        }
        ComboBox {
            Layout.preferredWidth: 100
            model: ["justfloat", "fixed"]
            currentIndex: view.streamProto === "fixed" ? 1 : 0
            onActivated: i => { view.streamProto = model[i]; view.emitEdit() }
        }
        ComboBox {
            visible: view.streamProto === "fixed"
            Layout.preferredWidth: 74
            model: ["f32", "i32", "u32", "i16", "u16", "i8", "u8"]
            currentIndex: Math.max(0, model.indexOf(view.streamDtype))
            onActivated: i => { view.streamDtype = model[i]; view.emitEdit() }
        }
        SpinBox {
            from: 1; to: 32; value: view.streamChannels
            onValueModified: { view.streamChannels = value; view.emitEdit() }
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
        TextField {
            id: cmdInput
            Layout.fillWidth: true
            enabled: view.demoMode
            placeholderText: view.hexSend ? "输入 HEX 字节，如 AA 55 01…" : "输入 RTT 下行命令（如 help / status）…"
            selectByMouse: true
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
        CheckBox {
            text: "HEX"
            checked: view.hexSend
            palette.windowText: "#acbdd5"
            onToggled: { view.hexSend = checked; view.emitEdit() }
        }
        Button {
            text: "发送"
            enabled: view.demoMode && cmdInput.text.trim().length > 0
            onClicked: {
                if (view.sendCommand(cmdInput.text)) cmdInput.clear()
            }
        }
        Label {
            visible: view.statusText.length > 0
            text: view.statusText
            color: "#ffb46a"
        }
    }
}
