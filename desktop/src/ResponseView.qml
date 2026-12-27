import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Item {
    id: view
    required property var project
    required property var initial
    readonly property var backend: project.recording
    readonly property var defaults: ({
            target: "",
            feedback: "",
            output: "",
            threshold: 5,
            pre: 0.5,
            post: 3,
            hold: 0.2,
            band: 0.02,
            period: 0,
            limit: 0,
            group: 0
        })
    property var config: Object.assign({}, defaults, initial.config)
    property var experiments: initial.experiments || []
    property int chosen: experiments[0]?.id || 0
    property int baseId: initial.baseId || 0
    property bool armed: false
    property real since: 0
    property string status: ""
    readonly property var selected: experiments.find(e => e.id === chosen)
    readonly property var reference: experiments.find(e => e.id === baseId)
    readonly property var labels: ({
            delay: "延迟 s",
            rise: "上升 s",
            peakTime: "峰值 s",
            overshoot: "超调 %",
            settling: "调节 s",
            error: "尾段误差",
            rmse: "RMSE",
            iae: "IAE",
            saturation: "饱和 %"
        })
    ExperimentDiff { id: diffEngine }
    function reportFor(e,b,summaryOnly) {
        return Object.assign(diffEngine.comparePair(e,b,labels,summaryOnly), {
            currentLabel:e.label, baselineLabel:b.label, currentMetrics:e.metrics,
            baselineMetrics:b.metrics, deltaPercent:delta(e,b),
            columns:["seconds_or_Hz","current","baseline","difference"]
        });
    }
    readonly property var report: comparison.visible && selected && reference ? reportFor(selected,reference) : null
    function restore() {
        armed = false;
        config = Object.assign({}, defaults, initial.config);
        experiments = initial.experiments || [];
        chosen = experiments[0]?.id || 0;
        baseId = initial.baseId || 0;
        status = "";
    }
    function channels() {
        return [config.target, config.feedback, config.output].filter(Boolean);
    }
    function snapshot() {
        return {
            config,
            experiments,
            baseId
        };
    }
    function changed() {
        project.markAnalysisDirty();
    }
    function fmt(v) {
        return Number.isFinite(v) ? String(+v.toPrecision(4)) : "—";
    }
    function delta(e, b) {
        const diff = {};
        for (const k of Object.keys(labels)) {
            const x = e.metrics?.[k], y = b?.metrics?.[k];
            diff[k] = Number.isFinite(x) && Number.isFinite(y) && y !== 0 ? 100 * (x - y) / Math.abs(y) : null;
        }
        return diff;
    }
    function configure(patch) {
        const c = Object.assign({}, config, patch);
        for (const k of Object.keys(c)) {
            if (!(k in defaults) || typeof c[k] !== typeof defaults[k] || (typeof c[k] === "number" && (!Number.isFinite(c[k]) || c[k] < 0)))
                throw Error("无效配置 " + k);
        }
        if (c.group && !project.tuningGroups.some(g => g.number === c.group))
            throw Error("找不到调参胶囊");
        if (!c.target || !c.feedback || c.target === c.feedback || !c.post || !c.band || c.band >= 1 || c.hold > c.post || c.pre + c.post > 120)
            throw Error("请选择不同通道，检查时间窗和误差带");
        armed = false;
        config = c;
        status = "";
        changed();
    }
    function arm(on) {
        if (on && (!project.connected || channels().length < 2 || channels().some(n => !project.names.includes(n))))
            throw Error("请先连接并配置采样通道");
        since = backend.start() + backend.duration();
        armed = on;
    }
    function capture(auto, trigger) {
        const req = Object.assign({}, config, {
            target: project.names.indexOf(config.target),
            feedback: project.names.indexOf(config.feedback),
            output: project.names.indexOf(config.output)
        });
        if (req.target < 0 || req.feedback < 0 || (config.output && req.output < 0))
            throw Error("请先配置有效采样通道");
        if (auto) {
            req.after = since;
            req.scan = true;
        }
        if (Number.isFinite(trigger))
            req.trigger = trigger;
        const e = JSON.parse(backend.response(JSON.stringify(req)));
        if (!e.ok)
            throw Error(e.error);
        if (auto && (e.trigger < since || (!e.complete && !e.truncated)))
            return;
        if (auto)
            since = e.trigger + 0.000001;
        e.id = 1 + Math.max(0, ...experiments.map(x => x.id));
        e.label = "实验 " + e.id;
        e.config = config;
        e.note = "";
        e.shown = true;
        e.offset = 0;
        e.pinned = false;
        e.params = {};
        const group = project.tuningGroups.find(g => g.number === config.group);
        const f = (e.trigger - backend.start()) / backend.duration();
        if (group && f >= 0 && f <= 1)
            for (const row of group.rows) {
                const i = project.names.indexOf(row.name);
                const value = i >= 0 ? backend.at(i, f) : NaN;
                e.params[row.name] = {
                    dtype: row.dtype,
                    value: Number.isFinite(value) ? value : null,
                    state: Number.isFinite(value) ? "采样" : "未确认"
                };
            }
        let count = 0;
        // Automatic captures replace the previous live trace. Keep explicitly
        // selected comparisons and the baseline visible.
        const older = auto ? experiments.map(x => x.autoTrace && x.id !== baseId
            ? Object.assign({}, x, {shown:false,autoTrace:false}) : x) : experiments;
        e.autoTrace = auto;
        experiments = [e].concat(older).filter(x => x.pinned || ++count <= 50);
        chosen = e.id;
        if (!reference)
            baseId = 0;
        status = "";
        changed();
        return e;
    }
    function edit(id, patch) {
        if (patch.shown !== undefined) patch.autoTrace = false;
        let count = 0;
        experiments = experiments.map(e => e.id === id ? Object.assign({}, e, patch) : e).filter(e => e.pinned || ++count <= 50);
        if (!reference)
            baseId = 0;
        changed();
    }
    function command(cmd, a) {
        if (cmd === "ld_manage_response") {
            if (a.config)
                configure(a.config);
            if (a.action === "start" || a.action === "stop")
                arm(a.action === "start");
            return {
                ok: true,
                config,
                armed,
                status,
                window: windowId
            };
        }
        if (cmd === "ld_analyze_response")
            return capture(false, a.trigger);
        const b = experiments.find(e => e.id === (a.baseline || baseId));
        if (cmd === "ld_compare_experiments" && !b)
            throw Error("请选择基准实验");
        if (cmd === "ld_manage_experiments" && a.action && a.action !== "list") {
            const e = experiments.find(x => x.id === a.id);
            if (!e)
                throw Error("找不到实验");
            if (a.action === "get")
                return e;
            if (a.action === "delete") {
                experiments = experiments.filter(x => x !== e);
                if (chosen === a.id)
                    chosen = experiments[0]?.id || 0;
                if (baseId === a.id)
                    baseId = 0;
                changed();
            } else if (a.action === "load") {
                const group = project.tuningGroups.find(g => g.number === e.config.group);
                if (!group || !Object.keys(e.params).length)
                    throw Error("没有关联参数");
                group.load(e.params);
            } else if (a.action === "edit") {
                const patch = {};
                for (const k of ["label", "note", "offset", "shown", "pinned"])
                    if (typeof a[k] === typeof e[k])
                        patch[k] = a[k];
                edit(e.id, patch);
            } else
                throw Error("未知实验操作");
        }
        return {
            ok: true,
            experiments: experiments.filter(e => !a.ids || a.ids.includes(e.id)).map(e => Object.assign({}, e, {
                    points: undefined,
                    deltaPercent: delta(e, b),
                    comparison: cmd === "ld_compare_experiments" ? reportFor(e,b,a.ids?.length !== 1) : undefined
                }))
        };
    }
    required property string windowId
    function attempt(fn) {
        try {
            status = "";
            fn();
        } catch (err) {
            status = String(err);
        }
    }
    Timer {
        running: view.armed
        interval: 200
        repeat: true
        onTriggered: {
            if (!project.connected || backend.start() + backend.duration() < view.since - 0.01)
                view.armed = false;
            else {
                for (let i = 0; i < 4; i++) {
                    try {
                        if (!view.capture(true))
                            break;
                    } catch (err) {
                        const reason = String(err);
                        view.status = reason.includes("未检测到") || reason.includes("样本不足") ? "等待阶跃" : reason;
                        break;
                    }
                }
            }
        }
    }
    component Caption: Text {
        color: Theme.fg
        font.pixelSize: 12
        elide: Text.ElideRight
    }
    component Btn: PillButton {
        compact: true
    }
    ColumnLayout {
        anchors.fill: parent
        Flickable {
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            clip: true
            contentWidth: tools.width
            contentHeight: height
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.horizontal: ScrollBar {}
            RowLayout {
                id: tools
                width: Math.max(implicitWidth, view.width)
                Item {
                    Layout.preferredWidth: view.width > 850 ? 155 : 0
                }
                Btn {
                    text: "通道与评测"
                    onClicked: settings.open()
                }
                Btn {
                    text: view.armed ? "停止捕获" : "自动捕获"
                    variant: view.armed ? "ok" : "tonal"
                    onClicked: view.attempt(() => view.arm(!view.armed))
                }
                Btn {
                    text: "截取"
                    onClicked: view.attempt(() => view.capture(false, project.browsing ? backend.start() + project.fraction * backend.duration() : undefined))
                }
                Caption {
                    Layout.fillWidth: true
                    text: view.status || view.channels().join("  →  ")
                    Layout.minimumWidth: 0
                    color: view.status ? Theme.warn : Theme.muted
                }
                Btn {
                    id: norm
                    text: "归一化"
                    checkable: true
                    variant: checked ? "primary" : "ghost"
                }
                Btn {
                    id: marks
                    text: "标注"
                    checkable: true
                    checked: true
                    variant: checked ? "primary" : "ghost"
                }
                Btn {
                    id: details
                    text: "指标"
                    checkable: true
                    checked: true
                }
                Btn {
                    id: history
                    text: "记录"
                    checkable: true
                    checked: true
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            ExperimentPlot {
                id: plot
                Layout.fillWidth: true
                Layout.fillHeight: true
                rows: view.experiments
                selected: view.selected
                normalized: norm.checked
                annotations: marks.checked
            }
            ScrollView {
                visible: details.checked && view.width > 590
                Layout.preferredWidth: 210
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth
                Column {
                    width: parent.width
                    spacing: 7
                    Caption {
                        text: view.selected?.label || "等待实验"
                        color: Theme.primary
                        font.bold: true
                    }
                    Caption {
                        visible: !!view.selected?.plotHz
                        text: visible ? "源 " + Math.round(view.selected.sourceHz) + " Hz  ·  曲线 " + Math.round(view.selected.plotHz) + " Hz" : ""
                        color: Theme.muted
                    }
                    Caption {
                        text: !view.selected ? "" : (view.selected.gaps ? "有丢帧  " : "") + (view.selected.truncated ? "已截断  " : !view.selected.complete ? "后窗不足  " : view.selected.archived ? "压缩历史  " : "") + (view.selected.settled ? "已稳定" : "未稳定")
                        color: Theme.warn
                    }
                    Repeater {
                        model: Object.keys(view.labels)
                        Row {
                            required property string modelData
                            Caption {
                                width: 68
                                text: parent.modelData === "error" && view.selected?.settled ? "稳态误差" : view.labels[parent.modelData]
                                color: Theme.muted
                            }
                            Caption {
                                width: 65
                                text: view.fmt(view.selected?.metrics[modelData])
                            }
                            Caption {
                                width: 65
                                color: Theme.primary
                                text: view.reference && view.selected ? view.fmt(view.delta(view.selected, view.reference)[parent.modelData]) + "%" : ""
                            }
                        }
                    }
                    Repeater {
                        model: Object.keys(view.selected?.params || {})
                        Caption {
                            required property string modelData
                            width: 195
                            text: modelData + "  " + view.fmt(view.selected?.params[modelData]?.value) + " · " + (view.selected?.params[modelData]?.state || "")
                        }
                    }
                }
            }
        }
        Rectangle {
            visible: history.checked
            Layout.fillWidth: true
            implicitHeight: 5
            color: Theme.glassBorder
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.SplitVCursor
                property real start
                onPressed: m => start = mapToItem(view, 0, m.y).y + table.size
                onPositionChanged: m => {
                    if (pressed)
                        table.size = Math.max(72, Math.min(view.height * 0.55, start - mapToItem(view, 0, m.y).y));
                }
            }
        }
        RowLayout {
            visible: history.checked
            Caption {
                Layout.fillWidth: true
                text: "实验     目标变化  ·  上升 s / 超调 % / 调节 s / 尾差     " + (view.reference ? "基准 " + view.reference.label : "")
            }
            Btn {
                text: "基准"
                enabled: !!view.selected
                onClicked: {
                    view.baseId = view.chosen;
                    view.changed();
                }
            }
            Btn {
                text: "差分报告"
                enabled: !!view.selected && !!view.reference && view.chosen !== view.baseId
                onClicked: comparison.open()
            }
            Btn {
                text: "编辑"
                enabled: !!view.selected
                onClicked: editor.open()
            }
            Btn {
                text: "载入参数"
                enabled: !!view.selected
                onClicked: view.attempt(() => view.command("ld_manage_experiments", {
                        action: "load",
                        id: view.chosen
                    }))
            }
            Btn {
                text: "导出"
                enabled: !!view.selected
                onClicked: save.open()
            }
        }
        ListView {
            id: table
            property real size: 125
            Layout.preferredHeight: Math.min(size, view.height * 0.55)
            Layout.fillWidth: true
            visible: history.checked
            clip: true
            model: view.experiments
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                width: table.width
                height: 32
                radius: 8
                color: view.chosen === modelData.id ? Theme.hover : "transparent"
                RowLayout {
                    anchors.fill: parent
                    ThemedCheckBox {
                        checked: modelData.shown
                        onClicked: view.edit(modelData.id, {
                            shown: checked
                        })
                    }
                    Rectangle {
                        width: 8
                        height: 8
                        radius: 4
                        color: plot.colorAt(index)
                    }
                    Btn {
                        Layout.fillWidth: true
                        variant: "ghost"
                        text: (modelData.pinned ? "★ " : "") + modelData.label + "   " + view.fmt(modelData.from) + " → " + view.fmt(modelData.to) + "     " + ["rise", "overshoot", "settling", "error"].map(k => view.fmt(modelData.metrics[k])).join("    /    ") + "    " + Object.keys(modelData.params).map(n => n + "=" + view.fmt(modelData.params[n].value)).join("  ") + "    " + modelData.note
                        onClicked: {
                            view.chosen = modelData.id;
                            if (!modelData.shown) view.edit(modelData.id, {shown:true});
                        }
                    }
                    Btn {
                        text: modelData.pinned ? "取消固定" : "固定"
                        onClicked: view.edit(modelData.id, {
                            pinned: !modelData.pinned
                        })
                    }
                }
            }
        }
    }
    ThemedFileDialog {
        id: save
        backend: view.backend
        title: "导出实验"
        saveMode: true
        defaultSuffix: "json"
        filterItems: [
            {
                label: "实验与曲线 (*.json)",
                exts: "json"
            }
        ]
        onFileAccepted: p => view.status = view.backend.saveTextFile(p, JSON.stringify(view.selected, null, 2))
    }
    component Sheet: Popup {
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        focus: true
        background: GlassPanel {
            underlay: true
        }
        enter: PopupMotion {}
        exit: PopupMotion {
            closing: true
        }
    }
    Sheet {
        id: comparison
        objectName: "experimentComparison"
        width: Math.min(view.width,1000)
        height: Math.min(view.height,740)
        contentItem: ColumnLayout {
            RowLayout {
                Caption {
                    Layout.fillWidth: true
                    text: (view.selected?.label || "") + " − 基准 " + (view.reference?.label || "") + " · 触发对齐，忽略显示偏移"
                }
                Btn {
                    text: "导出报告"
                    enabled: !!view.report
                    onClicked: reportSave.open()
                }
                Btn { text: "关闭"; onClicked: comparison.close() }
            }
            RowLayout {
                Repeater {
                    model: ["反馈波形","FFT 幅值","频响 dB","相位 °"]
                    Btn {
                        required property int index
                        required property string modelData
                        text: modelData
                        variant: chart.mode === index ? "tonal" : "ghost"
                        onClicked: chart.mode=index
                    }
                }
            }
            LabPlot {
                id: chart
                property int mode: 0
                readonly property var samples: view.report?.[["waveform","fft","gain","phase"][mode]] || []
                Layout.fillWidth: true
                Layout.fillHeight: true
                result: view.report
                heat: false
                logAxis: false
                graphs: samples.length ? [{rows:samples,cols:[1,2,3],unit:mode ? "Hz":"s",
                    title:"当前 / 基准 / 差值 · " + (mode ? "Hz":"s")}] : []
                onSamplesChanged: reset()
            }
            Caption { Layout.fillWidth: true; text: chart.readout || "历史曲线重采样 · 频响为反馈与目标 FFT 比值估算" }
            Caption {
                Layout.fillWidth: true
                color: Theme.warn
                text: view.report ? ["waveform","spectrum","response"].map(k=>view.report.missing[k]).filter(Boolean).filter((x,i,a)=>a.indexOf(x)===i).join(" · ") : ""
                visible: !!text
            }
            ListView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(185,comparison.height*0.32)
                clip: true
                model: view.report ? Object.keys(view.labels) : []
                ScrollBar.vertical: ScrollBar {}
                delegate: Caption {
                    required property string modelData
                    readonly property var r: view.report
                    width: ListView.view.width
                    height: 20
                    text: r ? view.labels[modelData]+"    "+view.fmt(r.currentMetrics?.[modelData])+" − "+view.fmt(r.baselineMetrics?.[modelData])+"    Δ "+view.fmt(r.delta[modelData])+"    "+(r.missing[modelData] || view.fmt(r.deltaPercent[modelData])+"%") : ""
                }
            }
        }
    }
    ThemedFileDialog {
        id: reportSave
        backend: view.backend
        title: "导出基准差分报告"
        saveMode: true
        defaultSuffix: "json"
        filterItems: [{label:"差分报告 (*.json)",exts:"json"}]
        onFileAccepted: p => view.status = view.backend.saveTextFile(p,JSON.stringify(view.report,null,2))
    }
    Sheet {
        id: editor
        onAboutToShow: {
            labelField.text = view.selected.label;
            noteField.text = view.selected.note;
            offsetField.text = view.selected.offset;
        }
        contentItem: ColumnLayout {
            Caption {
                text: "实验名称 · 备注 · 时间偏移 (s)"
            }
            ThemedTextField {
                id: labelField
                Layout.fillWidth: true
            }
            ThemedTextField {
                id: noteField
                Layout.fillWidth: true
                placeholderText: "备注"
            }
            ThemedTextField {
                id: offsetField
                Layout.fillWidth: true
            }
            RowLayout {
                Btn {
                    text: "删除实验"
                    variant: "danger"
                    onClicked: {
                        view.command("ld_manage_experiments", {
                            action: "delete",
                            id: view.chosen
                        });
                        editor.close();
                    }
                }
                Btn {
                    text: "取消"
                    onClicked: editor.close()
                }
                Btn {
                    text: "应用"
                    enabled: isFinite(+offsetField.text)
                    onClicked: {
                        view.edit(view.chosen, {
                            label: labelField.text,
                            note: noteField.text,
                            offset: +offsetField.text
                        });
                        editor.close();
                    }
                }
            }
        }
    }
    Sheet {
        id: settings
        width: Math.min(450, parent.width - 30)
        height: Math.min(590, parent.height - 30)
        property var draft: ({})
        onAboutToShow: {
            draft = Object.assign({}, view.config);
            warning.text = "";
        }
        contentItem: ColumnLayout {
            Caption {
                text: "响应分析  ·  通道与评测"
                font.bold: true
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true
                Column {
                    spacing: 6
                    Repeater {
                        model: settings.visible ? Object.keys(view.defaults) : []
                        Row {
                            required property string modelData
                            required property int index
                            readonly property string key: modelData
                            Caption {
                                width: 145
                                anchors.verticalCenter: parent.verticalCenter
                                text: ["目标", "反馈", "输出（可选）", "阶跃阈值", "前窗 s", "后窗 s", "稳定保持 s", "误差带比例", "角度周期 · 0 关闭", "输出限幅 · 0 关闭", "调参胶囊编号"][parent.index]
                            }
                            ThemedComboBox {
                                visible: parent.index < 3
                                width: 230
                                model: [""].concat(Array.from(new Set(project.names.concat(project.analysisSources, project.mathRows.map(r => r.name)))))
                                currentIndex: model.indexOf(settings.draft[parent.key] || "")
                                onCommitted: v => settings.draft[parent.key] = v
                            }
                            ThemedTextField {
                                visible: parent.index >= 3
                                width: 230
                                text: String(settings.draft[parent.key] ?? "")
                                onTextEdited: settings.draft[parent.key] = text.trim() ? Number(text) : NaN
                            }
                        }
                    }
                }
            }
            Caption {
                id: warning
                color: Theme.warn
                Layout.fillWidth: true
            }
            RowLayout {
                Btn {
                    text: "取消"
                    onClicked: settings.close()
                }
                Btn {
                    text: "应用"
                    variant: "primary"
                    onClicked: {
                        try {
                            view.configure(settings.draft);
                            settings.close();
                        } catch (err) {
                            warning.text = String(err);
                        }
                    }
                }
            }
        }
    }
}
