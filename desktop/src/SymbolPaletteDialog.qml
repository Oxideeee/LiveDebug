import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Dialog {
    id: dlg
    title: "快速添加监视变量 (Ctrl+K)"
    modal: true
    anchors.centerIn: parent
    width: Math.min(760, (parent?.width || 800) - 36)
    height: Math.min(540, (parent?.height || 600) - 36)

    required property var symbols
    required property var watches
    required property var typeFormatter // function(row) -> string

    signal watchAdded(var row, string dtype)
    signal sourceRequested(var row)
    signal manualWatchRequested()

    property bool showMembers: false
    property bool staticOnly: false

    readonly property var filteredSymbols: {
        const key = searchField.text.trim().toLowerCase()
        let rows = (symbols || []).filter(s => showMembers || !s.member)
        if (staticOnly) rows = rows.filter(r => r.binding === "STB_LOCAL")
        if (!key) return rows.slice(0, 200)
        return rows.filter(r =>
            JSON.stringify([r.name, r.watch_name, r.addr, r.dtype, r.decl_file]).toLowerCase().includes(key)
        ).slice(0, 200)
    }

    onOpened: {
        searchField.forceActiveFocus()
        searchField.selectAll()
    }

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.glassPopup
        border.width: 1
        border.color: Theme.glassBorder
    }

    contentItem: ColumnLayout {
        spacing: 10
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            TextField {
                id: searchField
                Layout.fillWidth: true
                placeholderText: "模糊检索 ELF 符号、结构体成员、地址或源文件名…"
                color: Theme.fg
                placeholderTextColor: Theme.muted
                selectByMouse: true
                background: Rectangle {
                    radius: Theme.radiusPill
                    color: Theme.entryBg
                    border.width: 1
                    border.color: searchField.activeFocus ? Theme.primary : Theme.glassBorder
                }
                Keys.onEscapePressed: dlg.close()
            }
            CheckBox {
                text: "成员"
                checked: dlg.showMembers
                palette.windowText: Theme.fg
                onToggled: dlg.showMembers = checked
            }
            CheckBox {
                text: "仅静态"
                checked: dlg.staticOnly
                palette.windowText: Theme.fg
                onToggled: dlg.staticOnly = checked
            }
            PillButton {
                text: "＋ @地址"
                onClicked: {
                    dlg.close()
                    dlg.manualWatchRequested()
                }
            }
        }

        ListView {
            id: symList
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 3
            model: dlg.filteredSymbols
            ScrollBar.vertical: ScrollBar {}

            delegate: Rectangle {
                required property var modelData
                required property int index
                width: symList.width
                height: 38
                radius: Theme.radiusSm
                color: index % 2 ? Theme.withAlpha(Theme.entryBg, 0.45) : Theme.withAlpha(Theme.entryBg, 0.25)

                readonly property var validTypes: Number(modelData.bit_size || 0) > 0
                    ? [modelData.dtype].filter(t => ["u8","i8","u16","i16","u32","i32"].includes(t))
                    : ["u8","i8","u16","i16","u32","i32","f32","f64"].filter(t =>
                        modelData.size > 0 && modelData.size <= 65536 &&
                        modelData.size % (Number(t.slice(1)) / 8) === 0)
                readonly property bool alreadyWatched: (dlg.watches || []).some(w => w.name === (modelData.watch_name || modelData.name))

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8

                    Label {
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        textFormat: Text.PlainText
                        color: Theme.fg
                        text: (modelData.binding === "STB_LOCAL" ? "[静态] " : "") + (modelData.watch_name || modelData.name || "—")
                    }
                    Label {
                        Layout.preferredWidth: 104
                        font.family: "monospace"
                        font.pixelSize: 12
                        color: Theme.muted
                        text: typeof modelData.addr === "number"
                            ? ("0x" + modelData.addr.toString(16).toUpperCase().padStart(8, "0"))
                            : String(modelData.addr || "")
                    }
                    Label {
                        Layout.preferredWidth: 68
                        color: Theme.accent
                        font.pixelSize: 12
                        text: dlg.typeFormatter(modelData)
                    }
                    ComboBox {
                        id: dtypeBox
                        Layout.preferredWidth: 78
                        model: validTypes
                        currentIndex: Math.max(0, validTypes.indexOf(modelData.dtype))
                    }
                    PillButton {
                        visible: !!modelData.decl_file && modelData.decl_line > 0
                        compact: true
                        variant: "ghost"
                        text: "源码"
                        onClicked: dlg.sourceRequested(modelData)
                    }
                    PillButton {
                        compact: true
                        variant: alreadyWatched ? "tonal" : "primary"
                        enabled: !alreadyWatched && !modelData.ambiguous && dtypeBox.count > 0
                        text: alreadyWatched ? "已监视" : "添加"
                        onClicked: dlg.watchAdded(modelData, dtypeBox.currentText)
                    }
                }
            }

            Label {
                anchors.centerIn: parent
                visible: symList.count === 0
                text: "没有匹配的 ELF 符号"
                color: Theme.muted
            }
        }
    }
}
