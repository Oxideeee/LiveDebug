import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Popup {
    id: dlg
    required property var project
    parent: Overlay.overlay
    width: Math.min(600, (parent?.width || 640) - 24)
    height: Math.min(610, (parent?.height || 650) - 24)
    x: ((parent?.width || width) - width) / 2
    y: ((parent?.height || height) - height) / 2
    padding: 18
    focus: true
    closePolicy: Popup.CloseOnEscape
    enter: PopupMotion {}
    exit: PopupMotion { closing: true }
    background: GlassPanel { underlay: true }

    readonly property var defaults: ({mode:"free", kind:"rise", source:"", level:5, low:-5,
        expr:"abs(A)>5", inputs:[], hysteresis:0, dwell:0, holdoff:0.1, pre:0.5, post:1.5})
    readonly property var modes: ["free","auto","normal","single"]
    readonly property var kinds: ["rise","fall","either","enter","exit","above","below","rate","expr"]
    readonly property var templates: [
        ["角度误差","wrap180(A-B)"], ["差值","A-B"], ["功率","A*B"],
        ["三轴合量","sqrt(A*A+B*B+C*C)"], ["角度展开","unwrap(A)"],
        ["微分","diff(A)"], ["积分","integral(A)"], ["低通","lowpass(A,10)"],
        ["高通","highpass(A,10)"], ["均值","mean(A,0.1)"], ["有效值","rms(A,0.1)"],
        ["标准差","std(A,0.1)"], ["峰峰值","peak_to_peak(A,0.1)"], ["延迟","delay(A,0.1)"]
    ]
    property bool custom: true
    readonly property int templateIndex: templates.findIndex(t => t[1] === channel?.expr)
    property int groupNumber: 1
    property var pendingInputs: []
    property var channels: []
    property var trigger: defaults
    property int selected: -1
    property bool triggering: false
    property string error: ""
    property string preview: ""
    readonly property var channel: channels[selected] || null
    readonly property var editor: triggering ? trigger : channel
    readonly property bool formula: triggering ? trigger.kind === "expr" : !!channel
    readonly property var sources: (project?.analysisSources || []).concat(
        channels.filter((c,i) => c.name && (triggering || i !== selected)).map(c => c.name))

    function reset() {
        const config = JSON.parse(JSON.stringify(project.analysisConfig || {}))
        pendingInputs = []
        channels = config.math || []
        trigger = Object.assign({}, defaults, config.trigger)
        selected = channels.length ? 0 : -1
        triggering = false
        clearStatus()
    }
    onAboutToShow: reset()
    function clearStatus() { error = ""; preview = "" }
    function select(index, isTrigger) {
        selected = index
        triggering = isTrigger
        custom = templateIndex < 0
        clearStatus()
        scroll.contentItem.contentY = 0
    }
    function addChannel(seeds, draftName) {
        let n = 1
        while (channels.some(c => c.name === "M" + n) || project.analysisSources.includes("M" + n) || project.mathDrafts?.includes("M" + n)) ++n
        channels = channels.concat([{name:draftName && !channels.some(c => c.name === draftName) ? draftName : "M" + n, capsule:groupNumber, unit:"", color:Theme.primary.toString(),
            expr:"A", inputs:(seeds || []).slice(), visible:true}])
        select(channels.length - 1, false)
    }
    signal created()
    property bool creating: false
    function editMath(name, seeds, group=1, draftName="") {
        groupNumber = group
        creating = !name
        open()
        if (!name) addChannel(seeds,draftName)
        else {
            select(channels.findIndex(c => c.name === name), false)
            if (!channel) error = "找不到数学通道 " + name
        }
    }
    function editTrigger(source) {
        creating = false
        open()
        select(selected, true)
        if (source) {
            update("source", source)
            if (formula) update("inputs", [source].concat(trigger.inputs.slice(1)))
        }
    }
    function update(key, value) {
        clearStatus()
        const next = Object.assign({}, editor)
        next[key] = value
        if (triggering) trigger = next
        else channels = channels.map((c,i) => i === selected ? next : c)
    }
    function renameReferences(before, after) {
        if (!before || !after || before === after || sources.includes(before) || sources.includes(after)) return
        const rename = name => name === before ? after : name
        channels = channels.map(c => Object.assign({}, c, {inputs:c.inputs.map(rename)}))
        trigger = Object.assign({}, trigger, {source:rename(trigger.source), inputs:trigger.inputs.map(rename)})
    }
    function pickInput() {
        project.pickMathInput((row, dtype) => {
            if (!visible || !channel) return
            const name = row.watch_name || row.name
            if (row.is_struct || ["struct","union","array"].includes(row.dtype)
                || Number(row.count || 1) > 1 || (!row.is_ptr && !row.bit_size && Number(row.size) > Number(dtype.slice(1))/8)) {
                error = "请选择标量、结构体成员或单个数组元素"
                return
            }
            if (channels.some(c => c.name === name)) {
                error = "输入与数学变量重名 · " + name
                return
            }
            if (!project.analysisSources.includes(name) && !pendingInputs.some(p => p.name === name))
                pendingInputs = pendingInputs.concat([{name,row,dtype}])
            if (!channel.inputs.includes(name)) toggleInput(name)
        })
    }
    function toggleInput(name) {
        const inputs = editor.inputs
        update("inputs", inputs.includes(name) ? inputs.filter(v => v !== name) : inputs.concat(name))
    }
    // The HUD delivers positions in stage coordinates, including the release.
    function handleDrag(stage, pos, name, release) {
        if (!visible || !contentItem.contains(contentItem.mapFromItem(stage, pos.x, pos.y))) return false
        if (release) {
            if (!sources.includes(name)) { error = "请选择可用的同步输入"; return true }
            if (!editor) addChannel([name])
            else if (!formula) update("source", name)
            else if (!editor.inputs.includes(name)) toggleInput(name)
        }
        return true
    }
    function submit(isPreview) {
        clearStatus()
        const t = Object.assign({}, trigger)
        for (const key of ["level","low","hysteresis","dwell","holdoff","pre","post"]) {
            if (!String(t[key]).trim() || !Number.isFinite(Number(t[key]))) {
                error = "请检查触发参数中的数值（" + key + "）"
                return
            }
            t[key] = Number(t[key])
        }
        const current = project.analysisConfig || {}
        const config = triggering ? {math:current.math || [], trigger:t}
                                  : {math:channels, trigger:Object.assign({},defaults,current.trigger)}
        if (current.algorithms) config.algorithms=current.algorithms
        if (!triggering && !creating && channel) {
            const before = current.math?.[selected]?.name
            if (before && before !== channel.name) {
                const rename = name => name === before ? channel.name : name
                config.trigger.source = rename(config.trigger.source)
                config.trigger.inputs = config.trigger.inputs.map(rename)
            }
        }
        const pending = triggering ? [] : pendingInputs.filter(p => channel.inputs.includes(p.name))
        if (isPreview && pending.length) {
            const names = Array.from(new Set(project.analysisSources.concat(pending.map(p => p.name))))
            error = project.recording.validateScope(JSON.stringify(config),JSON.stringify(names))
            if (!error) preview = "公式有效，应用并采样后可预览"
        } else if (isPreview) preview = project.previewAnalysis(config, channel.name)
        else {
            error = pending.length ? project.applyWithInputs(config, pending) : project.applyAnalysis(config)
            if (!error) {
                if (creating) created()
                close()
            }
        }
    }

    component Caption: Label {
        color: Theme.muted
        font.pixelSize: 12
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
    }
    component Field: ThemedTextField {
        required property string key
        objectName: key
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: String(dlg.editor?.[key] ?? "")
        onTextEdited: dlg.update(key, text)
    }
    component Parameter: ColumnLayout {
        required property string key
        required property string title
        Layout.fillWidth: true
        spacing: 4
        Caption { text: parent.title }
        Field { key: parent.key; inputMethodHints: Qt.ImhFormattedNumbersOnly }
    }
    ThemedColorDialog {
        id: picker
        onAccepted: dlg.update("color", selectedColor.toString())
    }

    contentItem: ColumnLayout {
        spacing: 14
        RowLayout {
            Label {
                text: dlg.triggering ? "触发设置" : "F(x)  ·  变量设置"
                color: Theme.fg
                font.bold: true
                font.pixelSize: 16
            }
            Item { Layout.fillWidth: true }
            Caption { text: dlg.triggering ? "" : (dlg.creating ? "新增变量" : "编辑变量") }
        }
        ScrollView {
            id: scroll
            objectName: "scroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            contentWidth: availableWidth
            ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
            ColumnLayout {
                width: scroll.availableWidth - 14
                spacing: 12
                Caption {
                    visible: !dlg.editor
                    text: "新建数学通道，或拖入变量作为输入。"
                    Layout.fillWidth: true
                }
                RowLayout {
                    visible: !dlg.triggering && !!dlg.channel
                    Caption { text: "名称与单位"; Layout.fillWidth: true }
                    ThemedCheckBox {
                        text: "显示"
                        checked: !!dlg.channel?.visible
                        onToggled: dlg.update("visible", checked)
                    }
                }
                RowLayout {
                    visible: !dlg.triggering && !!dlg.channel
                    Field {
                        key: "name"; placeholderText: "名称"; Layout.preferredWidth: 220
                        property string previous
                        onActiveFocusChanged: {
                            if (activeFocus) previous = text
                            else if (!dlg.triggering) dlg.renameReferences(previous, text)
                        }
                    }
                    Field { key: "unit"; placeholderText: "单位"; Layout.preferredWidth: 100 }
                    PillButton {
                        text: "颜色"
                        leftPadding: 34
                        Rectangle {
                            x: 12; anchors.verticalCenter: parent.verticalCenter
                            width: 14; height: 14; radius: 7
                            color: dlg.channel?.color || Theme.primary
                            border.color: Theme.glassBorder
                        }
                        onClicked: { picker.selectedColor = dlg.channel.color; picker.open() }
                    }
                }
                RowLayout {
                    visible: dlg.triggering
                    ThemedComboBox {
                        objectName: "mode"
                        Layout.fillWidth: true
                        model: ["自由运行","自动","正常","单次"]
                        currentIndex: dlg.modes.indexOf(dlg.trigger.mode)
                        onActivated: i => dlg.update("mode", dlg.modes[i])
                    }
                    ThemedComboBox {
                        objectName: "kind"
                        Layout.fillWidth: true
                        model: ["上升沿","下降沿","双边沿","进入窗口","离开窗口","高于","低于","绝对斜率","表达式"]
                        currentIndex: dlg.kinds.indexOf(dlg.trigger.kind)
                        onActivated: i => dlg.update("kind", dlg.kinds[i])
                    }
                }
                RowLayout {
                    visible: dlg.triggering && !dlg.formula
                    Caption { text: "触发源" }
                    ThemedComboBox {
                        objectName: "source"
                        Layout.fillWidth: true
                        model: dlg.sources
                        currentIndex: dlg.sources.indexOf(dlg.trigger.source)
                        displayText: dlg.trigger.source || "选择或拖入变量"
                        onActivated: i => dlg.update("source", dlg.sources[i])
                    }
                }
                RowLayout {
                    visible: dlg.triggering && !dlg.formula
                    readonly property bool windowed: ["enter","exit"].includes(dlg.trigger.kind)
                    Parameter { visible: parent.windowed; title: "下限"; key: "low" }
                    Parameter {
                        title: parent.windowed ? "上限" : dlg.trigger.kind === "rate" ? "绝对斜率阈值（单位/s）" : "阈值"
                        key: "level"
                    }
                    Parameter { title: "迟滞"; key: "hysteresis" }
                }
                ColumnLayout {
                    visible: dlg.formula
                    spacing: 8
                    RowLayout {
                        Caption { text: "输入 · 按选择顺序分配别名" }
                        Item { Layout.fillWidth: true }
                        PillButton {
                            objectName: "inputs"
                            text: "＋ 添加输入"; compact: true
                            onClicked: {
                                if (!dlg.triggering && !dlg.project.replay && !dlg.sources.length) dlg.pickInput()
                                else choices.open()
                            }
                            Popup {
                                id: choices
                                objectName: "choices"
                                width: Math.min(340, dlg.availableWidth)
                                x: parent.width - width
                                y: parent.height + 4
                                margins: 8
                                padding: 8
                                focus: true
                                enter: PopupMotion { compact: true }
                                exit: PopupMotion { compact: true; closing: true }
                                background: GlassPanel { underlay: true }
                                contentItem: ListView {
                                    clip: true
                                    implicitHeight: Math.min(220, Math.max(32, contentHeight))
                                    model: dlg.sources
                                    header: PillButton {
                                        visible: !dlg.triggering && !dlg.project.replay
                                        height: visible ? 34 : 0
                                        width: parent.width
                                        text: "＋ 从 ELF 或地址添加…"
                                        onClicked: { choices.close(); dlg.pickInput() }
                                    }
                                    ScrollIndicator.vertical: ScrollIndicator {}
                                    Caption { visible: !dlg.sources.length; text: "无可用变量" }
                                    delegate: ItemDelegate {
                                        required property string modelData
                                        width: ListView.view.width
                                        height: 32
                                        highlighted: !!dlg.editor?.inputs.includes(modelData)
                                        onClicked: dlg.toggleInput(modelData)
                                        contentItem: Caption {
                                            text: (parent.highlighted ? "✓  " : "    ") + parent.modelData
                                            color: Theme.fg; elide: Text.ElideRight; wrapMode: Text.NoWrap
                                        }
                                        background: Rectangle {
                                            radius: Theme.radiusMd
                                            color: parent.highlighted ? Theme.primaryContainer : parent.hovered ? Theme.hover : "transparent"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Repeater {
                        model: dlg.editor?.inputs || []
                        RowLayout {
                            required property int index
                            required property string modelData
                            Caption { text: String.fromCharCode(65 + parent.index); color: Theme.primary; font.bold: true }
                            Caption { text: parent.modelData; Layout.fillWidth: true; color: Theme.fg }
                            PillButton {
                                text: "移除"; variant: "ghost"; compact: true
                                onClicked: dlg.update("inputs", dlg.editor.inputs.filter((v,i) => i !== parent.index))
                            }
                        }
                    }
                    RowLayout {
                        Caption { text: dlg.triggering ? "触发条件" : "计算方式" }
                        Item { Layout.fillWidth: true }
                        ThemedComboBox {
                            id: method
                            objectName: "template"
                            visible: !dlg.triggering
                            Layout.preferredWidth: 176
                            model: dlg.templates.map(t => "模板 · " + t[0]).concat(["自定义代码"])
                            currentIndex: dlg.custom ? dlg.templates.length : dlg.templateIndex
                            onActivated: i => {
                                dlg.custom = i === dlg.templates.length
                                if (!dlg.custom) dlg.update("expr", dlg.templates[i][1])
                            }
                        }
                    }
                    Field { visible: dlg.triggering; key: "expr"; placeholderText: "abs(A)>5" }
                    Label {
                        visible: !dlg.triggering && !dlg.custom
                        text: dlg.channel?.expr || ""
                        textFormat: Text.PlainText
                        font.family: "monospace"
                        color: Theme.primary
                    }
                    TextArea {
                        objectName: "code"
                        visible: !dlg.triggering && dlg.custom
                        Layout.fillWidth: true
                        Layout.minimumHeight: 98
                        wrapMode: TextEdit.WrapAnywhere
                        textFormat: TextEdit.PlainText
                        font.family: "monospace"
                        font.pixelSize: 14
                        color: Theme.fg
                        selectionColor: Theme.primary
                        selectedTextColor: Theme.primaryText
                        padding: 12
                        background: Rectangle {
                            color: Theme.entryBg
                            radius: 10
                            border.color: parent.activeFocus ? Theme.primary : Theme.glassBorder
                        }
                        text: dlg.channel?.expr || ""
                        onTextChanged: if (activeFocus && !dlg.triggering && dlg.channel && text !== dlg.channel.expr) dlg.update("expr",text)
                    }
                    Caption {
                        Layout.fillWidth: true
                        visible: !dlg.triggering && dlg.custom
                        text: "可直接写表达式，也可分步计算。例如\nlet err = A - B;\nreturn lowpass(err, 10);"
                    }
                    Caption {
                        Layout.fillWidth: true
                        text: "t、dt（秒） · 算术、比较、条件运算 · deg、rad、wrap180、wrap360、unwrap（度）\n滤波截止频率用 Hz，窗口与延迟用秒。"
                    }
                    RowLayout {
                        visible: !dlg.triggering
                        PillButton { objectName: "preview"; text: "预览"; onClicked: dlg.submit(true) }
                        Caption { Layout.fillWidth: true; text: dlg.preview; color: Theme.fg }
                    }
                }
                GridLayout {
                    visible: dlg.triggering
                    columns: width < 320 ? 1 : 2
                    columnSpacing: 14
                    rowSpacing: 10
                    Parameter { key: "dwell"; title: "持续时间（s）" }
                    Parameter { key: "holdoff"; title: "抑制时间（s）" }
                    Parameter { key: "pre"; title: "触发前（s）" }
                    Parameter { key: "post"; title: "触发后（s）" }
                }
            }
        }
        Caption {
            visible: !!dlg.error
            Layout.fillWidth: true
            maximumLineCount: 3
            elide: Text.ElideRight
            color: Theme.danger
            text: dlg.error
        }
        RowLayout {
            Item { Layout.fillWidth: true }
            PillButton { objectName: "cancel"; text: "取消"; onClicked: dlg.close() }
            PillButton { objectName: "apply"; text: "应用"; variant: "primary"; onClicked: dlg.submit(false) }
        }
    }
}
