import QtQuick
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    required property QtObject recording
    required property list<string> channels
    readonly property var names: channels.map(n => n.replace(/^\[模拟\] /,""))
    readonly property bool live: channels.length > 0
    readonly property bool replay: live && !recording.isLive()
    property bool collecting: live && !replay
    property bool playing: false
    property real previousTime: 0
    function advance(now) {
        fraction = Math.min(1, fraction + Math.max(0, now-previousTime)/1000/recording.duration())
        previousTime = now
        if (fraction >= 1) playing = false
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
        }
    }
    required property string snapshot
    readonly property var data: JSON.parse(snapshot)
    readonly property var profile: data.profile
    required property QtObject writer
    property var watches: profile.watch.map((w,i) => {
        const match = data.symbols.find(s => s.name === w.name)
        const changed = match && !w.manual && Number(match.addr) !== Number(w.addr)
        return Object.assign({}, w, {ref: [i,""], currentAddress: changed ? match.addr : ""})
    })
    property string notice: ""
    readonly property var roots: data.symbols.filter(row => !row.member)
    readonly property var groups: [watches, members.checked ? data.symbols : roots, profile.windows]
    function addWatch(row, type) {
        const entry = Object.assign({}, row, {dtype: type, ref: [data.symbols.indexOf(row), type]})
        watches = watches.concat([entry])
        notice = "已添加 " + row.name
    }
    function saveCopy() {
        notice = writer.save(JSON.stringify({watch:watches.map(w => w.ref), layout:stage.snapshot()}))
    }
    readonly property var filtered: {
        const key = search.text.trim().toLowerCase()
        const rows = groups[tabs.currentIndex] || []
        return key ? rows.filter(r => JSON.stringify([r.name, r.title, r.addr, r.dtype, r.kind]).toLowerCase().includes(key)) : rows
    }
    width: 1000
    height: 620
    minimumWidth: 660
    minimumHeight: 360
    visible: true
    title: "LiveDebug · " + profile.name
    color: "#101620"
    function exercise() {
        if (root.live && (root.failure || (!root.replay && !root.tick) || !isFinite(recording.at(0,1)))) return ""
        if (replay) {
            previousTime = 0
            advance(recording.duration()*500)
            if (Math.abs(fraction-0.5) > 0.00001) return ""
            fraction = 0
        }
        tabs.currentIndex = 1
        members.checked = true
        if (data.symbols.length) {
            search.text = data.symbols[0].name
            if (!filtered.length) return ""
            search.clear()
        }
        if (filtered.length !== data.symbols.length) return ""
        const candidate = data.symbols.find(r => r.size > 0 && r.size <= 65536 &&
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
            stage.activate(0)
            const panel = panels.itemAt(0)
            panel.zone = "br"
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
        RowLayout {
            visible: root.replay
            Button {
                text: root.playing ? "暂停" : "播放"
                onClicked: {
                    if (root.fraction >= 1) root.fraction = 0
                    root.previousTime = Date.now()
                    root.playing = !root.playing
                }
            }
            Slider {
                Layout.fillWidth: true
                value: root.fraction
                onMoved: { root.playing = false; root.fraction = value }
            }
        }
        anchors.fill: parent
        anchors.margins: 20
        spacing: 14
        RowLayout {
            Label { textFormat: Text.PlainText; text: root.profile.name; font.pixelSize: 21; font.bold: true; color: "#e6edf6" }
            Label { textFormat: Text.PlainText; text: root.profile.target?.device || ""; color: "#62dfce" }
            Item { Layout.fillWidth: true }
            Label {
                text: {
                    if (!root.live) return "离线编辑"
                    const frame = root.tick
                    const prefix = root.replay ? "回放 " : root.channels[0].startsWith("[模拟]") ? "模拟 " : ""
                    return prefix + Math.round(root.recording.rate()) + " Hz  " +
                        (root.recording.start()+root.recording.duration()*root.fraction).toFixed(3)+" s"
                }
                color: "#acbdd5"
            }
            Button {
                visible: root.live && !root.replay
                enabled: !root.failure
                text: root.collecting ? "停止" : "运行"
                onClicked: {
                    root.collecting = !root.collecting
                    root.recording.run(root.collecting)
                    ++root.tick
                }
            }
            Button { text: "另存副本"; onClicked: root.saveCopy() }
        }
        Label {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: root.failure || root.notice || root.data.warning || root.profile.target?.elf || "未配置 ELF"
            color: root.data.warning ? "#ffb46a" : "#acbdd5"
            elide: Text.ElideMiddle
        }
        RowLayout {
            TabBar {
                id: tabs
                Layout.fillWidth: true
                currentIndex: root.live ? 2 : root.profile.watch.length ? 0 : 1
                TabButton { text: "监视  " + root.watches.length }
                TabButton { text: "ELF 符号  " + root.groups[1].length }
                TabButton { text: "窗口  " + root.profile.windows.length }
            }
            CheckBox {
                id: members
                visible: tabs.currentIndex === 1
                text: "成员"
                palette.windowText: "#acbdd5"
            }
            TextField {
                id: search
                visible: tabs.currentIndex !== 2
                placeholderText: "搜索名称、类型或地址"
                Layout.preferredWidth: 230
                selectByMouse: true
                Keys.onEscapePressed: clear()
            }
        }
        ColumnLayout {
            id: workspace
            visible: tabs.currentIndex === 2
            Layout.fillHeight: true
            Layout.fillWidth: true
            RowLayout {
                Button { text: "还原布局"; onClicked: stage.restore() }
                Repeater {
                    model: panels.count
                    Button {
                        required property int index
                        readonly property var panel: panels.itemAt(index)
                        text: (panel?.hidden ? "＋ " : "") + (root.profile.windows[index].short_tag || String(index+1))
                        highlighted: stage.focused === index
                        onClicked: stage.activate(index)
                    }
                }
                Label { text: "拖动标题吸附到边缘 · 双击切换全屏"; color: "#acbdd5"; elide: Text.ElideRight; Layout.fillWidth: true }
            }
            Rectangle {
                id: stage
                Layout.fillHeight: true
                Layout.fillWidth: true
                color: "#0c111a"
                clip: true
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
                    const w = Math.min(width, Math.max(320,saved[2]))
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
                function activate(i) {
                    focused = i
                    panels.itemAt(i).hidden = false
                    dirty = true
                }
                function restore() {
                    for (let i=0;i<panels.count;i++) panels.itemAt(i).restore()
                    focused = root.profile.windows.findIndex(w => w.active && !w.minimized)
                    dirty = false
                }
                function snapshot() {
                    if (!dirty) return null
                    return root.profile.windows.map((w,i) => {
                        const p = panels.itemAt(i)
                        return {snap_zone:p.zone || null, float_rect:p.saved.map(Math.round),
                                camera:p.camera, minimized:p.hidden, active:focused===i && !p.hidden}
                    })
                }
                Label { anchors.centerIn: parent; visible: !panels.count; text: "工程中没有保存窗口"; color: "#acbdd5" }
                Repeater {
                    id: panels
                    model: root.profile.windows
                    Rectangle {
                        id: panel
                        required property var modelData
                        required property int index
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
                            camera = null
                            scene.follow = body.stateData.follow_idx ?? -1
                            scene.rotateWith = !!body.stateData.follow_rot
                            scene.az = body.stateData.az ?? 0
                            scene.el = body.stateData.el ?? 0
                            scene.zoom = 1
                            hidden = !!modelData.minimized
                            zone = modelData.snap_zone || ""
                            saved = modelData.float_rect || [40,30,760,500]
                        }
                        visible: !hidden
                        x: box.x; y: box.y; width: box.width; height: box.height
                        z: stage.focused === index ? 2 : 1
                        radius: zone === "full" ? 0 : 12
                        color: "#172231"
                        border.color: z === 2 ? "#62dfce" : "#33475e"
                        clip: true
                        TapHandler { onPressedChanged: if (pressed) stage.activate(panel.index) }
                        RowLayout {
                            id: bar
                            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 6 }
                            spacing: 4
                            Label {
                                text: panel.modelData.title || panel.modelData.kind
                                textFormat: Text.PlainText
                                color: "#e6edf6"
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                                Layout.preferredHeight: 30
                                verticalAlignment: Text.AlignVCenter
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.SizeAllCursor
                                    property point origin
                                    onPressed: event => {
                                        stage.activate(panel.index)
                                        origin = Qt.point(event.x,event.y)
                                    }
                                    onPositionChanged: event => {
                                        if (!pressed) return
                                        const p = mapToItem(stage,event.x,event.y)
                                        panel.zone = ""
                                        panel.saved = [p.x-Math.min(origin.x+6,panel.saved[2]-80),p.y-origin.y-6,panel.saved[2],panel.saved[3]]
                                        stage.preview = stage.edge(p)
                                    }
                                    onReleased: { if (stage.preview) panel.zone = stage.preview; stage.preview = "" }
                                    onCanceled: stage.preview = ""
                                    onDoubleClicked: panel.zone = panel.zone === "full" ? "" : "full"
                                }
                            }
                            ComboBox {
                                Layout.preferredWidth: 90
                                model: ["浮动","全屏","左半","右半","上半","下半","左上","右上","左下","右下"]
                                currentIndex: stage.zones.indexOf(panel.zone)+1
                                onActivated: i => { stage.activate(panel.index); panel.zone = stage.zones[i-1] || "" }
                            }
                            Button {
                                text: "－"
                                Layout.preferredWidth: 32
                                onClicked: {
                                    panel.hidden = true
                                    stage.dirty = true
                                    if (stage.focused === panel.index) stage.focused = -1
                                }
                            }
                        }
                        Item {
                            id: body
                            anchors { left: parent.left; right: parent.right; top: bar.bottom; bottom: parent.bottom; margins: 12 }
                            clip: true
                            readonly property var stateData: panel.modelData.state || {}
                            readonly property bool wave: root.live && panel.modelData.kind === "wave"
                            readonly property bool pose: root.live && panel.modelData.kind === "pose"
                            readonly property var bound: root.names.map((name,i) => i).filter(i =>
                                !stateData.vars?.length || stateData.vars.some(v => root.names[i] === v || root.names[i].startsWith(v+"[")))
                            Label {
                                visible: !body.wave && !body.pose
                                width: parent.width
                                textFormat: Text.PlainText
                                text: "布局预览  ·  " + panel.modelData.kind + "\n" + (body.stateData.vars || []).join("\n")
                                color: "#acbdd5"
                                wrapMode: Text.WrapAnywhere
                            }
                            Repeater {
                                model: body.wave ? body.bound : []
                                Wave {
                                    id: curve
                                    required property int modelData
                                    required property int index
                                    anchors.fill: parent
                                    readonly property color tint: ["#62dfce","#ffa761","#c5a5ff","#ff86ad"][index%4]
                                    Component.onCompleted: {
                                        attach(root.recording, tint)
                                        select(modelData,1,0)
                                    }
                                    Connections {
                                        target: root
                                        function onTickChanged() { if (panel.visible) curve.select(curve.modelData,1,0) }
                                    }
                                    Label {
                                        y: parent.index*19
                                        textFormat: Text.PlainText
                                        color: parent.tint
                                        text: {
                                            const frame = root.tick
                                            return root.names[parent.modelData]+"  "+root.recording.at(parent.modelData,root.fraction).toPrecision(6)
                                        }
                                    }
                                }
                            }
                            Rectangle {
                                visible: body.wave && root.fraction < 1
                                width: 1; height: parent.height
                                color: "#acbdd5"; x: parent.width*root.fraction
                            }
                            MouseArea {
                                visible: body.wave
                                anchors.fill: parent
                                hoverEnabled: !root.replay
                                onPressed: { root.playing = false; root.fraction = Math.max(0,Math.min(1,mouseX/width)) }
                                onPositionChanged: root.fraction = Math.max(0,Math.min(1,mouseX/width))
                                onExited: if (!root.replay) root.fraction = 1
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
                                readonly property var meshes: root.data.meshes || ({})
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
                                readonly property var bindings: (body.stateData.pose_objects || []).slice(0,10).map(o => bindObject(o))
                                Component.onCompleted: {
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
                                MouseArea {
                                    anchors.fill: parent
                                    property point last
                                    onPressed: last = Qt.point(mouseX,mouseY)
                                    onPositionChanged: {
                                        if (!pressed) return
                                        scene.az += (mouseX-last.x)*0.5
                                        scene.el = Math.max(-90,Math.min(90,scene.el+(mouseY-last.y)*0.5))
                                        last = Qt.point(mouseX,mouseY)
                                        panel.storeCamera()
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
                                        return [width/2+scale*(ca*x-sa*y),height/2-scale*(se*d+ce*z),ce*d-se*z]
                                    }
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
                                            const span=root.recording.duration()
                                            const start=Math.max(-root.recording.start()/span,root.fraction-seconds/span)
                                            const steps=Math.min(240,Math.ceil((root.fraction-start)*span*60))
                                            ctx.beginPath()
                                            ctx.strokeStyle=obj.trail_color || palette[j%palette.length]
                                            ctx.lineWidth=1.5
                                            for (let n=0;n<=steps;n++) {
                                                const f=start+(root.fraction-start)*n/Math.max(steps,1)
                                                const v=axes.map(id=>id>=0 ? root.recording.at(id,f) : 0)
                                                if (!v.every(isFinite)) continue
                                                const pt=projectWorld(v[0],v[1],v[2])
                                                if (n===0) ctx.moveTo(pt[0],pt[1])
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
                                        } else {
                                            const vertices=[]
                                            const h=size/2
                                            for (let i=0;i<8;i++)
                                                vertices.push(project(i&1?h:-h,i&2?h:-h,i&4?h:-h))
                                            faces.forEach((face,k)=>emitFace(face.map(i=>vertices[i]),obj.color||palette[k]))
                                        }
                                        ++count
                                    }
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
                            Label {
                                anchors.centerIn: parent
                                width: parent.width
                                wrapMode: Text.WrapAnywhere
                                horizontalAlignment: Text.AlignHCenter
                                textFormat: Text.PlainText
                                visible: (body.pose && (!scene.drawn || scene.meshError.length > 0)) || (body.wave && !body.bound.length)
                                text: body.wave ? "无匹配通道" : scene.meshError || "等待有效姿态或位移数据"
                                color: "#acbdd5"
                            }
                        }
                        MouseArea {
                            visible: !panel.zone
                            anchors { right: parent.right; bottom: parent.bottom }
                            width: 22; height: 22
                            cursorShape: Qt.SizeFDiagCursor
                            Label { text: "◢"; color: "#acbdd5" }
                            onPressed: stage.activate(panel.index)
                            onPositionChanged: event => {
                                if (!pressed) return
                                const p = mapToItem(stage,event.x,event.y)
                                panel.saved = [panel.x,panel.y,Math.max(320,Math.min(stage.width,p.x)-panel.x),
                                               Math.max(220,Math.min(stage.height,p.y)-panel.y)]
                            }
                        }
                    }
                }
                Rectangle {
                    visible: !!stage.preview
                    readonly property rect area: stage.rect(stage.preview,[0,0,0,0])
                    x: area.x; y: area.y; width: area.width; height: area.height
                    z: 3; color: "#3562dfce"; border.color: "#62dfce"
                }
            }
        }
        ListView {
            visible: tabs.currentIndex !== 2
            id: list
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            model: root.filtered
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                width: list.width
                height: 42
                color: index % 2 ? "#172231" : "#1b293b"
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 18
                    Label {
                        text: modelData.name || modelData.title || modelData.win_id || "—"
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        color: modelData.color || "#e6edf6"
                        textFormat: Text.PlainText
                    }
                    Label {
                        Layout.preferredWidth: 140
                        textFormat: Text.PlainText
                        color: modelData.currentAddress ? "#ffb46a" : "#acbdd5"
                        ToolTip.visible: addressHover.hovered && !!modelData.currentAddress
                        ToolTip.text: "当前 ELF 地址 " + (modelData.currentAddress || "")
                        HoverHandler { id: addressHover }
                        text: typeof modelData.addr === "number" ? "0x" + modelData.addr.toString(16).toUpperCase() : modelData.addr || modelData.snap_zone || ""
                    }
                    Label {
                        Layout.preferredWidth: 120
                        color: "#62dfce"
                        textFormat: Text.PlainText
                        text: modelData.dtype || modelData.binding || modelData.kind || ""
                    }
                    Label {
                        Layout.preferredWidth: 84
                        color: "#acbdd5"
                        textFormat: Text.PlainText
                        text: modelData.size === undefined ? "" : modelData.size + " B"
                    }
                    ComboBox {
                        id: kind
                        currentIndex: Math.max(0, model.indexOf(modelData.dtype))
                        visible: tabs.currentIndex === 1
                        Layout.preferredWidth: 83
                        model: ["u8","i8","u16","i16","u32","i32","f32","f64"].filter(t =>
                               modelData.size > 0 && modelData.size <= 65536 &&
                               modelData.size % (Number(t.slice(1))/8) === 0)
                    }
                    Button {
                        visible: tabs.currentIndex !== 2
                        readonly property bool watched: root.watches.some(w => w.name === modelData.name)
                        text: tabs.currentIndex === 0 ? "移除" : watched ? "已监视" : "添加"
                        enabled: tabs.currentIndex === 0 || (!watched && kind.count > 0)
                        onClicked: {
                            if (tabs.currentIndex === 0) {
                                root.watches = root.watches.filter(w => w !== modelData)
                                root.notice = "已移除监视项"
                            } else root.addWatch(modelData, kind.currentText)
                        }
                    }
                }
            }
            Label { anchors.centerIn: parent; visible: !list.count; color: "#acbdd5"; text: "暂无匹配项" }
        }
    }
}
