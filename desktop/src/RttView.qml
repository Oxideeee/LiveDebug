import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

ColumnLayout {
    id: view
    signal activity(string message, string level)
    required property QtObject backend
    required property var initialState
    required property var symbols
    required property bool demoMode
    property bool hardwareConnected: false
    required property bool collecting
    required property string client
    signal receivedFrames(var names)
    property string pending: ""
    property bool sending: false
    property bool ready: false
    property bool pollFailed: false
    property var upBuffers: []
    property var downBuffers: []
    property int upIdx: Number(initialState.up_idx || 0)
    property int downIdx: Number(initialState.down_idx || 0)
    property string streamTail: String(initialState.stream_tail || "")
    property int revision: 0
    onStreamEnabledChanged: { ++revision; streamValues = [] }
    onUpIdxChanged: { ++revision; streamValues = [] }
    onActiveChanged: {
        ++revision
        activity(active ? "RTT 已启动" : "RTT 已停止", "info")
    }
    signal edited(var statePatch)

    property string cbAddr: String(initialState.cb_addr || "")
    property bool showTs: !!initialState.ts
    property bool autoScroll: initialState.autoscroll !== false
    property bool streamEnabled: !!initialState.stream_enabled
    property string streamProto: String(initialState.stream_proto || "justfloat")
    property string streamDtype: String(initialState.stream_dtype || "f32")
    property int streamChannels: Math.max(0, Math.min(32, Number(initialState.stream_channels ?? 3)))
    property string streamHdr: String(initialState.stream_hdr || "")
    property bool hexSend: !!initialState.hex_send
    property string eol: initialState.eol !== undefined ? String(initialState.eol) : "\r\n"

    property bool active: false
    property int seq: 0
    property string filterText: ""
    property var logLines: []
    ListModel { id: shownLines }
    property int lineCount: 0
    function matches(line) {
        return line.plain.toLowerCase().includes(filterText.trim().toLowerCase())
    }
    function clearLog() {
        logLines = []
        lineCount = 0
        shownLines.clear()
    }
    onFilterTextChanged: {
        shownLines.clear()
        for (const line of logLines) if (matches(line)) shownLines.append(line)
        if (autoScroll) Qt.callLater(logList.positionViewAtEnd)
    }
    property var streamValues: []
    property var history: []
    property int historyPos: -1
    property string statusText: ""

    spacing: 6

    function emitEdit() {
        edited({
            cb_addr: demoMode ? String(initialState.cb_addr || "") : cbAddr, up_idx: upIdx, down_idx: downIdx,
            stream_tail: streamTail,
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
        active = false
        upIdx = Number(initialState.up_idx || 0)
        downIdx = Number(initialState.down_idx || 0)
        streamTail = String(initialState.stream_tail || "")
        cbAddr = String(initialState.cb_addr || "")
        showTs = !!initialState.ts
        autoScroll = initialState.autoscroll !== false
        streamEnabled = !!initialState.stream_enabled
        streamProto = String(initialState.stream_proto || "justfloat")
        streamDtype = String(initialState.stream_dtype || "f32")
        streamChannels = Math.max(0, Math.min(32, Number(initialState.stream_channels ?? 3)))
        streamHdr = String(initialState.stream_hdr || "")
        hexSend = !!initialState.hex_send
        eol = initialState.eol !== undefined ? String(initialState.eol) : "\r\n"
        prefillSymbol()
    }
    function appendLine(html, plain) {
        const stamp = "[" + (backend.start() + backend.duration()).toFixed(3) + "s] "
        const line = {html: html, plain: plain, stamp: stamp}
        if (logLines.length >= 2000 && matches(logLines.shift())) shownLines.remove(0)
        logLines.push(line)
        lineCount = logLines.length
        if (matches(line)) {
            shownLines.append(line)
            if (autoScroll) Qt.callLater(logList.positionViewAtEnd)
        }
    }
    readonly property bool liveCapable: demoMode || hardwareConnected
    onLiveCapableChanged: {
        if (!liveCapable) {
            active = false
            pending = ""
            sending = false
            upBuffers = []
            downBuffers = []
            streamValues = []
        } else if (demoMode && ready) {
            active = true
            locateHardwareRtt()
        }
    }
    onSymbolsChanged: prefillSymbol()
    onDemoModeChanged: {
        if (!demoMode && cbAddr === "0x20000900") {
            cbAddr = String(initialState.cb_addr || "")
            prefillSymbol()
        }
    }
    function parsedCbAddr(text) {
        const s = String(text || "").trim().replace(/_/g, "")
        return /^(0x)?[0-9a-f]{1,8}$/i.test(s) && parseInt(s,16) >= 0x1000 ? parseInt(s,16) : 0
    }
    function request(req) {
        const tx = req.op === "send"
        const res = JSON.parse(backend.rttRequest(client + (tx ? "/tx" : ""), JSON.stringify(req)))
        if (res.pending) {
            if (tx) sending = true
            else pending = req.op
            return true
        }
        return finish(req.op, res)
    }
    function take(op) {
        const tx = op === "send"
        const res = JSON.parse(backend.rttRequest(client + (tx ? "/tx" : ""), '{"op":"take"}'))
        if (res.pending) return
        if (tx) sending = false
        else pending = ""
        finish(op,res)
    }
    function finish(op,res) {
        const oldUp = upIdx, oldDown = downIdx
        if (res.up_buffers) {
            const labels = (arr,dir) => arr.map(b => dir+"#"+b.index+" "+b.name+" ("+b.size+"B)")
            const up = labels(res.up_buffers,"Up"), down = labels(res.down_buffers,"Down")
            if (JSON.stringify(up) !== JSON.stringify(upBuffers.map(b=>b.label)))
                upBuffers = res.up_buffers.map((b,i)=>({index:b.index,label:up[i]}))
            if (JSON.stringify(down) !== JSON.stringify(downBuffers.map(b=>b.label)))
                downBuffers = res.down_buffers.map((b,i)=>({index:b.index,label:down[i]}))
            if (upBuffers.length && !upBuffers.some(b=>b.index===upIdx)) upIdx=upBuffers[0].index
            if (downBuffers.length && !downBuffers.some(b=>b.index===downIdx)) downIdx=downBuffers[0].index
        }
        if (op==="poll" && (oldUp!==upIdx || oldDown!==downIdx)) emitEdit()
        if (!res.ok) {
            statusText = res.error || "RTT 操作失败"
            if (op!=="poll" || !pollFailed) activity("RTT · " + statusText, "error")
            if (op==="locate") active=false
            if (op==="poll") pollFailed=true
            return false
        }
        if (op==="locate") {
            cbAddr = res.cb_addr
            statusText = "已定位 " + cbAddr
            activity("RTT · " + statusText, "ok")
            if (hardwareConnected) emitEdit()
        }
        if (op==="poll" && pollFailed) {
            statusText = "RTT 已恢复 · Up#" + upIdx
            pollFailed = false
        }
        if (op==="send") statusText = res.bytes ? "已发送 " + res.bytes + "/" + res.total + " B" : "模拟发送成功"
        if (res.line_html) appendLine(res.line_html, res.line_plain || "")
        if (streamEnabled && Array.isArray(res.stream)) streamValues = res.stream
        if (res.ingested) receivedFrames(res.names || null)
        return true
    }
    function locateHardwareRtt() {
        if (!liveCapable || pending) return
        const sym = (symbols || []).find(s => s.name === "_SEGGER_RTT" || s.name === "__SEGGER_RTT")
        statusText = "正在定位 RTT…"
        request({op:"locate",addr:parsedCbAddr(sym?.addr) || parsedCbAddr(cbAddr),
                 ranges:initialState.scan_ranges || []})
    }
    function pollOnce() {
        if (!liveCapable || pending) return
        const addr = parsedCbAddr(cbAddr)
        if (!addr && hardwareConnected) { locateHardwareRtt(); return }
        const cfg = streamEnabled ? {proto:streamProto,dtype:streamDtype,channels:streamChannels,
            header:streamHdr,tail:streamTail,index:upIdx,addr:addr,revision:revision} : null
        request({op:"poll",addr:addr,index:upIdx,seq:seq++,config:cfg})
    }
    function sendCommand(raw) {
        const txt = String(raw || "").trim()
        if (!txt || !liveCapable || sending) return false
        const addr = parsedCbAddr(cbAddr)
        if (hardwareConnected && !addr) { statusText = "请先定位 RTT 控制块"; return false }
        if (!request({op:"send",addr:addr,index:downIdx,text:hexSend ? txt : txt+eol,hex:hexSend})) return false
        history = history.concat([txt]).slice(-50)
        historyPos = history.length
        return true
    }
    Timer {
        interval: 10
        repeat: true
        running: view.pending !== "" || view.sending
        onTriggered: {
            if (view.pending) view.take(view.pending)
            if (view.sending) view.take("send")
        }
    }
    Timer {
        interval: view.demoMode ? 80 : 20
        repeat: true
        running: view.visible && view.active && view.liveCapable && view.collecting
        onTriggered: view.pollOnce()
    }
    Component.onCompleted: {
        ready = true
        prefillSymbol()
        if (demoMode) {
            active = true
            locateHardwareRtt()
            pollOnce()
        }
    }
    ThemedFileDialog {
        id: logDialog
        rememberKey: "csv"
        backend: view.backend
        title: "导出 RTT 日志"
        saveMode: true
        defaultName: "rtt_log.txt"
        filterItems: [{label:"日志文件 (*.txt *.log)",exts:"txt,log"}]
        onFileAccepted: path => {
            view.statusText = view.backend.exportRttLog(path,
                view.logLines.map(l=>(view.showTs ? l.stamp : "")+l.plain.replace(/\r?\n$/,"")).join("\n"))
            view.activity("RTT · " + view.statusText, view.statusText.includes("失败") ? "error" : "ok")
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 6

        ThemedTextField {
            Layout.preferredWidth: 112
            implicitHeight: 28
            placeholderText: "auto / 0x2000..."
            text: view.cbAddr
            enabled: !view.active && !view.pending
            onTextEdited: { view.cbAddr = text; view.upBuffers=[]; view.downBuffers=[]; view.emitEdit() }
        }
        PillButton { compact:true; text:"定位"; enabled:view.liveCapable && !view.pending; onClicked:view.locateHardwareRtt() }
        ThemedComboBox {
            Layout.fillWidth: true
            popupMinWidth: 210
            model: view.upBuffers.map(b=>b.label)
            currentIndex: view.upBuffers.findIndex(b=>b.index===view.upIdx)
            displayText: currentIndex<0 ? "Up#"+view.upIdx : currentText
            onActivated: i => { view.upIdx=view.upBuffers[i].index; view.emitEdit() }
        }
        ThemedComboBox {
            Layout.fillWidth: true
            popupMinWidth: 210
            model: view.downBuffers.map(b=>b.label)
            currentIndex: view.downBuffers.findIndex(b=>b.index===view.downIdx)
            displayText: currentIndex<0 ? "Down#"+view.downIdx : currentText
            onActivated: i => { view.downIdx=view.downBuffers[i].index; view.emitEdit() }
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
    }
    RowLayout {
        Layout.fillWidth: true
        PillButton { compact:true; text:"导出日志"; enabled:view.lineCount>0; onClicked:logDialog.open() }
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
        PillButton { compact: true; variant: "ghost"; text: "清空"; onClicked: view.clearLog() }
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
            model: ["justfloat", "fixed", "firewater"]
            currentIndex: model.indexOf(view.streamProto)
            onActivated: i => { view.streamProto = model[i]; if (i===1 && !view.streamChannels) view.streamChannels=1; view.emitEdit() }
        }
        ThemedComboBox {
            visible: view.streamProto === "fixed"
            Layout.preferredWidth: 74
            model: ["f32", "i32", "u32", "i16", "u16", "i8", "u8"]
            currentIndex: Math.max(0, model.indexOf(view.streamDtype))
            onActivated: i => { view.streamDtype = model[i]; view.emitEdit() }
        }
        ThemedSpinBox {
            controlled: true
            Layout.preferredWidth: 88
            visible: view.streamProto !== "firewater"
            from: view.streamProto === "fixed" ? 1 : 0; to: 32; stepSize: 1; decimals: 0; suffix: view.streamChannels ? " ch" : " 自动"
            value: view.streamChannels
            onValueEdited: v => { view.streamChannels = Math.round(v); view.emitEdit() }
        }
        ThemedTextField {
            visible: view.streamProto === "fixed"
            Layout.preferredWidth: 96
            placeholderText: "帧头 HEX"
            text: view.streamHdr
            maximumLength: 128
            onTextEdited: { view.streamHdr=text; view.emitEdit() }
        }
        ThemedTextField {
            visible: view.streamProto === "fixed"
            Layout.preferredWidth: 96
            placeholderText: "帧尾 HEX"
            text: view.streamTail
            maximumLength: 128
            onTextEdited: { view.streamTail=text; view.emitEdit() }
        }
        Label {
            Layout.fillWidth: true
            elide: Text.ElideRight
            textFormat: Text.PlainText
            color: "#62dfce"
            text: view.streamEnabled && view.streamValues.length
                ? view.streamValues.map((v, i) => "rtt.ch" + i + "=" + Number(v).toFixed(3)).join("  ")
                : (view.demoMode ? "模拟 RTT 就绪" : view.hardwareConnected ? "SWD RTT" : "离线/只读模式（真机 RTT 需连接探针）")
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
            model: shownLines
            ScrollBar.vertical: ScrollBar {}
            delegate: Text {
                required property string html
                required property string stamp
                width: logList.width
                textFormat: Text.RichText
                wrapMode: Text.WrapAnywhere
                font.family: "monospace"
                color: "#e2e6f2"
                text: (view.showTs ? stamp : "") + html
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
        ThemedComboBox {
            Layout.preferredWidth: 94
            model: ["无换行", "LF", "CRLF", "CR"]
            readonly property var endings: ["","\n","\r\n","\r"]
            currentIndex: endings.indexOf(view.eol)
            enabled: !view.hexSend
            onActivated: i => { view.eol=endings[i]; view.emitEdit() }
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
            enabled: view.liveCapable && !view.sending && cmdInput.text.trim().length > 0
            onClicked: {
                if (view.sendCommand(cmdInput.text)) cmdInput.clear()
            }
        }
    }
    Label {
            Layout.fillWidth: true
            elide: Text.ElideMiddle
            textFormat: Text.PlainText
            visible: view.statusText.length > 0
            text: view.statusText
            color: Theme.warn
    }
}
