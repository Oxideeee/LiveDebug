import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Item {
    id: lab
    required property var project
    required property string kind
    required property var initial
    required property string windowId
    readonly property bool pair: kind === "frequency" || kind === "delay"
    readonly property bool filterMode: kind === "filter"
    readonly property bool water: kind === "waterfall"
    readonly property var types: ["low1", "low2", "high", "band", "notch", "butter", "mean", "median", "ema"]
    readonly property var typeLabels: ["一阶低通", "二阶低通", "二阶高通", "带通", "陷波", "Butterworth 低通", "滑动平均", "中值", "EMA"]
    readonly property var defaults: ({
            input: "",
            output: "",
            seconds: 12,
            start: null,
            end: null,
            fs: 0,
            nfft: 4096,
            overlap: 0.5,
            window: "Hann",
            fmin: 0,
            fmax: null,
            coherence: 0.8,
            model: "first_delay",
            method: "correlation",
            openLoop: false,
            maxLag: 0.1,
            stages: []
        })
    property var config: Object.assign({}, defaults, initial.config)
    property var result: null
    property var trials: initial.trials || []
    property int compareIndex: -1
    property string status: ""
    property bool busy: false
    property bool liveMode: false
    property int revision: 0
    property int page: 0
    property var files: ({})
    property string chosenFile: ""
    property var choices: Array.from(new Set([""].concat(project.names, project.analysisSources, project.mathRows.map(r => r.name))))
    readonly property var labels: ({
            segments: "分段",
            df: "间隔 Hz",
            validBins: "有效频点",
            bandwidthHz: "带宽 Hz",
            referenceDb: "基准 dB",
            phaseMarginDeg: "相位裕度 °",
            gainMarginDb: "增益裕度 dB",
            gainCrossHz: "增益交越 Hz",
            phaseCrossHz: "相位交越 Hz",
            gain: "增益",
            fcHz: "特征频率 Hz",
            tau: "时间常数 s",
            wn: "自然频率 rad/s",
            zeta: "阻尼比",
            delay: "纯延迟 s",
            rmseDb: "幅值误差 dB",
            rmsePhaseDeg: "相位误差 °",
            delayMs: "延迟 ms",
            peakCorrelation: "峰值相关",
            confidence: "可信度",
            count: "统计段数",
            jitterMs: "抖动 ms",
            peakToPeakMs: "峰峰值 ms",
            meanMs: "平均 ms",
            minMs: "最小 ms",
            maxMs: "最大 ms",
            p95Ms: "P95 ms",
            rmsBefore: "原交流 RMS",
            rmsAfter: "滤后交流 RMS",
            reductionPct: "交流 RMS 降低 %",
            peakBefore: "原峰值",
            peakAfter: "滤后峰值",
            attenuationDb: "频段衰减 dB"
        })
    readonly property var stats: Object.assign({}, result?.metrics, result?.fit)
    function channels() {
        return [config.input, pair ? config.output : ""].filter(Boolean);
    }
    function snapshot() {
        return {
            config,
            trials
        };
    }
    function openSettings() {
        setup.open();
    }
    function blank() {
        liveMode = false;
        revision++;
        result = null;
        config = Object.assign({}, defaults);
        trials = [];
        compareIndex = -1;
        status = "";
        page = 0;
        plot.reset();
    }
    function restore() {
        liveMode = false;
        revision++;
        result = null;
        config = Object.assign({}, defaults, initial.config);
        trials = initial.trials || [];
        compareIndex = -1;
    }
    function configure(patch) {
        const next = Object.assign({}, config);
        for (const k of Object.keys(defaults))
            if (patch[k] !== undefined)
                next[k] = patch[k];
        if (!Array.isArray(next.stages) || next.stages.length > 12 || next.stages.some(s => !s || !types.includes(s.type)))
            throw Error("最多 12 级，请检查滤波类型");
        if (["seconds", "fs", "fmin", "coherence", "overlap", "maxLag"].some(k => !Number.isFinite(next[k]) || next[k] < 0) || ["start", "end", "fmax"].some(k => next[k] !== null && !Number.isFinite(next[k])) || next.coherence > 1 || next.overlap > 0.9 || next.maxLag <= 0 || (next.fmax !== null && next.fmax <= next.fmin))
            throw Error("请检查时间、频率和阈值");
        if (!(next.seconds > 0) || next.start !== null && next.end !== null && next.start >= next.end)
            throw Error("区间无效");
        if (patch.stages)
            next.stages = next.stages.map(s => Object.assign({
                    n: s.type === "butter" ? 4 : 5,
                    fc: 50,
                    q: s.type === "notch" ? 5 : 0.70710678,
                    gain: 1,
                    enabled: true
                }, s));
        revision++;
        config = next;
        result = null;
        status = "";
        project.markAnalysisDirty();
        if (stageIndex >= next.stages.length)
            stageIndex = 0;
    }
    function change(k, v) {
        const patch = {};
        patch[k] = v;
        configure(patch);
    }
    function run(exporting) {
        if (busy)
            return;
        const q = Object.assign({}, config, {
            kind,
            xi: project.names.indexOf(config.input),
            yi: project.names.indexOf(config.output),
            export: exporting
        });
        if (q.xi < 0 || (pair && q.yi < 0)) {
            status = "请选择已采样的通道";
            return;
        }
        if (q.end === null && !liveMode && project.browsing && project.fraction > 0)
            q.end = project.recording.start() + project.recording.duration() * project.fraction;
        if (q.fmax === null)
            delete q.fmax;
        const seq = revision;
        busy = true;
        const err = project.recording.analyzeLab(JSON.stringify(q), raw => {
            busy = false;
            if (seq !== revision)
                return;
            const data = JSON.parse(raw);
            if (!data.ok) {
                status = data.error;
                result = null;
                return;
            }
            status = "";
            result = data;
            if (exporting) {
                files = data.files;
                fileMenu.popup();
            }
        });
        if (err) {
            busy = false;
            status = err;
        }
    }
    function publish(name) {
        if (result && Math.abs(result.fs / result.sourceHz - 1) > 0.01)
            throw Error("发布 F(x) 前请恢复源采样率");
        if (!result?.expr || !name)
            throw Error("请先分析并填写输出名称");
        return project.publishFilter(config.input, name, result.expr);
    }
    function addStage(type) {
        const s = {
            type,
            fc: 50,
            q: type === "notch" ? 5 : 0.70710678,
            n: type === "butter" ? 4 : 5,
            gain: 1,
            enabled: true
        };
        change("stages", config.stages.concat([s]));
        stageIndex = config.stages.length - 1;
        debounce.restart();
    }
    property int stageIndex: 0
    readonly property var selected: config.stages[stageIndex]
    function stageChange(key, v) {
        const list = config.stages.slice();
        const s = Object.assign({}, selected);
        s[key] = v;
        list[stageIndex] = s;
        change("stages", list);
        debounce.restart();
    }
    function move(i, by) {
        const list = config.stages.slice();
        const s = list.splice(i, 1)[0];
        if (by === 2)
            list.splice(i, 0, s, Object.assign({}, s));
        else if (by !== 0)
            list.splice(i + by, 0, s);
        change("stages", list);
        stageIndex = Math.max(0, Math.min(list.length - 1, i + (by === 2 ? 1 : by)));
        debounce.restart();
    }
    function graphs() {
        const r = result;
        if (!r)
            return [];
        const layer = (title, rows, cols, unit = "Hz", valid = false, bars = false) => ({
                    title,
                    rows,
                    cols,
                    unit,
                    valid,
                    bars
                });
        if (water)
            return [layer("频率 Hz  ·  时间 s   白点为峰频", r.frequencies.map(v => [v]), [])];
        if (kind === "delay") {
            if (page === 1)
                return [layer("延迟趋势 ms", r.trend, [1], "s"), layer("分布 · 次", r.histogram, [1], "ms", false, true)];
            return [layer("输入 / 反馈 / 补偿反馈  ·  s", r.points, [1, 2, 3], "s"), layer("互相关  ·  ms", r.correlation, [1], "ms")];
        }
        if (filterMode) {
            if (page === 0)
                return [layer("原始 / 滤后  ·  s", r.points, [1, 2], "s")];
            if (page === 1)
                return [layer("原始 / 滤后  ·  dB", r.fft.filter(p => p[0] > 0), [1, 2])];
            return [layer("幅值 dB", r.theory, [1]), layer("相位 °", r.theory, [2]), layer("群延迟 ms", r.theory, [3])];
        }
        const old = trials[compareIndex]?.points;
        const points = old ? r.points.map(p => p.slice(0, 6).concat([null, null])) : r.points;
        if (old) {
            let j = 0;
            for (const p of points) {
                while (j < old.length - 1 && old[j][0] < p[0])
                    j++;
                if (p[0] >= old[0][0] && p[0] <= old[old.length - 1][0]) {
                    p[6] = old[j][1];
                    p[7] = old[j][2];
                }
            }
        }
        return [layer("幅值 dB · " + (old ? "对照" : "拟合"), points, [1, 6], "Hz", true), layer("相位 °", points, [2, 7], "Hz", true), page ? layer("群延迟 s", points, [5], "Hz", true) : layer("相干性 · 灰色无效", points, [3], "Hz", true)];
    }
    Timer {
        id: debounce
        interval: 140
        onTriggered: if (lab.busy)
            restart()
        else
            lab.run(false)
    }
    Timer {
        running: lab.liveMode && lab.visible && project.connected
        repeat: true
        interval: 100
        onTriggered: if (!lab.busy)
            lab.run(false)
    }
    Connections {
        target: lab.project
        function onConnectedChanged() {
            lab.liveMode = false;
            lab.revision++;
            lab.result = null;
        }
        function onChannelEpochChanged() {
            lab.revision++;
            lab.result = null;
        }
    }
    component Btn: PillButton {
        compact: true
    }
    component Txt: Text {
        color: Theme.fg
        font.pixelSize: 12
        elide: Text.ElideRight
    }
    component Pick: ThemedComboBox {
        Layout.fillWidth: true
    }
    ColumnLayout {
        anchors.fill: parent
        RowLayout {
            Layout.fillWidth: true
            Item {
                Layout.preferredWidth: lab.width > 830 ? 155 : 0
            }
            Txt {
                text: "输入"
            }
            Pick {
                model: lab.choices
                currentIndex: model.indexOf(lab.config.input)
                onCommitted: v => lab.change("input", v)
            }
            Txt {
                text: "反馈"
                visible: lab.pair
            }
            Pick {
                visible: lab.pair
                model: lab.choices
                currentIndex: model.indexOf(lab.config.output)
                onCommitted: v => lab.change("output", v)
            }
            Btn {
                text: "设置"
                onClicked: setup.open()
            }
            Btn {
                text: lab.liveMode ? "停止" : "滚动"
                variant: lab.liveMode ? "ok" : "tonal"
                enabled: project.connected
                onClicked: {
                    if (!lab.liveMode)
                        lab.configure({
                            start: null,
                            end: null
                        });
                    lab.liveMode = !lab.liveMode;
                }
            }
            Btn {
                text: "分析"
                enabled: !lab.busy
                variant: "primary"
                onClicked: lab.run(false)
            }
            Btn {
                id: side
                text: "面板"
                checkable: true
                checked: true
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Txt {
                Layout.fillWidth: true
                color: lab.status ? Theme.warn : Theme.muted
                text: lab.status || (lab.result ? plot.fmt(lab.result.fs) + " Hz   ·   " + lab.result.samples + " 点   ·   " + plot.fmt(lab.result.start) + " – " + plot.fmt(lab.result.end) + " s" : lab.busy ? "计算中…" : "拖入变量，选择通道并分析")
            }
            ThemedComboBox {
                visible: !lab.water
                Layout.preferredWidth: 132
                model: lab.filterMode ? ["时域", "FFT", "理论响应"] : lab.kind === "delay" ? ["波形与互相关", "趋势与分布"] : ["相干性", "群延迟"]
                onActivated: i => {
                    lab.page = i;
                    plot.reset();
                }
            }
            Btn {
                id: logBtn
                visible: lab.kind !== "delay" && (!lab.filterMode || lab.page > 0)
                text: "对数"
                checkable: true
                checked: lab.kind === "frequency"
                variant: checked ? "primary" : "ghost"
            }
            Btn {
                text: "复位视图"
                onClicked: plot.reset()
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            LabPlot {
                id: plot
                Layout.fillWidth: true
                Layout.fillHeight: true
                result: lab.result
                graphs: lab.graphs()
                heat: lab.water
                logAxis: logBtn.visible && logBtn.checked
                onLocate: t => {
                    lab.liveMode = false;
                    project.seekTime(t);
                }
                Txt {
                    anchors.centerIn: parent
                    color: Theme.muted
                    visible: !lab.result || (lab.filterMode && lab.page === 2 && !lab.result.theory?.length)
                    text: lab.result ? "中值滤波为非线性，无固定频率响应" : lab.pair ? "左半区拖入输入，右半区拖入反馈" : "拖入输入变量"
                }
            }
            ScrollView {
                visible: side.checked
                Layout.preferredWidth: Math.min(282, lab.width * 0.48)
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: parent.width - 10
                    spacing: 7
                    ColumnLayout {
                        visible: lab.filterMode
                        Layout.fillWidth: true
                        RowLayout {
                            Pick {
                                id: stageType
                                model: lab.typeLabels
                            }
                            Btn {
                                text: "＋"
                                enabled: lab.config.stages.length < 12
                                onClicked: lab.addStage(lab.types[stageType.currentIndex])
                            }
                        }
                        Repeater {
                            model: lab.config.stages
                            RowLayout {
                                required property int index
                                required property var modelData
                                ThemedCheckBox {
                                    checked: modelData.enabled !== false
                                    onClicked: {
                                        lab.stageIndex = index;
                                        lab.stageChange("enabled", checked);
                                    }
                                }
                                Btn {
                                    text: lab.typeLabels[lab.types.indexOf(modelData.type)]
                                    variant: index === lab.stageIndex ? "primary" : "ghost"
                                    Layout.fillWidth: true
                                    onClicked: lab.stageIndex = index
                                }
                                Btn {
                                    text: "↑"
                                    enabled: index > 0
                                    onClicked: lab.move(index, -1)
                                }
                                Btn {
                                    text: "↓"
                                    enabled: index < lab.config.stages.length - 1
                                    onClicked: lab.move(index, 1)
                                }
                            }
                        }
                        ColumnLayout {
                            visible: !!lab.selected
                            Layout.fillWidth: true
                            RowLayout {
                                Btn {
                                    text: "复制"
                                    enabled: lab.config.stages.length < 12
                                    onClicked: lab.move(lab.stageIndex, 2)
                                }
                                Btn {
                                    text: "移除"
                                    onClicked: lab.move(lab.stageIndex, 0)
                                }
                            }
                            Repeater {
                                model: ["fc", "q", "gain", "n"]
                                RowLayout {
                                    required property string modelData
                                    readonly property string key: modelData
                                    readonly property string type: lab.selected?.type || ""
                                    visible: key === "gain" || (key === "n" ? ["mean", "median", "butter"].includes(type) : key === "q" ? ["notch", "low2", "high", "band"].includes(type) : !["mean", "median"].includes(type))
                                    Txt {
                                        Layout.preferredWidth: 90
                                        text: ({
                                                fc: "频率 Hz",
                                                q: "Q",
                                                gain: "增益",
                                                n: "阶数 / 长度"
                                            })[parent.key]
                                    }
                                    ThemedTextField {
                                        Layout.fillWidth: true
                                        text: String(lab.selected?.[parent.key] ?? "")
                                        onEditingFinished: if (lab.selected && Number(text) > 0 && Number(text) !== lab.selected[parent.key])
                                            lab.stageChange(parent.key, Number(text))
                                    }
                                }
                            }
                            ThemedSlider {
                                visible: !["mean", "median"].includes(lab.selected?.type)
                                Layout.fillWidth: true
                                from: 0.1
                                to: Math.max(1, (lab.config.fs || lab.result?.fs || project.recording.rate() || 2000) * 0.49)
                                value: lab.selected?.fc || 1
                                onMoved: lab.stageChange("fc", +value.toFixed(2))
                            }
                            RowLayout {
                                visible: ["notch", "band"].includes(lab.selected?.type)
                                Txt {
                                    text: "带宽约 Hz"
                                    Layout.preferredWidth: 90
                                }
                                ThemedTextField {
                                    Layout.fillWidth: true
                                    text: plot.fmt(lab.selected?.fc / lab.selected?.q)
                                    onEditingFinished: if (+text > 0 && lab.selected)
                                        lab.stageChange("q", lab.selected.fc / +text)
                                }
                            }
                        }
                        ThemedTextField {
                            id: outputName
                            Layout.fillWidth: true
                            placeholderText: "F(x) 输出名称"
                        }
                        RowLayout {
                            Btn {
                                text: "创建 F(x)"
                                enabled: !!lab.result?.expr
                                onClicked: {
                                    try {
                                        lab.publish(outputName.text);
                                        lab.status = "已创建 " + outputName.text;
                                    } catch (e) {
                                        lab.status = String(e);
                                    }
                                }
                            }
                            Btn {
                                text: "导出"
                                enabled: !lab.busy
                                onClicked: lab.run(true)
                            }
                        }
                    }
                    Txt {
                        visible: lab.result?.metrics?.ambiguous === true
                        text: "多个相关峰，延迟存在歧义"
                        color: Theme.warn
                    }
                    Txt {
                        visible: lab.kind === "frequency" && lab.result?.metrics?.validBins === 0
                        text: "无可信频段，请检查输入激励"
                        color: Theme.warn
                    }
                    Repeater {
                        model: Object.keys(lab.stats).filter(k => lab.labels[k] && lab.stats[k] !== null)
                        RowLayout {
                            required property string modelData
                            Txt {
                                Layout.fillWidth: true
                                text: lab.labels[parent.modelData] || ""
                                color: Theme.muted
                            }
                            Txt {
                                text: plot.fmt(lab.stats[parent.modelData])
                                color: Theme.primary
                            }
                        }
                    }
                    RowLayout {
                        visible: lab.kind === "frequency"
                        Btn {
                            text: "保存对照"
                            enabled: !!lab.result && lab.trials.length < 8
                            onClicked: {
                                lab.trials = lab.trials.concat([
                                    {
                                        name: lab.config.input + " → " + lab.config.output + " №" + (lab.trials.length + 1),
                                        points: lab.result.points,
                                        metrics: lab.result.metrics
                                    }
                                ]);
                                project.markAnalysisDirty();
                            }
                        }
                        Btn {
                            text: "清空对照"
                            enabled: !!lab.trials.length
                            onClicked: {
                                lab.compareIndex = -1;
                                lab.trials = [];
                                project.markAnalysisDirty();
                            }
                        }
                    }
                    Pick {
                        visible: lab.kind === "frequency"
                        model: ["拟合曲线"].concat(lab.trials.map(t => t.name))
                        currentIndex: lab.compareIndex + 1
                        onActivated: i => lab.compareIndex = i - 1
                    }
                    Btn {
                        visible: lab.water || lab.kind === "frequency"
                        text: "陷波设计 · " + plot.fmt(plot.frequency) + " Hz"
                        enabled: plot.frequency > 0
                        onClicked: project.openNotch(lab.pair ? lab.config.output : lab.config.input, plot.frequency)
                    }
                    Repeater {
                        model: lab.result?.peaks?.slice(0, 10) || []
                        Btn {
                            required property var modelData
                            readonly property real hz: lab.water ? modelData[1] : modelData.hz
                            Layout.fillWidth: true
                            text: (lab.water ? plot.fmt(modelData[0]) + " s  ·  " : "") + plot.fmt(hz) + " Hz    " + plot.fmt(lab.water ? modelData[2] : modelData.db) + " dB"
                            enabled: hz > 0
                            onClicked: project.openNotch(lab.pair ? lab.config.output : lab.config.input, hz)
                        }
                    }
                }
            }
        }
        Txt {
            Layout.fillWidth: true
            color: Theme.muted
            text: plot.readout || "滚轮缩放 · 拖动平移 · 点击标尺 A/B · 右键复位"
        }
    }
    Popup {
        id: setup
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        focus: true
        width: Math.min(430, parent.width - 24)
        height: Math.min(580, parent.height - 24)
        background: GlassPanel {
            underlay: true
        }
        enter: PopupMotion {}
        exit: PopupMotion {
            closing: true
        }
        property var draft: ({})
        onAboutToShow: {
            draft = Object.assign({}, lab.config);
            warning.text = "";
        }
        contentItem: ColumnLayout {
            Txt {
                text: "分析设置 · 时间按采样时钟"
                font.bold: true
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth
                Column {
                    spacing: 7
                    Repeater {
                        model: setup.visible ? ["seconds", "start", "end", "fs", "nfft", "overlap", "fmin", "fmax", "coherence", "maxLag"] : []
                        Row {
                            required property int index
                            required property string modelData
                            readonly property string key: modelData
                            visible: index < 4 || index === 9 && lab.kind === "delay" || index === 8 && lab.kind === "frequency" || index >= 4 && index < 8 && lab.kind !== "delay" && !(lab.filterMode && index === 5)
                            Txt {
                                width: 182
                                anchors.verticalCenter: parent.verticalCenter
                                text: ["滚动时长 s", "起点 s · 可留空", "终点 s · 可留空", "采样 Hz · 0 自动", "FFT 点数", "重叠比例", "频段下限 Hz", "频段上限 Hz", "相干性阈值", "最大延迟 s"][parent.index]
                            }
                            ThemedTextField {
                                width: 180
                                visible: parent.key !== "nfft"
                                text: String(setup.draft[parent.key] ?? "")
                                onTextEdited: setup.draft[parent.key] = text.trim() ? Number(text) : null
                            }
                            ThemedComboBox {
                                width: 180
                                visible: parent.key === "nfft"
                                model: ["256", "512", "1024", "2048", "4096", "8192", "16384", "32768", "65536"]
                                currentIndex: model.indexOf(String(setup.draft.nfft))
                                onCommitted: v => setup.draft.nfft = +v
                            }
                        }
                    }
                    ThemedComboBox {
                        width: 362
                        visible: lab.kind === "frequency" || lab.water
                        model: ["Hann", "Hamming", "Blackman", "矩形"]
                        currentIndex: model.indexOf(setup.draft.window)
                        onCommitted: v => setup.draft.window = v
                    }
                    ThemedComboBox {
                        width: 362
                        visible: lab.kind === "frequency"
                        model: ["一阶", "一阶 + 延迟", "二阶", "二阶 + 延迟"]
                        property var keys: ["first", "first_delay", "second", "second_delay"]
                        currentIndex: keys.indexOf(setup.draft.model)
                        onActivated: i => setup.draft.model = keys[i]
                    }
                    ThemedComboBox {
                        width: 362
                        visible: lab.kind === "delay"
                        model: ["归一化互相关", "边沿匹配", "频域相位拟合"]
                        property var keys: ["correlation", "edge", "phase"]
                        currentIndex: keys.indexOf(setup.draft.method)
                        onActivated: i => setup.draft.method = keys[i]
                    }
                    ThemedCheckBox {
                        visible: lab.kind === "frequency"
                        text: "已确认开环数据，计算裕度"
                        checked: !!setup.draft.openLoop
                        onClicked: setup.draft.openLoop = checked
                    }
                }
            }
            Txt {
                id: warning
                color: Theme.warn
            }
            RowLayout {
                Btn {
                    text: "取消"
                    onClicked: setup.close()
                }
                Btn {
                    text: "应用"
                    variant: "primary"
                    onClicked: {
                        try {
                            lab.configure(setup.draft);
                            setup.close();
                            lab.run(false);
                        } catch (e) {
                            warning.text = String(e);
                        }
                    }
                }
            }
        }
    }
    ThemedMenu {
        id: fileMenu
        Instantiator {
            model: Object.keys(lab.files)
            delegate: ThemedMenuItem {
                required property string modelData
                text: modelData
                onTriggered: {
                    lab.chosenFile = modelData;
                    save.open();
                }
            }
            onObjectAdded: (i, o) => fileMenu.insertItem(i, o)
            onObjectRemoved: (i, o) => fileMenu.removeItem(o)
        }
    }
    ThemedFileDialog {
        id: save
        backend: project.recording
        title: "导出 " + lab.chosenFile
        saveMode: true
        defaultName: lab.chosenFile
        defaultSuffix: lab.chosenFile.split(".").pop()
        onFileAccepted: p => lab.status = project.recording.saveTextFile(p, lab.files[lab.chosenFile])
    }
}
