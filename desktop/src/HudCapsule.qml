import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_hud.py::HudWatchOverlay
Rectangle {
    id: hud
    required property var watches
    required property var symbols
    required property bool live
    required property bool hardwareConnected
    required property int tick
    required property var valueFormatter
    required property var typeFormatter
    required property var formats

    signal openSymbolPalette()
    signal openManualWatch()
    signal openHistoryRequested()
    signal writeRequested(var watch, string newValueText)
    signal watchColorPicked(var watch, string hexColor)
    signal visibilityToggled(var watch)
    signal formatChanged(var watch, string fmt)
    signal subplotAssigned(var watch, int paneIndex)
    signal normalizeToggled(var watch)
    signal bindPoseRequested(string slot, var watch)
    signal childWatchAdded(var symRow)
    signal jumpMemoryRequested(var watch)
    signal sourceRequested(var watch)
    signal removeRequested(var watch)
    signal clearPlotsRequested()
    signal importCsvRequested()
    signal exportCsvRequested()
    signal positionCommitted(int hx, int hy, bool collapsed)

    property bool collapsed: false
    property real savedX: 16
    property real savedY: 44
    property var expandedMap: ({})
    property var colorTargetWatch: null
    readonly property var fallbackColors: ["#A8C7FA", "#FFB787", "#81C995", "#D0BCFF", "#7BDFF2", "#F48FB1", "#FDD663"]

    function directChildren(parentSym) {
        const pname = String(parentSym.watch_name || parentSym.name || "")
        if (!pname) return []
        const out = []
        const seen = {}
        for (const s of (symbols || [])) {
            const sn = String(s.watch_name || s.name || "")
            if (!sn || sn === pname || seen[sn]) continue
            let rest = ""
            if (sn.startsWith(pname + ".")) rest = sn.slice(pname.length + 1)
            else if (sn.startsWith(pname + "->")) rest = sn.slice(pname.length + 2)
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
        const i3 = fullName.lastIndexOf("[")
        const m = Math.max(i1, i2, i3)
        if (m < 0) return fullName
        if (m === i2) return "->" + fullName.slice(m + 2)
        if (m === i1) return fullName.slice(m + 1)
        return fullName.slice(m)
    }

    readonly property var flatRows: {
        const rows = []
        const exp = expandedMap
        function walk(item, depth, isRoot, rootIdx) {
            const key = String(item.watch_name || item.name || "")
            const kids = depth < 4 ? directChildren(item) : []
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

    function toggleExpand(key) {
        const copy = Object.assign({}, expandedMap)
        copy[key] = !copy[key]
        expandedMap = copy
    }

    readonly property int expandedWidth: 304
    readonly property int expandedHeight: {
        const n = flatRows.length
        const listH = n === 0 ? 48 : Math.min(n, 10) * 32 + 8
        return Math.min(430, 38 + listH + 34)
    }

    x: Math.max(8, Math.min(savedX, Math.max(8, (parent?.width || 900) - width - 8)))
    y: Math.max(8, Math.min(savedY, Math.max(8, (parent?.height || 600) - height - 8)))
    width: collapsed ? 138 : expandedWidth
    height: collapsed ? 36 : expandedHeight
    radius: 16
    color: Theme.withAlpha(Theme.headBg, Theme.isDark ? 0.95 : 0.97)
    border.width: 1
    border.color: Theme.glassBorder
    clip: true

    Behavior on width { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on height { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    Behavior on color { ColorAnimation { duration: Theme.animMs } }

    Dialogs.ColorDialog {
        id: rowColorDialog
        title: "选择曲线颜色"
        onAccepted: {
            if (hud.colorTargetWatch) hud.watchColorPicked(hud.colorTargetWatch, selectedColor.toString())
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0.0; color: Theme.withAlpha(Theme.primary, Theme.isDark ? 0.09 : 0.07) }
            GradientStop { position: 0.45; color: "transparent" }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Draggable header ("⋮⋮ 变量   +  ▾", double-click resets position)
        Item {
            Layout.fillWidth: true
            height: 36

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 8
                spacing: 5

                Label {
                    text: "⋮⋮"
                    color: Theme.muted
                    font.pixelSize: 11
                    font.letterSpacing: -1
                }
                Label {
                    text: "变量"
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
                            hud.savedY = 44
                            hud.positionCommitted(16, 44, hud.collapsed)
                        }
                    }
                }
                PillButton {
                    visible: !hud.collapsed
                    compact: true
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 12
                    text: "+"
                    ToolTip.visible: hovered
                    ToolTip.text: "添加变量 (Ctrl+K)"
                    onClicked: hud.openSymbolPalette()
                }
                PillButton {
                    compact: true
                    variant: "ghost"
                    implicitHeight: 24
                    implicitWidth: 24
                    leftPadding: 0; rightPadding: 0
                    cornerRadius: 12
                    text: hud.collapsed ? "▸" : "▾"
                    ToolTip.visible: hovered; ToolTip.text: "折叠/展开"
                    onClicked: {
                        hud.collapsed = !hud.collapsed
                        hud.positionCommitted(Math.round(hud.savedX), Math.round(hud.savedY), hud.collapsed)
                    }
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
                text: "无变量 (Ctrl+K)"
                color: Theme.muted
                font.pixelSize: 12
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: hud.openSymbolPalette()
                }
            }

            ListView {
                anchors.fill: parent
                anchors.leftMargin: 6
                anchors.rightMargin: 6
                visible: hud.flatRows.length > 0
                clip: true
                spacing: 2
                model: hud.flatRows
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    id: rowItem
                    required property var modelData
                    required property int index
                    readonly property var w: modelData.item
                    readonly property bool isRoot: modelData.isRoot
                    readonly property bool watchedSub: !isRoot && (hud.watches || []).some(x => (x.watch_name || x.name) === modelData.key)
                    property bool editingInline: false

                    width: ListView.view.width
                    height: 30
                    radius: 8
                    color: rowHover.hovered ? Theme.withAlpha(Theme.hover, 0.72) : "transparent"
                    HoverHandler { id: rowHover }

                    readonly property string valText: {
                        const _t = hud.tick
                        if (!isRoot && !watchedSub) return hud.typeFormatter(w)
                        return hud.live ? hud.valueFormatter(w) : hud.typeFormatter(w)
                    }
                    readonly property color barColor: w.color || hud.fallbackColors[modelData.rootIdx % hud.fallbackColors.length]

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 6 + Math.min(modelData.depth, 4) * 11
                        anchors.rightMargin: 6
                        spacing: 5

                        // Clickable 5x16 vertical color pill bar (toggle visibility)
                        Rectangle {
                            width: 5; height: 16; radius: 2.5
                            color: w.visible === false ? Theme.muted : rowItem.barColor
                            opacity: w.visible === false ? 0.35 : 1.0
                            MouseArea {
                                anchors.fill: parent
                                anchors.margins: -3
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (rowItem.isRoot) hud.visibilityToggled(rowItem.w)
                                    else if (!rowItem.watchedSub) hud.childWatchAdded(rowItem.w)
                                }
                            }
                        }

                        // Expand/collapse button for structs/pointers
                        PillButton {
                            visible: modelData.expandable
                            compact: true; variant: "ghost"
                            implicitWidth: 18; implicitHeight: 18
                            leftPadding: 0; rightPadding: 0
                            text: modelData.expanded ? "▾" : "▸"
                            onClicked: hud.toggleExpand(modelData.key)
                        }

                        Label {
                            text: hud.shortLeaf(modelData.key, modelData.depth)
                            color: w.visible === false ? Theme.muted : Theme.fg
                            font.pixelSize: modelData.depth === 0 ? 12 : 11
                            font.weight: modelData.depth === 0 ? Font.DemiBold : Font.Normal
                            Layout.fillWidth: true
                            elide: Text.ElideMiddle
                            textFormat: Text.PlainText
                        }

                        // Sub-member quick observe pill
                        PillButton {
                            visible: !rowItem.isRoot && !rowItem.watchedSub && !w.is_struct
                            compact: true; variant: "ghost"; implicitHeight: 20
                            text: "+观测"
                            onClicked: hud.childWatchAdded(rowItem.w)
                        }

                        // Live value OR inline editor on double-click
                        Label {
                            visible: !rowItem.editingInline && (rowItem.isRoot || rowItem.watchedSub || w.is_struct)
                            text: rowItem.valText
                            color: hud.live ? Theme.fg : Theme.muted
                            font.family: "monospace"
                            font.pixelSize: 12
                            Layout.maximumWidth: 122
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: hud.hardwareConnected && rowItem.isRoot && !w.is_struct ? Qt.IBeamCursor : Qt.ArrowCursor
                                onDoubleClicked: {
                                    if (hud.hardwareConnected && rowItem.isRoot && !w.is_struct && Number(w.count || 1) === 1) {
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
                            Layout.preferredWidth: 100
                            implicitHeight: 24
                            font.family: "monospace"
                            font.pixelSize: 11
                            onAccepted: {
                                rowItem.editingInline = false
                                hud.writeRequested(rowItem.w, text.trim())
                            }
                            Keys.onEscapePressed: rowItem.editingInline = false
                            onActiveFocusChanged: if (!activeFocus) rowItem.editingInline = false
                        }
                    }

                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: rowMenu.popup()
                    }
                    Menu {
                        id: rowMenu
                        MenuItem {
                            visible: rowItem.isRoot && hud.hardwareConnected && !rowItem.w.is_struct && Number(rowItem.w.count || 1) === 1
                            text: "在线修改变量值…"
                            onTriggered: {
                                inlineEdit.text = rowItem.valText
                                rowItem.editingInline = true
                                inlineEdit.forceActiveFocus()
                                inlineEdit.selectAll()
                            }
                        }
                        Menu {
                            id: fmtSubMenu
                            enabled: rowItem.isRoot
                            title: "显示格式"
                            Instantiator {
                                model: hud.formats
                                delegate: MenuItem {
                                    required property string modelData
                                    text: modelData
                                    checkable: true
                                    checked: (rowItem.w.fmt || "auto") === modelData
                                    onTriggered: hud.formatChanged(rowItem.w, modelData)
                                }
                                onObjectAdded: (i, item) => fmtSubMenu.insertItem(i, item)
                                onObjectRemoved: (i, item) => fmtSubMenu.removeItem(item)
                            }
                        }
                        Menu {
                            enabled: rowItem.isRoot && !rowItem.w.is_struct
                            title: "分配到波形子图"
                            MenuItem { text: "图 1"; onTriggered: hud.subplotAssigned(rowItem.w, 0) }
                            MenuItem { text: "图 2"; onTriggered: hud.subplotAssigned(rowItem.w, 1) }
                            MenuItem { text: "图 3"; onTriggered: hud.subplotAssigned(rowItem.w, 2) }
                            MenuItem { text: "图 4"; onTriggered: hud.subplotAssigned(rowItem.w, 3) }
                        }
                        MenuItem {
                            visible: rowItem.isRoot && !rowItem.w.is_struct
                            text: "切换归一化 (0–1)"
                            onTriggered: hud.normalizeToggled(rowItem.w)
                        }
                        MenuItem {
                            visible: rowItem.isRoot
                            text: "更改曲线颜色…"
                            onTriggered: {
                                hud.colorTargetWatch = rowItem.w
                                rowColorDialog.open()
                            }
                        }
                        Menu {
                            title: "绑定 3D 位姿"
                            Menu {
                                title: "位置"
                                MenuItem { text: "X"; onTriggered: hud.bindPoseRequested("px", rowItem.w) }
                                MenuItem { text: "Y"; onTriggered: hud.bindPoseRequested("py", rowItem.w) }
                                MenuItem { text: "Z"; onTriggered: hud.bindPoseRequested("pz", rowItem.w) }
                            }
                            Menu {
                                title: "姿态"
                                MenuItem { text: "四元数 wxyz"; onTriggered: hud.bindPoseRequested("q", rowItem.w) }
                                MenuItem { text: "欧拉角 RYP"; onTriggered: hud.bindPoseRequested("e", rowItem.w) }
                                MenuItem { text: "旋转矩阵 3×3"; onTriggered: hud.bindPoseRequested("r9", rowItem.w) }
                                MenuItem { text: "齐次矩阵 4×4"; onTriggered: hud.bindPoseRequested("m4", rowItem.w) }
                            }
                        }
                        MenuSeparator {}
                        MenuItem {
                            text: "在内存视图中查看地址"
                            onTriggered: hud.jumpMemoryRequested(rowItem.w)
                        }
                        MenuItem {
                            visible: !!rowItem.w.decl_file && rowItem.w.decl_line > 0
                            text: "查看源码声明"
                            onTriggered: hud.sourceRequested(rowItem.w)
                        }
                        MenuItem {
                            visible: rowItem.isRoot
                            text: "移除监视项"
                            onTriggered: hud.removeRequested(rowItem.w)
                        }
                    }
                }
            }
        }

        // Exact Python 4-button footer: "清空  历史  导入  导出"
        RowLayout {
            visible: !hud.collapsed
            Layout.fillWidth: true
            Layout.leftMargin: 8
            Layout.rightMargin: 8
            Layout.bottomMargin: 6
            spacing: 2
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "清空"
                ToolTip.visible: hovered; ToolTip.text: "清空当前采样历史与波形"
                onClicked: hud.clearPlotsRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "历史"
                ToolTip.visible: hovered; ToolTip.text: "打开实时历史数据表并导出 CSV"
                onClicked: hud.openHistoryRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导入"
                ToolTip.visible: hovered; ToolTip.text: "打开或回放 CSV 文件"
                onClicked: hud.importCsvRequested()
            }
            PillButton {
                compact: true; variant: "ghost"; implicitHeight: 24
                text: "导出"
                ToolTip.visible: hovered; ToolTip.text: "导出当前采样历史或录制 CSV"
                onClicked: hud.exportCsvRequested()
            }
            Item { Layout.fillWidth: true }
        }
    }
}
