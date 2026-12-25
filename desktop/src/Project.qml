import QtQuick
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs

ApplicationWindow {
    id: root
    required property QtObject recording
    required property list<string> channels
    property var dynamicChannels: null
    readonly property var activeChannels: dynamicChannels !== null ? dynamicChannels : Array.from(channels)
    property bool inPlaceConnected: false
    readonly property var names: activeChannels.map(n => n.replace(/^\[模拟\] /,""))
    readonly property var magnitudes: { const _t = tick; return Array.from(recording.magnitudeNames()) }
    readonly property var waveNames: names.concat(magnitudes)
    readonly property real archiveEnd: { const frame=tick; return recording.archiveEnd() }
    readonly property bool live: inPlaceConnected || activeChannels.length > 0
    readonly property bool replay: !inPlaceConnected && activeChannels.length > 0 && !recording.isLive()
    property bool collecting: (activeChannels.length > 0) && !replay
    property bool playing: false
    property real previousTime: 0
    property real reviewTime: -1
    readonly property bool reviewing: !replay && reviewTime>=0
    readonly property bool browsing: replay || reviewing
    function syncReview() {
        if (!reviewing) return
        const start=recording.start(), span=Math.max(1e-12,recording.duration())
        let f=(reviewTime-start)/span
        if (start+span*f<reviewTime) f+=Math.abs(f)*2.220446049250313e-16
        fraction=Math.max(0,Math.min(1,f))
        stage.revealCursor()
    }
    function seekTime(t) {
        playing=false
        const start=recording.start(), span=Math.max(1e-12,recording.duration())
        if (replay) {
            fraction=Math.max(0,Math.min(1,(t-start)/span))
            stage.revealCursor()
        } else {
            reviewTime=Math.max(start,Math.min(start+span,t))
            syncReview()
        }
    }
    function followLatest() {
        playing=false
        reviewTime=-1
        fraction=1
        stage.revealCursor()
    }
    function advance(now) {
        const elapsed=Math.max(0,now-previousTime)/1000
        previousTime=now
        if (reviewing) {
            reviewTime+=elapsed
            syncReview()
            if (fraction>=1) followLatest()
        } else {
            fraction=Math.min(1,fraction+elapsed/recording.duration())
            if (fraction>=1) playing=false
        }
    }
    Timer {
        interval: 16
        repeat: true
        running: root.playing
        onTriggered: root.advance(Date.now())
    }
    property int tick: 0
    property real fraction: replay ? 0 : 1
    property string failure: ""
    Timer {
        interval: 33
        repeat: true
        running: root.collecting
        onTriggered: {
            root.failure = root.recording.pump()
            if (root.failure) root.collecting = false
            ++root.tick
            root.syncReview()
        }
    }
    required property string snapshot
    property var docOverride: null
    readonly property var data: docOverride !== null ? docOverride : JSON.parse(snapshot)
    readonly property string projectSource: data.source || ""
    readonly property var profile: data.profile
    required property QtObject writer
    property var liveSymbols: data.symbols
    property string targetElf: profile.target?.elf || ""
    property string targetDevice: profile.target?.device || "STM32F407IG"
    property string targetProbe: "jlink"
    property string targetSerial: ""
    property int targetSpeedKhz: 4000
    property real targetPollMs: 4.0
    property string lastElfSig: ""
    property bool autoReloadElf: profile.target?.auto_reload_elf !== false

    function buildLiveProjectJson() {
        return JSON.stringify({
            source: root.projectSource,
            profile: {
                name: root.profile.name,
                target: { device: root.targetDevice, elf: root.targetElf },
                watch: root.watches
            },
            symbols: root.liveSymbols
        })
    }
    function syncLiveWatches() {
        if (!root.inPlaceConnected) return
        const res = root.recording.updateLiveWatches(buildLiveProjectJson())
        if (res.ok) {
            root.dynamicChannels = Array.from(res.channels || [])
            ++root.tick
        } else if (res.error) {
            root.notice = "更新监视列表失败 · " + res.error
        }
    }
    function connectInPlaceNow(autoRun) {
        let mode = "demo"
        if (root.targetProbe !== "mock") {
            let sn = root.targetSerial.trim()
            if (!sn) {
                try {
                    const probes = JSON.parse(root.recording.discoverProbes())
                    if (probes.length > 0 && probes[0].serial) {
                        sn = probes[0].serial
                        root.targetSerial = sn
                    }
                } catch (e) {}
            }
            if (!sn) {
                root.notice = "未检测到 USB J-Link，请在目标配置中切换模拟模式或输入序列号"
                targetPopover.open()
                return false
            }
            mode = "jlink:" + sn
        }
        const res = root.recording.connectInPlace(mode, buildLiveProjectJson(), root.targetSpeedKhz, autoRun)
        if (!res.ok) {
            root.notice = "连接失败 · " + (res.error || "未知错误")
            return false
        }
        root.inPlaceConnected = true
        root.dynamicChannels = Array.from(res.channels || [])
        root.collecting = autoRun
        root.failure = ""
        root.followLatest()
        ++root.tick
        root.notice = (mode === "demo" ? "已连接模拟后端" : ("已连接 " + mode + " (" + root.targetSpeedKhz + " kHz)")) +
                      (autoRun ? " · 采集中" : " · 点击 ▶ 运行 开始采集")
        return true
    }
    function disconnectInPlaceNow() {
        root.collecting = false
        root.inPlaceConnected = false
        root.recording.disconnectInPlace()
        ++root.tick
        root.notice = "已断开探针连接"
    }
    function loadFileInPlace(path) {
        if (!path) return false
        const parsed = JSON.parse(root.recording.loadProjectInPlace(path))
        if (parsed.error) {
            root.notice = "加载失败 · " + parsed.error
            return false
        }
        if (root.inPlaceConnected) disconnectInPlaceNow()
        root.docOverride = parsed
        root.liveSymbols = parsed.symbols || []
        root.targetElf = parsed.profile?.target?.elf || ""
        root.targetDevice = parsed.profile?.target?.device || "STM32F407IG"
        root.watches = (parsed.profile?.watch || []).map((w, i) => Object.assign({}, w, {
            ref: [i, ""],
            editedDisplayFormat: null
        }))
        root.extraWindows = []
        panelRows.clear()
        const wins = parsed.profile?.windows || []
        if (wins.length === 0) {
            root.extraWindows = [{kind:"wave",win_id:"wave-1",short_tag:"波1",title:"波形 1",snap_zone:"full",active:true,state:{}}]
            panelRows.append({slot: 0})
        } else {
            for (let i = 0; i < wins.length; ++i) panelRows.append({slot: i})
        }
        root.notice = "已载入 " + path.split(/[\\/]/).pop() + " (" + root.liveSymbols.length + " 符号)"
        return true
    }
    function reloadElfNow() {
        const res = JSON.parse(root.recording.reloadSymbols(root.snapshot))
        if (res.error) {
            root.notice = "ELF 重载失败 · " + res.error
            return false
        }
        liveSymbols = res.symbols || []
        watches = watches.map(w => {
            if (w.manual) return w
            const key = w.elf_declaration
            const matches = liveSymbols.filter(s => key ? s.declaration?.file===key.file &&
                s.declaration?.line===key.line && s.declaration?.symbol===key.symbol : s.name===w.name)
            const match = matches.length===1 ? matches[0] : null
            const changed = match && !match.ambiguous && !match.is_dynamic_ptr && Number(match.addr) !== Number(w.addr)
            return Object.assign({}, w, {
                currentAddress: changed ? match.addr : "",
                ambiguous: matches.length>1,
                missingDecl: !!key && !matches.length,
                enum_map: match?.enum_map || w.enum_map,
                bit_offset: match?.bit_offset ?? w.bit_offset,
                bit_size: match?.bit_size ?? w.bit_size ?? 0
            })
        })
        root.notice = "ELF 已热重载 (" + liveSymbols.length + " 符号)"
        return true
    }
    Timer {
        interval: 1500
        repeat: true
        running: root.autoReloadElf && !!(root.profile.target?.elf || "").trim()
        onTriggered: {
            const sig = root.recording.elfSignature(root.projectSource, root.profile.target?.elf || "")
            if (!sig) return
            if (!root.lastElfSig) { root.lastElfSig = sig; return }
            if (sig !== root.lastElfSig) {
                root.lastElfSig = sig
                root.reloadElfNow()
            }
        }
    }
    property var watches: profile.watch.map((w,i) => {
        const key=w.elf_declaration
        const matches=data.symbols.filter(s=>key ? s.declaration?.file===key.file &&
            s.declaration?.line===key.line && s.declaration?.symbol===key.symbol : s.name===w.name)
        const match=matches.length===1 ? matches[0] : null
        const changed = match && !match.ambiguous && !w.manual && !w.is_dynamic_ptr && Number(match.addr) !== Number(w.addr)
        return Object.assign({}, w, {ref: [i,""], editedDisplayFormat:null, binding:match?.binding, ambiguous:matches.length>1, missingDecl:!!key && !matches.length, decl_file:match?.decl_file || key?.file, decl_line:match?.decl_line || key?.line, currentAddress: changed ? match.addr : "", enum_map: w.enum_map || match?.enum_map, bit_offset: w.bit_offset ?? match?.bit_offset, bit_size: w.bit_size ?? match?.bit_size ?? 0})
    })
    property string notice: ""
    readonly property var roots: liveSymbols.filter(row => !row.member)
    property var extraWindows: []
    readonly property var allWindows: profile.windows.concat(extraWindows)
    readonly property var groups: [watches, members.checked ? liveSymbols : roots, allWindows]
    readonly property var formats: ["auto","dec","hex","bin","ascii","q15","q24","q31"]
    function channelIds(w) {
        const n = Number(w.count || 1)
        if (n > names.length || n < 1 || !Number.isInteger(n)) return []
        let ids = []
        for (let i=0; i<n; ++i)
            ids.push(names.indexOf(n===1 ? w.name : w.name+"["+i+"]"))
        return ids
    }
    function numberText(v) {
        const parts = v.toExponential(6).split("e")
        const exp = Number(parts[1])
        if (exp < -4 || exp >= 7)
            return Number(parts[0])+"e"+(exp<0?"-":"+")+String(Math.abs(exp)).padStart(2,"0")
        return String(Number(v.toPrecision(7)))
    }
    function typeLabel(row) {
        const bs = Number(row.bit_size || 0)
        const hasEnum = !!row.enum_map && Object.keys(row.enum_map).length > 0
        if (bs > 0) return (hasEnum ? "enum" : (row.dtype || "u32")) + ":" + bs
        if (hasEnum) return "enum"
        return row.dtype || row.binding || row.kind || ""
    }
    function valueText(w, values, compact) {
        if (!values.length) return "—"
        const mode = (w.fmt || "auto").toLowerCase()
        const fmt = mode==="auto" && w.is_ptr ? "hex" : mode
        const bitSize = Number(w.bit_size || 0)
        const bits = Number((w.dtype || "").slice(1))
        const floating = w.dtype==="f32" || w.dtype==="f64"
        const q = /^q([1-9]|[1-5][0-9]|6[0-2])$/.exec(fmt)
        const limit = compact && fmt!=="ascii" ? Math.min(3,values.length) : values.length
        let out = [], ascii = ""
        for (let i=0; i<limit; ++i) {
            const v = values[i]
            if (!isFinite(v)) {
                if (fmt==="ascii") return "—"
                out.push("—")
                continue
            }
            if ((fmt==="hex" || fmt==="bin") && bitSize > 0 && bitSize <= 32 && !floating) {
                const mask = bitSize === 32 ? 0xFFFFFFFF : ((1 << bitSize) - 1)
                const masked = ((v | 0) & mask) >>> 0
                if (fmt==="hex") {
                    const width = Math.max(2, Math.ceil(bitSize / 4))
                    out.push("0x" + masked.toString(16).toUpperCase().padStart(width, "0"))
                } else {
                    out.push("0b" + masked.toString(2).padStart(bitSize, "0"))
                }
            } else if (fmt==="hex" || fmt==="bin" || fmt==="ascii") {
                if (![8,16,32,64].includes(bits) || (bits===64 && !floating)) return "—"
                if (fmt==="hex" && w.is_ptr && values.length===1 && !v) return "NULL"
                const raw = new DataView(new ArrayBuffer(bits/8))
                if (floating && bits===64) raw.setFloat64(0,v,true)
                else if (floating) raw.setFloat32(0,v,true)
                else if (bits===32) raw.setUint32(0,v,true)
                else if (bits===16) raw.setUint16(0,v,true)
                else raw.setUint8(0,v)
                let digits = ""
                for (let j=0; j<bits/8; ++j) {
                    const b = raw.getUint8(j)
                    if (fmt==="ascii") {
                        if (!b) return '"'+ascii+'"'
                        ascii += b>=32 && b<=126 ? String.fromCharCode(b) : "."
                    } else digits = b.toString(fmt==="hex"?16:2).padStart(fmt==="hex"?2:8,"0")+digits
                }
                out.push((fmt==="hex"?"0x":"0b")+digits.toUpperCase())
            } else if (fmt==="auto" && Number.isInteger(v) && w.enum_map?.[String(v)] !== undefined) out.push(w.enum_map[String(v)]+" ("+v+")")
            else if (q && !floating) out.push(numberText(v/Math.pow(2,Number(q[1]))))
            else out.push(floating ? numberText(v) : String(v))
        }
        if (fmt==="ascii") return '"'+ascii+'"'
        if (limit<values.length) out.push("…")
        return values.length===1 ? out[0] : "["+out.join(", ")+"]"
    }
    function addWatch(row, type) {
        const isBitfield = Number(row.bit_size || 0) > 0
        const colors = ["#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1", "#FDD663"]
        const entry = Object.assign({}, row, {
            name: row.watch_name || row.name,
            dtype: type,
            count: isBitfield ? 1 : row.size/(Number(type.slice(1))/8),
            color: row.color || colors[watches.length % colors.length],
            visible: true,
            ref: [liveSymbols.indexOf(row), type]
        })
        watches = watches.concat([entry])
        syncLiveWatches()
        notice = "已添加 " + entry.name
    }
    function addManualWatch(addrVal, type, countVal) {
        const width = Number(type.slice(1)) / 8
        const cnt = Math.max(1, Math.min(64, Math.trunc(Number(countVal) || 1)))
        const addr = (addrVal >>> 0)
        const hex = "0x" + addr.toString(16).toUpperCase().padStart(8, "0")
        const spec = "@" + hex + ":" + type + ":" + cnt
        const colors = ["#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1", "#FDD663"]
        const entry = {
            name: "@" + hex,
            addr: addr,
            size: width * cnt,
            dtype: type,
            count: cnt,
            manual: true,
            visible: true,
            color: colors[watches.length % colors.length],
            fmt: "auto",
            ref: [0, spec],
            editedDisplayFormat: null
        }
        watches = watches.concat([entry])
        syncLiveWatches()
        notice = "已添加手动地址 " + entry.name
    }
    function removeWatchEntry(w) {
        watches = watches.filter(x => (x.watch_name || x.name) !== (w.watch_name || w.name))
        syncLiveWatches()
        notice = "已移除 " + (w.watch_name || w.name || "监视项")
    }
    property bool showHudCapsule: true
    property bool writeUnlocked: false
    property bool logDrawerOpen: false
    property var logEntries: ["就绪"]
    function appendLog(msg) {
        if (!msg) return
        const now = new Date()
        const ts = String(now.getHours()).padStart(2, "0") + ":" +
                   String(now.getMinutes()).padStart(2, "0") + ":" +
                   String(now.getSeconds()).padStart(2, "0")
        logEntries = logEntries.concat(["[" + ts + "] " + msg]).slice(-120)
    }
    onNoticeChanged: if (notice) appendLog(notice)
    onFailureChanged: if (failure) appendLog("ERROR: " + failure)
    Component.onCompleted: {
        try {
            const payload = JSON.parse(recording.loadUiConfig())
            Theme.loadPayload(payload)
            if (payload.config) {
                autoReloadElf = !!payload.config.auto_reload_elf
                if (typeof payload.config.hud_x === "number") hudCapsule.savedX = payload.config.hud_x
                if (typeof payload.config.hud_y === "number") hudCapsule.savedY = payload.config.hud_y
                hudCapsule.collapsed = !!payload.config.hud_collapsed
            }
        } catch (e) {}
    }
    Shortcut { sequence: "Ctrl+K"; onActivated: symbolPalette.open() }
    Shortcut { sequence: "Ctrl+,"; onActivated: settingsDialog.open() }
    Shortcut {
        sequence: "Space"
        enabled: root.live && !root.replay && root.collecting && !symbolPalette.visible && !settingsDialog.visible && !targetPopover.visible
        onActivated: topbarPauseBtn.clicked()
    }
    TargetPopover {
        id: targetPopover
        parent: Overlay.overlay
        x: Math.max(8, Math.min(root.width - width - 8, targetPill.mapToItem(Overlay.overlay, 0, 0).x))
        y: topbar.height + 6
        backend: root.recording
        projectPath: root.projectSource
        elfPath: root.targetElf
        deviceName: root.targetDevice
        probeType: root.targetProbe
        probeSerial: root.targetSerial
        speedKhz: root.targetSpeedKhz
        pollMs: root.targetPollMs
        autoReloadElf: root.autoReloadElf
        onOpenProjectRequested: path => root.loadFileInPlace(path)
        onSaveProjectRequested: saveDialog.open()
        onReloadElfRequested: path => {
            if (path && path !== root.targetElf) root.loadFileInPlace(path)
            else root.reloadElfNow()
        }
        onTargetApplied: st => {
            const elfChanged = st.elf && st.elf !== root.targetElf
            root.targetDevice = st.device
            root.targetProbe = st.probe
            root.targetSerial = st.probe_serial
            root.targetSpeedKhz = st.speed
            root.targetPollMs = st.poll_ms
            root.autoReloadElf = st.auto_reload_elf
            if (elfChanged) root.loadFileInPlace(st.elf)
            else root.notice = "已更新目标配置 · " + root.targetDevice + " (" + root.targetSpeedKhz + " kHz)"
        }
    }
    HistoryDialog {
        id: historyDialog
        parent: Overlay.overlay
        backend: root.recording
    }
    OpenProject {
        id: fileMenu
        objectName: "openProject"
        visible: false
        backend: root.recording
        projectPath: root.projectSource
        onReplayRequested: file => root.recording.launchSession(root.snapshot, root.currentEdits(), "replay:" + root.recording.localPath(file))
    }
    Dialog {
        id: aiBridgeDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "AI 调试接口与本地 MCP / HTTP 网桥"
        modal: false
        width: Math.min(620, root.width - 32)
        background: Rectangle { radius: Theme.radiusLg; color: Theme.glassPopup; border.color: Theme.glassBorder }
        contentItem: ColumnLayout {
            spacing: 10
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.fg
                text: "Rust 原生提供 14 项只读/影子 MCP 工具（ELF 符号与源码定位、SVD 外设、Memory、RTT、HardFault、8 模型拟合、LQR/MLP 影子控制器、探针发现与实时波形分析）。"
            }
            Label { text: "Stdio MCP 启动命令（Claude / Cursor / T3 Code）："; color: Theme.muted; font.pixelSize: 12 }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: mcpCmdLbl.implicitHeight + 14
                radius: Theme.radiusSm
                color: Theme.entryBg
                border.color: Theme.glassBorder
                Label {
                    id: mcpCmdLbl
                    anchors.fill: parent; anchors.margins: 7
                    font.family: "monospace"; font.pixelSize: 11; color: Theme.accent
                    wrapMode: Text.WrapAnywhere
                    text: "./desktop/run.sh --mcp --monitor=demo " + (root.projectSource || "<project.livedebug>")
                }
            }
            Label { text: "本地 Streamable HTTP / 外部控制器桥接（仅绑定 127.0.0.1）："; color: Theme.muted; font.pixelSize: 12 }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: httpCmdLbl.implicitHeight + 14
                radius: Theme.radiusSm
                color: Theme.entryBg
                border.color: Theme.glassBorder
                Label {
                    id: httpCmdLbl
                    anchors.fill: parent; anchors.margins: 7
                    font.family: "monospace"; font.pixelSize: 11; color: Theme.ok
                    wrapMode: Text.WrapAnywhere
                    text: "./desktop/run.sh --http=18080 --monitor=demo " + (root.projectSource || "<project.livedebug>")
                }
            }
            RowLayout {
                Layout.fillWidth: true
                PillButton { compact: true; text: "复制 MCP 命令"; onClicked: { root.recording.copyTable(mcpCmdLbl.text); root.notice = "已复制 MCP 启动命令" } }
                PillButton { compact: true; text: "复制 HTTP 命令"; onClicked: { root.recording.copyTable(httpCmdLbl.text); root.notice = "已复制 HTTP 桥接命令" } }
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "primary"; text: "关闭"; onClicked: aiBridgeDialog.close() }
            }
        }
    }
    SettingsDialog {
        id: settingsDialog
        parent: Overlay.overlay
        backend: root.recording
        onConfigApplied: cfg => {
            if (cfg && cfg.auto_reload_elf !== undefined) root.autoReloadElf = !!cfg.auto_reload_elf
            root.notice = "已应用主题与系统设置 (" + Theme.themeId + ")"
        }
    }
    SymbolPaletteDialog {
        id: symbolPalette
        parent: Overlay.overlay
        symbols: root.data.symbols || []
        watches: root.watches
        typeFormatter: row => root.typeLabel(row)
        onWatchAdded: (row, dtype) => root.addWatch(row, dtype)
        onSourceRequested: row => root.showSource(row)
        onManualWatchRequested: manualWatchDialog.open()
    }
    function exerciseTheme() {
        const before = Theme.themeId
        settingsDialog.open()
        settingsDialog.draftThemeId = "cyber"
        settingsDialog.reject()
        if (Theme.themeId !== before) return false
        settingsDialog.open()
        settingsDialog.draftThemeId = "cyber"
        settingsDialog.commitDraft()
        settingsDialog.accept()
        const ok = Theme.themeId === "cyber"
        // Restore prior theme cleanly so user's saved theme isn't polluted by smoke test
        settingsDialog.draftThemeId = before
        settingsDialog.commitDraft()
        return ok
    }
    Dialog {
        id: writeVarDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "在线写入真机变量"
        modal: true
        property var targetWatch: null
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: {
            const w = targetWatch
            if (!w) return
            const addr = typeof w.addr === "number" ? w.addr : parseInt(String(w.addr || "0"), 16)
            const err = root.recording.writeVariable(
                addr,
                String(w.dtype || "u32"),
                Number(w.bit_offset || 0),
                Number(w.bit_size || 0),
                writeVarValue.text
            )
            root.notice = err ? ("写入失败 · " + err) : ("已写入 " + (w.name || "") + " = " + writeVarValue.text)
        }
        ColumnLayout {
            spacing: 8
            Label {
                text: writeVarDialog.targetWatch
                    ? (writeVarDialog.targetWatch.name + "  (" + root.typeLabel(writeVarDialog.targetWatch) + ")")
                    : ""
                color: "#62dfce"
            }
            TextField {
                id: writeVarValue
                Layout.fillWidth: true
                placeholderText: "支持十进制、0x十六进制、0b二进制或浮点数"
                selectByMouse: true
                onAccepted: writeVarDialog.accept()
            }
        }
    }
    Dialog {
        id: manualWatchDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "添加手动地址监视"
        modal: true
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: {
            const raw = manualAddrEdit.text.trim().replace(/_/g, "")
            const v = /^0x/i.test(raw) ? parseInt(raw, 16) : parseInt(raw, 16)
            if (isFinite(v) && v >= 0 && v <= 0xFFFFFFFF)
                root.addManualWatch(v, manualTypeBox.currentText, manualCountSpin.value)
            else
                root.notice = "无效十六进制地址: " + manualAddrEdit.text
        }
        GridLayout {
            columns: 2
            Label { text: "地址 (Hex)" }
            TextField { id: manualAddrEdit; text: "0x20000000"; selectByMouse: true }
            Label { text: "数据类型" }
            ComboBox { id: manualTypeBox; model: ["u8","i8","u16","i16","u32","i32","f32","f64"]; currentIndex: 4 }
            Label { text: "元素数量" }
            SpinBox { id: manualCountSpin; from: 1; to: 64; value: 1 }
        }
    }
    Shortcut { sequence: StandardKey.SaveAs; onActivated: saveDialog.open() }
    Dialogs.FileDialog {
        id: saveDialog
        title: "另存为新工程"
        fileMode: Dialogs.FileDialog.SaveFile
        options: Dialogs.FileDialog.DontConfirmOverwrite
        defaultSuffix: "livedebug"
        nameFilters: ["LiveDebug (*.livedebug)"]
        onAccepted: root.saveCopy(selectedFile)
    }
    readonly property var waveOwners: root.waveNames.map(name => {
        const exact = root.profile.watch.find(w => w.name===name)
        if (exact) return exact
        const base = name.replace(/\[\d+\]$/, "")
        return root.profile.watch.find(w => w.name===base && w.count>1) || {name:name}
    })
    readonly property var availableWaves: [...new Set(waveOwners.filter(w=>!w.is_struct).map(w=>w.name))]
    readonly property var waveChoices: live ? availableWaves.filter(n=>waveOwners.some(w=>w.name===n && w.visible!==false))
                                             : watches.filter(w=>!w.is_struct && w.visible!==false).map(w=>w.name)
    property int meshRevision: 0
    property var currentMeshes: data.meshes || ({})
    Connections {
        target: root.recording
        function onMeshesLoaded(revision,json) {
            if (revision===root.meshRevision) root.currentMeshes=JSON.parse(json)
        }
    }
    Dialogs.FileDialog {
        id: meshPicker
        nameFilters: ["3D 模型 (*.stl *.STL *.3mf *.3MF)"]
        onAccepted: poseDialog.edit("file",root.recording.localPath(selectedFile))
    }
    Dialogs.ColorDialog {
        id: poseColor
        property string key
        onAccepted: poseDialog.edit(key,selectedColor.toString())
    }
    Dialog {
        id: poseDialog
        title: target ? "3D 对象配置" : "新建 3D 姿态窗口"
        modal: true
        anchors.centerIn: parent
        width: Math.min(root.width-32,510)
        height: Math.min(root.height-32,620)
        property var target: null
        property var objects: []
        property int slot: 0
        readonly property var obj: objects[slot] || {}
        readonly property var modes: ["四元数 (wxyz)","四元数 (W·X·Y·Z)","欧拉角 (RYP)","欧拉角 (R·Y·P)","旋转矩阵 (3×3)","齐次矩阵 (4×4)"]
        readonly property var fields: [["q"],["qw","qx","qy","qz"],["e"],["roll","yaw","pitch"],["r9"],["m4"]]
        readonly property var labels: ({q:"WXYZ 数组",qw:"W",qx:"X",qy:"Y",qz:"Z",e:"RYP 数组",roll:"Roll",yaw:"Yaw",pitch:"Pitch",r9:"3×3 数组",m4:"4×4 数组",px:"位置 X",py:"位置 Y",pz:"位置 Z"})
        readonly property var scalars: {
            if (root.live) return root.names
            const result=[]
            for (const w of root.watches) {
                if (w.is_struct) continue
                if (w.count>1) {
                    for (let i=0;i<Math.min(w.count,4096);i++) result.push(w.name+"["+i+"]")
                } else result.push(w.name)
            }
            return result
        }
        function choices(key) {
            const n=({q:4,e:3,r9:9,m4:16})[key]
            if (!n) return scalars
            const names=new Set(scalars)
            return scalars.filter(x=>x.endsWith("[0]")).map(x=>x.slice(0,-3))
                .filter(x=>Array.from({length:n},(_,i)=>names.has(x+"["+i+"]")).every(Boolean))
        }
        function begin(panel) {
            target=panel
            slot=0
            objects=panel ? (panel.poseEdits ?? panel.modelData.state?.pose_objects ?? []).slice() : []
            if (!objects.length) appendObject()
            open()
        }
        function appendObject() {
            objects=objects.concat([{mode:modes[0],model:"正方体",fill:"实心",size:"0.5",trail:"1"}])
            slot=objects.length-1
        }
        function edit(key,value) {
            const copy=objects.slice()
            const next=Object.assign({},obj)
            next[key]=value
            copy[slot]=next
            objects=copy
        }
        contentItem: ColumnLayout {
            RowLayout {
                ComboBox {
                    Layout.fillWidth: true
                    model: poseDialog.objects.map((_,i)=>"对象 "+(i+1))
                    currentIndex: poseDialog.slot
                    onActivated: i=>poseDialog.slot=i
                }
                Button { text: "＋ 对象"; enabled: poseDialog.objects.length<10; onClicked: poseDialog.appendObject() }
                Button {
                    text: "移除末项"
                    enabled: poseDialog.objects.length>1
                    onClicked: {
                        poseDialog.slot=Math.min(poseDialog.slot,poseDialog.objects.length-2)
                        poseDialog.objects=poseDialog.objects.slice(0,-1)
                    }
                }
            }
            ComboBox {
                id: poseMode
                Layout.fillWidth: true
                model: poseDialog.modes
                currentIndex: Math.max(0,model.indexOf(({
                    "四元数 (单变量 wxyz)":model[0],"四元数 (WXYZ 分量)":model[1],
                    "欧拉角 (单变量 RYP)":model[2],"欧拉角 (ROLL·YAW·PITCH)":model[3],
                    "旋转矩阵 (9 个 f32)":model[4],"4×4 齐次矩阵 HTM (16 个 f32)":model[5]
                })[poseDialog.obj.mode] || poseDialog.obj.mode))
                onActivated: i=>poseDialog.edit("mode",model[i])
            }
            ScrollView {
                id: poseScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true
                ColumnLayout {
                    width: poseScroll.availableWidth
                    Repeater {
                        id: poseFields
                        model: (poseDialog.fields[poseMode.currentIndex] || []).concat(["px","py","pz"])
                        RowLayout {
                            required property string modelData
                            function selectChannel(name) { channel.activated(channel.model.indexOf(name)) }
                            Label { text: poseDialog.labels[modelData]; Layout.preferredWidth: 108 }
                            ComboBox {
                                id: channel
                                Layout.fillWidth: true
                                model: [...new Set(["",poseDialog.obj[modelData] || ""].concat(poseDialog.choices(modelData)))]
                                currentIndex: model.indexOf(poseDialog.obj[modelData] || "")
                                displayText: currentText || "未绑定"
                                onActivated: i=>poseDialog.edit(modelData,model[i])
                            }
                        }
                    }
                    RowLayout {
                        Label { text: "模型" }
                        ComboBox {
                            id: modelChoice
                            model: ["正方体","球","无","文件"]
                            currentIndex: Math.max(0,model.indexOf(poseDialog.obj.model))
                            onActivated: i=>poseDialog.edit("model",model[i])
                        }
                        Label { text: "尺寸" }
                        SpinBox {
                            id: modelSize
                            from: 2; to: 10000
                            editable: true
                            value: Math.round(Number(poseDialog.obj.size ?? 0.5)*100)
                            textFromValue: (v,locale)=>(v/100).toLocaleString(locale,"f",2)
                            valueFromText: (t,locale)=>Math.round(Number.fromLocaleString(locale,t)*100)
                            validator: DoubleValidator { bottom: 0.02; top: 100; decimals: 2 }
                            onValueModified: poseDialog.edit("size",String(value/100))
                        }
                    }
                    RowLayout {
                        visible: poseDialog.obj.model==="文件"
                        Button { text: "选择模型…"; onClicked: meshPicker.open() }
                        Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 40
                            elide: Text.ElideMiddle
                            text: poseDialog.obj.file || "未选择"
                            ToolTip.visible: pathHover.hovered
                            ToolTip.text: text
                            HoverHandler { id: pathHover }
                        }
                        Label { text: "面数上限" }
                        SpinBox {
                            from: 500; to: 30000; stepSize: 500
                            editable: true
                            value: Number(poseDialog.obj.max_tris || 8000)
                            onValueModified: poseDialog.edit("max_tris",String(value))
                        }
                    }
                    RowLayout {
                        Repeater {
                            model: ["color","trail_color"]
                            RowLayout {
                                required property string modelData
                                Rectangle {
                                    width: 18; height: 18; radius: 4
                                    border.color: "#94a3b8"
                                    color: poseDialog.obj[modelData] || "transparent"
                                }
                                Button {
                                    text: modelData==="color" ? "模型颜色" : "轨迹颜色"
                                    onClicked: {
                                        poseColor.key=modelData
                                        poseColor.selectedColor=poseDialog.obj[modelData] || "#81c6f5"
                                        poseColor.open()
                                    }
                                }
                                Button { text: "默认"; onClicked: poseDialog.edit(modelData,"") }
                            }
                        }
                    }
                    RowLayout {
                        Label { text: "外观" }
                        ComboBox {
                            model: ["实心","边框"]
                            currentIndex: poseDialog.obj.fill==="边框" ? 1 : 0
                            onActivated: i=>poseDialog.edit("fill",model[i])
                        }
                        Label { text: "轨迹 (秒)" }
                        SpinBox {
                            from: 1; to: 600
                            editable: true
                            value: Math.round(Number(poseDialog.obj.trail ?? 1)*10)
                            textFromValue: (v,locale)=>(v/10).toLocaleString(locale,"f",1)
                            valueFromText: (t,locale)=>Math.round(Number.fromLocaleString(locale,t)*10)
                            validator: DoubleValidator { bottom: 0.1; top: 60; decimals: 1 }
                            onValueModified: poseDialog.edit("trail",String(value/10))
                        }
                    }
                }
            }
        }
        standardButtons: Dialog.Ok | Dialog.Cancel
        property bool missingFile: objects.some(o=>o.model==="文件" && !o.file)
        onMissingFileChanged: if (visible) standardButton(Dialog.Ok).enabled=!missingFile
        onOpened: standardButton(Dialog.Ok).enabled=!missingFile
        function meshKeys(rows) {
            return JSON.stringify(rows.map(o=>o.model==="文件" ? [o.file,o.max_tris] : null))
        }
        onAccepted: {
            const old=target ? (target.poseEdits ?? target.modelData.state?.pose_objects ?? []) : []
            const reload=meshKeys(old)!==meshKeys(objects) && old.concat(objects).some(o=>o.model==="文件")
            if (!target) stage.addPose(objects)
            else target.updatePose(objects)
            if (root.live && reload) stage.reloadMeshes()
        }
    }
    Dialog {
        id: waveDialog
        title: "新建波形窗口"
        modal: true
        anchors.centerIn: parent
        width: Math.min(470, root.width-32)
        height: Math.min(490, root.height-32)
        property var selected: []
        function begin() {
            selected = root.waveChoices.slice()
            paneCount.value = 1
            open()
        }
        contentItem: ColumnLayout {
            RowLayout {
                Button { text: "全选"; onClicked: waveDialog.selected=root.waveChoices.slice() }
                Button { text: "清空"; onClicked: waveDialog.selected=[] }
                Label { text: "子图数" }
                SpinBox { id: paneCount; from: 1; to: 4 }
            }
            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: root.waveChoices
                ScrollBar.vertical: ScrollBar {}
                delegate: CheckBox {
                    required property string modelData
                    width: ListView.view.width
                    text: modelData
                    checked: waveDialog.selected.includes(modelData)
                    onClicked: waveDialog.selected = checked ? waveDialog.selected.concat([modelData]) : waveDialog.selected.filter(n=>n!==modelData)
                }
            }
        }
        footer: DialogButtonBox {
            Button { text: "取消"; DialogButtonBox.buttonRole: DialogButtonBox.RejectRole }
            Button {
                text: "创建 ("+waveDialog.selected.length+")"
                enabled: waveDialog.selected.length>0
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
        }
        onAccepted: stage.addWave(selected,paneCount.value)
    }
    function reviewTestPoint() {
        return panels.itemAt(panels.count-1).reviewPoint()
    }
    function trailTestPoints() {
        return panels.itemAt(panels.count-1).testPoints()
    }
    function trailTestVisible() {
        for (let i=0;i<panels.count;i++) if (!panels.itemAt(i).cursorVisible()) return false
        return true
    }
    function poseDrawCount() {
        return panels.itemAt(panels.count-1)?.renderedObjects || 0
    }
    function exerciseAppearance(path) {
        tabs.currentIndex=2
        const panel=panels.itemAt(panels.count-1)
        if (panel?.modelData.kind!=="pose") return false
        poseDialog.begin(panel)
        if (poseDialog.objects.length<2) return false
        modelChoice.activated(3)
        poseDialog.edit("file",path+".missing")
        poseDialog.accept()
        poseDialog.begin(panel)
        meshPicker.selectedFile=root.recording.localFile(path)
        meshPicker.accepted()
        poseColor.key="color"
        poseColor.selectedColor="#33ccaa"
        poseColor.accepted()
        modelSize.value=125
        modelSize.valueModified()
        poseDialog.slot=1
        modelChoice.activated(1)
        poseColor.key="trail_color"
        poseColor.selectedColor="#ff8800"
        poseColor.accepted()
        poseDialog.accept()
        return panel.poseEdits[0].file===path && panel.poseEdits[1].model==="球"
    }
    function exercisePose() {
        tabs.currentIndex=2
        poseDialog.begin(null)
        for (let i=0;i<6;i++) {
            poseMode.activated(i)
            if (poseFields.count!==poseDialog.fields[i].length+3) return false
        }
        poseMode.activated(3)
        poseFields.itemAt(1).selectChannel(poseDialog.scalars[0])
        poseDialog.accept()
        const p=panels.itemAt(panels.count-1)
        poseDialog.begin(p)
        poseDialog.appendObject()
        poseFields.itemAt(1).selectChannel(poseDialog.scalars[1])
        poseDialog.accept()
        poseDialog.begin(p)
        poseDialog.edit("yaw","")
        poseDialog.reject()
        return p.poseEdits.length===2 && !!p.poseEdits[0].yaw && !!p.poseEdits[1].px
    }
    function exerciseArrange(mode) {
        tabs.currentIndex=2
        if (!panels.count) return false
        arrangeMenu.popup()
        arrangeMenu.close()
        const first=root.allWindows.findIndex((_,i)=>!stage.closed.includes(i))
        if (first<0) return false
        const chip=chips.itemAt(first)
        chip.testSnap()
        if (chip.panel.zone!=="br") return false
        const hasOther=root.allWindows.some((_,i)=>i!==first && !stage.closed.includes(i) && !panels.itemAt(i).hidden)
        chip.clicked()
        if (chip.panel.hidden!==hasOther) return false
        stage.minimize(first)
        arrangeMenu.itemAt(["h","grid","cascade"].indexOf(mode)).triggered()
        return stage.snapshot().every(w=>w.closed || !w.minimized)
    }
    function exerciseCloseWindow(i) {
        tabs.currentIndex=2
        if (i<0 || i>=panels.count) return false
        stage.closeWindow(i)
        if (!stage.snapshot()[i].closed || panels.itemAt(i).visible) return false
        stage.restore()
        if (stage.closed.length || stage.snapshot()!==null) return false
        stage.closeWindow(i)
        return stage.snapshot()[i].closed
    }
    function exerciseNewWave() {
        if (!waveChoices.length) return false
        tabs.currentIndex=2
        const size=panels.count
        waveDialog.begin()
        paneCount.value=Math.min(2,waveChoices.length)
        waveDialog.accept()
        return panels.count===size+1 && !!stage.snapshot()[size].newWave
    }
    property int smokeSvdIndex: -1
    property string smokeSvdFile: ""
    FaultDialog {
        id: faultDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        backend: root.recording
        projectSource: root.projectSource
        elfRaw: root.profile.target?.elf || ""
        deviceName: root.profile.target?.device || ""
    }
    function exerciseFault() {
        const r = faultDialog.runDiagnose("bfsr_preciserr")
        const ok = faultDialog.runDiagnose("healthy")
        return !!r?.ok && r.in_fault && r.fault_addr === "0x40023800" && !!ok?.ok && !ok.in_fault
    }
    function exerciseRtt() {
        tabs.currentIndex=2
        let idx=root.allWindows.findIndex((w,i)=>w.kind==="rtt" && !stage.closed.includes(i))
        if (idx<0) {
            stage.addRtt()
            idx=panels.count-1
        }
        stage.activate(idx)
        const rtt=panels.itemAt(idx)?.rttViewItem
        if (!rtt) return false
        rtt.streamEnabled=true
        rtt.streamProto="justfloat"
        rtt.streamChannels=3
        rtt.emitEdit()
        if (rtt.demoMode) {
            rtt.pollOnce()
            if (!rtt.logLines.length || rtt.streamValues.length!==3) return false
            if (!rtt.sendCommand("status")) return false
            rtt.hexSend=true
            if (!rtt.sendCommand("AA 55 01")) return false
            rtt.hexSend=false
            rtt.emitEdit()
        }
        return !!stage.snapshot()[idx]
    }
    function exerciseMem(exportPath) {
        tabs.currentIndex=2
        let idx=root.allWindows.findIndex((w,i)=>w.kind==="mem" && !stage.closed.includes(i))
        if (idx<0) {
            stage.addMem()
            idx=panels.count-1
        }
        stage.activate(idx)
        const mem=panels.itemAt(idx)?.memViewItem
        if (!mem) return false
        mem.unitBytes=4
        mem.pageSize=128
        mem.jumpTo(0x20000000,"SRAM")
        if (mem.demoMode) {
            if (mem.rows.length!==8 || !mem.rows[1].ascii.startsWith("LiveDebug Rust M")) return false
            if (exportPath && exportPath.length>0) {
                if (!mem.exportTo(root.recording.localFile(exportPath))) return false
            }
        }
        return !!stage.snapshot()[idx]
    }
    function exerciseSvd(filePath) {
        tabs.currentIndex=2
        let idx=root.allWindows.findIndex((w,i)=>w.kind==="svd" && !stage.closed.includes(i))
        if (idx<0) {
            stage.addSvd()
            idx=panels.count-1
        }
        stage.activate(idx)
        smokeSvdIndex=idx
        smokeSvdFile=filePath || ""
        const svd=panels.itemAt(idx)?.svdViewItem
        if (!svd) return false
        if (smokeSvdFile.length>0) {
            svd.requestLoad(smokeSvdFile,false)
            svd.emitEdit()
        }
        return true
    }
    function verifySvd() {
        const panel=panels.itemAt(smokeSvdIndex)
        const svd=panel?.svdViewItem
        if (!svd || !svd.device || svd.loadError.length>0) return false
        const periphs=svd.device.peripherals || []
        if (!periphs.length) return false
        if (smokeSvdFile.length>0 || !svd.useMock) {
            const first=periphs[0]
            svd.selectedPeriph=first.name
            svd.emitEdit()
            return !svd.useMock && svd.svdPath.length>0 && svd.registerRows.length>0
        }
        svd.selectedPeriph="RCC"
        svd.searchText="SWS"
        svd.emitEdit()
        const rows=svd.registerRows
        const swsRow=rows.find(r=>r.kind==="field" && r.field.name==="SWS")
        if (!swsRow) return false
        if (svd.demoMode) {
            svd.refreshRegisters()
            const v=svd.regValues[String(swsRow.reg.addr)]
            if (v===undefined || svd.formatFieldValue(svd.extractField(v,swsRow.field),swsRow.field)!=="PLL (2)")
                return false
            // Verify USART1.DR readAction=clear is skipped until includeSideEffects is toggled
            svd.searchText=""
            svd.selectedPeriph="USART1"
            svd.includeSideEffects=false
            svd.refreshRegisters()
            const dr=svd.currentPeripheral.registers.find(r=>r.name==="DR")
            if (!dr || svd.regValues[String(dr.addr)]!==undefined) return false
            svd.includeSideEffects=true
            svd.refreshRegisters()
            if (svd.regValues[String(dr.addr)]===undefined) return false
            svd.includeSideEffects=false
        }
        svd.searchText=""
        svd.selectedPeriph="TIM1"
        svd.emitEdit()
        return !!stage.snapshot()[smokeSvdIndex]
    }
    function exerciseSession(symbolName, replayUrl) {
        if (symbolName) {
            const row = data.symbols.find(s => s.name===symbolName && !s.ambiguous)
            if (!row) return false
            watches = []
            addWatch(row, row.dtype || "u32")
            watches[0].editedDisplayFormat = "hex"
        }
        if (replayUrl) { fileMenu.loadReplay(replayUrl); return true }
        monitorDialog.open()
        backendChoice.currentIndex = 0
        monitorDialog.accept()
        return true
    }
    function launchMonitor(mode) {
        if (root.live || fileMenu.busy) return
        fileMenu.busy = true
        recording.launchSession(snapshot, currentEdits(), mode)
    }
    Dialog {
        id: monitorDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(520, root.width-32)
        title: "连接探针 / 启动采集"
        property var detectedProbes: []
        background: Rectangle {
            radius: Theme.radiusLg
            color: Theme.glassPopup
            border.color: Theme.glassBorder
        }
        function refreshProbes() {
            detectedProbes = JSON.parse(root.recording.discoverProbes())
            if (detectedProbes.length > 0) {
                if (!probeSerial.text.trim()) probeSerial.text = detectedProbes[0].serial || ""
                backendChoice.currentIndex = 1
            } else {
                backendChoice.currentIndex = 0
            }
        }
        contentItem: ColumnLayout {
            spacing: 12
            Label {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Theme.muted
                font.pixelSize: 12
                text: root.projectSource || root.profile.target?.elf || ""
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.fg
                text: "将采集当前的 " + root.watches.length + " 个监视项（不会覆盖原工程文件）。"
            }
            ThemedComboBox {
                id: backendChoice
                Layout.fillWidth: true
                model: ["模拟采集 (Demo)", "J-Link · SWD 实机连接"]
            }
            RowLayout {
                visible: backendChoice.currentIndex === 1
                Layout.fillWidth: true
                ThemedComboBox {
                    id: detectedProbeBox
                    Layout.fillWidth: true
                    model: monitorDialog.detectedProbes.length > 0
                        ? monitorDialog.detectedProbes.map(p => p.label)
                        : ["未检测到 USB J-Link（可手动输入序列号）"]
                    enabled: monitorDialog.detectedProbes.length > 0
                    onActivated: i => {
                        const p = monitorDialog.detectedProbes[i]
                        if (p && p.serial) probeSerial.text = p.serial
                    }
                }
                PillButton {
                    compact: true
                    text: "刷新探针"
                    onClicked: monitorDialog.refreshProbes()
                }
            }
            Label {
                visible: backendChoice.currentIndex === 1
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.muted
                font.pixelSize: 12
                text: "已支持自动发现 J-Link 并合并相邻 SRAM 块高速采样。请确认目标板与 ELF 一致，且探针未被其他程序占用。"
            }
            ThemedTextField {
                id: probeSerial
                Layout.fillWidth: true
                visible: backendChoice.currentIndex === 1
                placeholderText: "J-Link USB 序列号"
                validator: RegularExpressionValidator { regularExpression: /[0-9]{1,12}/ }
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: monitorDialog.reject() }
                PillButton {
                    compact: true
                    variant: "primary"
                    text: backendChoice.currentIndex === 0 ? "启动模拟" : "连接探针"
                    enabled: backendChoice.currentIndex === 0 || (probeSerial.acceptableInput && Number(probeSerial.text)>0 && Number(probeSerial.text)<=4294967295)
                    onClicked: monitorDialog.accept()
                }
            }
        }
        onOpened: refreshProbes()
        onAccepted: root.launchMonitor(backendChoice.currentIndex === 0 ? "demo" : "jlink:"+probeSerial.text)
    }
    function currentEdits() {
        return JSON.stringify({watch:watches.map(w => w.ref), formats:watches.map(w => w.editedDisplayFormat || null), layout:stage.snapshot()})
    }
    function saveCopy(url) {
        const edits = currentEdits()
        notice = url ? writer.saveAs(edits, url) : writer.save(edits)
        return notice
    }
    readonly property var filtered: {
        const key = search.text.trim().toLowerCase()
        const rows = groups[tabs.currentIndex] || []
        const subset=tabs.currentIndex===1 && localOnly.checked ? rows.filter(r=>r.binding==="STB_LOCAL") : rows
        return key ? subset.filter(r => JSON.stringify([r.name, r.title, r.addr, r.dtype, r.kind,r.binding,r.decl_file,r.watch_name]).toLowerCase().includes(key)) : subset
    }
    width: 1180
    height: 720
    minimumWidth: 680
    minimumHeight: 400
    visible: true
    title: "LiveDebug · " + profile.name
    color: Theme.winBg
    Behavior on color { ColorAnimation { duration: Theme.animMs } }
    // Full-bleed M3 ambient gradient + optional custom desktop wallpaper
    Rectangle {
        anchors.fill: parent
        z: -2
        gradient: Gradient {
            orientation: Gradient.Vertical
            GradientStop { position: 0.0; color: Theme.winBg }
            GradientStop { position: 0.55; color: Theme.plotBg }
            GradientStop { position: 1.0; color: Theme.withAlpha(Theme.primaryContainer, Theme.isDark ? 0.32 : 0.25) }
        }
    }
    Image {
        anchors.fill: parent
        z: -1
        visible: Theme.bgImage.length > 0
        source: Theme.bgImage ? root.recording.localFile(Theme.bgImage) : ""
        opacity: Theme.bgOpacity
        fillMode: Theme.bgFit === "contain" ? Image.PreserveAspectFit
                : Theme.bgFit === "stretch" ? Image.Stretch : Image.PreserveAspectCrop
        asynchronous: true
        cache: false
    }
    readonly property var lineColors: ["#62dfce","#ffa761","#c5a5ff","#ff86ad","#82bcff"]
    component SpectrumPlot: Canvas {
        required property var series
        required property int mode
        required property real minimum
        required property real maximum
        required property bool decibels
        required property bool labelPeaks
        property string hint: "需要至少 8 个有效采样点"
        onSeriesChanged: requestPaint()
        onModeChanged: requestPaint()
        onMinimumChanged: requestPaint()
        onMaximumChanged: requestPaint()
        onLabelPeaksChanged: requestPaint()
        onDecibelsChanged: requestPaint()
        onVisibleChanged: if (visible) requestPaint()
        onPaint: {
            const c=getContext("2d")
            c.reset()
            c.fillStyle="#101620"; c.fillRect(0,0,width,height)
            c.font="12px sans-serif"; c.fillStyle="#acbdd5"
            const traces=series
            if (!traces.length) { c.fillText(hint,25,40); return }
            const ny=Math.max(...traces.map(s=>(s.mags.length-1)*s.step))
            let l=0,h=ny
            if (mode===2) {
                l=minimum; h=Math.min(ny,maximum)
            } else if (mode===0) {
                const peaks=traces.reduce((a,s)=>a.concat(s.peaks),[])
                if (peaks.length) {
                    const top=Math.max(...peaks.map(p=>p[1]))
                    const fs=peaks.filter(p=>p[1]>=(decibels?top-16:top*0.15)).map(p=>p[0])
                    const lo=Math.min(...fs),hi=Math.max(...fs),mid=(lo+hi)/2
                    const margin=hi-lo>0.001 ? Math.max((hi-lo)*0.85,mid*0.25,4) : Math.max(mid*0.45,5)
                    l=Math.max(0,mid-margin); h=Math.min(ny,mid+margin)
                }
            }
            if (!(h>l && l>=0)) {c.fillText("请检查频率范围",20,30); return}
            let low=decibels ? Infinity : 0, high=-Infinity
            function bins(s,fn) {
                for (let i=Math.ceil(l/s.step);i<s.mags.length && i*s.step<=h;++i) fn(i*s.step,s.mags[i])
            }
            for (const s of traces) bins(s,(f,v)=>{low=Math.min(low,v); high=Math.max(high,v)})
            if (!isFinite(high)) {c.fillText("范围内无频点",20,30); return}
            high=Math.max(high,low+1e-9)
            const x=f=>70+(width-124)*(f-l)/(h-l)
            const y=v=>30+(height-62)*(high-v)/(high-low)
            c.strokeStyle="#33475e"
            for (let k=0;k<=4;k++) {
                const f=l+(h-l)*k/4,v=low+(high-low)*k/4
                c.beginPath(); c.moveTo(x(f),30); c.lineTo(x(f),height-32)
                c.moveTo(70,y(v)); c.lineTo(width-54,y(v)); c.stroke()
                c.fillText(Number(f.toPrecision(5))+" Hz",x(f)-16,height-9)
                c.fillText(String(Number(v.toPrecision(4))),4,y(v)+4)
            }
            traces.forEach((s,j)=>{
                c.strokeStyle=c.fillStyle=root.lineColors[j%5]
                c.beginPath()
                let first=true
                bins(s,(f,v)=>{if(first)c.moveTo(x(f),y(v));else c.lineTo(x(f),y(v));first=false})
                c.stroke()
                if (labelPeaks) for (const p of s.peaks) if (p[0]>=l && p[0]<=h)
                    c.fillText(Number(p[0].toPrecision(5))+" Hz",x(p[0])-16,y(p[1])-6)
            })
            root.spectrumDrawn=true
        }
    }
    property bool xyDrawn: false
    function exerciseXY() {
        xyDrawn=false
        tabs.currentIndex=2
        root.fraction=1
        for (let i=0;i<panels.count;i++) if (panels.itemAt(i).showXY()) return
        stage.addXY()
        panels.itemAt(panels.count-1).showXY()
    }
    property bool spectrumDrawn: false
    function exerciseSpectrum() {
        spectrumDrawn=false
        tabs.currentIndex=2
        for (let i=0;i<panels.count;i++) if (panels.itemAt(i).showSpectrum()) return
    }
    function exerciseFit() {
        tabs.currentIndex=2
        for (let i=0;i<panels.count;i++) if (panels.itemAt(i).showFit()) return true
        return false
    }
    function showSource(row) {
        sourceLocation.text = row.decl_file + ":" + row.decl_line
        sourceText.text = recording.sourcePreview(row.decl_file, row.decl_line)
        sourceText.cursorPosition = 0
        sourceDialog.open()
    }
    Dialog {
        id: sourceDialog
        title: "声明位置 · 本地源码"
        anchors.centerIn: parent
        width: Math.min(root.width - 24, 920)
        height: Math.min(root.height - 24, 620)
        modal: true
        standardButtons: Dialog.Close
        contentItem: ColumnLayout {
            Label {
                id: sourceLocation
                Layout.fillWidth: true
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                TextArea {
                    id: sourceText
                    readOnly: true
                    selectByMouse: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.NoWrap
                    font.family: "monospace"
                }
            }
            Button {
                text: "复制文件路径和行号"
                onClicked: root.recording.copyTable(sourceLocation.text)
            }
        }
    }
    function exerciseSource() {
        const row = root.data.symbols.find(s => s.decl_file && s.decl_line)
        if (!row) return ""
        showSource(row)
        return sourceText.text
    }
    function exercise() {
        if (root.live && (root.failure || (!root.replay && !root.tick) || !isFinite(recording.at(0,1)))) return ""
        if (replay) {
            previousTime = 0
            advance(recording.duration()*500)
            if (Math.abs(fraction-0.5) > 0.00001) return ""
            fraction = 0
        }
        if (valueText({dtype:"i16",fmt:"hex"},[-1],true)!=="0xFFFF" ||
            valueText({dtype:"f32",fmt:"hex"},[1],true)!=="0x3F800000" ||
            valueText({dtype:"u32",fmt:"ascii"},[16961],true)!=='"AB"' ||
            valueText({dtype:"i16",fmt:"q15"},[-16384],true)!=="-0.5" ||
            valueText({dtype:"f32"},[1,2,3,4],true)!=="[1, 2, 3, …]" ||
            valueText({dtype:"i32",bit_size:4,fmt:"hex"},[-1],true)!=="0x0F" ||
            valueText({dtype:"i32",bit_size:4,fmt:"bin"},[-1],true)!=="0b1111" ||
            valueText({dtype:"u32",bit_size:3,enum_map:{"2":"RUN"},fmt:"auto"},[2],true)!=="RUN (2)" ||
            typeLabel({dtype:"i32",bit_size:4})!=="i32:4" ||
            typeLabel({dtype:"u32",bit_size:3,enum_map:{"2":"RUN"}})!=="enum:3" ||
            typeLabel({dtype:"u8",enum_map:{"0":"IDLE"}})!=="enum") return ""
        tabs.currentIndex = 0
        outer.ensurePolished()
        list.ensurePolished()
        list.forceLayout()
        if (live && watches.length && channelIds(watches[0])[0]>=0) {
            const row = list.itemAtIndex(0)
            if (!row || !row.displayValue || (!replay && row.displayValue==="—")) return ""
            console.info("Watch preview",row.displayValue)
            const old = watches
            row.formatBox.currentIndex = formats.indexOf("hex")
            row.formatBox.activated(row.formatBox.currentIndex)
            if (watches[0].editedDisplayFormat !== "hex") return ""
            watches = old
        }
        tabs.currentIndex = 1
        members.checked = true
        if (data.symbols.length) {
            search.text = data.symbols[0].name
            if (!filtered.length) return ""
            search.clear()
        }
        if (filtered.length !== data.symbols.length) return ""
        localOnly.checked=true
        if (filtered.length!==data.symbols.filter(r=>r.binding==="STB_LOCAL").length) return ""
        localOnly.checked=false
        const pair=data.symbols.filter(r=>r.watch_name && !r.ambiguous && !r.member && r.size>0 && r.size<=65536)
        if (pair.length) {
            const before=watches
            addWatch(pair[0],pair[0].dtype || "u8")
            if (watches[watches.length-1].name!==pair[0].watch_name) return ""
            watches=before
        }
        const candidate = data.symbols.find(r => !r.ambiguous && r.size > 0 && r.size <= 65536 &&
                                      !watches.some(w => w.name === r.name))
        if (candidate) {
            const before = watches
            addWatch(candidate, "u8")
            if (watches.length !== before.length + 1 || watches[watches.length-1].ref[0] < 0) return ""
            watches = before
        }
        if (panels.count) {
            tabs.currentIndex = 2
            outer.ensurePolished()
            workspace.ensurePolished()
            const oldFraction = root.fraction
            for (let i=0;i<panels.count;++i) if (!panels.itemAt(i).checkWave()) return ""
            root.fraction = oldFraction
            stage.activate(0)
            const panel = panels.itemAt(0)
            panel.zone = "br"
            if (live) {
                const size=panels.count
                stage.addSpectrum()
                if (panels.count!==size+1 || !stage.snapshot()[size].newFft || panel!==panels.itemAt(0)) return ""
            }
            if (stage.snapshot()[0].snap_zone !== "br") return ""
            for (const z of stage.zones) {
                panel.zone = z
                if (panel.box.width <= 0 || panel.box.height <= 0 || panel.box.x < 0 || panel.box.y < 0) return ""
            }
            panel.hidden = true
            if (!stage.snapshot()[0].minimized) return ""
            stage.activate(0)
            if (panel.hidden) return ""
            stage.restore()
            if (stage.snapshot() !== null) return ""
        }
        return groups.map(g => g.length).join("/")
    }
    ColumnLayout {
        id: outer
        anchors.fill: parent
        anchors.margins: 0
        spacing: 0

        // Hidden TabBar preserved for smoke-test compatibility; users navigate cleanly via Top Bar / Ctrl+K
        TabBar {
            id: tabs
            visible: false
            Layout.preferredHeight: 0
            currentIndex: 2
            TabButton { text: "监视" }
            TabButton { text: "ELF" }
            TabButton { text: "工作台" }
        }

        // 1. Single-row 54px Material Design 3 Top App Bar (matches Python LiveDebugMainWindow)
        Rectangle {
            id: topbar
            Layout.fillWidth: true
            implicitHeight: 54
            color: Theme.glassTopBar
            Behavior on color { ColorAnimation { duration: Theme.animMs } }
            Rectangle {
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                height: 1
                color: Theme.withAlpha(Theme.border, 0.55)
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 16
                anchors.rightMargin: 12
                spacing: 8
                property bool hardwarePaused: false

                // Brand wordmark
                Label {
                    text: "LIVE DEBUG"
                    color: Theme.fg
                    font.pixelSize: 13
                    font.bold: true
                    font.letterSpacing: 1.4
                }

                // Target / ELF / Project selector pill (matches Python _refresh_target_pill)
                PillButton {
                    id: targetPill
                    compact: true
                    implicitHeight: 32
                    Layout.maximumWidth: Math.max(200, root.width * 0.28)
                    text: {
                        const hz = 1000.0 / Math.max(0.1, root.targetPollMs)
                        const hzStr = hz >= 10 ? Math.round(hz) + "Hz" : hz.toFixed(1) + "Hz"
                        if (root.targetProbe === "mock") {
                            return "Mock · " + root.targetPollMs.toFixed(1).replace(/\.0$/, "") + "ms (" + hzStr + ") ▾"
                        }
                        const elfName = root.targetElf ? root.targetElf.split(/[\\/]/).pop() : "未选 ELF"
                        const shortElf = elfName.length > 20 ? (elfName.slice(0, 17) + "…") : elfName
                        const core = shortElf + " · " + root.targetDevice + " · " + hzStr + " ▾"
                        const pn = root.profile.name
                        return (pn && pn !== "LiveDebug" && pn !== elfName.replace(/\.[^.]+$/, ""))
                            ? ("[" + pn.slice(0, 12) + "] " + core) : core
                    }
                    onClicked: targetPopover.visible ? targetPopover.close() : targetPopover.open()
                }

                // Segmented Window Taskbar Pill Container (matches Python segWrap)
                Rectangle {
                    id: segWrap
                    visible: panels.count > stage.closed.length
                    implicitHeight: 34
                    implicitWidth: Math.min(Math.max(54, chipRow.implicitWidth + 8), Math.max(120, root.width * 0.25))
                    radius: 17
                    color: Theme.withAlpha(Theme.entryBg, 0.85)
                    border.color: Theme.glassBorder
                    Flickable {
                        anchors.fill: parent
                        anchors.margins: 3
                        contentWidth: chipRow.implicitWidth
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        Row {
                            id: chipRow
                            spacing: 3
                            Repeater {
                                id: chips
                                model: panels.count
                                PillButton {
                                    id: chip
                                    required property int index
                                    readonly property var panel: panels.itemAt(index)
                                    compact: true
                                    implicitHeight: 28
                                    variant: highlighted ? "tonal" : "ghost"
                                    text: (panel?.hidden ? "▁ " : highlighted ? "● " : "") + (root.allWindows[index]?.short_tag || String(index+1))
                                    visible: !stage.closed.includes(index)
                                    highlighted: stage.focused === index && !panel?.hidden
                                    ToolTip.visible: hovered
                                    ToolTip.text: (root.allWindows[index]?.title || "")+"（左键置顶/最小化，右键分屏/关闭）"
                                    onClicked: { tabs.currentIndex = 2; stage.toggle(index) }
                                    function testSnap() {
                                        chipMenu.popup()
                                        snapMenu.itemAt(8).triggered()
                                        chipMenu.close()
                                    }
                                    TapHandler { acceptedButtons: Qt.RightButton; onTapped: chipMenu.popup() }
                                    Menu {
                                        id: chipMenu
                                        MenuItem { text: "置于顶层"; onTriggered: stage.activate(chip.index) }
                                        MenuItem {
                                            text: chip.panel?.zone==="full" ? "还原窗口" : "最大化"
                                            onTriggered: stage.snap(chip.index,chip.panel.zone==="full" ? "" : "full")
                                        }
                                        MenuItem { text: "最小化"; onTriggered: stage.minimize(chip.index) }
                                        Menu {
                                            id: snapMenu
                                            title: "贴靠分屏"
                                            Instantiator {
                                                model: stage.zoneLabels
                                                delegate: MenuItem {
                                                    required property int index
                                                    required property string modelData
                                                    text: modelData
                                                    checkable: true
                                                    checked: chip.panel?.zone===stage.zones[index]
                                                    onTriggered: stage.snap(chip.index,stage.zones[index])
                                                }
                                                onObjectAdded: (i,item)=>snapMenu.insertItem(i,item)
                                                onObjectRemoved: (i,item)=>snapMenu.removeItem(item)
                                            }
                                        }
                                        MenuSeparator {}
                                        MenuItem { text: "关闭窗口"; onTriggered: stage.closeWindow(chip.index) }
                                    }
                                }
                            }
                        }
                    }
                }

                // Circular "+" FAB button (new component window & layout arrange)
                PillButton {
                    id: arrangeButton
                    compact: true
                    implicitWidth: 30
                    implicitHeight: 30
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 15
                    text: "+"
                    ToolTip.visible: hovered
                    ToolTip.text: "新建组件窗口 / 整理分屏布局"
                    onClicked: newWinMenu.popup()
                    Menu {
                        id: newWinMenu
                        MenuItem { text: "波形图 (Wave)"; enabled: root.waveChoices.length > 0; onTriggered: { tabs.currentIndex = 2; waveDialog.begin() } }
                        MenuItem { text: "3D 姿态 (Pose)"; onTriggered: { tabs.currentIndex = 2; poseDialog.begin(null) } }
                        MenuItem { text: "XY 相图 (XY)"; visible: root.live; onTriggered: { tabs.currentIndex = 2; stage.addXY() } }
                        MenuItem { text: "FFT 频谱 (FFT)"; visible: root.live; onTriggered: { tabs.currentIndex = 2; stage.addSpectrum() } }
                        MenuSeparator {}
                        MenuItem { text: "外设寄存器 (SVD)"; onTriggered: { tabs.currentIndex = 2; stage.addSvd() } }
                        MenuItem { text: "内存监视 (Hex Dump)"; onTriggered: { tabs.currentIndex = 2; stage.addMem() } }
                        MenuItem { text: "SEGGER RTT 终端"; onTriggered: { tabs.currentIndex = 2; stage.addRtt() } }
                        MenuSeparator {}
                        Menu {
                            id: arrangeMenu
                            title: "分屏整理"
                            enabled: panels.count > stage.closed.length
                            MenuItem { text: "左右并排"; onTriggered: stage.arrange("h") }
                            MenuItem { text: "四分网格"; onTriggered: stage.arrange("grid") }
                            MenuItem { text: "层叠浮动"; onTriggered: stage.arrange("cascade") }
                            MenuSeparator {}
                            MenuItem { text: "还原工程布局"; onTriggered: stage.restore() }
                        }
                    }
                }

                Item { Layout.fillWidth: true }

                // Right-side primary debug controls (1:1 Python single-window Connect/Disconnect/Run/Pause/Stop/Reset)
                PillButton {
                    compact: true
                    implicitHeight: 32
                    variant: root.live ? "danger" : "primary"
                    text: root.live ? "断开" : "连接 ▾"
                    ToolTip.visible: hovered
                    ToolTip.text: root.live ? "断开当前探针连接（保留已采样历史）" : "在当前窗口直接连接 J-Link 或模拟后端"
                    onClicked: {
                        if (root.inPlaceConnected) {
                            root.disconnectInPlaceNow()
                        } else if (root.live) {
                            root.collecting = false
                            root.recording.run(false)
                            root.notice = "已停止当前会话"
                        } else {
                            connMenu.popup()
                        }
                    }
                    Menu {
                        id: connMenu
                        MenuItem {
                            text: "Attach（连接并开始采集）"
                            onTriggered: root.connectInPlaceNow(true)
                        }
                        MenuItem {
                            text: "Attach（仅连接，等待点击运行）"
                            onTriggered: root.connectInPlaceNow(false)
                        }
                        MenuItem {
                            text: "模拟模式连接 (Mock)"
                            onTriggered: {
                                root.targetProbe = "mock"
                                root.connectInPlaceNow(true)
                            }
                        }
                        MenuSeparator {}
                        MenuItem {
                            text: "目标与探针配置…"
                            onTriggered: targetPopover.open()
                        }
                    }
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    variant: root.live && !root.collecting ? "primary" : "tonal"
                    enabled: root.live && !root.replay && !root.failure && !root.collecting
                    text: "▶ 运行"
                    onClicked: {
                        root.collecting = true
                        parent.hardwarePaused = false
                        root.followLatest()
                        root.recording.run(true)
                        ++root.tick
                    }
                }
                PillButton {
                    id: topbarPauseBtn
                    compact: true
                    implicitHeight: 32
                    enabled: root.live && !root.replay && !root.failure && root.collecting
                    text: parent.hardwarePaused ? "▶ 继续" : "‖ 暂停"
                    ToolTip.visible: hovered
                    ToolTip.text: root.recording.isHardware() ? "暂停/恢复 MCU 内核与采集（无缝补偿时间轴）" : "暂停/恢复采集"
                    onClicked: {
                        const next = !parent.hardwarePaused
                        const err = root.recording.setPaused(next)
                        if (err) root.notice = "暂停切换失败 · " + err
                        else {
                            parent.hardwarePaused = next
                            root.notice = next ? "已暂停采集" : "已恢复采集"
                        }
                    }
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    variant: root.live && root.collecting ? "danger" : "tonal"
                    enabled: root.live && !root.replay && !root.failure && root.collecting
                    text: "■ 停止"
                    onClicked: {
                        root.collecting = false
                        parent.hardwarePaused = false
                        root.recording.run(false)
                        ++root.tick
                    }
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    enabled: root.live && !root.replay && !root.failure && root.recording.isHardware()
                    text: "复位 ▾"
                    onClicked: resetMenu.popup()
                    Menu {
                        id: resetMenu
                        MenuItem {
                            text: "Reset & Run（复位并运行）"
                            onTriggered: {
                                const err = root.recording.resetTarget(false)
                                root.notice = err ? ("复位失败 · " + err) : "已执行目标板运行复位"
                            }
                        }
                        MenuItem {
                            text: "Reset & Halt（复位并暂停）"
                            onTriggered: {
                                const err = root.recording.resetTarget(true)
                                root.notice = err ? ("复位失败 · " + err) : "已执行目标板复位并暂停"
                            }
                        }
                    }
                }
                RecordButton {
                    id: recordBtn
                    objectName: "recordButton"
                    backend: root.recording
                    collecting: root.collecting
                    visible: root.live && root.recording.isLive()
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    text: "故障诊断"
                    ToolTip.visible: hovered
                    ToolTip.text: "Cortex-M HardFault / BusFault / MemManage / UsageFault 诊断"
                    onClicked: faultDialog.open()
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    text: "AI 接口"
                    ToolTip.visible: hovered
                    ToolTip.text: "AI 调试接口与本地 MCP / HTTP 桥接"
                    onClicked: aiBridgeDialog.open()
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitWidth: 32
                    implicitHeight: 32
                    leftPadding: 0; rightPadding: 0
                    text: "⚙"
                    ToolTip.visible: hovered
                    ToolTip.text: "界面主题、壁纸与系统设置 (Ctrl+,)"
                    onClicked: settingsDialog.open()
                }
            }
        }

        // Contextual table toolbar (ONLY visible when user explicitly switches to Watch or ELF list view)
        Rectangle {
            visible: tabs.currentIndex !== 2
            Layout.fillWidth: true
            implicitHeight: 42
            color: Theme.withAlpha(Theme.statusBg, 0.88)
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                spacing: 8
                PillButton {
                    compact: true
                    variant: "primary"
                    text: "← 返回工作台"
                    onClicked: tabs.currentIndex = 2
                }
                PillButton {
                    compact: true
                    highlighted: tabs.currentIndex === 0
                    text: "监视列表 (" + root.watches.length + ")"
                    onClicked: tabs.currentIndex = 0
                }
                PillButton {
                    compact: true
                    highlighted: tabs.currentIndex === 1
                    text: "ELF 符号 (" + root.groups[1].length + ")"
                    onClicked: tabs.currentIndex = 1
                }
                Item { Layout.fillWidth: true }
                ThemedCheckBox {
                    id: writeUnlockBox
                    visible: tabs.currentIndex === 0 && root.recording.isHardware()
                    checked: root.writeUnlocked
                    text: "允许写入"
                    onToggled: root.writeUnlocked = checked
                }
                PillButton {
                    visible: tabs.currentIndex === 0
                    compact: true
                    text: "＋ 手动地址"
                    onClicked: manualWatchDialog.open()
                }
                ThemedCheckBox {
                    id: localOnly
                    visible: tabs.currentIndex === 1
                    text: "仅静态"
                }
                ThemedCheckBox {
                    id: members
                    visible: tabs.currentIndex === 1
                    text: "成员"
                }
                ThemedTextField {
                    id: search
                    placeholderText: "搜索名称、类型、地址或源文件"
                    Layout.preferredWidth: 250
                    Keys.onEscapePressed: clear()
                }
            }
        }

        // 2. Full-bleed desktop workspace stage
        ColumnLayout {
            id: workspace
            visible: tabs.currentIndex === 2
            Layout.fillHeight: true
            Layout.fillWidth: true
            spacing: 0
            Rectangle {
                id: stage
                Layout.fillHeight: true
                Layout.fillWidth: true
                color: Theme.bgImage.length > 0 ? "transparent" : Theme.plotBg
                clip: true
                // Subtle M3 background coordinate grid matching Python workspace plot backdrop
                Canvas {
                    anchors.fill: parent
                    visible: panels.count === stage.closed.length
                    onVisibleChanged: if (visible) requestPaint()
                    onWidthChanged: if (visible) requestPaint()
                    onHeightChanged: if (visible) requestPaint()
                    onPaint: {
                        const c = getContext("2d")
                        c.clearRect(0, 0, width, height)
                        c.strokeStyle = Theme.withAlpha(Theme.grid, 0.85)
                        c.lineWidth = 1
                        const cols = 6, rows = 6
                        for (let i = 1; i < cols; ++i) {
                            const x = Math.floor(width * i / cols) + 0.5
                            c.beginPath(); c.moveTo(x, 0); c.lineTo(x, height); c.stroke()
                        }
                        for (let j = 1; j < rows; ++j) {
                            const y = Math.floor(height * j / rows) + 0.5
                            c.beginPath(); c.moveTo(0, y); c.lineTo(width, y); c.stroke()
                        }
                    }
                }
                property int focused: root.profile.windows.findIndex(w => w.active && !w.minimized)
                property string preview: ""
                property bool dirty: false
                readonly property var zones: ["full","left","right","top","bottom","tl","tr","bl","br"]
                function rect(zone, saved) {
                    const x = Math.floor(width/2), y = Math.floor(height/2)
                    const l = ["left","tl","bl"].includes(zone), r = ["right","tr","br"].includes(zone)
                    const t = ["top","tl","tr"].includes(zone), b = ["bottom","bl","br"].includes(zone)
                    if (zones.includes(zone))
                        return Qt.rect(r ? x+2 : 0, b ? y+2 : 0,
                                       l ? x-2 : r ? width-x-2 : width,
                                       t ? y-2 : b ? height-y-2 : height)
                    const w = Math.min(width, Math.max(240,saved[2]))
                    const h = Math.min(height, Math.max(220,saved[3]))
                    return Qt.rect(Math.max(0,Math.min(saved[0],width-w)),
                                   Math.max(0,Math.min(saved[1],height-h)),w,h)
                }
                function edge(p) {
                    const v = p.y < 28 ? "t" : p.y > height-28 ? "b" : ""
                    const h = p.x < 28 ? "l" : p.x > width-28 ? "r" : ""
                    if (v && h) return v+h
                    return ({t:"top",b:"bottom",l:"left",r:"right"})[v+h] || ""
                }
                readonly property var zoneLabels: ["全屏","左半屏","右半屏","上半屏","下半屏","左上 1/4","右上 1/4","左下 1/4","右下 1/4"]
                function snap(i,zone) {
                    activate(i)
                    panels.itemAt(i).zone=zone
                }
                function minimize(i) {
                    panels.itemAt(i).hidden=true
                    dirty=true
                    if (focused===i) selectNext()
                }
                function toggle(i) {
                    if (focused===i && root.allWindows.some((_,j)=>j!==i && !closed.includes(j) && !panels.itemAt(j).hidden))
                        minimize(i)
                    else activate(i)
                }
                function arrange(mode) {
                    const slots=[]
                    for (let i=0;i<panels.count;i++) if (!closed.includes(i)) slots.push(i)
                    const n=slots.length
                    if (!n) return
                    const grid=n===1 ? ["full"] : n===2 ? ["left","right"] :
                        n===3 ? ["tl","bl","right"] : ["tl","tr","bl","br"]
                    slots.forEach((slot,i)=>{
                        const p=panels.itemAt(slot)
                        p.hidden=false
                        if (mode==="cascade") {
                            const off=(i%6)*28
                            p.zone=""
                            p.saved=[36+off,32+off,Math.max(460,Math.floor(width*0.64)),Math.max(340,Math.floor(height*0.68))]
                        } else if (mode==="h" && n>2) {
                            const x=Math.floor(i*width/n)
                            p.zone=""
                            p.saved=[x,0,Math.max(1,Math.floor((i+1)*width/n)-x),Math.max(1,Math.floor(height))]
                        } else p.zone=grid[i%grid.length]
                    })
                    activate(slots[n-1])
                }
                function activate(i) {
                    focused = i
                    panels.itemAt(i).hidden = false
                    dirty = true
                }
                // Keep slot indices stable for pose meshes and unsaved panel edits.
                property var closed: []
                function closeWindow(i) {
                    if (closed.includes(i)) return
                    closed = closed.concat([i])
                    dirty = true
                    if (focused === i) selectNext()
                }
                function selectNext() {
                    focused = -1
                    for (let j=panels.count-1;j>=0;j--) {
                        if (!closed.includes(j) && !panels.itemAt(j).hidden) {
                            focused = j
                            break
                        }
                    }
                }
                function reloadMeshes() {
                    const windows=root.allWindows.map((w,i)=>{
                        if (w.kind!=="pose" || closed.includes(i)) return null
                        const objects=panels.itemAt(i).poseEdits ?? w.state?.pose_objects ?? []
                        return {kind:"pose",state:{pose_objects:objects}}
                    })
                    ++root.meshRevision
                    root.currentMeshes=({})
                    if (windows.some(w=>w?.state.pose_objects.some(o=>o.model==="文件")))
                        root.recording.reloadMeshes(root.meshRevision,root.projectSource,JSON.stringify(windows))
                }
                function revealCursor() {
                    for (let i=0;i<panels.count;i++) panels.itemAt(i).revealTime()
                }
                function addPose(objects) {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="pose-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"pose",win_id:"pose-"+n,short_tag:"3D"+n,
                        title:"3D 姿态 "+n,state:{pose_objects:objects},float_rect:[48,32,680,480]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addWave(vars,count) {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="wave-"+n)) ++n
                    const mapping=Object.create(null)
                    vars.forEach((name,j)=>mapping[name]=j%count)
                    const state={vars:vars.slice(),subplot_count:count,channel_subplot:mapping}
                    root.extraWindows=root.extraWindows.concat([{kind:"wave",win_id:"wave-"+n,short_tag:"波"+n,
                        title:"波形 "+n,state:state,float_rect:[30+(n%6)*16,24+(n%6)*12,680,420]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addXY() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="xy-"+n)) ++n
                    const vars=root.profile.watch.filter(w=>!w.is_struct)
                    root.extraWindows=root.extraWindows.concat([{kind:"xy",win_id:"xy-"+n,short_tag:"XY"+n,
                        title:"XY 相图 "+n,state:{x_var:vars[0]?.name || "",y_var:vars[1]?.name || ""},float_rect:[42,30,620,420]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addSpectrum() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="fft-"+n)) ++n
                    const first=root.profile.watch.find(w=>!w.is_struct && w.visible!==false)
                    root.extraWindows=root.extraWindows.concat([{kind:"fft",win_id:"fft-"+n,short_tag:"频"+n,
                        title:"FFT 频谱 "+n,state:{vars:first?[first.name]:[]},float_rect:[34,24,660,410]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addSvd() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="svd-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"svd",win_id:"svd-"+n,short_tag:"SVD"+n,
                        title:"外设寄存器 "+n,state:{svd_path:"",use_mock_svd:true,periph_name:"",search:"",auto:false,include_side_effects:false},
                        float_rect:[38,28,740,460]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addMem(initialAddr) {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="mem-"+n)) ++n
                    const addr=isFinite(initialAddr) ? (initialAddr >>> 0) : 0x20000000
                    root.extraWindows=root.extraWindows.concat([{kind:"mem",win_id:"mem-"+n,short_tag:"内存"+n,
                        title:"内存监视 "+n,state:{base_addr:addr,page_size:256,unit_bytes:1,auto:false},
                        float_rect:[44,32,760,440]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addRtt() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="rtt-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"rtt",win_id:"rtt-"+n,short_tag:"RTT"+n,
                        title:"RTT 终端 "+n,state:{cb_addr:"",ts:false,autoscroll:true,stream_enabled:false,stream_proto:"justfloat",stream_dtype:"f32",stream_channels:3,stream_hdr:"",hex_send:false,eol:"\r\n"},
                        float_rect:[50,36,740,440]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function restore() {
                    if (root.extraWindows.length) panelRows.remove(root.profile.windows.length,root.extraWindows.length)
                    root.extraWindows=[]
                    closed=[]
                    ++root.meshRevision
                    root.currentMeshes=root.data.meshes || ({})
                    for (let i=0;i<panels.count;i++) panels.itemAt(i).restore()
                    focused = root.profile.windows.findIndex(w => w.active && !w.minimized)
                    dirty = false
                }
                function snapshot() {
                    if (!dirty) return null
                    return root.allWindows.map((w,i) => {
                        const p = panels.itemAt(i)
                        return {closed:closed.includes(i), snap_zone:p.zone || null, float_rect:p.saved.map(Math.round),
                                newPose:i>=root.profile.windows.length && w.kind==="pose" ? w.win_id : null,
                                poseObjects:p.poseEdits ?? (i>=root.profile.windows.length && w.kind==="pose" ? w.state.pose_objects : null),
                                newWave:i>=root.profile.windows.length && w.kind==="wave" ? w.win_id : null,
                                newXY:i>=root.profile.windows.length && w.kind==="xy" ? w.win_id : null,
                                xy:i>=root.profile.windows.length && w.kind==="xy" ? Object.assign({},w.state,p.xyEdits || {}) : p.xyEdits,
                                newSvd:i>=root.profile.windows.length && w.kind==="svd" ? w.win_id : null,
                                svd:i>=root.profile.windows.length && w.kind==="svd" ? Object.assign({},w.state,p.svdEdits || {}) : p.svdEdits,
                                newMem:i>=root.profile.windows.length && w.kind==="mem" ? w.win_id : null,
                                mem:i>=root.profile.windows.length && w.kind==="mem" ? Object.assign({},w.state,p.memEdits || {}) : p.memEdits,
                                newRtt:i>=root.profile.windows.length && w.kind==="rtt" ? w.win_id : null,
                                rtt:i>=root.profile.windows.length && w.kind==="rtt" ? Object.assign({},w.state,p.rttEdits || {}) : p.rttEdits,
                                newFft:i>=root.profile.windows.length && w.kind==="fft" ? w.win_id : null,
                                fft:i>=root.profile.windows.length && w.kind==="fft" ? Object.assign({},w.state,p.fftEdits || {}) : p.fftEdits, axis:p.axis, renderStyle:p.renderStyle, plots:p.plots ?? (i>=root.profile.windows.length && w.kind==="wave" ? w.state : null), waveSeconds:p.waveSeconds, camera:p.camera, minimized:p.hidden, active:focused===i && !p.hidden}
                    })
                }
                Column {
                    anchors.centerIn: parent
                    visible: panels.count === stage.closed.length
                    spacing: 10
                    Label {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: root.watches.length === 0
                            ? "按 Ctrl+K 添加监视变量，或点击顶栏 + 新建组件窗口"
                            : "点击顶栏 + 新建波形 / 3D / SVD / 内存 / RTT 窗口，或点击 连接 ▾ 启动采集"
                        color: Theme.muted
                        font.pixelSize: 13
                    }
                    Row {
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: 8
                        PillButton {
                            compact: true
                            variant: "primary"
                            text: "+ 添加变量 (Ctrl+K)"
                            onClicked: symbolPalette.open()
                        }
                        PillButton {
                            compact: true
                            text: "+ 波形窗口"
                            enabled: root.waveChoices.length > 0
                            onClicked: waveDialog.begin()
                        }
                        PillButton {
                            compact: true
                            text: "+ SVD 外设"
                            onClicked: stage.addSvd()
                        }
                    }
                }
                ListModel { id: panelRows }
                Component.onCompleted: {
                    for (let i=0;i<root.profile.windows.length;++i) panelRows.append({slot:i})
                }
                Repeater {
                    id: panels
                    model: panelRows
                    Rectangle {
                        id: panel
                        readonly property var modelData: root.allWindows[index] || ({})
                        required property int index
                        property var xyEdits: null
                        property var svdEdits: null
                        readonly property var svdViewItem: svdLoader.item
                        property var memEdits: null
                        readonly property var memViewItem: memLoader.item
                        property var rttEdits: null
                        readonly property var rttViewItem: rttLoader.item
                        function showXY() {
                            if (!body.xy) return false
                            stage.activate(index)
                            xySettings.open()
                            xySettings.close()
                            trajectory.requestPaint()
                            return true
                        }
                        property var fftEdits: null
                        property var axis: null
                        property var renderStyle: null
                        property var plots: null
                        property var waveSeconds: null
                        function storeWave() {
                            waveSeconds = timeline.seconds===0 ? 0 : Math.max(0.2,Math.min(600,timeline.seconds))
                            stage.dirty = true
                        }
                        function showSpectrum() {
                            if (body.spectrum) {
                                stage.activate(index)
                                root.fraction=1
                                spectrumPane.refresh()
                                liveChart.requestPaint()
                                return true
                            }
                            if (!body.wave || !body.bound.length) return false
                            stage.activate(index)
                            timeline.marks=[timeline.timeAt(0.05),timeline.timeAt(0.95)]
                            fft.open()
                            return true
                        }
                        function showFit() {
                            if (!body.wave || !body.bound.length) return false
                            stage.activate(index)
                            timeline.marks=[timeline.timeAt(0.05),timeline.timeAt(0.95)]
                            const r=fitDialog.runFit()
                            if (!r || !r.ok || !isFinite(r.r2)) return false
                            body.fitOverlayChannel=body.bound[0]
                            body.fitOverlayData=r
                            fitOverlay.requestPaint()
                            return true
                        }
                        function checkWave() { return !body.wave || (timeline.testView() && body.checkPanes()) }
                        property var poseEdits: null
                        function reviewPoint() {
                            const p=scene.points.find(v=>v.f>0.05 && v.f<0.8 &&
                                v.x>10 && v.x<scene.width-10 && v.y>10 && v.y<scene.height-60)
                            if (!p) return []
                            const q=scene.mapToItem(null,p.x,p.y)
                            return [q.x,q.y]
                        }
                        function testPoints() {
                            return scene.points.map(p=>{
                                const q=scene.mapToItem(null,p.x,p.y)
                                return [q.x,q.y,p.f]
                            })
                        }
                        function cursorVisible() {
                            return !body.wave || (timeline.pointer>=0 && timeline.pointer<=1)
                        }
                        function revealTime() {
                            if (body.wave && (timeline.pointer<0 || timeline.pointer>1) && timeline.duration>timeline.span)
                                timeline.pan=timeline.clamp((root.fraction*timeline.duration-timeline.span/2)/(timeline.duration-timeline.span))
                        }
                        readonly property int renderedObjects: scene.drawn
                        function updatePose(objects) {
                            poseEdits=objects
                            if (scene.follow>=objects.length) {
                                scene.follow=-1
                                scene.rotateWith=false
                                storeCamera()
                            }
                            stage.activate(index)
                        }
                        property var camera: null
                        function storeCamera() {
                            camera = {az:scene.az, el:scene.el, follow_idx:scene.follow, follow_rot:scene.rotateWith}
                            stage.dirty = true
                        }
                        property bool hidden: !!modelData.minimized
                        property string zone: modelData.snap_zone || ""
                        property var saved: modelData.float_rect || [40,30,760,500]
                        readonly property rect box: stage.rect(zone,saved)
                        function restore() {
                            xyEdits = null
                            svdEdits = null
                            if (svdLoader.item) svdLoader.item.restore()
                            memEdits = null
                            if (memLoader.item) memLoader.item.restore()
                            rttEdits = null
                            if (rttLoader.item) rttLoader.item.restore()
                            fftEdits = null
                            axis = null
                            renderStyle = null
                            plots = null
                            waveSeconds = null
                            timeline.seconds = timeline.initialSeconds
                            timeline.pan = 1
                            poseEdits = null
                            camera = null
                            scene.follow = body.stateData.follow_idx ?? -1
                            scene.rotateWith = !!body.stateData.follow_rot
                            scene.az = body.stateData.az ?? 0
                            scene.el = body.stateData.el ?? 0
                            scene.zoom = 1
                            scene.panX=0
                            scene.panY=0
                            scene.releasePick()
                            hidden = !!modelData.minimized
                            zone = modelData.snap_zone || ""
                            saved = modelData.float_rect || [40,30,760,500]
                        }
                        visible: !hidden && !stage.closed.includes(index)
                        x: box.x; y: box.y; width: box.width; height: box.height
                        z: stage.focused === index ? 2 : 1
                        radius: zone === "full" ? 0 : Theme.radiusMd
                        color: Theme.glassSurface
                        border.width: zone === "full" ? 0 : (z === 2 ? 1.5 : 1)
                        border.color: z === 2 ? Theme.primary : Theme.glassBorder
                        Behavior on border.color { ColorAnimation { duration: Theme.animMs } }
                        Behavior on color { ColorAnimation { duration: Theme.animMs } }
                        clip: true
                        TapHandler { onPressedChanged: if (pressed) stage.activate(panel.index) }
                        Rectangle {
                            anchors { left: parent.left; right: parent.right; top: parent.top }
                            height: 30
                            color: z === 2 ? Theme.withAlpha(Theme.statusBg, 0.85) : Theme.withAlpha(Theme.statusBg, 0.62)
                        }
                        RowLayout {
                            id: bar
                            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 10; rightMargin: 6 }
                            height: 30
                            spacing: 6
                            Rectangle {
                                visible: panel.zone !== "full"
                                implicitWidth: badgeLbl.implicitWidth + 10
                                implicitHeight: 18
                                radius: 6
                                color: Theme.subtleTint
                                Label {
                                    id: badgeLbl
                                    anchors.centerIn: parent
                                    text: panel.modelData.short_tag || panel.modelData.kind || ""
                                    color: Theme.primary
                                    font.pixelSize: 10
                                    font.bold: true
                                }
                            }
                            Label {
                                text: panel.zone === "full" ? "" : (panel.modelData.title || panel.modelData.kind || "")
                                textFormat: Text.PlainText
                                color: Theme.fg
                                font.bold: true
                                font.pixelSize: 12
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                                Layout.preferredHeight: 30
                                verticalAlignment: Text.AlignVCenter
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.OpenHandCursor
                                    property point origin
                                    onPressed: event => {
                                        cursorShape = Qt.ClosedHandCursor
                                        stage.activate(panel.index)
                                        origin = Qt.point(event.x,event.y)
                                    }
                                    onPositionChanged: event => {
                                        if (!pressed) return
                                        const p = mapToItem(stage,event.x,event.y)
                                        panel.zone = ""
                                        panel.saved = [p.x-Math.min(origin.x+10,panel.saved[2]-80),p.y-origin.y,panel.saved[2],panel.saved[3]]
                                        topSnapBar.shown = p.y < 86
                                        const barZone = topSnapBar.zoneAt(p)
                                        topSnapBar.hoverZone = barZone
                                        stage.preview = barZone || stage.edge(p)
                                    }
                                    onReleased: {
                                        cursorShape = Qt.OpenHandCursor
                                        if (stage.preview) panel.zone = stage.preview
                                        stage.preview = ""
                                        topSnapBar.shown = false
                                        topSnapBar.hoverZone = ""
                                    }
                                    onCanceled: {
                                        cursorShape = Qt.OpenHandCursor
                                        stage.preview = ""
                                        topSnapBar.shown = false
                                        topSnapBar.hoverZone = ""
                                    }
                                    onDoubleClicked: panel.zone = panel.zone === "full" ? "" : "full"
                                }
                            }
                            PillButton { visible: panel.modelData.kind==="pose"; compact: true; implicitHeight: 22; variant: "ghost"; text: "⚙ 3D"; onClicked: poseDialog.begin(panel) }
                            PillButton { visible: body.xy; compact: true; implicitHeight: 22; variant: "ghost"; text: "⚙ XY"; onClicked: xySettings.visible ? xySettings.close() : xySettings.open() }
                            PillButton { visible: body.spectrum; compact: true; implicitHeight: 22; variant: "ghost"; text: "⚙ 频谱"; onClicked: fftSettings.open() }
                            PillButton {
                                text: "—"
                                compact: true; implicitHeight: 22
                                Layout.preferredWidth: 24
                                leftPadding: 0; rightPadding: 0
                                variant: "ghost"
                                onClicked: stage.minimize(panel.index)
                            }
                            PillButton {
                                text: panel.zone === "full" ? "❐" : "□"
                                compact: true; implicitHeight: 22
                                Layout.preferredWidth: 24
                                leftPadding: 0; rightPadding: 0
                                variant: "ghost"
                                onClicked: panel.zone = panel.zone === "full" ? "" : "full"
                            }
                            PillButton {
                                text: "✕"
                                compact: true; implicitHeight: 22
                                Layout.preferredWidth: 24
                                leftPadding: 0; rightPadding: 0
                                variant: "ghost"
                                Accessible.name: "关闭窗口"
                                ToolTip.visible: hovered
                                ToolTip.text: "关闭窗口，保存前可还原布局"
                                onClicked: stage.closeWindow(panel.index)
                            }
                        }
                        Dialog {
                            id: fft
                            parent: Overlay.overlay
                            anchors.centerIn: parent
                            width: Math.min(root.width-24,940)
                            height: Math.min(root.height-24,680)
                            title: "A/B 区间频谱分析 (FFT)"
                            modal: true
                            standardButtons: Dialog.Close
                            property var series: []
                            readonly property var paletteLines: ["#62dfce","#ffa761","#c5a5ff","#ff86ad","#82bcff"]
                            function analyze() {
                                if (timeline.marks.length<2) { series=[]; return }
                                const ids=signalBox.currentIndex>0 ? body.bound.slice(signalBox.currentIndex-1,signalBox.currentIndex) : body.bound
                                const request={channels:ids.map(i=>({id:i,scale:body.multiplier(i)})),
                                    window:windowBox.currentText,dc:removeDc.checked,db:useDb.checked}
                                series=JSON.parse(root.recording.spectra(timeline.marks[0],timeline.marks[1],JSON.stringify(request)))
                                chart.requestPaint()
                            }
                            onOpened: analyze()
                            onClosed: series=[]
                            contentItem: ColumnLayout {
                                RowLayout {
                                    ComboBox {
                                        id: signalBox
                                        Layout.fillWidth: true
                                        model: ["全部通道"].concat(body.bound.map(i=>root.waveNames[i]))
                                        onActivated: fft.analyze()
                                    }
                                    ComboBox { id: windowBox; model: ["Hann","Hamming","Blackman","矩形"]; onActivated: fft.analyze() }
                                    CheckBox { id: removeDc; text: "去直流"; checked: true; onToggled: fft.analyze() }
                                    CheckBox { id: useDb; text: "dB"; onToggled: fft.analyze() }
                                    CheckBox { id: annotate; text: "标峰"; checked: true; onToggled: chart.requestPaint() }
                                }
                                RowLayout {
                                    ComboBox { id: band; model: ["自动频段","完整频段","自定义 Hz"]; onActivated: chart.requestPaint() }
                                    TextField { id: minHz; visible: band.currentIndex===2; text:"0"; Layout.preferredWidth:85; onTextChanged: if (visible) chart.requestPaint() }
                                    TextField { id: maxHz; visible: band.currentIndex===2; text:"50"; Layout.preferredWidth:85; onTextChanged: if (visible) chart.requestPaint() }
                                    Label {
                                        Layout.fillWidth: true
                                        elide: Text.ElideRight
                                        text: fft.series.some(s=>s.archived) ? "含压缩归档，频谱为估算值" :
                                              timeline.marks.length>=2 ? "区间 "+timeline.marks.slice(0,2).map(t=>t.toFixed(4)).join(" → ")+" s" : ""
                                    }
                                }
                                SpectrumPlot {
                                    id: chart
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    series: fft.series
                                    mode: band.currentIndex
                                    minimum: Number(minHz.text)
                                    maximum: Number(maxHz.text)
                                    decibels: useDb.checked
                                    labelPeaks: annotate.checked
                                }
                                ListView {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: Math.min(100,fft.series.length*26)
                                    clip: true
                                    model: fft.series
                                    ScrollBar.vertical: ScrollBar {}
                                    delegate: Label {
                                        required property var modelData
                                        required property int index
                                        height:26
                                        textFormat: Text.PlainText
                                        text: root.waveNames[modelData.id]+"   "+modelData.count+" 点   主峰 "+
                                            modelData.dominant[0].toPrecision(6)+" Hz   "+modelData.dominant[1].toPrecision(6)+(useDb.checked?" dB":"")+
                                            "   峰值频率 (Hz)  "+modelData.peaks.map(p=>Number(p[0].toPrecision(5))).join(" · ")
                                        color: fft.paletteLines[index%5]
                                        background: Rectangle {color:"#172231"}
                                    }
                                }
                            }
                        }
                        Rectangle {
                            id: stats
                            anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 8 }
                            visible: body.wave && timeline.marks.length>=2
                            height: visible ? Math.min(panel.height*0.36,54+22*Math.max(1,body.bound.length)) : 0
                            color: "#101620"
                            clip: true
                            readonly property var headings: [archived ? "变量 · 归档估算" : "变量","A","B","B − A","均值","RMS","峰峰值","最小值","最大值","点数"]
                            readonly property bool archived: visible && root.archiveEnd>0 &&
                                Math.min(timeline.marks[0],timeline.marks[1])<=root.archiveEnd
                            readonly property bool expired: visible && !root.replay &&
                                Math.min(timeline.marks[0],timeline.marks[1])<timeline.start
                            readonly property var rows: {
                                if (!visible || expired) return []
                                const boundary=root.archiveEnd
                                return body.bound.map(i=>{
                                    const factor=body.multiplier(i)
                                    const name=i>=root.names.length ? "|"+root.waveNames[i]+"|" : root.names[i]
                                    const values=root.recording.interval(i,timeline.marks[0],timeline.marks[1],body.style)
                                    return [name].concat(Array.from({length:9},(_,j)=>
                                        !isFinite(values[j]) ? "—" : j===8 ? String(values[j]) : root.numberText(values[j]*factor)))
                                })
                            }
                            function tableText() {
                                return [headings].concat(rows).map(row=>row.join("\t")).join("\n")
                            }
                            Flickable {
                                anchors.fill: parent
                                clip: true
                                contentWidth: 186+9*112
                                contentHeight: 22*(stats.rows.length+1)+14
                                boundsBehavior: Flickable.StopAtBounds
                                ScrollBar.horizontal: ScrollBar {}
                                ScrollBar.vertical: ScrollBar {}
                                Column {
                                    Repeater {
                                        model: [stats.headings].concat(stats.rows)
                                        Row {
                                            id: statRow
                                            required property var modelData
                                            required property int index
                                            Repeater {
                                                model: statRow.modelData
                                                Label {
                                                    required property string modelData
                                                    required property int index
                                                    width: index===0 ? 186 : 112
                                                    height: 22
                                                    leftPadding: 6
                                                    text: modelData
                                                    textFormat: Text.PlainText
                                                    elide: Text.ElideMiddle
                                                    color: statRow.index===0 ? "#acbdd5" : index===0 ? "#62dfce" : "#e6edf6"
                                                    verticalAlignment: Text.AlignVCenter
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Label {
                                visible: stats.expired
                                anchors.centerIn: parent
                                text: "标尺已超出实时历史范围"
                                color: "#ffb46a"
                            }
                        }
                        Item {
                            id: body
                            anchors { left: parent.left; right: parent.right; top: bar.bottom; bottom: stats.top; margins: 12 }
                            clip: true
                            readonly property var stateData: panel.modelData.state || {}
                            readonly property string style: panel.renderStyle ?? stateData.render_style ?? "阶跃"
                            readonly property bool wave: root.live && panel.modelData.kind === "wave"
                            readonly property bool xy: root.live && panel.modelData.kind==="xy"
                            readonly property bool svd: panel.modelData.kind === "svd"
                            readonly property bool mem: panel.modelData.kind === "mem"
                            readonly property bool rtt: panel.modelData.kind === "rtt"
                            Loader {
                                id: rttLoader
                                anchors.fill: parent
                                active: body.rtt
                                visible: body.rtt
                                sourceComponent: RttView {
                                    backend: root.recording
                                    initialState: body.stateData
                                    symbols: root.data.symbols
                                    demoMode: root.live && !root.replay && root.channels.length > 0 && root.channels[0].startsWith("[模拟]")
                                    collecting: root.collecting
                                    onEdited: patch => { panel.rttEdits = patch; stage.dirty = true }
                                }
                            }
                            Loader {
                                id: memLoader
                                anchors.fill: parent
                                active: body.mem
                                visible: body.mem
                                sourceComponent: MemView {
                                    backend: root.recording
                                    initialState: body.stateData
                                    symbols: root.data.symbols
                                    demoMode: root.live && !root.replay && root.channels.length > 0 && root.channels[0].startsWith("[模拟]")
                                    collecting: root.collecting
                                    onEdited: patch => { panel.memEdits = patch; stage.dirty = true }
                                }
                            }
                            Loader {
                                id: svdLoader
                                anchors.fill: parent
                                active: body.svd
                                visible: body.svd
                                sourceComponent: SvdView {
                                    backend: root.recording
                                    projectSource: root.projectSource
                                    initialState: body.stateData
                                    panelIndex: panel.index
                                    deviceHint: root.profile.target?.device || ""
                                    demoMode: root.live && !root.replay && root.channels.length > 0 && root.channels[0].startsWith("[模拟]")
                                    collecting: root.collecting
                                    onEdited: patch => { panel.svdEdits = patch; stage.dirty = true }
                                }
                            }
                            readonly property var xyConfig: Object.assign({x_var:"",y_var:"",win_secs:4,equal_aspect:false,
                                lock_bounds:false,color:"#8AB4F8",xmin:-1,xmax:1,ymin:-1,ymax:1},stateData,panel.xyEdits || {})
                            function xyIndex(name) {
                                const mag=root.magnitudes.indexOf(name)
                                return mag>=0 ? root.names.length+mag : root.names.indexOf(name)
                            }
                            Canvas {
                                id: trajectory
                                visible: body.xy
                                anchors.fill: parent
                                onVisibleChanged: if (visible) requestPaint()
                                Connections {
                                    target: root
                                    function onTickChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                    function onFractionChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                }
                                Connections {
                                    target: body
                                    function onXyConfigChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                }
                                onPaint: {
                                    const c=getContext("2d")
                                    c.reset()
                                    c.fillStyle="#101620"; c.fillRect(0,0,width,height)
                                    const cfg=body.xyConfig, x=body.xyIndex(cfg.x_var), y=body.xyIndex(cfg.y_var)
                                    const w=width-88, h=height-64
                                    if (w<=0 || h<=0) return
                                    const end=root.recording.start()+root.recording.duration()*(root.browsing?root.fraction:1)
                                    const data=x<0 || y<0 ? null : JSON.parse(root.recording.xy(JSON.stringify({
                                        x:x,y:y,end:end,win_secs:cfg.win_secs,width:w,height:h,xscale:body.multiplier(x),yscale:body.multiplier(y),
                                        lock_bounds:cfg.lock_bounds,equal_aspect:cfg.equal_aspect,xmin:cfg.xmin,xmax:cfg.xmax,ymin:cfg.ymin,ymax:cfg.ymax})))
                                    c.font="12px sans-serif"
                                    c.fillStyle="#acbdd5"
                                    if (!data) {
                                        c.fillText(x<0 || y<0 ? "请在 XY 配置中选择两个采集通道" : "等待同步采样",16,36)
                                        return
                                    }
                                    const [l,r,b,t]=data.bounds
                                    c.fillText("X  "+cfg.x_var+"  "+root.numberText(data.head[0])+"    Y  "+cfg.y_var+"  "+root.numberText(data.head[1])+(data.archived?"   归档估算":""),8,18)
                                    c.save()
                                    c.translate(63,32)
                                    c.strokeStyle="#33475e"
                                    for (let k=0;k<=4;k++) {
                                        const a=k/4
                                        c.beginPath(); c.moveTo(a*w,0); c.lineTo(a*w,h)
                                        c.moveTo(0,a*h); c.lineTo(w,a*h); c.stroke()
                                        c.fillText(String(Number((t-a*(t-b)).toPrecision(4))),-60,a*h+4)
                                        c.fillText(String(Number((l+a*(r-l)).toPrecision(4))),a*w-15,h+19)
                                    }
                                    c.beginPath(); c.rect(0,0,w,h); c.clip()
                                    c.strokeStyle="#68788c"
                                    c.beginPath()
                                    if (l<0 && r>0) {const z=-l*w/(r-l); c.moveTo(z,0); c.lineTo(z,h)}
                                    if (b<0 && t>0) {const z=t*h/(t-b); c.moveTo(0,z); c.lineTo(w,z)}
                                    c.stroke()
                                    const pts=data.points
                                    c.strokeStyle=cfg.color
                                    for (let k=0;k<12;k++) {
                                        const a=Math.floor((pts.length-1)*k/12), z=Math.floor((pts.length-1)*(k+1)/12)
                                        c.globalAlpha=0.12+0.08*k
                                        c.lineWidth=k===11 ? 2 : 1.3
                                        c.beginPath(); c.moveTo(pts[a][0],pts[a][1])
                                        for (let j=a+1;j<=z;j++) c.lineTo(pts[j][0],pts[j][1])
                                        c.stroke()
                                    }
                                    c.globalAlpha=1; c.fillStyle=cfg.color
                                    const last=pts[pts.length-1]
                                    c.beginPath(); c.arc(last[0],last[1],4,0,Math.PI*2); c.fill()
                                    c.restore()
                                    root.xyDrawn=true
                                }
                            }
                            Popup {
                                id: xySettings
                                parent: body
                                x: Math.max(0,body.width-width)
                                width: Math.min(body.width,320)
                                height: body.height
                                padding: 12
                                background: Rectangle { color:"#192637"; border.color:"#40546e"; radius:8 }
                                function update(change) {
                                    panel.xyEdits=Object.assign({},panel.xyEdits || {},change)
                                    stage.dirty=true
                                }
                                contentItem: ScrollView {
                                    clip: true
                                    contentWidth: availableWidth
                                    ColumnLayout {
                                        width: parent.width
                                        Label { text: "XY 相图配置"; color:"#e6edf6"; font.bold:true }
                                        Repeater {
                                            model: ["x_var","y_var"]
                                            RowLayout {
                                                required property string modelData
                                                Label { text: modelData==="x_var"?"X":"Y"; color:"#e6edf6" }
                                                ComboBox {
                                                    Layout.fillWidth: true
                                                    model: ["未选择"].concat([...new Set(body.available.concat(root.names))])
                                                    currentIndex: Math.max(0,model.indexOf(body.xyConfig[modelData]))
                                                    onActivated: {
                                                        const edit={}
                                                        edit[modelData]=currentIndex ? currentText : ""
                                                        xySettings.update(edit)
                                                    }
                                                }
                                            }
                                        }
                                        CheckBox { text:"等比例坐标"; palette.windowText:"#e6edf6"; checked:body.xyConfig.equal_aspect; onToggled:xySettings.update({equal_aspect:checked}) }
                                        CheckBox { text:"锁定坐标范围"; palette.windowText:"#e6edf6"; checked:body.xyConfig.lock_bounds; onToggled:xySettings.update({lock_bounds:checked}) }
                                        Repeater {
                                            model: ["win_secs","xmin","xmax","ymin","ymax","color"]
                                            RowLayout {
                                                id: fieldRow
                                                required property string modelData
                                                required property int index
                                                visible: index===0 || index===5 || body.xyConfig.lock_bounds
                                                Label { text:["轨迹时长 (s)","X 下限","X 上限","Y 下限","Y 上限","颜色"][fieldRow.index]; color:"#acbdd5" }
                                                TextField {
                                                    Layout.fillWidth: true
                                                    text:String(body.xyConfig[fieldRow.modelData])
                                                    onEditingFinished: {
                                                        const key=fieldRow.modelData, v=Number(text)
                                                        const next=Object.assign({},body.xyConfig)
                                                        next[key]=key==="color"?text:v
                                                        if (/^#[0-9a-f]{6}$/i.test(next.color) && next.win_secs>=0.2 && next.win_secs<=600 &&
                                                            next.xmin<next.xmax && next.ymin<next.ymax && (key==="color" || isFinite(v))) {
                                                            const edit={}
                                                            edit[key]=next[key]
                                                            xySettings.update(edit)
                                                        }
                                                        text=Qt.binding(()=>String(body.xyConfig[fieldRow.modelData]))
                                                    }
                                                }
                                            }
                                        }
                                        Button { text:"完成"; onClicked:xySettings.close() }
                                    }
                                }
                            }
                            readonly property bool spectrum: root.live && panel.modelData.kind==="fft"
                            readonly property var fftConfig: Object.assign({vars:[],win_secs:2,window_fn:"Hann",
                                show_peaks:true,remove_dc:true,db_scale:false,freq_mode:"自动居中",fmin:0,fmax:125},
                                stateData,panel.fftEdits || {})
                            function updateFft(change) {
                                panel.fftEdits=Object.assign({},panel.fftEdits || {},change)
                                stage.dirty=true
                                Qt.callLater(spectrumPane.refresh)
                            }
                            ColumnLayout {
                                id: spectrumPane
                                anchors.fill: parent
                                visible: body.spectrum
                                property var results: []
                                property string previous: ""
                                function refresh() {
                                    if (!visible || !body.spectrum) return
                                    const cfg=body.fftConfig
                                    const end=root.recording.start()+root.recording.duration()*(root.browsing?root.fraction:1)
                                    const request=JSON.stringify({rolling:true,window:cfg.window_fn,dc:cfg.remove_dc,db:cfg.db_scale,
                                        channels:body.bound.map(i=>({id:i,scale:body.multiplier(i)}))})
                                    const key=JSON.stringify([request,end,cfg.win_secs])
                                    if (previous===key) return
                                    previous=key
                                    results=JSON.parse(root.recording.spectra(end-cfg.win_secs,end,request))
                                }
                                Timer { interval: 200; repeat: true; running: spectrumPane.visible; triggeredOnStart: true; onTriggered: spectrumPane.refresh() }
                                SpectrumPlot {
                                    id: liveChart
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    series: spectrumPane.results
                                    decibels: body.fftConfig.db_scale
                                    labelPeaks: body.fftConfig.show_peaks
                                    mode: ["自动居中","全频段","手动范围"].indexOf(body.fftConfig.freq_mode)
                                    minimum: body.fftConfig.fmin
                                    maximum: body.fftConfig.fmax
                                    hint: body.selected.length ? "需要至少 16 个有效采样点" : "点击频谱配置添加变量"
                                }
                                Label {
                                    Layout.fillWidth: true
                                    textFormat: Text.PlainText
                                    color: "#acbdd5"
                                    elide: Text.ElideRight
                                    text: body.fftConfig.win_secs+" s · "+body.fftConfig.window_fn+
                                          (body.fftConfig.db_scale?" · dB":"")+(spectrumPane.results.some(s=>s.archived)?" · 归档估算":"")
                                }
                                ListView {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: Math.min(54,spectrumPane.results.length*22)
                                    model: spectrumPane.results
                                    clip: true
                                    ScrollBar.vertical: ScrollBar {}
                                    delegate: Label {
                                        required property var modelData
                                        required property int index
                                        height:22
                                        textFormat: Text.PlainText
                                        color: root.lineColors[index%5]
                                        text: root.waveNames[modelData.id]+"    "+modelData.dominant[0].toPrecision(5)+" Hz    "+
                                            modelData.dominant[1].toPrecision(5)+(body.fftConfig.db_scale?" dB":"")
                                    }
                                }
                            }
                            Dialog {
                                id: fftSettings
                                parent: Overlay.overlay
                                anchors.centerIn: parent
                                modal: true
                                width: Math.min(510,root.width-24)
                                height: Math.min(470,root.height-24)
                                title: "FFT 频谱配置"
                                standardButtons: Dialog.Close
                                contentItem: ColumnLayout {
                                    RowLayout {
                                        Label { text: "时间窗 (s)" }
                                        TextField {
                                            Layout.preferredWidth: 90
                                            text: String(body.fftConfig.win_secs)
                                            onEditingFinished: {
                                                const v=Number(text)
                                                if (v>=0.2 && v<=60) body.updateFft({win_secs:v})
                                                text=String(body.fftConfig.win_secs)
                                            }
                                        }
                                        ComboBox {
                                            model: ["Hann","Hamming","Blackman","矩形"]
                                            currentIndex: model.indexOf(body.fftConfig.window_fn)
                                            onActivated: body.updateFft({window_fn:currentText})
                                        }
                                    }
                                    RowLayout {
                                        CheckBox { text: "去直流"; checked: body.fftConfig.remove_dc; onToggled: body.updateFft({remove_dc:checked}) }
                                        CheckBox { text: "dB"; checked: body.fftConfig.db_scale; onToggled: body.updateFft({db_scale:checked}) }
                                        CheckBox { text: "标注峰值"; checked: body.fftConfig.show_peaks; onToggled: body.updateFft({show_peaks:checked}) }
                                    }
                                    RowLayout {
                                        ComboBox {
                                            model: ["自动居中","全频段","手动范围"]
                                            currentIndex: model.indexOf(body.fftConfig.freq_mode)
                                            onActivated: body.updateFft({freq_mode:currentText})
                                        }
                                        Repeater {
                                            model: ["fmin","fmax"]
                                            TextField {
                                                required property string modelData
                                                Layout.preferredWidth: 90
                                                visible: body.fftConfig.freq_mode==="手动范围"
                                                text: String(body.fftConfig[modelData])
                                                onEditingFinished: {
                                                    const v=Number(text)
                                                    if (isFinite(v) && v>=0 && (modelData==="fmin"?v<body.fftConfig.fmax:v>body.fftConfig.fmin)) {
                                                        const change={}
                                                        change[modelData]=v
                                                        body.updateFft(change)
                                                    }
                                                    text=String(body.fftConfig[modelData])
                                                }
                                            }
                                        }
                                        Label { text: "Hz"; visible: body.fftConfig.freq_mode==="手动范围" }
                                    }
                                    Label { text: "分析信号" }
                                    ListView {
                                        clip: true
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        model: body.spectrum ? body.available : []
                                        ScrollBar.vertical: ScrollBar {}
                                        delegate: CheckBox {
                                            required property string modelData
                                            text: modelData
                                            checked: body.selected.includes(modelData)
                                            onToggled: body.updateFft({vars:checked ? body.selected.concat([modelData]) : body.selected.filter(n=>n!==modelData)})
                                        }
                                    }
                                }
                            }
                            readonly property bool pose: root.live && panel.modelData.kind === "pose"
                            // Keep array components together, but preserve scalar names such as a[0].
                            readonly property var owners: root.waveOwners
                            readonly property var available: root.availableWaves
                            readonly property var selected: spectrum ? fftConfig.vars : (panel.plots?.vars ?? stateData.vars ?? available)
                            readonly property var groups: [...new Set(selected.filter(n=>available.includes(n)))]
                            readonly property int panes: panel.plots?.subplot_count ?? Math.max(1,Math.min(4,Number(stateData.subplot_count)||1))
                            readonly property real paneHeight: Math.max(1,(height-22)/panes)
                            property bool components: false
                            readonly property var bound: groups.reduce((ids,n) => {
                                const mag=root.magnitudes.indexOf(n)
                                if (!components && mag>=0) {
                                    const i=root.names.length+mag
                                    return owners[i].visible===false ? ids : ids.concat([i])
                                }
                                return ids.concat(root.names.map((_,i)=>owners[i].name===n && owners[i].visible!==false ? i : -1).filter(i=>i>=0))
                            }, [])
                            function multiplier(i) {
                                const w=root.watches.find(w=>w.name===owners[i].name) || owners[i]
                                const q=/^q([1-9]|[1-5][0-9]|6[0-2])$/i.exec(w.fmt || "")
                                return q && /^[iu]/.test(w.dtype) ? Math.pow(2,-Number(q[1])) : 1
                            }
                            readonly property string yMode: panel.axis?.yscale_mode ?? stateData.yscale_mode ?? "当前Y"
                            readonly property real lower: panel.axis?.ymin_custom ?? stateData.ymin_custom ?? -1
                            readonly property real upper: panel.axis?.ymax_custom ?? stateData.ymax_custom ?? 1
                            readonly property bool normalizeAll: panel.axis?.force_normalize ?? stateData.force_normalize ?? false
                            readonly property var norms: panel.axis?.channel_norm ?? stateData.channel_norm ?? ({})
                            function normalized(w) {
                                return normalizeAll || (norms[w.name] ?? (!Array.isArray(stateData.vars) && !!w.normalized))
                            }
                            function editAxis(change) {
                                panel.axis=Object.assign({yscale_mode:yMode,ymin_custom:lower,ymax_custom:upper,
                                                        force_normalize:normalizeAll,channel_norm:norms},change)
                                stage.dirty=true
                            }
                            function toggleNorm(n) {
                                const next=Object.assign(Object.create(null),norms)
                                next[n]=!normalized(owners.find(w=>w.name===n))
                                editAxis({channel_norm:next})
                            }
                            readonly property var scales: {
                                const frame=root.tick
                                const axes=Array.from({length:panes},()=>({lo:Infinity,hi:-Infinity,all:true}))
                                const raw={}
                                if (wave && visible) for (const i of bound) {
                                    const w=owners[i], a=axes[paneFor(w.name)]
                                    const norm=normalized(w)
                                    const limits=root.recording.bounds(i,timeline.zoom,timeline.pan,yMode==="全局Y")
                                    if (norm) raw[i]=Array.from(limits)
                                    if (!limits.length) continue
                                    a.lo=Math.min(a.lo,norm?0:limits[0]*multiplier(i))
                                    a.hi=Math.max(a.hi,norm?1:limits[1]*multiplier(i))
                                    a.all=a.all && norm
                                }
                                for (const a of axes) {
                                    if (yMode==="锁定Y") {
                                        a.lo=Math.min(lower,upper)
                                        a.hi=Math.max(lower,upper)
                                    }
                                    if (!isFinite(a.lo) || !isFinite(a.hi)) { a.lo=-1; a.hi=1 }
                                    if (a.hi-a.lo<1e-9) { a.lo-=0.5; a.hi+=0.5 }
                                    if (yMode!=="锁定Y") {
                                        const pad=(a.hi-a.lo)*(a.all?0.05:0.08)
                                        a.lo-=pad
                                        a.hi+=pad
                                    }
                                }
                                return {axes:axes,raw:raw}
                            }
                            function rangeFor(i) {
                                const a=scales.axes[paneFor(owners[i].name)]
                                const factor=scales.raw[i] ? 1 : multiplier(i)
                                return [a.lo/factor,a.hi/factor].concat(scales.raw[i] || [])
                            }
                            Dialog {
                                id: limitsDialog
                                parent: Overlay.overlay
                                anchors.centerIn: parent
                                title: "锁定纵轴范围"
                                modal: true
                                onOpened: { lowEdit.text=String(body.lower); highEdit.text=String(body.upper) }
                                onAccepted: body.editAxis({yscale_mode:"锁定Y",ymin_custom:Number(lowEdit.text),ymax_custom:Number(highEdit.text)})
                                footer: DialogButtonBox {
                                    Button { text: "取消"; DialogButtonBox.buttonRole: DialogButtonBox.RejectRole }
                                    Button {
                                        id: applyLimits
                                        text: "确定"
                                        DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
                                        enabled: !!lowEdit.text.trim() && !!highEdit.text.trim() && isFinite(Number(lowEdit.text)) &&
                                           isFinite(Number(highEdit.text)-Number(lowEdit.text)) && Number(lowEdit.text)<Number(highEdit.text)
                                    }
                                }
                                GridLayout {
                                    columns: 2
                                    Label { text: "下限" }
                                    TextField { id: lowEdit; selectByMouse: true }
                                    Label { text: "上限" }
                                    TextField { id: highEdit; selectByMouse: true }
                                }
                            }
                            function paneFor(n) {
                                const fallback = Array.isArray(stateData.vars) ? 0 : owners.find(w=>w.name===n)?.subplot_idx
                                const value = panel.plots?.channel_subplot[n] ?? stateData.channel_subplot?.[n] ?? fallback
                                return Math.max(0,Math.min(panes-1,Math.trunc(Number(value)||0)))
                            }
                            function configure(count,vars,assign) {
                                const mapping = Object.create(null)
                                vars.forEach((n,i) => mapping[n]=Math.max(0,Math.min(count-1,assign(n,i,paneFor(n)))))
                                panel.plots={subplot_count:count,vars:vars,channel_subplot:mapping}
                                stage.dirty=true
                            }
                            function changeCount(delta,at) {
                                const count=panes+delta
                                if (count<1 || count>4) return
                                configure(count,selected,(n,i,p)=>delta<0 && p>=at ? p-1 : p)
                            }
                            function assignTo(name,pane) {
                                configure(panes,selected.includes(name) ? selected : selected.concat([name]),
                                          (n,i,p)=>n===name ? pane : p)
                            }
                            function distribute(even) {
                                configure(panes,selected,(n,i,p)=>even ? Math.max(0,groups.indexOf(n))%panes : 0)
                            }
                            function checkPanes() {
                                const axisBefore=panel.axis
                                limitsDialog.open()
                                lowEdit.text="5"
                                highEdit.text="4"
                                if (applyLimits.enabled) return false
                                lowEdit.text="-2"
                                if (!applyLimits.enabled) return false
                                limitsDialog.accept()
                                if (scales.axes[0].lo!==-2 || scales.axes[0].hi!==4) return false
                                editAxis({yscale_mode:"当前Y",force_normalize:true})
                                if (bound.length && visible && root.recording.bounds(bound[0],timeline.zoom,timeline.pan,false).length &&
                                    rangeFor(bound[0]).length!==4) return false
                                panel.axis=axisBefore
                                const before=panel.plots
                                const n=available[0]
                                if (!n) return true
                                configure(4,available,(name,i,p)=>i%4)
                                for (const name of root.magnitudes) {
                                    const id=root.names.length+root.magnitudes.indexOf(name)
                                    if (owners[id].visible===false) continue
                                    if (!bound.includes(id) || bound.filter(i=>owners[i].name===name).length!==1) return false
                                    components=true
                                    if (bound.includes(id) || bound.filter(i=>owners[i].name===name).length!==owners[id].count) return false
                                    components=false
                                }
                                assignTo(n,3)
                                if (paneFor(n)!==3 || panes!==4) return false
                                changeCount(-1,2)
                                if (paneFor(n)!==2 || panes!==3) return false
                                distribute(true)
                                if (groups.some((name,i)=>paneFor(name)!==i%3)) return false
                                for (let j=0;j<curves.count;++j) {
                                    const curve=curves.itemAt(j)
                                    if (!curve || curve.y!==paneFor(owners[curve.modelData].name)*paneHeight) return false
                                }
                                distribute(false)
                                if (groups.some(name=>paneFor(name)!==0)) return false
                                panel.plots=before
                                return true
                            }
                            Label {
                                visible: !body.wave && !body.pose && !body.spectrum && !body.xy && !body.svd && !body.mem && !body.rtt
                                width: parent.width
                                textFormat: Text.PlainText
                                text: "布局预览  ·  " + panel.modelData.kind + "\n" + (body.stateData.vars || []).join("\n")
                                color: Theme.muted
                                wrapMode: Text.WrapAnywhere
                            }
                            Canvas {
                                visible: body.wave
                                anchors.fill: parent
                                z: -1
                                onVisibleChanged: if (visible) requestPaint()
                                onWidthChanged: if (visible) requestPaint()
                                onHeightChanged: if (visible) requestPaint()
                                onPaint: {
                                    const c = getContext("2d")
                                    c.clearRect(0, 0, width, height)
                                    c.strokeStyle = Theme.withAlpha(Theme.grid, 0.85)
                                    c.lineWidth = 1
                                    for (let i = 1; i < 6; ++i) {
                                        const x = Math.floor(width * i / 6) + 0.5
                                        c.beginPath(); c.moveTo(x, 0); c.lineTo(x, height); c.stroke()
                                    }
                                    for (let j = 1; j < 5; ++j) {
                                        const y = Math.floor(height * j / 5) + 0.5
                                        c.beginPath(); c.moveTo(0, y); c.lineTo(width, y); c.stroke()
                                    }
                                }
                            }
                            Repeater {
                                model: body.wave ? body.panes : 0
                                Rectangle {
                                    required property int index
                                    width: body.width
                                    height: 1
                                    y: (index+1)*body.paneHeight-1
                                    color: "#364860"
                                    Label {
                                        anchors.right: parent.right
                                        anchors.bottom: parent.top
                                        color: "#acbdd5"
                                        text: {
                                            const a=body.scales.axes[parent.index]
                                            return a ? (body.panes>1 ? "图 "+(parent.index+1)+"  " : "")+a.lo.toPrecision(4)+" … "+a.hi.toPrecision(4) : ""
                                        }
                                    }
                                }
                            }
                            property int fitOverlayChannel: -1
                            property var fitOverlayData: null
                            FitDialog {
                                id: fitDialog
                                parent: Overlay.overlay
                                anchors.centerIn: parent
                                backend: root.recording
                                channelList: body.bound
                                channelNames: body.bound.map(i => i>=root.names.length ? "|"+root.waveNames[i]+"|" : root.names[i])
                                channelScales: body.bound.map(i => body.multiplier(i))
                                markA: timeline.marks.length>=2 ? timeline.marks[0] : timeline.viewStart
                                markB: timeline.marks.length>=2 ? timeline.marks[1] : timeline.viewStart+timeline.span
                                onOverlayApplied: (ch, res) => {
                                    body.fitOverlayChannel = ch
                                    body.fitOverlayData = res
                                    fitOverlay.requestPaint()
                                }
                                onOverlayCleared: {
                                    body.fitOverlayChannel = -1
                                    body.fitOverlayData = null
                                    fitOverlay.requestPaint()
                                }
                            }
                            Canvas {
                                id: fitOverlay
                                visible: body.wave && body.fitOverlayData && body.fitOverlayData.ok && body.bound.includes(body.fitOverlayChannel)
                                readonly property int pane: body.fitOverlayChannel >= 0 && body.owners[body.fitOverlayChannel]
                                    ? body.paneFor(body.owners[body.fitOverlayChannel].name) : 0
                                y: pane * body.paneHeight
                                width: body.width
                                height: Math.max(1, body.paneHeight - 2)
                                z: 2
                                Connections {
                                    target: timeline
                                    function onZoomChanged() { if (fitOverlay.visible) fitOverlay.requestPaint() }
                                    function onPanChanged() { if (fitOverlay.visible) fitOverlay.requestPaint() }
                                }
                                Connections {
                                    target: body
                                    function onScalesChanged() { if (fitOverlay.visible) fitOverlay.requestPaint() }
                                }
                                onPaint: {
                                    const c = getContext("2d")
                                    c.clearRect(0, 0, width, height)
                                    const d = body.fitOverlayData
                                    if (!d || !d.ok || !d.t_grid || !d.y_grid) return
                                    const range = body.rangeFor(body.fitOverlayChannel)
                                    if (!range || range.length < 2) return
                                    const factor = body.multiplier(body.fitOverlayChannel)
                                    const isNorm = range.length >= 4
                                    const lo = isNorm ? range[2] * factor : range[0] * factor
                                    const hi = isNorm ? range[3] * factor : range[1] * factor
                                    const ySpan = Math.max(1e-12, hi - lo)
                                    const axLo = range[0], axHi = range[1]
                                    const axSpan = Math.max(1e-12, axHi - axLo)
                                    c.strokeStyle = "#ffe066"
                                    c.lineWidth = 2
                                    c.setLineDash([6, 4])
                                    c.beginPath()
                                    let started = false
                                    for (let k = 0; k < d.t_grid.length; ++k) {
                                        const yv = d.y_grid[k]
                                        if (yv === null || yv === undefined || !isFinite(yv)) { started = false; continue }
                                        const px = ((d.t_grid[k] - timeline.viewStart) / timeline.span) * width
                                        const scaledY = isNorm ? ((yv - lo) / ySpan - axLo) / axSpan : (yv - lo) / ySpan
                                        const py = (1 - scaledY) * height
                                        if (!started) { c.moveTo(px, py); started = true }
                                        else c.lineTo(px, py)
                                    }
                                    c.stroke()
                                }
                            }
                            Repeater {
                                id: curves
                                model: body.wave ? body.bound : []
                                Wave {
                                    id: curve
                                    required property int modelData
                                    required property int index
                                    readonly property int pane: body.paneFor(body.owners[modelData].name)
                                    y: pane*body.paneHeight
                                    height: Math.max(1,body.paneHeight-2)
                                    width: body.width
                                    clip: true
                                    readonly property color tint: ["#62dfce","#ffa761","#c5a5ff","#ff86ad"][index%4]
                                    Component.onCompleted: {
                                        setStyle(body.style)
                                        attach(root.recording, tint)
                                        selectAxis(modelData,timeline.zoom,timeline.pan,body.rangeFor(modelData))
                                    }
                                    Connections {
                                        target: root
                                        function onTickChanged() { Qt.callLater(curve.refreshView) }
                                    }
                                    Connections {
                                        target: body
                                        function onScalesChanged() { Qt.callLater(curve.refreshView) }
                                        function onStyleChanged() { curve.setStyle(body.style) }
                                    }
                                    function refreshView() {
                                        if (visible) selectAxis(modelData,timeline.zoom,timeline.pan,body.rangeFor(modelData))
                                    }
                                    onVisibleChanged: if (visible) refreshView()
                                    Connections {
                                        target: timeline
                                        function onZoomChanged() { Qt.callLater(curve.refreshView) }
                                        function onPanChanged() { Qt.callLater(curve.refreshView) }
                                    }
                                    Label {
                                        y: body.bound.slice(0,curve.index).filter(i=>body.paneFor(body.owners[i].name)===curve.pane).length*19
                                        textFormat: Text.PlainText
                                        color: parent.tint
                                        text: {
                                            const frame = root.tick
                                            const i=parent.modelData
                                            const name=i>=root.names.length ? "|"+root.waveNames[i]+"|" : root.names[i]
                                            return name+"  "+(root.recording.intersection(i,timeline.start+timeline.duration*root.fraction,body.style)*body.multiplier(i)).toPrecision(6)
                                        }
                                    }
                                }
                            }
                            Item {
                                id: timeline
                                Connections {
                                    target: root
                                    function onCollectingChanged() {
                                        if (root.collecting) { timeline.marks=[]; timeline.pan=1 }
                                    }
                                }
                                visible: body.wave
                                anchors.fill: parent
                                property real seconds: initialSeconds
                                readonly property real initialSeconds: body.stateData.fit_width ? 0 : Number(body.stateData.win_secs || (root.replay ? 0 : 10))
                                property real pan: 1
                                property var marks: []
                                readonly property real duration: { const tick = root.tick; return Math.max(1e-12,root.recording.duration()) }
                                readonly property real start: { const tick = root.tick; return root.recording.start() }
                                readonly property real zoom: seconds > 0 ? Math.min(1024,Math.max(1,duration/seconds)) : 1
                                readonly property real span: duration/zoom
                                readonly property real viewStart: start+(duration-span)*pan
                                readonly property real pointer: (start+duration*root.fraction-viewStart)/span
                                function clamp(v) { return Math.max(0,Math.min(1,v)) }
                                function timeAt(x) { return viewStart+span*clamp(x) }
                                function seek(t) {
                                    root.seekTime(t)
                                }
                                function reset() { seconds = 0; pan = 1 }
                                function resizeAt(x, factor) {
                                    const t = timeAt(x)
                                    seconds = Math.max(duration/1024,Math.min(duration,span*factor))
                                    pan = zoom===1 ? 1 : clamp((t-start-x*span)/(duration-span))
                                }
                                function moveMarker(i,t) {
                                    const next = marks.slice()
                                    next[i] = t
                                    marks = next
                                }
                                function toggle(i,t) {
                                    marks = i<0 ? marks.concat([t]) : marks.filter((_,j)=>j!==i)
                                }
                                function nearest(x) {
                                    let best = -1, distance = 9.01
                                    marks.forEach((t,i)=>{
                                        const d = Math.abs((t-viewStart)/span*width-x)
                                        if (d<distance) { distance=d; best=i }
                                    })
                                    return best
                                }
                                function swap(a,b) {
                                    const next = marks.slice()
                                    next[a] = marks[b]
                                    next[b] = marks[a]
                                    marks = next
                                }
                                function testView() {
                                    const old = seconds
                                    reset()
                                    if (visible && root.archiveEnd>0 && body.bound.length) {
                                        marks=[0,root.archiveEnd]
                                        if (!stats.archived || !stats.rows.length || !(Number(stats.rows[0][9])>0)) return false
                                        marks=[]
                                    }
                                    const t = timeAt(0.3)
                                    resizeAt(0.3,0.5)
                                    if (Math.abs(timeAt(0.3)-t)>1e-7 || zoom!==2) return false
                                    toggle(-1,t)
                                    toggle(-1,timeAt(0.7))
                                    swap(0,1)
                                    if (marks[1]!==t) return false
                                    moveMarker(0,timeAt(0.8))
                                    if (visible && body.bound.length) {
                                        if (stats.rows.length!==body.bound.length || stats.rows[0].length!==10) return false
                                        if (!stats.tableText().includes("RMS")) return false
                                        fft.open()
                                        fft.analyze()
                                        if (stats.rows.some(row=>Number(row[9])>=8) && !fft.series.length && !stats.archived) return false
                                        chart.ensurePolished()
                                        fft.close()
                                    }
                                    seek(marks[0])
                                    if (Math.abs(pointer-0.8)>1e-6) return false
                                    marks=[]
                                    reset()
                                    seconds=old
                                    return true
                                }
                                Repeater {
                                    model: 3
                                    Label {
                                        required property int index
                                        anchors.bottom: parent.bottom
                                        x: (parent.width-width)*index/2
                                        color: "#acbdd5"
                                        text: timeline.timeAt(index/2).toFixed(4)+" s"
                                    }
                                }
                                Rectangle {
                                    visible: timeline.pointer>=0 && timeline.pointer<1
                                    width: 1; height: parent.height
                                    color: "#acbdd5"; x: parent.width*timeline.pointer
                                }
                                Repeater {
                                    model: timeline.marks
                                    Rectangle {
                                        required property real modelData
                                        required property int index
                                        width: 1; height: parent.height-20
                                        x: (modelData-timeline.viewStart)/timeline.span*parent.width
                                        color: index===0 ? "#ffcf67" : index===1 ? "#ff86ad" : "#b6abff"
                                        Label {
                                            x: 3
                                            color: parent.color
                                            text: (parent.index===0?"A":parent.index===1?"B":"#"+(parent.index+1))+" "+parent.modelData.toFixed(4)
                                        }
                                    }
                                }
                                Label {
                                    visible: timeline.marks.length>=2
                                    anchors.bottom: parent.bottom
                                    anchors.bottomMargin: 22
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    color: "#ffcf67"
                                    text: {
                                        if (!visible) return ""
                                        const dt = timeline.marks[1]-timeline.marks[0]
                                        return "Δt "+dt.toPrecision(6)+" s"+(dt ? "   "+Math.abs(1/dt).toPrecision(5)+" Hz" : "")
                                    }
                                }
                                MouseArea {
                                    id: waveMouse
                                    anchors.fill: parent
                                    acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                                    hoverEnabled: !root.browsing
                                    property real origin: 0
                                    property real initialPan: 1
                                    property int marker: -1
                                    property bool seeking: false
                                    property bool moved: false
                                    property int pane: 0
                                    property real menuTime: 0
                                    onWheel: event => {
                                        if (!event.angleDelta.y) return
                                        timeline.resizeAt(event.x/width,event.angleDelta.y>0 ? 0.85 : 1.18)
                                        panel.storeWave()
                                    }
                                    onPressed: mouse => {
                                        origin = mouse.x
                                        initialPan = timeline.pan
                                        moved = false
                                        marker = timeline.nearest(mouse.x)
                                        const t = timeline.timeAt(mouse.x/width)
                                        if (mouse.button===Qt.MiddleButton) { timeline.toggle(marker,t); return }
                                        if (mouse.button===Qt.RightButton) { pane=Math.min(body.panes-1,Math.floor(mouse.y/body.paneHeight)); menuTime=t; waveMenu.popup(); return }
                                        seeking = !!(mouse.modifiers & Qt.AltModifier) ||
                                            (root.browsing && Math.abs(mouse.x-timeline.pointer*width)<8)
                                        if (seeking) timeline.seek(t)
                                        if (seeking || (mouse.y>22 && !(mouse.modifiers & Qt.ShiftModifier))) marker=-1
                                    }
                                    onPositionChanged: mouse => {
                                        const t = timeline.timeAt(mouse.x/width)
                                        if (pressedButtons & Qt.LeftButton) {
                                            moved = moved || Math.abs(mouse.x-origin)>2
                                            if (marker>=0) timeline.moveMarker(marker,t)
                                            else if (seeking || timeline.zoom===1) timeline.seek(t)
                                            else timeline.pan = timeline.clamp(initialPan+(origin-mouse.x)/width/(timeline.zoom-1))
                                        } else if (!root.browsing && !pressedButtons) root.fraction=timeline.clamp((t-timeline.start)/timeline.duration)
                                    }
                                    onReleased: mouse => {
                                        if (mouse.button===Qt.LeftButton && !moved && marker<0)
                                            timeline.seek(timeline.timeAt(mouse.x/width))
                                    }
                                    onExited: if (!root.browsing) root.fraction = 1
                                }
                                Menu {
                                    id: waveMenu
                                    MenuItem {
                                        text: "展开数组分量"
                                        visible: root.magnitudes.length>0
                                        checkable: true
                                        checked: body.components
                                        onTriggered: body.components=!body.components
                                    }
                                    MenuItem { text: waveMouse.marker<0 ? "标记此处时间点" : "删除此时间标记"; onTriggered: timeline.toggle(waveMouse.marker,waveMouse.menuTime) }
                                    MenuItem { text: "放置 A/B 双标尺"; onTriggered: timeline.marks=[timeline.timeAt(0.25),timeline.timeAt(0.75)].concat(timeline.marks.slice(2)) }
                                    MenuItem { text: "设为标尺 A"; enabled: waveMouse.marker>=0; onTriggered: timeline.swap(0,waveMouse.marker) }
                                    MenuItem { text: "设为标尺 B"; enabled: waveMouse.marker>=0 && timeline.marks.length>=2; onTriggered: timeline.swap(1,waveMouse.marker) }
                                    MenuItem {
                                        text: "复制区间统计表"
                                        enabled: stats.rows.length>0
                                        onTriggered: { root.recording.copyTable(stats.tableText()); root.notice="已复制区间统计表" }
                                    }
                                    MenuItem { text: "交换标尺 A / B"; enabled: timeline.marks.length>=2; onTriggered: timeline.swap(0,1) }
                                    MenuItem { text: "清除全部标记"; enabled: timeline.marks.length>0; onTriggered: timeline.marks=[] }
                                    MenuItem {
                                        text: "从此时刻回放"
                                        onTriggered: {
                                            timeline.seek(waveMouse.marker>=0 ? timeline.marks[waveMouse.marker] : waveMouse.menuTime)
                                            root.previousTime=Date.now()
                                            root.playing=true
                                        }
                                    }
                                    MenuSeparator {}
                                    Menu {
                                        title: "绘制方式 · "+body.style
                                        MenuItem { text: "阶跃"; onTriggered: { panel.renderStyle=text; stage.dirty=true } }
                                        MenuItem { text: "折线"; onTriggered: { panel.renderStyle=text; stage.dirty=true } }
                                        MenuItem { text: "散点"; onTriggered: { panel.renderStyle=text; stage.dirty=true } }
                                    }
                                    Menu {
                                        title: "纵轴 · "+body.yMode
                                        MenuItem { text: "当前Y"; onTriggered: body.editAxis({yscale_mode:text}) }
                                        MenuItem { text: "全局Y"; onTriggered: body.editAxis({yscale_mode:text}) }
                                        MenuItem { text: "锁定Y…"; onTriggered: limitsDialog.open() }
                                        MenuItem {
                                            text: "全通道归一化 (0–1)"
                                            checkable: true
                                            checked: body.normalizeAll
                                            onTriggered: body.editAxis({force_normalize:!body.normalizeAll})
                                        }
                                        Menu {
                                            id: individualNorms
                                            title: "按变量归一化"
                                            enabled: !body.normalizeAll
                                            Instantiator {
                                                model: body.wave ? body.groups : []
                                                delegate: MenuItem {
                                                    required property string modelData
                                                    text: modelData
                                                    checkable: true
                                                    checked: body.normalized(body.owners.find(w=>w.name===modelData))
                                                    onTriggered: body.toggleNorm(modelData)
                                                }
                                                onObjectAdded: (index,object)=>individualNorms.insertItem(index,object)
                                                onObjectRemoved: (index,object)=>individualNorms.removeItem(object)
                                            }
                                        }
                                    }
                                    MenuItem { text: "添加子图 ("+body.panes+"/4)"; enabled: body.panes<4; onTriggered: body.changeCount(1,0) }
                                    MenuItem { text: "移除图 "+(waveMouse.pane+1); enabled: body.panes>1; onTriggered: body.changeCount(-1,waveMouse.pane) }
                                    Menu {
                                        id: assignments
                                        title: "分配变量到图 "+(waveMouse.pane+1)
                                        Instantiator {
                                            model: body.wave ? body.available : []
                                            delegate: MenuItem {
                                                required property string modelData
                                                text: modelData
                                                checkable: true
                                                checked: body.groups.includes(modelData) && body.paneFor(modelData)===waveMouse.pane
                                                onTriggered: body.assignTo(modelData,waveMouse.pane)
                                            }
                                            onObjectAdded: (index,object)=>assignments.insertItem(index,object)
                                            onObjectRemoved: (index,object)=>assignments.removeItem(object)
                                        }
                                    }
                                    Menu {
                                        id: exclusions
                                        title: "从窗口移除变量"
                                        enabled: body.groups.length>0
                                        Instantiator {
                                            model: body.wave ? body.groups : []
                                            delegate: MenuItem {
                                                required property string modelData
                                                text: modelData
                                                onTriggered: body.configure(body.panes,body.selected.filter(n=>n!==modelData),(n,i,p)=>p)
                                            }
                                            onObjectAdded: (index,object)=>exclusions.insertItem(index,object)
                                            onObjectRemoved: (index,object)=>exclusions.removeItem(object)
                                        }
                                    }
                                    MenuItem { text: "均分到 "+body.panes+" 个子图"; enabled: body.panes>1; onTriggered: body.distribute(true) }
                                    MenuItem { text: "全部归并到图 1"; enabled: body.panes>1; onTriggered: body.distribute(false) }
                                    MenuItem {
                                        visible: root.live && !root.replay
                                        text: "跟随最新 10 秒"
                                        onTriggered: { root.followLatest(); timeline.seconds=10; timeline.pan=1; panel.storeWave() }
                                    }
                                    MenuItem { text: "重置视角"; onTriggered: { timeline.reset(); panel.storeWave() } }
                                }
                            }
                            Canvas {
                                id: scene
                                visible: body.pose
                                anchors.fill: parent
                                property int drawn: 0
                                property int follow: body.stateData.follow_idx ?? -1
                                property bool rotateWith: !!body.stateData.follow_rot
                                onFollowChanged: requestPaint()
                                onRotateWithChanged: requestPaint()
                                readonly property var meshes: root.currentMeshes
                                onMeshesChanged: requestPaint()
                                readonly property string meshError: bindings.map((_,i) =>
                                    meshes[panel.index+"/"+i]?.error || "").filter(Boolean).join("\n")
                                property real az: body.stateData.az ?? 0
                                property real el: body.stateData.el ?? 0
                                property real zoom: 1
                                readonly property var modes: ({
                                    "四元数 (wxyz)":"q1", "四元数 (单变量 wxyz)":"q1",
                                    "四元数 (W·X·Y·Z)":"q4", "四元数 (WXYZ 分量)":"q4",
                                    "欧拉角 (RYP)":"e1", "欧拉角 (单变量 RYP)":"e1",
                                    "欧拉角 (R·Y·P)":"e3", "欧拉角 (ROLL·YAW·PITCH)":"e3",
                                    "旋转矩阵 (3×3)":"r9", "旋转矩阵 (9 个 f32)":"r9",
                                    "齐次矩阵 (4×4)":"m4", "4×4 齐次矩阵 HTM (16 个 f32)":"m4"
                                })
                                function scalar(name) {
                                    if (!name) return -1
                                    const i = root.names.indexOf(name)
                                    return i >= 0 ? i : root.names.indexOf(name+"[0]")
                                }
                                function bindObject(obj) {
                                    const mode = modes[obj.mode] || obj.mode || "q1"
                                    const field = ({q1:"q", e1:"e", r9:"r9", m4:"m4"})[mode]
                                    const keys = mode === "q4" ? ["qw","qx","qy","qz"] : ["roll","yaw","pitch"]
                                    const indices = []
                                    if (field) {
                                        const count = ({q1:4,e1:3,r9:9,m4:16})[mode]
                                        for (let i=0;i<count;i++)
                                            indices.push(root.names.indexOf(obj[field]+"["+i+"]"))
                                    } else if (keys.some(k => obj[k])) {
                                        for (const key of keys) indices.push(obj[key] ? scalar(obj[key]) : -2)
                                    }
                                    return {obj, mode, indices, pos:["px","py","pz"].map(k => scalar(obj[k]))}
                                }
                                readonly property var bindings: (panel.poseEdits ?? body.stateData.pose_objects ?? []).slice(0,10).map(o => bindObject(o))
                                onBindingsChanged: {
                                    requestPaint()
                                    for (const b of bindings) {
                                        if (b.mode==="m4" || b.pos.some(i=>i>=0))
                                            root.recording.retainTrail(Number(b.obj.trail || 1))
                                    }
                                }
                                function solve(binding) {
                                    const v = binding.indices.map(i => i === -2 ? 0 : i < 0 ? NaN : root.recording.at(i,root.fraction))
                                    let m = root.recording.rotation(binding.mode,v)
                                    if (!m.length && binding.pos.some(i => i>=0)) m = [1,0,0,0,1,0,0,0,1,0,0,0]
                                    if (!m.length) return null
                                    for (let i=0;i<3;i++) {
                                        if (binding.pos[i]>=0) m[9+i]=root.recording.at(binding.pos[i],root.fraction)
                                    }
                                    return m.every(isFinite) ? m : null
                                }
                                Connections {
                                    target: root
                                    function onTickChanged() { if (scene.visible) scene.requestPaint() }
                                    function onFractionChanged() { if (scene.visible) scene.requestPaint() }
                                }
                                onVisibleChanged: if (visible) requestPaint()
                                property real panX: 0
                                property real panY: 0
                                property var points: []
                                property var picked: null
                                property var dragPath: null
                                function nearest(path,x,y,radius) {
                                    let hit=null, best=radius*radius
                                    for (const point of path) {
                                        const d=(x-point.x)**2+(y-point.y)**2
                                        if (d<=best) { best=d; hit=point }
                                    }
                                    return hit
                                }
                                function pickAt(x,y,alt) {
                                    if (!root.browsing && root.collecting && !alt) return false
                                    picked=nearest(points,x,y,alt ? 24 : 10)
                                    if (!picked) return false
                                    dragPath=points
                                    root.seekTime(picked.t)
                                    return true
                                }
                                function scrub(x,y) {
                                    const hit=nearest(dragPath,x,y,120)
                                    if (hit) {
                                        picked=hit
                                        root.seekTime(hit.t)
                                    }
                                }
                                function releasePick() { dragPath=null; picked=null }
                                MouseArea {
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                                    cursorShape: scene.picked ? Qt.PointingHandCursor : pressedButtons & Qt.RightButton ? Qt.SizeAllCursor : pressed ? Qt.ClosedHandCursor : Qt.ArrowCursor
                                    property point last
                                    onPressed: event=>{
                                        last=Qt.point(event.x,event.y)
                                        scene.releasePick()
                                        if (event.button===Qt.LeftButton)
                                            scene.pickAt(event.x,event.y,event.modifiers & Qt.AltModifier)
                                    }
                                    onReleased: scene.releasePick()
                                    onCanceled: scene.releasePick()
                                    onExited: if (!pressed) scene.releasePick()
                                    onPositionChanged: event=>{
                                        if (!pressed) {
                                            scene.picked=root.browsing || !root.collecting || (event.modifiers & Qt.AltModifier)
                                                ? scene.nearest(scene.points,event.x,event.y,10) : null
                                            return
                                        }
                                        if (scene.dragPath) { scene.scrub(event.x,event.y); return }
                                        const dx=event.x-last.x, dy=event.y-last.y
                                        if (pressedButtons & Qt.RightButton) {
                                            scene.panX+=dx
                                            scene.panY+=dy
                                        } else {
                                            scene.az+=dx*0.5
                                            scene.el=Math.max(-90,Math.min(90,scene.el+dy*0.5))
                                            panel.storeCamera()
                                        }
                                        last=Qt.point(event.x,event.y)
                                        scene.requestPaint()
                                    }
                                    onWheel: event => {
                                        scene.zoom = Math.max(0.05,Math.min(50,scene.zoom*(event.angleDelta.y>0?1.15:1/1.15)))
                                        scene.requestPaint()
                                    }
                                }
                                onPaint: {
                                    const ctx=getContext("2d")
                                    ctx.clearRect(0,0,width,height)
                                    const faces=[[0,2,6,4],[1,3,7,5],[0,1,5,4],[2,3,7,6],[0,1,3,2],[4,5,7,6]]
                                    const palette=["#265776","#61dcca","#a54f48","#ff9961","#524881","#a39df7"]
                                    const ca=Math.cos(az*Math.PI/180), sa=Math.sin(az*Math.PI/180)
                                    const ce=Math.cos(el*Math.PI/180), se=Math.sin(el*Math.PI/180)
                                    const scale=Math.min(width,height)*zoom
                                    const matrices=bindings.map(b=>solve(b))
                                    const camera=matrices[follow]
                                    const projectWorld=(x,y,z)=>{
                                        if (camera) {
                                            x-=camera[9]; y-=camera[10]; z-=camera[11]
                                            if (rotateWith) {
                                                const axis=k=>camera[k]*x+camera[k+3]*y+camera[k+6]*z
                                                const a=axis(0), b=axis(1), c=axis(2)
                                                x=a; y=b; z=c
                                            }
                                        }
                                        const d=sa*x+ca*y
                                        return [width/2+panX+scale*(ca*x-sa*y),height/2+panY-scale*(se*d+ce*z),ce*d-se*z]
                                    }
                                    // Reference floor grid (XY plane z=0) & XYZ world axes
                                    ctx.lineWidth = 1
                                    ctx.strokeStyle = Theme.withAlpha(Theme.grid, 0.85)
                                    for (let g = -4; g <= 4; ++g) {
                                        const v = g * 0.25
                                        const a1 = projectWorld(v, -1, 0), a2 = projectWorld(v, 1, 0)
                                        ctx.beginPath(); ctx.moveTo(a1[0], a1[1]); ctx.lineTo(a2[0], a2[1]); ctx.stroke()
                                        const b1 = projectWorld(-1, v, 0), b2 = projectWorld(1, v, 0)
                                        ctx.beginPath(); ctx.moveTo(b1[0], b1[1]); ctx.lineTo(b2[0], b2[1]); ctx.stroke()
                                    }
                                    const origin = projectWorld(0, 0, 0)
                                    const worldAxes = [
                                        {p: projectWorld(0.45, 0, 0), c: "#ff6b6b", t: "X"},
                                        {p: projectWorld(0, 0.45, 0), c: "#69db7c", t: "Y"},
                                        {p: projectWorld(0, 0, 0.45), c: "#74c0fc", t: "Z"}
                                    ]
                                    ctx.lineWidth = 1.6
                                    ctx.font = "11px sans-serif"
                                    for (const ax of worldAxes) {
                                        ctx.strokeStyle = ax.c; ctx.fillStyle = ax.c
                                        ctx.beginPath(); ctx.moveTo(origin[0], origin[1]); ctx.lineTo(ax.p[0], ax.p[1]); ctx.stroke()
                                        ctx.fillText(ax.t, ax.p[0] + 3, ax.p[1] + 3)
                                    }
                                    ctx.lineWidth = 1
                                    const pathPoints=[]
                                    const polygons=[]
                                    let count=0
                                    for (let j=0;j<bindings.length;j++) {
                                        const binding=bindings[j]
                                        const m=matrices[j]
                                        if (!m) continue
                                        const obj=binding.obj
                                        const axes=binding.pos.map((id,k)=>id>=0 ? id :
                                            binding.mode==="m4" ? binding.indices[3+4*k] : -1)
                                        if (axes.some(id=>id>=0)) {
                                            const seconds=Math.max(0.1,Math.min(60,Number(obj.trail || 1)))
                                            const span=Math.max(1e-12,root.recording.duration())
                                            const start=Math.max(-root.recording.start()/span,root.fraction-seconds/span)
                                            const samples=new Set()
                                            for (const id of axes) if (id>=0)
                                                for (const f of root.recording.trailSamples(id,start,root.fraction)) samples.add(f)
                                            const times=Array.from(samples).sort((a,b)=>a-b)
                                            let started=false
                                            ctx.beginPath()
                                            ctx.strokeStyle=obj.trail_color || palette[j%palette.length]
                                            ctx.lineWidth=1.5
                                            for (const f of times) {
                                                const v=axes.map(id=>id>=0 ? root.recording.at(id,f) : 0)
                                                if (!v.every(isFinite)) continue
                                                const pt=projectWorld(v[0],v[1],v[2])
                                                if (f>=0) pathPoints.push({x:pt[0],y:pt[1],f,t:root.recording.start()+span*f,v,index:j})
                                                if (!started) { ctx.moveTo(pt[0],pt[1]); started=true }
                                                else ctx.lineTo(pt[0],pt[1])
                                            }
                                            ctx.stroke()
                                            ctx.lineWidth=1
                                        }
                                        const size=Number(obj.size)||0.5
                                        const project=(a,b,c)=>{
                                            const x=m[0]*a+m[1]*b+m[2]*c+m[9]
                                            const y=m[3]*a+m[4]*b+m[5]*c+m[10]
                                            const z=m[6]*a+m[7]*b+m[8]*c+m[11]
                                            return projectWorld(x,y,z)
                                        }
                                        const emitFace=(points,color)=>{
                                            polygons.push({points,depth:points.reduce((sum,p)=>sum+p[2],0)/points.length,
                                                           color,solid:obj.fill!=="边框"})
                                        }
                                        if (obj.model==="文件") {
                                            const mesh=meshes[panel.index+"/"+j]
                                            if (!mesh?.faces) continue
                                            for (const face of mesh.faces) {
                                                const pts=face.map(p=>project(size*p[0],size*p[1],size*p[2]))
                                                const u=pts[1].map((v,i)=>v-pts[0][i])
                                                const v=pts[2].map((v,i)=>v-pts[0][i])
                                                const nx=(u[1]*v[2]-u[2]*v[1])*scale
                                                const ny=(u[2]*v[0]-u[0]*v[2])*scale
                                                const nz=u[0]*v[1]-u[1]*v[0]
                                                const norm=Math.sqrt(nx*nx+ny*ny+nz*nz)
                                                if (!norm) continue
                                                const light=0.42+0.58*Math.abs(nz)/norm
                                                emitFace(pts,Qt.darker(obj.color||"#81c6f5",1/light))
                                            }
                                        } else if (obj.model==="球") {
                                            const point=(a,b)=>project(size*0.5*Math.cos(a)*Math.cos(b),
                                                size*0.5*Math.cos(a)*Math.sin(b),size*0.5*Math.sin(a))
                                            const step=Math.PI/10
                                            for (let row=-5;row<5;row++) {
                                                const a=row*step
                                                for (let col=0;col<20;col++) {
                                                    const b=col*step
                                                    const pts=[point(a,b),point(a,b+step),point(a+step,b+step),point(a+step,b)]
                                                    const shade=0.65+0.35*Math.sin(a+step/2)
                                                    emitFace(pts,Qt.darker(obj.color||"#81c6f5",1/shade))
                                                }
                                            }
                                        } else if (obj.model!=="无") {
                                            const vertices=[]
                                            const h=size/2
                                            for (let i=0;i<8;i++)
                                                vertices.push(project(i&1?h:-h,i&2?h:-h,i&4?h:-h))
                                            faces.forEach((face,k)=>emitFace(face.map(i=>vertices[i]),obj.color||palette[k]))
                                        }
                                        ++count
                                    }
                                    points=pathPoints
                                    drawn=count
                                    polygons.sort((a,b)=>a.depth-b.depth)
                                    for (const poly of polygons) {
                                        ctx.beginPath()
                                        poly.points.forEach((p,j)=>{
                                            if (j) ctx.lineTo(p[0],p[1])
                                            else ctx.moveTo(p[0],p[1])
                                        })
                                        ctx.closePath()
                                        ctx.strokeStyle=poly.solid?"#102232":poly.color
                                        if (poly.solid) {ctx.fillStyle=poly.color;ctx.fill()}
                                        ctx.stroke()
                                    }
                                }
                            }
                            Rectangle {
                                visible: body.pose && !!scene.picked
                                width: 12; height: 12; radius: 6
                                x: (scene.picked?.x ?? 0)-6
                                y: (scene.picked?.y ?? 0)-6
                                color: "#c084fc"; border.color: "white"
                                Label {
                                    padding: 5
                                    background: Rectangle { color: "#e61a2332"; radius: 5 }
                                    color: "white"
                                    x: Math.max(-parent.x,Math.min(16,scene.width-parent.x-width))
                                    y: parent.y>height+6 ? -height-5 : 14
                                    text: scene.picked ? "对象 "+(scene.picked.index+1)+"   "+scene.picked.t.toFixed(3)+" s\nXYZ  "+scene.picked.v.map(v=>v.toFixed(3)).join("  ") : ""
                                }
                            }
                            Row {
                                visible: body.pose
                                anchors.bottom: parent.bottom
                                ComboBox {
                                    width: 126
                                    model: ["固定视角"].concat(scene.bindings.map((b,i)=>"跟随对象 "+(i+1)))
                                    currentIndex: scene.follow+1
                                    onActivated: i => { scene.follow=i-1; panel.storeCamera() }
                                }
                                CheckBox {
                                    enabled: scene.follow>=0
                                    checked: scene.rotateWith
                                    text: "跟随朝向"
                                    palette.windowText: "#acbdd5"
                                    onToggled: { scene.rotateWith=checked; panel.storeCamera() }
                                }
                            }
                            // Floating top-right "⚙ 波形" toggle & collapsible right frosted drawer (matches Python WaveView)
                            property bool waveDrawerOpen: false
                            PillButton {
                                visible: body.wave
                                anchors { top: parent.top; right: waveDrawer.visible ? waveDrawer.left : parent.right; topMargin: 8; rightMargin: 10 }
                                z: 20
                                compact: true
                                implicitHeight: 28
                                text: body.waveDrawerOpen ? "收起 ›" : "⚙ 波形"
                                onClicked: body.waveDrawerOpen = !body.waveDrawerOpen
                            }
                            Rectangle {
                                id: waveDrawer
                                visible: body.wave && body.waveDrawerOpen
                                anchors { top: parent.top; bottom: parent.bottom; right: parent.right; margins: 6 }
                                width: Math.min(248, body.width * 0.48)
                                z: 19
                                radius: 14
                                color: Theme.glassPopup
                                border.color: Theme.glassBorder
                                ScrollView {
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    clip: true
                                    contentWidth: availableWidth
                                    ColumnLayout {
                                        width: parent.width
                                        spacing: 8
                                        Label { text: "波形配置"; color: Theme.fg; font.bold: true; font.pixelSize: 13 }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "子图数量"; color: Theme.muted; font.pixelSize: 11 }
                                            Item { Layout.fillWidth: true }
                                            PillButton { compact: true; implicitHeight: 22; text: "−"; enabled: body.panes > 1; onClicked: body.changeCount(-1, body.panes - 1) }
                                            Label { text: String(body.panes); color: Theme.fg; font.bold: true }
                                            PillButton { compact: true; implicitHeight: 22; text: "+"; enabled: body.panes < 4; onClicked: body.changeCount(1, 0) }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "线型"; color: Theme.muted; font.pixelSize: 11 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["折线", "阶跃", "散点"]
                                                currentIndex: Math.max(0, model.indexOf(body.style))
                                                onActivated: i => { panel.renderStyle = model[i]; stage.dirty = true }
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "纵轴"; color: Theme.muted; font.pixelSize: 11 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["当前Y", "全局Y"]
                                                currentIndex: body.yMode === "全局Y" ? 1 : 0
                                                onActivated: i => body.editAxis({yscale_mode: model[i]})
                                            }
                                        }
                                        ThemedCheckBox {
                                            text: "全通道归一化 (0–1)"
                                            checked: body.normalizeAll
                                            onToggled: body.editAxis({force_normalize: checked})
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            PillButton {
                                                Layout.fillWidth: true; compact: true
                                                text: timeline.marks.length >= 2 ? "清除 A/B" : "A/B 标尺"
                                                onClicked: timeline.marks = timeline.marks.length >= 2 ? [] : [timeline.timeAt(0.25), timeline.timeAt(0.75)]
                                            }
                                            PillButton { compact: true; text: "重置"; onClicked: { timeline.reset(); panel.storeWave() } }
                                        }
                                        RowLayout {
                                            visible: stats.visible
                                            Layout.fillWidth: true
                                            spacing: 6
                                            PillButton { Layout.fillWidth: true; compact: true; variant: "primary"; text: "区间 FFT"; onClicked: fft.open() }
                                            PillButton { Layout.fillWidth: true; compact: true; variant: "primary"; text: "曲线拟合"; onClicked: fitDialog.open() }
                                        }
                                        Rectangle { Layout.fillWidth: true; height: 1; color: Theme.glassBorder }
                                        Label { text: "窗口观测通道"; color: Theme.muted; font.pixelSize: 11 }
                                        Repeater {
                                            model: body.wave ? body.available : []
                                            ThemedCheckBox {
                                                required property string modelData
                                                text: modelData
                                                checked: body.groups.includes(modelData)
                                                onToggled: {
                                                    const cur = body.selected.slice()
                                                    const next = checked ? cur.concat([modelData]) : cur.filter(n => n !== modelData)
                                                    body.configure(body.panes, next, (n, i, p) => p)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Label {
                                anchors.centerIn: parent
                                width: parent.width
                                wrapMode: Text.WrapAnywhere
                                horizontalAlignment: Text.AlignHCenter
                                textFormat: Text.PlainText
                                visible: (body.pose && (!scene.drawn || scene.meshError.length > 0)) || (body.wave && !body.bound.length)
                                text: body.wave ? "按 Ctrl+K 添加变量，或点击右上角 ⚙ 波形 添加本窗口观测变量" : scene.meshError || "等待有效姿态或位移数据"
                                color: Theme.muted
                            }
                        }
                        // 8-way edge & corner resize handles for floating sub-windows (matches Python WorkspaceSubWindow)
                        Repeater {
                            model: panel.zone ? [] : [
                                {e:"r",  cur:Qt.SizeHorCursor,  rx:1, ry:0, rw:0, rh:1},
                                {e:"l",  cur:Qt.SizeHorCursor,  rx:0, ry:0, rw:0, rh:1},
                                {e:"b",  cur:Qt.SizeVerCursor,  rx:0, ry:1, rw:1, rh:0},
                                {e:"t",  cur:Qt.SizeVerCursor,  rx:0, ry:0, rw:1, rh:0},
                                {e:"br", cur:Qt.SizeFDiagCursor,rx:1, ry:1, rw:0, rh:0},
                                {e:"bl", cur:Qt.SizeBDiagCursor,rx:0, ry:1, rw:0, rh:0},
                                {e:"tr", cur:Qt.SizeBDiagCursor,rx:1, ry:0, rw:0, rh:0},
                                {e:"tl", cur:Qt.SizeFDiagCursor,rx:0, ry:0, rw:0, rh:0}
                            ]
                            MouseArea {
                                required property var modelData
                                readonly property int edgePx: 7
                                readonly property int cornerPx: 14
                                x: modelData.e.includes("r") ? (panel.width - (modelData.e.length === 2 ? cornerPx : edgePx))
                                 : (modelData.rw ? cornerPx : 0)
                                y: modelData.e.includes("b") ? (panel.height - (modelData.e.length === 2 ? cornerPx : edgePx))
                                 : (modelData.rh ? cornerPx : 0)
                                width: modelData.rw ? Math.max(0, panel.width - cornerPx * 2) : (modelData.e.length === 2 ? cornerPx : edgePx)
                                height: modelData.rh ? Math.max(0, panel.height - cornerPx * 2) : (modelData.e.length === 2 ? cornerPx : edgePx)
                                z: 25
                                cursorShape: modelData.cur
                                property var startRect: [0, 0, 0, 0]
                                property point startStagePt
                                onPressed: event => {
                                    stage.activate(panel.index)
                                    startRect = [panel.x, panel.y, panel.width, panel.height]
                                    startStagePt = mapToItem(stage, event.x, event.y)
                                }
                                onPositionChanged: event => {
                                    if (!pressed) return
                                    const p = mapToItem(stage, event.x, event.y)
                                    const dx = p.x - startStagePt.x
                                    const dy = p.y - startStagePt.y
                                    let nx = startRect[0], ny = startRect[1], nw = startRect[2], nh = startRect[3]
                                    if (modelData.e.includes("r")) nw = Math.max(260, Math.min(stage.width - nx, startRect[2] + dx))
                                    if (modelData.e.includes("b")) nh = Math.max(200, Math.min(stage.height - ny, startRect[3] + dy))
                                    if (modelData.e.includes("l")) {
                                        const clampedX = Math.max(0, Math.min(startRect[0] + startRect[2] - 260, startRect[0] + dx))
                                        nw = startRect[0] + startRect[2] - clampedX
                                        nx = clampedX
                                    }
                                    if (modelData.e.includes("t")) {
                                        const clampedY = Math.max(0, Math.min(startRect[1] + startRect[3] - 200, startRect[1] + dy))
                                        nh = startRect[1] + startRect[3] - clampedY
                                        ny = clampedY
                                    }
                                    panel.saved = [nx, ny, nw, nh]
                                }
                            }
                        }
                    }
                }
                TopSnapBar {
                    id: topSnapBar
                    x: Math.floor((stage.width - width) / 2)
                    y: 8
                    z: 60
                }
                Rectangle {
                    visible: !!stage.preview
                    readonly property rect area: stage.rect(stage.preview,[0,0,0,0])
                    x: area.x; y: area.y; width: area.width; height: area.height
                    z: 3; radius: Theme.radiusMd; color: Theme.withAlpha(Theme.primary, 0.24); border.color: Theme.primary; border.width: 2
                }
                HudCapsule {
                    id: hudCapsule
                    visible: root.showHudCapsule && stage.width > 340
                    z: 50
                    watches: root.watches
                    symbols: root.liveSymbols
                    live: root.live
                    hardwareConnected: root.recording.isHardware()
                    tick: root.tick
                    formats: root.formats
                    typeFormatter: w => root.typeLabel(w)
                    valueFormatter: w => {
                        const ids = root.channelIds(w)
                        const samples = ids.map(i => i < 0 ? NaN : root.recording.at(i, root.fraction))
                        return root.valueText(w, samples, true)
                    }
                    onOpenSymbolPalette: symbolPalette.open()
                    onOpenManualWatch: manualWatchDialog.open()
                    onOpenHistoryRequested: historyDialog.open()
                    onWriteRequested: (w, newText) => {
                        const addr = typeof w.addr === "number" ? w.addr : parseInt(String(w.addr || "0"), 16)
                        const err = root.recording.writeVariable(addr, String(w.dtype || "u32"), Number(w.bit_offset || 0), Number(w.bit_size || 0), newText)
                        root.notice = err ? ("写入失败 · " + err) : ("已写入 " + (w.watch_name || w.name) + " = " + newText)
                    }
                    onWatchColorPicked: (w, hex) => {
                        root.watches = root.watches.map(x => (x.watch_name || x.name) === (w.watch_name || w.name)
                            ? Object.assign({}, x, {color: hex}) : x)
                    }
                    onVisibilityToggled: w => {
                        root.watches = root.watches.map(x => (x.watch_name || x.name) === (w.watch_name || w.name)
                            ? Object.assign({}, x, {visible: x.visible === false}) : x)
                    }
                    onFormatChanged: (w, fmt) => {
                        root.watches = root.watches.map(x => (x.watch_name || x.name) === (w.watch_name || w.name)
                            ? Object.assign({}, x, {fmt: fmt, editedDisplayFormat: fmt}) : x)
                    }
                    onSubplotAssigned: (w, paneIdx) => {
                        for (let i = 0; i < panels.count; ++i) {
                            const p = panels.itemAt(i)
                            if (p && !stage.closed.includes(i) && root.allWindows[i]?.kind === "wave") {
                                root.notice = "请右键波形子图或打开右上角 ⚙ 波形 分配到图 " + (paneIdx + 1)
                                break
                            }
                        }
                    }
                    onNormalizeToggled: w => {
                        root.notice = "可在波形右上角 ⚙ 波形 或右键菜单切换归一化"
                    }
                    onBindPoseRequested: (slot, w) => {
                        let idx = root.allWindows.findIndex((win, i) => win.kind === "pose" && !stage.closed.includes(i))
                        if (idx < 0) {
                            poseDialog.begin(null)
                            root.notice = "已打开 3D 对象配置，请选择 " + (w.watch_name || w.name)
                        } else {
                            stage.activate(idx)
                            poseDialog.begin(panels.itemAt(idx))
                            root.notice = "请在 3D 对象配置中绑定 " + (w.watch_name || w.name) + " (" + slot + ")"
                        }
                    }
                    onChildWatchAdded: symRow => {
                        const dt = ["u8","i8","u16","i16","u32","i32","f32","f64"].includes(symRow.dtype) ? symRow.dtype : "u32"
                        root.addWatch(symRow, dt)
                    }
                    onJumpMemoryRequested: w => {
                        const addr = typeof w.addr === "number" ? w.addr : parseInt(String(w.addr || "0"), 16)
                        if (isFinite(addr)) stage.addMem(addr)
                    }
                    onSourceRequested: w => root.showSource(w)
                    onRemoveRequested: w => root.removeWatchEntry(w)
                    onClearPlotsRequested: {
                        root.recording.clearSamples()
                        ++root.tick
                        root.notice = "已清空采样历史"
                    }
                    onImportCsvRequested: targetPopover.open()
                    onExportCsvRequested: {
                        if (root.live && root.recording.isLive()) recordBtn.clicked()
                        else historyDialog.open()
                    }
                    onPositionCommitted: (hx, hy, col) => {
                        root.recording.saveUiConfig(JSON.stringify({hud_x: hx, hud_y: hy, hud_collapsed: col}))
                    }
                }
            }
        }
        ListView {
            visible: tabs.currentIndex !== 2
            id: list
            Layout.fillHeight: true
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            Layout.topMargin: 6
            Layout.bottomMargin: 6
            spacing: 4
            clip: true
            model: root.filtered
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                id: watchRow
                property alias formatBox: formatSelector
                readonly property bool monitoring: tabs.currentIndex===0 && root.live
                readonly property var ids: monitoring ? root.channelIds(modelData) : []
                readonly property var samples: {
                    if (!monitoring || !list.visible) return []
                    const frame = root.tick
                    return ids.map(i => i<0 ? NaN : root.recording.at(i,root.fraction))
                }
                readonly property string displayValue: root.valueText(modelData,samples,true)
                width: list.width
                height: 44
                radius: Theme.radiusSm
                color: index % 2 ? Theme.withAlpha(Theme.headBg, 0.72) : Theme.withAlpha(Theme.entryBg, 0.56)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 14
                    spacing: 8
                    Label {
                        text: (modelData.missingDecl ? "[声明失效] " : modelData.ambiguous ? "[重名] " : "") + (modelData.binding==="STB_LOCAL" ? "[静态] " : "") +
                              (modelData.watch_name || modelData.name || modelData.title || modelData.win_id || "—")
                        HoverHandler { id: symbolHover }
                        ToolTip.visible: symbolHover.hovered && (!!modelData.decl_file || !!modelData.ambiguous)
                        ToolTip.text: (modelData.ambiguous ? "同名符号无法唯一绑定" : "") +
                                      (modelData.decl_file && !modelData.ambiguous ? modelData.decl_file+":"+modelData.decl_line : "")
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        color: modelData.color || Theme.fg
                        textFormat: Text.PlainText
                    }
                    Label {
                        visible: watchRow.monitoring
                        Layout.preferredWidth: Math.min(275,list.width*0.28)
                        text: watchRow.displayValue
                        textFormat: Text.PlainText
                        font.family: "monospace"
                        color: Theme.warn
                        elide: Text.ElideRight
                        HoverHandler { id: valueHover }
                        ToolTip.visible: valueHover.hovered
                        ToolTip.text: valueHover.hovered ? root.valueText(modelData,watchRow.samples,false) : ""
                    }
                    PillButton {
                        visible: tabs.currentIndex === 0 && root.recording.isHardware() && writeUnlockBox.checked &&
                                 !modelData.is_struct && Number(modelData.count || 1) === 1
                        compact: true
                        variant: "danger"
                        text: "写入"
                        onClicked: {
                            writeVarDialog.targetWatch = modelData
                            writeVarValue.text = watchRow.displayValue
                            writeVarDialog.open()
                        }
                    }
                    PillButton {
                        visible: !!modelData.decl_file && modelData.decl_line > 0 && !modelData.missingDecl
                        compact: true
                        variant: "ghost"
                        text: "源码"
                        onClicked: root.showSource(modelData)
                    }
                    ThemedComboBox {
                        id: formatSelector
                        visible: tabs.currentIndex===0
                        Layout.preferredWidth: 92
                        model: root.formats.includes(modelData.fmt || "auto") ? root.formats : root.formats.concat([modelData.fmt])
                        currentIndex: model.indexOf(modelData.fmt || "auto")
                        onActivated: {
                            const fmt = model[currentIndex]
                            root.watches = root.watches.map(w => w.ref[0]===modelData.ref[0] && w.ref[1]===modelData.ref[1] ? Object.assign({},w,{fmt:fmt,editedDisplayFormat:fmt}) : w)
                        }
                    }
                    Label {
                        visible: !watchRow.monitoring || list.width>750
                        Layout.preferredWidth: 112
                        font.family: "monospace"
                        font.pixelSize: 12
                        textFormat: Text.PlainText
                        color: modelData.currentAddress ? Theme.warn : Theme.muted
                        ToolTip.visible: addressHover.hovered && !!modelData.currentAddress
                        ToolTip.text: "当前 ELF 地址 " + (modelData.currentAddress || "")
                        HoverHandler { id: addressHover }
                        text: typeof modelData.addr === "number" ? "0x" + modelData.addr.toString(16).toUpperCase() : modelData.addr || modelData.snap_zone || ""
                    }
                    Label {
                        Layout.preferredWidth: 72
                        color: Theme.accent
                        textFormat: Text.PlainText
                        text: root.typeLabel(modelData)
                    }
                    Label {
                        visible: !watchRow.monitoring
                        Layout.preferredWidth: 68
                        color: Theme.muted
                        textFormat: Text.PlainText
                        text: modelData.size === undefined ? "" : modelData.size + " B"
                    }
                    ThemedComboBox {
                        id: kind
                        currentIndex: Math.max(0, model.indexOf(modelData.dtype))
                        visible: tabs.currentIndex === 1
                        Layout.preferredWidth: 83
                        model: Number(modelData.bit_size || 0) > 0
                            ? [modelData.dtype].filter(t => ["u8","i8","u16","i16","u32","i32"].includes(t))
                            : ["u8","i8","u16","i16","u32","i32","f32","f64"].filter(t =>
                               modelData.size > 0 && modelData.size <= 65536 &&
                               modelData.size % (Number(t.slice(1))/8) === 0)
                    }
                    PillButton {
                        visible: tabs.currentIndex !== 2
                        compact: true
                        readonly property bool watched: root.watches.some(w => w.name === (modelData.watch_name || modelData.name))
                        variant: tabs.currentIndex === 0 ? "danger" : (watched ? "tonal" : "primary")
                        text: tabs.currentIndex === 0 ? "移除" : watched ? "已监视" : "添加"
                        enabled: tabs.currentIndex === 0 || (!modelData.ambiguous && !watched && kind.count > 0)
                        onClicked: {
                            if (tabs.currentIndex === 0) {
                                root.watches = root.watches.filter(w => w.ref[0]!==modelData.ref[0] || w.ref[1]!==modelData.ref[1])
                                root.notice = "已移除监视项"
                            } else root.addWatch(modelData, kind.currentText)
                        }
                    }
                }
            }
            Label { anchors.centerIn: parent; visible: !list.count; color: Theme.muted; text: "暂无匹配项" }
        }

        // 2.5 Time Machine historical review / replay scrubber bar
        Rectangle {
            visible: root.browsing
            Layout.fillWidth: true
            implicitHeight: 38
            color: Theme.withAlpha(Theme.statusBg, 0.94)
            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.glassBorder }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 8
                PillButton {
                    visible: root.reviewing
                    compact: true
                    variant: "primary"
                    text: root.collecting ? "返回实时" : "回到末尾"
                    onClicked: root.followLatest()
                }
                Label {
                    visible: root.reviewing
                    text: root.reviewTime<=root.archiveEnd && root.archiveEnd>0 ? "历史回看 · 归档估算" : "历史回看"
                    color: Theme.accent
                    font.pixelSize: 12
                }
                PillButton {
                    compact: true
                    text: root.playing ? "暂停" : "播放"
                    onClicked: {
                        if (root.fraction >= 1) root.seekTime(root.recording.start())
                        root.previousTime = Date.now()
                        root.playing = !root.playing
                    }
                }
                Slider {
                    Layout.fillWidth: true
                    value: root.fraction
                    onMoved: root.seekTime(root.recording.start()+value*root.recording.duration())
                }
            }
        }

        // 3. Animated collapsible bottom log drawer (matches Python log_drawer)
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: root.logDrawerOpen ? 140 : 0
            visible: Layout.preferredHeight > 0
            clip: true
            color: Theme.withAlpha(Theme.winBg, 0.96)
            Behavior on Layout.preferredHeight { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.glassBorder }
            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 8
                spacing: 4
                RowLayout {
                    Layout.fillWidth: true
                    Label { text: "日志"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                    Item { Layout.fillWidth: true }
                    PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "清空"; onClicked: root.logEntries = [] }
                    PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "收起"; onClicked: root.logDrawerOpen = false }
                }
                ScrollView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    TextArea {
                        readOnly: true
                        font.family: "monospace"
                        font.pixelSize: 11
                        color: Theme.fg
                        background: null
                        text: root.logEntries.join("\n")
                    }
                }
            }
        }

        // 4. Slim 26px bottom status bar (matches Python status bar: "● 就绪 ... FPS · Hz  日志 ▲")
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 26
            color: Theme.statusBg
            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.withAlpha(Theme.border, 0.45) }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 10
                spacing: 8
                Rectangle {
                    width: 7; height: 7; radius: 4
                    color: root.failure ? Theme.danger
                         : root.data.warning ? Theme.warn
                         : root.collecting ? Theme.ok : Theme.muted
                }
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    textFormat: Text.PlainText
                    font.pixelSize: 11
                    color: root.failure ? Theme.danger : root.data.warning ? Theme.warn : Theme.muted
                    text: root.failure || root.notice || root.data.warning || (root.live ? (root.collecting ? "采集中" : "已停止") : "就绪")
                }
                Label {
                    font.family: "monospace"
                    font.pixelSize: 11
                    color: Theme.muted
                    text: {
                        const _t = root.tick
                        if (!root.live) return "0 Hz"
                        const prefix = root.replay ? "回放 " : root.channels[0].startsWith("[模拟]") ? "模拟 " : "SWD "
                        return prefix + Math.round(root.recording.rate()) + " Hz · " +
                            (root.recording.start() + root.recording.duration() * root.fraction).toFixed(3) + " s"
                    }
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 22
                    text: root.logDrawerOpen ? "日志 ▾" : "日志 ▴"
                    onClicked: root.logDrawerOpen = !root.logDrawerOpen
                }
            }
        }
    }
}
