import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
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
        anchors.fill: parent
        anchors.margins: 20
        spacing: 14
        RowLayout {
            Label { textFormat: Text.PlainText; text: root.profile.name; font.pixelSize: 21; font.bold: true; color: "#e6edf6" }
            Label { textFormat: Text.PlainText; text: root.profile.target?.device || ""; color: "#62dfce" }
            Item { Layout.fillWidth: true }
            Label { text: "离线编辑"; color: "#acbdd5" }
            Button { text: "另存副本"; onClicked: root.saveCopy() }
        }
        Label {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: root.notice || root.data.warning || root.profile.target?.elf || "未配置 ELF"
            color: root.data.warning ? "#ffb46a" : "#acbdd5"
            elide: Text.ElideMiddle
        }
        RowLayout {
            TabBar {
                id: tabs
                Layout.fillWidth: true
                currentIndex: root.profile.watch.length ? 0 : 1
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
                                minimized:p.hidden, active:focused===i && !p.hidden}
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
                        property bool hidden: !!modelData.minimized
                        property string zone: modelData.snap_zone || ""
                        property var saved: modelData.float_rect || [40,30,760,500]
                        readonly property rect box: stage.rect(zone,saved)
                        function restore() {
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
                        Label {
                            anchors { left: parent.left; right: parent.right; top: bar.bottom; margins: 14 }
                            textFormat: Text.PlainText
                            text: "布局预览  ·  " + panel.modelData.kind + "\n" + (panel.modelData.state?.vars || []).join("\n")
                            color: "#acbdd5"
                            wrapMode: Text.WrapAnywhere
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
