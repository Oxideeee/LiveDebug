import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

Item {
    id: view
    required property Item hostPanel
    readonly property var root: hostPanel.projectWindow
    readonly property var stage: hostPanel.workspaceStage
    readonly property var body: hostPanel.dropCanvas
    readonly property var symbolPalette: hostPanel.paletteDialog
    anchors.fill: parent
    readonly property var poseDialog: hostPanel.poseEditor
    readonly property alias drawer: poseDrawer
    readonly property alias viewport: scene

    Canvas {
        id: scene
        antialiasing: true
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
            meshes[hostPanel.index+"/"+i]?.error || "").filter(Boolean).join("\n")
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
            const seconds = Number(obj.trail ?? 1)
            return {obj, mode, indices, trail: isFinite(seconds) ? Math.max(0, seconds) : 0, pos:["px","py","pz"].map(k => scalar(obj[k]))}
        }
        readonly property var bindings: (hostPanel.poseEdits ?? body.stateData.pose_objects ?? []).slice(0, 30).map(o => bindObject(o))
        readonly property real trailSeconds: bindings.reduce((longest, b) =>
            b.mode==="m4" || b.pos.some(i=>i>=0) ? Math.max(longest,b.trail) : longest, 0)
        onBindingsChanged: requestPaint()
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
                    hostPanel.storeCamera()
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
            const xLo = Number(view.poseBounds.xmin ?? body.stateData.xmin ?? -1.4), xHi = Number(view.poseBounds.xmax ?? body.stateData.xmax ?? 1.4)
            const yLo = Number(view.poseBounds.ymin ?? body.stateData.ymin ?? -0.7), yHi = Number(view.poseBounds.ymax ?? body.stateData.ymax ?? 0.7)
            const zLo = Number(view.poseBounds.zmin ?? body.stateData.zmin ?? -0.7), zHi = Number(view.poseBounds.zmax ?? body.stateData.zmax ?? 0.7)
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
            const trailCount=bindings.filter(b=>b.trail>0 && (b.mode==="m4" || b.pos.some(id=>id>=0))).length
            let count=0
            for (let j=0;j<bindings.length;j++) {
                const binding=bindings[j]
                const m=matrices[j]
                if (!m) continue
                const obj=binding.obj
                const baseCol = obj.color || palette[j % palette.length]
                const axes=binding.pos.map((id,k)=>id>=0 ? id :
                    binding.mode==="m4" ? binding.indices[3+4*k] : -1)
                if (binding.trail > 0 && axes.some(id=>id>=0)) {
                    const seconds=binding.trail
                    const tSpan=Math.max(1e-12,root.recording.duration())
                    const start=Math.max(-root.recording.start()/tSpan,root.fraction-seconds/tSpan)
                    const path=root.recording.trailPath(axes[0],axes[1],axes[2],start,root.fraction,scale,trailCount)
                    let started=false
                    ctx.beginPath()
                    ctx.strokeStyle=obj.trail_color || baseCol
                    ctx.lineWidth=1.5
                    ctx.lineJoin="round"
                    for (let i=0;i<path.length;i+=4) {
                        const f=path[i]
                        if (!isFinite(f)) { started=false; continue }
                        const v=[path[i+1],path[i+2],path[i+3]]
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
                const mesh=meshes[hostPanel.index+"/"+j]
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
            const objs = hostPanel.poseEdits ?? body.stateData.pose_objects ?? []
            if (!objs.length) return "空白 3D 坐标网格 · 右上角 ⚙ 姿态 + 添加物体，或右键变量绑定"
            const o = objs[Math.min(view.poseSlot, objs.length - 1)] || {}
            return "对象 " + (Math.min(view.poseSlot, objs.length - 1) + 1) + " · " + (o.model || "正方体") + " · " + (o.mode || "四元数 (wxyz)")
        }
    }
    // Collapsible right frosted drawer for 3D Pose ("3D 姿态配置", Screenshots 6 & 16)
    property bool poseDrawerOpen: false
    property int poseSlot: 0
    property var poseBounds: ({})
    readonly property var poseObjectsList: hostPanel.poseEdits ?? body.stateData.pose_objects ?? []
    readonly property var poseCurObj: poseObjectsList[Math.min(poseSlot, Math.max(0, poseObjectsList.length - 1))] || ({})
    function editPoseObj(key, val) {
        const objs = poseObjectsList.slice()
        if (!objs.length) {
            objs.push({mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"})
            view.poseSlot = 0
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
                if (root.ensureSampledWatch(sym, dt)) return
            }
        }
        hostPanel.updatePose(objs, key === "file")
        scene.requestPaint()
    }
    function editPoseBound(key, val, otherKey, isLo, dOther) {
        const v = Number(val)
        if (!isFinite(v)) return
        const other = Number(view.poseBounds[otherKey] ?? body.stateData[otherKey] ?? dOther)
        if ((isLo && v >= other) || (!isLo && v <= other)) return
        const next = Object.assign({}, view.poseBounds)
        next[key] = v
        view.poseBounds = next
        hostPanel.poseBoundsEdits = next
        stage.dirty = true
        scene.requestPaint()
    }
    ThemedFileDialog {
        id: poseDrawerMeshPicker
        rememberKey: "model"
        backend: root.recording
        title: "选择 3MF / STL"
        filterItems: [{label: "3MF / STL (*.3mf *.stl)", exts: "3mf,stl"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => view.editPoseObj("file", p)
    }
    ThemedColorDialog {
        id: poseDrawerColorPicker
        property string key: "color"
        title: "选择颜色"
        onAccepted: view.editPoseObj(key, selectedColor.toString())
    }
    PillButton {
        visible: body.pose
        anchors { top: parent.top; right: poseDrawer.left; topMargin: 10; rightMargin: 12 - 13*poseDrawer.drawerProgress }
        z: 20; compact: true; implicitHeight: 28
        text: view.poseDrawerOpen ? "收起 ▸" : "⚙ 姿态"
        onClicked: view.poseDrawerOpen = !view.poseDrawerOpen
    }
    GlassPanel {
        id: poseDrawer
        property real drawerProgress: body.pose && view.poseDrawerOpen ? 1 : 0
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
                        onClicked: { scene.az = -60; scene.el = 25; scene.zoom = 1; scene.panX = 0; scene.panY = 0; hostPanel.storeCamera(); scene.requestPaint() }
                    }
                }
                // 对象 [物体 1 ▾] + -
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 52; text: "对象"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: view.poseObjectsList.length ? view.poseObjectsList.map((_, i) => "物体 " + (i + 1)) : ["空白 (点 + 添加物体)"]
                        currentIndex: view.poseObjectsList.length ? Math.min(view.poseSlot, view.poseObjectsList.length - 1) : 0
                        onActivated: i => view.poseSlot = i
                    }
                    PillButton {
                        compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "+"
                        objectName: "addPoseObject"
                        enabled: view.poseObjectsList.length < 30
                        onClicked: {
                            const next = view.poseObjectsList.concat([{mode: "四元数 (wxyz)", model: "正方体", fill: "实心", size: "0.5", trail: "1"}])
                            view.poseSlot = next.length - 1
                            hostPanel.updatePose(next)
                        }
                    }
                    PillButton {
                        compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "−"
                        objectName: "removePoseObject"
                        enabled: view.poseObjectsList.length > 0
                        onClicked: {
                            const removed = Math.min(view.poseSlot, view.poseObjectsList.length - 1)
                            const next = view.poseObjectsList.filter((_, i) => i !== removed)
                            if (scene.follow >= removed) {
                                if (scene.follow === removed) {
                                    scene.follow = -1
                                    scene.rotateWith = false
                                } else {
                                    scene.follow--
                                }
                                hostPanel.storeCamera()
                            }
                            view.poseSlot = Math.max(0, Math.min(view.poseSlot, next.length - 1))
                            hostPanel.updatePose(next)
                        }
                    }
                }
                // 视角跟随
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 52; text: "视角跟随"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: ["无 (固定中心)"].concat(view.poseObjectsList.map((_, i) => "物体 " + (i + 1)))
                        currentIndex: scene.follow + 1
                        onActivated: i => { scene.follow = i - 1; hostPanel.storeCamera() }
                    }
                    ThemedCheckBox {
                        text: "跟随朝向"
                        enabled: scene.follow >= 0
                        checked: scene.rotateWith
                        onToggled: { scene.rotateWith = checked; hostPanel.storeCamera() }
                    }
                }
                // 几何
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 52; text: "几何"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: ["正方体", "球", "无", "文件"]
                        currentIndex: Math.max(0, model.indexOf(view.poseCurObj.model || "正方体"))
                        onActivated: i => {
                            view.editPoseObj("model", model[i])
                            if (model[i] === "文件" && !view.poseCurObj.file) poseDrawerMeshPicker.open()
                        }
                    }
                    ThemedComboBox {
                        Layout.preferredWidth: 74
                        popupMinWidth: 74
                        model: ["实心", "边框"]
                        currentIndex: view.poseCurObj.fill === "边框" ? 1 : 0
                        onActivated: i => view.editPoseObj("fill", model[i])
                    }
                }
                RowLayout {
                    visible: view.poseCurObj.model === "文件"
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 52; text: "网格"; color: Theme.muted; font.pixelSize: 12 }
                    PillButton { compact: true; text: "浏览…"; onClicked: poseDrawerMeshPicker.open() }
                    Label { Layout.fillWidth: true; elide: Text.ElideMiddle; color: Theme.muted; font.pixelSize: 11; text: view.poseCurObj.file ? view.poseCurObj.file.split(/[\\/]/).pop() : "未选" }
                    ThemedSpinBox {
                        objectName: "poseMaxTrisSpin"
                        Layout.preferredWidth: 88
                        from: 500; to: 30000; stepSize: 1000; decimals: 0
                        controlled: true
                        value: Number(view.poseCurObj.max_tris || 8000)
                        onValueEdited: v => view.editPoseObj("max_tris", String(Math.round(v)))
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
                        objectName: "poseMode"
                        currentIndex: Math.max(0, ["q1","q4","e1","e3","r9","m4"].indexOf(
                            scene.modes[view.poseCurObj.mode] || view.poseCurObj.mode))
                        onActivated: i => view.editPoseObj("mode", model[i])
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
                            model: [...new Set(["", view.poseCurObj[pfRow.modelData] || ""].concat(poseDialog.drawerChoices(pfRow.modelData)))]
                            currentIndex: Math.max(0, model.indexOf(view.poseCurObj[pfRow.modelData] || ""))
                            editText: view.poseCurObj[pfRow.modelData] || ""
                            onCommitted: txt => view.editPoseObj(pfRow.modelData, txt.trim())
                        }
                        PillButton {
                            compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "…"
                            onClicked: symbolPalette.openForPick("选择 3D " + (pfRow.modelData === "q" ? "wxyz" : (poseDialog.labels[pfRow.modelData] || pfRow.modelData)), (row, dtype) => {
                                if (root.ensureSampledWatch(row, dtype)) return
                                view.editPoseObj(pfRow.modelData, row.watch_name || row.name)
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
                            model: [...new Set(["", view.poseCurObj[xyzRow.modelData.k] || ""].concat(poseDialog.drawerChoices(xyzRow.modelData.k)))]
                            currentIndex: Math.max(0, model.indexOf(view.poseCurObj[xyzRow.modelData.k] || ""))
                            editText: view.poseCurObj[xyzRow.modelData.k] || ""
                            onCommitted: txt => view.editPoseObj(xyzRow.modelData.k, txt.trim())
                        }
                        PillButton {
                            compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "…"
                            onClicked: symbolPalette.openForPick("选择位置 " + xyzRow.modelData.sub, (row, dtype) => {
                                if (root.ensureSampledWatch(row, dtype)) return
                                view.editPoseObj(xyzRow.modelData.k, row.watch_name || row.name)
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
                        objectName: "poseSizeSpin"
                        Layout.fillWidth: true; from: 0.02; to: 100; stepSize: 0.1; decimals: 2
                        controlled: true
                        value: Number(view.poseCurObj.size ?? 0.5)
                        onValueEdited: v => view.editPoseObj("size", String(v))
                    }
                    Label { text: "轨迹"; color: Theme.muted; font.pixelSize: 11 }
                    ThemedSpinBox {
                        objectName: "poseTrailSpin"
                        Layout.fillWidth: true; from: 0; to: Number.MAX_VALUE; stepSize: 0.5; decimals: 2; suffix: " s"
                        controlled: true
                        value: Number(view.poseCurObj.trail ?? 1.0)
                        onValueEdited: v => view.editPoseObj("trail", String(v))
                    }
                }
                // 着色 (left-click pick, right-click reset to auto — 1:1 Python)
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 52; text: "着色"; color: Theme.muted; font.pixelSize: 12 }
                    PillButton {
                        Layout.fillWidth: true; compact: true
                        leftPadding: view.poseCurObj.color ? 18 : 10
                        text: view.poseCurObj.color ? ("● " + view.poseCurObj.color) : "物体颜色 (自动)"
                        onClicked: { poseDrawerColorPicker.key = "color"; poseDrawerColorPicker.open() }
                        TapHandler { acceptedButtons: Qt.RightButton; onTapped: view.editPoseObj("color", "") }
                        Rectangle {
                            visible: !!view.poseCurObj.color
                            anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                            width: 4; radius: 2; color: view.poseCurObj.color || "transparent"
                        }
                    }
                    PillButton {
                        Layout.fillWidth: true; compact: true
                        leftPadding: view.poseCurObj.trail_color ? 18 : 10
                        text: view.poseCurObj.trail_color ? ("● " + view.poseCurObj.trail_color) : "轨迹颜色 (自动)"
                        onClicked: { poseDrawerColorPicker.key = "trail_color"; poseDrawerColorPicker.open() }
                        TapHandler { acceptedButtons: Qt.RightButton; onTapped: view.editPoseObj("trail_color", "") }
                        Rectangle {
                            visible: !!view.poseCurObj.trail_color
                            anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                            width: 4; radius: 2; color: view.poseCurObj.trail_color || "transparent"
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
                            text: String(view.poseBounds[domRow.modelData.lo] ?? body.stateData[domRow.modelData.lo] ?? domRow.modelData.dlo)
                            onEditingFinished: view.editPoseBound(domRow.modelData.lo, text, domRow.modelData.hi, true, domRow.modelData.dhi)
                        }
                        Label { text: "~"; color: Theme.muted }
                        ThemedTextField {
                            Layout.preferredWidth: 66
                            text: String(view.poseBounds[domRow.modelData.hi] ?? body.stateData[domRow.modelData.hi] ?? domRow.modelData.dhi)
                            onEditingFinished: view.editPoseBound(domRow.modelData.hi, text, domRow.modelData.lo, false, domRow.modelData.dlo)
                        }
                        Item { Layout.fillWidth: true }
                    }
                }
            }
        }
    }
    Label {
        anchors.left: parent.left
        anchors.right: poseDrawer.visible ? poseDrawer.left : parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        wrapMode: Text.WrapAnywhere
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        visible: body.pose && ((view.poseObjectsList.length > 0 && !scene.drawn) || scene.meshError.length > 0)
        text: scene.meshError || "等待有效姿态或位移数据"
        color: Theme.muted
    }
}
