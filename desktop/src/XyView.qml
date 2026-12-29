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
    readonly property alias drawer: xyDrawer
    function repaint() { trajectory.requestPaint() }

    readonly property var xyConfig: Object.assign({x_var:"",y_var:"",win_secs:4,equal_aspect:false,
        lock_bounds:false,color:"#8AB4F8",xmin:-1,xmax:1,ymin:-1,ymax:1},body.stateData,hostPanel.xyEdits || {})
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
            target: view
            function onXyConfigChanged() { if (trajectory.visible) trajectory.requestPaint() }
        }
        onPaint: {
            const c=getContext("2d")
            c.reset()
            c.fillStyle=Theme.plotBg; c.fillRect(0,0,width,height)
            const cfg=view.xyConfig, x=view.xyIndex(cfg.x_var), y=view.xyIndex(cfg.y_var)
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
        hostPanel.xyEdits = Object.assign({}, hostPanel.xyEdits || {}, change)
        root.pruneWatches()
        stage.dirty = true
    }
    ThemedColorDialog {
        id: xyColorPicker
        title: "选择 XY 轨迹颜色"
        onAccepted: view.updateXy({color: selectedColor.toString()})
    }
    PillButton {
        visible: body.xy
        anchors { top: parent.top; right: xyDrawer.left; topMargin: 10; rightMargin: 12 - 13*xyDrawer.drawerProgress }
        z: 20; compact: true; implicitHeight: 28
        text: view.xyDrawerOpen ? "收起 ▸" : "⚙ XY"
        onClicked: view.xyDrawerOpen = !view.xyDrawerOpen
    }
    GlassPanel {
        id: xyDrawer
        property real drawerProgress: body.xy && view.xyDrawerOpen ? 1 : 0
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
                            text: view.xyConfig[xyAxisRow.modelData.k] || ""
                            placeholderText: "未选择（点选择）"
                        }
                        PillButton {
                            compact: true; variant: "primary"; text: "选择"
                            onClicked: symbolPalette.openForPick("选择 " + xyAxisRow.modelData.l, (row, dtype) => {
                                if (root.ensureSampledWatch(row, dtype)) return
                                const ed = {}; ed[xyAxisRow.modelData.k] = row.watch_name || row.name
                                view.updateXy(ed)
                            })
                        }
                        PillButton {
                            compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "×"
                            enabled: !!(view.xyConfig[xyAxisRow.modelData.k] || "")
                            onClicked: { const ed = {}; ed[xyAxisRow.modelData.k] = ""; view.updateXy(ed) }
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 58; text: "轨迹时长"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        controlled: true
                        Layout.fillWidth: true; from: 0.2; to: 600; stepSize: 1; decimals: 2; suffix: " s"
                        value: Number(view.xyConfig.win_secs || 4)
                        onValueEdited: v => view.updateXy({win_secs: v})
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 58; text: "比例"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox { text: "等比例 (1:1)"; checked: view.xyConfig.equal_aspect; onToggled: view.updateXy({equal_aspect: checked}) }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 58; text: "范围"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox { text: "锁定坐标范围"; checked: view.xyConfig.lock_bounds; onToggled: view.updateXy({lock_bounds: checked}) }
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
                            text: String(view.xyConfig[bRow.modelData.lo])
                            onEditingFinished: { const v = Number(text); if (isFinite(v) && v < view.xyConfig[bRow.modelData.hi]) { const e = {lock_bounds: true}; e[bRow.modelData.lo] = v; view.updateXy(e) } }
                        }
                        Label { text: "~"; color: Theme.muted }
                        ThemedTextField {
                            Layout.preferredWidth: 68
                            text: String(view.xyConfig[bRow.modelData.hi])
                            onEditingFinished: { const v = Number(text); if (isFinite(v) && v > view.xyConfig[bRow.modelData.lo]) { const e = {lock_bounds: true}; e[bRow.modelData.hi] = v; view.updateXy(e) } }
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
                        onClicked: { xyColorPicker.selectedColor = view.xyConfig.color; xyColorPicker.open() }
                        Rectangle {
                            anchors { left: parent.left; leftMargin: 6; top: parent.top; bottom: parent.bottom; topMargin: 4; bottomMargin: 4 }
                            width: 5; radius: 3; color: view.xyConfig.color
                        }
                    }
                }
            }
        }
    }
}
