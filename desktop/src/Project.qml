import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    required property string snapshot
    readonly property var data: JSON.parse(snapshot)
    readonly property var profile: data.profile
    readonly property var groups: [profile.watch, data.symbols, profile.windows]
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
        if (data.symbols.length) {
            search.text = data.symbols[0].name
            if (!filtered.length) return ""
            search.clear()
        }
        if (filtered.length !== data.symbols.length) return ""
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
            Label { text: "离线浏览"; color: "#acbdd5" }
        }
        Label {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: root.data.warning || root.profile.target?.elf || "未配置 ELF"
            color: root.data.warning ? "#ffb46a" : "#acbdd5"
            elide: Text.ElideMiddle
        }
        RowLayout {
            TabBar {
                id: tabs
                Layout.fillWidth: true
                currentIndex: root.profile.watch.length ? 0 : 1
                TabButton { text: "监视  " + root.profile.watch.length }
                TabButton { text: "ELF 符号  " + root.data.symbols.length }
                TabButton { text: "窗口  " + root.profile.windows.length }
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
                height: 38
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
                        color: "#acbdd5"
                        textFormat: Text.PlainText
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
                }
            }
            Label { anchors.centerIn: parent; visible: !list.count; color: "#acbdd5"; text: "暂无匹配项" }
        }
    }
}
