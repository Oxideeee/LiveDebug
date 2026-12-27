import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_hud.py::HudWatchOverlay (Screenshots 0, 4, 5, 6, 7)
Rectangle {
    id: hud
    required property QtObject backend
    required property var watches
    required property var symbols
    required property bool live
    required property bool hardwareConnected
    required property int tick
    required property var valueFormatter
    required property var typeFormatter
    required property var formats
    property var windowBadgesFor: null // function(name) -> ["波1", "3D1", ...]

    property bool mathMode: false
    property var mathTargets: []
    signal transferRequested(var watch, var destination, bool copyOutput)
    property string selectedMath: ""
    function selectMath(w) {
        if (!mathMode) return
        selectedMath = w.name
        forceActiveFocus()
    }
    onWatchesChanged: if (mathMode && !watches.some(w => w.name === selectedMath)) selectedMath = ""
    Keys.onDeletePressed: event => {
        const w = mathMode && !collapsed && watches.find(w => w.name === selectedMath)
        event.accepted = !!w
        if (w) removeRequested(w)
    }
    property bool closable: mathMode
    property bool aiMode: false
    property string titleText: aiMode ? "AI 变量" : "变量"
    signal dragVariable(var row, point pos, bool release)
    signal cancelVariable()
    signal openSymbolPalette()
    signal openManualWatch()
    signal openHistoryRequested()
    signal setTrigger(var watch)
    signal mathRequested(var watch)
    signal hideRequested()
    signal writeRequested(var watch, string newValueText)
    signal watchColorPicked(var watch, string hexColor)
    signal visibilityToggled(var watch)
    signal formatChanged(var watch, string fmt)
    signal subplotAssigned(var watch, int paneIndex)
    signal normalizeToggled(var watch)
    signal bindPoseRequested(string slot, var watch)
    signal childWatchAdded(var symRow)
    signal childWatchRemoved(string fullName)
    signal watchReordered(int fromIndex, int toIndex)
    signal jumpMemoryRequested(var watch)
    signal sourceRequested(var watch)
    signal removeRequested(var watch)
    signal clearPlotsRequested()
    signal importCsvRequested()
    signal exportCsvRequested()
    signal positionCommitted(int hx, int hy, bool collapsed)

    property bool collapsed: true
    property real savedX: 16
    property real savedY: 44
    property var expandedMap: ({})
    property var colorTargetWatch: null
    property var menuTargetRow: null
    property var menuTargetItem: null
    readonly property var fallbackColors: ["#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1", "#FDD663"]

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

    function directChildren(parentSym) {
        const pname = String(parentSym.watch_name || parentSym.name || "")
        if (!pname) return []
        const indexed = childrenByParent[pname]
        if (indexed && indexed.length > 0) return indexed
        // Synthesize [0]..[count-1] for scalar arrays (manual watches, non-DWARF arrays, etc.)
        const dt = String(parentSym.dtype || "")
        const elemW = ({u8:1,i8:1,u16:2,i16:2,u32:4,i32:4,f32:4,u64:8,i64:8,f64:8})[dt] || 0
        const cnt = Number(parentSym.count || 1)
        if (!parentSym.is_struct && elemW > 0 && cnt > 1) {
            const baseAddr = parseAddr(parentSym)
            const out = []
            const lim = Math.min(cnt, 64)
            for (let i = 0; i < lim; ++i) {
                if (parentSym.is_dynamic_ptr && parentSym.deref_offsets && parentSym.deref_offsets.length > 0) {
                    const nextOffs = parentSym.deref_offsets.slice()
                    nextOffs[nextOffs.length - 1] = Number(nextOffs[nextOffs.length - 1] || 0) + i * elemW
                    out.push({
                        name: pname + "[" + i + "]",
                        addr: 0,
                        size: elemW,
                        dtype: dt,
                        count: 1,
                        is_dynamic_ptr: true,
                        ptr_root: parentSym.ptr_root,
                        deref_offsets: nextOffs
                    })
                } else {
                    out.push({
                        name: pname + "[" + i + "]",
                        addr: (baseAddr + i * elemW) >>> 0,
                        size: elemW,
                        dtype: dt,
                        count: 1,
                        manual: true
                    })
                }
            }
            return out
        }
        return []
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

    function parseAddr(w) {
        if (typeof w.addr === "number") return w.addr >>> 0
        const v = parseInt(String(w.addr || "0"), 16)
        return isFinite(v) ? (v >>> 0) : 0
    }

    function resolveAddr(w) {
        if (w.is_dynamic_ptr) {
            let cur = parseAddr({addr: w.ptr_root})
            const offs = w.deref_offsets || []
            if (!cur || !offs.length) return 0
            for (let i = 0; i < offs.length; ++i) {
                const hex = backend.readRawHex(cur, 4)
                if (!hex || hex.length < 8) return 0
                const b = hexToBytes(hex)
                const ptr = (b[0] | (b[1] << 8) | (b[2] << 16) | (b[3] << 24)) >>> 0
                if (ptr === 0 || ptr === 0xFFFFFFFF) return 0
                cur = (ptr + Number(offs[i] || 0)) >>> 0
            }
            return cur
        }
        return parseAddr(w)
    }

    function hexToBytes(hexStr) {
        const out = []
        for (let i = 0; i + 1 < hexStr.length; i += 2) {
            out.push(parseInt(hexStr.slice(i, i + 2), 16) & 0xFF)
        }
        return out
    }

    function formatLiveScalar(w, bytes) {
        if (!bytes || bytes.length === 0) return "—"
        const dtype = String(w.dtype || "u8")
        if (w.is_ptr || dtype === "ptr") {
            if (bytes.length >= 4) {
                const p = (bytes[0] | (bytes[1] << 8) | (bytes[2] << 16) | (bytes[3] << 24)) >>> 0
                return p === 0 ? "NULL" : ("0x" + p.toString(16).toUpperCase().padStart(8, "0"))
            }
            return "—"
        }
        const elemSize = Math.max(1, Number(dtype.slice(1)) / 8 || 1)
        const count = Math.max(1, Math.min(Math.floor(bytes.length / elemSize), Number(w.count || Math.floor((w.size || elemSize) / elemSize) || 1)))
        const dv = new DataView(new ArrayBuffer(bytes.length))
        for (let i = 0; i < bytes.length; ++i) dv.setUint8(i, bytes[i])
        const vals = []
        const lim = Math.min(count, 2)
        for (let i = 0; i < lim; ++i) {
            const off = i * elemSize
            if (off + elemSize > bytes.length) break
            let v = 0
            if (dtype === "f32") v = dv.getFloat32(off, true)
            else if (dtype === "f64") v = dv.getFloat64(off, true)
            else if (dtype === "i8") v = dv.getInt8(off)
            else if (dtype === "u8") v = dv.getUint8(off)
            else if (dtype === "i16") v = dv.getInt16(off, true)
            else if (dtype === "u16") v = dv.getUint16(off, true)
            else if (dtype === "i32") v = dv.getInt32(off, true)
            else if (dtype === "u32") v = dv.getUint32(off, true)
            else v = dv.getUint8(off)
            if (dtype === "f32" || dtype === "f64") {
                if (!isFinite(v)) vals.push("NaN")
                else {
                    const av = Math.abs(v)
                    vals.push((av > 0 && (av < 1e-4 || av >= 1e7)) ? v.toExponential(4) : String(Number(v.toPrecision(7))))
                }
            } else {
                vals.push(String(v))
            }
        }
        if (count > 1) return "[" + vals.join(", ") + (count > lim ? ", .." : "]")
        return vals[0] || "—"
    }

    function readStructHexPreview(w) {
        const addr = resolveAddr(w)
        if (!addr) return w.is_dynamic_ptr ? "NULL" : "—"
        const hex = backend.readRawHex(addr, Math.min(8, Math.max(4, Number(w.size || 8))))
        if (!hex) return "—"
        const pairs = []
        for (let i = 0; i + 1 < Math.min(hex.length, 8); i += 2) pairs.push(hex.slice(i, i + 2))
        return pairs.join(" ") + (Number(w.size || 0) > 4 ? " …" : "")
    }

    function readChildLiveValue(w) {
        const addr = resolveAddr(w)
        if (!addr) return w.is_dynamic_ptr ? "NULL" : hud.typeFormatter(w)
        const sz = Math.max(1, Math.min(32, Number(w.size || 4)))
        if (w.is_struct || w.dtype === "struct" || w.dtype === "union" || w.dtype === "array") return readStructHexPreview(w)
        const hex = backend.readRawHex(addr, sz)
        if (!hex) return "—"
        return formatLiveScalar(w, hexToBytes(hex))
    }

    readonly property var flatRows: {
        const rows = []
        const exp = expandedMap
        function walk(item, depth, isRoot, rootIdx) {
            const key = String(item.watch_name || item.name || "")
            const kids = depth < 8 ? directChildren(item) : []
            const canExp = kids.length > 0
            const isExp = canExp && !!exp[key]
            rows.push({
                item: item,
                key: key,
                depth: depth,
                isRoot: isRoot,
                rootIdx: rootIdx,
                expandable: canExp,
                expanded: isExp
            })
            if (isExp) {
                for (const k of kids) walk(k, depth + 1, false, rootIdx)
            }
        }
        for (let i = 0; i < (watches || []).length; ++i) {
            walk(watches[i], 0, true, i)
        }
        return rows
    }

    function toggleExpand(key, index = -1) {
        const copy = Object.assign({}, expandedMap)
        copy[key] = !copy[key]
        treeList.anchorIndex = index
        expandedMap = copy
        treeList.anchorIndex = -1
    }
    function openRowMenu(idx) {
        treeList.forceLayout()
        const item = treeList.itemAtIndex(idx)
        if (!item) return false
        hud.selectMath(item.w)
        hud.menuTargetRow = item.modelData
        hud.menuTargetItem = item
        const menu = hud.mathMode ? mathMenu : rowMenu
        menu.popup(item, Math.min(180, item.width * 0.65), item.height * 0.5)
        return true
    }
    function closeRowMenu(idx) {
        mathMenu.close()
        rowMenu.close()
    }
    function caretPointForKey(key) {
        treeList.forceLayout()
        const idx = flatRows.findIndex(r => r.key === key)
        if (idx < 0) return []
        treeList.positionViewAtIndex(idx, ListView.Contain)
        treeList.forceLayout()
        const item = treeList.itemAtIndex(idx)
        if (!item) return []
        const p = item.caretCenter()
        return p ? [p.x, p.y] : []
    }
    function dragStartPoint(key) {
        const idx = flatRows.findIndex(r => r.key === key)
        if (idx < 0) return []
        treeList.positionViewAtIndex(idx,ListView.Contain)
        treeList.forceLayout()
        const item = treeList.itemAtIndex(idx)
        if (!item) return []
        const p = item.mapToItem(null,90,item.height/2)
        return [p.x,p.y]
    }
    function hasVisibleKey(key) {
        return flatRows.some(r => r.key === key)
    }

    readonly property int expandedWidth: 316
    readonly property int expandedHeight: {
        const n = flatRows.length
        const listH = n === 0 ? 52 : Math.min(n, 14) * 30 + 12
        return Math.min(548, 38 + listH + (mathMode ? 0 : 40))
    }

    x: Math.max(8, Math.min(savedX, Math.max(8, (parent?.width || 900) - width - 8)))
    y: Math.max(8, Math.min(savedY, Math.max(8, (parent?.height || 600) - height - 8)))
    width: collapsed ? 150 : expandedWidth
    height: collapsed ? 36 : expandedHeight
    radius: 16
    color: Theme.glassPopup
    border.width: 1
    border.color: aiMode ? Theme.withAlpha(Theme.primary,0.65) : Theme.glassBorder
    clip: true

    Behavior on width { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on height { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on color { ColorAnimation { duration: Theme.animMs } }

    ThemedColorDialog {
        id: rowColorDialog
        title: "选择曲线颜色"
        onAccepted: {
            if (hud.colorTargetWatch) hud.watchColorPicked(hud.colorTargetWatch, selectedColor.toString())
        }
    }

    ThemedMenu {
        id: mathMenu
        readonly property var target: hud.menuTargetRow?.item || ({})
        ThemedMenuItem {
            objectName: "mathSettings"
            text: "变量设置…"
            onTriggered: hud.mathRequested(mathMenu.target)
        }
        ThemedMenuItem {
            text: "添加到波形"
            enabled: !mathMenu.target.draft
            onTriggered: hud.subplotAssigned(mathMenu.target, 0)
        }
        ThemedMenuItem {
            text: "设为触发源…"
            enabled: !mathMenu.target.draft
            onTriggered: hud.setTrigger(mathMenu.target)
        }
        ThemedMenuItem {
            objectName: "mathDelete"
            text: mathMenu.target.draft ? "删除草稿    Delete" : "删除数学输出    Delete"
            onTriggered: hud.removeRequested(mathMenu.target)
        }
        Instantiator {
            model: hud.mathTargets.length * 2
            delegate: ThemedMenuItem {
                required property int index
                readonly property var destination: hud.mathTargets[Math.floor(index / 2)]
                readonly property bool copying: index % 2 === 0
                text: (copying ? "复制到 " : "移动到 ") + (destination?.titleText || "")
                enabled: !!destination && !(mathMenu.target.draft && destination.draft)
                onTriggered: hud.transferRequested(mathMenu.target, destination, copying)
            }
            onObjectAdded: (i, item) => mathMenu.addItem(item)
            onObjectRemoved: (i, item) => mathMenu.removeItem(item)
        }
    }

    // Single shared context menu hosted outside ListView delegates so rapid expand/collapse
    // model updates never cancel a half-incubated nested QQuickMenu (prevents Qt 6.9 SIGSEGV).
    ThemedMenu {
        id: rowMenu
        readonly property var targetW: hud.menuTargetRow ? hud.menuTargetRow.item : ({})
        readonly property bool targetIsRoot: !!(hud.menuTargetRow && hud.menuTargetRow.isRoot)
        readonly property int targetRootIdx: hud.menuTargetRow ? Number(hud.menuTargetRow.rootIdx) : -1
        ThemedMenuItem {
            visible: !hud.aiMode && !rowMenu.targetW.is_struct && Number(rowMenu.targetW.count || 1) === 1
            text: "设为触发源…"
            onTriggered: hud.setTrigger(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: !hud.aiMode && !rowMenu.targetW.is_struct && Number(rowMenu.targetW.count || 1) === 1
            text: "创建数学通道…"
            onTriggered: hud.mathRequested(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: !rowMenu.targetW.virtual && hud.hardwareConnected && !rowMenu.targetW.is_struct && Number(rowMenu.targetW.count || 1) <= 1
            text: "在线修改变量值…"
            onTriggered: {
                if (hud.menuTargetItem) hud.menuTargetItem.beginInlineEdit()
            }
        }
        ThemedMenu {
            id: fmtSubMenu
            enabled: rowMenu.targetIsRoot && !rowMenu.targetW.math
            title: "显示格式"
            Instantiator {
                model: hud.formats
                delegate: ThemedMenuItem {
                    required property string modelData
                    text: modelData
                    checkable: true
                    checked: (rowMenu.targetW.fmt || "auto") === modelData
                    onTriggered: if (hud.menuTargetRow) hud.formatChanged(rowMenu.targetW, modelData)
                }
                onObjectAdded: (i, item) => fmtSubMenu.insertItem(i, item)
                onObjectRemoved: (i, item) => fmtSubMenu.removeItem(item)
            }
        }
        ThemedMenu {
            enabled: !rowMenu.targetW.is_struct
            title: "分配到波形子图"
            ThemedMenuItem { text: "图 1"; onTriggered: if (hud.menuTargetRow) hud.subplotAssigned(rowMenu.targetW, 0) }
            ThemedMenuItem { text: "图 2"; onTriggered: if (hud.menuTargetRow) hud.subplotAssigned(rowMenu.targetW, 1) }
            ThemedMenuItem { text: "图 3"; onTriggered: if (hud.menuTargetRow) hud.subplotAssigned(rowMenu.targetW, 2) }
            ThemedMenuItem { text: "图 4"; onTriggered: if (hud.menuTargetRow) hud.subplotAssigned(rowMenu.targetW, 3) }
        }
        ThemedMenuItem {
            visible: rowMenu.targetIsRoot && !rowMenu.targetW.is_struct
            text: "切换归一化 (0–1)"
            onTriggered: if (hud.menuTargetRow) hud.normalizeToggled(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: rowMenu.targetIsRoot
            text: "更改曲线颜色…"
            onTriggered: {
                if (!hud.menuTargetRow) return
                hud.colorTargetWatch = rowMenu.targetW
                rowColorDialog.selectedColor = rowMenu.targetW.color || Theme.primary
                rowColorDialog.open()
            }
        }
        ThemedMenu {
            title: "绑定 3D 位姿"
            ThemedMenu {
                title: "位置"
                ThemedMenuItem { text: "X"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("px", rowMenu.targetW) }
                ThemedMenuItem { text: "Y"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("py", rowMenu.targetW) }
                ThemedMenuItem { text: "Z"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("pz", rowMenu.targetW) }
            }
            ThemedMenu {
                title: "姿态"
                ThemedMenuItem { text: "四元数 wxyz"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("q", rowMenu.targetW) }
                ThemedMenuItem { text: "欧拉角 RYP"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("e", rowMenu.targetW) }
                ThemedMenuItem { text: "旋转矩阵 3×3"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("r9", rowMenu.targetW) }
                ThemedMenuItem { text: "齐次矩阵 4×4"; onTriggered: if (hud.menuTargetRow) hud.bindPoseRequested("m4", rowMenu.targetW) }
            }
        }
        ThemedMenuSeparator {}
        ThemedMenuItem {
            visible: !rowMenu.targetIsRoot
            text: "添加到变量胶囊"
            onTriggered: hud.childWatchAdded(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: rowMenu.targetIsRoot && !rowMenu.targetW.math && rowMenu.targetRootIdx > 0
            text: "上移一项"
            onTriggered: if (rowMenu.targetRootIdx > 0) hud.watchReordered(rowMenu.targetRootIdx, rowMenu.targetRootIdx - 1)
        }
        ThemedMenuItem {
            visible: rowMenu.targetIsRoot && !rowMenu.targetW.math && rowMenu.targetRootIdx >= 0 && rowMenu.targetRootIdx + 1 < (hud.watches || []).length
            text: "下移一项"
            onTriggered: if (rowMenu.targetRootIdx >= 0) hud.watchReordered(rowMenu.targetRootIdx, rowMenu.targetRootIdx + 1)
        }
        ThemedMenuItem {
            visible: !rowMenu.targetW.virtual
            text: "在内存视图中查看地址"
            onTriggered: if (hud.menuTargetRow) hud.jumpMemoryRequested(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: !!rowMenu.targetW.decl_file && rowMenu.targetW.decl_line > 0
            text: "查看源码声明"
            onTriggered: if (hud.menuTargetRow) hud.sourceRequested(rowMenu.targetW)
        }
        ThemedMenuItem {
            visible: rowMenu.targetIsRoot
            text: "移除监视项"
            onTriggered: if (hud.menuTargetRow) hud.removeRequested(rowMenu.targetW)
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0.0; color: Theme.withAlpha(Theme.primary, Theme.isDark ? 0.08 : 0.06) }
            GradientStop { position: 0.45; color: "transparent" }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Draggable header ("⋮ 变量  +  ▸/▾") — "+" stays visible even when collapsed! (Screenshots 0, 7)
        Item {
            Layout.fillWidth: true
            height: 36

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 8
                spacing: 6

                Label {
                    text: "⋮"
                    color: Theme.muted
                    font.pixelSize: 13
                }
                Label {
                    visible: hud.aiMode
                    text: "AI"
                    color: Theme.primary
                    font.bold: true
                    padding: 3
                    background: Rectangle { radius: 6; color: Theme.withAlpha(Theme.primary,0.15) }
                }
                Label {
                    text: hud.titleText
                    color: Theme.fg
                    font.pixelSize: 13
                    font.bold: true
                    Layout.fillWidth: true
                    MouseArea {
                        anchors.fill: parent
                        anchors.leftMargin: -16
                        cursorShape: Qt.OpenHandCursor
                        property point origin
                        onPressed: mouse => { cursorShape = Qt.ClosedHandCursor; origin = Qt.point(mouse.x, mouse.y) }
                        onPositionChanged: mouse => {
                            if (!pressed || !hud.parent) return
                            hud.savedX = Math.max(8, Math.min(hud.x + mouse.x - origin.x, hud.parent.width - hud.width - 8))
                            hud.savedY = Math.max(8, Math.min(hud.y + mouse.y - origin.y, hud.parent.height - hud.height - 8))
                        }
                        onReleased: {
                            cursorShape = Qt.OpenHandCursor
                            hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                        }
                        onDoubleClicked: {
                            hud.savedX = 16
                            hud.savedY = 16
                            hud.positionCommitted(16, 16, hud.collapsed)
                        }
                    }
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 12
                    visible: !hud.aiMode
                    text: "+"
                    onClicked: if (!hud.aiMode) hud.openSymbolPalette()
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 12
                    text: hud.collapsed ? "▸" : "▾"
                    onClicked: {
                        hud.collapsed = !hud.collapsed
                        hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                    }
                }
                PillButton {
                    visible: hud.closable && !hud.collapsed
                    compact: true; variant: "ghost"; text: "×"
                    implicitWidth: 24; implicitHeight: 24
                    leftPadding: 0; rightPadding: 0
                    onClicked: hud.hideRequested()
                }
            }
        }

        // Variable tree list body
        Item {
            visible: !hud.collapsed
            Layout.fillWidth: true
            Layout.fillHeight: true

            Label {
                anchors.centerIn: parent
                visible: hud.flatRows.length === 0
                text: hud.mathMode ? "点击 ＋ 添加数学变量" : hud.aiMode ? "等待 AI 观测" : "无变量 (Ctrl+K)"
                color: Theme.muted
                font.pixelSize: 12
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: if (!hud.aiMode) hud.openSymbolPalette()
                }
            }

            // Keep click and drag in one grab. A separate DragHandler can steal even
            // stationary synthetic clicks on Qt 6.9 when the event timestamp is zero.
            component RowMouseArea: MouseArea {
                required property Item row
                id: grab
                property point origin
                property bool dragged: false
                property bool crossing: false
                acceptedButtons: Qt.LeftButton
                preventStealing: true
                function sendDrag(release) {
                    hold.stop()
                    crossing = dragged = true
                    hud.dragVariable(row.w, mapToItem(hud.parent,mouseX,mouseY), release)
                }
                Timer {
                    id: hold
                    interval: 260
                    onTriggered: if (grab.pressed && !grab.dragged) grab.sendDrag(false)
                }
                onPressed: {
                    hud.selectMath(row.w)
                    crossing = dragged = false
                    origin = mapToItem(hud,mouseX,mouseY)
                    if (!row.w.draft) hold.restart()
                }
                onPositionChanged: {
                    if (!pressed || row.w.draft) return
                    const pt = mapToItem(hud,mouseX,mouseY)
                    const outside = pt.x < 0 || pt.x > hud.width
                    if (crossing || (!dragged && outside && Math.abs(pt.x-origin.x)>18)) {
                        sendDrag(false)
                    } else if (!hud.aiMode && !hud.mathMode && row.isRoot && hud.watches.length>1 &&
                               (dragged || (!outside && Math.abs(pt.y-origin.y)>6))) {
                        hold.stop()
                        dragged = true
                        treeList.dragFrom = row.modelData.rootIdx
                        treeList.updateDrop(mapToItem(treeList,mouseX,mouseY).y)
                    }
                }
                onCanceled: {
                    hold.stop()
                    treeList.dragFrom = treeList.dragTo = -1
                    if (crossing) hud.cancelVariable()
                    crossing = false
                }
                onReleased: {
                    hold.stop()
                    if (crossing) {
                        sendDrag(true)
                        crossing = false
                        return
                    }
                    const from = treeList.dragFrom, to = treeList.dragTo
                    treeList.dragFrom = treeList.dragTo = -1
                    if (dragged && from >= 0 && to >= 0 && from !== to) hud.watchReordered(from, to)
                }
            }

            ListView {
                id: treeList
                objectName: "hudTreeList"
                anchors.fill: parent
                anchors.leftMargin: 6
                anchors.rightMargin: 6
                visible: hud.flatRows.length > 0
                clip: true
                spacing: 2
                // Replacing a JS array resets ListView to the beginning. Capture
                // the viewport before installing the new rows, in the same event.
                property int anchorIndex: -1
                function replaceRows(rows) {
                    const anchor = anchorIndex >= 0 ? model[anchorIndex] : null
                    let offset = contentY - originY
                    if (anchor) {
                        // The same member may also be watched above its parent.
                        const next = rows.findIndex(r => r.rootIdx === anchor.rootIdx
                            && r.key === anchor.key && r.depth === anchor.depth)
                        if (next >= 0) offset += (next - anchorIndex) * (rowHeight + spacing)
                    }
                    model = rows
                    if (offset > 0 && rows.length) {
                        const extent = rows.length * (rowHeight + spacing) - spacing
                        contentY = originY + Math.min(offset, Math.max(0, extent - height))
                    }
                }
                Component.onCompleted: model = hud.flatRows
                Connections {
                    target: hud
                    function onFlatRowsChanged() { treeList.replaceRows(hud.flatRows) }
                }
                readonly property int rowHeight: 28
                property int dragFrom: -1
                property int dragTo: -1
                property real insertY: 0
                function updateDrop(y) {
                    const stride = rowHeight + spacing
                    const localY = y + contentY - originY
                    let before = hud.watches.length
                    let index = count
                    for (let i = 0; i < count; ++i) {
                        const row = hud.flatRows[i]
                        if (row.isRoot && localY < i * stride + rowHeight / 2) {
                            before = row.rootIdx
                            index = i
                            break
                        }
                    }
                    dragTo = before > dragFrom ? before - 1 : before
                    insertY = Math.max(0, Math.min(height - 3, originY + index * stride - contentY - 2))
                }
                Rectangle {
                    parent: treeList
                    z: 10
                    visible: treeList.dragFrom >= 0
                    y: treeList.insertY
                    width: treeList.width
                    height: 3
                    color: Theme.primary
                }
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    id: rowItem
                    required property var modelData
                    required property int index
                    readonly property var w: modelData.item
                    readonly property bool isRoot: modelData.isRoot
                    readonly property bool watchedSub: !isRoot && (hud.watches || []).some(x => (x.watch_name || x.name) === modelData.key)
                    readonly property var badges: hud.windowBadgesFor ? (hud.windowBadgesFor(modelData.key) || []) : []
                    property bool editingInline: false
                    function caretCenter() { return hudCaretBox.mapToItem(null, hudCaretBox.width * 0.5, hudCaretBox.height * 0.5) }

                    width: treeList.width
                    height: treeList.rowHeight
                    radius: 8
                    border.width: isRoot && treeList.dragFrom === modelData.rootIdx ? 1 : 0
                    border.color: Theme.primary
                    RowMouseArea {
                        anchors.fill: parent
                        row: rowItem
                    }
                    color: hud.mathMode && hud.activeFocus && hud.selectedMath === rowItem.w.name ? Theme.selBg : rowHover.hovered ? Theme.withAlpha(Theme.hover, 0.72) : "transparent"
                    HoverHandler { id: rowHover }

                    // Poll struct raw hex and expanded child values every fourth value update (~5Hz, non-blocking async cache)
                    readonly property int liveBucket: hud.visible && !hud.collapsed ? Math.floor(hud.tick / 4) : 0
                    readonly property string valText: {
                        if (!hud.visible || hud.collapsed) return ""
                        if (!hud.live) return hud.typeFormatter(w)
                        if (isRoot) {
                            if (w.is_struct) {
                                const _b = liveBucket
                                return hud.readStructHexPreview(w)
                            }
                            const _t = hud.tick
                            return hud.valueFormatter(w)
                        }
                        if (watchedSub) {
                            const _t = hud.tick
                            return hud.valueFormatter(w)
                        }
                        const _b = liveBucket
                        return hud.readChildLiveValue(w)
                    }
                    readonly property color barColor: w.color || hud.fallbackColors[modelData.rootIdx % hud.fallbackColors.length]

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 6 + Math.min(modelData.depth, 4) * 10
                        anchors.rightMargin: 6
                        spacing: 5

                        // Left vertical color pill bar (bright on root, subtle guide on child)
                        Rectangle {
                            width: isRoot ? 4 : 2
                            height: isRoot ? 16 : 14
                            radius: 2
                            color: !isRoot ? Theme.withAlpha(Theme.border, 0.7)
                                 : (w.visible === false ? Theme.muted : rowItem.barColor)
                            opacity: w.visible === false ? 0.35 : 1.0
                            RowMouseArea {
                                row: rowItem
                                anchors.fill: parent
                                anchors.margins: -3
                                cursorShape: Qt.PointingHandCursor
                                onClicked: if (!dragged) {
                                    if (!hud.aiMode && rowItem.isRoot) hud.visibilityToggled(rowItem.w)
                                }
                            }
                        }

                        // Expand/collapse caret for structs/arrays/pointers
                        Item {
                            id: hudCaretBox
                            visible: modelData.expandable
                            Layout.preferredWidth: 18
                            Layout.fillHeight: true
                            Label {
                                anchors.centerIn: parent
                                text: modelData.expanded ? "▾" : "▸"
                                color: caretMa.containsMouse ? Theme.primary : Theme.muted
                                font.pixelSize: 12
                            }
                            RowMouseArea {
                                row: rowItem
                                id: caretMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: if (!dragged) hud.toggleExpand(modelData.key, rowItem.index)
                            }
                        }

                        Label {
                            text: hud.shortLeaf(modelData.key, modelData.depth)
                            color: w.visible === false ? Theme.muted : Theme.fg
                            font.pixelSize: modelData.depth === 0 ? 12 : 11
                            font.weight: modelData.depth === 0 ? Font.DemiBold : Font.Normal
                            Layout.fillWidth: true
                            elide: Text.ElideMiddle
                            textFormat: Text.PlainText
                            RowMouseArea {
                                row: rowItem
                                anchors.fill: parent
                                onClicked: if (!dragged && modelData.expandable) hud.toggleExpand(modelData.key, rowItem.index)
                            }
                        }

                        // Window assignment badges ([波1], [3D1], etc. — Screenshots 4, 6)
                        Repeater {
                            model: rowItem.badges
                            delegate: Rectangle {
                                required property string modelData
                                implicitWidth: bText.implicitWidth + 8
                                implicitHeight: 17
                                radius: 5
                                color: Theme.withAlpha(Theme.primaryContainer, 0.72)
                                border.width: 1
                                border.color: Theme.withAlpha(Theme.primary, 0.35)
                                Label {
                                    id: bText
                                    anchors.centerIn: parent
                                    text: modelData
                                    color: Theme.containerText
                                    font.pixelSize: 10
                                    font.bold: true
                                }
                            }
                        }

                        // Live value OR inline editor on double-click
                        Label {
                            visible: !rowItem.editingInline
                            text: rowItem.valText
                            color: hud.live ? (w.is_struct ? Theme.muted : Theme.fg) : Theme.muted
                            font.family: "monospace"
                            font.pixelSize: w.is_struct ? 10 : 11
                            Layout.maximumWidth: 94
                            horizontalAlignment: Text.AlignRight
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            RowMouseArea {
                                row: rowItem
                                anchors.fill: parent
                                cursorShape: hud.hardwareConnected && !w.virtual && !w.is_struct ? Qt.IBeamCursor : Qt.ArrowCursor
                                onDoubleClicked: {
                                    if (hud.hardwareConnected && !w.virtual && !w.is_struct && Number(w.count || 1) <= 1) {
                                        inlineEdit.text = rowItem.valText
                                        rowItem.editingInline = true
                                        inlineEdit.forceActiveFocus()
                                        inlineEdit.selectAll()
                                    }
                                }
                            }
                        }

                        ThemedTextField {
                            id: inlineEdit
                            visible: rowItem.editingInline
                            Layout.preferredWidth: 96
                            implicitHeight: 23
                            font.family: "monospace"
                            font.pixelSize: 11
                            onAccepted: {
                                rowItem.editingInline = false
                                hud.writeRequested(rowItem.w, text.trim())
                            }
                            Keys.onEscapePressed: rowItem.editingInline = false
                            onActiveFocusChanged: if (!activeFocus) rowItem.editingInline = false
                        }

                        // Right-side circular watch toggle "○" on expanded struct children (Screenshot 6)
                        Rectangle {
                            visible: !hud.aiMode && !rowItem.isRoot && !w.is_struct
                            width: 13; height: 13; radius: 7
                            color: rowItem.watchedSub ? Theme.primary : "transparent"
                            border.width: 1.5
                            border.color: rowItem.watchedSub ? Theme.primary : Theme.muted
                            MouseArea {
                                id: subToggleMa
                                anchors.fill: parent
                                anchors.margins: -3
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (rowItem.watchedSub) hud.childWatchRemoved(modelData.key)
                                    else hud.childWatchAdded(rowItem.w)
                                }
                            }
                        }
                    }

                    TapHandler {
                        enabled: !hud.aiMode
                        acceptedButtons: Qt.RightButton
                        onTapped: {
                            hud.selectMath(rowItem.w)
                            hud.menuTargetRow = modelData
                            hud.menuTargetItem = rowItem
                            const menu = hud.mathMode ? mathMenu : rowMenu
                            menu.popup(rowItem, Math.min(180, rowItem.width * 0.65), rowItem.height * 0.5)
                        }
                    }
                    function beginInlineEdit() {
                        inlineEdit.text = rowItem.valText
                        rowItem.editingInline = true
                        inlineEdit.forceActiveFocus()
                        inlineEdit.selectAll()
                    }
                }
            }
        }

        RowLayout {
            visible: hud.aiMode && !hud.collapsed
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: 6
            PillButton { compact: true; variant: "ghost"; text: "清空 AI 变量"; onClicked: hud.clearPlotsRequested() }
            PillButton { compact: true; variant: "tonal"; text: "AI 接口"; onClicked: hud.openHistoryRequested() }
        }

        // Exact Python 4-button footer: "清空  历史  导入  导出"
        RowLayout {
            visible: !hud.aiMode && !hud.mathMode && !hud.collapsed
            Layout.fillWidth: true
            Layout.leftMargin: 8
            Layout.rightMargin: 8
            Layout.bottomMargin: 6
            spacing: 2
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "清空"
                onClicked: hud.clearPlotsRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "历史"
                onClicked: hud.openHistoryRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导入"
                onClicked: hud.importCsvRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导出"
                onClicked: hud.exportCsvRequested()
            }
            Item { Layout.fillWidth: true }
        }
    }
}
