import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

GlassPanel {
    id: panel
    required property var project
    required property int number
    required property var initial
    property string title: initial.title || "调参 " + number
    property var rows: initial.rows || []
    property var drafts: ({})
    property var previous: ({})
    property var results: []
    property bool unlocked: false
    property bool pending: false
    property bool folded: !!initial.folded
    property real preferred: initial.width || 376
    property real extent: initial.height || 310
    property string message: ""
    function keepVisible() {
        if (!parent)
            return;
        x = Math.max(0, Math.min(x, parent.width - width));
        y = Math.max(0, Math.min(y, parent.height - height));
    }
    Component.onCompleted: keepVisible()
    Connections {
        target: panel.parent
        function onWidthChanged() {
            panel.keepVisible();
        }
        function onHeightChanged() {
            panel.keepVisible();
        }
    }
    onWidthChanged: keepVisible()
    onHeightChanged: keepVisible()
    width: Math.min(parent.width, folded ? 205 : preferred)
    height: folded ? 42 : Math.min(parent.height, extent)
    z: 52
    clip: true
    Behavior on height {
        NumberAnimation {
            duration: 130
        }
    }
    Connections {
        target: panel.project
        function onConnectedChanged() {
            panel.lock();
            panel.previous = {};
            panel.results = [];
        }
        function onChannelEpochChanged() {
            panel.lock();
            panel.previous = {};
        }
        function onBrowsingChanged() {
            if (panel.project.browsing)
                panel.lock();
        }
    }
    function lock() {
        trailing.stop();
        unlocked = false;
        if (pending)
            project.recording.tune(JSON.stringify({
                action: "cancel",
                group: number
            }));
    }
    function snapshot() {
        return {
            number,
            title,
            rows,
            x,
            y,
            width: preferred,
            height: extent,
            folded
        };
    }
    function describe() {
        return Object.assign(snapshot(), {
            unlocked,
            pending,
            results,
            message
        });
    }
    function resolve(name) {
        const w = project.watches.find(w => project.watchName(w) === name);
        if (!w || w.virtual || w.is_ptr || w.is_dynamic_ptr || w.bit_size > 0 || w.count > 1 || w.ambiguous || w.missingDecl || w.currentAddress || !/^([ui](8|16|32)|f(32|64))$/.test(w.dtype))
            throw Error("只支持已采样的固定地址标量 " + name);
        return w;
    }
    function configure(label, list) {
        if (pending || !Array.isArray(list) || list.length > 64)
            throw Error("请等待读回，每组最多 64 项");
        const seen = new Set();
        const next = list.map(r => {
            const w = resolve(r.name);
            if (![0, 1, 2].includes(r.mode ?? 0) || ![0, 1, 2].includes(r.kind ?? 0) || seen.has(r.name) || !["min", "max", "step", "delta", "hz"].every(k => Number.isFinite(r[k])) || !(r.min < r.max && r.step > 0 && r.delta > 0 && r.hz > 0 && r.hz <= 1000))
                throw Error("请检查重复项、范围、步进和频率");
            seen.add(r.name);
            return {
                name: r.name,
                label: String(r.label || r.name),
                unit: String(r.unit || ""),
                color: r.color || Theme.primary.toString(),
                min: r.min,
                max: r.max,
                step: r.step,
                delta: r.delta,
                hz: r.hz,
                mode: r.mode || 0,
                kind: r.kind || 0,
                dtype: w.dtype
            };
        });
        lock();
        title = label;
        rows = next;
        drafts = {};
        previous = {};
        results = [];
        message = "";
        project.markAnalysisDirty();
    }
    function current(name) {
        const tick = project.slowTick;
        const i = project.names.indexOf(name);
        return i < 0 ? NaN : project.recording.at(i, 1);
    }
    function load(params) {
        lock();
        const next = {};
        for (const r of rows)
            if ((!params[r.name]?.dtype || params[r.name].dtype === r.dtype) && Number.isFinite(params[r.name]?.value))
                next[r.name] = params[r.name].value;
        if (!Object.keys(next).length)
            throw Error("快照中没有匹配参数");
        drafts = next;
        folded = false;
        message = "已载入草稿，请核对后应用";
    }
    function submit(values, rollback, actor = "桌面", version = false) {
        if (!unlocked || !project.connected || !project.isHardware || project.browsing)
            throw Error("请在实时调参胶囊内解锁");
        if (pending)
            throw Error("正在读回");
        const data = rollback && !version ? previous : values;
        if (!data || !Object.keys(data).length)
            throw Error("没有待提交的参数");
        const changes = Object.keys(data).map(name => {
            const r = rows.find(r => r.name === name), w = resolve(name);
            if (!r || w.dtype !== r.dtype || !Number.isFinite(data[name]))
                throw Error("未授权或类型变化 " + name);
            return Object.assign({}, r, {
                addr: Number(w.addr),
                size: Number(w.size || w.dtype.slice(1) / 8),
                value: data[name]
            });
        });
        const reply = JSON.parse(project.recording.tune(JSON.stringify({
            group: number,
            rows: changes,
            actor,
            rollback
        })));
        if (!reply.ok)
            throw Error(reply.error);
        pending = true;
        message = "正在读回…";
        results = [];
        return reply;
    }
    function send(values, rollback = false) {
        try {
            submit(values, rollback);
        } catch (err) {
            message = String(err);
        }
    }
    function stageValue(row, value, finish) {
        const next = Object.assign({}, drafts);
        next[row.name] = value;
        drafts = next;
        if (!unlocked || ![1, 2].includes(row.mode) || (!finish && row.mode === 1))
            return;
        const one = {};
        one[row.name] = value;
        if (row.mode === 2 && (pending || Date.now() - lastMove < 1000 / row.hz)) {
            trailing.row = row;
            trailing.val = value;
            trailing.interval = Math.ceil(1000 / row.hz);
            trailing.restart();
            return;
        }
        trailing.stop();
        lastMove = Date.now();
        send(one);
    }
    Timer {
        id: trailing
        property var row
        property real val
        onTriggered: if (panel.unlocked && row && panel.drafts[row.name] === val)
            panel.stageValue(row, val, true)
    }
    property real lastMove: 0
    Timer {
        running: panel.pending
        interval: 1
        repeat: true
        onTriggered: {
            const out = JSON.parse(project.recording.tune(JSON.stringify({
                action: "poll",
                group: panel.number
            })));
            if (out.pending)
                return;
            panel.pending = false;
            panel.results = out.items || [];
            const old = {}, draft = Object.assign({}, panel.drafts);
            for (const r of panel.results) {
                if (r.written && Number.isFinite(r.previous))
                    old[r.name] = r.previous;
                if (r.confirmed && Math.abs(draft[r.name] - r.actual) <= Math.max(1, Math.abs(r.actual)) * 1e-7)
                    delete draft[r.name];
            }
            if (Object.keys(old).length)
                panel.previous = old;
            panel.drafts = draft;
            panel.message = out.ok ? "全部读回确认" : out.error || panel.results.filter(r => !r.confirmed).map(r => r.name + " " + r.error).join(" · ");
        }
    }
    function editRow(w, type) {
        if (!w || w.virtual || w.math || w.is_struct || w.is_ptr || w.count > 1 || w.bit_size > 0 || w.is_dynamic_ptr) {
            message = "请选择固定地址标量";
            return;
        }
        const name = project.watchName(w);
        settings.source = w;
        settings.dtype = type;
        settings.draft = Object.assign({
            name,
            label: name,
            unit: "",
            color: Theme.primary.toString(),
            min: 0,
            max: 100,
            step: type?.startsWith("f") ? 0.1 : 1,
            delta: 1,
            hz: 5,
            mode: 0,
            kind: 0
        }, rows.find(r => r.name === name));
        settings.open();
    }
    component Btn: PillButton {
        compact: true
        variant: "ghost"
    }
    component Caption: Text {
        color: Theme.fg
        font.pixelSize: 12
        elide: Text.ElideRight
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 4
        RowLayout {
            Layout.fillWidth: true
            Caption {
                Layout.fillWidth: true
                Layout.minimumWidth: 25
                text: "⠿  " + panel.title
                font.bold: true
                MouseArea {
                    anchors.fill: parent
                    drag.target: panel
                    drag.minimumX: 0
                    drag.maximumX: Math.max(0, panel.parent.width - panel.width)
                    drag.minimumY: 0
                    drag.maximumY: Math.max(0, panel.parent.height - panel.height)
                    onReleased: project.markAnalysisDirty()
                    onDoubleClicked: {
                        rename.text = panel.title;
                        namePopup.open();
                    }
                }
            }
            Btn {
                text: "版本"
                visible: !panel.folded
                onClicked: project.openVersions(panel)
            }
            Btn {
                text: "＋"
                onClicked: project.pickMathInput((w, type) => panel.editRow(w, type))
            }
            Btn {
                text: panel.folded ? "▸" : "▾"
                onClicked: {
                    panel.folded = !panel.folded;
                    project.markAnalysisDirty();
                }
            }
            Btn {
                text: "×"
                enabled: !panel.pending
                onClicked: project.removeTuning(panel)
            }
        }
        ListView {
            visible: !panel.folded
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: panel.rows
            ScrollBar.vertical: ScrollBar {}
            Caption {
                anchors.centerIn: parent
                visible: !panel.rows.length
                text: "拖入变量，或点 ＋ 添加参数"
                color: Theme.muted
            }
            delegate: ColumnLayout {
                required property var modelData
                readonly property var r: modelData
                readonly property real actual: panel.current(r.name)
                readonly property real val: panel.drafts[r.name] ?? actual
                readonly property var result: panel.results.find(x => x.name === r.name)
                width: ListView.view.width - 12
                spacing: 2
                RowLayout {
                    Caption {
                        Layout.fillWidth: true
                        text: r.label + "  " + (Number.isFinite(actual) ? +actual.toPrecision(6) : "—") + " " + r.unit
                        color: r.color
                        MouseArea {
                            anchors.fill: parent
                            acceptedButtons: Qt.RightButton
                            onClicked: panel.editRow({
                                name: r.name
                            }, r.dtype)
                        }
                    }
                    Caption {
                        text: result ? (result.confirmed ? "已确认" : "未确认") : ""
                        color: result?.confirmed ? Theme.ok : Theme.warn
                    }
                    Btn {
                        text: "设置"
                        onClicked: panel.editRow({
                            name: r.name
                        }, r.dtype)
                    }
                }
                RowLayout {
                    ThemedSlider {
                        visible: r.kind === 0
                        Layout.fillWidth: true
                        from: r.min
                        to: r.max
                        stepSize: r.step
                        value: Number.isFinite(val) ? val : r.min
                        onMoved: panel.stageValue(r, +value.toPrecision(12), !pressed)
                        onPressedChanged: if (!pressed && r.mode === 1 && panel.drafts[r.name] !== undefined)
                            panel.stageValue(r, panel.drafts[r.name], true)
                    }
                    ThemedCheckBox {
                        visible: r.kind === 2
                        checked: val === r.max
                        text: checked ? "开" : "关"
                        onClicked: panel.stageValue(r, checked ? r.max : r.min, true)
                    }
                    Btn {
                        visible: r.kind === 1
                        text: "−"
                        onClicked: panel.stageValue(r, +(val - r.step).toPrecision(12), true)
                    }
                    ThemedTextField {
                        Layout.preferredWidth: 104
                        visible: r.kind !== 2
                        text: Number.isFinite(val) ? String(+val.toPrecision(9)) : ""
                        color: panel.drafts[r.name] !== undefined ? Theme.primary : Theme.fg
                        onEditingFinished: if (text.trim() && Number(text) !== val)
                            panel.stageValue(r, Number(text), true)
                    }
                    Btn {
                        visible: r.kind === 1
                        text: "＋"
                        onClicked: panel.stageValue(r, +(val + r.step).toPrecision(12), true)
                    }
                }
            }
        }
        Caption {
            visible: !panel.folded && !!text
            Layout.fillWidth: true
            text: panel.message
            color: Theme.muted
        }
        RowLayout {
            visible: !panel.folded
            Btn {
                text: panel.unlocked ? "锁定" : "解锁写入"
                variant: panel.unlocked ? "danger" : "tonal"
                enabled: panel.unlocked || (project.isHardware && !project.browsing && !panel.pending && panel.rows.length > 0)
                onClicked: {
                    if (panel.unlocked)
                        panel.lock();
                    else
                        panel.unlocked = true;
                }
            }
            Btn {
                text: "回滚"
                enabled: panel.unlocked && !panel.pending && Object.keys(panel.previous).length > 0
                onClicked: panel.send(null, true)
            }
            Btn {
                text: "应用"
                variant: "primary"
                enabled: panel.unlocked && !panel.pending && Object.keys(panel.drafts).length > 0
                onClicked: panel.send(panel.drafts)
            }
        }
    }
    MouseArea {
        visible: !panel.folded
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        width: 20
        height: 20
        cursorShape: Qt.SizeFDiagCursor
        onPositionChanged: m => {
            if (pressed) {
                panel.preferred = Math.max(330, panel.width + m.x - 10);
                panel.extent = Math.max(180, panel.height + m.y - 10);
            }
        }
        onReleased: project.markAnalysisDirty()
        Caption {
            text: "◢"
            color: Theme.muted
        }
    }
    Popup {
        id: namePopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        background: GlassPanel {
            underlay: true
        }
        contentItem: RowLayout {
            ThemedTextField {
                id: rename
            }
            Btn {
                text: "应用"
                onClicked: {
                    panel.title = rename.text;
                    project.markAnalysisDirty();
                    namePopup.close();
                }
            }
        }
    }
    Popup {
        id: settings
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        focus: true
        property var draft: ({})
        property var source
        property string dtype
        width: Math.min(420, parent.width - 20)
        height: Math.min(560, parent.height - 20)
        background: GlassPanel {
            underlay: true
        }
        onAboutToShow: warning.text = ""
        enter: PopupMotion {}
        exit: PopupMotion {
            closing: true
        }
        contentItem: ColumnLayout {
            Caption {
                Layout.fillWidth: true
                text: "参数设置  ·  " + settings.draft.name
                font.bold: true
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth
                Column {
                    spacing: 6
                    Repeater {
                        model: settings.visible ? ["label", "unit", "min", "max", "step", "delta", "hz"] : []
                        Row {
                            required property string modelData
                            required property int index
                            Caption {
                                width: 120
                                text: ["显示名称", "单位", "下限", "上限", "步进", "单次最大变化", "写入上限 Hz"][parent.index]
                                anchors.verticalCenter: parent.verticalCenter
                            }
                            ThemedTextField {
                                width: 220
                                text: String(settings.draft[parent.modelData])
                                onTextEdited: settings.draft[parent.modelData] = parent.index < 2 ? text : text.trim() ? Number(text) : NaN
                            }
                        }
                    }
                    ThemedComboBox {
                        width: 340
                        model: ["滑条与数值框", "步进与数值框", "开关 · 下限 / 上限"]
                        currentIndex: settings.draft.kind ?? 0
                        onActivated: i => settings.draft.kind = i
                    }
                    ThemedComboBox {
                        width: 340
                        model: ["手动应用", "松手写入", "实时写入 · 限频"]
                        currentIndex: settings.draft.mode ?? 0
                        onActivated: i => settings.draft.mode = i
                    }
                    Btn {
                        text: "颜色"
                        onClicked: {
                            picker.selectedColor = settings.draft.color;
                            picker.open();
                        }
                    }
                }
            }
            Caption {
                id: warning
                Layout.fillWidth: true
                color: Theme.warn
            }
            RowLayout {
                Btn {
                    text: "移除"
                    visible: panel.rows.some(r => r.name === settings.draft.name)
                    onClicked: {
                        panel.configure(panel.title, panel.rows.filter(r => r.name !== settings.draft.name));
                        project.pruneWatches();
                        settings.close();
                    }
                }
                Btn {
                    text: "取消"
                    onClicked: settings.close()
                }
                Btn {
                    text: "应用"
                    variant: "primary"
                    onClicked: {
                        try {
                            const d = settings.draft;
                            if (!["min", "max", "step", "delta", "hz"].every(k => Number.isFinite(d[k])) || !(d.min < d.max && d.step > 0 && d.delta > 0 && d.hz > 0 && d.hz <= 1000))
                                throw Error("范围或步进无效，频率应在 0（不含）至 1000 Hz 之间");
                            if (!panel.rows.some(r => r.name === d.name) &&
                                    project.ensureSampledWatch(settings.source, settings.dtype)) return;
                            panel.configure(panel.title, panel.rows.filter(r => r.name !== d.name).concat([d]));
                            settings.close();
                        } catch (err) {
                            warning.text = String(err);
                        }
                    }
                }
            }
        }
    }
    ThemedColorDialog {
        id: picker
        onAccepted: settings.draft.color = selectedColor.toString()
    }
}
