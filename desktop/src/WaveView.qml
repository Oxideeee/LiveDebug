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
    required property var fft
    readonly property alias drawer: waveDrawer
    readonly property alias curveCount: curves.count
    readonly property alias menuTimeline: timeline
    readonly property alias menuStats: stats
    readonly property alias menuMouse: waveMouse
    readonly property alias menuLimits: limitsDialog
    readonly property alias menuFit: fitDialog
    readonly property alias menuOverlay: fitOverlay

    Rectangle {
        id: stats
        // The plot ends at the top of this panel-level sibling.
        parent: hostPanel
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        visible: body.wave && timeline.marks.length >= 2
        property bool folded: false
        readonly property real tA: visible ? timeline.marks[0] : 0
        readonly property real tB: visible ? timeline.marks[1] : 0
        readonly property var dtPair: visible ? root.fmtDtInterval(tB - tA) : ["—", "—"]
        readonly property color colA: Theme.isDark ? "#60A5FA" : "#1D5FD6"
        readonly property color colB: Theme.isDark ? "#F5B841" : "#C46300"
        height: visible ? (folded ? 38 : Math.min(hostPanel.height * 0.36, 70 + Math.min(3, Math.max(1, stats.rows.length)) * 28)) : 0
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
                    onClicked: { hostPanel.openFitMenu(this,0,height) }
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
                    onClicked: { timeline.marks = []; view.fitOverlayChannel = -1; view.fitOverlayData = null; fitOverlay.requestPaint() }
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

    readonly property string yMode: hostPanel.axis?.yscale_mode ?? body.stateData.yscale_mode ?? "当前Y"
    readonly property real lower: hostPanel.axis?.ymin_custom ?? body.stateData.ymin_custom ?? -1
    readonly property real upper: hostPanel.axis?.ymax_custom ?? body.stateData.ymax_custom ?? 1
    readonly property bool normalizeAll: hostPanel.axis?.force_normalize ?? body.stateData.force_normalize ?? false
    readonly property var norms: hostPanel.axis?.channel_norm ?? body.stateData.channel_norm ?? ({})
    function normalized(w) {
        if (!w) return normalizeAll
        const key = w.watch_name || w.name || ""
        return normalizeAll || (norms[key] ?? (!Array.isArray(body.stateData.vars) && !!w.normalized))
    }
    function editAxis(change) {
        hostPanel.axis=Object.assign({yscale_mode:yMode,ymin_custom:lower,ymax_custom:upper,
                                force_normalize:normalizeAll,channel_norm:norms},change)
        stage.dirty=true
    }
    function toggleNorm(n) {
        const next=Object.assign(Object.create(null),norms)
        const owner = body.owners.find(w=>(w.watch_name || w.name)===n) || {name: n}
        next[n]=!normalized(owner)
        editAxis({channel_norm:next})
    }
    // Drop the clock dependency while hidden. Rebinding on show reads the latest archive.
    readonly property bool showingCurves: body.wave && visible && body.bound.length > 0
    readonly property int displayTick: showingCurves ? root.tick : -1
    readonly property var qualityEvents: showingCurves && Theme.config.wave_quality_marks === true
        ? (root.samplingQuality?.events || []) : []
    readonly property var scales: {
        const frame=displayTick
        const axes=Array.from({length:body.panes},()=>({lo:Infinity,hi:-Infinity,all:true}))
        const raw={}
        if (showingCurves && root.live) for (const i of body.bound) {
            const w=body.owners[i]
            if (!w) continue
            const a=axes[paneFor(w.watch_name || w.name)]
            const norm=normalized(w)
            const limits=root.recording.bounds(i,timeline.zoom,timeline.pan,yMode==="全局Y")
            if (norm) raw[i]=Array.from(limits)
            if (!limits.length) continue
            a.lo=Math.min(a.lo,norm?0:limits[0]*body.multiplier(i))
            a.hi=Math.max(a.hi,norm?1:limits[1]*body.multiplier(i))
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
        const w = body.owners[i]
        const a=scales.axes[w ? paneFor(w.watch_name || w.name) : 0]
        const factor=scales.raw[i] ? 1 : body.multiplier(i)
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
        onOpened: { lowEdit.text=String(view.lower); highEdit.text=String(view.upper) }
        onAccepted: view.editAxis({yscale_mode:"锁定Y",ymin_custom:Number(lowEdit.text),ymax_custom:Number(highEdit.text)})
        GridLayout {
            columns: 2; columnSpacing: 10; rowSpacing: 8
            Label { text: "下限"; color: Theme.muted }
            ThemedTextField { id: lowEdit; implicitWidth: 160; selectByMouse: true }
            Label { text: "上限"; color: Theme.muted }
            ThemedTextField { id: highEdit; implicitWidth: 160; selectByMouse: true }
        }
    }
    function paneFor(n) {
        const fallback = Array.isArray(body.stateData.vars) ? 0 : body.owners.find(w=>w.name===n)?.subplot_idx
        const value = hostPanel.plots?.channel_subplot[n] ?? body.stateData.channel_subplot?.[n] ?? fallback
        return Math.max(0,Math.min(body.panes-1,Math.trunc(Number(value)||0)))
    }
    function configure(count,vars,assign) {
        const mapping = Object.create(null)
        vars.forEach((n,i) => mapping[n]=Math.max(0,Math.min(count-1,assign(n,i,paneFor(n)))))
        hostPanel.plots={subplot_count:count,vars:vars,channel_subplot:mapping}
        root.pruneWatches()
        stage.dirty=true
    }
    function changeCount(delta,at) {
        const count=body.panes+delta
        if (count<1 || count>4) return
        configure(count,body.selected,(n,i,p)=>delta<0 && p>=at ? p-1 : p)
    }
    function assignTo(name,pane) {
        configure(body.panes,body.selected.includes(name) ? body.selected : body.selected.concat([name]),
                  (n,i,p)=>n===name ? pane : p)
    }
    function distribute(even) {
        configure(body.panes,body.selected,(n,i,p)=>even ? Math.max(0,body.groups.indexOf(n))%body.panes : 0)
    }
    function checkPanes() {
        const axisBefore=hostPanel.axis
        limitsDialog.open()
        lowEdit.text="5"
        highEdit.text="4"
        if (applyLimits.enabled) return false
        lowEdit.text="-2"
        if (!applyLimits.enabled) return false
        limitsDialog.accept()
        if (scales.axes[0].lo!==-2 || scales.axes[0].hi!==4) return false
        editAxis({yscale_mode:"当前Y",force_normalize:true})
        if (body.bound.length && visible && root.recording.bounds(body.bound[0],timeline.zoom,timeline.pan,false).length &&
            rangeFor(body.bound[0]).length!==4) return false
        hostPanel.axis=axisBefore
        const before=hostPanel.plots
        const n=body.available[0]
        if (!n) return true
        configure(4,body.available,(name,i,p)=>i%4)
        for (const name of root.magnitudes) {
            const id=root.names.length+root.magnitudes.indexOf(name)
            if (body.owners[id].visible===false) continue
            if (!body.bound.includes(id) || body.bound.filter(i=>body.owners[i].name===name).length!==1) return false
            body.components=true
            if (body.bound.includes(id) || body.bound.filter(i=>body.owners[i].name===name).length!==body.owners[id].count) return false
            body.components=false
        }
        assignTo(n,3)
        if (paneFor(n)!==3 || body.panes!==4) return false
        changeCount(-1,2)
        if (paneFor(n)!==2 || body.panes!==3) return false
        distribute(true)
        if (body.groups.some((name,i)=>paneFor(name)!==i%3)) return false
        for (let j=0;j<curves.count;++j) {
            const curve=curves.itemAt(j)
            if (!curve || curve.y!==paneFor(body.owners[curve.modelData].name)*body.paneHeight) return false
        }
        distribute(false)
        if (body.groups.some(name=>paneFor(name)!==0)) return false
        hostPanel.plots=before
        return true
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
    // Keep the warning bands in the scene graph. Scrolling a past anomaly
    // through the viewport must not repaint the full axis canvas every frame.
    Repeater {
        model: view.qualityEvents.length
        delegate: Rectangle {
            id: band
            required property int index
            objectName: "qualityBand" + index
            readonly property var entry: view.qualityEvents[index]
            readonly property real lo: entry ? (entry.from - timeline.viewStart) / timeline.span : -1
            readonly property real hi: entry ? (entry.to - timeline.viewStart) / timeline.span : -1
            readonly property color tint: entry?.kind === "overflow" ? Theme.danger : Theme.warn
            visible: hi >= 0 && lo <= 1 && view.width >= 2
            x: Math.max(0, Math.min(view.width - 2, lo * view.width))
            width: Math.max(2, Math.min(1, hi) * view.width - x)
            height: body.paneHeight * body.panes
            z: 3
            color: Theme.withAlpha(tint, 0.14)
            Rectangle { width: parent.width; height: 3; color: band.tint }
        }
    }
    readonly property bool hasTrigger: body.wave && !!root.triggering
    readonly property var zero: hasTrigger ? root.triggerZero : null
    readonly property int triggerIndex: hasTrigger ? root.names.indexOf(root.trigger.source) : -1
    readonly property bool showLevel: hasTrigger && body.bound.includes(triggerIndex)
        && !["expr","rate"].includes(root.trigger.kind)
    Repeater {
        model: !view.showLevel ? [] : ["enter","exit"].includes(root.trigger.kind) ? ["level","low"] : ["level"]
        delegate: Item {
            id: levelLine
            required property string modelData
            readonly property int channel: view.triggerIndex
            readonly property var owner: body.owners[channel]
            readonly property int pane: owner ? view.paneFor(owner.watch_name || owner.name) : 0
            readonly property var axis: view.scales.axes[pane]
            readonly property var raw: view.scales.raw[channel]
            readonly property real factor: raw ? 1/Math.max(1e-12,raw[1]-raw[0]) : body.multiplier(channel)
            readonly property real offset: raw ? raw[0] : 0
            readonly property real level: grip.pressed ? grip.draft : root.trigger[modelData]
            readonly property real fraction: axis ? (axis.hi-(level-offset)*factor)/(axis.hi-axis.lo) : 0
            y: (pane+timeline.clamp(fraction))*body.paneHeight
            width: view.width
            z: 8
            Canvas {
                width: parent.width; height: 2
                visible: levelLine.fraction>=0 && levelLine.fraction<=1
                property color ink: Theme.warn
                onInkChanged: requestPaint()
                onWidthChanged: requestPaint()
                onPaint: {
                    const c=getContext("2d")
                    c.clearRect(0,0,width,height)
                    c.fillStyle=ink
                    for (let x=0; x<width; x+=10) c.fillRect(x,0,6,1)
                }
            }
            Rectangle {
                anchors.right: parent.right
                width: levelText.implicitWidth+16; height: 21; radius: 10
                y: Math.max(-parent.y,Math.min(-10,view.height-parent.y-height))
                color: Theme.winBg; border.color: Theme.warn
                Label {
                    id: levelText
                    anchors.centerIn: parent
                    text: "◀  "+Number(levelLine.level.toPrecision(5))
                    color: Theme.warn; font.pixelSize: 11
                }
                MouseArea {
                    id: grip
                    objectName: "triggerGrip_"+levelLine.modelData
                    anchors.fill: parent
                    cursorShape: Qt.SizeVerCursor
                    property real draft: 0
                    onPressed: draft=root.trigger[levelLine.modelData]
                    onPositionChanged: e=>{
                        if (!pressed) return
                        const a=levelLine.axis
                        const f=timeline.clamp(mapToItem(view,e.x,e.y).y/body.paneHeight-levelLine.pane)
                        draft=levelLine.offset+(a.hi-f*(a.hi-a.lo))/levelLine.factor
                    }
                    onReleased: root.setLevel(levelLine.modelData,Number(draft.toPrecision(7)))
                }
            }
        }
    }
    Item {
        visible: view.zero!==null && x>=0 && x<=view.width
        z:4
        x: view.zero===null ? 0 : (view.zero-timeline.viewStart)/timeline.span*view.width
        height: body.paneHeight*body.panes
        Rectangle { width:2; height:parent.height; color:Theme.warn }
        Label { x:4; anchors.bottom:parent.bottom; text:"T"; font.bold:true; color:Theme.warn }
    }
    // Left Y-axis ticks + subplot headers + A/B cursors (shaded band, caliper Δt, pills, curve callouts) + Time Machine ⏱ + hover crosshair
    Canvas {
        id: waveOverlay
        visible: body.wave
        anchors.fill: parent
        z: 5
        property string lastPaintedAxisSig: ""
        function axisSignature() {
            const ax = view.scales.axes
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
            if (force || sig !== lastPaintedAxisSig || (root.browsing && !timeline.locked)) {
                lastPaintedAxisSig = sig
                waveOverlay.requestPaint()
            }
        }
        Connections {
            target: root
            function onFractionChanged() { if (!timeline.locked && waveOverlay.visible) waveOverlay.requestPaint() }
            function onBrowsingChanged() { if (waveOverlay.visible) waveOverlay.requestPaint() }
        }
        Connections {
            target: view
            function onDisplayTickChanged() {
                if (!view.showingCurves || timeline.locked) return
                if (timeline.marks.length > 0 || waveMouse.containsMouse || root.browsing)
                    waveOverlay.requestPaint()
            }
            function onScalesChanged() { waveOverlay.requestSmartPaint(false) }
        }
        Connections {
            target: body
            function onPanesChanged() { waveOverlay.requestSmartPaint(true) }
        }
        Connections {
            target: timeline
            function onZoomChanged() { if (!timeline.locked) waveOverlay.requestSmartPaint(true) }
            function onPanChanged() { if (!timeline.locked) waveOverlay.requestSmartPaint(true) }
            function onCursorTimeChanged() { if (timeline.locked) waveOverlay.requestSmartPaint(true) }
            function onAnchorChanged() { waveOverlay.requestSmartPaint(true) }
            function onLockedChanged() { waveOverlay.requestSmartPaint(true) }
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
                const ax = view.scales.axes[p]
                if (ax) {
                    c.fillStyle = Theme.muted
                    const spanY = ax.hi - ax.lo
                    for (let k = 0; k <= 4; ++k) {
                        const v = ax.hi - spanY * k / 4
                        const ty = topY + 14 + (ph - 26) * k / 4
                        c.fillText(root.fmtAxisTick(v, spanY), 6, ty)
                    }
                }
                const hasCh = body.bound.some(i => view.paneFor(body.owners[i].name) === p)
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
                const tText = (pinned && roleLabel && !isClock ? (roleLabel + "  ") : "") + "t = " + (curT-(view.zero ?? 0)).toFixed(4) + "s"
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
                        const p = view.paneFor(body.owners[chIdx].name)
                        const rawVal = root.recording.intersection(chIdx, curT, body.style)
                        if (!isFinite(rawVal)) continue
                        const val = rawVal * body.multiplier(chIdx)
                        const rng = view.rangeFor(chIdx)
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
                const rt = timeline.cursorTime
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
            view.fitOverlayChannel = ch
            view.fitOverlayData = res
            fitOverlay.requestPaint()
        }
        onOverlayCleared: {
            view.fitOverlayChannel = -1
            view.fitOverlayData = null
            fitOverlay.requestPaint()
        }
    }
    Canvas {
        id: fitOverlay
        visible: body.wave && view.fitOverlayData && view.fitOverlayData.ok && body.bound.includes(view.fitOverlayChannel)
        readonly property int pane: view.fitOverlayChannel >= 0 && body.owners[view.fitOverlayChannel]
            ? view.paneFor(body.owners[view.fitOverlayChannel].name) : 0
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
            target: view
            function onScalesChanged() { if (fitOverlay.visible) fitOverlay.requestPaint() }
        }
        onPaint: {
            const c = getContext("2d")
            c.clearRect(0, 0, width, height)
            const d = view.fitOverlayData
            if (!d || !d.ok || !d.t_grid || !d.y_grid) return
            const range = view.rangeFor(view.fitOverlayChannel)
            if (!range || range.length < 2) return
            const factor = body.multiplier(view.fitOverlayChannel)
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
            readonly property int pane: body.owners[modelData] ? view.paneFor(body.owners[modelData].watch_name || body.owners[modelData].name) : 0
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
                refreshView()
            }
            Connections {
                target: Theme
                function onWaveLineWidthChanged() { curve.setLineWidth(Theme.waveLineWidth) }
            }
            Connections {
                target: view
                function onScalesChanged() { Qt.callLater(curve.refreshView) }
            }
            Connections {
                target: body
                function onStyleChanged() { curve.setStyle(body.style) }
            }
            property string lastCapture: ""
            function refreshView() {
                if (!visible) return
                const range=view.rangeFor(modelData)
                // Pan and zoom ratios change as the recording grows, even while
                // a captured absolute interval stays fixed.
                const key=timeline.locked ? [view.zero,modelData,width,height,timeline.anchor,timeline.seconds,range].join("/") : ""
                if (key && key===lastCapture) return
                lastCapture=key
                selectAxis(modelData,timeline.zoom,timeline.pan,range)
            }
            onWidthChanged: if (timeline.locked) Qt.callLater(refreshView)
            onHeightChanged: if (timeline.locked) Qt.callLater(refreshView)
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
        property real priorSpan: 0
        property bool locked: false
        property real anchor: 0
        Connections {
            target: view
            function onZeroChanged() { timeline.showCapture() }
        }
        Component.onCompleted: if (view.zero!==null) showCapture()
        function showCapture() {
            if (view.zero===null) {
                if (timeline.locked) { timeline.seconds=timeline.priorSpan; timeline.pan=1 }
                timeline.locked=false
                return
            }
            if (!timeline.locked) timeline.priorSpan=timeline.seconds
            timeline.locked=true
            timeline.anchor=Math.max(timeline.start,view.zero-root.trigger.pre)
            timeline.seconds=Math.max(1e-9,view.zero+root.trigger.post-timeline.anchor)
            timeline.alignCapture()
        }
        function alignCapture() {
            if (locked) pan=duration>span ? clamp((anchor-start)/(duration-span)) : 1
        }
        onDurationChanged: alignCapture()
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
        // An empty plot still supports zoom, markers and time-machine seeking.
        property int interactionTick: -1
        readonly property int timeTick: view.showingCurves ? view.displayTick : interactionTick
        function syncForInput() { if (!view.showingCurves) --interactionTick }
        readonly property real duration: { const tick = timeTick; return Math.max(1e-12,root.recording.duration()) }
        readonly property real start: { const tick = timeTick; return root.recording.start() }
        readonly property real zoom: seconds > 0 ? Math.min(1e6,Math.max(1,duration/seconds)) : 1
        readonly property real span: duration/zoom
        readonly property real viewStart: start+(duration-span)*pan
        readonly property real cursorTime: root.reviewing ? root.reviewTime : start+duration*root.fraction
        readonly property real pointer: (cursorTime-viewStart)/span
        function clamp(v) { return Math.max(0,Math.min(1,v)) }
        function timeAt(x) { return viewStart+span*clamp(x) }
        function seek(t) {
            root.seekTime(t)
        }
        function reset() { locked=false; syncForInput(); seconds = 0; pan = 1 }
        function resizeAt(x, factor) {
            locked=false
            syncForInput()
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
                fft.polishChart()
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
                readonly property real sampleTime: timeline.timeAt(Math.min(1, (visW / Math.max(1, parent.width)) * (index / 3.0)))
                text: view.zero===null ? sampleTime.toFixed(2) : ((sampleTime-view.zero)*1000).toFixed(2)+" ms"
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
                hostPanel.storeWave()
            }
            onDoubleClicked: mouse => {
                if (mouse.button !== Qt.LeftButton || mouse.modifiers || timeline.nearest(mouse.x) >= 0 ||
                        timeline.hitReplayHandle(mouse.x, mouse.y) || timeline.hitMarkerBadge(mouse.x, mouse.y) >= 0) return
                timeline.reset()
                hostPanel.storeWave()
            }
            onPressed: mouse => {
                timeline.syncForInput()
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
                    hostPanel.openWaveMenu(waveMouse,mouse.x,mouse.y)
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
                        timeline.locked=false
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
        text: view.waveDrawerOpen ? "收起 ▸" : "⚙ 波形"
        onClicked: view.waveDrawerOpen = !view.waveDrawerOpen
    }
    GlassPanel {
        id: waveDrawer
        property real drawerProgress: body.wave && view.waveDrawerOpen ? 1 : 0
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
                            if (root.ensureSampledWatch(row, dtype)) return
                            const wn = row.watch_name || row.name
                            hostPanel.autoIncludeVar(wn)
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
                        readonly property bool isNorm: view.normalized(owner)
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
                                currentIndex: view.paneFor(modelData)
                                onActivated: k => view.assignTo(modelData, k)
                            }
                            PillButton {
                                compact: true; implicitWidth: 24; implicitHeight: 24; leftPadding: 0; rightPadding: 0
                                variant: varCard.isNorm ? "primary" : "ghost"
                                text: "归"
                                onClicked: view.toggleNorm(modelData)
                            }
                            PillButton {
                                compact: true; variant: "ghost"; implicitWidth: 22; implicitHeight: 22; leftPadding: 0; rightPadding: 0
                                text: "×"
                                onClicked: view.configure(body.panes, body.selected.filter(n => n !== modelData), (n, i, p) => p)
                            }
                        }
                    }
                }
                // 时间窗 + 自动
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 48; text: "时间窗"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        controlled: true
                        Layout.fillWidth: true
                        from: 0.2; to: 600; stepSize: 0.5; decimals: 2; suffix: " s"
                        enabledInput: timeline.seconds > 0
                        value: timeline.seconds > 0 ? timeline.seconds : Math.max(0.2, timeline.span)
                        onValueEdited: v => { timeline.seconds = v; hostPanel.storeWave() }
                    }
                    ThemedCheckBox {
                        text: "自动"
                        checked: timeline.seconds === 0
                        onToggled: { timeline.seconds = checked ? 0 : 10; hostPanel.storeWave() }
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
                        onActivated: i => { hostPanel.renderStyle = model[i]; stage.dirty = true }
                    }
                }
                // 纵轴
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 48; text: "纵轴"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: ["当前Y", "全局Y", "锁定Y"]
                        currentIndex: Math.max(0, model.indexOf(view.yMode))
                        onActivated: i => view.editAxis({yscale_mode: model[i]})
                    }
                }
                // Inline ymin / ymax when 锁定Y (1:1 Python qt_wave.py)
                RowLayout {
                    visible: view.yMode === "锁定Y"
                    Layout.fillWidth: true; spacing: 6
                    Item { Layout.preferredWidth: 48; height: 1 }
                    ThemedTextField {
                        Layout.fillWidth: true
                        placeholderText: "min"
                        text: String(view.lower)
                        onEditingFinished: {
                            const v = Number(text)
                            if (isFinite(v) && v < view.upper) view.editAxis({yscale_mode: "锁定Y", ymin_custom: v})
                        }
                    }
                    Label { text: "~"; color: Theme.muted }
                    ThemedTextField {
                        Layout.fillWidth: true
                        placeholderText: "max"
                        text: String(view.upper)
                        onEditingFinished: {
                            const v = Number(text)
                            if (isFinite(v) && v > view.lower) view.editAxis({yscale_mode: "锁定Y", ymax_custom: v})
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
                        onActivated: i => view.configure(i + 1, body.selected, (n, idx, p) => Math.min(i, p))
                    }
                    PillButton { compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "+"; enabled: body.panes < 4; onClicked: view.changeCount(1, 0) }
                    PillButton { compact: true; variant: "ghost"; implicitWidth: 24; leftPadding: 0; rightPadding: 0; text: "−"; enabled: body.panes > 1; onClicked: view.changeCount(-1, body.panes - 1) }
                }
                // 对比
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 48; text: "对比"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox {
                        text: "全通道 0–1 归一化"
                        checked: view.normalizeAll
                        onToggled: view.editAxis({force_normalize: checked})
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 48; text: "标记"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox {
                        objectName: "waveQualityMarks"
                        text: "采样异常标记"
                        checked: Theme.config.wave_quality_marks === true
                        onToggled: {
                            const patch = {wave_quality_marks: checked}
                            Theme.applyConfig(patch)
                            const saved = JSON.parse(root.recording.saveUiConfig(JSON.stringify(patch)))
                            if (!saved.ok) root.notify("标记设置仅本次生效 · " + saved.error, "warn")
                        }
                    }
                }
                // 刷新率
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 48; text: "刷新率"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        controlled: true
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
                        onClicked: { timeline.reset(); hostPanel.storeWave() }
                    }
                    PillButton {
                        compact: true; variant: "ghost"
                        text: timeline.marks.length >= 2 ? "清除标尺" : "A/B 标尺"
                        onClicked: {
                            timeline.syncForInput()
                            timeline.marks = timeline.marks.length >= 2 ? [] : [timeline.timeAt(0.25), timeline.timeAt(0.75)]
                        }
                    }
                }
            }
        }
    }
    Label {
        anchors.left: parent.left
        anchors.right: waveDrawer.visible ? waveDrawer.left : parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        wrapMode: Text.WrapAnywhere
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        visible: body.wave && !body.bound.length
        text: (root.live ? "按 Ctrl+K 添加变量，或点击右上角 ⚙ 波形 添加本窗口观测变量" : "就绪 · 点击右上角 连接 ▾ 开始实时采样，或按 Ctrl+K 添加变量")
        color: Theme.muted
    }
}
