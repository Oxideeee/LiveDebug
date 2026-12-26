import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    required property QtObject recording
    required property bool smokeMode
    required property list<string> channels
    property var dynamicChannels: null
    readonly property var activeChannels: dynamicChannels !== null ? dynamicChannels : Array.from(channels)
    property bool inPlaceConnected: false
    property bool cliDisconnected: false
    property int channelEpoch: 0
    readonly property var names: activeChannels.map(n => n.replace(/^\[模拟\] /,""))
    readonly property var magnitudes: { const _e = channelEpoch; const _c = activeChannels.length; return Array.from(recording.magnitudeNames()) }
    readonly property var waveNames: names.concat(magnitudes)
    readonly property real archiveEnd: { const frame = slowTick; return recording.archiveEnd() }
    readonly property bool cliLiveSession: !inPlaceConnected && !cliDisconnected && channels.length > 0 && recording.isLive()
    readonly property bool connected: inPlaceConnected || cliLiveSession
    readonly property bool replay: !inPlaceConnected && !cliDisconnected && channels.length > 0 && !recording.isLive()
    readonly property bool live: connected || replay || aiVisible
    readonly property bool isHardware: (inPlaceConnected && targetProbe !== "mock") || (cliLiveSession && recording.isHardware())
    property bool collecting: cliLiveSession
    property bool playing: false
    property bool tmBarVisible: replay
    property real replaySpeed: 1.0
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
            tmBarVisible=true
            stage.revealCursor()
        } else {
            reviewTime=Math.max(start,Math.min(start+span,t))
            tmBarVisible=true
            syncReview()
        }
    }
    function togglePlayback() {
        if (!playing && (!browsing || fraction >= 0.9999)) seekTime(recording.start())
        previousTime = Date.now()
        playing = !playing
    }
    function stepReplaySample(dir) {
        const start=recording.start(), span=recording.duration()
        if (span<=0.001) return
        const hz=Math.max(10, recording.rate() || 200)
        const step=Math.max(1.0/hz, span/2500.0)
        const cur=browsing ? (start+span*fraction) : (start+span)
        seekTime(cur+dir*step)
    }
    function followLatest() {
        playing=false
        reviewTime=-1
        fraction=1
        stage.revealCursor()
    }
    function exitTimeMachine(hideBar) {
        followLatest()
        if (hideBar) tmBarVisible=false
    }
    function advance(now) {
        const elapsed=Math.max(0,now-previousTime)/1000 * replaySpeed
        previousTime=now
        if (reviewing) {
            reviewTime+=elapsed
            syncReview()
            if (fraction>=1) playing=false
        } else {
            fraction=Math.min(1,fraction+elapsed/Math.max(1e-12,recording.duration()))
            if (fraction>=1) playing=false
        }
    }
    function fmtDtInterval(dt) {
        if (!isFinite(dt)) return ["—", "—"]
        const sign = dt >= 0 ? "+" : "−"
        const a = Math.abs(dt)
        const dtStr = a < 1e-3 ? (sign + (a * 1e6).toFixed(1) + " µs")
                    : a < 1.0 ? (sign + (a * 1e3).toFixed(2) + " ms")
                    : (sign + a.toFixed(4) + " s")
        if (a <= 1e-9) return [dtStr, "∞ Hz"]
        const f = 1.0 / a
        const fStr = f >= 1e6 ? ((f / 1e6).toFixed(3) + " MHz")
                   : f >= 1e3 ? ((f / 1e3).toFixed(3) + " kHz")
                   : f >= 100 ? (f.toFixed(1) + " Hz")
                   : f >= 10 ? (f.toFixed(2) + " Hz")
                   : (f.toFixed(3) + " Hz")
        return [dtStr, fStr]
    }
    Timer {
        interval: 16
        repeat: true
        running: root.playing
        onTriggered: root.advance(Date.now())
    }
    property int tick: 0
    property int slowTick: 0
    property int statusTick: 0
    property real fraction: replay ? 0 : 1
    property string failure: ""
    function bumpAllTicks() {
        ++root.tick
        ++root.slowTick
        ++root.statusTick
    }
    Timer {
        // Cap live UI paint timer at monitor-friendly 60 Hz (16 ms) while pump() drains up to 16k frames/tick.
        interval: Math.max(16, Math.min(1000, Math.round(1000 / Math.max(1, Math.min(60, Number(Theme.config.wave_max_hz || 60))))))
        repeat: true
        running: root.collecting
        onTriggered: {
            root.failure = root.recording.pump()
            if (root.failure) root.collecting = false
            ++root.tick
            if ((root.tick % 4) === 0) ++root.slowTick
            if ((root.tick % 12) === 0) ++root.statusTick
            ++root.frameCounter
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
    property string targetProbe: {
        const id = data.monitorMode ? data.monitorMode.split(":")[0] : profile.target?.mock ? "mock" : profile.target?.probe || "jlink"
        return ({"demo":"mock", "cmsis_dap":"cmsis-dap", "gdb_server":"gdb", "probe_rs":"probe-rs"})[id] || id
    }
    property string targetSerial: data.monitorMode?.includes(":")
        ? data.monitorMode.slice(data.monitorMode.indexOf(":") + 1)
        : String(profile.target?.probe_serial || profile.target?.probe_target || "")
    property int targetSpeedKhz: 4000
    property real targetPollMs: 0.5
    property bool adaptivePollPace: true
    property string lastElfSig: ""
    property bool autoReloadElf: profile.target?.auto_reload_elf !== false
    property int uiFps: 11
    property int frameCounter: 0
    property int unreadLogs: 0
    Timer {
        interval: 1000
        repeat: true
        running: true
        onTriggered: {
            root.uiFps = Math.max(1, root.frameCounter)
            root.frameCounter = 0
        }
    }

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
        if (!root.connected) return
        const res = root.recording.updateLiveWatches(buildLiveProjectJson())
        if (res.ok) {
            root.dynamicChannels = Array.from(res.channels || [])
            ++root.channelEpoch
            root.bumpAllTicks()
        } else if (res.error) {
            root.notify("更新监视列表失败 · " + res.error)
        }
    }
    function targetMode() {
        if (targetProbe === "mock") return "demo"
        const address = targetSerial.trim() || (targetProbe === "gdb" ? "127.0.0.1:3333" : "")
        return targetProbe + ":" + address
    }
    function connectInPlaceNow(autoRun, resetAfter) {
        const mode = targetMode()
        root.recording.setRetention(
            Number(Theme.config.exact_cache_s || 300),
            !!Theme.config.archive_compress
        )
        root.recording.setPreferHss(Theme.config.prefer_hss !== false)
        if (root.connected) stopAiControl()
        appendLog("连接探针 · " + targetDevice + " · " + targetProbe + " · " + targetSpeedKhz + " kHz")
        const res = root.recording.connectInPlace(
            mode,
            buildLiveProjectJson(),
            root.targetSpeedKhz,
            root.targetPollMs,
            root.adaptivePollPace,
            !!autoRun
        )
        if (!res.ok) {
            root.notify("连接失败 · " + (res.error || "未知错误"))
            if (targetProbe === "jlink" && !targetSerial.trim()) targetPopover.open()
            return false
        }
        aiVisible=false
        topbarRow.hardwarePaused = false
        root.cliDisconnected = false
        root.inPlaceConnected = true
        root.dynamicChannels = Array.from(res.channels || [])
        root.collecting = !!autoRun
        root.failure = ""
        root.followLatest()
        ++root.channelEpoch
        root.bumpAllTicks()
        connectionCheck.mode = mode
        connectionCheck.resetAfter = resetAfter
        return finishAttach()
    }
    Timer {
        id: connectionCheck
        property string mode
        property bool resetAfter
        interval: 50
        onTriggered: root.finishAttach()
    }
    function finishAttach() {
        const status = recording.probeStartup()
        if (status === "pending") {
            root.notice = "正在连接探针…"
            connectionCheck.restart()
            return true
        }
        if (status) {
            disconnectInPlaceNow()
            root.notify("连接失败 · " + status)
            return false
        }
        const mode = connectionCheck.mode
        const resetAfter = connectionCheck.resetAfter
        if (resetAfter && mode !== "demo") {
            const rerr = root.recording.resetTarget(false)
            if (rerr) root.appendLog("复位提示: " + rerr, "warn")
        }
        const tag = mode === "demo" ? "Mock" : (resetAfter ? "Reset" : "Attach") + (recording.hssActive() ? " · HSS" : " · SWD")
        root.notify("已连接 · " + tag + (root.collecting ? "" : "（点击 ▶ 运行 开始采集）"))
        return true
    }
    function disconnectInPlaceNow() {
        connectionCheck.stop()
        stopAiControl()
        aiHasChannels=false
        aiVisible=false
        root.recording.disconnectInPlace()
        topbarRow.hardwarePaused = false
        root.collecting = false
        root.playing = false
        root.tmBarVisible = false
        root.reviewTime = -1
        root.fraction = 1
        root.dynamicChannels = []
        root.failure = ""
        root.inPlaceConnected = false
        root.cliDisconnected = true
        ++root.channelEpoch
        root.bumpAllTicks()
        root.notify("已断开")
    }
    function loadElfOnly(path) {
        if (!path) return false
        const parsed = JSON.parse(root.recording.loadProjectInPlace(path))
        if (parsed.error) {
            root.notify("加载 ELF 失败 · " + parsed.error)
            return false
        }
        stopAiControl()
        const nextElf = parsed.profile?.target?.elf || path
        if (nextElf !== root.targetElf) {
            hudVarNames = []
            aiVarNames = []
            pruneWatches(false)
        }
        root.targetElf = nextElf
        root.liveSymbols = parsed.symbols || []
        // Remap existing watches to current ELF addresses without touching open desktop windows!
        root.watches = root.watches.map(w => {
            if (w.manual) return w
            const key = w.elf_declaration
            const matches = root.liveSymbols.filter(s => key
                ? s.declaration?.file === key.file && s.declaration?.line === key.line && s.declaration?.symbol === key.symbol
                : (s.watch_name || s.name) === (w.watch_name || w.name))
            const m = matches.length === 1 ? matches[0] : null
            if (!m) return w
            return Object.assign({}, w, {
                addr: m.addr,
                size: m.size ?? w.size,
                is_struct: !!w.is_struct || m.dtype === "struct" || m.dtype === "union",
                enum_map: m.enum_map || w.enum_map,
                bit_offset: m.bit_offset ?? w.bit_offset,
                bit_size: m.bit_size ?? w.bit_size ?? 0,
                decl_file: m.decl_file || w.decl_file,
                decl_line: m.decl_line || w.decl_line
            })
        })
        if (root.inPlaceConnected) root.syncLiveWatches()
        root.notify("已载入 ELF " + path.split(/[\\/]/).pop() + " (" + root.liveSymbols.length + " 符号)")
        return true
    }
    function loadFileInPlace(path) {
        if (!path) return false
        if (!/\.livedebug$/i.test(path)) return root.loadElfOnly(path)
        const parsed = JSON.parse(root.recording.loadProjectInPlace(path))
        if (parsed.error) {
            root.notify("加载失败 · " + parsed.error)
            return false
        }
        if (root.connected || aiHasChannels) disconnectInPlaceNow()
        root.docOverride = parsed
        root.liveSymbols = parsed.symbols || []
        root.targetElf = parsed.profile?.target?.elf || ""
        root.targetDevice = parsed.profile?.target?.device || "STM32F407IG"
        root.watches = (parsed.profile?.watch || []).map((w, i) => Object.assign({}, w, {
            is_struct: !!w.is_struct || w.dtype === "struct" || w.dtype === "union" || w.dtype === "array",
            ref: [i, ""],
            editedDisplayFormat: null
        }))
        root.hudVarNames = initialHud(parsed.profile)
        root.aiVarNames = parsed.profile.ai_vars || []
        root.extraWindows = []
        stage.closed = []
        panelRows.clear()
        const wins = parsed.profile?.windows || []
        for (let i = 0; i < wins.length; ++i) panelRows.append({slot: i})
        stage.reloadMeshes()
        if (wins.length > 0) stage.activate(0)
        if (root.hudVarNames.length > 0) hudCapsule.collapsed = false
        root.notify("已载入工程 " + path.split(/[\\/]/).pop() + " (" + root.liveSymbols.length + " 符号)")
        return true
    }
    function reloadElfNow() {
        const res = JSON.parse(root.recording.reloadSymbols(root.buildLiveProjectJson()))
        if (res.error) {
            root.notify("ELF 重载失败 · " + res.error)
            return false
        }
        stopAiControl()
        liveSymbols = res.symbols || []
        watches = watches.map(w => {
            if (w.manual) return w
            const key = w.elf_declaration
            const matches = liveSymbols.filter(s => key ? s.declaration?.file===key.file &&
                s.declaration?.line===key.line && s.declaration?.symbol===key.symbol : (s.watch_name || s.name)===w.name)
            const match = matches.length===1 ? matches[0] : null
            const changed = match && !match.ambiguous && !match.is_dynamic_ptr && Number(match.addr) !== Number(w.addr)
            return Object.assign({}, w, {
                addr: changed ? match.addr : w.addr,
                currentAddress: changed ? match.addr : "",
                ambiguous: matches.length>1,
                missingDecl: !!key && !matches.length,
                enum_map: match?.enum_map || w.enum_map,
                bit_offset: match?.bit_offset ?? w.bit_offset,
                bit_size: match?.bit_size ?? w.bit_size ?? 0
            })
        })
        if (root.inPlaceConnected) root.syncLiveWatches()
        root.notify("ELF 已热重载 (" + liveSymbols.length + " 符号)")
        return true
    }
    Timer {
        interval: 1500
        repeat: true
        running: root.autoReloadElf && !!(root.targetElf || "").trim()
        onTriggered: {
            const sig = root.recording.elfSignature(root.projectSource, root.targetElf || "")
            if (!sig) return
            if (!root.lastElfSig) { root.lastElfSig = sig; return }
            if (sig !== root.lastElfSig) {
                root.lastElfSig = sig
                root.reloadElfNow()
            }
        }
    }
    property var watches: profile.watch.map((w,i) => projectWatch(w,i))
    function projectWatch(w,i) {
        const key=w.elf_declaration
        const matches=data.symbols.filter(s=>key ? s.declaration?.file===key.file &&
            s.declaration?.line===key.line && s.declaration?.symbol===key.symbol : s.name===w.name)
        const match=matches.length===1 ? matches[0] : null
        const changed = match && !match.ambiguous && !w.manual && !w.is_dynamic_ptr && Number(match.addr) !== Number(w.addr)
        return Object.assign({}, w, {ref: [i,""], editedDisplayFormat:null, binding:match?.binding, ambiguous:matches.length>1, missingDecl:!!key && !matches.length, decl_file:match?.decl_file || key?.file, decl_line:match?.decl_line || key?.line, currentAddress: changed ? match.addr : "", enum_map: w.enum_map || match?.enum_map, bit_offset: w.bit_offset ?? match?.bit_offset, bit_size: w.bit_size ?? match?.bit_size ?? 0})
    }
    function watchName(w) { return w.watch_name || w.name }
    function virtualName(n) { return /^(ai|nn|shadow)\./.test(n) }
    function initialHud(doc) {
        return doc.hud_vars ?? doc.watch.map(w => watchName(w)).filter(n => !virtualName(n))
    }
    property var hudVarNames: initialHud(profile)
    property var aiVarNames: profile.ai_vars || []
    readonly property var virtualRows: names.filter(n => virtualName(n)).map((n,i) =>
        ({name:n, dtype:"f32", count:1, virtual:true, color:lineColors[i % lineColors.length]}))
    function arrayOwner(n) {
        const m = /^(.*)\[(\d+)\]$/.exec(n)
        return m && watches.find(w => watchName(w) === m[1] && w.count > 1 && Number(m[2]) < w.count && !w.is_struct)
    }
    function rowsFor(list) {
        return list.map(n => {
            const exact = watches.find(w => watchName(w) === n)
            if (exact) return exact
            const parent = arrayOwner(n)
            if (!parent) return null
            const offset = Number(n.slice(n.lastIndexOf("[")+1,-1)) * parent.size / parent.count
            return Object.assign({},parent,{name:n,watch_name:n,count:1,size:parent.size/parent.count,addr:Number(parent.addr)+offset})
        }).filter(Boolean)
    }
    readonly property var hudRows: rowsFor(hudVarNames)
    readonly property var aiRows: rowsFor(aiVarNames).concat(virtualRows)
    readonly property var poseKeys: ["q","qw","qx","qy","qz","e","roll","yaw","pitch","r9","m4","px","py","pz"]
    function pruneWatches(sync = true, restore = false) {
        const used = new Set(hudVarNames.concat(aiVarNames))
        for (let i=0; i<panels.count; ++i) {
            if (!stage.closed.includes(i)) panels.itemAt(i)?.bindingsList().forEach(n => used.add(n))
        }
        // Restoring the saved layout may reopen the last owner of a pruned watch.
        const previous = watches
        if (restore) {
            const missing = []
            profile.watch.forEach((w,i) => {
                const name = watchName(w)
                if (!watches.some(x => watchName(x)===name) &&
                    (used.has(name) || (w.count>1 && [...used].some(n => n.startsWith(name+"[")))))
                    missing.push(projectWatch(w,i))
            })
            if (missing.length) watches = watches.concat(missing)
        }
        for (const name of Array.from(used)) {
            const owner = arrayOwner(name)
            if (owner) used.add(watchName(owner))
        }
        const keep = watches.filter(w => used.has(watchName(w)))
        if (keep.length !== watches.length) watches = keep
        if (sync && previous !== watches) syncLiveWatches()
    }
    property string notice: ""
    readonly property var roots: liveSymbols.filter(row => !row.member)
    property var extraWindows: []
    readonly property var allWindows: profile.windows.concat(extraWindows)
    readonly property var groups: [hudRows, members.checked ? liveSymbols : roots, allWindows]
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
        const wname = row.watch_name || row.name
        ensureSampledWatch(row,type)
        if (!hudVarNames.includes(wname)) hudVarNames = hudVarNames.concat([wname])
        hudCapsule.collapsed = false
        root.notify("已添加到变量胶囊 " + wname)
    }
    function ensureSampledWatch(row, type) {
        const wname = watchName(row)
        if (row.virtual || arrayOwner(wname) || watches.some(w => watchName(w) === wname)) return
        const isStruct = !!row.is_struct || row.dtype === "struct" || row.dtype === "union" || row.dtype === "array"
        const isPtr = !!row.is_ptr || row.dtype === "ptr"
        const isBitfield = Number(row.bit_size || 0) > 0
        const colors = ["#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1", "#FDD663"]
        const savedDtype = isStruct ? (row.dtype || "struct") : (isPtr ? (Number(row.size || 4) === 8 ? "u64" : "u32") : type)
        const elemWidth = isStruct ? 1 : Math.max(1, Number(String(savedDtype || "u8").slice(1)) / 8 || 1)
        const cnt = isStruct ? Math.max(1, Number(row.count || 1)) : (isBitfield ? 1 : Math.max(1, Math.floor(Number(row.size || elemWidth) / elemWidth)))
        const numAddr = typeof row.addr === "number" ? row.addr : parseInt(String(row.addr || "0"), 16)
        let symIdx = liveSymbols.indexOf(row)
        if (symIdx < 0 && !row.manual)
            symIdx = liveSymbols.findIndex(s => watchName(s)===wname && !s.ambiguous)
        const isManualFallback = !!row.manual || (symIdx < 0 && !isStruct && !row.is_dynamic_ptr)
        const hexAddr = "0x" + (isFinite(numAddr) ? (numAddr >>> 0) : 0).toString(16).toUpperCase().padStart(8, "0")
        const entry = Object.assign({}, row, {
            name: wname,
            addr: isFinite(numAddr) ? (numAddr >>> 0) : 0,
            dtype: savedDtype,
            is_struct: isStruct,
            is_ptr: isPtr,
            manual: isManualFallback,
            count: cnt,
            color: row.color || colors[watches.length % colors.length],
            visible: true,
            ref: isManualFallback
                ? [0, "@" + hexAddr + ":" + savedDtype + ":" + cnt]
                : [symIdx, isStruct ? (row.dtype || "struct") : savedDtype]
        })
        watches = watches.concat([entry])
        if (cnt > 1 && !isStruct)
            watches = watches.filter(w => !arrayOwner(watchName(w)))
        syncLiveWatches()
        appendLog("已加入采样 " + wname)
    }
    function addManualWatch(addrVal, type, countVal) {
        const width = Number(type.slice(1)) / 8
        const cnt = Math.max(1, Math.min(64, Math.trunc(Number(countVal) || 1)))
        const addr = (addrVal >>> 0)
        const hex = "0x" + addr.toString(16).toUpperCase().padStart(8, "0")
        addWatch({name:"@"+hex,addr:addr,size:width*cnt,dtype:type,count:cnt,manual:true,fmt:"auto"},type)
    }
    function removeWatchEntry(w) {
        const name = watchName(w)
        hudVarNames = hudVarNames.filter(n => n !== name)
        pruneWatches()
        root.notify("已从变量胶囊移除 " + name)
    }
    property bool showHudCapsule: true
    property bool writeUnlocked: false
    property bool logDrawerOpen: false
    function toggleLogDrawer() {
        logDrawerOpen = !logDrawerOpen
        if (logDrawerOpen) unreadLogs = 0
    }
    Shortcut { sequence: "Ctrl+L"; onActivated: root.toggleLogDrawer() }
    property var logEntries: []
    function appendLog(msg, level = "info") {
        if (!msg) return
        const entry = {ts: Qt.formatTime(new Date(), "HH:mm:ss"), msg: String(msg), level: level}
        logEntries = logEntries.concat([entry]).slice(-500)
        if (!logDrawerOpen) unreadLogs = Math.min(500, unreadLogs + 1)
        else Qt.callLater(() => logList.positionViewAtEnd())
    }
    function notify(msg, level) {
        notice = msg
        appendLog(msg, level || (/失败|无效/.test(msg) ? "error" : /暂无|请先|已在/.test(msg) ? "warn" : "ok"))
    }
    onFailureChanged: if (failure) appendLog(failure, "error")
    Component.onCompleted: {
        appendLog("LiveDebug 就绪", "ok")
        appendLog("工程 · " + (projectSource || "空白工程"))
        appendLog("ELF · " + (targetElf || "尚未加载") + " (" + liveSymbols.length + " 符号)")
        if (data.warning) appendLog(data.warning, "warn")
        if (replay) appendLog("已导入 CSV 回放", "ok")
        if (cliLiveSession) appendLog("已连接 · " + targetDevice + " · " + targetProbe + " · " +
            (isHardware ? (recording.hssActive() ? "HSS" : "SWD") : "Mock"), "ok")
        try {
            const payload = JSON.parse(recording.loadUiConfig())
            Theme.loadPayload(payload)
            if (payload.config) {
                autoReloadElf = !!payload.config.auto_reload_elf
                if (typeof payload.config.default_speed_khz === "number" && payload.config.default_speed_khz > 0)
                    targetSpeedKhz = Math.round(payload.config.default_speed_khz)
                if (typeof payload.config.default_poll_ms === "number" && payload.config.default_poll_ms > 0)
                    targetPollMs = payload.config.default_poll_ms
                if (payload.config.adaptive_poll_pace !== undefined)
                    adaptivePollPace = !!payload.config.adaptive_poll_pace
                if (typeof payload.config.hud_x === "number") hudCapsule.savedX = payload.config.hud_x
                if (typeof payload.config.hud_y === "number") hudCapsule.savedY = payload.config.hud_y
                hudCapsule.collapsed = !!payload.config.hud_collapsed
                root.recording.setRetention(
                    Number(payload.config.exact_cache_s || 300),
                    !!payload.config.archive_compress
                )
                root.recording.setPreferHss(payload.config.prefer_hss !== false)
            }
        } catch (e) {}
    }
    Shortcut { sequence: "Ctrl+K"; onActivated: symbolPalette.open() }
    Shortcut { sequence: "Ctrl+,"; onActivated: settingsDialog.open() }
    Shortcut {
        id: spaceShortcut
        sequence: "Space"
        enabled: (root.browsing || (root.live && root.collecting)) &&
                 !(root.activeFocusItem instanceof TextInput) && !(root.activeFocusItem instanceof TextEdit) &&
                 !root.Overlay.overlay.children.some(child => child.visible)
        onActivated: root.browsing ? root.togglePlayback() : topbarPauseBtn.clicked()
    }
    TargetPopover {
        id: targetPopover
        backend: root.recording
        projectPath: root.projectSource
        elfPath: root.targetElf
        deviceName: root.targetDevice
        probeType: root.targetProbe
        probeSerial: root.targetSerial
        speedKhz: root.targetSpeedKhz
        pollMs: root.targetPollMs
        autoReloadElf: root.autoReloadElf
        adaptivePollPace: root.adaptivePollPace
        onOpenProjectRequested: path => root.loadFileInPlace(path)
        onSaveProjectRequested: saveDialog.open()
        onReloadElfRequested: path => {
            if (path && path !== root.targetElf) root.loadElfOnly(path)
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
            root.adaptivePollPace = st.adaptive_poll_pace !== false
            if (root.inPlaceConnected) root.recording.setLivePace(root.targetPollMs, root.adaptivePollPace)
            if (elfChanged) root.loadElfOnly(st.elf)
            root.notify("已更新目标配置 · " + root.targetDevice + " · " + root.targetProbe + " (" + root.targetSpeedKhz + " kHz)")
        }
    }
    HistoryDialog {
        id: historyDialog
        onExportStatus: message => root.notify(message, message.includes("正在") ? "info" : undefined)
        parent: Overlay.overlay
        backend: root.recording
    }
    OpenProject {
        id: fileMenu
        objectName: "openProject"
        visible: false
        backend: root.recording
        projectPath: root.projectSource
        onReplayRequested: file => {
            const path = root.recording.localPath(file)
            root.appendLog("导入 CSV · " + path)
            root.recording.launchSession(root.snapshot, root.currentEdits(), "replay:" + path)
        }
    }
    property bool aiVisible: false
    property bool aiHasChannels: false
    function aiWindows() {
        return allWindows.map((w,i) => {
            const p=panels.itemAt(i)
            return {win_id:w.win_id,kind:w.kind,title:w.title,minimized:p.hidden,
                    active:stage.focused===i,snap_zone:p.zone,closed:stage.closed.includes(i)}
        }).filter(w=>!w.closed)
    }
    function aiFind(kind,id) {
        return allWindows.findIndex((w,i)=>!stage.closed.includes(i) && (!kind || w.kind===kind) && (!id || w.win_id===id))
    }
    function aiSpawn(kind) {
        switch(kind) {
        case "wave": stage.addWave([],1); break
        case "pose": stage.addPose([]); break
        case "xy": stage.addXY(); break
        case "fft": stage.addSpectrum(); break
        case "svd": stage.addSvd(!isHardware); break
        case "mem": stage.addMem(0x20000000); break
        case "rtt": stage.addRtt(); break
        default: throw Error("invalid window kind")
        }
        tabs.currentIndex=2
        return stage.focused
    }
    function aiWindow(a) {
        const op=a.action
        if (op==="tile") {
            stage.arrange(({side:"h",stack:"cascade"})[a.tile_mode] || "grid")
            return {ok:true,windows:aiWindows()}
        }
        const i=(op==="spawn" || op==="new") ? aiSpawn(a.kind || "wave")
            : a.win_id || a.kind ? aiFind(a.kind,a.win_id) : stage.focused
        if (i<0) throw Error("window not found")
        if (op==="close") stage.closeWindow(i)
        else if (op==="minimize") stage.minimize(i)
        else if (["maximize","focus","restore","spawn","new"].includes(op)) {
            tabs.currentIndex=2
            stage.activate(i)
            if (op==="maximize") stage.snap(i,"full")
            else if (op==="restore") stage.snap(i,"")
            else if (a.snap_zone) stage.snap(i,({top_left:"tl",top_right:"tr",bottom_left:"bl",bottom_right:"br"})[a.snap_zone] || a.snap_zone)
        } else throw Error("invalid window action")
        return {ok:true,win_id:allWindows[i].win_id,windows:aiWindows()}
    }
    function aiAdd(name) {
        if (virtualName(name) && names.includes(name)) return
        if (!watches.some(w=>watchName(w)===name) && !arrayOwner(name)) {
            const row=liveSymbols.find(s=>watchName(s)===name)
            if (!row || row.ambiguous) {
                if (names.includes(name)) return
                throw Error("unknown or ambiguous symbol " + name)
            }
            ensureSampledWatch(row,row.dtype)
        }
        if (!aiVarNames.includes(name)) {
            aiVarNames = aiVarNames.concat([name])
            appendLog("[AI] 添加观测 " + name)
        }
    }
    function aiWatch(a) {
        const ns=a.names || (a.name ? [a.name] : [])
        const op=a.action
        if (op==="clear_samples") recording.clearSamples()
        else if (op==="clear" || op==="remove") {
            aiVarNames = op==="clear" ? [] : aiVarNames.filter(n => !ns.includes(n))
            pruneWatches()
            appendLog("[AI] " + (op==="clear" ? "清空观测" : "移除观测 " + ns.join(", ")))
        } else {
            if (!ns.length) throw Error("missing names")
            if (op==="add") ns.forEach(n=>aiAdd(n))
            else if (ns.some(n=>!watches.some(w=>(w.watch_name || w.name)===n))) throw Error("watch not found")
            else if (!["set_color","set_visible","set_format","color","visible","format","update"].includes(op)) throw Error("invalid watch action")
            const change={}
            if (a.color!==undefined) change.color=a.color
            if (a.visible!==undefined) change.visible=!!a.visible
            if (a.fmt || a.format) {
                change.fmt=a.fmt || a.format
                if (!formats.includes(change.fmt)) throw Error("invalid format")
                change.editedDisplayFormat=change.fmt
            }
            watches=watches.map(w=>ns.includes(w.watch_name || w.name) ? Object.assign({},w,change) : w)
        }
        bumpAllTicks()
        return {ok:true,watch_count:watches.length,watches:watches.map(w=>w.watch_name || w.name)}
    }
    function aiBind(kind,a) {
        if (!["pose","wave","fft","xy"].includes(kind)) throw Error("invalid plot kind")
        let i=aiFind(kind,a.win_id)
        if (i<0 && a.win_id) throw Error("window not found")
        const vars=a.vars || (a.var ? [a.var] : [])
        const needed=kind==="pose" ? Object.values(a.bindings || {}) : kind==="xy" ? [a.x_var,a.y_var] : vars
        needed.filter(n=>!!n).forEach(n=>aiAdd(n))
        if (i<0) i=aiSpawn(kind)
        tabs.currentIndex=2
        stage.activate(i)
        panels.itemAt(i).aiConfigure(kind,a,vars)
        appendLog("[AI] 绑定 " + kind + " · " + needed.filter(Boolean).join(", "))
        return {ok:true,win_id:allWindows[i].win_id}
    }
    function aiContext(cmd,a) {
        switch(cmd) {
        case "ld_manage_window": return aiWindow(a)
        case "ld_manage_watch": return aiWatch(a)
        case "ld_bind_pose": return aiBind("pose",a)
        case "ld_bind_plots": return aiBind(a.target || a.plot_type || "wave",a)
        case "ld_read_rtt": {
            const logs=[], stats=[]
            allWindows.forEach((w,i)=>{
                if (w.kind!=="rtt" || stage.closed.includes(i) || (a.win_id && w.win_id!==a.win_id)) return
                const v=panels.itemAt(i).rttViewItem
                if (!v) return
                stats.push({win_id:w.win_id,running:v.active,stream_enabled:v.streamEnabled,values:v.streamValues})
                for (const line of v.logLines) if (line.plain.toLowerCase().includes(String(a.filter || "").toLowerCase())) logs.push(line.stamp+line.plain)
            })
            return {ok:true,rtt_windows:stats.length,rtt_running:stats.some(s=>s.running),stats:stats,terminal_lines:logs.slice(-Math.max(1,Math.min(500,a.lines || 80)))}
        }
        case "ld_probe_control":
            if (a.action==="connect") {
                const ctx=JSON.parse(buildLiveProjectJson())
                return Object.assign(ctx,{mode:root.targetMode(),speed:targetSpeedKhz,poll:targetPollMs,adaptive:adaptivePollPace,prefer_hss:Theme.config.prefer_hss!==false})
            }
            // fall through
        case "ld_get_state":
            return {watch:watches,windows:aiWindows(),device:targetDevice,elf:targetElf,elf_path:targetElf,probe:connected&&!isHardware?"mock":targetProbe,symbol_count:liveSymbols.length}
        case "ld_search_symbols": case "ld_get_code_location":
            return {symbols:liveSymbols,source:projectSource,profile:{target:{elf:targetElf}}}
        case "ld_diagnose_fault": case "ld_read_svd": {
            const i=aiFind("svd",a.win_id)
            const path=i<0 ? "" : panels.itemAt(i).svdViewItem?.svdPath || ""
            return {source:projectSource,profile:{target:{device:targetDevice,elf:targetElf},windows:[{kind:"svd",state:{svd_path:path}}]}}
        }
        case "ld_inject_signal": case "ld_bind_external_policy": case "ld_write_vars": case "ld_read_snapshot": {
            const wanted=a.names || (a.outputs || a.writes || [a]).map(o=>typeof o==="string"?o:o.target || o.name || o.var)
            const targets=watches.map(w=>w.currentAddress ? Object.assign({},w,{addr:w.currentAddress}) : w)
            for (const n of wanted.concat(a.inputs || [])) {
                if (!n || targets.some(w=>(w.watch_name || w.name)===n)) continue
                const row=liveSymbols.find(s=>(s.watch_name || s.name)===n)
                if (row) targets.push(row)
            }
            return {targets:targets}
        }
        default: return {}
        }
    }
    function aiEvent(e) {
        if (e.connection!==undefined) {
            inPlaceConnected=e.connection
            cliDisconnected=!e.connection
            failure=""
            exitTimeMachine(true)
        }
        if (e.running!==undefined) collecting=e.running
        if (e.paused!==undefined) topbarRow.hardwarePaused=e.paused
        if (e.channels) {
            dynamicChannels=e.channels
            aiHasChannels=e.channels.length>0 && (e.connection===undefined || e.channels.some(n=>/^(ai|shadow|nn)\./.test(n)))
            aiVisible=aiHasChannels && !connected && !replay
            ++channelEpoch
        }
        for (const n of (e.inputs || []).concat(e.observed_targets || [])) {
            if (n && (watches.some(w=>watchName(w)===n) || liveSymbols.some(s=>!s.ambiguous && watchName(s)===n))) aiAdd(n)
        }
        if (e.plot?.length) {
            aiBind("wave",{vars:e.plot})
            followLatest()
        }
        bumpAllTicks()
    }
    function aiDemoBound() {
        const n="ai.demo_sine.ref"
        const i=aiFind("wave","")
        return i>=0 && names.includes(n) && panels.itemAt(i).hasAiCurve(n) && isFinite(recording.at(names.indexOf(n),1))
            && aiHudCapsule.visible && aiHudCapsule.hasVisibleKey(n) && !hudCapsule.hasVisibleKey(n)
            && !watches.some(w => watchName(w)===n)
    }
    function stopAiControl() {
        const status = JSON.parse(recording.guiBridgeStatus())
        recording.guiBridgeEmergencyStop()
        if (status.allow_write || status.injection_count || status.external_count)
            appendLog("[AI] 会话变更，已急停注入并恢复只读保护", "warn")
    }
    function dispatchAi(raw) {
        const req=JSON.parse(raw)
        if (req.event?.log) {
            appendLog("[AI] " + req.event.log, req.event.level)
            return
        }
        if (req.event) { aiEvent(req.event); return }
        try {
            recording.guiBridgeReply(JSON.stringify(aiContext(req.command,req.args)))
        } catch (err) {
            recording.guiBridgeReply(JSON.stringify({ok:false,error:String(err)}))
        }
    }
    Timer {
        interval: 16
        running: !root.collecting && root.aiHasChannels
        repeat: true
        onTriggered: { ++root.tick; if (root.tick%4===0) ++root.slowTick }
    }
    AiBridgeDialog {
        id: aiBridgeDialog
        backend: root.recording
        projectSource: root.projectSource
        device: root.targetDevice
        probeName: root.connected && !root.isHardware ? "mock" : root.targetProbe
        elfPath: root.targetElf
        watches: root.watches
        property int contextRevision: 0
        svdPath: {
            const revision = contextRevision
            const count = panels.count
            const i = root.aiFind("svd", "")
            const view = i < 0 ? null : panels.itemAt(i)?.svdViewItem
            return view?.device && !view.loading && !view.useMock ? view.svdPath : ""
        }
        onRefreshContext: ++contextRevision
        onToast: msg => root.notify("[AI] " + msg)
        onActivity: (msg, level) => root.notify("[AI] " + msg, level)
    }
    Timer {
        interval: 2500
        running: !root.smokeMode
        onTriggered: {
            if (Theme.config.auto_check_update !== false && !settingsDialog.checkedOnce)
                settingsDialog.checkForUpdates(false)
        }
    }
    UpdateDialog {
        id: updateDialog
        parent: Overlay.overlay
        backend: root.recording
    }
    SettingsDialog {
        onActivity: (message, level) => root.appendLog(message, level)
        id: settingsDialog
        updatesEnabled: !root.smokeMode
        onUpdateAvailable: info => updateDialog.showUpdate(info)
        parent: Overlay.overlay
        backend: root.recording
        onConfigApplied: cfg => {
            if (cfg && cfg.auto_reload_elf !== undefined) root.autoReloadElf = !!cfg.auto_reload_elf
            if (cfg) root.recording.setRetention(Number(cfg.exact_cache_s || 300), !!cfg.archive_compress)
            root.notify("已应用主题与系统设置 (" + Theme.themeId + ")")
        }
    }
    SymbolPaletteDialog {
        id: symbolPalette
        symbols: root.liveSymbols || []
        watches: root.hudRows
        typeFormatter: row => root.typeLabel(row)
        onWatchAdded: (row, dtype) => root.addWatch(row, dtype)
        onManualWatchAdded: (addrVal, dtype, countVal) => root.addManualWatch(addrVal, dtype, countVal)
        onSourceRequested: row => root.showSource(row)
        onManualWatchRequested: manualWatchDialog.open()
    }
    property bool auditHoverForced: false
    function prepareAuditView(name) {
        targetPopover.close()
        symbolPalette.close()
        if (!name.includes("_settings")) settingsDialog.close()
        aiBridgeDialog.close()
        faultDialog.close()
        saveDialog.close()
        root.auditHoverForced = false
        tabs.currentIndex = 2
        if (name === "00_empty") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = true
            hudCapsule.savedX = 16; hudCapsule.savedY = 14
            return
        }
        if (name === "01_target") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = false
            hudCapsule.savedX = 16; hudCapsule.savedY = 140
            targetPopover.open()
            return
        }
        if (name === "02_filedlg") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = false
            saveDialog.saveMode = false
            saveDialog.title = "打开 LiveDebug 工程"
            saveDialog.initialDir = "/home/oxide/live_debug_app"
            saveDialog.open()
            return
        }
        if (name === "04_wave_drawer") {
            const wi = root.allWindows.findIndex(w => w.kind === "wave")
            if (wi >= 0) {
                for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== wi)
                const p = panels.itemAt(wi)
                p.zone = ""
                p.saved = [350, 90, 1040, 700]
                stage.activate(wi)
                p.setDrawerOpen(true)
            }
            hudCapsule.collapsed = false
            hudCapsule.savedX = 18; hudCapsule.savedY = 120
            root.auditHoverForced = true
            root.fraction = 0.55
            root.bumpAllTicks()
            return
        }
        if (name === "05_symbol_palette") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = false
            hudCapsule.savedX = 18; hudCapsule.savedY = 120
            symbolPalette.open()
            return
        }
        if (name === "06_pose3d_drawer") {
            let pi = root.allWindows.findIndex(w => w.kind === "pose")
            if (pi < 0) {
                stage.addPose([{mode: "四元数 (wxyz)", q: "VQF_INS.q", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"}])
                pi = panels.count - 1
            }
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== pi)
            const p = panels.itemAt(pi)
            p.zone = "full"
            stage.activate(pi)
            p.setDrawerOpen(true)
            hudCapsule.collapsed = false
            hudCapsule.savedX = 18; hudCapsule.savedY = 110
            hudCapsule.expandedMap = ({ "VQF_INS": true })
            root.bumpAllTicks()
            return
        }
        if (name === "07_xy_drawer") {
            let xi = root.allWindows.findIndex(w => w.kind === "xy")
            if (xi < 0) { stage.addXY(); xi = panels.count - 1 }
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== xi)
            const p = panels.itemAt(xi)
            p.zone = "full"
            p.xyEdits = {x_var: "VQF_INS.Pitch", y_var: "VQF_INS.Yaw", win_secs: 18}
            stage.activate(xi)
            p.setDrawerOpen(true)
            hudCapsule.collapsed = true
            hudCapsule.savedX = 18; hudCapsule.savedY = 86
            ++root.tick
            return
        }
        if (name === "08_fft_drawer") {
            let fi = root.allWindows.findIndex(w => w.kind === "fft")
            if (fi < 0) { stage.addSpectrum(); fi = panels.count - 1 }
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== fi)
            const p = panels.itemAt(fi)
            p.zone = "full"
            p.fftEdits = {vars: ["VQF_INS.Yaw"], win_secs: 2, freq_mode: "全频段", show_peaks: true, remove_dc: true}
            stage.activate(fi)
            p.setDrawerOpen(true)
            root.auditHoverForced = true
            p.showSpectrum()
            hudCapsule.collapsed = true
            hudCapsule.savedX = 18; hudCapsule.savedY = 86
            return
        }
        if (name === "09_svd") {
            let si = root.allWindows.findIndex(w => w.kind === "svd")
            if (si < 0) { stage.addSvd(); si = panels.count - 1 }
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== si)
            const p = panels.itemAt(si)
            p.zone = "full"
            stage.activate(si)
            if (p.svdViewItem) {
                p.svdViewItem.selectedPeriph = "GPIOA"
                p.svdViewItem.requestLoad("/opt/SEGGER/Ozone_V326/Config/Peripherals/STM32F407IG.svd", false)
            }
            hudCapsule.collapsed = true
            hudCapsule.savedX = 154; hudCapsule.savedY = 4
            return
        }
        if (name === "10_mem") {
            let mi = root.allWindows.findIndex(w => w.kind === "mem")
            if (mi < 0) { stage.addMem(0x20007588); mi = panels.count - 1 }
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== mi)
            const p = panels.itemAt(mi)
            p.zone = "full"
            stage.activate(mi)
            if (p.memViewItem) {
                p.memViewItem.jumpTo(0x20007588, "VQF_INS")
                p.memViewItem.selRow = 1; p.memViewItem.selCol = 4
                Qt.callLater(() => { if (p.memViewItem) p.memViewItem.refreshMemory() })
            }
            hudCapsule.collapsed = true
            hudCapsule.savedX = 154; hudCapsule.savedY = 4
            return
        }
        if (name === "11_aibridge") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = true
            hudCapsule.savedX = 154; hudCapsule.savedY = 14
            aiBridgeDialog.open()
            return
        }
        if (name.startsWith("12_settings") || name.startsWith("13_settings") || name.startsWith("14_settings")) {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = true
            hudCapsule.savedX = 154; hudCapsule.savedY = 14
            settingsDialog.open()
            settingsDialog.auditAppearance(name)
            settingsDialog.currentTabIndex = name.startsWith("12_") ? 0 : name.startsWith("13_") ? 1 : 2
            return
        }
        if (name === "15_fault") {
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = true
            hudCapsule.collapsed = true
            hudCapsule.savedX = 154; hudCapsule.savedY = 14
            faultDialog.open()
            return
        }
    }
    // Offscreen smoke sends real mouse events, including the hold interval.
    function smokeDragPoint(kind,release) {
        const idx = ({wave:0,pose:1,ambiguous:1,fft:3,xy:4,y:4,replace:4})[kind]
        const name = kind==="pose" ? "VQF_INS.q" : kind==="ambiguous" ? "@0x20007580" :
                     kind==="y" ? "VQF_INS.Pitch" : kind==="replace" ? "VQF_INS.q[1]" : "VQF_INS.Yaw"
        if (!release) {
            if (kind==="fft") stage.addSpectrum()
            if (kind==="xy") stage.addXY()
            stage.activate(idx)
            panels.itemAt(idx).zone = "full"
            return (kind==="fft" ? aiHudCapsule : hudCapsule).dragStartPoint(name)
        }
        if (!stage.dragRow || root.watchName(stage.dragRow)!==name) return []
        const body = panels.itemAt(idx).dropCanvas
        const pt = body.mapToItem(null,body.width*0.55,body.height*0.72)
        return [pt.x,pt.y]
    }
    function smokeDragResult(kind) {
        if (kind==="wave") {
            root.aiWatch({action:"add",name:"VQF_INS.Yaw"})
            return panels.itemAt(0).plots.channel_subplot["VQF_INS.Yaw"]===1
        }
        if (kind==="fft") return panels.itemAt(3).bindingsList().includes("VQF_INS.Yaw")
        if (kind==="xy") return panels.itemAt(4).xyEdits?.x_var==="VQF_INS.Yaw"
        if (kind==="y") {
            hudCapsule.expandedMap = ({"VQF_INS.q":true})
            return panels.itemAt(4).xyEdits?.y_var==="VQF_INS.Pitch"
        }
        if (kind==="pose") return panels.itemAt(1).poseEdits?.[0]?.q==="VQF_INS.q"
        const pose = kind==="ambiguous"
        if (!slotMenu.visible || slotMenu.count!==(pose ? 14 : 2)) return false
        slotMenu.itemAt(pose ? 0 : 1).triggered()
        slotMenu.close()
        if (pose) return panels.itemAt(1).poseEdits[0].px==="@0x20007580"
        hudCapsule.expandedMap = ({})
        return panels.itemAt(4).xyEdits.y_var==="VQF_INS.q[1]" && !hudVarNames.includes("VQF_INS.q[1]")
            && names.filter(n=>n==="VQF_INS.q[1]").length===1
    }
    function exerciseBlankStep(step, elfPath, outDir) {
        if (step === "load_elf") {
            if (panels.count !== 0 || root.watches.length !== 0) return "FAIL:not_blank"
            if (!root.loadElfOnly(elfPath)) return "FAIL:load_elf:" + root.notice
            if ((root.liveSymbols || []).length < 1000) return "FAIL:few_symbols:" + (root.liveSymbols || []).length
            if (panels.count !== 0) return "FAIL:elf_created_windows:" + panels.count
            return "OK:syms=" + root.liveSymbols.length
        }
        if (step === "open_plus_menu") {
            newWinMenu.popup(arrangeButton, 0, arrangeButton.height + 4)
            return "OK:plus_menu_open"
        }
        if (step === "spawn_before_connect") {
            newWinMenu.close()
            stage.addWave([], 1)
            stage.addPose([])
            stage.addSvd(false)
            if (panels.count !== 3) return "FAIL:panel_count:" + panels.count
            panels.itemAt(0).zone = "tl"
            panels.itemAt(1).zone = "bl"
            panels.itemAt(2).zone = "right"
            panels.itemAt(0).setDrawerOpen(true)
            return "OK:spawned_3_pre_connect"
        }
        if (step === "connect_and_add_vars") {
            const svd = panels.itemAt(2)?.svdViewItem
            if (!svd || svd.useMock || !(svd.device?.peripherals?.length > 10))
                return "FAIL:svd_not_real:useMock=" + svd?.useMock + ",periphs=" + svd?.device?.peripherals?.length
            if (!root.connectInPlaceNow(true, false)) return "FAIL:connect:" + root.notice
            const sVqf = root.liveSymbols.find(s => (s.watch_name || s.name) === "VQF_INS")
            const sYaw = root.liveSymbols.find(s => (s.watch_name || s.name) === "VQF_INS.Yaw")
            const sPitch = root.liveSymbols.find(s => (s.watch_name || s.name) === "VQF_INS.Pitch")
            const sQ = root.liveSymbols.find(s => (s.watch_name || s.name) === "VQF_INS.q")
            if (!sVqf || !sYaw || !sPitch || !sQ) return "FAIL:missing_vqf_syms"
            for (const [name,count,slot] of [["pos_X",1,"px"],["imu.yaw",1,"yaw"],["ins_Qz",1,"qz"],
                    ["x",3,"e"],["q",4,"q"],["a",9,"r9"],["mat",16,"m4"],["x",5,""],["speed",1,""]])
                if (stage.poseSlotFor({name:name,count:count}) !== slot) return "FAIL:pose_slot:"+name
            root.addWatch(sVqf, sVqf.dtype || "struct")
            if (!root.watches[0].is_struct || root.watches[0].count !== 1)
                return "FAIL:struct_exploded:" + JSON.stringify(root.watches[0])
            if (hudCapsule.collapsed) return "FAIL:hud_stayed_collapsed"
            root.addWatch(sYaw, "f32")
            const wave = panels.itemAt(0)
            if (wave.bindingsList().length) return "FAIL:hud_leaked_to_wave"
            hudCapsule.collapsed = true
            root.ensureSampledWatch(sPitch,"f32")
            wave.autoIncludeVar("VQF_INS.Pitch")
            if (!hudCapsule.collapsed || hudVarNames.includes("VQF_INS.Pitch")) return "FAIL:wave_leaked_to_hud"
            root.addWatch(sPitch, "f32")
            root.removeWatchEntry(sPitch)
            if (!wave.bindingsList().includes("VQF_INS.Pitch") || !watches.some(w=>w.name==="VQF_INS.Pitch"))
                return "FAIL:removed_shared_watch"
            root.aiContext("ld_manage_watch",{action:"add",names:["VQF_INS.Yaw","VQF_INS.Pitch"]})
            if (!aiHudCapsule.visible || aiRows.length!==2 || hudVarNames.includes("VQF_INS.Pitch")) return "FAIL:ai_isolation"
            root.aiContext("ld_manage_watch",{action:"clear"})
            if (!hudVarNames.includes("VQF_INS.Yaw") || aiRows.length || watches.length!==3) return "FAIL:ai_clear"
            wave.dropCanvas.configure(1,[],()=>0)
            if (root.watches.some(w=>w.name==="VQF_INS.Pitch")) return "FAIL:orphan_sampling"
            root.addWatch(sPitch,"f32")
            root.addWatch(sQ, "f32")
            // Explicit HUD menu actions are the only bindings before drag testing.
            hudCapsule.subplotAssigned(root.watches[2], 0)
            wave.dropCanvas.changeCount(1,0)
            hudCapsule.normalizeToggled(root.watches[1])
            panels.itemAt(0).zone = "full"
            panels.itemAt(0).setDrawerOpen(true)
            stage.activate(0)
            hudCapsule.savedX = 18; hudCapsule.savedY = 120
            hudCapsule.expandedMap = ({})
            root.addManualWatch(0x20007580,"f32",1)
            Qt.callLater(() => hudCapsule.openRowMenu(1))
            return "OK:isolated,watches=" + root.watches.length + ",ch=" + root.activeChannels.length
        }
        if (step === "prepare_drag") {
            hudCapsule.closeRowMenu(1)
            return "OK:ready"
        }
        if (step === "bind_pose_and_verify") {
            const hz = Math.round(root.recording.rate())
            if (hz < 20) return "FAIL:low_hz:" + hz
            const sQ = root.watches.find(w => (w.watch_name || w.name) === "VQF_INS.q")
            if (!sQ || panels.itemAt(1).poseEdits?.[0]?.q !== sQ.name) return "FAIL:pose_q"
            if (panels.itemAt(1).poseEdits?.[0]?.px !== "@0x20007580") return "FAIL:pose_menu"
            if (!panels.itemAt(0).waveCurveCount) return "FAIL:wave_empty"
            root.aiWatch({action:"clear"})
            stage.closeWindow(3)
            stage.closeWindow(4)
            root.removeWatchEntry({name:"@0x20007580"})
            if (!watches.some(w=>w.name==="@0x20007580")) return "FAIL:pose_watch_lost"
            hudCapsule.expandedMap = ({ "VQF_INS": true })
            panels.itemAt(1).zone = "left"
            panels.itemAt(1).setDrawerOpen(true)
            panels.itemAt(2).zone = "right"
            panels.itemAt(0).hidden = true
            stage.activate(1)
            hudCapsule.collapsed = true
            return "OK:hz=" + hz + ",poseObj=" + (panels.itemAt(1).poseEdits?.length || 0)
        }
        if (step === "save_and_disconnect") {
            const drawn = panels.itemAt(1)?.renderedObjects || 0
            if (drawn !== 1) return "FAIL:pose_drawn:" + drawn
            const outFile = outDir + "/blank_saved.livedebug"
            const saved = root.saveCopy(root.recording.localFile(outFile))
            if (!saved || saved.startsWith("保存失败")) return "FAIL:save:" + saved
            // 1. Pause -> Stop while connected must resume MCU & keep connected (not replay!)
            topbarPauseBtn.clicked()
            if (!topbarRow.hardwarePaused) return "FAIL:pause_failed:" + root.notice
            topbarStopBtn.clicked()
            if (root.collecting || topbarRow.hardwarePaused || !root.connected || root.replay || !topbarRunBtn.enabled)
                return "FAIL:stop_after_pause:col=" + root.collecting + ",p=" + topbarRow.hardwarePaused + ",conn=" + root.connected + ",rep=" + root.replay
            // 2. Re-run after Stop
            topbarRunBtn.clicked()
            if (!root.collecting || !root.connected) return "FAIL:rerun_after_stop"
            return "OK:drawn=" + drawn + ",saved=" + saved
        }
        if (step === "verify_rerun_and_disconnect") {
            const hz1 = Math.round(root.recording.rate())
            if (hz1 < 20) return "FAIL:low_hz_after_stop_rerun:" + hz1
            // 3. Disconnect completely -> must clear connected, live, replay, collecting, channels & disable run/pause/stop
            root.disconnectInPlaceNow()
            if (root.connected || root.live || root.replay || root.collecting || root.activeChannels.length !== 0
                || topbarRunBtn.enabled || topbarPauseBtn.enabled || topbarStopBtn.enabled)
                return "FAIL:disconnect_dirty:conn=" + root.connected + ",live=" + root.live + ",rep=" + root.replay + ",ch=" + root.activeChannels.length
            // 4. Reconnect idle (1:1 Python Attach) -> verify idle + Run enabled -> click Run!
            if (!root.connectInPlaceNow(false, false)) return "FAIL:reconnect:" + root.notice
            if (!root.connected || root.collecting || !topbarRunBtn.enabled || !topbarPauseBtn.enabled || topbarStopBtn.enabled)
                return "FAIL:reconnect_idle_state:conn=" + root.connected + ",col=" + root.collecting
            topbarRunBtn.clicked()
            if (!root.collecting) return "FAIL:reconnect_run_start"
            return "OK:hz_after_stop=" + hz1 + ",reconnected=true"
        }
        if (step === "verify_reconnected_and_drawers") {
            const hz2 = Math.round(root.recording.rate())
            if (hz2 < 20) return "FAIL:low_hz_after_reconnect:" + hz2
            // Verify Wave drawer open + locked-Y inline bounds + prepare wheel isolation check
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== 0)
            const wp = panels.itemAt(0)
            wp.zone = "full"
            stage.activate(0)
            wp.setDrawerOpen(true)
            wp.axis = {yscale_mode: "锁定Y", ymin_custom: -2, ymax_custom: 2, force_normalize: false, channel_norm: ({})}
            hudCapsule.collapsed = true
            return "OK:reconnected_hz=" + hz2
        }
        if (step === "drawer_pose_test") {
            if (!panels.itemAt(0).drawerReady()) return "FAIL:drawer_not_expanded"
            // Test 3D Pose drawerChoices includes VQF_INS.q (no 160-symbol cap!) + open Pose drawer full
            const qChoices = poseDialog.drawerChoices("q")
            if (!qChoices.includes("VQF_INS.q")) return "FAIL:pose_choices_missing_vqf_q:" + qChoices.length
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== 1)
            const pp = panels.itemAt(1)
            pp.zone = "full"
            stage.activate(1)
            pp.setDrawerOpen(true)
            return "OK:pose_q_choices=" + qChoices.length
        }
        if (step === "drawer_xy_test") {
            if (!panels.itemAt(1).drawerReady()) return "FAIL:drawer_not_expanded"
            stage.addXY()
            const xi = panels.count - 1
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== xi)
            const xp = panels.itemAt(xi)
            xp.zone = "full"
            xp.xyEdits = {x_var: "VQF_INS.Pitch", y_var: "VQF_INS.Yaw", win_secs: 6}
            stage.activate(xi)
            xp.setDrawerOpen(true)
            return "OK:xy_drawer_open"
        }
        if (step === "drawer_fft_test") {
            if (!panels.itemAt(panels.count - 1).drawerReady()) return "FAIL:drawer_not_expanded"
            stage.addSpectrum()
            const fi = panels.count - 1
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== fi)
            const fp = panels.itemAt(fi)
            fp.zone = "full"
            fp.fftEdits = {vars: ["VQF_INS.Yaw"], win_secs: 2, freq_mode: "手动范围", fmin: 0, fmax: 250, show_peaks: true, remove_dc: true}
            stage.activate(fi)
            fp.setDrawerOpen(true)
            fp.showSpectrum()
            return "OK:fft_drawer_open"
        }
        if (step === "prep_ab_tm_test") {
            if (!panels.itemAt(panels.count - 1).drawerReady()) return "FAIL:drawer_not_expanded"
            for (let i = 0; i < panels.count; ++i) panels.itemAt(i).hidden = (i !== 0)
            const wp = panels.itemAt(0)
            wp.zone = "full"
            wp.setDrawerOpen(false)
            wp.axis = {yscale_mode: "当前Y", ymin_custom: -2, ymax_custom: 2, force_normalize: false, channel_norm: ({})}
            wp.clearMarksForTest()
            stage.activate(0)
            hudCapsule.collapsed = true
            root.exitTimeMachine(true)
            return "OK:ready_for_left_click_test"
        }
        if (step === "verify_no_left_click_and_open_ab_tm") {
            const wp = panels.itemAt(0)
            if (wp.markCount() !== 0 || root.browsing || root.reviewTime >= 0)
                return "FAIL:left_click_created_mark_or_seek:marks=" + wp.markCount() + ",browsing=" + root.browsing
            // Pause MCU -> auto-reveals Time Machine bar in LIVE mode (1:1 Python screenshot!)
            topbarPauseBtn.clicked()
            if (!topbarRow.hardwarePaused || !tmBar.expanded || root.browsing)
                return "FAIL:pause_tm_state:paused=" + topbarRow.hardwarePaused + ",tm=" + tmBar.expanded + ",browsing=" + root.browsing
            // Place A/B cursors at 55% and 78% of view
            wp.placeTestAb(0.55, 0.78)
            if (wp.markCount() !== 2) return "FAIL:ab_not_placed"
            return "OK:ab_and_tm_live"
        }
        if (step === "verify_tm_replay_and_resume") {
            root.stepReplaySample(-25)
            if (!root.browsing || !tmBar.visible || tmBar.tmHeight < 43.5) return "FAIL:tm_step_replay"
            if (!spaceShortcut.enabled) return "FAIL:space_disabled"
            spaceShortcut.activated()
            if (!root.playing) return "FAIL:space_play"
            spaceShortcut.activated()
            if (root.playing) return "FAIL:space_pause"
            tmToggle.clicked()
            if (tmBar.expanded || !tmToggle.visible) return "FAIL:tm_collapse"
            tmToggle.clicked()
            if (!tmBar.expanded) return "FAIL:tm_reopen"
            root.stepReplaySample(-25)
            return "OK:tm_replay_active"
        }
        if (step === "resume_and_final_disconnect") {
            topbarPauseBtn.clicked()
            if (topbarRow.hardwarePaused || root.browsing || tmBar.expanded)
                return "FAIL:resume_failed:paused=" + topbarRow.hardwarePaused + ",browsing=" + root.browsing + ",tm=" + tmBar.expanded
            root.disconnectInPlaceNow()
            if (root.connected || root.live || root.replay || tmBar.expanded) return "FAIL:final_disconnect"
            return "OK:final_disconnected"
        }
        if (step === "open_log_and_prompt") {
            if (tmBar.visible) return "FAIL:tm_still_visible"
            root.toggleLogDrawer()
            root.notify("重复日志测试")
            root.notify("重复日志测试")
            Theme.rememberDir("model", outDir + "/mesh.3mf", recording)
            Theme.rememberDir("csv", "/tmp/history.csv", recording)
            aiBridgeDialog.open()
            return "OK:opened"
        }
        if (step === "verify_log_and_prompt") {
            const cfg = JSON.parse(recording.loadUiConfig()).config
            if (cfg.last_dir_model !== outDir || cfg.last_dir_csv !== "/tmp" || Theme.lastDir("model") !== outDir)
                return "FAIL:directory_persistence"
            const row = logList.itemAtIndex(logList.count - 1)
            if (!row || !row.visible || row.height <= 0 || logList.height <= 0 ||
                    logEntries.filter(e => e.msg === "重复日志测试").length !== 2) return "FAIL:log_rows"
            if (!aiBridgeDialog.promptReady() || !aiBridgeDialog.prompt.includes(targetElf)) return "FAIL:prompt_card"
            aiBridgeDialog.close()
            return "OK:log_rows=" + logList.count + ",prompt_tools=18,dirs=persisted"
        }
        return "FAIL:unknown_step"
    }
    function waveDrawerPointAndSpan() {
        const wp = panels.itemAt(0)
        if (!wp) return []
        return [root.width - 120, root.height / 2, wp.waveDrawerSpan()]
    }
    function paletteOpenForExpand(query) {
        symbolPalette.open()
        symbolPalette.setSearchText(query)
        return true
    }
    function paletteCaretPoint(key) { return symbolPalette.caretPointForKey(key) }
    function paletteHasKey(key) { return symbolPalette.hasVisibleKey(key) }
    function paletteClose() { symbolPalette.close() }
    function hudPrepExpandTest() {
        const sDji = root.liveSymbols.find(s => (s.watch_name || s.name) === "dji_mottor")
        const sTcb = root.liveSymbols.find(s => (s.watch_name || s.name) === "pxCurrentTCB")
        if (!sDji || !sTcb) return false
        root.addWatch(sDji, sDji.dtype || "array")
        root.addWatch(sTcb, "u32")
        root.addManualWatch(0x20007588, "f32", 4)
        hudCapsule.collapsed = false
        hudCapsule.savedX = 18; hudCapsule.savedY = 80
        return true
    }
    function hudCaretPoint(key) { return hudCapsule.caretPointForKey(key) }
    function hudHasKey(key) { return hudCapsule.hasVisibleKey(key) }
    function exerciseTheme() {
        const saved = Theme.config
        const dlg = settingsDialog
        dlg.open()
        dlg.draftThemeId = "cyber"
        dlg.draftGlass = 51
        dlg.reject()
        if (Theme.themeId !== saved.theme_id || Theme.config.glass_opacity !== saved.glass_opacity) return false
        dlg.open()
        let ok = false
        try {
            dlg.draftThemeId = "cyber"
            if (!dlg.commitDraft() || Theme.themeId !== "cyber") return false
            const id = dlg.nextId()
            dlg.putTheme(Object.assign({}, dlg.current, {theme_id:id, label:"测试主题", primary:"#33CCAA"}))
            dlg.draftContrast = 117
            dlg.draftGlass = 83
            dlg.draftPanelAnimMs = 324
            dlg.draftAnimations = true
            if (Theme.themeId !== "cyber" || !dlg.commitDraft()) return false
            const cfg = JSON.parse(recording.loadUiConfig()).config
            if (cfg.theme_id !== id || cfg.ui_contrast !== 117 || cfg.glass_opacity !== 83 ||
                cfg.panel_anim_ms !== 324 || Theme.animMs !== 324 || Theme.uiContrast !== 1.17 ||
                Theme.glassOpacity !== 0.83 || Theme.primary.toString() !== "#33ccaa") return false
            dlg.removeTheme(id)
            dlg.draftPanelAnimMs = 0
            ok = dlg.commitDraft() && Theme.themeId === "dark" && Theme.animMs === 0 &&
                 !Theme.presets.some(p => p.theme_id === id)
        } finally {
            dlg.loadDraft(saved)
            const restored = dlg.commitDraft()
            dlg.accept()
            ok = ok && restored && Theme.themeId === saved.theme_id &&
                Theme.panelAnimMs === saved.panel_anim_ms && Theme.config.glass_opacity === saved.glass_opacity &&
                Theme.config.ui_contrast === saved.ui_contrast
        }
        return ok
    }
    Dialog {
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        id: writeVarDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "在线写入真机变量"
        modal: true
        property var targetWatch: null
        background: GlassPanel {}
        header: Rectangle {
            implicitHeight: 36; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "在线写入真机变量"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Item { visible: false; height: 0 }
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
            root.notify(err ? ("写入失败 · " + err) : ("已写入 " + (w.name || "") + " = " + writeVarValue.text))
        }
        ColumnLayout {
            spacing: 10
            Label {
                text: writeVarDialog.targetWatch
                    ? (writeVarDialog.targetWatch.name + "  (" + root.typeLabel(writeVarDialog.targetWatch) + ")")
                    : ""
                color: Theme.accent
            }
            ThemedTextField {
                id: writeVarValue
                Layout.fillWidth: true
                implicitWidth: 280
                placeholderText: "支持十进制、0x十六进制、0b二进制或浮点数"
                onAccepted: writeVarDialog.accept()
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: writeVarDialog.reject() }
                PillButton { compact: true; variant: "primary"; text: "写入"; onClicked: writeVarDialog.accept() }
            }
        }
    }
    Dialog {
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        id: manualWatchDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "添加手动地址监视"
        modal: true
        background: GlassPanel {}
        header: Rectangle {
            implicitHeight: 36; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "添加手动地址监视"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Item { visible: false; height: 0 }
        onAccepted: {
            const raw = manualAddrEdit.text.trim().replace(/_/g, "")
            const v = /^0x/i.test(raw) ? parseInt(raw, 16) : parseInt(raw, 16)
            if (isFinite(v) && v >= 0 && v <= 0xFFFFFFFF)
                root.addManualWatch(v, manualTypeBox.currentText, Math.round(manualCountSpin.value))
            else
                root.notify("无效十六进制地址: " + manualAddrEdit.text)
        }
        ColumnLayout {
            spacing: 10
            GridLayout {
                columns: 2; columnSpacing: 10; rowSpacing: 8
                Label { text: "地址 (Hex)"; color: Theme.muted }
                ThemedTextField { id: manualAddrEdit; text: "0x20000000"; implicitWidth: 180 }
                Label { text: "数据类型"; color: Theme.muted }
                ThemedComboBox { id: manualTypeBox; Layout.fillWidth: true; model: ["u8","i8","u16","i16","u32","i32","f32","f64"]; currentIndex: 4 }
                Label { text: "元素数量"; color: Theme.muted }
                ThemedSpinBox { id: manualCountSpin; Layout.fillWidth: true; from: 1; to: 64; value: 1 }
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: manualWatchDialog.reject() }
                PillButton { compact: true; variant: "primary"; text: "添加"; onClicked: manualWatchDialog.accept() }
            }
        }
    }
    ThemedFileDialog {
        id: csvImportDialog
        rememberKey: "csv"
        backend: root.recording
        title: "导入 CSV 数据回放"
        filterItems: [{label: "CSV 数据 (*.csv)", exts: "csv"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => {
            root.appendLog("导入 CSV · " + p)
            root.recording.launchSession(root.buildLiveProjectJson(), root.currentEdits(), "replay:" + p)
        }
    }
    ThemedFileDialog {
        id: openProjFileDialog
        rememberKey: "project"
        backend: root.recording
        title: "打开 LiveDebug 工程"
        filterItems: [{label: "LiveDebug 工程 (*.livedebug)", exts: "livedebug"}, {label: "ELF/AXF (*.elf *.axf *.out)", exts: "elf,axf,out"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => root.loadFileInPlace(p)
    }
    Shortcut { sequence: StandardKey.SaveAs; onActivated: saveDialog.open() }
    ThemedFileDialog {
        id: saveDialog
        rememberKey: "project"
        backend: root.recording
        title: "另存为 LiveDebug 工程"
        saveMode: true
        defaultSuffix: "livedebug"
        filterItems: [{label: "LiveDebug 工程 (*.livedebug)", exts: "livedebug"}]
        onFileAccepted: p => root.saveCopy(root.recording.localFile(p))
    }
    readonly property var waveOwners: root.waveNames.map(name => {
        const exact = root.watches.find(w => (w.watch_name || w.name) === name)
        if (exact) return exact
        if (virtualName(name)) return virtualRows.find(w => w.name === name) || {name:name}
        const base = name.replace(/\[\d+\]$/, "")
        return root.watches.find(w => (w.watch_name || w.name) === base && w.count > 1) || {name: name}
    })
    readonly property var availableWaves: [...new Set(
        waveOwners.filter(w => !w.is_struct).map(w => w.watch_name || w.name)
            .concat(root.watches.filter(w => !w.is_struct).map(w => w.watch_name || w.name))
    )]
    readonly property var waveChoices: live
        ? availableWaves.filter(n => !root.watches.some(w => (w.watch_name || w.name) === n && w.visible === false))
        : watches.filter(w => !w.is_struct && w.visible !== false).map(w => w.watch_name || w.name)
    property int meshRevision: 0
    property var currentMeshes: ({})
    Connections {
        target: root.recording
        function onMeshesLoaded(revision,json) {
            if (revision !== root.meshRevision) return
            root.currentMeshes = JSON.parse(json)
            for (const key of Object.keys(root.currentMeshes)) {
                const mesh = root.currentMeshes[key]
                const [i,j] = key.split("/").map(Number)
                const obj = (panels.itemAt(i)?.poseEdits ?? root.allWindows[i]?.state?.pose_objects)?.[j]
                if (mesh.error) root.appendLog("模型加载失败 · " + mesh.error, "error")
                else root.appendLog("已加载模型 · " + (obj?.file || key) + " · " + mesh.count + " 面", "ok")
            }
        }
        function onOpenFinished(error) {
            root.appendLog(error ? "打开失败 · " + error : "已打开新会话", error ? "error" : "ok")
        }
    }
    ThemedFileDialog {
        id: meshPicker
        rememberKey: "model"
        backend: root.recording
        title: "选择 3MF / STL"
        filterItems: [{label: "3MF / STL (*.3mf *.stl)", exts: "3mf,stl"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => { poseDialog.edit("model", "文件"); poseDialog.edit("file", p) }
    }
    ThemedColorDialog {
        id: poseColor
        property string key
        onAccepted: poseDialog.edit(key,selectedColor.toString())
    }
    Dialog {
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        id: poseDialog
        parent: Overlay.overlay
        title: target ? "3D 对象配置" : "新建 3D 姿态窗口"
        modal: true
        anchors.centerIn: parent
        width: Math.min(root.width-32,510)
        height: Math.min(root.height-32,620)
        background: GlassPanel {}
        header: Rectangle {
            implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: poseDialog.title; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        property var target: null
        property var objects: []
        property int slot: 0
        readonly property var obj: objects[slot] || {}
        readonly property var modes: ["四元数 (wxyz)","四元数 (W·X·Y·Z)","欧拉角 (RYP)","欧拉角 (R·Y·P)","旋转矩阵 (3×3)","齐次矩阵 (4×4)"]
        readonly property var fields: [["q"],["qw","qx","qy","qz"],["e"],["roll","yaw","pitch"],["r9"],["m4"]]
        readonly property var labels: ({q:"WXYZ 数组",qw:"W",qx:"X",qy:"Y",qz:"Z",e:"RYP 数组",roll:"Roll",yaw:"Yaw",pitch:"Pitch",r9:"3×3 数组",m4:"4×4 数组",px:"位置 X",py:"位置 Y",pz:"位置 Z"})
        readonly property var scalars: {
            const result = root.live ? root.names.slice() : []
            const seen = new Set(result)
            for (const w of root.watches) {
                if (w.is_struct) continue
                const base = w.watch_name || w.name
                if (w.count>1) {
                    for (let i=0;i<Math.min(w.count,4096);i++) {
                        const k = base+"["+i+"]"
                        if (!seen.has(k)) { seen.add(k); result.push(k) }
                    }
                } else if (!seen.has(base)) { seen.add(base); result.push(base) }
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
        function drawerChoices(key) {
            const base = choices(key)
            const seen = new Set(base)
            const extra = []
            const n = ({q:4,e:3,r9:9,m4:16})[key] || 0
            const validScalars = ["f32","f64","i32","u32","i16","u16","i8","u8"]
            for (const s of (root.liveSymbols || [])) {
                const sn = String(s.watch_name || s.name || "")
                if (!sn || seen.has(sn) || s.is_struct || s.dtype === "struct" || s.dtype === "union" || s.dtype === "array") continue
                if (!validScalars.includes(s.dtype)) continue
                const cnt = Number(s.count || 1)
                if (n > 0) {
                    if (cnt === n) { seen.add(sn); extra.push(sn) }
                } else if (cnt === 1 && extra.length < 500) {
                    seen.add(sn); extra.push(sn)
                }
            }
            extra.sort()
            return base.concat(extra)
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
            if (!target) {
                stage.addPose(objects)
                if (objects.some(o=>o.model==="文件")) stage.reloadMeshes()
            } else target.updatePose(objects)
        }
    }
        Dialog {
            enter: PopupMotion {}
            exit: PopupMotion { closing: true }
        id: waveDialog
        parent: Overlay.overlay
        title: "新建波形窗口"
        modal: true
        anchors.centerIn: parent
        width: Math.min(470, root.width-32)
        height: Math.min(490, root.height-32)
        background: GlassPanel {}
        header: Rectangle {
            implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "新建波形窗口"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        property var selected: []
        function begin() {
            selected = root.waveChoices.slice()
            paneCount.value = 1
            open()
        }
        contentItem: ColumnLayout {
            RowLayout {
                PillButton { compact: true; text: "全选"; onClicked: waveDialog.selected=root.waveChoices.slice() }
                PillButton { compact: true; text: "清空"; onClicked: waveDialog.selected=[] }
                Label { text: "子图数"; color: Theme.muted }
                SpinBox { id: paneCount; from: 1; to: 4 }
            }
            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: root.waveChoices
                ScrollBar.vertical: ScrollBar {}
                delegate: ThemedCheckBox {
                    required property string modelData
                    width: ListView.view.width
                    text: modelData
                    checked: waveDialog.selected.includes(modelData)
                    onClicked: waveDialog.selected = checked ? waveDialog.selected.concat([modelData]) : waveDialog.selected.filter(n=>n!==modelData)
                }
            }
        }
        footer: Rectangle {
            implicitHeight: 46; color: "transparent"
            RowLayout {
                anchors { fill: parent; leftMargin: 12; rightMargin: 12 }
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: waveDialog.reject() }
                PillButton {
                    compact: true; variant: "primary"
                    text: "创建 ("+waveDialog.selected.length+")"
                    enabled: waveDialog.selected.length>0
                    onClicked: waveDialog.accept()
                }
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
        meshPicker.fileAccepted(path)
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
        onActivity: (message, level) => root.appendLog(message, level)
        id: faultDialog
        parent: Overlay.overlay
        anchors.centerIn: parent
        backend: root.recording
        hardwareConnected: root.isHardware
        projectSource: root.projectSource
        elfRaw: root.targetElf || root.profile.target?.elf || ""
        deviceName: root.targetDevice || root.profile.target?.device || ""
        onJumpToMemory: addr => {
            faultDialog.close()
            stage.addMem(addr)
        }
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
            if (rtt.upBuffers.length!==2 || rtt.downBuffers.length!==1) return false
            for (let i=0;i<3;++i) {
                const name="rtt.ch"+i
                if (!root.waveChoices.includes(name) || !isFinite(root.recording.at(root.names.indexOf(name),1))) return false
            }
            rtt.upIdx=1
            for (const proto of ["firewater","fixed","justfloat"]) {
                rtt.streamProto=proto
                rtt.pollOnce()
                if (rtt.streamValues.length!==3) return false
            }
            stage.addWave(["rtt.ch0","rtt.ch1","rtt.ch2"],1)
            if (panels.itemAt(panels.count-1).waveCurveCount!==3) return false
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
            stage.addSvd(!filePath)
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
            hudVarNames = []
            aiVarNames = []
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
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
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
        header: Rectangle {
            implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "连接探针 / 启动采集"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Item { visible: false; height: 0 }
        function refreshProbes() {
            root.recording.discoverProbes(json => {
                detectedProbes = JSON.parse(json)
                if (detectedProbes.length > 0) selectProbe(detectedProbes[0])
            })
        }
        function selectProbe(p) {
            backendChoice.currentIndex = Math.max(1, backendChoice.drivers.indexOf(p.driver))
            probeSerial.text = p.mode.slice(p.mode.indexOf(":") + 1)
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
                readonly property var drivers: ["demo", "jlink", "stlink", "cmsis-dap", "openocd", "pyocd", "gdb", "probe-rs", "multi"]
                model: drivers
                onActivated: probeSerial.text = ""
            }
            RowLayout {
                visible: backendChoice.currentIndex > 0
                Layout.fillWidth: true
                ThemedComboBox {
                    id: detectedProbeBox
                    Layout.fillWidth: true
                    model: monitorDialog.detectedProbes.length > 0
                        ? monitorDialog.detectedProbes.map(p => p.label)
                        : ["未检测到 USB 探针（可手动输入）"]
                    enabled: monitorDialog.detectedProbes.length > 0
                    onActivated: i => {
                        const p = monitorDialog.detectedProbes[i]
                        if (p) monitorDialog.selectProbe(p)
                    }
                }
                PillButton {
                    compact: true
                    text: "刷新探针"
                    onClicked: monitorDialog.refreshProbes()
                }
            }
            Label {
                visible: backendChoice.currentIndex > 0
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.muted
                font.pixelSize: 12
                text: "请确认目标板与 ELF 一致，且探针未被其他程序占用。"
            }
            ThemedTextField {
                id: probeSerial
                Layout.fillWidth: true
                visible: backendChoice.currentIndex > 0
                placeholderText: "序列号、host:port 或路由规则"
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: monitorDialog.reject() }
                PillButton {
                    compact: true
                    variant: "primary"
                    text: backendChoice.currentIndex === 0 ? "启动模拟" : "连接探针"
                    enabled: backendChoice.currentIndex !== 1 || (probeSerial.acceptableInput && Number(probeSerial.text)>0 && Number(probeSerial.text)<=4294967295)
                    onClicked: monitorDialog.accept()
                }
            }
        }
        onOpened: refreshProbes()
        onAccepted: root.launchMonitor(backendChoice.currentIndex === 0 ? "demo" : backendChoice.currentText + ":" + probeSerial.text.trim())
    }
    function buildSaveSnapshotJson() {
        return JSON.stringify({
            source: root.projectSource,
            profile: Object.assign({}, root.profile, {
                target: Object.assign({}, root.profile.target || {}, {
                    device: root.targetDevice,
                    elf: root.targetElf,
                    probe: root.targetProbe,
                    probe_serial: root.targetSerial,
                    speed: root.targetSpeedKhz,
                    poll_ms: root.targetPollMs,
                    auto_reload_elf: root.autoReloadElf,
                    adaptive_poll_pace: root.adaptivePollPace
                })
            }),
            symbols: root.liveSymbols
        })
    }
    function currentEdits() {
        return JSON.stringify({hud_vars:hudVarNames,ai_vars:aiVarNames,watch:watches.map(w => w.ref), formats:watches.map(w => w.editedDisplayFormat || null), layout:stage.snapshot()})
    }
    function saveCopy(url) {
        const edits = currentEdits()
        const snap = (root.docOverride !== null || root.targetElf !== (root.profile.target?.elf || "") || root.targetDevice !== (root.profile.target?.device || ""))
            ? buildSaveSnapshotJson() : ""
        notice = url ? writer.saveAsLive(snap, edits, url) : writer.saveLive(snap, edits)
        appendLog(notice.startsWith("保存失败") ? notice : "已保存工程 · " + notice, notice.startsWith("保存失败") ? "error" : "ok")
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
    opacity: Math.max(0.6, Math.min(1.0, Theme.winOpacity))
    font.family: Theme.uiFont.length > 0 ? Theme.uiFont : Qt.application.font.family
    font.pointSize: Theme.uiFontSize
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
        layer.enabled: visible && Theme.bgBlur > 0
        layer.effect: MultiEffect {
            blurEnabled: true
            blurMax: 64
            blur: Math.min(1.0, Theme.bgBlur / 40.0)
        }
        fillMode: Theme.bgFit === "contain" ? Image.PreserveAspectFit
                : Theme.bgFit === "stretch" ? Image.Stretch : Image.PreserveAspectCrop
        asynchronous: true
        cache: false
    }
    Rectangle {
        anchors.fill: parent
        z: -1
        visible: Theme.bgImage.length > 0 && Theme.bgDim > 0
        color: Theme.withAlpha("#000000", Theme.bgDim)
    }
    function fmtAxisTick(v, span) {
        if (!isFinite(v)) return "0"
        if (Math.abs(v) < 1e-12) return "0"
        const s = Math.max(Math.abs(span || 0), 1e-12)
        if (Math.abs(v) >= 1e5 || (Math.abs(v) < 1e-3 && s < 1e-3)) return v.toExponential(2)
        const dec = Math.max(0, Math.min(5, Math.ceil(-Math.log10(s / 4.0)) + 1))
        return Number(v.toFixed(dec)).toString()
    }
    function drawRoundRect(c, x, y, w, h, r) {
        const rr = Math.min(r, w / 2, h / 2)
        c.beginPath()
        c.moveTo(x + rr, y)
        c.lineTo(x + w - rr, y)
        c.quadraticCurveTo(x + w, y, x + w, y + rr)
        c.lineTo(x + w, y + h - rr)
        c.quadraticCurveTo(x + w, y + h, x + w - rr, y + h)
        c.lineTo(x + rr, y + h)
        c.quadraticCurveTo(x, y + h, x, y + h - rr)
        c.lineTo(x, y + rr)
        c.quadraticCurveTo(x, y, x + rr, y)
        c.closePath()
    }
    readonly property var lineColors: ["#FFB787","#81C995","#A8C7FA","#D0BCFF","#F48FB1"]
    component SpectrumPlot: Canvas {
        id: specCanvas
        required property var series
        required property int mode
        required property real minimum
        required property real maximum
        required property bool decibels
        required property bool labelPeaks
        property real rightInset: 0
        property bool forceHover: false
        property string hint: "需要至少 8 个有效采样点"
        property real hoverX: -1
        property bool hovering: false
        onSeriesChanged: requestPaint()
        onModeChanged: requestPaint()
        onMinimumChanged: requestPaint()
        onMaximumChanged: requestPaint()
        onLabelPeaksChanged: requestPaint()
        onDecibelsChanged: requestPaint()
        onRightInsetChanged: requestPaint()
        onForceHoverChanged: requestPaint()
        onVisibleChanged: if (visible) requestPaint()
        onHoverXChanged: requestPaint()
        onHoveringChanged: requestPaint()
        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.NoButton
            onPositionChanged: m => { specCanvas.hoverX = m.x; specCanvas.hovering = true }
            onExited: specCanvas.hovering = false
        }
        onPaint: {
            const c=getContext("2d")
            c.reset()
            c.fillStyle=Theme.plotBg; c.fillRect(0,0,width,height)
            c.font="11px monospace"; c.fillStyle=Theme.muted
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
            const padL=56, padR=Math.max(36, rightInset + 36), padT=20, padB=26
            const pw=Math.max(40,width-padL-padR), ph=Math.max(40,height-padT-padB)
            const x=f=>padL+pw*(f-l)/(h-l)
            const y=v=>padT+ph*(high-v)/(high-low)
            c.strokeStyle=Theme.grid; c.lineWidth=1
            for (let k=0;k<=4;k++) {
                const f=l+(h-l)*k/4, v=low+(high-low)*k/4
                const gx=Math.floor(x(f))+0.5, gy=Math.floor(y(v))+0.5
                c.beginPath(); c.moveTo(gx,padT); c.lineTo(gx,height-padB)
                c.moveTo(padL,gy); c.lineTo(width-padR,gy); c.stroke()
                c.fillStyle=Theme.muted
                c.fillText(Math.round(f)+"Hz",gx-12,height-8)
                const yLbl = Math.abs(v) < 1e-12 ? "0" : (Math.abs(v) < 0.001 || Math.abs(v) >= 1e5 ? v.toExponential(1) : Number(v.toPrecision(3)).toString())
                c.fillText(yLbl,6,gy+4)
            }
            traces.forEach((s,j)=>{
                const col = root.lineColors[j%root.lineColors.length]
                c.strokeStyle=col; c.fillStyle=col; c.lineWidth=1.5
                c.beginPath()
                let first=true
                bins(s,(f,v)=>{if(first)c.moveTo(x(f),y(v));else c.lineTo(x(f),y(v));first=false})
                c.stroke()
                if (labelPeaks) {
                    const usedYs = []
                    for (const p of s.peaks) {
                        if (p[0] < l || p[0] > h) continue
                        const px = x(p[0]), py = y(p[1])
                        if (usedYs.some(uy => Math.abs(uy - py) < 18)) continue
                        usedYs.push(py)
                        c.beginPath(); c.arc(px, py, 3, 0, Math.PI * 2); c.fill()
                        const fStr = p[0] < 10 ? p[0].toFixed(1) : Number(p[0].toPrecision(4)).toString()
                        const aStr = Math.abs(p[1]) < 0.001 ? p[1].toExponential(1) : Number(p[1].toPrecision(3)).toString()
                        c.fillText(fStr+"Hz ("+aStr+(decibels?" dB":"")+")", px + 6, py + 4)
                        if (usedYs.length >= 4) break
                    }
                }
            })
            const hx = hovering ? hoverX : (forceHover ? (padL + pw * 0.58) : -1)
            if ((hovering || forceHover) && hx >= padL && hx <= width - padR) {
                const hf = l + (h - l) * (hx - padL) / pw
                c.save()
                c.setLineDash([4, 4])
                c.strokeStyle = Theme.withAlpha(Theme.fg, 0.55)
                c.lineWidth = 1
                c.beginPath(); c.moveTo(hx, padT); c.lineTo(hx, height - padB); c.stroke()
                c.setLineDash([])
                const lbl = "f = " + hf.toFixed(2) + " Hz"
                c.fillStyle = Theme.fg
                c.fillText(lbl, Math.min(width - padR - 95, hx + 6), padT + 14)
                c.restore()
            }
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
        const xy = panels.itemAt(panels.count-1)
        xy.dropCanvas.updateXy({x_var:waveChoices[0],y_var:waveChoices[1]})
        xy.showXY()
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
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        id: sourceDialog
        parent: Overlay.overlay
        title: "声明位置 · 本地源码"
        anchors.centerIn: parent
        width: Math.min(root.width - 24, 920)
        height: Math.min(root.height - 24, 620)
        modal: true
        background: GlassPanel {}
        header: Rectangle {
            implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "声明位置 · 本地源码"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Item { visible: false; height: 0 }
        contentItem: ColumnLayout {
            spacing: 8
            Label {
                id: sourceLocation
                Layout.fillWidth: true
                color: Theme.accent
                font.family: "monospace"
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 10
                color: Theme.plotBg
                border.color: Theme.glassBorder
                ScrollView {
                    anchors.fill: parent
                    anchors.margins: 6
                    clip: true
                    TextArea {
                        id: sourceText
                        readOnly: true
                        selectByMouse: true
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.NoWrap
                        font.family: "monospace"
                        color: Theme.fg
                        background: null
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                PillButton {
                    compact: true
                    text: "复制文件路径和行号"
                    onClicked: root.recording.copyTable(sourceLocation.text)
                }
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "primary"; text: "关闭"; onClicked: sourceDialog.close() }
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
        if (live && hudRows.length && channelIds(hudRows[0])[0]>=0) {
            const row = list.itemAtIndex(0)
            if (!row || !row.displayValue || (!replay && row.displayValue==="—")) return ""
            console.info("Watch preview",row.displayValue)
            const old = watches
            row.formatBox.currentIndex = formats.indexOf("hex")
            row.formatBox.activated(row.formatBox.currentIndex)
            if (hudRows[0].editedDisplayFormat !== "hex") return ""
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
            const before=watches, oldHud=hudVarNames
            addWatch(pair[0],pair[0].dtype || "u8")
            if (watches[watches.length-1].name!==pair[0].watch_name) return ""
            watches=before
            hudVarNames=oldHud
            syncLiveWatches()
        }
        const candidate = data.symbols.find(r => !r.ambiguous && r.size > 0 && r.size <= 65536 &&
                                      !watches.some(w => w.name === r.name))
        if (candidate) {
            const before = watches, oldHud = hudVarNames
            addWatch(candidate, "u8")
            if (watches.length !== before.length + 1 || watches[watches.length-1].ref[0] < 0) return ""
            watches = before
            hudVarNames = oldHud
            syncLiveWatches()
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
                id: topbarRow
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
                    implicitWidth: Math.min(Math.max(54, chipRow.implicitWidth + 8), Math.max(120, root.width * 0.36))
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
                            // Single shared context menu hosted outside Repeater delegates
                            ThemedMenu {
                                id: sharedChipMenu
                                property int targetIndex: -1
                                readonly property var targetPanel: targetIndex >= 0 ? panels.itemAt(targetIndex) : null
                                ThemedMenuItem { text: "置于顶层"; onTriggered: if (sharedChipMenu.targetIndex >= 0) stage.activate(sharedChipMenu.targetIndex) }
                                ThemedMenuItem {
                                    text: sharedChipMenu.targetPanel?.zone === "full" ? "还原窗口" : "最大化"
                                    onTriggered: if (sharedChipMenu.targetIndex >= 0 && sharedChipMenu.targetPanel) stage.snap(sharedChipMenu.targetIndex, sharedChipMenu.targetPanel.zone === "full" ? "" : "full")
                                }
                                ThemedMenuItem { text: "最小化"; onTriggered: if (sharedChipMenu.targetIndex >= 0) stage.minimize(sharedChipMenu.targetIndex) }
                                ThemedMenu {
                                    id: sharedSnapMenu
                                    title: "贴靠分屏"
                                    Instantiator {
                                        model: stage.zoneLabels
                                        delegate: ThemedMenuItem {
                                            required property int index
                                            required property string modelData
                                            text: modelData
                                            checkable: true
                                            checked: sharedChipMenu.targetPanel?.zone === stage.zones[index]
                                            onTriggered: if (sharedChipMenu.targetIndex >= 0) stage.snap(sharedChipMenu.targetIndex, stage.zones[index])
                                        }
                                        onObjectAdded: (i, item) => sharedSnapMenu.insertItem(i, item)
                                        onObjectRemoved: (i, item) => sharedSnapMenu.removeItem(item)
                                    }
                                }
                                ThemedMenuSeparator {}
                                ThemedMenuItem { text: "关闭窗口"; onTriggered: if (sharedChipMenu.targetIndex >= 0) stage.closeWindow(sharedChipMenu.targetIndex) }
                            }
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
                                    onClicked: { tabs.currentIndex = 2; stage.toggle(index) }
                                    function testSnap() {
                                        sharedChipMenu.targetIndex = chip.index
                                        sharedChipMenu.popup(chip, 0, chip.height)
                                        sharedSnapMenu.itemAt(8).triggered()
                                        sharedChipMenu.close()
                                    }
                                    TapHandler {
                                        acceptedButtons: Qt.RightButton
                                        onTapped: {
                                            sharedChipMenu.targetIndex = chip.index
                                            sharedChipMenu.popup(chip, 0, chip.height)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Circular "+" FAB button (1:1 Python _open_add_component_menu — dark ThemedMenu, instant spawn!)
                PillButton {
                    id: arrangeButton
                    compact: true
                    highlighted: true
                    implicitWidth: 30
                    implicitHeight: 30
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 15
                    text: "+"
                    onClicked: newWinMenu.popup()
                    ThemedMenu {
                        id: newWinMenu
                        ThemedMenuItem { text: "📈 波形图"; onTriggered: { tabs.currentIndex = 2; stage.addWave([], 1) } }
                        ThemedMenuItem { text: "🧊 3D 姿态"; onTriggered: { tabs.currentIndex = 2; stage.addPose([]) } }
                        ThemedMenuItem { text: "🎯 XY 相图"; onTriggered: { tabs.currentIndex = 2; stage.addXY() } }
                        ThemedMenuItem { text: "📊 FFT 频谱"; onTriggered: { tabs.currentIndex = 2; stage.addSpectrum() } }
                        ThemedMenuSeparator {}
                        ThemedMenuItem { text: "🔧 外设寄存器 (SVD)"; onTriggered: { tabs.currentIndex = 2; stage.addSvd() } }
                        ThemedMenuItem { text: "🧱 内存监视 (Hex)"; onTriggered: { tabs.currentIndex = 2; stage.addMem() } }
                        ThemedMenuItem { text: "📡 RTT 终端"; onTriggered: { tabs.currentIndex = 2; stage.addRtt() } }
                        ThemedMenuItem { text: "🩺 HardFault 一键诊断…"; onTriggered: faultDialog.open() }
                        ThemedMenuItem { text: "🤖 AI 调试接口…"; onTriggered: aiBridgeDialog.open() }
                        ThemedMenuSeparator {}
                        ThemedMenuItem { text: "📂 导入 CSV 数据回放…"; onTriggered: csvImportDialog.open() }
                        ThemedMenuSeparator {}
                        ThemedMenuItem { text: "📁 打开工程 (.livedebug)…"; onTriggered: openProjFileDialog.open() }
                        ThemedMenuItem { text: "💾 保存工程 (.livedebug)…"; onTriggered: saveDialog.open() }
                        ThemedMenuItem {
                            text: "🔄 立即热重载 ELF"
                            enabled: root.targetProbe !== "mock" && (root.targetElf || "").trim().length > 0
                            onTriggered: root.reloadElfNow()
                        }
                        ThemedMenuSeparator {}
                        ThemedMenu {
                            id: arrangeMenu
                            title: "📐 窗口分屏整理"
                            enabled: panels.count > stage.closed.length
                            ThemedMenuItem { text: "左右并排"; onTriggered: stage.arrange("h") }
                            ThemedMenuItem { text: "四分网格"; onTriggered: stage.arrange("grid") }
                            ThemedMenuItem { text: "层叠浮动"; onTriggered: stage.arrange("cascade") }
                            ThemedMenuSeparator {}
                            ThemedMenuItem { text: "还原工程布局"; onTriggered: stage.restore() }
                        }
                    }
                }

                Item { Layout.fillWidth: true }

                // Right-side primary debug controls (1:1 Python Connect/Disconnect/Run/Pause/Stop/Reset)
                PillButton {
                    compact: true
                    implicitHeight: 32
                    variant: root.connected ? "ok" : "primary"
                    text: root.connected ? "断开" : "连接 ▾"
                    onClicked: {
                        if (root.connected) {
                            root.disconnectInPlaceNow()
                        } else if (root.targetProbe === "mock") {
                            root.connectInPlaceNow(false, false)
                        } else {
                            connMenu.popup()
                        }
                    }
                    ThemedMenu {
                        id: connMenu
                        ThemedMenuItem {
                            text: "Download & Reset"
                            onTriggered: root.connectInPlaceNow(false, true)
                        }
                        ThemedMenuItem {
                            text: "Attach"
                            onTriggered: root.connectInPlaceNow(false, false)
                        }
                        ThemedMenuSeparator {}
                        ThemedMenuItem {
                            text: "离线模拟 (Mock)"
                            onTriggered: {
                                root.targetProbe = "mock"
                                root.connectInPlaceNow(false, false)
                            }
                        }
                        ThemedMenuItem {
                            text: "目标与工程配置…"
                            onTriggered: targetPopover.open()
                        }
                    }
                }
                PillButton {
                    id: topbarRunBtn
                    compact: true
                    implicitHeight: 32
                    variant: root.connected && !root.collecting ? "primary" : "tonal"
                    enabled: root.connected && !root.failure && !root.collecting
                    text: "▶ 运行"
                    onClicked: {
                        root.recording.run(true)
                        topbarRow.hardwarePaused = false
                        root.collecting = true
                        root.exitTimeMachine(true)
                        root.bumpAllTicks()
                        root.notify("已运行 · 采集中")
                    }
                }
                PillButton {
                    id: topbarPauseBtn
                    compact: true
                    implicitHeight: 32
                    enabled: root.connected && !root.failure
                    text: topbarRow.hardwarePaused ? "▶ 恢复" : "‖ 暂停"
                    onClicked: {
                        const next = !topbarRow.hardwarePaused
                        const err = root.recording.setPaused(next)
                        if (err) root.notify("暂停切换失败 · " + err)
                        else {
                            topbarRow.hardwarePaused = next
                            if (next) {
                                if (root.recording.duration() > 0.002) root.tmBarVisible = true
                                root.notify(root.isHardware ? "MCU 已暂停 (Halt)" : "已暂停采集")
                            } else {
                                root.exitTimeMachine(true)
                                root.notify(root.collecting ? "已恢复采集" : "已恢复运行")
                            }
                        }
                    }
                }
                PillButton {
                    id: topbarStopBtn
                    compact: true
                    implicitHeight: 32
                    variant: "tonal"
                    enabled: root.connected && !root.failure && root.collecting
                    text: "■ 停止"
                    onClicked: {
                        root.collecting = false
                        topbarRow.hardwarePaused = false
                        root.recording.run(false)
                        if (root.recording.duration() > 0.002) root.tmBarVisible = true
                        root.bumpAllTicks()
                        root.notify("已停止采集（保持探针连接）")
                    }
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    enabled: root.connected && !root.failure && root.isHardware
                    text: "复位 ▾"
                    onClicked: resetMenu.popup()
                    ThemedMenu {
                        id: resetMenu
                        ThemedMenuItem {
                            text: "Reset & Run（复位并运行）"
                            onTriggered: {
                                const err = root.recording.resetTarget(false)
                                if (!err) topbarRow.hardwarePaused = false
                                root.notify(err ? ("复位失败 · " + err) : "已执行目标板运行复位")
                            }
                        }
                        ThemedMenuItem {
                            text: "Reset & Halt（复位并暂停）"
                            onTriggered: {
                                const err = root.recording.resetTarget(true)
                                if (!err) topbarRow.hardwarePaused = true
                                root.notify(err ? ("复位失败 · " + err) : "MCU 复位暂停 (Halt)")
                            }
                        }
                    }
                }
                RecordButton {
                    onActivity: (message, level) => root.appendLog(message, level)
                    id: recordBtn
                    objectName: "recordButton"
                    backend: root.recording
                    collecting: root.collecting
                    visible: false
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    text: "故障诊断"
                    onClicked: faultDialog.open()
                }
                PillButton {
                    compact: true
                    implicitHeight: 32
                    text: "AI 接口"
                    onClicked: aiBridgeDialog.open()
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitWidth: 32
                    implicitHeight: 32
                    leftPadding: 0; rightPadding: 0
                    text: "⚙"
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
                    text: "监视列表 (" + root.hudRows.length + ")"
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
                    visible: tabs.currentIndex === 0 && root.isHardware
                    checked: root.writeUnlocked
                    text: "允许写入"
                    onToggled: {
                        root.writeUnlocked = checked
                        root.appendLog(checked ? "已解锁变量写入" : "已锁定变量写入", checked ? "warn" : "info")
                    }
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
                color: Theme.bgImage.length > 0 ? "transparent" : Theme.winBg
                clip: true
                AuraBackdrop {
                    anchors.fill: parent
                    visible: !Theme.bgImage.length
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
                    root.pruneWatches()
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
                    root.extraWindows=root.extraWindows.concat([{kind:"xy",win_id:"xy-"+n,short_tag:"XY"+n,
                        title:"XY 相图 "+n,state:{x_var:"",y_var:""},float_rect:[42,30,620,420]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addSpectrum() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="fft-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"fft",win_id:"fft-"+n,short_tag:"FFT"+n,
                        title:"FFT 频谱 "+n,state:{vars:[]},float_rect:[34,24,660,410]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function addSvd(preferMock) {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="svd-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"svd",win_id:"svd-"+n,short_tag:"SVD"+n,
                        title:"外设寄存器 "+n,state:{svd_path:"",use_mock_svd:!!preferMock,periph_name:"",search:"",auto:false,include_side_effects:false},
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
                        title:"RTT 终端 "+n,state:{cb_addr:"",ts:false,autoscroll:true,stream_enabled:false,stream_proto:"justfloat",stream_dtype:"f32",stream_channels:3,stream_hdr:"",stream_tail:"",up_idx:0,down_idx:0,hex_send:false,eol:"\r\n"},
                        float_rect:[50,36,740,440]}])
                    panelRows.append({slot:i})
                    activate(i)
                }
                function restore() {
                    if (root.extraWindows.length) panelRows.remove(root.profile.windows.length,root.extraWindows.length)
                    root.extraWindows=[]
                    closed=[]
                    for (let i=0;i<panels.count;i++) panels.itemAt(i).restore()
                    root.pruneWatches(true,true)
                    reloadMeshes()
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
                                fft:i>=root.profile.windows.length && w.kind==="fft" ? Object.assign({},w.state,p.fftEdits || {}) : p.fftEdits, axis:p.axis, renderStyle:p.renderStyle, plots:p.plots ?? (i>=root.profile.windows.length && w.kind==="wave" ? w.state : null), waveSeconds:p.waveSeconds, camera:p.camera, poseBounds:p.poseBoundsEdits, minimized:p.hidden, active:focused===i && !p.hidden}
                    })
                }
                ListModel { id: panelRows }
                Component.onCompleted: {
                    for (let i=0;i<root.profile.windows.length;++i) panelRows.append({slot:i})
                    reloadMeshes()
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
                        function setDrawerOpen(open) {
                            body.waveDrawerOpen = open && body.wave
                            body.poseDrawerOpen = open && body.pose
                            body.xyDrawerOpen = open && body.xy
                            body.fftDrawerOpen = open && body.spectrum
                        }
                        function drawerReady() {
                            const drawer = body.wave ? waveDrawer : body.pose ? poseDrawer : body.xy ? xyDrawer : fftDrawer
                            return drawer.visible && drawer.drawerProgress >= 0.999 && Math.abs(drawer.x + drawer.width - body.width) < 1
                        }
                        function waveDrawerSpan() {
                            return timeline.seconds
                        }
                        function clearMarksForTest() {
                            timeline.marks = []
                        }
                        function markCount() {
                            return timeline.marks.length
                        }
                        function placeTestAb(f0, f1) {
                            timeline.marks = [timeline.timeAt(f0), timeline.timeAt(f1)]
                        }
                        readonly property alias dropCanvas: body
                        readonly property alias menuTimeline: timeline
                        readonly property alias menuStats: stats
                        readonly property alias menuMouse: waveMouse
                        readonly property alias menuLimits: limitsDialog
                        readonly property alias menuFit: fitDialog
                        readonly property alias menuOverlay: fitOverlay
                        function bindingsList() {
                            if (body.wave || body.spectrum) return body.selected
                            if (body.xy) return [body.xyConfig.x_var,body.xyConfig.y_var].filter(Boolean)
                            if (body.pose) return body.poseObjectsList.reduce((list,o) =>
                                list.concat(root.poseKeys.map(k => o[k]).filter(Boolean)), [])
                            return []
                        }
                        function hasAiCurve(n) { return body.bound.includes(root.names.indexOf(n)) }
                        function aiConfigure(kind,a,vars) {
                            if (kind==="xy") {
                                const xy={}
                                if (a.x_var) xy.x_var=a.x_var
                                if (a.y_var) xy.y_var=a.y_var
                                if (a.win_secs>0) xy.win_secs=a.win_secs
                                body.updateXy(xy)
                            } else if (kind==="pose") {
                                const objs=(poseEdits ?? body.stateData.pose_objects ?? []).slice()
                                const j=a.add_object ? objs.length : Number(a.object_idx || 0)
                                if (!Number.isInteger(j) || j<0 || j>=10) throw Error("invalid object_idx")
                                while (objs.length<=j) objs.push({mode:"四元数 (wxyz)",model:"正方体",fill:"实心",size:"0.5",trail:"1.0"})
                                const o=Object.assign({},objs[j])
                                if (a.mode) o.mode=a.mode
                                if (a.shape) o.model=({cube:"正方体",sphere:"球"})[a.shape] || a.shape
                                if (a.model_path) { o.file=a.model_path; o.model="文件" }
                                const keys={q_single:"q",q_w:"qw",q_x:"qx",q_y:"qy",q_z:"qz",e_single:"e",e_roll:"roll",e_pitch:"pitch",e_yaw:"yaw",pos_x:"px",pos_y:"py",pos_z:"pz"}
                                for (const k of Object.keys(a.bindings || {})) o[keys[k] || k]=a.bindings[k]
                                if (a.trail!==undefined) o.trail=a.trail?"1.0":"0"
                                objs[j]=o
                                updatePose(objs)
                                if (a.follow!==undefined) { scene.follow=a.follow?j:-1; storeCamera() }
                                scene.requestPaint()
                            } else if (kind==="fft") {
                                for (const n of vars) autoIncludeVar(n)
                                if (a.win_secs>0) body.updateFft({win_secs:a.win_secs})
                            } else {
                                if (a.subplot_count!==undefined) body.configure(Math.max(1,Math.min(4,Math.trunc(a.subplot_count))),body.selected,(n,i,p)=>p)
                                for (const n of vars) {
                                    const pane=a.subplots?.[n] ?? a.subplot
                                    if (pane!==undefined) assignVarToPane(n,pane)
                                    else autoIncludeVar(n)
                                    if (a.normalize!==undefined) {
                                        const next=Object.assign(Object.create(null),body.norms)
                                        next[n]=!!a.normalize
                                        body.editAxis({channel_norm:next})
                                    }
                                }
                                if (a.win_secs>0) { timeline.seconds=Math.max(0.1,a.win_secs); storeWave() }
                            }
                        }
                        function autoIncludeVar(varName) {
                            if (!varName) return
                            if (body.wave) {
                                if (!body.selected.includes(varName))
                                    body.configure(body.panes, body.selected.concat([varName]), (n, i, p) => n === varName ? 0 : p)
                            } else if (body.spectrum) {
                                if (!body.selected.includes(varName))
                                    body.updateFft({vars: body.selected.concat([varName])})
                            }
                        }
                        function assignVarToPane(varName, paneIdx) {
                            if (!body.wave || !varName) return
                            const tp = Math.max(0, Math.min(3, Math.trunc(Number(paneIdx) || 0)))
                            const nextPanes = Math.max(body.panes, tp + 1)
                            const nextVars = body.selected.includes(varName) ? body.selected : body.selected.concat([varName])
                            body.configure(nextPanes, nextVars, (n, i, p) => n === varName ? tp : p)
                        }
                        function toggleVarNorm(varName) {
                            if (!body.wave || !varName) return
                            body.toggleNorm(varName)
                        }
                        function bindPoseSlot(slot, varName) {
                            if (!body.pose || !varName) return
                            const objs = (panel.poseEdits ?? body.stateData.pose_objects ?? []).slice()
                            if (!objs.length)
                                objs.push({mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"})
                            const idx = Math.min(body.poseSlot, objs.length - 1)
                            const next = Object.assign({}, objs[idx])
                            if (slot === "q") next.mode = "四元数 (wxyz)"
                            else if (slot === "e") next.mode = "欧拉角 (RYP)"
                            else if (slot === "r9") next.mode = "旋转矩阵 (3×3)"
                            else if (slot === "m4") next.mode = "齐次矩阵 (4×4)"
                            else if (["roll","yaw","pitch"].includes(slot)) next.mode = "欧拉角 (R·Y·P)"
                            else if (["qw","qx","qy","qz"].includes(slot)) next.mode = "四元数 (W·X·Y·Z)"
                            next[slot] = varName
                            objs[idx] = next
                            panel.updatePose(objs)
                            scene.requestPaint()
                        }
                        function showXY() {
                            if (!body.xy) return false
                            stage.activate(index)
                            body.xyDrawerOpen = true
                            body.xyDrawerOpen = false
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
                        readonly property int waveCurveCount: curves.count
                        function checkWave() { return !body.wave || ((!root.live || timeline.testView()) && body.checkPanes()) }
                        property var poseEdits: null
                        property var poseBoundsEdits: null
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
                        function updatePose(objects, forceReload) {
                            const old=poseEdits ?? body.stateData.pose_objects ?? []
                            poseEdits=objects
                            root.pruneWatches()
                            // Removing an earlier object also changes file mesh slot indices.
                            if (forceReload || (old.concat(objects).some(o=>o.model==="文件") &&
                                    poseDialog.meshKeys(old)!==poseDialog.meshKeys(objects)))
                                stage.reloadMeshes()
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
                            poseBoundsEdits = null
                            body.poseBounds = ({})
                            camera = null
                            scene.follow = body.stateData.follow_idx ?? -1
                            scene.rotateWith = !!body.stateData.follow_rot
                            scene.az = body.stateData.az ?? -60
                            scene.el = body.stateData.el ?? 25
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
                        property bool dragging: false
                        readonly property bool animateBounds: !dragging && Theme.animMs > 0
                        Behavior on x { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                        Behavior on y { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                        Behavior on width { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                        Behavior on height { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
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
                                text: panel.modelData.title || panel.modelData.kind || ""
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
                                        panel.dragging = true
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
                                        panel.dragging = false
                                        cursorShape = Qt.OpenHandCursor
                                        if (stage.preview) panel.zone = stage.preview
                                        stage.preview = ""
                                        topSnapBar.shown = false
                                        topSnapBar.hoverZone = ""
                                    }
                                    onCanceled: {
                                        panel.dragging = false
                                        cursorShape = Qt.OpenHandCursor
                                        stage.preview = ""
                                        topSnapBar.shown = false
                                        topSnapBar.hoverZone = ""
                                    }
                                    onDoubleClicked: { panel.dragging = false; stage.snap(panel.index, panel.zone === "full" ? "" : "full") }
                                }
                            }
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
                                onClicked: stage.closeWindow(panel.index)
                            }
                        }
                        Dialog {
                            enter: PopupMotion {}
                            exit: PopupMotion { closing: true }
                            id: fft
                            parent: Overlay.overlay
                            anchors.centerIn: parent
                            width: Math.min(root.width-24,940)
                            height: Math.min(root.height-24,680)
                            title: "A/B 区间频谱分析 (FFT)"
                            modal: true
                            background: GlassPanel {}
                            header: Rectangle {
                                implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
                                Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
                                Label { anchors.centerIn: parent; text: "A/B 区间频谱分析 (FFT)"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                            }
                            footer: Item { visible: false; height: 0 }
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
                                spacing: 8
                                RowLayout {
                                    ThemedComboBox {
                                        id: signalBox
                                        Layout.fillWidth: true
                                        model: ["全部通道"].concat(body.bound.map(i=>root.waveNames[i]))
                                        onActivated: fft.analyze()
                                    }
                                    ThemedComboBox { id: windowBox; model: ["Hann","Hamming","Blackman","矩形"]; onActivated: fft.analyze() }
                                    ThemedCheckBox { id: removeDc; text: "去直流"; checked: true; onToggled: fft.analyze() }
                                    ThemedCheckBox { id: useDb; text: "dB"; onToggled: fft.analyze() }
                                    ThemedCheckBox { id: annotate; text: "标峰"; checked: true; onToggled: chart.requestPaint() }
                                }
                                RowLayout {
                                    ThemedComboBox { id: band; model: ["自动频段","完整频段","自定义 Hz"]; onActivated: chart.requestPaint() }
                                    ThemedTextField { id: minHz; visible: band.currentIndex===2; text:"0"; Layout.preferredWidth:85; onTextChanged: if (visible) chart.requestPaint() }
                                    ThemedTextField { id: maxHz; visible: band.currentIndex===2; text:"50"; Layout.preferredWidth:85; onTextChanged: if (visible) chart.requestPaint() }
                                    Label {
                                        Layout.fillWidth: true
                                        elide: Text.ElideRight
                                        color: Theme.muted
                                        text: fft.series.some(s=>s.archived) ? "含压缩归档，频谱为估算值" :
                                              timeline.marks.length>=2 ? "区间 "+timeline.marks.slice(0,2).map(t=>t.toFixed(4)).join(" → ")+" s" : ""
                                    }
                                    PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: fft.close() }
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
                                        background: Rectangle {color: Theme.headBg}
                                    }
                                }
                            }
                        }
                        Rectangle {
                            id: stats
                            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                            visible: body.wave && timeline.marks.length >= 2
                            property bool folded: false
                            readonly property real tA: visible ? timeline.marks[0] : 0
                            readonly property real tB: visible ? timeline.marks[1] : 0
                            readonly property var dtPair: visible ? root.fmtDtInterval(tB - tA) : ["—", "—"]
                            readonly property color colA: Theme.isDark ? "#60A5FA" : "#1D5FD6"
                            readonly property color colB: Theme.isDark ? "#F5B841" : "#C46300"
                            height: visible ? (folded ? 38 : Math.min(panel.height * 0.36, 70 + Math.min(3, Math.max(1, stats.rows.length)) * 28)) : 0
                            color: Theme.headBg
                            clip: true
                            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.border }
                            readonly property var headings: [archived ? "变量 · 归档估算" : "变量","A","B","B − A","均值","RMS","峰峰值","最小值","最大值","点数"]
                            readonly property bool archived: visible && root.archiveEnd>0 &&
                                Math.min(timeline.marks[0],timeline.marks[1])<=root.archiveEnd
                            readonly property bool expired: visible && !root.replay &&
                                Math.min(timeline.marks[0],timeline.marks[1])<timeline.start
                            readonly property var rows: {
                                if (!visible || expired) return []
                                return body.bound.map(i=>{
                                    const factor=body.multiplier(i)
                                    const name=i>=root.names.length ? "|"+root.waveNames[i]+"|" : root.names[i]
                                    const values=root.recording.interval(i,timeline.marks[0],timeline.marks[1],body.style)
                                    return [name].concat(Array.from({length:9},(_,j)=>
                                        !isFinite(values[j]) ? "—" : j===8 ? String(values[j]) : root.numberText(values[j]*factor)))
                                })
                            }
                            readonly property var rowColors: {
                                if (!visible || expired) return []
                                return body.bound.map((i, idx) => body.owners[i]?.color || root.lineColors[idx % root.lineColors.length])
                            }
                            function signedDelta(raw) {
                                if (!raw || raw === "—") return "—"
                                const n = Number(raw)
                                return isFinite(n) && n > 0 ? ("+" + raw) : raw
                            }
                            function tableText() {
                                return [headings].concat(rows).map(row=>row.join("\t")).join("\n")
                            }
                            ColumnLayout {
                                anchors { fill: parent; leftMargin: 10; rightMargin: 10; topMargin: 6; bottomMargin: 6 }
                                spacing: 4
                                // Header row: A / B / Δt / 1/Δt pills + Fit / FFT / Swap / Fold / Clear (1:1 Python qt_wave.py)
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Repeater {
                                        model: [
                                            {txt: "A  " + stats.tA.toFixed(4) + "s", fg: stats.colA, bg: Theme.withAlpha(stats.colA, 0.16)},
                                            {txt: "B  " + stats.tB.toFixed(4) + "s", fg: stats.colB, bg: Theme.withAlpha(stats.colB, 0.16)},
                                            {txt: "Δt  " + stats.dtPair[0], fg: Theme.fg, bg: Theme.withAlpha(Theme.accent, 0.18)},
                                            {txt: "1/Δt  " + stats.dtPair[1], fg: Theme.accent, bg: Theme.withAlpha(Theme.accent, 0.12)}
                                        ]
                                        Rectangle {
                                            required property var modelData
                                            implicitHeight: 24
                                            implicitWidth: pillLbl.implicitWidth + 16
                                            radius: 7
                                            color: modelData.bg
                                            Label {
                                                id: pillLbl
                                                anchors.centerIn: parent
                                                text: modelData.txt
                                                color: modelData.fg
                                                font.family: "monospace"
                                                font.pixelSize: 11
                                                font.bold: true
                                                textFormat: Text.PlainText
                                            }
                                        }
                                    }
                                    Label {
                                        visible: stats.archived
                                        text: "归档估算"
                                        color: Theme.warn
                                        font.pixelSize: 11
                                    }
                                    Item { Layout.fillWidth: true }
                                    PillButton {
                                        compact: true; implicitHeight: 24; variant: "tonal"
                                        leftPadding: 10; rightPadding: 10
                                        text: "拟合"
                                        contentItem: Row {
                                            spacing: 5
                                            Canvas {
                                                width: 12; height: 12; anchors.verticalCenter: parent.verticalCenter
                                                onPaint: {
                                                    const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                                                    ctx.strokeStyle = Theme.accent; ctx.lineWidth = 1.4
                                                    ctx.beginPath(); ctx.moveTo(1,9.5); ctx.lineTo(4.2,6.2); ctx.lineTo(7,7.6); ctx.lineTo(11,2.5); ctx.stroke()
                                                }
                                            }
                                            Label { anchors.verticalCenter: parent.verticalCenter; text: "拟合"; color: Theme.fg; font.pixelSize: 11; font.bold: true }
                                        }
                                        onClicked: { menuHost.target = panel; abFitMenu.popup(this,0,height) }
                                    }
                                    PillButton {
                                        compact: true; implicitHeight: 24; variant: "tonal"
                                        leftPadding: 10; rightPadding: 10
                                        text: "频谱分析"
                                        contentItem: Row {
                                            spacing: 5
                                            Canvas {
                                                width: 12; height: 12; anchors.verticalCenter: parent.verticalCenter
                                                onPaint: {
                                                    const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                                                    ctx.fillStyle = Theme.accent
                                                    ctx.fillRect(1, 6, 2.2, 5); ctx.fillRect(4.8, 2, 2.2, 9); ctx.fillRect(8.6, 4.5, 2.2, 6.5)
                                                }
                                            }
                                            Label { anchors.verticalCenter: parent.verticalCenter; text: "频谱分析"; color: Theme.fg; font.pixelSize: 11; font.bold: true }
                                        }
                                        onClicked: fft.open()
                                    }
                                    PillButton {
                                        compact: true; implicitHeight: 24; variant: "ghost"
                                        text: "⇄ 交换"
                                        onClicked: timeline.swap(0, 1)
                                    }
                                    PillButton {
                                        compact: true; implicitHeight: 24; implicitWidth: 26; leftPadding: 0; rightPadding: 0; variant: "ghost"
                                        text: stats.folded ? "▸" : "▾"
                                        onClicked: stats.folded = !stats.folded
                                    }
                                    PillButton {
                                        compact: true; implicitHeight: 24; variant: "ghost"
                                        text: "✕ 清除"
                                        onClicked: { timeline.marks = []; body.fitOverlayChannel = -1; body.fitOverlayData = null; fitOverlay.requestPaint() }
                                    }
                                }
                                // 7-column proportional header & rows (1:1 Python _COL_STRETCHES = 18:11:11:12:11:11:12)
                                ColumnLayout {
                                    visible: !stats.folded && !stats.expired
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    spacing: 2
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.leftMargin: 6; Layout.rightMargin: 6
                                        spacing: 6
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 18; text: "通道"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; text: "A 值"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; text: "B 值"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 12; horizontalAlignment: Text.AlignRight; text: "B − A"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; text: "均值 Mean"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; text: "RMS"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                        Label { Layout.fillWidth: true; Layout.preferredWidth: 12; horizontalAlignment: Text.AlignRight; text: "峰峰值 Pk-Pk"; color: Theme.muted; font.pixelSize: 11; font.bold: true }
                                    }
                                    ListView {
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        clip: true
                                        spacing: 2
                                        model: stats.rows
                                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                                        delegate: Rectangle {
                                            required property var modelData
                                            required property int index
                                            width: ListView.view.width
                                            height: 24
                                            radius: 6
                                            color: Theme.withAlpha(Theme.entryBg, 0.45)
                                            RowLayout {
                                                anchors { fill: parent; leftMargin: 6; rightMargin: 6 }
                                                spacing: 6
                                                RowLayout {
                                                    Layout.fillWidth: true; Layout.preferredWidth: 18; spacing: 5
                                                    Rectangle { width: 8; height: 8; radius: 4; color: stats.rowColors[index] || Theme.accent }
                                                    Label { Layout.fillWidth: true; text: modelData[0]; color: Theme.fg; font.pixelSize: 11; font.bold: true; elide: Text.ElideMiddle; textFormat: Text.PlainText }
                                                }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: modelData[1]; textFormat: Text.PlainText }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: modelData[2]; textFormat: Text.PlainText }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 12; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: stats.signedDelta(modelData[3]); textFormat: Text.PlainText }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: modelData[4]; textFormat: Text.PlainText }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 11; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: modelData[5]; textFormat: Text.PlainText }
                                                Label { Layout.fillWidth: true; Layout.preferredWidth: 12; horizontalAlignment: Text.AlignRight; font.family: "monospace"; font.pixelSize: 11; color: Theme.fg; text: modelData[6]; textFormat: Text.PlainText }
                                            }
                                        }
                                    }
                                }
                            }
                            Label {
                                visible: stats.expired && !stats.folded
                                anchors.centerIn: parent
                                text: "标尺已超出实时历史范围"
                                color: Theme.warn
                                font.pixelSize: 12
                            }
                        }
                        Item {
                            id: body
                            anchors { left: parent.left; right: parent.right; top: bar.bottom; bottom: stats.visible ? stats.top : parent.bottom; margins: body.wave ? 0 : 12 }
                            clip: true
                            readonly property var stateData: panel.modelData.state || {}
                            readonly property string style: panel.renderStyle ?? stateData.render_style ?? Theme.defaultWaveStyle
                            readonly property bool wave: panel.modelData.kind === "wave"
                            readonly property bool xy: panel.modelData.kind === "xy"
                            readonly property bool svd: panel.modelData.kind === "svd"
                            readonly property bool mem: panel.modelData.kind === "mem"
                            readonly property bool rtt: panel.modelData.kind === "rtt"
                            readonly property bool isDemoMode: root.inPlaceConnected
                                ? (root.targetProbe === "mock")
                                : (root.cliLiveSession && root.activeChannels.length > 0 && root.activeChannels[0].startsWith("[模拟]"))
                            readonly property bool isHardwareLive: root.isHardware
                            Rectangle {
                                anchors.fill: parent
                                z: -3
                                color: Theme.plotBg
                                visible: body.wave || body.pose || body.xy || body.spectrum
                            }
                            Loader {
                                id: rttLoader
                                anchors.fill: parent
                                active: body.rtt
                                visible: body.rtt
                                sourceComponent: RttView {
                                    onActivity: (message, level) => root.appendLog(message, level)
                                    backend: root.recording
                                    initialState: body.stateData
                                    symbols: root.liveSymbols
                                    demoMode: body.isDemoMode
                                    hardwareConnected: body.isHardwareLive
                                    collecting: root.collecting
                                    client: String(panel.modelData.win_id || ("rtt-"+panel.index))
                                    onReceivedFrames: names => {
                                        if (names) {
                                            root.dynamicChannels = names
                                            ++root.channelEpoch
                                        }
                                        ++root.tick
                                    }
                                    onEdited: patch => { panel.rttEdits = patch; stage.dirty = true }
                                }
                            }
                            Loader {
                                id: memLoader
                                anchors.fill: parent
                                active: body.mem
                                visible: body.mem
                                sourceComponent: MemView {
                                    onActivity: (message, level) => root.appendLog(message, level)
                                    backend: root.recording
                                    initialState: body.stateData
                                    symbols: root.liveSymbols
                                    demoMode: body.isDemoMode
                                    hardwareConnected: body.isHardwareLive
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
                                    onActivity: (message, level) => root.appendLog(message, level)
                                    backend: root.recording
                                    projectSource: root.projectSource
                                    initialState: body.stateData
                                    panelIndex: panel.index
                                    deviceHint: root.targetDevice
                                    demoMode: body.isDemoMode
                                    hardwareConnected: body.isHardwareLive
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
                                    function onSlowTickChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                    function onFractionChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                }
                                Connections {
                                    target: body
                                    function onXyConfigChanged() { if (trajectory.visible) trajectory.requestPaint() }
                                }
                                onPaint: {
                                    const c=getContext("2d")
                                    c.reset()
                                    c.fillStyle=Theme.plotBg; c.fillRect(0,0,width,height)
                                    const cfg=body.xyConfig, x=body.xyIndex(cfg.x_var), y=body.xyIndex(cfg.y_var)
                                    const padL=56, padR=xyDrawer.visible ? (xyDrawer.width + 44) : 28, padT=24, padB=26
                                    const w=width-padL-padR, h=height-padT-padB
                                    if (w<=0 || h<=0) return
                                    const end=root.recording.start()+root.recording.duration()*(root.browsing?root.fraction:1)
                                    const data=x<0 || y<0 ? null : JSON.parse(root.recording.xy(JSON.stringify({
                                        x:x,y:y,end:end,win_secs:cfg.win_secs,width:w,height:h,xscale:body.multiplier(x),yscale:body.multiplier(y),
                                        lock_bounds:cfg.lock_bounds,equal_aspect:cfg.equal_aspect,xmin:cfg.xmin,xmax:cfg.xmax,ymin:cfg.ymin,ymax:cfg.ymax})))
                                    c.font="11px monospace"
                                    c.fillStyle=Theme.muted
                                    if (!data) {
                                        c.fillText(x<0 || y<0 ? "请在右侧 XY 相图配置中选择 X / Y 变量" : "等待同步采样",padL+8,42)
                                        return
                                    }
                                    const [l,r,b,t]=data.bounds
                                    c.fillText("X: "+cfg.x_var+" ("+root.numberText(data.head[0])+")   Y: "+cfg.y_var+" ("+root.numberText(data.head[1])+")"+(data.archived?"   归档估算":""),padL+8,padT+12)
                                    c.save()
                                    c.translate(padL,padT)
                                    c.strokeStyle=Theme.grid; c.lineWidth=1
                                    for (let k=0;k<=4;k++) {
                                        const a=k/4
                                        const gx=Math.floor(a*w)+0.5, gy=Math.floor(a*h)+0.5
                                        c.beginPath(); c.moveTo(gx,0); c.lineTo(gx,h)
                                        c.moveTo(0,gy); c.lineTo(w,gy); c.stroke()
                                        c.fillStyle=Theme.muted
                                        c.fillText(root.fmtAxisTick(t-a*(t-b), t-b),-52,gy+4)
                                        c.fillText(root.fmtAxisTick(l+a*(r-l), r-l),gx-16,h+16)
                                    }
                                    c.beginPath(); c.rect(0,0,w,h); c.clip()
                                    c.strokeStyle=Theme.withAlpha(Theme.axis, 0.45)
                                    c.beginPath()
                                    if (l<0 && r>0) {const z=-l*w/(r-l); c.moveTo(z,0); c.lineTo(z,h)}
                                    if (b<0 && t>0) {const z=t*h/(t-b); c.moveTo(0,z); c.lineTo(w,z)}
                                    c.stroke()
                                    const pts=data.points
                                    c.strokeStyle=cfg.color
                                    for (let k=0;k<12;k++) {
                                        const a=Math.floor((pts.length-1)*k/12), z=Math.floor((pts.length-1)*(k+1)/12)
                                        c.globalAlpha=0.14+0.075*k
                                        c.lineWidth=k===11 ? 2.2 : 1.2
                                        c.beginPath(); c.moveTo(pts[a][0],pts[a][1])
                                        for (let j=a+1;j<=z;j++) c.lineTo(pts[j][0],pts[j][1])
                                        c.stroke()
                                    }
                                    c.globalAlpha=1
                                    const last=pts[pts.length-1]
                                    if (root.browsing) {
                                        const tmCol = Theme.isDark ? "#C084FC" : "#7C3AED"
                                        c.fillStyle = Theme.withAlpha(tmCol, 0.35)
                                        c.beginPath(); c.arc(last[0],last[1],9,0,Math.PI*2); c.fill()
                                        c.fillStyle = tmCol; c.strokeStyle = Theme.fg; c.lineWidth = 1.5
                                        c.beginPath(); c.arc(last[0],last[1],4.6,0,Math.PI*2); c.fill(); c.stroke()
                                    } else {
                                        c.strokeStyle="#FFFFFF"; c.lineWidth=2
                                        c.beginPath(); c.arc(last[0],last[1],4.5,0,Math.PI*2); c.stroke()
                                        c.fillStyle=cfg.color
                                        c.beginPath(); c.arc(last[0],last[1],2.5,0,Math.PI*2); c.fill()
                                    }
                                    c.restore()
                                    root.xyDrawn=true
                                }
                            }
                            property bool xyDrawerOpen: false
                            function updateXy(change) {
                                panel.xyEdits = Object.assign({}, panel.xyEdits || {}, change)
                                root.pruneWatches()
                                stage.dirty = true
                            }
                            ThemedColorDialog {
                                id: xyColorPicker
                                title: "选择 XY 轨迹颜色"
                                onAccepted: body.updateXy({color: selectedColor.toString()})
                            }
                            PillButton {
                                visible: body.xy
                                anchors { top: parent.top; right: xyDrawer.left; topMargin: 10; rightMargin: 12 - 13*xyDrawer.drawerProgress }
                                z: 20; compact: true; implicitHeight: 28
                                text: body.xyDrawerOpen ? "收起 ▸" : "⚙ XY"
                                onClicked: body.xyDrawerOpen = !body.xyDrawerOpen
                            }
                            GlassPanel {
                                id: xyDrawer
                                property real drawerProgress: body.xy && body.xyDrawerOpen ? 1 : 0
                                Behavior on drawerProgress { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                                visible: drawerProgress > 0.001
                                opacity: drawerProgress
                                anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: -width*(1-drawerProgress) }
                                width: Math.max(220, Math.min(326, Math.max(220, body.width - 56)))
                                z: 19; radius: 14
                                Rectangle {
                                    anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
                                    width: 14; color: Theme.glassPopup; z: -1
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    acceptedButtons: Qt.AllButtons
                                    hoverEnabled: true
                                    onWheel: w => w.accepted = true
                                }
                                ScrollView {
                                    id: xyScroll
                                    anchors.fill: parent; anchors.margins: 12
                                    clip: true; contentWidth: availableWidth
                                    ColumnLayout {
                                        width: xyScroll.availableWidth; spacing: 10
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "XY 相图配置"; color: Theme.fg; font.bold: true; font.pixelSize: 13 }
                                            Item { Layout.fillWidth: true }
                                        }
                                        Repeater {
                                            model: [{k:"x_var", l:"X 轴变量"}, {k:"y_var", l:"Y 轴变量"}]
                                            RowLayout {
                                                id: xyAxisRow
                                                required property var modelData
                                                Layout.fillWidth: true; spacing: 6
                                                Label { Layout.preferredWidth: 58; text: modelData.l; color: Theme.muted; font.pixelSize: 12 }
                                                ThemedTextField {
                                                    Layout.fillWidth: true; readOnly: true
                                                    text: body.xyConfig[xyAxisRow.modelData.k] || ""
                                                    placeholderText: "未选择（点选择）"
                                                }
                                                PillButton {
                                                    compact: true; variant: "primary"; text: "选择"
                                                    onClicked: symbolPalette.openForPick("选择 " + xyAxisRow.modelData.l, (row, dtype) => {
                                                        root.ensureSampledWatch(row, dtype)
                                                        const ed = {}; ed[xyAxisRow.modelData.k] = row.watch_name || row.name
                                                        body.updateXy(ed)
                                                    })
                                                }
                                                PillButton {
                                                    compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "×"
                                                    enabled: !!(body.xyConfig[xyAxisRow.modelData.k] || "")
                                                    onClicked: { const ed = {}; ed[xyAxisRow.modelData.k] = ""; body.updateXy(ed) }
                                                }
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 58; text: "轨迹时长"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true; from: 0.2; to: 600; stepSize: 1; decimals: 2; suffix: " s"
                                                value: Number(body.xyConfig.win_secs || 4)
                                                onValueEdited: v => body.updateXy({win_secs: v})
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 58; text: "比例"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox { text: "等比例 (1:1)"; checked: body.xyConfig.equal_aspect; onToggled: body.updateXy({equal_aspect: checked}) }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 58; text: "范围"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox { text: "锁定坐标范围"; checked: body.xyConfig.lock_bounds; onToggled: body.updateXy({lock_bounds: checked}) }
                                        }
                                        Repeater {
                                            model: [{l:"X 范围", lo:"xmin", hi:"xmax"}, {l:"Y 范围", lo:"ymin", hi:"ymax"}]
                                            RowLayout {
                                                id: bRow
                                                required property var modelData
                                                Layout.fillWidth: true; spacing: 6
                                                Label { Layout.preferredWidth: 58; text: modelData.l; color: Theme.muted; font.pixelSize: 12 }
                                                ThemedTextField {
                                                    Layout.preferredWidth: 68
                                                    text: String(body.xyConfig[bRow.modelData.lo])
                                                    onEditingFinished: { const v = Number(text); if (isFinite(v) && v < body.xyConfig[bRow.modelData.hi]) { const e = {lock_bounds: true}; e[bRow.modelData.lo] = v; body.updateXy(e) } }
                                                }
                                                Label { text: "~"; color: Theme.muted }
                                                ThemedTextField {
                                                    Layout.preferredWidth: 68
                                                    text: String(body.xyConfig[bRow.modelData.hi])
                                                    onEditingFinished: { const v = Number(text); if (isFinite(v) && v > body.xyConfig[bRow.modelData.lo]) { const e = {lock_bounds: true}; e[bRow.modelData.hi] = v; body.updateXy(e) } }
                                                }
                                                Item { Layout.fillWidth: true }
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 58; text: "颜色"; color: Theme.muted; font.pixelSize: 12 }
                                            PillButton {
                                                Layout.fillWidth: true; compact: true
                                                leftPadding: 20
                                                text: "轨迹颜色"
                                                onClicked: { xyColorPicker.selectedColor = body.xyConfig.color; xyColorPicker.open() }
                                                Rectangle {
                                                    anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                                                    width: 5; radius: 3; color: body.xyConfig.color
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            readonly property bool spectrum: panel.modelData.kind === "fft"
                            readonly property var fftConfig: Object.assign({vars:[],win_secs:2,window_fn:"Hann",
                                show_peaks:true,remove_dc:true,db_scale:false,freq_mode:"自动居中",fmin:0,fmax:125},
                                stateData,panel.fftEdits || {})
                            function updateFft(change) {
                                panel.fftEdits=Object.assign({},panel.fftEdits || {},change)
                                root.pruneWatches()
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
                                    if (!root.live || !body.bound.length) {
                                        if (results.length) { results = []; previous = "" }
                                        return
                                    }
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
                                    rightInset: fftDrawer.visible ? fftDrawer.width : 0
                                    forceHover: root.auditHoverForced
                                    mode: ["自动居中","全频段","手动范围"].indexOf(body.fftConfig.freq_mode)
                                    minimum: body.fftConfig.fmin
                                    maximum: body.fftConfig.fmax
                                    hint: body.selected.length ? "需要至少 16 个有效采样点" : "点击频谱配置添加变量"
                                }
                            }
                            property bool fftDrawerOpen: false
                            PillButton {
                                visible: body.spectrum
                                anchors { top: parent.top; right: fftDrawer.left; topMargin: 10; rightMargin: 12 - 13*fftDrawer.drawerProgress }
                                z: 20; compact: true; implicitHeight: 28
                                text: body.fftDrawerOpen ? "收起 ▸" : "⚙ 频谱"
                                onClicked: body.fftDrawerOpen = !body.fftDrawerOpen
                            }
                            GlassPanel {
                                id: fftDrawer
                                property real drawerProgress: body.spectrum && body.fftDrawerOpen ? 1 : 0
                                Behavior on drawerProgress { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                                visible: drawerProgress > 0.001
                                opacity: drawerProgress
                                anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: -width*(1-drawerProgress) }
                                width: Math.max(220, Math.min(320, Math.max(220, body.width - 56)))
                                z: 19; radius: 14
                                Rectangle {
                                    anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
                                    width: 14; color: Theme.glassPopup; z: -1
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    acceptedButtons: Qt.AllButtons
                                    hoverEnabled: true
                                    onWheel: w => w.accepted = true
                                }
                                ScrollView {
                                    id: fftScroll
                                    anchors.fill: parent; anchors.margins: 12
                                    clip: true; contentWidth: availableWidth
                                    ColumnLayout {
                                        width: fftScroll.availableWidth; spacing: 10
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "FFT 频谱配置"; color: Theme.fg; font.bold: true; font.pixelSize: 13 }
                                            Item { Layout.fillWidth: true }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "窗口变量"; color: Theme.muted; font.pixelSize: 12 }
                                            Item { Layout.fillWidth: true }
                                            PillButton {
                                                compact: true; variant: "primary"; text: "+ 添加变量"
                                                onClicked: symbolPalette.openForPick("添加 FFT 分析变量", (row, dtype) => {
                                                    root.ensureSampledWatch(row, dtype)
                                                    const wn = row.watch_name || row.name
                                                    if (!body.selected.includes(wn)) body.updateFft({vars: body.selected.concat([wn])})
                                                })
                                            }
                                        }
                                        Label {
                                            visible: body.spectrum && body.selected.length === 0
                                            Layout.fillWidth: true
                                            wrapMode: Text.Wrap
                                            color: Theme.muted
                                            font.pixelSize: 11
                                            text: "点击「+ 添加变量」选择分析信号"
                                        }
                                        Repeater {
                                            model: body.spectrum ? body.selected : []
                                            delegate: Rectangle {
                                                required property string modelData
                                                required property int index
                                                readonly property var owner: root.watches.find(w => (w.watch_name || w.name) === modelData) || ({})
                                                Layout.fillWidth: true; implicitHeight: 30; radius: 8
                                                color: Theme.withAlpha(Theme.entryBg, 0.72)
                                                border.color: Theme.withAlpha(Theme.border, 0.45)
                                                RowLayout {
                                                    anchors { fill: parent; leftMargin: 8; rightMargin: 6 }
                                                    spacing: 6
                                                    Rectangle { width: 8; height: 8; radius: 4; color: owner.color || root.lineColors[index % root.lineColors.length] }
                                                    Label { Layout.fillWidth: true; text: modelData; color: Theme.fg; font.pixelSize: 12; elide: Text.ElideMiddle; textFormat: Text.PlainText }
                                                    PillButton {
                                                        compact: true; variant: "ghost"; implicitWidth: 22; implicitHeight: 22; leftPadding: 0; rightPadding: 0; text: "×"
                                                        onClicked: body.updateFft({vars: body.selected.filter(n => n !== modelData)})
                                                    }
                                                }
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "频率范围"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["自动居中", "全频段", "手动范围"]
                                                currentIndex: Math.max(0, model.indexOf(body.fftConfig.freq_mode))
                                                onActivated: i => body.updateFft({freq_mode: model[i]})
                                            }
                                        }
                                        RowLayout {
                                            visible: body.fftConfig.freq_mode === "手动范围"
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "频段起止"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedTextField {
                                                Layout.preferredWidth: 64
                                                text: String(body.fftConfig.fmin)
                                                onEditingFinished: { const v = Number(text); if (isFinite(v) && v >= 0 && v < body.fftConfig.fmax) body.updateFft({fmin: v}) }
                                            }
                                            Label { text: "~"; color: Theme.muted }
                                            ThemedTextField {
                                                Layout.preferredWidth: 64
                                                text: String(body.fftConfig.fmax)
                                                onEditingFinished: { const v = Number(text); if (isFinite(v) && v > body.fftConfig.fmin) body.updateFft({fmax: v}) }
                                            }
                                            Label { text: "Hz"; color: Theme.muted; font.pixelSize: 11 }
                                            Item { Layout.fillWidth: true }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "分析窗"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true; from: 0.2; to: 60; stepSize: 0.5; decimals: 2; suffix: " s"
                                                value: Number(body.fftConfig.win_secs || 2)
                                                onValueEdited: v => body.updateFft({win_secs: v})
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "窗函数"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["Hann", "Hamming", "Blackman", "矩形"]
                                                currentIndex: Math.max(0, model.indexOf(body.fftConfig.window_fn))
                                                onActivated: i => body.updateFft({window_fn: model[i]})
                                            }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "纵轴"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox { text: "对数幅值 (dB)"; checked: body.fftConfig.db_scale; onToggled: body.updateFft({db_scale: checked}) }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "DC"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox { text: "去除直流偏置"; checked: body.fftConfig.remove_dc; onToggled: body.updateFft({remove_dc: checked}) }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 56; text: "峰值"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox { text: "标注主频峰值"; checked: body.fftConfig.show_peaks; onToggled: body.updateFft({show_peaks: checked}) }
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Item { Layout.fillWidth: true }
                                            PillButton {
                                                compact: true; variant: "ghost"; text: "重置全频段"
                                                onClicked: body.updateFft({freq_mode: "全频段"})
                                            }
                                            Item { Layout.fillWidth: true }
                                        }
                                    }
                                }
                            }
                            readonly property bool pose: panel.modelData.kind === "pose"
                            // Keep array components together, but preserve scalar names such as a[0].
                            readonly property var owners: root.waveOwners.map((w,i) =>
                                root.names[i] && selected.includes(root.names[i]) && root.arrayOwner(root.names[i])
                                ? Object.assign({},w,{name:root.names[i],watch_name:root.names[i],count:1}) : w)
                            readonly property var available: root.availableWaves.concat(selected.filter(n => root.arrayOwner(n)))
                            readonly property var selected: spectrum ? fftConfig.vars : (panel.plots?.vars ?? stateData.vars ?? root.profile.watch.filter(w => !w.is_struct).map(w => root.watchName(w)))
                            readonly property var groups: [...new Set(selected.filter(n=>available.includes(n)))]
                            readonly property int panes: panel.plots?.subplot_count ?? Math.max(1,Math.min(4,Number(stateData.subplot_count)||1))
                            readonly property real paneHeight: Math.max(1,(height-22)/panes)
                            property bool components: false
                            readonly property var bound: groups.reduce((ids,n) => {
                                const mag=root.magnitudes.indexOf(n)
                                if (!components && mag>=0) {
                                    const i=root.names.length+mag
                                    return owners[i]?.visible===false ? ids : ids.concat([i])
                                }
                                return ids.concat(root.names.map((_,i)=>(owners[i]?.watch_name || owners[i]?.name)===n && owners[i]?.visible!==false ? i : -1).filter(i=>i>=0))
                            }, [])
                            function multiplier(i) {
                                const owner = owners[i]
                                if (!owner) return 1
                                const oname = owner.watch_name || owner.name
                                const w=root.watches.find(w=>(w.watch_name || w.name)===oname) || owner
                                const q=/^q([1-9]|[1-5][0-9]|6[0-2])$/i.exec(w.fmt || "")
                                return q && /^[iu]/.test(w.dtype) ? Math.pow(2,-Number(q[1])) : 1
                            }
                            readonly property string yMode: panel.axis?.yscale_mode ?? stateData.yscale_mode ?? "当前Y"
                            readonly property real lower: panel.axis?.ymin_custom ?? stateData.ymin_custom ?? -1
                            readonly property real upper: panel.axis?.ymax_custom ?? stateData.ymax_custom ?? 1
                            readonly property bool normalizeAll: panel.axis?.force_normalize ?? stateData.force_normalize ?? false
                            readonly property var norms: panel.axis?.channel_norm ?? stateData.channel_norm ?? ({})
                            function normalized(w) {
                                if (!w) return normalizeAll
                                const key = w.watch_name || w.name || ""
                                return normalizeAll || (norms[key] ?? (!Array.isArray(stateData.vars) && !!w.normalized))
                            }
                            function editAxis(change) {
                                panel.axis=Object.assign({yscale_mode:yMode,ymin_custom:lower,ymax_custom:upper,
                                                        force_normalize:normalizeAll,channel_norm:norms},change)
                                stage.dirty=true
                            }
                            function toggleNorm(n) {
                                const next=Object.assign(Object.create(null),norms)
                                const owner = owners.find(w=>(w.watch_name || w.name)===n) || {name: n}
                                next[n]=!normalized(owner)
                                editAxis({channel_norm:next})
                            }
                            readonly property var scales: {
                                const frame=root.tick
                                const axes=Array.from({length:panes},()=>({lo:Infinity,hi:-Infinity,all:true}))
                                const raw={}
                                if (wave && visible && root.live) for (const i of bound) {
                                    const w=owners[i]
                                    if (!w) continue
                                    const a=axes[paneFor(w.watch_name || w.name)]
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
                                        const pad=(a.hi-a.lo)*(a.all?0.05:0.15)
                                        a.lo-=pad
                                        a.hi+=pad
                                    }
                                }
                                return {axes:axes,raw:raw}
                            }
                            function rangeFor(i) {
                                const w = owners[i]
                                const a=scales.axes[w ? paneFor(w.watch_name || w.name) : 0]
                                const factor=scales.raw[i] ? 1 : multiplier(i)
                                return [a.lo/factor,a.hi/factor].concat(scales.raw[i] || [])
                            }
                            Dialog {
                                enter: PopupMotion {}
                                exit: PopupMotion { closing: true }
                                id: limitsDialog
                                parent: Overlay.overlay
                                anchors.centerIn: parent
                                title: "锁定纵轴范围"
                                modal: true
                                background: GlassPanel {}
                                header: Rectangle {
                                    implicitHeight: 36; radius: Theme.radiusLg; color: Theme.headBg
                                    Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
                                    Label { anchors.centerIn: parent; text: "锁定纵轴范围"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                                }
                                footer: Rectangle {
                                    implicitHeight: 44; color: "transparent"
                                    RowLayout {
                                        anchors { fill: parent; leftMargin: 12; rightMargin: 12 }
                                        Item { Layout.fillWidth: true }
                                        PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: limitsDialog.reject() }
                                        PillButton {
                                            id: applyLimits
                                            compact: true; variant: "primary"
                                            text: "确定"
                                            enabled: !!lowEdit.text.trim() && !!highEdit.text.trim() && isFinite(Number(lowEdit.text)) &&
                                               isFinite(Number(highEdit.text)-Number(lowEdit.text)) && Number(lowEdit.text)<Number(highEdit.text)
                                            onClicked: limitsDialog.accept()
                                        }
                                    }
                                }
                                onOpened: { lowEdit.text=String(body.lower); highEdit.text=String(body.upper) }
                                onAccepted: body.editAxis({yscale_mode:"锁定Y",ymin_custom:Number(lowEdit.text),ymax_custom:Number(highEdit.text)})
                                GridLayout {
                                    columns: 2; columnSpacing: 10; rowSpacing: 8
                                    Label { text: "下限"; color: Theme.muted }
                                    ThemedTextField { id: lowEdit; implicitWidth: 160; selectByMouse: true }
                                    Label { text: "上限"; color: Theme.muted }
                                    ThemedTextField { id: highEdit; implicitWidth: 160; selectByMouse: true }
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
                                root.pruneWatches()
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
                            // Left Y-axis ticks + subplot headers + A/B cursors (shaded band, caliper Δt, pills, curve callouts) + Time Machine ⏱ + hover crosshair
                            Canvas {
                                id: waveOverlay
                                visible: body.wave
                                anchors.fill: parent
                                z: 5
                                property string lastPaintedAxisSig: ""
                                function axisSignature() {
                                    const ax = body.scales.axes
                                    let sig = body.panes + "|" + body.bound.length
                                    for (let p = 0; p < body.panes; ++p) {
                                        const a = ax[p]
                                        if (a) sig += "|" + root.fmtAxisTick(a.lo, a.hi - a.lo) + ":" + root.fmtAxisTick(a.hi, a.hi - a.lo)
                                    }
                                    return sig
                                }
                                function requestSmartPaint(force) {
                                    if (!waveOverlay.visible) return
                                    const sig = axisSignature()
                                    if (force || sig !== lastPaintedAxisSig || root.browsing) {
                                        lastPaintedAxisSig = sig
                                        waveOverlay.requestPaint()
                                    }
                                }
                                Connections {
                                    target: root
                                    function onSlowTickChanged() {
                                        if (!waveOverlay.visible) return
                                        if (timeline.marks.length > 0 || waveMouse.containsMouse || root.browsing)
                                            waveOverlay.requestPaint()
                                    }
                                    function onFractionChanged() { if (waveOverlay.visible) waveOverlay.requestPaint() }
                                    function onBrowsingChanged() { if (waveOverlay.visible) waveOverlay.requestPaint() }
                                }
                                Connections {
                                    target: body
                                    function onScalesChanged() { waveOverlay.requestSmartPaint(false) }
                                    function onPanesChanged() { waveOverlay.requestSmartPaint(true) }
                                }
                                Connections {
                                    target: timeline
                                    function onZoomChanged() { waveOverlay.requestSmartPaint(true) }
                                    function onPanChanged() { waveOverlay.requestSmartPaint(true) }
                                    function onMarksChanged() { waveOverlay.requestSmartPaint(true) }
                                }
                                onWidthChanged: if (visible) requestSmartPaint(true)
                                onHeightChanged: if (visible) requestSmartPaint(true)
                                onPaint: {
                                    const c = getContext("2d")
                                    c.clearRect(0, 0, width, height)
                                    const ph = body.paneHeight
                                    const plotH = body.panes * ph
                                    const visW = waveDrawer.visible ? Math.max(120, width - waveDrawer.width - 12) : width
                                    const colA = Theme.isDark ? "#60A5FA" : "#1D5FD6"
                                    const colB = Theme.isDark ? "#F5B841" : "#C46300"
                                    const colTm = Theme.isDark ? "#C084FC" : "#7C3AED"
                                    const spanT = timeline.span
                                    const loT = timeline.viewStart
                                    const hiT = loT + spanT

                                    // 1. Shaded A/B interval band across all subplots (1:1 Python)
                                    if (timeline.marks.length >= 2 && spanT > 1e-12) {
                                        const ax = (timeline.marks[0] - loT) / spanT * width
                                        const bx = (timeline.marks[1] - loT) / spanT * width
                                        const sx0 = Math.max(0, Math.min(ax, bx))
                                        const sx1 = Math.min(width, Math.max(ax, bx))
                                        if (sx1 > sx0 + 1) {
                                            c.fillStyle = Theme.withAlpha(Theme.accent, Theme.isDark ? 0.08 : 0.10)
                                            c.fillRect(sx0, 0, sx1 - sx0, plotH)
                                        }
                                    }

                                    // 2. Subplot separators, Y-axis ticks & headers
                                    c.font = "10px monospace"
                                    for (let p = 0; p < body.panes; ++p) {
                                        const topY = p * ph
                                        const botY = (p + 1) * ph
                                        c.strokeStyle = Theme.withAlpha(Theme.border, 0.55)
                                        c.lineWidth = 1
                                        c.beginPath(); c.moveTo(0, botY - 0.5); c.lineTo(width, botY - 0.5); c.stroke()
                                        const ax = body.scales.axes[p]
                                        if (ax) {
                                            c.fillStyle = Theme.muted
                                            const spanY = ax.hi - ax.lo
                                            for (let k = 0; k <= 4; ++k) {
                                                const v = ax.hi - spanY * k / 4
                                                const ty = topY + 14 + (ph - 26) * k / 4
                                                c.fillText(root.fmtAxisTick(v, spanY), 6, ty)
                                            }
                                        }
                                        const hasCh = body.bound.some(i => body.paneFor(body.owners[i].name) === p)
                                        c.fillStyle = Theme.withAlpha(Theme.muted, 0.9)
                                        c.font = "11px sans-serif"
                                        c.fillText(hasCh ? ("图 " + (p + 1)) : ("图 " + (p + 1) + " · 无通道 (右键变量可分配)"), 60, topY + 18)
                                        c.font = "10px monospace"
                                    }

                                    // Helper: draw one vertical time probe (pinned A/B/M/T or transient dashed hover crosshair)
                                    const topRightAvoid = waveDrawer.visible ? 6 : 86
                                    function drawProbe(px, curT, pinned, roleLabel, roleCol, minBadgeX) {
                                        const cx = Math.floor(px) + 0.5
                                        c.save()
                                        if (pinned) {
                                            c.strokeStyle = Theme.withAlpha(roleCol, 0.92)
                                            c.lineWidth = 1.6
                                            c.beginPath(); c.moveTo(cx, 23); c.lineTo(cx, plotH); c.stroke()
                                        } else {
                                            c.setLineDash([4, 4])
                                            c.strokeStyle = Theme.withAlpha(Theme.fg, 0.65)
                                            c.lineWidth = 1
                                            c.beginPath(); c.moveTo(cx, 0); c.lineTo(cx, plotH); c.stroke()
                                            c.setLineDash([])
                                        }
                                        // Top time pill using exact Canvas measureText
                                        c.font = pinned ? "bold 10px monospace" : "10px monospace"
                                        const isClock = pinned && roleLabel === "TM"
                                        const tText = (pinned && roleLabel && !isClock ? (roleLabel + "  ") : "") + "t = " + curT.toFixed(4) + "s"
                                        const measured = c.measureText(tText).width
                                        const iconW = isClock ? 14 : 0
                                        const tw = Math.ceil(measured + iconW + 16)
                                        let txPref = cx - tw / 2
                                        if (pinned && minBadgeX > 6) txPref = Math.max(txPref, minBadgeX)
                                        const tx = Math.max(6, Math.min(visW - tw - topRightAvoid, txPref))
                                        const ty = pinned ? 4 : 8
                                        const th = 19
                                        c.fillStyle = Theme.withAlpha(Theme.winBg, 0.94)
                                        c.strokeStyle = pinned ? Theme.withAlpha(roleCol, 0.92) : Theme.glassBorder
                                        c.lineWidth = pinned ? 1.3 : 1
                                        root.drawRoundRect(c, tx, ty, tw, th, 7)
                                        c.fill(); c.stroke()
                                        if (pinned) {
                                            const stemX = Math.max(tx + 4, Math.min(tx + tw - 4, cx))
                                            c.beginPath(); c.moveTo(cx, 25); c.lineTo(stemX, ty + th); c.stroke()
                                        }
                                        if (isClock) {
                                            const icx = tx + 11, icy = ty + 9.5
                                            c.strokeStyle = roleCol; c.lineWidth = 1.2
                                            c.beginPath(); c.arc(icx, icy, 4.5, 0, Math.PI * 2); c.stroke()
                                            c.beginPath(); c.moveTo(icx, icy - 2.6); c.lineTo(icx, icy); c.lineTo(icx + 2.2, icy + 1.2); c.stroke()
                                        }
                                        c.fillStyle = pinned ? (Theme.isDark ? roleCol : Theme.fg) : Theme.fg
                                        c.fillText(tText, tx + 8 + iconW, ty + 13)

                                        // Per-curve intersection glow dots + value callout pills (1:1 Python)
                                        c.font = "10px monospace"
                                        const usedPills = [{x: tx, y: ty, w: tw, h: th}]
                                        if (root.live && body.bound.length > 0) {
                                            for (let ci = 0; ci < body.bound.length; ++ci) {
                                                const chIdx = body.bound[ci]
                                                const p = body.paneFor(body.owners[chIdx].name)
                                                const rawVal = root.recording.intersection(chIdx, curT, body.style)
                                                if (!isFinite(rawVal)) continue
                                                const val = rawVal * body.multiplier(chIdx)
                                                const rng = body.rangeFor(chIdx)
                                                if (!rng || rng.length < 2) continue
                                                let fracY = 0.5
                                                if (rng.length >= 4) {
                                                    const normV = (rawVal - rng[2]) / Math.max(1e-12, rng[3] - rng[2])
                                                    fracY = (normV - rng[0]) / Math.max(1e-12, rng[1] - rng[0])
                                                } else {
                                                    fracY = (rawVal - rng[0]) / Math.max(1e-12, rng[1] - rng[0])
                                                }
                                                fracY = Math.max(0.02, Math.min(0.98, fracY))
                                                const py = p * ph + (1 - fracY) * Math.max(1, ph - 2)
                                                const col = body.owners[chIdx]?.color || root.lineColors[ci % root.lineColors.length]
                                                // Outer glow halo + filled curve dot
                                                c.fillStyle = Theme.withAlpha(col, pinned ? 0.36 : 0.28)
                                                c.beginPath(); c.arc(cx, py, pinned ? 6.8 : 6.0, 0, Math.PI * 2); c.fill()
                                                c.fillStyle = col
                                                c.strokeStyle = Theme.plotBg
                                                c.lineWidth = 1.8
                                                c.beginPath(); c.arc(cx, py, 3.9, 0, Math.PI * 2); c.fill(); c.stroke()
                                                // Value callout pill sized via measureText
                                                const vText = root.numberText(val)
                                                const vw = Math.ceil(c.measureText(vText).width + 14)
                                                const vx = cx + 10 + vw < visW - 6 ? (cx + 10) : Math.max(6, cx - 10 - vw)
                                                let vy = Math.max(p * ph + (p === 0 ? 48 : 8), Math.min((p + 1) * ph - 22, py - 9))
                                                for (const u of usedPills) {
                                                    if (Math.abs(vy - u.y) < 21 && vx < u.x + u.w + 4 && vx + vw + 4 > u.x) {
                                                        vy = u.y + 22
                                                    }
                                                }
                                                usedPills.push({x: vx, y: vy, w: vw, h: 18})
                                                if (Math.abs((vy + 9) - py) > 4) {
                                                    c.strokeStyle = Theme.withAlpha(col, 0.65)
                                                    c.lineWidth = 1
                                                    c.beginPath(); c.moveTo(cx, py); c.lineTo(vx > cx ? vx : vx + vw, vy + 9); c.stroke()
                                                }
                                                c.fillStyle = Theme.withAlpha(Theme.winBg, 0.92)
                                                c.strokeStyle = Theme.withAlpha(col, pinned ? 0.72 : 0.55)
                                                c.lineWidth = 1
                                                root.drawRoundRect(c, vx, vy, vw, 18, 6)
                                                c.fill(); c.stroke()
                                                c.fillStyle = col
                                                c.fillText(vText, vx + 7, vy + 12.5)
                                            }
                                        }
                                        c.restore()
                                        return {x: tx, y: ty, w: tw, h: th, right: tx + tw}
                                    }

                                    // 3. Pinned A / B / M3+ markers + badge rects for direct badge-pill dragging
                                    const badges = []
                                    const pinnedXs = []
                                    if (spanT > 1e-12 && timeline.marks.length > 0) {
                                        let lastBadgeR = 2
                                        for (let mi = 0; mi < timeline.marks.length; ++mi) {
                                            const tm = timeline.marks[mi]
                                            if (tm < loT || tm > hiT) continue
                                            const mx = (tm - loT) / spanT * width
                                            pinnedXs.push(mx)
                                            const role = mi === 0 ? "A" : mi === 1 ? "B" : ("M" + (mi + 1))
                                            const rcol = mi === 0 ? colA : mi === 1 ? colB : Theme.accent
                                            const rect = drawProbe(mx, tm, true, role, rcol, lastBadgeR + 4)
                                            lastBadgeR = rect.right
                                            badges.push({index: mi, x: rect.x, y: rect.y, w: rect.w, h: rect.h})
                                        }
                                        // Top A/B horizontal double-arrow caliper & "Δt +2.9410 s · 0.340 Hz" pill (1:1 Screenshot!)
                                        if (timeline.marks.length >= 2) {
                                            const ax = (timeline.marks[0] - loT) / spanT * width
                                            const bx = (timeline.marks[1] - loT) / spanT * width
                                            const sx0 = Math.max(0, Math.min(ax, bx))
                                            const sx1 = Math.min(visW, Math.max(ax, bx))
                                            if (sx1 - sx0 >= 14) {
                                                const pair = root.fmtDtInterval(timeline.marks[1] - timeline.marks[0])
                                                const calTxt = "Δt " + pair[0] + " · " + pair[1]
                                                const cy = 36
                                                c.save()
                                                c.strokeStyle = Theme.withAlpha(Theme.accent, 0.78)
                                                c.lineWidth = 1.3
                                                c.beginPath(); c.moveTo(sx0, cy); c.lineTo(sx1, cy); c.stroke()
                                                // Left & right caliper arrowheads
                                                c.beginPath()
                                                c.moveTo(sx0, cy); c.lineTo(sx0 + 6, cy - 3.5)
                                                c.moveTo(sx0, cy); c.lineTo(sx0 + 6, cy + 3.5)
                                                c.moveTo(sx1, cy); c.lineTo(sx1 - 6, cy - 3.5)
                                                c.moveTo(sx1, cy); c.lineTo(sx1 - 6, cy + 3.5)
                                                c.stroke()
                                                c.font = "bold 10px monospace"
                                                const cw = Math.ceil(c.measureText(calTxt).width + 18)
                                                const cx0 = Math.max(6, Math.min(visW - cw - 6, 0.5 * (sx0 + sx1) - cw / 2))
                                                c.fillStyle = Theme.withAlpha(Theme.winBg, 0.94)
                                                c.strokeStyle = Theme.withAlpha(Theme.accent, 0.85)
                                                c.lineWidth = 1
                                                root.drawRoundRect(c, cx0, cy - 9.5, cw, 19, 7)
                                                c.fill(); c.stroke()
                                                c.fillStyle = Theme.isDark ? Theme.accent : Theme.fg
                                                c.fillText(calTxt, cx0 + 9, cy + 3.5)
                                                c.restore()
                                            }
                                        }
                                    }
                                    timeline.markerBadges = badges

                                    // 4. Time Machine synchronized purple replay cursor ("TM" clock icon)
                                    let tmHitX = -1
                                    if (root.browsing && timeline.pointer >= 0 && timeline.pointer <= 1) {
                                        const rx = timeline.pointer * width
                                        tmHitX = rx
                                        const rt = timeline.start + timeline.duration * root.fraction
                                        const rRect = drawProbe(rx, rt, true, "TM", colTm, 2)
                                        timeline.replayBadge = rRect
                                    } else {
                                        timeline.replayBadge = null
                                    }

                                    // 5. Transient mouse hover dashed crosshair (hidden when hovering right on top of A/B/⏱)
                                    const hx = waveMouse.containsMouse && waveMouse.hoverX >= 0 ? waveMouse.hoverX
                                             : (root.auditHoverForced && root.live && body.bound.length > 0 ? width * timeline.pointer : -1)
                                    if (root.live && body.bound.length > 0 && hx >= 0 && hx <= visW) {
                                        const nearPinned = (tmHitX >= 0 && Math.abs(hx - tmHitX) <= 5) || pinnedXs.some(px => Math.abs(hx - px) <= 5)
                                        if (!nearPinned) {
                                            drawProbe(hx, timeline.timeAt(hx / Math.max(1, width)), false, "", Theme.fg, 0)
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
                                    readonly property int pane: body.owners[modelData] ? body.paneFor(body.owners[modelData].watch_name || body.owners[modelData].name) : 0
                                    y: pane*body.paneHeight
                                    height: Math.max(1,body.paneHeight-2)
                                    width: body.width
                                    clip: true
                                    readonly property color tint: body.owners[modelData]?.color || root.lineColors[index % root.lineColors.length]
                                    onTintChanged: attach(root.recording, tint)
                                    Component.onCompleted: {
                                        setStyle(body.style)
                                        setLineWidth(Theme.waveLineWidth)
                                        attach(root.recording, tint)
                                        selectAxis(modelData,timeline.zoom,timeline.pan,body.rangeFor(modelData))
                                    }
                                    Connections {
                                        target: Theme
                                        function onWaveLineWidthChanged() { curve.setLineWidth(Theme.waveLineWidth) }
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
                                property var markerBadges: []
                                property var replayBadge: null
                                function hitMarkerBadge(mx, my) {
                                    for (let i = markerBadges.length - 1; i >= 0; --i) {
                                        const b = markerBadges[i]
                                        if (mx >= b.x - 4 && mx <= b.x + b.w + 4 && my >= b.y - 3 && my <= b.y + b.h + 4)
                                            return b.index
                                    }
                                    return -1
                                }
                                function hitReplayHandle(mx, my) {
                                    if (!root.browsing) return false
                                    if (replayBadge && mx >= replayBadge.x - 4 && mx <= replayBadge.x + replayBadge.w + 4 &&
                                        my >= replayBadge.y - 3 && my <= replayBadge.y + replayBadge.h + 4)
                                        return true
                                    return Math.abs(mx - pointer * width) <= 8
                                }
                                readonly property real duration: { const tick = root.tick; return Math.max(1e-12,root.recording.duration()) }
                                readonly property real start: { const tick = root.tick; return root.recording.start() }
                                readonly property real zoom: seconds > 0 ? Math.min(1e6,Math.max(1,duration/seconds)) : 1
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
                                    const atEnd = (duration-span)*(1-pan) <= span*0.02
                                    const lockEnd = atEnd && (x >= 0.85 || (x >= 0.5 && width > 0 && (1-x)*width <= 48))
                                    seconds = Math.max(duration/1e6,Math.min(duration,span*factor))
                                    pan = lockEnd || zoom===1 ? 1 : clamp((t-start-x*span)/(duration-span))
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
                                    resizeAt(0.9,0.5)
                                    if (pan!==1 || zoom!==2) return false
                                    reset()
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
                                    model: 4
                                    Label {
                                        required property int index
                                        readonly property real visW: waveDrawer.visible ? Math.max(180, parent.width - waveDrawer.width - 14) : parent.width
                                        anchors.bottom: parent.bottom
                                        x: Math.max(4, Math.min(visW - width - 4, visW * (index / 3.0) - (index === 0 ? 0 : index === 3 ? width : width / 2)))
                                        font.family: "monospace"
                                        font.pixelSize: 10
                                        color: Theme.muted
                                        text: timeline.timeAt(Math.min(1, (visW / Math.max(1, parent.width)) * (index / 3.0))).toFixed(2)
                                    }
                                }
                                MouseArea {
                                    id: waveMouse
                                    anchors.fill: parent
                                    acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                                    hoverEnabled: true
                                    property real hoverX: -1
                                    property real origin: 0
                                    property real initialPan: 1
                                    property int marker: -1
                                    property bool seeking: false
                                    property bool panning: false
                                    property int pane: 0
                                    property real menuTime: 0
                                    onWheel: event => {
                                        if (!event.angleDelta.y) return
                                        timeline.resizeAt(event.x/width,event.angleDelta.y>0 ? 0.85 : 1.18)
                                        panel.storeWave()
                                    }
                                    onDoubleClicked: mouse => {
                                        if (mouse.button !== Qt.LeftButton || mouse.modifiers || timeline.nearest(mouse.x) >= 0 ||
                                                timeline.hitReplayHandle(mouse.x, mouse.y) || timeline.hitMarkerBadge(mouse.x, mouse.y) >= 0) return
                                        timeline.reset()
                                        panel.storeWave()
                                    }
                                    onPressed: mouse => {
                                        origin = mouse.x
                                        initialPan = timeline.pan
                                        seeking = false
                                        panning = false
                                        marker = -1
                                        const t = timeline.timeAt(mouse.x/width)
                                        if (mouse.button===Qt.MiddleButton) {
                                            timeline.toggle(timeline.nearest(mouse.x), t)
                                            return
                                        }
                                        if (mouse.button===Qt.RightButton) {
                                            marker = timeline.nearest(mouse.x)
                                            pane = Math.min(body.panes-1, Math.floor(mouse.y/body.paneHeight))
                                            menuTime = t
                                            menuHost.target = panel
                                            waveMenu.popup(waveMouse,mouse.x,mouse.y)
                                            return
                                        }
                                        // 1:1 Python qt_wave.py: NO plain left-click marking/seeking!
                                        // Alt+Left or dragging the purple Time Machine ⏱ cursor seeks Time Machine:
                                        if ((mouse.modifiers & Qt.AltModifier) || timeline.hitReplayHandle(mouse.x, mouse.y)) {
                                            seeking = true
                                            cursorShape = Qt.SizeHorCursor
                                            timeline.seek(t)
                                            return
                                        }
                                        // Dragging A/B top badge pill, or Shift+Left near a marker line, drags that marker:
                                        let mIdx = timeline.hitMarkerBadge(mouse.x, mouse.y)
                                        if (mIdx < 0 && (mouse.modifiers & Qt.ShiftModifier))
                                            mIdx = timeline.nearest(mouse.x)
                                        if (mIdx >= 0) {
                                            marker = mIdx
                                            cursorShape = Qt.SizeHorCursor
                                            return
                                        }
                                        // Plain Left-Drag pans horizontally ONLY when zoomed (never places a marker or seeks):
                                        panning = true
                                        cursorShape = Qt.ClosedHandCursor
                                    }
                                    onPositionChanged: mouse => {
                                        hoverX = mouse.x
                                        const t = timeline.timeAt(mouse.x/width)
                                        if (pressedButtons & Qt.LeftButton) {
                                            if (seeking) timeline.seek(t)
                                            else if (marker >= 0) timeline.moveMarker(marker, t)
                                            else if (panning && timeline.zoom > 1)
                                                timeline.pan = timeline.clamp(initialPan + (origin - mouse.x) / width / (timeline.zoom - 1))
                                        } else {
                                            cursorShape = (timeline.hitReplayHandle(mouse.x, mouse.y) || timeline.hitMarkerBadge(mouse.x, mouse.y) >= 0)
                                                ? Qt.SizeHorCursor : Qt.ArrowCursor
                                        }
                                        if (waveOverlay.visible) waveOverlay.requestPaint()
                                    }
                                    onReleased: mouse => {
                                        if (mouse.button === Qt.LeftButton) {
                                            seeking = false
                                            panning = false
                                            marker = -1
                                            cursorShape = (timeline.hitReplayHandle(mouse.x, mouse.y) || timeline.hitMarkerBadge(mouse.x, mouse.y) >= 0)
                                                ? Qt.SizeHorCursor : Qt.ArrowCursor
                                        }
                                    }
                                    onExited: {
                                        hoverX = -1
                                        cursorShape = Qt.ArrowCursor
                                        if (waveOverlay.visible) waveOverlay.requestPaint()
                                    }
                                    onContainsMouseChanged: if (waveOverlay.visible) waveOverlay.requestPaint()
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
                                property real az: body.stateData.az ?? -60
                                property real el: body.stateData.el ?? 25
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
                                    function onTickChanged() {
                                        if (!scene.visible) return
                                        if (root.collecting && root.targetPollMs <= 1.0 && (root.tick % 2) !== 0) return
                                        scene.requestPaint()
                                    }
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
                                PoseGeometry { id: models3d; anchors.fill: parent; clip: true }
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
                                    // 1:1 replica of Python live_debug/qt_pose.py::PoseCanvasWidget::paintEvent (Screenshot 6)
                                    const xLo = Number(body.poseBounds.xmin ?? body.stateData.xmin ?? -1.4), xHi = Number(body.poseBounds.xmax ?? body.stateData.xmax ?? 1.4)
                                    const yLo = Number(body.poseBounds.ymin ?? body.stateData.ymin ?? -0.7), yHi = Number(body.poseBounds.ymax ?? body.stateData.ymax ?? 0.7)
                                    const zLo = Number(body.poseBounds.zmin ?? body.stateData.zmin ?? -0.7), zHi = Number(body.poseBounds.zmax ?? body.stateData.zmax ?? 0.7)
                                    const axMid = [(xLo + xHi) / 2, (yLo + yHi) / 2, (zLo + zHi) / 2]
                                    const span = Math.max(xHi - xLo, yHi - yLo, zHi - zLo) || 2.8
                                    const visW = poseDrawer.visible ? Math.max(240, width - poseDrawer.width) : width
                                    const scale = 0.36 * Math.min(visW, height) * zoom / span
                                    const cx = visW / 2 + panX
                                    const cy = height / 2 + panY
                                    const palette = ["#8AB4F8", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1"]
                                    const ca=Math.cos(az*Math.PI/180), sa=Math.sin(az*Math.PI/180)
                                    const ce=Math.cos(el*Math.PI/180), se=Math.sin(el*Math.PI/180)
                                    const matrices=bindings.map(b=>solve(b))
                                    const camera=matrices[follow]
                                    const camCenter = camera ? [camera[9], camera[10], camera[11]] : axMid
                                    const projectWorld=(x,y,z)=>{
                                        let rx = x - camCenter[0], ry = y - camCenter[1], rz = z - camCenter[2]
                                        if (camera && rotateWith) {
                                            const a = camera[0]*rx + camera[3]*ry + camera[6]*rz
                                            const b = camera[1]*rx + camera[4]*ry + camera[7]*rz
                                            const c = camera[2]*rx + camera[5]*ry + camera[8]*rz
                                            rx = a; ry = b; rz = c
                                        }
                                        const x1 = rx * ca - ry * sa
                                        const y1 = rx * sa + ry * ca
                                        const z1 = rz
                                        const y2 = y1 * ce - z1 * se
                                        const z2 = y1 * se + z1 * ce
                                        return [cx + x1 * scale, cy - z2 * scale, y2]
                                    }
                                    // Fixed world XYZ axes + perpendicular tick marks & labels (exact Python Screenshot 6)
                                    const axExt = span * 1.2
                                    const tickStep = span / 5.0
                                    const axColors = ["#ef4444", "#22c55e", "#38bdf8"]
                                    const axNames = ["X", "Y", "Z"]
                                    const eAxes = [[1,0,0],[0,1,0],[0,0,1]]
                                    const p0Scr = projectWorld(axMid[0], axMid[1], axMid[2])
                                    for (let i = 0; i < 3; ++i) {
                                        const lo = axMid.slice(), hi = axMid.slice(), lab = axMid.slice()
                                        lo[i] -= axExt; hi[i] += axExt; lab[i] += axExt + span * 0.03
                                        const pLo = projectWorld(lo[0], lo[1], lo[2])
                                        const pHi = projectWorld(hi[0], hi[1], hi[2])
                                        const pLab = projectWorld(lab[0], lab[1], lab[2])
                                        ctx.strokeStyle = Theme.grid; ctx.lineWidth = 1
                                        ctx.beginPath(); ctx.moveTo(pLo[0], pLo[1]); ctx.lineTo(pHi[0], pHi[1]); ctx.stroke()
                                        ctx.fillStyle = axColors[i]; ctx.font = "bold 11px monospace"
                                        ctx.fillText(axNames[i], pLab[0] - 4, pLab[1] + 4)
                                        // Perpendicular ticks at k = -2, -1, 1, 2
                                        const p1Scr = projectWorld(axMid[0] + eAxes[i][0], axMid[1] + eAxes[i][1], axMid[2] + eAxes[i][2])
                                        const vx = p1Scr[0] - p0Scr[0], vy = p1Scr[1] - p0Scr[1]
                                        const vlen = Math.hypot(vx, vy)
                                        if (vlen > 1e-4) {
                                            const px = -vy / vlen, py = vx / vlen
                                            ctx.font = "9px monospace"
                                            for (let k = -2; k <= 2; ++k) {
                                                if (k === 0) continue
                                                const tv = axMid[i] + tickStep * k
                                                const pt = axMid.slice(); pt[i] = tv
                                                const spt = projectWorld(pt[0], pt[1], pt[2])
                                                ctx.strokeStyle = Theme.grid; ctx.lineWidth = 1
                                                ctx.beginPath()
                                                ctx.moveTo(spt[0] - px * 3, spt[1] - py * 3)
                                                ctx.lineTo(spt[0] + px * 3, spt[1] + py * 3)
                                                ctx.stroke()
                                                ctx.fillStyle = Theme.muted
                                                ctx.fillText(root.fmtAxisTick(tv, span), spt[0] + px * 7, spt[1] + py * 7 + 3)
                                            }
                                        }
                                    }
                                    models3d.beginFrame(root.recording,root.meshRevision)
                                    const pathPoints=[]
                                    let count=0
                                    for (let j=0;j<bindings.length;j++) {
                                        const binding=bindings[j]
                                        const m=matrices[j]
                                        if (!m) continue
                                        const obj=binding.obj
                                        const baseCol = obj.color || palette[j % palette.length]
                                        const axes=binding.pos.map((id,k)=>id>=0 ? id :
                                            binding.mode==="m4" ? binding.indices[3+4*k] : -1)
                                        if (axes.some(id=>id>=0)) {
                                            const seconds=Math.max(0.1,Math.min(60,Number(obj.trail || 1)))
                                            const tSpan=Math.max(1e-12,root.recording.duration())
                                            const start=Math.max(-root.recording.start()/tSpan,root.fraction-seconds/tSpan)
                                            const samples=new Set()
                                            for (const id of axes) if (id>=0)
                                                for (const f of root.recording.trailSamples(id,start,root.fraction)) samples.add(f)
                                            const times=Array.from(samples).sort((a,b)=>a-b)
                                            let started=false
                                            ctx.beginPath()
                                            ctx.strokeStyle=obj.trail_color || baseCol
                                            ctx.lineWidth=1.5
                                            for (const f of times) {
                                                const v=axes.map(id=>id>=0 ? root.recording.at(id,f) : 0)
                                                if (!v.every(isFinite)) continue
                                                const pt=projectWorld(v[0],v[1],v[2])
                                                if (f>=0) pathPoints.push({x:pt[0],y:pt[1],f,t:root.recording.start()+tSpan*f,v,index:j})
                                                if (!started) { ctx.moveTo(pt[0],pt[1]); started=true }
                                                else ctx.lineTo(pt[0],pt[1])
                                            }
                                            ctx.stroke()
                                            ctx.lineWidth=1
                                        }
                                        const size = Math.max(0.02, Math.min(Number(obj.size) || 0.5, span * 4))
                                        // The same affine projection drives mesh vertices and trail picking.
                                        const origin=projectWorld(m[9],m[10],m[11])
                                        const axis=k=>projectWorld(m[9]+m[k]*size,m[10]+m[k+3]*size,m[11]+m[k+6]*size)
                                        const light=[0,1,2].map(k=>0.35*m[k]-0.55*m[k+3]+0.75*m[k+6])
                                        const mesh=meshes[panel.index+"/"+j]
                                        models3d.addBody(obj.model || "正方体",baseCol,!!obj.color,obj.fill==="边框",
                                            mesh?.first ?? 0,mesh?.count ?? 0,Math.max(0.85,span*0.06/size),
                                            origin.concat(axis(0),axis(1),axis(2),light))
                                        if (obj.model!=="文件" || mesh?.count) ++count
                                    }
                                    points=pathPoints
                                    drawn=count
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
                            // Bottom-left 3D status hint (Screenshots 6 & 16)
                            Label {
                                visible: body.pose
                                anchors { left: parent.left; bottom: parent.bottom; leftMargin: 8; bottomMargin: 4 }
                                color: Theme.muted
                                font.pixelSize: 11
                                text: {
                                    const objs = panel.poseEdits ?? body.stateData.pose_objects ?? []
                                    if (!objs.length) return "空白 3D 坐标网格 · 右上角 ⚙ 姿态 + 添加物体，或右键变量绑定"
                                    const o = objs[Math.min(body.poseSlot, objs.length - 1)] || {}
                                    return "对象 " + (Math.min(body.poseSlot, objs.length - 1) + 1) + " · " + (o.model || "正方体") + " · " + (o.mode || "四元数 (wxyz)")
                                }
                            }
                            // Collapsible right frosted drawer for 3D Pose ("3D 姿态配置", Screenshots 6 & 16)
                            property bool poseDrawerOpen: false
                            property int poseSlot: 0
                            property var poseBounds: ({})
                            readonly property var poseObjectsList: panel.poseEdits ?? body.stateData.pose_objects ?? []
                            readonly property var poseCurObj: poseObjectsList[Math.min(poseSlot, Math.max(0, poseObjectsList.length - 1))] || ({})
                            function editPoseObj(key, val) {
                                const objs = poseObjectsList.slice()
                                if (!objs.length) {
                                    objs.push({mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"})
                                    body.poseSlot = 0
                                }
                                const idx = Math.min(poseSlot, objs.length - 1)
                                const next = Object.assign({}, objs[idx])
                                next[key] = val
                                if (key === "file" && val) next.model = "文件"
                                objs[idx] = next
                                // Auto-watch selected ELF variable if not yet in root.watches (1:1 Python PoseView)
                                const varKeys = ["q","qw","qx","qy","qz","e","roll","yaw","pitch","r9","m4","px","py","pz"]
                                if (varKeys.includes(key) && val && !root.watches.some(w => (w.watch_name || w.name) === val)) {
                                    const sym = (root.liveSymbols || []).find(s => (s.watch_name || s.name) === val)
                                    if (sym) {
                                        const dt = ["u8","i8","u16","i16","u32","i32","f32","f64"].includes(sym.dtype) ? sym.dtype : "f32"
                                        root.ensureSampledWatch(sym, dt)
                                    }
                                }
                                panel.updatePose(objs, key === "file")
                                scene.requestPaint()
                            }
                            function editPoseBound(key, val, otherKey, isLo, dOther) {
                                const v = Number(val)
                                if (!isFinite(v)) return
                                const other = Number(body.poseBounds[otherKey] ?? body.stateData[otherKey] ?? dOther)
                                if ((isLo && v >= other) || (!isLo && v <= other)) return
                                const next = Object.assign({}, body.poseBounds)
                                next[key] = v
                                body.poseBounds = next
                                panel.poseBoundsEdits = next
                                stage.dirty = true
                                scene.requestPaint()
                            }
                            ThemedFileDialog {
                                id: poseDrawerMeshPicker
                                rememberKey: "model"
                                backend: root.recording
                                title: "选择 3MF / STL"
                                filterItems: [{label: "3MF / STL (*.3mf *.stl)", exts: "3mf,stl"}, {label: "所有文件 (*)", exts: ""}]
                                onFileAccepted: p => body.editPoseObj("file", p)
                            }
                            ThemedColorDialog {
                                id: poseDrawerColorPicker
                                property string key: "color"
                                title: "选择颜色"
                                onAccepted: body.editPoseObj(key, selectedColor.toString())
                            }
                            PillButton {
                                visible: body.pose
                                anchors { top: parent.top; right: poseDrawer.left; topMargin: 10; rightMargin: 12 - 13*poseDrawer.drawerProgress }
                                z: 20; compact: true; implicitHeight: 28
                                text: body.poseDrawerOpen ? "收起 ▸" : "⚙ 姿态"
                                onClicked: body.poseDrawerOpen = !body.poseDrawerOpen
                            }
                            GlassPanel {
                                id: poseDrawer
                                property real drawerProgress: body.pose && body.poseDrawerOpen ? 1 : 0
                                Behavior on drawerProgress { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                                visible: drawerProgress > 0.001
                                opacity: drawerProgress
                                anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: -width*(1-drawerProgress) }
                                width: Math.max(220, Math.min(340, Math.max(220, body.width - 56)))
                                z: 19; radius: 14
                                Rectangle {
                                    anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
                                    width: 14; color: Theme.glassPopup; z: -1
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    acceptedButtons: Qt.AllButtons
                                    hoverEnabled: true
                                    onWheel: w => w.accepted = true
                                }
                                ScrollView {
                                    id: poseScroll
                                    anchors.fill: parent; anchors.margins: 12
                                    clip: true; contentWidth: availableWidth
                                    ColumnLayout {
                                        width: poseScroll.availableWidth; spacing: 9
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "3D 姿态配置"; color: Theme.fg; font.bold: true; font.pixelSize: 13 }
                                            Item { Layout.fillWidth: true }
                                            PillButton {
                                                compact: true; variant: "ghost"; implicitHeight: 24; text: "重置视角"
                                                onClicked: { scene.az = -60; scene.el = 25; scene.zoom = 1; scene.panX = 0; scene.panY = 0; panel.storeCamera(); scene.requestPaint() }
                                            }
                                        }
                                        // 对象 [物体 1 ▾] + -
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "对象"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: body.poseObjectsList.length ? body.poseObjectsList.map((_, i) => "物体 " + (i + 1)) : ["空白 (点 + 添加物体)"]
                                                currentIndex: body.poseObjectsList.length ? Math.min(body.poseSlot, body.poseObjectsList.length - 1) : 0
                                                onActivated: i => body.poseSlot = i
                                            }
                                            PillButton {
                                                compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "+"
                                                enabled: body.poseObjectsList.length < 10
                                                onClicked: {
                                                    const next = body.poseObjectsList.concat([{mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1"}])
                                                    body.poseSlot = next.length - 1
                                                    panel.updatePose(next)
                                                }
                                            }
                                            PillButton {
                                                compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "−"
                                                enabled: body.poseObjectsList.length > 0
                                                onClicked: {
                                                    const next = body.poseObjectsList.filter((_, i) => i !== body.poseSlot)
                                                    body.poseSlot = Math.max(0, Math.min(body.poseSlot, next.length - 1))
                                                    panel.updatePose(next)
                                                }
                                            }
                                        }
                                        // 视角跟随
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "视角跟随"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["无 (固定中心)"].concat(body.poseObjectsList.map((_, i) => "物体 " + (i + 1)))
                                                currentIndex: scene.follow + 1
                                                onActivated: i => { scene.follow = i - 1; panel.storeCamera() }
                                            }
                                            ThemedCheckBox {
                                                text: "跟随朝向"
                                                enabled: scene.follow >= 0
                                                checked: scene.rotateWith
                                                onToggled: { scene.rotateWith = checked; panel.storeCamera() }
                                            }
                                        }
                                        // 几何
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "几何"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["正方体", "球", "无", "文件"]
                                                currentIndex: Math.max(0, model.indexOf(body.poseCurObj.model || "正方体"))
                                                onActivated: i => {
                                                    body.editPoseObj("model", model[i])
                                                    if (model[i] === "文件" && !body.poseCurObj.file) poseDrawerMeshPicker.open()
                                                }
                                            }
                                            ThemedComboBox {
                                                Layout.preferredWidth: 74
                                                popupMinWidth: 74
                                                model: ["实心", "边框"]
                                                currentIndex: body.poseCurObj.fill === "边框" ? 1 : 0
                                                onActivated: i => body.editPoseObj("fill", model[i])
                                            }
                                        }
                                        RowLayout {
                                            visible: body.poseCurObj.model === "文件"
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "网格"; color: Theme.muted; font.pixelSize: 12 }
                                            PillButton { compact: true; text: "浏览…"; onClicked: poseDrawerMeshPicker.open() }
                                            Label { Layout.fillWidth: true; elide: Text.ElideMiddle; color: Theme.muted; font.pixelSize: 11; text: body.poseCurObj.file ? body.poseCurObj.file.split(/[\\/]/).pop() : "未选" }
                                            ThemedSpinBox {
                                                Layout.preferredWidth: 88
                                                from: 500; to: 30000; stepSize: 1000; decimals: 0
                                                value: Number(body.poseCurObj.max_tris || 8000)
                                                onValueEdited: v => body.editPoseObj("max_tris", String(Math.round(v)))
                                            }
                                        }
                                        // 姿态源
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "姿态源"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                id: drawerPoseMode
                                                Layout.fillWidth: true
                                                model: poseDialog.modes
                                                currentIndex: Math.max(0, model.indexOf(body.poseCurObj.mode || "四元数 (wxyz)"))
                                                onActivated: i => body.editPoseObj("mode", model[i])
                                            }
                                        }
                                        Repeater {
                                            model: poseDialog.fields[drawerPoseMode.currentIndex] || ["q"]
                                            RowLayout {
                                                id: pfRow
                                                required property string modelData
                                                Layout.fillWidth: true; spacing: 4
                                                Label { Layout.preferredWidth: 52; text: modelData === "q" ? "wxyz" : (poseDialog.labels[modelData] || modelData); color: Theme.muted; font.pixelSize: 12 }
                                                ThemedComboBox {
                                                    Layout.fillWidth: true
                                                    editable: true
                                                    model: [...new Set(["", body.poseCurObj[pfRow.modelData] || ""].concat(poseDialog.drawerChoices(pfRow.modelData)))]
                                                    currentIndex: Math.max(0, model.indexOf(body.poseCurObj[pfRow.modelData] || ""))
                                                    editText: body.poseCurObj[pfRow.modelData] || ""
                                                    onCommitted: txt => body.editPoseObj(pfRow.modelData, txt.trim())
                                                }
                                                PillButton {
                                                    compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "…"
                                                    onClicked: symbolPalette.openForPick("选择 3D " + (pfRow.modelData === "q" ? "wxyz" : (poseDialog.labels[pfRow.modelData] || pfRow.modelData)), (row, dtype) => {
                                                        root.ensureSampledWatch(row, dtype)
                                                        body.editPoseObj(pfRow.modelData, row.watch_name || row.name)
                                                    })
                                                }
                                            }
                                        }
                                        // 坐标 X / Y / Z
                                        Repeater {
                                            model: [{k:"px", l:"坐标", sub:"X"}, {k:"py", l:"", sub:"Y"}, {k:"pz", l:"", sub:"Z"}]
                                            RowLayout {
                                                id: xyzRow
                                                required property var modelData
                                                Layout.fillWidth: true; spacing: 4
                                                Label { Layout.preferredWidth: 36; text: modelData.l; color: Theme.muted; font.pixelSize: 12 }
                                                Label { Layout.preferredWidth: 12; text: modelData.sub; color: Theme.muted; font.pixelSize: 11 }
                                                ThemedComboBox {
                                                    Layout.fillWidth: true
                                                    editable: true
                                                    model: [...new Set(["", body.poseCurObj[xyzRow.modelData.k] || ""].concat(poseDialog.drawerChoices(xyzRow.modelData.k)))]
                                                    currentIndex: Math.max(0, model.indexOf(body.poseCurObj[xyzRow.modelData.k] || ""))
                                                    editText: body.poseCurObj[xyzRow.modelData.k] || ""
                                                    onCommitted: txt => body.editPoseObj(xyzRow.modelData.k, txt.trim())
                                                }
                                                PillButton {
                                                    compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "…"
                                                    onClicked: symbolPalette.openForPick("选择位置 " + xyzRow.modelData.sub, (row, dtype) => {
                                                        root.ensureSampledWatch(row, dtype)
                                                        body.editPoseObj(xyzRow.modelData.k, row.watch_name || row.name)
                                                    })
                                                }
                                            }
                                        }
                                        // 比例 尺寸 & 轨迹
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 34; text: "比例"; color: Theme.muted; font.pixelSize: 12 }
                                            Label { text: "尺寸"; color: Theme.muted; font.pixelSize: 11 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true; from: 0.02; to: 100; stepSize: 0.1; decimals: 2
                                                value: Number(body.poseCurObj.size ?? 0.5)
                                                onValueEdited: v => body.editPoseObj("size", String(v))
                                            }
                                            Label { text: "轨迹"; color: Theme.muted; font.pixelSize: 11 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true; from: 0.1; to: 60; stepSize: 0.5; decimals: 2; suffix: " s"
                                                value: Number(body.poseCurObj.trail ?? 1.0)
                                                onValueEdited: v => body.editPoseObj("trail", String(v))
                                            }
                                        }
                                        // 着色 (left-click pick, right-click reset to auto — 1:1 Python)
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 52; text: "着色"; color: Theme.muted; font.pixelSize: 12 }
                                            PillButton {
                                                Layout.fillWidth: true; compact: true
                                                leftPadding: body.poseCurObj.color ? 18 : 10
                                                text: body.poseCurObj.color ? ("● " + body.poseCurObj.color) : "物体颜色 (自动)"
                                                onClicked: { poseDrawerColorPicker.key = "color"; poseDrawerColorPicker.open() }
                                                TapHandler { acceptedButtons: Qt.RightButton; onTapped: body.editPoseObj("color", "") }
                                                Rectangle {
                                                    visible: !!body.poseCurObj.color
                                                    anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                                                    width: 4; radius: 2; color: body.poseCurObj.color || "transparent"
                                                }
                                            }
                                            PillButton {
                                                Layout.fillWidth: true; compact: true
                                                leftPadding: body.poseCurObj.trail_color ? 18 : 10
                                                text: body.poseCurObj.trail_color ? ("● " + body.poseCurObj.trail_color) : "轨迹颜色 (自动)"
                                                onClicked: { poseDrawerColorPicker.key = "trail_color"; poseDrawerColorPicker.open() }
                                                TapHandler { acceptedButtons: Qt.RightButton; onTapped: body.editPoseObj("trail_color", "") }
                                                Rectangle {
                                                    visible: !!body.poseCurObj.trail_color
                                                    anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                                                    width: 4; radius: 2; color: body.poseCurObj.trail_color || "transparent"
                                                }
                                            }
                                        }
                                        // X 域 / Y 域 / Z 域
                                        Repeater {
                                            model: [
                                                {l:"X 域", lo:"xmin", hi:"xmax", dlo:-1.4, dhi:1.4},
                                                {l:"Y 域", lo:"ymin", hi:"ymax", dlo:-0.7, dhi:0.7},
                                                {l:"Z 域", lo:"zmin", hi:"zmax", dlo:-0.7, dhi:0.7}
                                            ]
                                            RowLayout {
                                                id: domRow
                                                required property var modelData
                                                Layout.fillWidth: true; spacing: 6
                                                Label { Layout.preferredWidth: 52; text: modelData.l; color: Theme.muted; font.pixelSize: 12 }
                                                ThemedTextField {
                                                    Layout.preferredWidth: 66
                                                    text: String(body.poseBounds[domRow.modelData.lo] ?? body.stateData[domRow.modelData.lo] ?? domRow.modelData.dlo)
                                                    onEditingFinished: body.editPoseBound(domRow.modelData.lo, text, domRow.modelData.hi, true, domRow.modelData.dhi)
                                                }
                                                Label { text: "~"; color: Theme.muted }
                                                ThemedTextField {
                                                    Layout.preferredWidth: 66
                                                    text: String(body.poseBounds[domRow.modelData.hi] ?? body.stateData[domRow.modelData.hi] ?? domRow.modelData.dhi)
                                                    onEditingFinished: body.editPoseBound(domRow.modelData.hi, text, domRow.modelData.lo, false, domRow.modelData.dlo)
                                                }
                                                Item { Layout.fillWidth: true }
                                            }
                                        }
                                    }
                                }
                            }
                            // Floating top-right "⚙ 波形" / "收起 ▸" toggle & collapsible right frosted drawer ("波形窗口设置", Screenshot 4)
                            property bool waveDrawerOpen: false
                            ThemedColorDialog {
                                id: waveVarColorPicker
                                property string targetName: ""
                                title: "通道颜色: " + targetName
                                onAccepted: {
                                    if (!targetName) return
                                    const hex = selectedColor.toString()
                                    root.watches = root.watches.map(w => (w.watch_name || w.name) === targetName ? Object.assign({}, w, {color: hex}) : w)
                                    ++root.tick
                                }
                            }
                            PillButton {
                                visible: body.wave
                                anchors { top: parent.top; right: waveDrawer.left; topMargin: 10; rightMargin: 12 - 13*waveDrawer.drawerProgress }
                                z: 20
                                compact: true
                                implicitHeight: 28
                                text: body.waveDrawerOpen ? "收起 ▸" : "⚙ 波形"
                                onClicked: body.waveDrawerOpen = !body.waveDrawerOpen
                            }
                            GlassPanel {
                                id: waveDrawer
                                property real drawerProgress: body.wave && body.waveDrawerOpen ? 1 : 0
                                Behavior on drawerProgress { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
                                visible: drawerProgress > 0.001
                                opacity: drawerProgress
                                anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: -width*(1-drawerProgress) }
                                width: Math.max(220, Math.min(340, Math.max(220, body.width - 56)))
                                z: 19
                                radius: 14
                                Rectangle {
                                    anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
                                    width: 14; color: Theme.glassPopup; z: -1
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    acceptedButtons: Qt.AllButtons
                                    hoverEnabled: true
                                    onWheel: w => w.accepted = true
                                }
                                ScrollView {
                                    id: waveScroll
                                    anchors.fill: parent
                                    anchors.margins: 12
                                    clip: true
                                    contentWidth: availableWidth
                                    ColumnLayout {
                                        width: waveScroll.availableWidth
                                        spacing: 10
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "波形窗口设置"; color: Theme.fg; font.bold: true; font.pixelSize: 13 }
                                            Item { Layout.fillWidth: true }
                                        }
                                        // 窗口变量 + blue "+ 添加变量" (directly opens SymbolPaletteDialog — 1:1 Python)
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Label { text: "窗口变量"; color: Theme.muted; font.pixelSize: 12 }
                                            Item { Layout.fillWidth: true }
                                            PillButton {
                                                compact: true; variant: "primary"; text: "+ 添加变量"
                                                onClicked: symbolPalette.openForPick("添加波形观测变量", (row, dtype) => {
                                                    root.ensureSampledWatch(row, dtype)
                                                    const wn = row.watch_name || row.name
                                                    panel.autoIncludeVar(wn)
                                                })
                                            }
                                        }
                                        Label {
                                            visible: body.wave && body.groups.length === 0
                                            Layout.fillWidth: true
                                            wrapMode: Text.Wrap
                                            color: Theme.muted
                                            font.pixelSize: 11
                                            text: "点击「+ 添加变量」或从变量胶囊拖入"
                                        }
                                        // Per-variable pill cards ("● VQF_INS.Yaw | [图1 ▾] | 归 | ×", Screenshot 4)
                                        Repeater {
                                            model: body.wave ? body.groups : []
                                            delegate: Rectangle {
                                                id: varCard
                                                required property string modelData
                                                required property int index
                                                readonly property var owner: body.owners.find(w => (w.watch_name || w.name) === modelData) || ({})
                                                readonly property bool isNorm: body.normalized(owner)
                                                Layout.fillWidth: true
                                                implicitHeight: 34
                                                radius: 10
                                                color: Theme.withAlpha(Theme.entryBg, 0.72)
                                                border.color: Theme.withAlpha(Theme.border, 0.45)
                                                RowLayout {
                                                    anchors { fill: parent; leftMargin: 8; rightMargin: 6 }
                                                    spacing: 5
                                                    Rectangle {
                                                        width: 11; height: 11; radius: 6
                                                        color: varCard.owner.color || root.lineColors[index % root.lineColors.length]
                                                        MouseArea {
                                                            anchors.fill: parent; anchors.margins: -4
                                                            cursorShape: Qt.PointingHandCursor
                                                            onClicked: {
                                                                waveVarColorPicker.targetName = varCard.modelData
                                                                waveVarColorPicker.selectedColor = parent.color
                                                                waveVarColorPicker.open()
                                                            }
                                                        }
                                                    }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData
                                                        color: Theme.fg
                                                        font.pixelSize: 12
                                                        elide: Text.ElideMiddle
                                                        textFormat: Text.PlainText
                                                    }
                                                    ThemedComboBox {
                                                        Layout.preferredWidth: 66
                                                        popupMinWidth: 72
                                                        implicitHeight: 24
                                                        model: Array.from({length: body.panes}, (_, k) => "图" + (k + 1))
                                                        currentIndex: body.paneFor(modelData)
                                                        onActivated: k => body.assignTo(modelData, k)
                                                    }
                                                    PillButton {
                                                        compact: true; implicitWidth: 24; implicitHeight: 24; leftPadding: 0; rightPadding: 0
                                                        variant: varCard.isNorm ? "primary" : "ghost"
                                                        text: "归"
                                                        onClicked: body.toggleNorm(modelData)
                                                    }
                                                    PillButton {
                                                        compact: true; variant: "ghost"; implicitWidth: 22; implicitHeight: 22; leftPadding: 0; rightPadding: 0
                                                        text: "×"
                                                        onClicked: body.configure(body.panes, body.selected.filter(n => n !== modelData), (n, i, p) => p)
                                                    }
                                                }
                                            }
                                        }
                                        // 时间窗 + 自动
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "时间窗"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true
                                                from: 0.2; to: 600; stepSize: 0.5; decimals: 2; suffix: " s"
                                                enabledInput: timeline.seconds > 0
                                                value: timeline.seconds > 0 ? timeline.seconds : Math.max(0.2, timeline.span)
                                                onValueEdited: v => { timeline.seconds = v; panel.storeWave() }
                                            }
                                            ThemedCheckBox {
                                                text: "自动"
                                                checked: timeline.seconds === 0
                                                onToggled: { timeline.seconds = checked ? 0 : 10; panel.storeWave() }
                                            }
                                        }
                                        // 样式
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "样式"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["散点", "折线", "阶跃"]
                                                currentIndex: Math.max(0, model.indexOf(body.style))
                                                onActivated: i => { panel.renderStyle = model[i]; stage.dirty = true }
                                            }
                                        }
                                        // 纵轴
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "纵轴"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["当前Y", "全局Y", "锁定Y"]
                                                currentIndex: Math.max(0, model.indexOf(body.yMode))
                                                onActivated: i => body.editAxis({yscale_mode: model[i]})
                                            }
                                        }
                                        // Inline ymin / ymax when 锁定Y (1:1 Python qt_wave.py)
                                        RowLayout {
                                            visible: body.yMode === "锁定Y"
                                            Layout.fillWidth: true; spacing: 6
                                            Item { Layout.preferredWidth: 48; height: 1 }
                                            ThemedTextField {
                                                Layout.fillWidth: true
                                                placeholderText: "min"
                                                text: String(body.lower)
                                                onEditingFinished: {
                                                    const v = Number(text)
                                                    if (isFinite(v) && v < body.upper) body.editAxis({yscale_mode: "锁定Y", ymin_custom: v})
                                                }
                                            }
                                            Label { text: "~"; color: Theme.muted }
                                            ThemedTextField {
                                                Layout.fillWidth: true
                                                placeholderText: "max"
                                                text: String(body.upper)
                                                onEditingFinished: {
                                                    const v = Number(text)
                                                    if (isFinite(v) && v > body.lower) body.editAxis({yscale_mode: "锁定Y", ymax_custom: v})
                                                }
                                            }
                                        }
                                        // 子图 ([2 图 ▾] + -)
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "子图"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedComboBox {
                                                Layout.fillWidth: true
                                                model: ["1 图", "2 图", "3 图", "4 图"]
                                                currentIndex: body.panes - 1
                                                onActivated: i => body.configure(i + 1, body.selected, (n, idx, p) => Math.min(i, p))
                                            }
                                            PillButton { compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "+"; enabled: body.panes < 4; onClicked: body.changeCount(1, 0) }
                                            PillButton { compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "−"; enabled: body.panes > 1; onClicked: body.changeCount(-1, body.panes - 1) }
                                        }
                                        // 对比
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "对比"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedCheckBox {
                                                text: "全通道 0–1 归一化"
                                                checked: body.normalizeAll
                                                onToggled: body.editAxis({force_normalize: checked})
                                            }
                                        }
                                        // 刷新率
                                        RowLayout {
                                            Layout.fillWidth: true; spacing: 6
                                            Label { Layout.preferredWidth: 48; text: "刷新率"; color: Theme.muted; font.pixelSize: 12 }
                                            ThemedSpinBox {
                                                Layout.fillWidth: true
                                                from: 10; to: 2000; stepSize: 50; decimals: 0; suffix: " Hz"
                                                value: Number(Theme.config.wave_max_hz || 1000)
                                                onValueEdited: v => {
                                                    const res = JSON.parse(root.recording.saveUiConfig(JSON.stringify({wave_max_hz: Math.round(v)})))
                                                    if (res.ok && res.config) Theme.applyConfig(res.config)
                                                }
                                            }
                                        }
                                        RowLayout {
                                            visible: stats.visible
                                            Layout.fillWidth: true
                                            spacing: 6
                                            PillButton { Layout.fillWidth: true; compact: true; variant: "primary"; text: "区间 FFT"; onClicked: fft.open() }
                                            PillButton { Layout.fillWidth: true; compact: true; variant: "primary"; text: "曲线拟合"; onClicked: fitDialog.open() }
                                        }
                                        // Bottom links: "清空数据  重置视角  A/B 标尺" (Screenshot 4)
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 4
                                            PillButton {
                                                compact: true; variant: "ghost"; text: "清空数据"
                                                onClicked: { root.recording.clearSamples(); root.bumpAllTicks(); root.notify("已清空波形数据") }
                                            }
                                            PillButton {
                                                compact: true; variant: "ghost"; text: "重置视角"
                                                onClicked: { timeline.reset(); panel.storeWave() }
                                            }
                                            PillButton {
                                                compact: true; variant: "ghost"
                                                text: timeline.marks.length >= 2 ? "清除标尺" : "A/B 标尺"
                                                onClicked: timeline.marks = timeline.marks.length >= 2 ? [] : [timeline.timeAt(0.25), timeline.timeAt(0.75)]
                                            }
                                        }
                                    }
                                }
                            }
                            Label {
                                anchors.left: parent.left
                                anchors.right: waveDrawer.visible ? waveDrawer.left : (poseDrawer.visible ? poseDrawer.left : parent.right)
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16
                                wrapMode: Text.WrapAnywhere
                                horizontalAlignment: Text.AlignHCenter
                                textFormat: Text.PlainText
                                visible: (body.pose && ((body.poseObjectsList.length > 0 && !scene.drawn) || scene.meshError.length > 0)) || (body.wave && !body.bound.length)
                                text: body.wave ? (root.live ? "按 Ctrl+K 添加变量，或点击右上角 ⚙ 波形 添加本窗口观测变量" : "就绪 · 点击右上角 连接 ▾ 开始实时采样，或按 Ctrl+K 添加变量") : scene.meshError || "等待有效姿态或位移数据"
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
                                onReleased: panel.dragging = false
                                onCanceled: panel.dragging = false
                                property point startStagePt
                                onPressed: event => {
                                    stage.activate(panel.index)
                                    panel.dragging = true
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
                // One shared pair of menus outside the panel Repeater (Qt 6.9).
                Item {
                    id: menuHost
                    property Item target: null
                    readonly property var panel: target
                    readonly property var body: target?.dropCanvas ?? ({wave:false,panes:1,groups:[],components:false,normalizeAll:false,style:"",yMode:""})
                    readonly property var timeline: target?.menuTimeline ?? ({marks:[]})
                    readonly property var stats: target?.menuStats ?? ({rows:[]})
                    readonly property var waveMouse: target?.menuMouse ?? ({pane:0,marker:-1})
                    readonly property var limitsDialog: target?.menuLimits
                    readonly property var fitDialog: target?.menuFit ?? ({methods:[]})
                    readonly property var fitOverlay: target?.menuOverlay
                    ThemedMenu {
                        id: abFitMenu
                        Instantiator {
                            model: menuHost.fitDialog.methods
                            delegate: ThemedMenuItem {
                                required property var modelData
                                text: modelData.label
                                onTriggered: menuHost.fitDialog.openWithMethod(modelData.key)
                            }
                            onObjectAdded: (i, item) => abFitMenu.insertItem(i, item)
                            onObjectRemoved: (i, item) => abFitMenu.removeItem(item)
                        }
                        ThemedMenuSeparator { visible: !!menuHost.body.fitOverlayData }
                        ThemedMenuItem {
                            visible: !!menuHost.body.fitOverlayData
                            text: "清除画布拟合曲线"
                            onTriggered: { menuHost.body.fitOverlayChannel = -1; menuHost.body.fitOverlayData = null; menuHost.fitOverlay.requestPaint() }
                        }
                    }
                    ThemedMenu {
                        id: waveMenu
                        ThemedMenuItem {
                            text: "展开数组分量"
                            visible: root.magnitudes.length>0
                            checkable: true
                            checked: menuHost.body.components
                            onTriggered: menuHost.body.components=!menuHost.body.components
                        }
                        ThemedMenuItem { text: menuHost.waveMouse.marker<0 ? "标记此处时间点 (中键)" : "删除此时间标记"; onTriggered: menuHost.timeline.toggle(menuHost.waveMouse.marker,menuHost.waveMouse.menuTime) }
                        ThemedMenuItem { text: "放置 A/B 双标尺"; onTriggered: menuHost.timeline.marks=[menuHost.timeline.timeAt(0.25),menuHost.timeline.timeAt(0.75)].concat(menuHost.timeline.marks.slice(2)) }
                        ThemedMenuItem { text: "设为标尺 A"; enabled: menuHost.waveMouse.marker>=0; onTriggered: menuHost.timeline.swap(0,menuHost.waveMouse.marker) }
                        ThemedMenuItem { text: "设为标尺 B"; enabled: menuHost.waveMouse.marker>=0 && menuHost.timeline.marks.length>=2; onTriggered: menuHost.timeline.swap(1,menuHost.waveMouse.marker) }
                        ThemedMenuItem {
                            text: "复制区间统计表"
                            enabled: menuHost.stats.rows.length>0
                            onTriggered: { root.recording.copyTable(menuHost.stats.tableText()); root.notify("已复制区间统计表") }
                        }
                        ThemedMenuItem { text: "交换标尺 A / B"; enabled: menuHost.timeline.marks.length>=2; onTriggered: menuHost.timeline.swap(0,1) }
                        ThemedMenuItem { text: "清除全部标记"; enabled: menuHost.timeline.marks.length>0; onTriggered: menuHost.timeline.marks=[] }
                        ThemedMenuItem {
                            text: menuHost.waveMouse.marker>=0 ? "⏱ 从此标记开始时光机回放" : "⏱ 从此时刻打开时光机回放"
                            onTriggered: menuHost.timeline.seek(menuHost.waveMouse.marker>=0 ? menuHost.timeline.marks[menuHost.waveMouse.marker] : menuHost.waveMouse.menuTime)
                        }
                        ThemedMenuSeparator {}
                        ThemedMenu {
                            title: "绘制方式 · "+menuHost.body.style
                            ThemedMenuItem { text: "阶跃"; onTriggered: { menuHost.panel.renderStyle=text; stage.dirty=true } }
                            ThemedMenuItem { text: "折线"; onTriggered: { menuHost.panel.renderStyle=text; stage.dirty=true } }
                            ThemedMenuItem { text: "散点"; onTriggered: { menuHost.panel.renderStyle=text; stage.dirty=true } }
                        }
                        ThemedMenu {
                            title: "纵轴 · "+menuHost.body.yMode
                            ThemedMenuItem { text: "当前Y"; onTriggered: menuHost.body.editAxis({yscale_mode:text}) }
                            ThemedMenuItem { text: "全局Y"; onTriggered: menuHost.body.editAxis({yscale_mode:text}) }
                            ThemedMenuItem { text: "锁定Y…"; onTriggered: menuHost.limitsDialog.open() }
                            ThemedMenuItem {
                                text: "全通道归一化 (0–1)"
                                checkable: true
                                checked: menuHost.body.normalizeAll
                                onTriggered: menuHost.body.editAxis({force_normalize:!menuHost.body.normalizeAll})
                            }
                            ThemedMenu {
                                id: individualNorms
                                title: "按变量归一化"
                                enabled: !menuHost.body.normalizeAll
                                Instantiator {
                                    model: menuHost.body.wave ? menuHost.body.groups : []
                                    delegate: ThemedMenuItem {
                                        required property string modelData
                                        text: modelData
                                        checkable: true
                                        checked: menuHost.body.normalized(menuHost.body.owners.find(w=>(w.watch_name || w.name)===modelData))
                                        onTriggered: menuHost.body.toggleNorm(modelData)
                                    }
                                    onObjectAdded: (index,object)=>individualNorms.insertItem(index,object)
                                    onObjectRemoved: (index,object)=>individualNorms.removeItem(object)
                                }
                            }
                        }
                        ThemedMenuItem { text: "添加子图 ("+menuHost.body.panes+"/4)"; enabled: menuHost.body.panes<4; onTriggered: menuHost.body.changeCount(1,0) }
                        ThemedMenuItem { text: "移除图 "+(menuHost.waveMouse.pane+1); enabled: menuHost.body.panes>1; onTriggered: menuHost.body.changeCount(-1,menuHost.waveMouse.pane) }
                        ThemedMenu {
                            id: assignments
                            title: "分配变量到图 "+(menuHost.waveMouse.pane+1)
                            Instantiator {
                                model: menuHost.body.wave ? menuHost.body.available : []
                                delegate: ThemedMenuItem {
                                    required property string modelData
                                    text: modelData
                                    checkable: true
                                    checked: menuHost.body.groups.includes(modelData) && menuHost.body.paneFor(modelData)===menuHost.waveMouse.pane
                                    onTriggered: menuHost.body.assignTo(modelData,menuHost.waveMouse.pane)
                                }
                                onObjectAdded: (index,object)=>assignments.insertItem(index,object)
                                onObjectRemoved: (index,object)=>assignments.removeItem(object)
                            }
                        }
                        ThemedMenu {
                            id: exclusions
                            title: "从窗口移除变量"
                            enabled: menuHost.body.groups.length>0
                            Instantiator {
                                model: menuHost.body.wave ? menuHost.body.groups : []
                                delegate: ThemedMenuItem {
                                    required property string modelData
                                    text: modelData
                                    onTriggered: menuHost.body.configure(menuHost.body.panes,menuHost.body.selected.filter(n=>n!==modelData),(n,i,p)=>p)
                                }
                                onObjectAdded: (index,object)=>exclusions.insertItem(index,object)
                                onObjectRemoved: (index,object)=>exclusions.removeItem(object)
                            }
                        }
                        ThemedMenuItem { text: "均分到 "+menuHost.body.panes+" 个子图"; enabled: menuHost.body.panes>1; onTriggered: menuHost.body.distribute(true) }
                        ThemedMenuItem { text: "全部归并到图 1"; enabled: menuHost.body.panes>1; onTriggered: menuHost.body.distribute(false) }
                        ThemedMenuItem {
                            visible: root.live && !root.replay
                            text: "跟随最新 10 秒"
                            onTriggered: { root.followLatest(); menuHost.timeline.seconds=10; menuHost.timeline.pan=1; menuHost.panel.storeWave() }
                        }
                        ThemedMenuItem { text: "重置视角"; onTriggered: { menuHost.timeline.reset(); menuHost.panel.storeWave() } }
                    }
                }
                // Keep the window identity and original symbol until a shared menu choice is committed.
                readonly property var poseLabels: ({
                    px:"位置 X", py:"位置 Y", pz:"位置 Z",
                    roll:"欧拉角 Roll", yaw:"欧拉角 Yaw", pitch:"欧拉角 Pitch",
                    qw:"四元数 W", qx:"四元数 X", qy:"四元数 Y", qz:"四元数 Z",
                    q:"四元数 (wxyz)", e:"欧拉角 (RYP)", r9:"旋转矩阵 (3×3)", m4:"齐次矩阵 (4×4)"
                })
                readonly property var xyLabels: ({x_var:"绑定为 X 轴", y_var:"绑定为 Y 轴"})
                function elementCount(w) {
                    if (w.count || w.is_struct || w.bit_size) return Number(w.count || 1)
                    const bytes = Number(String(w.dtype || "").slice(1))/8
                    return bytes ? Math.max(1,Math.floor(w.size/bytes)) : 1
                }
                function poseSlotFor(w) {
                    const count = elementCount(w)
                    if (count > 1) return ({3:"e",4:"q",9:"r9",16:"m4"})[count] || ""
                    const name = root.watchName(w).toLowerCase()
                    const axis = /(?:^|[._])(?:p|pos_?)?([xyz])$/.exec(name)
                    if (axis) return "p"+axis[1]
                    const part = /(?:^|[._])(roll|yaw|pitch|q[wxyz])$/.exec(name)
                    return part ? part[1] : ""
                }
                property var dragRow: null
                property point dragPos
                property var dropTarget: null
                property var pendingDrop: null
                function targetAt(pos,w) {
                    for (const hud of [hudCapsule,aiHudCapsule])
                        if (hud.visible && hud.contains(hud.mapFromItem(stage,pos.x,pos.y))) return null
                    let hit = null
                    for (let i=0; i<panels.count; ++i) {
                        const p = panels.itemAt(i)
                        if (p?.visible && (!hit || p.z >= hit.z) && p.contains(p.mapFromItem(stage,pos.x,pos.y))) hit=p
                    }
                    if (!hit) return null
                    const kind = hit.modelData.kind
                    if (!["wave","fft","xy","pose"].includes(kind)) return null
                    const canvas = hit.dropCanvas
                    const origin = canvas.mapToItem(stage,0,0)
                    const height = kind==="wave" ? canvas.paneHeight : canvas.height
                    const pane = kind==="wave" ? Math.max(0,Math.min(canvas.panes-1,Math.floor((pos.y-origin.y)/height))) : 0
                    const slot = kind==="pose" ? poseSlotFor(w) : kind==="xy" ?
                        (!canvas.xyConfig.x_var ? "x_var" : !canvas.xyConfig.y_var ? "y_var" : "") : ""
                    const hint = kind==="wave" ? "松手添加到 图"+(pane+1) : kind==="fft" ? "松手添加到 FFT 频谱" :
                        kind==="xy" ? "松手绑定到 XY 相图" : slot ? "松手绑定："+poseLabels[slot] : "松手选择 3D 绑定槽位…"
                    return {panel:hit,kind:kind,row:w,pane:pane,slot:slot,hint:hint,
                            x:origin.x,y:origin.y+pane*height,width:canvas.width,height:height}
                }
                function commitDrop(t,slot) {
                    if (!t?.panel || closed.includes(t.panel.index)) return
                    const n = root.watchName(t.row)
                    root.ensureSampledWatch(t.row,t.row.dtype || "f32")
                    if (t.kind==="wave") t.panel.assignVarToPane(n,t.pane)
                    else if (t.kind==="fft") t.panel.autoIncludeVar(n)
                    else if (t.kind==="xy") {
                        const change = {}
                        change[slot] = n
                        t.panel.dropCanvas.updateXy(change)
                    } else t.panel.bindPoseSlot(slot,n)
                    activate(t.panel.index)
                    root.notify("拖放 "+n+" → "+t.panel.modelData.title+" · "+
                        (t.kind==="wave" ? "图"+(t.pane+1) : poseLabels[slot] || xyLabels[slot] || "FFT"))
                }
                function cancelDrop() {
                    dragRow = null
                    dropTarget = null
                }
                function variableDrag(w,pos,release) {
                    if (!dragRow) root.appendLog("开始拖拽 "+root.watchName(w))
                    dragRow = w
                    dragPos = pos
                    dropTarget = targetAt(pos,w)
                    if (!release) return
                    const t = dropTarget
                    cancelDrop()
                    if (!t) { root.appendLog("取消拖放 "+root.watchName(w)); return }
                    if ((t.kind==="xy" || t.kind==="pose") && !t.slot) {
                        pendingDrop = t
                        slotMenu.popup(stage,pos.x,pos.y)
                    } else commitDrop(t,t.slot)
                }
                ThemedMenu {
                    id: slotMenu
                    readonly property var labels: stage.pendingDrop?.kind==="xy" ? stage.xyLabels : stage.poseLabels
                    Instantiator {
                        model: Object.keys(slotMenu.labels)
                        delegate: ThemedMenuItem {
                            required property string modelData
                            text: slotMenu.labels[modelData] || ""
                            onTriggered: stage.commitDrop(stage.pendingDrop,modelData)
                        }
                        onObjectAdded: (i,item) => slotMenu.insertItem(i,item)
                        onObjectRemoved: (i,item) => slotMenu.removeItem(item)
                    }
                }
                Rectangle {
                    visible: !!stage.dropTarget
                    z: 70
                    x: stage.dropTarget?.x ?? 0
                    y: stage.dropTarget?.y ?? 0
                    width: stage.dropTarget?.width ?? 0
                    height: stage.dropTarget?.height ?? 0
                    radius: 10
                    border.width: 2
                    border.color: Theme.primary
                    color: Theme.withAlpha(Theme.primary,0.12)
                    Label {
                        anchors.centerIn: parent
                        text: stage.dropTarget?.hint || ""
                        font.bold: true
                        color: Theme.primary
                        padding: 9
                        background: Rectangle { radius: 12; color: Theme.glassPopup }
                    }
                }
                Rectangle {
                    visible: !!stage.dragRow
                    z: 80
                    x: Math.min(stage.width-width,stage.dragPos.x+14)
                    y: Math.min(stage.height-height,stage.dragPos.y+16)
                    width: chip.implicitWidth+24
                    height: 34
                    radius: 17
                    color: Theme.withAlpha(Theme.headBg,0.92)
                    border.color: Theme.glassBorder
                    Row {
                        id: chip
                        anchors.centerIn: parent
                        spacing: 7
                        Rectangle { anchors.verticalCenter: parent.verticalCenter; width: 9; height: 9; radius: 5; color: stage.dragRow?.color || Theme.primary }
                        Label { color: Theme.fg; text: stage.dragRow ? root.watchName(stage.dragRow) : "" }
                        Label {
                            color: Theme.primary
                            text: stage.dragRow ? (stage.dragRow.dtype || "") + (stage.elementCount(stage.dragRow)>1 ? "["+stage.elementCount(stage.dragRow)+"]" : "") : ""
                        }
                    }
                }
                Timer {
                    interval: 1000
                    repeat: true
                    running: !aiBridgeDialog.visible
                    triggeredOnStart: true
                    onTriggered: aiBridgeDialog.syncStatus("")
                }
                HudCapsule {
                    id: aiHudCapsule
                    visible: aiBridgeDialog.running || root.aiVarNames.length>0 || root.virtualRows.length>0
                    aiMode: true
                    z: 51
                    collapsed: false
                    savedX: hudCapsule.x > stage.width/2 ? 16 : stage.width-width-16
                    savedY: 14
                    backend: root.recording
                    watches: root.aiRows
                    symbols: root.liveSymbols
                    live: root.live || root.virtualRows.length>0
                    hardwareConnected: false
                    tick: root.slowTick
                    formats: root.formats
                    typeFormatter: hudCapsule.typeFormatter
                    valueFormatter: hudCapsule.valueFormatter
                    windowBadgesFor: hudCapsule.windowBadgesFor
                    onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                    onCancelVariable: stage.cancelDrop()
                    onPositionCommitted: (hx,hy,col) => root.appendLog("[AI] 胶囊 "+(col ? "折叠" : "展开")+" · "+hx+", "+hy)
                    onOpenHistoryRequested: { root.appendLog("[AI] 打开接口"); aiBridgeDialog.open() }
                    onClearPlotsRequested: {
                        root.stopAiControl()
                        root.aiWatch({action:"clear"})
                    }
                }
                HudCapsule {
                    id: hudCapsule
                    onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                    onCancelVariable: stage.cancelDrop()
                    visible: root.showHudCapsule && stage.width > 340
                    z: 50
                    backend: root.recording
                    watches: root.hudRows
                    symbols: root.liveSymbols
                    live: root.live
                    hardwareConnected: (root.inPlaceConnected && root.targetProbe !== "mock") || (!root.inPlaceConnected && root.recording.isHardware())
                    tick: root.slowTick
                    formats: root.formats
                    typeFormatter: w => root.typeLabel(w)
                    windowBadgesFor: varName => {
                        const out = []
                        for (let i = 0; i < panels.count; ++i) {
                            if (stage.closed.includes(i)) continue
                            const w = root.allWindows[i]
                            const p = panels.itemAt(i)
                            if (!w || !p) continue
                            if (p.bindingsList().includes(varName)) out.push(w.short_tag || w.kind)
                        }
                        return out
                    }
                    valueFormatter: w => {
                        const ids = root.channelIds(w)
                        const samples = ids.map(i => i < 0 ? NaN : root.recording.at(i, root.fraction))
                        return root.valueText(w, samples, true)
                    }
                    onChildWatchRemoved: fullName => root.removeWatchEntry({name:fullName})
                    onWatchReordered: (fromIdx, toIdx) => {
                        const copy = root.hudVarNames.slice()
                        copy.splice(toIdx,0,copy.splice(fromIdx,1)[0])
                        root.hudVarNames = copy
                    }
                    onOpenSymbolPalette: symbolPalette.open()
                    onOpenManualWatch: manualWatchDialog.open()
                    onOpenHistoryRequested: historyDialog.open()
                    onWriteRequested: (w, newText) => {
                        const addr = typeof w.addr === "number" ? w.addr : parseInt(String(w.addr || "0"), 16)
                        const err = root.recording.writeVariable(addr, String(w.dtype || "u32"), Number(w.bit_offset || 0), Number(w.bit_size || 0), newText)
                        root.notify(err ? ("写入失败 · " + err) : ("已写入 " + (w.watch_name || w.name) + " = " + newText))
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
                        const wname = w.watch_name || w.name
                        if (!root.watches.some(x => (x.watch_name || x.name) === wname)) {
                            const dt = ["u8","i8","u16","i16","u32","i32","f32","f64"].includes(w.dtype) ? w.dtype : "f32"
                            root.ensureSampledWatch(w, dt)
                        }
                        let idx = (stage.focused >= 0 && !stage.closed.includes(stage.focused) && root.allWindows[stage.focused]?.kind === "wave")
                            ? stage.focused
                            : root.allWindows.findIndex((win, i) => win.kind === "wave" && !stage.closed.includes(i))
                        if (idx < 0) {
                            stage.addWave([wname], Math.max(1, paneIdx + 1))
                            idx = panels.count - 1
                        }
                        const p = panels.itemAt(idx)
                        if (p) {
                            p.assignVarToPane(wname, paneIdx)
                            stage.activate(idx)
                            root.notify("已将 " + wname + " 分配到图 " + (paneIdx + 1))
                        }
                    }
                    onNormalizeToggled: w => {
                        const wname = w.watch_name || w.name
                        let idx = (stage.focused >= 0 && !stage.closed.includes(stage.focused) && root.allWindows[stage.focused]?.kind === "wave")
                            ? stage.focused
                            : root.allWindows.findIndex((win, i) => win.kind === "wave" && !stage.closed.includes(i))
                        if (idx < 0) {
                            root.notify("请先新建波形窗口")
                            return
                        }
                        const p = panels.itemAt(idx)
                        if (p) {
                            p.toggleVarNorm(wname)
                            root.notify("已切换 " + wname + " 归一化 (0–1)")
                        }
                    }
                    onBindPoseRequested: (slot, w) => {
                        const wname = w.watch_name || w.name
                        if (!root.watches.some(x => (x.watch_name || x.name) === wname)) {
                            const dt = ["u8","i8","u16","i16","u32","i32","f32","f64"].includes(w.dtype) ? w.dtype : "f32"
                            root.ensureSampledWatch(w, dt)
                        }
                        let idx = (stage.focused >= 0 && !stage.closed.includes(stage.focused) && root.allWindows[stage.focused]?.kind === "pose")
                            ? stage.focused
                            : root.allWindows.findIndex((win, i) => win.kind === "pose" && !stage.closed.includes(i))
                        if (idx < 0) {
                            stage.addPose([])
                            idx = panels.count - 1
                        }
                        const p = panels.itemAt(idx)
                        if (p) {
                            p.bindPoseSlot(slot, wname)
                            stage.activate(idx)
                            root.notify("已绑定 3D " + slot + " ← " + wname)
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
                        root.bumpAllTicks()
                        root.notify("已清空采样历史")
                    }
                    onImportCsvRequested: csvImportDialog.open()
                    onExportCsvRequested: {
                        if (!JSON.parse(root.recording.historySummary()).exportable)
                            root.notify("暂无可导出样本")
                        else historyDialog.openExport()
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
                    }
                    PillButton {
                        visible: tabs.currentIndex === 0 && root.isHardware && writeUnlockBox.checked &&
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
                        readonly property bool watched: root.hudVarNames.includes(root.watchName(modelData))
                        variant: tabs.currentIndex === 0 ? "danger" : (watched ? "tonal" : "primary")
                        text: tabs.currentIndex === 0 ? "移除" : watched ? "已监视" : "添加"
                        enabled: tabs.currentIndex === 0 || (!modelData.ambiguous && !watched && kind.count > 0)
                        onClicked: {
                            if (tabs.currentIndex === 0) {
                                root.removeWatchEntry(modelData)
                            } else root.addWatch(modelData, kind.currentText)
                        }
                    }
                }
            }
            Label { anchors.centerIn: parent; visible: !list.count; color: Theme.muted; text: "暂无匹配项" }
        }

        // 2.5 Time Machine historical review / replay bar (1:1 Python qt_app.py::_build_time_machine_bar)
        Rectangle {
            id: tmBar
            readonly property bool expanded: root.reviewing || root.tmBarVisible
            property real tmHeight: expanded ? 44 : 0
            Behavior on tmHeight { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
            visible: tmHeight > 0.5
            clip: true
            Layout.fillWidth: true
            Layout.preferredHeight: tmHeight
            color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.border }
            readonly property color tmAccent: Theme.isDark ? "#C084FC" : "#7C3AED"
            readonly property real curTime: { if (!tmBar.visible) return 0; const _t = root.slowTick; return root.recording.start() + root.recording.duration() * root.fraction }
            readonly property real endTime: { if (!tmBar.visible) return 0; const _t = root.slowTick; return root.recording.start() + root.recording.duration() }
            RowLayout {
                anchors { fill: parent; leftMargin: 14; rightMargin: 14 }
                spacing: 8
                // LIVE / REPLAY badge
                Rectangle {
                    implicitWidth: 62; implicitHeight: 24; radius: 6
                    color: root.browsing ? Theme.withAlpha(tmBar.tmAccent, 0.18) : Theme.withAlpha(Theme.ok, 0.14)
                    Label {
                        anchors.centerIn: parent
                        text: root.browsing ? "REPLAY" : "LIVE"
                        color: root.browsing ? tmBar.tmAccent : Theme.ok
                        font.pixelSize: 11; font.bold: true
                    }
                }
                // Previous sample step (monochrome vector icon — 1:1 Python make_step_icon)
                PillButton {
                    compact: true; implicitWidth: 38; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: ""
                    contentItem: Item {
                        Canvas {
                            anchors.centerIn: parent; width: 12; height: 12
                            onPaint: {
                                const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                                ctx.fillStyle = Theme.fg
                                ctx.fillRect(1.5, 2, 1.8, 8)
                                ctx.beginPath(); ctx.moveTo(10.5, 2); ctx.lineTo(10.5, 10); ctx.lineTo(4.2, 6); ctx.closePath(); ctx.fill()
                            }
                        }
                    }
                    onClicked: root.stepReplaySample(-1)
                }
                // Play / Pause primary pill (monochrome vector icon — 1:1 Python make_play_icon / make_pause_icon)
                PillButton {
                    compact: true; variant: "primary"; implicitWidth: 46; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: ""
                    contentItem: Item {
                        Canvas {
                            id: tmPlayIcon
                            anchors.centerIn: parent; width: 12; height: 12
                            property bool isPlaying: root.playing
                            onIsPlayingChanged: requestPaint()
                            onPaint: {
                                const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                                ctx.fillStyle = Theme.primaryText
                                if (isPlaying) {
                                    ctx.fillRect(2, 1.8, 2.8, 8.4)
                                    ctx.fillRect(7.2, 1.8, 2.8, 8.4)
                                } else {
                                    ctx.beginPath(); ctx.moveTo(2.5, 1.5); ctx.lineTo(2.5, 10.5); ctx.lineTo(10.5, 6); ctx.closePath(); ctx.fill()
                                }
                            }
                        }
                    }
                    onClicked: root.togglePlayback()
                }
                // Next sample step (monochrome vector icon — 1:1 Python make_step_icon)
                PillButton {
                    compact: true; implicitWidth: 38; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: ""
                    contentItem: Item {
                        Canvas {
                            anchors.centerIn: parent; width: 12; height: 12
                            onPaint: {
                                const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                                ctx.fillStyle = Theme.fg
                                ctx.beginPath(); ctx.moveTo(1.5, 2); ctx.lineTo(1.5, 10); ctx.lineTo(7.8, 6); ctx.closePath(); ctx.fill()
                                ctx.fillRect(8.7, 2, 1.8, 8)
                            }
                        }
                    }
                    onClicked: root.stepReplaySample(1)
                }
                // Global Time Machine scrubber slider
                ThemedSlider {
                    Layout.fillWidth: true
                    value: root.fraction
                    onMoved: root.seekTime(root.recording.start() + value * root.recording.duration())
                }
                // Current / total time monospace readout ("35.697s / 35.697s")
                Label {
                    Layout.minimumWidth: 142
                    horizontalAlignment: Text.AlignRight
                    font.family: "monospace"; font.pixelSize: 12; font.bold: true
                    color: Theme.fg
                    textFormat: Text.PlainText
                    text: tmBar.curTime.toFixed(3) + "s / " + tmBar.endTime.toFixed(3) + "s"
                }
                // Replay speed selector
                ThemedComboBox {
                    Layout.preferredWidth: 72
                    popupMinWidth: 72
                    implicitHeight: 28
                    model: ["0.25×", "0.5×", "1×", "2×", "5×"]
                    currentIndex: 2
                    onActivated: i => root.replaySpeed = [0.25, 0.5, 1.0, 2.0, 5.0][i] || 1.0
                }
                // Collapse button
                PillButton {
                    compact: true; implicitHeight: 28
                    text: "收起"
                    onClicked: root.exitTimeMachine(true)
                }
            }
        }

        // 3. Animated collapsible bottom log drawer (matches Python log_drawer)
        Rectangle {
            Layout.fillWidth: true
            property real logDrawerHeight: root.logDrawerOpen ? 168 : 0
            Layout.preferredHeight: logDrawerHeight
            visible: logDrawerHeight > 0.5
            clip: true
            color: Theme.withAlpha(Theme.winBg, 0.96)
            Behavior on logDrawerHeight { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
            Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.glassBorder }
            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 8
                spacing: 4
                RowLayout {
                    Layout.fillWidth: true
                    Label { text: "日志（" + root.logEntries.length + " 条）"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                    Item { Layout.fillWidth: true }
                    PillButton {
                        compact: true; variant: "ghost"; implicitHeight: 22; text: "复制"
                        onClicked: root.recording.copyTable(root.logEntries.map(e => "[" + e.ts + "] " + e.msg).join("\n"))
                    }
                    PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "清空"; onClicked: { root.logEntries = []; root.unreadLogs = 0 } }
                    PillButton { compact: true; variant: "ghost"; implicitHeight: 22; text: "收起"; onClicked: root.logDrawerOpen = false }
                }
                ListView {
                    id: logList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: root.logEntries
                    ScrollBar.vertical: ScrollBar {}
                    onVisibleChanged: if (visible) Qt.callLater(() => logList.positionViewAtEnd())
                    delegate: RowLayout {
                        required property var modelData
                        width: logList.width - 14
                        spacing: 8
                        Label {
                            text: "[" + modelData.ts + "]"
                            Layout.alignment: Qt.AlignTop
                            font.family: "monospace"; font.pointSize: Theme.logFontSize
                            color: Theme.muted
                        }
                        Label {
                            Layout.fillWidth: true
                            text: modelData.msg
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            font.family: "monospace"; font.pointSize: Theme.logFontSize
                            color: modelData.level === "error" ? Theme.danger : modelData.level === "warn" ? Theme.warn :
                                   modelData.level === "ok" ? Theme.ok : Theme.fg
                        }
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
                         : topbarRow.hardwarePaused || root.data.warning ? Theme.warn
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
                        const _t = root.statusTick
                        const fps = root.collecting ? Math.max(1, Math.min(120, root.uiFps)) : root.uiFps
                        if (!root.live) return "FPS " + fps + " · 0 Hz"
                        const hz = Math.round(root.recording.rate())
                        const blks = root.recording.swdBlocks()
                        if (root.replay) return "FPS " + fps + " · 回放 " + hz + " Hz"
                        return "FPS " + fps + " · " + hz + " Hz" + (root.recording.hssActive() ? " · HSS" : blks > 0 ? (" · SWD×" + blks) : "")
                    }
                }
                PillButton {
                    compact: true
                    implicitHeight: 22
                    id: tmToggle
                    text: "⏱ 时光机"
                    visible: {
                        const tick = root.slowTick
                        return root.recording.duration() > 0.002 || root.browsing || root.tmBarVisible
                    }
                    variant: tmBar.expanded ? "tonal" : "ghost"
                    onClicked: {
                        if (tmBar.expanded) root.exitTimeMachine(true)
                        else root.tmBarVisible = true
                    }
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 22
                    text: (root.unreadLogs > 0 ? "● " : "") + (root.logDrawerOpen ? "日志 ▾" : "日志 ▴")
                    onClicked: root.toggleLogDrawer()
                    contentItem: Row {
                        spacing: 4
                        Rectangle {
                            visible: root.unreadLogs > 0
                            width: 7; height: 7; radius: 4
                            anchors.verticalCenter: parent.verticalCenter
                            color: Theme.warn
                        }
                        Label {
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.logDrawerOpen ? "日志 ▾" : "日志 ▴"
                            color: Theme.fg
                            font.pixelSize: 11
                        }
                    }
                }
            }
        }
    }
}
