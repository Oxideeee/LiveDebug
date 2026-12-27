import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

Rectangle {
    id: panel
    required property var projectWindow
    required property Item workspaceStage
    required property Item snapBar
    required property var paletteDialog
    required property var poseEditor
    signal openWaveMenu(Item source, real x, real y)
    signal openFitMenu(Item source, real x, real y)

    readonly property alias waveViewItem: waveView
    readonly property alias scene: poseView.viewport
    readonly property alias timeline: waveView.menuTimeline
    readonly property alias fitDialog: waveView.menuFit
    readonly property alias fitOverlay: waveView.menuOverlay

    readonly property var modelData: projectWindow.allWindows[index] || ({})
    required property int index
    property var xyEdits: null
    property var svdEdits: null
    readonly property var svdViewItem: svdLoader.item
    property var memEdits: null
    readonly property var memViewItem: memLoader.item
    property var rttEdits: null
    readonly property var rttViewItem: rttLoader.item
    function setDrawerOpen(open) {
        waveView.waveDrawerOpen = open && body.wave
        poseView.poseDrawerOpen = open && body.pose
        xyView.xyDrawerOpen = open && body.xy
        fftView.fftDrawerOpen = open && body.spectrum
    }
    function drawerReady() {
        const drawer = body.wave ? waveView.drawer : body.pose ? poseView.drawer : body.xy ? xyView.drawer : fftView.drawer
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
    readonly property alias menuTimeline: waveView.menuTimeline
    readonly property alias menuStats: waveView.menuStats
    readonly property alias menuMouse: waveView.menuMouse
    readonly property alias menuLimits: waveView.menuLimits
    readonly property alias menuFit: waveView.menuFit
    readonly property alias menuOverlay: waveView.menuOverlay
    readonly property alias labItem: labLoader.item
    readonly property alias responseItem: responseLoader.item
    function bindingsList() {
        if (labItem) return labItem.channels()
        if (responseItem) return responseItem.channels()
        if (body.wave || body.spectrum) return body.selected
        if (body.xy) return [xyView.xyConfig.x_var,xyView.xyConfig.y_var].filter(Boolean)
        if (body.pose) return poseView.poseObjectsList.reduce((list,o) =>
            list.concat(projectWindow.poseKeys.map(k => o[k]).filter(Boolean)), [])
        return []
    }
    function hasAiCurve(n) { return body.bound.includes(projectWindow.names.indexOf(n)) }
    function aiConfigure(kind,a,vars) {
        if (kind==="xy") {
            const xy={}
            if (a.x_var) xy.x_var=a.x_var
            if (a.y_var) xy.y_var=a.y_var
            if (a.win_secs>0) xy.win_secs=a.win_secs
            xyView.updateXy(xy)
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
            if (a.win_secs>0) fftView.updateFft({win_secs:a.win_secs})
        } else {
            if (a.subplot_count!==undefined) waveView.configure(Math.max(1,Math.min(4,Math.trunc(a.subplot_count))),body.selected,(n,i,p)=>p)
            for (const n of vars) {
                const pane=a.subplots?.[n] ?? a.subplot
                if (pane!==undefined) assignVarToPane(n,pane)
                else autoIncludeVar(n)
                if (a.normalize!==undefined) {
                    const next=Object.assign(Object.create(null),waveView.norms)
                    next[n]=!!a.normalize
                    waveView.editAxis({channel_norm:next})
                }
            }
            if (a.win_secs>0) { timeline.seconds=Math.max(0.1,a.win_secs); storeWave() }
        }
    }
    function autoIncludeVar(varName) {
        if (!varName) return
        if (body.wave) {
            if (!body.selected.includes(varName))
                waveView.configure(body.panes, body.selected.concat([varName]), (n, i, p) => n === varName ? 0 : p)
        } else if (body.spectrum) {
            if (!body.selected.includes(varName))
                fftView.updateFft({vars: body.selected.concat([varName])})
        }
    }
    function assignVarToPane(varName, paneIdx) {
        if (!body.wave || !varName) return
        const tp = Math.max(0, Math.min(3, Math.trunc(Number(paneIdx) || 0)))
        const nextPanes = Math.max(body.panes, tp + 1)
        const nextVars = body.selected.includes(varName) ? body.selected : body.selected.concat([varName])
        waveView.configure(nextPanes, nextVars, (n, i, p) => n === varName ? tp : p)
    }
    function toggleVarNorm(varName) {
        if (!body.wave || !varName) return
        waveView.toggleNorm(varName)
    }
    function bindPoseSlot(slot, varName) {
        if (!body.pose || !varName) return
        const objs = (panel.poseEdits ?? body.stateData.pose_objects ?? []).slice()
        if (!objs.length)
            objs.push({mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"})
        const idx = Math.min(poseView.poseSlot, objs.length - 1)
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
        workspaceStage.activate(index)
        xyView.xyDrawerOpen = true
        xyView.xyDrawerOpen = false
        xyView.repaint()
        return true
    }
    property var fftEdits: null
    property var axis: null
    property var renderStyle: null
    property var plots: null
    property var waveSeconds: null
    function storeWave() {
        waveSeconds = timeline.seconds===0 ? 0 : Math.max(0.2,Math.min(600,timeline.seconds))
        workspaceStage.dirty = true
    }
    function showSpectrum() {
        if (body.spectrum) {
            workspaceStage.activate(index)
            projectWindow.fraction=1
            fftView.refresh()
            return true
        }
        if (!body.wave || !body.bound.length) return false
        workspaceStage.activate(index)
        timeline.marks=[timeline.timeAt(0.05),timeline.timeAt(0.95)]
        fftView.intervalDialog.open()
        return true
    }
    function showFit() {
        if (!body.wave || !body.bound.length) return false
        workspaceStage.activate(index)
        timeline.marks=[timeline.timeAt(0.05),timeline.timeAt(0.95)]
        const r=fitDialog.runFit()
        if (!r || !r.ok || !isFinite(r.r2)) return false
        waveView.fitOverlayChannel=body.bound[0]
        waveView.fitOverlayData=r
        fitOverlay.requestPaint()
        return true
    }
    readonly property int waveCurveCount: waveView.curveCount
    function checkWave() { return !body.wave || ((!projectWindow.live || timeline.testView()) && waveView.checkPanes()) }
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
            timeline.pan=timeline.clamp((projectWindow.fraction*timeline.duration-timeline.span/2)/(timeline.duration-timeline.span))
    }
    readonly property int renderedObjects: scene.drawn
    function updatePose(objects, forceReload) {
        const old=poseEdits ?? body.stateData.pose_objects ?? []
        poseEdits=objects
        projectWindow.pruneWatches()
        // Removing an earlier object also changes file mesh slot indices.
        if (forceReload || (old.concat(objects).some(o=>o.model==="文件") &&
                poseEditor.meshKeys(old)!==poseEditor.meshKeys(objects)))
            workspaceStage.reloadMeshes()
        if (scene.follow>=objects.length) {
            scene.follow=-1
            scene.rotateWith=false
            storeCamera()
        }
        workspaceStage.activate(index)
    }
    property var camera: null
    function storeCamera() {
        camera = {az:scene.az, el:scene.el, follow_idx:scene.follow, follow_rot:scene.rotateWith}
        workspaceStage.dirty = true
    }
    property bool hidden: !!modelData.minimized
    property string zone: modelData.snap_zone || ""
    property var saved: modelData.float_rect || [40,30,760,500]
    readonly property rect box: workspaceStage.rect(zone,saved)
    function restore() {
        if (labItem) labItem.restore()
        if (responseItem) responseItem.restore()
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
        poseView.poseBounds = ({})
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
    visible: !hidden && !workspaceStage.closed.includes(index)
    x: box.x; y: box.y; width: box.width; height: box.height
    property bool dragging: false
    readonly property bool animateBounds: !dragging && Theme.animMs > 0
    Behavior on x { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on y { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on width { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on height { enabled: panel.animateBounds; NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    z: workspaceStage.focused === index ? 2 : 1
    radius: zone === "full" ? 0 : Theme.radiusMd
    color: Theme.glassSurface
    border.width: zone === "full" ? 0 : (z === 2 ? 1.5 : 1)
    border.color: z === 2 ? Theme.primary : Theme.glassBorder
    Behavior on border.color { ColorAnimation { duration: Theme.animMs } }
    Behavior on color { ColorAnimation { duration: Theme.animMs } }
    clip: true
    TapHandler { onPressedChanged: if (pressed) workspaceStage.activate(panel.index) }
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
                    workspaceStage.activate(panel.index)
                    origin = Qt.point(event.x,event.y)
                }
                onPositionChanged: event => {
                    if (!pressed) return
                    const p = mapToItem(workspaceStage,event.x,event.y)
                    panel.zone = ""
                    panel.saved = [p.x-Math.min(origin.x+10,panel.saved[2]-80),p.y-origin.y,panel.saved[2],panel.saved[3]]
                    snapBar.shown = p.y < 86
                    const barZone = snapBar.zoneAt(p)
                    snapBar.hoverZone = barZone
                    workspaceStage.preview = barZone || workspaceStage.edge(p)
                }
                onReleased: {
                    panel.dragging = false
                    cursorShape = Qt.OpenHandCursor
                    if (workspaceStage.preview) panel.zone = workspaceStage.preview
                    workspaceStage.preview = ""
                    snapBar.shown = false
                    snapBar.hoverZone = ""
                }
                onCanceled: {
                    panel.dragging = false
                    cursorShape = Qt.OpenHandCursor
                    workspaceStage.preview = ""
                    snapBar.shown = false
                    snapBar.hoverZone = ""
                }
                onDoubleClicked: { panel.dragging = false; workspaceStage.snap(panel.index, panel.zone === "full" ? "" : "full") }
            }
        }
        PillButton {
            visible: body.wave
            text: projectWindow.triggerLabel
            compact: true; implicitHeight: 23
            variant: projectWindow.triggering ? "tonal" : "ghost"
            onClicked: {
                workspaceStage.activate(panel.index)
                if (projectWindow.triggering) projectWindow.triggerActions(this)
                else projectWindow.showTrigger("")
            }
        }
        PillButton {
            text: "—"
            compact: true; implicitHeight: 22
            Layout.preferredWidth: 24
            leftPadding: 0; rightPadding: 0
            variant: "ghost"
            onClicked: workspaceStage.minimize(panel.index)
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
            onClicked: workspaceStage.closeWindow(panel.index)
        }
    }
    Item {
        id: body
        anchors { left: parent.left; right: parent.right; top: bar.bottom; bottom: panel.menuStats.visible ? panel.menuStats.top : parent.bottom; margins: body.wave ? 0 : 12 }
        clip: true
        readonly property var stateData: panel.modelData.state || {}
        readonly property string style: panel.renderStyle ?? stateData.render_style ?? Theme.defaultWaveStyle
        readonly property bool wave: panel.modelData.kind === "wave"
        readonly property bool xy: panel.modelData.kind === "xy"
        readonly property bool svd: panel.modelData.kind === "svd"
        readonly property bool mem: panel.modelData.kind === "mem"
        readonly property bool rtt: panel.modelData.kind === "rtt"
        readonly property bool isDemoMode: projectWindow.inPlaceConnected
            ? (projectWindow.targetProbe === "mock")
            : (projectWindow.cliLiveSession && projectWindow.activeChannels.length > 0 && projectWindow.activeChannels[0].startsWith("[模拟]"))
        readonly property bool isHardwareLive: projectWindow.isHardware
        Rectangle {
            anchors.fill: parent
            z: -3
            color: Theme.plotBg
            visible: body.wave || body.pose || body.xy || body.spectrum
        }
        Loader {
            id: labLoader
            anchors.fill: parent
            active: !!projectWindow.labKinds?.[panel.modelData.kind] && !workspaceStage.closed.includes(panel.index)
            sourceComponent: panel.modelData.kind === "identify" ? identification : standardLab
            Component {
                id: identification
                IdentifyView {
                    project: panel.projectWindow
                    initial: body.stateData
                    windowId: panel.modelData.win_id
                }
            }
            Component {
                id: standardLab
                LabView {
                    project: panel.projectWindow
                    kind: panel.modelData.kind
                    initial: body.stateData
                    windowId: panel.modelData.win_id
                }
            }
        }
        Loader {
            id: responseLoader
            anchors.fill: parent
            active: panel.modelData.kind === "response" && !workspaceStage.closed.includes(panel.index)
            sourceComponent: ResponseView {
                windowId: panel.modelData.win_id
                project: panel.projectWindow
                initial: body.stateData
            }
        }
        Loader {
            id: rttLoader
            anchors.fill: parent
            active: body.rtt
            visible: body.rtt
            sourceComponent: RttView {
                onActivity: (message, level) => projectWindow.appendLog(message, level)
                backend: projectWindow.recording
                initialState: body.stateData
                symbols: projectWindow.liveSymbols
                demoMode: body.isDemoMode
                hardwareConnected: body.isHardwareLive
                collecting: projectWindow.collecting
                client: String(panel.modelData.win_id || ("rtt-"+panel.index))
                onReceivedFrames: names => {
                    if (names) {
                        projectWindow.dynamicChannels = names
                        ++projectWindow.channelEpoch
                    }
                    ++projectWindow.tick
                }
                onEdited: patch => { panel.rttEdits = patch; workspaceStage.dirty = true }
            }
        }
        Loader {
            id: memLoader
            anchors.fill: parent
            active: body.mem
            visible: body.mem
            sourceComponent: MemView {
                onActivity: (message, level) => projectWindow.appendLog(message, level)
                backend: projectWindow.recording
                initialState: body.stateData
                symbols: projectWindow.liveSymbols
                demoMode: body.isDemoMode
                hardwareConnected: body.isHardwareLive
                collecting: projectWindow.collecting
                onEdited: patch => { panel.memEdits = patch; workspaceStage.dirty = true }
            }
        }
        Loader {
            id: svdLoader
            anchors.fill: parent
            active: body.svd
            visible: body.svd
            sourceComponent: SvdView {
                onActivity: (message, level) => projectWindow.appendLog(message, level)
                backend: projectWindow.recording
                projectSource: projectWindow.projectSource
                initialState: body.stateData
                panelIndex: panel.index
                deviceHint: projectWindow.targetDevice
                demoMode: body.isDemoMode
                hardwareConnected: body.isHardwareLive
                collecting: projectWindow.collecting
                onEdited: patch => { panel.svdEdits = patch; workspaceStage.dirty = true }
            }
        }
        readonly property bool spectrum: panel.modelData.kind === "fft"
        readonly property bool pose: panel.modelData.kind === "pose"
        // Keep array components together, but preserve scalar names such as a[0].
        readonly property var owners: projectWindow.waveOwners.map((w,i) =>
            projectWindow.names[i] && selected.includes(projectWindow.names[i]) && projectWindow.arrayOwner(projectWindow.names[i])
            ? Object.assign({},w,{name:projectWindow.names[i],watch_name:projectWindow.names[i],count:1}) : w)
        readonly property var available: projectWindow.availableWaves.concat(selected.filter(n => projectWindow.arrayOwner(n)))
        readonly property var selected: spectrum ? fftView.fftConfig.vars : (panel.plots?.vars ?? stateData.vars ?? projectWindow.profile.watch.filter(w => !w.is_struct).map(w => projectWindow.watchName(w)))
        readonly property var groups: [...new Set(selected.filter(n=>available.includes(n)))]
        readonly property int panes: panel.plots?.subplot_count ?? Math.max(1,Math.min(4,Number(stateData.subplot_count)||1))
        readonly property real paneHeight: Math.max(1,(height-22)/panes)
        property bool components: false
        readonly property var bound: groups.reduce((ids,n) => {
            const mag=projectWindow.magnitudes.indexOf(n)
            if (!components && mag>=0) {
                const i=projectWindow.names.length+mag
                return owners[i]?.visible===false ? ids : ids.concat([i])
            }
            return ids.concat(projectWindow.names.map((_,i)=>(owners[i]?.watch_name || owners[i]?.name)===n && owners[i]?.visible!==false ? i : -1).filter(i=>i>=0))
        }, [])
        function multiplier(i) {
            const owner = owners[i]
            if (!owner) return 1
            const oname = owner.watch_name || owner.name
            const w=projectWindow.watches.find(w=>(w.watch_name || w.name)===oname) || owner
            const q=/^q([1-9]|[1-5][0-9]|6[0-2])$/i.exec(w.fmt || "")
            return q && /^[iu]/.test(w.dtype) ? Math.pow(2,-Number(q[1])) : 1
        }
        Label {
            visible: !labLoader.active && !responseLoader.active && !body.wave && !body.pose && !body.spectrum && !body.xy && !body.svd && !body.mem && !body.rtt
            width: parent.width
            textFormat: Text.PlainText
            text: "布局预览  ·  " + panel.modelData.kind + "\n" + (body.stateData.vars || []).join("\n")
            color: Theme.muted
            wrapMode: Text.WrapAnywhere
        }

        // Keep the drop surface and channel selection stable across panel edits.
        readonly property alias xyConfig: xyView.xyConfig
        function updateXy(change) { xyView.updateXy(change) }
        function configure(count, vars, assign) { waveView.configure(count, vars, assign) }
        function changeCount(delta, at) { waveView.changeCount(delta, at) }

        XyView { id: xyView; hostPanel: panel }
        FftView { id: fftView; hostPanel: panel; timeline: waveView.menuTimeline }
        WaveView { id: waveView; hostPanel: panel; fft: fftView.intervalDialog }
        PoseView { id: poseView; hostPanel: panel }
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
                workspaceStage.activate(panel.index)
                panel.dragging = true
                startRect = [panel.x, panel.y, panel.width, panel.height]
                startStagePt = mapToItem(workspaceStage, event.x, event.y)
            }
            onPositionChanged: event => {
                if (!pressed) return
                const p = mapToItem(workspaceStage, event.x, event.y)
                const dx = p.x - startStagePt.x
                const dy = p.y - startStagePt.y
                let nx = startRect[0], ny = startRect[1], nw = startRect[2], nh = startRect[3]
                if (modelData.e.includes("r")) nw = Math.max(260, Math.min(workspaceStage.width - nx, startRect[2] + dx))
                if (modelData.e.includes("b")) nh = Math.max(200, Math.min(workspaceStage.height - ny, startRect[3] + dy))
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
