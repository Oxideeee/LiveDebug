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
        .concat(analysisReady ? mathRows.map(m=>m.name) : [])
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
        triggerZero=null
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
    readonly property var samplingQuality: {
        const revision = statusTick
        return live ? JSON.parse(recording.samplingQuality()) : ({})
    }
    property real fraction: replay ? 0 : 1
    property string failure: ""
    function bumpAllTicks() {
        ++root.tick
        ++root.slowTick
        ++root.statusTick
    }
    component LiveRefresh: Item {
        id: clock
        required property QtObject project
        required property real waveHz
        Timer {
            // Drain the bounded recording queue even when every curve is hidden.
            interval: 16
            repeat: true
            running: clock.project.collecting
            onTriggered: {
                clock.project.failure = clock.project.recording.pump()
                if (clock.project.failure) {
                    clock.project.collecting = false
                    clock.project.bumpAllTicks()
                }
            }
        }
        Timer {
            interval: Math.max(16, Math.round(1000 / Math.max(1, clock.waveHz)))
            repeat: true
            running: clock.project.collecting || clock.project.aiHasChannels
            onTriggered: {
                ++clock.project.tick
                ++clock.project.frameCounter
            }
        }
        Timer {
            interval: 50
            repeat: true
            running: clock.project.collecting || clock.project.aiHasChannels
            onTriggered: {
                clock.project.syncReview()
                ++clock.project.slowTick
                if (clock.project.slowTick % 4 === 0) {
                    ++clock.project.statusTick
                    if (typeof clock.project.recording.sessionWarning === "function") {
                        const warn = clock.project.recording.sessionWarning()
                        if (warn) clock.project.notify(warn, "warn")
                    }
                }
            }
        }
    }
    LiveRefresh { project: root; waveHz: Number(Theme.config.wave_max_hz) || 1000 }
    required property string snapshot
    property var docOverride: null
    readonly property var data: docOverride !== null ? docOverride : JSON.parse(snapshot)
    readonly property string projectSource: data.source || ""
    readonly property var profile: data.profile
    function readAnalysis(value) {
        if (!value || !Array.isArray(value.math)) return ({})
        if (!value.math.every(m=>m && typeof m.name==="string" && Array.isArray(m.inputs))) return ({})
        return {math:value.math,algorithms:value.algorithms || {},trigger:Object.assign({},analysisDialog.defaults,value.trigger)}
    }
    property var analysisConfig: ({})
    property bool analysisReady: false
    readonly property var analysisSources: {
        const epoch = channelEpoch
        if (connected || replay) return Array.from(recording.scopeSources())
        return watches.filter(w=>!w.is_struct).reduce((names,w)=>names.concat(w.count>1
            ? Array.from({length:w.count},(_,i)=>watchName(w)+"["+i+"]") : [watchName(w)]),[])
    }
    readonly property var mathRows: (analysisConfig.math || []).map(m =>
        Object.assign({},m,{virtual:true,math:true,dtype:"f64",count:1}))
    readonly property var trigger: analysisConfig.trigger || ({mode:"free"})
    property var triggerState: ({})
    property var triggerZero: null
    readonly property bool triggering: analysisReady && trigger.mode !== "free"
    readonly property string triggerLabel: !analysisReady ? "触发" :
        ({busy:"重算中",free:"触发",armed:replay?(triggerState.serial?"已捕获":"未命中"):"等待触发",post:"采集后窗",auto:"自动",held:"已捕获",error:"重算失败"})[triggerState.status] || "触发"
    property var editingCapsule: null
    function pickMathInput(callback) {
        symbolPalette.openForPick("添加数学输入 · 选择标量或输入地址", callback)
    }
    function applyWithInputs(config, pending) {
        if (replay) return "回放只能使用已录制的变量"
        if (recording.capturePath()) return "请先结束 CSV 录制"
        const names = Array.from(new Set(analysisSources.concat(pending.map(p => p.name))))
        const invalid = recording.validateScope(JSON.stringify(config),JSON.stringify(names))
        if (invalid) return invalid
        const previous = watches
        for (const p of pending) ensureSampledWatch(p.row,p.dtype,false)
        const failed = syncLiveWatches()
        const err = failed || applyAnalysis(config)
        if (err) {
            watches = previous
            if (!failed) syncLiveWatches()
        }
        return err
    }
    function showMath(name,seeds,owner=mathHud,draftName="") {
        if (analysisDialog.visible || triggerDialog.visible) { notify("请先应用或取消当前设置","warn"); return }
        owner.reveal()
        editingCapsule = owner
        analysisDialog.editMath(name,seeds,owner.groupNumber,draftName)
    }
    function showTrigger(source) {
        if (analysisDialog.visible || triggerDialog.visible) { notify("请先应用或取消当前设置","warn"); return }
        triggerDialog.editTrigger(source)
        if (source && triggerDialog.trigger.mode==="free") triggerDialog.update("mode","single")
    }
    function clearTrigger() {
        triggerState = {}
        triggerZero = null
    }
    function previewAnalysis(config,name) {
        return connected || replay ? recording.previewScope(JSON.stringify(config),name) : "连接后预览"
    }
    function applyAnalysis(config,restore=false) {
        const next=Object.assign({},config,{version:1})
        const algorithms={}
        for (const row of next.math || []) {
            if (row.algorithm && config.algorithms?.[row.algorithm]) algorithms[row.algorithm]=config.algorithms[row.algorithm]
        }
        if (config.algorithms) next.algorithms=algorithms
        const err=recording.configureScope(JSON.stringify(next),JSON.stringify(analysisSources))
        if (err) return err
        const wasTriggering=triggering
        analysisConfig=next
        analysisReady=connected || replay
        clearTrigger()
        if (!restore) stage.dirty=true
        if (connected && (triggering || wasTriggering)) followLatest()
        bumpAllTicks()
        if (analysisReady) refreshTrigger()
        return ""
    }
    function restoreAnalysis() {
        clearTrigger()
        analysisReady=false
        if (!analysisConfig.math?.length && (!trigger.mode || trigger.mode==="free")) return
        const err=applyAnalysis(analysisConfig,true)
        if (err) notify("分析配置未启用 · "+err,"warn")
    }
    function analysisEditBusy() {
        return analysisDialog.visible || triggerDialog.visible || mathConfirmation.visible ? "请先完成当前设置或删除确认" : ""
    }
    function mathEditError() {
        if (recording.capturePath()) return "请先结束 CSV 录制"
        if (analysisDialog.visible || triggerDialog.visible) return "请先应用或取消当前设置"
        return ""
    }
    function freeTrigger() { return Object.assign({}, analysisDialog.defaults) }
    function mathDependents(name) { return mathHud.dependents(name) }
    function removeMath(name, cascade=false) { return mathHud.removeOutput(name, cascade) }
    function requestMathRemoval(name) {
        const lock = mathEditError()
        if (lock) { notify(lock, "warn"); return }
        const plan = mathHud.removalPlan(name)
        if (plan.warning) {
            mathConfirmation.outputName = name
            mathConfirmation.warning = plan.warning
            mathConfirmation.open()
            return
        }
        const err = removeMath(name)
        if (err) notify(err, "warn")
    }
    Dialog {
        id: mathConfirmation
        property string outputName
        property string warning
        modal: true
        anchors.centerIn: parent
        width: Math.min(460, root.width - 32)
        title: "删除数学输出"
        background: GlassPanel { underlay: true }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.fg
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                text: "删除 " + mathConfirmation.outputName + " 将" + mathConfirmation.warning + "。原始变量会保留。"
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                PillButton { text: "取消"; variant: "ghost"; onClicked: mathConfirmation.reject() }
                PillButton { text: "确认删除"; onClicked: mathConfirmation.accept() }
            }
        }
        onAccepted: {
            if (mathHud.removalPlan(outputName).warning !== warning) {
                root.notify("引用已变化，请重新确认删除", "warn")
                return
            }
            const err = root.removeMath(outputName, true)
            if (err) root.notify(err, "warn")
        }
    }
    function unbindMath(names) {
        // Normal chart edits prune unowned inputs. Removing a formula must keep its raw watches.
        for (let i = 0; i < panels.count; ++i) {
            const p = panels.itemAt(i)
            if (!p || !p.bindingsList().some(n => names.includes(n))) continue
            mathHud.unbindPanel(p, names)
        }
    }
    function editMathStyle(w,change) {
        analysisConfig=Object.assign({},analysisConfig,{math:analysisConfig.math.map(m=>m.name===w.name?Object.assign({},m,change):m)})
        stage.dirty=true
    }
    function setLevel(key,value) {
        const tr=Object.assign({},trigger)
        tr[key]=value
        const err=applyAnalysis(Object.assign({},analysisConfig,{trigger:tr}))
        if (err) notify(err,"warn")
    }
    function locateTrigger(t) {
        if (t===undefined || t===null) return
        triggerZero=t
        seekTime(t)
        if (t-trigger.pre < (triggerState.first ?? recording.start())) notify("触发前数据不足，显示已有样本","warn")
    }
    function refreshTrigger() {
        const state=JSON.parse(recording.scopeState(""))
        const before=triggerState
        triggerState=state
        for (const id of Object.keys(state.algorithm_errors || {})) {
            if (state.algorithm_errors[id]!==before.algorithm_errors?.[id])
                notify("F(x) · "+id+" · "+state.algorithm_errors[id],"warn")
        }
        if (before.status==="busy" && state.status!=="busy") bumpAllTicks()
        if (state.serial && state.serial!==before.serial) locateTrigger(replay ? state.hits[0] : state.hits[state.hits.length-1])
        if (state.first!==undefined && state.first!==null && triggerZero!==null && state.first>triggerZero+1e-10) {
            followLatest()
            notify("捕获已超出精确缓存，请从历史会话回放","warn")
        }
        if (state.status==="auto" && triggerZero!==null && !replay) followLatest()
    }
    Timer {
        interval:50; repeat:true
        running: ((root.triggering || root.mathRows.some(m=>!!m.algorithm)) && root.collecting) || root.triggerState.status==="busy"
        onTriggered: root.refreshTrigger()
    }
    AnalysisDialog {
        id: analysisDialog
        project: root
        onCreated: if (root.editingCapsule) root.editingCapsule.draft = null
    }
    AnalysisDialog { id: triggerDialog; project: root }
    ThemedMenu {
        id: triggerMenu
        readonly property var hits: root.triggerState.hits || []
        readonly property int hitIndex: hits.indexOf(root.triggerZero)
        ThemedMenuItem {text:"触发设置…"; onTriggered:root.showTrigger("")}
        ThemedMenuItem {text:root.replay?"重新搜索":"重新等待"; enabled:root.triggering; onTriggered:root.restoreAnalysis()}
        ThemedMenuItem {
            text:"强制触发"
            enabled:root.collecting && root.triggering && ["armed","auto"].includes(root.triggerState.status)
            onTriggered:root.recording.scopeState("force")
        }
        ThemedMenuItem {text:"上一次";enabled:triggerMenu.hitIndex>0;onTriggered:root.locateTrigger(triggerMenu.hits[triggerMenu.hitIndex-1])}
        ThemedMenuItem {text:"下一次";enabled:triggerMenu.hitIndex+1<triggerMenu.hits.length;onTriggered:root.locateTrigger(triggerMenu.hits[triggerMenu.hitIndex+1])}
        ThemedMenuItem {text:"导出捕获 CSV…";enabled:triggerMenu.hitIndex>=0;onTriggered:{triggerExport.zero=root.triggerZero;triggerExport.open()}}
        ThemedMenuItem {text:root.replay?"退出触发":"返回实时";enabled:root.triggering;onTriggered:root.setLevel("mode","free")}
    }
    function triggerActions(button) { triggerMenu.popup(button,0,button.height) }
    ThemedFileDialog {
        id:triggerExport
        property real zero
        rememberKey:"csv"; backend:root.recording
        title:"导出捕获"; saveMode:true; defaultName:"Trigger.csv"; defaultSuffix:"csv"
        filterItems:[{label:"CSV (*.csv)",exts:"csv"}]
        onFileAccepted:p=>root.recording.exportTrigger(root.recording.localFile(p),zero)
    }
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
            root.restoreAnalysis()
            root.bumpAllTicks()
        } else {
            const error = res.error || "采样计划被拒绝"
            root.notify("更新监视列表失败 · " + error, "error")
            return error
        }
    }
    function targetMode() {
        if (targetProbe === "mock") return "demo"
        const address = targetSerial.trim() || (targetProbe === "gdb" ? "127.0.0.1:3333" : "")
        return targetProbe + ":" + address
    }
    function connectInPlaceNow(autoRun, resetAfter) {
        if (releaseCheck.running || root.connected) return false
        const mode = targetMode()
        root.recording.setRetention(
            Number(Theme.config.exact_cache_s || 300),
            !!Theme.config.archive_compress
        )
        root.recording.setPreferHss(Theme.config.prefer_hss !== false)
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
        root.restoreAnalysis()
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
    Timer {
        id: releaseCheck
        interval: 100
        repeat: true
        property int ticks: 0
        onTriggered: root.checkRelease()
    }
    function checkRelease() {
        const status = recording.finishDisconnect()
        if (status === "pending") {
            if (!releaseCheck.running) {
                releaseCheck.ticks = 0
                releaseCheck.start()
                root.notify("正在释放探针…", "info")
            } else if (++releaseCheck.ticks === 20) {
                root.notify("探针仍未响应，请检查 USB 和目标板连线。释放完成后可重新连接。", "warn")
            }
            return
        }
        releaseCheck.stop()
        if (status) root.notify(status, "warn")
        else root.notify("已断开")
    }
    function disconnectInPlaceNow() {
        connectionCheck.stop()
        stopAiControl()
        aiHasChannels=false
        aiVisible=false
        root.analysisReady=false
        root.clearTrigger()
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
        checkRelease()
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
            analysisDialog.close(); triggerDialog.close()
            analysisConfig={}
            restoreCapsules({})
            analysisReady=false
            clearTrigger()
            recording.configureScope("{}","[]")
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
        analysisDialog.close(); triggerDialog.close()
        analysisConfig=readAnalysis(parsed.profile.analysis)
        restoreCapsules(parsed.profile)
        analysisReady=false
        clearTrigger()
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
    BlackBox { id: boxPanel; recording:root.recording }
    ExperimentDesk { id:desk; project:root }
    function openVersions(group) { desk.openGroup(group) }
    function experimentFor(group) {
        for(let i=0;i<allWindows.length;++i) {
            if(allWindows[i].kind!=="response" || stage.closed.includes(i))continue
            const view=panels.itemAt(i)?.responseItem, e=view?.selected
            if(e && e.config?.group===group)
                return {window:view.windowId,id:e.id,label:e.label,metrics:e.metrics,config:e.config,trigger:e.trigger}
        }
        return null
    }
    property var tuningGroups: []
    Component {
        id:tuningFactory
        TuningPanel { project:root }
    }
    function addTuning(cfg={}) {
        let n=1
        while (tuningGroups.some(g=>g.number===n)) ++n
        const item=tuningFactory.createObject(stage,{number:cfg.number||n,initial:cfg,
            x:cfg.x??(36+20*n),y:cfg.y??(70+25*n)})
        if (!item) throw Error("无法创建调参胶囊")
        tuningGroups=tuningGroups.concat([item])
        return item
    }
    function removeTuning(g) {
        g.lock()
        tuningGroups=tuningGroups.filter(x=>x!==g)
        g.destroy()
        pruneWatches()
        markAnalysisDirty()
    }
    function tuningCommand(cmd,a) {
        const action=a.action||"list"
        let g=tuningGroups.find(x=>x.number===a.group)
        if (cmd!=="ld_manage_tuning") {
            if (!g || !JSON.parse(recording.guiBridgeStatus()).allow_write) throw Error("write_locked")
            return g.submit(a.values,cmd==="ld_rollback_tuning","MCP")
        }
        if (action==="create" || action==="configure") {
            if (action==="create") {
                if (tuningGroups.length>=32) throw Error("调参胶囊已达上限")
                g=addTuning()
            }
            if (!g) throw Error("找不到调参胶囊")
            try { g.configure(a.title||g.title,a.rows||g.rows) }
            catch(err) { if (action==="create") removeTuning(g); throw err }
        } else if (action!=="list") throw Error("无效操作")
        return {ok:true,groups:tuningGroups.map(x=>x.describe())}
    }
    property var extraCapsules: []
    readonly property var mathCapsules: [mathHud].concat(extraCapsules.filter(c => c.mathMode))
    readonly property var mathDrafts: mathCapsules.filter(c => c.draft).map(c => c.draft.name)
    function addCapsule(math, cfg=null) {
        if (!cfg && math && !mathHud.shown) { mathHud.reveal(); return }
        const old = !cfg && extraCapsules.find(c => c.mathMode === math && !(math ? c.shown : c.visible))
        if (old) {
            if (math) old.reveal()
            else { old.visible = true; old.collapsed = false }
            return
        }
        let n = cfg?.number || 2
        while (extraCapsules.some(c => c.mathMode === math && c.groupNumber === n)) ++n
        const offset = extraCapsules.length + 1
        const props = {groupNumber:n, savedX:cfg?.x ?? (math ? 348 : 16) + 24*(offset%6),
                       savedY:cfg?.y ?? 100 + 62*(offset%7), collapsed:!!cfg?.collapsed}
        if (math) props.shown = cfg?.shown !== false
        else { props.members = cfg?.members || []; props.visible = cfg?.shown !== false }
        const item = (math ? extraMath : extraWatch).createObject(stage,props)
        if (item) extraCapsules = extraCapsules.concat([item])
    }
    function restoreCapsules(doc) {
        desk.reset(doc.versions)
        for (const g of tuningGroups) { g.lock(); g.destroy() }
        tuningGroups=[]
        for (const cfg of (doc.tuning||[])) addTuning(cfg)
        analysisTools.drafts={}
        const old = extraCapsules
        extraCapsules = []
        for (const c of old) c.destroy()
        mathHud.restore(doc)
        for (const cfg of (Array.isArray(doc.capsules) ? doc.capsules : [])) {
            if (!Number.isSafeInteger(cfg?.number) || cfg.number < 2 || !Array.isArray(cfg.members)
                || cfg.members.some(name => typeof name !== "string")) continue
            addCapsule(!!cfg.math,cfg)
        }
        for (const m of mathRows)
            if (m.capsule > 1 && !mathCapsules.some(c => c.groupNumber === m.capsule))
                addCapsule(true,{number:m.capsule})
    }
    function capsuleSnapshot() {
        return extraCapsules.map(c => ({math:c.mathMode,number:c.groupNumber,x:c.savedX,y:c.savedY,
            collapsed:c.collapsed,shown:c.mathMode ? c.shown : c.visible,members:c.mathMode ? [] : c.members}))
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
        for (const g of tuningGroups) for (const row of g.rows) used.add(row.name)
        for (const c of extraCapsules) if (!c.mathMode) for (const name of c.members) used.add(name)
        for (const m of mathRows) for (const input of m.inputs) used.add(input)
        if (trigger.mode!=="free") {
            if (trigger.kind==="expr") for (const input of (trigger.inputs||[])) used.add(input)
            else used.add(trigger.source)
        }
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
        if (ensureSampledWatch(row,type)) return
        if (!hudVarNames.includes(wname)) hudVarNames = hudVarNames.concat([wname])
        hudCapsule.collapsed = false
        root.notify("已添加到变量胶囊 " + wname)
    }
    function ensureSampledWatch(row, type, sync=true) {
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
        const previous = watches
        watches = watches.concat([entry])
        if (cnt > 1 && !isStruct)
            watches = watches.filter(w => !arrayOwner(watchName(w)))
        if (sync) {
            const error = syncLiveWatches()
            if (error) {
                watches = previous
                return error
            }
            appendLog("已加入采样 " + wname)
        }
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
    onIsHardwareChanged: if (!isHardware) writeUnlocked = false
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
        else Qt.callLater(() => logDrawer.listView.positionViewAtEnd())
    }
    function notify(msg, level) {
        notice = msg
        appendLog(msg, level || (/失败|无效/.test(msg) ? "error" : /暂无|请先|已在/.test(msg) ? "warn" : "ok"))
    }
    onFailureChanged: if (failure) appendLog(failure, "error")
    Component.onCompleted: {
        analysisConfig=readAnalysis(profile.analysis)
        restoreCapsules(profile)
        if (connected || replay) Qt.callLater(root.restoreAnalysis)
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
            root.syncSessionCache()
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
        hardwareConnected: root.connected && root.isHardware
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
    function syncSessionCache() {
        if (typeof root.recording.configureSessions !== "function") return
        const cfg = Theme.config || {}
        const label = (profile && profile.name ? String(profile.name) : "") || targetDevice || "LiveDebug"
        root.recording.configureSessions(
            cfg.session_enabled !== false,
            Number(cfg.session_gb ?? 5),
            Math.max(0, Math.round(Number(cfg.session_days ?? 30))),
            label
        )
    }
    HistoryDialog {
        id: historyDialog
        quality: root.samplingQuality
        onLocate: t => {
            if (t < root.recording.start() || t > root.recording.start() + root.recording.duration()) {
                root.notify("该区间已超出保留范围")
                return
            }
            root.seekTime(t)
        }
        onReplaySession: (path,analysis) => {
            if (!root.recording.replayCache(path,analysis)) root.notify("打开缓存回放失败")
        }
        onSessionSettingsChanged: root.syncSessionCache()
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
        case "identify": case "frequency": case "delay": case "filter": case "waterfall": stage.addLab(kind); break
        case "response": stage.addResponse(); break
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
    function aiAdd(name, sync=true) {
        if (mathRows.some(m=>m.name===name)) return
        if (virtualName(name) && names.includes(name)) return
        if (!watches.some(w=>watchName(w)===name) && !arrayOwner(name)) {
            const row=liveSymbols.find(s=>watchName(s)===name)
            if (!row || row.ambiguous) {
                if (names.includes(name)) return
                throw Error("unknown or ambiguous symbol " + name)
            }
            const error = ensureSampledWatch(row,row.dtype,sync)
            if (error) throw Error(error)
        }
        if (!aiVarNames.includes(name)) {
            aiVarNames = aiVarNames.concat([name])
            if (sync) appendLog("[AI] 添加观测 " + name)
        }
    }
    function aiWatch(a) {
        const ns=a.names || (a.name ? [a.name] : [])
        const op=a.action
        if (ns.some(n=>mathRows.some(m=>m.name===n))) throw Error("数学输出请使用 ld_manage_math")
        if (op==="clear_samples") recording.clearSamples()
        else if (op==="clear" || op==="remove") {
            aiVarNames = op==="clear" ? [] : aiVarNames.filter(n => !ns.includes(n))
            pruneWatches()
            appendLog("[AI] " + (op==="clear" ? "清空观测" : "移除观测 " + ns.join(", ")))
        } else {
            if (!ns.length) throw Error("missing names")
            if (op!=="add" && ns.some(n=>!watches.some(w=>(w.watch_name || w.name)===n))) throw Error("watch not found")
            else if (!["add","set_color","set_visible","set_format","color","visible","format","update"].includes(op)) throw Error("invalid watch action")
            const change={}
            if (a.color!==undefined) change.color=a.color
            if (a.visible!==undefined) change.visible=!!a.visible
            if (a.fmt || a.format) {
                change.fmt=a.fmt || a.format
                if (!formats.includes(change.fmt)) throw Error("invalid format")
                change.editedDisplayFormat=change.fmt
            }
            if (op==="add") {
                const previous = watches, members = aiVarNames
                try {
                    ns.forEach(n=>aiAdd(n,false))
                    const error = watches !== previous && syncLiveWatches()
                    if (error) throw Error(error)
                } catch (e) {
                    watches = previous
                    aiVarNames = members
                    throw e
                }
                appendLog("[AI] 添加观测 " + ns.join(", "))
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
    function markAnalysisDirty() { stage.dirty=true }
    AnalysisTools {
        id: analysisTools
        project: root
        hud: hudCapsule
        defaults: analysisDialog.defaults
    }
    readonly property var labKinds: ({"identify":"系统辨识", "frequency": "频率响应", "delay": "延迟分析", "filter": "滤波器设计", "waterfall": "时频瀑布图"})
    readonly property var labCommands: ({"ld_fit_model":"identify","ld_manage_identification":"identify","ld_frequency_response": "frequency", "ld_identify_system": "frequency", "ld_find_resonance": "frequency", "ld_analyze_delay": "delay", "ld_manage_filter": "filter", "ld_preview_filter": "filter", "ld_compare_filter": "filter", "ld_export_filter": "filter", "ld_analyze_spectrogram": "waterfall"})
    function openNotch(input,hz) {
        const v=stage.addLab("filter")
        v.configure({input,stages:[{type:"notch",fc:hz,q:5,gain:1,n:4}]})
        v.run(false)
    }
    function publishFilter(input,name,expr) {
        return analysisTools.math({action:"create",inputs:[input],name,expr},false)
    }
    function identificationRequest(cfg) {
        const q=Object.assign({},cfg,{kind:"identify"})
        q.inputs=cfg.inputs||[cfg.input]
        q.outputs=cfg.outputs||[cfg.output]
        const keys=q.inputs.concat(q.states||[],q.disturbances||[],q.outputs)
        if(q.weight) keys.push(q.weight)
        if(q.mask) keys.push(q.mask)
        q.indices=keys.map(n=>names.indexOf(n))
        return q
    }
    function showModelShadow(output,name) {
        desk.openShadow(output,name)
    }
    function publishModel(inputs,name,expr) {
        return analysisTools.math({action:"create",inputs,name,expr},false)
    }
    function labCommand(cmd,a) {
        const kind=labCommands[cmd]
        const idx=aiFind(kind,a.win_id)
        const view=idx>=0?panels.itemAt(idx)?.labItem:null
        if (cmd==="ld_manage_filter" || cmd==="ld_manage_identification") {
            const dst=a.action==="create"?stage.addLab(kind):view
            if (!dst) throw Error("请先创建"+labKinds[kind]+"窗口")
            if (["create","configure"].includes(a.action)) dst.configure(a)
            if (a.action==="publish") return dst.publish(a.name)
            if (a.action==="preview") dst.run(false)
            return {ok:true,win_id:dst.windowId,config:dst.config,status:dst.status,ready:!!dst.result,busy:dst.busy}
        }
        if(a.win_id && !view)throw Error("找不到指定窗口")
        if(kind==="identify" && a.datasets && a.display===true)throw Error("内联数据集请直接拟合，窗口只显示当前或黑匣子数据")
        if(a.display===true){
            const dst=view||stage.addLab(kind)
            dst.configure(a)
            dst.run(false)
        }
        const q=Object.assign({},view?.config||{},a,{kind,export:cmd==="ld_export_filter"})
        if(kind==="identify"){
            if(a.input!==undefined)q.inputs=[a.input]
            if(a.output!==undefined)q.outputs=[a.output]
        }
        if (kind==="identify") return identificationRequest(q)
        q.xi=names.indexOf(q.input)
        q.yi=names.indexOf(q.output)
        return q
    }
    function aiContext(cmd,a) {
        if (labCommands[cmd]) return labCommand(cmd,a)
        if (cmd.endsWith("_algorithm") || cmd==="ld_set_algorithm_params" || cmd.startsWith("_algorithm_"))
            return analysisTools.algorithm(cmd,a)
        switch(cmd) {
        case "ld_manage_capsule": return analysisTools.capsule(a)
        case "ld_manage_math": return analysisTools.math(a,false)
        case "ld_preview_math": return analysisTools.math(a,true)
        case "ld_manage_versions":
            if (a.action==="rollback") throw Error("请使用 ld_restore_version")
            return desk.command(a)
        case "ld_restore_version": return desk.command({action:"rollback",group:a.group,id:a.id})
        case "ld_compare_shadow": return desk.shadow(a)
        case "ld_list_operations": return JSON.parse(recording.operations(Math.max(1,Math.min(500,a.limit||100))))
        case "ld_blackbox":
            if (!["get","list"].includes(a.action||"list")) throw Error("仅支持查询黑匣子")
            return JSON.parse(recording.blackboxCommand(JSON.stringify({action:a.action||"list",id:a.id})))
        case "ld_manage_tuning":
        case "ld_apply_tuning":
        case "ld_rollback_tuning": return tuningCommand(cmd,a)
        case "ld_manage_response":
        case "ld_analyze_response":
        case "ld_manage_experiments":
        case "ld_compare_experiments": {
            const i=allWindows.findIndex((w,i)=>w.kind==="response" && !stage.closed.includes(i) && (!a.window || a.window===w.win_id))
            const view=cmd==="ld_manage_response" && a.action==="create" ? stage.addResponse() : panels.itemAt(i)?.responseItem
            if (!view) throw Error("请先创建响应分析窗口")
            return view.command(cmd,a)
        }
        case "ld_manage_trigger": return analysisTools.trigger(a)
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
            return {watch:watches.concat(mathRows),math:mathRows,trigger,trigger_state:triggerState,capsules:analysisTools.list(),algorithms:Object.keys(analysisConfig.algorithms || {}),windows:aiWindows(),device:targetDevice,elf:targetElf,elf_path:targetElf,probe:connected&&!isHardware?"mock":targetProbe,symbol_count:liveSymbols.length}
        case "ld_analyze_wave": {
            const formats = Object.create(null)
            waveOwners.forEach((w,i) => {
                if (w.fmt) formats[waveNames[i]] = {dtype:w.dtype,fmt:w.fmt}
            })
            return {formats}
        }
        case "ld_search_symbols": case "ld_get_code_location":
            return {symbols:liveSymbols,source:projectSource,profile:{target:{elf:targetElf}}}
        case "ld_diagnose_fault": case "ld_read_svd": {
            const i=aiFind("svd",a.win_id)
            const path=i<0 ? "" : panels.itemAt(i).svdViewItem?.svdPath || ""
            return {source:projectSource,profile:{target:{device:targetDevice,elf:targetElf},windows:[{kind:"svd",state:{svd_path:path}}]}}
        }
        case "ld_inject_signal": case "ld_bind_external_policy": case "ld_write_vars": case "ld_read_snapshot": {
            const wanted=a.names || (a.outputs || a.writes || [a]).map(o=>typeof o==="string"?o:o.target || o.name || o.var)
            const mathNames=mathRows.map(m=>m.name)
            if (cmd!=="ld_read_snapshot" && wanted.some(n=>mathNames.includes(n))) throw Error("数学输出只读")
            const targets=watches.filter(w=>!mathNames.includes(watchName(w))).map(w=>w.currentAddress ? Object.assign({},w,{addr:w.currentAddress}) : w)
            for (const n of wanted.concat(a.inputs || [])) {
                if (!n || mathNames.includes(n) || targets.some(w=>(w.watch_name || w.name)===n)) continue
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
            if (!e.connection) checkRelease()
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
            saveDialog.initialDir = ""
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
            if (root.ensureSampledWatch(sPitch,"f32")) return "FAIL:sample_pitch"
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
            const row = logDrawer.listView.itemAtIndex(logDrawer.listView.count - 1)
            if (!row || !row.visible || row.height <= 0 || logDrawer.listView.height <= 0 ||
                    logEntries.filter(e => e.msg === "重复日志测试").length !== 2) return "FAIL:log_rows"
            if (!aiBridgeDialog.promptReady() || !aiBridgeDialog.prompt.includes(targetElf)) return "FAIL:prompt_card"
            aiBridgeDialog.close()
            return "OK:log_rows=" + logDrawer.listView.count + ",prompt_tools=30,dirs=persisted"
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
            if (!root.isHardware || !root.writeUnlocked || !hudCapsule.writableScalar(w)) return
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
        const math=root.mathRows.find(m=>m.name===name)
        if (math) return math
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
    PoseDialog {
        id: poseDialog
        projectWindow: root
        workspaceStage: stage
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
        return poseDialog.exerciseAppearance(panels.itemAt(panels.count-1), path)
    }
    function exercisePose() {
        tabs.currentIndex=2
        return poseDialog.exercisePose(panels)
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
        onReportChanged: if (report && root.connected && root.isHardware) {
            const out=JSON.parse(root.recording.blackboxCommand(JSON.stringify({action:"fault",fault:{time:Date.now(),report}})))
            if (!out.ok) root.notify(out.error,"warn")
        }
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
        return JSON.stringify({analysis:analysisConfig,versions:desk.versions,math_hud:mathHud.snapshot(),tuning:tuningGroups.map(g=>g.snapshot()),capsules:capsuleSnapshot(),hud_vars:hudVarNames,ai_vars:aiVarNames,watch:watches.map(w => w.ref), formats:watches.map(w => w.editedDisplayFormat || null), layout:stage.snapshot()})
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
    function exerciseEditor(lang) {
        if (!smokeMode || !analysisSources.length || isHardware) return false
        const dlg=analysisDialog
        if (lang==="check") {
            const row=mathRows.find(m=>m.name==="editorTest")
            const i=names.indexOf("editorTest")
            const src=names.indexOf(analysisSources[0])
            if (!row || i<0 || src<0 || recording.at(i,1)!==recording.at(src,1)*2) {
                console.warn("编辑器校验失败",dlg.error,dlg.preview,i,src,JSON.stringify(triggerState.algorithm_errors))
                return false
            }
            showMath(row.name,row.inputs)
            return dlg.source===analysisConfig.algorithms[row.algorithm].code && dlg.source.includes("gain")
        }
        const k=dlg.languages.indexOf(lang)
        if (k<0) return false
        showMath("",[analysisSources[0]],mathHud,"editorTest")
        dlg.choose(dlg.templates.length+1+k)
        dlg.params='{"gain":2}'
        dlg.source=lang==="python" ? "def step(x, t, dt):\n    return x.A * param.gain" :
            dlg.source.replace(" = in"," = param.gain * in")
        dlg.sample="3"
        dlg.submit(false)
        return true
    }
    function exerciseScope() {
        if (!smokeMode || failure || !live || (!replay && !collecting)) return false
        if (!mathRows.length) return recording.rate()>0
        const i=names.indexOf(mathRows[0].name)
        const panel=panels.itemAt(0)
        if (i<0 || !isFinite(recording.at(i,1))) return false
        for (const row of mathRows) {
            const owners = mathCapsules.filter(c => c.hasVisibleKey(row.name))
            if (owners.length !== 1 || owners[0].groupNumber !== (row.capsule || 1)) return false
        }
        if (!panel) return mathCapsules.some(c => c.visible)
        if (!panel.dropCanvas.bound.includes(i)) return false
        if (triggering) {
            if (triggerZero===null || !triggerState.hits?.length) return false
            const tm=panel.timeline
            console.info("Trigger",triggerZero,"window",tm.viewStart,tm.span,"status",triggerState.status)
            if (Math.abs(tm.viewStart-Math.max(tm.start,triggerZero-trigger.pre))>0.002) return false
        }
        return true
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
                        ThemedMenuItem { text: "＋ 变量胶囊"; onTriggered: { tabs.currentIndex = 2; root.addCapsule(false) } }
                        ThemedMenuItem { text: "系统辨识"; onTriggered: { tabs.currentIndex = 2; stage.addLab("identify") } }
                        ThemedMenuItem { text: "频率响应"; onTriggered: { tabs.currentIndex = 2; stage.addLab("frequency") } }
                        ThemedMenuItem { text: "延迟分析"; onTriggered: { tabs.currentIndex = 2; stage.addLab("delay") } }
                        ThemedMenuItem { text: "滤波器设计"; onTriggered: { tabs.currentIndex = 2; stage.addLab("filter") } }
                        ThemedMenuItem { text: "时频瀑布图"; onTriggered: { tabs.currentIndex = 2; stage.addLab("waterfall") } }
                        ThemedMenuItem { text: "响应分析"; onTriggered: { tabs.currentIndex = 2; stage.addResponse() } }
                        ThemedMenuItem { text: "参数版本…"; onTriggered: desk.show(0) }
                        ThemedMenuItem { text: "影子验证…"; onTriggered: desk.show(1) }
                        ThemedMenuItem { text: "操作记录…"; onTriggered: desk.show(2) }
                        ThemedMenuItem { text: "触发黑匣子…"; onTriggered: boxPanel.open() }
                        ThemedMenuItem { text: "＋ 调参胶囊"; onTriggered: { tabs.currentIndex = 2; root.addTuning(); root.markAnalysisDirty() } }
                        ThemedMenuItem { text: "＋ F(x) 胶囊"; onTriggered: { tabs.currentIndex = 2; root.addCapsule(true) } }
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
                    enabled: !releaseCheck.running
                    text: releaseCheck.running ? "释放中…" : root.connected ? "断开" : "连接 ▾"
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
                        root.clearTrigger()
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
                function addLab(kind) {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some((w,j)=>!closed.includes(j) && w.win_id===kind+"-"+n)) ++n
                    const reuse=closed.find(j=>root.allWindows[j]?.win_id===kind+"-"+n)
                    if (reuse!==undefined) {
                        closed=closed.filter(j=>j!==reuse)
                        activate(reuse)
                        const item=panels.itemAt(reuse).labItem
                        item.blank()
                        return item
                    }
                    const title=root.labKinds[kind]
                    root.extraWindows=root.extraWindows.concat([{kind,win_id:kind+"-"+n,short_tag:(kind==="identify"?"辨":title[0])+n,
                        title:title+" "+n,state:{},float_rect:[45,35,1040,650]}])
                    panelRows.append({slot:i})
                    activate(i)
                    return panels.itemAt(i).labItem
                }
                function addResponse() {
                    const i=root.allWindows.length
                    let n=1
                    while (root.allWindows.some(w=>w.win_id==="response-"+n)) ++n
                    root.extraWindows=root.extraWindows.concat([{kind:"response",win_id:"response-"+n,short_tag:"阶"+n,
                        title:"响应分析 "+n,state:{},float_rect:[42,30,980,620]}])
                    panelRows.append({slot:i})
                    activate(i)
                    return panels.itemAt(i).responseItem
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
                                newLab:i>=root.profile.windows.length && root.labKinds[w.kind] ? w.win_id : null,
                                lab:p.labItem?.snapshot(),
                                newResponse:i>=root.profile.windows.length && w.kind==="response" ? w.win_id : null,
                                response:p.responseItem?.snapshot(),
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
                    WorkspacePanel {
                        id: panel
                        projectWindow: root
                        workspaceStage: stage
                        snapBar: topSnapBar
                        paletteDialog: symbolPalette
                        poseEditor: poseDialog
                        onOpenWaveMenu: (source,x,y) => { menuHost.target = panel; waveMenu.popup(source,x,y) }
                        onOpenFitMenu: (source,x,y) => { menuHost.target = panel; abFitMenu.popup(source,x,y) }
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
                    readonly property var waveView: target?.waveViewItem ?? ({normalizeAll:false,yMode:""})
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
                        ThemedMenuSeparator { visible: !!menuHost.waveView.fitOverlayData }
                        ThemedMenuItem {
                            visible: !!menuHost.waveView.fitOverlayData
                            text: "清除画布拟合曲线"
                            onTriggered: { menuHost.waveView.fitOverlayChannel = -1; menuHost.waveView.fitOverlayData = null; menuHost.fitOverlay.requestPaint() }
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
                        ThemedMenu {
                            title: "分析 A/B 区间"
                            enabled: menuHost.timeline.marks.length>=2
                            Instantiator {
                                model: Object.keys(root.labKinds)
                                delegate: ThemedMenuItem {
                                    required property string modelData
                                    text: root.labKinds[modelData]
                                    onTriggered: {
                                        const marks=menuHost.timeline.marks
                                        const vars=menuHost.body.groups.filter(n=>root.names.includes(n))
                                        if (marks[0]===marks[1]) { root.notify("请选择不同的起止点","warn"); return }
                                        const dst=stage.addLab(modelData)
                                        dst.configure({start:Math.min(marks[0],marks[1]),end:Math.max(marks[0],marks[1]),
                                            input:vars[0]||"",output:dst.pair?(vars[1]||""):""})
                                        if (!dst.filterMode) dst.run(false)
                                    }
                                }
                                onObjectAdded: (i,item)=>rangeLabMenu.insertItem(i,item)
                                onObjectRemoved: (i,item)=>rangeLabMenu.removeItem(item)
                            }
                            id: rangeLabMenu
                        }
                        ThemedMenuItem { text: "交换标尺 A / B"; enabled: menuHost.timeline.marks.length>=2; onTriggered: menuHost.timeline.swap(0,1) }
                        ThemedMenuItem { text: "清除全部标记"; enabled: menuHost.timeline.marks.length>0; onTriggered: menuHost.timeline.marks=[] }
                        ThemedMenuItem {
                            text: menuHost.waveMouse.marker>=0 ? "⏱ 从此标记开始回放" : "⏱ 从此时刻打开回放"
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
                            title: "纵轴 · "+menuHost.waveView.yMode
                            ThemedMenuItem { text: "当前Y"; onTriggered: menuHost.waveView.editAxis({yscale_mode:text}) }
                            ThemedMenuItem { text: "全局Y"; onTriggered: menuHost.waveView.editAxis({yscale_mode:text}) }
                            ThemedMenuItem { text: "锁定Y…"; onTriggered: menuHost.limitsDialog.open() }
                            ThemedMenuItem {
                                text: "全通道归一化 (0–1)"
                                checkable: true
                                checked: menuHost.waveView.normalizeAll
                                onTriggered: menuHost.waveView.editAxis({force_normalize:!menuHost.waveView.normalizeAll})
                            }
                            ThemedMenu {
                                id: individualNorms
                                title: "按变量归一化"
                                enabled: !menuHost.waveView.normalizeAll
                                Instantiator {
                                    model: menuHost.body.wave ? menuHost.body.groups : []
                                    delegate: ThemedMenuItem {
                                        required property string modelData
                                        text: modelData
                                        checkable: true
                                        checked: menuHost.waveView.normalized(menuHost.body.owners.find(w=>(w.watch_name || w.name)===modelData))
                                        onTriggered: menuHost.waveView.toggleNorm(modelData)
                                    }
                                    onObjectAdded: (index,object)=>individualNorms.insertItem(index,object)
                                    onObjectRemoved: (index,object)=>individualNorms.removeItem(object)
                                }
                            }
                        }
                        ThemedMenuItem { text: "添加子图 ("+menuHost.body.panes+"/4)"; enabled: menuHost.body.panes<4; onTriggered: menuHost.waveView.changeCount(1,0) }
                        ThemedMenuItem { text: "移除图 "+(menuHost.waveMouse.pane+1); enabled: menuHost.body.panes>1; onTriggered: menuHost.waveView.changeCount(-1,menuHost.waveMouse.pane) }
                        ThemedMenu {
                            id: assignments
                            title: "分配变量到图 "+(menuHost.waveMouse.pane+1)
                            Instantiator {
                                model: menuHost.body.wave ? menuHost.body.available : []
                                delegate: ThemedMenuItem {
                                    required property string modelData
                                    text: modelData
                                    checkable: true
                                    checked: menuHost.body.groups.includes(modelData) && menuHost.waveView.paneFor(modelData)===menuHost.waveMouse.pane
                                    onTriggered: menuHost.waveView.assignTo(modelData,menuHost.waveMouse.pane)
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
                                    onTriggered: menuHost.waveView.configure(menuHost.body.panes,menuHost.body.selected.filter(n=>n!==modelData),(n,i,p)=>p)
                                }
                                onObjectAdded: (index,object)=>exclusions.insertItem(index,object)
                                onObjectRemoved: (index,object)=>exclusions.removeItem(object)
                            }
                        }
                        ThemedMenuItem { text: "均分到 "+menuHost.body.panes+" 个子图"; enabled: menuHost.body.panes>1; onTriggered: menuHost.waveView.distribute(true) }
                        ThemedMenuItem { text: "全部归并到图 1"; enabled: menuHost.body.panes>1; onTriggered: menuHost.waveView.distribute(false) }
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
                    for (const hud of [hudCapsule,aiHudCapsule].concat(root.extraCapsules))
                        if (hud.visible && hud.contains(hud.mapFromItem(stage,pos.x,pos.y))) return null
                    let hit = null
                    for (let i=0; i<panels.count; ++i) {
                        const p = panels.itemAt(i)
                        if (p?.visible && (!hit || p.z >= hit.z) && p.contains(p.mapFromItem(stage,pos.x,pos.y))) hit=p
                    }
                    if (!hit) return null
                    const kind = hit.modelData.kind
                    if (hit.labItem) {
                        const item=hit.labItem, origin=item.mapToItem(stage,0,0)
                        const slot=item.pair && pos.x-origin.x>item.width/2 ? "output" : "input"
                        return {panel:hit,kind,row:w,slot,hint:slot==="input"?"绑定输入":"绑定反馈",
                            x:origin.x,y:origin.y,width:item.width,height:item.height}
                    }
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
                    if (root.ensureSampledWatch(t.row,t.row.dtype || "f32")) return
                    if (t.panel.labItem) t.panel.labItem.change(slot,n)
                    else if (t.kind==="wave") t.panel.assignVarToPane(n,t.pane)
                    else if (t.kind==="fft") t.panel.autoIncludeVar(n)
                    else if (t.kind==="xy") {
                        const change = {}
                        change[slot] = n
                        t.panel.dropCanvas.updateXy(change)
                    } else t.panel.bindPoseSlot(slot,n)
                    activate(t.panel.index)
                    root.notify("拖放 "+n+" → "+t.panel.modelData.title+" · "+
                        (t.panel.labItem ? t.hint : t.kind==="wave" ? "图"+(t.pane+1) : poseLabels[slot] || xyLabels[slot] || "FFT"))
                }
                function cancelDrop() {
                    dragRow = null
                    dropTarget = null
                }
                function variableDrag(w,pos,release) {
                    const name = root.watchName(w)
                    if (analysisDialog.handleDrag(stage,pos,name,release) || triggerDialog.handleDrag(stage,pos,name,release)) {
                        cancelDrop()
                        return
                    }
                    const tuning=root.tuningGroups.slice().reverse().find(g=>g.contains(g.mapFromItem(stage,pos.x,pos.y)))
                    if (tuning) {
                        if (release) tuning.editRow(w,w.dtype)
                        cancelDrop()
                        return
                    }
                    const targetHud = root.mathCapsules.slice().reverse().find(h => h.visible && h.contains(h.mapFromItem(stage,pos.x,pos.y)))
                    if (targetHud) {
                        if (release && !w.math) {
                            if (root.analysisSources.includes(name)) root.showMath("",[name],targetHud)
                            else root.notify("请选择同步采样的标量","warn")
                        }
                        cancelDrop()
                        return
                    }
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
                Component {
                    id: extraWatch
                    HudCapsule {
                        id: group
                        required property int groupNumber
                        property var members: []
                        titleText: "变量 " + groupNumber
                        z: 51
                        closable: true
                        backend: root.recording
                        watches: root.rowsFor(members)
                        symbols: root.liveSymbols
                        live: root.live
                        hardwareConnected: hudCapsule.hardwareConnected
                        writeUnlocked: root.writeUnlocked
                        onToggleWriteLock: root.writeUnlocked = !root.writeUnlocked
                        tick: root.slowTick
                        formats: root.formats
                        typeFormatter: hudCapsule.typeFormatter
                        valueFormatter: hudCapsule.valueFormatter
                        windowBadgesFor: hudCapsule.windowBadgesFor
                        function add(row, dtype) {
                            const name = root.watchName(row)
                            if (root.ensureSampledWatch(row,dtype)) return
                            if (!members.includes(name)) members = members.concat([name])
                            collapsed = false
                        }
                        function remove(name) {
                            members = members.filter(n => n !== name)
                            root.pruneWatches()
                        }
                        onHideRequested: visible = false
                        onOpenSymbolPalette: symbolPalette.openForPick(titleText,(row,dt) => group.add(row,dt))
                        onChildWatchAdded: row => add(row,row.dtype || "u32")
                        onChildWatchRemoved: name => remove(name)
                        onRemoveRequested: row => remove(root.watchName(row))
                        onWatchReordered: (from,to) => {
                            const copy = members.slice()
                            copy.splice(to,0,copy.splice(from,1)[0])
                            members = copy
                        }
                        onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                        onCancelVariable: stage.cancelDrop()
                        onSetTrigger: w => hudCapsule.setTrigger(w)
                        onMathRequested: w => hudCapsule.mathRequested(w)
                        onWriteRequested: (w,v) => hudCapsule.writeRequested(w,v)
                        onWatchColorPicked: (w,v) => hudCapsule.watchColorPicked(w,v)
                        onVisibilityToggled: w => hudCapsule.visibilityToggled(w)
                        onFormatChanged: (w,v) => hudCapsule.formatChanged(w,v)
                        onSubplotAssigned: (w,v) => hudCapsule.subplotAssigned(w,v)
                        onNormalizeToggled: w => hudCapsule.normalizeToggled(w)
                        onBindPoseRequested: (slot,w) => hudCapsule.bindPoseRequested(slot,w)
                        onJumpMemoryRequested: w => hudCapsule.jumpMemoryRequested(w)
                        onSourceRequested: w => hudCapsule.sourceRequested(w)
                        onOpenHistoryRequested: hudCapsule.openHistoryRequested()
                        onClearPlotsRequested: hudCapsule.clearPlotsRequested()
                        onImportCsvRequested: hudCapsule.importCsvRequested()
                        onExportCsvRequested: hudCapsule.exportCsvRequested()
                    }
                }
                Component {
                    id: extraMath
                    MathView {
                        project: root
                        windowBadgesFor: hudCapsule.windowBadgesFor
                        onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                        onCancelVariable: stage.cancelDrop()
                        onSubplotAssigned: (w,pane) => hudCapsule.subplotAssigned(w,pane)
                    }
                }
                MathView {
                    id: mathHud
                    project: root
                    windowBadgesFor: hudCapsule.windowBadgesFor
                    onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                    onCancelVariable: stage.cancelDrop()
                    onSubplotAssigned: (w,pane) => hudCapsule.subplotAssigned(w,pane)
                }
                HudCapsule {
                    id: hudCapsule
                    onDragVariable: (w,pos,release) => stage.variableDrag(w,pos,release)
                    onCancelVariable: stage.cancelDrop()
                    visible: root.showHudCapsule && stage.width > 340
                    z: 50
                    backend: root.recording
                    watches: root.hudRows
                    onSetTrigger: w => root.showTrigger(root.watchName(w))
                    onMathRequested: w => root.showMath("",[root.watchName(w)])
                    symbols: root.liveSymbols
                    live: root.live
                    hardwareConnected: (root.inPlaceConnected && root.targetProbe !== "mock") || (!root.inPlaceConnected && root.recording.isHardware())
                    writeUnlocked: root.writeUnlocked
                    onToggleWriteLock: root.writeUnlocked = !root.writeUnlocked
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
                        if (fromIdx>=root.hudVarNames.length || toIdx>=root.hudVarNames.length) return
                        const copy = root.hudVarNames.slice()
                        copy.splice(toIdx,0,copy.splice(fromIdx,1)[0])
                        root.hudVarNames = copy
                    }
                    onOpenSymbolPalette: symbolPalette.open()
                    onOpenManualWatch: manualWatchDialog.open()
                    onOpenHistoryRequested: historyDialog.open()
                    onWriteRequested: (w, newText) => {
                        if (!root.isHardware || !hudCapsule.writableScalar(w)) return
                        if (!root.writeUnlocked) {
                            root.notify("请右键变量，选择「允许变量写入」", "warn")
                            return
                        }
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
                            if (root.ensureSampledWatch(w, dt)) return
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
                            if (root.ensureSampledWatch(w, dt)) return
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
                        root.clearTrigger()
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
                    const frame = root.slowTick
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
                                 hudCapsule.writableScalar(modelData)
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

        ReplayBar { id: tmBar; projectWindow: root }
        LogDrawer { id: logDrawer; projectWindow: root }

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
                    objectName: "samplingQualityButton"
                    compact: true
                    implicitHeight: 22
                    visible: !!root.samplingQuality.source
                    readonly property int losses: root.samplingQuality.queue_drops || 0
                    readonly property int gaps: root.samplingQuality.csv_index_gaps || 0
                    readonly property int late: root.samplingQuality.late_intervals || 0
                    variant: losses > 0 ? "danger" : "ghost"
                    text: losses > 0 ? "丢帧 " + losses : gaps > 0 ? "索引缺口 " + gaps :
                          late > 0 ? "超期 " + late : "采样质量"
                    onClicked: historyDialog.open()
                }
                PillButton {
                    compact: true
                    implicitHeight: 22
                    id: tmToggle
                    text: "⏱ 回放"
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
