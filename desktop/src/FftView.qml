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
    required property Item timeline
    readonly property alias drawer: fftDrawer
    readonly property alias intervalDialog: fft
    function refresh() {
        spectrumPane.refresh()
        liveChart.requestPaint()
    }

    component SpectrumPlot: Canvas {
        id: specCanvas
        required property var projectWindow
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
                const col = projectWindow.lineColors[j%projectWindow.lineColors.length]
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
            projectWindow.spectrumDrawn=true
        }
    }

    Dialog {
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        id: fft
        function polishChart() { chart.ensurePolished() }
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
            projectWindow: view.root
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
                    text: root.waveNames[modelData.id]+(modelData.requested > modelData.count ? "   最近 " : "   ")+modelData.count+" 点   主峰 "+
                        modelData.dominant[0].toPrecision(6)+" Hz   "+modelData.dominant[1].toPrecision(6)+(useDb.checked?" dB":"")+
                        "   峰值频率 (Hz)  "+modelData.peaks.map(p=>Number(p[0].toPrecision(5))).join(" · ")
                    color: fft.paletteLines[index%5]
                    background: Rectangle {color: Theme.headBg}
                }
            }
        }
    }

    readonly property var fftConfig: Object.assign({vars:[],win_secs:2,window_fn:"Hann",
        show_peaks:true,remove_dc:true,db_scale:false,freq_mode:"自动居中",fmin:0,fmax:125},
        body.stateData,hostPanel.fftEdits || {})
    function updateFft(change) {
        hostPanel.fftEdits=Object.assign({},hostPanel.fftEdits || {},change)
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
            const cfg=view.fftConfig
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
            projectWindow: view.root
            Layout.fillWidth: true
            Layout.fillHeight: true
            series: spectrumPane.results
            decibels: view.fftConfig.db_scale
            labelPeaks: view.fftConfig.show_peaks
            rightInset: fftDrawer.visible ? fftDrawer.width : 0
            forceHover: root.auditHoverForced
            mode: ["自动居中","全频段","手动范围"].indexOf(view.fftConfig.freq_mode)
            minimum: view.fftConfig.fmin
            maximum: view.fftConfig.fmax
            hint: body.selected.length ? "需要至少 16 个有效采样点" : "点击频谱配置添加变量"
        }
    }
    property bool fftDrawerOpen: false
    PillButton {
        visible: body.spectrum
        anchors { top: parent.top; right: fftDrawer.left; topMargin: 10; rightMargin: 12 - 13*fftDrawer.drawerProgress }
        z: 20; compact: true; implicitHeight: 28
        text: view.fftDrawerOpen ? "收起 ▸" : "⚙ 频谱"
        onClicked: view.fftDrawerOpen = !view.fftDrawerOpen
    }
    GlassPanel {
        id: fftDrawer
        property real drawerProgress: body.spectrum && view.fftDrawerOpen ? 1 : 0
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
                            if (root.ensureSampledWatch(row, dtype)) return
                            const wn = row.watch_name || row.name
                            if (!body.selected.includes(wn)) view.updateFft({vars: body.selected.concat([wn])})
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
                                onClicked: view.updateFft({vars: body.selected.filter(n => n !== modelData)})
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
                        currentIndex: Math.max(0, model.indexOf(view.fftConfig.freq_mode))
                        onActivated: i => view.updateFft({freq_mode: model[i]})
                    }
                }
                RowLayout {
                    visible: view.fftConfig.freq_mode === "手动范围"
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "频段起止"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedTextField {
                        Layout.preferredWidth: 64
                        text: String(view.fftConfig.fmin)
                        onEditingFinished: { const v = Number(text); if (isFinite(v) && v >= 0 && v < view.fftConfig.fmax) view.updateFft({fmin: v}) }
                    }
                    Label { text: "~"; color: Theme.muted }
                    ThemedTextField {
                        Layout.preferredWidth: 64
                        text: String(view.fftConfig.fmax)
                        onEditingFinished: { const v = Number(text); if (isFinite(v) && v > view.fftConfig.fmin) view.updateFft({fmax: v}) }
                    }
                    Label { text: "Hz"; color: Theme.muted; font.pixelSize: 11 }
                    Item { Layout.fillWidth: true }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "分析窗"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        controlled: true
                        Layout.fillWidth: true; from: 0.2; to: 60; stepSize: 0.5; decimals: 2; suffix: " s"
                        value: Number(view.fftConfig.win_secs || 2)
                        onValueEdited: v => view.updateFft({win_secs: v})
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "窗函数"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: ["Hann", "Hamming", "Blackman", "矩形"]
                        currentIndex: Math.max(0, model.indexOf(view.fftConfig.window_fn))
                        onActivated: i => view.updateFft({window_fn: model[i]})
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "纵轴"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox { text: "对数幅值 (dB)"; checked: view.fftConfig.db_scale; onToggled: view.updateFft({db_scale: checked}) }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "DC"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox { text: "去除直流偏置"; checked: view.fftConfig.remove_dc; onToggled: view.updateFft({remove_dc: checked}) }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    Label { Layout.preferredWidth: 56; text: "峰值"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedCheckBox { text: "标注主频峰值"; checked: view.fftConfig.show_peaks; onToggled: view.updateFft({show_peaks: checked}) }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Item { Layout.fillWidth: true }
                    PillButton {
                        compact: true; variant: "ghost"; text: "重置全频段"
                        onClicked: view.updateFft({freq_mode: "全频段"})
                    }
                    Item { Layout.fillWidth: true }
                }
            }
        }
    }
}
