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
        notice = writer.save(JSON.stringify(watches.map(w => w.ref)))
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
        return groups.map(g => g.length).join("/")
    }
    ColumnLayout {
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
                placeholderText: "搜索名称、类型或地址"
                Layout.preferredWidth: 230
                selectByMouse: true
                Keys.onEscapePressed: clear()
            }
        }
        ListView {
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
