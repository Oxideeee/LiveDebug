import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_dialogs.py::SymbolPaletteDialog (Screenshot 5)
Popup {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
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
    property var pickCallback: null
    property string customTitle: ""

    function openForPick(titleText, cb) {
        customTitle = titleText || ""
        pickCallback = cb || null
        open()
    }

    function parentOfName(sn) {
        if (!sn) return ""
        if (sn.startsWith("*")) return sn.slice(1)
        const i1 = sn.lastIndexOf(".")
        const i2 = sn.lastIndexOf("->")
        const i3 = sn.lastIndexOf("[")
        const m = Math.max(i1, i2, i3)
        if (m <= 0) return ""
        let p = sn.slice(0, m)
        if (p.startsWith("(") && p.endsWith(")")) p = p.slice(1, -1)
        return p
    }

    function arrayIndexOf(sn) {
        const m = /\[(\d+)\]$/.exec(sn)
        return m ? Number(m[1]) : -1
    }

    // Pre-indexed parent -> direct children map (O(1) lookup, supports ., ->, [i], *ptr, numeric array order)
    readonly property var childrenByParent: {
        const map = Object.create(null)
        const seen = Object.create(null)
        for (const s of (symbols || [])) {
            if (!s.member) continue
            const sn = String(s.watch_name || s.name || "")
            const p = parentOfName(sn)
            if (!p) continue
            const uniq = p + "\n" + sn
            if (seen[uniq]) continue
            seen[uniq] = true
            if (!map[p]) map[p] = []
            map[p].push(s)
        }
        for (const k in map) {
            const arr = map[k]
            if (arr.length > 1 && arrayIndexOf(String(arr[0].watch_name || arr[0].name || "")) >= 0) {
                arr.sort((a, b) => arrayIndexOf(String(a.watch_name || a.name || "")) - arrayIndexOf(String(b.watch_name || b.name || "")))
            }
        }
        return map
    }

    function directChildrenOf(parentRow, parentName) {
        if (!parentName) return []
        const indexed = childrenByParent[parentName]
        if (indexed && indexed.length > 0) return indexed
        // Fallback for scalar arrays without DWARF member entries (matches Python core.py::children_of)
        const dt = String(parentRow?.dtype || "")
        const elemW = ({u8:1,i8:1,u16:2,i16:2,u32:4,i32:4,f32:4,u64:8,i64:8,f64:8})[dt] || 0
        const cnt = Number(parentRow?.count || 1)
        if (!parentRow?.is_struct && elemW > 0 && cnt > 1) {
            const baseAddr = typeof parentRow.addr === "number" ? parentRow.addr : parseInt(String(parentRow.addr || "0"), 16)
            const out = []
            const lim = Math.min(cnt, 64)
            for (let i = 0; i < lim; ++i) {
                const elemAddr = isFinite(baseAddr) ? ((baseAddr + i * elemW) >>> 0) : 0
                out.push({
                    name: parentName + "[" + i + "]",
                    addr: "0x" + elemAddr.toString(16).toUpperCase().padStart(8, "0"),
                    size: elemW,
                    dtype: dt,
                    count: 1,
                    member: true,
                    decl_file: parentRow.decl_file,
                    decl_line: parentRow.decl_line
                })
            }
            return out
        }
        return []
    }

    function isExpandableRow(row, key, depth) {
        if (depth >= 8 || !key) return false
        if (childrenByParent[key] && childrenByParent[key].length > 0) return true
        const dt = String(row?.dtype || "")
        return !row?.is_struct && Number(row?.count || 1) > 1 && ["u8","i8","u16","i16","u32","i32","u64","i64","f32","f64"].includes(dt)
    }

    function shortLeaf(fullName, depth) {
        if (depth <= 0) return fullName
        if (fullName.startsWith("*")) return fullName
        const i1 = fullName.lastIndexOf(".")
        const i2 = fullName.lastIndexOf("->")
        const i3 = fullName.lastIndexOf("[")
        const m = Math.max(i1, i2, i3)
        if (m < 0) return fullName
        if (m === i2) return "->" + fullName.slice(m + 2)
        if (m === i1) return fullName.slice(m + 1)
        return fullName.slice(m)
    }

    readonly property var treeRows: {
        const key = searchField.text.trim().toLowerCase()
        const rows = []
        const exp = expandedMap
        const all = symbols || []
        function walk(s, depth) {
            const sn = String(s.watch_name || s.name || "")
            const hasKids = isExpandableRow(s, sn, depth)
            const isExp = hasKids && !!exp[sn]
            rows.push({row: s, key: sn, depth: depth, expandable: hasKids, expanded: isExp})
            if (isExp) {
                for (const k of directChildrenOf(s, sn)) walk(k, depth + 1)
            }
        }
        if (key) {
            let matchCount = 0
            const matchedRoots = Object.create(null)
            // First show matching root symbols as full expandable trees (1:1 Python SymbolPaletteDialog)
            for (const s of all) {
                if (s.member) continue
                const sn = String(s.watch_name || s.name || "")
                const addrStr = typeof s.addr === "number"
                    ? ("0x" + s.addr.toString(16).toUpperCase().padStart(8, "0"))
                    : String(s.addr || "")
                if (sn.toLowerCase().includes(key) || addrStr.toLowerCase().includes(key) ||
                    String(s.dtype || "").toLowerCase().includes(key) ||
                    String(s.decl_file || "").toLowerCase().includes(key)) {
                    matchedRoots[sn] = true
                    walk(s, 0)
                    if (++matchCount >= 300) return rows
                }
            }
            // Then show matching member symbols whose root did not already match (e.g. searching "Yaw" finds VQF_INS.Yaw)
            for (const s of all) {
                if (!s.member) continue
                const sn = String(s.watch_name || s.name || "")
                const rootName = sn.replace(/^\*/, "").split(/[.[\->]/)[0]
                if (matchedRoots[rootName]) continue
                const addrStr = typeof s.addr === "number"
                    ? ("0x" + s.addr.toString(16).toUpperCase().padStart(8, "0"))
                    : String(s.addr || "")
                if (sn.toLowerCase().includes(key) || addrStr.toLowerCase().includes(key) ||
                    String(s.dtype || "").toLowerCase().includes(key) ||
                    String(s.decl_file || "").toLowerCase().includes(key)) {
                    walk(s, 0)
                    if (++matchCount >= 300) break
                }
            }
            return rows
        }
        for (let i = 0; i < all.length; ++i) {
            if (!all[i].member) walk(all[i], 0)
        }
        return rows
    }

    function moveSelection(step) {
        if (!treeRows.length) return
        selectedIndex = Math.max(0, Math.min(treeRows.length - 1, selectedIndex + step))
        symList.positionViewAtIndex(selectedIndex, ListView.Contain)
    }
    function toggleExpand(k) {
        const copy = Object.assign({}, expandedMap)
        copy[k] = !copy[k]
        expandedMap = copy
    }
    function setSearchText(txt) {
        searchField.text = txt
        selectedIndex = 0
    }
    function caretPointForKey(key) {
        symList.forceLayout()
        const idx = treeRows.findIndex(r => r.key === key)
        if (idx < 0) return []
        symList.positionViewAtIndex(idx, ListView.Contain)
        symList.forceLayout()
        const item = symList.itemAtIndex(idx)
        if (!item) return []
        const p = item.caretCenter()
        return p ? [p.x, p.y] : []
    }
    function hasVisibleKey(key) {
        return treeRows.some(r => r.key === key)
    }

    function pickDefaultType(row) {
        if (row.is_struct || row.dtype === "struct" || row.dtype === "union" || row.dtype === "array")
            return row.dtype || "struct"
        if (row.is_ptr || row.dtype === "ptr")
            return Number(row.size || 4) === 8 ? "u64" : "u32"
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
        if (dt === "array") return "array[" + Number(row.count || 0) + "]"
        if (row.is_ptr || dt === "ptr") return "ptr"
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
        selectRow(row, pickDefaultType(row))
    }
    function selectRow(row, dtype) {
        if (typeof dlg.pickCallback === "function") {
            const cb = dlg.pickCallback
            dlg.pickCallback = null
            dlg.customTitle = ""
            dlg.close()
            cb(row, dtype)
            return
        }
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
                if (typeof dlg.pickCallback === "function") {
                    selectRow({name:"@0x"+addr.toString(16).toUpperCase().padStart(8,"0"), addr:addr,
                               manual:true, dtype:dt, count:cnt, size:cnt*Number(dt.slice(1))/8},dt)
                } else dlg.manualWatchAdded(addr, dt, cnt)
                manualInput.text = ""
                return
            }
        }
        // Match by symbol name
        const match = (symbols || []).find(s => (s.watch_name || s.name) === raw)
            || (symbols || []).find(s => String(s.watch_name || s.name || "").toLowerCase() === raw.toLowerCase())
        if (match) {
            const dt = chosenType === "auto" ? pickDefaultType(match) : chosenType
            selectRow(match, dt)
            manualInput.text = ""
        }
    }

    onClosed: {
        pickCallback = null
        customTitle = ""
    }
    onOpened: {
        selectedIndex = 0
        symList.positionViewAtBeginning()
        searchField.forceActiveFocus()
        searchField.selectAll()
    }

    background: GlassPanel {}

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
                text: (dlg.customTitle || "变量索引") + " — Live Debug"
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
                Keys.onDownPressed: dlg.moveSelection(1)
                Keys.onUpPressed: dlg.moveSelection(-1)
                Keys.onRightPressed: {
                    const cur = dlg.treeRows[dlg.selectedIndex]
                    if (cur && cur.expandable && !cur.expanded) dlg.toggleExpand(cur.key)
                }
                Keys.onLeftPressed: {
                    const cur = dlg.treeRows[dlg.selectedIndex]
                    if (cur && cur.expanded) dlg.toggleExpand(cur.key)
                }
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

                // Single shared context menu hosted outside ListView delegates (prevents Qt 6.9 QQuickMenu incubator SIGSEGV)
                ThemedMenu {
                    id: symMenu
                    property var targetModel: null
                    readonly property var targetRow: targetModel ? targetModel.row : ({})
                    ThemedMenuItem {
                        text: dlg.pickCallback ? "绑定到当前窗口" : "添加到变量胶囊"
                        onTriggered: if (symMenu.targetModel) dlg.addRowItem(symMenu.targetModel)
                    }
                    ThemedMenuItem {
                        visible: !!symMenu.targetRow.decl_file && symMenu.targetRow.decl_line > 0
                        text: "查看源码声明"
                        onTriggered: if (symMenu.targetModel) dlg.sourceRequested(symMenu.targetRow)
                    }
                }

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

                    TreeListView {
                        id: symList
                        objectName: "symbolTreeList"
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        rowHeight: 28
                        rows: dlg.treeRows
                        resetKey: searchField.text
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        delegate: Rectangle {
                            id: symRow
                            required property var modelData
                            required property int index
                            readonly property var r: modelData.row
                            readonly property bool selected: dlg.selectedIndex === index
                            readonly property bool alreadyWatched: (dlg.watches || []).some(w => (w.watch_name || w.name) === modelData.key)
                            function caretCenter() { return caretBox.mapToItem(null, caretBox.width * 0.5, caretBox.height * 0.5) }

                            width: symList.width
                            height: symList.rowHeight
                            radius: 6
                            color: selected ? Theme.selBg
                                 : rowMa.containsMouse ? Theme.withAlpha(Theme.hover, 0.55)
                                 : (index % 2 ? Theme.withAlpha(Theme.headBg, 0.35) : "transparent")

                            // Row click/double-click/context menu placed BELOW the expand arrow hit target (z: 0)
                            MouseArea {
                                id: rowMa
                                anchors.fill: parent
                                z: 0
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                onClicked: mouse => {
                                    dlg.selectedIndex = index
                                    if (mouse.button === Qt.RightButton) {
                                        symMenu.targetModel = modelData
                                        symMenu.popup(symRow, mouse.x, mouse.y)
                                    }
                                }
                                onDoubleClicked: {
                                    dlg.selectedIndex = index
                                    dlg.addRowItem(modelData)
                                }
                            }

                            RowLayout {
                                anchors { fill: parent; leftMargin: 8 + Math.min(modelData.depth, 7) * 14; rightMargin: 12 }
                                z: 1
                                spacing: 6

                                Item {
                                    id: caretBox
                                    Layout.preferredWidth: 20
                                    Layout.fillHeight: true
                                    Label {
                                        anchors.centerIn: parent
                                        visible: modelData.expandable
                                        text: modelData.expanded ? "▾" : "▸"
                                        color: expandMa.containsMouse ? Theme.primary : Theme.muted
                                        font.pixelSize: 12
                                    }
                                    MouseArea {
                                        id: expandMa
                                        anchors.fill: parent
                                        visible: modelData.expandable
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: mouse => {
                                            mouse.accepted = true
                                            dlg.selectedIndex = index
                                            dlg.toggleExpand(modelData.key)
                                        }
                                        onDoubleClicked: mouse => {
                                            mouse.accepted = true
                                        }
                                    }
                                }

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
                                    text: r.is_dynamic_ptr
                                        ? ("动态 (" + (r.deref_offsets || []).slice(-2).map(o => "+0x" + Number(o).toString(16).toUpperCase()).join("→") + ")")
                                        : (typeof r.addr === "number"
                                            ? ("0x" + r.addr.toString(16).toUpperCase().padStart(8, "0"))
                                            : String(r.addr || ""))
                                }
                                Label {
                                    Layout.preferredWidth: 56
                                    font.family: "monospace"
                                    font.pixelSize: 12
                                    color: symRow.selected ? Theme.containerText : Theme.muted
                                    text: Number(r.bit_size || 0) > 0 ? (r.bit_size + "b") : (r.size !== undefined ? String(r.size) : "0")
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
