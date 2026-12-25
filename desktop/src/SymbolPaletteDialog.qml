import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_dialogs.py::SymbolPaletteDialog (Screenshot 5)
Popup {
    id: dlg
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape
    width: Math.min(720, (parent?.width || 800) - 36)
    height: Math.min(540, (parent?.height || 600) - 36)
    padding: 0

    required property var symbols
    required property var watches
    required property var typeFormatter // function(row) -> string

    signal watchAdded(var row, string dtype)
    signal manualWatchAdded(real addrVal, string dtype, int countVal)
    signal sourceRequested(var row)
    signal manualWatchRequested()

    property var expandedMap: ({})
    property int selectedIndex: 0

    function directChildrenOf(parentName) {
        if (!parentName) return []
        const out = []
        const seen = {}
        for (const s of (symbols || [])) {
            const sn = String(s.watch_name || s.name || "")
            if (!sn || sn === parentName || seen[sn]) continue
            let rest = ""
            if (sn.startsWith(parentName + ".")) rest = sn.slice(parentName.length + 1)
            else if (sn.startsWith(parentName + "->")) rest = sn.slice(parentName.length + 2)
            else continue
            if (rest.includes(".") || rest.includes("->")) continue
            seen[sn] = true
            out.push(s)
        }
        return out
    }

    function shortLeaf(fullName, depth) {
        if (depth <= 0) return fullName
        const i1 = fullName.lastIndexOf(".")
        const i2 = fullName.lastIndexOf("->")
        const m = Math.max(i1, i2)
        if (m < 0) return fullName
        return m === i2 ? ("->" + fullName.slice(m + 2)) : fullName.slice(m + 1)
    }

    readonly property var childCountMap: {
        const m = {}
        for (const s of (symbols || [])) {
            const sn = String(s.watch_name || s.name || "")
            const i1 = sn.lastIndexOf(".")
            const i2 = sn.lastIndexOf("->")
            const idx = Math.max(i1, i2)
            if (idx > 0) {
                const parent = sn.slice(0, idx)
                m[parent] = (m[parent] || 0) + 1
            }
        }
        return m
    }

    readonly property var treeRows: {
        const key = searchField.text.trim().toLowerCase()
        const rows = []
        const exp = expandedMap
        const all = symbols || []
        if (key) {
            for (const s of all) {
                const sn = String(s.watch_name || s.name || "")
                const addrStr = typeof s.addr === "number"
                    ? ("0x" + s.addr.toString(16).toUpperCase().padStart(8, "0"))
                    : String(s.addr || "")
                if (sn.toLowerCase().includes(key) || addrStr.toLowerCase().includes(key) ||
                    String(s.dtype || "").toLowerCase().includes(key) ||
                    String(s.decl_file || "").toLowerCase().includes(key)) {
                    rows.push({row: s, key: sn, depth: 0, expandable: false, expanded: false})
                    if (rows.length >= 300) break
                }
            }
            return rows
        }
        function walk(s, depth) {
            const sn = String(s.watch_name || s.name || "")
            const hasKids = (childCountMap[sn] || 0) > 0 && depth < 4
            const isExp = hasKids && !!exp[sn]
            rows.push({row: s, key: sn, depth: depth, expandable: hasKids, expanded: isExp})
            if (isExp) {
                for (const k of directChildrenOf(sn)) walk(k, depth + 1)
            }
        }
        const roots = all.filter(s => !s.member)
        for (let i = 0; i < Math.min(roots.length, 400); ++i) walk(roots[i], 0)
        return rows
    }

    function toggleExpand(k) {
        const copy = Object.assign({}, expandedMap)
        copy[k] = !copy[k]
        expandedMap = copy
    }

    function pickDefaultType(row) {
        const valid = ["u8", "i8", "u16", "i16", "u32", "i32", "f32", "f64"]
        if (row.dtype && valid.includes(row.dtype)) return row.dtype
        const sz = Number(row.size || 0)
        if (sz === 8) return "f64"
        if (sz === 4) return "u32"
        if (sz === 2) return "u16"
        return "u8"
    }

    function formatTypeCol(row) {
        const dt = String(row.dtype || "")
        if (row.is_struct || dt === "struct" || dt === "union") return dt || "struct"
        const validScalars = ["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "f32", "f64", "bool"]
        if (!validScalars.includes(dt)) return "u8"
        const base = dlg.typeFormatter(row) || dt
        const sz = Number(row.size || 0)
        const elemBytes = Number(dt.slice(1)) / 8 || 1
        const cnt = row.count ? Number(row.count) : (sz > elemBytes ? Math.floor(sz / elemBytes) : 1)
        if (cnt > 1 && !base.includes("[")) return base + "[" + cnt + "]"
        return base
    }

    function addRowItem(entry) {
        if (!entry || !entry.row) return
        const row = entry.row
        const dtype = pickDefaultType(row)
        dlg.watchAdded(row, dtype)
    }

    function addManualOrSymbol() {
        const raw = manualInput.text.trim()
        if (!raw) {
            if (selectedIndex >= 0 && selectedIndex < treeRows.length) addRowItem(treeRows[selectedIndex])
            return
        }
        const chosenType = manualTypeBox.currentText
        const cnt = Math.max(1, Math.min(64, Math.round(manualCountSpin.value)))
        if (/^0x[0-9a-f_]+$/i.test(raw) || /^[0-9]+$/.test(raw)) {
            const addr = /^0x/i.test(raw) ? parseInt(raw.replace(/_/g, ""), 16) : parseInt(raw, 10)
            if (isFinite(addr) && addr >= 0 && addr <= 0xFFFFFFFF) {
                const dt = chosenType === "auto" ? "u32" : chosenType
                dlg.manualWatchAdded(addr, dt, cnt)
                manualInput.text = ""
                return
            }
        }
        // Match by symbol name
        const match = (symbols || []).find(s => (s.watch_name || s.name) === raw)
            || (symbols || []).find(s => String(s.watch_name || s.name || "").toLowerCase() === raw.toLowerCase())
        if (match) {
            const dt = chosenType === "auto" ? pickDefaultType(match) : chosenType
            dlg.watchAdded(match, dt)
            manualInput.text = ""
        }
    }

    onOpened: {
        selectedIndex = 0
        searchField.forceActiveFocus()
        searchField.selectAll()
    }

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.winBg
        border.width: 1
        border.color: Theme.glassBorder
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Title bar: "变量索引 — Live Debug" + "×" (Screenshot 5)
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 38
            radius: Theme.radiusLg
            color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 12; color: Theme.headBg }
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.5) }
            Label {
                anchors.centerIn: parent
                text: "变量索引 — Live Debug"
                color: Theme.fg
                font.pixelSize: 13
                font.bold: true
            }
            PillButton {
                anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                compact: true; variant: "ghost"
                implicitWidth: 24; implicitHeight: 24; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.close()
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 14
            spacing: 10

            // Top search bar
            ThemedTextField {
                id: searchField
                Layout.fillWidth: true
                implicitHeight: 34
                placeholderText: "搜索符号 (Ctrl+K)…"
                onTextChanged: dlg.selectedIndex = 0
                Keys.onDownPressed: dlg.selectedIndex = Math.min(dlg.treeRows.length - 1, dlg.selectedIndex + 1)
                Keys.onUpPressed: dlg.selectedIndex = Math.max(0, dlg.selectedIndex - 1)
                Keys.onReturnPressed: {
                    if (dlg.selectedIndex >= 0 && dlg.selectedIndex < dlg.treeRows.length) {
                        dlg.addRowItem(dlg.treeRows[dlg.selectedIndex])
                    }
                }
                Keys.onEscapePressed: dlg.close()
            }

            // 4-column clean DWARF tree table (符号 | 地址 | 大小 | 类型)
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.radiusSm
                color: Theme.plotBg
                border.color: Theme.withAlpha(Theme.border, 0.55)
                clip: true

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 0

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 28
                        color: Theme.headBg
                        Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.45) }
                        RowLayout {
                            anchors { fill: parent; leftMargin: 12; rightMargin: 12 }
                            spacing: 8
                            Label { Layout.fillWidth: true; text: "符号"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                            Label { Layout.preferredWidth: 108; text: "地址"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                            Label { Layout.preferredWidth: 56; text: "大小"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                            Label { Layout.preferredWidth: 112; text: "类型"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                        }
                    }

                    ListView {
                        id: symList
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: dlg.treeRows
                        currentIndex: dlg.selectedIndex
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        delegate: Rectangle {
                            id: symRow
                            required property var modelData
                            required property int index
                            readonly property var r: modelData.row
                            readonly property bool selected: dlg.selectedIndex === index
                            readonly property bool alreadyWatched: (dlg.watches || []).some(w => (w.watch_name || w.name) === modelData.key)

                            width: symList.width
                            height: 28
                            radius: 6
                            color: selected ? Theme.selBg
                                 : rowMa.containsMouse ? Theme.withAlpha(Theme.hover, 0.55)
                                 : (index % 2 ? Theme.withAlpha(Theme.headBg, 0.35) : "transparent")

                            RowLayout {
                                anchors { fill: parent; leftMargin: 12 + modelData.depth * 14; rightMargin: 12 }
                                spacing: 8

                                Label {
                                    visible: modelData.expandable
                                    text: modelData.expanded ? "▾" : "▸"
                                    color: Theme.muted
                                    font.pixelSize: 11
                                    MouseArea {
                                        anchors.fill: parent; anchors.margins: -5
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: dlg.toggleExpand(modelData.key)
                                    }
                                }
                                Item { visible: !modelData.expandable; width: 10; height: 1 }

                                Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideMiddle
                                    textFormat: Text.PlainText
                                    font.pixelSize: 12
                                    color: symRow.selected ? Theme.containerText
                                         : symRow.alreadyWatched ? Theme.accent
                                         : Theme.fg
                                    text: (r.binding === "STB_LOCAL" ? "[静态] " : "") + dlg.shortLeaf(modelData.key, modelData.depth)
                                }
                                Label {
                                    Layout.preferredWidth: 108
                                    font.family: "monospace"
                                    font.pixelSize: 12
                                    color: symRow.selected ? Theme.containerText : Theme.muted
                                    text: typeof r.addr === "number"
                                        ? ("0x" + r.addr.toString(16).toUpperCase().padStart(8, "0"))
                                        : String(r.addr || "")
                                }
                                Label {
                                    Layout.preferredWidth: 56
                                    font.family: "monospace"
                                    font.pixelSize: 12
                                    color: symRow.selected ? Theme.containerText : Theme.muted
                                    text: r.size !== undefined ? String(r.size) : "0"
                                }
                                Label {
                                    Layout.preferredWidth: 112
                                    elide: Text.ElideRight
                                    font.family: "monospace"
                                    font.pixelSize: 12
                                    color: symRow.selected ? Theme.containerText : Theme.fg
                                    text: dlg.formatTypeCol(r)
                                }
                            }

                            MouseArea {
                                id: rowMa
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                onClicked: mouse => {
                                    dlg.selectedIndex = index
                                    if (mouse.button === Qt.RightButton) symMenu.popup()
                                }
                                onDoubleClicked: {
                                    dlg.selectedIndex = index
                                    dlg.addRowItem(modelData)
                                }
                            }

                            ThemedMenu {
                                id: symMenu
                                ThemedMenuItem { text: "添加到监视列表"; onTriggered: dlg.addRowItem(modelData) }
                                ThemedMenuItem {
                                    visible: !!symRow.r.decl_file && symRow.r.decl_line > 0
                                    text: "查看源码声明"
                                    onTriggered: dlg.sourceRequested(symRow.r)
                                }
                            }
                        }

                        Label {
                            anchors.centerIn: parent
                            visible: symList.count === 0
                            text: "没有匹配的 ELF 符号"
                            color: Theme.muted
                            font.pixelSize: 12
                        }
                    }
                }
            }

            // Bottom inline manual-add bar: "[地址 0x20000000 或符号] [auto ▾] × [1 ⇕] [添加]" (Screenshot 5)
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                ThemedTextField {
                    id: manualInput
                    Layout.fillWidth: true
                    placeholderText: "地址 0x20000000 或符号"
                    onAccepted: dlg.addManualOrSymbol()
                }
                ThemedComboBox {
                    id: manualTypeBox
                    Layout.preferredWidth: 88
                    model: ["auto", "u8", "i8", "u16", "i16", "u32", "i32", "f32", "f64"]
                }
                Label { text: "×"; color: Theme.muted; font.pixelSize: 13 }
                ThemedSpinBox {
                    id: manualCountSpin
                    Layout.preferredWidth: 78
                    from: 1; to: 64; stepSize: 1; decimals: 0; value: 1
                }
                PillButton {
                    compact: true
                    variant: "primary"
                    implicitWidth: 68
                    text: "添加"
                    onClicked: dlg.addManualOrSymbol()
                }
            }
        }
    }
}
